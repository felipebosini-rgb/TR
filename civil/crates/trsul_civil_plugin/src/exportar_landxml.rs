//! Comando `TRS_EXPORTARLANDXML` (etapa 4F, parte B): grava em LandXML o terreno final (o terreno
//! com o canal escavado), a superfície de escavação, o eixo e o perfil, e a ficha da seção-tipo em
//! CSV ao lado. Não altera o desenho: só lê o projeto e grava arquivos.
//!
//! Duas janelas, como a importação: `TRS_EXPORTARLANDXML` (escolhe o arquivo, com o caminho
//! sugerido ao lado do DWG) → `TRS_EXPORTARLANDXML_EXECUTAR` (calcula num fio com pulso e grava).
//! O XML sai primeiro, por arquivo temporário e `rename`; a ficha vem depois, e a falha dela é só
//! aviso.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use civil_cli::{Carimbo, ErroCli, SaidaExportar, exportar_do_projeto_com, ficha_secao_tipo};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand};

use crate::canal::avisos;
use crate::csv_saida::{caminho_do_desenho, gravar_csv, nome_do_desenho};
use crate::importar_landxml::{Guarda, guardar, tirar};
use crate::projeto::{caminho_completo, caminho_do_campo, texto_do_desenho, vencido};
use crate::projeto_calculo::{entrada_da_fonte, projeto_para_calcular};
use crate::pulso::com_pulso;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_EXPORTARLANDXML";
/// Comando interno: calcula e grava, com o pedido da janela.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_EXPORTARLANDXML_EXECUTAR";

/// Pedido da janela: o caminho do XML, já completo e com extensão `xml`, ou o motivo da recusa.
static PENDENTE: Guarda<PathBuf> = Mutex::new(None);

/// Caminho sugerido na janela: `<pasta do DWG>/<nome sem extensão>-canal.xml`. Sem DWG salvo, vazio.
pub(crate) fn caminho_sugerido(dwg: Option<&Path>) -> String {
    let Some(dwg) = dwg else {
        return String::new();
    };
    let Some(nome) = dwg.file_stem() else {
        return String::new();
    };
    let mut arquivo = nome.to_os_string();
    arquivo.push("-canal.xml");
    let pasta = dwg.parent().unwrap_or_else(|| Path::new(""));
    pasta.join(arquivo).display().to_string()
}

/// Caminho do campo `arquivo`, completo, com extensão `xml`. Vazio é erro; relativo é erro. Sem
/// extensão `xml` (sem diferenciar maiúsculas), acrescenta `.xml` ao nome inteiro.
fn arquivo_da_resposta(mapa: &HashMap<String, DialogValue>) -> Result<PathBuf, String> {
    let caminho = caminho_do_campo(mapa, "arquivo")
        .ok_or_else(|| "escolha o arquivo".to_owned())
        .and_then(caminho_completo)?;
    let e_xml = caminho
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xml"));
    if e_xml {
        return Ok(caminho);
    }
    let mut nome: OsString = caminho.into_os_string();
    nome.push(".xml");
    Ok(PathBuf::from(nome))
}

/// Janela do comando: arquivo do LandXML, com o caminho sugerido.
#[derive(Debug)]
pub(crate) struct JanelaExportar {
    /// Caminho sugerido (vazio se o desenho não foi salvo).
    pub padrao: String,
}

impl InteractiveCommand for JanelaExportar {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new("TRSul: exportar LandXML")
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "Grava em LandXML o terreno final (terreno com o canal escavado), a \
                           superfície de escavação, o eixo e o perfil, e a ficha da seção-tipo \
                           em CSV ao lado. O desenho não é alterado."
                        .into(),
                    align_h: None,
                }))
                .with_row(DialogRow::single(DialogControl::FilePicker {
                    id: "arquivo".into(),
                    label: "Arquivo LandXML".into(),
                    default_path: self.padrao.clone(),
                    filter_name: "LandXML".into(),
                    extensions: vec!["xml".into()],
                    save: true,
                })),
        )
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                guardar(&PENDENTE, arquivo_da_resposta(&mapa));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Comando `TRS_EXPORTARLANDXML`: sem projeto no desenho, erro e nenhuma janela; senão abre a
/// janela com o caminho sugerido.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    match texto_do_desenho(host) {
        Ok(None) => {
            host.push_error(&format!(
                "{COMANDO}: o desenho não tem projeto TRSul; rode TRS_IMPORTARLANDXML e TRS_SECAOTIPO (ou TRS_PROJETO)"
            ));
            return;
        }
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Ok(Some(_)) => {}
    }
    let padrao = caminho_sugerido(caminho_do_desenho(host).as_deref());
    host.start_interactive(Box::new(JanelaExportar { padrao }));
}

/// Comando interno `TRS_EXPORTARLANDXML_EXECUTAR`: tira o pedido da janela e grava.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let caminho = match pendente {
        None => {
            host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
            return;
        }
        Some((inicio, _)) if vencido(inicio, Instant::now()) => {
            host.push_error(&format!(
                "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
            ));
            return;
        }
        Some((_, Err(motivo))) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Some((_, Ok(caminho))) => caminho,
    };
    executar_com(host, &caminho);
}

/// Calcula o projeto e grava o XML em `caminho` e a ficha ao lado. Erros e avisos saem pelo host.
/// O desenho não é tocado: nenhuma entidade, nenhum XRecord, nenhum grupo de desfazer.
pub(crate) fn executar_com(host: &mut dyn HostApi, caminho: &Path) {
    let (projeto, fonte, avisos_do_projeto) = match projeto_para_calcular(host) {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let nome = nome_do_desenho(host);
    let agora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let para_o_fio = projeto.clone();
    let calculado = com_pulso(host, "exportando o LandXML", move || {
        let entrada = entrada_da_fonte(&para_o_fio, &fonte)?;
        let saida = exportar_do_projeto_com(
            &para_o_fio,
            &entrada,
            &nome,
            Carimbo::de_segundos_unix(agora),
        )?;
        let ficha = ficha_secao_tipo(&para_o_fio);
        Ok::<(SaidaExportar, String), ErroCli>((saida, ficha))
    });
    let (saida, ficha) = match calculado {
        None => {
            avisos(host, &avisos_do_projeto);
            host.push_error(&format!("{COMANDO}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Err(erro)) => {
            avisos(host, &avisos_do_projeto);
            avisos(host, &erro.avisos);
            host.push_error(&format!("{COMANDO}: {}", erro.mensagem));
            return;
        }
        Some(Ok(resultado)) => resultado,
    };

    let mut lista = avisos_do_projeto;
    lista.extend(saida.avisos.iter().cloned());
    avisos(host, &lista);

    // XML primeiro: temporário ao lado (nome inteiro + `.tmp`) e depois o nome final.
    let mut temporario: OsString = caminho.as_os_str().to_owned();
    temporario.push(".tmp");
    let temporario = PathBuf::from(temporario);
    if let Err(erro) = gravar_xml(&temporario, caminho, &saida.landxml) {
        let _ = std::fs::remove_file(&temporario);
        host.push_error(&format!(
            "{COMANDO}: não foi possível gravar «{}»: {erro} (a pasta existe? o arquivo está aberto em outro programa?)",
            caminho.display()
        ));
        return;
    }

    let triangulos = saida.terreno_final.numero_de_triangulos();
    let resumo = format!(
        "{COMANDO}: gravado «{}» (terreno final com {triangulos} triângulos, escavação, eixo e perfil)",
        caminho.display()
    );
    let mut nome_ficha: OsString = caminho
        .file_stem()
        .map(|s| s.to_os_string())
        .unwrap_or_default();
    nome_ficha.push("-secao-tipo.csv");
    let pasta = caminho.parent().unwrap_or_else(|| Path::new(""));
    let caminho_ficha = pasta.join(nome_ficha);
    match gravar_csv(&caminho_ficha, &ficha) {
        Ok(()) => host.push_info(&format!(
            "{resumo} e a ficha «{}»; o desenho não foi alterado",
            caminho_ficha.display()
        )),
        Err(motivo) => {
            avisos(host, &[motivo]);
            host.push_info(&format!(
                "{resumo}; a ficha não foi gravada; o desenho não foi alterado"
            ));
        }
    }
}

/// Grava o texto em `temporario`, força a gravação no disco (`sync_all`) e o renomeia para
/// `caminho`. Em Windows o `rename` substitui o destino e falha se ele está aberto; em todas as
/// plataformas um arquivo que já existe é trocado. Um `temporario` que já exista é sobrescrito.
fn gravar_xml(temporario: &Path, caminho: &Path, texto: &str) -> std::io::Result<()> {
    let mut f = std::fs::File::create(temporario)?;
    f.write_all(texto.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(temporario, caminho)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::{FakeHost, host_com_projeto};

    /// Pasta temporária única do teste (apagada no fim).
    struct Pasta(PathBuf);

    impl Pasta {
        fn nova(nome: &str) -> Self {
            let p = std::env::temp_dir().join(format!("trsul-4f-{nome}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Pasta(p)
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn mapa_com(valor: &str) -> HashMap<String, DialogValue> {
        HashMap::from([(
            "arquivo".to_owned(),
            DialogValue::FilePath(valor.to_owned()),
        )])
    }

    /// Estado do desenho que o comando não pode mudar: entidades, XRecords, sujo e eventos.
    fn foto(h: &FakeHost) -> (usize, String, bool, usize) {
        (
            h.doc.entities().count(),
            format!("{:?}", h.xrecords),
            h.sujo,
            h.eventos.len(),
        )
    }

    #[test]
    fn x1_sem_projeto_erro_exato_e_nenhuma_janela() {
        let mut h = FakeHost::default();
        despachar(&mut h);
        assert_eq!(
            h.erros,
            vec![
                "TRS_EXPORTARLANDXML: o desenho não tem projeto TRSul; rode TRS_IMPORTARLANDXML e TRS_SECAOTIPO (ou TRS_PROJETO)"
                    .to_owned()
            ]
        );
        assert_eq!(h.janelas, 0);
        assert_eq!(h.doc.entities().count(), 0);
        assert!(h.eventos.is_empty(), "{:?}", h.eventos);
    }

    #[test]
    fn x1b_com_projeto_abre_uma_janela() {
        let mut h = host_com_projeto("50", "");
        despachar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.janelas, 1);
    }

    #[test]
    fn x2_caminho_sugerido() {
        assert_eq!(
            caminho_sugerido(Some(Path::new("/a/b/obra.dwg"))),
            "/a/b/obra-canal.xml"
        );
        assert_eq!(caminho_sugerido(None), "");
    }

    #[test]
    fn x3_resposta_sem_extensao_ganha_xml_e_vazia_e_erro() {
        assert_eq!(
            arquivo_da_resposta(&mapa_com("/a/canal")),
            Ok(PathBuf::from("/a/canal.xml"))
        );
        assert_eq!(
            arquivo_da_resposta(&mapa_com("/a/canal v1.2")),
            Ok(PathBuf::from("/a/canal v1.2.xml"))
        );
        assert_eq!(
            arquivo_da_resposta(&mapa_com("/a/c.XML")),
            Ok(PathBuf::from("/a/c.XML"))
        );
        assert_eq!(
            arquivo_da_resposta(&mapa_com("")).unwrap_err(),
            "escolha o arquivo"
        );
        assert!(arquivo_da_resposta(&mapa_com("relativo/c.xml")).is_err());
    }

    #[test]
    fn x3b_cancelar_nao_pede_nada() {
        let mut janela = JanelaExportar {
            padrao: String::new(),
        };
        let passo = janela.on_dialog_response(DialogResponse::Cancelled);
        assert!(matches!(passo, CommandStep::Cancel));
    }

    #[test]
    fn x4_exporta_xml_e_ficha_sem_mexer_no_desenho() {
        let pasta = Pasta::nova("x4");
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(pasta.0.join("teste.dwg"));
        let antes = foto(&h);
        let xml = pasta.0.join("canal.xml");
        executar_com(&mut h, &xml);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let texto = std::fs::read_to_string(&xml).unwrap();
        assert!(
            texto.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"),
            "{}",
            &texto[..texto.len().min(80)]
        );
        let ficha = std::fs::read(pasta.0.join("canal-secao-tipo.csv")).unwrap();
        assert!(
            ficha.starts_with(b"\xef\xbb\xbfparametro;lado;valor;unidade\n"),
            "{:?}",
            &ficha[..ficha.len().min(40)]
        );
        assert!(!pasta.0.join("canal.xml.tmp").exists(), "sobrou .tmp");
        assert!(
            h.infos
                .iter()
                .any(|i| i.starts_with("TRS_EXPORTARLANDXML: gravado «")
                    && i.ends_with("; o desenho não foi alterado")),
            "{:?}",
            h.infos
        );
        assert_eq!(foto(&h), antes, "o desenho mudou");
    }

    #[test]
    fn x5_pasta_inexistente_erro_e_nenhum_arquivo() {
        let pasta = Pasta::nova("x5");
        let inexistente = pasta.0.join("nao-existe");
        let mut h = host_com_projeto("50", "");
        executar_com(&mut h, &inexistente.join("canal.xml"));
        assert!(
            h.erros
                .iter()
                .any(|e| e.starts_with("TRS_EXPORTARLANDXML: não foi possível gravar «")),
            "{:?}",
            h.erros
        );
        assert!(!inexistente.exists());
        assert!(!h.sujo);
    }

    #[test]
    fn interno_sem_pedido_erro() {
        let mut h = FakeHost::default();
        executar(&mut h);
        assert_eq!(
            h.erros,
            vec!["TRS_EXPORTARLANDXML_EXECUTAR é interno; use TRS_EXPORTARLANDXML".to_owned()]
        );
        assert_eq!(h.doc.entities().count(), 0);
    }

    #[test]
    fn x6_falha_ao_gravar_nao_estraga_o_arquivo_que_ja_existe() {
        // o `.tmp` não pode ser criado (é uma pasta): o XML antigo fica intacto, sem ficha
        let pasta = Pasta::nova("x6");
        let xml = pasta.0.join("canal.xml");
        std::fs::write(&xml, "ANTIGO").unwrap();
        std::fs::create_dir(pasta.0.join("canal.xml.tmp")).unwrap();
        let mut h = host_com_projeto("50", "");
        executar_com(&mut h, &xml);
        assert!(
            h.erros
                .iter()
                .any(|e| e.starts_with("TRS_EXPORTARLANDXML: não foi possível gravar «")),
            "{:?}",
            h.erros
        );
        assert_eq!(std::fs::read_to_string(&xml).unwrap(), "ANTIGO");
        assert!(
            !pasta.0.join("canal-secao-tipo.csv").exists(),
            "gravou a ficha"
        );
    }

    #[test]
    fn x7_rename_que_falha_apaga_o_tmp() {
        // o destino é uma pasta com conteúdo: o `rename` falha e o `.tmp` não pode sobrar
        let pasta = Pasta::nova("x7");
        let xml = pasta.0.join("canal.xml");
        std::fs::create_dir(&xml).unwrap();
        std::fs::write(xml.join("dentro.txt"), "x").unwrap();
        let mut h = host_com_projeto("50", "");
        executar_com(&mut h, &xml);
        assert_eq!(h.erros.len(), 1, "{:?}", h.erros);
        assert!(!pasta.0.join("canal.xml.tmp").exists(), "sobrou o .tmp");
        assert!(
            !pasta.0.join("canal-secao-tipo.csv").exists(),
            "gravou a ficha"
        );
    }

    #[test]
    fn x8_arquivo_que_ja_existe_e_substituido() {
        let pasta = Pasta::nova("x8");
        let xml = pasta.0.join("canal.xml");
        std::fs::write(&xml, "ANTIGO").unwrap();
        let mut h = host_com_projeto("50", "");
        executar_com(&mut h, &xml);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(std::fs::read_to_string(&xml).unwrap().starts_with("<?xml "));
    }
}

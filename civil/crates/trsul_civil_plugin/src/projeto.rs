//! Comando `TRS_PROJETO`: importa um `projeto.txt` para o desenho, exporta o projeto do desenho para
//! um `projeto.txt` e mostra o que está gravado.
//!
//! A janela (`TRS_PROJETO`) só guarda o pedido e manda rodar `TRS_PROJETO_EXECUTAR`, o comando
//! interno que faz o trabalho com arquivo e com o host. Isso mantém a resposta do diálogo dentro do
//! teto de 10 s. `TRS_PROJETO_EXECUTAR` não é para o usuário digitar.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use civil_cli::projeto::Projeto;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{CommandStep, EntityType, HostApi, InteractiveCommand};

use crate::projeto_dwg::{self, DICIONARIO, NOME};

/// Comando interno que executa o pedido guardado pela janela.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_PROJETO_EXECUTAR";

/// Prazo de um pedido guardado. O `Dispatch` roda em milissegundos; depois disso o pedido é tratado
/// como perdido.
pub(crate) const VALIDADE_PEDIDO: Duration = Duration::from_secs(10);

/// Nome do grupo de desfazer de uma importação.
const ROTULO_IMPORTAR: &str = "TRSul: importar projeto";

/// Mensagem quando o desenho não tem projeto.
const SEM_PROJETO: &str = "este desenho não tem projeto TRSul (use TRS_PROJETO, Importar)";

/// O que o usuário pediu na janela.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pedido {
    /// Copiar o `projeto.txt` deste caminho para dentro do desenho.
    Importar(PathBuf),
    /// Gravar o projeto do desenho neste caminho.
    Exportar(PathBuf),
    /// Mostrar o projeto do desenho na linha de comando.
    Mostrar,
}

/// Pedido guardado entre a resposta da janela e a execução, com o instante em que foi guardado.
/// `None` quando nada foi pedido.
static PENDENTE: Mutex<Option<(Instant, Result<Pedido, String>)>> = Mutex::new(None);

/// Guarda o pedido em `PENDENTE`. Com o lock envenenado, não guarda; `executar` então avisa.
fn guardar(pedido: Result<Pedido, String>) {
    if let Ok(mut guarda) = PENDENTE.lock() {
        *guarda = Some((Instant::now(), pedido));
    }
}

/// `true` se o pedido guardado em `desde` já passou de `VALIDADE_PEDIDO` quando visto em `agora`.
pub(crate) fn vencido(desde: Instant, agora: Instant) -> bool {
    agora.saturating_duration_since(desde) > VALIDADE_PEDIDO
}

/// Janela do comando `TRS_PROJETO`: ação (importar, exportar ou mostrar) e os caminhos.
#[derive(Debug)]
pub(crate) struct JanelaProjeto;

impl InteractiveCommand for JanelaProjeto {
    fn prompt(&self) -> String {
        "TRS_PROJETO".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(janela_def())
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                guardar(pedido_da_resposta(&mapa));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Diálogo do `TRS_PROJETO`.
fn janela_def() -> DialogDef {
    DialogDef::new("TRSul: projeto do canal")
        .with_row(DialogRow::single(DialogControl::InfoText {
            text:
                "Importar copia um projeto.txt para dentro do desenho. Exportar grava o projeto do \
                   desenho num projeto.txt."
                    .into(),
            align_h: None,
        }))
        .with_row(DialogRow::single(DialogControl::RadioGroup {
            id: "acao".into(),
            label: "Ação".into(),
            options: vec![
                "Importar projeto.txt".into(),
                "Exportar projeto.txt".into(),
                "Mostrar o projeto do desenho".into(),
            ],
            default_index: 0,
            horizontal: false,
        }))
        .with_row(DialogRow::single(DialogControl::FilePicker {
            id: "importar".into(),
            label: "Importar de".into(),
            default_path: String::new(),
            filter_name: "Projeto TRSul".into(),
            extensions: vec!["txt".into()],
            save: false,
        }))
        .with_row(DialogRow::single(DialogControl::FilePicker {
            id: "exportar".into(),
            label: "Exportar para".into(),
            default_path: String::new(),
            filter_name: "Projeto TRSul".into(),
            extensions: vec!["txt".into()],
            save: true,
        }))
}

/// Caminho do campo `id` (arquivo escolhido ou texto digitado), sem espaços nas pontas. Vazio é
/// `None`.
pub(crate) fn caminho_do_campo(mapa: &HashMap<String, DialogValue>, id: &str) -> Option<PathBuf> {
    let texto = match mapa.get(id) {
        Some(DialogValue::FilePath(s)) | Some(DialogValue::Text(s)) => s.trim(),
        _ => return None,
    };
    (!texto.is_empty()).then(|| PathBuf::from(texto))
}

/// Recusa caminho relativo: o CAD o resolveria na pasta do processo, que o usuário não vê.
pub(crate) fn caminho_completo(caminho: PathBuf) -> Result<PathBuf, String> {
    if caminho.is_absolute() {
        Ok(caminho)
    } else {
        Err(format!(
            "use um caminho completo (absoluto): «{}»",
            caminho.display()
        ))
    }
}

/// Converte a resposta do diálogo num pedido. Não toca em arquivo.
pub(crate) fn pedido_da_resposta(mapa: &HashMap<String, DialogValue>) -> Result<Pedido, String> {
    let indice = match mapa.get("acao") {
        Some(DialogValue::Choice { index, .. }) => *index,
        _ => return Err("ação inválida".to_owned()),
    };
    match indice {
        0 => caminho_do_campo(mapa, "importar")
            .ok_or_else(|| "escolha o arquivo para importar".to_owned())
            .and_then(caminho_completo)
            .map(Pedido::Importar),
        1 => caminho_do_campo(mapa, "exportar")
            .ok_or_else(|| "escolha o arquivo para exportar".to_owned())
            .and_then(caminho_completo)
            .map(Pedido::Exportar),
        2 => Ok(Pedido::Mostrar),
        _ => Err("ação inválida".to_owned()),
    }
}

/// `true` se o desenho tem o XRecord `registro` no dicionário `TRSUL_CIVIL`.
pub(crate) fn tem_registro(host: &dyn HostApi, registro: &str) -> bool {
    match host.list_xrecords(DICIONARIO) {
        Ok(nomes) => nomes.iter().any(|n| n.eq_ignore_ascii_case(registro)),
        Err(_) => false,
    }
}

/// `true` se o desenho tem o XRecord do projeto. Sem o dicionário, ou com erro de leitura, é `false`.
pub(crate) fn tem_projeto(host: &dyn HostApi) -> bool {
    tem_registro(host, NOME)
}

/// `true` se o desenho tem objetos nativos do Civil 3D (classes `AECC*`).
pub(crate) fn tem_aecc(host: &dyn HostApi) -> bool {
    host.document()
        .entities()
        .any(|e| matches!(e, EntityType::Extended(x) if x.class_name().starts_with("AECC")))
}

/// Texto inicial do projeto quando o desenho ainda não tem `TRSUL_CIVIL/PROJETO`, conforme as
/// superfícies TIN nativas do desenho (ex.: DWG do Civil 3D):
/// - nenhuma: devolve só o cabeçalho e não avisa nada;
/// - mais de uma: devolve o cabeçalho sem `fonte` e avisa para rodar `TRS_USARDESENHO`;
/// - uma: pré-configura `fonte = desenho` e o terreno, com eixo e perfil só quando únicos, e avisa
///   o que foi escolhido, para o uso seguir sem `TRS_USARDESENHO` antes.
pub(crate) fn base_inicial_do_desenho(host: &mut dyn HostApi, comando: &str) -> String {
    let objs = crate::leitura_nativa::listar_objetos_nativos(host.document());
    let terreno = match objs.superficies.as_slice() {
        [] => return crate::projeto_texto::CABECALHO.to_owned(),
        [unica] => unica.as_str(),
        varias => {
            host.push_info(&format!(
                "aviso: {comando}: o desenho tem {} superfícies; rode TRS_USARDESENHO para escolher o terreno",
                varias.len()
            ));
            return crate::projeto_texto::CABECALHO.to_owned();
        }
    };
    let mut mudancas: Vec<(&str, Option<&str>)> = vec![
        ("fonte", Some("desenho")),
        ("superficie.terreno", Some(terreno)),
    ];
    let mut eixo_escolhido: Option<&str> = None;
    let mut perfil_escolhido: Option<&str> = None;
    if let [(nome_eixo, handle_eixo)] = objs.eixos.as_slice() {
        mudancas.push(("eixo", Some(nome_eixo.as_str())));
        eixo_escolhido = Some(nome_eixo.as_str());
        let perfis_do_eixo: Vec<&str> = objs
            .perfis
            .iter()
            .filter(|(_, h)| *h == Some(*handle_eixo))
            .map(|(n, _)| n.as_str())
            .collect();
        if let [nome_perfil] = perfis_do_eixo.as_slice() {
            mudancas.push(("perfil", Some(*nome_perfil)));
            perfil_escolhido = Some(*nome_perfil);
        }
    }
    let texto = crate::projeto_texto::definir(crate::projeto_texto::CABECALHO, &mudancas);
    host.push_info(&format!(
        "aviso: {comando}: fonte = desenho automática (terreno «{terreno}», eixo «{}», perfil «{}»)",
        eixo_escolhido.unwrap_or("—"),
        perfil_escolhido.unwrap_or("—")
    ));
    texto
}

/// Executa o pedido guardado pela janela. Nunca entra em pânico; erros vão para `push_error`.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match PENDENTE.lock() {
        Ok(mut guarda) => guarda.take(),
        Err(_) => {
            host.push_error("TRS_PROJETO: estado interno envenenado; repita o comando");
            return;
        }
    };
    match pendente {
        None => host.push_error("TRS_PROJETO_EXECUTAR é interno; use TRS_PROJETO"),
        Some((inicio, _)) if vencido(inicio, Instant::now()) => {
            host.push_error("o pedido de TRS_PROJETO venceu; rode TRS_PROJETO de novo")
        }
        Some((_, Err(motivo))) => host.push_error(&format!("TRS_PROJETO: {motivo}")),
        Some((_, Ok(Pedido::Importar(caminho)))) => importar(host, &caminho),
        Some((_, Ok(Pedido::Exportar(caminho)))) => exportar(host, &caminho),
        Some((_, Ok(Pedido::Mostrar))) => mostrar(host),
    }
}

/// Importa o `projeto.txt`: lê, valida, confere o desenho e grava o XRecord num grupo de desfazer.
fn importar(host: &mut dyn HostApi, caminho: &Path) {
    let bruto = match std::fs::read(caminho) {
        Ok(bytes) => bytes,
        Err(e) => {
            host.push_error(&format!(
                "TRS_PROJETO: não foi possível ler «{}»: {e}",
                caminho.display()
            ));
            return;
        }
    };
    let bruto = match String::from_utf8(bruto) {
        Ok(texto) => texto,
        Err(_) => {
            host.push_error(&format!(
                "TRS_PROJETO: o arquivo «{}» não é texto UTF-8",
                caminho.display()
            ));
            return;
        }
    };
    let texto = projeto_dwg::normalizar(&bruto);

    // Nada é gravado antes de o projeto ser válido.
    let projeto = match Projeto::ler(&texto, Path::new("")) {
        Ok(projeto) => projeto,
        Err(e) => {
            host.push_error(&format!("TRS_PROJETO: projeto.txt inválido: {e}"));
            return;
        }
    };
    for aviso in &projeto.avisos {
        host.push_info(&format!("aviso: {aviso}"));
    }
    if projeto.landxml.is_relative() {
        host.push_info(&format!(
            "aviso: o caminho do LandXML «{}» é relativo; dentro do desenho ele vale a partir da pasta do DWG",
            projeto.landxml.display()
        ));
    }

    // Avisa quando o DWG contém objetos do Civil 3D, mas permite gravar o projeto TRSul diretamente.
    if !tem_projeto(host) && tem_aecc(host) {
        host.push_info(
            "aviso: TRS_PROJETO: desenho com objetos do Civil 3D (AECC); projeto TRSul será \
             gravado em TRSUL_CIVIL sem alterar os objetos AECC.",
        );
    }

    if let Err(e) = projeto_dwg::texto_para_entradas(&texto) {
        host.push_error(&format!("TRS_PROJETO: {e}"));
        return;
    }
    let linhas = texto.lines().count();

    let existe = tem_projeto(host);
    // Não rebaixar um projeto gravado por um plugin mais novo.
    if existe
        && let Ok(atuais) = host.read_xrecord(DICIONARIO, NOME)
        && let Some(versao) = projeto_dwg::esquema_mais_novo(&atuais)
    {
        host.push_error(&format!(
            "TRS_PROJETO: o projeto do desenho está no esquema {versao}, mais novo que o deste \
             plugin (esquema {}); atualize o plugin antes de importar",
            projeto_dwg::VERSAO_ESQUEMA
        ));
        return;
    }
    host.begin_undo_group(ROTULO_IMPORTAR);
    let resultado = gravar_texto(host, &texto);
    host.end_undo_group();

    match resultado {
        Ok(_) => {
            host.set_dirty();
            host.push_info(&format!(
                "Projeto importado para o desenho ({linhas} linhas). Salve o desenho para guardá-lo."
            ));
        }
        Err(e) => host.push_error(&format!(
            "TRS_PROJETO: não foi possível gravar o projeto no desenho: {e}"
        )),
    }
}

/// Texto de um registro XRecord (`PROJETO` ou `ACESSO_NN`) guardado no desenho.
pub(crate) fn texto_do_registro(
    host: &dyn HostApi,
    registro: &str,
) -> Result<Option<String>, String> {
    if !tem_registro(host, registro) {
        return Ok(None);
    }
    let entradas = host
        .read_xrecord(DICIONARIO, registro)
        .map_err(|e| format!("não foi possível ler o registro {registro} do desenho: {e}"))?;
    projeto_dwg::entradas_para_texto(&entradas)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// Texto do projeto guardado no desenho: `Ok(None)` se o desenho não tem projeto; `Err` se a leitura
/// falha ou o registro está num formato que este plugin não lê.
pub(crate) fn texto_do_desenho(host: &dyn HostApi) -> Result<Option<String>, String> {
    texto_do_registro(host, NOME)
}

/// Grava `texto` em `registro` (`PROJETO` ou `ACESSO_NN`): atualiza se já existe, senão cria.
/// Devolve o número de linhas. NÃO abre grupo de desfazer (quem chama abre).
pub(crate) fn gravar_registro(
    host: &mut dyn HostApi,
    registro: &str,
    texto: &str,
) -> Result<usize, String> {
    let entradas = projeto_dwg::texto_para_entradas(texto).map_err(|e| e.to_string())?;
    let linhas = texto.lines().count();
    if tem_registro(host, registro) {
        host.update_xrecord(DICIONARIO, registro, entradas)?;
    } else {
        host.create_xrecord(DICIONARIO, registro, entradas)?;
    }
    Ok(linhas)
}

/// Grava `texto` como o XRecord do projeto: atualiza se o desenho já tem projeto, senão cria.
/// Devolve o número de linhas. NÃO abre grupo de desfazer (quem chama abre).
pub(crate) fn gravar_texto(host: &mut dyn HostApi, texto: &str) -> Result<usize, String> {
    gravar_registro(host, NOME, texto)
}

/// Texto do projeto guardado no desenho, ou o motivo de não haver (sem projeto ou leitura falha).
fn projeto_do_desenho(host: &dyn HostApi) -> Result<String, String> {
    texto_do_desenho(host)?.ok_or_else(|| SEM_PROJETO.to_owned())
}

/// Grava o projeto do desenho no caminho (sobrescreve).
fn exportar(host: &mut dyn HostApi, caminho: &Path) {
    let texto = match projeto_do_desenho(host) {
        Ok(texto) => texto,
        Err(motivo) => {
            host.push_error(&format!("TRS_PROJETO: {motivo}"));
            return;
        }
    };
    if let Err(e) = std::fs::write(caminho, texto) {
        host.push_error(&format!(
            "TRS_PROJETO: não foi possível gravar «{}»: {e}",
            caminho.display()
        ));
        return;
    }
    host.push_info(&format!("Projeto exportado para «{}».", caminho.display()));
}

/// Mostra o projeto do desenho: um aviso por linha útil (sem vazias e sem comentários `#`).
fn mostrar(host: &mut dyn HostApi) {
    let texto = match projeto_do_desenho(host) {
        Ok(texto) => texto,
        Err(motivo) => {
            host.push_error(&format!("TRS_PROJETO: {motivo}"));
            return;
        }
    };
    host.push_info("Projeto TRSul do desenho (esquema 1):");
    for linha in texto.split('\n') {
        let util = linha.trim();
        if util.is_empty() || util.starts_with('#') {
            continue;
        }
        host.push_info(util);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::projeto_texto::{CABECALHO, valor};
    use crate::teste_host::FakeHost;
    use ocs_plugin_api::host::Handle;
    use ocs_plugin_api::host::document::classes::civil::create::{
        add_alignment, add_profile, add_tin_surface_from_triangles,
    };
    use ocs_plugin_api::host::document::types::{Vector2, Vector3};

    fn tin(h: &mut FakeHost, nome: &str) -> Handle {
        let vertices = [
            Vector3::new(0.0, -50.0, 0.0),
            Vector3::new(100.0, -50.0, 0.0),
            Vector3::new(100.0, 50.0, 0.0),
            Vector3::new(0.0, 50.0, 0.0),
        ];
        add_tin_surface_from_triangles(
            &mut h.doc,
            nome,
            &vertices,
            &[[0, 1, 2], [0, 2, 3]],
            &[false, false],
            None,
        )
        .unwrap()
    }

    fn eixo(h: &mut FakeHost, nome: &str) -> Handle {
        add_alignment(
            &mut h.doc,
            nome,
            &[Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)],
            None,
        )
        .unwrap()
    }

    fn perfil(h: &mut FakeHost, eixo_h: Handle, nome: &str) {
        add_profile(
            &mut h.doc,
            eixo_h,
            nome,
            &[Vector2::new(0.0, 2.0), Vector2::new(100.0, 2.0)],
            &[],
            None,
        )
        .unwrap();
    }

    #[test]
    fn base_sem_superficie() {
        let mut h = FakeHost::default();
        let texto = base_inicial_do_desenho(&mut h, "TRS_X");
        assert_eq!(texto, CABECALHO);
        assert!(h.infos.is_empty(), "{:?}", h.infos);
    }

    #[test]
    fn base_uma_superficie_sem_eixo() {
        let mut h = FakeHost::default();
        tin(&mut h, "Terreno");
        let texto = base_inicial_do_desenho(&mut h, "TRS_X");
        assert_eq!(valor(&texto, "fonte").as_deref(), Some("desenho"));
        assert_eq!(
            valor(&texto, "superficie.terreno").as_deref(),
            Some("Terreno")
        );
        assert_eq!(valor(&texto, "eixo"), None);
        assert_eq!(
            h.infos,
            vec![
                "aviso: TRS_X: fonte = desenho automática (terreno «Terreno», eixo «—», perfil «—»)"
            ]
        );
    }

    #[test]
    fn base_uma_superficie_eixo_e_perfil_unicos() {
        let mut h = FakeHost::default();
        tin(&mut h, "Terreno");
        let eixo_h = eixo(&mut h, "Eixo");
        perfil(&mut h, eixo_h, "GreideA");
        let texto = base_inicial_do_desenho(&mut h, "TRS_X");
        assert_eq!(valor(&texto, "eixo").as_deref(), Some("Eixo"));
        assert_eq!(valor(&texto, "perfil").as_deref(), Some("GreideA"));
        assert_eq!(
            h.infos,
            vec![
                "aviso: TRS_X: fonte = desenho automática (terreno «Terreno», eixo «Eixo», perfil «GreideA»)"
            ]
        );
    }

    #[test]
    fn base_eixo_com_dois_perfis() {
        let mut h = FakeHost::default();
        tin(&mut h, "Terreno");
        let eixo_h = eixo(&mut h, "Eixo");
        perfil(&mut h, eixo_h, "GreideA");
        perfil(&mut h, eixo_h, "GreideB");
        let texto = base_inicial_do_desenho(&mut h, "TRS_X");
        assert_eq!(valor(&texto, "eixo").as_deref(), Some("Eixo"));
        assert_eq!(valor(&texto, "perfil"), None);
    }

    #[test]
    fn base_perfil_de_outro_objeto_nao_conta() {
        let mut h = FakeHost::default();
        tin(&mut h, "Terreno");
        let eixo_h = eixo(&mut h, "Eixo");
        perfil(&mut h, eixo_h, "GreideA");
        // Eixo sem nome (só espaços): não entra na lista de eixos, então o perfil dele não conta.
        let sem_nome_h = eixo(&mut h, "   ");
        perfil(&mut h, sem_nome_h, "Solto");
        let texto = base_inicial_do_desenho(&mut h, "TRS_X");
        assert_eq!(valor(&texto, "perfil").as_deref(), Some("GreideA"));
    }

    #[test]
    fn base_dois_eixos() {
        let mut h = FakeHost::default();
        tin(&mut h, "Terreno");
        let _ = eixo(&mut h, "Eixo 1");
        let _ = eixo(&mut h, "Eixo 2");
        let texto = base_inicial_do_desenho(&mut h, "TRS_X");
        assert_eq!(valor(&texto, "eixo"), None);
        assert_eq!(valor(&texto, "perfil"), None);
    }

    #[test]
    fn base_duas_superficies() {
        let mut h = FakeHost::default();
        tin(&mut h, "FUNDO");
        tin(&mut h, "TERRENO");
        let texto = base_inicial_do_desenho(&mut h, "TRS_X");
        assert_eq!(texto, CABECALHO);
        assert_eq!(
            h.infos,
            vec![
                "aviso: TRS_X: o desenho tem 2 superfícies; rode TRS_USARDESENHO para escolher o terreno"
            ]
        );
    }

    fn mapa(pares: &[(&str, DialogValue)]) -> HashMap<String, DialogValue> {
        pares
            .iter()
            .map(|(id, valor)| ((*id).to_owned(), valor.clone()))
            .collect()
    }

    fn escolha(index: usize) -> (&'static str, DialogValue) {
        (
            "acao",
            DialogValue::Choice {
                index,
                text: String::new(),
            },
        )
    }

    #[test]
    fn importar_com_arquivo_escolhido() {
        let m = mapa(&[
            escolha(0),
            ("importar", DialogValue::FilePath("/x/y.txt".into())),
        ]);
        assert_eq!(
            pedido_da_resposta(&m),
            Ok(Pedido::Importar(PathBuf::from("/x/y.txt")))
        );
    }

    #[test]
    fn exportar_com_texto_aparado() {
        let m = mapa(&[
            escolha(1),
            ("exportar", DialogValue::Text("  /x/y.txt ".into())),
        ]);
        assert_eq!(
            pedido_da_resposta(&m),
            Ok(Pedido::Exportar(PathBuf::from("/x/y.txt")))
        );
    }

    #[test]
    fn mostrar_ignora_caminhos_vazios() {
        let m = mapa(&[
            escolha(2),
            ("importar", DialogValue::Text(String::new())),
            ("exportar", DialogValue::Text(String::new())),
        ]);
        assert_eq!(pedido_da_resposta(&m), Ok(Pedido::Mostrar));
    }

    #[test]
    fn importar_sem_caminho_pede_o_arquivo() {
        let m = mapa(&[escolha(0), ("importar", DialogValue::Text("   ".into()))]);
        assert_eq!(
            pedido_da_resposta(&m),
            Err("escolha o arquivo para importar".to_owned())
        );
    }

    #[test]
    fn caminho_relativo_e_recusado() {
        let m = mapa(&[
            escolha(1),
            ("exportar", DialogValue::Text("saida.txt".into())),
        ]);
        assert_eq!(
            pedido_da_resposta(&m),
            Err("use um caminho completo (absoluto): «saida.txt»".to_owned())
        );
    }

    #[test]
    fn pedido_vence_depois_de_dez_segundos() {
        let inicio = Instant::now();
        assert!(!vencido(inicio, inicio + Duration::from_secs(9)));
        assert!(vencido(inicio, inicio + Duration::from_secs(11)));
    }

    #[test]
    fn acao_fora_do_intervalo_ou_ausente_e_invalida() {
        let m = mapa(&[escolha(3)]);
        assert_eq!(pedido_da_resposta(&m), Err("ação inválida".to_owned()));
        let vazio = mapa(&[]);
        assert_eq!(pedido_da_resposta(&vazio), Err("ação inválida".to_owned()));
    }
}

//! Seção-tipo do canal (passo 4B, B4 e C3): campos da janela ↔ chaves do `projeto.txt`.
//!
//! A parte pura (`padroes` e `mudancas`) não usa `HostApi`. A janela (`TRS_SECAOTIPO`) guarda os
//! valores e manda rodar o comando interno `TRS_SECAOTIPO_EXECUTAR`, que grava no projeto do
//! desenho com o texto como está (só `trim`); quem valida é o `conferir_rascunho` (D9).

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Instant;

use civil_cli::projeto::{Projeto, conferir_rascunho};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand};

use crate::importar_landxml::{Guarda, avisar_aecc, guardar, tirar};
use crate::projeto::{gravar_texto, texto_do_desenho, vencido};
use crate::projeto_texto::{definir, valor};

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_SECAOTIPO";
/// Comando interno que grava a seção-tipo.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_SECAOTIPO_EXECUTAR";

/// Nome do grupo de desfazer da seção-tipo.
const ROTULO_DESFAZER: &str = "TRSul: seção-tipo";

/// Campos dos dois lados: (chave sem o lado, rótulo). O id do campo é `esq.<chave>` ou `dir.<chave>`.
pub(crate) const CAMPOS_DOS_LADOS: [(&str, &str); 8] = [
    ("talude_solo", "Talude em solo (H por V)"),
    ("talude_rocha", "Talude em rocha (H por V)"),
    ("talude_aterro", "Talude de aterro (H por V)"),
    (
        "berma_solo_altura",
        "Bermas em solo: altura entre bermas (m)",
    ),
    ("berma_solo_largura", "Bermas em solo: largura (m)"),
    (
        "berma_rocha_altura",
        "Bermas em rocha: altura entre bermas (m)",
    ),
    ("berma_rocha_largura", "Bermas em rocha: largura (m)"),
    ("largura_transicao", "Berma no topo da rocha: largura (m)"),
];

/// Campos de lado que são obrigatórios, na ordem em que a mensagem de falta os cita (solo, aterro e,
/// com rocha, rocha).
const OBRIGATORIOS_DO_LADO: [&str; 3] = ["talude_solo", "talude_aterro", "talude_rocha"];

/// Rótulo da largura do fundo, o mesmo na seção-tipo e na janela do `TRS_CANALCOMPLETO`.
pub(crate) const ROTULO_LARGURA_FUNDO: &str = "Largura do fundo (m)";

/// Campos gerais: (id, rótulo, chave do projeto).
const CAMPOS_GERAIS: [(&str, &str, &str); 2] = [
    (
        "geral.largura_fundo",
        ROTULO_LARGURA_FUNDO,
        "secao.largura_fundo",
    ),
    (
        "geral.faixa_busca",
        "Faixa de busca do talude (m, vazio = 200)",
        "secao.faixa_busca",
    ),
];

/// Campos de revestimento: (id, rótulo, chave do projeto).
pub(crate) const CAMPOS_REVESTIMENTO: [(&str, &str, &str); 4] = [
    (
        "rev.espessura_fundo",
        "Espessura no fundo (m)",
        "revestimento.espessura_fundo",
    ),
    (
        "rev.espessura_taludes",
        "Espessura nos taludes e bermas (m)",
        "revestimento.espessura_taludes",
    ),
    (
        "rev.altura",
        "Altura revestida, do fundo (m)",
        "revestimento.altura",
    ),
    ("rev.material", "Material", "revestimento.material"),
];

/// Valores atuais da janela, por id (`esq.talude_solo`, `geral.largura_fundo`, ...).
pub(crate) type Campos = BTreeMap<String, String>;

/// Valor atual de cada campo no texto do projeto. Por lado: `secao.<lado>.<x>` e, se faltar,
/// `secao.<x>`. Ausente vira texto vazio.
pub(crate) fn padroes(texto: &str) -> Campos {
    let mut campos = BTreeMap::new();
    for (lado, nome) in [("esq", "esquerdo"), ("dir", "direito")] {
        for (x, _) in CAMPOS_DOS_LADOS {
            let v = valor(texto, &format!("secao.{nome}.{x}"))
                .or_else(|| valor(texto, &format!("secao.{x}")))
                .unwrap_or_default();
            campos.insert(format!("{lado}.{x}"), v);
        }
    }
    for (id, _, chave) in CAMPOS_GERAIS.iter().chain(CAMPOS_REVESTIMENTO.iter()) {
        campos.insert((*id).to_owned(), valor(texto, chave).unwrap_or_default());
    }
    campos
}

/// Campo obrigatório vazio: a mensagem, sem caminho.
fn falta(rotulo: &str, lado: Option<&str>) -> String {
    match lado {
        None => format!("preencha «{rotulo}»"),
        Some(l) => format!("preencha «{rotulo}» do lado {l}"),
    }
}

/// Lê o valor (aparado) de um id; ausente é vazio.
fn lido<'a>(campos: &'a Campos, id: &str) -> &'a str {
    campos.get(id).map_or("", |v| v.trim())
}

/// Mudanças no projeto a partir dos campos. Obrigatórios (largura do fundo; talude de solo e de
/// aterro por lado; talude de rocha por lado só com `tem_rocha`) primeiro; depois a validação de
/// caractere de controle; depois as mudanças (gerais, lados, revestimento).
pub(crate) fn mudancas(
    campos: &Campos,
    tem_rocha: bool,
) -> Result<Vec<(String, Option<String>)>, String> {
    let (largura_id, largura_rotulo, largura_chave) = CAMPOS_GERAIS[0];
    if lido(campos, largura_id).is_empty() {
        return Err(falta(largura_rotulo, None));
    }
    for (lado_id, lado_nome) in [("esq", "esquerdo"), ("dir", "direito")] {
        for x in OBRIGATORIOS_DO_LADO {
            if x == "talude_rocha" && !tem_rocha {
                continue;
            }
            if lido(campos, &format!("{lado_id}.{x}")).is_empty() {
                let rotulo = CAMPOS_DOS_LADOS
                    .iter()
                    .find(|(c, _)| *c == x)
                    .map_or(x, |(_, r)| *r);
                return Err(falta(rotulo, Some(lado_nome)));
            }
        }
    }
    let mut ids: Vec<(String, &str)> = Vec::new();
    for (id, rotulo, _) in CAMPOS_GERAIS.iter().chain(CAMPOS_REVESTIMENTO.iter()) {
        ids.push(((*id).to_owned(), *rotulo));
    }
    for lado in ["esq", "dir"] {
        for (x, rotulo) in CAMPOS_DOS_LADOS {
            ids.push((format!("{lado}.{x}"), rotulo));
        }
    }
    for (id, rotulo) in &ids {
        if lido(campos, id).chars().any(char::is_control) {
            return Err(format!("o campo «{rotulo}» tem caractere inválido"));
        }
    }
    let valor_de = |id: &str| -> Option<String> {
        let v = lido(campos, id);
        (!v.is_empty()).then(|| v.to_owned())
    };
    let mut saida: Vec<(String, Option<String>)> = Vec::new();
    saida.push((largura_chave.to_owned(), valor_de(largura_id)));
    for (id, _, chave) in CAMPOS_GERAIS.iter().skip(1) {
        saida.push(((*chave).to_owned(), valor_de(id)));
    }
    for (x, _) in CAMPOS_DOS_LADOS {
        let e = lido(campos, &format!("esq.{x}")).to_owned();
        let d = lido(campos, &format!("dir.{x}")).to_owned();
        let chave_e = format!("secao.esquerdo.{x}");
        let chave_d = format!("secao.direito.{x}");
        let geral = format!("secao.{x}");
        if e == d {
            if e.is_empty() {
                saida.push((geral, None));
            } else {
                saida.push((geral, Some(e)));
            }
            saida.push((chave_e, None));
            saida.push((chave_d, None));
        } else {
            saida.push((geral, None));
            saida.push((chave_e, (!e.is_empty()).then_some(e)));
            saida.push((chave_d, (!d.is_empty()).then_some(d)));
        }
    }
    for (id, _, chave) in CAMPOS_REVESTIMENTO {
        saida.push((chave.to_owned(), valor_de(id)));
    }
    Ok(saida)
}

/// Janela `TRS_SECAOTIPO`: quatro grupos de campos de texto com os valores atuais.
#[derive(Debug)]
pub(crate) struct JanelaSecao {
    /// Valores atuais do projeto (padrões da janela).
    pub padroes: Campos,
}

fn campo(id: &str, rotulo: &str, padrao: &str) -> DialogControl {
    DialogControl::Text {
        id: id.into(),
        label: rotulo.into(),
        default: padrao.into(),
    }
}

fn grupo(id: &str, titulo: &str, controles: Vec<DialogControl>) -> DialogRow {
    DialogRow::single(DialogControl::Fields {
        id: id.into(),
        title: Some(titulo.into()),
        controls: controles,
        collapsed: false,
    })
}

impl InteractiveCommand for JanelaSecao {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let p = &self.padroes;
        let val = |id: &str| p.get(id).cloned().unwrap_or_default();
        let mut lados_esq = Vec::new();
        let mut lados_dir = Vec::new();
        for (x, rotulo) in CAMPOS_DOS_LADOS {
            lados_esq.push(campo(
                &format!("esq.{x}"),
                rotulo,
                &val(&format!("esq.{x}")),
            ));
            lados_dir.push(campo(
                &format!("dir.{x}"),
                rotulo,
                &val(&format!("dir.{x}")),
            ));
        }
        let fundo: Vec<DialogControl> = CAMPOS_GERAIS
            .iter()
            .map(|(id, rotulo, _)| campo(id, rotulo, &val(id)))
            .collect();
        let revestimento: Vec<DialogControl> = CAMPOS_REVESTIMENTO
            .iter()
            .map(|(id, rotulo, _)| campo(id, rotulo, &val(id)))
            .collect();
        Some(
            DialogDef::new("TRSul: seção-tipo do canal")
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "Parâmetros da face acabada. Talude = H por V (1,5 = 1,5H:1V; 0 = \
                           vertical). Vírgula ou ponto decimal. Campo vazio: sem valor (bermas e \
                           transição desligadas, faixa de busca 200 m, sem revestimento)."
                        .into(),
                    align_h: None,
                }))
                .with_row(grupo("fundo", "Fundo", fundo))
                .with_row(grupo("esquerdo", "Lado esquerdo", lados_esq))
                .with_row(grupo("direito", "Lado direito", lados_dir))
                .with_row(grupo(
                    "revestimento",
                    "Revestimento (tudo vazio = sem revestimento)",
                    revestimento,
                )),
        )
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                guardar(&PENDENTE_SECAO, Ok(achatar(&mapa)));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Os textos da resposta, num mapa só por id. Campos dentro de `Fields` entram pelo id deles.
fn achatar(mapa: &HashMap<String, DialogValue>) -> Campos {
    let mut campos = BTreeMap::new();
    for (id, valor) in mapa {
        match valor {
            DialogValue::Text(s) => {
                campos.insert(id.clone(), s.clone());
            }
            DialogValue::Fields(interno) => {
                for (id2, v2) in interno {
                    if let DialogValue::Text(s) = v2 {
                        campos.insert(id2.clone(), s.clone());
                    }
                }
            }
            _ => {}
        }
    }
    campos
}

/// Pedido da janela, com o instante em que foi guardado.
static PENDENTE_SECAO: Guarda<Campos> = Mutex::new(None);

/// Comando `TRS_SECAOTIPO`: recusa AECC, lê o projeto e abre a janela com os valores atuais.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    avisar_aecc(host, COMANDO);
    let texto = match texto_do_desenho(host) {
        Ok(t) => t.unwrap_or_default(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    host.start_interactive(Box::new(JanelaSecao {
        padroes: padroes(&texto),
    }));
}

/// Comando interno `TRS_SECAOTIPO_EXECUTAR`: valida, grava num grupo de desfazer e avisa.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_SECAO) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let campos = match pendente {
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
        Some((_, Ok(campos))) => campos,
    };
    avisar_aecc(host, COMANDO);
    let existente = match texto_do_desenho(host) {
        Ok(t) => t,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let base = existente.unwrap_or_else(|| crate::projeto::base_inicial_do_desenho(host, COMANDO));
    let tem_rocha = valor(&base, "superficie.rocha").is_some();
    let mudancas = match mudancas(&campos, tem_rocha) {
        Ok(m) => m,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let pares: Vec<(&str, Option<&str>)> = mudancas
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_deref()))
        .collect();
    let texto = definir(&base, &pares);
    let avisos = match conferir_rascunho(&texto) {
        Ok(avisos) => avisos,
        Err(erro) => {
            host.push_error(&format!("{COMANDO}: seção-tipo inválida: {erro}"));
            return;
        }
    };
    host.begin_undo_group(ROTULO_DESFAZER);
    let gravado = gravar_texto(host, &texto);
    host.end_undo_group();
    if let Err(motivo) = gravado {
        host.push_error(&format!(
            "{COMANDO}: não foi possível gravar a seção-tipo no desenho: {motivo}"
        ));
        return;
    }
    host.set_dirty();
    host.push_info("Seção-tipo gravada no projeto do desenho. Salve o desenho para guardar.");
    for aviso in avisos {
        host.push_info(&format!("aviso: {aviso}"));
    }
    if let Err(erro) = Projeto::ler(&texto, std::path::Path::new("")) {
        host.push_info(&format!("aviso: projeto ainda incompleto: {erro}"));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;

    const EXEMPLO: &str = include_str!("../../civil_cli/exemplos/projeto-exemplo.txt");

    fn campos_do_exemplo() -> Campos {
        padroes(EXEMPLO)
    }

    fn aplica(texto: &str, mudancas: &[(String, Option<String>)]) -> String {
        let pares: Vec<(&str, Option<&str>)> = mudancas
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_deref()))
            .collect();
        definir(texto, &pares)
    }

    #[test]
    fn padroes_do_exemplo() {
        let c = campos_do_exemplo();
        assert_eq!(c["esq.talude_solo"], "1,5");
        assert_eq!(c["dir.talude_solo"], "2");
        assert_eq!(c["geral.faixa_busca"], "100");
        assert_eq!(c["rev.material"], "concreto projetado");
        assert_eq!(c["esq.largura_transicao"], "1,5");
    }

    #[test]
    fn mudancas_do_padrao_reproduzem_o_projeto_do_exemplo() {
        let m = mudancas(&campos_do_exemplo(), true).unwrap();
        let novo = aplica(EXEMPLO, &m);
        let antes = Projeto::ler(EXEMPLO, std::path::Path::new("")).unwrap();
        let depois = Projeto::ler(&novo, std::path::Path::new("")).unwrap();
        assert_eq!(
            format!("{:?}", antes.esquerdo),
            format!("{:?}", depois.esquerdo)
        );
        assert_eq!(
            format!("{:?}", antes.direito),
            format!("{:?}", depois.direito)
        );
        assert!((antes.largura_fundo - depois.largura_fundo).abs() < 1e-9);
        assert!((antes.faixa_busca - depois.faixa_busca).abs() < 1e-9);
        assert_eq!(
            format!("{:?}", antes.revestimento),
            format!("{:?}", depois.revestimento)
        );
    }

    #[test]
    fn lados_iguais_gravam_a_chave_geral() {
        let mut c = campos_do_exemplo();
        c.insert("dir.talude_solo".into(), "1,5".into());
        let m = mudancas(&c, false).unwrap();
        assert!(m.contains(&("secao.talude_solo".to_owned(), Some("1,5".to_owned()))));
        assert!(m.contains(&("secao.esquerdo.talude_solo".to_owned(), None)));
        assert!(m.contains(&("secao.direito.talude_solo".to_owned(), None)));
    }

    #[test]
    fn lados_diferentes_gravam_os_dois_de_lado_e_apagam_o_geral() {
        let m = mudancas(&campos_do_exemplo(), true).unwrap();
        assert!(m.contains(&("secao.talude_solo".to_owned(), None)));
        assert!(m.contains(&(
            "secao.esquerdo.talude_solo".to_owned(),
            Some("1,5".to_owned())
        )));
        assert!(m.contains(&("secao.direito.talude_solo".to_owned(), Some("2".to_owned()))));
    }

    #[test]
    fn campo_opcional_vazio_nos_dois_lados_so_apaga() {
        let mut c = campos_do_exemplo();
        c.insert("esq.berma_solo_altura".into(), String::new());
        c.insert("dir.berma_solo_altura".into(), String::new());
        let m = mudancas(&c, false).unwrap();
        assert!(m.contains(&("secao.berma_solo_altura".to_owned(), None)));
        assert!(
            m.iter()
                .filter(|(k, _)| k.contains("berma_solo_altura"))
                .all(|(_, v)| v.is_none())
        );
    }

    #[test]
    fn obrigatorio_vazio_tem_a_mensagem_exata() {
        let mut c = campos_do_exemplo();
        c.insert("geral.largura_fundo".into(), "  ".into());
        assert_eq!(
            mudancas(&c, false).unwrap_err(),
            "preencha «Largura do fundo (m)»"
        );
        let mut d = campos_do_exemplo();
        d.insert("dir.talude_aterro".into(), String::new());
        assert_eq!(
            mudancas(&d, false).unwrap_err(),
            "preencha «Talude de aterro (H por V)» do lado direito"
        );
        let mut e = campos_do_exemplo();
        e.insert("esq.talude_rocha".into(), String::new());
        assert!(mudancas(&e, false).is_ok());
        assert_eq!(
            mudancas(&e, true).unwrap_err(),
            "preencha «Talude em rocha (H por V)» do lado esquerdo"
        );
    }

    #[test]
    fn obrigatorio_de_aterro_vem_antes_do_de_rocha() {
        let mut c = campos_do_exemplo();
        c.insert("esq.talude_aterro".into(), String::new());
        c.insert("esq.talude_rocha".into(), String::new());
        assert_eq!(
            mudancas(&c, true).unwrap_err(),
            "preencha «Talude de aterro (H por V)» do lado esquerdo"
        );
    }

    #[test]
    fn lado_vazio_com_o_outro_preenchido_apaga_a_chave_de_lado() {
        let texto = format!(
            "{EXEMPLO}\nsecao.esquerdo.berma_solo_altura = 4\nsecao.direito.berma_solo_altura = 6\n\
             secao.esquerdo.berma_solo_largura = 2\nsecao.direito.berma_solo_largura = 2\n"
        );
        assert_eq!(padroes(&texto)["esq.berma_solo_altura"], "4");
        assert_eq!(padroes(&texto)["dir.berma_solo_altura"], "6");
        // Os dois lados: o vazio perde a sua chave de lado, e o outro lado fica como estava.
        for (vazio, outro) in [("esquerdo", "direito"), ("direito", "esquerdo")] {
            let prefixo = if vazio == "esquerdo" { "esq" } else { "dir" };
            let mut c = padroes(&texto);
            c.insert(format!("{prefixo}.berma_solo_altura"), String::new());
            c.insert(format!("{prefixo}.berma_solo_largura"), String::new());
            let m = mudancas(&c, true).unwrap();
            let chave_vazia = format!("secao.{vazio}.berma_solo_altura");
            assert!(m.contains(&(chave_vazia.clone(), None)), "{vazio}");
            assert!(m.contains(&("secao.berma_solo_altura".to_owned(), None)));
            let novo = aplica(&texto, &m);
            assert!(
                !novo
                    .lines()
                    .any(|l| l.trim_start().starts_with(&chave_vazia))
            );
            assert!(novo.contains(&format!("secao.{outro}.berma_solo_altura = ")));
        }
    }

    #[test]
    fn caractere_de_controle_e_erro() {
        let mut c = campos_do_exemplo();
        c.insert("geral.largura_fundo".into(), "6\u{7}".into());
        assert_eq!(
            mudancas(&c, false).unwrap_err(),
            "o campo «Largura do fundo (m)» tem caractere inválido"
        );
    }

    #[test]
    fn secao_tipo_dwg_duas_superficies() {
        use crate::teste_host::FakeHost;
        use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
        use ocs_plugin_api::host::document::types::Vector3;

        let mut h = FakeHost::default();
        for nome in ["FUNDO", "TERRENO"] {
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
            .unwrap();
        }
        guardar(&PENDENTE_SECAO, Ok(campos_do_exemplo()));
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let texto = texto_do_desenho(&h).unwrap().unwrap();
        assert_eq!(valor(&texto, "fonte"), None);
        assert!(
            h.infos.contains(
                &"aviso: TRS_SECAOTIPO: o desenho tem 2 superfícies; rode TRS_USARDESENHO para escolher o terreno"
                    .to_owned()
            ),
            "{:?}",
            h.infos
        );
    }
}

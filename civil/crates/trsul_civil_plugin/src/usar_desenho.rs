//! Comando `TRS_USARDESENHO` (Parte 2): lista superfícies, eixos e perfis nativos do próprio
//! desenho e grava a escolha no projeto (`fonte = desenho` e os quatro nomes).
//!
//! Segue o padrão de janela -> `PENDENTE` -> `Dispatch(TRS_USARDESENHO_EXECUTAR)`. Não desenha nada.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use civil_cli::projeto::conferir_rascunho;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand};

use crate::canal::avisos;
use crate::importar_landxml::{Guarda, guardar, tirar};
use crate::leitura_nativa::{ObjetosNativos, listar_objetos_nativos};
use crate::projeto::{gravar_texto, tem_aecc, tem_projeto, texto_do_desenho, vencido};
use crate::projeto_texto::{CABECALHO, definir, valor};

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_USARDESENHO";
/// Comando interno: grava no projeto do desenho.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_USARDESENHO_EXECUTAR";
/// Rótulo do grupo de desfazer.
const ROTULO_DESFAZER: &str = "TRSul: usar desenho";

/// Escolha vinda da janela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EscolhaDesenho {
    pub terreno: String,
    pub rocha: Option<String>,
    pub eixo: String,
    pub perfil: String,
}

/// Opções preparadas para a janela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpcoesDesenho {
    pub superficies: Vec<String>,
    pub rochas: Vec<String>,
    pub eixos: Vec<String>,
    /// Lista de rótulos para o campo `perfil` e o par `(eixo, perfil)` correspondente.
    pub perfis: Vec<(String, String, String)>,
}

static PENDENTE: Guarda<EscolhaDesenho> = Mutex::new(None);

/// Monta as listas da janela a partir dos objetos nativos do desenho.
pub(crate) fn opcoes_do_desenho(objetos: &ObjetosNativos) -> Result<OpcoesDesenho, String> {
    if objetos.superficies.is_empty() {
        return Err("o desenho não tem superfície TIN".to_owned());
    }
    if objetos.eixos.is_empty() {
        return Err("o desenho não tem eixo".to_owned());
    }
    let mut perfis = Vec::new();
    let varios_eixos = objetos.eixos.len() > 1;
    for (nome_perfil, al_h) in &objetos.perfis {
        let Some(h) = al_h else {
            continue;
        };
        if let Some((nome_eixo, _)) = objetos.eixos.iter().find(|(_, eh)| *eh == *h) {
            let rotulo = if varios_eixos {
                format!("{nome_eixo} / {nome_perfil}")
            } else {
                nome_perfil.clone()
            };
            perfis.push((rotulo, nome_eixo.clone(), nome_perfil.clone()));
        }
    }
    if perfis.is_empty() {
        return Err("o desenho não tem perfil de projeto ligado a um eixo".to_owned());
    }

    let mut rochas = Vec::with_capacity(objetos.superficies.len() + 1);
    rochas.push("(sem rocha)".to_owned());
    rochas.extend(objetos.superficies.iter().cloned());

    Ok(OpcoesDesenho {
        superficies: objetos.superficies.clone(),
        rochas,
        eixos: objetos.eixos.iter().map(|(n, _)| n.clone()).collect(),
        perfis,
    })
}

/// Índices padrão `(terreno, rocha, eixo, perfil)` a partir do projeto já salvo no desenho.
pub(crate) fn indices_padrao(
    opcoes: &OpcoesDesenho,
    texto_projeto: Option<&str>,
) -> (usize, usize, usize, usize) {
    let (terreno, rocha, eixo, perfil) = match texto_projeto {
        None => (None, None, None, None),
        Some(t) => (
            valor(t, "superficie.terreno"),
            valor(t, "superficie.rocha"),
            valor(t, "eixo"),
            valor(t, "perfil"),
        ),
    };
    let t_i = terreno
        .as_deref()
        .and_then(|x| opcoes.superficies.iter().position(|s| s == x))
        .unwrap_or(0);
    let r_i = rocha
        .as_deref()
        .and_then(|x| opcoes.superficies.iter().position(|s| s == x))
        .map_or(0, |i| i + 1);
    let e_i = eixo
        .as_deref()
        .and_then(|x| opcoes.eixos.iter().position(|s| s == x))
        .unwrap_or(0);
    let p_i = match (eixo.as_deref(), perfil.as_deref()) {
        (Some(a), Some(p)) => opcoes
            .perfis
            .iter()
            .position(|(_, ex, pf)| ex == a && pf == p)
            .unwrap_or(0),
        _ => 0,
    };
    (t_i, r_i, e_i, p_i)
}

/// Janela do comando `TRS_USARDESENHO`.
#[derive(Debug)]
pub(crate) struct JanelaUsarDesenho {
    pub opcoes: OpcoesDesenho,
    pub padroes: (usize, usize, usize, usize),
}

impl JanelaUsarDesenho {
    fn def(&self) -> DialogDef {
        let (t_i, r_i, e_i, p_i) = self.padroes;
        let perfis_rotulos: Vec<String> = self
            .opcoes
            .perfis
            .iter()
            .map(|(r, _, _)| r.clone())
            .collect();
        DialogDef::new("TRSul: usar objetos do desenho")
            .with_row(DialogRow::single(DialogControl::InfoText {
                text: "Escolha a superfície, o eixo e o perfil nativos deste desenho para o cálculo do canal."
                    .into(),
                align_h: None,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "terreno".into(),
                label: "Terreno".into(),
                options: self.opcoes.superficies.clone(),
                default_index: t_i,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "rocha".into(),
                label: "Rocha".into(),
                options: self.opcoes.rochas.clone(),
                default_index: r_i,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "eixo".into(),
                label: "Eixo".into(),
                options: self.opcoes.eixos.clone(),
                default_index: e_i,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "perfil".into(),
                label: "Perfil".into(),
                options: perfis_rotulos,
                default_index: p_i,
            }))
    }
}

impl InteractiveCommand for JanelaUsarDesenho {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.def())
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                guardar(&PENDENTE, escolha_da_resposta(&mapa, &self.opcoes));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Converte a resposta do diálogo em [`EscolhaDesenho`].
pub(crate) fn escolha_da_resposta(
    mapa: &HashMap<String, DialogValue>,
    opcoes: &OpcoesDesenho,
) -> Result<EscolhaDesenho, String> {
    let pegar = |id: &str, lista: &[String]| -> Result<String, String> {
        let Some(DialogValue::Choice { index, .. }) = mapa.get(id) else {
            return Err(format!("escolha de `{id}` inválida"));
        };
        lista
            .get(*index)
            .cloned()
            .ok_or_else(|| format!("escolha de `{id}` fora da lista"))
    };
    let terreno = pegar("terreno", &opcoes.superficies)?;
    let rocha_sel = pegar("rocha", &opcoes.rochas)?;
    let rocha = (rocha_sel != "(sem rocha)").then_some(rocha_sel);
    let eixo = pegar("eixo", &opcoes.eixos)?;
    let Some(DialogValue::Choice { index: p_idx, .. }) = mapa.get("perfil") else {
        return Err("escolha de `perfil` inválida".to_owned());
    };
    let Some((_, eixo_do_perfil, perfil)) = opcoes.perfis.get(*p_idx) else {
        return Err("escolha de `perfil` fora da lista".to_owned());
    };
    if eixo_do_perfil != &eixo {
        return Err(format!(
            "o perfil «{perfil}» pertence ao eixo «{eixo_do_perfil}», não ao eixo «{eixo}»"
        ));
    }
    Ok(EscolhaDesenho {
        terreno,
        rocha,
        eixo,
        perfil: perfil.clone(),
    })
}

/// Checa se há nomes repetidos na lista de objetos do desenho para os nomes escolhidos.
pub(crate) fn verificar_duplicatas(
    objetos: &ObjetosNativos,
    escolha: &EscolhaDesenho,
) -> Result<(), String> {
    let contar = |it: Vec<&str>, alvo: &str| it.into_iter().filter(|n| *n == alvo).count();
    let sups: Vec<&str> = objetos.superficies.iter().map(String::as_str).collect();
    if contar(sups.clone(), &escolha.terreno) > 1 {
        return Err(format!("dois objetos com o nome «{}»", escolha.terreno));
    }
    if let Some(r) = &escolha.rocha
        && contar(sups, r) > 1
    {
        return Err(format!("dois objetos com o nome «{r}»"));
    }
    let eixos: Vec<&str> = objetos.eixos.iter().map(|(n, _)| n.as_str()).collect();
    if contar(eixos, &escolha.eixo) > 1 {
        return Err(format!("dois objetos com o nome «{}»", escolha.eixo));
    }
    let mut handle_eixo = None;
    for (n, h) in &objetos.eixos {
        if n == &escolha.eixo {
            handle_eixo = Some(*h);
            break;
        }
    }
    let perfis_do_eixo = objetos
        .perfis
        .iter()
        .filter(|(n, h)| n == &escolha.perfil && *h == handle_eixo)
        .count();
    if perfis_do_eixo > 1 {
        return Err(format!("dois objetos com o nome «{}»", escolha.perfil));
    }
    // Verifica também se há nomes repetidos entre perfis no mesmo desenho
    let mut vistos = HashSet::new();
    for (n, h) in &objetos.perfis {
        if *h == handle_eixo && n == &escolha.perfil && !vistos.insert(n.as_str()) {
            return Err(format!("dois objetos com o nome «{n}»"));
        }
    }
    Ok(())
}

/// Primeira etapa: lista os objetos nativos do desenho e abre a janela.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let objetos = listar_objetos_nativos(host.document());
    let opcoes = match opcoes_do_desenho(&objetos) {
        Ok(o) => o,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let atual = match texto_do_desenho(host) {
        Ok(t) => t,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let padroes = indices_padrao(&opcoes, atual.as_deref());
    host.start_interactive(Box::new(JanelaUsarDesenho { opcoes, padroes }));
}

/// Segunda etapa: valida a escolha, atualiza o projeto do desenho no grupo de
/// desfazer e não desenha nada.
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
    let escolha = match pendente {
        None => {
            host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
            return;
        }
        Some((inicio, _)) if vencido(inicio, std::time::Instant::now()) => {
            host.push_error(&format!(
                "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
            ));
            return;
        }
        Some((_, Err(motivo))) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Some((_, Ok(e))) => e,
    };
    executar_com(host, &escolha);
}

/// Lógica testável de gravação do `TRS_USARDESENHO`.
pub(crate) fn executar_com(host: &mut dyn HostApi, escolha: &EscolhaDesenho) {
    if !tem_projeto(host) && tem_aecc(host) {
        host.push_info(&format!(
            "aviso: {COMANDO}: desenho com objetos do Civil 3D (AECC); projeto TRSul será \
             gravado em TRSUL_CIVIL sem alterar os objetos AECC."
        ));
    }

    let objetos = listar_objetos_nativos(host.document());
    if let Err(motivo) = verificar_duplicatas(&objetos, escolha) {
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }

    let texto_atual = match texto_do_desenho(host) {
        Ok(Some(t)) => t,
        Ok(None) => CABECALHO.to_owned(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };

    let novo = definir(
        &texto_atual,
        &[
            ("fonte", Some("desenho")),
            ("superficie.terreno", Some(escolha.terreno.as_str())),
            ("superficie.rocha", escolha.rocha.as_deref()),
            ("eixo", Some(escolha.eixo.as_str())),
            ("perfil", Some(escolha.perfil.as_str())),
        ],
    );
    let avisos_conf = match conferir_rascunho(&novo) {
        Ok(a) => a,
        Err(e) => {
            host.push_error(&format!("{COMANDO}: projeto inválido: {e}"));
            return;
        }
    };

    host.begin_undo_group(ROTULO_DESFAZER);
    let gravou = gravar_texto(host, &novo);
    host.end_undo_group();
    if let Err(motivo) = gravou {
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }
    host.set_dirty();
    avisos(host, &avisos_conf);
    let rocha_txt = escolha.rocha.as_deref().unwrap_or("(sem rocha)");
    host.push_info(&format!(
        "{COMANDO}: fonte = desenho gravada (terreno «{}», rocha «{rocha_txt}», eixo «{}», perfil «{}»)",
        escolha.terreno, escolha.eixo, escolha.perfil
    ));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::projeto_calculo::projeto_para_calcular;
    use crate::teste_host::FakeHost;
    use civil_cli::projeto::Fonte;
    use ocs_plugin_api::host::EntityType;
    use ocs_plugin_api::host::document::entities::{
        EntityCommon, ExtendedEntity, ExtendedEntityData,
    };

    fn dummy_host_com_aecc_sem_projeto() -> FakeHost {
        let mut h = FakeHost::default();
        // Insere uma entidade Extended Arch com dxf_name AECC_* para simular DWG com AECC
        let arch = ocs_plugin_api::host::document::classes::arch::ArchEntityData::from_parts(
            "AECC_TIN_SURFACE",
            "AeccDbSurfaceTin",
            None,
        );
        let ent = EntityType::Extended(Box::new(ExtendedEntity {
            common: EntityCommon::default(),
            data: ExtendedEntityData::Arch(arch),
        }));
        let _ = h.doc.add_entity(ent);
        h
    }

    #[test]
    fn n5_dwg_civil3d_aecc_grava_direto_com_aviso() {
        let mut h = dummy_host_com_aecc_sem_projeto();
        let escolha = EscolhaDesenho {
            terreno: "TOPOGRAFIA".to_owned(),
            rocha: None,
            eixo: "Eixo1".to_owned(),
            perfil: "Prof1".to_owned(),
        };
        executar_com(&mut h, &escolha);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(tem_projeto(&h));
        assert!(h.sujo);
        assert!(
            h.infos.iter().any(|i| i.contains("Civil 3D (AECC)")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn n5_grava_projeto_no_grupo_e_nao_desenha_entidades() {
        let mut h = dummy_host_com_aecc_sem_projeto();
        let antes = h.doc.entities().count();
        let escolha = EscolhaDesenho {
            terreno: "TOPOGRAFIA".to_owned(),
            rocha: Some("Rocha".to_owned()),
            eixo: "Eixo1".to_owned(),
            perfil: "Prof1".to_owned(),
        };
        executar_com(&mut h, &escolha);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(tem_projeto(&h));
        assert!(h.sujo);
        assert_eq!(h.doc.entities().count(), antes);
        assert!(h.eventos.contains(&"begin:TRSul: usar desenho".to_owned()));
        assert!(h.eventos.contains(&"end".to_owned()));
        let texto = texto_do_desenho(&h).unwrap().unwrap();
        assert_eq!(valor(&texto, "fonte").as_deref(), Some("desenho"));
        assert_eq!(
            valor(&texto, "superficie.terreno").as_deref(),
            Some("TOPOGRAFIA")
        );
        assert_eq!(valor(&texto, "superficie.rocha").as_deref(), Some("Rocha"));
        assert_eq!(valor(&texto, "eixo").as_deref(), Some("Eixo1"));
        assert_eq!(valor(&texto, "perfil").as_deref(), Some("Prof1"));
    }

    #[test]
    fn n4_objeto_sumido_da_erro_exato() {
        let mut h = FakeHost::default();
        let texto = "\
fonte = desenho
superficie.terreno = TOPOGRAFIA
eixo = Eixo1
perfil = Prof1
secao.largura_fundo = 4
secao.talude_solo = 1
secao.talude_aterro = 1,5
";
        gravar_texto(&mut h, texto).unwrap();
        let err = projeto_para_calcular(&h).unwrap_err();
        assert_eq!(
            err,
            "a superfície «TOPOGRAFIA» não está no desenho; rode TRS_USARDESENHO"
        );
    }

    #[test]
    fn opcoes_do_desenho_recusa_sem_superficie() {
        let obj = ObjetosNativos::default();
        let err = opcoes_do_desenho(&obj).unwrap_err();
        assert!(err.contains("superfície TIN"), "{err}");
    }

    #[test]
    fn resposta_recusa_perfil_de_outro_eixo() {
        let obj = ObjetosNativos {
            superficies: vec!["T".to_owned()],
            eixos: vec![("E1".to_owned(), 1), ("E2".to_owned(), 2)],
            perfis: vec![("P1".to_owned(), Some(1))],
        };
        let op = opcoes_do_desenho(&obj).unwrap();
        let mut mapa = HashMap::new();
        mapa.insert(
            "terreno".to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "T".to_owned(),
            },
        );
        mapa.insert(
            "rocha".to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "(sem rocha)".to_owned(),
            },
        );
        mapa.insert(
            "eixo".to_owned(),
            DialogValue::Choice {
                index: 1,
                text: "E2".to_owned(),
            },
        );
        mapa.insert(
            "perfil".to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "E1 / P1".to_owned(),
            },
        );
        let err = escolha_da_resposta(&mapa, &op).unwrap_err();
        assert!(err.contains("pertence ao eixo «E1»"), "{err}");
    }

    /// Resposta da janela com os índices escolhidos (terreno, rocha, eixo, perfil).
    fn resposta(t: usize, r: usize, e: usize, p: usize) -> HashMap<String, DialogValue> {
        let choice = |index: usize| DialogValue::Choice {
            index,
            text: String::new(),
        };
        HashMap::from([
            ("terreno".to_owned(), choice(t)),
            ("rocha".to_owned(), choice(r)),
            ("eixo".to_owned(), choice(e)),
            ("perfil".to_owned(), choice(p)),
        ])
    }

    fn dois_eixos() -> OpcoesDesenho {
        let obj = ObjetosNativos {
            superficies: vec!["T".to_owned(), "R".to_owned()],
            eixos: vec![("E1".to_owned(), 1), ("E2".to_owned(), 2)],
            perfis: vec![("P1".to_owned(), Some(1)), ("P2".to_owned(), Some(2))],
        };
        opcoes_do_desenho(&obj).unwrap()
    }

    #[test]
    fn resposta_monta_a_escolha_sem_rocha() {
        let op = dois_eixos();
        let escolha = escolha_da_resposta(&resposta(1, 0, 1, 1), &op).unwrap();
        assert_eq!(
            escolha,
            EscolhaDesenho {
                terreno: "R".to_owned(),
                rocha: None,
                eixo: "E2".to_owned(),
                perfil: "P2".to_owned(),
            }
        );
    }

    #[test]
    fn resposta_monta_a_escolha_com_rocha() {
        let op = dois_eixos();
        let escolha = escolha_da_resposta(&resposta(0, 2, 0, 0), &op).unwrap();
        assert_eq!(
            escolha,
            EscolhaDesenho {
                terreno: "T".to_owned(),
                rocha: Some("R".to_owned()),
                eixo: "E1".to_owned(),
                perfil: "P1".to_owned(),
            }
        );
    }

    #[test]
    fn janela_nao_tem_caixa_d5() {
        let op = dois_eixos();
        let janela = JanelaUsarDesenho {
            opcoes: op,
            padroes: (0, 1, 0, 1),
        };
        let def = janela.def();
        let tem_caixa = def
            .rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .any(|c| matches!(c, DialogControl::Checkbox { .. }));
        assert!(!tem_caixa, "a caixa D5 saiu da janela");
        assert_eq!(
            def.rows.len(),
            5,
            "infotexto, terreno, rocha, eixo e perfil"
        );
        let padroes: Vec<usize> = def
            .rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .filter_map(|c| match c {
                DialogControl::Choice { default_index, .. } => Some(*default_index),
                _ => None,
            })
            .collect();
        assert_eq!(padroes, vec![0, 1, 0, 1]);
    }

    #[test]
    fn padroes_do_desenho_vazio() {
        let _ = Fonte::Desenho;
        let obj = ObjetosNativos {
            superficies: vec!["T".to_owned(), "R".to_owned()],
            eixos: vec![("E1".to_owned(), 1)],
            perfis: vec![("P1".to_owned(), Some(1))],
        };
        let op = opcoes_do_desenho(&obj).unwrap();
        let texto = "superficie.terreno = T\nsuperficie.rocha = R\neixo = E1\nperfil = P1\n";
        assert_eq!(indices_padrao(&op, Some(texto)), (0, 2, 0, 0));
    }

    #[test]
    fn n1_n2_n3_fluxo_nativo_no_desenho() {
        use ocs_plugin_api::host::document::classes::civil::create::{
            add_alignment, add_profile, add_tin_surface_from_triangles,
        };
        use ocs_plugin_api::host::document::types::{Vector2, Vector3};

        let mut h = FakeHost::default();
        let dir = std::env::temp_dir().join(format!("trsul-n123-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        h.caminho = Some(dir.join("obra.dwg"));

        let vertices = [
            Vector3::new(0.0, -50.0, 100.0),
            Vector3::new(100.0, -50.0, 100.0),
            Vector3::new(100.0, 50.0, 100.0),
            Vector3::new(0.0, 50.0, 100.0),
        ];
        add_tin_surface_from_triangles(
            &mut h.doc,
            "TERRENO",
            &vertices,
            &[[0, 1, 2], [0, 2, 3]],
            &[false, false],
            None,
        )
        .unwrap();
        let eixo_h = add_alignment(
            &mut h.doc,
            "Eixo Canal",
            &[Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)],
            None,
        )
        .unwrap();
        add_profile(
            &mut h.doc,
            eixo_h,
            "Greide",
            &[Vector2::new(0.0, 95.0), Vector2::new(100.0, 95.0)],
            &[],
            None,
        )
        .unwrap();

        let escolha = EscolhaDesenho {
            terreno: "TERRENO".to_owned(),
            rocha: None,
            eixo: "Eixo Canal".to_owned(),
            perfil: "Greide".to_owned(),
        };
        executar_com(&mut h, &escolha);
        assert!(h.erros.is_empty(), "{:?}", h.erros);

        let texto_atual = texto_do_desenho(&h).unwrap().unwrap();
        let completo = definir(
            &texto_atual,
            &[
                ("estacas.intervalo", Some("20")),
                ("secao.largura_fundo", Some("4")),
                ("secao.talude_solo", Some("1")),
                ("secao.talude_aterro", Some("2")),
                ("secao.talude_rocha", Some("0,25")),
            ],
        );
        gravar_texto(&mut h, &completo).unwrap();

        crate::canal::executar(&mut h);
        assert!(h.erros.is_empty(), "canal: {:?}", h.erros);
        assert!(
            h.infos.iter().any(|i| i.starts_with("TRS_CANALDESVIO: ")),
            "{:?}",
            h.infos
        );

        crate::secoes::executar(&mut h);
        assert!(h.erros.is_empty(), "secoes: {:?}", h.erros);
        assert!(
            h.infos.iter().any(|i| i.starts_with("TRS_SECOES: ")),
            "{:?}",
            h.infos
        );

        crate::volumes::executar(&mut h);
        assert!(h.erros.is_empty(), "volumes: {:?}", h.erros);
        assert!(
            h.infos.iter().any(|i| i.starts_with("TRS_VOLUMES: ")),
            "{:?}",
            h.infos
        );
        assert!(dir.join("obra-volumes.csv").is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

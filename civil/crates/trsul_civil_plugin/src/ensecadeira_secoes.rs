//! Comando `TRS_ENSECADEIRASECOES`: desenha as seções transversais de uma ensecadeira em escala
//! 1:1, em grade, na camada `TRS-ENSECADEIRA-SECOES`.
//!
//! Quando o projeto possui apenas uma ensecadeira, executa diretamente; quando há mais de uma,
//! abre uma janela de escolha pelo nome e despacha `TRS_ENSECADEIRASECOES_EXECUTAR` com
//! [`crate::projeto::VALIDADE_PEDIDO`]. O cálculo roda em fio separado com pulso e a escrita
//! ocorre em um único grupo de desfazer (`TRSul: seções da ensecadeira`), apagando apenas as
//! entidades `ENSECADEIRA_SECAO_*` da ensecadeira escolhida.

use std::sync::Mutex;
use std::time::Instant;

use civil_base::Estaca;
use civil_cli::{ErroCli, corredor_ensecadeira_do_projeto_com, estaca_texto};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::{
    BoundaryEdge, BoundaryPath, Face3D, Hatch, Line, LwPolyline, Polyline3D, PolylineEdge, Text,
};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    CommandStep, EntityType, Handle, HostApi, InteractiveCommand, LayerConfig, XDataValue,
};

use crate::canal::avisos;
use crate::canal_escrita::APP_XDATA;
use crate::desenho_canal::Forma;
use crate::desenho_ensecadeira::{
    CAMADA_ENSECADEIRA_SECOES, CLASSES_ENSECADEIRA_SECOES, PecaEnsecadeira, pecas_das_secoes,
};
use crate::ensecadeira::carimbo_ensecadeira;
use crate::importar_landxml::{Guarda, guardar, tirar};
use crate::projeto::vencido;
use crate::projeto_calculo::{
    entrada_obra_da_ensecadeira, ler_projeto_do_desenho, preparar_ensecadeira,
};
use crate::pulso::com_pulso;

/// Comando do usuário para desenhar as seções transversais da ensecadeira.
pub(crate) const COMANDO: &str = "TRS_ENSECADEIRASECOES";
/// Comando interno despachado após a escolha da ensecadeira na janela.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ENSECADEIRASECOES_EXECUTAR";

/// Rótulo do grupo de desfazer único.
const ROTULO_DESFAZER: &str = "TRSul: seções da ensecadeira";
/// Id do controle de escolha da ensecadeira na janela.
const ID_ESCOLHA: &str = "ensecadeira.escolha";
/// Entidades por lote em `add_entities` / `remove_entities`.
const LOTE: usize = 5000;

/// Nome escolhido na janela, aguardando `TRS_ENSECADEIRASECOES_EXECUTAR`.
static PENDENTE_SECOES: Guarda<String> = Mutex::new(None);

/// Janela de escolha de ensecadeira quando o projeto define mais de uma.
#[derive(Debug)]
pub(crate) struct JanelaEscolherEnsecadeiraSecoes {
    /// Nomes das ensecadeiras disponíveis no projeto, na ordem de definição.
    pub(crate) nomes: Vec<String>,
}

impl JanelaEscolherEnsecadeiraSecoes {
    fn dialogo(&self) -> DialogDef {
        DialogDef::new("TRSul: seções da ensecadeira")
            .width(460.0)
            .with_row(DialogRow::single(DialogControl::InfoText {
                text: "O projeto possui mais de uma ensecadeira. Escolha qual terá as seções \
                       transversais desenhadas na camada TRS-ENSECADEIRA-SECOES."
                    .to_owned(),
                align_h: None,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: ID_ESCOLHA.to_owned(),
                label: "Ensecadeira".to_owned(),
                options: self.nomes.clone(),
                default_index: 0,
            }))
    }
}

impl InteractiveCommand for JanelaEscolherEnsecadeiraSecoes {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.dialogo())
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                let idx = match mapa.get(ID_ESCOLHA) {
                    Some(DialogValue::Choice { index, .. }) => *index,
                    _ => 0,
                };
                let escolhido = self
                    .nomes
                    .get(idx)
                    .or_else(|| self.nomes.first())
                    .cloned()
                    .unwrap_or_default();
                guardar(&PENDENTE_SECOES, Ok(escolhido));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

fn v3(p: [f64; 3]) -> Vector3 {
    Vector3::new(p[0], p[1], p[2])
}

/// Converte uma peça de seção de ensecadeira em entidade CAD com carimbo `TRSUL_CIVIL`.
fn entidade_secao(peca: &PecaEnsecadeira) -> EntityType {
    let mut entidade = match &peca.forma {
        Forma::Poli3d(pontos) => {
            let v: Vec<Vector3> = pontos.iter().map(|p| v3(*p)).collect();
            EntityType::Polyline3D(Polyline3D::from_points(v))
        }
        Forma::Poli2d { pontos, fechada } => {
            let mut linha = LwPolyline::new();
            for p in pontos {
                linha.add_point(Vector2::new(p[0], p[1]));
            }
            linha.is_closed = *fechada;
            EntityType::LwPolyline(linha)
        }
        Forma::Linha(a, b) => EntityType::Line(Line::from_points(v3(*a), v3(*b))),
        Forma::Texto {
            ponto,
            altura,
            rotacao,
            valor,
        } => {
            let mut texto = Text::with_value(valor.as_str(), v3(*ponto));
            texto.height = *altura;
            texto.rotation = *rotacao;
            EntityType::Text(texto)
        }
        Forma::Face([a, b, c]) => EntityType::Face3D(Face3D::new(v3(*a), v3(*b), v3(*c), v3(*c))),
        Forma::Hachura(pontos) => {
            let vertices: Vec<Vector2> = pontos.iter().map(|p| Vector2::new(p[0], p[1])).collect();
            let mut caminho = BoundaryPath::external();
            caminho.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(vertices, true)));
            let mut hachura = Hatch::solid();
            hachura.add_path(caminho);
            EntityType::Hatch(Box::new(hachura))
        }
    };
    entidade.common_mut().layer = peca.camada.into();
    entidade
        .common_mut()
        .extended_data
        .add_record(carimbo_ensecadeira(peca.classe, &peca.nome, peca.estaca));
    entidade
}

/// `true` se a entidade tem carimbo `TRSUL_CIVIL` de uma classe `ENSECADEIRA_SECAO_*` e pertence
/// à ensecadeira `nome`.
fn pertence_as_secoes_da_ensecadeira(host: &dyn HostApi, handle: Handle, nome: &str) -> bool {
    let Some(reg) = host.read_record(handle, APP_XDATA) else {
        return false;
    };
    let classe_ok = matches!(
        reg.values.first(),
        Some(XDataValue::String(c)) if CLASSES_ENSECADEIRA_SECOES.contains(&c.as_str())
    );
    let nome_ok = matches!(
        reg.values.get(2),
        Some(XDataValue::String(n)) if n == nome
    );
    classe_ok && nome_ok
}

struct EntradaSecao {
    entidade: EntityType,
    hachura: bool,
    estaca: Option<f64>,
}

/// Apaga as seções anteriores da ensecadeira `nome` e desenha as novas dentro de um único grupo de
/// desfazer. Hachuras recusadas viram aviso (como em `TRS_SECOES`).
fn desenhar_secoes(
    host: &mut dyn HostApi,
    nome: &str,
    pecas: &[PecaEnsecadeira],
    comprimento_estaca: f64,
) -> Result<Vec<String>, String> {
    host.begin_undo_group(ROTULO_DESFAZER);
    let mut mudou = false;
    let resultado = desenhar_secoes_no_grupo(host, nome, pecas, comprimento_estaca, &mut mudou);
    host.end_undo_group();
    if resultado.is_ok() || mudou {
        host.set_dirty();
    }
    resultado
}

fn desenhar_secoes_no_grupo(
    host: &mut dyn HostApi,
    nome: &str,
    pecas: &[PecaEnsecadeira],
    comprimento_estaca: f64,
    mudou: &mut bool,
) -> Result<Vec<String>, String> {
    let velhos: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| pertence_as_secoes_da_ensecadeira(host, *h, nome))
        .collect();
    for lote in velhos.chunks(LOTE) {
        let total = lote.len();
        let apagadas = host.remove_entities(lote.to_vec());
        if apagadas.iter().any(|ok| *ok) {
            *mudou = true;
        }
        if apagadas.len() != total || apagadas.iter().any(|ok| !*ok) {
            return Err(format!(
                "não foi possível apagar as seções anteriores da ensecadeira «{nome}» \
                 (camada travada?)"
            ));
        }
    }

    let config = LayerConfig {
        name: CAMADA_ENSECADEIRA_SECOES.into(),
        off: Some(false),
        ..Default::default()
    };
    let _ = host.add_layer(config);

    let mut restante: Vec<EntradaSecao> = pecas
        .iter()
        .map(|p| EntradaSecao {
            entidade: entidade_secao(p),
            hachura: matches!(p.forma, Forma::Hachura(_)),
            estaca: p.estaca,
        })
        .collect();
    let mut criadas: Vec<Handle> = Vec::new();
    let mut avisos_hachura: Vec<String> = Vec::new();

    while !restante.is_empty() {
        let cauda = restante.split_off(restante.len().min(LOTE));
        let lote = std::mem::replace(&mut restante, cauda);
        let metas: Vec<(bool, Option<f64>)> = lote.iter().map(|e| (e.hachura, e.estaca)).collect();
        let entidades: Vec<EntityType> = lote.into_iter().map(|e| e.entidade).collect();
        let handles = host.add_entities(entidades);

        let mut recusadas = 0usize;
        for (i, (hachura, estaca)) in metas.into_iter().enumerate() {
            let handle = handles.get(i).copied().unwrap_or(Handle::NULL);
            if handle.is_null() {
                if hachura {
                    let onde = estaca
                        .map(|m| estaca_texto(Estaca(m), comprimento_estaca))
                        .unwrap_or_else(|| "sem estaca".to_owned());
                    let msg = format!("estaca {onde}: hachura não desenhada");
                    if !avisos_hachura.contains(&msg) {
                        avisos_hachura.push(msg);
                    }
                } else {
                    recusadas += 1;
                }
            } else {
                *mudou = true;
                criadas.push(handle);
            }
        }
        if recusadas > 0 {
            let _ = host.remove_entities(criadas);
            return Err(format!(
                "o desenho não aceitou {recusadas} entidades das seções da ensecadeira «{nome}»; \
                 as desta rodada foram apagadas: rode de novo ou desfaça"
            ));
        }
    }

    Ok(avisos_hachura)
}

/// Comando `TRS_ENSECADEIRASECOES`: executa direto se houver 1 ensecadeira ou abre escolha se
/// houver mais de uma.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let projeto = match ler_projeto_do_desenho(host) {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let nomes: Vec<String> = projeto
        .ensecadeiras
        .iter()
        .map(|e| e.nome.clone())
        .collect();
    match nomes.as_slice() {
        [] => {
            host.push_error(&format!(
                "{COMANDO}: o projeto não define nenhuma ensecadeira; rode TRS_ENSECADEIRA primeiro"
            ));
        }
        [unica] => {
            executar_com(host, unica);
        }
        _ => {
            host.start_interactive(Box::new(JanelaEscolherEnsecadeiraSecoes { nomes }));
        }
    }
}

/// Comando interno `TRS_ENSECADEIRASECOES_EXECUTAR`: consome a escolha da janela e desenha.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_SECOES) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let Some((instante, resultado)) = pendente else {
        host.push_error(&format!(
            "{COMANDO}: nenhum pedido ativo; rode {COMANDO} primeiro"
        ));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "{COMANDO}: pedido expirado; rode {COMANDO} de novo"
        ));
        return;
    }
    let nome = match resultado {
        Ok(n) => n,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    executar_com(host, &nome);
}

/// Recalcula a ensecadeira `nome` a partir do projeto salvo no DWG e desenha suas seções 1:1.
pub(crate) fn executar_com(host: &mut dyn HostApi, nome: &str) {
    let preparada = match preparar_ensecadeira(host, None, Some(nome)) {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };

    let avisos_do_projeto = preparada.avisos;
    let para_o_fio = preparada.projeto;
    let fonte = preparada.fonte;
    let nome_eixo = preparada.nome_eixo;
    let nome_perfil = preparada.nome_perfil;
    let alvo = nome.to_owned();
    let comprimento = para_o_fio.comprimento_estaca;
    let calculado = com_pulso(host, "calculando seções da ensecadeira", move || {
        let entrada = entrada_obra_da_ensecadeira(
            &para_o_fio,
            &alvo,
            &fonte,
            nome_eixo.as_deref(),
            nome_perfil.as_deref(),
        )?;
        let corredor = corredor_ensecadeira_do_projeto_com(&para_o_fio, Some(&alvo), &entrada)?;
        let pecas = pecas_das_secoes(&corredor, comprimento);
        Ok::<_, ErroCli>((corredor, pecas))
    });

    let (corredor, pecas) = match calculado {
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
        Some(Ok((corredor, Err(motivo)))) => {
            avisos(host, &avisos_do_projeto);
            avisos(host, &corredor.avisos);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Some(Ok((corredor, Ok(pecas)))) => (corredor, pecas),
    };

    let mut todos = avisos_do_projeto;
    todos.extend(corredor.avisos.iter().cloned());

    let avisos_hachura = match desenhar_secoes(host, &corredor.nome, &pecas, comprimento) {
        Ok(a) => a,
        Err(motivo) => {
            avisos(host, &todos);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };

    avisos(host, &todos);
    avisos(host, &avisos_hachura);
    host.push_info(&format!(
        "{COMANDO}: {} seções da ensecadeira «{}» desenhadas",
        corredor.corredor.secoes().len(),
        corredor.nome
    ));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use std::collections::HashMap;

    use super::*;
    use crate::desenho_ensecadeira::{
        CAMADA_ENSECADEIRA, CLASSE_CRISTA, CLASSE_SECAO_CONTORNO, CLASSE_SECAO_ZONA,
    };
    use crate::teste_host::{FakeHost, host_com_projeto, marcar};
    use ocs_plugin_api::host::document::entities::Line;
    use ocs_plugin_api::host::document::types::Vector3;

    fn bloco_ensecadeira(id: &str, nome: &str, cota: &str) -> String {
        format!(
            "\n\
             ensecadeira.{id}.nome = {nome}\n\
             ensecadeira.{id}.cota_crista = {cota}\n\
             ensecadeira.{id}.largura_crista = 6\n\
             ensecadeira.{id}.talude_montante = 2\n\
             ensecadeira.{id}.talude_jusante = 1.5\n\
             ensecadeira.{id}.material_casca = enrocamento\n"
        )
    }

    fn marcar_ensecadeira(host: &mut FakeHost, classe: &str, nome: &str) -> Handle {
        let mut linha = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
        linha.common.layer = CAMADA_ENSECADEIRA.into();
        linha
            .common
            .extended_data
            .add_record(carimbo_ensecadeira(classe, nome, None));
        let hs = host.add_entities(vec![EntityType::Line(linha)]);
        hs[0]
    }

    fn existe(host: &FakeHost, handle: Handle) -> bool {
        host.doc.entities().any(|e| e.common().handle == handle)
    }

    #[test]
    fn uma_ensecadeira_executa_direto_em_um_grupo_de_desfazer() {
        let extra = bloco_ensecadeira("montante", "Montante", "15");
        let mut h = host_com_projeto("50", &extra);
        despachar(&mut h);

        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.janelas, 0, "não deve abrir janela para 1 ensecadeira");
        assert_eq!(
            h.eventos
                .iter()
                .filter(|e| e.starts_with("begin:"))
                .collect::<Vec<_>>(),
            vec![&format!("begin:{ROTULO_DESFAZER}")]
        );
        assert!(h.sujo);
        assert!(
            h.infos.iter().any(
                |i| i == "TRS_ENSECADEIRASECOES: 3 seções da ensecadeira «Montante» desenhadas"
            ),
            "{:?}",
            h.infos
        );
        assert!(
            h.doc
                .entities()
                .any(|e| e.common().layer == CAMADA_ENSECADEIRA_SECOES)
        );
    }

    #[test]
    fn varias_ensecadeiras_abrem_janela_de_escolha_e_despacham_executar() {
        let mut extra = bloco_ensecadeira("montante", "Montante", "15");
        extra.push_str(&bloco_ensecadeira("jusante", "Jusante", "14"));
        let mut h = host_com_projeto("50", &extra);

        despachar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.janelas, 1, "deve abrir janela de escolha");
        let mut cmd = JanelaEscolherEnsecadeiraSecoes {
            nomes: vec!["Montante".to_owned(), "Jusante".to_owned()],
        };
        let dlg = cmd.modal_dialog().expect("dialogo");
        assert_eq!(dlg.title, "TRSul: seções da ensecadeira");

        let mut resp = HashMap::new();
        resp.insert(
            ID_ESCOLHA.to_owned(),
            DialogValue::Choice {
                index: 1,
                text: "Jusante".to_owned(),
            },
        );
        let passo = cmd.on_dialog_response(DialogResponse::Submitted(resp));
        assert!(
            matches!(passo, CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR),
            "{passo:?}"
        );

        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos
                .iter()
                .any(|i| i == "TRS_ENSECADEIRASECOES: 3 seções da ensecadeira «Jusante» desenhadas"),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn redesenho_apaga_so_secoes_da_mesma_ensecadeira_e_preserva_planta_canal_e_outra() {
        let mut extra = bloco_ensecadeira("montante", "Montante", "15");
        extra.push_str(&bloco_ensecadeira("jusante", "Jusante", "14"));
        let mut h = host_com_projeto("50", &extra);

        let canal_face = marcar(&mut h, "SECAO_FACE");
        let planta_montante = marcar_ensecadeira(&mut h, CLASSE_CRISTA, "Montante");
        let secao_jusante = marcar_ensecadeira(&mut h, CLASSE_SECAO_CONTORNO, "Jusante");
        let secao_montante_velha = marcar_ensecadeira(&mut h, CLASSE_SECAO_CONTORNO, "Montante");

        executar_com(&mut h, "Montante");
        assert!(h.erros.is_empty(), "{:?}", h.erros);

        assert!(existe(&h, canal_face), "não pode apagar seção do canal");
        assert!(
            existe(&h, planta_montante),
            "não pode apagar planta da ensecadeira"
        );
        assert!(
            existe(&h, secao_jusante),
            "não pode apagar seção de outra ensecadeira"
        );
        assert!(
            !existe(&h, secao_montante_velha),
            "deve apagar a seção anterior da mesma ensecadeira"
        );

        // Rodar uma segunda vez não duplica entidades.
        let total_antes = h.doc.entities().count();
        executar_com(&mut h, "Montante");
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.doc.entities().count(), total_antes);
    }

    #[test]
    fn hachura_recusada_vira_aviso_e_nao_falha_o_comando() {
        let extra = bloco_ensecadeira("montante", "Montante", "15");
        let mut h = host_com_projeto("50", &extra);
        h.recusa_hachura = true;

        executar_com(&mut h, "Montante");
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos.iter().any(|a| a.contains("hachura não desenhada")),
            "{:?}",
            h.infos
        );
        // Contorno ainda é desenhado mesmo quando hachura é recusada.
        let contornos = h
            .doc
            .entities()
            .filter(|e| {
                h.read_record(e.common().handle, APP_XDATA)
                    .and_then(|r| r.values.first())
                    .is_some_and(
                        |v| matches!(v, XDataValue::String(s) if s == CLASSE_SECAO_CONTORNO),
                    )
            })
            .count();
        assert_eq!(contornos, 3);
        let hachuras = h
            .doc
            .entities()
            .filter(|e| {
                h.read_record(e.common().handle, APP_XDATA)
                    .and_then(|r| r.values.first())
                    .is_some_and(|v| matches!(v, XDataValue::String(s) if s == CLASSE_SECAO_ZONA))
            })
            .count();
        assert_eq!(hachuras, 0);
    }
}

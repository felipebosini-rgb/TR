//! Comando `TRS_BARRAGEMSECOES`: desenha as seções transversais de uma barragem de aterro
//! em escala 1:1, em grade, na camada `TRS-BARRAGEM-SECOES`.

use std::sync::Mutex;
use std::time::Instant;

use civil_base::Estaca;
use civil_cli::{ErroCli, corredor_barragem_do_projeto_com, estaca_texto};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::{
    BoundaryEdge, BoundaryPath, Face3D, Hatch, Line, LwPolyline, Polyline3D, PolylineEdge, Text,
};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    CommandStep, EntityType, Handle, HostApi, InteractiveCommand, LayerConfig, XDataValue,
};

use crate::barragem::{carimbo_barragem, nomes_no_texto};
use crate::canal::avisos;
use crate::canal_escrita::APP_XDATA;
use crate::desenho_barragem::{
    CAMADA_BARRAGEM_SECOES, CLASSES_BARRAGEM_SECOES, PecaBarragem, pecas_das_secoes,
};
use crate::desenho_canal::Forma;
use crate::importar_landxml::{Guarda, guardar, recusa_aecc, tirar};
use crate::projeto::{texto_do_desenho, vencido};
use crate::projeto_calculo::{entrada_obra_da_fonte, preparar_barragem};
use crate::pulso::com_pulso;

/// Comando do usuário para desenhar as seções transversais da barragem.
pub(crate) const COMANDO: &str = "TRS_BARRAGEMSECOES";
/// Comando interno despachado após a escolha da barragem na janela.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_BARRAGEMSECOES_EXECUTAR";

const ROTULO_DESFAZER: &str = "TRSul: seções da barragem";
const ID_ESCOLHA: &str = "barragem.escolha";
const LOTE: usize = 5000;

static PENDENTE_SECOES: Guarda<String> = Mutex::new(None);

#[derive(Debug)]
struct JanelaEscolherBarragemSecoes {
    nomes: Vec<String>,
}

impl JanelaEscolherBarragemSecoes {
    fn dialogo(&self) -> DialogDef {
        DialogDef::new("TRSul: seções da barragem")
            .width(460.0)
            .with_row(DialogRow::single(DialogControl::InfoText {
                text: "O projeto possui mais de uma barragem. Escolha qual terá as seções \
                       transversais desenhadas na camada TRS-BARRAGEM-SECOES."
                    .to_owned(),
                align_h: None,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: ID_ESCOLHA.to_owned(),
                label: "Barragem".to_owned(),
                options: self.nomes.clone(),
                default_index: 0,
            }))
    }
}

impl InteractiveCommand for JanelaEscolherBarragemSecoes {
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

fn entidade_secao(peca: &PecaBarragem) -> EntityType {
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
        .add_record(carimbo_barragem(peca.classe, &peca.nome, peca.estaca));
    entidade
}

fn pertence_a_barragem_secao(host: &dyn HostApi, handle: Handle, nome: &str) -> bool {
    let Some(reg) = host.read_record(handle, APP_XDATA) else {
        return false;
    };
    let classe_ok = matches!(
        reg.values.first(),
        Some(XDataValue::String(c)) if CLASSES_BARRAGEM_SECOES.contains(&c.as_str())
    );
    let nome_ok = matches!(
        reg.values.get(2),
        Some(XDataValue::String(n)) if n == nome
    );
    classe_ok && nome_ok
}

fn desenhar_secoes(
    host: &mut dyn HostApi,
    nome: &str,
    pecas: &[PecaBarragem],
) -> Result<usize, String> {
    host.begin_undo_group(ROTULO_DESFAZER);
    let mut mudou = false;
    let resultado = desenhar_secoes_no_grupo(host, nome, pecas, &mut mudou);
    host.end_undo_group();
    if resultado.is_ok() || mudou {
        host.set_dirty();
    }
    resultado
}

fn desenhar_secoes_no_grupo(
    host: &mut dyn HostApi,
    nome: &str,
    pecas: &[PecaBarragem],
    mudou: &mut bool,
) -> Result<usize, String> {
    let velhos: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| pertence_a_barragem_secao(host, *h, nome))
        .collect();
    for lote in velhos.chunks(LOTE) {
        let total = lote.len();
        let apagadas = host.remove_entities(lote.to_vec());
        *mudou = true;
        if apagadas.len() != total || apagadas.iter().any(|ok| !*ok) {
            return Err(format!(
                "não foi possível apagar as seções anteriores da barragem «{nome}» \
                 (camada travada?)"
            ));
        }
    }

    let config = LayerConfig {
        name: CAMADA_BARRAGEM_SECOES.into(),
        off: Some(false),
        ..Default::default()
    };
    let _ = host.add_layer(config);

    let mut restante: Vec<EntityType> = pecas.iter().map(entidade_secao).collect();
    let mut criadas: Vec<Handle> = Vec::new();
    while !restante.is_empty() {
        let cauda = restante.split_off(restante.len().min(LOTE));
        let lote = std::mem::replace(&mut restante, cauda);
        let esperado = lote.len();
        let handles = host.add_entities(lote);
        *mudou = true;
        let mut recusadas = esperado.saturating_sub(handles.len());
        for handle in handles {
            if handle.is_null() {
                recusadas += 1;
            } else {
                criadas.push(handle);
            }
        }
        if recusadas > 0 {
            let _ = host.remove_entities(criadas);
            return Err(format!(
                "o desenho não aceitou {recusadas} entidades das seções da barragem «{nome}»; \
                 as desta rodada foram apagadas: rode de novo ou desfaça"
            ));
        }
    }
    Ok(criadas.len())
}

/// Comando `TRS_BARRAGEMSECOES`.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    if recusa_aecc(host, COMANDO, "desenhe as seções da barragem") {
        return;
    }
    let texto = match texto_do_desenho(host) {
        Ok(Some(t)) => t,
        Ok(None) => {
            host.push_error(&format!(
                "{COMANDO}: o desenho não tem projeto gravado; rode TRS_BARRAGEM primeiro"
            ));
            return;
        }
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let nomes = nomes_no_texto(&texto);
    match nomes.as_slice() {
        [] => {
            host.push_error(&format!(
                "{COMANDO}: nenhuma barragem definida no desenho; rode TRS_BARRAGEM primeiro"
            ));
        }
        [unica] => executar_para(host, Some(unica.clone())),
        _ => host.start_interactive(Box::new(JanelaEscolherBarragemSecoes { nomes })),
    }
}

/// Comando interno `TRS_BARRAGEMSECOES_EXECUTAR`.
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
    let nome = match pendente {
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
        Some((_, Ok(nome))) => nome,
    };
    executar_para(host, Some(nome));
}

/// Calcula o corredor e desenha as seções transversais da barragem escolhida.
pub(crate) fn executar_para(host: &mut dyn HostApi, nome: Option<String>) {
    if recusa_aecc(host, COMANDO, "desenhe as seções da barragem") {
        return;
    }
    let preparada = match preparar_barragem(host, None, nome.as_deref()) {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let avisos_proj = preparada.avisos;
    let projeto = preparada.projeto;
    let fonte = preparada.fonte;
    let nome_eixo = preparada.nome_eixo;
    let nome_perfil = preparada.nome_perfil;
    let alvo = nome.clone();
    let resposta = com_pulso(host, "calculando seções da barragem", move || {
        let entrada = entrada_obra_da_fonte(
            &projeto,
            &fonte,
            nome_eixo.as_deref(),
            nome_perfil.as_deref(),
        )?;
        let calc = corredor_barragem_do_projeto_com(&projeto, alvo.as_deref(), &entrada)?;
        let pecas = pecas_das_secoes(&calc, projeto.comprimento_estaca).map_err(ErroCli::dados)?;
        let n_sec = calc.corredor.secoes().len();
        let primeira = calc.corredor.secoes().first().map(|s| s.estaca);
        let ultima = calc.corredor.secoes().last().map(|s| s.estaca);
        Ok::<
            (
                String,
                Vec<String>,
                Vec<PecaBarragem>,
                usize,
                Option<Estaca>,
                Option<Estaca>,
                f64,
            ),
            ErroCli,
        >((
            calc.nome,
            calc.avisos,
            pecas,
            n_sec,
            primeira,
            ultima,
            projeto.comprimento_estaca,
        ))
    });

    let (nome_calc, avisos_calc, pecas, n_sec, primeira, ultima, comp) = match resposta {
        None => {
            avisos(host, &avisos_proj);
            host.push_error(&format!("{COMANDO}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Ok(r)) => r,
        Some(Err(erro)) => {
            avisos(host, &avisos_proj);
            avisos(host, &erro.avisos);
            host.push_error(&format!("{COMANDO}: {}", erro.mensagem));
            return;
        }
    };

    let n_entidades = match desenhar_secoes(host, &nome_calc, &pecas) {
        Ok(n) => n,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };

    let mut todos_avisos = avisos_proj;
    todos_avisos.extend(avisos_calc);
    avisos(host, &todos_avisos);

    let trecho = match (primeira, ultima) {
        (Some(a), Some(b)) => format!("{} a {}", estaca_texto(a, comp), estaca_texto(b, comp)),
        _ => String::from("-"),
    };
    host.push_info(&format!(
        "Seções da barragem «{nome_calc}» ({trecho}, {n_sec} seções): {n_entidades} entidades \
         em {CAMADA_BARRAGEM_SECOES}. Salve o desenho para guardar."
    ));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::barragem::{DadosBarragem, executar_com as gravar_barragem};
    use crate::teste_host::host_com_projeto;
    use std::collections::BTreeMap;

    #[test]
    fn desenha_secoes_barragem_em_trs_barragem_secoes() {
        let mut host = host_com_projeto("20", "");

        let mut campos = BTreeMap::new();
        campos.insert("nome".to_owned(), "Barragem S".to_owned());
        campos.insert("terreno".to_owned(), "TERRENO".to_owned());
        campos.insert("cota_crista".to_owned(), "15".to_owned());
        campos.insert("largura_crista".to_owned(), "6".to_owned());
        campos.insert("talude_montante".to_owned(), "2".to_owned());
        campos.insert("talude_jusante".to_owned(), "1,5".to_owned());
        campos.insert("material_casca".to_owned(), "enrocamento".to_owned());
        gravar_barragem(
            &mut host,
            DadosBarragem {
                campos,
                zonas: Vec::new(),
            },
        );

        executar_para(&mut host, Some("Barragem S".to_owned()));
        assert!(host.erros.is_empty(), "erros: {:?}", host.erros);
        let n_sec = host
            .doc
            .entities()
            .filter(|e| e.common().layer == CAMADA_BARRAGEM_SECOES)
            .count();
        assert!(n_sec > 0, "esperava entidades em {CAMADA_BARRAGEM_SECOES}");
    }
}

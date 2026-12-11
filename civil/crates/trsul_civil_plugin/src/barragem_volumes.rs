//! Comando `TRS_BARRAGEMVOLUMES`: calcula os volumes por material de uma barragem de aterro
//! (semissoma por estaca) em fio separado com pulso e exibe o painel lateral dedicado
//! (`br.trsul.civil.volumes_barragem`), com botão para exportar o CSV ao lado do DWG.

use std::sync::Mutex;
use std::time::Instant;

use civil_cli::barragem_do_projeto_com;
use ocs_plugin_api::dialog::{
    DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue, PanelDef,
};
use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand};

use crate::barragem::nomes_no_texto;
use crate::canal::avisos;
use crate::csv_saida::{gravar_ao_lado, nome_do_desenho};
use crate::ensecadeira::slug_do_nome;
use crate::importar_landxml::{Guarda, guardar, tirar};
use crate::painel::{
    MAX_LINHAS_PAINEL, estacas_do_volume, linhas_csv, marcar_falha, mostrar, sem_repetir,
};
use crate::projeto::{texto_do_desenho, vencido};
use crate::projeto_calculo::{entrada_obra_da_fonte, preparar_barragem};
use crate::pulso::com_pulso;

/// Comando do usuário para calcular e exibir volumes da barragem.
pub(crate) const COMANDO: &str = "TRS_BARRAGEMVOLUMES";
/// Comando interno despachado após a escolha da barragem na janela.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_BARRAGEMVOLUMES_EXECUTAR";
/// Comando acionado pelo botão «Exportar CSV» do painel de volumes da barragem.
pub(crate) const COMANDO_EXPORTAR_CSV: &str = "TRS_BARRAGEMVOLUMES_CSV";

/// Id do painel lateral dedicado aos volumes da barragem.
pub(crate) const PAINEL_VOLUMES_BARRAGEM: &str = "br.trsul.civil.volumes_barragem";
const TITULO_PAINEL: &str = "TRSul: volumes da barragem";
const LARGURA_PAINEL: f32 = 600.0;
const ID_SITUACAO: &str = "situacao";
const ID_ESCOLHA: &str = "barragem.escolha";

static PENDENTE_VOLUMES: Guarda<String> = Mutex::new(None);
static ULTIMO_CSV: Mutex<Option<(String, String)>> = Mutex::new(None);

#[derive(Debug)]
struct JanelaEscolherBarragemVolumes {
    nomes: Vec<String>,
}

impl JanelaEscolherBarragemVolumes {
    fn dialogo(&self) -> DialogDef {
        DialogDef::new(TITULO_PAINEL)
            .width(460.0)
            .with_row(DialogRow::single(DialogControl::InfoText {
                text: "O projeto possui mais de uma barragem. Escolha qual terá os volumes \
                       calculados por semissoma."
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

impl InteractiveCommand for JanelaEscolherBarragemVolumes {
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
                guardar(&PENDENTE_VOLUMES, Ok(escolhido));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

struct ColunaGrandeza {
    rotulo_total: String,
    cabecalho: String,
    col_area: usize,
    col_parcial: usize,
    col_acumulado: usize,
}

fn extrair_grandezas(cabecalho: &[String]) -> Vec<ColunaGrandeza> {
    let mut saida = Vec::new();
    let mut i = 3usize;
    while i + 2 < cabecalho.len() {
        let bruto = cabecalho.get(i).map_or("", String::as_str);
        let chave = bruto
            .strip_prefix("area_")
            .and_then(|s| s.strip_suffix("_m2"))
            .unwrap_or(bruto);
        let (rotulo_total, cab) = match chave {
            "limpeza" => ("Limpeza".to_owned(), "Limpeza".to_owned()),
            "trincheira" => ("Trincheira".to_owned(), "Trincheira".to_owned()),
            "tapete" => ("Tapete".to_owned(), "Tapete".to_owned()),
            "protecao_montante" => ("Proteção M".to_owned(), "Prot. M".to_owned()),
            "protecao_jusante" => ("Proteção J".to_owned(), "Prot. J".to_owned()),
            "casca" => ("Casca".to_owned(), "Casca".to_owned()),
            "aterro_total" => ("Aterro total".to_owned(), "Aterro total".to_owned()),
            outro => (format!("Aterro ({outro})"), outro.to_owned()),
        };
        saida.push(ColunaGrandeza {
            rotulo_total,
            cabecalho: cab,
            col_area: i,
            col_parcial: i + 1,
            col_acumulado: i + 2,
        });
        i += 3;
    }
    saida
}

fn celula(linha: &[String], i: usize) -> String {
    linha.get(i).cloned().unwrap_or_default()
}

fn tabela(id: &str, cabecalhos: Vec<String>, linhas: Vec<Vec<String>>) -> DialogControl {
    let n = cabecalhos.len();
    let rows = linhas
        .into_iter()
        .map(|mut linha| {
            linha.resize(n, String::new());
            linha
        })
        .collect();
    DialogControl::Table {
        id: id.to_owned(),
        label: None,
        headers: cabecalhos,
        rows,
        allow_add: false,
        allow_delete: false,
    }
}

fn info(texto: &str) -> DialogControl {
    DialogControl::InfoText {
        text: texto.to_owned(),
        align_h: None,
    }
}

pub(crate) fn montar_painel(nome_barragem: &str, csv: &str, situacao: &str) -> PanelDef {
    let todas = linhas_csv(csv);
    let cab = todas.first().map_or(&[][..], Vec::as_slice);
    let grandezas = extrair_grandezas(cab);
    let (estacas, total) = estacas_do_volume(csv);

    let linhas_totais: Vec<Vec<String>> = grandezas
        .iter()
        .map(|g| vec![g.rotulo_total.clone(), celula(&total, g.col_acumulado)])
        .collect();

    let mut cab_areas = vec!["Estaca".to_owned()];
    let mut cab_parciais = vec!["Estaca".to_owned()];
    let mut cab_acumulados = vec!["Estaca".to_owned()];
    for g in &grandezas {
        cab_areas.push(format!("{} (m²)", g.cabecalho));
        cab_parciais.push(format!("{} (m³)", g.cabecalho));
        cab_acumulados.push(format!("{} (m³)", g.cabecalho));
    }

    let cortadas = estacas.len() > MAX_LINHAS_PAINEL;
    let visiveis = estacas.iter().take(MAX_LINHAS_PAINEL);

    let mut rows_areas: Vec<Vec<String>> = visiveis
        .clone()
        .map(|l| {
            let mut r = vec![celula(l, 0)];
            r.extend(grandezas.iter().map(|g| celula(l, g.col_area)));
            r
        })
        .collect();
    let mut rows_parciais: Vec<Vec<String>> = visiveis
        .clone()
        .map(|l| {
            let mut r = vec![celula(l, 0)];
            r.extend(grandezas.iter().map(|g| celula(l, g.col_parcial)));
            r
        })
        .collect();
    let mut rows_acumulados: Vec<Vec<String>> = visiveis
        .map(|l| {
            let mut r = vec![celula(l, 0)];
            r.extend(grandezas.iter().map(|g| celula(l, g.col_acumulado)));
            r
        })
        .collect();

    if !total.is_empty() {
        let mut t_areas = vec!["TOTAL".to_owned()];
        t_areas.extend(grandezas.iter().map(|g| celula(&total, g.col_area)));
        rows_areas.push(t_areas);

        let mut t_parciais = vec!["TOTAL".to_owned()];
        t_parciais.extend(grandezas.iter().map(|g| celula(&total, g.col_parcial)));
        rows_parciais.push(t_parciais);

        let mut t_acum = vec!["TOTAL".to_owned()];
        t_acum.extend(grandezas.iter().map(|g| celula(&total, g.col_acumulado)));
        rows_acumulados.push(t_acum);
    }

    let mut painel = PanelDef::new(PAINEL_VOLUMES_BARRAGEM, TITULO_PAINEL)
        .with_width(LARGURA_PAINEL)
        .with_control(DialogControl::Label {
            id: ID_SITUACAO.to_owned(),
            text: situacao.to_owned(),
            align_h: None,
        })
        .with_control(info(&format!(
            "Barragem «{nome_barragem}» — totais (semissoma por estaca, m³)"
        )))
        .with_control(tabela(
            "totais",
            vec!["Grandeza".to_owned(), "Volume semissoma (m³)".to_owned()],
            linhas_totais,
        ));

    if cortadas {
        painel = painel.with_control(info(&format!(
            "Mostrando as primeiras {MAX_LINHAS_PAINEL} de {} estacas (todas estão no CSV)",
            estacas.len()
        )));
    }

    painel
        .with_control(info("Áreas por estaca (m²)"))
        .with_control(tabela("areas", cab_areas, rows_areas))
        .with_control(info("Volumes parciais por estaca (m³)"))
        .with_control(tabela("parciais", cab_parciais, rows_parciais))
        .with_control(info("Volumes acumulados por estaca (m³)"))
        .with_control(tabela("acumulados", cab_acumulados, rows_acumulados))
        .with_control(DialogControl::Button {
            id: "exportar_csv".to_owned(),
            label: "Exportar CSV".to_owned(),
            action: Some(COMANDO_EXPORTAR_CSV.to_owned()),
            align_h: None,
            width: None,
        })
        .with_control(DialogControl::Button {
            id: "recalcular".to_owned(),
            label: "Recalcular".to_owned(),
            action: Some(COMANDO.to_owned()),
            align_h: None,
            width: None,
        })
}

/// Comando `TRS_BARRAGEMVOLUMES`.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let texto = match texto_do_desenho(host) {
        Ok(Some(t)) => t,
        Ok(None) => {
            marcar_falha(host, PAINEL_VOLUMES_BARRAGEM);
            host.push_error(&format!(
                "{COMANDO}: o desenho não tem projeto gravado; rode TRS_BARRAGEM primeiro"
            ));
            return;
        }
        Err(motivo) => {
            marcar_falha(host, PAINEL_VOLUMES_BARRAGEM);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let nomes = nomes_no_texto(&texto);
    match nomes.as_slice() {
        [] => {
            marcar_falha(host, PAINEL_VOLUMES_BARRAGEM);
            host.push_error(&format!(
                "{COMANDO}: nenhuma barragem definida no desenho; rode TRS_BARRAGEM primeiro"
            ));
        }
        [unica] => executar_para(host, Some(unica.clone())),
        _ => host.start_interactive(Box::new(JanelaEscolherBarragemVolumes { nomes })),
    }
}

/// Comando interno `TRS_BARRAGEMVOLUMES_EXECUTAR`.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_VOLUMES) {
        Ok(p) => p,
        Err(()) => {
            marcar_falha(host, PAINEL_VOLUMES_BARRAGEM);
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let nome = match pendente {
        None => {
            marcar_falha(host, PAINEL_VOLUMES_BARRAGEM);
            host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
            return;
        }
        Some((inicio, _)) if vencido(inicio, Instant::now()) => {
            marcar_falha(host, PAINEL_VOLUMES_BARRAGEM);
            host.push_error(&format!(
                "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
            ));
            return;
        }
        Some((_, Err(motivo))) => {
            marcar_falha(host, PAINEL_VOLUMES_BARRAGEM);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Some((_, Ok(nome))) => nome,
    };
    executar_para(host, Some(nome));
}

/// Calcula os volumes da barragem escolhida em fio separado e mostra o painel lateral.
pub(crate) fn executar_para(host: &mut dyn HostApi, nome: Option<String>) {
    let preparada = match preparar_barragem(host, None, nome.as_deref()) {
        Ok(lido) => lido,
        Err(motivo) => {
            marcar_falha(host, PAINEL_VOLUMES_BARRAGEM);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let avisos_proj = preparada.avisos;
    let projeto = preparada.projeto;
    let fonte = preparada.fonte;
    let nome_eixo = preparada.nome_eixo;
    let nome_perfil = preparada.nome_perfil;
    let nome_exibicao = nome
        .clone()
        .or_else(|| projeto.barragens.first().map(|b| b.nome.clone()))
        .unwrap_or_else(|| "Barragem".to_owned());
    let alvo = nome.clone();
    let resposta = com_pulso(host, "calculando volumes da barragem", move || {
        let entrada = entrada_obra_da_fonte(
            &projeto,
            &fonte,
            nome_eixo.as_deref(),
            nome_perfil.as_deref(),
        )?;
        barragem_do_projeto_com(&projeto, alvo.as_deref(), &entrada)
    });

    let corpo = match resposta {
        None => {
            avisos(host, &avisos_proj);
            marcar_falha(host, PAINEL_VOLUMES_BARRAGEM);
            host.push_error(&format!("{COMANDO}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Ok(c)) => c,
        Some(Err(erro)) => {
            avisos(
                host,
                &sem_repetir(&[avisos_proj.as_slice(), erro.avisos.as_slice()]),
            );
            marcar_falha(host, PAINEL_VOLUMES_BARRAGEM);
            host.push_error(&format!("{COMANDO}: {}", erro.mensagem));
            return;
        }
    };

    let lista_avisos = sem_repetir(&[avisos_proj.as_slice(), corpo.avisos.as_slice()]);
    avisos(host, &lista_avisos);

    if let Ok(mut g) = ULTIMO_CSV.lock() {
        *g = Some((nome_exibicao.clone(), corpo.csv.clone()));
    }
    let (estacas, _) = estacas_do_volume(&corpo.csv);
    let arquivo = nome_do_desenho(host);
    let situacao = format!(
        "{arquivo} — barragem «{nome_exibicao}» — {} estacas — Semissoma",
        estacas.len()
    );
    let painel = montar_painel(&nome_exibicao, &corpo.csv, &situacao);
    if let Err(motivo) = mostrar(host, painel) {
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }
    host.push_info(&format!(
        "Volumes da barragem «{nome_exibicao}» exibidos no painel lateral."
    ));
}

/// Comando `TRS_BARRAGEMVOLUMES_CSV`: grava o último CSV calculado ao lado do DWG.
pub(crate) fn exportar_csv(host: &mut dyn HostApi) {
    let ultimo = match ULTIMO_CSV.lock() {
        Ok(g) => g.clone(),
        Err(_) => None,
    };
    let Some((nome, csv)) = ultimo else {
        host.push_error("calcule os volumes da barragem (TRS_BARRAGEMVOLUMES) antes de exportar");
        return;
    };
    let sufixo = format!("barragem-{}-volumes", slug_do_nome(&nome));
    let (texto, aviso) = gravar_ao_lado(host, &sufixo, &csv);
    if let Some(a) = aviso {
        avisos(host, &[a]);
    } else {
        host.push_info(&format!("{COMANDO_EXPORTAR_CSV}: {texto}"));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::barragem::{DadosBarragem, executar_com as gravar_barragem};
    use crate::teste_host::host_com_projeto;
    use std::collections::BTreeMap;

    #[test]
    fn volumes_barragem_abre_painel_dedicado() {
        let mut host = host_com_projeto("20", "");

        let mut campos = BTreeMap::new();
        campos.insert("nome".to_owned(), "Barragem V".to_owned());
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

        executar_para(&mut host, Some("Barragem V".to_owned()));
        assert!(host.erros.is_empty(), "erros: {:?}", host.erros);
        assert!(
            host.paineis.iter().any(|p| p.id == PAINEL_VOLUMES_BARRAGEM),
            "esperava painel {PAINEL_VOLUMES_BARRAGEM}"
        );
    }
}

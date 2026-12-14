//! Comando `TRS_ENSECADEIRAVOLUMES`: calcula os volumes por material de uma ensecadeira
//! (semissoma por estaca) em fio separado com pulso e exibe o painel lateral dedicado
//! (`br.trsul.civil.volumes_ensecadeira`), com botão para exportar o CSV ao lado do DWG.
//!
//! Somente leitura do desenho: não abre grupo de desfazer, não chama `set_dirty` e não recusa
//! desenhos com entidades `AECC_*` (exatamente como `TRS_VOLUMES`). Quando o projeto possui
//! apenas uma ensecadeira, executa diretamente; com mais de uma, abre janela de escolha e
//! despacha `TRS_ENSECADEIRAVOLUMES_EXECUTAR`.

use std::sync::Mutex;
use std::time::Instant;

use civil_cli::ensecadeira_do_projeto_com;
use ocs_plugin_api::dialog::{
    DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue, PanelDef,
};
use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand};

use crate::canal::avisos;
use crate::csv_saida::{gravar_ao_lado, nome_do_desenho};
use crate::ensecadeira::slug_do_nome;
use crate::importar_landxml::{Guarda, guardar, tirar};
use crate::painel::{
    MAX_LINHAS_PAINEL, estacas_do_volume, linhas_csv, marcar_falha, mostrar, sem_repetir,
};
use crate::projeto::vencido;
use crate::projeto_calculo::{
    entrada_obra_da_ensecadeira, ler_projeto_do_desenho, preparar_ensecadeira,
};
use crate::pulso::com_pulso;

/// Comando do usuário para calcular e exibir volumes da ensecadeira.
pub(crate) const COMANDO: &str = "TRS_ENSECADEIRAVOLUMES";
/// Comando interno despachado após a escolha da ensecadeira na janela.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ENSECADEIRAVOLUMES_EXECUTAR";
/// Comando acionado pelo botão «Exportar CSV» do painel de volumes da ensecadeira.
pub(crate) const COMANDO_EXPORTAR_CSV: &str = "TRS_ENSECADEIRAVOLUMES_CSV";

/// Id do painel lateral dedicado aos volumes da ensecadeira.
pub(crate) const PAINEL_VOLUMES_ENSECADEIRA: &str = "br.trsul.civil.volumes_ensecadeira";
/// Título do painel lateral.
const TITULO_PAINEL: &str = "TRSul: volumes da ensecadeira";
/// Largura do painel lateral, em pixels lógicos (igual a `painel.rs`).
const LARGURA_PAINEL: f32 = 600.0;
/// Id do controle `Label` da situação (para `marcar_falha`).
const ID_SITUACAO: &str = "situacao";
/// Id do controle de escolha na janela de seleção.
const ID_ESCOLHA: &str = "ensecadeira.escolha";

/// Nome escolhido na janela, aguardando `TRS_ENSECADEIRAVOLUMES_EXECUTAR`.
static PENDENTE_VOLUMES: Guarda<String> = Mutex::new(None);
/// Último resultado `(nome, csv)` calculado, usado pelo botão «Exportar CSV».
static ULTIMO_CSV: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Janela de escolha de ensecadeira quando o projeto define mais de uma.
#[derive(Debug)]
pub(crate) struct JanelaEscolherEnsecadeiraVolumes {
    /// Nomes das ensecadeiras disponíveis no projeto, na ordem de definição.
    pub(crate) nomes: Vec<String>,
}

impl JanelaEscolherEnsecadeiraVolumes {
    fn dialogo(&self) -> DialogDef {
        DialogDef::new(TITULO_PAINEL)
            .width(460.0)
            .with_row(DialogRow::single(DialogControl::InfoText {
                text: "O projeto possui mais de uma ensecadeira. Escolha qual terá os volumes \
                       calculados por semissoma."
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

impl InteractiveCommand for JanelaEscolherEnsecadeiraVolumes {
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

/// Uma grandeza (material, limpeza, trincheira ou aterro total) identificada no cabeçalho do CSV.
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

/// Monta o painel lateral puro `TRSul: volumes da ensecadeira` a partir do CSV devolvido por
/// `civil_cli::ensecadeira_do_projeto`.
pub(crate) fn painel_volumes_ensecadeira(nome: &str, csv: &str, situacao: &str) -> PanelDef {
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

    let mut painel = PanelDef::new(PAINEL_VOLUMES_ENSECADEIRA, TITULO_PAINEL)
        .with_width(LARGURA_PAINEL)
        .with_control(DialogControl::Label {
            id: ID_SITUACAO.to_owned(),
            text: situacao.to_owned(),
            align_h: None,
        })
        .with_control(info(&format!(
            "Ensecadeira «{nome}» — totais (semissoma por estaca, m³)"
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

/// Sufixo do arquivo CSV gerado para uma ensecadeira: `ensecadeira-<slug>-volumes`, produzindo
/// `<desenho>-ensecadeira-<slug>-volumes.csv`.
pub(crate) fn sufixo_csv_ensecadeira(nome: &str) -> String {
    format!("ensecadeira-{}-volumes", slug_do_nome(nome))
}

fn guardar_ultimo_csv(nome: String, csv: String) {
    if let Ok(mut g) = ULTIMO_CSV.lock() {
        *g = Some((nome, csv));
    }
}

fn ler_ultimo_csv() -> Option<(String, String)> {
    ULTIMO_CSV.lock().ok().and_then(|g| g.clone())
}

/// Comando `TRS_ENSECADEIRAVOLUMES`: executa direto se houver 1 ensecadeira ou abre escolha se
/// houver mais de uma. Somente leitura do desenho.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let projeto = match ler_projeto_do_desenho(host) {
        Ok(lido) => lido,
        Err(motivo) => {
            marcar_falha(host, PAINEL_VOLUMES_ENSECADEIRA);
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
            marcar_falha(host, PAINEL_VOLUMES_ENSECADEIRA);
            host.push_error(&format!(
                "{COMANDO}: o projeto não define nenhuma ensecadeira; rode TRS_ENSECADEIRA primeiro"
            ));
        }
        [unica] => {
            executar_com(host, unica);
        }
        _ => {
            host.start_interactive(Box::new(JanelaEscolherEnsecadeiraVolumes { nomes }));
        }
    }
}

/// Comando interno `TRS_ENSECADEIRAVOLUMES_EXECUTAR`: consome a escolha da janela e calcula.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_VOLUMES) {
        Ok(p) => p,
        Err(()) => {
            marcar_falha(host, PAINEL_VOLUMES_ENSECADEIRA);
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let Some((instante, resultado)) = pendente else {
        marcar_falha(host, PAINEL_VOLUMES_ENSECADEIRA);
        host.push_error(&format!(
            "{COMANDO}: nenhum pedido ativo; rode {COMANDO} primeiro"
        ));
        return;
    };
    if vencido(instante, Instant::now()) {
        marcar_falha(host, PAINEL_VOLUMES_ENSECADEIRA);
        host.push_error(&format!(
            "{COMANDO}: pedido expirado; rode {COMANDO} de novo"
        ));
        return;
    }
    let nome = match resultado {
        Ok(n) => n,
        Err(motivo) => {
            marcar_falha(host, PAINEL_VOLUMES_ENSECADEIRA);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    executar_com(host, &nome);
}

/// Calcula os volumes da ensecadeira `nome` a partir do projeto salvo no DWG e exibe o painel.
pub(crate) fn executar_com(host: &mut dyn HostApi, nome: &str) {
    let preparada = match preparar_ensecadeira(host, None, Some(nome)) {
        Ok(lido) => lido,
        Err(motivo) => {
            marcar_falha(host, PAINEL_VOLUMES_ENSECADEIRA);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };

    let avisos_do_projeto = preparada.avisos;
    let para_o_fio = preparada.projeto;
    let fonte = preparada.fonte;
    let nome_eixo = preparada.nome_eixo;
    let nome_perfil = preparada.nome_perfil;

    let nome_real = para_o_fio
        .ensecadeiras
        .iter()
        .find(|e| e.nome == nome || e.id == nome)
        .map_or_else(|| nome.to_owned(), |e| e.nome.clone());

    let alvo = nome_real.clone();
    let calculado = com_pulso(host, "calculando volumes da ensecadeira", move || {
        let entrada = entrada_obra_da_ensecadeira(
            &para_o_fio,
            &alvo,
            &fonte,
            nome_eixo.as_deref(),
            nome_perfil.as_deref(),
        )?;
        ensecadeira_do_projeto_com(&para_o_fio, Some(&alvo), &entrada)
    });

    let corpo = match calculado {
        None => {
            avisos(host, &avisos_do_projeto);
            marcar_falha(host, PAINEL_VOLUMES_ENSECADEIRA);
            host.push_error(&format!("{COMANDO}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Err(erro)) => {
            avisos(
                host,
                &sem_repetir(&[avisos_do_projeto.as_slice(), erro.avisos.as_slice()]),
            );
            marcar_falha(host, PAINEL_VOLUMES_ENSECADEIRA);
            host.push_error(&format!("{COMANDO}: {}", erro.mensagem));
            return;
        }
        Some(Ok(c)) => c,
    };

    guardar_ultimo_csv(nome_real.clone(), corpo.csv.clone());

    let lista_avisos = sem_repetir(&[avisos_do_projeto.as_slice(), corpo.avisos.as_slice()]);
    avisos(host, &lista_avisos);

    let (estacas, total) = estacas_do_volume(&corpo.csv);
    let arquivo = nome_do_desenho(host);
    let situacao = format!(
        "{arquivo} — ensecadeira «{nome_real}» — {} estacas — Semissoma",
        estacas.len()
    );
    let painel = painel_volumes_ensecadeira(&nome_real, &corpo.csv, &situacao);
    if let Err(motivo) = mostrar(host, painel) {
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }

    let primeira = estacas
        .first()
        .and_then(|l| l.first().cloned())
        .unwrap_or_default();
    let ultima = estacas
        .last()
        .and_then(|l| l.first().cloned())
        .unwrap_or_default();
    let aterro_total = total.last().cloned().unwrap_or_default();
    host.push_info(&format!(
        "{COMANDO}: ensecadeira «{nome_real}» — {} estacas de {primeira} a {ultima}; \
         aterro total {aterro_total} m³ (semissoma); painel «{TITULO_PAINEL}»",
        estacas.len()
    ));
}

/// Comando `TRS_ENSECADEIRAVOLUMES_CSV`: grava o último CSV calculado ao lado do DWG com BOM UTF-8,
/// ou avisa para salvar o desenho quando ainda não foi salvo.
pub(crate) fn exportar_csv(host: &mut dyn HostApi) {
    let Some((nome, csv)) = ler_ultimo_csv() else {
        host.push_error(&format!(
            "{COMANDO_EXPORTAR_CSV}: nenhum cálculo de ensecadeira disponível; rode {COMANDO} primeiro"
        ));
        return;
    };
    let sufixo = sufixo_csv_ensecadeira(&nome);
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
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::*;
    use crate::painel::AVISO_FALHOU;
    use crate::teste_host::{FakeHost, host_com_projeto};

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

    fn tabela_do_painel(p: &PanelDef, id: &str) -> Option<(Vec<String>, Vec<Vec<String>>)> {
        p.controls.iter().find_map(|c| match c {
            DialogControl::Table {
                id: i,
                headers,
                rows,
                ..
            } if i == id => Some((headers.clone(), rows.clone())),
            _ => None,
        })
    }

    #[test]
    fn painel_puro_monta_totais_tabelas_total_e_botao_csv() {
        let csv = concat!(
            "estaca;estaca_m;metodo;area_argila_m2;parcial_argila_m3;acumulado_argila_m3;",
            "area_enrocamento_m2;parcial_enrocamento_m3;acumulado_enrocamento_m3;",
            "area_limpeza_m2;parcial_limpeza_m3;acumulado_limpeza_m3;",
            "area_trincheira_m2;parcial_trincheira_m3;acumulado_trincheira_m3;",
            "area_aterro_total_m2;parcial_aterro_total_m3;acumulado_aterro_total_m3\n",
            "0+00,000;0,000;Semissoma;80,000;0,000;0,000;155,000;0,000;0,000;0,000;0,000;0,000;0,000;0,000;0,000;235,000;0,000;0,000\n",
            "5+00,000;100,000;Semissoma;80,000;8000,000;8000,000;155,000;15500,000;15500,000;0,000;0,000;0,000;0,000;0,000;0,000;235,000;23500,000;23500,000\n",
            "TOTAL;;Semissoma;;8000,000;8000,000;;15500,000;15500,000;;0,000;0,000;;0,000;0,000;;23500,000;23500,000\n"
        );
        let p = painel_volumes_ensecadeira("Montante", csv, "teste.dwg — 2 estacas");
        assert_eq!(p.id, PAINEL_VOLUMES_ENSECADEIRA);
        assert_eq!(p.title, TITULO_PAINEL);

        let (cab_tot, rows_tot) = tabela_do_painel(&p, "totais").unwrap();
        assert_eq!(cab_tot, vec!["Grandeza", "Volume semissoma (m³)"]);
        assert_eq!(rows_tot.len(), 5);
        assert_eq!(rows_tot[0], vec!["Aterro (argila)", "8000,000"]);
        assert_eq!(rows_tot[1], vec!["Aterro (enrocamento)", "15500,000"]);
        assert_eq!(rows_tot[2], vec!["Limpeza", "0,000"]);
        assert_eq!(rows_tot[3], vec!["Trincheira", "0,000"]);
        assert_eq!(rows_tot[4], vec!["Aterro total", "23500,000"]);

        let (_, rows_parc) = tabela_do_painel(&p, "parciais").unwrap();
        assert_eq!(rows_parc.len(), 3, "2 estacas + linha TOTAL");
        assert_eq!(rows_parc[2][0], "TOTAL");
        assert_eq!(rows_parc[2][1], "8000,000");

        let tem_botao_csv = p.controls.iter().any(|c| {
            matches!(
                c,
                DialogControl::Button { id, action: Some(a), .. }
                    if id == "exportar_csv" && a == COMANDO_EXPORTAR_CSV
            )
        });
        assert!(tem_botao_csv, "painel deve conter botão Exportar CSV");
    }

    #[test]
    fn painel_corta_em_500_estacas_com_aviso() {
        let mut csv = String::from(
            "estaca;estaca_m;metodo;area_enrocamento_m2;parcial_enrocamento_m3;acumulado_enrocamento_m3;\
             area_limpeza_m2;parcial_limpeza_m3;acumulado_limpeza_m3;\
             area_trincheira_m2;parcial_trincheira_m3;acumulado_trincheira_m3;\
             area_aterro_total_m2;parcial_aterro_total_m3;acumulado_aterro_total_m3\n",
        );
        for i in 0..510 {
            csv.push_str(&format!(
                "{i}+00,000;{i},000;Semissoma;10,000;10,000;10,000;0,000;0,000;0,000;0,000;0,000;0,000;10,000;10,000;10,000\n"
            ));
        }
        csv.push_str(
            "TOTAL;;Semissoma;;5100,000;5100,000;;0,000;0,000;;0,000;0,000;;5100,000;5100,000\n",
        );

        let p = painel_volumes_ensecadeira("Longa", &csv, "ok");
        let (_, rows_acum) = tabela_do_painel(&p, "acumulados").unwrap();
        assert_eq!(
            rows_acum.len(),
            MAX_LINHAS_PAINEL + 1,
            "500 estacas + TOTAL"
        );
        assert_eq!(rows_acum.last().unwrap()[0], "TOTAL");
        let tem_aviso = p.controls.iter().any(|c| {
            matches!(
                c,
                DialogControl::InfoText { text, .. }
                    if text.contains("Mostrando as primeiras 500 de 510 estacas")
            )
        });
        assert!(tem_aviso);
    }

    #[test]
    fn uma_ensecadeira_executa_direto_somente_leitura_e_trava_tabelas() {
        let extra = bloco_ensecadeira("montante", "Montante", "15");
        let mut h = host_com_projeto("50", &extra);
        despachar(&mut h);

        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.janelas, 0);
        assert!(
            !h.eventos.iter().any(|e| e.starts_with("begin:")),
            "TRS_ENSECADEIRAVOLUMES é somente leitura"
        );
        assert!(!h.sujo, "não deve marcar o desenho como sujo");
        assert!(
            h.paineis.iter().any(|p| p.id == PAINEL_VOLUMES_ENSECADEIRA),
            "painel deve ser registrado"
        );
        // Todas as tabelas do painel devem ser travadas via Enabled(false).
        let travadas = h.atualizacoes.iter().any(|(id, mapa)| {
            id == PAINEL_VOLUMES_ENSECADEIRA
                && matches!(mapa.get("totais"), Some(DialogValue::Enabled(false)))
                && matches!(mapa.get("areas"), Some(DialogValue::Enabled(false)))
                && matches!(mapa.get("parciais"), Some(DialogValue::Enabled(false)))
                && matches!(mapa.get("acumulados"), Some(DialogValue::Enabled(false)))
        });
        assert!(travadas, "{:?}", h.atualizacoes);
    }

    #[test]
    fn varias_ensecadeiras_abrem_janela_de_escolha_e_despacham_executar() {
        let mut extra = bloco_ensecadeira("montante", "Montante", "15");
        extra.push_str(&bloco_ensecadeira("jusante", "Jusante", "14"));
        let mut h = host_com_projeto("50", &extra);

        despachar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.janelas, 1, "deve abrir janela de escolha");
        let mut cmd = JanelaEscolherEnsecadeiraVolumes {
            nomes: vec!["Montante".to_owned(), "Jusante".to_owned()],
        };
        let mut resp = HashMap::new();
        resp.insert(
            ID_ESCOLHA.to_owned(),
            DialogValue::Choice {
                index: 1,
                text: "Jusante".to_owned(),
            },
        );
        let passo = cmd.on_dialog_response(DialogResponse::Submitted(resp));
        assert!(matches!(passo, CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR));

        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos.iter().any(|i| i.contains("ensecadeira «Jusante»")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn exportar_csv_grava_com_bom_ao_lado_do_dwg_e_avisa_se_nao_salvo() {
        let extra = bloco_ensecadeira("montante", "Montante", "15");
        let mut h = host_com_projeto("50", &extra);
        executar_com(&mut h, "Montante");
        assert!(h.erros.is_empty(), "{:?}", h.erros);

        // Sem caminho do DWG: avisa para salvar o desenho.
        h.caminho = None;
        h.infos.clear();
        exportar_csv(&mut h);
        assert!(
            h.infos
                .iter()
                .any(|a| a.contains("o desenho ainda não foi salvo")),
            "{:?}",
            h.infos
        );

        // Com caminho do DWG salvo: grava <desenho>-ensecadeira-montante-volumes.csv com BOM UTF-8.
        let dir = std::env::temp_dir().join(format!("trsul_ens_vol_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dwg: PathBuf = dir.join("usina_teste.dwg");
        h.caminho = Some(dwg);
        h.infos.clear();

        exportar_csv(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            !h.infos.iter().any(|i| i.starts_with("aviso:")),
            "{:?}",
            h.infos
        );

        let esperado = dir.join("usina_teste-ensecadeira-montante-volumes.csv");
        let bytes = std::fs::read(&esperado).expect("CSV deve existir");
        assert!(
            bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
            "CSV deve começar com BOM UTF-8"
        );
        let texto = String::from_utf8(bytes[3..].to_vec()).unwrap();
        assert!(texto.starts_with("estaca;estaca_m;metodo;"));
        assert!(texto.contains("\nTOTAL;"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sem_projeto_recusa_e_marca_falha_no_painel() {
        let mut h = FakeHost::default();
        despachar(&mut h);
        assert!(!h.erros.is_empty());
        assert!(h.atualizacoes.iter().any(|(id, mapa)| {
            id == PAINEL_VOLUMES_ENSECADEIRA
                && matches!(mapa.get(ID_SITUACAO), Some(DialogValue::Text(t)) if t == AVISO_FALHOU)
        }));
    }
}

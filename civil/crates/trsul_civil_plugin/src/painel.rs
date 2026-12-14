//! Painéis laterais de resultado (passo 4D, D1): volumes e hidráulica.
//!
//! A montagem é pura (sem `HostApi`), exceto `mostrar` e `marcar_falha`, que falam com a base. Os
//! números dos painéis são os textos do CSV do `civil_cli`, célula por célula; aqui nunca se formata
//! número. As tabelas vêm travadas (`Enabled(false)`), porque o painel mostra resultado, não edita.

use std::collections::HashMap;

use ocs_plugin_api::dialog::{DialogControl, DialogValue, PanelDef};
use ocs_plugin_api::host::HostApi;

/// Id do painel de volumes (um por programa, não por desenho).
pub(crate) const PAINEL_VOLUMES: &str = "br.trsul.civil.volumes";
/// Id do painel de volumes de acesso.
pub(crate) const PAINEL_ACESSO_VOLUMES: &str = "br.trsul.civil.acesso";
/// Id do painel de hidráulica (um por programa, não por desenho).
pub(crate) const PAINEL_HIDRAULICA: &str = "br.trsul.civil.hidraulica";
/// Id do painel de volumes da cava (um por programa, não por desenho).
pub(crate) const PAINEL_CAVA: &str = "br.trsul.civil.cava";
/// Estacas mostradas nas tabelas por estaca; acima disso o painel corta e diz quantas há.
pub(crate) const MAX_LINHAS_PAINEL: usize = 500;
/// Situação que o painel recebe quando o último cálculo falhou.
pub(crate) const AVISO_FALHOU: &str =
    "ATENÇÃO: o último cálculo falhou; os números abaixo são da rodada anterior";

/// Id do `Label` da situação (o `update_panel` o usa para trocar o texto).
const SITUACAO: &str = "situacao";
/// Largura dos dois painéis, em pixels lógicos (o máximo que a base aceita).
const LARGURA: f32 = 600.0;
/// Grandezas das superfícies: (nome no CSV, rótulo na tabela de totais).
const GRANDEZAS: [(&str, &str); 5] = [
    ("corte_total", "Corte total"),
    ("corte_solo", "Corte em solo"),
    ("corte_rocha", "Corte em rocha"),
    ("aterro", "Aterro"),
    ("revestimento", "Revestimento"),
];
/// Colunas da linha `TOTAL` do CSV de volume com o acumulado de cada grandeza de `GRANDEZAS`.
const COLUNAS_TOTAL_ACUMULADO: [usize; 5] = [12, 13, 14, 15, 16];

/// Linhas de um bloco CSV: corta em `\n`, descarta linhas vazias e corta cada linha em `;`.
pub(crate) fn linhas_csv(csv: &str) -> Vec<Vec<String>> {
    csv.split('\n')
        .filter(|linha| !linha.trim().is_empty())
        .map(|linha| linha.split(';').map(str::to_owned).collect())
        .collect()
}

/// Junta listas de avisos na ordem de primeira aparição, sem repetir texto.
pub(crate) fn sem_repetir(listas: &[&[String]]) -> Vec<String> {
    let mut saida: Vec<String> = Vec::new();
    for lista in listas {
        for item in lista.iter() {
            if !saida.contains(item) {
                saida.push(item.clone());
            }
        }
    }
    saida
}

/// Célula `i` da linha; ausente é texto vazio.
fn celula(linha: &[String], i: usize) -> String {
    linha.get(i).cloned().unwrap_or_default()
}

/// As células das colunas dadas, na ordem dada.
fn escolhe(linha: &[String], colunas: &[usize]) -> Vec<String> {
    colunas.iter().map(|&i| celula(linha, i)).collect()
}

/// Estacas e a linha `TOTAL` de um CSV de volume (sem o cabeçalho). Sem `TOTAL` no fim, a linha
/// de total vem vazia.
pub(crate) fn estacas_do_volume(volumes_csv: &str) -> (Vec<Vec<String>>, Vec<String>) {
    let mut dados: Vec<Vec<String>> = linhas_csv(volumes_csv).into_iter().skip(1).collect();
    let ultima_e_total = dados
        .last()
        .is_some_and(|l| l.first().is_some_and(|c| c.as_str() == "TOTAL"));
    let total = if ultima_e_total {
        dados.pop().unwrap_or_default()
    } else {
        Vec::new()
    };
    (dados, total)
}

/// Separa o bloco do canal do bloco do circuito, que vem depois do primeiro `\n\n`.
pub(crate) fn blocos_da_hidraulica(csv: &str) -> (&str, Option<&str>) {
    match csv.split_once("\n\n") {
        Some((canal, circuito)) => (canal, Some(circuito)),
        None => (csv, None),
    }
}

/// Um `InfoText` sem alinhamento próprio.
fn info(texto: &str) -> DialogControl {
    DialogControl::InfoText {
        text: texto.to_owned(),
        align_h: None,
    }
}

/// Uma `Table` sem rótulo e sem edição de linhas. Cada linha é completada ou cortada até o número
/// de cabeçalhos (o `civil_cli` já dá o número certo; isto só evita índice fora da tabela).
fn tabela(id: &str, cabecalhos: &[&str], linhas: Vec<Vec<String>>) -> DialogControl {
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
        headers: cabecalhos.iter().map(|c| (*c).to_owned()).collect(),
        rows,
        allow_add: false,
        allow_delete: false,
    }
}

/// O `Label` da situação.
fn situacao_do_painel(situacao: &str) -> DialogControl {
    DialogControl::Label {
        id: SITUACAO.to_owned(),
        text: situacao.to_owned(),
        align_h: None,
    }
}

/// Nome do material no CSV de superfícies, ou o próprio texto se não for uma das grandezas.
fn nome_da_grandeza(csv: &str) -> String {
    GRANDEZAS
        .iter()
        .find(|(chave, _)| *chave == csv)
        .map_or_else(|| csv.to_owned(), |(_, nome)| (*nome).to_owned())
}

/// Linhas da tabela de totais: as do CSV de superfícies (trocando só a coluna 0), ou, sem elas, as
/// cinco grandezas com o acumulado da linha `TOTAL` na coluna 1.
fn linhas_totais(superficies: Result<&str, &str>, total: &[String]) -> Vec<Vec<String>> {
    match superficies {
        Ok(csv) => linhas_csv(csv)
            .into_iter()
            .skip(1)
            .map(|mut linha| {
                if let Some(primeira) = linha.first_mut() {
                    let nome = nome_da_grandeza(primeira);
                    *primeira = nome;
                }
                linha
            })
            .collect(),
        Err(_) => GRANDEZAS
            .iter()
            .zip(COLUNAS_TOTAL_ACUMULADO)
            .map(|((_, nome), coluna)| {
                vec![
                    (*nome).to_owned(),
                    celula(total, coluna),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ]
            })
            .collect(),
    }
}

/// Painel de volumes: totais por material, depois as tabelas por estaca (áreas, parciais e
/// acumulados), com a linha `TOTAL` no fim. `superficies` é o CSV do volume entre superfícies, ou
/// o motivo da falha; na falha, a tabela de totais sai da semissoma (linha `TOTAL`).
#[cfg(test)]
pub(crate) fn painel_volumes(
    volumes_csv: &str,
    superficies: Result<&str, &str>,
    situacao: &str,
) -> PanelDef {
    painel_volumes_em(
        PAINEL_VOLUMES,
        "TRSul: volumes",
        "TRS_VOLUMES",
        volumes_csv,
        superficies,
        situacao,
    )
}

/// Versão parametrizada do painel de volumes (canal ou acesso).
pub(crate) fn painel_volumes_em(
    id: &str,
    titulo: &str,
    comando_recalcular: &str,
    volumes_csv: &str,
    superficies: Result<&str, &str>,
    situacao: &str,
) -> PanelDef {
    let (estacas, total) = estacas_do_volume(volumes_csv);
    let cortou = estacas.len() > MAX_LINHAS_PAINEL;
    let mut linhas: Vec<Vec<String>> = estacas.iter().take(MAX_LINHAS_PAINEL).cloned().collect();
    if !total.is_empty() {
        linhas.push(total.clone());
    }

    let mut painel = PanelDef::new(id, titulo)
        .with_width(LARGURA)
        .with_control(situacao_do_painel(situacao))
        .with_control(info(
            "Totais por material (m³). Diferença = TIN descontado contra a semissoma.",
        ))
        .with_control(tabela(
            "totais",
            &[
                "Material",
                "Semissoma",
                "TIN bruto",
                "Cunha",
                "TIN descontado",
                "Dif. (%)",
            ],
            linhas_totais(superficies, &total),
        ))
        .with_control(info(
            "Por estaca: áreas (m²), volumes parciais e acumulados (m³). Igual ao CSV.",
        ));
    if cortou {
        painel = painel.with_control(info(&format!(
            "Mostrando {MAX_LINHAS_PAINEL} de {} estacas; a tabela completa está no CSV.",
            estacas.len()
        )));
    }
    painel = painel
        .with_control(tabela(
            "areas",
            &[
                "Estaca",
                "Estaca (m)",
                "Corte total",
                "Corte solo",
                "Corte rocha",
                "Aterro",
                "Revest.",
            ],
            linhas
                .iter()
                .map(|l| escolhe(l, &[0, 1, 2, 3, 4, 5, 6]))
                .collect(),
        ))
        .with_control(tabela(
            "parciais",
            &[
                "Estaca",
                "Corte total",
                "Corte solo",
                "Corte rocha",
                "Aterro",
                "Revest.",
            ],
            linhas
                .iter()
                .map(|l| escolhe(l, &[0, 7, 8, 9, 10, 11]))
                .collect(),
        ))
        .with_control(tabela(
            "acumulados",
            &[
                "Estaca",
                "Corte total",
                "Corte solo",
                "Corte rocha",
                "Aterro",
                "Revest.",
            ],
            linhas
                .iter()
                .map(|l| escolhe(l, &[0, 12, 13, 14, 15, 16]))
                .collect(),
        ));
    let material = celula(&total, 17);
    if !material.is_empty() {
        painel = painel.with_control(info(&format!("Material do revestimento: {material}")));
    }
    painel.with_control(DialogControl::Button {
        id: "recalcular".to_owned(),
        label: "Recalcular".to_owned(),
        action: Some(comando_recalcular.to_owned()),
        align_h: None,
        width: None,
    })
}

/// Painel de hidráulica: trechos do canal, resultados, adução (se houver) e o botão de alterar.
/// `erro_aducao` é a mensagem quando a adução não foi calculada.
pub(crate) fn painel_hidraulica(
    hidraulica_csv: &str,
    situacao: &str,
    erro_aducao: Option<&str>,
) -> PanelDef {
    let (canal, circuito) = blocos_da_hidraulica(hidraulica_csv);
    let trechos: Vec<Vec<String>> = linhas_csv(canal).into_iter().skip(1).collect();
    let linhas_circuito: Vec<Vec<String>> = circuito
        .map(|bloco| linhas_csv(bloco).into_iter().skip(1).collect())
        .unwrap_or_default();
    let texto_aducao = match (circuito.is_some(), erro_aducao) {
        (true, _) => "Adução: perdas de carga do circuito.".to_owned(),
        (false, Some(motivo)) => format!("Adução: não calculada. {motivo}"),
        (false, None) => "Adução: o projeto não tem adução.".to_owned(),
    };
    PanelDef::new(PAINEL_HIDRAULICA, "TRSul: hidráulica")
        .with_width(LARGURA)
        .with_control(situacao_do_painel(situacao))
        .with_control(info(
            "Canal de desvio: um trecho por rampa do perfil (Manning, escoamento uniforme).",
        ))
        .with_control(tabela(
            "trechos",
            &[
                "Estaca inicial",
                "Estaca final",
                "Compr. (m)",
                "Decliv. (m/m)",
                "n",
                "Larg. fundo (m)",
                "Talude esq.",
                "Talude dir.",
                "Altura máx. (m)",
            ],
            trechos
                .iter()
                .map(|l| escolhe(l, &[0, 1, 2, 3, 4, 5, 6, 7, 8]))
                .collect(),
        ))
        .with_control(tabela(
            "resultados",
            &[
                "Estaca inicial",
                "Prof. normal (m)",
                "Prof. crítica (m)",
                "Velocidade (m/s)",
                "Froude",
                "Regime",
                "Folga (m)",
                "Perda (m)",
                "Erro",
            ],
            trechos
                .iter()
                .map(|l| escolhe(l, &[0, 9, 10, 11, 12, 13, 14, 15, 16]))
                .collect(),
        ))
        .with_control(info(&texto_aducao))
        .with_control(tabela(
            "circuito",
            &["Elemento", "Tipo", "Perda (m)", "Aviso"],
            linhas_circuito,
        ))
        .with_control(DialogControl::Button {
            id: "dados".to_owned(),
            label: "Alterar vazão, n e adução".to_owned(),
            action: Some("TRS_HIDRAULICA".to_owned()),
            align_h: None,
            width: None,
        })
}

/// Texto da situação do volume: arquivo, número de estacas e faixa, o texto do CSV e, se o volume
/// entre superfícies falhou, o aviso de TIN não calculado.
pub(crate) fn situacao_volumes(
    arquivo: &str,
    volumes_csv: &str,
    csv_texto: &str,
    tin_falhou: bool,
) -> String {
    let (estacas, _) = estacas_do_volume(volumes_csv);
    let primeira = estacas.first().map_or_else(String::new, |l| celula(l, 0));
    let ultima = estacas.last().map_or_else(String::new, |l| celula(l, 0));
    let mut texto = format!(
        "{arquivo} · {} estacas de {primeira} a {ultima} · {csv_texto}",
        estacas.len()
    );
    if tin_falhou {
        texto.push_str(" · TIN × TIN não calculado");
    }
    texto
}

/// Texto da situação da hidráulica: arquivo, trechos e quantos têm erro, o texto do CSV e, se a
/// adução falhou, o aviso.
pub(crate) fn situacao_hidraulica(
    arquivo: &str,
    hidraulica_csv: &str,
    csv_texto: &str,
    aducao_com_erro: bool,
) -> String {
    let (canal, _) = blocos_da_hidraulica(hidraulica_csv);
    let trechos: Vec<Vec<String>> = linhas_csv(canal).into_iter().skip(1).collect();
    let com_erro = trechos
        .iter()
        .filter(|t| t.get(16).is_some_and(|c| !c.is_empty()))
        .count();
    let mut texto = format!(
        "{arquivo} · {} trechos, {com_erro} com erro · {csv_texto}",
        trechos.len()
    );
    if aducao_com_erro {
        texto.push_str(" · adução com erro");
    }
    texto
}

/// Id de cada `Table` do painel, na ordem.
pub(crate) fn ids_das_tabelas(painel: &PanelDef) -> Vec<String> {
    painel
        .controls
        .iter()
        .filter_map(|controle| match controle {
            DialogControl::Table { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

/// Registra o painel, trava as tabelas e mostra. Qualquer `false` da base vira erro.
pub(crate) fn mostrar(host: &mut dyn HostApi, painel: PanelDef) -> Result<(), String> {
    let id = painel.id.clone();
    let titulo = painel.title.clone();
    let travadas: HashMap<String, DialogValue> = ids_das_tabelas(&painel)
        .into_iter()
        .map(|tabela| (tabela, DialogValue::Enabled(false)))
        .collect();
    let recusa = || format!("a base recusou o painel «{titulo}»");
    if !host.register_panel(painel) {
        return Err(recusa());
    }
    if !host.update_panel(&id, travadas) {
        return Err(recusa());
    }
    if !host.toggle_panel(&id, Some(true)) {
        return Err(recusa());
    }
    Ok(())
}

/// Painel de volumes da cava (`br.trsul.civil.cava`): totais (corte, solo, rocha, acima do
/// terreno, regularização e conferência por fatias) e tabela por patamar.
pub(crate) fn painel_cava(cava_csv: &str, situacao: &str) -> PanelDef {
    let (bloco_totais, bloco_patamares) = blocos_da_hidraulica(cava_csv);
    let totais: Vec<Vec<String>> = linhas_csv(bloco_totais).into_iter().skip(1).collect();
    let patamares: Vec<Vec<String>> = bloco_patamares
        .map(|b| linhas_csv(b).into_iter().skip(1).collect())
        .unwrap_or_default();
    PanelDef::new(PAINEL_CAVA, "TRSul: volumes da cava")
        .with_width(LARGURA)
        .with_control(situacao_do_painel(situacao))
        .with_control(info(
            "Volumes da cava por contorno (m³) e conferência independente por fatias.",
        ))
        .with_control(tabela(
            "totais_cava",
            &["Grandeza", "Valor (m³ / %)"],
            totais,
        ))
        .with_control(info(
            "Detalhamento por patamar (cotas em m, área em m², volume em m³).",
        ))
        .with_control(tabela(
            "patamares_cava",
            &[
                "Patamar",
                "Cota proj. (m)",
                "Regul. (m)",
                "Cota fundo (m)",
                "Área fundo (m²)",
                "Vol. regul. (m³)",
            ],
            patamares,
        ))
        .with_control(DialogControl::Button {
            id: "recalcular_cava".to_owned(),
            label: "Recalcular".to_owned(),
            action: Some("TRS_CAVAVOLUMES_RECALCULAR".to_owned()),
            align_h: None,
            width: None,
        })
        .with_control(DialogControl::Button {
            id: "terreno_final_cava".to_owned(),
            label: "Terreno final".to_owned(),
            action: Some("TRS_CAVATERRENOFINAL_PAINEL".to_owned()),
            align_h: None,
            width: None,
        })
        .with_control(DialogControl::Button {
            id: "exportar_csv_cava".to_owned(),
            label: "Exportar CSV".to_owned(),
            action: Some("TRS_CAVAVOLUMES_CSV".to_owned()),
            align_h: None,
            width: None,
        })
}

/// Põe a situação do painel em `AVISO_FALHOU`, sem mexer no resto. O resultado da base é ignorado
/// (o painel pode nem existir ainda).
pub(crate) fn marcar_falha(host: &mut dyn HostApi, painel_id: &str) {
    let mut valores = HashMap::new();
    valores.insert(
        SITUACAO.to_owned(),
        DialogValue::Text(AVISO_FALHOU.to_owned()),
    );
    let _ = host.update_panel(painel_id, valores);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::FakeHost;
    use civil_cli::projeto::Projeto;
    use civil_cli::{hidraulica_do_projeto, superficies_do_projeto, volumes_do_projeto};
    use std::path::Path;

    const EXEMPLO: &str = include_str!("../../civil_cli/exemplos/projeto-exemplo.txt");

    fn projeto_exemplo() -> Projeto {
        let pasta = concat!(env!("CARGO_MANIFEST_DIR"), "/../civil_cli/exemplos");
        Projeto::ler(EXEMPLO, Path::new(pasta)).unwrap()
    }

    fn texto(s: &str) -> String {
        s.to_owned()
    }

    fn tabela_de(painel: &PanelDef, id: &str) -> Vec<Vec<String>> {
        painel
            .controls
            .iter()
            .find_map(|c| match c {
                DialogControl::Table { id: i, rows, .. } if i == id => Some(rows.clone()),
                _ => None,
            })
            .unwrap()
    }

    fn cabecalhos_de(painel: &PanelDef, id: &str) -> Vec<String> {
        painel
            .controls
            .iter()
            .find_map(|c| match c {
                DialogControl::Table { id: i, headers, .. } if i == id => Some(headers.clone()),
                _ => None,
            })
            .unwrap()
    }

    fn textos_de_info(painel: &PanelDef) -> Vec<String> {
        painel
            .controls
            .iter()
            .filter_map(|c| match c {
                DialogControl::InfoText { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn p1_linhas_csv_e_sem_repetir() {
        assert_eq!(
            linhas_csv("a;b\n\nc;d\n"),
            vec![vec![texto("a"), texto("b")], vec![texto("c"), texto("d")]]
        );
        assert!(linhas_csv("").is_empty());
        let a = vec![texto("a"), texto("b")];
        let b = vec![texto("b"), texto("c")];
        assert_eq!(
            sem_repetir(&[a.as_slice(), b.as_slice()]),
            vec![texto("a"), texto("b"), texto("c")]
        );
    }

    #[test]
    fn p2_volumes_do_exemplo_com_superficies() {
        let p = projeto_exemplo();
        let volume = volumes_do_projeto(&p).unwrap().csv;
        let superficies = superficies_do_projeto(&p).unwrap().csv;
        let painel = painel_volumes(&volume, Ok(&superficies), "situação");
        assert_eq!(
            ids_das_tabelas(&painel),
            ["totais", "areas", "parciais", "acumulados"]
        );
        assert_eq!(painel.width, Some(600.0));
        assert_eq!(cabecalhos_de(&painel, "areas").len(), 7);
        assert_eq!(cabecalhos_de(&painel, "parciais").len(), 6);
        assert_eq!(cabecalhos_de(&painel, "acumulados").len(), 6);

        let csv = linhas_csv(&volume);
        let areas = tabela_de(&painel, "areas");
        let parciais = tabela_de(&painel, "parciais");
        let acumulados = tabela_de(&painel, "acumulados");
        assert_eq!(areas.len(), csv.len() - 1);
        assert_eq!(parciais.len(), csv.len() - 1);
        assert_eq!(acumulados.len(), csv.len() - 1);
        assert!(areas.last().unwrap()[0].starts_with("TOTAL"));
        for (i, linha) in csv.iter().skip(1).enumerate() {
            assert_eq!(areas[i], escolhe(linha, &[0, 1, 2, 3, 4, 5, 6]));
            assert_eq!(parciais[i], escolhe(linha, &[0, 7, 8, 9, 10, 11]));
            assert_eq!(acumulados[i], escolhe(linha, &[0, 12, 13, 14, 15, 16]));
        }

        let totais = tabela_de(&painel, "totais");
        assert_eq!(totais.len(), 5);
        let rotulos: Vec<String> = totais.iter().map(|l| l[0].clone()).collect();
        assert_eq!(
            rotulos,
            [
                "Corte total",
                "Corte em solo",
                "Corte em rocha",
                "Aterro",
                "Revestimento"
            ]
        );
        let sup = linhas_csv(&superficies);
        for (i, linha) in totais.iter().enumerate() {
            assert_eq!(linha[1..], sup[i + 1][1..6]);
        }

        assert!(
            textos_de_info(&painel)
                .contains(&texto("Material do revestimento: concreto projetado"))
        );
        let botao = painel
            .controls
            .iter()
            .find_map(|c| match c {
                DialogControl::Button { id, action, .. } if id == "recalcular" => {
                    Some(action.clone())
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(botao, Some(texto("TRS_VOLUMES")));
    }

    #[test]
    fn p3_superficies_com_falha_usam_a_semissoma_do_total() {
        let p = projeto_exemplo();
        let volume = volumes_do_projeto(&p).unwrap().csv;
        let painel = painel_volumes(&volume, Err("x"), "situação");
        let totais = tabela_de(&painel, "totais");
        assert_eq!(totais.len(), 5);
        let total = linhas_csv(&volume).last().unwrap().clone();
        for (i, linha) in totais.iter().enumerate() {
            assert_eq!(linha[1], total[12 + i]);
            assert!(linha[2..].iter().all(String::is_empty));
        }
    }

    #[test]
    fn p4_hidraulica_do_exemplo_com_adução() {
        let p = projeto_exemplo();
        let csv = hidraulica_do_projeto(&p).unwrap().csv;
        let painel = painel_hidraulica(&csv, "situação", None);
        assert_eq!(cabecalhos_de(&painel, "trechos").len(), 9);
        assert_eq!(cabecalhos_de(&painel, "resultados").len(), 9);
        let (canal, circuito) = blocos_da_hidraulica(&csv);
        let trechos = linhas_csv(canal);
        assert_eq!(tabela_de(&painel, "trechos").len(), trechos.len() - 1);
        assert_eq!(tabela_de(&painel, "resultados").len(), trechos.len() - 1);
        let linhas_do_circuito = linhas_csv(circuito.unwrap());
        let circ = tabela_de(&painel, "circuito");
        assert_eq!(circ.len(), linhas_do_circuito.len() - 1);
        assert_eq!(circ[circ.len() - 2][0], "TOTAL");
        assert_eq!(circ[circ.len() - 1][0], "QUEDA_LIQUIDA");
        assert!(textos_de_info(&painel).contains(&texto("Adução: perdas de carga do circuito.")));
    }

    #[test]
    fn p5_hidraulica_sem_aducao() {
        let p = projeto_exemplo();
        let csv = hidraulica_do_projeto(&p).unwrap().csv;
        let (canal, _) = blocos_da_hidraulica(&csv);
        let painel = painel_hidraulica(canal, "situação", None);
        assert!(tabela_de(&painel, "circuito").is_empty());
        assert!(textos_de_info(&painel).contains(&texto("Adução: o projeto não tem adução.")));
        let com_erro = painel_hidraulica(canal, "situação", Some("m"));
        assert!(textos_de_info(&com_erro).contains(&texto("Adução: não calculada. m")));
    }

    #[test]
    fn p6_situacao_conta_trechos_e_erros() {
        let csv = "cab\nE 0;E 1;1;0,001;0,015;4;1;1;2;1;1;1;1;subcritico;0,5;0,1;\n\
                   E 1;E 2;1;0,001;0,015;4;1;1;2;1;1;1;1;subcritico;0,5;0,1;fora do alcance\n";
        let texto_sit = situacao_hidraulica("x.dwg", csv, "CSV: y", false);
        assert!(texto_sit.contains("2 trechos, 1 com erro"), "{texto_sit}");
        assert!(texto_sit.starts_with("x.dwg · "), "{texto_sit}");
        assert!(!texto_sit.contains("adução com erro"));
        assert!(situacao_hidraulica("x.dwg", csv, "CSV: y", true).ends_with("· adução com erro"));
    }

    #[test]
    fn p7_mais_de_500_estacas_corta_e_diz_quantas() {
        let linha = vec!["E x".to_owned(); 18].join(";");
        let mut csv = String::from("cabecalho\n");
        for _ in 0..501 {
            csv.push_str(&linha);
            csv.push('\n');
        }
        let total = vec!["TOTAL".to_owned(); 18].join(";");
        csv.push_str(&total);
        csv.push('\n');
        let painel = painel_volumes(&csv, Err("x"), "situação");
        assert_eq!(tabela_de(&painel, "areas").len(), 501);
        assert!(textos_de_info(&painel).contains(&texto(
            "Mostrando 500 de 501 estacas; a tabela completa está no CSV."
        )));
    }

    #[test]
    fn p8_mostrar_registra_trava_e_mostra() {
        let mut h = FakeHost::default();
        let p = projeto_exemplo();
        let csv = volumes_do_projeto(&p).unwrap().csv;
        let painel = painel_volumes(&csv, Err("x"), "situação");
        let ids = ids_das_tabelas(&painel);
        mostrar(&mut h, painel).unwrap();
        assert_eq!(h.paineis.len(), 1);
        assert_eq!(h.atualizacoes.len(), 1);
        let (id, valores) = &h.atualizacoes[0];
        assert_eq!(id, PAINEL_VOLUMES);
        assert_eq!(valores.len(), ids.len());
        for tabela in &ids {
            assert_eq!(valores.get(tabela), Some(&DialogValue::Enabled(false)));
        }
        assert_eq!(h.mostrados, vec![(PAINEL_VOLUMES.to_owned(), Some(true))]);

        h.recusa_painel = true;
        let painel = painel_volumes(&csv, Err("x"), "situação");
        let erro = mostrar(&mut h, painel).unwrap_err();
        assert!(erro.contains("recusou o painel"), "{erro}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_rev1 {
    use super::*;
    use civil_cli::projeto::Projeto;
    use civil_cli::{hidraulica_do_projeto, volumes_do_projeto};
    use std::path::Path;

    const EXEMPLO: &str = include_str!("../../civil_cli/exemplos/projeto-exemplo.txt");

    fn projeto_exemplo() -> Projeto {
        let pasta = concat!(env!("CARGO_MANIFEST_DIR"), "/../civil_cli/exemplos");
        Projeto::ler(EXEMPLO, Path::new(pasta)).unwrap()
    }

    fn tabela_de(painel: &PanelDef, id: &str) -> Vec<Vec<String>> {
        painel
            .controls
            .iter()
            .find_map(|c| match c {
                DialogControl::Table { id: i, rows, .. } if i == id => Some(rows.clone()),
                _ => None,
            })
            .unwrap()
    }

    fn infos(painel: &PanelDef) -> Vec<String> {
        painel
            .controls
            .iter()
            .filter_map(|c| match c {
                DialogControl::InfoText { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// Junta a coluna 0 com as colunas `de..ate` (índices crus, sem as funções do produto).
    fn col0_mais(l: &[String], de: usize, ate: usize) -> Vec<String> {
        let mut v = vec![l[0].clone()];
        v.extend_from_slice(&l[de..ate]);
        v
    }

    #[test]
    fn r1_p2_tabelas_por_estaca_com_indices_crus() {
        let csv = volumes_do_projeto(&projeto_exemplo()).unwrap().csv;
        let painel = painel_volumes(&csv, Err("x"), "s");
        let linhas: Vec<Vec<String>> = csv
            .split('\n')
            .filter(|l| !l.is_empty())
            .skip(1)
            .map(|l| l.split(';').map(str::to_owned).collect())
            .collect();
        assert_eq!(tabela_de(&painel, "areas").len(), linhas.len());
        for (i, l) in linhas.iter().enumerate() {
            assert_eq!(
                tabela_de(&painel, "areas")[i],
                l[0..7].to_vec(),
                "linha {i}"
            );
            assert_eq!(
                tabela_de(&painel, "parciais")[i],
                col0_mais(l, 7, 12),
                "linha {i}"
            );
            assert_eq!(
                tabela_de(&painel, "acumulados")[i],
                col0_mais(l, 12, 17),
                "linha {i}"
            );
        }
    }

    #[test]
    fn r2_p4_trechos_resultados_e_circuito_celula_a_celula() {
        let csv = hidraulica_do_projeto(&projeto_exemplo()).unwrap().csv;
        let painel = painel_hidraulica(&csv, "s", None);
        let (canal, circuito) = csv.split_once("\n\n").unwrap();
        let trechos: Vec<Vec<String>> = canal
            .lines()
            .skip(1)
            .map(|l| l.split(';').map(str::to_owned).collect())
            .collect();
        assert_eq!(tabela_de(&painel, "trechos").len(), trechos.len());
        for (i, l) in trechos.iter().enumerate() {
            assert_eq!(
                tabela_de(&painel, "trechos")[i],
                l[0..9].to_vec(),
                "trecho {i}"
            );
            assert_eq!(
                tabela_de(&painel, "resultados")[i],
                col0_mais(l, 9, 17),
                "trecho {i}"
            );
        }
        let circ: Vec<Vec<String>> = circuito
            .lines()
            .skip(1)
            .map(|l| l.split(';').map(str::to_owned).collect())
            .collect();
        assert_eq!(tabela_de(&painel, "circuito"), circ);
    }

    #[test]
    fn r3_p6_situacao_com_tres_trechos_e_um_erro() {
        let csv = "cab\nE 0;E 1;1;0,001;0,015;4;1;1;2;1;1;1;1;subcritico;0,5;0,1;\n\
                   E 1;E 2;1;0,001;0,015;4;1;1;2;1;1;1;1;subcritico;0,5;0,1;fora do alcance\n\
                   E 2;E 3;1;0,001;0,015;4;1;1;2;1;1;1;1;subcritico;0,5;0,1;\n";
        assert_eq!(
            situacao_hidraulica("x.dwg", csv, "CSV: y", false),
            "x.dwg · 3 trechos, 1 com erro · CSV: y"
        );
    }

    #[test]
    fn r4_p7_exatamente_500_estacas_nao_corta() {
        let linha = vec!["E x".to_owned(); 18].join(";");
        let mut csv = String::from("cabecalho\n");
        for _ in 0..500 {
            csv.push_str(&linha);
            csv.push('\n');
        }
        csv.push_str(&vec!["TOTAL".to_owned(); 18].join(";"));
        csv.push('\n');
        let painel = painel_volumes(&csv, Err("x"), "s");
        assert_eq!(tabela_de(&painel, "areas").len(), 501);
        assert!(!infos(&painel).iter().any(|t| t.starts_with("Mostrando")));
    }

    #[test]
    fn r5_situacao_do_volume_exata_e_com_tin_falho() {
        let csv = volumes_do_projeto(&projeto_exemplo()).unwrap().csv;
        assert_eq!(
            situacao_volumes("x.dwg", &csv, "CSV: y", false),
            "x.dwg · 13 estacas de E 0+0,000 a E 10+2,832 · CSV: y"
        );
        assert_eq!(
            situacao_volumes("x.dwg", &csv, "CSV: y", true),
            "x.dwg · 13 estacas de E 0+0,000 a E 10+2,832 · CSV: y · TIN × TIN não calculado"
        );
    }
}

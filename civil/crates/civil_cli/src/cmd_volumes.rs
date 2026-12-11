//! Comando `volumes`: semissoma por estaca, em CSV.

use civil_volume::{EntradaVolume, MetodoDeVolume, RelatorioVolume, SemissomaPorEstaca, Volumes};

use crate::comum::{
    Corpo, Entrada, ErroCli, calcular_com, entrada_do_landxml, estaca_texto, ler_projeto,
};
use crate::formato::{CASAS_METRICAS, celula, fixo};
use crate::projeto::Projeto;

/// Calcula os volumes do projeto no caminho dado e devolve o CSV.
///
/// # Erros
/// Projeto ou LandXML inválido, ou erro do corredor ou do volume, com estaca e lado
/// quando houver (código 1).
pub fn volumes(caminho_projeto: &str) -> Result<Corpo, ErroCli> {
    let projeto = ler_projeto(caminho_projeto)?;
    volumes_do_projeto(&projeto)
}

/// Calcula os volumes de um [`Projeto`] já lido, sem ler arquivo de projeto, e devolve o CSV.
/// A saída é idêntica à do binário com o mesmo projeto.
///
/// # Erros
/// Erro do LandXML, do corredor ou do volume (código 1). Os avisos da leitura do projeto saem
/// junto com o erro, antes dele.
pub fn volumes_do_projeto(projeto: &Projeto) -> Result<Corpo, ErroCli> {
    let entrada = entrada_do_landxml(projeto).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    volumes_do_projeto_com(projeto, &entrada)
}

/// Calcula os volumes de um [`Projeto`] com uma [`Entrada`] já carregada (sem ler LandXML).
///
/// # Erros
/// Erro do corredor ou do volume (código 1). Os avisos da leitura do projeto saem antes do erro.
pub fn volumes_do_projeto_com(projeto: &Projeto, entrada: &Entrada) -> Result<Corpo, ErroCli> {
    calcular_volumes(projeto, entrada).map_err(|e| e.com_avisos_antes(&projeto.avisos))
}

fn calcular_volumes(projeto: &Projeto, entrada: &Entrada) -> Result<Corpo, ErroCli> {
    let calculo = calcular_com(projeto, entrada)?;
    let material = projeto.revestimento.as_ref().map(|r| r.material.clone());
    let entrada = EntradaVolume::do_corredor(&calculo.corredor)
        .map_err(|e| ErroCli::dados(format!("áreas das seções: {e}")))?
        .com_material_revestimento(material);
    let relatorio = SemissomaPorEstaca
        .calcular(&entrada)
        .map_err(|e| ErroCli::dados(format!("volume: {e}")))?;
    let mut avisos = projeto.avisos.clone();
    avisos.extend(calculo.avisos);
    avisos.extend(relatorio.avisos.iter().map(|a| match a {
        civil_volume::AvisoVolume::DistanciaGrande { estaca } => {
            format!(
                "estaca {}: {a}",
                estaca_texto(*estaca, projeto.comprimento_estaca)
            )
        }
        _ => a.to_string(),
    }));
    Ok(Corpo {
        csv: csv_do_volume(&relatorio, projeto.comprimento_estaca),
        avisos,
    })
}

const CABECALHO: &str = "estaca;estaca_m;\
area_corte_total_m2;area_corte_solo_m2;area_corte_rocha_m2;area_aterro_m2;area_revestimento_m2;\
parcial_corte_total_m3;parcial_corte_solo_m3;parcial_corte_rocha_m3;parcial_aterro_m3;parcial_revestimento_m3;\
acumulado_corte_total_m3;acumulado_corte_solo_m3;acumulado_corte_rocha_m3;acumulado_aterro_m3;acumulado_revestimento_m3;\
material_revestimento\n";

fn celulas(valores: [f64; 5]) -> Vec<String> {
    valores.iter().map(|v| fixo(*v, CASAS_METRICAS)).collect()
}

fn volumes_em_celulas(v: &Volumes) -> Vec<String> {
    celulas(v.como_lista())
}

/// CSV do relatório de volume: uma linha por estaca e a linha final `TOTAL`. `comprimento` é o
/// comprimento da estaca (m) usado para escrever `E n+d`.
///
/// Na linha `TOTAL` as colunas de área ficam vazias, as de parcial e de acumulado levam os
/// totais, e a última coluna leva o nome do material do revestimento, se houver.
pub fn csv_do_volume(r: &RelatorioVolume, comprimento: f64) -> String {
    let mut t = String::from(CABECALHO);
    for l in &r.linhas {
        let areas = celulas([
            l.areas.corte_total,
            l.areas.corte_solo,
            l.areas.corte_rocha,
            l.areas.aterro,
            l.areas.revestimento,
        ]);
        let mut c = vec![
            estaca_texto(l.estaca, comprimento),
            fixo(l.estaca.metros(), CASAS_METRICAS),
        ];
        c.extend(areas);
        c.extend(volumes_em_celulas(&l.parcial));
        c.extend(volumes_em_celulas(&l.acumulado));
        c.push(String::new());
        t.push_str(&c.join(";"));
        t.push('\n');
    }
    let mut c = vec!["TOTAL".to_owned(), String::new()];
    c.extend(std::iter::repeat_n(String::new(), 5));
    c.extend(volumes_em_celulas(&r.totais));
    c.extend(volumes_em_celulas(&r.totais));
    c.push(celula(r.material_revestimento.as_deref().unwrap_or("")));
    t.push_str(&c.join(";"));
    t.push('\n');
    t
}

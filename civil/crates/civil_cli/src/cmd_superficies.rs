//! Comando `superficies`: volume entre superfícies (TIN), bruto e descontado da cunha, lado a lado
//! com a semissoma. Só totais.

use civil_volume::{
    AvisoEntreSuperficies, AvisoVolume, EntradaVolume, MetodoDeVolume, RelatorioEntreSuperficies,
    SemissomaPorEstaca, entre_superficies,
};

use crate::comum::{
    Corpo, Entrada, ErroCli, calcular_com, entrada_do_landxml, estaca_texto, ler_projeto,
};
use crate::formato::{CASAS_METRICAS, fixo, fixo_opcional};
use crate::projeto::Projeto;

/// Calcula o volume entre superfícies do projeto no caminho dado e devolve o CSV de totais.
///
/// # Erros
/// Projeto ou LandXML inválido, ou erro do corredor, da semissoma ou do volume entre
/// superfícies (código 1).
pub fn superficies(caminho_projeto: &str) -> Result<Corpo, ErroCli> {
    let projeto = ler_projeto(caminho_projeto)?;
    superficies_do_projeto(&projeto)
}

/// Calcula o volume entre superfícies de um [`Projeto`] já lido, sem ler arquivo de projeto, e
/// devolve o CSV de totais. A saída é idêntica à do binário com o mesmo projeto.
///
/// # Erros
/// Erro do LandXML, do corredor, da semissoma ou do volume entre superfícies (código 1). Os
/// avisos da leitura do projeto saem junto com o erro, antes dele.
pub fn superficies_do_projeto(projeto: &Projeto) -> Result<Corpo, ErroCli> {
    let entrada = entrada_do_landxml(projeto).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    superficies_do_projeto_com(projeto, &entrada)
}

/// Calcula o volume entre superfícies de um [`Projeto`] com uma [`Entrada`] já carregada.
///
/// # Erros
/// Erro do corredor, da semissoma ou do volume entre superfícies (código 1).
pub fn superficies_do_projeto_com(projeto: &Projeto, entrada: &Entrada) -> Result<Corpo, ErroCli> {
    calcular_superficies(projeto, entrada).map_err(|e| e.com_avisos_antes(&projeto.avisos))
}

fn calcular_superficies(projeto: &Projeto, entrada: &Entrada) -> Result<Corpo, ErroCli> {
    let calculo = calcular_com(projeto, entrada)?;
    let material = projeto.revestimento.as_ref().map(|r| r.material.clone());
    let entrada = EntradaVolume::do_corredor(&calculo.corredor)
        .map_err(|e| ErroCli::dados(format!("áreas das seções: {e}")))?
        .com_material_revestimento(material);
    let semissoma = SemissomaPorEstaca
        .calcular(&entrada)
        .map_err(|e| ErroCli::dados(format!("volume: {e}")))?;
    let relatorio = entre_superficies(
        &calculo.corredor,
        &calculo.terreno,
        calculo.rocha.as_ref(),
        &semissoma,
    )
    .map_err(|e| ErroCli::dados(format!("volume entre superfícies: {e}")))?;

    let mut avisos = projeto.avisos.clone();
    avisos.extend(calculo.avisos);
    avisos.extend(semissoma.avisos.iter().map(|a| match a {
        AvisoVolume::DistanciaGrande { estaca } => {
            format!(
                "estaca {}: {a}",
                estaca_texto(*estaca, projeto.comprimento_estaca)
            )
        }
        _ => a.to_string(),
    }));
    avisos.extend(relatorio.avisos.iter().filter_map(aviso_do_tin));
    Ok(Corpo {
        csv: csv_das_superficies(&relatorio),
        avisos,
    })
}

/// Aviso do volume entre superfícies em português, com vírgula decimal (sem o `Display`, que
/// escreve ponto). `SemRocha` não sai aqui: o cálculo do corredor já avisou a falta de rocha.
fn aviso_do_tin(a: &AvisoEntreSuperficies) -> Option<String> {
    match a {
        AvisoEntreSuperficies::SemRocha => None,
        AvisoEntreSuperficies::EscavacaoForaDoTerreno { area } => Some(format!(
            "superfície de escavação fora do terreno em {} m² (sem volume ali)",
            fixo(*area, CASAS_METRICAS)
        )),
        AvisoEntreSuperficies::AreaSemRocha { area } => Some(format!(
            "escavação sem rocha embaixo em {} m² (corte em solo ali)",
            fixo(*area, CASAS_METRICAS)
        )),
        AvisoEntreSuperficies::MetodosDivergem { grandeza, relativa } => {
            if relativa.is_finite() {
                Some(format!(
                    "{grandeza}: entre superfícies (descontado) difere da semissoma em {}%",
                    fixo(relativa * 100.0, CASAS_METRICAS)
                ))
            } else {
                Some(format!(
                    "{grandeza}: semissoma nula e volume entre superfícies não nulo"
                ))
            }
        }
        AvisoEntreSuperficies::RevestimentoSoNaSemissoma => Some(
            "revestimento só na semissoma: o método entre superfícies não o calcula".to_owned(),
        ),
        // Variante nova do aviso (o enum é `non_exhaustive`): o `Display` escreve ponto decimal.
        // Uma variante nova precisa de texto próprio neste `match`, com vírgula decimal.
        outro => Some(outro.to_string()),
    }
}

const CABECALHO_SUPERFICIES: &str =
    "grandeza;semissoma_m3;tin_bruto_m3;cunha_m3;tin_descontado_m3;diferenca_pct\n";

/// Uma linha do CSV: grandeza, quatro volumes (vazio quando `None`) e a diferença em %.
fn linha_superficies(grandeza: &str, valores: [Option<f64>; 4], diferenca: Option<f64>) -> String {
    let mut c = vec![grandeza.to_owned()];
    c.extend(valores.iter().map(|v| fixo_opcional(*v, CASAS_METRICAS)));
    c.push(fixo_opcional(diferenca.map(|x| x * 100.0), CASAS_METRICAS));
    let mut t = c.join(";");
    t.push('\n');
    t
}

/// CSV do volume entre superfícies: cabeçalho e cinco linhas (corte total, corte em solo, corte
/// em rocha, aterro e revestimento), com a semissoma, o bruto da TIN, a cunha, o descontado e a
/// diferença relativa (em %) do descontado para a semissoma. Célula vazia onde a grandeza não se
/// aplica (sem `NaN`).
pub fn csv_das_superficies(r: &RelatorioEntreSuperficies) -> String {
    let (s, b, c, d) = (&r.semissoma, &r.bruto, &r.cunha, &r.descontado);
    let [dif_total, dif_solo, dif_rocha, dif_aterro] = r.diferenca_relativa();
    let mut t = String::from(CABECALHO_SUPERFICIES);
    t.push_str(&linha_superficies(
        "corte_total",
        [
            Some(s.corte_total),
            Some(b.corte_total),
            Some(c.corte_total),
            Some(d.corte_total),
        ],
        dif_total,
    ));
    t.push_str(&linha_superficies(
        "corte_solo",
        [
            Some(s.corte_solo),
            Some(b.corte_solo),
            Some(c.corte_solo),
            Some(d.corte_solo),
        ],
        dif_solo,
    ));
    t.push_str(&linha_superficies(
        "corte_rocha",
        [
            Some(s.corte_rocha),
            Some(b.corte_rocha),
            Some(c.corte_rocha),
            Some(d.corte_rocha),
        ],
        dif_rocha,
    ));
    t.push_str(&linha_superficies(
        "aterro",
        [Some(s.aterro), Some(b.aterro), None, Some(d.aterro)],
        dif_aterro,
    ));
    t.push_str(&linha_superficies(
        "revestimento",
        [Some(s.revestimento), None, None, None],
        None,
    ));
    t
}

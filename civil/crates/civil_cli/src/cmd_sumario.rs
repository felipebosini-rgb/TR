//! Comando `sumario`: o que o LandXML traz.

use std::path::Path;

use civil_landxml::Sumario;

use crate::comum::{Corpo, ErroCli, ler_texto};
use crate::formato::celula;

/// Lê o LandXML do caminho dado e devolve o sumário em CSV.
///
/// # Erros
/// Arquivo ilegível ou LandXML inválido (código 1).
pub fn sumario(caminho: &str) -> Result<Corpo, ErroCli> {
    let caminho = Path::new(caminho);
    let texto = ler_texto(caminho, "o LandXML")?;
    let s = civil_landxml::sumario(&texto)
        .map_err(|e| ErroCli::dados(format!("{}: {e}", caminho.display())))?;
    Ok(Corpo {
        csv: csv_do_sumario(&s),
        avisos: Vec::new(),
    })
}

fn lista(nomes: &[String]) -> String {
    celula(&nomes.join(" | "))
}

/// CSV do sumário: superfícies, linha em branco e alinhamentos.
pub fn csv_do_sumario(s: &Sumario) -> String {
    let mut t = String::from("superficie;pontos;faces;faces_invisiveis\n");
    for sup in &s.superficies {
        t.push_str(&format!(
            "{};{};{};{}\n",
            celula(&sup.nome),
            sup.pontos,
            sup.faces,
            sup.faces_invisiveis
        ));
    }
    t.push_str("\nalinhamento;elementos;perfis_projeto;perfis_superficie;nao_suportados\n");
    for al in &s.alinhamentos {
        t.push_str(&format!(
            "{};{};{};{};{}\n",
            celula(&al.nome),
            al.elementos,
            lista(&al.perfis_projeto),
            lista(&al.perfis_superficie),
            lista(&al.elementos_nao_suportados)
        ));
    }
    t
}

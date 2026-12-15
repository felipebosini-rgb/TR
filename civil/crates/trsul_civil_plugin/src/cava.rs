//! Constantes comuns dos comandos da cava (`TRS_CAVA`, `TRS_CAVAVOLUMES`, `TRS_CAVATERRENOFINAL`,
//! `TRS_CAVASECAO`) e a pasta do desenho. Os comandos moram em `cava_janela`, `cava_escolha`,
//! `cava_volumes` e `cava_secao`.
//!
//! Toda a conta vem de `civil_cli` (`calcular_cava_com_superficies` e as funções do mesmo módulo).

use std::path::{Path, PathBuf};

use ocs_plugin_api::host::HostApi;

use crate::csv_saida::caminho_do_desenho;

/// Nome do comando que calcula e desenha a cava em planta.
pub(crate) const COMANDO_CAVA: &str = "TRS_CAVA";
/// Nome do comando que corta e desenha as seções da cava.
pub(crate) const COMANDO_SECAO: &str = "TRS_CAVASECAO";
/// Nome do comando que mostra o painel e exporta o CSV de volumes da cava.
pub(crate) const COMANDO_VOLUMES: &str = "TRS_CAVAVOLUMES";

/// Camada das entidades da planta da cava (contorno, linha de encontro e as marcas dos cortes).
pub(crate) const CAMADA_CAVA: &str = "TRS-CAVA";
/// Camada das seções transversais da cava.
pub(crate) const CAMADA_CAVA_SECOES: &str = "TRS-CAVA-SECOES";
/// Camada dos raios da cava (um por vértice do contorno, desenhados como polilinha 3D).
pub(crate) const CAMADA_CAVA_RAIOS: &str = "TRS-CAVA-RAIOS";
/// Camada das cristas de lance, em polilinha 3D na cota real.
pub(crate) const CAMADA_CAVA_CRISTA: &str = "TRS-CAVA-CRISTA";
/// Camada dos pés de lance, em polilinha 3D na cota real.
pub(crate) const CAMADA_CAVA_PE: &str = "TRS-CAVA-PE";

/// Pasta do desenho (para resolver caminhos relativos do registro); `.` se o desenho não foi salvo.
pub(crate) fn pasta_do_desenho(host: &dyn HostApi) -> PathBuf {
    caminho_do_desenho(host)
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."))
}

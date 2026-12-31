//! Extensão civil do TRSul CAD, como plugin da base Open CAD Studio.
//!
//! Esta é a única crate do workspace civil que depende de `ocs_plugin_api` (feature
//! `host`). As crates de cálculo não sabem que a base existe. O `unsafe` só aparece
//! na expansão do `export_plugin!`, dentro do módulo `exportar` deste arquivo: é a
//! única exceção de `unsafe` do workspace, conferida pelo `regras.py isolamento`.

mod acesso;
mod armadura_3d;
mod armadura_concreto;
mod armadura_converter;
mod armadura_corte;
mod armadura_corte_comando;
mod armaduras;
mod armar;
mod armar_avisos;
mod armar_dwg;
mod armar_ifc;
mod armar_peca;
mod armar_revit;
mod armar_varias;
mod barra;
mod barra_contorno;
mod barragem;
mod barragem_secoes;
mod barragem_volumes;
mod bim;
mod bim_prancha;
mod canal;
mod canal_completo;
mod canal_escrita;
mod cava;
mod cava_contorno;
mod cava_desenho;
mod cava_escolha;
mod cava_janela;
mod cava_registro;
mod cava_secao;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_b;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_c;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_c2;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_d;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_e;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_envoltoria;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_f;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_g;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_ingreme;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_lances;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod cava_testes_malha;
mod cava_validacao;
mod cava_volumes;
mod comandos;
mod concreto_3d;
mod concreto_comando;
mod concreto_registro;
mod concreto_solido;
mod conjunto_apagar;
mod conjunto_dwg;
mod conjunto_editar;
mod conjunto_editar_registro;
mod conjunto_janela;
mod conjunto_sincronizar;
mod conjuntos_ifc;
mod convertidos_dwg;
mod csv_saida;
mod desenho_barragem;
mod desenho_canal;
mod desenho_eixo;
mod desenho_ensecadeira;
mod ensecadeira;
mod ensecadeira_3d;
mod ensecadeira_secoes;
mod ensecadeira_volumes;
mod exportar_landxml;
mod faixa;
mod folhas;
mod forma_prancha_comando;
mod forma_prancha_desenho;
mod forma_prancha_entidades;
mod forma_prancha_janela;
mod forma_prancha_registro;
mod forma_registro;
mod hidraulica;
mod importar_landxml;
mod landxml_dwg;
mod leitura_nativa;
mod malha;
mod malha_dwg;
mod malha_editar;
mod malha_plano;
#[cfg(test)]
mod malha_testes;
mod manifesto;
mod painel;
mod prancha_comando;
mod prancha_desenho;
mod prancha_familia;
mod prancha_montar;
mod prancha_peca;
mod prancha_registro;
mod prancha_selo;
mod pranchas;
mod projeto;
mod projeto_calculo;
mod projeto_dwg;
mod projeto_texto;
mod pulso;
mod secao_tipo;
mod secoes;
#[cfg(feature = "sondas")]
mod sondas;
#[cfg(feature = "sondas")]
mod sondas_cava;
#[cfg(feature = "sondas")]
mod sondas_corpo;
#[cfg(test)]
mod teste_host;
mod traspasse_plano;
mod usar_desenho;
mod volumes;

use ocs_plugin_api::host::{BuiltinPlugin, HostApi};
use ocs_plugin_api::manifest::PluginManifest;
use ocs_plugin_api::ribbon::CadModule;

/// Plugin civil: liga o manifesto, a aba "Usina" e o despacho de comandos à base.
#[derive(Debug, Default)]
pub struct TrsulCivil;

impl BuiltinPlugin for TrsulCivil {
    fn manifest(&self) -> &'static PluginManifest {
        &manifesto::MANIFESTO
    }

    fn ribbon(&self) -> Box<dyn CadModule> {
        Box::new(faixa::Faixa)
    }

    fn dispatch(&self, host: &mut dyn HostApi, cmd: &str) -> bool {
        comandos::despachar(host, cmd)
    }
}

/// Símbolos C que a base procura ao carregar o plugin. Única exceção de `unsafe` do
/// workspace civil: a expansão do `export_plugin!` (ocs_plugin_api, host.rs:1715).
#[allow(unsafe_code)]
mod exportar {
    ocs_plugin_api::export_plugin!(super::TrsulCivil);
}

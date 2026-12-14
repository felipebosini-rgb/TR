//! Extensão civil do TRSul CAD, como plugin da base Open CAD Studio.
//!
//! Esta é a única crate do workspace civil que depende de `ocs_plugin_api` (feature
//! `host`). As crates de cálculo não sabem que a base existe. O `unsafe` só aparece
//! na expansão do `export_plugin!`, dentro do módulo `exportar` deste arquivo: é a
//! única exceção de `unsafe` do workspace, conferida pelo `regras.py isolamento`.

mod acesso;
mod armaduras;
mod barragem;
mod barragem_secoes;
mod barragem_volumes;
mod bim;
mod bim_prancha;
mod canal;
mod canal_escrita;
mod cava;
mod comandos;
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
mod hidraulica;
mod importar_landxml;
mod landxml_dwg;
mod leitura_nativa;
mod manifesto;
mod painel;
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
mod sondas_corpo;
#[cfg(test)]
mod teste_host;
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

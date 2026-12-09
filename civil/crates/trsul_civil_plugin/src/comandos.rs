//! Despacho dos comandos `TRS_` do plugin. Um comando por arquivo vem depois.

use ocs_plugin_api::host::HostApi;

use crate::manifesto::texto_versao;
use crate::projeto;

/// Prefixo dos comandos descartáveis do passo 4.0 (só com a feature `sondas`).
#[cfg(feature = "sondas")]
const PREFIXO_SONDA: &str = "TRS_SONDA_";

/// Executa `cmd` se for um comando deste plugin. Devolve `false` se não for.
///
/// A comparação ignora maiúsculas e minúsculas, porque a base pode entregar o
/// nome em minúsculas.
pub(crate) fn despachar(host: &mut dyn HostApi, cmd: &str) -> bool {
    if cmd.eq_ignore_ascii_case("TRS_VERSAO") {
        host.push_info(&texto_versao());
        return true;
    }
    if cmd.eq_ignore_ascii_case("TRS_PROJETO") {
        host.start_interactive(Box::new(projeto::JanelaProjeto));
        return true;
    }
    if cmd.eq_ignore_ascii_case(projeto::COMANDO_EXECUTAR) {
        projeto::executar(host);
        return true;
    }
    #[cfg(feature = "sondas")]
    {
        let inicio = cmd.get(..PREFIXO_SONDA.len()).unwrap_or("");
        if inicio.eq_ignore_ascii_case(PREFIXO_SONDA) {
            return crate::sondas::despachar(host, cmd);
        }
    }
    false
}

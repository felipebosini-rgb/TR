//! Despacho dos comandos `TRS_` do plugin. Um comando por arquivo vem depois.

use ocs_plugin_api::host::HostApi;

use crate::barragem;
use crate::barragem_secoes;
use crate::barragem_volumes;
use crate::canal;
use crate::ensecadeira;
use crate::ensecadeira_secoes;
use crate::ensecadeira_volumes;
use crate::exportar_landxml;
use crate::hidraulica;
use crate::importar_landxml;
use crate::manifesto::texto_versao;
use crate::projeto;
use crate::secao_tipo;
use crate::secoes;
use crate::volumes;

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
    if cmd.eq_ignore_ascii_case(importar_landxml::COMANDO) {
        importar_landxml::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(importar_landxml::COMANDO_LER) {
        importar_landxml::ler(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(importar_landxml::COMANDO_EXECUTAR) {
        importar_landxml::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(exportar_landxml::COMANDO) {
        exportar_landxml::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(exportar_landxml::COMANDO_EXECUTAR) {
        exportar_landxml::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(canal::COMANDO) {
        canal::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(secoes::COMANDO) {
        secoes::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(volumes::COMANDO) {
        volumes::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(hidraulica::COMANDO) {
        hidraulica::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(hidraulica::COMANDO_EXECUTAR) {
        hidraulica::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(secao_tipo::COMANDO) {
        secao_tipo::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(secao_tipo::COMANDO_EXECUTAR) {
        secao_tipo::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(ensecadeira::COMANDO) {
        ensecadeira::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(ensecadeira::COMANDO_EXECUTAR) {
        ensecadeira::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(ensecadeira_secoes::COMANDO) {
        ensecadeira_secoes::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(ensecadeira_secoes::COMANDO_EXECUTAR) {
        ensecadeira_secoes::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(ensecadeira_volumes::COMANDO) {
        ensecadeira_volumes::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(ensecadeira_volumes::COMANDO_EXECUTAR) {
        ensecadeira_volumes::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(ensecadeira_volumes::COMANDO_EXPORTAR_CSV) {
        ensecadeira_volumes::exportar_csv(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barragem::COMANDO) {
        barragem::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barragem::COMANDO_EXECUTAR) {
        barragem::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barragem_secoes::COMANDO) {
        barragem_secoes::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barragem_secoes::COMANDO_EXECUTAR) {
        barragem_secoes::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barragem_volumes::COMANDO) {
        barragem_volumes::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barragem_volumes::COMANDO_EXECUTAR) {
        barragem_volumes::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barragem_volumes::COMANDO_EXPORTAR_CSV) {
        barragem_volumes::exportar_csv(host);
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

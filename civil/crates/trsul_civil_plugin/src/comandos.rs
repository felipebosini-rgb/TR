//! Despacho dos comandos `TRS_` do plugin. Um comando por arquivo vem depois.

use ocs_plugin_api::host::HostApi;

use crate::armaduras;
use crate::bim;
use crate::bim_prancha;
use crate::canal;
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
    if cmd.eq_ignore_ascii_case(bim::COMANDO_BIM) {
        bim::despachar_bim(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim::COMANDO_PILAR) {
        bim::despachar_pilar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim::COMANDO_VIGA) {
        bim::despachar_viga(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim::COMANDO_LAJE) {
        bim::despachar_laje(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim::COMANDO_SAPATA) {
        bim::despachar_sapata(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim::COMANDO_MURO) {
        bim::despachar_muro(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim::COMANDO_BUEIRO) {
        bim::despachar_bueiro(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim::COMANDO_EXECUTAR_ELEMENTO) {
        bim::executar_elemento_pendente(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim::COMANDO_QUANTITATIVOS) {
        bim::executar_quantitativos(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim::COMANDO_EXPORTAR_IFC) {
        bim::despachar_exportar_ifc(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim::COMANDO_EXPORTAR_IFC_EXECUTAR) {
        bim::executar_exportar_ifc(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(bim_prancha::COMANDO_BIM_PRANCHA) {
        bim_prancha::executar_bim_prancha(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armaduras::COMANDO_IFC) {
        armaduras::despachar_ifc(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armaduras::COMANDO_IFC_EXECUTAR) {
        armaduras::executar_ifc(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armaduras::COMANDO_AVULSA) {
        armaduras::despachar_avulsa(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armaduras::COMANDO_AVULSA_EXECUTAR) {
        armaduras::executar_avulsa_pedido(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armaduras::COMANDO_LISTA) {
        armaduras::executar_lista(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armaduras::COMANDO_CHAMADAS) {
        armaduras::executar_chamadas(host);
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

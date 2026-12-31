//! Despacho dos comandos `TRS_` do plugin. Um comando por arquivo vem depois.

use ocs_plugin_api::host::HostApi;

use crate::acesso;
use crate::armadura_3d;
use crate::armadura_converter;
use crate::armadura_corte_comando;
use crate::armaduras;
use crate::armar;
use crate::armar_revit;
use crate::armar_varias;
use crate::barra;
use crate::barragem;
use crate::barragem_secoes;
use crate::barragem_volumes;
use crate::bim;
use crate::bim_prancha;
use crate::canal;
use crate::canal_completo;
use crate::cava;
use crate::cava_janela;
use crate::cava_secao;
use crate::cava_volumes;
use crate::concreto_3d;
use crate::concreto_comando;
use crate::conjunto_apagar;
use crate::conjunto_editar;
use crate::conjunto_sincronizar;
use crate::ensecadeira;
use crate::ensecadeira_3d;
use crate::ensecadeira_secoes;
use crate::ensecadeira_volumes;
use crate::exportar_landxml;
use crate::hidraulica;
use crate::importar_landxml;
use crate::malha;
use crate::malha_editar;
use crate::manifesto::texto_versao;
use crate::prancha_comando;
use crate::pranchas;
use crate::projeto;
use crate::secao_tipo;
use crate::secoes;
use crate::usar_desenho;
use crate::volumes;

/// Prefixo dos comandos descartáveis do passo 4.0 (só com a feature `sondas`).
#[cfg(feature = "sondas")]
const PREFIXO_SONDA: &str = "TRS_SONDA_";

/// Lista de comandos públicos `TRS_` atendidos por [`despachar`], usada nos testes da faixa e de atalhos.
#[cfg(test)]
pub(crate) const COMANDOS_PUBLICOS: &[&str] = &[
    "TRS_VERSAO",
    "TRS_PROJETO",
    importar_landxml::COMANDO,
    exportar_landxml::COMANDO,
    canal::COMANDO,
    canal_completo::COMANDO,
    secoes::COMANDO,
    volumes::COMANDO,
    hidraulica::COMANDO,
    secao_tipo::COMANDO,
    usar_desenho::COMANDO,
    pranchas::COMANDO,
    ensecadeira::COMANDO,
    ensecadeira_secoes::COMANDO,
    ensecadeira_volumes::COMANDO,
    ensecadeira_3d::COMANDO,
    acesso::COMANDO,
    acesso::COMANDO_SECOES,
    acesso::COMANDO_VOLUMES,
    barragem::COMANDO,
    barragem_secoes::COMANDO,
    barragem_volumes::COMANDO,
    cava::COMANDO_CAVA,
    cava::COMANDO_SECAO,
    cava::COMANDO_VOLUMES,
    cava_volumes::COMANDO_TERRENO,
    bim::COMANDO_BIM,
    bim::COMANDO_PILAR,
    bim::COMANDO_VIGA,
    bim::COMANDO_LAJE,
    bim::COMANDO_SAPATA,
    bim::COMANDO_MURO,
    bim::COMANDO_BUEIRO,
    concreto_comando::COMANDO,
    concreto_comando::COMANDO_REMOVER,
    crate::forma_prancha_comando::COMANDO,
    crate::forma_prancha_comando::COMANDO_REFAZER,
    crate::forma_prancha_comando::COMANDO_APAGAR,
    bim::COMANDO_QUANTITATIVOS,
    bim::COMANDO_EXPORTAR_IFC,
    bim_prancha::COMANDO_BIM_PRANCHA,
    armaduras::COMANDO_IFC,
    armaduras::COMANDO_AVULSA,
    armaduras::COMANDO_LISTA,
    armaduras::COMANDO_CHAMADAS,
    armadura_3d::COMANDO,
    armadura_converter::COMANDO,
    concreto_3d::COMANDO,
    barra::COMANDO,
    conjunto_apagar::COMANDO,
    conjunto_editar::COMANDO,
    conjunto_sincronizar::COMANDO,
    malha::COMANDO,
    malha_editar::COMANDO_EDITAR,
    malha_editar::COMANDO_APAGAR,
    armar::COMANDO,
    armar::COMANDO_APAGAR,
    armadura_corte_comando::COMANDO,
    armadura_corte_comando::COMANDO_REFAZER,
    prancha_comando::COMANDO,
    prancha_comando::COMANDO_REFAZER,
    prancha_comando::COMANDO_APAGAR,
];

/// Executa `cmd` se for um comando deste plugin. Devolve `false` se não for.
///
/// A comparação ignora maiúsculas e minúsculas, porque a base pode entregar o
/// nome em minúsculas.
pub(crate) fn despachar(host: &mut dyn HostApi, cmd: &str) -> bool {
    // Concreto de sólido livre: relê os sólidos mudados antes dos comandos que o leem. Se a releitura
    // falha, o comando não roda (a mensagem já saiu).
    if concreto_comando::antes_do_comando(host, cmd) {
        return true;
    }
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
    if cmd.eq_ignore_ascii_case(canal_completo::COMANDO) {
        canal_completo::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(canal_completo::COMANDO_LER) {
        canal_completo::ler(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(canal_completo::COMANDO_EXECUTAR) {
        canal_completo::executar(host);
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
    if cmd.eq_ignore_ascii_case(usar_desenho::COMANDO) {
        usar_desenho::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(usar_desenho::COMANDO_EXECUTAR) {
        usar_desenho::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(pranchas::COMANDO) {
        pranchas::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(pranchas::COMANDO_EXECUTAR) {
        pranchas::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(ensecadeira::COMANDO) {
        ensecadeira::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(ensecadeira::COMANDO_ABRIR) {
        ensecadeira::abrir(host);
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
    if cmd.eq_ignore_ascii_case(ensecadeira_3d::COMANDO) {
        ensecadeira_3d::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(ensecadeira_3d::COMANDO_EXECUTAR) {
        ensecadeira_3d::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(acesso::COMANDO) {
        acesso::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(acesso::COMANDO_ABRIR) {
        acesso::abrir(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(acesso::COMANDO_EXECUTAR) {
        acesso::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(acesso::COMANDO_SECOES) {
        acesso::despachar_secoes(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(acesso::COMANDO_SECOES_EXECUTAR) {
        acesso::executar_secoes(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(acesso::COMANDO_VOLUMES) {
        acesso::despachar_volumes(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(acesso::COMANDO_VOLUMES_EXECUTAR) {
        acesso::executar_volumes(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barragem::COMANDO) {
        barragem::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barragem::COMANDO_ABRIR) {
        barragem::abrir(host);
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
    if cmd.eq_ignore_ascii_case(cava::COMANDO_CAVA) {
        cava_janela::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_janela::COMANDO_ABRIR) {
        cava_janela::abrir(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_janela::COMANDO_CONTORNOS) {
        cava_janela::contornos(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_janela::COMANDO_EXECUTAR) {
        cava_janela::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava::COMANDO_SECAO) {
        cava_secao::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_secao::COMANDO_SECAO_SELECIONAR) {
        cava_secao::selecionar_escolhida(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_secao::COMANDO_SECAO_EXECUTAR) {
        cava_secao::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava::COMANDO_VOLUMES) {
        cava_volumes::despachar_volumes(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_volumes::COMANDO_VOLUMES_EXECUTAR) {
        cava_volumes::executar_volumes_escolhida(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_volumes::COMANDO_VOLUMES_RECALCULAR) {
        cava_volumes::recalcular_volumes(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_volumes::COMANDO_VOLUMES_CSV) {
        cava_volumes::exportar_csv_cava(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_volumes::COMANDO_TERRENO) {
        cava_volumes::despachar_terreno(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_volumes::COMANDO_TERRENO_EXECUTAR) {
        cava_volumes::executar_terreno_escolhida(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(cava_volumes::COMANDO_TERRENO_PAINEL) {
        cava_volumes::terreno_do_painel(host);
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
    if cmd.eq_ignore_ascii_case(concreto_comando::COMANDO) {
        concreto_comando::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(concreto_comando::COMANDO_JANELA) {
        concreto_comando::despachar_janela(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(concreto_comando::COMANDO_EXECUTAR) {
        concreto_comando::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(concreto_comando::COMANDO_REMOVER) {
        concreto_comando::despachar_remover(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(concreto_comando::COMANDO_REMOVER_EXECUTAR) {
        concreto_comando::executar_remover(host);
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
    if cmd.eq_ignore_ascii_case(armadura_3d::COMANDO) {
        armadura_3d::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armadura_3d::COMANDO_EXECUTAR) {
        armadura_3d::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(concreto_3d::COMANDO) {
        concreto_3d::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barra::COMANDO) {
        barra::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barra::COMANDO_INSERIR) {
        barra::despachar_inserir(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barra::COMANDO_REFERENCIA) {
        barra::despachar_referencia(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(barra::COMANDO_EXECUTAR) {
        barra::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(conjunto_apagar::COMANDO) {
        conjunto_apagar::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(conjunto_apagar::COMANDO_EXECUTAR) {
        conjunto_apagar::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(conjunto_editar::COMANDO) {
        conjunto_editar::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(conjunto_editar::COMANDO_JANELA) {
        conjunto_editar::despachar_janela(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(conjunto_editar::COMANDO_EXECUTAR) {
        conjunto_editar::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armadura_converter::COMANDO) {
        armadura_converter::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armadura_converter::COMANDO_EXECUTAR) {
        armadura_converter::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(conjunto_sincronizar::COMANDO) {
        conjunto_sincronizar::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(conjunto_sincronizar::COMANDO_EXECUTAR) {
        conjunto_sincronizar::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha::COMANDO) {
        malha::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha::COMANDO_CONTORNO) {
        malha::despachar_contorno(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha::COMANDO_ABERTURAS) {
        malha::despachar_aberturas(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha::COMANDO_REFERENCIA) {
        malha::despachar_referencia(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha::COMANDO_EXECUTAR) {
        malha::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha_editar::COMANDO_EDITAR) {
        malha_editar::despachar_editar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha_editar::COMANDO_JANELA) {
        malha_editar::despachar_janela(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha_editar::COMANDO_ABERTURAS_EDITAR) {
        malha_editar::despachar_aberturas(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha_editar::COMANDO_EXECUTAR_EDITAR) {
        malha_editar::executar_editar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha_editar::COMANDO_APAGAR) {
        malha_editar::despachar_apagar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(malha_editar::COMANDO_APAGAR_EXECUTAR) {
        malha_editar::executar_apagar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armar::COMANDO) {
        armar::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armar::COMANDO_JANELA) {
        armar::despachar_janela(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armar::COMANDO_EXECUTAR) {
        armar::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armar::COMANDO_APAGAR) {
        armar::despachar_apagar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armar::COMANDO_APAGAR_EXECUTAR) {
        armar::executar_apagar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armar_revit::COMANDO_RECEITA) {
        armar_revit::abrir_receita(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armar_revit::COMANDO_EXECUTAR) {
        armar_revit::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armar_varias::COMANDO_SELECIONAR) {
        armar_varias::despachar_selecionar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armar_varias::COMANDO_VARIAS) {
        armar_varias::despachar_varias(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armar_varias::COMANDO_VARIAS_EXECUTAR) {
        armar_varias::executar_varias(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armadura_corte_comando::COMANDO) {
        armadura_corte_comando::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armadura_corte_comando::COMANDO_JANELA) {
        armadura_corte_comando::despachar_janela(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armadura_corte_comando::COMANDO_INSERIR) {
        armadura_corte_comando::despachar_inserir(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armadura_corte_comando::COMANDO_EXECUTAR) {
        armadura_corte_comando::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armadura_corte_comando::COMANDO_REFAZER) {
        armadura_corte_comando::despachar_refazer(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(armadura_corte_comando::COMANDO_REFAZER_EXECUTAR) {
        armadura_corte_comando::executar_refazer(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(prancha_comando::COMANDO) {
        prancha_comando::despachar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(prancha_comando::COMANDO_EXECUTAR) {
        prancha_comando::executar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(prancha_comando::COMANDO_PECA) {
        prancha_comando::despachar_peca(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(prancha_comando::COMANDO_CORTES) {
        prancha_comando::despachar_cortes(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(prancha_comando::COMANDO_REFAZER) {
        prancha_comando::despachar_refazer(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(prancha_comando::COMANDO_REFAZER_JANELA) {
        prancha_comando::despachar_refazer_janela(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(prancha_comando::COMANDO_REFAZER_EXECUTAR) {
        prancha_comando::executar_refazer(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(prancha_comando::COMANDO_APAGAR) {
        prancha_comando::despachar_apagar(host);
        return true;
    }
    if cmd.eq_ignore_ascii_case(prancha_comando::COMANDO_APAGAR_EXECUTAR) {
        prancha_comando::executar_apagar(host);
        return true;
    }
    if let Some(passo) = forma_prancha_passo(cmd) {
        passo(host);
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

/// Comandos da prancha de fôrma (2C3): o do usuário e os passos internos, na ordem da tabela. Cada um é uma função
/// `fn(&mut dyn HostApi)` de `forma_prancha_comando`.
fn forma_prancha_passo(cmd: &str) -> Option<fn(&mut dyn HostApi)> {
    use crate::forma_prancha_comando as fp;
    type Passo = fn(&mut dyn HostApi);
    let tabela: [(&str, Passo); 11] = [
        (fp::COMANDO, fp::despachar),
        (fp::COMANDO_ALVO, fp::despachar_alvo),
        (fp::COMANDO_JANELA, fp::despachar_janela),
        (fp::COMANDO_CORTE, fp::despachar_corte),
        (fp::COMANDO_SELO, fp::despachar_selo),
        (fp::COMANDO_EXECUTAR, fp::despachar_executar),
        (fp::COMANDO_REFAZER, fp::despachar_refazer),
        (fp::COMANDO_REFAZER_JANELA, fp::despachar_refazer_janela),
        (fp::COMANDO_REFAZER_EXECUTAR, fp::despachar_refazer_executar),
        (fp::COMANDO_APAGAR, fp::despachar_apagar),
        (fp::COMANDO_APAGAR_EXECUTAR, fp::despachar_apagar_executar),
    ];
    tabela
        .iter()
        .find(|(nome, _)| cmd.eq_ignore_ascii_case(nome))
        .map(|(_, f)| *f)
}

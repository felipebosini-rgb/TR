//! Comandos de volumes e terreno final da cava (D3): `TRS_CAVAVOLUMES` (com o painel «TRSul: volumes
//! da cava») e `TRS_CAVATERRENOFINAL` (superfície «`<nome> - terreno final`»). A escolha da cava e o
//! cálculo comum saem de `cava_escolha`.
//!
//! O painel guarda a última cava calculada (registro, nome e CSV) para os botões: «Recalcular»,
//! «Terreno final» e «Exportar CSV» atuam sobre ela, sem perguntar de novo.

use std::path::PathBuf;
use std::sync::Mutex;

use civil_cli::formato::{CASAS_METRICAS, fixo};
use civil_cli::{
    CavaDefinicao, PASSO_CONFERENCIA_PADRAO, ResultadoCava, calcular_cava_definicao,
    terreno_final_da_cava,
};
use civil_superficie::Superficie as _;
use ocs_plugin_api::host::HostApi;

use crate::canal::avisos;
use crate::cava::COMANDO_VOLUMES;
use crate::cava_desenho::{Superficie, apagar_superficies, importar_superficie};
use crate::cava_escolha::{
    Escolha, Falha, calcular_com_desenho, carregar, erro_versao_antiga, escolher, fonte_do_desenho,
    mostrar_falha, regravar, tirar_escolha,
};
use crate::cava_registro::ler_cava;
use crate::csv_saida::{caminho_do_desenho, gravar_ao_lado, nome_do_desenho};
use crate::ensecadeira::slug_do_nome;
use crate::importar_landxml::Guarda;
use crate::painel::{PAINEL_CAVA, marcar_falha, mostrar, painel_cava, sem_repetir};
use crate::pulso::com_pulso;

/// Comando interno: retoma a escolha de `TRS_CAVAVOLUMES` e calcula.
pub(crate) const COMANDO_VOLUMES_EXECUTAR: &str = "TRS_CAVAVOLUMES_EXECUTAR";
/// Comando interno do botão «Recalcular»: a mesma cava do painel, sem janela.
pub(crate) const COMANDO_VOLUMES_RECALCULAR: &str = "TRS_CAVAVOLUMES_RECALCULAR";
/// Comando interno do botão «Exportar CSV».
pub(crate) const COMANDO_VOLUMES_CSV: &str = "TRS_CAVAVOLUMES_CSV";
/// Comando público do terreno final da cava.
pub(crate) const COMANDO_TERRENO: &str = "TRS_CAVATERRENOFINAL";
/// Comando interno: retoma a escolha de `TRS_CAVATERRENOFINAL` e gera o terreno final.
pub(crate) const COMANDO_TERRENO_EXECUTAR: &str = "TRS_CAVATERRENOFINAL_EXECUTAR";
/// Comando interno do botão «Terreno final» do painel.
pub(crate) const COMANDO_TERRENO_PAINEL: &str = "TRS_CAVATERRENOFINAL_PAINEL";

/// Rótulo do grupo de desfazer que regrava só o vínculo (volumes não desenha nada).
const ROTULO_VINCULOS: &str = "TRSul: vínculos da cava";
/// Rótulo do grupo de desfazer do terreno final.
const ROTULO_TERRENO: &str = "TRSul: terreno final da cava";
/// Mensagem de aviso do botão sem cálculo.
const SEM_CALCULO: &str = "nenhum cálculo de cava disponível; rode TRS_CAVAVOLUMES primeiro";

/// Escolha pendente de `TRS_CAVAVOLUMES` (registro).
static PENDENTE_VOLUMES: Guarda<String> = Mutex::new(None);
/// Escolha pendente de `TRS_CAVATERRENOFINAL` (registro).
static PENDENTE_TERRENO: Guarda<String> = Mutex::new(None);
/// Última cava calculada pelo painel de volumes (não é pendência: o painel a mantém).
static PAINEL_ATUAL: Mutex<Option<CavaDoPainel>> = Mutex::new(None);

/// Cava do painel: o que os botões precisam para agir sem perguntar.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CavaDoPainel {
    /// Registro `CAVA_NN` (ou `CAVA`).
    pub(crate) registro: String,
    /// Nome da cava: aparece nas mensagens e no nome do CSV e é conferido pela trava do painel
    /// (`painel_de_outro_desenho`).
    pub(crate) nome: String,
    /// CSV de volumes calculado.
    pub(crate) csv: String,
    /// Caminho do desenho em que a cava foi calculada (`None` = não salvo). Os botões só agem se o
    /// caminho e a cava do registro (nome) forem os mesmos: o painel é um só, mas os desenhos podem ser
    /// vários, e um desenho não salvo não tem caminho.
    pub(crate) caminho: Option<PathBuf>,
}

/// Última cava do painel, se houver.
pub(crate) fn painel_atual() -> Option<CavaDoPainel> {
    PAINEL_ATUAL.lock().ok().and_then(|g| g.clone())
}

/// Esquece a cava do painel (só para os testes, que dividem o `static`).
#[cfg(test)]
pub(crate) fn limpar_painel_atual() {
    if let Ok(mut g) = PAINEL_ATUAL.lock() {
        *g = None;
    }
}

fn guardar_painel(atual: CavaDoPainel) {
    if let Ok(mut g) = PAINEL_ATUAL.lock() {
        *g = Some(atual);
    }
}

/// `true` (e manda o erro, sem fazer nada) se o painel não confere com o desenho atual: o caminho é
/// diferente do guardado no cálculo, ou a cava do registro não se lê, ou tem outro nome. Desenhos não
/// salvos têm caminho `None` nos dois lados, então o nome da cava é a conferência que os separa.
fn painel_de_outro_desenho(host: &mut dyn HostApi, comando: &str, atual: &CavaDoPainel) -> bool {
    let confere = caminho_do_desenho(&*host) == atual.caminho
        && ler_cava(&*host, &atual.registro)
            .is_ok_and(|def| def.nome.unwrap_or_else(|| atual.registro.clone()) == atual.nome);
    if confere {
        return false;
    }
    host.push_error(&format!(
        "{comando}: o painel é de outro desenho ou a cava mudou; rode {COMANDO_VOLUMES} de novo"
    ));
    true
}

/// Comando `TRS_CAVAVOLUMES`: escolhe a cava (ou usa a única) e mostra o painel de volumes.
pub(crate) fn despachar_volumes(host: &mut dyn HostApi) {
    match escolher(
        host,
        COMANDO_VOLUMES,
        COMANDO_VOLUMES_EXECUTAR,
        &PENDENTE_VOLUMES,
    ) {
        Escolha::Erro(motivo) => {
            marcar_falha(host, PAINEL_CAVA);
            host.push_error(&motivo);
        }
        Escolha::Janela => {}
        Escolha::Direta(registro) => volumes(host, &registro, COMANDO_VOLUMES),
    }
}

/// Comando interno `TRS_CAVAVOLUMES_EXECUTAR`: retoma a escolha da janela e calcula.
pub(crate) fn executar_volumes_escolhida(host: &mut dyn HostApi) {
    match tirar_escolha(host, COMANDO_VOLUMES, &PENDENTE_VOLUMES) {
        Some(registro) => volumes(host, &registro, COMANDO_VOLUMES),
        None => marcar_falha(host, PAINEL_CAVA),
    }
}

/// Botão «Recalcular»: a cava do painel, sem janela.
pub(crate) fn recalcular_volumes(host: &mut dyn HostApi) {
    match painel_atual() {
        Some(atual) if painel_de_outro_desenho(host, COMANDO_VOLUMES_RECALCULAR, &atual) => {}
        Some(atual) => volumes(host, &atual.registro, COMANDO_VOLUMES_RECALCULAR),
        None => {
            marcar_falha(host, PAINEL_CAVA);
            host.push_error(&format!("{COMANDO_VOLUMES_RECALCULAR}: {SEM_CALCULO}"));
        }
    }
}

/// Calcula os volumes da cava `registro` e mostra o painel. Com cava do desenho, regrava o
/// registro (num grupo próprio) só quando o vínculo mudou e só depois do cálculo dar certo.
fn volumes(host: &mut dyn HostApi, registro: &str, comando: &str) {
    let carga = match carregar(&*host, registro) {
        Ok(c) => c,
        Err(motivo) => {
            marcar_falha(host, PAINEL_CAVA);
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
    };
    let mut avisos_v = carga.avisos.clone();
    let res = match calcular_volumes(host, &carga.def) {
        Ok(res) => res,
        Err(falha) => {
            avisos_v.extend(falha.avisos);
            avisos(host, &sem_repetir(&[avisos_v.as_slice()]));
            marcar_falha(host, PAINEL_CAVA);
            host.push_error(&format!("{comando}: {}", falha.motivo));
            return;
        }
    };
    if carga.mudou && fonte_do_desenho(&carga.def) {
        host.begin_undo_group(ROTULO_VINCULOS);
        let gravado = regravar(host, registro, &carga.def);
        host.end_undo_group();
        if gravado.is_ok() {
            host.set_dirty();
        }
        if let Err(motivo) = gravado {
            avisos(host, &sem_repetir(&[avisos_v.as_slice()]));
            marcar_falha(host, PAINEL_CAVA);
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
    }
    mostrar_volumes(host, registro, &carga.def, res, avisos_v);
}

/// Conta dos volumes: pelo desenho quando a cava o usa, senão pelo caminho antigo (esquema 1).
fn calcular_volumes(host: &mut dyn HostApi, def: &CavaDefinicao) -> Result<ResultadoCava, Falha> {
    if fonte_do_desenho(def) {
        return calcular_com_desenho(host, def, "calculando volumes da cava", |_| Ok(()))
            .map(|(res, ())| res);
    }
    let def_fio = def.clone();
    match com_pulso(host, "calculando volumes da cava", move || {
        calcular_cava_definicao(&def_fio, PASSO_CONFERENCIA_PADRAO)
    }) {
        None => Err(Falha::motivo("o cálculo falhou sem resposta")),
        Some(Err(erro)) => Err(Falha {
            avisos: erro.avisos,
            motivo: erro.mensagem,
        }),
        Some(Ok(res)) => Ok(res),
    }
}

/// Grava o CSV ao lado do desenho, mostra o painel e guarda a cava do painel.
fn mostrar_volumes(
    host: &mut dyn HostApi,
    registro: &str,
    def: &CavaDefinicao,
    res: ResultadoCava,
    mut avisos_v: Vec<String>,
) {
    let nome = def.nome.clone().unwrap_or_else(|| registro.to_owned());
    let sufixo = format!("{}-volumes", slug_do_nome(&nome));
    let (texto_csv, aviso_csv) = gravar_ao_lado(host, &sufixo, &res.csv);
    avisos_v.extend(res.avisos.iter().cloned());
    avisos_v.extend(aviso_csv);
    avisos(host, &sem_repetir(&[avisos_v.as_slice()]));

    let arquivo = nome_do_desenho(host);
    let situacao = format!(
        "{arquivo} · cava «{nome}» · {} patamar(es) · {texto_csv}",
        def.patamares.len()
    );
    let painel = painel_cava(&res.csv, &situacao);
    if let Err(motivo) = mostrar(host, painel) {
        host.push_error(&format!("{COMANDO_VOLUMES}: {motivo}"));
        return;
    }
    guardar_painel(CavaDoPainel {
        registro: registro.to_owned(),
        nome: nome.clone(),
        csv: res.csv.clone(),
        caminho: caminho_do_desenho(&*host),
    });
    host.push_info(&format!(
        "{COMANDO_VOLUMES}: cava «{nome}»: corte total {} m³ (conferência {} m³); painel «TRSul: volumes da cava»",
        fixo(res.relatorio.volumes.corte_total, CASAS_METRICAS),
        fixo(res.conferencia.volume_fatias_m3, CASAS_METRICAS)
    ));
}

/// Botão «Exportar CSV»: grava o CSV da cava do painel ao lado do desenho.
pub(crate) fn exportar_csv_cava(host: &mut dyn HostApi) {
    let Some(atual) = painel_atual() else {
        host.push_error(&format!("{COMANDO_VOLUMES_CSV}: {SEM_CALCULO}"));
        return;
    };
    if painel_de_outro_desenho(host, COMANDO_VOLUMES_CSV, &atual) {
        return;
    }
    let sufixo = format!("{}-volumes", slug_do_nome(&atual.nome));
    let (texto, aviso) = gravar_ao_lado(host, &sufixo, &atual.csv);
    match aviso {
        Some(a) => avisos(host, &[a]),
        None => host.push_info(&format!("{COMANDO_VOLUMES_CSV}: {texto}")),
    }
}

/// Comando `TRS_CAVATERRENOFINAL`: escolhe a cava (ou usa a única) e gera o terreno final.
pub(crate) fn despachar_terreno(host: &mut dyn HostApi) {
    match escolher(
        host,
        COMANDO_TERRENO,
        COMANDO_TERRENO_EXECUTAR,
        &PENDENTE_TERRENO,
    ) {
        Escolha::Erro(motivo) => host.push_error(&motivo),
        Escolha::Janela => {}
        Escolha::Direta(registro) => terreno(host, &registro, COMANDO_TERRENO),
    }
}

/// Comando interno `TRS_CAVATERRENOFINAL_EXECUTAR`: retoma a escolha e gera o terreno final.
pub(crate) fn executar_terreno_escolhida(host: &mut dyn HostApi) {
    if let Some(registro) = tirar_escolha(host, COMANDO_TERRENO, &PENDENTE_TERRENO) {
        terreno(host, &registro, COMANDO_TERRENO);
    }
}

/// Botão «Terreno final» do painel: a cava do painel.
pub(crate) fn terreno_do_painel(host: &mut dyn HostApi) {
    match painel_atual() {
        Some(atual) if painel_de_outro_desenho(host, COMANDO_TERRENO_PAINEL, &atual) => {}
        Some(atual) => terreno(host, &atual.registro, COMANDO_TERRENO_PAINEL),
        None => host.push_error(&format!("{COMANDO_TERRENO_PAINEL}: {SEM_CALCULO}")),
    }
}

/// Terreno final da cava `registro`: calcula, grava o vínculo se mudou, apaga a superfície
/// «<nome> - terreno final» anterior e importa a nova, tudo num grupo de desfazer. Nada é desenhado.
fn terreno(host: &mut dyn HostApi, registro: &str, comando: &str) {
    let carga = match carregar(&*host, registro) {
        Ok(c) => c,
        Err(motivo) => {
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
    };
    if !fonte_do_desenho(&carga.def) {
        host.push_error(&erro_versao_antiga(comando, registro));
        return;
    }
    let nome_final = format!(
        "{} - terreno final",
        carga
            .def
            .nome
            .clone()
            .unwrap_or_else(|| registro.to_owned())
    );
    avisos(host, &carga.avisos);
    let calculado = calcular_com_desenho(
        host,
        &carga.def,
        "calculando o terreno final da cava",
        |res| terreno_final_da_cava(&res.terreno, &res.cava).map(|(tin, _)| tin),
    );
    let (res, tin_final) = match calculado {
        Ok(par) => par,
        Err(falha) => {
            mostrar_falha(host, comando, &falha);
            return;
        }
    };
    let origem = res.terreno.origem();

    let mut mudou = false;
    host.begin_undo_group(ROTULO_TERRENO);
    let superficie = gravar_terreno_final(
        host,
        registro,
        &carga,
        &nome_final,
        origem,
        &tin_final,
        &mut mudou,
    );
    host.end_undo_group();
    if superficie.is_ok() || mudou {
        host.set_dirty();
    }

    match superficie {
        Ok(Superficie::Aceita) => host.push_info(&format!(
            "{COMANDO_TERRENO}: superfície «{nome_final}» criada ({} triângulos)",
            tin_final.triangulos().count()
        )),
        Ok(Superficie::Recusada(erro)) => host.push_error(&format!(
            "{COMANDO_TERRENO}: a base recusou a superfície do terreno final: {}",
            erro.unwrap_or_else(|| "sem detalhe da base".to_owned())
        )),
        Err(motivo) => host.push_error(&format!("{comando}: {motivo}")),
    }
}

/// Corpo do grupo de desfazer do terreno final: regrava o vínculo (se mudou), apaga a superfície
/// anterior e importa a nova.
fn gravar_terreno_final(
    host: &mut dyn HostApi,
    registro: &str,
    carga: &crate::cava_escolha::Carga,
    nome_final: &str,
    origem: civil_base::Origem,
    tin_final: &civil_superficie::Tin,
    mudou: &mut bool,
) -> Result<Superficie, String> {
    if carga.mudou {
        regravar(host, registro, &carga.def)?;
        *mudou = true;
    }
    apagar_superficies(host, &[nome_final.to_owned()], mudou);
    importar_superficie(
        host, registro, "-final", nome_final, origem, tin_final, mudou,
    )
}

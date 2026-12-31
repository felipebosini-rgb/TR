//! Núcleo do `TRS_CAVA`: `executar_pedido` monta o texto da cava, calcula com as superfícies do
//! desenho, grava o registro `CAVA_NN` e refaz o desenho (contorno, raios, cristas e pés, linha de
//! encontro e, se a base recusar a superfície, faces 3D). Tudo que muda o desenho sai num só grupo
//! de desfazer.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use civil_base::{Origem, Ponto2, Ponto3, Retangulo};
use civil_cli::formato::{CASAS_METRICAS, fixo};
use civil_cli::{
    CavaDefinicao, PASSO_CONFERENCIA_PADRAO, ResultadoCava, calcular_cava_com_superficies,
};
use civil_landxml::{Carimbo, Exportacao, SuperficieExportada, escrever};
use civil_secao::TipoLinhaDeLance;
use civil_superficie::{Superficie as _, Tin, bordas_externas};
use ocs_plugin_api::host::document::classes::civil::{CivilKind, TinSurface};
use ocs_plugin_api::host::document::entities::ExtendedEntityData;
use ocs_plugin_api::host::{CommandRequest, Document, EntityType, Handle, HostApi, XDataValue};

use crate::canal::avisos;
use crate::canal_escrita::{APP_XDATA, Camada, desenhar_no_grupo};
use crate::cava::{
    CAMADA_CAVA, CAMADA_CAVA_CRISTA, CAMADA_CAVA_PE, CAMADA_CAVA_RAIOS, COMANDO_CAVA,
    pasta_do_desenho,
};
use crate::cava_contorno::{
    FonteLinha, PedidoCava, contorno_da_polilinha, handle_do_texto, handle_para_texto,
    numero_texto, vertice_texto,
};
use crate::cava_registro::{REGISTRO_ANTIGO, proximo_registro};
use crate::concreto_solido::cancelar_comando;
use crate::desenho_canal::{Forma, Peca};
use crate::importar_landxml::linha_do_import;
use crate::leitura_nativa::converter_tin_nativa;
use crate::painel::sem_repetir;
use crate::projeto::{gravar_registro, tem_registro};
use crate::projeto_dwg::DICIONARIO;
use crate::pulso::com_pulso;

/// Contorno de um patamar (pontos `(E, N)`) e o handle da polilinha que o define, se houver.
type Contorno = (Vec<Ponto2>, Option<Handle>);

/// Rótulo do grupo de desfazer de uma gravação de cava.
const ROTULO_DESFAZER: &str = "TRSul: cava";
/// Classes que a cava antiga (esquema 1) deixou no desenho, sem registro no carimbo.
const CLASSES_ANTIGAS: [&str; 3] = ["CAVA_CONTORNO", "CAVA_RAIO", "CAVA_MALHA"];
/// Classes que o redesenho de uma cava apaga e refaz (filtradas pelo registro no carimbo). Uma classe
/// de peça que falta aqui duplica ao regravar: `CAVA_CRISTA` e `CAVA_PE` entram por isso.
const CLASSES_DESENHO: [&str; 6] = [
    "CAVA_CONTORNO",
    "CAVA_RAIO",
    "CAVA_ENCONTRO",
    "CAVA_MALHA",
    "CAVA_CRISTA",
    "CAVA_PE",
];
/// Classe da crista de um lance (polilinha 3D na cota real, camada `TRS-CAVA-CRISTA`).
const CLASSE_CRISTA: &str = "CAVA_CRISTA";
/// Classe do pé de um lance (polilinha 3D na cota real, camada `TRS-CAVA-PE`).
const CLASSE_PE: &str = "CAVA_PE";
/// Classe das faces 3D da escavação, desenhadas só quando a base recusa a superfície.
const CLASSE_MALHA: &str = "CAVA_MALHA";
/// Classe das faces do terreno final (ainda não usada em `TRS_CAVA`).
const CLASSE_TERRENO_FINAL: &str = "CAVA_TERRENO_FINAL";
/// Comprimento de referência das hachuras (só para mensagens).
const COMPRIMENTO_HACHURA: f64 = 20.0;
/// Entidades apagadas por chamada, para não passar do prazo do plugin.
const LOTE_APAGAR: usize = 5000;
/// Aviso quando a base recusa a superfície da cava.
const AVISO_RECUSA: &str = "a base recusou a superfície da cava; desenhadas as faces 3D";
/// Aviso quando a escavação não tem laço externo para a linha de encontro.
const AVISO_ENCONTRO: &str = "não foi possível traçar a linha de encontro da cava com o terreno";

/// Resultado da importação da superfície da cava.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Superficie {
    /// A base criou a superfície com o nome da cava, sem erro.
    Aceita,
    /// A base recusou (ou não criou exatamente uma). Traz o erro da base, se houver.
    Recusada(Option<String>),
}

/// Volumes de uma cava gravada, em m³ (os mesmos da mensagem, sem o arredondamento de exibição).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Volumes {
    /// Corte total.
    pub(crate) corte_total: f64,
    /// Corte em rocha.
    pub(crate) corte_rocha: f64,
    /// Corte em solo.
    pub(crate) corte_solo: f64,
}

/// Executa o pedido: confere os contornos, monta e valida o texto, calcula, grava e desenha.
/// Qualquer falha antes da gravação não muda o desenho. Devolve os volumes só quando a gravação e o
/// desenho deram certo (se a gravação saiu e o desenho falhou depois, devolve `None`, mas gravou).
pub(crate) fn executar_pedido(host: &mut dyn HostApi, pedido: PedidoCava) -> Option<Volumes> {
    let mut aviso_lista: Vec<String> = pedido.avisos.clone();

    let contornos = match contornos_do_pedido(&*host, &pedido) {
        Ok(c) => c,
        Err(motivo) => return sair_com_erro(host, &aviso_lista, &motivo),
    };
    let (def, texto) = match definicao_do_pedido(host, &pedido, &contornos) {
        Ok(par) => par,
        Err(motivo) => return sair_com_erro(host, &aviso_lista, &motivo),
    };
    let (terreno, rocha) = match tins_do_pedido(host.document(), &pedido) {
        Ok(par) => par,
        Err(motivo) => return sair_com_erro(host, &aviso_lista, &motivo),
    };
    let def_fio = def.clone();
    let calculado = com_pulso(host, "calculando a cava", move || {
        calcular_cava_com_superficies(&def_fio, terreno, rocha, PASSO_CONFERENCIA_PADRAO)
    });
    let res = match calculado {
        None => {
            return sair_com_erro(host, &aviso_lista, "o cálculo falhou sem resposta");
        }
        Some(Err(erro)) => {
            aviso_lista.extend(erro.avisos.iter().cloned());
            return sair_com_erro(host, &aviso_lista, &erro.mensagem);
        }
        Some(Ok(r)) => r,
    };
    let registro = match registro_de_gravacao(host, &pedido) {
        Ok(r) => r,
        Err(motivo) => return sair_com_erro(host, &aviso_lista, &motivo),
    };

    let mut mudou = false;
    host.begin_undo_group(ROTULO_DESFAZER);
    let resultado = gravar_no_grupo(
        host,
        &pedido,
        &def,
        &texto,
        &res,
        &registro,
        &mut mudou,
        &mut aviso_lista,
    );
    host.end_undo_group();
    if resultado.is_ok() || mudou {
        host.set_dirty();
    }
    let superficie = match resultado {
        Ok(superficie) => superficie,
        Err(motivo) => return sair_com_erro(host, &aviso_lista, &motivo),
    };

    let todos = sem_repetir(&[aviso_lista.as_slice()]);
    avisos(host, &todos);
    let fim = match superficie {
        Superficie::Aceita => format!("; superfície «{} - escavação» criada", pedido.nome),
        Superficie::Recusada(_) => "; faces 3D desenhadas".to_owned(),
    };
    host.push_info(&format!(
        "{COMANDO_CAVA}: cava «{}» gravada em {registro}: {} patamar(es), corte total {} m³{fim}",
        pedido.nome,
        def.patamares.len(),
        fixo(res.relatorio.volumes.corte_total, CASAS_METRICAS),
    ));
    Some(Volumes {
        corte_total: res.relatorio.volumes.corte_total,
        corte_rocha: res.relatorio.volumes.corte_rocha,
        corte_solo: res.relatorio.volumes.corte_solo,
    })
}

/// Mostra os avisos juntos com o erro e sai (sem gravar: devolve `None`).
fn sair_com_erro(host: &mut dyn HostApi, aviso_lista: &[String], motivo: &str) -> Option<Volumes> {
    let todos = sem_repetir(&[aviso_lista]);
    avisos(host, &todos);
    host.push_error(&format!("{COMANDO_CAVA}: {motivo}"));
    None
}

/// `true` se a entidade foi desenhada pelo próprio plugin (tem o carimbo `TRSUL_CIVIL`, qualquer classe).
/// Um desenho do plugin nunca vira contorno de patamar.
fn e_desenho_do_plugin(host: &dyn HostApi, handle: Handle) -> bool {
    host.read_record(handle, APP_XDATA).is_some()
}

/// Erro de um contorno que é desenho do plugin (ex.: o contorno que a própria cava desenhou).
fn erro_desenho_do_plugin(nome: &str) -> String {
    format!(
        "o contorno do patamar «{nome}» é um desenho gerado pelo TRSul; clique a polilinha original"
    )
}

/// Contorno (pontos `(E, N)` e handle) de cada linha: o do clique, senão o da pré-seleção, senão o
/// do patamar gravado (já com o vínculo aplicado). Dois patamares com a mesma polilinha dão erro, e
/// um desenho do próprio plugin (carimbo `TRSUL_CIVIL`) nunca é aceito como contorno.
pub(crate) fn contornos_do_pedido(
    host: &dyn HostApi,
    pedido: &PedidoCava,
) -> Result<Vec<Contorno>, String> {
    let doc = host.document();
    let mut saida = Vec::with_capacity(pedido.linhas.len());
    for linha in &pedido.linhas {
        let par = match (linha.clicado, linha.fonte) {
            (Some(h), _) | (None, FonteLinha::Pre(h)) => {
                if e_desenho_do_plugin(host, h) {
                    return Err(erro_desenho_do_plugin(&linha.nome));
                }
                let (pontos, _) = contorno_da_polilinha(doc, h, pedido.flecha, &linha.nome)?;
                (pontos, Some(h))
            }
            (None, FonteLinha::Gravado(i)) => contorno_gravado(pedido, i, &linha.nome)?,
            (None, FonteLinha::Nova) => {
                return Err(format!(
                    "o patamar «{}» não tem contorno; clique a polilinha",
                    linha.nome
                ));
            }
        };
        if par.1.is_some_and(|h| e_desenho_do_plugin(host, h)) {
            return Err(erro_desenho_do_plugin(&linha.nome));
        }
        saida.push(par);
    }
    let vistas: Vec<(&str, Handle)> = pedido
        .linhas
        .iter()
        .zip(&saida)
        .filter_map(|(l, (_, h))| h.map(|h| (l.nome.as_str(), h)))
        .collect();
    for (k, (nome_a, h_a)) in vistas.iter().enumerate() {
        if let Some((nome_b, _)) = vistas.iter().skip(k + 1).find(|(_, h_b)| h_b == h_a) {
            return Err(format!(
                "a mesma polilinha foi usada nos patamares «{nome_a}» e «{nome_b}»"
            ));
        }
    }
    Ok(saida)
}

/// Contorno e polilinha de um patamar gravado: a cópia (já com o vínculo) e o handle guardado.
fn contorno_gravado(pedido: &PedidoCava, indice: usize, nome: &str) -> Result<Contorno, String> {
    let antigo = pedido
        .antigo
        .as_ref()
        .ok_or_else(|| format!("o patamar «{nome}» aponta para uma cava que não foi lida"))?;
    let pat = antigo
        .patamares
        .get(indice)
        .ok_or_else(|| format!("o patamar «{nome}» não existe mais na cava"))?;
    let handle = antigo
        .polilinhas
        .get(indice)
        .and_then(|p| p.as_deref())
        .and_then(handle_do_texto);
    Ok((pat.contorno.clone(), handle))
}

/// Texto do esquema 2 com os contornos e as polilinhas (sem os cortes, que entram depois).
fn texto_da_cava(pedido: &PedidoCava, contornos: &[Contorno]) -> String {
    let mut s = String::from("esquema = 2\n");
    s.push_str(&format!("nome = {}\n", pedido.nome));
    s.push_str("fonte = desenho\n");
    s.push_str(&format!("superficie.terreno = {}\n", pedido.terreno));
    if let Some(rocha) = &pedido.rocha {
        s.push_str(&format!("superficie.rocha = {rocha}\n"));
    }
    for (chave, valor) in &pedido.chaves {
        s.push_str(&format!("{chave} = {valor}\n"));
    }
    s.push('\n');
    for (i, (linha, (pontos, handle))) in pedido.linhas.iter().zip(contornos).enumerate() {
        let n = i + 1;
        s.push_str(&format!("patamar.{n}.nome = {}\n", linha.nome));
        s.push_str(&format!(
            "patamar.{n}.cota = {}\n",
            numero_texto(linha.cota)
        ));
        s.push_str(&format!(
            "patamar.{n}.regularizacao = {}\n",
            numero_texto(linha.regularizacao)
        ));
        if let Some(h) = handle {
            s.push_str(&format!(
                "patamar.{n}.polilinha = {}\n",
                handle_para_texto(*h)
            ));
        }
        for p in pontos {
            s.push_str(&format!("patamar.{n}.vertice = {}\n", vertice_texto(*p)));
        }
    }
    s
}

/// Confere que `CavaDefinicao::ler` devolveu os nomes digitados (sem perder nada em silêncio).
fn conferir_nomes(pedido: &PedidoCava, def: &CavaDefinicao) -> Result<(), String> {
    if def.nome.as_deref() != Some(pedido.nome.as_str()) {
        return Err(format!(
            "o nome «{}» não pode ser gravado como foi digitado",
            pedido.nome
        ));
    }
    for (linha, pat) in pedido.linhas.iter().zip(&def.patamares) {
        if pat.nome != linha.nome {
            return Err(format!(
                "o nome do patamar «{}» não pode ser gravado como foi digitado",
                linha.nome
            ));
        }
    }
    Ok(())
}

/// Monta o texto, lê e valida com `CavaDefinicao::ler`, põe os cortes gravados de volta e escreve o
/// texto canônico. Devolve a definição (para a conta e o desenho) e o texto a gravar.
pub(crate) fn definicao_do_pedido(
    host: &dyn HostApi,
    pedido: &PedidoCava,
    contornos: &[Contorno],
) -> Result<(CavaDefinicao, String), String> {
    let texto = texto_da_cava(pedido, contornos);
    let mut def = CavaDefinicao::ler(&texto, &pasta_do_desenho(host)).map_err(|e| e.mensagem)?;
    conferir_nomes(pedido, &def)?;
    if let Some(antigo) = &pedido.antigo {
        def.cortes = antigo.cortes.clone();
    }
    let texto_final = def.escrever().map_err(|e| e.mensagem)?;
    Ok((def, texto_final))
}

/// Pontos `(E, N)` globais e faces de uma superfície TIN nativa, pelo nome.
fn pontos_da_superficie(
    doc: &Document,
    nome: &str,
) -> Result<(Vec<Ponto3>, Vec<[u32; 3]>), String> {
    let tin = superficie_nativa(doc, nome)?;
    converter_tin_nativa(nome, &tin)
}

/// `TinSurface` nativa do desenho pelo nome: uma só, e triangulada.
fn superficie_nativa(doc: &Document, nome: &str) -> Result<TinSurface, String> {
    let mut encontrados = doc.entities().filter_map(|e| {
        let EntityType::Extended(ext) = e else {
            return None;
        };
        let ExtendedEntityData::Arch(arch) = &ext.data else {
            return None;
        };
        (matches!(arch.civil_kind(), Some(CivilKind::TinSurface))
            && arch.surface_name().is_some_and(|n| n.trim() == nome))
        .then_some(arch)
    });
    let Some(arch) = encontrados.next() else {
        return Err(format!(
            "a superfície «{nome}» não está no desenho; importe o terreno ou confira o nome"
        ));
    };
    if encontrados.next().is_some() {
        return Err(format!("dois objetos com o nome «{nome}»"));
    }
    arch.tin_surface()
        .filter(|t| t.triangles.iter().any(|tri| tri.is_visible()))
        .ok_or_else(|| format!("a superfície «{nome}» ainda não foi triangulada"))
}

/// Terreno e rocha como `Tin`. A rocha usa a mesma origem do terreno.
pub(crate) fn tins_do_pedido(
    doc: &Document,
    pedido: &PedidoCava,
) -> Result<(Tin, Option<Tin>), String> {
    tins_por_nomes(doc, &pedido.terreno, pedido.rocha.as_deref())
}

/// Terreno e rocha como `Tin`, pelos nomes das superfícies do desenho. A rocha usa a origem do
/// terreno (a mesma regra de `tins_do_pedido`, que chama esta função).
pub(crate) fn tins_por_nomes(
    doc: &Document,
    terreno: &str,
    rocha: Option<&str>,
) -> Result<(Tin, Option<Tin>), String> {
    let (pontos, faces) = pontos_da_superficie(doc, terreno)?;
    let retangulo = Retangulo::de_pontos(pontos.iter().map(|p| p.xy()))
        .ok_or_else(|| format!("a superfície «{terreno}» não tem pontos válidos"))?;
    let origem = Origem::do_retangulo(&retangulo);
    let (tin, _) = Tin::de_triangulos(origem, &pontos, &faces)
        .map_err(|e| format!("superfície «{terreno}»: {e}"))?;
    let rocha = match rocha {
        Some(nome) => {
            let (pts, fcs) = pontos_da_superficie(doc, nome)?;
            let (tin_rocha, _) = Tin::de_triangulos(origem, &pts, &fcs)
                .map_err(|e| format!("superfície «{nome}»: {e}"))?;
            Some(tin_rocha)
        }
        None => None,
    };
    Ok((tin, rocha))
}

/// Registro da gravação: o da cava editada, ou o primeiro livre (cava nova ou migrada do `CAVA`).
fn registro_de_gravacao(host: &dyn HostApi, pedido: &PedidoCava) -> Result<String, String> {
    match pedido.registro.as_deref() {
        Some(reg) if reg != REGISTRO_ANTIGO => Ok(reg.to_owned()),
        _ => proximo_registro(host),
    }
}

/// Superfícies de um nome no desenho: as AECC de terreno (TIN) com esse nome exato.
pub(crate) fn superficies_com_nome(doc: &Document, nome: &str) -> Vec<Handle> {
    doc.entities()
        .filter_map(|e| {
            let EntityType::Extended(ext) = e else {
                return None;
            };
            let ExtendedEntityData::Arch(arch) = &ext.data else {
                return None;
            };
            (matches!(arch.civil_kind(), Some(CivilKind::TinSurface))
                && arch.surface_name().is_some_and(|n| n.trim() == nome))
            .then_some(ext.common.handle)
        })
        .collect()
}

/// `true` se a entidade tem o carimbo antigo: uma das `classes` dadas e só 2 valores (sem registro).
pub(crate) fn e_carimbo_antigo(host: &dyn HostApi, handle: Handle, classes: &[&str]) -> bool {
    let Some(registro) = host.read_record(handle, APP_XDATA) else {
        return false;
    };
    let classe_antiga = matches!(
        registro.values.first(),
        Some(XDataValue::String(classe)) if classes.contains(&classe.as_str())
    );
    classe_antiga && registro.values.len() == 2
}

/// Migração do registro `CAVA`: apaga o XRecord antigo e as entidades da cava antiga (sem registro).
fn migrar_antigo(host: &mut dyn HostApi, mudou: &mut bool, avisos: &mut Vec<String>) {
    if !tem_registro(host, REGISTRO_ANTIGO) {
        return;
    }
    if let Err(motivo) = host.delete_xrecord(DICIONARIO, REGISTRO_ANTIGO) {
        avisos.push(format!(
            "não foi possível apagar o registro antigo CAVA: {motivo}"
        ));
    }
    let velhas: Vec<Handle> = {
        let leitor: &dyn HostApi = &*host;
        leitor
            .document()
            .entities()
            .map(|e| e.common().handle)
            .filter(|h| e_carimbo_antigo(leitor, *h, &CLASSES_ANTIGAS))
            .collect()
    };
    if !apagar_em_lotes(host, &velhas, mudou) {
        avisos.push("não foi possível apagar todas as entidades da cava antiga".to_owned());
    }
}

/// Apaga as entidades em lotes de `LOTE_APAGAR` (o prazo do plugin não aguenta um lote grande).
/// Para no primeiro lote que a base não apaga por inteiro e devolve `false`: as entidades dos lotes
/// seguintes ficam sem tentar, e quem chama dá um aviso só. `mudou` vira verdadeiro se a base respondeu
/// a qualquer lote com algo apagado ou com resposta incompleta, também nesse caso de falha (decisão
/// aceita na revisão: fica o caminho mais conservador para o desfazer).
pub(crate) fn apagar_em_lotes(
    host: &mut dyn HostApi,
    handles: &[Handle],
    mudou: &mut bool,
) -> bool {
    for lote in handles.chunks(LOTE_APAGAR) {
        let total = lote.len();
        let apagadas = host.remove_entities(lote.to_vec());
        *mudou |= apagadas.len() != total || apagadas.iter().any(|a| *a);
        if apagadas.len() != total || apagadas.iter().any(|a| !*a) {
            return false;
        }
    }
    true
}

/// Apaga as superfícies com os nomes dados (a base duplica se o nome já existir).
pub(crate) fn apagar_superficies(host: &mut dyn HostApi, nomes: &[String], mudou: &mut bool) {
    let velhas: Vec<Handle> = nomes
        .iter()
        .flat_map(|n| superficies_com_nome(host.document(), n))
        .collect();
    for h in velhas {
        *mudou |= host.remove_entity(h);
    }
}

/// Hora atual no carimbo do LandXML (só a data e a hora da escrita).
fn carimbo_agora() -> Carimbo {
    let segundos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Carimbo::de_segundos_unix(segundos)
}

/// Número de ordem dos arquivos temporários do LandXML: duas gravações do mesmo processo recebem
/// números diferentes, mesmo com o mesmo registro.
static CONTADOR_TEMPORARIO: AtomicU64 = AtomicU64::new(0);

/// Caminho do LandXML temporário de uma cava: `trsul-cava-<registro><sufixo>-<pid>-<n>.xml` na pasta
/// temporária. O pid é o do processo do plugin, um por CAD aberto: separa dois CADs (cada um tem a
/// sua cava `CAVA_01`). O contador separa duas gravações do mesmo processo. Sem os dois, um CAD
/// podia ler ou apagar o arquivo do outro.
pub(crate) fn caminho_temporario(registro: &str, sufixo: &str) -> PathBuf {
    let pid = std::process::id();
    let n = CONTADOR_TEMPORARIO.fetch_add(1, Ordering::Relaxed);
    pasta_temporaria().join(format!("trsul-cava-{registro}{sufixo}-{pid}-{n}.xml"))
}

/// Pasta dos LandXML temporários. Nos testes, `PASTA_TEMPORARIA_DE_TESTE` pode trocá-la (para provocar
/// a falha de gravação).
#[cfg(not(test))]
fn pasta_temporaria() -> PathBuf {
    std::env::temp_dir()
}

/// Pasta dos LandXML temporários nos testes: a que o teste pôs, ou a pasta temporária do sistema.
#[cfg(test)]
fn pasta_temporaria() -> PathBuf {
    PASTA_TEMPORARIA_DE_TESTE
        .with(|pasta| pasta.borrow().clone())
        .unwrap_or_else(std::env::temp_dir)
}

// Pasta dos LandXML temporários trocada por um teste (uma por thread de teste). `None` usa a pasta
// temporária do sistema.
#[cfg(test)]
thread_local! {
    pub(crate) static PASTA_TEMPORARIA_DE_TESTE: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// Escreve o LandXML temporário com a superfície `tin` (com o nome `nome`), roda `LANDXMLIMPORT` e
/// confere a base. Serve à escavação (`sufixo` vazio) e ao terreno final (`sufixo` `-final`); o
/// arquivo temporário sai de `caminho_temporario`, com nome único por processo e por gravação.
///
/// Aceita = `run_command` sem erro, `status == "completed"`, sem `error` e exatamente uma superfície
/// com o nome. Caso contrário apaga o que sobrou com o nome e devolve `Recusada` com o erro da base.
/// `origem` não tem efeito nas superfícies: a base usa a origem da própria TIN (`civil_landxml`).
pub(crate) fn importar_superficie(
    host: &mut dyn HostApi,
    registro: &str,
    sufixo: &str,
    nome: &str,
    origem: Origem,
    tin: &Tin,
    mudou: &mut bool,
) -> Result<Superficie, String> {
    let exportacao = Exportacao {
        origem,
        projeto: "TRSul cava",
        carimbo: carimbo_agora(),
        superficies: vec![SuperficieExportada { nome, tin }],
        alinhamentos: Vec::new(),
    };
    // Falha ao montar ou gravar o LandXML é a superfície recusada (com o motivo), não um erro depois
    // de o registro já estar gravado.
    let xml = match escrever(&exportacao) {
        Ok(xml) => xml,
        Err(erro) => {
            return Ok(Superficie::Recusada(Some(format!(
                "não foi possível montar o LandXML da cava: {erro}"
            ))));
        }
    };
    let caminho = caminho_temporario(registro, sufixo);
    if let Err(erro) = std::fs::write(&caminho, xml) {
        // Gravação interrompida (ex.: disco cheio) pode deixar resto; o nome único nunca é sobrescrito.
        let _ = std::fs::remove_file(&caminho);
        return Ok(Superficie::Recusada(Some(format!(
            "não foi possível gravar o LandXML temporário: {erro}"
        ))));
    }
    let erro_base = rodar_landxmlimport(host, &caminho, mudou);
    let _ = std::fs::remove_file(&caminho);
    let contagem = superficies_com_nome(host.document(), nome).len();
    if erro_base.is_none() && contagem == 1 {
        return Ok(Superficie::Aceita);
    }
    for h in superficies_com_nome(host.document(), nome) {
        *mudou |= host.remove_entity(h);
    }
    Ok(Superficie::Recusada(erro_base))
}

/// Roda `LANDXMLIMPORT` pelo arquivo e devolve o erro da base (`None` = sem erro, status completo).
fn rodar_landxmlimport(host: &mut dyn HostApi, caminho: &Path, mudou: &mut bool) -> Option<String> {
    let line = match linha_do_import(caminho) {
        Ok(line) => line,
        Err(motivo) => return Some(motivo),
    };
    let saida = host.run_command(CommandRequest::Run { line });
    *mudou = true;
    match saida {
        Err(motivo) => Some(motivo),
        Ok(out) if out.status == "waiting_input" => Some(match cancelar_comando(host) {
            Ok(()) => "o comando ficou esperando entrada e foi cancelado".to_owned(),
            Err(motivo) => format!("o comando ficou esperando entrada: {motivo}"),
        }),
        Ok(out) if out.status != "completed" => {
            Some(format!("o comando não terminou (status «{}»)", out.status))
        }
        Ok(out) => out.error,
    }
}

/// Peças da cava: contorno de cada patamar, raios, cristas e pés, linha de encontro e, se recusada,
/// as faces 3D.
pub(crate) fn pecas_da_cava(
    def: &CavaDefinicao,
    res: &ResultadoCava,
    recusada: bool,
    aviso_lista: &mut Vec<String>,
) -> Vec<Peca> {
    let mut pecas = Vec::new();
    let origem = res.terreno.origem();
    for pat in &def.patamares {
        let pontos: Vec<[f64; 2]> = pat.contorno.iter().map(|p| [p.x, p.y]).collect();
        if pontos.len() >= 3 {
            pecas.push(Peca {
                classe: "CAVA_CONTORNO",
                camada: CAMADA_CAVA,
                estaca: None,
                lado: None,
                forma: Forma::Poli2d {
                    pontos,
                    fechada: true,
                },
            });
        }
    }
    for raio in res.cava.raios() {
        if raio.linha.len() >= 2 {
            let pts: Vec<[f64; 3]> = raio
                .linha
                .iter()
                .map(|&p| {
                    let g = origem.para_global(p);
                    [g.x, g.y, g.z]
                })
                .collect();
            pecas.push(Peca {
                classe: "CAVA_RAIO",
                camada: CAMADA_CAVA_RAIOS,
                estaca: None,
                lado: None,
                forma: Forma::Poli3d(pts),
            });
        }
    }
    // Cristas e pés: uma polilinha 3D por linha de lance, na cota real. Em linha fechada o último
    // ponto já repete o primeiro (contrato de `linhas_de_lance`); `Forma::Poli3d` não tem flag de
    // fechada, então esse ponto repetido é mantido como está.
    for linha in res.cava.linhas_de_lance() {
        if linha.pontos.len() < 2 {
            continue;
        }
        let pts: Vec<[f64; 3]> = linha
            .pontos
            .iter()
            .map(|&p| {
                let g = origem.para_global(p);
                [g.x, g.y, g.z]
            })
            .collect();
        let (classe, camada) = match linha.tipo {
            TipoLinhaDeLance::Crista => (CLASSE_CRISTA, CAMADA_CAVA_CRISTA),
            TipoLinhaDeLance::Pe => (CLASSE_PE, CAMADA_CAVA_PE),
        };
        pecas.push(Peca {
            classe,
            camada,
            estaca: None,
            lado: None,
            forma: Forma::Poli3d(pts),
        });
    }
    let escavacao = res.cava.escavacao();
    match bordas_externas(escavacao) {
        Some(lacos) => {
            let og = escavacao.origem();
            for laco in lacos {
                if laco.len() < 2 {
                    continue;
                }
                let mut pts: Vec<[f64; 3]> = laco
                    .iter()
                    .map(|p| {
                        let g = og.para_global(*p);
                        [g.x, g.y, g.z]
                    })
                    .collect();
                if let Some(primeiro) = pts.first().copied() {
                    pts.push(primeiro);
                }
                pecas.push(Peca {
                    classe: "CAVA_ENCONTRO",
                    camada: CAMADA_CAVA,
                    estaca: None,
                    lado: None,
                    forma: Forma::Poli3d(pts),
                });
            }
        }
        None => aviso_lista.push(AVISO_ENCONTRO.to_owned()),
    }
    if recusada {
        for tri in escavacao.triangulos() {
            let [a, b, c] = tri;
            let ga = origem.para_global(a);
            let gb = origem.para_global(b);
            let gc = origem.para_global(c);
            pecas.push(Peca {
                classe: "CAVA_MALHA",
                camada: CAMADA_CAVA,
                estaca: None,
                lado: None,
                forma: Forma::Face([[ga.x, ga.y, ga.z], [gb.x, gb.y, gb.z], [gc.x, gc.y, gc.z]]),
            });
        }
    }
    pecas
}

/// Corpo do grupo de desfazer: grava o registro, migra o antigo, apaga e importa a superfície e
/// desenha as peças. Devolve o erro da base da superfície, se ela foi recusada.
#[allow(clippy::too_many_arguments)]
fn gravar_no_grupo(
    host: &mut dyn HostApi,
    pedido: &PedidoCava,
    def: &CavaDefinicao,
    texto: &str,
    res: &ResultadoCava,
    registro: &str,
    mudou: &mut bool,
    aviso_lista: &mut Vec<String>,
) -> Result<Superficie, String> {
    gravar_registro(host, registro, texto)
        .map_err(|motivo| format!("não foi possível gravar a cava no desenho: {motivo}"))?;
    *mudou = true;

    // A migração só roda quando a cava editada é a antiga (`CAVA`): criar ou editar `CAVA_NN` não
    // toca no registro antigo nem nas entidades dele.
    if pedido.registro.as_deref() == Some(REGISTRO_ANTIGO) {
        migrar_antigo(host, mudou, aviso_lista);
    }

    // Regravar a cava deixa o terreno final dela desatualizado: ele é apagado aqui (com aviso). Com a
    // troca de nome, o «<antigo> - terreno final» também sai, senão fica órfão (I-1), e o aviso vale
    // para ele também (com o nome atual da cava).
    let nome_final = format!("{} - terreno final", pedido.nome);
    let final_antigo = pedido
        .nome_antigo
        .as_ref()
        .filter(|antigo| **antigo != pedido.nome)
        .map(|antigo| format!("{antigo} - terreno final"));
    let tinha_terreno_final = !superficies_com_nome(host.document(), &nome_final).is_empty()
        || final_antigo
            .as_ref()
            .is_some_and(|nome| !superficies_com_nome(host.document(), nome).is_empty());
    let mut nomes = vec![format!("{} - escavação", pedido.nome), nome_final];
    if let Some(antigo) = &pedido.nome_antigo
        && *antigo != pedido.nome
    {
        nomes.push(format!("{antigo} - escavação"));
    }
    nomes.extend(final_antigo);
    apagar_superficies(host, &nomes, mudou);
    if tinha_terreno_final {
        aviso_lista.push(format!(
            "o terreno final da cava «{}» foi apagado porque a cava foi regravada; rode TRS_CAVATERRENOFINAL de novo",
            pedido.nome
        ));
    }

    let nome_superficie = format!("{} - escavação", pedido.nome);
    let superficie = importar_superficie(
        host,
        registro,
        "",
        &nome_superficie,
        res.terreno.origem(),
        res.cava.escavacao(),
        mudou,
    )?;
    let recusada = matches!(superficie, Superficie::Recusada(_));
    if let Superficie::Recusada(erro_base) = &superficie {
        let aviso = match erro_base {
            Some(erro) => format!("{AVISO_RECUSA} (erro da base: {erro})"),
            None => AVISO_RECUSA.to_owned(),
        };
        aviso_lista.push(aviso);
    }

    let pecas = pecas_da_cava(def, res, recusada, aviso_lista);
    let camadas: [Camada; 4] = [
        (CAMADA_CAVA, false),
        (CAMADA_CAVA_RAIOS, false),
        (CAMADA_CAVA_CRISTA, false),
        (CAMADA_CAVA_PE, false),
    ];
    let desenhado = desenhar_no_grupo(
        host,
        &CLASSES_DESENHO,
        Some(registro),
        &pecas,
        &camadas,
        COMPRIMENTO_HACHURA,
        CLASSE_MALHA,
        CLASSE_TERRENO_FINAL,
        mudou,
    )?;
    aviso_lista.extend(desenhado.avisos);
    Ok(superficie)
}

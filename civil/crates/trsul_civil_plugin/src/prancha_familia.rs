//! Família de folhas de uma prancha (Parte 2C2 do concreto genérico): o que é de uma prancha e o que é de outra.
//!
//! A prancha de armação (`ARMADURA`) e a de fôrma (`FORMA`) usam o mesmo desenho: layouts `<prefixo><slug>-NN`, peças
//! e viewports com XDATA de classe própria, nome da prancha no XDATA e cores de plotagem. Cada família tem o seu
//! prefixo e as suas classes, e as funções abaixo recebem `&Familia`: uma família nunca vê nem apaga o que é da outra,
//! mesmo com o mesmo nome de prancha (teste em `prancha_familia/testes.rs`).
//!
//! Só muda a família; o comportamento de `ARMADURA` é o de antes. O nome da folha tem o mesmo tamanho nas duas
//! famílias (`TRS-ARM-` e `TRS-FOR-` têm 8 letras), então o limite do slug (60) serve às duas (até 255 no layout).

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use aco_lista::folha::FormatoFolha;
use ocs_plugin_api::host::document::entities::EntityType;
use ocs_plugin_api::host::document::objects::ObjectType;
use ocs_plugin_api::host::document::types::Color;
use ocs_plugin_api::host::{
    ExtendedDataRecord, Handle, HostApi, LayerConfig, TableOperation, XDataValue,
};

use crate::canal_escrita::APP_XDATA;
use crate::csv_saida::caminho_do_desenho;
use crate::prancha_montar::JanelaMovida;
use crate::prancha_registro::slug;
use crate::pranchas::gerar_pdf;

/// Uma família de folhas: o prefixo do nome das folhas e as classes do XDATA das peças e dos viewports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Familia {
    /// Prefixo do nome de cada folha, antes do slug da prancha (`TRS-ARM-`).
    pub prefixo: &'static str,
    /// Classe do XDATA das peças da prancha (linhas, polilinhas, textos).
    pub classe_prancha: &'static str,
    /// Classe do XDATA dos viewports da prancha.
    pub classe_janela: &'static str,
    /// Texto entre o slug e o `.pdf` (o slug não tem ponto, então o nome de uma família nunca é o da outra).
    pub sufixo_pdf: &'static str,
}

/// Família da prancha de armação (os valores de sempre).
pub(crate) const ARMADURA: Familia = Familia {
    prefixo: "TRS-ARM-",
    classe_prancha: "ARMADURA_PRANCHA",
    classe_janela: "ARMADURA_PRANCHA_JANELA",
    sufixo_pdf: "",
};

/// Família da prancha de fôrma (Parte 2C2). Até a Parte B2 só os testes a usam.
#[allow(dead_code)]
pub(crate) const FORMA: Familia = Familia {
    prefixo: "TRS-FOR-",
    classe_prancha: "FORMA_PRANCHA",
    classe_janela: "FORMA_JANELA",
    sufixo_pdf: ".forma",
};

/// Marca extra do XDATA de um viewport que o usuário moveu.
pub(crate) const MARCA_MOVIDA: &str = "movida";
/// Versão do XDATA das peças e dos viewports. Outra versão (de um desenho mais novo) é dado alheio.
const VERSAO_XDATA: i16 = 1;
/// Entidades por chamada de `remove_entities`.
const LOTE: usize = 5000;
/// Movimento de um viewport, em mm (hipotenusa), a partir do qual ele conta como movido.
const TOL_MOVIDA_MM: f64 = 0.01;
/// Cor de plotagem preta (ACI 7).
const COR_PRETO: i16 = 7;

/// Nome da folha `indice` (a partir de 0) da prancha: prefixo da família + slug + `-` + número com 2 algarismos.
#[must_use]
pub(crate) fn nome_da_folha(f: &Familia, prancha: &str, indice: usize) -> String {
    format!("{}{}-{:02}", f.prefixo, slug(prancha), indice + 1)
}

/// Índice (a partir de 0) da folha `layout` da prancha, ou `None` se o nome não é de uma folha dela. Só vale o
/// nome que `nome_da_folha` gera (sem diferença de maiúscula): `TRS-ARM-P1-1` e `TRS-ARM-P1-001` não são a folha 1.
#[must_use]
pub(crate) fn indice_da_folha(f: &Familia, prancha: &str, layout: &str) -> Option<usize> {
    let prefixo = format!("{}{}-", f.prefixo, slug(prancha));
    let inicio = layout.get(..prefixo.len())?;
    if !inicio.eq_ignore_ascii_case(&prefixo) {
        return None;
    }
    let numero = layout.get(prefixo.len()..)?;
    if numero.is_empty() || !numero.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: usize = numero.parse().ok()?;
    let k = n.checked_sub(1)?;
    nome_da_folha(f, prancha, k)
        .eq_ignore_ascii_case(layout)
        .then_some(k)
}

/// Põe a folha `k` da prancha `prancha` em dia: cria o layout se a família não o tem, e ajusta a página ao papel
/// `formato`. Devolve o bloco do layout (onde vão as entidades da folha).
///
/// # Errors
/// O host recusa criar o layout ou ajustar a página, ou o layout criado não tem bloco.
pub(crate) fn folha_da_prancha(
    f: &Familia,
    host: &mut dyn HostApi,
    prancha: &str,
    k: usize,
    familia: &[(String, usize, Handle)],
    formato: FormatoFolha,
) -> Result<Handle, String> {
    let layout = nome_da_folha(f, prancha, k);
    let bloco = match familia.iter().find(|(_, kk, _)| *kk == k) {
        Some((_, _, bloco)) => *bloco,
        None => {
            host.table_operation(TableOperation::LayoutCreate {
                name: layout.clone(),
            })
            .map_err(|e| format!("não criou a folha {layout}: {e}"))?;
            bloco_do_layout(host, &layout)
                .ok_or_else(|| format!("a folha {layout} não tem bloco"))?
        }
    };
    host.table_operation(TableOperation::LayoutSetPage {
        name: layout.clone(),
        paper_size: Some(formato.papel_mm()),
        rotation: Some(0),
        scale: Some([1.0, 1.0]),
    })
    .map_err(|e| format!("não ajustou a página da folha {layout}: {e}"))?;
    Ok(bloco)
}

/// Tira as folhas que sobraram (de índice `usadas` ou mais) com desenho da família. Folha que sobrou com desenho
/// nosso sai (sem o nosso), se não tem desenho do usuário; senão fica e avisa. Folha que sobrou sem nada nosso fica
/// como está, sem aviso.
///
/// # Errors
/// O host recusa apagar uma folha.
pub(crate) fn tirar_folhas_que_sobram(
    f: &Familia,
    host: &mut dyn HostApi,
    nome: &str,
    usadas: usize,
    familia: &[(String, usize, Handle)],
    com_nossas: &[Handle],
    avisos: &mut Vec<String>,
) -> Result<(), String> {
    for (layout, k, bloco) in familia {
        if *k < usadas || !com_nossas.contains(bloco) {
            continue;
        }
        if tem_entidade_alheia(f, host, *bloco, nome) {
            avisos.push(format!(
                "a folha {layout} não é mais usada, mas tem desenhos seus; apague à mão"
            ));
        } else {
            host.table_operation(TableOperation::LayoutDelete {
                name: layout.clone(),
            })
            .map_err(|e| format!("não apagou a folha {layout}: {e}"))?;
            avisos.push(format!("a folha {layout} saiu: não é mais usada"));
        }
    }
    Ok(())
}

/// XDATA de uma entidade da prancha: classe (de peça ou de viewport, conforme `janela`), versão 1, nome da prancha e
/// os textos extras.
pub(crate) fn carimbo(
    f: &Familia,
    janela: bool,
    nome: &str,
    extra: &[String],
) -> ExtendedDataRecord {
    let classe = if janela {
        f.classe_janela
    } else {
        f.classe_prancha
    };
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(classe.into()));
    r.add_value(XDataValue::Integer16(VERSAO_XDATA));
    r.add_value(XDataValue::String(nome.into()));
    for texto in extra {
        r.add_value(XDataValue::String(texto.clone()));
    }
    r
}

/// `true` se o XDATA é desta prancha: classe de peça ou de viewport, versão 1 e o nome dela. Outra versão ou outro
/// nome é dado alheio.
pub(crate) fn e_xdata_da_prancha(f: &Familia, r: &ExtendedDataRecord, nome: &str) -> bool {
    matches!(
        (r.values.first(), r.values.get(1), r.values.get(2)),
        (Some(XDataValue::String(classe)), Some(XDataValue::Integer16(VERSAO_XDATA)), Some(XDataValue::String(n)))
            if (classe == f.classe_prancha || classe == f.classe_janela) && n == nome
    )
}

/// `true` se a entidade tem o XDATA desta prancha `nome`.
pub(crate) fn e_nossa(f: &Familia, host: &dyn HostApi, handle: Handle, nome: &str) -> bool {
    host.read_record(handle, APP_XDATA)
        .is_some_and(|r| e_xdata_da_prancha(f, r, nome))
}

/// `true` se o layout de bloco `bloco` tem entidade que não é desta prancha: nem o viewport 1 da base (que
/// todo layout tem) nem a de nenhuma outra peça ou viewport da prancha (que conta como alheia).
pub(crate) fn tem_entidade_alheia(
    f: &Familia,
    host: &dyn HostApi,
    bloco: Handle,
    nome: &str,
) -> bool {
    host.document().entities().any(|e| {
        let c = e.common();
        if c.owner_handle != bloco {
            return false;
        }
        if e_nossa(f, host, c.handle, nome) {
            return false;
        }
        !matches!(e, EntityType::Viewport(vp) if vp.id == 1)
    })
}

/// Layouts da família de folhas da prancha `prancha`: nome, índice (a partir de 0) e bloco.
pub(crate) fn layouts_da_familia(
    f: &Familia,
    host: &dyn HostApi,
    prancha: &str,
) -> Vec<(String, usize, Handle)> {
    host.document()
        .objects
        .values()
        .filter_map(|obj| match obj {
            ObjectType::Layout(l) => {
                indice_da_folha(f, prancha, &l.name).map(|k| (l.name.clone(), k, l.block_record))
            }
            _ => None,
        })
        .collect()
}

/// Entidades desta prancha: dono é o bloco de um layout da família e o XDATA é o dela (B2). Um layout copiado
/// pelo usuário (`TRS-ARM-P1-01 COPIA`) não é da família, e as cópias das entidades nele não entram.
pub(crate) fn entidades_nossas(f: &Familia, host: &dyn HostApi, nome: &str) -> Vec<Handle> {
    let blocos: Vec<Handle> = layouts_da_familia(f, host, nome)
        .into_iter()
        .map(|(_, _, b)| b)
        .collect();
    host.document()
        .entities()
        .filter(|e| {
            blocos.contains(&e.common().owner_handle) && e_nossa(f, host, e.common().handle, nome)
        })
        .map(|e| e.common().handle)
        .collect()
}

/// Dos blocos `blocos` (de layouts da família), os que têm entidade desta prancha.
pub(crate) fn blocos_com_nossas(
    f: &Familia,
    host: &dyn HostApi,
    nome: &str,
    blocos: &[Handle],
) -> Vec<Handle> {
    let mut saida: Vec<Handle> = Vec::new();
    for e in host.document().entities() {
        let dono = e.common().owner_handle;
        if blocos.contains(&dono)
            && !saida.contains(&dono)
            && e_nossa(f, host, e.common().handle, nome)
        {
            saida.push(dono);
        }
    }
    saida
}

/// Bloco do layout `nome` (sem diferença de maiúscula), se existe.
pub(crate) fn bloco_do_layout(host: &dyn HostApi, nome: &str) -> Option<Handle> {
    host.document().objects.values().find_map(|obj| match obj {
        ObjectType::Layout(l) if l.name.eq_ignore_ascii_case(nome) => Some(l.block_record),
        _ => None,
    })
}

/// `true` se existe layout com o nome (sem diferença de maiúscula).
pub(crate) fn layout_existe(host: &dyn HostApi, nome: &str) -> bool {
    bloco_do_layout(host, nome).is_some()
}

/// Folhas `k < n` que a prancha vai usar. Se `ja_gravada` (a prancha já está no registro atual), os layouts que existem
/// são reusados (o que é do usuário neles fica). Prancha nova com um layout de nome igual é recusada, sem mudar nada.
pub(crate) fn conferir_folhas_livres(
    f: &Familia,
    host: &dyn HostApi,
    ja_gravada: bool,
    prancha: &str,
    folhas: usize,
) -> Result<(), String> {
    if ja_gravada {
        return Ok(());
    }
    for k in 0..folhas {
        let layout = nome_da_folha(f, prancha, k);
        if layout_existe(host, &layout) {
            return Err(format!(
                "já existe um layout {layout} que não é da prancha; apague ou renomeie o layout e rode de novo"
            ));
        }
    }
    Ok(())
}

/// Um viewport achado para um corte: a folha do layout onde ele está, a folha que o XDATA diz, o centro atual, o
/// desvio do centro gravado e a marca `movida`.
#[derive(Clone, Copy)]
struct Achado {
    folha: usize,
    folha_do_xdata: usize,
    centro: [f64; 2],
    desvio: f64,
    marcada: bool,
}

/// Viewports movidos pelo usuário da prancha `prancha`: corte → folha e centro atual. A folha é a do layout onde
/// o viewport está. Só entram os viewports desta prancha num layout da família. Um corte com mais de um viewport
/// (uma cópia do usuário, por exemplo) fica com o da folha que o XDATA diz; entre esses, o do centro gravado; e
/// depois, o de menor desvio. O aviso diz quantos havia. Um viewport conta como movido se a marca `movida` está no
/// XDATA, se o centro saiu do gravado por mais de 0,01 mm, ou se ele está numa folha que não é a do XDATA.
pub(crate) fn janelas_movidas(
    f: &Familia,
    host: &dyn HostApi,
    prancha: &str,
) -> (BTreeMap<String, JanelaMovida>, Vec<String>) {
    let familia = layouts_da_familia(f, host, prancha);
    let mut achados: BTreeMap<String, Vec<Achado>> = BTreeMap::new();
    for ent in host.document().entities() {
        let EntityType::Viewport(vp) = ent else {
            continue;
        };
        let dono = ent.common().owner_handle;
        let Some(folha) = familia
            .iter()
            .find(|(_, _, b)| *b == dono)
            .map(|(_, k, _)| *k)
        else {
            continue;
        };
        let Some(r) = host.read_record(ent.common().handle, APP_XDATA) else {
            continue;
        };
        if !matches!(r.values.first(), Some(XDataValue::String(c)) if c == f.classe_janela)
            || !e_xdata_da_prancha(f, r, prancha)
        {
            continue;
        }
        let (
            Some(XDataValue::String(corte)),
            Some(XDataValue::String(folha_x)),
            Some(XDataValue::String(x)),
            Some(XDataValue::String(y)),
        ) = (
            r.values.get(3),
            r.values.get(4),
            r.values.get(5),
            r.values.get(6),
        )
        else {
            continue;
        };
        let (Ok(folha_do_xdata), Ok(x), Ok(y)) =
            (folha_x.parse::<usize>(), x.parse::<f64>(), y.parse::<f64>())
        else {
            continue;
        };
        let centro = [vp.center.x, vp.center.y];
        let marcada = matches!(r.values.get(7), Some(XDataValue::String(m)) if m == MARCA_MOVIDA);
        let desvio = (centro[0] - x).hypot(centro[1] - y);
        achados.entry(corte.clone()).or_default().push(Achado {
            folha,
            folha_do_xdata,
            centro,
            desvio,
            marcada,
        });
    }
    let mut saida: BTreeMap<String, JanelaMovida> = BTreeMap::new();
    let mut avisos: Vec<String> = Vec::new();
    for (corte, lista) in achados {
        let total = lista.len();
        // Primeiro a folha do XDATA; entre elas, o que está no centro gravado; depois, o de menor desvio.
        let escolhido = lista.iter().copied().min_by(|a, b| {
            (a.folha != a.folha_do_xdata)
                .cmp(&(b.folha != b.folha_do_xdata))
                .then((a.desvio > TOL_MOVIDA_MM).cmp(&(b.desvio > TOL_MOVIDA_MM)))
                .then(a.desvio.partial_cmp(&b.desvio).unwrap_or(Ordering::Equal))
        });
        let Some(escolha) = escolhido else {
            continue;
        };
        if total > 1 {
            avisos.push(format!(
                "o corte {corte} tinha {total} janelas na prancha {prancha}; ficou uma"
            ));
        }
        let movida = escolha.marcada
            || escolha.desvio > TOL_MOVIDA_MM
            || escolha.folha != escolha.folha_do_xdata;
        if movida {
            saida.insert(
                corte,
                JanelaMovida {
                    folha: escolha.folha,
                    centro_mm: escolha.centro,
                },
            );
        }
    }
    (saida, avisos)
}

/// Apaga as entidades desta prancha `nome` (ver `entidades_nossas`), em lotes. Devolve quantas.
pub(crate) fn apagar_nossas_entidades(
    f: &Familia,
    host: &mut dyn HostApi,
    nome: &str,
) -> Result<usize, String> {
    let velhas = entidades_nossas(f, host, nome);
    for lote in velhas.chunks(LOTE) {
        let resultado = host.remove_entities(lote.to_vec());
        if resultado.len() != lote.len() || resultado.iter().any(|ok| !*ok) {
            return Err(format!(
                "não foi possível apagar as entidades da prancha {nome} (camada travada?)"
            ));
        }
    }
    Ok(velhas.len())
}

/// Cores de plotagem: as camadas de `camadas` que existem e não são 7, e as que começam por um dos `prefixos` (em
/// maiúsculas), que existem e não são 7. Devolve o nome e a cor de antes, para voltar. Lê a tabela de camadas uma vez.
pub(crate) fn camadas_para_preto(
    host: &dyn HostApi,
    camadas: &[&str],
    prefixos: &[&str],
) -> Vec<(String, Color)> {
    let doc = host.document();
    let mut saida: Vec<(String, Color)> = Vec::new();
    for nome in camadas {
        if let Some(l) = doc
            .layers
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(nome))
            && l.color.index() != Some(7)
        {
            saida.push((l.name.clone(), l.color));
        }
    }
    for l in doc.layers.iter() {
        let corte = prefixos
            .iter()
            .any(|p| l.name.to_ascii_uppercase().starts_with(*p));
        let ja = saida.iter().any(|(n, _)| n.eq_ignore_ascii_case(&l.name));
        if corte && !ja && l.color.index() != Some(7) {
            saida.push((l.name.clone(), l.color));
        }
    }
    saida
}

/// Muda a cor de uma camada por `LayerModify`. O erro sai como texto.
pub(crate) fn pinta_camada(host: &mut dyn HostApi, nome: &str, cor: Color) -> Result<(), String> {
    host.table_operation(TableOperation::LayerModify {
        config: LayerConfig {
            name: nome.into(),
            color: Some(cor),
            ..Default::default()
        },
    })
    .map(|_| ())
}

/// Um PDF por prancha, ao lado do DWG: `<stem>-<slug>.pdf` (na fôrma, `<stem>-<slug>.forma.pdf`). Com as camadas de plotagem em preto; as cores de
/// antes voltam sempre, também se o `-PUBLISH` falha. Devolve o erro (com todas as camadas que não voltaram) ou
/// `None`. Sem o desenho salvo, só avisa.
pub(crate) fn gerar_pdfs(
    f: &Familia,
    host: &mut dyn HostApi,
    comando: &str,
    pdfs: &[(String, Vec<String>)],
    camadas: &[&str],
    prefixos: &[&str],
) -> Option<String> {
    let Some(dwg) = caminho_do_desenho(host) else {
        host.push_info(&format!(
            "aviso: {comando}: o desenho ainda não foi salvo; as folhas foram criadas, mas o PDF não foi gerado (salve o desenho e rode de novo)"
        ));
        return None;
    };
    let antes = camadas_para_preto(host, camadas, prefixos);
    let mut mudadas: Vec<(String, Color)> = Vec::new();
    let mut partes: Vec<String> = Vec::new();
    for (nome, cor) in &antes {
        match pinta_camada(host, nome, Color::Index(COR_PRETO as u8)) {
            Ok(()) => mudadas.push((nome.clone(), *cor)),
            Err(motivo) => {
                partes.push(format!(
                    "não mudou a cor da camada {nome}: {motivo}; o PDF não foi gerado"
                ));
                break;
            }
        }
    }
    if partes.is_empty() {
        for (prancha, nomes) in pdfs {
            if let Some(pdf) = caminho_pdf_prancha(f, &dwg, prancha) {
                gerar_pdf(host, comando, &pdf, nomes);
            }
        }
    }
    for (nome, cor) in &mudadas {
        if let Err(motivo) = pinta_camada(host, nome, *cor) {
            partes.push(format!("a cor da camada {nome} não voltou: {motivo}"));
        }
    }
    if partes.is_empty() {
        None
    } else {
        Some(partes.join("; "))
    }
}

/// `<pasta>/<stem>-<slug><sufixo da família>.pdf` ao lado do DWG.
pub(crate) fn caminho_pdf_prancha(f: &Familia, dwg: &Path, prancha: &str) -> Option<PathBuf> {
    let pasta = dwg.parent().filter(|p| !p.as_os_str().is_empty())?;
    let stem = dwg.file_stem()?.to_str()?;
    Some(pasta.join(format!("{stem}-{}{}.pdf", slug(prancha), f.sufixo_pdf)))
}

#[cfg(test)]
mod testes;

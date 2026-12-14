//! Comando `TRS_ENSECADEIRA3D`: desenha no DWG um corpo 3D por zona (material) da ensecadeira,
//! como malha (`PolyfaceMesh`) numa camada por material, com carimbo `TRSUL_CIVIL` de 8 valores.
//! Com a caixa «Converter em sólido (CONVTOSOLID)» marcada, cada malha vai ao `CONVTOSOLID` até
//! `ORCAMENTO_CONVERSAO_S` segundos; o que sobra fica em malha, com um aviso.
//!
//! `TRS_ENSECADEIRA3D` abre sempre a janela (escolha da ensecadeira e a caixa) e só guarda o
//! pedido, com `CommandStep::Dispatch(TRS_ENSECADEIRA3D_EXECUTAR)`. O cálculo roda em fio separado
//! com pulso, e a escrita (limpeza, desenho e conversão) fica num único grupo de desfazer. Recalcular
//! a planta não refaz o 3D: rode o comando de novo.

use std::sync::Mutex;
use std::time::Instant;

use civil_base::{Estaca, Origem};
use civil_cli::formato::fixo;
use civil_cli::{ErroCli, corredor_ensecadeira_do_projeto_com, estaca_texto};
use civil_secao::{
    CorpoZona, CurvaFechada, TipoCorpo, corpos_por_zona_limitado, curvas_fechadas, malha_fechada,
    volume_malha,
};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::{PolyfaceFace, PolyfaceMesh, PolyfaceVertex};
use ocs_plugin_api::host::{
    CommandRequest, CommandStep, EntityType, Handle, HostApi, InteractiveCommand, LayerConfig,
    XDataValue,
};

use crate::canal::avisos;
use crate::canal_escrita::APP_XDATA;
use crate::ensecadeira::{carimbo_ensecadeira, slug_do_nome, valor_da_resposta};
use crate::importar_landxml::{Guarda, guardar, tirar};
use crate::projeto::vencido;
use crate::projeto_calculo::{
    entrada_obra_da_ensecadeira, ler_projeto_do_desenho, preparar_ensecadeira,
};
use crate::pulso::com_pulso;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_ENSECADEIRA3D";
/// Comando interno despachado depois da janela.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ENSECADEIRA3D_EXECUTAR";
/// Classe do carimbo dos corpos 3D (`TRSUL_CIVIL`, valor 0).
pub(crate) const CLASSE_CORPO3D: &str = "ENSECADEIRA_CORPO3D";
/// Prefixo das camadas dos corpos: `TRS-ENSECADEIRA-3D-<MATERIAL>`.
pub(crate) const PREFIXO_CAMADA: &str = "TRS-ENSECADEIRA-3D-";
/// Vértices por corpo em malha (acima disso o desenho fica pesado demais).
pub(crate) const LIMITE_MALHA: usize = 30_000;
/// Vértices por corpo que vai ao `CONVTOSOLID` (a base leva mais de 30 s acima de ~12 mil).
pub(crate) const LIMITE_SOLIDO: usize = 4_000;
/// Vértices de uma `PolyfaceMesh` íntegra (o índice de face é `i16`; ver fatos da base, 3D B0).
pub(crate) const MAX_POLYFACE: usize = 32_764;
/// Tempo, em segundos, contado do início do comando (`executar_com`, cálculo incluído), depois do
/// qual a conversão para e o resto fica em malha. A chamada inteira da base tem teto de 300 s.
pub(crate) const ORCAMENTO_CONVERSAO_S: f64 = 200.0;

/// Rótulo do grupo de desfazer único.
const ROTULO_DESFAZER: &str = "TRSul: ensecadeira 3D";
/// Título da janela.
const TITULO_JANELA: &str = "TRSul: ensecadeira 3D";
/// Id do grupo de controles da janela (vira `DialogValue::Fields` na resposta).
const ID_GRUPO: &str = "ensecadeira3d.opcoes";
/// Id da escolha da ensecadeira.
const ID_ESCOLHA: &str = "ensecadeira3d.escolha";
/// Id da caixa de conversão.
const ID_CONVERTER: &str = "ensecadeira3d.converter";
/// Entidades por lote em `add_entities` / `remove_entities`.
const LOTE: usize = 5000;

/// Pedido da janela, aguardando `TRS_ENSECADEIRA3D_EXECUTAR`: nome e se converte.
static PENDENTE_3D: Guarda<(String, bool)> = Mutex::new(None);

/// Janela de escolha da ensecadeira e da conversão. Sempre abre, mesmo com uma ensecadeira só.
#[derive(Debug)]
pub(crate) struct JanelaEnsecadeira3d {
    /// Nomes das ensecadeiras do projeto, na ordem de definição.
    pub(crate) nomes: Vec<String>,
}

impl JanelaEnsecadeira3d {
    fn dialogo(&self) -> DialogDef {
        DialogDef::new(TITULO_JANELA)
            .width(460.0)
            .with_row(DialogRow::single(DialogControl::InfoText {
                text: "Desenha um corpo 3D por zona da ensecadeira, em malha, numa camada por \
                       material. Com a caixa marcada, cada malha é convertida em sólido \
                       (CONVTOSOLID); o que passar do tempo de conversão fica em malha."
                    .to_owned(),
                align_h: None,
            }))
            .with_row(DialogRow::single(DialogControl::Fields {
                id: ID_GRUPO.to_owned(),
                title: Some("Corpos 3D".to_owned()),
                controls: vec![
                    DialogControl::Choice {
                        id: ID_ESCOLHA.to_owned(),
                        label: "Ensecadeira".to_owned(),
                        options: self.nomes.clone(),
                        default_index: 0,
                    },
                    DialogControl::Checkbox {
                        id: ID_CONVERTER.to_owned(),
                        label: "Converter em sólido (CONVTOSOLID)".to_owned(),
                        default: false,
                    },
                ],
                collapsed: false,
            }))
    }
}

impl InteractiveCommand for JanelaEnsecadeira3d {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.dialogo())
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                let idx = match valor_da_resposta(&mapa, ID_ESCOLHA) {
                    Some(DialogValue::Choice { index, .. }) => *index,
                    _ => 0,
                };
                let escolhido = self
                    .nomes
                    .get(idx)
                    .or_else(|| self.nomes.first())
                    .cloned()
                    .unwrap_or_default();
                let converter = matches!(
                    valor_da_resposta(&mapa, ID_CONVERTER),
                    Some(DialogValue::Bool(true))
                );
                guardar(&PENDENTE_3D, Ok((escolhido, converter)));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Comando `TRS_ENSECADEIRA3D`: só abre a janela. Sem ensecadeira no projeto, dá o mesmo erro de
/// `TRS_ENSECADEIRASECOES` e não abre nada.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let projeto = match ler_projeto_do_desenho(host) {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let nomes: Vec<String> = projeto
        .ensecadeiras
        .iter()
        .map(|e| e.nome.clone())
        .collect();
    if nomes.is_empty() {
        host.push_error(&format!(
            "{COMANDO}: o projeto não define nenhuma ensecadeira; rode TRS_ENSECADEIRA primeiro"
        ));
        return;
    }
    host.start_interactive(Box::new(JanelaEnsecadeira3d { nomes }));
}

/// Comando interno `TRS_ENSECADEIRA3D_EXECUTAR`: consome a escolha da janela e desenha.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_3D) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let Some((instante, resultado)) = pendente else {
        host.push_error(&format!(
            "{COMANDO}: nenhum pedido ativo; rode {COMANDO} primeiro"
        ));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "{COMANDO}: pedido expirado; rode {COMANDO} de novo"
        ));
        return;
    }
    let (nome, converter) = match resultado {
        Ok(p) => p,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    executar_com(host, &nome, converter);
}

/// Desenha os corpos 3D da ensecadeira `nome` (com conversão se `converter`), relendo o relógio real.
pub(crate) fn executar_com(host: &mut dyn HostApi, nome: &str, converter: bool) {
    let inicio = Instant::now();
    executar_com_relogio(host, nome, converter, &move || {
        inicio.elapsed().as_secs_f64()
    });
}

/// Limite de vértices por corpo: `LIMITE_SOLIDO` se vai converter, `LIMITE_MALHA` se não.
pub(crate) fn limite_para(converter: bool) -> usize {
    if converter {
        LIMITE_SOLIDO
    } else {
        LIMITE_MALHA
    }
}

/// `true` se a conversão já passou do orçamento: `agora - inicio > ORCAMENTO_CONVERSAO_S`.
pub(crate) fn orcamento_estourado(agora: f64, inicio: f64) -> bool {
    agora - inicio > ORCAMENTO_CONVERSAO_S
}

/// Camada de um material: `TRS-ENSECADEIRA-3D-` mais o slug do nome em maiúsculas.
pub(crate) fn camada_do_material(material: &str) -> String {
    format!("{PREFIXO_CAMADA}{}", slug_do_nome(material).to_uppercase())
}

/// Monta a `PolyfaceMesh` de um corpo, em coordenadas globais (`Origem::para_global`), com a
/// camada do material e o carimbo de 8 valores. `Err` com o motivo de não desenhar: mais de
/// `MAX_POLYFACE` vértices, malha não fechada ou índice de triângulo fora dos vértices.
pub(crate) fn malha_do_corpo(
    corpo: &CorpoZona,
    origem: &Origem,
    nome: &str,
) -> Result<PolyfaceMesh, String> {
    let n = corpo.malha.vertices.len();
    if n > MAX_POLYFACE {
        return Err(format!(
            "{n} vértices, acima do limite de {MAX_POLYFACE} da malha"
        ));
    }
    if !malha_fechada(&corpo.malha) {
        return Err("malha não fechada".to_owned());
    }
    if !corpo
        .malha
        .triangulos
        .iter()
        .all(|t| t.iter().all(|&i| i < n))
    {
        return Err("índice de triângulo fora dos vértices".to_owned());
    }
    let mut pf = PolyfaceMesh::new();
    pf.common.layer = camada_do_material(&corpo.material);
    let ids: Vec<i16> = corpo
        .malha
        .vertices
        .iter()
        .map(|p| {
            let g = origem.para_global(*p);
            pf.add_vertex(PolyfaceVertex::from_xyz(g.x, g.y, g.z))
        })
        .collect();
    for &[a, b, c] in &corpo.malha.triangulos {
        if let (Some(&ia), Some(&ib), Some(&ic)) = (ids.get(a), ids.get(b), ids.get(c)) {
            pf.add_face(PolyfaceFace::triangle(ia, ib, ic));
        }
    }
    let mut registro = carimbo_ensecadeira(CLASSE_CORPO3D, nome, Some(corpo.estaca_inicial));
    registro.add_value(XDataValue::String(corpo.material.clone()));
    registro.add_value(XDataValue::String(texto_do_tipo(corpo.tipo).to_owned()));
    registro.add_value(XDataValue::String(fixo(corpo.estaca_final, 3)));
    registro.add_value(XDataValue::String(fixo(volume_malha(&corpo.malha), 3)));
    pf.common.extended_data.add_record(registro);
    Ok(pf)
}

/// `LIGADO` ou `BLOCO`, como vai no carimbo.
fn texto_do_tipo(tipo: TipoCorpo) -> &'static str {
    match tipo {
        TipoCorpo::Ligado => "LIGADO",
        TipoCorpo::Bloco => "BLOCO",
    }
}

/// `true` se a entidade tem carimbo `TRSUL_CIVIL` de classe `ENSECADEIRA_CORPO3D` e pertence à
/// ensecadeira `nome`. Nada além disso entra na limpeza.
pub(crate) fn pertence_aos_corpos(host: &dyn HostApi, handle: Handle, nome: &str) -> bool {
    let Some(reg) = host.read_record(handle, APP_XDATA) else {
        return false;
    };
    let classe_ok = matches!(
        reg.values.first(),
        Some(XDataValue::String(c)) if c.as_str() == CLASSE_CORPO3D
    );
    let nome_ok = matches!(
        reg.values.get(2),
        Some(XDataValue::String(n)) if n.as_str() == nome
    );
    classe_ok && nome_ok
}

/// Apaga, em lotes de `LOTE`, os corpos 3D anteriores da ensecadeira `nome`.
fn apagar_corpos_anteriores(
    host: &mut dyn HostApi,
    nome: &str,
    mudou: &mut bool,
) -> Result<(), String> {
    let velhos: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| pertence_aos_corpos(&*host, *h, nome))
        .collect();
    for lote in velhos.chunks(LOTE) {
        let total = lote.len();
        let apagadas = host.remove_entities(lote.to_vec());
        if apagadas.iter().any(|ok| *ok) {
            *mudou = true;
        }
        if apagadas.len() != total || apagadas.iter().any(|ok| !*ok) {
            return Err(format!(
                "não foi possível apagar os corpos 3D anteriores da ensecadeira «{nome}» \
                 (camada travada?)"
            ));
        }
    }
    Ok(())
}

/// Um corpo montado, pronto para ir ao desenho.
struct Montada {
    rotulo: String,
    material: String,
    volume: f64,
    pf: PolyfaceMesh,
}

/// Um corpo desenhado: handle da malha e o que a mensagem final precisa.
struct Desenhado {
    handle: Handle,
    rotulo: String,
    material: String,
    volume: f64,
}

/// O que a escrita (desenho e conversão) produziu.
#[derive(Default)]
struct Resumo {
    desenhados: Vec<Desenhado>,
    nao_desenhados: Vec<String>,
    convertidos: usize,
    avisos_conversao: Vec<String>,
}

/// Rótulo de um corpo para aviso: material e as estacas inicial e final.
fn rotulo_do_corpo(corpo: &CorpoZona, comprimento: f64) -> String {
    format!(
        "{} estacas {}..{}",
        corpo.material,
        estaca_texto(Estaca(corpo.estaca_inicial), comprimento),
        estaca_texto(Estaca(corpo.estaca_final), comprimento)
    )
}

/// Converte uma malha com `CONVTOSOLID`: seleção de um handle, comando, e o erro do comando.
fn converter_malha(host: &mut dyn HostApi, handle: Handle) -> Result<(), String> {
    host.set_selection(&[handle])?;
    let saida = host.run_command(CommandRequest::Run {
        line: "CONVTOSOLID".into(),
    })?;
    match saida.error {
        Some(texto) => Err(texto),
        None => Ok(()),
    }
}

/// O que o desenho precisa além dos corpos: ensecadeira, origem, passo de estaca, se converte e
/// o relógio do orçamento (em segundos desde o início do comando).
struct Contexto<'a> {
    nome: &'a str,
    origem: &'a Origem,
    comprimento: f64,
    converter: bool,
    tempo: &'a dyn Fn() -> f64,
}

/// Desenha os corpos (limpeza, malhas em lotes e, se `converter`, a conversão com orçamento).
/// Roda dentro do grupo de desfazer de [`executar_com_relogio`].
fn desenhar_corpos(
    host: &mut dyn HostApi,
    ctx: &Contexto,
    corpos: &[CorpoZona],
    mudou: &mut bool,
) -> Result<Resumo, String> {
    let nome = ctx.nome;
    let origem = ctx.origem;
    let comprimento = ctx.comprimento;
    let converter = ctx.converter;
    let tempo = ctx.tempo;
    apagar_corpos_anteriores(host, nome, mudou)?;

    let mut camadas: Vec<String> = Vec::new();
    for corpo in corpos {
        let camada = camada_do_material(&corpo.material);
        if !camadas.contains(&camada) {
            let config = LayerConfig {
                name: camada.clone(),
                off: Some(false),
                ..Default::default()
            };
            let _ = host.add_layer(config);
            camadas.push(camada);
        }
    }

    let mut resumo = Resumo::default();
    let mut montadas: Vec<Montada> = Vec::new();
    for corpo in corpos {
        let rotulo = rotulo_do_corpo(corpo, comprimento);
        match malha_do_corpo(corpo, origem, nome) {
            Ok(pf) => montadas.push(Montada {
                rotulo,
                material: corpo.material.clone(),
                volume: volume_malha(&corpo.malha),
                pf,
            }),
            Err(motivo) => resumo
                .nao_desenhados
                .push(format!("{rotulo}: corpo não desenhado ({motivo})")),
        }
    }

    while !montadas.is_empty() {
        let n = montadas.len().min(LOTE);
        let lote: Vec<Montada> = montadas.drain(..n).collect();
        let (entidades, metas): (Vec<EntityType>, Vec<(String, String, f64)>) = lote
            .into_iter()
            .map(|m| {
                (
                    EntityType::PolyfaceMesh(m.pf),
                    (m.rotulo, m.material, m.volume),
                )
            })
            .unzip();
        let handles = host.add_entities(entidades);
        for (i, (rotulo, material, volume)) in metas.into_iter().enumerate() {
            let handle = handles.get(i).copied().unwrap_or(Handle::NULL);
            if handle.is_null() {
                resumo.nao_desenhados.push(format!(
                    "{rotulo}: corpo não desenhado (a base recusou a malha)"
                ));
            } else {
                *mudou = true;
                resumo.desenhados.push(Desenhado {
                    handle,
                    rotulo,
                    material,
                    volume,
                });
            }
        }
    }

    if converter {
        let alvos: Vec<(Handle, String)> = resumo
            .desenhados
            .iter()
            .map(|d| (d.handle, d.rotulo.clone()))
            .collect();
        let mut parou_em: Option<usize> = None;
        for (i, (handle, rotulo)) in alvos.iter().enumerate() {
            // O relógio já começa no início de `executar_com` (cálculo incluído): o orçamento é
            // medido a partir de zero, não do início da conversão.
            if orcamento_estourado(tempo(), 0.0) {
                parou_em = Some(i);
                break;
            }
            match converter_malha(host, *handle) {
                Ok(()) => {
                    resumo.convertidos += 1;
                    *mudou = true;
                }
                Err(erro) => resumo.avisos_conversao.push(format!(
                    "{rotulo}: conversão não feita ({erro}); a malha ficou"
                )),
            }
        }
        if let Some(i) = parou_em {
            let restantes = alvos.len() - i;
            resumo.avisos_conversao.push(format!(
                "orçamento de {} s do comando esgotado: {restantes} corpos ficaram em malha",
                fixo(ORCAMENTO_CONVERSAO_S, 0)
            ));
        }
        let _ = host.set_selection(&[]);
    }
    Ok(resumo)
}

/// Avisos de curva fechada, um por material: estacas, menor raio e maior meia largura.
pub(crate) fn avisos_de_curvas(curvas: &[CurvaFechada], comprimento: f64) -> Vec<String> {
    let mut materiais: Vec<String> = Vec::new();
    for c in curvas {
        if !materiais.contains(&c.material) {
            materiais.push(c.material.clone());
        }
    }
    let mut saida = Vec::new();
    for material in &materiais {
        let itens: Vec<&CurvaFechada> = curvas.iter().filter(|c| c.material == *material).collect();
        let ini = itens
            .iter()
            .map(|c| c.estaca_inicial)
            .fold(f64::INFINITY, f64::min);
        let fim = itens
            .iter()
            .map(|c| c.estaca_final)
            .fold(f64::NEG_INFINITY, f64::max);
        let raio = itens.iter().map(|c| c.raio).fold(f64::INFINITY, f64::min);
        let meia = itens
            .iter()
            .map(|c| c.meia_largura)
            .fold(f64::NEG_INFINITY, f64::max);
        saida.push(format!(
            "{material}: curva fechada entre as estacas {} e {} (raio {} m ≤ meia largura {} m); \
             o corpo pode se atravessar, confira o 3D",
            estaca_texto(Estaca(ini), comprimento),
            estaca_texto(Estaca(fim), comprimento),
            fixo(raio, 1),
            fixo(meia, 1)
        ));
    }
    saida
}

/// Nº de corpos e soma de volumes por material, na ordem em que os materiais aparecem.
fn resumo_por_material(desenhados: &[Desenhado]) -> Vec<(String, usize, f64)> {
    let mut linhas: Vec<(String, usize, f64)> = Vec::new();
    for d in desenhados {
        if let Some(linha) = linhas.iter_mut().find(|l| l.0 == d.material) {
            linha.1 += 1;
            linha.2 += d.volume;
        } else {
            linhas.push((d.material.clone(), 1, d.volume));
        }
    }
    linhas
}

/// Corpo do comando com o relógio injetado (`tempo`, em segundos; só o orçamento o usa).
pub(crate) fn executar_com_relogio(
    host: &mut dyn HostApi,
    nome: &str,
    converter: bool,
    tempo: &dyn Fn() -> f64,
) {
    let preparada = match preparar_ensecadeira(host, None, Some(nome)) {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let avisos_do_projeto = preparada.avisos;
    let para_o_fio = preparada.projeto;
    let fonte = preparada.fonte;
    let nome_eixo = preparada.nome_eixo;
    let nome_perfil = preparada.nome_perfil;
    let alvo = nome.to_owned();
    let comprimento = para_o_fio.comprimento_estaca;
    let limite = limite_para(converter);
    let calculado = com_pulso(host, "calculando corpos 3D da ensecadeira", move || {
        let entrada = entrada_obra_da_ensecadeira(
            &para_o_fio,
            &alvo,
            &fonte,
            nome_eixo.as_deref(),
            nome_perfil.as_deref(),
        )?;
        let corredor = corredor_ensecadeira_do_projeto_com(&para_o_fio, Some(&alvo), &entrada)?;
        let corpos = corpos_por_zona_limitado(&corredor.corredor, limite);
        let curvas = curvas_fechadas(&corredor.corredor);
        Ok::<_, ErroCli>((corredor, corpos, curvas))
    });

    let (corredor, corpos, curvas) = match calculado {
        None => {
            avisos(host, &avisos_do_projeto);
            host.push_error(&format!("{COMANDO}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Err(erro)) => {
            avisos(host, &avisos_do_projeto);
            avisos(host, &erro.avisos);
            host.push_error(&format!("{COMANDO}: {}", erro.mensagem));
            return;
        }
        Some(Ok(calculo)) => calculo,
    };

    let mut mudou = false;
    let ctx = Contexto {
        nome: &corredor.nome,
        origem: &corredor.origem,
        comprimento,
        converter,
        tempo,
    };
    host.begin_undo_group(ROTULO_DESFAZER);
    let resultado = desenhar_corpos(host, &ctx, &corpos.corpos, &mut mudou);
    host.end_undo_group();
    if mudou {
        host.set_dirty();
    }

    let mut motor: Vec<String> = corpos.avisos.clone();
    motor.extend(avisos_do_projeto.iter().cloned());
    motor.extend(corredor.avisos.iter().cloned());
    let resumo = match resultado {
        Ok(r) => r,
        Err(motivo) => {
            avisos(host, &motor);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };

    let total = resumo.desenhados.len();
    let sois = resumo.convertidos;
    let malhas = total - sois;
    host.push_info(&format!(
        "TRSul: ensecadeira 3D «{}»: {total} corpos ({sois} sólidos, {malhas} malhas)",
        corredor.nome
    ));
    for (material, n, volume) in resumo_por_material(&resumo.desenhados) {
        host.push_info(&format!(
            "  {material}: {n} corpos, {} m³ (malha)",
            fixo(volume, 3)
        ));
    }

    let mut todos: Vec<String> = Vec::new();
    todos.extend(corpos.avisos.iter().cloned());
    todos.extend(resumo.nao_desenhados.iter().cloned());
    todos.extend(avisos_do_projeto.iter().cloned());
    todos.extend(corredor.avisos.iter().cloned());
    todos.extend(avisos_de_curvas(&curvas, comprimento));
    todos.extend(resumo.avisos_conversao.iter().cloned());
    avisos(host, &todos);
    host.push_info("Volume oficial: TRS_ENSECADEIRAVOLUMES.");
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use std::cell::Cell;
    use std::collections::HashMap;

    use super::*;
    use crate::desenho_ensecadeira::{CLASSE_CRISTA, CLASSE_SECAO_CONTORNO};
    use crate::teste_host::{FakeHost, host_com_projeto, host_com_texto};
    use civil_base::{Ponto2, Ponto3};
    use civil_secao::MalhaFechada;
    use ocs_plugin_api::host::CommandOutcome;
    use ocs_plugin_api::host::document::entities::Line;
    use ocs_plugin_api::host::document::types::Vector3;

    /// Bloco da ensecadeira «Montante» com duas zonas (núcleo e transição) e casca de enrocamento.
    fn montante_duas_zonas() -> String {
        "\n\
         ensecadeira.montante.nome = Montante\n\
         ensecadeira.montante.cota_crista = 15\n\
         ensecadeira.montante.largura_crista = 6\n\
         ensecadeira.montante.talude_montante = 2\n\
         ensecadeira.montante.talude_jusante = 1,5\n\
         ensecadeira.montante.material_casca = enrocamento\n\
         ensecadeira.montante.zona.1 = nome=nucleo; material=nucleo; afastamento=0; largura_topo=3; rebaixo_topo=0; talude_montante=0,5; talude_jusante=0,5\n\
         ensecadeira.montante.zona.2 = nome=transicao; material=transicao; afastamento=0; largura_topo=5; rebaixo_topo=0; talude_montante=0,7; talude_jusante=0,7\n"
            .to_owned()
    }

    /// Bloco de uma ensecadeira «Jusante» só com casca (sem zonas).
    fn jusante_sem_zonas() -> String {
        "\n\
         ensecadeira.jusante.nome = Jusante\n\
         ensecadeira.jusante.cota_crista = 14\n\
         ensecadeira.jusante.largura_crista = 6\n\
         ensecadeira.jusante.talude_montante = 2\n\
         ensecadeira.jusante.talude_jusante = 1,5\n\
         ensecadeira.jusante.material_casca = enrocamento\n"
            .to_owned()
    }

    /// Host com o projeto de duas zonas no intervalo dado (passo de estaca).
    fn host_duas_zonas(intervalo: &str) -> FakeHost {
        host_com_projeto(intervalo, &montante_duas_zonas())
    }

    /// Entidade com carimbo `TRSUL_CIVIL` de `classe` e ensecadeira `nome`, como o comando deixaria.
    fn marcar(host: &mut FakeHost, classe: &str, nome: &str) -> Handle {
        let mut linha = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
        linha
            .common
            .extended_data
            .add_record(carimbo_ensecadeira(classe, nome, None));
        host.add_entities(vec![EntityType::Line(linha)])[0]
    }

    /// Malha de teste: um tetraedro fechado, com os vértices dados em coordenadas locais.
    fn tetraedro(vertices: Vec<Ponto3>) -> CorpoZona {
        CorpoZona {
            material: "nucleo".to_owned(),
            tipo: TipoCorpo::Ligado,
            estaca_inicial: 0.0,
            estaca_final: 1.0,
            malha: MalhaFechada {
                vertices,
                triangulos: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
            },
        }
    }

    fn quatro_vertices() -> Vec<Ponto3> {
        vec![
            Ponto3::novo(0.0, 0.0, 0.0),
            Ponto3::novo(1.0, 0.0, 0.0),
            Ponto3::novo(0.0, 1.0, 0.0),
            Ponto3::novo(0.0, 0.0, 1.0),
        ]
    }

    /// Todas as `PolyfaceMesh` do desenho, na ordem em que estão.
    fn malhas(host: &FakeHost) -> Vec<PolyfaceMesh> {
        host.doc
            .entities()
            .filter_map(|e| match e {
                EntityType::PolyfaceMesh(p) => Some(p.clone()),
                _ => None,
            })
            .collect()
    }

    fn existe(host: &FakeHost, handle: Handle) -> bool {
        host.doc.entities().any(|e| e.common().handle == handle)
    }

    fn tem_info(host: &FakeHost, texto: &str) -> bool {
        host.infos.iter().any(|i| i == texto)
    }

    /// Corpos que o comando calcula para `nome` (mesma cadeia de `executar_com_relogio`, com o
    /// limite de malha) e a origem do corredor. Só serve para conferir o que foi desenhado.
    fn corpos_do_comando(host: &mut FakeHost, nome: &str) -> (Origem, Vec<CorpoZona>) {
        let preparada = preparar_ensecadeira(host, None, Some(nome)).unwrap();
        let entrada = entrada_obra_da_ensecadeira(
            &preparada.projeto,
            nome,
            &preparada.fonte,
            preparada.nome_eixo.as_deref(),
            preparada.nome_perfil.as_deref(),
        )
        .unwrap();
        let corredor =
            corredor_ensecadeira_do_projeto_com(&preparada.projeto, Some(nome), &entrada).unwrap();
        let corpos = corpos_por_zona_limitado(&corredor.corredor, LIMITE_MALHA).corpos;
        (corredor.origem, corpos)
    }

    /// Posições, em `seq`, das chamadas que casam com `que`.
    fn posicoes(seq: &[String], que: impl Fn(&str) -> bool) -> Vec<usize> {
        seq.iter()
            .enumerate()
            .filter(|(_, e)| que(e))
            .map(|(i, _)| i)
            .collect()
    }

    /// Confere a ordem do grupo de desfazer em `sequencia`: um grupo só, que começa antes da
    /// primeira adição ou remoção e termina depois da última. Com `converter`, o `set_selection:0`
    /// e os `run_command` (se houver) ficam depois da última adição, e o zero é o último antes do fim.
    fn confere_grupo(host: &FakeHost, converter: bool) {
        let seq = &host.sequencia;
        let inicios = posicoes(seq, |e| e.starts_with("begin:"));
        let fins = posicoes(seq, |e| e == "end");
        assert_eq!(inicios.len(), 1, "{seq:?}");
        assert_eq!(fins.len(), 1, "{seq:?}");
        let (ini, fim) = (inicios[0], fins[0]);
        let mudam = posicoes(seq, |e| e == "add" || e == "remove");
        assert!(!mudam.is_empty(), "{seq:?}");
        assert!(
            mudam.iter().all(|&i| i > ini && i < fim),
            "desenho fora do grupo: {seq:?}"
        );
        let ultima_mudanca = mudam.iter().copied().max().unwrap_or(0);
        if converter {
            let comandos = posicoes(seq, |e| e == "run_command");
            assert!(
                comandos.iter().all(|&i| i > ultima_mudanca && i < fim),
                "conversão fora do grupo ou antes do desenho: {seq:?}"
            );
            let zeros = posicoes(seq, |e| e == "set_selection:0");
            assert_eq!(zeros.len(), 1, "{seq:?}");
            let zero = zeros[0];
            assert!(zero < fim, "{seq:?}");
            assert!(
                comandos.iter().all(|&i| i < zero),
                "seleção zerada antes de uma conversão: {seq:?}"
            );
        } else {
            assert!(!seq.iter().any(|e| e == "run_command"), "{seq:?}");
        }
    }

    /// Malha desenhada com o `handle` dado (clone).
    fn polyface(host: &FakeHost, handle: Handle) -> PolyfaceMesh {
        host.doc
            .entities()
            .find_map(|e| match e {
                EntityType::PolyfaceMesh(p) if e.common().handle == handle => Some(p.clone()),
                _ => None,
            })
            .expect("malha desenhada com esse handle")
    }

    /// Nº de corpos e soma de volume (malha) por material, na ordem em que aparecem.
    fn por_material(corpos: &[CorpoZona]) -> Vec<(String, usize, f64)> {
        let mut linhas: Vec<(String, usize, f64)> = Vec::new();
        for c in corpos {
            let v = volume_malha(&c.malha);
            if let Some(l) = linhas.iter_mut().find(|l| l.0 == c.material) {
                l.1 += 1;
                l.2 += v;
            } else {
                linhas.push((c.material.clone(), 1, v));
            }
        }
        linhas
    }

    /// `LIGADO` ou `BLOCO`, escrito à mão para o teste (o texto do carimbo).
    fn texto_tipo(tipo: TipoCorpo) -> &'static str {
        match tipo {
            TipoCorpo::Ligado => "LIGADO",
            TipoCorpo::Bloco => "BLOCO",
        }
    }

    #[test]
    fn t1_janela_abre_e_resposta_aninhada_com_caixa_despacha_e_cancelar_nao_desenha() {
        let mut h = host_duas_zonas("50");
        despachar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.janelas, 1, "a janela sempre abre");

        let mut cmd = JanelaEnsecadeira3d {
            nomes: vec!["Montante".to_owned()],
        };
        let dialogo = cmd.modal_dialog().expect("diálogo");
        assert_eq!(dialogo.title, TITULO_JANELA);

        // Resposta como a base manda: os controles dentro do grupo (`Fields`).
        let mut interno = HashMap::new();
        interno.insert(
            ID_ESCOLHA.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "Montante".to_owned(),
            },
        );
        interno.insert(ID_CONVERTER.to_owned(), DialogValue::Bool(true));
        let mut mapa = HashMap::new();
        mapa.insert(ID_GRUPO.to_owned(), DialogValue::Fields(interno));
        let passo = cmd.on_dialog_response(DialogResponse::Submitted(mapa));
        assert!(
            matches!(passo, CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR),
            "{passo:?}"
        );

        // O pedido guardado (com a caixa marcada) é o que o EXECUTAR consome: converte.
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(!h.comandos.is_empty(), "caixa marcada deve converter");

        // Cancelar não guarda pedido: sem pedido na mão, o EXECUTAR seguinte dá «nenhum pedido
        // ativo» e não desenha nada. (Se o cancelamento gravasse, este teste acharia o pedido.)
        let cancelado = cmd.on_dialog_response(DialogResponse::Cancelled);
        assert!(matches!(cancelado, CommandStep::Cancel));
        let mut sem_pedido = host_duas_zonas("50");
        executar(&mut sem_pedido);
        assert!(
            sem_pedido
                .erros
                .iter()
                .any(|e| e.contains("nenhum pedido ativo")),
            "{:?}",
            sem_pedido.erros
        );
        assert_eq!(sem_pedido.doc.entities().count(), 0);

        // Sem a caixa marcada, o mesmo caminho não converte. (Na mesma função: o pedido é um
        // slot global, e testes em paralelo o disputariam.)
        let mut interno_sem = HashMap::new();
        interno_sem.insert(
            ID_ESCOLHA.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "Montante".to_owned(),
            },
        );
        interno_sem.insert(ID_CONVERTER.to_owned(), DialogValue::Bool(false));
        let mut mapa_sem = HashMap::new();
        mapa_sem.insert(ID_GRUPO.to_owned(), DialogValue::Fields(interno_sem));
        cmd.on_dialog_response(DialogResponse::Submitted(mapa_sem));
        let mut h2 = host_duas_zonas("50");
        executar(&mut h2);
        assert!(h2.erros.is_empty(), "{:?}", h2.erros);
        assert!(h2.comandos.is_empty(), "sem caixa, nada de CONVTOSOLID");
        assert!(!malhas(&h2).is_empty());
    }

    #[test]
    fn t2_malha_sem_converter_uma_polyface_por_corpo_com_carimbo_de_8_valores() {
        let mut h = host_duas_zonas("50");
        executar_com(&mut h, "Montante", false);
        assert!(h.erros.is_empty(), "{:?}", h.erros);

        let todas = malhas(&h);
        let n = todas.len();
        assert!(n >= 2, "duas zonas e casca geram corpos: {n}");
        assert!(
            !h.doc
                .entities()
                .any(|e| matches!(e, EntityType::Solid3D(_)))
        );
        assert!(h.comandos.is_empty(), "sem converter, nenhum run_command");
        assert_eq!(
            h.eventos.iter().filter(|e| e.starts_with("begin:")).count(),
            1
        );
        assert_eq!(h.eventos.iter().filter(|e| *e == "end").count(), 1);
        confere_grupo(&h, false);

        for e in h.doc.entities() {
            if let EntityType::PolyfaceMesh(p) = e {
                let reg = h
                    .read_record(e.common().handle, APP_XDATA)
                    .expect("carimbo");
                assert_eq!(reg.values.len(), 8, "carimbo de 8 valores");
                assert_eq!(reg.values[0], XDataValue::String(CLASSE_CORPO3D.to_owned()));
                assert_eq!(reg.values[1], XDataValue::Integer16(1));
                assert_eq!(reg.values[2], XDataValue::String("Montante".to_owned()));
                assert!(
                    p.common.layer.starts_with(PREFIXO_CAMADA),
                    "{}",
                    p.common.layer
                );
            }
        }
        let camadas: Vec<String> = h.doc.entities().map(|e| e.common().layer.clone()).collect();
        assert!(
            camadas.contains(&"TRS-ENSECADEIRA-3D-NUCLEO".to_owned()),
            "{camadas:?}"
        );
        assert!(
            camadas.contains(&"TRS-ENSECADEIRA-3D-TRANSICAO".to_owned()),
            "{camadas:?}"
        );
        assert!(
            camadas.contains(&"TRS-ENSECADEIRA-3D-ENROCAMENTO".to_owned()),
            "{camadas:?}"
        );

        assert!(
            tem_info(
                &h,
                &format!("TRSul: ensecadeira 3D «Montante»: {n} corpos (0 sólidos, {n} malhas)")
            ),
            "{:?}",
            h.infos
        );
        // Os 8 valores de cada corpo desenhado, um a um, contra o motor (mesma ordem em `desenhadas`).
        let (_, corpos) = corpos_do_comando(&mut h, "Montante");
        assert_eq!(corpos.len(), h.desenhadas.len());
        for (corpo, handle) in corpos.iter().zip(&h.desenhadas) {
            let reg = h.read_record(*handle, APP_XDATA).expect("carimbo");
            let esperado = vec![
                XDataValue::String(CLASSE_CORPO3D.to_owned()),
                XDataValue::Integer16(1),
                XDataValue::String("Montante".to_owned()),
                XDataValue::String(fixo(corpo.estaca_inicial, 3)),
                XDataValue::String(corpo.material.clone()),
                XDataValue::String(texto_tipo(corpo.tipo).to_owned()),
                XDataValue::String(fixo(corpo.estaca_final, 3)),
                XDataValue::String(fixo(volume_malha(&corpo.malha), 3)),
            ];
            assert_eq!(reg.values, esperado, "{}", corpo.material);
        }

        // Uma linha por material, com a contagem e o volume (3 casas) da soma dos corpos.
        for (material, n, soma) in por_material(&corpos) {
            let linha = format!("  {material}: {n} corpos, {} m³ (malha)", fixo(soma, 3));
            assert!(tem_info(&h, &linha), "falta «{linha}»: {:?}", h.infos);
        }
        assert!(tem_info(&h, "Volume oficial: TRS_ENSECADEIRAVOLUMES."));
    }

    #[test]
    fn t2b_carimbo_de_8_valores_um_a_um_com_corpo_ligado_e_bloco() {
        // Corpo conhecido: tetraedro de volume 2·3·4/6 = 4 m³. Ligado: material ≠ tipo, estaca
        // inicial ≠ final. Bloco: outro material e outras estacas.
        let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
        let base = vec![
            Ponto3::novo(0.0, 0.0, 0.0),
            Ponto3::novo(2.0, 0.0, 0.0),
            Ponto3::novo(0.0, 3.0, 0.0),
            Ponto3::novo(0.0, 0.0, 4.0),
        ];
        let ligado = CorpoZona {
            material: "Argila".to_owned(),
            tipo: TipoCorpo::Ligado,
            estaca_inicial: 0.0,
            estaca_final: 120.0,
            ..tetraedro(base.clone())
        };
        let bloco = CorpoZona {
            material: "Enrocamento".to_owned(),
            tipo: TipoCorpo::Bloco,
            estaca_inicial: 120.0,
            estaca_final: 130.0,
            ..tetraedro(base)
        };

        let pf_ligado = malha_do_corpo(&ligado, &origem, "Montante").unwrap();
        let pf_bloco = malha_do_corpo(&bloco, &origem, "Montante").unwrap();
        assert_eq!(pf_ligado.common.layer, "TRS-ENSECADEIRA-3D-ARGILA");
        assert_eq!(pf_bloco.common.layer, "TRS-ENSECADEIRA-3D-ENROCAMENTO");

        let registro = |pf: &PolyfaceMesh| -> Vec<XDataValue> {
            pf.common
                .extended_data
                .records()
                .iter()
                .find(|r| r.application_name == APP_XDATA)
                .expect("carimbo TRSUL_CIVIL")
                .values
                .clone()
        };
        let texto = |s: &str| XDataValue::String(s.to_owned());
        assert_eq!(
            registro(&pf_ligado),
            vec![
                texto("ENSECADEIRA_CORPO3D"),
                XDataValue::Integer16(1),
                texto("Montante"),
                texto("0,000"),
                texto("Argila"),
                texto("LIGADO"),
                texto("120,000"),
                texto("4,000"),
            ]
        );
        assert_eq!(
            registro(&pf_bloco),
            vec![
                texto("ENSECADEIRA_CORPO3D"),
                XDataValue::Integer16(1),
                texto("Montante"),
                texto("120,000"),
                texto("Enrocamento"),
                texto("BLOCO"),
                texto("130,000"),
                texto("4,000"),
            ]
        );
    }

    #[test]
    fn t3c_comando_desenha_com_a_origem_do_corredor() {
        // Projeto com origem não nula: os vértices desenhados são `para_global` dos locais do motor.
        let mut h = host_duas_zonas("50");
        let (origem, corpos) = corpos_do_comando(&mut h, "Montante");
        let o = origem.ponto();
        assert!(
            o.x.abs() > 1.0 || o.y.abs() > 1.0,
            "origem nula: {} {}",
            o.x,
            o.y
        );
        executar_com(&mut h, "Montante", false);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.desenhadas.len(), corpos.len());
        for (corpo, handle) in corpos.iter().zip(&h.desenhadas) {
            let pf = polyface(&h, *handle);
            assert_eq!(pf.vertices.len(), corpo.malha.vertices.len());
            for (local, desenhado) in corpo.malha.vertices.iter().zip(&pf.vertices) {
                let g = origem.para_global(*local);
                assert!(
                    (desenhado.location.x - g.x).abs() <= 1e-9,
                    "x de {}",
                    corpo.material
                );
                assert!(
                    (desenhado.location.y - g.y).abs() <= 1e-9,
                    "y de {}",
                    corpo.material
                );
                assert!(
                    (desenhado.location.z - g.z).abs() <= 1e-9,
                    "z de {}",
                    corpo.material
                );
            }
        }
    }

    #[test]
    fn t3_vertices_da_malha_sao_para_global_dos_locais() {
        let origem = Origem::nova(Ponto2::novo(650_000.0, 7_000_000.0)).unwrap();
        let corpo = tetraedro(quatro_vertices());
        let pf = malha_do_corpo(&corpo, &origem, "Montante").unwrap();
        assert_eq!(pf.vertices.len(), 4);
        for (local, desenhado) in corpo.malha.vertices.iter().zip(&pf.vertices) {
            let g = origem.para_global(*local);
            assert_eq!(desenhado.location.x.to_bits(), g.x.to_bits());
            assert_eq!(desenhado.location.y.to_bits(), g.y.to_bits());
            assert_eq!(desenhado.location.z.to_bits(), g.z.to_bits());
        }
        assert!(pf.common.layer == "TRS-ENSECADEIRA-3D-NUCLEO");
    }

    #[test]
    fn t4_redesenho_nao_duplica_e_so_apaga_corpos_da_mesma_ensecadeira() {
        let mut extra = montante_duas_zonas();
        extra.push_str(&jusante_sem_zonas());
        let mut h = host_com_projeto("50", &extra);

        let planta = marcar(&mut h, CLASSE_CRISTA, "Montante");
        let secao_montante = marcar(&mut h, CLASSE_SECAO_CONTORNO, "Montante");
        let corpo_jusante = marcar(&mut h, CLASSE_CORPO3D, "Jusante");
        let sem_carimbo = {
            let linha = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(2.0, 0.0, 0.0));
            h.add_entities(vec![EntityType::Line(linha)])[0]
        };
        let corpo_velho = marcar(&mut h, CLASSE_CORPO3D, "Montante");

        executar_com(&mut h, "Montante", false);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(!existe(&h, corpo_velho), "apaga o corpo anterior da mesma");
        assert!(existe(&h, planta), "não apaga a planta");
        assert!(existe(&h, secao_montante), "não apaga a seção da mesma");
        assert!(
            existe(&h, corpo_jusante),
            "não apaga corpo de outra ensecadeira"
        );
        assert!(existe(&h, sem_carimbo), "não apaga entidade sem carimbo");

        let depois_da_primeira = h.doc.entities().count();
        let n_corpos = malhas(&h).len();
        assert!(n_corpos >= 2, "{n_corpos}");
        h.sequencia.clear();
        executar_com(&mut h, "Montante", false);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.doc.entities().count(), depois_da_primeira, "não duplica");
        assert_eq!(malhas(&h).len(), n_corpos);
        assert!(existe(&h, corpo_jusante));

        // Na 2ª rodada, as remoções (só os corpos anteriores) vêm dentro do grupo e antes das adições.
        confere_grupo(&h, false);
        let tiradas = posicoes(&h.sequencia, |e| e == "remove");
        let postas = posicoes(&h.sequencia, |e| e == "add");
        assert_eq!(tiradas.len(), n_corpos, "{:?}", h.sequencia);
        assert!(
            tiradas.last().copied() < postas.first().copied(),
            "{:?}",
            h.sequencia
        );
    }

    #[test]
    fn t5_converter_chama_convtosolid_por_malha_com_selecao_e_zera_no_fim() {
        let mut h = host_duas_zonas("50");
        executar_com(&mut h, "Montante", true);
        assert!(h.erros.is_empty(), "{:?}", h.erros);

        let n = h.comandos.len();
        assert!(n >= 2, "{n}");
        assert!(
            h.comandos.iter().all(|c| matches!(
                c,
                CommandRequest::Run { line } if line == "CONVTOSOLID"
            )),
            "{:?}",
            h.comandos
        );
        // Ordem: set_selection:1, run_command, ... e no fim set_selection:0.
        let seq: Vec<&str> = h
            .eventos
            .iter()
            .filter(|e| e.starts_with("set_selection") || e.as_str() == "run_command")
            .map(String::as_str)
            .collect();
        let mut esperado: Vec<&str> = Vec::new();
        for _ in 0..n {
            esperado.push("set_selection:1");
            esperado.push("run_command");
        }
        esperado.push("set_selection:0");
        assert_eq!(seq, esperado);
        confere_grupo(&h, true);

        // I4: a i-ésima conversão seleciona o handle da i-ésima malha desenhada, todos diferentes,
        // e a última seleção é a vazia.
        let convertidas: Vec<Vec<Handle>> = h
            .selecoes_pedidas
            .iter()
            .filter(|s| s.len() == 1)
            .cloned()
            .collect();
        assert_eq!(convertidas.len(), h.desenhadas.len());
        for (sel, alvo) in convertidas.iter().zip(&h.desenhadas) {
            assert_eq!(sel, &vec![*alvo]);
        }
        for i in 0..h.desenhadas.len() {
            for j in (i + 1)..h.desenhadas.len() {
                assert!(h.desenhadas[i] != h.desenhadas[j], "handles repetidos");
            }
        }
        assert_eq!(h.selecoes_pedidas.last().map(Vec::is_empty), Some(true));
        assert!(tem_info(
            &h,
            &format!("TRSul: ensecadeira 3D «Montante»: {n} corpos ({n} sólidos, 0 malhas)")
        ));
        assert_eq!(limite_para(true), LIMITE_SOLIDO);
        assert_eq!(limite_para(false), LIMITE_MALHA);
    }

    #[test]
    fn t5b_limite_do_solido_parte_em_mais_corpos_que_o_de_malha() {
        // 0,05 m de passo: ~2 mil estações; com 4 vértices por anel, passa de 4 mil vértices.
        let mut h_malha = host_duas_zonas("0.05");
        executar_com(&mut h_malha, "Montante", false);
        let mut h_solido = host_duas_zonas("0.05");
        executar_com(&mut h_solido, "Montante", true);
        assert!(h_malha.erros.is_empty() && h_solido.erros.is_empty());
        assert!(
            malhas(&h_solido).len() > malhas(&h_malha).len(),
            "sólido: {}, malha: {}",
            malhas(&h_solido).len(),
            malhas(&h_malha).len()
        );
    }

    #[test]
    fn t6_falha_de_conversao_vira_aviso_e_as_outras_convertem() {
        let mut h = host_duas_zonas("50");
        h.fila_comando.push_back(Ok(CommandOutcome {
            error: Some("CONVTOSOLID: The mesh is not closed".to_owned()),
            ..Default::default()
        }));
        h.fila_comando
            .push_back(Err("falha simulada do host".to_owned()));
        executar_com(&mut h, "Montante", true);
        assert!(h.erros.is_empty(), "o comando termina: {:?}", h.erros);
        confere_grupo(&h, true);

        let n = h.comandos.len();
        assert!(n >= 3, "{n}");
        let avisos_conv: Vec<&String> = h
            .infos
            .iter()
            .filter(|i| i.contains("conversão não feita"))
            .collect();
        assert_eq!(avisos_conv.len(), 2, "{:?}", h.infos);
        assert!(
            avisos_conv
                .iter()
                .any(|a| a.contains("The mesh is not closed"))
        );
        assert!(
            avisos_conv
                .iter()
                .any(|a| a.contains("falha simulada do host"))
        );
        assert!(avisos_conv.iter().all(|a| a.contains("estacas")));
        assert!(tem_info(
            &h,
            &format!(
                "TRSul: ensecadeira 3D «Montante»: {n} corpos ({} sólidos, 2 malhas)",
                n - 2
            )
        ));
    }

    #[test]
    fn t7_orcamento_conta_do_inicio_do_comando_e_o_resto_fica_em_malha() {
        // Relógio: 0 na 1ª verificação (converte a 1ª malha); 201 s depois. Só 1 conversão.
        let chamadas = Cell::new(0usize);
        let relogio = || {
            let n = chamadas.get();
            chamadas.set(n + 1);
            if n == 0 { 0.0 } else { 201.0 }
        };
        let mut h = host_duas_zonas("50");
        executar_com_relogio(&mut h, "Montante", true, &relogio);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.comandos.len(), 1, "só a 1ª converte");
        confere_grupo(&h, true);
        let total = h.desenhadas.len();
        let avisos_orc: Vec<&String> = h
            .infos
            .iter()
            .filter(|i| i.contains("orçamento de 200 s"))
            .collect();
        assert_eq!(avisos_orc.len(), 1, "{:?}", h.infos);
        assert!(
            avisos_orc[0].contains(&format!("{} corpos ficaram em malha", total - 1)),
            "{}",
            avisos_orc[0]
        );
    }

    #[test]
    fn t7c_relogio_ja_passou_de_200_antes_da_1a_conversao_nada_converte() {
        // O relógio começa no início do comando: se o cálculo já levou mais de 200 s, nenhuma
        // malha vai ao CONVTOSOLID, e um só aviso diz quantas ficaram.
        let relogio = || 250.0;
        let mut h = host_duas_zonas("50");
        executar_com_relogio(&mut h, "Montante", true, &relogio);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(h.comandos.is_empty(), "{:?}", h.comandos);
        let total = h.desenhadas.len();
        assert!(total >= 2, "{total}");
        assert!(tem_info(
            &h,
            &format!(
                "TRSul: ensecadeira 3D «Montante»: {total} corpos (0 sólidos, {total} malhas)"
            )
        ));
        let avisos_orc: Vec<&String> = h
            .infos
            .iter()
            .filter(|i| i.contains("orçamento de 200 s"))
            .collect();
        assert_eq!(avisos_orc.len(), 1, "{:?}", h.infos);
        assert!(
            avisos_orc[0].contains(&format!("{total} corpos ficaram em malha")),
            "{}",
            avisos_orc[0]
        );
        confere_grupo(&h, true);
    }

    #[test]
    fn t7b_orcamento_so_passa_quando_estoura() {
        assert!(!orcamento_estourado(200.0, 0.0));
        assert!(orcamento_estourado(200.5, 0.0));
        assert!(!orcamento_estourado(10.0, 5.0));
    }

    #[test]
    fn t8_corpo_grande_demais_ou_com_indice_ruim_nao_e_desenhado() {
        let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
        let grande = CorpoZona {
            material: "nucleo".to_owned(),
            tipo: TipoCorpo::Ligado,
            estaca_inicial: 0.0,
            estaca_final: 100.0,
            malha: MalhaFechada {
                vertices: vec![Ponto3::novo(0.0, 0.0, 0.0); MAX_POLYFACE + 1],
                triangulos: vec![[0, 1, 2]],
            },
        };
        let motivo = malha_do_corpo(&grande, &origem, "Montante").unwrap_err();
        assert!(motivo.contains("32764"), "{motivo}");

        // Índice fora dos vértices: não desenha (antes, a malha viria corrompida em silêncio).
        let mut ruim = tetraedro(quatro_vertices());
        ruim.malha.triangulos.push([0, 1, 9]);
        assert!(malha_do_corpo(&ruim, &origem, "Montante").is_err());

        // Malha fechada que cita o índice 4 num de 4 vértices (o 3 trocado por 4 em todas as faces,
        // então continua fechada): o índice fora da faixa tem de barrar sozinho.
        let mut no_fim = tetraedro(quatro_vertices());
        for t in no_fim.malha.triangulos.iter_mut() {
            for i in t.iter_mut() {
                if *i == 3 {
                    *i = 4;
                }
            }
        }
        assert!(
            malha_fechada(&no_fim.malha),
            "a troca mantém a malha fechada"
        );
        let motivo_fim = malha_do_corpo(&no_fim, &origem, "Montante").unwrap_err();
        assert!(motivo_fim.contains("índice"), "{motivo_fim}");

        // Malha aberta: não desenha.
        let mut aberta = tetraedro(quatro_vertices());
        aberta.malha.triangulos.pop();
        assert!(malha_do_corpo(&aberta, &origem, "Montante").is_err());

        // O limite é exato: MAX_POLYFACE vértices ainda entram (com malha fechada).
        let mut no_limite = tetraedro(quatro_vertices());
        no_limite
            .malha
            .vertices
            .resize(MAX_POLYFACE, Ponto3::novo(9.0, 9.0, 9.0));
        assert!(malha_do_corpo(&no_limite, &origem, "Montante").is_ok());
    }

    #[test]
    fn i5_faces_sao_1_based_positivas_na_ordem_do_triangulo_e_o_volume_sai_das_faces() {
        // Tetraedro unitário com 4 triângulos para fora: volume 1/6.
        let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
        let corpo = tetraedro(quatro_vertices());
        let pf = malha_do_corpo(&corpo, &origem, "Montante").unwrap();
        assert_eq!(pf.faces.len(), corpo.malha.triangulos.len());
        for (t, f) in corpo.malha.triangulos.iter().zip(&pf.faces) {
            let esperado: (i16, i16, i16, i16) =
                (t[0] as i16 + 1, t[1] as i16 + 1, t[2] as i16 + 1, 0);
            assert_eq!(
                (f.index1, f.index2, f.index3, f.index4),
                esperado,
                "triângulo {t:?}"
            );
            assert!(f.index1 > 0 && f.index2 > 0 && f.index3 > 0);
        }
        // Volume a partir das faces da entidade (índice 1-based), com sinal.
        let ponto = |i: i16| {
            let v = pf.vertices[(i - 1) as usize].location;
            [v.x, v.y, v.z]
        };
        let mut soma = 0.0_f64;
        for f in &pf.faces {
            let (a, b, c) = (ponto(f.index1), ponto(f.index2), ponto(f.index3));
            let det = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]);
            soma += det / 6.0;
        }
        assert!(soma > 0.0, "volume com sinal negativo: {soma}");
        assert!((soma - 1.0 / 6.0).abs() <= 1e-9, "volume {soma}");
    }

    /// Host com o eixo curvo de `plano_curvo.xml` (meia volta de raio 10 m) e as chaves `extra`.
    fn host_curvo(intervalo: &str, extra: &str) -> FakeHost {
        let caminho = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dados/plano_curvo.xml");
        let texto = format!(
            "landxml = {caminho}\nsuperficie.terreno = TERRENO\neixo = Eixo\nperfil = Perfil\n\
             estacas.intervalo = {intervalo}\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
             secao.talude_aterro = 2\nsecao.talude_rocha = 0,25\n{extra}"
        );
        host_com_texto(&texto)
    }

    #[test]
    fn m4_saida_do_comando_com_curva_fechada_e_corpo_nao_desenhado() {
        let mut h = host_curvo("2", &montante_duas_zonas());
        let (_, corpos) = corpos_do_comando(&mut h, "Montante");
        assert!(corpos.len() >= 2, "{}", corpos.len());
        h.recusa_a_partir_de = Some(corpos.len());
        executar_com(&mut h, "Montante", false);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        // Texto exato da saída: total, aviso de corpo não desenhado, aviso de curva (raio 10,0 m é
        // R = 10 m pela corda de 2 m: 2·10·sen(0,1)/0,2 = 9,983, arredondado) e o volume oficial.
        let total = "TRSul: ensecadeira 3D «Montante»: 4 corpos (0 sólidos, 4 malhas)";
        let nao_desenhado = "aviso: enrocamento estacas E 0+0,000..E 1+11,416: corpo não desenhado \
                             (a base recusou a malha)";
        let curva = "aviso: enrocamento: curva fechada entre as estacas E 0+0,000 e E 1+11,416 \
                     (raio 10,0 m ≤ meia largura 13,0 m); o corpo pode se atravessar, confira o 3D";
        let pos = |texto: &str| h.infos.iter().position(|i| i == texto);
        let (p_total, p_nao, p_curva) = (pos(total), pos(nao_desenhado), pos(curva));
        assert!(
            p_total.is_some() && p_nao.is_some() && p_curva.is_some(),
            "{:?}",
            h.infos
        );
        assert!(p_total < p_nao && p_nao < p_curva, "{:?}", h.infos);
        assert_eq!(
            h.infos.last().map(String::as_str),
            Some("Volume oficial: TRS_ENSECADEIRAVOLUMES.")
        );
    }

    #[test]
    fn m4_corpo_nao_desenhado_aparece_na_saida_do_comando() {
        // A base recusa só o último corpo: a mensagem conta um a menos e o aviso aparece.
        let mut h = host_duas_zonas("50");
        let (_, corpos) = corpos_do_comando(&mut h, "Montante");
        let n = corpos.len();
        assert!(n >= 2, "{n}");
        h.recusa_a_partir_de = Some(n);
        executar_com(&mut h, "Montante", false);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let desenhados = n - 1;
        assert!(tem_info(
            &h,
            &format!(
                "TRSul: ensecadeira 3D «Montante»: {desenhados} corpos (0 sólidos, {desenhados} malhas)"
            )
        ));
        let rotulo = format!("{} estacas", corpos[n - 1].material);
        assert!(
            h.infos
                .iter()
                .any(|i| i.starts_with(&format!("aviso: {rotulo}"))
                    && i.ends_with("corpo não desenhado (a base recusou a malha)")),
            "{:?}",
            h.infos
        );
        assert!(tem_info(&h, "Volume oficial: TRS_ENSECADEIRAVOLUMES."));
    }

    #[test]
    fn t9_curva_gera_um_aviso_por_material_no_formato_da_especificacao() {
        let curvas = vec![
            CurvaFechada {
                material: "nucleo".to_owned(),
                estaca_inicial: 10.0,
                estaca_final: 15.0,
                raio: 9.9,
                meia_largura: 12.0,
            },
            CurvaFechada {
                material: "nucleo".to_owned(),
                estaca_inicial: 15.0,
                estaca_final: 20.0,
                raio: 7.5,
                meia_largura: 11.0,
            },
            CurvaFechada {
                material: "casca".to_owned(),
                estaca_inicial: 0.0,
                estaca_final: 5.0,
                raio: 8.0,
                meia_largura: 9.0,
            },
        ];
        let avisos_curvas = avisos_de_curvas(&curvas, 100.0);
        assert_eq!(avisos_curvas.len(), 2, "{avisos_curvas:?}");
        let nucleo = &avisos_curvas[0];
        assert!(
            nucleo.starts_with("nucleo: curva fechada entre as estacas "),
            "{nucleo}"
        );
        assert!(nucleo.contains(" m ≤ meia largura "), "{nucleo}");
        assert!(nucleo.contains("raio 7,5 m"), "menor raio: {nucleo}");
        assert!(
            nucleo.contains("meia largura 12,0 m"),
            "maior meia: {nucleo}"
        );
        assert!(
            nucleo.ends_with("o corpo pode se atravessar, confira o 3D"),
            "{nucleo}"
        );
        // Texto inteiro, com as estacas (comprimento de 100 m: `E <estacas>+<m>,<mm>`). A estaca
        // inicial é a menor (10 e 0), a final é a maior (20 e 5), e o raio é o menor.
        assert_eq!(
            avisos_curvas,
            vec![
                "nucleo: curva fechada entre as estacas E 0+10,000 e E 0+20,000 (raio 7,5 m ≤ meia \
                 largura 12,0 m); o corpo pode se atravessar, confira o 3D"
                    .to_owned(),
                "casca: curva fechada entre as estacas E 0+0,000 e E 0+5,000 (raio 8,0 m ≤ meia \
                 largura 9,0 m); o corpo pode se atravessar, confira o 3D"
                    .to_owned(),
            ]
        );
    }

    #[test]
    fn t10_sem_ensecadeira_da_o_erro_do_secoes_e_nao_abre_nada() {
        let mut h = host_com_projeto("50", "");
        despachar(&mut h);
        assert_eq!(h.janelas, 0);
        assert_eq!(h.erros.len(), 1, "{:?}", h.erros);
        assert_eq!(
            h.erros[0],
            "TRS_ENSECADEIRA3D: o projeto não define nenhuma ensecadeira; rode TRS_ENSECADEIRA primeiro"
        );
        assert!(h.doc.entities().next().is_none());
        assert!(h.comandos.is_empty());
    }

    #[test]
    fn limpeza_so_pega_classe_e_nome_certos() {
        let mut h = FakeHost::default();
        let certo = marcar(&mut h, CLASSE_CORPO3D, "Montante");
        let outra_classe = marcar(&mut h, CLASSE_CRISTA, "Montante");
        let outro_nome = marcar(&mut h, CLASSE_CORPO3D, "Jusante");
        assert!(pertence_aos_corpos(&h, certo, "Montante"));
        assert!(!pertence_aos_corpos(&h, outra_classe, "Montante"));
        assert!(!pertence_aos_corpos(&h, outro_nome, "Montante"));
    }

    #[test]
    fn limites_e_camadas_com_valores_fixos() {
        assert_eq!(MAX_POLYFACE, 32_764);
        assert_eq!(LIMITE_SOLIDO, 4_000);
        assert_eq!(LIMITE_MALHA, 30_000);
        assert_eq!(camada_do_material("Núcleo"), "TRS-ENSECADEIRA-3D-NUCLEO");
        assert_eq!(
            camada_do_material("Enrocamento"),
            "TRS-ENSECADEIRA-3D-ENROCAMENTO"
        );
    }
}

//! `TRS_ARMADURACONVERTER` (Parte C2): transforma barras lidas do Revit em conjuntos modelados do TRSul, por POSIÇÃO
//! inteira, sem mover barra e mantendo o N. A conta é a da biblioteca (`aco_lista::converter`); aqui fica a troca no
//! desenho: apaga as barras `ARMADURA_3D` das posições convertidas, cria os conjuntos modelados, e grava registro, lista,
//! marcas e dados da janela, tudo num só grupo de desfazer.
//!
//! Alvos: as posições dos carimbos `ARMADURA_3D` da seleção (uma barra basta: a conversão é da posição); sem seleção,
//! todas as posições não avulsas da lista. Posição que a conta recusa fica como barra do Revit, com o motivo. Se nenhuma
//! converte, nada muda. Antes de gravar, o `compor` tem de dar certo e o nº de barras tem de ser o mesmo.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::conjunto::{ConjuntoModelado, RegistroConjuntos};
use aco_lista::converter::{self, ConjuntoConvertido, MarcaConvertida, NaoConverte};
use aco_lista::{Bitola, ListaDeFerros, PosicaoLista, ResumoLista};
use ocs_plugin_api::host::{CommandStep, EntityType, Handle, HostApi, InteractiveCommand};

use crate::armadura_3d;
use crate::armaduras;
use crate::barra;
use crate::conjunto_dwg::{self, PASSO_GRAUS, Remocao};
use crate::conjunto_editar_registro;
use crate::conjunto_janela::{self, Alvo, CampoJanela, DadosJanela};
use crate::convertidos_dwg;
use crate::projeto::vencido;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_ARMADURACONVERTER";
/// Passo interno: converte com a seleção guardada.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ARMADURACONVERTER_EXECUTAR";
const ROTULO_DESFAZER: &str = "TRSul: converter barras do Revit";
/// Diferença de peso, em kg, abaixo da qual a lista não tem mudança de peso a relatar.
const PESO_RELATAVEL_KG: f64 = 0.005;
/// Índice da opção «Por cotas» na janela de `TRS_BARRA` (`barra::janela_barra`).
const INDICE_POR_COTAS: usize = 1;
/// Índice da opção «Livre» na janela de `TRS_BARRA` (`barra::FORMATOS`): formato que não é Reta, L nem U.
const INDICE_LIVRE: usize = 4;
/// Índice da opção «Estribo» na janela de `TRS_BARRA` (`barra::FORMATOS`).
const INDICE_ESTRIBO: usize = 3;
/// Índice da opção «Planta ou desenho no lugar» na janela de `TRS_BARRA`.
const INDICE_PLANO_NO_LUGAR: usize = 0;
/// Valor padrão do espaçamento na janela quando há uma barra só.
const ESPACAMENTO_PADRAO: &str = "15";

/// Seleção guardada entre o comando de seleção e o passo de converter, com o instante em que foi guardada.
static PENDENTE: Mutex<Option<(Instant, Vec<Handle>)>> = Mutex::new(None);

/// Comando de seleção: junta as barras escolhidas até o Enter (Enter sem nada = todas as posições).
struct SelecionarBarras {
    handles: BTreeSet<Handle>,
}

impl InteractiveCommand for SelecionarBarras {
    fn prompt(&self) -> String {
        "TRS_ARMADURACONVERTER: selecione barras do Revit a converter e tecle Enter (Enter sem seleção = todas)"
            .into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn is_selection_gathering(&self) -> bool {
        true
    }

    fn accepts_drag_selection(&self) -> bool {
        true
    }

    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CommandStep {
        self.handles.extend(handles);
        CommandStep::NeedPoint
    }

    fn on_enter(&mut self) -> CommandStep {
        if let Ok(mut guarda) = PENDENTE.lock() {
            *guarda = Some((Instant::now(), self.handles.iter().copied().collect()));
        }
        CommandStep::Dispatch(COMANDO_EXECUTAR.into())
    }
}

/// Abre `TRS_ARMADURACONVERTER`: com seleção, converte direto; sem ela, pede a seleção.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let selecao = host.selection();
    if !selecao.is_empty() {
        converter_selecao(host, &selecao);
        return;
    }
    host.start_interactive(Box::new(SelecionarBarras {
        handles: BTreeSet::new(),
    }));
}

/// Passo `TRS_ARMADURACONVERTER_EXECUTAR`: converte com a seleção guardada pelo comando de seleção.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let guardado = PENDENTE.lock().ok().and_then(|mut g| g.take());
    executar_com(host, guardado, Instant::now());
}

fn executar_com(host: &mut dyn HostApi, guardado: Option<(Instant, Vec<Handle>)>, agora: Instant) {
    let Some((instante, handles)) = guardado else {
        host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, agora) {
        host.push_error(&format!(
            "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
        ));
        return;
    }
    converter_selecao(host, &handles);
}

/// Mensagem de remoção que a base recusou: quantas barras ficaram, e quantas já saíram (o undo as traz de volta).
fn recusa_apagar(remocao: Remocao) -> String {
    let mut texto = format!(
        "{COMANDO}: o desenho recusou apagar {} barra(s) do Revit (camada travada?); nada mudou no registro",
        remocao.recusou
    );
    if remocao.saiu > 0 {
        texto.push_str(&format!(
            "; {} barra(s) já saíram do desenho: desfaça (undo) para trazê-las de volta",
            remocao.saiu
        ));
    }
    texto
}

/// Até `LINHAS_AVISO` linhas de um tipo de mensagem, e «e mais <k>» quando sobram.
fn com_limite(linhas: Vec<String>) -> Vec<String> {
    let total = linhas.len();
    let mut saida: Vec<String> = linhas
        .into_iter()
        .take(conjunto_dwg::LINHAS_AVISO)
        .collect();
    if total > conjunto_dwg::LINHAS_AVISO {
        saida.push(format!("e mais {}", total - conjunto_dwg::LINHAS_AVISO));
    }
    saida
}

/// Barras e pesos de uma lista: total de barras, e metros e kg sem perda.
fn resumo_de(lista: &ListaDeFerros) -> Result<ResumoLista, String> {
    lista.resumo(0.0).map_err(|erro| format!("{erro}"))
}

/// Alvos da seleção: as posições dos carimbos `ARMADURA_3D` das barras escolhidas. Sem seleção, todas as posições não
/// avulsas. Devolve as posições e quantas barras com carimbo estavam fora da lista.
///
/// # Errors
/// Seleção com entidades e nenhuma barra do Revit.
fn alvos_da_selecao(
    host: &dyn HostApi,
    selecao: &[Handle],
    lista: &ListaDeFerros,
) -> Result<(BTreeSet<u32>, usize), String> {
    if selecao.is_empty() {
        let todas = lista
            .posicoes
            .iter()
            .filter(|p| !p.avulsa)
            .map(|p| p.pos)
            .collect();
        return Ok((todas, 0));
    }
    let mut alvos = BTreeSet::new();
    let mut barras = 0usize;
    let mut fora = 0usize;
    for handle in selecao {
        let Some(pos) = armadura_3d::pos_da_barra(host, *handle) else {
            continue;
        };
        barras += 1;
        if lista.posicoes.iter().any(|p| p.pos == pos) {
            alvos.insert(pos);
        } else {
            fora += 1;
        }
    }
    if barras == 0 {
        return Err(
            "nenhuma barra do Revit na seleção (TRS_ARMADURA3D desenha as barras)".to_owned(),
        );
    }
    Ok((alvos, fora))
}

/// Linhas «N61 fica como barra do Revit: <motivo>», com o limite de cada tipo.
fn linhas_de_recusa(recusadas: &[(u32, NaoConverte)]) -> Vec<String> {
    com_limite(
        recusadas
            .iter()
            .map(|(pos, motivo)| format!("N{pos} fica como barra do Revit: {motivo}"))
            .collect(),
    )
}

/// Casas sem zeros à direita, com vírgula: `casas_sem_zeros(3.0, 6)` = «3», `casas_sem_zeros(0.1234, 6)` = «0,1234».
fn casas_sem_zeros(valor: f64, casas: usize) -> String {
    let texto = format!("{valor:.casas$}");
    let aparado = if texto.contains('.') {
        texto.trim_end_matches('0').trim_end_matches('.')
    } else {
        texto.as_str()
    };
    aparado.replace('.', ",")
}

/// Dados da janela de um conjunto convertido (Parte C2): modo por cotas, plano 0, formato Reta/L/U ou Livre,
/// as cotas, a peça, o espaçamento e a quantidade pela distribuição. Alvo `R`: a pose é a do registro.
pub(crate) fn dados_do_convertido(c: &ConjuntoModelado) -> DadosJanela {
    let formato = conjunto_editar_registro::formato_da_janela(&c.receita);
    let indice_formato = match formato {
        "Reta" => 0,
        "L" => 1,
        "U" => 2,
        "Estribo" => INDICE_ESTRIBO,
        _ => INDICE_LIVRE,
    };
    let cotas = &c.receita.cotas_cm;
    let cota = |k: usize| {
        cotas
            .get(k)
            .map(|v| barra::cota_texto(*v))
            .unwrap_or_default()
    };
    let (a, b, cc) = match formato {
        "Reta" => (cota(0), String::new(), String::new()),
        "L" => (cota(0), cota(1), String::new()),
        "U" => (cota(0), cota(1), cota(2)),
        "Estribo" => (cota(0), cota(1), String::new()),
        _ => (String::new(), String::new(), String::new()),
    };
    let n = c.distribuicao.n;
    let passo = c.distribuicao.passo_cm;
    let (peca, espacamento, quantidade) = if n <= 1 {
        (String::new(), ESPACAMENTO_PADRAO.to_owned(), String::new())
    } else {
        let comprimento_m = ((f64::from(n) - 1.0) * passo + c.bitola.diametro_cm()) / 100.0;
        (
            casas_sem_zeros(comprimento_m, 6),
            casas_sem_zeros(passo, 4),
            n.to_string(),
        )
    };
    let indice_aco = barra::ACOS.iter().position(|x| *x == c.aco).unwrap_or(0);
    let indice_bitola = Bitola::TODAS
        .iter()
        .position(|x| *x == c.bitola)
        .unwrap_or(0);
    let texto = |s: &str| CampoJanela::Texto(s.to_owned());
    let campos = vec![
        (barra::ID_MODO, CampoJanela::Indice(INDICE_POR_COTAS)),
        (barra::ID_PLANO, CampoJanela::Indice(INDICE_PLANO_NO_LUGAR)),
        (barra::ID_COTA_REF, texto("0")),
        (barra::ID_FORMATO, CampoJanela::Indice(indice_formato)),
        (barra::ID_ACO, CampoJanela::Indice(indice_aco)),
        (barra::ID_BITOLA, CampoJanela::Indice(indice_bitola)),
        (barra::ID_A, texto(&a)),
        (barra::ID_B, texto(&b)),
        (barra::ID_C, texto(&cc)),
        (
            barra::ID_GANCHO_INICIO,
            CampoJanela::Indice(conjunto_editar_registro::indice_do_gancho(
                c.receita.gancho_inicio,
            )),
        ),
        (
            barra::ID_GANCHO_FIM,
            CampoJanela::Indice(conjunto_editar_registro::indice_do_gancho(
                c.receita.gancho_fim,
            )),
        ),
        (barra::ID_COBRIMENTO, texto("0")),
        (barra::ID_PECA, texto(&peca)),
        (barra::ID_ESPACAMENTO, texto(&espacamento)),
        (barra::ID_QUANTIDADE, texto(&quantidade)),
        (conjunto_janela::ID_NOME_PECA, texto("")),
    ];
    DadosJanela {
        id: c.id,
        campos: campos
            .into_iter()
            .map(|(chave, campo)| (chave.to_owned(), campo))
            .collect(),
        alvo: Alvo::Registro,
        referencia: None,
        ancora: None,
    }
}

/// O que a conversão vai mudar, já conferido: os registros, a lista e as marcas novos, e as mensagens.
struct Plano {
    registro: RegistroConjuntos,
    lista: ListaDeFerros,
    marcas: Vec<MarcaConvertida>,
    novos: Vec<ConjuntoModelado>,
    dados: Vec<DadosJanela>,
    infos: Vec<String>,
    /// Posições convertidas (N do Revit).
    convertidas: BTreeSet<u32>,
}

/// Marca o desenho como alterado quando a conversão já mexeu nele.
fn marcar_se_mudou(host: &mut dyn HostApi, mudou: bool) {
    if mudou {
        host.set_dirty();
    }
}

/// Converte as posições da seleção (ou todas) e grava. Erro antes de gravar não muda nada.
fn converter_selecao(host: &mut dyn HostApi, selecao: &[Handle]) {
    let lista = match armadura_3d::ler_lista(host) {
        Ok(lista) => lista,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada mudou"));
            return;
        }
    };
    let registro = match conjunto_dwg::ler_registro(host) {
        Ok(registro) => registro,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada mudou"));
            return;
        }
    };
    let marcas = match convertidos_dwg::ler_marcas(host) {
        Ok(marcas) => marcas,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada mudou"));
            return;
        }
    };
    let (janela, perdidas, janela_legivel) = match conjunto_janela::ler_tolerante(host) {
        Ok((dados, perdidas)) => (dados, perdidas, true),
        Err(_) => (Vec::new(), 0, false),
    };
    let (alvos, fora) = match alvos_da_selecao(host, selecao, &lista) {
        Ok(par) => par,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada mudou"));
            return;
        }
    };

    let mut recusadas: Vec<(u32, NaoConverte)> = Vec::new();
    let mut convertidas: Vec<(&PosicaoLista, Vec<ConjuntoConvertido>)> = Vec::new();
    for p in lista.posicoes.iter().filter(|p| alvos.contains(&p.pos)) {
        match converter::converter_posicao(p) {
            Ok(conjuntos) => convertidas.push((p, conjuntos)),
            Err(motivo) => recusadas.push((p.pos, motivo)),
        }
    }
    if convertidas.is_empty() {
        for linha in linhas_de_recusa(&recusadas) {
            host.push_info(&linha);
        }
        if fora > 0 {
            host.push_info(&format!("{fora} barra(s) de posição fora da lista"));
        }
        host.push_error(&format!(
            "{COMANDO}: nenhuma posição convertida; nada mudou"
        ));
        return;
    }

    let plano = match planejar(&lista, &registro, &marcas, &convertidas, &recusadas, fora) {
        Ok(plano) => plano,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada mudou"));
            return;
        }
    };

    host.begin_undo_group(ROTULO_DESFAZER);
    // Toda saída depois de o desenho mudar marca o desenho como alterado (a remoção e a criação já mexeram nele).
    let mut mudou = false;
    let velhas: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| {
            armadura_3d::pos_da_barra(host, *h).is_some_and(|pos| plano.convertidas.contains(&pos))
        })
        .collect();
    let remocao = conjunto_dwg::apagar_entidades(host, &velhas);
    mudou |= remocao.saiu > 0;
    if remocao.recusou > 0 {
        host.end_undo_group();
        marcar_se_mudou(host, mudou);
        host.push_error(&recusa_apagar(remocao));
        return;
    }
    let mut entidades: Vec<EntityType> = Vec::new();
    for conjunto in &plano.novos {
        match barra::entidades_do_conjunto(conjunto) {
            Ok(v) => entidades.extend(v),
            Err(motivo) => {
                host.end_undo_group();
                marcar_se_mudou(host, mudou);
                host.push_error(&format!(
                    "{motivo}; desfaça (undo) para voltar às barras do Revit"
                ));
                return;
            }
        }
    }
    let total = entidades.len();
    let criadas = armadura_3d::criar_em_lotes(host, entidades);
    mudou |= criadas > 0;
    if criadas != total {
        // As barras já criadas saem; as que a base recusa apagar ficam, e a mensagem diz quantas.
        let ficaram: usize = plano
            .novos
            .iter()
            .map(|c| barra::apagar_do_conjunto(host, c.id))
            .sum();
        host.end_undo_group();
        marcar_se_mudou(host, mudou);
        host.push_error(&format!(
            "{COMANDO}: {}; desfaça (undo) para voltar às barras do Revit",
            barra::com_ficaram(barra::mensagem_recusa(total, criadas), ficaram)
        ));
        return;
    }
    // Marcas primeiro. Marca gravada sem o registro é marca morta, sem efeito; o contrário dobraria o aço.
    let gravacoes = convertidos_dwg::gravar_marcas(host, &plano.marcas)
        .and_then(|()| conjunto_dwg::gravar_registro(host, &plano.registro))
        .and_then(|()| armaduras::gravar_lista_dwg(host, &plano.lista));
    if let Err(motivo) = gravacoes {
        host.end_undo_group();
        marcar_se_mudou(host, true);
        host.push_error(&format!(
            "{COMANDO}: {motivo}; desfaça (undo) para voltar às barras do Revit"
        ));
        return;
    }
    let mut avisos: Vec<String> = Vec::new();
    if !janela_legivel {
        avisos.push(format!(
            "aviso: {COMANDO}: a janela de conjuntos não foi lida; os dados da janela dos convertidos não foram gravados"
        ));
    } else {
        if perdidas > 0 {
            avisos.push(conjunto_janela::aviso_perdidos(COMANDO, perdidas));
        }
        let mut dados: Vec<DadosJanela> = janela
            .into_iter()
            .filter(|d| plano.registro.conjuntos.iter().any(|c| c.id == d.id))
            .collect();
        dados.extend(plano.dados.clone());
        if let Err(motivo) = conjunto_janela::gravar(host, &dados) {
            avisos.push(format!(
                "aviso: {COMANDO}: os dados da janela não foram gravados ({motivo})"
            ));
        }
    }
    host.end_undo_group();
    host.set_dirty();
    for linha in &plano.infos {
        host.push_info(linha);
    }
    for linha in &avisos {
        host.push_info(linha);
    }
}

/// Cotas da receita arredondadas ao cm, com letras a partir de `A` (como `ConjuntoModelado::parametros_cm`, sem o estribo).
fn cotas_arredondadas(cotas_cm: &[f64]) -> Vec<(char, i32)> {
    cotas_cm
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let letra =
                char::from_u32(u32::from('A') + u32::try_from(i).unwrap_or(0)).unwrap_or('?');
            (letra, v.round() as i32)
        })
        .collect()
}

/// Conta e confere tudo antes de gravar: a conversão, `adotar`, a lista sem as posições, as marcas, o `compor` e o nº
/// de barras. Qualquer erro sai com o motivo, sem mexer no desenho.
fn planejar(
    lista: &ListaDeFerros,
    registro: &RegistroConjuntos,
    marcas: &[MarcaConvertida],
    convertidas: &[(&PosicaoLista, Vec<ConjuntoConvertido>)],
    recusadas: &[(u32, NaoConverte)],
    fora: usize,
) -> Result<Plano, String> {
    let entrada: Vec<(u32, Vec<ConjuntoConvertido>)> = convertidas
        .iter()
        .map(|(p, conjuntos)| (p.pos, conjuntos.clone()))
        .collect();
    let mut registro_novo = registro.clone();
    let ids = registro_novo
        .adotar(lista, &entrada)
        .map_err(|erro| erro.to_string())?;

    let convertidas_pos: BTreeSet<u32> = convertidas.iter().map(|(p, _)| p.pos).collect();
    let lista_nova = ListaDeFerros {
        posicoes: lista
            .posicoes
            .iter()
            .filter(|p| !convertidas_pos.contains(&p.pos))
            .cloned()
            .collect(),
        avisos: lista.avisos.clone(),
    };

    let mut marcas_finais = convertidos_dwg::marcas_vivas(marcas, registro);
    for ((p, conjuntos), ids_pos) in convertidas.iter().zip(ids.iter()) {
        let mut por_origem: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        for (conjunto, (id, _)) in conjuntos.iter().zip(ids_pos.iter()) {
            por_origem.entry(conjunto.origem).or_default().push(*id);
        }
        let maior = por_origem.keys().next_back().copied().unwrap_or(0);
        let ids_por_origem: Vec<Vec<u32>> = (0..=maior)
            .map(|k| por_origem.get(&k).cloned().unwrap_or_default())
            .collect();
        marcas_finais.extend(converter::marcas_da_posicao(p, &ids_por_origem));
    }

    let passo_rad = PASSO_GRAUS.to_radians();
    let antes = registro
        .compor(lista, passo_rad)
        .map_err(|erro| erro.to_string())?;
    let depois = registro_novo
        .compor(&lista_nova, passo_rad)
        .map_err(|erro| erro.to_string())?;
    let (resumo_antes, resumo_depois) = (resumo_de(&antes)?, resumo_de(&depois)?);
    if resumo_antes.total_barras != resumo_depois.total_barras {
        return Err(format!(
            "o nº de barras mudou de {} para {}",
            resumo_antes.total_barras, resumo_depois.total_barras
        ));
    }

    let novos_ids: BTreeSet<u32> = ids.iter().flatten().map(|(id, _)| *id).collect();
    let novos: Vec<ConjuntoModelado> = registro_novo
        .conjuntos
        .iter()
        .filter(|c| novos_ids.contains(&c.id))
        .cloned()
        .collect();
    // Metros e kg só das barras convertidas: cada N conta as barras novas, não o total que ele já tinha.
    let mut barras_por_n: BTreeMap<u32, u32> = BTreeMap::new();
    for c in &novos {
        *barras_por_n.entry(c.pos).or_default() += c.distribuicao.n;
    }
    let so_convertidos = ListaDeFerros {
        posicoes: depois
            .posicoes
            .iter()
            .filter_map(|p| {
                barras_por_n.get(&p.pos).map(|n| PosicaoLista {
                    quantidade: *n,
                    ..p.clone()
                })
            })
            .collect(),
        avisos: Vec::new(),
    };
    let metros_kg = resumo_de(&so_convertidos)?;

    let mut infos = Vec::new();
    let barras: u32 = novos.iter().map(|c| c.distribuicao.n).sum();
    infos.push(format!(
        "{COMANDO}: {} posição(ões) convertida(s), {} conjunto(s), {} barra(s), {} m, {} kg",
        convertidas.len(),
        novos.len(),
        barras,
        barra::decimal(metros_kg.total_sem_perda_m, 2),
        barra::decimal(metros_kg.total_sem_perda_kg, 2)
    ));

    let mut viraram = Vec::new();
    let mut passaram = Vec::new();
    let mut comprimentos = Vec::new();
    let mut cotas = Vec::new();
    for ((p, conjuntos), ids_pos) in convertidas.iter().zip(ids.iter()) {
        let pares: Vec<(u32, u32)> = conjuntos
            .iter()
            .zip(ids_pos.iter())
            .map(|(c, (_, n))| (*n, c.novo.distribuicao.n))
            .collect();
        if !pares.is_empty() && !pares.iter().any(|(n, _)| *n == p.pos) {
            // Todos os N que receberam as barras, em ordem e sem repetir.
            let destinos: BTreeSet<u32> = pares.iter().map(|(n, _)| *n).collect();
            let destinos: Vec<u32> = destinos.into_iter().collect();
            passaram.push(format!(
                "N{} passou a ser {} (barra igual já lançada)",
                p.pos,
                armaduras::lista_de_ns(&destinos)
            ));
        } else {
            let mut por_n: BTreeMap<u32, u32> = BTreeMap::new();
            for (n, b) in &pares {
                if *n != p.pos {
                    *por_n.entry(*n).or_default() += *b;
                }
            }
            for (n, b) in por_n {
                viraram.push(format!(
                    "N{}: {b} barra(s) têm outra dobra e viraram N{n}",
                    p.pos
                ));
            }
        }
        if let Some(c) = conjuntos.iter().find(|c| c.c_unt_cm != p.c_unt_cm) {
            comprimentos.push(format!(
                "N{}: comprimento de {} para {} cm (arredondamento)",
                p.pos, p.c_unt_cm, c.c_unt_cm
            ));
        }
        // A cota lida do Revit (cm inteiros) e a do eixo convertido, arredondada, podem diferir em 1 cm. Só dos
        // conjuntos que ficaram no N: os de outra dobra têm a sua linha, e letras de outro formato não se comparam.
        for (letra, antes) in &p.parametros_cm {
            let que_ficaram = conjuntos
                .iter()
                .zip(ids_pos)
                .filter(|(_, (_, n))| *n == p.pos);
            let depois = que_ficaram.into_iter().find_map(|(c, _)| {
                cotas_arredondadas(&c.novo.receita.cotas_cm)
                    .into_iter()
                    .find(|(l, v)| l == letra && v.abs_diff(*antes) == 1)
                    .map(|(_, v)| v)
            });
            if let Some(depois) = depois {
                cotas.push(format!(
                    "N{}: cota {letra} de {antes} para {depois} cm (arredondamento)",
                    p.pos
                ));
            }
        }
    }
    infos.extend(com_limite(viraram));
    infos.extend(com_limite(passaram));
    infos.extend(com_limite(comprimentos));
    infos.extend(com_limite(cotas));
    let (kg_antes, kg_depois) = (
        resumo_antes.total_sem_perda_kg,
        resumo_depois.total_sem_perda_kg,
    );
    if (kg_depois - kg_antes).abs() > PESO_RELATAVEL_KG {
        infos.push(format!(
            "peso total da lista: {} → {} kg",
            barra::decimal(kg_antes, 2),
            barra::decimal(kg_depois, 2)
        ));
    }
    infos.extend(linhas_de_recusa(recusadas));
    if fora > 0 {
        infos.push(format!("{fora} barra(s) de posição fora da lista"));
    }

    let dados = novos.iter().map(dados_do_convertido).collect();
    Ok(Plano {
        registro: registro_novo,
        lista: lista_nova,
        marcas: marcas_finais,
        novos,
        dados,
        infos,
        convertidas: convertidas_pos,
    })
}

#[cfg(test)]
mod testes {
    use aco_lista::conjunto::NovoConjunto;
    use aco_lista::encosto::Distribuicao;
    use aco_lista::formato::{Receita, UsoDobra};
    use aco_lista::{Aco, PosicaoLista};
    use ocs_plugin_api::host::XRecordEntry;
    use ocs_plugin_api::host::document::entities::Polyline3D;
    use ocs_plugin_api::host::document::types::Vector3;

    use super::*;
    use crate::armadura_3d::criar_em_lotes;
    use crate::armaduras::NOME_XRECORD;
    use crate::conjunto_dwg::{gravar_registro, id_do_carimbo, ler_registro};
    use crate::teste_host::FakeHost;

    type P3 = [f64; 3];

    /// Posição do Revit para o teste: CA-50, uma dobra não, `c_unt` em cm e as barras em metros.
    fn posicao(pos: u32, bitola: Bitola, eixos: Vec<Vec<P3>>, c_unt_cm: u32) -> PosicaoLista {
        let n = u32::try_from(eixos.len()).unwrap_or(0);
        PosicaoLista {
            pos,
            aco: Aco::CA50,
            bitola,
            quantidade: n,
            c_unt_cm,
            formato: "00".to_owned(),
            parametros_cm: vec![('A', i32::try_from(c_unt_cm).unwrap_or(0))],
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos,
            conjuntos: vec![n],
        }
    }

    /// N1 (Ø10, duas barras retas de 3 m, 10 cm de passo), N2 (Ø8, uma reta de 2 m) e N3 (ajustada: fica como está).
    fn lista_de_teste() -> ListaDeFerros {
        let n3 = {
            let mut p = posicao(
                3,
                Bitola::D8,
                vec![vec![[0.0, 10.0, 0.0], [1.0, 10.0, 0.0]]],
                100,
            );
            p.ajustada = true;
            p
        };
        ListaDeFerros {
            posicoes: vec![
                posicao(
                    1,
                    Bitola::D10,
                    vec![
                        vec![[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]],
                        vec![[0.0, 0.1, 0.0], [3.0, 0.1, 0.0]],
                    ],
                    300,
                ),
                posicao(
                    2,
                    Bitola::D8,
                    vec![vec![[0.0, 5.0, 0.0], [2.0, 5.0, 0.0]]],
                    200,
                ),
                n3,
            ],
            avisos: Vec::new(),
        }
    }

    /// Desenho com a lista do Revit: a XRecord `ARMADURAS` e uma barra 3D com carimbo por eixo.
    fn host_com(lista: &ListaDeFerros) -> FakeHost {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_XRECORD.to_owned(),
            armaduras::lista_para_entradas(lista),
        );
        let mut entidades = Vec::new();
        for p in &lista.posicoes {
            for eixo in &p.eixos {
                entidades.push(barra_3d(p.pos, eixo));
            }
        }
        criar_em_lotes(&mut host, entidades);
        host
    }

    /// Barra 3D com o carimbo `ARMADURA_3D` da posição.
    fn barra_3d(pos: u32, eixo: &[P3]) -> EntityType {
        let vertices: Vec<Vector3> = eixo
            .iter()
            .map(|&[x, y, z]| Vector3::new(x, y, z))
            .collect();
        let mut entidade = EntityType::Polyline3D(Polyline3D::from_points(vertices));
        entidade
            .common_mut()
            .extended_data
            .add_record(armadura_3d::carimbo(pos));
        entidade
    }

    /// Handles das barras do Revit (com carimbo `ARMADURA_3D`), em ordem.
    fn barras_do_revit(host: &FakeHost) -> Vec<Handle> {
        host.doc
            .entities()
            .map(|e| e.common().handle)
            .filter(|h| armadura_3d::pos_da_barra(host, *h).is_some())
            .collect()
    }

    /// Quantas entidades têm carimbo de conjunto modelado.
    fn barras_do_conjunto(host: &FakeHost) -> usize {
        host.doc
            .entities()
            .filter(|e| id_do_carimbo(e).is_some())
            .count()
    }

    fn lista_gravada(host: &FakeHost) -> ListaDeFerros {
        let entradas = host.xrecords.get(NOME_XRECORD).cloned().unwrap_or_default();
        armaduras::entradas_para_lista(&entradas).expect("lista")
    }

    #[test]
    fn converte_as_posicoes_convertidas_e_apaga_as_barras_do_revit() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        assert_eq!(barras_do_revit(&host).len(), 4);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos[0].starts_with(
                "TRS_ARMADURACONVERTER: 2 posição(ões) convertida(s), 2 conjunto(s), 3 barra(s), 8,00 m, "
            ) && host.infos[0].ends_with(" kg"),
            "{}",
            host.infos[0]
        );
        assert!(
            host.infos
                .contains(&"N3 fica como barra do Revit: tem ajuste VAR.".to_owned()),
            "{:?}",
            host.infos
        );
        // Só sobra a barra da N3; as três barras de conjunto estão no desenho.
        assert_eq!(barras_do_revit(&host).len(), 1);
        assert_eq!(barras_do_conjunto(&host), 3);
        let registro = ler_registro(&host).expect("registro");
        let mut posicoes: Vec<u32> = registro.conjuntos.iter().map(|c| c.pos).collect();
        posicoes.sort_unstable();
        assert_eq!(posicoes, vec![1, 2]);
        assert_eq!(
            lista_gravada(&host)
                .posicoes
                .iter()
                .map(|p| p.pos)
                .collect::<Vec<_>>(),
            vec![3]
        );
        assert_eq!(convertidos_dwg::ler_marcas(&host).expect("marcas").len(), 2);
        assert!(
            host.eventos
                .contains(&"begin:TRSul: converter barras do Revit".to_owned())
        );
        assert!(host.eventos.contains(&"end".to_owned()));
    }

    #[test]
    fn selecao_sem_barra_do_revit_da_erro_e_nada_muda() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        let outra = {
            let vertices = vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0)];
            EntityType::Polyline3D(Polyline3D::from_points(vertices))
        };
        criar_em_lotes(&mut host, vec![outra]);
        let sem_carimbo = host
            .doc
            .entities()
            .map(|e| e.common().handle)
            .find(|h| armadura_3d::pos_da_barra(&host, *h).is_none())
            .expect("entidade sem carimbo");
        let antes = barras_do_revit(&host).len();
        converter_selecao(&mut host, &[sem_carimbo]);
        assert_eq!(
            host.erros,
            vec![
                "TRS_ARMADURACONVERTER: nenhuma barra do Revit na seleção (TRS_ARMADURA3D desenha as barras); nada mudou"
            ]
        );
        assert_eq!(barras_do_revit(&host).len(), antes);
        assert!(!host.eventos.iter().any(|e| e.starts_with("begin:")));
    }

    #[test]
    fn barra_de_posicao_fora_da_lista_e_contada_e_nada_converte() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        criar_em_lotes(
            &mut host,
            vec![barra_3d(9, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]])],
        );
        let fora = barras_do_revit(&host)
            .into_iter()
            .find(|h| armadura_3d::pos_da_barra(&host, *h) == Some(9))
            .expect("barra da N9");
        converter_selecao(&mut host, &[fora]);
        assert_eq!(
            host.erros,
            vec!["TRS_ARMADURACONVERTER: nenhuma posição convertida; nada mudou"]
        );
        assert!(
            host.infos
                .contains(&"1 barra(s) de posição fora da lista".to_owned())
        );
    }

    #[test]
    fn base_que_recusa_apagar_nao_grava_nada() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        host.falha_remocao = true;
        converter_selecao(&mut host, &[]);
        assert_eq!(
            host.erros,
            vec![
                "TRS_ARMADURACONVERTER: o desenho recusou apagar 3 barra(s) do Revit (camada travada?); nada mudou no registro"
            ]
        );
        assert_eq!(barras_do_conjunto(&host), 0);
        assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 0);
        assert_eq!(lista_gravada(&host).posicoes.len(), 3);
    }

    #[test]
    fn base_que_recusa_criar_manda_desfazer() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        host.recusa_entidades = true;
        converter_selecao(&mut host, &[]);
        assert_eq!(
            host.erros,
            vec![
                "TRS_ARMADURACONVERTER: o desenho recusou 3 de 3 barras; desfaça (undo) para voltar às barras do Revit"
            ]
        );
        assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 0);
        assert_eq!(
            lista_gravada(&host).posicoes.len(),
            3,
            "a lista não é gravada"
        );
    }

    #[test]
    fn falha_ao_gravar_o_registro_manda_desfazer() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        host.falha_create = true;
        converter_selecao(&mut host, &[]);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        // A primeira gravação é a das marcas; com ela falhando, a mensagem diz quem falhou.
        assert!(
            host.erros[0].contains("não gravou as marcas de conversão"),
            "{:?}",
            host.erros
        );
        assert!(host.erros[0].ends_with("desfaça (undo) para voltar às barras do Revit"));
    }

    #[test]
    fn reimportacao_tira_os_convertidos_e_marca_morta_sai() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        // Mesmo IFC: as duas posições convertidas saem da lista; a N3 fica.
        let tirados =
            convertidos_dwg::tirar_do_ifc(&host, lista.clone(), Vec::new()).expect("tirar");
        let msgs = tirados.mensagens(false);
        let nova = tirados.lista;
        assert_eq!(
            nova.posicoes.iter().map(|p| p.pos).collect::<Vec<_>>(),
            vec![3]
        );
        assert_eq!(
            msgs,
            vec!["2 conjunto(s) do IFC já convertido(s) para o TRSul: não importado(s) de novo"]
        );
        // Conjunto N1 apagado: a marca dele morre e a barra do Revit volta na reimportação.
        let mut registro = ler_registro(&host).expect("registro");
        registro.conjuntos.retain(|c| c.pos != 1);
        gravar_registro(&mut host, &registro).expect("gravar");
        let tirados =
            convertidos_dwg::tirar_do_ifc(&host, lista.clone(), Vec::new()).expect("tirar");
        let msgs = tirados.mensagens(false);
        let nova = tirados.lista;
        assert_eq!(
            nova.posicoes.iter().map(|p| p.pos).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(
            msgs,
            vec!["1 conjunto(s) do IFC já convertido(s) para o TRSul: não importado(s) de novo"]
        );
    }

    #[test]
    fn marca_viva_que_nao_casa_avisa_e_fica_na_lista() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        // O IFC traz a N2 com a barra 1 cm para o lado: a marca viva não casa.
        let mut mudada = lista.clone();
        if let Some(p) = mudada.posicoes.iter_mut().find(|p| p.pos == 2) {
            p.eixos = vec![vec![[0.0, 5.01, 0.0], [2.0, 5.01, 0.0]]];
        }
        let tirados = convertidos_dwg::tirar_do_ifc(&host, mudada, Vec::new()).expect("tirar");
        let msgs = tirados.mensagens(false);
        let nova = tirados.lista;
        assert_eq!(
            nova.posicoes.iter().map(|p| p.pos).collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert_eq!(msgs.len(), 2, "{msgs:?}");
        assert!(
            msgs[1].starts_with(
                "aviso: 1 conjunto(s) convertido(s) não está(ão) igual(is) no IFC (N2)"
            ),
            "{msgs:?}"
        );
    }

    #[test]
    fn marcas_ilegiveis_param_antes_de_tocar_no_desenho() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        host.xrecords.insert(
            convertidos_dwg::NOME_CONVERTIDOS.to_owned(),
            vec![XRecordEntry::int16(70, 9)],
        );
        converter_selecao(&mut host, &[]);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].contains("marcas de conversão ilegíveis (esquema 9"),
            "{:?}",
            host.erros
        );
        assert_eq!(barras_do_revit(&host).len(), 4);
        assert!(!host.eventos.iter().any(|e| e.starts_with("begin:")));
    }

    #[test]
    fn duas_conversoes_seguidas_nao_repetem_o_n() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        let barra_da = |host: &FakeHost, pos: u32| {
            barras_do_revit(host)
                .into_iter()
                .find(|h| armadura_3d::pos_da_barra(host, *h) == Some(pos))
                .expect("barra")
        };
        let n1 = barra_da(&host, 1);
        converter_selecao(&mut host, &[n1]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let n2 = barra_da(&host, 2);
        converter_selecao(&mut host, &[n2]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).expect("registro");
        let mut posicoes: Vec<u32> = registro.conjuntos.iter().map(|c| c.pos).collect();
        posicoes.sort_unstable();
        assert_eq!(posicoes, vec![1, 2]);
        assert_eq!(
            lista_gravada(&host)
                .posicoes
                .iter()
                .map(|p| p.pos)
                .collect::<Vec<_>>(),
            vec![3]
        );
    }

    #[test]
    fn janela_do_convertido_vai_e_volta_com_os_campos_esperados() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        let registro = ler_registro(&host).expect("registro");
        let conjunto = registro
            .conjuntos
            .iter()
            .find(|c| c.pos == 1)
            .expect("conjunto da N1");
        let dados = dados_do_convertido(conjunto);
        let valor = |chave: &str| {
            dados
                .campos
                .iter()
                .find(|(k, _)| k == chave)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(valor(barra::ID_MODO), Some(CampoJanela::Indice(1)));
        assert_eq!(
            valor(barra::ID_FORMATO),
            Some(CampoJanela::Indice(0)),
            "Reta"
        );
        assert_eq!(
            valor(barra::ID_A),
            Some(CampoJanela::Texto("300".to_owned()))
        );
        assert_eq!(valor(barra::ID_B), Some(CampoJanela::Texto(String::new())));
        assert_eq!(
            valor(barra::ID_QUANTIDADE),
            Some(CampoJanela::Texto("2".to_owned()))
        );
        assert_eq!(
            valor(barra::ID_ESPACAMENTO),
            Some(CampoJanela::Texto("10".to_owned()))
        );
        assert_eq!(
            valor(barra::ID_PECA),
            Some(CampoJanela::Texto("0,11".to_owned()))
        );
        assert_eq!(dados.alvo, Alvo::Registro);
        let linha = dados.para_linha().expect("linha");
        assert!(linha.starts_with("W|1|"), "{linha}");
        assert!(linha.ends_with("|R|-|-"), "{linha}");
        assert_eq!(DadosJanela::de_linha(&linha), Ok(dados));
    }

    #[test]
    fn casas_sem_zeros_tira_a_cauda_e_usa_virgula() {
        assert_eq!(casas_sem_zeros(3.0, 6), "3");
        assert_eq!(casas_sem_zeros(0.1234, 6), "0,1234");
        assert_eq!(casas_sem_zeros(0.0, 4), "0");
        assert_eq!(casas_sem_zeros(10.5, 4), "10,5");
    }

    #[test]
    fn com_limite_corta_em_dez_e_diz_quantas_sobram() {
        let linhas: Vec<String> = (0..12).map(|i| format!("l{i}")).collect();
        let cortadas = com_limite(linhas);
        assert_eq!(cortadas.len(), 11);
        assert_eq!(cortadas.last().map(String::as_str), Some("e mais 2"));
        assert_eq!(com_limite(vec!["a".to_owned()]), vec!["a".to_owned()]);
    }

    /// Handle da barra do Revit da posição `pos`.
    fn barra_do_revit_da(host: &FakeHost, pos: u32) -> Handle {
        barras_do_revit(host)
            .into_iter()
            .find(|h| armadura_3d::pos_da_barra(host, *h) == Some(pos))
            .expect("barra do Revit")
    }

    /// IFC sintético de barras do Revit (A70): só a N4 converte.
    const IFC_REVIT_SINTETICO: &str =
        include_str!("../../aco_lista/tests/dados/eixos_sintetico.ifc");

    #[test]
    fn executar_respeita_o_prazo_e_a_selecao_guardada() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        let n2 = barra_do_revit_da(&host, 2);
        let agora = Instant::now();
        let depois = agora + std::time::Duration::from_secs(3600);
        executar_com(&mut host, Some((agora, vec![n2])), depois);
        assert_eq!(
            host.erros,
            vec!["o pedido de TRS_ARMADURACONVERTER venceu; rode TRS_ARMADURACONVERTER de novo"]
        );
        assert_eq!(barras_do_conjunto(&host), 0, "pedido vencido não muda nada");
        executar_com(&mut host, Some((agora, vec![n2])), agora);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.infos.first().is_some_and(|l| l.starts_with(
                "TRS_ARMADURACONVERTER: 1 posição(ões) convertida(s), 1 conjunto(s), 1 barra(s)"
            )),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn executar_usa_a_selecao_guardada_pelo_comando_de_selecao() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        let n2 = barra_do_revit_da(&host, 2);
        if let Ok(mut guarda) = PENDENTE.lock() {
            *guarda = Some((Instant::now(), vec![n2]));
        }
        executar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras_do_conjunto(&host), 1, "só a N2 é convertida");
    }

    #[test]
    fn recusa_parcial_de_apagar_diz_quantas_ja_sairam() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        host.recusa_remocao_a_partir_de = Some(1);
        converter_selecao(&mut host, &[]);
        assert_eq!(
            host.erros,
            vec![
                "TRS_ARMADURACONVERTER: o desenho recusou apagar 2 barra(s) do Revit (camada travada?); nada mudou no registro; 1 barra(s) já saíram do desenho: desfaça (undo) para trazê-las de volta"
            ]
        );
        assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 0);
    }

    #[test]
    fn recusa_de_uma_barra_ja_e_erro() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        host.recusa_remocao_a_partir_de = Some(2);
        converter_selecao(&mut host, &[]);
        assert_eq!(
            host.erros,
            vec![
                "TRS_ARMADURACONVERTER: o desenho recusou apagar 1 barra(s) do Revit (camada travada?); nada mudou no registro; 2 barra(s) já saíram do desenho: desfaça (undo) para trazê-las de volta"
            ]
        );
        assert_eq!(barras_do_conjunto(&host), 0);
    }

    #[test]
    fn casas_zero_nao_corta_os_zeros_do_inteiro() {
        assert_eq!(casas_sem_zeros(300.0, 0), "300");
    }

    #[test]
    fn com_limite_no_tamanho_exato_nao_diz_e_mais() {
        let linhas: Vec<String> = (0..10).map(|i| format!("l{i}")).collect();
        assert_eq!(com_limite(linhas).len(), 10);
    }

    #[test]
    fn linhas_de_recusa_seguem_a_ordem_da_lista() {
        let recusadas = vec![(5, NaoConverte::Curva), (2, NaoConverte::SemEixo)];
        assert_eq!(
            linhas_de_recusa(&recusadas),
            vec![
                format!("N5 fica como barra do Revit: {}", NaoConverte::Curva),
                format!("N2 fica como barra do Revit: {}", NaoConverte::SemEixo),
            ]
        );
    }

    #[test]
    fn conjunto_de_uma_barra_sai_sem_peca_nem_quantidade() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        let n2 = barra_do_revit_da(&host, 2);
        converter_selecao(&mut host, &[n2]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).expect("registro");
        let conjunto = registro
            .conjuntos
            .iter()
            .find(|c| c.pos == 2)
            .expect("conjunto da N2");
        assert_eq!(conjunto.distribuicao.n, 1);
        let dados = dados_do_convertido(conjunto);
        let valor = |chave: &str| {
            dados
                .campos
                .iter()
                .find(|(k, _)| k == chave)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(
            valor(barra::ID_PECA),
            Some(CampoJanela::Texto(String::new()))
        );
        assert_eq!(
            valor(barra::ID_QUANTIDADE),
            Some(CampoJanela::Texto(String::new()))
        );
        assert_eq!(
            valor(barra::ID_ESPACAMENTO),
            Some(CampoJanela::Texto("15".to_owned()))
        );
    }

    #[test]
    fn conjunto_com_o_mesmo_n_nao_gera_mensagem_de_troca() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            !host
                .infos
                .iter()
                .any(|l| l.contains("passou a ser") || l.contains("têm outra dobra")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn mudanca_de_peso_relevante_e_relatada() {
        let mut lista = lista_de_teste();
        if let Some(p) = lista.posicoes.iter_mut().find(|p| p.pos == 1) {
            p.c_unt_cm = 301;
        }
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .contains(&"N1: comprimento de 301 para 300 cm (arredondamento)".to_owned()),
            "{:?}",
            host.infos
        );
        assert!(
            host.infos
                .iter()
                .any(|l| l.starts_with("peso total da lista: ")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn planejar_recusa_conjunto_com_barras_a_mais() {
        let lista = lista_de_teste();
        let registro = RegistroConjuntos::default();
        let Some(p1) = lista.posicoes.first() else {
            panic!("lista de teste sem N1");
        };
        let mut conjuntos = converter::converter_posicao(p1).expect("N1 converte");
        for c in &mut conjuntos {
            c.novo.distribuicao.n += 1;
        }
        let convertidas = vec![(p1, conjuntos)];
        let erro = planejar(&lista, &registro, &[], &convertidas, &[], 0)
            .err()
            .expect("planejar devia recusar");
        assert!(erro.starts_with("o nº de barras mudou de"), "{erro}");
    }

    #[test]
    fn marca_viva_basta_um_id_no_registro() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        let registro = ler_registro(&host).expect("registro");
        let id = registro.conjuntos.first().map(|c| c.id).expect("id");
        let mut marca = convertidos_dwg::ler_marcas(&host)
            .expect("marcas")
            .into_iter()
            .next()
            .expect("marca");
        marca.ids = vec![9999, id];
        assert_eq!(
            convertidos_dwg::marcas_vivas(std::slice::from_ref(&marca), &registro).len(),
            1
        );
        marca.ids = vec![9998, 9999];
        assert!(convertidos_dwg::marcas_vivas(std::slice::from_ref(&marca), &registro).is_empty());
    }

    #[test]
    fn janela_de_conjunto_que_saiu_do_registro_nao_volta() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        let antiga = DadosJanela {
            id: 999,
            campos: Vec::new(),
            alvo: Alvo::Ponto([0.0; 3]),
            referencia: None,
            ancora: None,
        };
        conjunto_janela::gravar(&mut host, &[antiga]).expect("gravar a janela antiga");
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let (dados, _) = conjunto_janela::ler_tolerante(&host).expect("janela");
        assert!(
            dados.iter().all(|d| d.id != 999),
            "{:?}",
            dados.iter().map(|d| d.id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn reimportar_o_ifc_do_revit_pula_os_ja_convertidos() {
        let caminho =
            std::env::temp_dir().join(format!("trsul_convertidos_{}.ifc", std::process::id()));
        std::fs::write(&caminho, IFC_REVIT_SINTETICO).expect("gravar o IFC");
        let mut host = FakeHost::default();
        crate::armaduras::executar_ifc_com_caminho(&mut host, &caminho);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let posicoes_antes = lista_gravada(&host).posicoes.len();
        host.infos.clear();
        crate::armaduras::executar_ifc_com_caminho(&mut host, &caminho);
        let _ = std::fs::remove_file(&caminho);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .iter()
                .any(|l| l.contains("já convertido(s) para o TRSul")),
            "{:?}",
            host.infos
        );
        assert_eq!(lista_gravada(&host).posicoes.len(), posicoes_antes);
    }

    /// Conjunto modelado de teste no plano x–z, `y` metros ao lado, com `n` barras a cada 10 cm.
    fn modelo(aco: Aco, receita: Receita, y: f64, n: u32) -> NovoConjunto {
        NovoConjunto {
            aco,
            bitola: Bitola::D8,
            uso: UsoDobra::Barra,
            receita,
            origem_m: [0.0, y, 0.0],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 0.0, 1.0],
            distribuicao: Distribuicao {
                inicio_cm: 0.0,
                passo_cm: if n > 1 { 10.0 } else { 0.0 },
                n,
            },
            cobrimento_cm: 0.0,
        }
    }

    /// Lista «do Revit» com as barras dos conjuntos dados: um N por barra diferente, um conjunto por item.
    fn lista_dos_modelos(modelos: Vec<NovoConjunto>) -> ListaDeFerros {
        let vazia = ListaDeFerros::default();
        let mut registro = RegistroConjuntos::default();
        for m in modelos {
            registro.inserir(&vazia, m).expect("inserir");
        }
        registro
            .compor(&vazia, PASSO_GRAUS.to_radians())
            .expect("compor")
    }

    fn ids_das_marcas(host: &FakeHost) -> Vec<Vec<u32>> {
        let marcas = convertidos_dwg::ler_marcas(host).expect("marcas");
        marcas.into_iter().map(|m| m.ids).collect()
    }

    #[test]
    fn marcas_tem_os_ids_de_cada_conjunto_e_ficam_na_conversao_seguinte() {
        // N1 com dois conjuntos (2 e 1 barras) e N2 com um.
        let lista = lista_dos_modelos(vec![
            modelo(Aco::CA50, Receita::reta(300.0), 0.0, 2),
            modelo(Aco::CA50, Receita::reta(300.0), 5.0, 1),
            modelo(Aco::CA50, Receita::reta(200.0), 9.0, 2),
        ]);
        let mut host = host_com(&lista);
        let n1 = barra_do_revit_da(&host, 1);
        converter_selecao(&mut host, &[n1]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(host.sujo);
        assert_eq!(ids_das_marcas(&host), vec![vec![1], vec![2]]);
        // O conjunto 1 é apagado: a conversão seguinte guarda a marca do 2 e tira a do 1.
        let mut registro = ler_registro(&host).expect("registro");
        registro.remover(1);
        gravar_registro(&mut host, &registro).expect("gravar");
        let n2 = barra_do_revit_da(&host, 2);
        converter_selecao(&mut host, &[n2]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(ids_das_marcas(&host), vec![vec![2], vec![3]]);
    }

    #[test]
    fn converter_guarda_a_janela_dos_outros_conjuntos_e_os_campos_do_u() {
        let mut registro = RegistroConjuntos::default();
        let lancado = modelo(Aco::CA50, Receita::reta(150.0), 20.0, 1);
        registro
            .inserir(&ListaDeFerros::default(), lancado)
            .expect("inserir");
        let mut lista = lista_dos_modelos(vec![modelo(
            Aco::CA60,
            Receita::u(30.0, 80.0, 40.0),
            0.0,
            3,
        )]);
        lista.posicoes.iter_mut().for_each(|p| p.pos = 2);
        let mut host = host_com(&lista);
        gravar_registro(&mut host, &registro).expect("gravar");
        let da_barra = DadosJanela {
            id: 1,
            campos: Vec::new(),
            alvo: Alvo::Ponto([0.0; 3]),
            referencia: None,
            ancora: None,
        };
        conjunto_janela::gravar(&mut host, std::slice::from_ref(&da_barra)).expect("janela");
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let (dados, _) = conjunto_janela::ler_tolerante(&host).expect("janela");
        assert_eq!(dados.len(), 2);
        assert_eq!(dados.first(), Some(&da_barra));
        let campos = &dados.get(1).expect("convertido").campos;
        let valor = |chave: &str| campos.iter().find(|(k, _)| k == chave).map(|(_, v)| v);
        let cota = |chave: &str| match valor(chave) {
            Some(CampoJanela::Texto(t)) => t.replace(',', ".").parse::<f64>().unwrap_or(0.0),
            _ => 0.0,
        };
        assert_eq!(valor(barra::ID_FORMATO), Some(&CampoJanela::Indice(2)));
        assert_eq!(valor(barra::ID_ACO), Some(&CampoJanela::Indice(1)));
        let mut pernas = [cota(barra::ID_A), cota(barra::ID_C)];
        pernas.sort_by(f64::total_cmp);
        assert!((pernas[0] - 30.0).abs() < 0.02 && (pernas[1] - 40.0).abs() < 0.02);
        assert!((cota(barra::ID_B) - 80.0).abs() < 0.02);
    }

    #[test]
    fn mensagens_de_troca_de_n_e_aviso_do_ifc_com_o_n_atual() {
        // N1 já lançada (reta de 300). Do Revit: N2 igual a ela; N3 com 3 barras de 200 e 1 + 1 de 200,3.
        let mut registro = RegistroConjuntos::default();
        let lancado = modelo(Aco::CA50, Receita::reta(300.0), 20.0, 4);
        registro
            .inserir(&ListaDeFerros::default(), lancado)
            .expect("inserir");
        let mut lista = lista_dos_modelos(vec![
            modelo(Aco::CA50, Receita::reta(300.0), 0.0, 2),
            modelo(Aco::CA50, Receita::reta(200.0), 5.0, 3),
        ]);
        let outras = lista_dos_modelos(vec![
            modelo(Aco::CA50, Receita::reta(200.3), 7.0, 1),
            modelo(Aco::CA50, Receita::reta(200.3), 8.0, 1),
        ]);
        lista.posicoes.iter_mut().for_each(|p| p.pos += 1);
        let eixos = outras.posicoes.iter().flat_map(|p| p.eixos.clone());
        let n3 = lista.posicoes.last_mut().expect("N3");
        n3.eixos.extend(eixos);
        n3.conjuntos = vec![3, 1, 1];
        n3.quantidade = 5;
        let mut host = host_com(&lista);
        gravar_registro(&mut host, &registro).expect("gravar");
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        for linha in [
            "N2 passou a ser N1 (barra igual já lançada)",
            "N3: 2 barra(s) têm outra dobra e viraram N4",
        ] {
            assert!(host.infos.iter().any(|i| i == linha), "{:?}", host.infos);
        }
        // Outro IFC, sem nenhuma dessas barras: o aviso conta os 4 conjuntos e diz os N de agora.
        let vazia = ListaDeFerros::default();
        let avisos = convertidos_dwg::tirar_do_ifc(&host, vazia, Vec::new())
            .expect("tirar")
            .mensagens(false);
        assert_eq!(avisos.len(), 1);
        let aviso = avisos.first().expect("aviso");
        assert!(
            aviso.starts_with("aviso: 4 conjunto(s) convertido(s)")
                && aviso.contains("(N1, N3, N4)"),
            "{aviso}"
        );
    }

    #[test]
    fn avulsa_e_avisos_da_lista_ficam_e_a_avulsa_nao_e_citada() {
        let mut lista = lista_de_teste();
        lista
            .posicoes
            .iter_mut()
            .for_each(|p| p.avulsa = p.pos == 3);
        lista.avisos = vec!["aviso do IFC".to_owned()];
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(!host.infos.iter().any(|i| i.contains("fica como barra")));
        let gravada = lista_gravada(&host);
        assert_eq!(gravada.avisos, lista.avisos);
        assert_eq!(gravada.posicoes.len(), 1);
        assert!(gravada.posicoes.iter().all(|p| p.avulsa && p.pos == 3));
    }

    #[test]
    fn nada_convertido_diz_os_motivos_e_conta_as_barras_fora_da_lista() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        let eixo = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        criar_em_lotes(&mut host, vec![barra_3d(9, &eixo), barra_3d(9, &eixo)]);
        let selecao: Vec<Handle> = barras_do_revit(&host)
            .into_iter()
            .filter(|h| armadura_3d::pos_da_barra(&host, *h).is_some_and(|n| n >= 3))
            .collect();
        converter_selecao(&mut host, &selecao);
        assert_eq!(
            host.infos,
            vec![
                "N3 fica como barra do Revit: tem ajuste VAR.",
                "2 barra(s) de posição fora da lista"
            ]
        );
        assert_eq!(host.erros.len(), 1);
    }

    #[test]
    fn janela_ilegivel_nao_impede_a_conversao_e_avisa() {
        let mut host = host_com(&lista_de_teste());
        conjunto_janela::gravar(&mut host, &[]).expect("janela");
        let nome = host.xrecords.keys().find(|k| k.contains("JANELA")).cloned();
        let nome = nome.expect("XRecord da janela");
        host.xrecords.insert(nome, vec![XRecordEntry::int16(70, 9)]);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras_do_conjunto(&host), 3);
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("a janela de conjuntos não foi lida")),
            "{:?}",
            host.infos
        );
    }

    /// Importa `texto` como arquivo IFC; `caso` separa os arquivos temporários dos testes.
    fn importar_texto(host: &mut FakeHost, caso: &str, texto: &str) {
        let nome = format!("trsul_conv_{caso}_{}.ifc", std::process::id());
        let caminho = std::env::temp_dir().join(nome);
        std::fs::write(&caminho, texto).expect("gravar o IFC");
        armaduras::executar_ifc_com_caminho(host, &caminho);
        let _ = std::fs::remove_file(&caminho);
    }

    #[test]
    fn importar_com_marcas_ilegiveis_nao_grava_nada() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        host.xrecords.insert(
            convertidos_dwg::NOME_CONVERTIDOS.to_owned(),
            vec![XRecordEntry::int16(70, 9)],
        );
        importar_texto(&mut host, "ilegivel", IFC_REVIT_SINTETICO);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(host.erros.iter().all(|e| e.ends_with("; nada foi gravado")));
        assert_eq!(lista_gravada(&host), lista);
    }

    #[test]
    fn ifc_do_revit_todo_convertido_grava_a_lista_vazia_e_o_aco_nao_muda() {
        // O IFC sai do exportador; sem a propriedade «Posicao», o leitor o trata como o do Revit.
        let lista = lista_dos_modelos(vec![
            modelo(Aco::CA50, Receita::reta(300.0), 0.0, 2),
            modelo(Aco::CA60, Receita::u(30.0, 80.0, 30.0), 5.0, 4),
        ]);
        let mut origem = host_com(&lista);
        let nome = format!("trsul_conv_origem_{}.ifc", std::process::id());
        let caminho = std::env::temp_dir().join(nome);
        let versao = civil_bim::VersaoIfc::Ifc4;
        crate::bim::exportar_ifc_para_arquivo(&mut origem, &caminho, versao, "", false)
            .expect("exportar");
        let ifc = std::fs::read_to_string(&caminho).expect("ler");
        let _ = std::fs::remove_file(&caminho);
        let ifc = ifc.replace("'Posicao'", "'SemPosicao'");
        let mut host = FakeHost::default();
        importar_texto(&mut host, "todo", &ifc);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let completa = |h: &FakeHost| {
            let l = conjunto_dwg::ler_lista_completa(h, "sem lista").expect("lista completa");
            let n: Vec<(u32, u32)> = l.posicoes.iter().map(|p| (p.pos, p.quantidade)).collect();
            n
        };
        let antes = completa(&host);
        host.infos.clear();
        importar_texto(&mut host, "todo", &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(lista_gravada(&host).posicoes.is_empty());
        assert_eq!(completa(&host), antes);
        assert!(
            !host.infos.iter().any(|i| i.contains("não tem armaduras")),
            "{:?}",
            host.infos
        );
    }

    /// Exporta o IFC do TRSul (com N gravado) da lista do desenho `origem`.
    fn exportar_ifc_do_trsul(origem: &mut FakeHost) -> String {
        // Um nome por chamada: os testes rodam em paralelo.
        static VEZ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let vez = VEZ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nome = format!("trsul_conv_export_{}_{vez}.ifc", std::process::id());
        let caminho = std::env::temp_dir().join(nome);
        crate::bim::exportar_ifc_para_arquivo(
            origem,
            &caminho,
            civil_bim::VersaoIfc::Ifc4,
            "",
            false,
        )
        .expect("exportar");
        let ifc = std::fs::read_to_string(&caminho).expect("ler");
        let _ = std::fs::remove_file(&caminho);
        ifc
    }

    /// Lista com N1 (5 barras) e N2 (7 barras) da mesma barra, Reta de 300 cm Ø8: a conversão leva a N2 para a N1.
    fn lista_n1_e_n2_mesma_barra() -> ListaDeFerros {
        let mut lista = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(300.0), 0.0, 5)]);
        let mut segunda = lista.posicoes[0].clone();
        segunda.pos = 2;
        segunda.eixos = (0..7)
            .map(|i| {
                let y = 5.0 + 0.1 * f64::from(i);
                vec![[0.0, y, 0.0], [3.0, y, 0.0]]
            })
            .collect();
        segunda.quantidade = 7;
        segunda.conjuntos = vec![7];
        lista.posicoes.push(segunda);
        lista
    }

    fn total_de_barras_do_registro(host: &FakeHost) -> u32 {
        ler_registro(host)
            .expect("registro")
            .conjuntos
            .iter()
            .map(|c| c.distribuicao.n)
            .sum()
    }

    #[test]
    fn ifc_do_trsul_depois_de_converter_nao_dobra_o_aco() {
        let lista = lista_n1_e_n2_mesma_barra();
        let mut origem = host_com(&lista);
        let ifc = exportar_ifc_do_trsul(&mut origem);
        let mut host = FakeHost::default();
        importar_texto(&mut host, "b1", &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(total_de_barras_do_registro(&host), 12);
        host.infos.clear();
        importar_texto(&mut host, "b1", &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(total_de_barras_do_registro(&host), 12, "{:?}", host.infos);
        assert!(lista_gravada(&host).posicoes.is_empty());
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("Nada novo a importar")),
            "{:?}",
            host.infos
        );
        // Com N gravado, o aviso de quem casou «mudou no Revit» não sai, e o N que saiu não fica suspeito.
        assert!(
            !host
                .infos
                .iter()
                .any(|i| i.contains("confira se o aço não entrou em dobro")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn ifc_do_trsul_com_posicoes_novas_importa_so_as_novas() {
        let lista = lista_n1_e_n2_mesma_barra();
        let mut origem = host_com(&lista);
        let ifc = exportar_ifc_do_trsul(&mut origem);
        let mut host = FakeHost::default();
        importar_texto(&mut host, "b1_novas", &ifc);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        // Uma posição nova, com outra barra, junta-se ao IFC do TRSul: ela entra; as convertidas não.
        let nova = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(200.0), 9.0, 2)]);
        let mut novas = lista.clone();
        let mut extra = nova.posicoes[0].clone();
        extra.pos = 3;
        novas.posicoes = vec![extra];
        let mut origem2 = host_com(&novas);
        let ifc2 = exportar_ifc_do_trsul(&mut origem2);
        host.infos.clear();
        importar_texto(&mut host, "b1_novas", &ifc2);
        assert!(host.erros.is_empty(), "{:?} {:?}", host.erros, host.infos);
        // O N2 do Revit virou N1 na conversão: o piso é 1, e a posição nova sai como N2.
        assert_eq!(
            lista_gravada(&host)
                .posicoes
                .iter()
                .map(|p| p.pos)
                .collect::<Vec<_>>(),
            vec![2],
            "{:?}",
            host.infos
        );
        assert_eq!(total_de_barras_do_registro(&host), 12);
    }

    #[test]
    fn metros_e_kg_so_das_barras_convertidas_quando_o_n_ja_tem_barras() {
        // N1 lançada no TRSul com 100 barras de 3 m; do Revit, N2 com 3 barras iguais: entram no N1.
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(
                &ListaDeFerros::default(),
                modelo(Aco::CA50, Receita::reta(300.0), 20.0, 100),
            )
            .expect("inserir");
        let mut lista = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(300.0), 0.0, 3)]);
        lista.posicoes.iter_mut().for_each(|p| p.pos += 1);
        let mut host = host_com(&lista);
        gravar_registro(&mut host, &registro).expect("gravar");
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let kg = barra::decimal(9.0 * Bitola::D8.massa_nominal_kg_m(), 2);
        let esperado = format!(
            "TRS_ARMADURACONVERTER: 1 posição(ões) convertida(s), 1 conjunto(s), 3 barra(s), 9,00 m, {kg} kg"
        );
        assert_eq!(host.infos.first(), Some(&esperado), "{:?}", host.infos);
    }

    #[test]
    fn criacao_que_falha_no_meio_apaga_as_barras_ja_criadas() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        // A 3ª barra da conversão é recusada: as duas primeiras já estão no desenho.
        host.recusa_a_partir_de = Some(host.pedidas + 2);
        converter_selecao(&mut host, &[]);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].starts_with("TRS_ARMADURACONVERTER: o desenho recusou 2 de 3 barras"),
            "{:?}",
            host.erros
        );
        assert_eq!(barras_do_conjunto(&host), 0, "as criadas saem");
        assert_eq!(lista_gravada(&host).posicoes.len(), 3);
        assert!(ler_registro(&host).expect("registro").conjuntos.is_empty());
    }

    #[test]
    fn falha_nas_marcas_nao_grava_registro_nem_lista() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        // Primeira conversão (só N1): cria as marcas. Na segunda, as marcas não gravam.
        let n1 = barras_do_revit(&host)
            .into_iter()
            .find(|h| armadura_3d::pos_da_barra(&host, *h) == Some(1))
            .expect("barra da N1");
        converter_selecao(&mut host, &[n1]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro_antes = ler_registro(&host).expect("registro");
        let lista_antes = lista_gravada(&host);
        host.falha_update = Some(convertidos_dwg::NOME_CONVERTIDOS.to_owned());
        host.sujo = false;
        converter_selecao(&mut host, &[]);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].contains("não gravou as marcas de conversão"),
            "{:?}",
            host.erros
        );
        assert!(
            host.sujo,
            "as barras do Revit já saíram: o desenho fica sujo"
        );
        assert_eq!(ler_registro(&host).expect("registro"), registro_antes);
        assert_eq!(lista_gravada(&host), lista_antes);
    }

    #[test]
    fn saida_com_barras_do_revit_apagadas_marca_o_desenho() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        host.recusa_entidades = true;
        host.sujo = false;
        converter_selecao(&mut host, &[]);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(host.sujo, "as barras do Revit saíram: o desenho fica sujo");
    }

    #[test]
    fn cota_que_o_arredondamento_muda_sai_com_o_n_e_a_letra() {
        // Reta de 364,6 cm do eixo; o Revit lista 364 cm. A cota convertida arredondada é 365.
        let mut lista = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(364.6), 0.0, 1)]);
        if let Some(p) = lista.posicoes.first_mut() {
            p.c_unt_cm = 364;
            p.parametros_cm = vec![('A', 364)];
        }
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .contains(&"N1: cota A de 364 para 365 cm (arredondamento)".to_owned()),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn passou_a_ser_cita_todos_os_n_de_destino() {
        // N1 (Reta 300) e N3 (Reta 200) já lançados; N4 do Revit tem 2 barras de 300 e 3 de 200.
        let mut registro = RegistroConjuntos::default();
        let vazia = ListaDeFerros::default();
        registro
            .inserir(&vazia, modelo(Aco::CA50, Receita::reta(300.0), 20.0, 2))
            .expect("inserir");
        registro
            .inserir(&vazia, modelo(Aco::CA50, Receita::reta(100.0), 30.0, 1))
            .expect("inserir");
        registro
            .inserir(&vazia, modelo(Aco::CA50, Receita::reta(200.0), 40.0, 3))
            .expect("inserir");
        let mut lista = lista_dos_modelos(vec![
            modelo(Aco::CA50, Receita::reta(300.0), 0.0, 2),
            modelo(Aco::CA50, Receita::reta(200.0), 5.0, 3),
        ]);
        let mut n4 = lista.posicoes[0].clone();
        n4.pos = 4;
        n4.eixos.extend(lista.posicoes[1].eixos.clone());
        n4.conjuntos = vec![2, 3];
        n4.quantidade = 5;
        lista.posicoes = vec![n4];
        let mut host = host_com(&lista);
        gravar_registro(&mut host, &registro).expect("gravar");
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .contains(&"N4 passou a ser N1, N3 (barra igual já lançada)".to_owned()),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn parte_apagada_de_conjunto_convertido_avisa_e_nao_volta() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        // Um trecho do conjunto da N1 saiu do registro: a marca tem um id que não está mais lá, e ela continua viva.
        let mut marcas = convertidos_dwg::ler_marcas(&host).expect("marcas");
        if let Some(marca) = marcas.iter_mut().find(|m| m.pos == 1) {
            marca.ids.push(9999);
        }
        convertidos_dwg::gravar_marcas(&mut host, &marcas).expect("gravar");
        let msgs = convertidos_dwg::tirar_do_ifc(&host, lista.clone(), Vec::new())
            .expect("tirar")
            .mensagens(true);
        assert!(
            msgs.contains(
                &"aviso: parte de um conjunto convertido foi apagada (N1) e não volta; para a barra do Revit voltar, apague o conjunto inteiro"
                    .to_owned()
            ),
            "{msgs:?}"
        );
    }
    #[test]
    fn com_n_gravado_o_aviso_de_marca_que_nao_casou_nao_sai() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        let mut mudada = lista.clone();
        if let Some(p) = mudada.posicoes.iter_mut().find(|p| p.pos == 2) {
            p.eixos = vec![vec![[0.0, 5.01, 0.0], [2.0, 5.01, 0.0]]];
        }
        let tirados = convertidos_dwg::tirar_do_ifc(&host, mudada, Vec::new()).expect("tirar");
        let com_n = tirados.mensagens(true);
        assert!(
            !com_n.iter().any(|m| m.contains("não está(ão) igual(is)")),
            "{com_n:?}"
        );
        let sem_n = tirados.mensagens(false);
        assert!(
            sem_n.iter().any(|m| m.contains("não está(ão) igual(is)")),
            "{sem_n:?}"
        );
    }

    #[test]
    fn apaga_as_barras_de_todos_os_conjuntos_e_diz_quantas_ficaram() {
        let lista = lista_de_teste();
        // N1 (2 barras) e N2 (1 barra) convertem; mais uma posição, que a base recusa.
        let mut lista = lista;
        lista.posicoes.push(posicao(
            4,
            Bitola::D8,
            vec![vec![[0.0, 7.0, 0.0], [2.5, 7.0, 0.0]]],
            250,
        ));
        let mut host = host_com(&lista);
        host.recusa_a_partir_de = Some(host.pedidas + 4);
        converter_selecao(&mut host, &[]);
        assert_eq!(barras_do_conjunto(&host), 0, "saem as da N1 e a da N2");
        // Agora a base recusa também tirar as criadas: as 4 do Revit saem, as 3 criadas ficam.
        let mut host = host_com(&lista);
        host.recusa_a_partir_de = Some(host.pedidas + 4);
        host.recusa_remocao_a_partir_de = Some(4);
        converter_selecao(&mut host, &[]);
        assert_eq!(barras_do_conjunto(&host), 3);
        assert!(
            host.erros[0].contains("3 barra(s) ficaram no desenho sem conjunto"),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn falha_no_registro_deixa_a_lista_como_estava() {
        let lista = lista_de_teste();
        let mut host = host_com(&lista);
        gravar_registro(&mut host, &RegistroConjuntos::default()).expect("gravar");
        host.falha_update = Some(conjunto_dwg::NOME_CONJUNTOS.to_owned());
        converter_selecao(&mut host, &[]);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert_eq!(lista_gravada(&host), lista);
        // As marcas já gravadas são mortas: a reimportação não tira nada.
        let tirados =
            convertidos_dwg::tirar_do_ifc(&host, lista.clone(), Vec::new()).expect("tirar");
        assert_eq!((tirados.lista, tirados.casaram), (lista, 0));
    }

    #[test]
    fn recusa_parcial_de_apagar_marca_o_desenho() {
        let mut host = host_com(&lista_de_teste());
        host.recusa_remocao_a_partir_de = Some(1);
        host.sujo = false;
        converter_selecao(&mut host, &[]);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(host.sujo, "uma barra já saiu");
        // Se a base recusa todas, o desenho não mudou.
        let mut host = host_com(&lista_de_teste());
        host.falha_remocao = true;
        host.sujo = false;
        converter_selecao(&mut host, &[]);
        assert!(!host.sujo);
    }

    #[test]
    fn so_a_cota_que_mudou_e_no_maximo_dez_linhas() {
        // U de 30 × 200,6 × 40 que o Revit lista como 30 × 200 × 40: só a B tem linha.
        let mut lista = lista_dos_modelos(vec![modelo(
            Aco::CA50,
            Receita::u(30.0, 200.6, 40.0),
            0.0,
            2,
        )]);
        lista.posicoes[0].parametros_cm = vec![('A', 30), ('B', 200), ('C', 40)];
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        let cotas = |h: &FakeHost| -> Vec<String> {
            let de_cota = h.infos.iter().filter(|i| i.contains(": cota "));
            de_cota.cloned().collect()
        };
        assert_eq!(
            cotas(&host),
            vec!["N1: cota B de 200 para 201 cm (arredondamento)"]
        );
        // Doze posições com a cota trocada em 1 cm: dez linhas e «e mais 2».
        let mut lista = lista_dos_modelos(
            (0..12)
                .map(|i| {
                    let i = f64::from(i);
                    modelo(Aco::CA50, Receita::reta(300.0 + 10.0 * i), i, 1)
                })
                .collect(),
        );
        for p in &mut lista.posicoes {
            p.parametros_cm[0].1 -= 1;
        }
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert_eq!(cotas(&host).len(), 10);
        assert!(
            host.infos.contains(&"e mais 2".to_owned()),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn dois_conjuntos_no_mesmo_n_somam_as_barras() {
        let lista = lista_n1_e_n2_mesma_barra();
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert!(
            host.infos[0].contains("2 conjunto(s), 12 barra(s), 36,00 m, "),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn ifc_do_trsul_ja_convertido_diz_que_pulou_e_nao_fala_do_revit() {
        let lista = lista_n1_e_n2_mesma_barra();
        let ifc = exportar_ifc_do_trsul(&mut host_com(&lista));
        let mut host = FakeHost::default();
        importar_texto(&mut host, "b1_msg", &ifc);
        converter_selecao(&mut host, &[]);
        host.infos.clear();
        importar_texto(&mut host, "b1_msg", &ifc);
        let ja = "2 conjunto(s) do IFC já convertido(s) para o TRSul: não importado(s) de novo";
        assert!(host.infos.contains(&ja.to_owned()), "{:?}", host.infos);
        // Arquivo do TRSul só com outra barra: as marcas não casam, e isso não é «mudou no Revit».
        let outra = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(150.0), 60.0, 2)]);
        let ifc = exportar_ifc_do_trsul(&mut host_com(&outra));
        host.infos.clear();
        importar_texto(&mut host, "b1_msg", &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            !host
                .infos
                .iter()
                .any(|i| i.contains("mudaram ou saíram no Revit")),
            "{:?}",
            host.infos
        );
    }

    /// Edita a bitola (índice da janela) de um conjunto convertido.
    fn editar_bitola(host: &mut FakeHost, id: u32, indice: usize) {
        use ocs_plugin_api::dialog::DialogValue;
        let (janela, _) = conjunto_janela::ler_tolerante(host).expect("janela");
        let dados = janela.into_iter().find(|d| d.id == id).expect("dados");
        let mapa = dados
            .campos
            .iter()
            .map(|(chave, campo)| {
                let index = if chave == barra::ID_BITOLA {
                    Some(indice)
                } else {
                    None
                };
                let valor = match campo {
                    CampoJanela::Indice(i) => DialogValue::Choice {
                        index: index.unwrap_or(*i),
                        text: String::new(),
                    },
                    CampoJanela::Texto(t) => DialogValue::Text(t.clone()),
                };
                (chave.clone(), valor)
            })
            .collect();
        crate::conjunto_editar::editar(host, &dados, &mapa).expect("editar");
    }

    #[test]
    fn so_o_conjunto_editado_entra_de_novo_e_com_aviso() {
        // Um conjunto do Revit de passo irregular (5 + 4 + 1) e outro regular (7), todos na N1.
        let lista_b1 = || {
            let partes = [(0.0, 5), (5.0, 4), (8.0, 1), (20.0, 7)];
            let mut lista = lista_dos_modelos(
                partes
                    .iter()
                    .map(|(y, n)| modelo(Aco::CA50, Receita::reta(300.0), *y, *n))
                    .collect(),
            );
            lista.posicoes[0].conjuntos = vec![10, 7];
            lista
        };
        let mut host = host_com(&lista_b1());
        converter_selecao(&mut host, &[]);
        assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 4);
        let ifc = exportar_ifc_do_trsul(&mut host);
        let avisou = |h: &FakeHost| {
            let mut infos = h.infos.iter();
            infos.any(|i| i.contains("confira se o aço não entrou em dobro (N1)"))
        };
        let barras_da_lista =
            |h: &FakeHost| -> u32 { lista_gravada(h).posicoes.iter().map(|p| p.quantidade).sum() };
        // Editado um trecho, as outras 12 barras não dobram; as 5 do trecho entram, com o aviso.
        editar_bitola(&mut host, 1, 4);
        host.infos.clear();
        importar_texto(&mut host, "b1_trecho", &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras_da_lista(&host), 5, "{:?}", host.infos);
        assert!(avisou(&host), "{:?}", host.infos);
        // Editados todos: as 17 entram, com o aviso (antes da proposta, sem aviso nenhum).
        let mut host = host_com(&lista_b1());
        converter_selecao(&mut host, &[]);
        let ifc = exportar_ifc_do_trsul(&mut host);
        for id in 1..=4 {
            editar_bitola(&mut host, id, 4);
        }
        host.infos.clear();
        importar_texto(&mut host, "b1_todos", &ifc);
        assert!(avisou(&host), "{:?}", host.infos);
        // Um conjunto só, editado antes e depois de exportar: a versão do meio entra com o aviso.
        let lista = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(300.0), 0.0, 5)]);
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        editar_bitola(&mut host, 1, 4);
        let ifc = exportar_ifc_do_trsul(&mut host);
        editar_bitola(&mut host, 1, 5);
        host.infos.clear();
        importar_texto(&mut host, "b1_meio", &ifc);
        assert!(avisou(&host), "{:?}", host.infos);
    }

    #[test]
    fn nao_compara_a_cota_de_quem_mudou_de_n() {
        // N1 com 8 barras em L 100 × 50 e 3 em L 99 × 51: as 3 viram N2, e a cota da N1 não mudou.
        let mut lista = lista_dos_modelos(vec![
            modelo(Aco::CA50, Receita::l(100.0, 50.0), 0.0, 8),
            modelo(Aco::CA50, Receita::l(99.0, 51.0), 20.0, 3),
        ]);
        let outra = lista.posicoes.remove(1);
        let n1 = &mut lista.posicoes[0];
        n1.eixos.extend(outra.eixos);
        n1.conjuntos = vec![8, 3];
        n1.quantidade = 11;
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            !host.infos.iter().any(|i| i.contains(": cota ")),
            "{:?}",
            host.infos
        );
        // Letra que quer dizer outra medida no arquivo (longe de 1 cm) não é arredondamento.
        for (a, b) in [(50, 100), (102, 48)] {
            let l = Receita::l(100.0, 50.0);
            let mut lista = lista_dos_modelos(vec![modelo(Aco::CA50, l, 0.0, 8)]);
            lista.posicoes[0].parametros_cm = vec![('A', a), ('B', b)];
            let mut host = host_com(&lista);
            converter_selecao(&mut host, &[]);
            assert!(host.erros.is_empty(), "{:?}", host.erros);
            assert!(
                !host.infos.iter().any(|i| i.contains(": cota ")),
                "{:?}",
                host.infos
            );
        }
    }

    #[test]
    fn dois_conjuntos_iguais_no_mesmo_lugar_saem_os_dois_ou_so_um() {
        // Como os 3 pares do SFQ: dois conjuntos do Revit iguais no mesmo lugar (N1 e N2). Com os dois no desenho, o
        // IFC do TRSul não traz nenhum de volta; com um só, um sai e o outro entra, com o aviso.
        let par = || {
            lista_dos_modelos(vec![
                modelo(Aco::CA50, Receita::reta(300.0), 0.0, 5),
                modelo(Aco::CA50, Receita::reta(300.0), 0.0, 5),
            ])
        };
        let ifc = exportar_ifc_do_trsul(&mut host_com(&par()));
        let mut dois = host_com(&par());
        converter_selecao(&mut dois, &[]);
        assert!(dois.erros.is_empty(), "{:?}", dois.erros);
        assert_eq!(ler_registro(&dois).expect("registro").conjuntos.len(), 2);
        dois.infos.clear();
        importar_texto(&mut dois, "b1_par_dois", &ifc);
        assert!(dois.erros.is_empty(), "{:?}", dois.erros);
        assert_eq!(total_de_barras_do_registro(&dois), 10, "{:?}", dois.infos);
        assert!(lista_gravada(&dois).posicoes.is_empty(), "{:?}", dois.infos);
        assert!(
            !dois
                .infos
                .iter()
                .any(|i| i.contains("confira se o aço não entrou em dobro")),
            "{:?}",
            dois.infos
        );
        // Só um no desenho: o IFC traz os dois; um é igual ao do desenho e sai (o da frente, N1), o outro entra com o
        // aviso.
        let so_um = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(300.0), 0.0, 5)]);
        let mut um = host_com(&so_um);
        converter_selecao(&mut um, &[]);
        assert!(um.erros.is_empty(), "{:?}", um.erros);
        assert_eq!(ler_registro(&um).expect("registro").conjuntos.len(), 1);
        um.infos.clear();
        importar_texto(&mut um, "b1_par_um", &ifc);
        assert!(um.erros.is_empty(), "{:?}", um.erros);
        assert_eq!(
            lista_gravada(&um)
                .posicoes
                .iter()
                .map(|p| p.quantidade)
                .sum::<u32>(),
            5,
            "{:?}",
            um.infos
        );
        assert!(
            um.infos
                .iter()
                .any(|i| i.contains("confira se o aço não entrou em dobro (N1)")),
            "{:?}",
            um.infos
        );
    }

    /// Um conjunto de 5 barras (ou `n`) de Reta de 300 cm, CA-50, com a origem e a bitola dadas.
    fn reta_em(origem: [f64; 3], bitola: Bitola, n: u32) -> NovoConjunto {
        NovoConjunto {
            origem_m: origem,
            bitola,
            ..modelo(Aco::CA50, Receita::reta(300.0), 0.0, n)
        }
    }

    #[test]
    fn conjunto_igual_lancado_sem_marca_sai_do_ifc_do_trsul() {
        // Um conjunto lançado à mão (sem marca de conversão), na N2, igual ao do IFC do TRSul, que traz a N1: o da
        // N1 não entra de novo, e a mensagem diz quantos já estão iguais no desenho.
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), reta_em([0.0; 3], Bitola::D8, 5))
            .expect("inserir");
        registro.conjuntos[0].pos = 2;
        registro.maior_pos = 2;
        let ifc = exportar_ifc_do_trsul(&mut host_com(&lista_dos_modelos(vec![reta_em(
            [0.0; 3],
            Bitola::D8,
            5,
        )])));
        let mut host = host_com(&ListaDeFerros::default());
        gravar_registro(&mut host, &registro).expect("gravar");
        host.infos.clear();
        importar_texto(&mut host, "sem_marca", &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(lista_gravada(&host).posicoes.is_empty(), "{:?}", host.infos);
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("1 conjunto(s) do arquivo já estão iguais no desenho")),
            "{:?}",
            host.infos
        );
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("Nada novo a importar")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn no_lugar_nao_avisa_com_caixa_que_so_se_toca_em_dois_eixos() {
        // Convertido na N1 (Reta de 300 cm em y = 0). O IFC do TRSul traz a N1 com outra barra (200 cm em y = 5): as
        // caixas se tocam em x e z, mas não em y. Não é o mesmo lugar: a barra entra e não há aviso.
        let lista = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(300.0), 0.0, 5)]);
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let outra = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(200.0), 5.0, 2)]);
        let ifc = exportar_ifc_do_trsul(&mut host_com(&outra));
        host.infos.clear();
        importar_texto(&mut host, "no_lugar_eixo", &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(lista_gravada(&host).posicoes.len(), 1, "{:?}", host.infos);
        assert!(
            !host
                .infos
                .iter()
                .any(|i| i.contains("confira se o aço não entrou em dobro")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn no_lugar_de_outro_n_so_vale_com_mesma_bitola_e_caixa_dentro() {
        // Convertido na N1 (Reta de 300 cm, Ø8, de x = 0 a 3 m). O IFC traz a N2 de outras três maneiras, e nenhuma é
        // trecho do convertido: Ø10 no mesmo lugar (outra bitola), CA-60 no mesmo lugar (outro aço), e Ø8 só encostando
        // na ponta (caixa que se toca, mas não está dentro). Nenhuma tem aviso.
        let lista = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(300.0), 0.0, 5)]);
        for (teste, aco, origem, bitola) in [
            ("mesmo_lugar_outra_bitola", Aco::CA50, [0.0; 3], Bitola::D10),
            ("mesmo_lugar_outro_aco", Aco::CA60, [0.0; 3], Bitola::D8),
            ("encosta_na_ponta", Aco::CA50, [2.5, 0.0, 0.0], Bitola::D8),
        ] {
            let mut outra = lista_dos_modelos(vec![NovoConjunto {
                aco,
                ..reta_em(origem, bitola, 5)
            }]);
            outra.posicoes[0].pos = 2;
            let ifc = exportar_ifc_do_trsul(&mut host_com(&outra));
            let mut host = host_com(&lista);
            converter_selecao(&mut host, &[]);
            assert!(host.erros.is_empty(), "{teste}: {:?}", host.erros);
            host.infos.clear();
            importar_texto(&mut host, teste, &ifc);
            assert!(host.erros.is_empty(), "{teste}: {:?}", host.erros);
            assert!(
                !host
                    .infos
                    .iter()
                    .any(|i| i.contains("confira se o aço não entrou em dobro")),
                "{teste}: {:?}",
                host.infos
            );
        }
    }
    /// A reimportação avisou que o aço pode ter dobrado, citando o texto dado (o N).
    fn avisou_dobra(host: &FakeHost, ns: &str) -> bool {
        let aviso = format!("confira se o aço não entrou em dobro {ns}");
        host.infos.iter().any(|i| i.contains(&aviso))
    }

    #[test]
    fn trecho_antigo_avisa_mesmo_com_o_comprimento_do_revit_a_1_cm() {
        // O Revit diz 301 cm para a barra de 300 (arredondamento): a marca guarda 301, e o trecho do IFC do TRSul sai
        // com 300. Editados os dois trechos, a versão antiga deles entra, com o aviso.
        let mut lista = lista_dos_modelos(vec![
            modelo(Aco::CA50, Receita::reta(300.0), 0.0, 5),
            modelo(Aco::CA50, Receita::reta(300.0), 5.0, 4),
        ]);
        lista.posicoes[0].conjuntos = vec![9];
        lista.posicoes[0].c_unt_cm = 301;
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 2);
        let ifc = exportar_ifc_do_trsul(&mut host);
        // Os dois saem do lugar da N1: um muda de bitola, e o outro é apagado; sobra só a marca para reconhecer o trecho.
        editar_bitola(&mut host, 1, 4);
        let mut registro = ler_registro(&host).expect("registro");
        registro.remover(2);
        registro.conjuntos[0].pos = 2;
        gravar_registro(&mut host, &registro).expect("gravar");
        host.infos.clear();
        importar_texto(&mut host, "trecho_1_cm", &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(avisou_dobra(&host, "(N1)"), "{:?}", host.infos);
    }

    #[test]
    fn aviso_olha_todos_os_conjuntos_da_posicao() {
        // N1 convertida (5 barras em y = 0), depois Ø12,5. O arquivo traz na N1 um conjunto longe (y = 20) e, em segundo,
        // 4 barras no lugar do convertido: o aviso sai pelo segundo.
        let lista = lista_dos_modelos(vec![modelo(Aco::CA50, Receita::reta(300.0), 0.0, 5)]);
        let mut host = host_com(&lista);
        converter_selecao(&mut host, &[]);
        editar_bitola(&mut host, 1, 4);
        let arquivo = |ys: &[f64]| {
            let modelos = ys
                .iter()
                .map(|y| modelo(Aco::CA50, Receita::reta(300.0), *y, 4));
            exportar_ifc_do_trsul(&mut host_com(&lista_dos_modelos(modelos.collect())))
        };
        host.infos.clear();
        importar_texto(&mut host, "segundo_no_lugar", &arquivo(&[20.0, 0.0]));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(avisou_dobra(&host, "(N1)"), "{:?}", host.infos);
        host.infos.clear();
        importar_texto(&mut host, "nenhum_no_lugar", &arquivo(&[20.0, 30.0]));
        assert!(!avisou_dobra(&host, ""), "{:?}", host.infos);
    }

    #[test]
    fn marca_que_casou_gasta_todos_os_trechos_dela() {
        // Conjunto do Revit irregular (5 + 4 + 1) na N1, convertido em três trechos. O arquivo de antes traz na N1 esse
        // conjunto e outro, novo, de 7 barras; e na N2 um conjunto de 4 igual ao 2º trecho. A marca tira o irregular; o
        // da N2 é outra barra, e entra.
        let reta = |y: f64, n: u32| modelo(Aco::CA50, Receita::reta(300.0), y, n);
        let mut irregular = lista_dos_modelos(vec![reta(0.0, 5), reta(5.0, 4), reta(8.0, 1)]);
        irregular.posicoes[0].conjuntos = vec![10];
        let mut host = host_com(&irregular);
        converter_selecao(&mut host, &[]);
        assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 3);
        let mut arquivo = irregular.clone();
        let mut novo = lista_dos_modelos(vec![reta(20.0, 7)]).posicoes.remove(0);
        let n1 = &mut arquivo.posicoes[0];
        n1.eixos.append(&mut novo.eixos);
        n1.quantidade = 17;
        n1.conjuntos = vec![10, 7];
        let mut igual = lista_dos_modelos(vec![reta(5.0, 4)]).posicoes.remove(0);
        igual.pos = 2;
        igual.formato = "Outro".to_owned();
        arquivo.posicoes.push(igual);
        let ifc = exportar_ifc_do_trsul(&mut host_com(&arquivo));
        host.infos.clear();
        importar_texto(&mut host, "marca_gasta", &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let quantas: Vec<u32> = lista_gravada(&host)
            .posicoes
            .iter()
            .map(|p| p.quantidade)
            .collect();
        assert_eq!(quantas, vec![7, 4], "{:?}", host.infos);
    }
    #[test]
    fn conjunto_igual_de_outro_n_no_mesmo_lugar_fica_na_lista() {
        // N1 e N2 com a mesma barra no mesmo lugar. Só a N1 convertida, e nada mais muda: o IFC do TRSul exportado e
        // reimportado deixa a N2 na lista. A N1 já saiu do arquivo pela conta de N, e nem a marca nem o conjunto dela
        // tiram também a N2.
        let mut lista = lista_n1_e_n2_mesma_barra();
        lista.posicoes[1].eixos = lista.posicoes[0].eixos.clone();
        lista.posicoes[1].quantidade = lista.posicoes[0].quantidade;
        lista.posicoes[1].conjuntos = lista.posicoes[0].conjuntos.clone();
        // A N3, em outro lugar, faz a reimportação gravar a lista (só com lançadas, ela não grava nada).
        let longe = modelo(Aco::CA50, Receita::reta(200.0), 30.0, 3);
        let mut n3 = lista_dos_modelos(vec![longe]).posicoes.remove(0);
        n3.pos = 3;
        lista.posicoes.push(n3);
        let mut com_marca = host_com(&lista);
        let n1 = barra_do_revit_da(&com_marca, 1);
        converter_selecao(&mut com_marca, &[n1]);
        assert!(com_marca.erros.is_empty(), "{:?}", com_marca.erros);
        // O mesmo desenho com a N1 lançada pelo `TRS_BARRA`, sem marca.
        let mut sem_marca = host_com(&lista_gravada(&com_marca));
        gravar_registro(&mut sem_marca, &ler_registro(&com_marca).expect("registro"))
            .expect("gravar");
        for (caso, mut host) in [
            ("igual_com_marca", com_marca),
            ("igual_sem_marca", sem_marca),
        ] {
            let ifc = exportar_ifc_do_trsul(&mut host);
            host.infos.clear();
            importar_texto(&mut host, caso, &ifc);
            assert!(host.erros.is_empty(), "{caso}: {:?}", host.erros);
            let depois = lista_gravada(&host);
            let quantas: Vec<u32> = depois.posicoes.iter().map(|p| p.quantidade).collect();
            assert_eq!(quantas, vec![5, 3], "{caso}: {:?}", host.infos);
        }
    }
}

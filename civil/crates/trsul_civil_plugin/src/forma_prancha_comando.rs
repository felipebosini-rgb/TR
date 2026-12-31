//! `TRS_FORMAPRANCHA`, `TRS_FORMAPRANCHAREFAZER` e `TRS_FORMAPRANCHAAPAGAR` (Parte 2C3): os comandos, o clique no
//! sólido e nos dois pontos do corte, e os passos internos. As janelas e as regras puras estão em
//! `forma_prancha_janela`; o desenho, em `forma_prancha_desenho`.
//!
//! Encadeamento: uma janela ou um clique guarda a resposta com a hora e pede o próximo passo por `Dispatch`. Um
//! passo interno só chama outro passo direto quando não precisa de resposta de janela. Os passos vencem em
//! `VALIDADE_PEDIDO` (`projeto::vencido`). Interno digitado à mão: «X é interno; use Y».
//!
//! Ordem: o rascunho fica só na memória até o `TRS_FORMAPRANCHA_EXECUTAR`. Cancelar qualquer janela não muda o
//! desenho. Escolha de refazer com nome: a janela de edição já leva a peça para a posição de agora (`trazer_para_agora`)
//! e mostra os avisos ali.

use std::sync::Mutex;
use std::time::Instant;

use aco_lista::forma_vista::{PecaForma, Referencial};
use civil_base::tol;
use ocs_plugin_api::host::{
    CommandStep, EntityType, Handle, HostApi, InteractiveCommand, PreviewWire, TableOperation,
};

use crate::armadura_corte_comando::aba_ativa;
use crate::concreto_registro;
use crate::csv_saida::caminho_do_desenho;
use crate::forma_prancha_desenho::{
    Feito, PedidoForma, apagar, executar, forma_da_peca, olhar_dot, refazer, sugestao,
    trazer_para_agora,
};
use crate::forma_prancha_janela::{
    ACAO_CONTINUAR, CamposJanela, CamposSelo, Geometria, JanelaApagar, JanelaDesenho,
    JanelaRefazer, JanelaSelo, OpcaoDeCorte, OrigemDoCorte, PedidoDeCorte, Rascunho, TODAS,
    aplicar_selo, atribuir_letras, campos_de_rascunho, campos_selo_de_rascunho, coincide,
    corte_horizontal, corte_vertical, inverter, lista_da_edicao, numero_do_texto, opcoes_sugeridas,
    prancha_do_rascunho, texto_da_peca, textos_da_lista,
};
use crate::forma_prancha_registro::{ler_registro_forma, obra_padrao};
use crate::forma_registro;
use crate::projeto::vencido;

/// Comando do usuário: desenha uma prancha de fôrma da peça clicada (ou selecionada).
pub(crate) const COMANDO: &str = "TRS_FORMAPRANCHA";
/// Passo interno: o clique no sólido, com a hora.
pub(crate) const COMANDO_ALVO: &str = "TRS_FORMAPRANCHA_ALVO";
/// Passo interno: a resposta de uma janela de desenho (ou a volta de um clique de corte).
pub(crate) const COMANDO_JANELA: &str = "TRS_FORMAPRANCHA_JANELA";
/// Passo interno: começa os cliques de um corte vertical.
pub(crate) const COMANDO_CORTE: &str = "TRS_FORMAPRANCHA_CORTE";
/// Passo interno: abre a janela de notas, cartela e selo.
pub(crate) const COMANDO_SELO: &str = "TRS_FORMAPRANCHA_SELO";
/// Passo interno: a resposta da janela de selo; desenha.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_FORMAPRANCHA_EXECUTAR";
/// Comando do usuário: refaz uma prancha, ou todas.
pub(crate) const COMANDO_REFAZER: &str = "TRS_FORMAPRANCHAREFAZER";
/// Passo interno: janela de edição da prancha escolhida.
pub(crate) const COMANDO_REFAZER_JANELA: &str = "TRS_FORMAPRANCHAREFAZER_JANELA";
/// Passo interno: refaz «Todas» com a escolha guardada.
pub(crate) const COMANDO_REFAZER_EXECUTAR: &str = "TRS_FORMAPRANCHAREFAZER_EXECUTAR";
/// Comando do usuário: apaga uma prancha de fôrma.
pub(crate) const COMANDO_APAGAR: &str = "TRS_FORMAPRANCHAAPAGAR";
/// Passo interno: apaga a prancha escolhida.
pub(crate) const COMANDO_APAGAR_EXECUTAR: &str = "TRS_FORMAPRANCHAAPAGAR_EXECUTAR";

const PROMPT_SOLIDO: &str = "TRS_FORMAPRANCHA: clique no sólido de concreto";
// Esc não volta à janela: a API só avisa o plugin pelo descarte do comando. Por isso o texto diz o que ele faz.
const PROMPT_PRIMEIRO: &str = "1º ponto do corte (Enter volta à janela; Esc desiste da prancha)";
const PROMPT_SEGUNDO: &str = "2º ponto (o corte olha para a esquerda de quem vai do 1º ao 2º; Enter volta à janela; Esc desiste da prancha)";

/// Clique no sólido, com a hora.
static ALVO: Mutex<Option<(Instant, Handle)>> = Mutex::new(None);
/// Rascunho entre a janela de notas e o desenho, e entre o clique do corte e a janela.
static RASCUNHO: Mutex<Option<(Instant, Rascunho)>> = Mutex::new(None);
/// Resposta da janela de desenho, ou o corte clicado, para o passo `TRS_FORMAPRANCHA_JANELA`.
static RESPOSTA_JANELA: Mutex<Option<(Instant, RespostaJanela)>> = Mutex::new(None);
/// Pedido de corte vertical, entre a janela e os cliques.
static PEDIDO_CORTE: Mutex<Option<(Instant, (Rascunho, CamposJanela))>> = Mutex::new(None);
/// Resposta da janela de notas e selo, para o desenho.
static RESPOSTA_SELO: Mutex<Option<(Instant, (Rascunho, CamposSelo))>> = Mutex::new(None);
/// Escolha da janela de refazer: nome (ou «Todas») e o PDF.
static ESCOLHA: Mutex<Option<(Instant, (String, bool))>> = Mutex::new(None);
/// Prancha escolhida para apagar.
static APAGAR: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// O que a janela de desenho devolveu, com o corte pedido (se houver).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RespostaJanela {
    pub rascunho: Rascunho,
    pub campos: CamposJanela,
    /// Erro da janela (a resposta não serve): a janela reabre com os campos e a mensagem.
    pub erro: Option<String>,
    pub corte: Option<PedidoDeCorte>,
}

/// Estado de um passo guardado: ausente, vencido, ou válido.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Guardado<T> {
    Ausente,
    Venceu,
    Vale(T),
}

/// Confere um passo guardado com a hora de agora. Função pura.
pub(crate) fn conferir<T>(guardado: Option<(Instant, T)>, agora: Instant) -> Guardado<T> {
    match guardado {
        None => Guardado::Ausente,
        Some((desde, valor)) => {
            if vencido(desde, agora) {
                Guardado::Venceu
            } else {
                Guardado::Vale(valor)
            }
        }
    }
}

fn tomar<T>(slot: &Mutex<Option<(Instant, T)>>) -> Option<(Instant, T)> {
    slot.lock().ok().and_then(|mut g| g.take())
}

fn guardar<T>(slot: &Mutex<Option<(Instant, T)>>, valor: T) {
    if let Ok(mut g) = slot.lock() {
        *g = Some((Instant::now(), valor));
    }
}

/// Retira o passo guardado, ou dá a mensagem: interno digitado à mão, ou venceu.
fn retirar<T>(
    host: &mut dyn HostApi,
    slot: &Mutex<Option<(Instant, T)>>,
    interno: &str,
    usar: &str,
) -> Option<T> {
    match conferir(tomar(slot), Instant::now()) {
        Guardado::Ausente => {
            host.push_error(&format!("{interno} é interno; use {usar}"));
            None
        }
        Guardado::Venceu => {
            host.push_error(&format!("{usar}: o pedido venceu; rode {usar} de novo"));
            None
        }
        Guardado::Vale(valor) => Some(valor),
    }
}

/// Esvazia um passo guardado.
fn esvaziar<T>(slot: &Mutex<Option<(Instant, T)>>) {
    if let Ok(mut g) = slot.lock() {
        *g = None;
    }
}

/// Limpa os passos guardados: cada comando começa do zero, sem restos de um pedido anterior.
fn limpar_passos() {
    esvaziar(&ALVO);
    esvaziar(&RASCUNHO);
    esvaziar(&RESPOSTA_JANELA);
    esvaziar(&PEDIDO_CORTE);
    esvaziar(&RESPOSTA_SELO);
    esvaziar(&ESCOLHA);
    esvaziar(&APAGAR);
}

/// Guarda a resposta da janela de desenho (ou o corte clicado) para `TRS_FORMAPRANCHA_JANELA`.
pub(crate) fn guardar_resposta_janela(
    rascunho: Rascunho,
    campos: CamposJanela,
    erro: Option<String>,
    corte: Option<PedidoDeCorte>,
) {
    guardar(
        &RESPOSTA_JANELA,
        RespostaJanela {
            rascunho,
            campos,
            erro,
            corte,
        },
    );
}

/// Guarda o pedido de corte vertical para `TRS_FORMAPRANCHA_CORTE`.
pub(crate) fn guardar_pedido_corte(rascunho: Rascunho, campos: CamposJanela) {
    guardar(&PEDIDO_CORTE, (rascunho, campos));
}

/// Guarda o rascunho para `TRS_FORMAPRANCHA_SELO`.
pub(crate) fn guardar_rascunho(rascunho: Rascunho) {
    guardar(&RASCUNHO, rascunho);
}

/// Guarda a resposta da janela de selo para `TRS_FORMAPRANCHA_EXECUTAR`.
pub(crate) fn guardar_resposta_selo(rascunho: Rascunho, campos: CamposSelo) {
    guardar(&RESPOSTA_SELO, (rascunho, campos));
}

/// Guarda a escolha da janela de refazer.
pub(crate) fn guardar_escolha(nome: String, pdf: bool) {
    guardar(&ESCOLHA, (nome, pdf));
}

/// Guarda a prancha escolhida para apagar.
pub(crate) fn guardar_apagar(nome: String) {
    guardar(&APAGAR, nome);
}

fn pdf_padrao(host: &dyn HostApi) -> bool {
    caminho_do_desenho(host).is_some()
}

/// Mostra os avisos de um rascunho uma única vez, e os esvazia.
fn sair_avisos(host: &mut dyn HostApi, avisos: &mut Vec<String>) {
    for aviso in avisos.drain(..) {
        host.push_info(&format!("aviso: {aviso}"));
    }
}

/// Referencial dos textos, das sugestões e do alinhamento dos cortes de uma prancha com a frente `frente` (o olhar da
/// frontal, que anda com a peça e é a do desenho). Peça simétrica troca de frente quando gira: com a de hoje, os cortes
/// gravados sairiam «invertido» sem ninguém os inverter. Se `frente` já não é paralela a um eixo horizontal da peça (ela
/// mudou de forma), vale o referencial da peça.
fn referencial_da_prancha(pc: &PecaForma, frente: [f64; 2]) -> Referencial {
    let da_peca = pc.referencial();
    match Referencial::com_frente(frente) {
        Ok(r)
            if [da_peca.e0, da_peca.e1]
                .iter()
                .any(|e| (r.e1[0] * e[1] - r.e1[1] * e[0]).abs() <= tol::ANGULO_FORMA) =>
        {
            r
        }
        _ => da_peca,
    }
}

/// Geometria da peça para os cortes e os textos: vértices no desenho e os eixos horizontais `e0` e `e1` da prancha.
fn geometria(host: &mut dyn HostApi, alvo: Handle, frente: [f64; 2]) -> Result<Geometria, String> {
    let pronta = forma_registro::garantir(host, alvo)?;
    let r = referencial_da_prancha(&pronta.peca, frente);
    Ok(Geometria {
        vertices: pronta.forma.malha.vertices.clone(),
        eixos: [r.e0, r.e1],
    })
}

/// Prancha nova para o sólido `alvo`: a sugestão de cortes (todos na lista, os sugeridos marcados), a obra padrão e o
/// PDF. NÃO grava nada.
fn rascunho_novo(host: &mut dyn HostApi, alvo: Handle) -> Result<Rascunho, String> {
    let prancha = sugestao(host, alvo)?;
    let pronta = forma_registro::garantir(host, alvo)?;
    let r = referencial_da_prancha(&pronta.peca, prancha.frente);
    let mut cortes = opcoes_sugeridas(&pronta.peca, &r);
    atribuir_letras(&mut cortes);
    let (obra, avisos) = obra_padrao(host);
    Ok(Rascunho {
        alvo,
        prancha,
        obra,
        editando: None,
        cortes,
        pdf: pdf_padrao(host),
        avisos,
    })
}

/// Rascunho da edição de uma prancha gravada: a peça vai para a posição de agora antes (`trazer_para_agora`), os cortes
/// gravados vêm marcados, e as sugestões que não coincidem com eles vêm desmarcadas.
fn rascunho_da_gravada(host: &mut dyn HostApi, nome: &str) -> Result<Rascunho, String> {
    let registro = ler_registro_forma(host)?;
    let gravada = registro
        .pranchas
        .iter()
        .find(|p| p.nome.eq_ignore_ascii_case(nome))
        .cloned()
        .ok_or_else(|| format!("a prancha {nome} não existe"))?;
    let (alvo, pronta) = forma_da_peca(host, &gravada.concreto)?;
    let nome_gravado = gravada.nome.clone();
    let mut prancha = gravada;
    let movimentada = trazer_para_agora(&pronta.peca, &mut prancha);
    for informe in &movimentada.informes {
        host.push_info(&format!("{COMANDO_REFAZER}: {informe}"));
    }
    let gravados: Vec<OpcaoDeCorte> = prancha
        .cortes
        .iter()
        .map(|c| OpcaoDeCorte {
            letra: Some(c.letra.clone()),
            olhar: c.olhar,
            plano: c.plano,
            origem: OrigemDoCorte::Gravado,
            marcado: true,
        })
        .collect();
    let r = referencial_da_prancha(&pronta.peca, prancha.frente);
    let mut cortes = lista_da_edicao(gravados, opcoes_sugeridas(&pronta.peca, &r));
    atribuir_letras(&mut cortes);
    Ok(Rascunho {
        alvo,
        prancha,
        obra: registro.obra.clone(),
        editando: Some(nome_gravado),
        cortes,
        pdf: pdf_padrao(host),
        avisos: movimentada.avisos,
    })
}

/// Janela de desenho com o rascunho. `campos` (se houver) são os da resposta anterior, com os textos crus.
fn abrir_janela(
    host: &mut dyn HostApi,
    rascunho: Rascunho,
    campos: Option<CamposJanela>,
    erro: Option<String>,
) {
    let comando = rascunho.comando();
    let geo = match geometria(host, rascunho.alvo, rascunho.prancha.frente) {
        Ok(g) => g,
        Err(motivo) => return host.push_error(&format!("{comando}: {motivo}")),
    };
    let peca = match concreto_registro::ler(host, &rascunho.prancha.concreto) {
        Ok(Some(reg)) => texto_da_peca(
            &rascunho.prancha.concreto,
            reg.volume_m3,
            reg.areas.forma_m2(),
        ),
        Ok(None) => format!(
            "Peça sem registro de concreto: rode TRS_CONCRETO nela ({})",
            rascunho.prancha.concreto
        ),
        Err(motivo) => return host.push_error(&format!("{comando}: {motivo}")),
    };
    let editando = rascunho.editando.clone();
    let nomes: Vec<String> = ler_registro_forma(host)
        .map(|reg| {
            reg.pranchas
                .iter()
                .map(|p| p.nome.clone())
                .filter(|n| editando.as_ref() != Some(n))
                .collect()
        })
        .unwrap_or_default();
    let textos = textos_da_lista(&rascunho.cortes, &geo);
    let campos = match campos {
        Some(c) => c,
        None => campos_de_rascunho(&rascunho),
    };
    host.start_interactive(Box::new(JanelaDesenho {
        rascunho,
        campos,
        textos,
        peca,
        nomes,
        erro,
    }));
}

/// Janela de notas, cartela e selo.
fn abrir_selo(
    host: &mut dyn HostApi,
    rascunho: Rascunho,
    campos: Option<CamposSelo>,
    erro: Option<String>,
) {
    let campos = match campos {
        Some(c) => c,
        None => campos_selo_de_rascunho(&rascunho),
    };
    host.start_interactive(Box::new(JanelaSelo {
        rascunho,
        campos,
        erro,
    }));
}

/// Acrescenta um corte pelo pedido. Valida antes de mudar: erro deixa a lista como estava. Corte igual a um da lista
/// marca o que já existe e avisa; o clique no sentido contrário também vira o olhar dele. Devolve os avisos e informes para o usuário.
fn acrescentar(
    host: &mut dyn HostApi,
    rascunho: &mut Rascunho,
    campos: &mut CamposJanela,
    pedido: &PedidoDeCorte,
) -> Result<Vec<String>, String> {
    let geo = geometria(host, rascunho.alvo, rascunho.prancha.frente)?;
    let mut mensagens: Vec<String> = Vec::new();
    let (olhar, plano) = match pedido {
        PedidoDeCorte::Vertical { a, b } => {
            let calculado = corte_vertical(*a, *b, geo.eixos, &geo.vertices)?;
            if calculado.alinhado {
                mensagens.push("o corte foi alinhado à peça".to_owned());
            }
            (calculado.olhar, calculado.plano)
        }
        PedidoDeCorte::Horizontal { elevacao } => {
            let z = numero_do_texto(elevacao)?;
            let calculado = corte_horizontal(z, &geo.vertices)?;
            (calculado.olhar, calculado.plano)
        }
    };
    // `coincide` trata o corte e o seu inverso como o mesmo plano: se o que existe olha para o outro lado, ele vira o
    // olhar do clique (e fica com a letra dele). A elevação digitada não diz o lado: o horizontal que olha para cima fica.
    let diz_o_lado = matches!(pedido, PedidoDeCorte::Vertical { .. });
    let mut existia: Option<(usize, bool)> = None;
    if let Some(i) = rascunho
        .cortes
        .iter()
        .position(|c| coincide(c.olhar, c.plano, olhar, plano))
    {
        let contrario = diz_o_lado
            && rascunho
                .cortes
                .get(i)
                .is_some_and(|c| olhar_dot(c.olhar, olhar) < 0.0);
        if let Some(existente) = rascunho.cortes.get_mut(i) {
            if contrario {
                inverter(existente);
            }
            existente.marcado = true;
        }
        if !campos.cortes.contains(&i) {
            campos.cortes.push(i);
        }
        existia = Some((i, contrario));
    } else {
        let idx = rascunho.cortes.len();
        rascunho.cortes.push(OpcaoDeCorte {
            letra: None,
            olhar,
            plano,
            origem: OrigemDoCorte::Acrescentado,
            marcado: true,
        });
        campos.cortes.push(idx);
    }
    atribuir_letras(&mut rascunho.cortes);
    match existia {
        Some((i, true)) => {
            let letra = rascunho
                .cortes
                .get(i)
                .and_then(|c| c.letra.clone())
                .unwrap_or_default();
            mensagens.push(format!(
                "o corte {letra}-{letra} já existia; o olhar foi invertido"
            ));
        }
        Some((_, false)) => {
            mensagens.push("esse corte já está na lista; marquei o que existe".to_owned());
        }
        None => {}
    }
    Ok(mensagens)
}

/// `TRS_FORMAPRANCHA`: com um só sólido selecionado, usa ele; senão (nada, vários, ou o que não é sólido) pede o clique
/// no sólido de concreto.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    limpar_passos();
    let selecao = host.selection();
    if let [unico] = selecao.as_slice() {
        let alvo = *unico;
        if matches!(
            host.document().get_entity(alvo),
            Some(EntityType::Solid3D(_))
        ) {
            return usar_alvo(host, alvo);
        }
    }
    host.start_interactive(Box::new(PegarSolidoForma));
}

fn usar_alvo(host: &mut dyn HostApi, alvo: Handle) {
    match rascunho_novo(host, alvo) {
        Ok(mut rascunho) => {
            sair_avisos(host, &mut rascunho.avisos);
            abrir_janela(host, rascunho, None, None);
        }
        Err(motivo) => host.push_error(&format!("{COMANDO}: {motivo}")),
    }
}

/// Clique no sólido: guarda o handle com a hora e segue para `TRS_FORMAPRANCHA_ALVO`.
struct PegarSolidoForma;

impl InteractiveCommand for PegarSolidoForma {
    fn prompt(&self) -> String {
        PROMPT_SOLIDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        true
    }

    fn on_object_pick(&mut self, handle: Handle, _pt: [f64; 3]) -> CommandStep {
        guardar(&ALVO, handle);
        CommandStep::Dispatch(COMANDO_ALVO.into())
    }

    fn on_enter(&mut self) -> CommandStep {
        CommandStep::Cancel
    }
}

/// Passo interno: o sólido clicado; abre a janela de desenho da sugestão.
pub(crate) fn despachar_alvo(host: &mut dyn HostApi) {
    if let Some(alvo) = retirar(host, &ALVO, COMANDO_ALVO, COMANDO) {
        usar_alvo(host, alvo);
    }
}

/// Passo interno: a resposta da janela de desenho. Confere o corte pedido com a peça, acrescenta-o, e reabre a janela.
pub(crate) fn despachar_janela(host: &mut dyn HostApi) {
    let Some(resposta) = retirar(host, &RESPOSTA_JANELA, COMANDO_JANELA, COMANDO) else {
        return;
    };
    let RespostaJanela {
        mut rascunho,
        mut campos,
        mut erro,
        corte,
    } = resposta;
    let comando = rascunho.comando();
    if let Some(pedido) = corte.filter(|_| erro.is_none()) {
        match acrescentar(host, &mut rascunho, &mut campos, &pedido) {
            Ok(mensagens) => {
                for m in mensagens {
                    host.push_info(&format!("{comando}: {m}"));
                }
            }
            Err(motivo) => erro = Some(motivo),
        }
    }
    match &erro {
        // Com erro, «Ao dar OK» fica como estava: corrigir e dar OK tenta de novo o que o usuário pediu.
        Some(motivo) => host.push_error(&format!("{comando}: {motivo}")),
        None => campos.acao = ACAO_CONTINUAR,
    }
    abrir_janela(host, rascunho, Some(campos), erro);
}

/// Com uma folha ativa, vai para a aba Model antes dos cliques: ali os pontos seriam do papel, e o corte sairia em outro
/// lugar da peça sem aviso. O usuário não consegue trocar sozinho: a base cancela o comando quando a aba muda.
fn ir_para_o_model(host: &mut dyn HostApi, comando: &str) -> Result<(), String> {
    let Some(aba) = aba_ativa(host).filter(|a| !a.eq_ignore_ascii_case("Model")) else {
        return Ok(());
    };
    host.table_operation(TableOperation::LayoutSetCurrent {
        name: "Model".to_owned(),
    })
    .map_err(|e| {
        format!("a folha {aba} está ativa, e não foi possível ir para o Model, onde se clica o corte: {e}")
    })?;
    host.push_info(&format!(
        "{comando}: o corte se clica no Model; saí da folha {aba}"
    ));
    Ok(())
}

/// Passo interno: começa os cliques de um corte vertical, no Model.
pub(crate) fn despachar_corte(host: &mut dyn HostApi) {
    let Some((rascunho, campos)) = retirar(host, &PEDIDO_CORTE, COMANDO_CORTE, COMANDO) else {
        return;
    };
    if let Err(motivo) = ir_para_o_model(host, rascunho.comando()) {
        host.push_error(&format!("{}: {motivo}", rascunho.comando()));
        return abrir_janela(host, rascunho, Some(campos), Some(motivo));
    }
    host.start_interactive(Box::new(PegarCorte {
        rascunho,
        campos,
        a: None,
    }));
}

/// Dois cliques do corte vertical. Enter (ou o segundo clique) volta à janela de desenho: o corte só entra se os dois
/// pontos forem válidos, e isso se confere no passo de janela.
struct PegarCorte {
    rascunho: Rascunho,
    campos: CamposJanela,
    a: Option<[f64; 3]>,
}

impl InteractiveCommand for PegarCorte {
    fn prompt(&self) -> String {
        let pedido = match self.a {
            None => PROMPT_PRIMEIRO,
            Some(_) => PROMPT_SEGUNDO,
        };
        format!("{}: {pedido}", self.rascunho.comando())
    }

    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        match self.a {
            None => {
                self.a = Some(pt);
                CommandStep::NeedPoint
            }
            Some(a) => {
                guardar_resposta_janela(
                    self.rascunho.clone(),
                    self.campos.clone(),
                    None,
                    Some(PedidoDeCorte::Vertical { a, b: pt }),
                );
                CommandStep::Dispatch(COMANDO_JANELA.into())
            }
        }
    }

    fn on_enter(&mut self) -> CommandStep {
        guardar_resposta_janela(self.rascunho.clone(), self.campos.clone(), None, None);
        CommandStep::Dispatch(COMANDO_JANELA.into())
    }

    fn on_cursor_move(&mut self, pt: [f64; 3]) -> Vec<PreviewWire> {
        match self.a {
            Some(a) => vec![PreviewWire::line(a, pt, None)],
            None => Vec::new(),
        }
    }
}

/// Passo interno: abre a janela de notas, cartela e selo com o rascunho guardado pela janela de desenho.
pub(crate) fn despachar_selo(host: &mut dyn HostApi) {
    if let Some(rascunho) = retirar(host, &RASCUNHO, COMANDO_SELO, COMANDO) {
        abrir_selo(host, rascunho, None, None);
    }
}

/// Passo interno: a resposta da janela de notas e selo. Aplica e desenha. Erro nas notas reabre esta janela; erro antes
/// de o desenho mudar (a folha não sai, camada travada…) reabre a janela de desenho, com tudo o que foi digitado.
pub(crate) fn despachar_executar(host: &mut dyn HostApi) {
    let Some((rascunho, campos)) = retirar(host, &RESPOSTA_SELO, COMANDO_EXECUTAR, COMANDO) else {
        return;
    };
    let aplicado = match aplicar_selo(&rascunho, &campos) {
        Ok(a) => a,
        Err(motivo) => {
            host.push_error(&format!("{}: {motivo}", rascunho.comando()));
            return abrir_selo(host, rascunho, Some(campos), Some(motivo));
        }
    };
    let comando = aplicado.comando();
    let prancha = match prancha_do_rascunho(&aplicado) {
        Ok(p) => p,
        Err(motivo) => return host.push_error(&format!("{comando}: {motivo}")),
    };
    let pedido = PedidoForma {
        obra: aplicado.obra.clone(),
        prancha,
        nova: aplicado.editando.is_none(),
        pdf: aplicado.pdf,
    };
    if let Feito::Recusada(motivo) = executar(host, comando, &pedido) {
        abrir_janela(host, aplicado, None, Some(motivo));
    }
}

/// `TRS_FORMAPRANCHAREFAZER`: escolha de «Todas» ou de uma prancha, e o PDF.
pub(crate) fn despachar_refazer(host: &mut dyn HostApi) {
    let registro = match ler_registro_forma(host) {
        Ok(r) => r,
        Err(motivo) => return host.push_error(&format!("{COMANDO_REFAZER}: {motivo}")),
    };
    if registro.pranchas.is_empty() {
        return host.push_error(&format!(
            "{COMANDO_REFAZER}: nenhuma prancha de fôrma no desenho; use {COMANDO}"
        ));
    }
    let mut opcoes: Vec<String> = registro.pranchas.iter().map(|p| p.nome.clone()).collect();
    opcoes.push(TODAS.to_owned());
    let pdf = pdf_padrao(host);
    host.start_interactive(Box::new(JanelaRefazer { opcoes, pdf }));
}

/// Passo interno: abre a edição da prancha escolhida, com os dados gravados.
pub(crate) fn despachar_refazer_janela(host: &mut dyn HostApi) {
    let Some((nome, pdf)) = retirar(host, &ESCOLHA, COMANDO_REFAZER_JANELA, COMANDO_REFAZER) else {
        return;
    };
    match rascunho_da_gravada(host, &nome) {
        Ok(mut rascunho) => {
            rascunho.pdf = pdf;
            sair_avisos(host, &mut rascunho.avisos);
            abrir_janela(host, rascunho, None, None);
        }
        Err(motivo) => host.push_error(&format!("{COMANDO_REFAZER}: {motivo}")),
    }
}

/// Passo interno: refaz «Todas», na ordem. Erro numa não para as outras; no fim, a conta.
pub(crate) fn despachar_refazer_executar(host: &mut dyn HostApi) {
    let Some((_, pdf)) = retirar(host, &ESCOLHA, COMANDO_REFAZER_EXECUTAR, COMANDO_REFAZER) else {
        return;
    };
    let registro = match ler_registro_forma(host) {
        Ok(r) => r,
        Err(motivo) => return host.push_error(&format!("{COMANDO_REFAZER}: {motivo}")),
    };
    let nomes: Vec<String> = registro.pranchas.iter().map(|p| p.nome.clone()).collect();
    if nomes.is_empty() {
        return host.push_error(&format!(
            "{COMANDO_REFAZER}: nenhuma prancha de fôrma no desenho; use {COMANDO}"
        ));
    }
    let mut refeitas = 0usize;
    let mut com_erro = 0usize;
    for nome in &nomes {
        if refazer(host, COMANDO_REFAZER, nome, pdf) {
            refeitas += 1;
        } else {
            com_erro += 1;
        }
    }
    host.push_info(&format!(
        "{COMANDO_REFAZER}: {refeitas} refeita(s), {com_erro} com erro"
    ));
}

/// `TRS_FORMAPRANCHAAPAGAR`: escolhe a prancha a apagar.
pub(crate) fn despachar_apagar(host: &mut dyn HostApi) {
    let registro = match ler_registro_forma(host) {
        Ok(r) => r,
        Err(motivo) => return host.push_error(&format!("{COMANDO_APAGAR}: {motivo}")),
    };
    if registro.pranchas.is_empty() {
        return host.push_error(&format!(
            "{COMANDO_APAGAR}: nenhuma prancha de fôrma no desenho; use {COMANDO}"
        ));
    }
    let nomes: Vec<String> = registro.pranchas.iter().map(|p| p.nome.clone()).collect();
    host.start_interactive(Box::new(JanelaApagar { nomes }));
}

/// Passo interno: apaga a prancha escolhida.
pub(crate) fn despachar_apagar_executar(host: &mut dyn HostApi) {
    if let Some(nome) = retirar(host, &APAGAR, COMANDO_APAGAR_EXECUTAR, COMANDO_APAGAR) {
        apagar(host, COMANDO_APAGAR, &nome);
    }
}

#[cfg(test)]
pub(crate) mod testes;

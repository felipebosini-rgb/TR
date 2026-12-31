//! `TRS_ARMADURAPRANCHA`, `TRS_ARMADURAPRANCHAREFAZER` e `TRS_ARMADURAPRANCHAAPAGAR` (Parte 7C2): as janelas,
//! os pedidos e as respostas. O desenho fica em `prancha_desenho`.
//!
//! Encadeamento por `Dispatch` (a janela só abre no início de um comando): criar abre a janela e, no OK,
//! passa ao `_EXECUTAR`. Refazer abre a escolha; «Todas» vai direto ao `_EXECUTAR` do refazer; uma prancha abre
//! a janela de edição (`_JANELA`). Apagar abre a escolha e passa ao `_EXECUTAR`. O pedido fica guardado de um
//! passo ao outro, vale `VALIDADE_PEDIDO` (`projeto::vencido`) e é consumido ao usar. Interno digitado à mão:
//! «X é interno; use Y».
//!
//! Regras da resposta da janela (`aplicar_campos`, função pura): nome por `nome_valido`; nome repetido ou com o
//! mesmo slug de outra prancha é erro (sem diferença de maiúscula); sem corte marcado e sem avulsas, erro.
//! Revisão: tudo vazio não muda nada; número igual ao de uma revisão gravada a substitui; senão acrescenta;
//! número vazio com outro campo preenchido é erro.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::folha::FormatoFolha;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{CommandStep, Handle, HostApi, InteractiveCommand};

use crate::armadura_concreto::limpar_campo;
use crate::armadura_corte::CorteGravado;
use crate::armadura_corte_comando::ler_cortes;
use crate::armaduras::COMANDO_IFC;
use crate::armar_dwg::{OrigemPeca, TipoArmacao};

use crate::conjunto_dwg::ler_lista_completa;
use crate::csv_saida::caminho_do_desenho;
use crate::prancha_desenho::{
    NovaPeca, PedidoDesenho, apagar_prancha, executar_pedido, nome_para_aviso,
};
use crate::prancha_peca::{self, ESCALAS, Leitura, PecaArmada, nome_do_corte};
use crate::prancha_registro::{
    PecaDaPrancha, PranchaGravada, RegistroPranchas, Revisao, SeloObra, ler_registro, nome_valido,
    slug,
};
use crate::projeto::vencido;

/// Comando do usuário: cria a prancha (ou edita, com `TRS_ARMADURAPRANCHAREFAZER`).
pub(crate) const COMANDO: &str = "TRS_ARMADURAPRANCHA";
/// Passo interno: desenha a prancha com o pedido guardado.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ARMADURAPRANCHA_EXECUTAR";
/// Comando do usuário: refaz uma prancha, ou todas.
pub(crate) const COMANDO_REFAZER: &str = "TRS_ARMADURAPRANCHAREFAZER";
/// Passo interno: janela de edição de uma prancha escolhida.
pub(crate) const COMANDO_REFAZER_JANELA: &str = "TRS_ARMADURAPRANCHAREFAZER_JANELA";
/// Passo interno: refaz «Todas» com a escolha guardada.
pub(crate) const COMANDO_REFAZER_EXECUTAR: &str = "TRS_ARMADURAPRANCHAREFAZER_EXECUTAR";
/// Comando do usuário: apaga uma prancha (as folhas somem, os cortes ficam).
pub(crate) const COMANDO_APAGAR: &str = "TRS_ARMADURAPRANCHAAPAGAR";
/// Texto do clique na peça armada (com a alternativa de Enter).
const PROMPT_PECA: &str = "Clique na peça armada, ou Enter para escolher os cortes já feitos";
pub(crate) const COMANDO_PECA: &str = "TRS_ARMADURAPRANCHA_PECA";
/// Passo interno: a escolha de cortes gravados (Enter no clique da peça).
pub(crate) const COMANDO_CORTES: &str = "TRS_ARMADURAPRANCHA_CORTES";
/// Passo interno: apaga a prancha escolhida.
pub(crate) const COMANDO_APAGAR_EXECUTAR: &str = "TRS_ARMADURAPRANCHAAPAGAR_EXECUTAR";

/// Escolha da janela de refazer que quer dizer todas as pranchas.
const TODAS: &str = "Todas";
const TITULO_CRIAR: &str = "TRSul: prancha de armação";
const TITULO_REFAZER: &str = "TRSul: refazer prancha";
const TITULO_APAGAR: &str = "TRSul: apagar prancha";

const ID_NOME: &str = "nome";
const ID_FORMATO: &str = "formato";
const ID_CORTES: &str = "cortes";
const ID_AVULSAS: &str = "avulsas";
const ID_TITULO: &str = "titulo";
const ID_DESENHO: &str = "desenho";
const ID_DATA: &str = "data";
const ID_OBSERVACOES: &str = "observacoes";
const ID_REV_NUMERO: &str = "rev_numero";
const ID_REV_DATA: &str = "rev_data";
const ID_REV_DESCRICAO: &str = "rev_descricao";
const ID_REV_AUTOR: &str = "rev_autor";
const ID_CLIENTE: &str = "cliente";
const ID_OBRA: &str = "obra";
const ID_PROJETO: &str = "projeto";
const ID_RESPONSAVEL: &str = "responsavel";
const ID_REGISTRO: &str = "registro";
const ID_PROJETISTA: &str = "projetista";
const ID_VISTO: &str = "visto";
const ID_DESENHISTA: &str = "desenhista";
const ID_REFAZER_CORTES: &str = "refazer_cortes";
const ID_PDF: &str = "pdf";
const ID_PRANCHA: &str = "prancha";
const ID_ESCALA: &str = "escala";
const ID_SO_DA_PECA: &str = "so_da_peca";
/// Opções de «Formato»: Automático, depois os formatos.
const OPCOES_FORMATO: [&str; 4] = ["Automático", "A1", "A2", "A3"];
/// Opções de «Escala dos cortes» na janela de peça.
const OPCOES_ESCALA: [&str; 6] = ["Automática", "1:20", "1:25", "1:50", "1:75", "1:100"];

/// Valores de uma janela de criar ou editar.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CamposPrancha {
    pub nome: String,
    pub formato: FormatoFolha,
    pub cortes: Vec<String>,
    pub avulsas: bool,
    pub titulo: String,
    pub desenho: String,
    pub data: String,
    pub observacoes: String,
    pub rev_numero: String,
    pub rev_data: String,
    pub rev_descricao: String,
    pub rev_autor: String,
    pub obra: SeloObra,
    pub refazer_cortes: bool,
    pub pdf: bool,
    /// Formato «Automático»: o desenho escolhe a menor folha que serve.
    pub automatico: bool,
    /// Peça armada da prancha (só na criação de prancha de peça e na edição de prancha de peça).
    pub peca: Option<PecaDaPrancha>,
    /// Escala dos cortes da peça (`None` = Automática); só na criação de prancha de peça.
    pub escala: Option<f64>,
}

/// Janela de prancha de peça nova: a peça e os papéis dos cortes automáticos dela (ex.: elevação, seção meio).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NovaPecaJanela {
    pub peca: PecaArmada,
    pub papeis: Vec<String>,
}

/// Escolha da janela de refazer, guardada até a próxima janela ou o executor.
#[derive(Debug, Clone, PartialEq)]
struct Escolha {
    prancha: String,
    refazer_cortes: bool,
    pdf: bool,
}

/// Pedido de criar ou editar, pronto ou com o erro da janela (a mensagem sai no executor).
type PedidoExecutar = (Instant, &'static str, Result<PedidoDesenho, String>);

static PENDENTE_EXECUTAR: Mutex<Option<PedidoExecutar>> = Mutex::new(None);
/// Clique na peça armada (handle e hora), à espera da janela da peça.
static PENDENTE_PECA: Mutex<Option<(Instant, Handle)>> = Mutex::new(None);
static PENDENTE_REFAZER: Mutex<Option<(Instant, Escolha)>> = Mutex::new(None);
static PENDENTE_APAGAR: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// Primeiro nome «P1», «P2»… que não é de prancha gravada (sem diferença de maiúscula) e cujo corte `<nome> <papel>`
/// não está em prancha nenhuma: a prancha «P1» com o corte «P2 elevação» pula o «P2».
#[must_use]
pub(crate) fn nome_padrao(pranchas: &[PranchaGravada]) -> String {
    (1..)
        .map(|k| format!("P{k}"))
        .find(|nome| !nome_em_uso(nome, pranchas))
        .unwrap_or_default()
}

/// `true` se o nome já é de uma prancha, ou se um corte com esse nome («<nome> <papel>») já está numa prancha: é o
/// teste que a execução faz, e um nome que passa nele não recusa na hora de desenhar (m3).
fn nome_em_uso(nome: &str, pranchas: &[PranchaGravada]) -> bool {
    let prefixo = format!("{} ", nome.to_ascii_lowercase());
    pranchas.iter().any(|p| {
        p.nome.eq_ignore_ascii_case(nome)
            || p.cortes
                .iter()
                .any(|c| c.to_ascii_lowercase().starts_with(prefixo.as_str()))
    })
}

/// Cortes marcados na criação: os que não estão em nenhuma prancha.
#[must_use]
pub(crate) fn cortes_marcados_padrao(
    pranchas: &[PranchaGravada],
    cortes: &[CorteGravado],
) -> Vec<String> {
    cortes
        .iter()
        .map(|c| c.nome.clone())
        .filter(|nome| !pranchas.iter().any(|p| p.cortes.contains(nome)))
        .collect()
}

/// Avulsas marcadas na criação: a lista tem barra avulsa e nenhuma prancha as leva.
#[must_use]
pub(crate) fn avulsas_padrao(tem_avulsa: bool, pranchas: &[PranchaGravada]) -> bool {
    tem_avulsa && !pranchas.iter().any(|p| p.avulsas)
}

/// Texto de um campo como ele vai para o desenho e o registro: aparado, sem `|` nem quebra de linha (`limpar_campo`).
/// Assim criar e refazer dão a mesma folha.
pub(crate) fn texto_limpo(texto: &str) -> String {
    limpar_campo(texto.trim())
}

/// O selo da obra com `texto_limpo` em cada campo.
pub(crate) fn obra_limpa(obra: &SeloObra) -> SeloObra {
    SeloObra {
        cliente: texto_limpo(&obra.cliente),
        obra: texto_limpo(&obra.obra),
        projeto: texto_limpo(&obra.projeto),
        responsavel: texto_limpo(&obra.responsavel),
        registro: texto_limpo(&obra.registro),
        projetista: texto_limpo(&obra.projetista),
        visto: texto_limpo(&obra.visto),
        desenhista: texto_limpo(&obra.desenhista),
    }
}

/// Revisões depois da janela: tudo vazio não muda; número igual a um gravado substitui; senão acrescenta.
pub(crate) fn aplicar_revisao(
    revisoes: &[Revisao],
    c: &CamposPrancha,
) -> Result<Vec<Revisao>, String> {
    let numero = texto_limpo(&c.rev_numero);
    let data = texto_limpo(&c.rev_data);
    let descricao = texto_limpo(&c.rev_descricao);
    let autor = texto_limpo(&c.rev_autor);
    let mut saida = revisoes.to_vec();
    if numero.is_empty() && data.is_empty() && descricao.is_empty() && autor.is_empty() {
        return Ok(saida);
    }
    if numero.is_empty() {
        return Err("informe o número da revisão".to_owned());
    }
    let nova = Revisao {
        numero: numero.clone(),
        data,
        descricao,
        autor,
    };
    match saida.iter().position(|r| r.numero == numero) {
        Some(i) => {
            if let Some(r) = saida.get_mut(i) {
                *r = nova;
            }
        }
        None => saida.push(nova),
    }
    Ok(saida)
}

/// Resposta da janela: o registro novo e o nome da prancha. `editando` é o nome da prancha que se edita (ou
/// `None` para criar).
///
/// # Errors
/// Nome inválido ou repetido, sem corte e sem avulsas, revisão sem número.
pub(crate) fn aplicar_campos(
    atual: &RegistroPranchas,
    campos: &CamposPrancha,
    editando: Option<&str>,
) -> Result<(RegistroPranchas, String), String> {
    let nome = nome_valido(&campos.nome)?;
    let repetido = atual
        .pranchas
        .iter()
        .filter(|p| Some(p.nome.as_str()) != editando)
        .any(|p| p.nome.eq_ignore_ascii_case(&nome) || slug(&p.nome) == slug(&nome));
    if repetido {
        return Err(format!("já existe a prancha {nome}"));
    }
    if campos.cortes.is_empty() && !campos.avulsas {
        return Err("marque pelo menos um corte".to_owned());
    }
    let revisoes_antes: Vec<Revisao> = editando
        .and_then(|e| atual.pranchas.iter().find(|p| p.nome == e))
        .map_or_else(Vec::new, |p| p.revisoes.clone());
    let revisoes = aplicar_revisao(&revisoes_antes, campos)?;
    // A peça vem dos campos: criação de prancha de peça, ou edição (com «Contar só o aço da peça» marcado).
    let peca = campos.peca.clone();
    if peca.is_some() && editando.is_none() {
        for corte in &campos.cortes {
            if let Some(outra) = atual.pranchas.iter().find(|p| p.cortes.contains(corte)) {
                return Err(format!(
                    "o corte {corte} já está na prancha {}; escolha outro nome para a prancha",
                    outra.nome
                ));
            }
        }
    }
    let nova = PranchaGravada {
        nome: nome.clone(),
        formato: campos.formato,
        cortes: campos.cortes.clone(),
        avulsas: campos.avulsas,
        titulo: texto_limpo(&campos.titulo),
        desenho: texto_limpo(&campos.desenho),
        data: texto_limpo(&campos.data),
        observacoes: texto_limpo(&campos.observacoes),
        revisoes,
        peca,
    };
    let mut saida = atual.clone();
    saida.obra = obra_limpa(&campos.obra);
    match saida
        .pranchas
        .iter()
        .position(|p| Some(p.nome.as_str()) == editando)
    {
        Some(i) => {
            if let Some(p) = saida.pranchas.get_mut(i) {
                *p = nova;
            }
        }
        None => saida.pranchas.push(nova),
    }
    Ok((saida, nome))
}

/// Campos de uma prancha gravada, para a janela de edição (a última revisão aparece nos campos de revisão).
fn campos_da_prancha(
    p: &PranchaGravada,
    obra: &SeloObra,
    refazer: bool,
    pdf: bool,
) -> CamposPrancha {
    let ultima = p.revisoes.last();
    CamposPrancha {
        nome: p.nome.clone(),
        formato: p.formato,
        cortes: p.cortes.clone(),
        avulsas: p.avulsas,
        titulo: p.titulo.clone(),
        desenho: p.desenho.clone(),
        data: p.data.clone(),
        observacoes: p.observacoes.clone(),
        rev_numero: ultima.map_or_else(String::new, |r| r.numero.clone()),
        rev_data: ultima.map_or_else(String::new, |r| r.data.clone()),
        rev_descricao: ultima.map_or_else(String::new, |r| r.descricao.clone()),
        rev_autor: ultima.map_or_else(String::new, |r| r.autor.clone()),
        obra: obra.clone(),
        refazer_cortes: refazer,
        pdf,
        automatico: false,
        peca: p.peca.clone(),
        escala: None,
    }
}

/// Campos padrão de uma prancha nova.
fn campos_de_criacao(
    registro: &RegistroPranchas,
    cortes: &[CorteGravado],
    tem_avulsa: bool,
    pdf: bool,
) -> CamposPrancha {
    CamposPrancha {
        nome: nome_padrao(&registro.pranchas),
        formato: FormatoFolha::A1,
        cortes: cortes_marcados_padrao(&registro.pranchas, cortes),
        avulsas: avulsas_padrao(tem_avulsa, &registro.pranchas),
        titulo: String::new(),
        desenho: String::new(),
        data: String::new(),
        observacoes: String::new(),
        rev_numero: String::new(),
        rev_data: String::new(),
        rev_descricao: String::new(),
        rev_autor: String::new(),
        obra: registro.obra.clone(),
        refazer_cortes: true,
        pdf,
        automatico: true,
        peca: None,
        escala: None,
    }
}

/// O PDF vem ligado quando o desenho já foi salvo (ele tem caminho).
fn pdf_padrao(host: &dyn HostApi) -> bool {
    caminho_do_desenho(host).is_some()
}

fn texto_de(mapa: &HashMap<String, DialogValue>, id: &str) -> String {
    match mapa.get(id) {
        Some(DialogValue::Text(s)) => s.trim().to_owned(),
        _ => String::new(),
    }
}

fn indice_de(mapa: &HashMap<String, DialogValue>, id: &str) -> usize {
    match mapa.get(id) {
        Some(DialogValue::Choice { index, .. }) => *index,
        _ => 0,
    }
}

fn marcado_de(mapa: &HashMap<String, DialogValue>, id: &str) -> bool {
    matches!(mapa.get(id), Some(DialogValue::Bool(true)))
}

fn indices_de(mapa: &HashMap<String, DialogValue>, id: &str) -> Vec<usize> {
    match mapa.get(id) {
        Some(DialogValue::MultiChoice { indices, .. }) => indices.clone(),
        _ => Vec::new(),
    }
}

/// Campos da resposta da janela de criar ou editar. `nome` vem de fora na edição (o campo é só texto).
fn campos_da_resposta(
    mapa: &HashMap<String, DialogValue>,
    opcoes_cortes: &[String],
    nome: String,
) -> CamposPrancha {
    let cortes: Vec<String> = indices_de(mapa, ID_CORTES)
        .into_iter()
        .filter_map(|i| opcoes_cortes.get(i).cloned())
        .collect();
    CamposPrancha {
        nome,
        formato: match indice_de(mapa, ID_FORMATO) {
            2 => FormatoFolha::A2,
            3 => FormatoFolha::A3,
            _ => FormatoFolha::A1,
        },
        automatico: indice_de(mapa, ID_FORMATO) == 0,
        peca: None,
        escala: None,
        cortes,
        avulsas: marcado_de(mapa, ID_AVULSAS),
        titulo: texto_de(mapa, ID_TITULO),
        desenho: texto_de(mapa, ID_DESENHO),
        data: texto_de(mapa, ID_DATA),
        observacoes: texto_de(mapa, ID_OBSERVACOES),
        rev_numero: texto_de(mapa, ID_REV_NUMERO),
        rev_data: texto_de(mapa, ID_REV_DATA),
        rev_descricao: texto_de(mapa, ID_REV_DESCRICAO),
        rev_autor: texto_de(mapa, ID_REV_AUTOR),
        obra: SeloObra {
            cliente: texto_de(mapa, ID_CLIENTE),
            obra: texto_de(mapa, ID_OBRA),
            projeto: texto_de(mapa, ID_PROJETO),
            responsavel: texto_de(mapa, ID_RESPONSAVEL),
            registro: texto_de(mapa, ID_REGISTRO),
            projetista: texto_de(mapa, ID_PROJETISTA),
            visto: texto_de(mapa, ID_VISTO),
            desenhista: texto_de(mapa, ID_DESENHISTA),
        },
        refazer_cortes: marcado_de(mapa, ID_REFAZER_CORTES),
        pdf: marcado_de(mapa, ID_PDF),
    }
}

/// Janela de criar (`editando` = `None`) ou editar uma prancha. Os cortes são os gravados mais os da prancha
/// que sumiram do desenho (aparecem marcados e avisam ao desenhar). Prancha de peça nova (`nova`): sem a lista de
/// cortes (os cortes são os automáticos da peça), com a escala dos cortes e sem «refazer»: sempre refaz.
fn dialogo(
    titulo: &str,
    c: &CamposPrancha,
    editando: Option<&str>,
    opcoes_cortes: &[String],
    nova: Option<&NovaPecaJanela>,
) -> DialogDef {
    let texto = |id: &str, rotulo: &str, valor: &str| DialogControl::Text {
        id: id.to_owned(),
        label: rotulo.to_owned(),
        default: valor.to_owned(),
    };
    let info = |t: &str| {
        DialogRow::single(DialogControl::InfoText {
            text: t.to_owned(),
            align_h: None,
        })
    };
    let indices: Vec<usize> = opcoes_cortes
        .iter()
        .enumerate()
        .filter(|(_, n)| c.cortes.contains(n))
        .map(|(i, _)| i)
        .collect();
    let formato = DialogControl::Choice {
        id: ID_FORMATO.to_owned(),
        label: "Formato".to_owned(),
        options: OPCOES_FORMATO.iter().map(|o| (*o).to_owned()).collect(),
        default_index: indice_do_formato(c.automatico, c.formato),
    };
    let primeira = match editando {
        Some(n) => DialogControl::InfoText {
            text: format!("Prancha: {n}"),
            align_h: None,
        },
        None => texto(ID_NOME, "Nome", &c.nome),
    };
    let dialogo = DialogDef::new(titulo)
        .width(880.0)
        .with_row(info("PRANCHA"))
        .with_row(DialogRow::new(vec![primeira, formato]));
    let dialogo = match nova {
        Some(n) => dialogo
            .with_row(DialogRow::new(vec![DialogControl::InfoText {
                text: format!("Cortes automáticos: {}", n.papeis.join(", ")),
                align_h: None,
            }]))
            .with_row(DialogRow::new(vec![
                DialogControl::Choice {
                    id: ID_ESCALA.to_owned(),
                    label: "Escala dos cortes".to_owned(),
                    options: OPCOES_ESCALA.iter().map(|o| (*o).to_owned()).collect(),
                    default_index: 0,
                },
                DialogControl::Checkbox {
                    id: ID_AVULSAS.to_owned(),
                    label: "Barras avulsas nesta prancha".to_owned(),
                    default: c.avulsas,
                },
            ])),
        None => {
            let linha = DialogRow::new(vec![
                DialogControl::ListBox {
                    id: ID_CORTES.to_owned(),
                    label: "Cortes desta prancha".to_owned(),
                    options: opcoes_cortes.to_vec(),
                    default_selected: indices,
                    multi_select: true,
                    height: Some(120.0),
                },
                DialogControl::Checkbox {
                    id: ID_AVULSAS.to_owned(),
                    label: "Barras avulsas nesta prancha".to_owned(),
                    default: c.avulsas,
                },
            ]);
            let dialogo = dialogo.with_row(linha);
            match (editando, &c.peca) {
                (Some(_), Some(gravada)) => {
                    dialogo.with_row(DialogRow::single(DialogControl::Checkbox {
                        id: ID_SO_DA_PECA.to_owned(),
                        label: format!("Contar só o aço da peça {}", nome_para_aviso(gravada)),
                        default: true,
                    }))
                }
                _ => dialogo,
            }
        }
    };
    let dialogo = dialogo
        .with_row(info("CARTELA"))
        .with_row(DialogRow::new(vec![
            texto(ID_TITULO, "Título", &c.titulo),
            texto(ID_DESENHO, "Desenho", &c.desenho),
        ]))
        .with_row(DialogRow::new(vec![
            texto(ID_DATA, "Data", &c.data),
            texto(ID_OBSERVACOES, "Observações", &c.observacoes),
        ]))
        .with_row(info("REVISÃO (na edição, a última revisão)"))
        .with_row(DialogRow::new(vec![
            texto(ID_REV_NUMERO, "Nº", &c.rev_numero),
            texto(ID_REV_DATA, "Data da revisão", &c.rev_data),
            texto(ID_REV_DESCRICAO, "Descrição", &c.rev_descricao),
            texto(ID_REV_AUTOR, "Autor", &c.rev_autor),
        ]))
        .with_row(info("SELO DA OBRA (comum a todas as pranchas)"))
        .with_row(DialogRow::new(vec![
            texto(ID_CLIENTE, "Cliente", &c.obra.cliente),
            texto(ID_OBRA, "Obra", &c.obra.obra),
            texto(ID_PROJETO, "Projeto", &c.obra.projeto),
        ]))
        .with_row(DialogRow::new(vec![
            texto(ID_RESPONSAVEL, "Responsável técnico", &c.obra.responsavel),
            texto(ID_REGISTRO, "Registro", &c.obra.registro),
            texto(ID_PROJETISTA, "Projetista", &c.obra.projetista),
        ]))
        .with_row(DialogRow::new(vec![
            texto(ID_VISTO, "Visto", &c.obra.visto),
            texto(ID_DESENHISTA, "Desenhista", &c.obra.desenhista),
        ]))
        .with_row(info("OPÇÕES"));
    let refazer = DialogControl::Checkbox {
        id: ID_REFAZER_CORTES.to_owned(),
        label: "Refazer os cortes antes".to_owned(),
        default: c.refazer_cortes,
    };
    let pdf = DialogControl::Checkbox {
        id: ID_PDF.to_owned(),
        label: "Gerar o PDF".to_owned(),
        default: c.pdf,
    };
    if nova.is_some() {
        dialogo.with_row(DialogRow::new(vec![pdf]))
    } else {
        dialogo.with_row(DialogRow::new(vec![refazer, pdf]))
    }
}

/// Índice da escolha «Formato» (0 = Automático, depois A1, A2, A3).
fn indice_do_formato(automatico: bool, formato: FormatoFolha) -> usize {
    if automatico {
        return 0;
    }
    match formato {
        FormatoFolha::A1 => 1,
        FormatoFolha::A2 => 2,
        FormatoFolha::A3 => 3,
    }
}

/// Janela de criar ou editar uma prancha. Ao OK guarda o pedido (ou o erro) e passa ao `_EXECUTAR`. Com `nova`, é a
/// janela de prancha de peça nova (7D2b).
pub(crate) struct JanelaPrancha {
    comando: &'static str,
    campos: CamposPrancha,
    editando: Option<String>,
    opcoes_cortes: Vec<String>,
    registro: RegistroPranchas,
    nova: Option<NovaPecaJanela>,
}

impl InteractiveCommand for JanelaPrancha {
    fn prompt(&self) -> String {
        self.comando.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let titulo = match (&self.nova, &self.editando) {
            (Some(n), _) => titulo_da_peca_nova(&n.peca),
            (None, Some(n)) => format!("TRSul: editar prancha {n}"),
            (None, None) => TITULO_CRIAR.to_owned(),
        };
        Some(dialogo(
            &titulo,
            &self.campos,
            self.editando.as_deref(),
            &self.opcoes_cortes,
            self.nova.as_ref(),
        ))
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                let nome = match &self.editando {
                    Some(n) => n.clone(),
                    None => texto_de(&mapa, ID_NOME),
                };
                let mut campos = campos_da_resposta(&mapa, &self.opcoes_cortes, nome.clone());
                let mut escala_da_peca: Option<f64> = None;
                if let Some(nova) = &self.nova {
                    let limpo = nome.trim().to_owned();
                    campos.cortes = nova
                        .papeis
                        .iter()
                        .map(|papel| nome_do_corte(&limpo, papel))
                        .collect();
                    campos.peca = Some(prancha_peca::gravada_de(&nova.peca));
                    campos.refazer_cortes = true;
                    escala_da_peca = escala_de(&mapa);
                } else {
                    // Desmarcar «Contar só o aço da peça» tira a peça: a prancha vira comum.
                    let fica =
                        !mapa.contains_key(ID_SO_DA_PECA) || marcado_de(&mapa, ID_SO_DA_PECA);
                    campos.peca = self.campos.peca.clone().filter(|_| fica);
                }
                let automatico = campos.automatico;
                let resultado = aplicar_campos(&self.registro, &campos, self.editando.as_deref())
                    .map(|(registro, nome)| PedidoDesenho {
                        registro,
                        alvos: vec![nome.clone()],
                        refazer_cortes: campos.refazer_cortes,
                        pdf: campos.pdf,
                        automatico: if automatico {
                            vec![nome.clone()]
                        } else {
                            Vec::new()
                        },
                        nova: self.nova.as_ref().map(|n| NovaPeca {
                            prancha: nome,
                            peca: n.peca.clone(),
                            escala: escala_da_peca,
                        }),
                    });
                guardar_executar(self.comando, resultado);
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Escala escolhida na janela de peça: `None` para Automática.
fn escala_de(mapa: &HashMap<String, DialogValue>) -> Option<f64> {
    match indice_de(mapa, ID_ESCALA) {
        0 => None,
        k => ESCALAS.get(k - 1).copied(),
    }
}

fn guardar_executar(comando: &'static str, resultado: Result<PedidoDesenho, String>) {
    if let Ok(mut guarda) = PENDENTE_EXECUTAR.lock() {
        *guarda = Some((Instant::now(), comando, resultado));
    }
}

/// Abre `TRS_ARMADURAPRANCHA`. Sem peça armada no desenho, é o fluxo de sempre (os cortes gravados). Com peça
/// armada: a peça da pré-seleção abre a janela dela; senão pede o clique (Enter vai para os cortes gravados).
pub(crate) fn despachar(host: &mut dyn HostApi) {
    match Leitura::new(host).ha_peca_armada() {
        Err(motivo) => return host.push_error(&format!("{COMANDO}: {motivo}")),
        Ok(false) => return despachar_cortes(host),
        Ok(true) => {}
    }
    if let Some(peca) = prancha_peca::peca_da_selecao(host) {
        return abrir_peca(host, Ok(peca));
    }
    host.start_interactive(Box::new(PegarPecaPrancha));
}

/// Clique na peça armada: guarda o handle com a hora e segue para `_PECA`. Enter segue para os cortes gravados.
struct PegarPecaPrancha;

impl InteractiveCommand for PegarPecaPrancha {
    fn prompt(&self) -> String {
        PROMPT_PECA.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        true
    }

    fn on_object_pick(&mut self, handle: Handle, _pt: [f64; 3]) -> CommandStep {
        if let Ok(mut guarda) = PENDENTE_PECA.lock() {
            *guarda = Some((Instant::now(), handle));
        }
        CommandStep::Dispatch(COMANDO_PECA.into())
    }

    fn on_enter(&mut self) -> CommandStep {
        CommandStep::Dispatch(COMANDO_CORTES.into())
    }
}

/// Passo interno: a janela da peça do clique guardado (vale `VALIDADE_PEDIDO`).
pub(crate) fn despachar_peca(host: &mut dyn HostApi) {
    let guardado = PENDENTE_PECA.lock().ok().and_then(|mut g| g.take());
    let Some((instante, handle)) = guardado else {
        host.push_error(&format!("{COMANDO_PECA} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "{COMANDO}: o pedido venceu; rode {COMANDO} de novo"
        ));
        return;
    }
    let achada = prancha_peca::peca_do_clique(host, handle);
    abrir_peca(host, achada);
}

/// Janela da prancha de uma peça armada: cortes automáticos (elevação, seção meio, seção base), escala e formato.
/// Peça que já está numa prancha não abre (a prancha dela se refaz ou se apaga).
fn abrir_peca(host: &mut dyn HostApi, achada: Result<PecaArmada, String>) {
    let peca = match achada {
        Ok(p) => p,
        Err(motivo) => return host.push_error(&format!("{COMANDO}: {motivo}")),
    };
    let registro = match ler_registro(host) {
        Ok(r) => r,
        Err(motivo) => return host.push_error(&format!("{COMANDO}: {motivo}")),
    };
    let leitura = Leitura::new(host);
    for prancha in &registro.pranchas {
        let Some(gravada) = &prancha.peca else {
            continue;
        };
        match leitura.peca_gravada(gravada) {
            Err(motivo) => return host.push_error(&format!("{COMANDO}: {motivo}")),
            Ok(Some(atual)) if atual.dados.id == peca.dados.id => {
                return host.push_error(&format!(
                    "{COMANDO}: a peça {} já está na prancha {}; use {COMANDO_REFAZER} ou apague a prancha",
                    nome_da_peca(&peca),
                    prancha.nome
                ));
            }
            Ok(_) => {}
        }
    }
    let lista = match ler_lista_completa(
        host,
        &format!("nenhuma lista de armaduras no desenho; importe o IFC com {COMANDO_IFC}"),
    ) {
        Ok(l) => l,
        Err(motivo) => return host.push_error(&format!("{COMANDO}: {motivo}")),
    };
    let conjuntos = match crate::conjunto_dwg::ler_registro(host) {
        Ok(c) => c,
        Err(motivo) => return host.push_error(&format!("{COMANDO}: {motivo}")),
    };
    let indices = prancha_peca::conjuntos_da_peca(&conjuntos, &lista, &peca.dados);
    let propostos = match prancha_peca::cortes_propostos(&lista, &indices, &peca) {
        Ok(p) => p,
        Err(motivo) => return host.push_error(&format!("{COMANDO}: {motivo}")),
    };
    let papeis: Vec<String> = propostos.into_iter().map(|c| c.papel).collect();
    let nome = nome_padrao_da_peca(&peca, &registro.pranchas);
    if let Some(aviso) = &peca.aviso {
        host.push_info(&format!("aviso: {aviso}"));
    }
    let mut campos = campos_de_criacao(&registro, &[], false, pdf_padrao(host));
    campos.titulo = format!(
        "ARMAÇÃO: {} {}",
        rotulo_do_tipo(peca.dados.tipo),
        nome_da_peca(&peca)
    );
    campos.nome = nome;
    campos.avulsas = false;
    host.start_interactive(Box::new(JanelaPrancha {
        comando: COMANDO,
        campos,
        editando: None,
        opcoes_cortes: Vec::new(),
        registro,
        nova: Some(NovaPecaJanela { peca, papeis }),
    }));
}

/// Nome padrão da prancha de uma peça: o id da peça BIM se for nome válido e livre; senão «P1», «P2»…
fn nome_padrao_da_peca(peca: &PecaArmada, pranchas: &[PranchaGravada]) -> String {
    match &peca.dados.origem {
        OrigemPeca::Bim(id) if nome_valido(id).is_ok_and(|n| !nome_em_uso(&n, pranchas)) => {
            id.clone()
        }
        _ => nome_padrao(pranchas),
    }
}

/// Nome da peça no título e nas mensagens: o nome que sai no desenho; sem ele, o texto da origem.
fn nome_da_peca(peca: &PecaArmada) -> String {
    if peca.nome.trim().is_empty() {
        peca.dados.origem.texto().to_owned()
    } else {
        peca.nome.clone()
    }
}

/// Título da janela de prancha nova da peça: o nome da peça, ou a origem dela se a peça não tem nome (m9).
fn titulo_da_peca_nova(peca: &PecaArmada) -> String {
    format!("TRSul: prancha da peça {}", nome_da_peca(peca))
}

/// Rótulo do tipo da peça no título (PILAR, VIGA…).
fn rotulo_do_tipo(tipo: TipoArmacao) -> &'static str {
    match tipo {
        TipoArmacao::Pilar => "PILAR",
        TipoArmacao::Viga => "VIGA",
        TipoArmacao::Laje => "LAJE",
        TipoArmacao::Sapata => "SAPATA",
        TipoArmacao::Muro => "MURO",
        TipoArmacao::Parede => "PAREDE",
    }
}

/// Abre `TRS_ARMADURAPRANCHA` pelos cortes gravados (o fluxo de antes). Sem corte gravado ou sem lista, só dá a
/// mensagem.
pub(crate) fn despachar_cortes(host: &mut dyn HostApi) {
    let registro = match ler_registro(host) {
        Ok(r) => r,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let cortes = match ler_cortes(host) {
        Ok(c) => c,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    if cortes.is_empty() {
        host.push_error(&format!(
            "{COMANDO}: nenhum corte gravado; use TRS_ARMADURACORTE"
        ));
        return;
    }
    let lista = match ler_lista_completa(
        host,
        &format!("nenhuma lista de armaduras no desenho; importe o IFC com {COMANDO_IFC}"),
    ) {
        Ok(l) => l,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let tem_avulsa = lista.posicoes.iter().any(|p| p.eixos.is_empty());
    let opcoes: Vec<String> = cortes.iter().map(|c| c.nome.clone()).collect();
    let campos = campos_de_criacao(&registro, &cortes, tem_avulsa, pdf_padrao(host));
    host.start_interactive(Box::new(JanelaPrancha {
        comando: COMANDO,
        campos,
        editando: None,
        opcoes_cortes: opcoes,
        registro,
        nova: None,
    }));
}

/// Passo interno de criar e editar: desenha o pedido guardado, se ainda vale.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let guardado = PENDENTE_EXECUTAR.lock().ok().and_then(|mut g| g.take());
    let Some((instante, comando, resultado)) = guardado else {
        host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "{comando}: o pedido venceu; rode {comando} de novo"
        ));
        return;
    }
    match resultado {
        Err(motivo) => host.push_error(&format!("{comando}: {motivo}")),
        Ok(pedido) => executar_pedido(host, comando, &pedido),
    }
}

/// Janela de `TRS_ARMADURAPRANCHAREFAZER`: a prancha (com «Todas» no fim), refazer os cortes e o PDF.
pub(crate) struct JanelaRefazer {
    opcoes: Vec<String>,
    refazer_cortes: bool,
    pdf: bool,
}

impl InteractiveCommand for JanelaRefazer {
    fn prompt(&self) -> String {
        COMANDO_REFAZER.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new(TITULO_REFAZER)
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_PRANCHA.to_owned(),
                    label: "Prancha".to_owned(),
                    options: self.opcoes.clone(),
                    default_index: self.opcoes.len().saturating_sub(1),
                }))
                .with_row(DialogRow::new(vec![
                    DialogControl::Checkbox {
                        id: ID_REFAZER_CORTES.to_owned(),
                        label: "Refazer os cortes antes".to_owned(),
                        default: self.refazer_cortes,
                    },
                    DialogControl::Checkbox {
                        id: ID_PDF.to_owned(),
                        label: "Gerar o PDF".to_owned(),
                        default: self.pdf,
                    },
                ]))
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "«Todas» refaz todas na ordem de criação; uma prancha abre a janela de edição."
                        .to_owned(),
                    align_h: None,
                })),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                let escolha = match self.opcoes.get(indice_de(&mapa, ID_PRANCHA)) {
                    Some(n) => n.clone(),
                    None => TODAS.to_owned(),
                };
                let guardada = Escolha {
                    prancha: escolha.clone(),
                    refazer_cortes: marcado_de(&mapa, ID_REFAZER_CORTES),
                    pdf: marcado_de(&mapa, ID_PDF),
                };
                if let Ok(mut guarda) = PENDENTE_REFAZER.lock() {
                    *guarda = Some((Instant::now(), guardada));
                }
                if escolha == TODAS {
                    CommandStep::Dispatch(COMANDO_REFAZER_EXECUTAR.into())
                } else {
                    CommandStep::Dispatch(COMANDO_REFAZER_JANELA.into())
                }
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Abre `TRS_ARMADURAPRANCHAREFAZER`. Sem prancha gravada, só dá a mensagem.
pub(crate) fn despachar_refazer(host: &mut dyn HostApi) {
    let registro = match ler_registro(host) {
        Ok(r) => r,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_REFAZER}: {motivo}"));
            return;
        }
    };
    if registro.pranchas.is_empty() {
        host.push_error(&format!(
            "{COMANDO_REFAZER}: nenhuma prancha gravada; use {COMANDO}"
        ));
        return;
    }
    let mut opcoes: Vec<String> = registro.pranchas.iter().map(|p| p.nome.clone()).collect();
    opcoes.push(TODAS.to_owned());
    host.start_interactive(Box::new(JanelaRefazer {
        opcoes,
        refazer_cortes: true,
        pdf: pdf_padrao(host),
    }));
}

/// Passo interno de `TRS_ARMADURAPRANCHAREFAZER_JANELA`: abre a edição da prancha escolhida, com os campos
/// gravados e as opções de refazer da primeira janela.
pub(crate) fn despachar_refazer_janela(host: &mut dyn HostApi) {
    let guardado = PENDENTE_REFAZER.lock().ok().and_then(|mut g| g.take());
    let Some((instante, escolha)) = guardado else {
        host.push_error(&format!(
            "{COMANDO_REFAZER_JANELA} é interno; use {COMANDO_REFAZER}"
        ));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "{COMANDO_REFAZER}: o pedido venceu; rode {COMANDO_REFAZER} de novo"
        ));
        return;
    }
    let registro = match ler_registro(host) {
        Ok(r) => r,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_REFAZER}: {motivo}"));
            return;
        }
    };
    let Some(prancha) = registro.pranchas.iter().find(|p| p.nome == escolha.prancha) else {
        host.push_error(&format!(
            "{COMANDO_REFAZER}: a prancha {} não existe",
            escolha.prancha
        ));
        return;
    };
    let cortes = match ler_cortes(host) {
        Ok(c) => c,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_REFAZER}: {motivo}"));
            return;
        }
    };
    let mut opcoes: Vec<String> = cortes.iter().map(|c| c.nome.clone()).collect();
    for nome in &prancha.cortes {
        if !opcoes.contains(nome) {
            opcoes.push(nome.clone());
        }
    }
    let campos = campos_da_prancha(prancha, &registro.obra, escolha.refazer_cortes, escolha.pdf);
    host.start_interactive(Box::new(JanelaPrancha {
        comando: COMANDO_REFAZER,
        campos,
        editando: Some(prancha.nome.clone()),
        opcoes_cortes: opcoes,
        registro,
        nova: None,
    }));
}

/// Passo interno de `TRS_ARMADURAPRANCHAREFAZER_EXECUTAR`: refaz todas as pranchas com a escolha «Todas».
pub(crate) fn executar_refazer(host: &mut dyn HostApi) {
    let guardado = PENDENTE_REFAZER.lock().ok().and_then(|mut g| g.take());
    let Some((instante, escolha)) = guardado else {
        host.push_error(&format!(
            "{COMANDO_REFAZER_EXECUTAR} é interno; use {COMANDO_REFAZER}"
        ));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "{COMANDO_REFAZER}: o pedido venceu; rode {COMANDO_REFAZER} de novo"
        ));
        return;
    }
    let registro = match ler_registro(host) {
        Ok(r) => r,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_REFAZER}: {motivo}"));
            return;
        }
    };
    let alvos: Vec<String> = registro.pranchas.iter().map(|p| p.nome.clone()).collect();
    if alvos.is_empty() {
        host.push_error(&format!(
            "{COMANDO_REFAZER}: nenhuma prancha gravada; use {COMANDO}"
        ));
        return;
    }
    executar_pedido(
        host,
        COMANDO_REFAZER,
        &PedidoDesenho {
            registro,
            alvos,
            refazer_cortes: escolha.refazer_cortes,
            pdf: escolha.pdf,
            automatico: Vec::new(),
            nova: None,
        },
    );
}

/// Janela de `TRS_ARMADURAPRANCHAAPAGAR`: a prancha a apagar (sem «Todas»).
pub(crate) struct JanelaApagar {
    nomes: Vec<String>,
}

impl InteractiveCommand for JanelaApagar {
    fn prompt(&self) -> String {
        COMANDO_APAGAR.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new(TITULO_APAGAR)
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_PRANCHA.to_owned(),
                    label: "Prancha".to_owned(),
                    options: self.nomes.clone(),
                    default_index: 0,
                }))
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "As folhas somem; os cortes ficam no desenho.".to_owned(),
                    align_h: None,
                })),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                let escolhido = self
                    .nomes
                    .get(indice_de(&mapa, ID_PRANCHA))
                    .cloned()
                    .unwrap_or_default();
                if let Ok(mut guarda) = PENDENTE_APAGAR.lock() {
                    *guarda = Some((Instant::now(), escolhido));
                }
                CommandStep::Dispatch(COMANDO_APAGAR_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Abre `TRS_ARMADURAPRANCHAAPAGAR`. Sem prancha gravada, só dá a mensagem.
pub(crate) fn despachar_apagar(host: &mut dyn HostApi) {
    let registro = match ler_registro(host) {
        Ok(r) => r,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_APAGAR}: {motivo}"));
            return;
        }
    };
    if registro.pranchas.is_empty() {
        host.push_error(&format!(
            "{COMANDO_APAGAR}: nenhuma prancha gravada; use {COMANDO}"
        ));
        return;
    }
    let nomes: Vec<String> = registro.pranchas.iter().map(|p| p.nome.clone()).collect();
    host.start_interactive(Box::new(JanelaApagar { nomes }));
}

/// Passo interno de `TRS_ARMADURAPRANCHAAPAGAR_EXECUTAR`: apaga a prancha escolhida, se o pedido vale.
pub(crate) fn executar_apagar(host: &mut dyn HostApi) {
    let guardado = PENDENTE_APAGAR.lock().ok().and_then(|mut g| g.take());
    let Some((instante, nome)) = guardado else {
        host.push_error(&format!(
            "{COMANDO_APAGAR_EXECUTAR} é interno; use {COMANDO_APAGAR}"
        ));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "{COMANDO_APAGAR}: o pedido venceu; rode {COMANDO_APAGAR} de novo"
        ));
        return;
    }
    apagar_prancha(host, COMANDO_APAGAR, &nome);
}

#[cfg(test)]
mod testes;

#[cfg(test)]
mod revisao_7d2;

#[cfg(test)]
mod testes_7d2e;

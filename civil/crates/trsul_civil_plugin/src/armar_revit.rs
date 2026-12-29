//! `TRS_ARMAR` numa peça do concreto do Revit (Parte 6D2b). O clique numa aresta do `TRS_CONCRETO3D` (ou numa barra da
//! armação `I:` dela) abre a janela de um sólido. A receita (pilar, viga, parede, laje ou placa) sai da forma, e a
//! janela deixa trocá-la. A armação vai para o XRecord `ARMADURA_PECAS` com a origem `I:<id>.<k>`, e leva duas chaves
//! internas: `_forma` (a assinatura da geometria, para achar a peça quando o Revit troca os números do IFC) e `_nome`
//! (o nome do Revit, para a exportação). Essas chaves nunca aparecem na janela nem passam de uma peça para outra.
//!
//! Os passos internos `TRS_ARMAR_REVIT_RECEITA` (abre a janela de outra receita, sem gravar) e
//! `TRS_ARMAR_REVIT_EXECUTAR` (calcula e grava) ficam fora de `COMANDOS_PUBLICOS`.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::concreto::PecaConcreto;
use aco_lista::conjunto::RegistroConjuntos;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{CommandStep, Handle, HostApi, InteractiveCommand};

use crate::armadura_concreto::ler_concreto_dwg;
use crate::armar::{self, Anterior, Gravado};
use crate::armar_avisos;
use crate::armar_dwg::{self, DadosPeca, Lido, OrigemPeca, TipoArmacao};
use crate::armar_ifc::{self, Assinatura, SolidoIfc};
use crate::armar_peca::{self, Campo};
use crate::barra;
use crate::concreto_3d::{self, NAO_CONFERE, Parte};
use crate::conjunto_dwg;
use crate::conjunto_janela::{self, CampoJanela};
use crate::projeto::vencido;
use crate::traspasse_plano;

/// Passo interno: abre a janela da outra receita escolhida, sem gravar.
pub(crate) const COMANDO_RECEITA: &str = "TRS_ARMAR_REVIT_RECEITA";
/// Passo interno: calcula e grava a armação da peça do Revit com a resposta guardada.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ARMAR_REVIT_EXECUTAR";
/// Chave interna: a assinatura da geometria do sólido (`Assinatura::para_texto`).
pub(crate) const CHAVE_FORMA: &str = "_forma";
/// Chave interna: o nome do Revit (aparado, sem controle, até 60 caracteres).
pub(crate) const CHAVE_NOME: &str = "_nome";
/// Id do campo de escolha da receita na janela.
const ID_RECEITA: &str = "receita";
/// Rótulo do campo de escolha da receita.
const ROTULO_RECEITA: &str = "Receita (proposta pela forma da peça)";
/// Texto depois da escolha da receita, quando há mais de uma.
const AJUDA_TROCA: &str = "Trocar a receita e confirmar abre a janela dela.";
/// Prefixo das mensagens do comando.
const COMANDO: &str = armar::COMANDO;
/// Recusa de uma receita que o sólido não tem.
const SEM_RECEITA: &str = "esta peça não tem a receita de ";
/// Texto de uma armação que não acha mais o sólido (erro (d)).
const SEM_PECA: &str = "a peça desta armação não está no concreto do desenho (IFC reimportado?); apague a armação com TRS_ARMARAPAGAR e arme a peça de novo";
/// Recusa de uma barra cuja peça já tem outra armação (a desta barra é antiga).
const JA_TEM_OUTRA: &str =
    "a peça desta barra já tem outra armação; apague a desta barra com TRS_ARMARAPAGAR";
/// Recusa quando o concreto do desenho mudou entre a janela e a gravação.
const MUDOU_NA_JANELA: &str = "a peça ou a armação dela mudou desde que a janela abriu; nada mudou agora; rode TRS_ARMAR e clique nela de novo";
/// Fração mínima do volume da menor caixa que duas caixas têm em comum para valerem como a mesma peça que mudou. Peças
/// encostadas (topo com topo, ou parede no canto da outra) ficam abaixo dela.
const SOBREPOSICAO_MINIMA: f64 = 0.10;
/// Caracteres do início do nome do Revit que ficam quando ele passa do limite.
const NOME_INICIO: usize = 35;
/// Reticências entre o início e o fim do nome cortado.
const NOME_CORTE: &str = "…";
/// Texto da ajuda da placa em pé (a laje deitada usa a de `armar::ajuda_de`).
const AJUDA_PLACA_EM_PE: &str = "Placa em pé: a direção 1 é horizontal com ângulo 0. Malha nos dois lados (o nome do lado diz para que eixo ele olha), em volta dos vãos; o traspasse vazio é calculado pela bitola e pelo fck, e 0 não emenda. Com fôrma deslizante, digite o traspasse: o calculado sai curto.";
/// Texto da ajuda da parede.
const AJUDA_PAREDE: &str = "Parede: verticais por fora e horizontais por dentro em cada lado (o nome do lado diz para que eixo ele olha), sem pé na fundação. O traspasse vazio é calculado pela bitola e pelo fck, e 0 não emenda.";

/// Pedido de troca de receita, entre a janela e o passo que abre a janela nova.
#[derive(Debug, Clone)]
struct Troca {
    origem: String,
    tipo: TipoArmacao,
    /// Geometria da janela de onde veio a troca.
    forma: Assinatura,
}

/// Resposta da janela, entre a janela e a gravação: origem, receita (ou o erro do índice) e campos (sem a receita).
#[derive(Debug, Clone)]
struct Resposta {
    origem: String,
    tipo: Result<TipoArmacao, String>,
    campos: Vec<(String, CampoJanela)>,
    vista: Vista,
}

/// O que a janela mostrou: a geometria do sólido e a armação achada (id da linha e último conjunto). A gravação confere
/// os dois: entre a janela e ela o IFC pode ter sido reimportado, com o mesmo número em outra peça.
#[derive(Debug, Clone, Copy)]
struct Vista {
    forma: Assinatura,
    armacao: Option<(u32, u32)>,
}

impl Vista {
    /// `true` se a janela mostrou este sólido (com estes vãos) e esta armação.
    fn confere(&self, forma: &Assinatura, achada: Option<&DadosPeca>) -> bool {
        self.forma.iguais(forma) && self.armacao == achada.map(|a| (a.id, a.ultimo))
    }
}

/// Troca de receita pendente, com a hora.
static TROCA: Mutex<Option<(Instant, Troca)>> = Mutex::new(None);
/// Resposta pendente, com a hora.
static RESPOSTA: Mutex<Option<(Instant, Resposta)>> = Mutex::new(None);

/// Um sólido do Revit na seleção: o texto da origem (`<id>.<k>` ou o texto da armação) e o sólido, se achou.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    /// Texto para a lista de «não armadas».
    pub(crate) texto: String,
    /// `(índice da peça, k)` do sólido, ou a recusa de achá-lo (sem o prefixo do comando).
    pub(crate) solido: Result<(usize, usize), String>,
}

/// As peças do Revit da seleção, sem repetir sólido, e o concreto lido para resolvê-las.
#[derive(Debug, Clone)]
pub(crate) struct DoRevit {
    /// Um item por sólido (ou por texto, se não achou o sólido).
    pub(crate) itens: Vec<Item>,
    /// O concreto do desenho, como foi lido.
    pub(crate) pecas: Vec<PecaConcreto>,
}

/// Ligação entre a armação achada e o sólido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ligacao {
    /// A armação tem a origem deste sólido. `vaos`: os vãos mudaram desde a armação.
    Mesma { vaos: bool },
    /// A armação é desta peça, mas com outro número do IFC (`antiga` é a origem guardada). `vaos` como em `Mesma`.
    Renumerada { antiga: String, vaos: bool },
    /// A armação tem a origem deste sólido, mas a peça mudou (medidas ou posição).
    Mudou,
}

/// Chave de um campo do XRecord que é interna (`_…`): não vai à janela nem a outra peça.
pub(crate) fn sem_chaves_do_revit(campos: &[(String, CampoJanela)]) -> Vec<(String, CampoJanela)> {
    campos
        .iter()
        .filter(|(chave, _)| !chave.starts_with('_'))
        .cloned()
        .collect()
}

/// Padrões que uma armação achada em outra peça empresta (a «janela lembra o último»), sem as chaves `_…` do Revit. O
/// ângulo da direção 1 volta ao padrão da tabela se a peça de destino é do Revit, ou se a armação é de peça do Revit:
/// ele é medido de X (laje deitada) ou da horizontal (placa em pé), e não serve de uma peça para a outra. Entre peças
/// BIM ele passa como antes.
pub(crate) fn padroes_para_outra_peca(
    dados: &DadosPeca,
    destino_e_do_revit: bool,
) -> Vec<(String, CampoJanela)> {
    let mut campos = sem_chaves_do_revit(&dados.campos);
    // Peça nova nunca herda número de traspasse (serve também às peças BIM); o fck guardado passa para a próxima.
    traspasse_plano::para_outra_peca(&mut campos);
    if destino_e_do_revit || matches!(dados.origem, OrigemPeca::Ifc(_)) {
        let tabela = armar_peca::padroes_da_tabela(&armar_peca::campos_do(dados.tipo));
        let padrao = tabela
            .iter()
            .find(|(chave, _)| chave.as_str() == crate::malha_plano::ID_ANGULO)
            .map(|(_, valor)| valor.clone());
        if let (Some(padrao), Some((_, valor))) = (
            padrao,
            campos
                .iter_mut()
                .find(|(chave, _)| chave.as_str() == crate::malha_plano::ID_ANGULO),
        ) {
            *valor = padrao;
        }
    }
    campos
}

/// Texto que vai na linha para o sólido: `#803.0`.
pub(crate) fn origem_do(peca: &PecaConcreto, k: usize) -> String {
    format!("{}.{k}", peca.id)
}

/// Mensagem sem o prefixo do comando recebe o prefixo; a que já o tem fica como está.
fn com_prefixo(motivo: String) -> String {
    if motivo.starts_with("TRS_ARMAR: ") {
        motivo
    } else {
        format!("{COMANDO}: {motivo}")
    }
}

/// Nome do Revit para o XRecord: sem caractere de controle, aparado e até 60 caracteres. O que passa disso perde o meio, e
/// não o fim: é no fim que o Revit põe o número do elemento, que separa duas peças do mesmo tipo na exportação.
pub(crate) fn nome_do_revit(nome: &str) -> String {
    let sem_controle: String = nome.chars().filter(|c| !c.is_control()).collect();
    let aparado = sem_controle.trim();
    let total = aparado.chars().count();
    if total <= conjunto_janela::MAX_NOME_PECA {
        return aparado.to_owned();
    }
    let do_fim = conjunto_janela::MAX_NOME_PECA.saturating_sub(NOME_INICIO + 1);
    let inicio: String = aparado.chars().take(NOME_INICIO).collect();
    let fim: String = aparado.chars().skip(total.saturating_sub(do_fim)).collect();
    format!("{inicio}{NOME_CORTE}{fim}")
}

/// Texto da forma guardada (`_forma`) de uma armação, como está nela; vazio se a armação não a tem (BIM).
pub(crate) fn forma_texto(dados: &DadosPeca) -> String {
    dados
        .campos
        .iter()
        .find_map(|(chave, campo)| match campo {
            CampoJanela::Texto(texto) if chave == CHAVE_FORMA => Some(texto.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Forma guardada (`_forma`) de uma armação, se ela se lê.
pub(crate) fn forma_de(dados: &DadosPeca) -> Option<Assinatura> {
    dados.campos.iter().find_map(|(chave, campo)| match campo {
        CampoJanela::Texto(texto) if chave == CHAVE_FORMA => Assinatura::de_texto(texto),
        _ => None,
    })
}

/// Armações `I:` com conjunto no registro (a mesma regra de `tem_conjunto`).
fn armacoes_do_revit<'a>(
    lido: &'a Lido,
    registro: &'a RegistroConjuntos,
) -> impl Iterator<Item = &'a DadosPeca> + 'a {
    lido.legiveis.iter().filter(move |p| {
        matches!(p.origem, OrigemPeca::Ifc(_)) && registro.conjuntos.iter().any(|c| p.contem(c.id))
    })
}

/// Assinaturas de todos os sólidos do concreto: `[peça][k]`. Calculadas uma vez por comando, e usadas por armação.
pub(crate) type Sinais = Vec<Vec<Option<Assinatura>>>;

/// As assinaturas de todos os sólidos de `pecas`.
pub(crate) fn sinais_de(pecas: &[PecaConcreto]) -> Sinais {
    pecas
        .iter()
        .map(|peca| {
            (0..peca.solidos.len())
                .map(|k| armar_ifc::assinatura(peca, k))
                .collect()
        })
        .collect()
}

/// Cada sólido com assinatura: `(índice da peça, k, assinatura)`.
pub(crate) fn cada_solido(sinais: &Sinais) -> impl Iterator<Item = (usize, usize, &Assinatura)> {
    sinais.iter().enumerate().flat_map(|(i, da_peca)| {
        da_peca
            .iter()
            .enumerate()
            .filter_map(move |(k, sinal)| sinal.as_ref().map(|s| (i, k, s)))
    })
}

/// `true` se algum sólido tem a assinatura que casa com `forma`.
fn casa_algum_solido(sinais: &Sinais, forma: &Assinatura) -> bool {
    cada_solido(sinais).any(|(_, _, sinal)| forma.mesma_peca(sinal))
}

/// Volume em comum de duas caixas, dividido pelo da menor e pelo da união: `(da menor, da união)`, de 0 a 1.
fn sobreposicao(a: [f64; 6], b: [f64; 6]) -> (f64, f64) {
    let ([ax, ay, az, bx, by, bz], [cx, cy, cz, dx, dy, dz]) = (a, b);
    let comum = |p: f64, q: f64, r: f64, s: f64| (q.min(s) - p.max(r)).max(0.0);
    let dentro = comum(ax, bx, cx, dx) * comum(ay, by, cy, dy) * comum(az, bz, cz, dz);
    let (va, vb) = (
        (bx - ax) * (by - ay) * (bz - az),
        (dx - cx) * (dy - cy) * (dz - cz),
    );
    if va <= 0.0 || vb <= 0.0 {
        return (0.0, 0.0);
    }
    (dentro / va.min(vb), dentro / (va + vb - dentro))
}

/// Nome do Revit guardado numa armação (`_nome`), se há e não é vazio.
pub(crate) fn nome_de(dados: &DadosPeca) -> Option<&str> {
    dados.campos.iter().find_map(|(chave, campo)| match campo {
        CampoJanela::Texto(texto) if chave == CHAVE_NOME && !texto.is_empty() => {
            Some(texto.as_str())
        }
        _ => None,
    })
}

/// O sólido de hoje de uma armação ÓRFÃ (a forma guardada não casa com sólido nenhum: a peça mudou, ou saiu do IFC).
/// O número do IFC sozinho não serve: ao reexportar, o Revit dá o número velho a outra peça. Vale o nome (que no Revit
/// traz o número do elemento): se há peça com o nome guardado, só ela pode ser a dona; se não há, só a de mesma origem.
/// Em qualquer caso a caixa antiga e a nova têm de ter volume em comum; entre várias, a mais parecida.
fn dono_da_orfa(
    dados: &DadosPeca,
    forma: &Assinatura,
    pecas: &[PecaConcreto],
    sinais: &Sinais,
) -> Option<(usize, usize)> {
    let nomes: Vec<String> = pecas.iter().map(|p| nome_do_revit(&p.nome)).collect();
    let guardado = nome_de(dados);
    let nome_vive = guardado.is_some_and(|n| nomes.iter().any(|x| x == n));
    cada_solido(sinais)
        .filter(|(i, k, _)| {
            if nome_vive {
                nomes.get(*i).map(String::as_str) == guardado
            } else {
                pecas
                    .get(*i)
                    .is_some_and(|p| origem_do(p, *k) == dados.origem.texto())
            }
        })
        .filter_map(|(i, k, sinal)| {
            let (da_menor, da_uniao) = sobreposicao(forma.caixa, sinal.caixa);
            (da_menor >= SOBREPOSICAO_MINIMA).then_some((i, k, da_uniao))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(i, k, _)| (i, k))
}

/// [`armacao_com_sinais`] para um sólido só.
#[cfg(test)]
pub(crate) fn armacao_do_solido(
    lido: &Lido,
    registro: &RegistroConjuntos,
    pecas: &[PecaConcreto],
    i: usize,
    k: usize,
) -> Option<(DadosPeca, Ligacao)> {
    armacao_com_sinais(lido, registro, pecas, &sinais_de(pecas), i, k)
}

/// A conta da armação de um sólido, com as assinaturas já calculadas (o apagar pergunta por centenas de sólidos). Ordem:
/// (1) a de `_forma` que casa com a do sólido (a de origem igual, senão a de maior `ultimo`); (2) a órfã de que este
/// sólido é o dono (ver [`dono_da_orfa`]), ou a de origem igual sem `_forma`: `Mudou`; (3) nenhuma, é peça nova.
pub(crate) fn armacao_com_sinais(
    lido: &Lido,
    registro: &RegistroConjuntos,
    pecas: &[PecaConcreto],
    sinais: &Sinais,
    i: usize,
    k: usize,
) -> Option<(DadosPeca, Ligacao)> {
    let peca = pecas.get(i)?;
    let sinal = sinais.get(i)?.get(k)?.as_ref()?;
    let origem = OrigemPeca::Ifc(origem_do(peca, k));
    let ativas: Vec<&DadosPeca> = armacoes_do_revit(lido, registro).collect();
    let casa = |p: &&DadosPeca| forma_de(p).is_some_and(|f| f.mesma_peca(sinal));
    let de_forma = ativas
        .iter()
        .copied()
        .filter(casa)
        .max_by_key(|p| (p.origem == origem, p.ultimo));
    if let Some(dados) = de_forma {
        let vaos = forma_de(dados).is_some_and(|f| !f.iguais(sinal));
        let ligacao = if dados.origem == origem {
            Ligacao::Mesma { vaos }
        } else {
            Ligacao::Renumerada {
                antiga: dados.origem.texto().to_owned(),
                vaos,
            }
        };
        return Some(((*dados).clone(), ligacao));
    }
    ativas
        .iter()
        .copied()
        .filter(|p| match forma_de(p) {
            None => p.origem == origem,
            Some(forma) => {
                !casa_algum_solido(sinais, &forma)
                    && dono_da_orfa(p, &forma, pecas, sinais) == Some((i, k))
            }
        })
        .max_by_key(|p| (p.origem == origem, p.ultimo))
        .map(|dados| (dados.clone(), Ligacao::Mudou))
}

/// Armações órfãs que podem ser a antiga deste sólido e que confirmar a janela NÃO tira (`achada` é a que sai): a que
/// está no lugar dele, e a do nome dele (se só esta peça tem o nome: ela andou). Quem arma por cima delas dobra o aço, então a janela avisa.
fn orfas_do_lugar(
    lido: &Lido,
    registro: &RegistroConjuntos,
    pecas: &[PecaConcreto],
    sinais: &Sinais,
    (i, k): (usize, usize),
    achada: Option<&DadosPeca>,
) -> Vec<DadosPeca> {
    let (Some(peca), Some(sinal)) = (
        pecas.get(i),
        sinais
            .get(i)
            .and_then(|s| s.get(k))
            .and_then(Option::as_ref),
    ) else {
        return Vec::new();
    };
    let nome = nome_do_revit(&peca.nome);
    let nome_unico = pecas
        .iter()
        .filter(|p| nome_do_revit(&p.nome) == nome)
        .count()
        == 1;
    armacoes_do_revit(lido, registro)
        .filter(|p| achada.is_none_or(|a| a.id != p.id))
        .filter(|p| {
            let Some(forma) = forma_de(p) else {
                return false;
            };
            if casa_algum_solido(sinais, &forma)
                || dono_da_orfa(p, &forma, pecas, sinais).is_some_and(|d| d != (i, k))
            {
                return false;
            }
            let no_lugar = sobreposicao(forma.caixa, sinal.caixa).0 >= SOBREPOSICAO_MINIMA;
            no_lugar || (nome_unico && nome_de(p) == Some(nome.as_str()))
        })
        .cloned()
        .collect()
}

/// `true` se há linha ILEGÍVEL deste sólido com conjunto no registro (ver [`armar_dwg::ilegivel_da_origem`]). A linha
/// que não se lê pode ter a `_forma` legível: ela diz a peça mesmo que o número do IFC tenha mudado. Sem ela, vale a
/// origem.
pub(crate) fn ilegivel_do_solido(
    lido: &Lido,
    registro: &RegistroConjuntos,
    origem: &OrigemPeca,
    sinal: &Assinatura,
) -> bool {
    lido.ilegiveis.iter().any(|linha| {
        let forma =
            linha
                .split(['|', ';'])
                .find_map(|pedaco| match conjunto_janela::ler_campo(pedaco) {
                    Ok((chave, CampoJanela::Texto(texto))) if chave == CHAVE_FORMA => {
                        Assinatura::de_texto(&texto)
                    }
                    _ => None,
                });
        let so_esta = Lido {
            legiveis: Vec::new(),
            ilegiveis: vec![linha.clone()],
            nao_texto: Vec::new(),
        };
        match forma {
            Some(forma) if !forma.mesma_peca(sinal) => false,
            Some(_) => linha.split('|').nth(2).is_some_and(|texto| {
                texto.strip_prefix("I:").is_some_and(|t| {
                    armar_dwg::ilegivel_da_origem(
                        &so_esta,
                        registro,
                        &OrigemPeca::Ifc(t.to_owned()),
                    )
                })
            }),
            None => armar_dwg::ilegivel_da_origem(&so_esta, registro, origem),
        }
    })
}

/// Acha o sólido de uma armação `I:` (clique numa barra): (a) a origem existe e casa com `_forma`; (b) qualquer sólido
/// que casa, o 1º; (c) o dono da armação órfã (ver [`dono_da_orfa`]); (d) erro.
pub(crate) fn solido_da_armacao(
    dados: &DadosPeca,
    pecas: &[PecaConcreto],
) -> Result<(usize, usize), String> {
    solido_da_armacao_com(dados, pecas, &sinais_de(pecas))
}

/// [`solido_da_armacao`] com as assinaturas já calculadas (`sinais` de `pecas`): a leitura de uma prancha de peça
/// as usa para todas as armações do comando.
pub(crate) fn solido_da_armacao_com(
    dados: &DadosPeca,
    pecas: &[PecaConcreto],
    sinais: &Sinais,
) -> Result<(usize, usize), String> {
    let sem_peca = || SEM_PECA.to_owned();
    let forma = forma_de(dados).ok_or_else(sem_peca)?;
    let que_casam: Vec<(usize, usize)> = cada_solido(sinais)
        .filter(|(_, _, sinal)| forma.mesma_peca(sinal))
        .map(|(i, k, _)| (i, k))
        .collect();
    que_casam
        .iter()
        .find(|(i, k)| {
            pecas
                .get(*i)
                .is_some_and(|p| origem_do(p, *k) == dados.origem.texto())
        })
        .or_else(|| que_casam.first())
        .copied()
        .or_else(|| dono_da_orfa(dados, &forma, pecas, sinais))
        .ok_or_else(sem_peca)
}

/// [`solido_da_armacao`], e a armação da barra clicada tem de ser a que a janela desse sólido vai trocar. Se a peça já
/// tem outra, rearmar trocaria a outra e deixaria esta: é recusa, com o caminho.
fn solido_da_barra(
    lido: &Lido,
    registro: &RegistroConjuntos,
    dados: &DadosPeca,
    pecas: &[PecaConcreto],
) -> Result<(usize, usize), String> {
    let (i, k) = solido_da_armacao(dados, pecas)?;
    match armacao_com_sinais(lido, registro, pecas, &sinais_de(pecas), i, k) {
        Some((achada, _)) if achada.id != dados.id => Err(JA_TEM_OUTRA.to_owned()),
        _ => Ok((i, k)),
    }
}

/// Posição da peça e o `k` de uma origem `<id>.<k>` que ainda existe no concreto.
fn localizar(pecas: &[PecaConcreto], origem: &str) -> Option<(usize, usize)> {
    let (id, k) = armar_ifc::ler_origem_ifc(origem)?;
    let i = pecas.iter().position(|p| p.id == id)?;
    let peca = pecas.get(i)?;
    (k < peca.solidos.len()).then_some((i, k))
}

/// Lê o concreto e as armações do desenho para a resolução de sólidos da seleção: barras `I:` e arestas do concreto.
/// Sem arestas nem barras `I:`, nada é lido. Os erros saem sem o prefixo (quem chama põe o do comando dele). Itens iguais (mesmo sólido, ou mesmo texto sem sólido) saem uma vez só.
pub(crate) fn da_selecao(host: &dyn HostApi, selecao: &[Handle]) -> Result<DoRevit, String> {
    let desenho = host.document();
    let tem_aresta = selecao
        .iter()
        .any(|h| concreto_3d::carimbo_do_concreto(host, *h).is_some());
    let tem_barra = selecao.iter().any(|h| {
        desenho
            .get_entity(*h)
            .and_then(conjunto_dwg::id_do_carimbo)
            .is_some()
    });
    if !tem_aresta && !tem_barra {
        return Ok(DoRevit {
            itens: Vec::new(),
            pecas: Vec::new(),
        });
    }
    let pecas = ler_concreto_dwg(host)?;
    let lido = armar_dwg::ler(host)?;
    let registro = conjunto_dwg::ler_registro(host)?;
    let mut itens: Vec<Item> = Vec::new();
    let mut vistos: BTreeSet<String> = BTreeSet::new();
    for handle in selecao {
        let item = if let Some(carimbo) = concreto_3d::carimbo_do_concreto(host, *handle) {
            let solido = concreto_3d::solido_do_clique(host, *handle, &pecas)
                .and_then(|achado| achado.ok_or_else(|| NAO_CONFERE.to_owned()));
            Item {
                texto: carimbo.peca,
                solido,
            }
        } else {
            let Some(cid) = desenho
                .get_entity(*handle)
                .and_then(conjunto_dwg::id_do_carimbo)
            else {
                continue;
            };
            let achada = armacoes_do_revit(&lido, &registro)
                .find(|p| p.contem(cid))
                .cloned();
            let Some(dados) = achada else {
                continue;
            };
            Item {
                texto: dados.origem.texto().to_owned(),
                solido: solido_da_barra(&lido, &registro, &dados, &pecas),
            }
        };
        let chave = match &item.solido {
            Ok((i, k)) => format!("S{i}.{k}"),
            Err(_) => format!("T{}", item.texto),
        };
        if vistos.insert(chave) {
            itens.push(item);
        }
    }
    Ok(DoRevit { itens, pecas })
}

/// Chave de um par (peça, parte): id da peça, se é vão, e o índice (sólido ou vão).
type ChaveAresta = (String, bool, usize);

/// Resultado de [`solidos_das_arestas`]: o concreto lido, os `(índice da peça, k)` e as arestas desatualizadas.
pub(crate) type Arestas = (Vec<PecaConcreto>, Vec<(usize, usize)>, usize);

/// Arestas do concreto da seleção, para apagar: `(índice da peça, k)` de cada aresta que confere, e quantas arestas
/// estão desatualizadas. O erro sai sem prefixo. Cada par (peça, parte) é conferido até a 1ª aresta dele conferir; as seguintes do mesmo par
/// usam o resultado. Aresta de vão em peça de vários sólidos é ignorada.
pub(crate) fn solidos_das_arestas(
    host: &dyn HostApi,
    selecao: &[Handle],
) -> Result<Arestas, String> {
    let mut arestas: Vec<Handle> = Vec::new();
    for h in selecao {
        if concreto_3d::carimbo_do_concreto(host, *h).is_some() {
            arestas.push(*h);
        }
    }
    if arestas.is_empty() {
        return Ok((Vec::new(), Vec::new(), 0));
    }
    let pecas = ler_concreto_dwg(host)?;
    let mut aceitos: Vec<(ChaveAresta, (usize, usize))> = Vec::new();
    let mut solidos: Vec<(usize, usize)> = Vec::new();
    let mut desatualizadas = 0usize;
    for handle in arestas {
        let Some(carimbo) = concreto_3d::carimbo_do_concreto(host, handle) else {
            continue;
        };
        let chave = match carimbo.parte {
            Parte::Solido(n) => (carimbo.peca.clone(), false, n),
            Parte::Abertura(n) => (carimbo.peca.clone(), true, n),
        };
        if let Some((_, ik)) = aceitos.iter().find(|(c, _)| *c == chave) {
            solidos.push(*ik);
            continue;
        }
        match concreto_3d::solido_do_clique(host, handle, &pecas) {
            Ok(Some(ik)) => {
                aceitos.push((chave, ik));
                solidos.push(ik);
            }
            Ok(None) => {}
            Err(motivo) if motivo == NAO_CONFERE => desatualizadas += 1,
            Err(_) => {}
        }
    }
    Ok((pecas, solidos, desatualizadas))
}

/// Trata o clique de `TRS_ARMAR` numa peça do Revit: aresta do `TRS_CONCRETO3D` ou barra `I:`. `true` se o clique era
/// dessas (e a janela ou o erro já saiu); `false` para qualquer outro objeto.
pub(crate) fn tratar_clique(host: &mut dyn HostApi, handle: Handle) -> bool {
    if concreto_3d::carimbo_do_concreto(host, handle).is_some() {
        match ler_concreto_dwg(host) {
            Err(motivo) => host.push_error(&com_prefixo(motivo)),
            Ok(pecas) => match concreto_3d::solido_do_clique(host, handle, &pecas) {
                Ok(Some((i, k))) => abrir_solido(host, &pecas, i, k),
                Ok(None) => {}
                Err(motivo) => host.push_error(&com_prefixo(motivo)),
            },
        }
        return true;
    }
    let Some(cid) = host
        .document()
        .get_entity(handle)
        .and_then(conjunto_dwg::id_do_carimbo)
    else {
        return false;
    };
    let lido = match armar_dwg::ler(host) {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&com_prefixo(motivo));
            return true;
        }
    };
    let registro = match conjunto_dwg::ler_registro(host) {
        Ok(registro) => registro,
        Err(motivo) => {
            host.push_error(&com_prefixo(motivo));
            return true;
        }
    };
    let achada = armacoes_do_revit(&lido, &registro)
        .find(|p| p.contem(cid))
        .cloned();
    let Some(dados) = achada else {
        return false;
    };
    match ler_concreto_dwg(host).and_then(|pecas| {
        solido_da_barra(&lido, &registro, &dados, &pecas).map(|(i, k)| (pecas, i, k))
    }) {
        Ok((pecas, i, k)) => abrir_solido(host, &pecas, i, k),
        Err(motivo) => host.push_error(&com_prefixo(motivo)),
    }
    true
}

/// Texto da peça na mensagem: «nome curto», e «(sólido k de n)» se a peça tem mais de um sólido.
fn texto_do_solido(s: &SolidoIfc) -> String {
    let nome = format!("«{}»", armar_ifc::nome_curto(&s.nome));
    if s.solidos > 1 {
        format!("{nome} (sólido {} de {})", s.k + 1, s.solidos)
    } else {
        nome
    }
}

/// Primeira letra em maiúscula (para os nomes das opções da receita).
fn maiuscula(texto: &str) -> String {
    let mut letras = texto.chars();
    match letras.next() {
        Some(primeira) => primeira.to_uppercase().chain(letras).collect(),
        None => String::new(),
    }
}

/// Ajuda no fim da janela, própria da receita.
fn ajuda(s: &SolidoIfc, tipo: TipoArmacao) -> String {
    match tipo {
        TipoArmacao::Pilar => armar::ajuda_de(TipoArmacao::Pilar).to_owned(),
        TipoArmacao::Viga => armar::ajuda_de(TipoArmacao::Viga).to_owned(),
        TipoArmacao::Parede => AJUDA_PAREDE.to_owned(),
        _ => {
            if armar_ifc::nome_da_receita(s, TipoArmacao::Laje) == "laje" {
                armar::ajuda_de(TipoArmacao::Laje).to_owned()
            } else {
                AJUDA_PLACA_EM_PE.to_owned()
            }
        }
    }
}

/// Janela de um sólido do Revit: o que mostrar e o que guardar ao confirmar.
pub(crate) struct JanelaRevit {
    /// Origem do sólido (`<id>.<k>`), para achar a peça ao confirmar.
    origem: String,
    /// A geometria e a armação que esta janela mostra: a gravação confere.
    vista: Vista,
    /// Receita da janela.
    tipo: TipoArmacao,
    /// Receitas que valem para o sólido, na ordem da escolha.
    receitas: Vec<TipoArmacao>,
    /// Título da janela.
    titulo: String,
    /// Textos no alto (a 1ª linha e os avisos).
    topo: Vec<String>,
    /// Opções da escolha de receita (nomes com inicial maiúscula).
    opcoes: Vec<String>,
    /// Campos da receita.
    campos: Vec<Campo>,
    /// Padrões dos campos (sem as chaves internas).
    padroes: Vec<(String, CampoJanela)>,
    /// Ajuda do fim.
    ajuda: String,
    /// Avisos (também em `push_info`, com o prefixo do comando).
    avisos: Vec<String>,
}

impl InteractiveCommand for JanelaRevit {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let mut def = DialogDef::new(self.titulo.as_str());
        for texto in &self.topo {
            def = def.with_row(DialogRow::single(DialogControl::InfoText {
                text: texto.clone(),
                align_h: None,
            }));
        }
        if self.receitas.len() > 1 {
            let padrao = self
                .receitas
                .iter()
                .position(|t| *t == self.tipo)
                .unwrap_or(0);
            def = def.with_row(DialogRow::single(DialogControl::Choice {
                id: ID_RECEITA.into(),
                label: ROTULO_RECEITA.into(),
                options: self.opcoes.clone(),
                default_index: padrao,
            }));
            def = def.with_row(DialogRow::single(DialogControl::InfoText {
                text: AJUDA_TROCA.into(),
                align_h: None,
            }));
        }
        for linha in armar::linhas_dos_campos(&self.campos, &self.padroes) {
            def = def.with_row(linha);
        }
        Some(def.with_row(DialogRow::single(DialogControl::InfoText {
            text: self.ajuda.clone(),
            align_h: None,
        })))
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        let mapa = match response {
            DialogResponse::Submitted(mapa) => mapa,
            DialogResponse::Cancelled => return CommandStep::Cancel,
        };
        let escolhida = match mapa.get(ID_RECEITA) {
            Some(DialogValue::Choice { index, .. }) => self
                .receitas
                .get(*index)
                .copied()
                .ok_or_else(|| format!("{COMANDO}: índice de receita fora da lista")),
            _ => Ok(self.tipo),
        };
        let mut campos = conjunto_janela::campos_do_mapa(&mapa);
        campos.retain(|(chave, _)| chave != ID_RECEITA);
        let agora = Instant::now();
        match escolhida {
            Ok(tipo) if tipo != self.tipo => {
                if let Ok(mut guarda) = TROCA.lock() {
                    *guarda = Some((
                        agora,
                        Troca {
                            origem: self.origem.clone(),
                            tipo,
                            forma: self.vista.forma,
                        },
                    ));
                }
                CommandStep::Dispatch(COMANDO_RECEITA.into())
            }
            tipo => {
                guardar_resposta(
                    agora,
                    Resposta {
                        origem: self.origem.clone(),
                        tipo,
                        campos,
                        vista: self.vista,
                    },
                );
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
        }
    }
}

/// Guarda a resposta da janela com a hora de agora.
fn guardar_resposta(agora: Instant, resposta: Resposta) {
    if let Ok(mut guarda) = RESPOSTA.lock() {
        *guarda = Some((agora, resposta));
    }
}

/// Assinatura do sólido, ou o erro (com o prefixo) de geometria que não se lê.
fn sinal_do(sinais: &Sinais, i: usize, k: usize) -> Result<Assinatura, String> {
    sinais
        .get(i)
        .and_then(|da_peca| da_peca.get(k))
        .copied()
        .flatten()
        .ok_or_else(|| format!("{COMANDO}: a geometria da peça não se lê"))
}

/// Janela e avisos de um sólido, com a receita pedida (ou a da armação achada, ou a proposta). Erro sai com o prefixo.
fn preparar(
    host: &dyn HostApi,
    pecas: &[PecaConcreto],
    i: usize,
    k: usize,
    escolhida: Option<TipoArmacao>,
) -> Result<JanelaRevit, String> {
    let peca = pecas
        .get(i)
        .ok_or_else(|| format!("{COMANDO}: peça do concreto fora da lista"))?;
    let s = armar_ifc::solido_ifc(peca, k).map_err(com_prefixo)?;
    let origem = s.origem_texto();
    armar_dwg::validar_id_peca(&origem).map_err(com_prefixo)?;
    let lido = armar_dwg::ler(host).map_err(com_prefixo)?;
    let registro = conjunto_dwg::ler_registro(host).map_err(com_prefixo)?;
    let sinais = sinais_de(pecas);
    let forma = sinal_do(&sinais, i, k)?;
    if ilegivel_do_solido(&lido, &registro, &OrigemPeca::Ifc(origem.clone()), &forma) {
        return Err(armar::recusa_ilegivel(&origem));
    }
    let receitas = armar_ifc::receitas(&s);
    let achada = armacao_com_sinais(&lido, &registro, pecas, &sinais, i, k);
    let tipo = match escolhida {
        Some(tipo) => tipo,
        None => match &achada {
            Some((dados, _)) if receitas.contains(&dados.tipo) => dados.tipo,
            _ => armar_ifc::proposta(&s),
        },
    };
    if !receitas.contains(&tipo) {
        return Err(format!(
            "{COMANDO}: {SEM_RECEITA}{}",
            armar_ifc::nome_da_receita(&s, tipo)
        ));
    }
    let rearmar = achada.as_ref().is_some_and(|(dados, _)| dados.tipo == tipo);
    let padroes = match achada.as_ref().filter(|(dados, _)| dados.tipo == tipo) {
        Some((dados, _)) => sem_chaves_do_revit(&dados.campos),
        None => match armar_dwg::ultima_do_tipo(&lido, &registro, tipo) {
            Some(ultima) => padroes_para_outra_peca(ultima, true),
            None => armar_peca::padroes_da_tabela(&armar_ifc::campos_da_receita(&s, tipo)),
        },
    };
    let mut avisos: Vec<String> = Vec::new();
    if let Some((dados, ligacao)) = &achada {
        if !receitas.contains(&dados.tipo) {
            avisos.push(format!(
                "a armação guardada é de {}, que não serve mais a esta peça; ao confirmar, ela é trocada",
                dados.tipo.texto()
            ));
        }
        let vaos_msg = "os vãos da peça mudaram desde a armação; ao confirmar, a armação é trocada";
        match ligacao {
            Ligacao::Mesma { vaos } => {
                if *vaos {
                    avisos.push(vaos_msg.to_owned());
                }
            }
            Ligacao::Renumerada { antiga, vaos } => {
                avisos.push(format!(
                    "a armação desta peça foi feita com outro número do IFC ({antiga}); ao confirmar, ela é trocada"
                ));
                if *vaos {
                    avisos.push(vaos_msg.to_owned());
                }
            }
            Ligacao::Mudou => {
                let numero = if dados.origem.texto() == origem {
                    String::new()
                } else {
                    format!(
                        " e tem outro número no IFC (antes {})",
                        dados.origem.texto()
                    )
                };
                avisos.push(format!(
                    "a peça mudou desde a armação (medidas ou posição diferentes){numero}; confira os campos: ao confirmar, a armação é trocada"
                ));
            }
        }
    }
    let orfas = orfas_do_lugar(
        &lido,
        &registro,
        pecas,
        &sinais,
        (i, k),
        achada.as_ref().map(|(dados, _)| dados),
    );
    for orfa in &orfas {
        let de = nome_de(orfa).unwrap_or_else(|| orfa.origem.texto());
        avisos.push(format!(
            "há no desenho uma armação sem peça no IFC (de «{}», {}) que pode ser a antiga desta peça; confirmar aqui não a tira: se for, apague-a antes com TRS_ARMARAPAGAR numa barra dela, senão o aço dobra",
            armar_ifc::nome_curto(de),
            orfa.origem.texto()
        ));
    }
    if armar_ifc::sem_proposta(&s) {
        avisos.push(format!(
            "peça que não é caixa, com {} cm de comprimento: a malha fica só nas duas pontas, e o comprimento fica sem barra; para armá-lo, use TRS_BARRA ou TRS_MALHA",
            armar_ifc::cm_texto(s.placa.comprimento_m * 100.0)
        ));
    }
    if s.vazada {
        avisos.push(format!("{} vão(s): as barras param em volta deles", s.vaos));
    }
    let medidas = armar_ifc::medidas_texto(&s, tipo);
    let linha1 = if s.solidos > 1 {
        format!(
            "Peça do Revit «{}», sólido {} de {}: {medidas}.",
            armar_ifc::nome_curto(&s.nome),
            s.k + 1,
            s.solidos
        )
    } else {
        format!(
            "Peça do Revit «{}»: {medidas}.",
            armar_ifc::nome_curto(&s.nome)
        )
    };
    let mut topo = vec![linha1];
    topo.extend(avisos.iter().cloned());
    let verbo = if rearmar { "rearmar" } else { "armar" };
    let titulo = format!(
        "TRSul: {verbo} {} «{}»",
        armar_ifc::nome_da_receita(&s, tipo),
        armar_ifc::nome_curto(&s.nome)
    );
    let opcoes = receitas
        .iter()
        .map(|t| maiuscula(armar_ifc::nome_da_receita(&s, *t)))
        .collect();
    Ok(JanelaRevit {
        origem,
        vista: Vista {
            forma,
            armacao: achada.as_ref().map(|(dados, _)| (dados.id, dados.ultimo)),
        },
        tipo,
        receitas,
        titulo,
        topo,
        opcoes,
        campos: armar_ifc::campos_da_receita(&s, tipo),
        padroes,
        ajuda: ajuda(&s, tipo),
        avisos,
    })
}

/// Abre a janela de um sólido do Revit (com os avisos, em `push_info`). Erro sai com o prefixo do comando.
pub(crate) fn abrir_solido(host: &mut dyn HostApi, pecas: &[PecaConcreto], i: usize, k: usize) {
    match preparar(host, pecas, i, k, None) {
        Ok(janela) => {
            for aviso in &janela.avisos {
                host.push_info(&format!("{COMANDO}: {aviso}"));
            }
            host.start_interactive(Box::new(janela));
        }
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Passo `TRS_ARMAR_REVIT_RECEITA` (interno): abre a janela da receita trocada, sem gravar nada.
pub(crate) fn abrir_receita(host: &mut dyn HostApi) {
    let guardado = TROCA.lock().ok().and_then(|mut g| g.take());
    let troca = match guardado {
        None => {
            return host.push_error(&format!("{COMANDO_RECEITA} é interno; use {COMANDO}"));
        }
        Some((instante, _)) if vencido(instante, Instant::now()) => {
            return host.push_error(armar::TEXTO_VENCIDO);
        }
        Some((_, troca)) => troca,
    };
    let pecas = match ler_concreto_dwg(host) {
        Ok(pecas) => pecas,
        Err(motivo) => return host.push_error(&com_prefixo(motivo)),
    };
    let Some((i, k)) = localizar(&pecas, &troca.origem) else {
        return host.push_error(&format!(
            "{COMANDO}: a peça {} não está mais no concreto do desenho",
            troca.origem
        ));
    };
    let mesma = pecas
        .get(i)
        .and_then(|peca| armar_ifc::assinatura(peca, k))
        .is_some_and(|forma| forma.iguais(&troca.forma));
    if !mesma {
        return host.push_error(&format!("{COMANDO}: {MUDOU_NA_JANELA}"));
    }
    match preparar(host, &pecas, i, k, Some(troca.tipo)) {
        Ok(janela) => {
            for aviso in &janela.avisos {
                host.push_info(&format!("{COMANDO}: {aviso}"));
            }
            host.start_interactive(Box::new(janela));
        }
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Resposta guardada, se existe e não venceu.
fn resposta_vigente(
    guardado: Option<(Instant, Resposta)>,
    agora: Instant,
) -> Result<Resposta, String> {
    let Some((instante, resposta)) = guardado else {
        return Err(format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
    };
    if vencido(instante, agora) {
        return Err(armar::TEXTO_VENCIDO.to_owned());
    }
    Ok(resposta)
}

/// Passo `TRS_ARMAR_REVIT_EXECUTAR` (interno): calcula e grava a armação com a resposta guardada.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let guardado = RESPOSTA.lock().ok().and_then(|mut g| g.take());
    match resposta_vigente(guardado, Instant::now()).and_then(|r| lancar(host, &r)) {
        Ok(linhas) => {
            for linha in linhas {
                host.push_info(&linha);
            }
        }
        Err(motivo) => host.push_error(&com_prefixo(motivo)),
    }
}

/// Relê o concreto, as armações e o registro; acha o sólido pela origem; confere a receita; conta; grava com a
/// armação achada como anterior. Erro antes da gravação não muda nada.
fn lancar(host: &mut dyn HostApi, resposta: &Resposta) -> Result<Vec<String>, String> {
    let tipo = resposta.tipo.clone()?;
    let pecas = ler_concreto_dwg(host).map_err(com_prefixo)?;
    let (i, k) = localizar(&pecas, &resposta.origem).ok_or_else(|| {
        format!(
            "{COMANDO}: a peça {} não está mais no concreto do desenho; rode TRS_CONCRETO3D e clique de novo",
            resposta.origem
        )
    })?;
    let peca = pecas
        .get(i)
        .ok_or_else(|| format!("{COMANDO}: peça do concreto fora da lista"))?;
    let s = armar_ifc::solido_ifc(peca, k).map_err(com_prefixo)?;
    if !armar_ifc::receitas(&s).contains(&tipo) {
        return Err(format!(
            "{COMANDO}: {SEM_RECEITA}{}",
            armar_ifc::nome_da_receita(&s, tipo)
        ));
    }
    let sinais = sinais_de(&pecas);
    let assinatura = sinal_do(&sinais, i, k)?;
    let lido = armar_dwg::ler(host).map_err(com_prefixo)?;
    let registro = conjunto_dwg::ler_registro(host).map_err(com_prefixo)?;
    let achada = armacao_com_sinais(&lido, &registro, &pecas, &sinais, i, k);
    if !resposta
        .vista
        .confere(&assinatura, achada.as_ref().map(|(dados, _)| dados))
    {
        return Err(format!("{COMANDO}: {MUDOU_NA_JANELA}"));
    }
    let conta = armar_ifc::conta_com_curtos(&s, tipo, &resposta.campos).map_err(com_prefixo)?;
    let curtos = conta.curtos;
    let mut campos = resposta.campos.clone();
    campos.push((
        CHAVE_FORMA.to_owned(),
        CampoJanela::Texto(assinatura.para_texto()),
    ));
    campos.push((
        CHAVE_NOME.to_owned(),
        CampoJanela::Texto(nome_do_revit(&s.nome)),
    ));
    let origem = OrigemPeca::Ifc(s.origem_texto());
    let gravado: Gravado = armar::gravar_sobre(
        host,
        Anterior::Linha(achada.as_ref().map(|(dados, _)| dados)),
        &origem,
        tipo,
        &campos,
        &conta.conjuntos,
    )
    .map_err(com_prefixo)?;
    let mut linhas = armar::mensagens(
        &texto_do_solido(&s),
        tipo,
        armar_ifc::nome_da_receita(&s, tipo),
        &gravado,
        conta.conjuntos.len(),
    );
    // Peça do Revit não tem fck próprio: não há aviso de fck, só a linha do calculado com o da janela.
    if let Some(traspasses) = &conta.traspasses {
        linhas.extend(traspasse_plano::linha_do_calculado(
            COMANDO,
            traspasses.fck_mpa,
            &traspasses.direcoes,
        ));
    }
    if curtos > 0 {
        linhas.push(format!(
            "{COMANDO}: {curtos} trecho(s) menor(es) que {} cm não armado(s) (a peça é estreita nessa direção, ou o vão está perto da borda); se precisar deles, use TRS_BARRA",
            barra::cota_texto(armar_peca::MINIMO_TRECHO_CM)
        ));
    }
    linhas.extend(armar_avisos::linhas_de_uma(
        tipo,
        armar_ifc::nome_da_receita(&s, tipo),
        &texto_do_solido(&s),
        &conta.avisos,
    ));
    Ok(linhas)
}

#[cfg(test)]
pub(crate) mod testes;

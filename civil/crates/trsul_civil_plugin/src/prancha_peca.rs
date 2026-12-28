//! Peça armada como alvo da prancha de peça (Parte 7D2a): quem é a peça (clique, pré-seleção, prancha gravada), as
//! barras dela, os cortes automáticos e as contas do desenho dela. Lê o host e não muda nada.
//!
//! Regras:
//! - Clique: (1) barra com carimbo de conjunto → a armação legível que a contém e tem conjunto no registro;
//!   (2) sólido BIM → a armação da origem `B:`; sem armação, «a peça X não está armada; use TRS_ARMAR»; linha
//!   ilegível dela → a recusa de `texto_ilegivel`; (3) aresta do `TRS_CONCRETO3D` → o sólido do Revit e a armação
//!   dele (`Ligacao::Mudou` segue com aviso); (4) outro objeto → recusa.
//! - Nome: BIM, o id; Revit, o campo `_nome` da armação, senão o nome da peça, por `nome_do_revit`.
//! - Vértices: BIM, os do `PecaConcreto` de `pecas_bim` com esse id; Revit, os do sólido cuja armação é esta.
//!   Não achou: vazio (a janela do corte fica a das barras).
//! - Peça do Revit de uma prancha gravada (ver [`armacao_da_gravada`]): pelo número da armação, com a mesma forma ou o
//!   nome compatível (número citado por uma prancha nunca vai para uma armação nova); senão, pela forma, só se uma
//!   armação tem a forma e o nome compatíveis. Senão, a peça não está mais armada. O número do elemento e o `#id` do IFC
//!   não provam nada sozinhos.
//! - Leituras: [`Leitura`] lê o desenho e o concreto uma vez por comando; as funções soltas são invólucros dela.
//! - Mensagens sem o prefixo do comando: quem chama põe o seu.
//! - `caixa` do corte: medida com a inserção real do corte (com os textos movidos, em posição absoluta).
//! - Modelo: [`Modelo`] junta as entidades que estão no Model (dono = bloco do Model ou nulo) e mede a caixa de um
//!   bloco inserido pela definição dele; o acadrust devolve também as entidades de dentro das definições.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use aco_lista::ListaDeFerros;
use aco_lista::concreto::{PecaConcreto, SolidoConcreto};
use aco_lista::conjunto::RegistroConjuntos;
use aco_lista::corte::{ConjuntoBarras, EstiloChamada, conjuntos_da_lista};
use aco_lista::cortes_da_peca::{CorteProposto, PlanoProposto, TipoDaPeca, cortes_da_peca};
use ocs_plugin_api::host::document::entities::Insert;
use ocs_plugin_api::host::{Document, EntityType, Handle, HostApi};

use crate::armadura_concreto::{ler_concreto_dwg, pecas_bim, pecas_do_desenho};
use crate::armadura_corte::{
    CorteGravado, TipoCorte, cortar_para, entidades_do_corte, montar_cortado, seis_casas,
};
use crate::armar::texto_ilegivel;
use crate::armar_dwg::{self, DadosPeca, Lido, OrigemPeca, TipoArmacao};
use crate::armar_ifc::Assinatura;
use crate::armar_revit::{
    Ligacao, Sinais, armacao_com_sinais, cada_solido, forma_de, forma_texto, ilegivel_do_solido,
    nome_de, nome_do_revit, origem_do, sinais_de, solido_da_armacao_com,
};
use crate::bim::id_do_carimbo_bim;
use crate::concreto_3d::{carimbo_do_concreto, solido_do_clique};
use crate::conjunto_dwg::{id_do_carimbo, ler_lista_completa, ler_registro};
use crate::prancha_desenho::{medir, nome_para_aviso, unir};
use crate::prancha_montar::{CorteComOpcoes, OpcaoDoCorte};
use crate::prancha_registro::PecaDaPrancha;

/// Escalas oferecidas para os cortes de uma peça (1:20 a 1:100).
pub(crate) const ESCALAS: [f64; 5] = [20.0, 25.0, 50.0, 75.0, 100.0];
/// Folga entre o canto livre e a caixa mais à direita do desenho, em metros.
const FOLGA_CANTO_M: f64 = 2.0;
/// Folga entre dois cortes postos em fila, em metros.
const FOLGA_FILA_M: f64 = 1.0;
/// Coordenada de caixa com módulo acima disso é lixo: não entra no canto livre.
const LIMITE_COORDENADA_M: f64 = 1e9;
/// Níveis de bloco dentro de bloco que a caixa de um bloco inserido percorre.
const NIVEIS_DE_BLOCO: usize = 4;
/// Clique em objeto que não é peça armada.
const OBJETO_NAO_ARMADO: &str =
    "o objeto clicado não é uma peça armada; clique na peça ou numa barra dela";

/// Uma peça armada: a armação (`dados`), o nome que sai no desenho, os vértices do concreto (para o corte cair na
/// peça) e o aviso de quem leu (aresta do Revit cuja peça mudou desde a armação).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PecaArmada {
    pub dados: DadosPeca,
    pub nome: String,
    pub vertices: Vec<[f64; 3]>,
    pub aviso: Option<String>,
    /// A armação da prancha tem outra forma hoje (a peça do Revit mudou no modelo e foi armada por cima): quem mostra a
    /// prancha diz que ela passou a seguir a peça de hoje.
    pub seguiu_mudanca: bool,
}

/// Aviso de peça do Revit cuja armação ficou para trás (a peça mudou desde a armação).
const AVISO_MUDOU: &str = "a peça mudou desde a armação; rode TRS_ARMAR nela";

/// Vértices de um sólido de concreto (todas as faces e laços).
pub(crate) fn vertices_do_solido(solido: &SolidoConcreto) -> Vec<[f64; 3]> {
    solido.iter().flatten().flatten().copied().collect()
}

/// Leituras do desenho que o clique, a pré-seleção e as pranchas de peça usam. Cada uma é feita no primeiro uso e
/// vale para o resto do comando (I8, m5): a pré-seleção de muitas barras e o mapa das pranchas não releem o desenho.
pub(crate) struct Leitura<'a> {
    host: &'a dyn HostApi,
    desenho: OnceCell<Result<(Lido, RegistroConjuntos), String>>,
    ifc: OnceCell<Result<(Vec<PecaConcreto>, Sinais), String>>,
    bim: OnceCell<Vec<PecaConcreto>>,
}

impl<'a> Leitura<'a> {
    /// Leitura nova, sem nada lido ainda.
    #[must_use]
    pub(crate) fn new(host: &'a dyn HostApi) -> Self {
        Self {
            host,
            desenho: OnceCell::new(),
            ifc: OnceCell::new(),
            bim: OnceCell::new(),
        }
    }

    /// Armações legíveis e registro de conjuntos.
    fn lidos(&self) -> Result<&(Lido, RegistroConjuntos), String> {
        let host = self.host;
        self.desenho
            .get_or_init(|| Ok((armar_dwg::ler(host)?, ler_registro(host)?)))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Registro de conjuntos do desenho (lido com as armações, uma vez).
    ///
    /// # Errors
    /// Leitura das armações ou do registro falhou.
    pub(crate) fn conjuntos(&self) -> Result<&RegistroConjuntos, String> {
        self.lidos().map(|(_, registro)| registro)
    }

    /// Concreto do IFC do Revit e as assinaturas dos sólidos dele.
    fn ifc(&self) -> Result<&(Vec<PecaConcreto>, Sinais), String> {
        let host = self.host;
        self.ifc
            .get_or_init(|| {
                let pecas = ler_concreto_dwg(host)?;
                let sinais = sinais_de(&pecas);
                Ok((pecas, sinais))
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Peças BIM do desenho (os avisos do BIM não interessam aqui).
    fn bim(&self) -> &[PecaConcreto] {
        let host = self.host;
        self.bim.get_or_init(|| pecas_bim(host).0)
    }

    /// Peça BIM pela armação `dados` (origem `B:`): vértices do `PecaConcreto` de `pecas_bim` com o id.
    fn peca_bim(&self, dados: DadosPeca, id: String) -> PecaArmada {
        let vertices = self
            .bim()
            .iter()
            .find(|p| p.id == id)
            .map_or_else(Vec::new, |p| {
                p.solidos.iter().flat_map(vertices_do_solido).collect()
            });
        PecaArmada {
            dados,
            nome: id,
            vertices,
            aviso: None,
            seguiu_mudanca: false,
        }
    }

    /// Peça pelo clique (ver as regras no topo). Erro sem o prefixo do comando.
    ///
    /// # Errors
    /// Objeto que não é peça armada; peça sem armação; armação guardada ilegível; aresta do Revit que não confere; a
    /// leitura do desenho falhou.
    pub(crate) fn peca_do_clique(&self, handle: Handle) -> Result<PecaArmada, String> {
        let host = self.host;
        if let Some(cid) = host.document().get_entity(handle).and_then(id_do_carimbo) {
            let (lido, registro) = self.lidos()?;
            let achada = lido
                .legiveis
                .iter()
                .find(|p| p.contem(cid) && registro.conjuntos.iter().any(|c| c.id == cid))
                .cloned();
            return match achada {
                None => Err(OBJETO_NAO_ARMADO.to_owned()),
                Some(dados) => match dados.origem.clone() {
                    OrigemPeca::Bim(id) => Ok(self.peca_bim(dados, id)),
                    OrigemPeca::Ifc(_) => {
                        let (pecas, sinais) = self.ifc()?;
                        Ok(peca_revit(dados, pecas, sinais, lido, registro, false))
                    }
                },
            };
        }
        if let Some(id) = id_do_carimbo_bim(host, handle) {
            let (lido, registro) = self.lidos()?;
            let origem = OrigemPeca::Bim(id.clone());
            if armar_dwg::ilegivel_da_origem(lido, registro, &origem) {
                return Err(texto_ilegivel(&id));
            }
            return match armar_dwg::armacao_da_origem(lido, registro, &origem).cloned() {
                Some(dados) => Ok(self.peca_bim(dados, id)),
                None => Err(format!("a peça {id} não está armada; use TRS_ARMAR")),
            };
        }
        if carimbo_do_concreto(host, handle).is_some() {
            let (pecas, sinais) = self.ifc()?;
            let Some((i, k)) = solido_do_clique(host, handle, pecas)? else {
                return Err(OBJETO_NAO_ARMADO.to_owned());
            };
            let (lido, registro) = self.lidos()?;
            let peca = pecas.get(i).ok_or_else(|| OBJETO_NAO_ARMADO.to_owned())?;
            let origem = origem_do(peca, k);
            let sinal = sinais
                .get(i)
                .and_then(|da_peca| da_peca.get(k))
                .copied()
                .flatten()
                .ok_or_else(|| "a geometria da peça não se lê".to_owned())?;
            if ilegivel_do_solido(lido, registro, &OrigemPeca::Ifc(origem.clone()), &sinal) {
                return Err(texto_ilegivel(&origem));
            }
            return match armacao_com_sinais(lido, registro, pecas, sinais, i, k) {
                Some((dados, ligacao)) => {
                    let mudou = matches!(ligacao, Ligacao::Mudou);
                    Ok(peca_revit(dados, pecas, sinais, lido, registro, mudou))
                }
                None => Err(format!(
                    "a peça {} não está armada; use TRS_ARMAR",
                    nome_do_revit(&peca.nome)
                )),
            };
        }
        Err(OBJETO_NAO_ARMADO.to_owned())
    }

    /// A peça da pré-seleção, se ela tem exatamente uma armação. Objetos que não são peça armada são ignorados; as
    /// barras de um mesmo conjunto são resolvidas uma vez só.
    pub(crate) fn peca_da_selecao(&self) -> Option<PecaArmada> {
        let mut achadas: Vec<PecaArmada> = Vec::new();
        let mut conjuntos_vistos: BTreeSet<u32> = BTreeSet::new();
        for handle in self.host.selection() {
            if let Some(cid) = self
                .host
                .document()
                .get_entity(handle)
                .and_then(id_do_carimbo)
                && !conjuntos_vistos.insert(cid)
            {
                continue;
            }
            let Ok(peca) = self.peca_do_clique(handle) else {
                continue;
            };
            if !achadas.iter().any(|a| a.dados.id == peca.dados.id) {
                achadas.push(peca);
            }
        }
        if achadas.len() == 1 {
            achadas.pop()
        } else {
            None
        }
    }

    /// `true` se alguma armação legível tem conjunto no registro (há peça armada no desenho).
    ///
    /// # Errors
    /// Leitura do desenho falhou.
    pub(crate) fn ha_peca_armada(&self) -> Result<bool, String> {
        let (lido, registro) = self.lidos()?;
        Ok(lido
            .legiveis
            .iter()
            .any(|p| registro.conjuntos.iter().any(|c| p.contem(c.id))))
    }

    /// A peça de uma prancha gravada: `None` se ela não está mais armada. `B:` acha pela origem. `I:` acha pela
    /// armação de peça do Revit que casa com a gravada (ver [`armacao_do_revit_gravada`]).
    ///
    /// # Errors
    /// Leitura do desenho ou do concreto falhou; armação guardada ilegível (ela está no desenho, não some).
    pub(crate) fn peca_gravada(
        &self,
        gravada: &PecaDaPrancha,
    ) -> Result<Option<PecaArmada>, String> {
        let (lido, registro) = self.lidos()?;
        match &gravada.origem {
            OrigemPeca::Bim(id) => {
                match armar_dwg::armacao_da_origem(lido, registro, &gravada.origem).cloned() {
                    Some(dados) => Ok(Some(self.peca_bim(dados, id.clone()))),
                    None if armar_dwg::ilegivel_da_origem(lido, registro, &gravada.origem) => {
                        Err(texto_ilegivel(id))
                    }
                    None => Ok(None),
                }
            }
            OrigemPeca::Ifc(_) => {
                let (pecas, sinais) = self.ifc()?;
                if let Some(achada) = armacao_da_gravada(lido, registro, gravada) {
                    let peca = peca_revit(achada.dados, pecas, sinais, lido, registro, false);
                    return Ok(Some(PecaArmada {
                        seguiu_mudanca: achada.mudou,
                        ..peca
                    }));
                }
                // Armação que não se lê (o I9): a linha ilegível da origem da gravada, ou de uma peça do concreto
                // que tem a forma dela, para a conta antes de dizer «não está mais armada».
                let forma = Assinatura::de_texto(&gravada.forma);
                let ilegivel_na_peca = forma.is_some_and(|f| {
                    cada_solido(sinais).any(|(i, k, sinal)| {
                        f.mesma_peca(sinal)
                            && pecas.get(i).is_some_and(|p| {
                                ilegivel_do_solido(
                                    lido,
                                    registro,
                                    &OrigemPeca::Ifc(origem_do(p, k)),
                                    sinal,
                                )
                            })
                    })
                });
                if ilegivel_na_peca
                    || armar_dwg::ilegivel_da_origem(lido, registro, &gravada.origem)
                {
                    return Err(texto_ilegivel(&nome_para_aviso(gravada)));
                }
                Ok(None)
            }
        }
    }
}

/// Peça do Revit pela armação `dados`: o sólido cuja armação é esta (vértices e nome da peça no IFC); o nome sai do
/// `_nome` da armação, senão do nome da peça, por `nome_do_revit`. O aviso sai quando a armação é desta peça, mas a
/// peça mudou (`mudou_no_clique`, de quem clicou, ou a ligação achada aqui).
fn peca_revit(
    dados: DadosPeca,
    pecas: &[PecaConcreto],
    sinais: &Sinais,
    lido: &Lido,
    registro: &RegistroConjuntos,
    mudou_no_clique: bool,
) -> PecaArmada {
    let achado =
        solido_da_armacao_com(&dados, pecas, sinais).ok().and_then(
            |(i, k)| match armacao_com_sinais(lido, registro, pecas, sinais, i, k) {
                Some((achada, ligacao)) if achada.id == dados.id => Some((i, k, ligacao)),
                _ => None,
            },
        );
    let (nome_peca, vertices, mudou_na_ligacao) =
        match achado.and_then(|(i, k, ligacao)| pecas.get(i).map(|p| (p, k, ligacao))) {
            Some((peca, k, ligacao)) => (
                peca.nome.clone(),
                peca.solidos
                    .get(k)
                    .map_or_else(Vec::new, vertices_do_solido),
                matches!(ligacao, Ligacao::Mudou),
            ),
            None => (dados.origem.texto().to_owned(), Vec::new(), false),
        };
    let nome = nome_do_revit(nome_de(&dados).unwrap_or(nome_peca.as_str()));
    let aviso = (mudou_no_clique || mudou_na_ligacao).then(|| AVISO_MUDOU.to_owned());
    PecaArmada {
        dados,
        nome,
        vertices,
        aviso,
        seguiu_mudanca: false,
    }
}

/// A peça de hoje como a prancha a guarda (I1): armação, origem, nome (`_nome`, vazio no BIM) e forma (`_forma`, vazia
/// no BIM).
#[must_use]
pub(crate) fn gravada_de(peca: &PecaArmada) -> PecaDaPrancha {
    PecaDaPrancha {
        armacao: peca.dados.id,
        origem: peca.dados.origem.clone(),
        nome: nome_de(&peca.dados).unwrap_or("").to_owned(),
        forma: forma_texto(&peca.dados),
    }
}

/// Número do elemento de um nome: os algarismos depois do último `:` (só se tudo depois dele é algarismo). O Revit
/// põe o número do elemento no fim do nome.
fn numero_do_elemento(nome: &str) -> Option<&str> {
    let (_, depois) = nome.rsplit_once(':')?;
    (!depois.is_empty() && depois.chars().all(|c| c.is_ascii_digit())).then_some(depois)
}

/// Armação de peça do Revit que é a da prancha gravada de hoje. `mudou` é `true` quando a forma dela não é a da
/// gravada (a peça mudou no modelo).
#[derive(Debug, Clone)]
pub(crate) struct Achada {
    pub dados: DadosPeca,
    pub mudou: bool,
}

/// Nome compatível com o da gravada: com número de elemento dos dois lados, o número tem de ser igual; senão, o nome
/// inteiro (vazio só com vazio).
fn nome_compativel(p: &DadosPeca, gravada: &PecaDaPrancha) -> bool {
    let nome_p = nome_de(p).unwrap_or("");
    match (
        numero_do_elemento(&gravada.nome),
        numero_do_elemento(nome_p),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => gravada.nome == nome_p,
    }
}

/// Armação de peça do Revit da prancha gravada de hoje (`I:`), pelos passos (a) a (c). (a) A armação `Ifc` com conjunto
/// no registro, de id igual ao da gravada e com a mesma forma (`mesma_peca`) ou o nome compatível (ver
/// [`nome_compativel`]) é ela; `mudou` é `true` se a forma dela não é a da gravada (sem uma das duas formas, `false`).
/// O número citado por uma prancha nunca vai para uma armação nova ([`crate::prancha_registro::maior_armacao_citada`]),
/// mas o `TRS_ARMAR` por cima guarda o número: se a peça saiu do IFC e a vizinha ficou no lugar e com o `#id` dela, a
/// armação passa a ser da vizinha com o número da antiga. Aí a forma é outra, e o nome diferente impede a prancha de
/// segui-la. (b) Senão, as armações `Ifc` com conjunto, nome compatível e a mesma forma (a peça foi desarmada e armada
/// de novo): só uma, ela, com `mudou` `false`; mais de uma, `None`. (c) Senão, `None`: não está mais armada. Gravada
/// sem forma só casa pelo (a).
pub(crate) fn armacao_da_gravada(
    lido: &Lido,
    registro: &RegistroConjuntos,
    gravada: &PecaDaPrancha,
) -> Option<Achada> {
    let com_conjunto: Vec<&DadosPeca> = lido
        .legiveis
        .iter()
        .filter(|p| {
            matches!(p.origem, OrigemPeca::Ifc(_))
                && registro.conjuntos.iter().any(|c| p.contem(c.id))
        })
        .collect();
    let forma = Assinatura::de_texto(&gravada.forma);
    // `None` sem uma das duas formas.
    let mesma_forma = |p: &DadosPeca| {
        forma_de(p)
            .zip(forma)
            .map(|(hoje, antes)| hoje.mesma_peca(&antes))
    };
    if let Some(dados) = com_conjunto.iter().copied().find(|p| {
        p.id == gravada.armacao && (mesma_forma(p) == Some(true) || nome_compativel(p, gravada))
    }) {
        return Some(Achada {
            dados: dados.clone(),
            mudou: mesma_forma(dados) == Some(false),
        });
    }
    let de_forma: Vec<&DadosPeca> = com_conjunto
        .iter()
        .copied()
        .filter(|p| nome_compativel(p, gravada) && mesma_forma(p) == Some(true))
        .collect();
    match de_forma.as_slice() {
        [unica] => Some(Achada {
            dados: (*unica).clone(),
            mudou: false,
        }),
        _ => None,
    }
}

/// [`armacao_da_gravada`] para os testes deste módulo: o `Option` da armação, sem o `mudou`.
#[cfg(test)]
fn armacao_do_revit_gravada(
    lido: &Lido,
    registro: &RegistroConjuntos,
    gravada: &PecaDaPrancha,
) -> Option<DadosPeca> {
    armacao_da_gravada(lido, registro, gravada).map(|a| a.dados)
}

/// Peça gravada de uma armação (invólucro para quem não tem o [`Leitura`] do comando).
#[cfg(test)]
pub(crate) fn peca_gravada(
    host: &dyn HostApi,
    gravada: &PecaDaPrancha,
) -> Result<Option<PecaArmada>, String> {
    Leitura::new(host).peca_gravada(gravada)
}

/// Pelo clique (invólucro de [`Leitura::peca_do_clique`]).
pub(crate) fn peca_do_clique(host: &dyn HostApi, handle: Handle) -> Result<PecaArmada, String> {
    Leitura::new(host).peca_do_clique(handle)
}

/// Pré-seleção (invólucro de [`Leitura::peca_da_selecao`]).
pub(crate) fn peca_da_selecao(host: &dyn HostApi) -> Option<PecaArmada> {
    Leitura::new(host).peca_da_selecao()
}

/// `true` se há peça armada no desenho (invólucro de teste; o comando usa [`Leitura::ha_peca_armada`]).
#[cfg(test)]
pub(crate) fn tem_peca_armada(host: &dyn HostApi) -> bool {
    Leitura::new(host).ha_peca_armada().unwrap_or(false)
}

/// Índices (na lista completa, de `conjuntos_da_lista`) dos conjuntos desta peça.
pub(crate) fn conjuntos_da_peca(
    registro: &RegistroConjuntos,
    lista: &ListaDeFerros,
    dados: &DadosPeca,
) -> Vec<usize> {
    registro.indices_na_lista(lista, |id| dados.contem(id))
}

/// Tipo da peça no módulo de cortes automáticos.
fn tipo_da_peca(tipo: TipoArmacao) -> TipoDaPeca {
    match tipo {
        TipoArmacao::Pilar => TipoDaPeca::Pilar,
        TipoArmacao::Viga => TipoDaPeca::Viga,
        TipoArmacao::Laje => TipoDaPeca::Laje,
        TipoArmacao::Sapata => TipoDaPeca::Sapata,
        TipoArmacao::Muro => TipoDaPeca::Muro,
        TipoArmacao::Parede => TipoDaPeca::Parede,
    }
}

/// Cortes automáticos da peça, só com as barras dela (`indices` na lista completa). Cada plano passa pela janela
/// que cobre o concreto da peça.
///
/// # Errors
/// Peça sem barra no modelo; corte automático que não vale (`cortes_da_peca`).
pub(crate) fn cortes_propostos(
    lista: &ListaDeFerros,
    indices: &[usize],
    peca: &PecaArmada,
) -> Result<Vec<CorteProposto>, String> {
    let conjuntos = conjuntos_da_lista(lista);
    let barras: Vec<ConjuntoBarras> = indices
        .iter()
        .filter_map(|i| conjuntos.get(*i).cloned())
        .collect();
    if barras.is_empty() {
        return Err(format!("a peça {} não tem barra no modelo", peca.nome));
    }
    let cortes =
        cortes_da_peca(tipo_da_peca(peca.dados.tipo), &barras).map_err(|e| e.to_string())?;
    Ok(cortes
        .into_iter()
        .map(|c| CorteProposto {
            papel: c.papel,
            plano: c.plano.com_janela_em(&peca.vertices),
        })
        .collect())
}

/// Nome do corte da peça numa prancha: «P1 elevação».
#[must_use]
pub(crate) fn nome_do_corte(prancha: &str, papel: &str) -> String {
    format!("{prancha} {papel}")
}

/// Corte gravado de um plano proposto, na escala e na inserção dadas. Todo número passa por `seis_casas`, como o
/// XRecord grava; o plano que sai de volta é o mesmo a menos de 1e-6 m.
#[must_use]
pub(crate) fn corte_gravado(
    nome: String,
    plano: &PlanoProposto,
    escala: f64,
    insercao: [f64; 2],
) -> CorteGravado {
    let (tipo, a, b, profundidade, z_planta, cota_min, cota_max) = match plano {
        PlanoProposto::Vertical {
            a,
            b,
            profundidade,
            cotas,
        } => (
            TipoCorte::Vertical,
            [a[0], a[1], 0.0],
            [b[0], b[1], 0.0],
            *profundidade,
            None,
            Some(cotas[0]),
            Some(cotas[1]),
        ),
        PlanoProposto::Planta {
            z,
            profundidade,
            janela,
        } => (
            TipoCorte::Planta,
            [janela[0], janela[2], *z],
            [janela[1], janela[3], *z],
            *profundidade,
            Some(*z),
            None,
            None,
        ),
    };
    CorteGravado {
        nome,
        tipo,
        a: a.map(seis_casas),
        b: b.map(seis_casas),
        profundidade: seis_casas(profundidade),
        z_planta: z_planta.map(seis_casas),
        cota_min: cota_min.map(seis_casas),
        cota_max: cota_max.map(seis_casas),
        escala: seis_casas(escala),
        estilo: EstiloChamada::Curta,
        insercao: insercao.map(seis_casas),
    }
}

/// As opções de escala de um corte, medidas com a inserção REAL dele e os textos movidos (`movidas`, posições
/// absolutas no modelo, como `prever_corte`). Para o corte novo, a inserção é [0, 0] e a caixa sai na origem. Corta
/// uma vez (`cortar_para`) e monta por escala.
///
/// # Errors
/// Corte que não corta ou não monta; corte sem nada para desenhar.
pub(crate) fn opcoes_do_corte_movidas(
    corte: &CorteGravado,
    escalas: &[f64],
    lista: &ListaDeFerros,
    pecas: &[PecaConcreto],
    movidas: &BTreeMap<String, [f64; 2]>,
) -> Result<CorteComOpcoes, String> {
    let cortado = cortar_para(corte, lista, pecas)?;
    let mut opcoes: Vec<OpcaoDoCorte> = Vec::new();
    for &escala in escalas {
        let com_escala = CorteGravado {
            escala,
            ..corte.clone()
        };
        let montagem = montar_cortado(&cortado, &com_escala, pecas)?;
        let entidades =
            entidades_do_corte(&corte.nome, &montagem.desenho, movidas, &montagem.larguras);
        let (caixa, _, _) = medir(entidades.iter().map(|e| (e, false)));
        let [x0, y0, x1, y1] =
            caixa.ok_or_else(|| format!("o corte {} não tem desenho", corte.nome))?;
        opcoes.push(OpcaoDoCorte {
            escala,
            caixa_desenho: [x0, y0, x1, y1],
            origem_caixa: montagem.desenho.origem_caixa,
        });
    }
    Ok(CorteComOpcoes {
        corte: corte.clone(),
        opcoes,
    })
}

/// [`opcoes_do_corte_movidas`] sem textos movidos (corte que não está no desenho).
#[cfg(test)]
pub(crate) fn opcoes_do_corte(
    corte: &CorteGravado,
    escalas: &[f64],
    lista: &ListaDeFerros,
    pecas: &[PecaConcreto],
) -> Result<CorteComOpcoes, String> {
    opcoes_do_corte_movidas(corte, escalas, lista, pecas, &BTreeMap::new())
}

/// Caixa 3D de uma entidade pela própria `bounding_box()` do acadrust. Não conta: valor que não se lê ou passa de 1e9
/// em módulo, e caixa de tamanho zero (um sólido sem arame devolve a origem zerada; um ponto não tem tamanho). Bloco
/// (`Insert`) não passa por aqui: ver [`Modelo`].
fn caixa_3d_da_entidade(e: &EntityType) -> Option<([f64; 3], [f64; 3])> {
    let bb = e.as_entity().bounding_box();
    let (lo, hi) = (bb.min, bb.max);
    let valores = [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z];
    if valores
        .iter()
        .any(|v| !v.is_finite() || v.abs() >= LIMITE_COORDENADA_M)
    {
        return None;
    }
    let tem_tamanho = hi.x > lo.x || hi.y > lo.y || hi.z > lo.z;
    tem_tamanho.then_some(([lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z]))
}

/// Caixa em planta de uma entidade, pela própria `bounding_box()` do acadrust (ver [`caixa_3d_da_entidade`]).
pub(crate) fn caixa_da_entidade_inteira(e: &EntityType) -> Option<[f64; 4]> {
    caixa_3d_da_entidade(e).map(|([x0, y0, _], [x1, y1, _])| [x0, y0, x1, y1])
}

/// `true` se o ponto se lê e está dentro do limite em x, y e z.
fn ponto_valido(p: &[f64; 3]) -> bool {
    p.iter()
        .all(|v| v.is_finite() && v.abs() < LIMITE_COORDENADA_M)
}

/// Os oito cantos de uma caixa 3D.
fn cantos(lo: [f64; 3], hi: [f64; 3]) -> Vec<[f64; 3]> {
    let mut saida = Vec::with_capacity(8);
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            for z in [lo[2], hi[2]] {
                saida.push([x, y, z]);
            }
        }
    }
    saida
}

/// Caixa 3D de um conjunto de pontos (`None` se não há ponto).
fn caixa_3d_de_pontos(pontos: &[[f64; 3]]) -> Option<([f64; 3], [f64; 3])> {
    pontos.iter().fold(None, |acumulada, p| {
        Some(match acumulada {
            None => (*p, *p),
            Some((lo, hi)) => (
                [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
                [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
            ),
        })
    })
}

/// Caixa em planta de um conjunto de pontos (`None` se não há ponto).
fn caixa_de_pontos(pontos: &[[f64; 3]]) -> Option<[f64; 4]> {
    caixa_3d_de_pontos(pontos).map(|([x0, y0, _], [x1, y1, _])| [x0, y0, x1, y1])
}

/// Pontos que entram na caixa de um bloco por uma entidade da definição: as duas pontas de uma linha (a caixa dela
/// seria maior que a linha no giro) e os cantos da caixa das outras. Sem caixa que conte, nada.
fn pontos_da_entidade(e: &EntityType) -> Vec<[f64; 3]> {
    if let EntityType::Line(l) = e {
        // Linha sem tamanho (as pontas iguais) não conta, como nas outras entidades.
        let (dx, dy, dz) = (
            (l.end.x - l.start.x).abs(),
            (l.end.y - l.start.y).abs(),
            (l.end.z - l.start.z).abs(),
        );
        let tem_tamanho = dx > 0.0 || dy > 0.0 || dz > 0.0;
        if !tem_tamanho {
            return Vec::new();
        }
        let pontas = [
            [l.start.x, l.start.y, l.start.z],
            [l.end.x, l.end.y, l.end.z],
        ];
        return pontas.into_iter().filter(ponto_valido).collect();
    }
    caixa_3d_da_entidade(e).map_or_else(Vec::new, |(lo, hi)| cantos(lo, hi))
}

/// Eixos (Ax, Ay, N) do sistema de coordenadas do objeto (OCS) de uma normal, pelo algoritmo do AutoCAD. Normal nula
/// ou que não se lê: Z.
fn eixos_ocs(normal: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    const LIMIAR: f64 = 1.0 / 64.0;
    let comprimento = normal.iter().map(|v| v * v).sum::<f64>().sqrt();
    let n = if comprimento.is_finite() && comprimento > 1e-12 {
        normal.map(|v| v / comprimento)
    } else {
        [0.0, 0.0, 1.0]
    };
    let referencia = if n[0].abs() < LIMIAR && n[1].abs() < LIMIAR {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let ax = unitario(produto_vetorial(referencia, n));
    let ay = unitario(produto_vetorial(n, ax));
    (ax, ay, n)
}

/// Produto vetorial de dois vetores.
fn produto_vetorial(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Vetor de comprimento 1 na mesma direção (o próprio vetor se o comprimento é zero).
fn unitario(v: [f64; 3]) -> [f64; 3] {
    let c = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if c > 1e-12 { v.map(|x| x / c) } else { v }
}

/// Leva um ponto do OCS de normal `normal` para o mundo (a matriz completa, não só o giro do plano).
fn ocs_para_mundo(normal: [f64; 3], p: [f64; 3]) -> [f64; 3] {
    let (ax, ay, n) = eixos_ocs(normal);
    let [ax0, ax1, ax2] = ax;
    let [ay0, ay1, ay2] = ay;
    let [n0, n1, n2] = n;
    let [px, py, pz] = p;
    [
        ax0 * px + ay0 * py + n0 * pz,
        ax1 * px + ay1 * py + n1 * pz,
        ax2 * px + ay2 * py + n2 * pz,
    ]
}

/// Pontos de uma definição de bloco no sistema dela, medidos uma vez por definição e nível (m8).
type PontosDaDefinicao = Rc<Vec<[f64; 3]>>;

/// As entidades que estão no Model e as definições de bloco, lidas uma vez. O dono de uma entidade do Model é o
/// bloco do Model (`header.model_space_block_handle`) ou nulo; o acadrust devolve também as entidades de dentro das
/// definições de bloco, e as de folha de papel têm outro dono.
pub(crate) struct Modelo<'a> {
    modelo: Handle,
    por_dono: HashMap<Handle, Vec<&'a EntityType>>,
    /// Nome do bloco (minúsculo) → handle do registro do bloco e ponto-base (no sistema do bloco).
    blocos: HashMap<String, (Handle, [f64; 3])>,
    /// Pontos de cada definição, por (definição, nível de bloco): a conta de uma definição sai uma vez (m8).
    definicoes: RefCell<HashMap<(Handle, usize), PontosDaDefinicao>>,
}

impl<'a> Modelo<'a> {
    /// Índice do desenho: entidades por dono e blocos pelo nome.
    #[must_use]
    pub(crate) fn new(doc: &'a Document) -> Self {
        let modelo = doc.header.model_space_block_handle;
        let modelo = if modelo.is_null() {
            doc.block_records
                .iter()
                .find(|b| b.is_model_space())
                .map_or(Handle::NULL, |b| b.handle)
        } else {
            modelo
        };
        let mut por_dono: HashMap<Handle, Vec<&'a EntityType>> = HashMap::new();
        for e in doc.entities() {
            por_dono.entry(e.common().owner_handle).or_default().push(e);
        }
        let blocos = doc
            .block_records
            .iter()
            .map(|b| {
                let base = match doc.get_entity(b.block_entity_handle) {
                    Some(EntityType::Block(bloco)) => {
                        [bloco.base_point.x, bloco.base_point.y, bloco.base_point.z]
                    }
                    _ => [0.0, 0.0, 0.0],
                };
                (b.name.to_ascii_lowercase(), (b.handle, base))
            })
            .collect();
        Self {
            modelo,
            por_dono,
            blocos,
            definicoes: RefCell::new(HashMap::new()),
        }
    }

    /// Entidades do Model: dono é o bloco do Model ou nulo (nunca as de dentro de bloco nem as de folha).
    #[must_use]
    pub(crate) fn entidades(&self) -> Vec<&'a EntityType> {
        let mut saida: Vec<&'a EntityType> = Vec::new();
        if let Some(do_model) = self.por_dono.get(&self.modelo) {
            saida.extend(do_model.iter().copied());
        }
        if !self.modelo.is_null()
            && let Some(nulas) = self.por_dono.get(&Handle::NULL)
        {
            saida.extend(nulas.iter().copied());
        }
        saida
    }

    /// Caixa em planta de uma entidade do Model, para o canto livre. Bloco inserido: a caixa do que a definição
    /// desenha (ver [`Modelo::caixa_de_desenho`]); definição vazia ou só de atributo: o ponto de inserção. As demais,
    /// por [`caixa_da_entidade_inteira`].
    #[must_use]
    pub(crate) fn caixa(&self, ent: &EntityType) -> Option<[f64; 4]> {
        match ent {
            EntityType::Insert(ins) => self.caixa_de_desenho(ins).or_else(|| {
                let p = ocs_para_mundo(
                    [ins.normal.x, ins.normal.y, ins.normal.z],
                    [ins.insert_point.x, ins.insert_point.y, ins.insert_point.z],
                );
                caixa_de_pontos(&[p].into_iter().filter(ponto_valido).collect::<Vec<_>>())
            }),
            outra => caixa_da_entidade_inteira(outra),
        }
    }

    /// Caixa em planta do que um bloco inserido desenha (`None` se a definição não tem nada que conte). Os pontos da
    /// definição são levados ao mundo pela matriz completa (base, escala, giro, linhas e colunas, normal).
    #[must_use]
    pub(crate) fn caixa_de_desenho(&self, ins: &Insert) -> Option<[f64; 4]> {
        caixa_de_pontos(&self.pontos_do_insert(ins, 0))
    }

    /// Pontos no mundo do que o bloco inserido desenha; só os que se leem e estão no limite. Vazio se a definição não
    /// tem nada que conte, ou se o nível de bloco passou de [`NIVEIS_DE_BLOCO`].
    fn pontos_do_insert(&self, ins: &Insert, nivel: usize) -> Vec<[f64; 3]> {
        if nivel >= NIVEIS_DE_BLOCO {
            return Vec::new();
        }
        let Some(&(handle, base)) = self.blocos.get(&ins.block_name.to_ascii_lowercase()) else {
            return Vec::new();
        };
        let definicao = self.pontos_da_definicao(handle, nivel);
        let normal = [ins.normal.x, ins.normal.y, ins.normal.z];
        let ponto_ins = [ins.insert_point.x, ins.insert_point.y, ins.insert_point.z];
        let (sx, sy, sz) = (ins.x_scale(), ins.y_scale(), ins.z_scale());
        let (c, s) = (ins.rotation.cos(), ins.rotation.sin());
        let colunas = deslocamentos(ins.column_count, ins.column_spacing);
        let linhas = deslocamentos(ins.row_count, ins.row_spacing);
        let mut saida = Vec::new();
        for p in definicao.iter() {
            let (px, py, pz) = (
                (p[0] - base[0]) * sx,
                (p[1] - base[1]) * sy,
                (p[2] - base[2]) * sz,
            );
            for &ox in &colunas {
                for &oy in &linhas {
                    let (ux, uy) = (px + ox, py + oy);
                    let ocs = [
                        ponto_ins[0] + c * ux - s * uy,
                        ponto_ins[1] + s * ux + c * uy,
                        ponto_ins[2] + pz,
                    ];
                    let mundo = ocs_para_mundo(normal, ocs);
                    if ponto_valido(&mundo) {
                        saida.push(mundo);
                    }
                }
            }
        }
        saida
    }

    /// Pontos da definição `handle` no sistema dela, por nível de bloco. Entidade aninhada entra pelos cantos da caixa
    /// dos pontos dela (no sistema desta definição); a linha, pelas pontas; as outras, pelos cantos da caixa.
    fn pontos_da_definicao(&self, handle: Handle, nivel: usize) -> PontosDaDefinicao {
        if let Some(medidos) = self.definicoes.borrow().get(&(handle, nivel)) {
            return Rc::clone(medidos);
        }
        let mut pontos: Vec<[f64; 3]> = Vec::new();
        for e in self.por_dono.get(&handle).into_iter().flatten() {
            match e {
                EntityType::Insert(ins) => {
                    let dentro = self.pontos_do_insert(ins, nivel + 1);
                    if let Some((lo, hi)) = caixa_3d_de_pontos(&dentro) {
                        pontos.extend(cantos(lo, hi));
                    }
                }
                EntityType::AttributeDefinition(_) | EntityType::AttributeEntity(_) => {}
                outra => pontos.extend(pontos_da_entidade(outra)),
            }
        }
        let medidos = Rc::new(pontos);
        self.definicoes
            .borrow_mut()
            .insert((handle, nivel), Rc::clone(&medidos));
        medidos
    }
}

/// Ponto de caixa em planta (x, y dos dois cantos iguais), se ele se lê e está dentro do limite.
pub(crate) fn caixa_do_ponto(p: [f64; 3]) -> Option<[f64; 4]> {
    let [x, y, _] = p;
    let ok = [x, y]
        .iter()
        .all(|v| v.is_finite() && v.abs() < LIMITE_COORDENADA_M);
    ok.then_some([x, y, x, y])
}

/// Deslocamentos de um vão de matriz: 0 e (n − 1) × espaçamento (só os extremos importam, a caixa é linear).
fn deslocamentos(quantidade: u16, espacamento: f64) -> Vec<f64> {
    if quantidade <= 1 {
        vec![0.0]
    } else {
        vec![0.0, f64::from(quantidade - 1) * espacamento]
    }
}

/// Canto livre do desenho: à direita de tudo que está no modelo, com 2 m de folga, na base mais baixa. Junta as
/// caixas das entidades do Model (ver [`Modelo`]), os vértices do concreto (`pecas_do_desenho`) e os eixos das
/// barras da lista, para que o corte não caia em cima de peça que não é entidade. Sem nada, `[0, 0]`. Só valores
/// finitos e de módulo menor que 1e9 contam.
#[must_use]
pub(crate) fn canto_livre(host: &dyn HostApi) -> [f64; 2] {
    let modelo = Modelo::new(host.document());
    let mut caixa: Option<[f64; 4]> = None;
    for e in modelo.entidades() {
        if let Some(c) = modelo.caixa(e) {
            caixa = Some(unir(caixa, c));
        }
    }
    let mut pontos: Vec<[f64; 3]> = Vec::new();
    if let Ok((pecas, _)) = pecas_do_desenho(host) {
        for solido in pecas.iter().flat_map(|p| p.solidos.iter()) {
            pontos.extend(vertices_do_solido(solido));
        }
    }
    if let Ok(lista) = ler_lista_completa(host, "") {
        for conjunto in conjuntos_da_lista(&lista) {
            pontos.extend(conjunto.barras.iter().flatten().copied());
        }
    }
    for c in pontos.into_iter().filter_map(caixa_do_ponto) {
        caixa = Some(unir(caixa, c));
    }
    caixa.map_or([0.0, 0.0], |c| [c[2] + FOLGA_CANTO_M, c[1]])
}

/// Canto dos cortes novos de uma peça: o x do canto livre e, no y, a base mais baixa da peça (vértices do concreto;
/// sem eles, as barras dela). Sem nada disso, o y do canto livre.
pub(crate) fn canto_da_peca(
    host: &dyn HostApi,
    peca: &PecaArmada,
    lista: &ListaDeFerros,
    indices: &[usize],
) -> [f64; 2] {
    let [x, y] = canto_livre(host);
    [x, base_da_peca(peca, lista, indices).unwrap_or(y)]
}

/// Menor y da peça: dos vértices do concreto, ou das barras dela quando não há vértices.
fn base_da_peca(peca: &PecaArmada, lista: &ListaDeFerros, indices: &[usize]) -> Option<f64> {
    let legivel = |y: &f64| y.is_finite() && y.abs() < LIMITE_COORDENADA_M;
    let do_concreto = peca
        .vertices
        .iter()
        .map(|v| v[1])
        .filter(legivel)
        .reduce(f64::min);
    if do_concreto.is_some() {
        return do_concreto;
    }
    let conjuntos = conjuntos_da_lista(lista);
    indices
        .iter()
        .filter_map(|i| conjuntos.get(*i))
        .flat_map(|c| c.barras.iter().flatten().map(|p| p[1]))
        .filter(legivel)
        .reduce(f64::min)
}

/// Põe os cortes em fila a partir de `canto`: cada caixa (medida com a inserção em [0, 0]) encostada no cursor, com a
/// base na altura de `canto`; o cursor anda a largura da caixa mais 1 m.
pub(crate) fn por_em_fila(cortes: &mut [CorteGravado], caixas: &[[f64; 4]], canto: [f64; 2]) {
    let mut cursor = canto[0];
    for (corte, caixa) in cortes.iter_mut().zip(caixas.iter()) {
        let [x0, y0, x1, _] = *caixa;
        corte.insercao = [cursor - x0, canto[1] - y0].map(seis_casas);
        cursor += (x1 - x0) + FOLGA_FILA_M;
    }
}

#[cfg(test)]
mod testes;

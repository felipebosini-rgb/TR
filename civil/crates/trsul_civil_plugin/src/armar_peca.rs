//! Armação padrão de pilar e viga retangulares (Parte 6C1), e de laje, sapata e muro (Parte 6C2): da peça BIM ao pedido da
//! biblioteca `aco_lista::peca` (ou `aco_lista::peca_malha`).
//! Funções puras, sem `HostApi`: a janela e o desenho ficam em `armar.rs`.
//!
//! Pilar: referencial `(A, B, L)` com `a = (cos r, sin r, 0)`, `b = (−sin r, cos r, 0)` e `L = +Z`. Viga: `L` ao longo
//! do eixo `inicio → fim`, `a = v` e `b = w` da mesma regra de `civil_bim::elementos::quadro_eixo` (reescrita aqui,
//! porque aquela é `pub(crate)` na crate de cálculo), com `w = u × v` e `b = +Z` em viga horizontal.

use std::collections::HashMap;

use aco_lista::avisos::{Aviso, piores};
use aco_lista::conjunto::NovoConjunto;
use aco_lista::encosto::RegraDistribuicao;
use aco_lista::malha::{DirecaoMalha, ErroMalha, PlanoMalha};
use aco_lista::peca::{
    ConjuntoDaPeca, ErroPeca, FileiraLongitudinal, PedidoEstribos, PedidoPele, PedidoPrisma,
    PoseDoPrisma, Prisma, ZonaDeEstribo, armar_prisma,
};
use aco_lista::peca_malha::{
    self, BarrasDoPilar, ErroPecaMalha, FaceDaParede, Laje, MalhaDeFace, Muro, PapelArmado, Parede,
    PecaArmada, PedidoLaje, PedidoMuro, PedidoParede, PedidoSapata, PilarSobreASapata, PoseDaPeca,
    Sapata,
};
use aco_lista::traspasse::{Aderencia, Traspasse};
use aco_lista::{Aco, Bitola};
use civil_base::{Ponto2, tol};
use civil_bim::ElementoBim;
use ocs_plugin_api::dialog::DialogValue;

use crate::armar_avisos::{self, Apoio};
use crate::armar_dwg::TipoArmacao;
use crate::barra::cota_texto;
use crate::conjunto_janela::CampoJanela;
use crate::malha_plano::{ACOS_MALHA, escolha_de, numero_de, positivo_de};
use crate::traspasse_plano::{self, Emendas, Resolvida};

/// Prefixo das mensagens deste comando.
const COMANDO: &str = "TRS_ARMAR";
/// Espaço livre mínimo, em cm, além dos dois cobrimentos: peça mais curta é recusada antes da biblioteca.
const LIVRE_MINIMO_CM: f64 = 50.0;
/// Fator de centímetros por metro (as cotas do BIM vêm em m; a biblioteca trabalha em cm).
const CM_POR_M: f64 = 100.0;
/// Comprimento mínimo de barra da laje, da parede e do muro, em cm: o padrão de «Não armar trecho menor que» do
/// `TRS_MALHA` (o texto «30» de `malha.rs`, sem constante lá). Está aqui porque `malha*.rs` não muda nesta parte.
pub(crate) const MINIMO_TRECHO_CM: f64 = 30.0;
/// Rótulo da dimensão máxima da brita, em pilar e viga (mm).
pub(crate) const ROTULO_BRITA: &str = "Brita: dimensão máxima (mm)";
/// Brita padrão, em mm (e a de uma armação guardada sem o campo `brita`).
pub(crate) const BRITA_PADRAO_MM: f64 = 19.0;
/// Cobrimento mínimo do pilar junto da fundação, em cm (NBR 6118, Tabela 7.2, nota d): padrão do arranque da sapata e do
/// pilar novo sobre ela.
pub(crate) const COBRIMENTO_SOLO_CM: f64 = 4.5;
/// Rótulo do número de barras por face da sapata (o pilar sobre ela).
const ROTULO_P_N: &str =
    "Pilar: barras em cada face perpendicular à profundidade (inclui os cantos)";
/// Rótulo das barras intermediárias da sapata (o pilar sobre ela).
const ROTULO_P_INTER: &str = "Pilar: barras intermediárias em cada uma das outras duas faces";
/// Rótulo do traspasse das emendas (laje, placa, parede, muro): vazio calcula, 0 não emenda.
const ROTULO_TRASPASSE: &str =
    "Traspasse das emendas (cm; vazio = calcular pela bitola e pelo fck; 0 = não emendar)";
/// Maior inteiro aceito num campo de número de barras.
const MAIOR_INTEIRO: u32 = 10_000;
/// Rótulo do número de barras por face de um pilar (inclui os cantos).
const ROTULO_LONG_N: &str = "Barras em cada face perpendicular à profundidade (inclui os cantos)";
/// Rótulo das barras intermediárias (pele) do pilar.
const ROTULO_INTER_N: &str = "Barras intermediárias em cada uma das outras duas faces";
/// Texto das pontas em U (a segunda opção do Choice «pontas»).
pub(crate) const PONTAS_TEXTO: [&str; 2] = ["Retas", "Dobradas em U (pernas para dentro)"];

/// Opções de um campo de escolha da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Opcoes {
    /// Aço: CA-50 ou CA-60.
    Aco,
    /// Bitola: a lista de `Bitola::TODAS`.
    Bitola,
    /// Pontas: reta ou em U (pernas para dentro).
    Ponta,
    /// Sim ou Não (Sim é a primeira opção).
    SimNao,
    /// Não ou Sim (Não é a primeira opção; padrão do arranque da sapata).
    NaoSim,
    /// Pontas da malha da laje: retas ou dobradas a 90° para dentro.
    DobraLaje,
    /// Pontas da malha da sapata: retas ou dobradas a 90° para cima.
    DobraSapata,
}

/// Controle de um campo da janela: escolha (com o índice padrão) ou texto (com o texto padrão).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Controle {
    /// Choice: as opções e o índice padrão.
    Escolha {
        /// Opções do Choice.
        opcoes: Opcoes,
        /// Índice padrão.
        padrao: usize,
    },
    /// Text: o texto padrão.
    Texto {
        /// Texto padrão.
        padrao: &'static str,
    },
}

/// Um campo da janela de armação: id, rótulo e controle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Campo {
    /// Id do campo (chave guardada no desenho).
    pub id: &'static str,
    /// Rótulo mostrado na janela.
    pub rotulo: String,
    /// Controle e padrão.
    pub controle: Controle,
}

impl Campo {
    /// Campo de escolha.
    fn escolha(id: &'static str, rotulo: &str, opcoes: Opcoes, padrao: usize) -> Self {
        Self {
            id,
            rotulo: rotulo.to_owned(),
            controle: Controle::Escolha { opcoes, padrao },
        }
    }

    /// Campo de texto.
    fn texto(id: &'static str, rotulo: &str, padrao: &'static str) -> Self {
        Self {
            id,
            rotulo: rotulo.to_owned(),
            controle: Controle::Texto { padrao },
        }
    }
}

/// Índice de uma bitola em `Bitola::TODAS` (o padrão do Choice). Bitola fora da lista é 0 (não acontece).
fn indice_bitola(bitola: Bitola) -> usize {
    Bitola::TODAS.iter().position(|b| *b == bitola).unwrap_or(0)
}

/// Rótulo da zona adensada (`comp` ou `esp`) no lado `lado` (`pé`, `topo`, `início` ou `fim`).
fn rotulo_zona(lado: &str, parte: &str) -> String {
    if parte == "comp" {
        format!("Zona adensada no {lado}: comprimento (cm; 0 = sem)")
    } else {
        format!("Zona adensada no {lado}: espaçamento (cm)")
    }
}

/// Campos dos estribos e das zonas (iguais no pilar e na viga; só mudam os nomes dos lados).
fn campos_estribos(lado_ini: &str, lado_fim: &str) -> Vec<Campo> {
    vec![
        Campo::escolha(
            "estribo_aco",
            "Aço dos estribos",
            Opcoes::Aco,
            INDICE_ACO_CA50,
        ),
        Campo::escolha(
            "estribo_bitola",
            "Estribos: bitola",
            Opcoes::Bitola,
            indice_bitola(Bitola::D6_3),
        ),
        Campo::texto("estribo_esp", "Estribos: espaçamento máximo (cm)", "15"),
        Campo::texto("zona_ini_comp", &rotulo_zona(lado_ini, "comp"), "0"),
        Campo::texto("zona_ini_esp", &rotulo_zona(lado_ini, "esp"), "10"),
        Campo::texto("zona_fim_comp", &rotulo_zona(lado_fim, "comp"), "0"),
        Campo::texto("zona_fim_esp", &rotulo_zona(lado_fim, "esp"), "10"),
    ]
}

/// Índice do CA-50 no Choice de aço (é a primeira opção).
const INDICE_ACO_CA50: usize = 0;

/// Campos da janela do pilar, na ordem da tabela da Parte 6C1. O pilar não tem barra em U.
pub(crate) fn campos_do_pilar() -> Vec<Campo> {
    let mut campos = vec![
        Campo::escolha("aco", "Aço das barras", Opcoes::Aco, INDICE_ACO_CA50),
        Campo::texto("cobrimento", "Cobrimento (cm)", "3"),
        Campo::escolha(
            "long_bitola",
            "Barras longitudinais: bitola",
            Opcoes::Bitola,
            indice_bitola(Bitola::D12_5),
        ),
        Campo::texto("long_n", ROTULO_LONG_N, "2"),
        Campo::texto("inter_n", ROTULO_INTER_N, "0"),
    ];
    campos.extend(campos_estribos("pé", "topo"));
    campos.push(Campo::texto(
        "espera",
        "Espera acima do topo (cm; 0 = sem)",
        "0",
    ));
    campos.push(Campo::texto("brita", ROTULO_BRITA, "19"));
    campos
}

/// Campos da janela da viga, na ordem da tabela da Parte 6C1.
pub(crate) fn campos_da_viga() -> Vec<Campo> {
    let mut campos = vec![
        Campo::escolha("aco", "Aço das barras", Opcoes::Aco, INDICE_ACO_CA50),
        Campo::texto("cobrimento", "Cobrimento (cm)", "3"),
        Campo::escolha(
            "inf_bitola",
            "Inferior: bitola",
            Opcoes::Bitola,
            indice_bitola(Bitola::D12_5),
        ),
        Campo::texto("inf_n", "Inferior: número de barras (0 = sem)", "3"),
        Campo::escolha("inf_ponta", "Inferior: pontas", Opcoes::Ponta, 0),
        Campo::texto("inf_perna", "Inferior: perna da dobra (cm)", "20"),
        Campo::escolha(
            "sup_bitola",
            "Superior: bitola",
            Opcoes::Bitola,
            indice_bitola(Bitola::D10),
        ),
        Campo::texto("sup_n", "Superior: número de barras (0 = sem)", "2"),
        Campo::escolha("sup_ponta", "Superior: pontas", Opcoes::Ponta, 0),
        Campo::texto("sup_perna", "Superior: perna da dobra (cm)", "20"),
        Campo::escolha(
            "pele_bitola",
            "Pele: bitola",
            Opcoes::Bitola,
            indice_bitola(Bitola::D8),
        ),
        Campo::texto("pele_n", "Pele: barras por lado (0 = sem)", "0"),
    ];
    campos.extend(campos_estribos("início", "fim"));
    campos.push(Campo::texto("brita", ROTULO_BRITA, "19"));
    campos
}

/// Campo de bitola (Choice) com o padrão dado.
fn bitola(id: &'static str, rotulo: &str, padrao: Bitola) -> Campo {
    Campo::escolha(id, rotulo, Opcoes::Bitola, indice_bitola(padrao))
}

/// Rótulos de uma placa armada (laje BIM, ou placa do IFC em pé ou deitada): os de cada face e do ângulo.
/// `face_*` é o rótulo do campo «Malha …»; `lado_*` é o nome que entra nos rótulos das direções.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RotulosPlaca {
    /// Rótulo do campo da face negativa (ex.: «Malha na face inferior»).
    pub face_inf: String,
    /// Rótulo do campo da face positiva (ex.: «Malha na face superior»).
    pub face_sup: String,
    /// Nome da face negativa nos rótulos das direções (ex.: «Inferior» ou «Lado −X»).
    pub lado_inf: String,
    /// Nome da face positiva nos rótulos das direções (ex.: «Superior» ou «Lado +X»).
    pub lado_sup: String,
    /// Rótulo do ângulo da direção 1.
    pub angulo: String,
    /// Texto da recusa quando nenhuma face está ligada (sem o prefixo do comando).
    pub ligue: String,
}

impl RotulosPlaca {
    /// Rótulos da laje deitada (BIM e placa do IFC com eixo vertical): os de sempre.
    pub(crate) fn laje() -> Self {
        Self {
            face_inf: "Malha na face inferior".to_owned(),
            face_sup: "Malha na face superior".to_owned(),
            lado_inf: "Inferior".to_owned(),
            lado_sup: "Superior".to_owned(),
            angulo: ROTULO_ANGULO_LAJE.to_owned(),
            ligue: "ligue ao menos uma face da laje".to_owned(),
        }
    }

    /// Rótulos da placa em pé (IFC): as faces são os lados `neg` (−) e `pos` (+) do eixo horizontal.
    pub(crate) fn em_pe(neg: &str, pos: &str) -> Self {
        Self {
            face_inf: format!("Malha no {}", neg.replacen("Lado ", "lado ", 1)),
            face_sup: format!("Malha no {}", pos.replacen("Lado ", "lado ", 1)),
            lado_inf: neg.to_owned(),
            lado_sup: pos.to_owned(),
            angulo: "Ângulo da direção 1 em relação à horizontal (graus)".to_owned(),
            ligue: "ligue ao menos uma face da placa".to_owned(),
        }
    }
}

/// Campos da laje, na ordem da tabela da Parte 6C2. A direção 1 corre ao longo de X com ângulo 0 (medido).
pub(crate) fn campos_da_laje() -> Vec<Campo> {
    campos_da_placa(&RotulosPlaca::laje())
}

/// Campos de uma placa armada (malha em uma ou duas faces, ângulo da direção 1, pontas e traspasse), na ordem da
/// laje. Com `RotulosPlaca::laje()` são os da laje BIM, ids e padrões iguais aos de antes.
pub(crate) fn campos_da_placa(r: &RotulosPlaca) -> Vec<Campo> {
    let (li, ls) = (r.lado_inf.as_str(), r.lado_sup.as_str());
    vec![
        Campo::escolha("aco", "Aço das barras", Opcoes::Aco, INDICE_ACO_CA50),
        Campo::texto("cobrimento", "Cobrimento (cm)", "3"),
        Campo::texto("angulo", &r.angulo, "0"),
        Campo::escolha("inf", &r.face_inf, Opcoes::SimNao, 0),
        bitola(
            "inf_bitola1",
            &format!("{li}, direção 1: bitola"),
            Bitola::D10,
        ),
        Campo::texto(
            "inf_esp1",
            &format!("{li}, direção 1: espaçamento máximo (cm)"),
            "15",
        ),
        bitola(
            "inf_bitola2",
            &format!("{li}, direção 2: bitola"),
            Bitola::D10,
        ),
        Campo::texto(
            "inf_esp2",
            &format!("{li}, direção 2: espaçamento máximo (cm)"),
            "15",
        ),
        Campo::escolha("sup", &r.face_sup, Opcoes::SimNao, 0),
        bitola(
            "sup_bitola1",
            &format!("{ls}, direção 1: bitola"),
            Bitola::D10,
        ),
        Campo::texto(
            "sup_esp1",
            &format!("{ls}, direção 1: espaçamento máximo (cm)"),
            "15",
        ),
        bitola(
            "sup_bitola2",
            &format!("{ls}, direção 2: bitola"),
            Bitola::D10,
        ),
        Campo::texto(
            "sup_esp2",
            &format!("{ls}, direção 2: espaçamento máximo (cm)"),
            "15",
        ),
        Campo::escolha("dobra", "Pontas nas bordas", Opcoes::DobraLaje, 0),
        Campo::texto(
            traspasse_plano::ID_FCK,
            traspasse_plano::ROTULO_FCK,
            traspasse_plano::TEXTO_FCK_PADRAO,
        ),
        Campo::texto("traspasse", ROTULO_TRASPASSE, ""),
    ]
}

/// Campos da sapata isolada, na ordem da tabela da Parte 6C2. A direção 1 da malha corre ao longo de X (medido).
pub(crate) fn campos_da_sapata() -> Vec<Campo> {
    vec![
        Campo::escolha("aco", "Aço das barras", Opcoes::Aco, INDICE_ACO_CA50),
        Campo::texto("cobrimento", "Cobrimento da sapata (cm)", "5"),
        bitola(
            "m_bitola1",
            "Malha inferior, direção 1 (barras ao longo de X): bitola",
            Bitola::D12_5,
        ),
        Campo::texto(
            "m_esp1",
            "Malha inferior, direção 1 (barras ao longo de X): espaçamento máximo (cm)",
            "15",
        ),
        bitola(
            "m_bitola2",
            "Malha inferior, direção 2 (barras ao longo de Y): bitola",
            Bitola::D12_5,
        ),
        Campo::texto(
            "m_esp2",
            "Malha inferior, direção 2 (barras ao longo de Y): espaçamento máximo (cm)",
            "15",
        ),
        Campo::escolha("m_dobra", "Pontas da malha", Opcoes::DobraSapata, 1),
        Campo::escolha("arranque", "Arranques para o pilar", Opcoes::NaoSim, 0),
        // Padrão de tabela só para o caso de não haver sapata lembrada: a janela põe o topo da sapata (cm).
        Campo::texto("p_largura", "Pilar: largura da seção (cm)", "30"),
        Campo::texto("p_profundidade", "Pilar: profundidade da seção (cm)", "30"),
        Campo::texto("p_cobrimento", "Pilar: cobrimento (cm)", "4,5"),
        bitola("p_bitola", "Pilar: bitola das barras", Bitola::D12_5),
        Campo::texto("p_n", ROTULO_P_N, "2"),
        Campo::texto("p_inter", ROTULO_P_INTER, "0"),
        Campo::escolha(
            "p_estribo_aco",
            "Pilar: aço dos estribos",
            Opcoes::Aco,
            INDICE_ACO_CA50,
        ),
        bitola(
            "p_estribo_bitola",
            "Pilar: bitola dos estribos",
            Bitola::D6_3,
        ),
        Campo::texto("p_estribos", "Estribos do pilar dentro da sapata", "2"),
        Campo::texto("pe", "Pé do arranque (cm)", "30"),
        Campo::texto(
            "espera",
            "Espera do arranque acima do topo da sapata (cm)",
            "60",
        ),
    ]
}

/// Campos do muro de arrimo, na ordem da tabela da Parte 6C2. Esquerda é `T+` (olhando do início para o fim).
pub(crate) fn campos_do_muro() -> Vec<Campo> {
    vec![
        Campo::escolha("aco", "Aço das barras", Opcoes::Aco, INDICE_ACO_CA50),
        Campo::texto("cobrimento", "Cobrimento (cm)", "4"),
        Campo::escolha(
            "esq",
            "Face esquerda da parede (olhando do início para o fim)",
            Opcoes::SimNao,
            0,
        ),
        bitola("esq_v_bitola", "Esquerda, verticais: bitola", Bitola::D12_5),
        Campo::texto(
            "esq_v_esp",
            "Esquerda, verticais: espaçamento máximo (cm)",
            "15",
        ),
        bitola("esq_h_bitola", "Esquerda, horizontais: bitola", Bitola::D10),
        Campo::texto(
            "esq_h_esp",
            "Esquerda, horizontais: espaçamento máximo (cm)",
            "20",
        ),
        Campo::escolha("dir", "Face direita da parede", Opcoes::SimNao, 0),
        bitola("dir_v_bitola", "Direita, verticais: bitola", Bitola::D12_5),
        Campo::texto(
            "dir_v_esp",
            "Direita, verticais: espaçamento máximo (cm)",
            "15",
        ),
        bitola("dir_h_bitola", "Direita, horizontais: bitola", Bitola::D10),
        Campo::texto(
            "dir_h_esp",
            "Direita, horizontais: espaçamento máximo (cm)",
            "20",
        ),
        Campo::texto("pe", "Pé das verticais dentro da sapata (cm)", "30"),
        Campo::escolha("ss", "Sapata: malha superior", Opcoes::SimNao, 0),
        bitola(
            "ss_t_bitola",
            "Sapata superior, transversais: bitola",
            Bitola::D12_5,
        ),
        Campo::texto(
            "ss_t_esp",
            "Sapata superior, transversais: espaçamento máximo (cm)",
            "15",
        ),
        bitola(
            "ss_l_bitola",
            "Sapata superior, longitudinais: bitola",
            Bitola::D10,
        ),
        Campo::texto(
            "ss_l_esp",
            "Sapata superior, longitudinais: espaçamento máximo (cm)",
            "20",
        ),
        Campo::escolha("si", "Sapata: malha inferior", Opcoes::SimNao, 0),
        bitola(
            "si_t_bitola",
            "Sapata inferior, transversais: bitola",
            Bitola::D12_5,
        ),
        Campo::texto(
            "si_t_esp",
            "Sapata inferior, transversais: espaçamento máximo (cm)",
            "15",
        ),
        bitola(
            "si_l_bitola",
            "Sapata inferior, longitudinais: bitola",
            Bitola::D10,
        ),
        Campo::texto(
            "si_l_esp",
            "Sapata inferior, longitudinais: espaçamento máximo (cm)",
            "20",
        ),
        Campo::texto(
            traspasse_plano::ID_FCK,
            traspasse_plano::ROTULO_FCK,
            traspasse_plano::TEXTO_FCK_PADRAO,
        ),
        Campo::texto("traspasse", ROTULO_TRASPASSE, ""),
    ]
}

/// Campos da janela do tipo dado. Parede (só lida e regravada) não tem janela.
pub(crate) fn campos_do(tipo: TipoArmacao) -> Vec<Campo> {
    match tipo {
        TipoArmacao::Pilar => campos_do_pilar(),
        TipoArmacao::Viga => campos_da_viga(),
        TipoArmacao::Laje => campos_da_laje(),
        TipoArmacao::Sapata => campos_da_sapata(),
        TipoArmacao::Muro => campos_do_muro(),
        TipoArmacao::Parede => Vec::new(),
    }
}

/// Valores padrão da tabela, como pares (id, campo) para a janela.
pub(crate) fn padroes_da_tabela(campos: &[Campo]) -> Vec<(String, CampoJanela)> {
    campos
        .iter()
        .map(|campo| {
            let valor = match campo.controle {
                Controle::Escolha { padrao, .. } => CampoJanela::Indice(padrao),
                Controle::Texto { padrao } => CampoJanela::Texto(padrao.to_owned()),
            };
            (campo.id.to_owned(), valor)
        })
        .collect()
}

/// O mapa da janela a partir dos campos guardados (o mesmo formato que a resposta da janela traz).
pub(crate) fn mapa_de_campos(campos: &[(String, CampoJanela)]) -> HashMap<String, DialogValue> {
    campos
        .iter()
        .map(|(chave, campo)| {
            let valor = match campo {
                CampoJanela::Indice(index) => DialogValue::Choice {
                    index: *index,
                    text: String::new(),
                },
                CampoJanela::Texto(texto) => DialogValue::Text(texto.clone()),
            };
            (chave.clone(), valor)
        })
        .collect()
}

/// Tipo da peça BIM para a armação. Pilar, viga retangulares, laje maciça, sapata isolada e muro de arrimo são armados;
/// os outros tipos dão erro, com o rótulo do tipo.
pub(crate) fn tipo_da_peca(elemento: &ElementoBim) -> Result<TipoArmacao, String> {
    match elemento {
        ElementoBim::PilarRetangular { .. } => Ok(TipoArmacao::Pilar),
        ElementoBim::VigaRetangular { .. } => Ok(TipoArmacao::Viga),
        ElementoBim::LajeMacica { .. } => Ok(TipoArmacao::Laje),
        ElementoBim::SapataIsolada { .. } => Ok(TipoArmacao::Sapata),
        ElementoBim::MuroArrimo { .. } => Ok(TipoArmacao::Muro),
        ElementoBim::SolidoLivre { .. } => Err(format!(
            "{COMANDO}: concreto de sólido livre não tem armação padrão; use TRS_ARMADURACORTE e TRS_BARRA"
        )),
        ElementoBim::PilarCircular { .. }
        | ElementoBim::VigaT { .. }
        | ElementoBim::BueiroCelular { .. } => Err(format!(
            "{COMANDO}: {} ainda não tem armação padrão",
            elemento.tipo().rotulo()
        )),
    }
}

/// Dimensões e pose de um pilar retangular: `a` (largura) e `b` (profundidade), `L = +Z`. `None` para outro tipo.
pub(crate) fn prisma_do_pilar(elemento: &ElementoBim) -> Option<(Prisma, PoseDoPrisma)> {
    let ElementoBim::PilarRetangular {
        base,
        largura,
        profundidade,
        altura,
        rotacao_rad,
        ..
    } = elemento
    else {
        return None;
    };
    let (sin_r, cos_r) = rotacao_rad.sin_cos();
    let prisma = Prisma {
        largura_cm: largura * CM_POR_M,
        altura_cm: profundidade * CM_POR_M,
        comprimento_cm: altura * CM_POR_M,
    };
    let pose = PoseDoPrisma {
        origem_m: *base,
        a: [cos_r, sin_r, 0.0],
        b: [-sin_r, cos_r, 0.0],
    };
    Some((prisma, pose))
}

/// Produto vetorial `x × y`.
fn cruz(x: [f64; 3], y: [f64; 3]) -> [f64; 3] {
    [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ]
}

/// Quadro de um eixo `inicio → fim`: o comprimento (m) e os eixos `u` (ao longo do eixo), `v` (horizontal, à esquerda de
/// `u`) e `w = u × v` (para cima numa peça horizontal). `None` se o eixo tem comprimento nulo. É a regra da viga, usada
/// também pelo muro.
pub(crate) fn quadro_do_eixo(inicio: [f64; 3], fim: [f64; 3]) -> Option<Quadro> {
    let d = [fim[0] - inicio[0], fim[1] - inicio[1], fim[2] - inicio[2]];
    let comprimento_m = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if tol::nulo_comprimento(comprimento_m) {
        return None;
    }
    let u = [
        d[0] / comprimento_m,
        d[1] / comprimento_m,
        d[2] / comprimento_m,
    ];
    let horizontal = u[0].hypot(u[1]);
    let v = if tol::nulo_comprimento(horizontal) {
        [1.0, 0.0, 0.0]
    } else {
        [-u[1] / horizontal, u[0] / horizontal, 0.0]
    };
    let w = cruz(u, v);
    Some(Quadro {
        comprimento_m,
        u,
        v,
        w,
    })
}

/// Quadro de um eixo: ver [`quadro_do_eixo`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Quadro {
    /// Comprimento do eixo, em m.
    pub comprimento_m: f64,
    /// Eixo ao longo de `inicio → fim` (unitário).
    pub u: [f64; 3],
    /// Eixo horizontal, perpendicular a `u` (unitário).
    pub v: [f64; 3],
    /// `u × v` (unitário).
    pub w: [f64; 3],
}

/// Dimensões e pose de uma viga retangular ao longo de `inicio → fim`. `None` para outro tipo. Eixo de comprimento
/// nulo é erro (a mensagem sem o prefixo do comando).
pub(crate) fn prisma_da_viga(
    elemento: &ElementoBim,
) -> Option<Result<(Prisma, PoseDoPrisma), String>> {
    let ElementoBim::VigaRetangular {
        inicio,
        fim,
        largura,
        altura,
        ..
    } = elemento
    else {
        return None;
    };
    let Some(quadro) = quadro_do_eixo(*inicio, *fim) else {
        return Some(Err("eixo da viga com comprimento nulo".to_owned()));
    };
    let prisma = Prisma {
        largura_cm: largura * CM_POR_M,
        altura_cm: altura * CM_POR_M,
        comprimento_cm: quadro.comprimento_m * CM_POR_M,
    };
    let pose = PoseDoPrisma {
        origem_m: *inicio,
        a: quadro.v,
        b: quadro.w,
    };
    Some(Ok((prisma, pose)))
}

/// Rótulo do ângulo da direção 1 da laje (também a mensagem de número inválido).
const ROTULO_ANGULO_LAJE: &str = "Ângulo da direção 1 em relação ao eixo X (graus)";
/// Rótulo do espaçamento da direção 1 da malha inferior da sapata.
const ROTULO_M_ESP1: &str =
    "Malha inferior, direção 1 (barras ao longo de X): espaçamento máximo (cm)";
/// Rótulo do espaçamento da direção 2 da malha inferior da sapata.
const ROTULO_M_ESP2: &str =
    "Malha inferior, direção 2 (barras ao longo de Y): espaçamento máximo (cm)";

/// Laje da peça BIM: contorno em cm relativo à âncora (o 1º vértice, `(x − x0)·100`), espessura em cm, e o plano do
/// contorno na face de BAIXO (`cota_topo − espessura`), com `u = X`, `v = Y`.
pub(crate) fn laje_da_peca(elemento: &ElementoBim) -> Option<(Laje, PlanoMalha)> {
    let ElementoBim::LajeMacica {
        contorno_xy,
        cota_topo,
        espessura,
        ..
    } = elemento
    else {
        return None;
    };
    let ancora = contorno_xy.first()?;
    let (x0, y0) = (ancora[0], ancora[1]);
    let contorno = contorno_xy
        .iter()
        .map(|p| Ponto2 {
            x: (p[0] - x0) * CM_POR_M,
            y: (p[1] - y0) * CM_POR_M,
        })
        .collect();
    let laje = Laje {
        contorno,
        aberturas: Vec::new(),
        espessura_cm: espessura * CM_POR_M,
    };
    let plano = PlanoMalha {
        origem_m: [x0, y0, cota_topo - espessura],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
        fundo_segue_uxv: true,
    };
    Some((laje, plano))
}

/// Sapata da peça BIM: as seis medidas em cm, e a pose com a origem no centro da face de baixo.
pub(crate) fn sapata_da_peca(elemento: &ElementoBim) -> Option<(Sapata, PoseDaPeca)> {
    let ElementoBim::SapataIsolada {
        centro_base,
        largura_x,
        largura_y,
        altura_base,
        altura_pescoco,
        topo_x,
        topo_y,
        ..
    } = elemento
    else {
        return None;
    };
    let sapata = Sapata {
        largura_x_cm: largura_x * CM_POR_M,
        largura_y_cm: largura_y * CM_POR_M,
        altura_bloco_cm: altura_base * CM_POR_M,
        altura_pescoco_cm: altura_pescoco * CM_POR_M,
        topo_x_cm: topo_x * CM_POR_M,
        topo_y_cm: topo_y * CM_POR_M,
    };
    let pose = PoseDaPeca {
        origem_m: *centro_base,
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 1.0, 0.0],
    };
    Some((sapata, pose))
}

/// Muro da peça BIM: a parede e a sapata em cm, e a pose a partir do início (`e1 = u`, `e2 = v`, com `Z = u × v`). Topo
/// mais grosso que a base é recusado aqui, antes da biblioteca (sem o prefixo do comando).
pub(crate) fn muro_da_peca(elemento: &ElementoBim) -> Option<Result<(Muro, PoseDaPeca), String>> {
    let ElementoBim::MuroArrimo {
        inicio,
        fim,
        espessura_base,
        espessura_topo,
        altura,
        largura_sapata,
        espessura_sapata,
        ..
    } = elemento
    else {
        return None;
    };
    let Some(quadro) = quadro_do_eixo(*inicio, *fim) else {
        return Some(Err("eixo do muro com comprimento nulo".to_owned()));
    };
    if espessura_topo > espessura_base {
        return Some(Err(
            "muro com o topo mais grosso que a base não tem armação padrão".to_owned(),
        ));
    }
    if espessura_base > largura_sapata {
        return Some(Err(
            "a base da parede é mais larga que a sapata do muro".to_owned()
        ));
    }
    let muro = Muro {
        parede: Parede {
            comprimento_cm: quadro.comprimento_m * CM_POR_M,
            altura_cm: altura * CM_POR_M,
            espessura_base_cm: espessura_base * CM_POR_M,
            espessura_topo_cm: espessura_topo * CM_POR_M,
        },
        largura_sapata_cm: largura_sapata * CM_POR_M,
        espessura_sapata_cm: espessura_sapata * CM_POR_M,
    };
    let pose = PoseDaPeca {
        origem_m: *inicio,
        e1: quadro.u,
        e2: quadro.v,
    };
    Some(Ok((muro, pose)))
}

/// O que está sobre uma sapata: nenhum pilar, um pilar do projeto, ou mais de um.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Sobre<'a> {
    /// Nenhum pilar na cota do topo com o centro dentro do retângulo do topo.
    Nenhum,
    /// Um pilar retangular do projeto.
    Um(&'a ElementoBim),
    /// Mais de um pilar.
    Varios,
}

/// Pilar retangular do projeto sobre a sapata: a base na cota do topo (`centro_base.z + altura_base + altura_pescoco`,
/// com `tol::igual_comprimento`) e o centro da base dentro do retângulo do topo (com `tol::COMPRIMENTO` de folga).
/// Quem não é sapata isolada não tem pilar sobre si.
pub(crate) fn pilar_sobre<'a>(elementos: &'a [ElementoBim], sapata: &ElementoBim) -> Sobre<'a> {
    let achados: Vec<&'a ElementoBim> = elementos.iter().filter(|e| apoia(sapata, e)).collect();
    match (achados.first(), achados.len()) {
        (None, _) => Sobre::Nenhum,
        (Some(pilar), 1) => Sobre::Um(pilar),
        _ => Sobre::Varios,
    }
}

/// Se a sapata isolada `sapata` apoia o pilar retangular `pilar`: a base do pilar na cota do topo da sapata (com
/// `tol::igual_comprimento`) e o centro da base dentro do retângulo do topo (com `tol::COMPRIMENTO` de folga). Peça que não
/// é sapata isolada, ou que não é pilar retangular, não apoia nada.
fn apoia(sapata: &ElementoBim, pilar: &ElementoBim) -> bool {
    let ElementoBim::SapataIsolada {
        centro_base,
        topo_x,
        topo_y,
        altura_base,
        altura_pescoco,
        ..
    } = sapata
    else {
        return false;
    };
    let ElementoBim::PilarRetangular { base, .. } = pilar else {
        return false;
    };
    let cota_topo = centro_base[2] + altura_base + altura_pescoco;
    tol::igual_comprimento(base[2], cota_topo)
        && (base[0] - centro_base[0]).abs() <= topo_x / 2.0 + tol::COMPRIMENTO
        && (base[1] - centro_base[1]).abs() <= topo_y / 2.0 + tol::COMPRIMENTO
}

/// As sapatas de `elementos` em que [`apoia`] vale para o pilar, na ordem do projeto.
pub(crate) fn sapatas_sob<'a>(
    elementos: &'a [ElementoBim],
    pilar: &ElementoBim,
) -> Vec<&'a ElementoBim> {
    elementos.iter().filter(|s| apoia(s, pilar)).collect()
}

/// Valor de um campo guardado como número (vírgula ou ponto); `None` se não é número, ou se o campo é uma escolha.
pub(crate) fn numero_do_campo(campo: Option<&CampoJanela>) -> Option<f64> {
    match campo {
        Some(CampoJanela::Texto(texto)) => numero_digitado(texto),
        _ => None,
    }
}

/// Cobrimento que o pilar novo sobre sapata (ou a sapata nova sem pilar) sugere: o texto lembrado, como está, se é número
/// maior que [`COBRIMENTO_SOLO_CM`]; senão `4,5`. Sem lembrança, `4,5`.
pub(crate) fn cobrimento_no_solo(lembrado: Option<&CampoJanela>) -> CampoJanela {
    match lembrado {
        Some(campo @ CampoJanela::Texto(_))
            if numero_do_campo(lembrado).is_some_and(|cm| cm > COBRIMENTO_SOLO_CM) =>
        {
            campo.clone()
        }
        _ => CampoJanela::Texto(cota_texto(COBRIMENTO_SOLO_CM)),
    }
}

/// Dimensão máxima da brita, em mm, da janela: sem o campo `brita` (armação antiga), 19; com ele, positivo.
pub(crate) fn brita_de(mapa: &HashMap<String, DialogValue>) -> Result<f64, String> {
    if !mapa.contains_key("brita") {
        return Ok(BRITA_PADRAO_MM);
    }
    positivo_de(mapa, "brita", ROTULO_BRITA, COMANDO)
}

/// Campos do pilar (à esquerda, na janela dele) copiados para o arranque da sapata (à direita, na janela dela).
pub(crate) const CAMPOS_DO_PILAR_NO_ARRANQUE: [(&str, &str); 6] = [
    ("cobrimento", "p_cobrimento"),
    ("long_bitola", "p_bitola"),
    ("long_n", "p_n"),
    ("inter_n", "p_inter"),
    ("estribo_aco", "p_estribo_aco"),
    ("estribo_bitola", "p_estribo_bitola"),
];

/// Número digitado num campo de texto: vírgula ou ponto, espaços aparados; `None` se não é um número finito.
fn numero_digitado(texto: &str) -> Option<f64> {
    texto
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

/// Um campo do arranque e o correspondente do pilar são o mesmo valor: índice por igualdade; texto como números com
/// folga `tol::HV` (então «3» e «3,0» são iguais), ou, se algum não é número, pelo texto aparado. Campo ausente num
/// dos lados, ou variantes diferentes, difere.
fn mesmo_campo(do_pilar: Option<&CampoJanela>, do_arranque: Option<&CampoJanela>) -> bool {
    match (do_pilar, do_arranque) {
        (Some(CampoJanela::Indice(a)), Some(CampoJanela::Indice(b))) => a == b,
        (Some(CampoJanela::Texto(a)), Some(CampoJanela::Texto(b))) => {
            match (numero_digitado(a), numero_digitado(b)) {
                (Some(x), Some(y)) => (x - y).abs() <= tol::HV,
                _ => a.trim() == b.trim(),
            }
        }
        _ => false,
    }
}

/// Avisos depois de gravar uma sapata, quando o arranque não casa com o pilar de cima. Com arranque «Sim»: sem pilar
/// retangular com a base no topo da sapata (o arranque fica no centro, sem giro); ou um pilar de outra seção que a
/// digitada (as hastes ficam fora das barras dele); e, se o pilar está armado como pilar (`do_pilar`), um dos seis
/// campos de `CAMPOS_DO_PILAR_NO_ARRANQUE` que difere das barras dele. Com arranque «Não»: só se a sapata já estava
/// armada (`rearmou`) e há um pilar em cima, que fica sem arranque. Mais de um pilar, ou peça que não é sapata, não tem
/// aviso (a execução já recusou, ou não há arranque). A folga da seção é `tol::COMPRIMENTO` em cm × 100.
pub(crate) fn avisos_do_arranque(
    elementos: &[ElementoBim],
    sapata: &ElementoBim,
    campos: &[(String, CampoJanela)],
    rearmou: bool,
    do_pilar: Option<&[(String, CampoJanela)]>,
) -> Vec<String> {
    if !matches!(sapata, ElementoBim::SapataIsolada { .. }) {
        return Vec::new();
    }
    let campo = |id: &str| campos.iter().find(|(k, _)| k == id).map(|(_, v)| v);
    let id_sapata = sapata.id();
    let sobre = pilar_sobre(elementos, sapata);
    if campo("arranque") == Some(&CampoJanela::Indice(0)) {
        return match sobre {
            Sobre::Um(ElementoBim::PilarRetangular { id, .. }) if rearmou => vec![format!(
                "{COMANDO}: há o pilar {id} sobre a sapata {id_sapata}, e ela está sem arranque"
            )],
            _ => Vec::new(),
        };
    }
    if campo("arranque") != Some(&CampoJanela::Indice(1)) {
        return Vec::new();
    }
    match sobre {
        Sobre::Nenhum => vec![format!(
            "{COMANDO}: não há pilar retangular com a base no topo da sapata {id_sapata}; o arranque ficou no centro dela, sem giro"
        )],
        Sobre::Um(ElementoBim::PilarRetangular {
            id,
            largura,
            profundidade,
            ..
        }) => {
            let mut avisos = Vec::new();
            let folga_cm = tol::COMPRIMENTO * CM_POR_M;
            let igual = |digitado: Option<f64>, metros: f64| {
                digitado.is_some_and(|cm| (cm - metros * CM_POR_M).abs() <= folga_cm)
            };
            let digitado = |id: &str| match campo(id) {
                Some(CampoJanela::Texto(t)) => numero_digitado(t),
                _ => None,
            };
            let (dig_largura, dig_profundidade) =
                (digitado("p_largura"), digitado("p_profundidade"));
            if !igual(dig_largura, *largura) || !igual(dig_profundidade, *profundidade) {
                avisos.push(format!(
                    "{COMANDO}: a seção do arranque ({} × {} cm) não é a do pilar {id} ({} × {} cm); confira",
                    dig_largura.map(cota_texto).unwrap_or_default(),
                    dig_profundidade.map(cota_texto).unwrap_or_default(),
                    cota_texto(*largura * CM_POR_M),
                    cota_texto(*profundidade * CM_POR_M)
                ));
            }
            if let Some(do_pilar) = do_pilar {
                let barras_diferem = CAMPOS_DO_PILAR_NO_ARRANQUE.iter().any(|(de, para)| {
                    let no_pilar = do_pilar.iter().find(|(k, _)| k == de).map(|(_, v)| v);
                    !mesmo_campo(no_pilar, campo(para))
                });
                if barras_diferem {
                    avisos.push(format!(
                        "{COMANDO}: as barras do arranque não são as do pilar {id}; confira"
                    ));
                }
            }
            avisos
        }
        _ => Vec::new(),
    }
}

/// Centro do pilar, num eixo da sapata, encostado para dentro quando a face dele passa da borda do topo por menos de
/// 0,01 cm (ruído das cotas em UTM). `semi_cm` é a meia medida do pilar (girado) nesse eixo.
fn centro_no_topo(centro_cm: f64, semi_cm: f64, topo_cm: f64) -> f64 {
    let limite = topo_cm / 2.0 - semi_cm;
    let passa = centro_cm.abs() - limite;
    if passa > 0.0 && passa < tol::COMPRIMENTO * CM_POR_M {
        limite.max(0.0).copysign(centro_cm)
    } else {
        centro_cm
    }
}

/// Medida do pilar que passa do topo da sapata por menos de 0,01 cm (`tol::COMPRIMENTO` × 100) vale a do topo: é ruído de
/// arredondamento da janela, e a biblioteca só aceita a seção que cabe.
fn no_topo(medida_cm: f64, topo_cm: f64) -> f64 {
    if medida_cm > topo_cm && medida_cm - topo_cm < tol::COMPRIMENTO * CM_POR_M {
        topo_cm
    } else {
        medida_cm
    }
}

/// Traspasse digitado da janela, só o número: confere antes o fck da peça. Vazio (calcular) e 0 (não emendar) dão `None`;
/// o resolvedor de `traspasse_plano` põe o resto. Negativo e texto que não é número são erro.
fn traspasse_de(mapa: &HashMap<String, DialogValue>) -> Result<Option<f64>, String> {
    traspasse_plano::fck_de(mapa, COMANDO)?;
    let pedido = traspasse_plano::traspasse_de(
        mapa,
        traspasse_plano::ID_TRASPASSE,
        ROTULO_TRASPASSE,
        COMANDO,
    )?;
    Ok(traspasse_plano::digitado(pedido))
}

/// Emendas da peça (aço, fck e alternadas) e o pedido de traspasse da janela (calcular, não emendar ou digitado).
pub(crate) fn emendas_de(
    mapa: &HashMap<String, DialogValue>,
    aco: Aco,
    alternadas: bool,
) -> Result<(Emendas, Traspasse), String> {
    let fck_mpa = traspasse_plano::fck_de(mapa, COMANDO)?;
    let pedido = traspasse_plano::traspasse_de(
        mapa,
        traspasse_plano::ID_TRASPASSE,
        ROTULO_TRASPASSE,
        COMANDO,
    )?;
    Ok((
        Emendas {
            aco,
            fck_mpa,
            alternadas,
        },
        pedido,
    ))
}

/// Tipos que têm traspasse na janela: laje (e placa), muro e parede. Pilar, viga e sapata não emendam por aqui.
pub(crate) const fn tem_traspasse(tipo: TipoArmacao) -> bool {
    matches!(
        tipo,
        TipoArmacao::Laje | TipoArmacao::Muro | TipoArmacao::Parede
    )
}

/// Uma direção da malha: bitola, espaçamento máximo (lido com o rótulo dado) e o traspasse dado.
fn direcao_de(
    mapa: &HashMap<String, DialogValue>,
    bitola_id: &str,
    esp_id: &str,
    rotulo_esp: &str,
    traspasse: Option<f64>,
) -> Result<DirecaoMalha, String> {
    let bitola = bitola_de(mapa, bitola_id, Bitola::D10);
    let espacamento_cm = positivo_de(mapa, esp_id, rotulo_esp, COMANDO)?;
    Ok(DirecaoMalha {
        bitola,
        regra: RegraDistribuicao::Espacamento(espacamento_cm),
        traspasse_cm: traspasse,
    })
}

/// Malha de uma face da laje (`prefixo` = `inf` ou `sup`): as duas direções, com o traspasse e a dobra das bordas.
fn malha_da_face_laje(
    mapa: &HashMap<String, DialogValue>,
    prefixo: &str,
    lado: &str,
    dobra: bool,
    traspasse: Option<f64>,
) -> Result<MalhaDeFace, String> {
    let direcao_1 = direcao_de(
        mapa,
        &format!("{prefixo}_bitola1"),
        &format!("{prefixo}_esp1"),
        &format!("{lado}, direção 1: espaçamento máximo (cm)"),
        traspasse,
    )?;
    let direcao_2 = direcao_de(
        mapa,
        &format!("{prefixo}_bitola2"),
        &format!("{prefixo}_esp2"),
        &format!("{lado}, direção 2: espaçamento máximo (cm)"),
        traspasse,
    )?;
    Ok(MalhaDeFace {
        direcao_1,
        direcao_2: Some(direcao_2),
        externa_e_a_2: false,
        dobra_na_borda: dobra,
        dobra_na_abertura: false,
        perna_cm: None,
    })
}

/// Pedido da laje BIM a partir do mapa da janela. Face desligada não tem campos lidos; as duas desligadas são erro.
pub(crate) fn pedido_laje(mapa: &HashMap<String, DialogValue>) -> Result<PedidoLaje, String> {
    pedido_placa(mapa, &RotulosPlaca::laje())
}

/// Pedido de uma placa a partir do mapa da janela, com os rótulos dados (laje BIM ou placa do IFC). A face
/// negativa é `inf` e a positiva é `sup`; quem chama troca as faces se o lado da peça pedir. O ângulo sai como
/// digitado, em radianos (quem chama corrige a referência, se for o caso).
pub(crate) fn pedido_placa(
    mapa: &HashMap<String, DialogValue>,
    r: &RotulosPlaca,
) -> Result<PedidoLaje, String> {
    let inf = escolha_de(mapa, "inf", &[true, false], true);
    let sup = escolha_de(mapa, "sup", &[true, false], true);
    if !inf && !sup {
        return Err(format!("{COMANDO}: {}", r.ligue));
    }
    let aco = aco_de(mapa, "aco");
    let cobrimento_cm = positivo_de(mapa, "cobrimento", "Cobrimento (cm)", COMANDO)?;
    let angulo_graus = numero_de(mapa, "angulo", &r.angulo, COMANDO)?
        .ok_or_else(|| format!("{COMANDO}: {}: número inválido", r.angulo))?;
    let traspasse = traspasse_de(mapa)?;
    let dobra = escolha_de(mapa, "dobra", &[false, true], false);
    let face_do_contorno = if inf {
        Some(malha_da_face_laje(
            mapa,
            "inf",
            &r.lado_inf,
            dobra,
            traspasse,
        )?)
    } else {
        None
    };
    let face_oposta = if sup {
        Some(malha_da_face_laje(
            mapa,
            "sup",
            &r.lado_sup,
            dobra,
            traspasse,
        )?)
    } else {
        None
    };
    Ok(PedidoLaje {
        aco,
        cobrimento_cm,
        angulo_rad: Some(angulo_graus.to_radians()),
        comprimento_minimo_cm: MINIMO_TRECHO_CM,
        emendas_alternadas: true,
        face_do_contorno,
        face_oposta,
    })
}

/// Malha inferior da sapata isolada: as duas direções, sem traspasse; as pontas seguem o campo `m_dobra`.
fn malha_inferior_sapata(mapa: &HashMap<String, DialogValue>) -> Result<MalhaDeFace, String> {
    let dobra = escolha_de(mapa, "m_dobra", &[false, true], false);
    let direcao_1 = direcao_de(mapa, "m_bitola1", "m_esp1", ROTULO_M_ESP1, None)?;
    let direcao_2 = direcao_de(mapa, "m_bitola2", "m_esp2", ROTULO_M_ESP2, None)?;
    Ok(MalhaDeFace {
        direcao_1,
        direcao_2: Some(direcao_2),
        externa_e_a_2: false,
        dobra_na_borda: dobra,
        dobra_na_abertura: false,
        perna_cm: None,
    })
}

/// Arranque do pilar sobre a sapata (só com `arranque = Sim`). Sem pilar, o centro é a origem e o ângulo é zero; com um
/// pilar do projeto, o centro é o da base dele em relação à sapata (cm) e o ângulo é o dele. Mais de um pilar é erro.
/// `topo_cm` é o topo da sapata (x, y): a seção do pilar que passa dele por menos de 0,01 cm vale a do topo.
fn arranque_de(
    mapa: &HashMap<String, DialogValue>,
    sobre: Sobre,
    centro_base: [f64; 3],
    topo_cm: (f64, f64),
) -> Result<Option<PilarSobreASapata>, String> {
    if !escolha_de(mapa, "arranque", &[false, true], false) {
        return Ok(None);
    }
    // Desvio do centro do pilar menor que a tolerância de comprimento é o mesmo centro (em UTM as cotas trazem ruído).
    let desvio_cm = |a: f64, b: f64| {
        if (a - b).abs() < tol::COMPRIMENTO {
            0.0
        } else {
            (a - b) * CM_POR_M
        }
    };
    let (centro_x_cm, centro_y_cm, angulo_rad) = match sobre {
        Sobre::Nenhum => (0.0, 0.0, 0.0),
        Sobre::Um(ElementoBim::PilarRetangular {
            base, rotacao_rad, ..
        }) => (
            desvio_cm(base[0], centro_base[0]),
            desvio_cm(base[1], centro_base[1]),
            *rotacao_rad,
        ),
        Sobre::Um(_) => (0.0, 0.0, 0.0),
        Sobre::Varios => {
            return Err(format!(
                "{COMANDO}: há mais de um pilar sobre a sapata; arme com arranque = Não ou deixe um pilar só"
            ));
        }
    };
    // Com o pilar mais perto de 90° que de 0°, a largura dele corre ao longo de Y.
    let (sen, cos) = (angulo_rad.sin().abs(), angulo_rad.cos().abs());
    let (topo_a, topo_b) = if sen > cos {
        (topo_cm.1, topo_cm.0)
    } else {
        topo_cm
    };
    let largura_cm = no_topo(
        positivo_de(mapa, "p_largura", "Pilar: largura da seção (cm)", COMANDO)?,
        topo_a,
    );
    let altura_cm = no_topo(
        positivo_de(
            mapa,
            "p_profundidade",
            "Pilar: profundidade da seção (cm)",
            COMANDO,
        )?,
        topo_b,
    );
    let semi_x = (largura_cm * cos + altura_cm * sen) / 2.0;
    let semi_y = (largura_cm * sen + altura_cm * cos) / 2.0;
    let centro_x_cm = centro_no_topo(centro_x_cm, semi_x, topo_cm.0);
    let centro_y_cm = centro_no_topo(centro_y_cm, semi_y, topo_cm.1);
    let cobrimento_cm = positivo_de(mapa, "p_cobrimento", "Pilar: cobrimento (cm)", COMANDO)?;
    let bitola = bitola_de(mapa, "p_bitola", Bitola::D12_5);
    let n = inteiro_de(mapa, "p_n", ROTULO_P_N, 2)?;
    let inter = inteiro_de(mapa, "p_inter", ROTULO_P_INTER, 0)?;
    let estribo = bitola_de(mapa, "p_estribo_bitola", Bitola::D6_3);
    let aco_estribo = aco_de(mapa, "p_estribo_aco");
    let estribos = inteiro_de(mapa, "p_estribos", "Estribos do pilar dentro da sapata", 0)?;
    let pe_cm = positivo_de(mapa, "pe", "Pé do arranque (cm)", COMANDO)?;
    let espera_cm = positivo_de(
        mapa,
        "espera",
        "Espera do arranque acima do topo da sapata (cm)",
        COMANDO,
    )?;
    let barras = BarrasDoPilar { bitola, n };
    Ok(Some(PilarSobreASapata {
        largura_cm,
        altura_cm,
        centro_x_cm,
        centro_y_cm,
        angulo_rad,
        cobrimento_cm,
        estribo,
        aco_estribo,
        inferior: Some(barras),
        superior: Some(barras),
        pele: (inter > 0).then_some(BarrasDoPilar { bitola, n: inter }),
        pe_cm,
        espera_cm,
        estribos,
    }))
}

/// Pedido da sapata isolada: aço, cobrimento, malha inferior e o arranque (ver [`arranque_de`]).
fn pedido_sapata(
    mapa: &HashMap<String, DialogValue>,
    sobre: Sobre,
    sapata: &Sapata,
    centro_base: [f64; 3],
) -> Result<PedidoSapata, String> {
    let aco = aco_de(mapa, "aco");
    let cobrimento_cm = positivo_de(mapa, "cobrimento", "Cobrimento da sapata (cm)", COMANDO)?;
    let malha = malha_inferior_sapata(mapa)?;
    let topo_cm = (sapata.topo_x_cm, sapata.topo_y_cm);
    let pilar = arranque_de(mapa, sobre, centro_base, topo_cm)?;
    Ok(PedidoSapata {
        aco,
        cobrimento_cm,
        malha,
        pilar,
    })
}

/// Face da parede (`prefixo` = `esq`, `dir`, `mais` ou `menos`): a vertical (com o pé, se `pe_cm` for dado) e as
/// horizontais por dentro. Sem pé, a vertical é reta (parede do IFC).
fn face_de_parede(
    mapa: &HashMap<String, DialogValue>,
    prefixo: &str,
    lado: &str,
    traspasse: Option<f64>,
    pe_cm: Option<f64>,
) -> Result<FaceDaParede, String> {
    let vertical = bitola_de(mapa, &format!("{prefixo}_v_bitola"), Bitola::D12_5);
    let espacamento_vertical_cm = positivo_de(
        mapa,
        &format!("{prefixo}_v_esp"),
        &format!("{lado}, verticais: espaçamento máximo (cm)"),
        COMANDO,
    )?;
    let horizontal = bitola_de(mapa, &format!("{prefixo}_h_bitola"), Bitola::D10);
    let espacamento_h = positivo_de(
        mapa,
        &format!("{prefixo}_h_esp"),
        &format!("{lado}, horizontais: espaçamento máximo (cm)"),
        COMANDO,
    )?;
    Ok(FaceDaParede {
        vertical,
        espacamento_vertical_cm,
        horizontal,
        regra_horizontal: RegraDistribuicao::Espacamento(espacamento_h),
        traspasse_horizontal_cm: traspasse,
        pe_cm,
    })
}

/// Malha de uma face da sapata do muro (`prefixo` = `ss` ou `si`): transversais na direção 1, longitudinais na 2.
fn malha_da_sapata_do_muro(
    mapa: &HashMap<String, DialogValue>,
    prefixo: &str,
    lado: &str,
    traspasse: Option<f64>,
) -> Result<MalhaDeFace, String> {
    let transversais = direcao_de(
        mapa,
        &format!("{prefixo}_t_bitola"),
        &format!("{prefixo}_t_esp"),
        &format!("{lado}, transversais: espaçamento máximo (cm)"),
        traspasse,
    )?;
    let longitudinais = direcao_de(
        mapa,
        &format!("{prefixo}_l_bitola"),
        &format!("{prefixo}_l_esp"),
        &format!("{lado}, longitudinais: espaçamento máximo (cm)"),
        traspasse,
    )?;
    Ok(MalhaDeFace {
        direcao_1: transversais,
        direcao_2: Some(longitudinais),
        externa_e_a_2: false,
        dobra_na_borda: false,
        dobra_na_abertura: false,
        perna_cm: None,
    })
}

/// Pedido do muro a partir do mapa da janela. Face ou malha da sapata desligada não tem campos lidos; sem face, é erro.
pub(crate) fn pedido_muro(mapa: &HashMap<String, DialogValue>) -> Result<PedidoMuro, String> {
    let esq = escolha_de(mapa, "esq", &[true, false], true);
    let dir = escolha_de(mapa, "dir", &[true, false], true);
    if !esq && !dir {
        return Err(format!("{COMANDO}: ligue ao menos uma face da parede"));
    }
    let aco = aco_de(mapa, "aco");
    let cobrimento_cm = positivo_de(mapa, "cobrimento", "Cobrimento (cm)", COMANDO)?;
    let traspasse = traspasse_de(mapa)?;
    let pe_cm = positivo_de(
        mapa,
        "pe",
        "Pé das verticais dentro da sapata (cm)",
        COMANDO,
    )?;
    let face_mais = if esq {
        Some(face_de_parede(
            mapa,
            "esq",
            "Esquerda",
            traspasse,
            Some(pe_cm),
        )?)
    } else {
        None
    };
    let face_menos = if dir {
        Some(face_de_parede(
            mapa,
            "dir",
            "Direita",
            traspasse,
            Some(pe_cm),
        )?)
    } else {
        None
    };
    let sapata_superior = if escolha_de(mapa, "ss", &[true, false], true) {
        Some(malha_da_sapata_do_muro(
            mapa,
            "ss",
            "Sapata superior",
            traspasse,
        )?)
    } else {
        None
    };
    let sapata_inferior = if escolha_de(mapa, "si", &[true, false], true) {
        Some(malha_da_sapata_do_muro(
            mapa,
            "si",
            "Sapata inferior",
            traspasse,
        )?)
    } else {
        None
    };
    Ok(PedidoMuro {
        aco,
        cobrimento_cm,
        comprimento_minimo_cm: MINIMO_TRECHO_CM,
        emendas_alternadas: true,
        face_mais,
        face_menos,
        sapata_superior,
        sapata_inferior,
    })
}

/// Rótulos dos dois lados de uma parede do IFC: `mais` é o lado positivo do eixo horizontal (ex.: «Lado +X») e
/// `menos` o negativo (ex.: «Lado −X»). Os ids dos campos são sempre `mais` e `menos`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RotulosParede {
    /// Nome do lado positivo (ex.: «Lado +X»).
    pub mais: String,
    /// Nome do lado negativo (ex.: «Lado −X»).
    pub menos: String,
}

/// Campos da parede do IFC (Parte 6D2a): aço, cobrimento, uma face por lado (verticais e horizontais, com bitola e
/// espaçamento) e o traspasse. A parede não tem pé. Os padrões são os do plano: verticais Ø10 a cada 15 cm,
/// horizontais Ø10 a cada 20 cm, cobrimento 3 cm, traspasse 60 cm.
pub(crate) fn campos_da_parede(r: &RotulosParede) -> Vec<Campo> {
    let (m, n) = (r.mais.as_str(), r.menos.as_str());
    vec![
        Campo::escolha("aco", "Aço das barras", Opcoes::Aco, INDICE_ACO_CA50),
        Campo::texto("cobrimento", "Cobrimento (cm)", "3"),
        Campo::escolha("mais", &format!("{m} da parede"), Opcoes::SimNao, 0),
        bitola(
            "mais_v_bitola",
            &format!("{m}, verticais: bitola"),
            Bitola::D10,
        ),
        Campo::texto(
            "mais_v_esp",
            &format!("{m}, verticais: espaçamento máximo (cm)"),
            "15",
        ),
        bitola(
            "mais_h_bitola",
            &format!("{m}, horizontais: bitola"),
            Bitola::D10,
        ),
        Campo::texto(
            "mais_h_esp",
            &format!("{m}, horizontais: espaçamento máximo (cm)"),
            "20",
        ),
        Campo::escolha("menos", &format!("{n} da parede"), Opcoes::SimNao, 0),
        bitola(
            "menos_v_bitola",
            &format!("{n}, verticais: bitola"),
            Bitola::D10,
        ),
        Campo::texto(
            "menos_v_esp",
            &format!("{n}, verticais: espaçamento máximo (cm)"),
            "15",
        ),
        bitola(
            "menos_h_bitola",
            &format!("{n}, horizontais: bitola"),
            Bitola::D10,
        ),
        Campo::texto(
            "menos_h_esp",
            &format!("{n}, horizontais: espaçamento máximo (cm)"),
            "20",
        ),
        Campo::texto(
            traspasse_plano::ID_FCK,
            traspasse_plano::ROTULO_FCK,
            traspasse_plano::TEXTO_FCK_PADRAO,
        ),
        Campo::texto("traspasse", ROTULO_TRASPASSE, ""),
    ]
}

/// Pedido da parede do IFC a partir do mapa da janela (sem pé). As duas faces desligadas são erro.
pub(crate) fn pedido_parede(
    mapa: &HashMap<String, DialogValue>,
    r: &RotulosParede,
) -> Result<PedidoParede, String> {
    let mais = escolha_de(mapa, "mais", &[true, false], true);
    let menos = escolha_de(mapa, "menos", &[true, false], true);
    if !mais && !menos {
        return Err(format!("{COMANDO}: ligue ao menos uma face da parede"));
    }
    let aco = aco_de(mapa, "aco");
    let cobrimento_cm = positivo_de(mapa, "cobrimento", "Cobrimento (cm)", COMANDO)?;
    let traspasse = traspasse_de(mapa)?;
    let face_mais = if mais {
        Some(face_de_parede(mapa, "mais", &r.mais, traspasse, None)?)
    } else {
        None
    };
    let face_menos = if menos {
        Some(face_de_parede(mapa, "menos", &r.menos, traspasse, None)?)
    } else {
        None
    };
    Ok(PedidoParede {
        aco,
        cobrimento_cm,
        comprimento_minimo_cm: MINIMO_TRECHO_CM,
        emendas_alternadas: true,
        face_mais,
        face_menos,
    })
}

/// Só os `NovoConjunto` de um resultado da biblioteca de malha, na ordem dela.
pub(crate) fn novos(conjuntos: Vec<peca_malha::ConjuntoArmado>) -> Vec<NovoConjunto> {
    conjuntos.into_iter().map(|c| c.novo).collect()
}

/// Recusa de um tipo sem armação padrão (com o rótulo do tipo).
fn sem_armacao(elemento: &ElementoBim) -> String {
    format!(
        "{COMANDO}: {} ainda não tem armação padrão",
        elemento.tipo().rotulo()
    )
}

/// Erro da biblioteca de malha (laje, sapata, muro), em português, com o prefixo do comando.
pub(crate) fn traduz_malha(erro: ErroPecaMalha) -> String {
    let texto = match erro {
        ErroPecaMalha::ValorInvalido => "valor inválido na janela ou na peça".to_owned(),
        ErroPecaMalha::EspessuraInsuficiente => "a espessura da peça não comporta as camadas de barras com esse cobrimento: diminua bitolas ou cobrimento, ou arme uma face só".to_owned(),
        ErroPecaMalha::PernaNaoCabe => "a dobra da malha não cabe na espessura".to_owned(),
        ErroPecaMalha::PilarForaDoTopo => "o pilar não cabe no topo da sapata".to_owned(),
        ErroPecaMalha::PeForaDaSapata => "o pé do arranque ou da vertical sai da sapata: diminua o pé (pilar na borda da sapata não tem arranque padrão)".to_owned(),
        ErroPecaMalha::EstriboPequeno => "a seção do pilar é pequena demais para o estribo".to_owned(),
        ErroPecaMalha::MuitasBarras => "barras demais num conjunto (mais de 10 000)".to_owned(),
        ErroPecaMalha::NaoCabe => "as barras não cabem na peça: confira cobrimento, bitolas, pé, espera e a altura da sapata".to_owned(),
        ErroPecaMalha::Malha(erro) => format!("armadura de área: {erro}"),
        ErroPecaMalha::Formato(erro) => format!("dobra impossível com essas medidas: {erro}"),
    };
    format!("{COMANDO}: {texto}")
}

/// Erro da malha da laje: com a dobra ligada, a falha da dobra ganha a dica de pontas retas ou bitola menor
/// (a laje fina é a causa comum).
pub(crate) fn traduz_malha_laje(erro: ErroPecaMalha, dobra: bool) -> String {
    let dica = dobra
        && matches!(
            erro,
            ErroPecaMalha::Malha(ErroMalha::Formato(_)) | ErroPecaMalha::Formato(_)
        );
    let texto = traduz_malha(erro);
    if dica {
        format!("{texto}; com a laje fina, use pontas retas ou bitola menor")
    } else {
        texto
    }
}

/// Erro da malha da sapata: sem barras que caibam, com arranque, a mensagem manda conferir a seção do pilar e o resto. Estribo
/// do arranque que não cabe na seção do pilar ganha a dica de cobrimento ou bitola do estribo.
fn traduz_malha_sapata(erro: ErroPecaMalha, arranque: bool) -> String {
    match erro {
        ErroPecaMalha::NaoCabe if arranque => format!(
            "{COMANDO}: as barras não cabem: confira a seção do pilar, o cobrimento, as bitolas, o pé, a espera e a altura da sapata"
        ),
        ErroPecaMalha::EstriboPequeno => format!(
            "{}; diminua o cobrimento do pilar ou a bitola do estribo",
            traduz_malha(ErroPecaMalha::EstriboPequeno)
        ),
        outro => traduz_malha(outro),
    }
}

/// Resultado da conta de uma peça, para gravar e mostrar: os conjuntos na ordem da biblioteca, os trechos curtos descartados
/// (zero fora da peça do IFC) e os avisos de detalhamento (podem ser vazios).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Conta {
    /// Conjuntos da armação, na ordem da biblioteca.
    pub conjuntos: Vec<NovoConjunto>,
    /// Trechos curtos descartados pelo comprimento mínimo.
    pub curtos: u32,
    /// Avisos de detalhamento: não impedem nada e não mudam o desenho.
    pub avisos: Vec<Aviso>,
    /// Traspasses da peça (fck e direções resolvidas), na malha; `None` em pilar, viga e sapata.
    pub traspasses: Option<Traspasses>,
}

/// O que a mensagem do traspasse precisa: o fck da peça e as direções resolvidas (na ordem da biblioteca).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Traspasses {
    /// fck da peça, em MPa.
    pub fck_mpa: f64,
    /// Direções resolvidas, na ordem da peça.
    pub direcoes: Vec<Resolvida>,
}

impl Conta {
    /// Conta de uma peça de malha: os conjuntos da peça, os trechos curtos, os avisos da peça e os das direções (o pior de
    /// cada código, por `piores`), e os traspasses resolvidos.
    pub(crate) fn com_malha(
        peca: PecaArmada,
        curtos: u32,
        avisos: Vec<Aviso>,
        fck_mpa: f64,
        direcoes: Vec<Resolvida>,
    ) -> Conta {
        let todos = avisos
            .into_iter()
            .chain(direcoes.iter().filter_map(|d| d.aviso));
        Conta {
            conjuntos: novos(peca.conjuntos),
            curtos,
            avisos: piores(todos),
            traspasses: Some(Traspasses { fck_mpa, direcoes }),
        }
    }
}

/// Conta da armação de uma peça de qualquer tipo armado (pilar, viga, laje, sapata, muro): os `NovoConjunto` na ordem da
/// biblioteca. `elementos` é o projeto ativo (o pilar sobre a sapata sai dele). Todo erro sai com o prefixo do comando, e
/// nada é gravado aqui. Pilar e viga passam pela conta da biblioteca e pelos avisos ([`conta_com_avisos`]). `apoio` diz o que
/// há sob o pilar (sapata armada com arranque, ou só sapata); para as outras peças não importa.
pub(crate) fn conta_da_peca(
    elementos: &[ElementoBim],
    elemento: &ElementoBim,
    tipo: TipoArmacao,
    campos: &[(String, CampoJanela)],
    apoio: Apoio,
) -> Result<Conta, String> {
    let mapa = mapa_de_campos(campos);
    match tipo {
        TipoArmacao::Pilar | TipoArmacao::Viga => {
            let (prisma, pose, pedido) = prisma_e_pedido(elemento, tipo, &mapa)?;
            let brita_mm = brita_de(&mapa)?;
            conta_com_avisos(tipo, &prisma, &pose, &pedido, brita_mm, apoio)
        }
        TipoArmacao::Laje => {
            let (laje, plano) = laje_da_peca(elemento).ok_or_else(|| sem_armacao(elemento))?;
            let pedido = pedido_laje(&mapa)?;
            let dobra = escolha_de(&mapa, "dobra", &[false, true], false);
            let (emendas, pedido_traspasse) =
                emendas_de(&mapa, pedido.aco, pedido.emendas_alternadas)?;
            let (h, c) = (laje.espessura_cm, pedido.cobrimento_cm);
            // Laje deitada: a face de cima é a oposta (9.3.1); a de baixo, boa.
            let aderencia = |papel: PapelArmado, _segunda: bool| {
                let (baixo, cima) = traspasse_plano::deitada(h, c);
                if papel == PapelArmado::LajeOposta {
                    cima
                } else {
                    baixo
                }
            };
            let (peca, direcoes) = traspasse_plano::armar_peca(
                &emendas,
                pedido,
                pedido_traspasse,
                traspasse_plano::vagas_da_laje,
                aderencia,
                |p| peca_malha::armar_laje(&laje, p, &plano),
            )
            .map_err(|recusa| recusa.texto(COMANDO, |erro| traduz_malha_laje(erro, dobra)))?;
            let avisos = armar_avisos::da_laje(laje.espessura_cm, &pedido, &peca);
            Ok(Conta::com_malha(peca, 0, avisos, emendas.fck_mpa, direcoes))
        }
        TipoArmacao::Sapata => {
            let (sapata, pose) = sapata_da_peca(elemento).ok_or_else(|| sem_armacao(elemento))?;
            let sobre = pilar_sobre(elementos, elemento);
            let pedido = pedido_sapata(&mapa, sobre, &sapata, pose.origem_m)?;
            let arranque = pedido.pilar.is_some();
            match peca_malha::armar_sapata(&sapata, &pedido, &pose) {
                Ok(peca) => {
                    let avisos = armar_avisos::da_sapata(&sapata, &pedido);
                    Ok(Conta {
                        conjuntos: novos(peca.conjuntos),
                        curtos: 0,
                        avisos,
                        traspasses: None,
                    })
                }
                Err(erro) => {
                    // Com as pontas dobradas recusadas, vê se as retas passam: se passam, a mensagem diz isso.
                    let mut retas = pedido;
                    retas.malha.dobra_na_borda = false;
                    let texto = traduz_malha_sapata(erro, arranque);
                    if pedido.malha.dobra_na_borda
                        && peca_malha::armar_sapata(&sapata, &retas, &pose).is_ok()
                    {
                        Err(format!(
                            "{texto}; com as pontas da malha retas a sapata aceita estas barras: use pontas retas, ou diminua o pé ou a bitola da malha"
                        ))
                    } else {
                        Err(texto)
                    }
                }
            }
        }
        TipoArmacao::Muro => {
            let (muro, pose) = muro_da_peca(elemento)
                .ok_or_else(|| sem_armacao(elemento))?
                .map_err(|motivo| format!("{COMANDO}: {motivo}"))?;
            let pedido = pedido_muro(&mapa)?;
            let (emendas, pedido_traspasse) =
                emendas_de(&mapa, pedido.aco, pedido.emendas_alternadas)?;
            let (altura, espessura_sapata, c) = (
                muro.parede.altura_cm,
                muro.espessura_sapata_cm,
                pedido.cobrimento_cm,
            );
            // Horizontais do muro: a barra mais alta de todas (9.3.1); a malha superior da sapata fica no topo dela.
            let aderencia = |papel: PapelArmado, _segunda: bool| match papel {
                PapelArmado::ParedeMaisHorizontal | PapelArmado::ParedeMenosHorizontal => {
                    traspasse_plano::horizontais(altura, c)
                }
                PapelArmado::SapataSuperior => traspasse_plano::horizontais(espessura_sapata, c),
                _ => Aderencia::Boa,
            };
            let (peca, direcoes) = traspasse_plano::armar_peca(
                &emendas,
                pedido,
                pedido_traspasse,
                traspasse_plano::vagas_do_muro,
                aderencia,
                |p| peca_malha::armar_muro(&muro, p, &pose),
            )
            .map_err(|recusa| recusa.texto(COMANDO, traduz_malha))?;
            let avisos = armar_avisos::do_muro(&muro, &pedido, &peca);
            Ok(Conta::com_malha(peca, 0, avisos, emendas.fck_mpa, direcoes))
        }
        TipoArmacao::Parede => Err(sem_armacao(elemento)),
    }
}

/// Conta de pilar ou viga com os avisos: a biblioteca conta os conjuntos (a dica de pilar estreito sai dela), e os avisos
/// saem da armação já contada. `brita_mm` é a brita da janela; `apoio`, o que há sob o pilar. Nada é gravado aqui.
pub(crate) fn conta_com_avisos(
    tipo: TipoArmacao,
    prisma: &Prisma,
    pose: &PoseDoPrisma,
    pedido: &PedidoPrisma,
    brita_mm: f64,
    apoio: Apoio,
) -> Result<Conta, String> {
    let conjuntos = conta_do_prisma(tipo, prisma, pose, pedido)?;
    let avisos = match tipo {
        TipoArmacao::Pilar => {
            armar_avisos::do_pilar(prisma, pose, pedido, &conjuntos, brita_mm, apoio)
        }
        TipoArmacao::Viga => armar_avisos::da_viga(prisma, pose, pedido, &conjuntos, brita_mm),
        _ => Vec::new(),
    };
    Ok(Conta {
        conjuntos: conjuntos.into_iter().map(|c| c.novo).collect(),
        curtos: 0,
        avisos,
        traspasses: None,
    })
}

/// Inteiro digitado num campo `Text`: só dígitos (sem sinal, sem parte decimal), entre `minimo` e [`MAIOR_INTEIRO`].
fn inteiro_de(
    mapa: &HashMap<String, DialogValue>,
    id: &str,
    rotulo: &str,
    minimo: u32,
) -> Result<u32, String> {
    let texto = match mapa.get(id) {
        Some(DialogValue::Text(t)) => t.trim().to_owned(),
        _ => String::new(),
    };
    let valor = if !texto.is_empty() && texto.chars().all(|c| c.is_ascii_digit()) {
        texto.parse::<u32>().ok()
    } else {
        None
    };
    match valor {
        Some(v) if (minimo..=MAIOR_INTEIRO).contains(&v) => Ok(v),
        _ => Err(format!(
            "{COMANDO}: {rotulo}: use um número inteiro de {minimo} a {MAIOR_INTEIRO}"
        )),
    }
}

/// Número sem sinal negativo (zero vale). Vazio ou não numérico é erro com o rótulo.
fn nao_negativo_de(
    mapa: &HashMap<String, DialogValue>,
    id: &str,
    rotulo: &str,
) -> Result<f64, String> {
    let valor = numero_de(mapa, id, rotulo, COMANDO)?
        .ok_or_else(|| format!("{COMANDO}: {rotulo}: número inválido"))?;
    if valor >= 0.0 {
        Ok(valor)
    } else {
        Err(format!(
            "{COMANDO}: {rotulo}: o valor não pode ser negativo"
        ))
    }
}

/// Aço do Choice (CA-50 ou CA-60), pelo índice; fora da lista, CA-50.
fn aco_de(mapa: &HashMap<String, DialogValue>, id: &str) -> Aco {
    escolha_de(mapa, id, &ACOS_MALHA, Aco::CA50)
}

/// Bitola do Choice, pelo índice; fora da lista, `padrao`.
fn bitola_de(mapa: &HashMap<String, DialogValue>, id: &str, padrao: Bitola) -> Bitola {
    escolha_de(mapa, id, &Bitola::TODAS, padrao)
}

/// Pontas da fileira: `true` se for em U (a segunda opção).
fn em_u_de(mapa: &HashMap<String, DialogValue>, id: &str) -> bool {
    escolha_de(mapa, id, &[false, true], false)
}

/// Zona adensada: `comp` 0 é sem zona (e o espaçamento dela nem é lido). Lado: o rótulo de `rotulo_zona`.
fn zona_de(
    mapa: &HashMap<String, DialogValue>,
    prefixo: &str,
    lado: &str,
) -> Result<Option<ZonaDeEstribo>, String> {
    let comp = nao_negativo_de(mapa, &format!("{prefixo}_comp"), &rotulo_zona(lado, "comp"))?;
    if comp <= 0.0 {
        return Ok(None);
    }
    let espacamento = positivo_de(
        mapa,
        &format!("{prefixo}_esp"),
        &rotulo_zona(lado, "esp"),
        COMANDO,
    )?;
    Ok(Some(ZonaDeEstribo {
        comprimento_cm: comp,
        espacamento_cm: espacamento,
    }))
}

/// Estribos e zonas (campos iguais no pilar e na viga).
fn estribos_de(
    mapa: &HashMap<String, DialogValue>,
    lados: (&str, &str),
) -> Result<PedidoEstribos, String> {
    let aco = aco_de(mapa, "estribo_aco");
    let bitola = bitola_de(mapa, "estribo_bitola", Bitola::D6_3);
    let espacamento_cm = positivo_de(
        mapa,
        "estribo_esp",
        "Estribos: espaçamento máximo (cm)",
        COMANDO,
    )?;
    let zona_inicio = zona_de(mapa, "zona_ini", lados.0)?;
    let zona_fim = zona_de(mapa, "zona_fim", lados.1)?;
    Ok(PedidoEstribos {
        aco,
        bitola,
        espacamento_cm,
        zona_inicio,
        zona_fim,
    })
}

/// Pedido do pilar a partir do mapa da janela. Erro de campo sai com o rótulo, antes de qualquer gravação.
pub(crate) fn pedido_pilar(mapa: &HashMap<String, DialogValue>) -> Result<PedidoPrisma, String> {
    let aco = aco_de(mapa, "aco");
    let cobrimento_cm = positivo_de(mapa, "cobrimento", "Cobrimento (cm)", COMANDO)?;
    let bitola = bitola_de(mapa, "long_bitola", Bitola::D12_5);
    let n = inteiro_de(mapa, "long_n", ROTULO_LONG_N, 2)?;
    let inter = inteiro_de(mapa, "inter_n", ROTULO_INTER_N, 0)?;
    let estribos = estribos_de(mapa, ("pé", "topo"))?;
    let espera_cm = nao_negativo_de(mapa, "espera", "Espera acima do topo (cm; 0 = sem)")?;
    // Mesma barra nas duas faces B− e B+; o pilar não tem barra em U.
    let fileira = FileiraLongitudinal {
        bitola,
        n,
        perna_cm: None,
    };
    let pele = (inter > 0).then_some(PedidoPele {
        bitola,
        n_por_lado: inter,
    });
    Ok(PedidoPrisma {
        aco,
        cobrimento_cm,
        estribos,
        inferior: Some(fileira),
        superior: Some(fileira),
        pele,
        // O campo diz a espera acima do TOPO. A biblioteca conta a espera a partir de `comprimento − c`, então soma-se o
        // cobrimento para sair o que foi digitado; sem espera, zero.
        espera_cm: if espera_cm > 0.0 {
            espera_cm + cobrimento_cm
        } else {
            0.0
        },
    })
}

/// Fileira de uma face da viga (`prefixo` = `inf` ou `sup`). `n` 0 é sem fileira. A perna só é lida em U.
fn fileira_de(
    mapa: &HashMap<String, DialogValue>,
    prefixo: &str,
    lado: &str,
    padrao_bitola: Bitola,
) -> Result<Option<FileiraLongitudinal>, String> {
    let bitola = bitola_de(mapa, &format!("{prefixo}_bitola"), padrao_bitola);
    let n = inteiro_de(
        mapa,
        &format!("{prefixo}_n"),
        &format!("{lado}: número de barras (0 = sem)"),
        0,
    )?;
    let perna_cm = if em_u_de(mapa, &format!("{prefixo}_ponta")) {
        Some(positivo_de(
            mapa,
            &format!("{prefixo}_perna"),
            &format!("{lado}: perna da dobra (cm)"),
            COMANDO,
        )?)
    } else {
        None
    };
    if n == 0 {
        return Ok(None);
    }
    Ok(Some(FileiraLongitudinal {
        bitola,
        n,
        perna_cm,
    }))
}

/// Pedido da viga a partir do mapa da janela. A pele exige as duas fileiras (erro do plugin, antes da biblioteca).
pub(crate) fn pedido_viga(mapa: &HashMap<String, DialogValue>) -> Result<PedidoPrisma, String> {
    let aco = aco_de(mapa, "aco");
    let cobrimento_cm = positivo_de(mapa, "cobrimento", "Cobrimento (cm)", COMANDO)?;
    let inferior = fileira_de(mapa, "inf", "Inferior", Bitola::D12_5)?;
    let superior = fileira_de(mapa, "sup", "Superior", Bitola::D10)?;
    let pele_bitola = bitola_de(mapa, "pele_bitola", Bitola::D8);
    let pele_n = inteiro_de(mapa, "pele_n", "Pele: barras por lado (0 = sem)", 0)?;
    let pele = if pele_n > 0 {
        if inferior.is_none() || superior.is_none() {
            return Err(format!(
                "{COMANDO}: a pele pede as fileiras inferior e superior"
            ));
        }
        Some(PedidoPele {
            bitola: pele_bitola,
            n_por_lado: pele_n,
        })
    } else {
        None
    };
    let estribos = estribos_de(mapa, ("início", "fim"))?;
    Ok(PedidoPrisma {
        aco,
        cobrimento_cm,
        estribos,
        inferior,
        superior,
        pele,
        espera_cm: 0.0,
    })
}

/// Erro da biblioteca, em português, com a dica do que mudar (sempre com o prefixo do comando).
fn traduz(erro: ErroPeca) -> String {
    let texto = match erro {
        ErroPeca::ValorInvalido => "valor inválido na janela ou na peça".to_owned(),
        ErroPeca::NaoCabe => "as barras não cabem na peça: confira o cobrimento, o número de barras, as bitolas, as pernas e as zonas de estribo".to_owned(),
        ErroPeca::ZonasMaioresQueAPeca => "as zonas adensadas somam mais que o comprimento da peça".to_owned(),
        ErroPeca::EstriboPequeno => "a seção é pequena demais para o estribo com esse cobrimento e essa bitola".to_owned(),
        ErroPeca::PernaMaiorQueASecao => "a perna da dobra não cabe na altura da seção".to_owned(),
        ErroPeca::MuitasBarras => "barras demais num conjunto (mais de 10 000)".to_owned(),
        ErroPeca::Formato(erro) => {
            format!("dobra impossível com essas medidas (perna, bitola ou seção): {erro}")
        }
    };
    format!("{COMANDO}: {texto}")
}

/// Pedido de pilar ou viga com a peça BIM: a dimensão, a pose e o pedido da janela (campos guardados). Erro com o prefixo do
/// comando para o que não tem armação padrão, ou para o campo que não lê.
fn prisma_e_pedido(
    elemento: &ElementoBim,
    tipo: TipoArmacao,
    mapa: &HashMap<String, DialogValue>,
) -> Result<(Prisma, PoseDoPrisma, PedidoPrisma), String> {
    match tipo {
        TipoArmacao::Pilar => {
            let (prisma, pose) = prisma_do_pilar(elemento).ok_or_else(|| {
                format!(
                    "{COMANDO}: {} ainda não tem armação padrão",
                    elemento.tipo().rotulo()
                )
            })?;
            Ok((prisma, pose, pedido_pilar(mapa)?))
        }
        TipoArmacao::Viga => {
            let (prisma, pose) = prisma_da_viga(elemento)
                .ok_or_else(|| {
                    format!(
                        "{COMANDO}: {} ainda não tem armação padrão",
                        elemento.tipo().rotulo()
                    )
                })?
                .map_err(|motivo| format!("{COMANDO}: {motivo}"))?;
            Ok((prisma, pose, pedido_viga(mapa)?))
        }
        TipoArmacao::Laje | TipoArmacao::Sapata | TipoArmacao::Muro | TipoArmacao::Parede => {
            Err(format!(
                "{COMANDO}: {} ainda não tem armação padrão",
                elemento.tipo().rotulo()
            ))
        }
    }
}

/// Conta da armação de uma peça (pilar ou viga) pelo pedido da janela na peça BIM, sem avisos. Só os testes a usam; o
/// comando usa [`conta_da_peca`]. Todo erro sai com o prefixo do comando, e nada é gravado aqui.
#[cfg(test)]
pub(crate) fn conta(
    elemento: &ElementoBim,
    tipo: TipoArmacao,
    campos: &[(String, CampoJanela)],
) -> Result<Vec<ConjuntoDaPeca>, String> {
    let mapa = mapa_de_campos(campos);
    let (prisma, pose, pedido) = prisma_e_pedido(elemento, tipo, &mapa)?;
    conta_do_prisma(tipo, &prisma, &pose, &pedido)
}

/// Miolo da armação de pilar e viga, igual para a peça BIM ([`conta_com_avisos`]) e para a peça do IFC (`armar_ifc`): recusa
/// a peça curta demais e chama `armar_prisma`, com a tradução do erro. Com pilar e erro de estribo que não cabe ou de barras
/// que não cabem, a dica é a de pilar estreito (diminuir o cobrimento). Nada é gravado aqui.
pub(crate) fn conta_do_prisma(
    tipo: TipoArmacao,
    prisma: &Prisma,
    pose: &PoseDoPrisma,
    pedido: &PedidoPrisma,
) -> Result<Vec<ConjuntoDaPeca>, String> {
    // A folga evita recusar a peça que tem exatos 50 cm livres. O comprimento sai da diferença de duas pontas, e em UTM
    // esse ruído chega a 4e-8 cm, então a folga é `tol::HV` (1e-6 cm), e não a de arredondamento de corte (1e-9 cm).
    if prisma.comprimento_cm < 2.0 * pedido.cobrimento_cm + LIVRE_MINIMO_CM - tol::HV {
        return Err(format!(
            "{COMANDO}: peça curta demais para a armação padrão (menos de {} cm livres); lance as barras com TRS_BARRA",
            LIVRE_MINIMO_CM
        ));
    }
    armar_prisma(prisma, pedido, pose).map_err(|erro| {
        let estreito = tipo == TipoArmacao::Pilar
            && matches!(erro, ErroPeca::EstriboPequeno | ErroPeca::NaoCabe);
        let texto = traduz(erro);
        if estreito {
            format!("{texto}; se o pilar é estreito, diminua o cobrimento")
        } else {
            texto
        }
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use aco_lista::peca::PapelNaPeca;
    use civil_bim::MaterialConcreto;

    /// Regressão da laje BIM (6D2a): ids, rótulos, controles e padrões de `campos_da_laje`, escritos por extenso
    /// ANTES de a função virar `campos_da_placa`. Mudar qualquer um destes sem querer quebra janelas já gravadas.
    #[test]
    fn laje_bim_campos_iguais_aos_de_antes() {
        let bitola = |id: &'static str, rotulo: &str| Campo {
            id,
            rotulo: rotulo.to_owned(),
            controle: Controle::Escolha {
                opcoes: Opcoes::Bitola,
                padrao: indice_bitola(Bitola::D10),
            },
        };
        let texto = |id: &'static str, rotulo: &str, padrao: &'static str| Campo {
            id,
            rotulo: rotulo.to_owned(),
            controle: Controle::Texto { padrao },
        };
        let simnao = |id: &'static str, rotulo: &str| Campo {
            id,
            rotulo: rotulo.to_owned(),
            controle: Controle::Escolha {
                opcoes: Opcoes::SimNao,
                padrao: 0,
            },
        };
        let esperado = vec![
            Campo {
                id: "aco",
                rotulo: "Aço das barras".to_owned(),
                controle: Controle::Escolha {
                    opcoes: Opcoes::Aco,
                    padrao: INDICE_ACO_CA50,
                },
            },
            texto("cobrimento", "Cobrimento (cm)", "3"),
            texto(
                "angulo",
                "Ângulo da direção 1 em relação ao eixo X (graus)",
                "0",
            ),
            simnao("inf", "Malha na face inferior"),
            bitola("inf_bitola1", "Inferior, direção 1: bitola"),
            texto(
                "inf_esp1",
                "Inferior, direção 1: espaçamento máximo (cm)",
                "15",
            ),
            bitola("inf_bitola2", "Inferior, direção 2: bitola"),
            texto(
                "inf_esp2",
                "Inferior, direção 2: espaçamento máximo (cm)",
                "15",
            ),
            simnao("sup", "Malha na face superior"),
            bitola("sup_bitola1", "Superior, direção 1: bitola"),
            texto(
                "sup_esp1",
                "Superior, direção 1: espaçamento máximo (cm)",
                "15",
            ),
            bitola("sup_bitola2", "Superior, direção 2: bitola"),
            texto(
                "sup_esp2",
                "Superior, direção 2: espaçamento máximo (cm)",
                "15",
            ),
            Campo {
                id: "dobra",
                rotulo: "Pontas nas bordas".to_owned(),
                controle: Controle::Escolha {
                    opcoes: Opcoes::DobraLaje,
                    padrao: 0,
                },
            },
            texto(
                traspasse_plano::ID_FCK,
                traspasse_plano::ROTULO_FCK,
                traspasse_plano::TEXTO_FCK_PADRAO,
            ),
            texto("traspasse", ROTULO_TRASPASSE, ""),
        ];
        assert_eq!(campos_da_laje(), esperado);
    }

    /// z12: a dica da laje fina só sai com a dobra ligada, também nas falhas de formato (que só a dobra produz).
    #[test]
    fn z12_dica_da_laje_so_com_a_dobra_mesmo_em_falha_de_formato() {
        let formato = || aco_lista::formato::ErroFormato::TrechoCurto { indice: 1 };
        for erro in [
            ErroPecaMalha::Formato(formato()),
            ErroPecaMalha::Malha(ErroMalha::Formato(formato())),
        ] {
            let sem = traduz_malha_laje(erro, false);
            let com = traduz_malha_laje(erro, true);
            assert!(!sem.contains("com a laje fina"), "{sem}");
            assert!(
                com.ends_with("com a laje fina, use pontas retas ou bitola menor"),
                "{com}"
            );
        }
        let outra = ErroPecaMalha::Malha(ErroMalha::Formato(formato()));
        assert!(!traduz_malha_laje(outra, true).contains("contorno"));
    }

    /// Vetores de 3 cotas iguais até 1e-9 (a pose sai de cos/sen, então não é comparação exata).
    fn vetor_perto(medido: [f64; 3], esperado: [f64; 3]) -> bool {
        medido
            .iter()
            .zip(esperado.iter())
            .all(|(m, e)| (m - e).abs() < 1e-9)
    }

    fn pilar(altura: f64, rotacao_rad: f64) -> ElementoBim {
        ElementoBim::PilarRetangular {
            id: "P1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [10.0, 20.0, 100.0],
            largura: 0.30,
            profundidade: 0.40,
            altura,
            rotacao_rad,
            material: MaterialConcreto::padrao(),
        }
    }

    fn viga(inicio: [f64; 3], fim: [f64; 3]) -> ElementoBim {
        ElementoBim::VigaRetangular {
            id: "V1".to_owned(),
            pavimento: "Térreo".to_owned(),
            inicio,
            fim,
            largura: 0.20,
            altura: 0.50,
            material: MaterialConcreto::padrao(),
        }
    }

    fn padrao(campos: &[Campo]) -> Vec<(String, CampoJanela)> {
        padroes_da_tabela(campos)
    }

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn pilar_pose_em_m_e_eixos_em_cm() {
        let (p, pose) = prisma_do_pilar(&pilar(3.0, 0.0)).expect("pilar");
        assert!(
            perto(p.largura_cm, 30.0) && perto(p.altura_cm, 40.0) && perto(p.comprimento_cm, 300.0)
        );
        assert!(
            vetor_perto(pose.origem_m, [10.0, 20.0, 100.0]),
            "{:?}",
            pose.origem_m
        );
        assert!(vetor_perto(pose.a, [1.0, 0.0, 0.0]), "{:?}", pose.a);
        assert!(vetor_perto(pose.b, [0.0, 1.0, 0.0]), "{:?}", pose.b);
        let (_, girado) = prisma_do_pilar(&pilar(3.0, std::f64::consts::FRAC_PI_2)).expect("pilar");
        assert!(
            perto(girado.a[0], 0.0) && perto(girado.a[1], 1.0),
            "{:?}",
            girado.a
        );
        assert!(
            perto(girado.b[0], -1.0) && perto(girado.b[1], 0.0),
            "{:?}",
            girado.b
        );
        assert!(prisma_do_pilar(&viga([0.0; 3], [1.0, 0.0, 0.0])).is_none());
    }

    #[test]
    fn viga_horizontal_tem_b_para_cima_e_eixo_o_inicio_fim() {
        let (p, pose) = prisma_da_viga(&viga([0.0, 0.0, 3.0], [5.0, 0.0, 3.0]))
            .expect("viga")
            .expect("eixo");
        assert!(
            perto(p.comprimento_cm, 500.0) && perto(p.largura_cm, 20.0) && perto(p.altura_cm, 50.0)
        );
        assert!(
            vetor_perto(pose.origem_m, [0.0, 0.0, 3.0]),
            "{:?}",
            pose.origem_m
        );
        assert!(vetor_perto(pose.a, [0.0, 1.0, 0.0]), "{:?}", pose.a);
        assert!(vetor_perto(pose.b, [0.0, 0.0, 1.0]), "{:?}", pose.b);
        for fim in [[-5.0, 0.0, 3.0], [0.0, 5.0, 3.0]] {
            let (_, pose) = prisma_da_viga(&viga([0.0, 0.0, 3.0], fim))
                .expect("viga")
                .expect("eixo");
            assert!(perto(pose.b[2], 1.0), "b = +Z: {:?}", pose.b);
        }
    }

    #[test]
    fn viga_vertical_e_eixo_nulo() {
        let (_, pose) = prisma_da_viga(&viga([1.0, 1.0, 0.0], [1.0, 1.0, 4.0]))
            .expect("viga")
            .expect("eixo");
        assert!(vetor_perto(pose.a, [1.0, 0.0, 0.0]), "{:?}", pose.a);
        assert!(perto(pose.b[1], 1.0), "{:?}", pose.b);
        let nula = viga([1.0, 1.0, 1.0], [1.0, 1.0, 1.0]);
        assert_eq!(
            prisma_da_viga(&nula).expect("viga"),
            Err("eixo da viga com comprimento nulo".to_owned())
        );
    }

    #[test]
    fn tipo_da_peca_recusa_o_solido_livre() {
        // Concreto de sólido livre não tem armação padrão: `TRS_ARMAR` recusa e aponta para o corte e a barra.
        let livre = ElementoBim::SolidoLivre {
            id: "S1".to_owned(),
            pavimento: "Térreo".to_owned(),
            malha: civil_bim::MalhaBim {
                vertices: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                faces_triangulares: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
            },
            area_forma_m2: 1.0,
            material: MaterialConcreto::padrao(),
        };
        assert_eq!(
            tipo_da_peca(&livre),
            Err("TRS_ARMAR: concreto de sólido livre não tem armação padrão; use TRS_ARMADURACORTE e TRS_BARRA".to_owned())
        );
    }

    #[test]
    fn tipo_da_peca_so_recusa_circular_viga_t_e_bueiro() {
        assert_eq!(tipo_da_peca(&pilar(3.0, 0.0)), Ok(TipoArmacao::Pilar));
        assert_eq!(
            tipo_da_peca(&viga([0.0; 3], [1.0, 0.0, 0.0])),
            Ok(TipoArmacao::Viga)
        );
        let circular = ElementoBim::PilarCircular {
            id: "C1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [0.0; 3],
            diametro: 0.4,
            altura: 3.0,
            material: MaterialConcreto::padrao(),
        };
        assert_eq!(
            tipo_da_peca(&circular),
            Err("TRS_ARMAR: Pilar Circular ainda não tem armação padrão".to_owned())
        );
        let laje = ElementoBim::LajeMacica {
            id: "L1".to_owned(),
            pavimento: "Térreo".to_owned(),
            contorno_xy: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
            cota_topo: 0.2,
            espessura: 0.1,
            material: MaterialConcreto::padrao(),
        };
        assert_eq!(tipo_da_peca(&laje), Ok(TipoArmacao::Laje));
    }

    /// Sapata isolada 2 × 2, bloco 0,5, pescoço 0,3, topo 0,6 × 0,6 (na origem); topo na cota 0,8.
    fn sapata_do_topo() -> ElementoBim {
        ElementoBim::SapataIsolada {
            id: "S1".to_owned(),
            pavimento: "Térreo".to_owned(),
            centro_base: [0.0, 0.0, 0.0],
            largura_x: 2.0,
            largura_y: 2.0,
            altura_base: 0.5,
            altura_pescoco: 0.3,
            topo_x: 0.6,
            topo_y: 0.6,
            material: civil_bim::MaterialConcreto::padrao(),
        }
    }

    /// Pilar retangular 0,30 × 0,40 com a base em `base`.
    fn pilar_em(base: [f64; 3]) -> ElementoBim {
        ElementoBim::PilarRetangular {
            id: "P1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base,
            largura: 0.30,
            profundidade: 0.40,
            altura: 3.0,
            rotacao_rad: 0.0,
            material: civil_bim::MaterialConcreto::padrao(),
        }
    }

    #[test]
    fn cobrimento_no_solo_maior_vence() {
        let texto = |t: &str| CampoJanela::Texto(t.to_owned());
        let quatro_e_meio = CampoJanela::Texto("4,5".to_owned());
        let casos = [
            (Some(texto("3")), quatro_e_meio.clone()),
            (Some(texto("4,5")), quatro_e_meio.clone()),
            (Some(texto("6")), texto("6")),
            (Some(texto("x")), quatro_e_meio.clone()),
            (Some(texto("-1")), quatro_e_meio.clone()),
            (None, quatro_e_meio.clone()),
            (Some(CampoJanela::Indice(0)), quatro_e_meio.clone()),
        ];
        for (lembrado, esperado) in casos {
            assert_eq!(
                cobrimento_no_solo(lembrado.as_ref()),
                esperado,
                "{lembrado:?}"
            );
        }
    }

    #[test]
    fn brita_ausente_vale_19() {
        let vazio: HashMap<String, DialogValue> = HashMap::new();
        assert_eq!(brita_de(&vazio), Ok(19.0));
    }

    #[test]
    fn sapatas_sob_e_o_inverso_de_pilar_sobre() {
        let sapata = sapata_do_topo();
        let casos = [
            pilar_em([0.0, 0.0, 0.80]),
            pilar_em([0.30, 0.0, 0.80]),
            pilar_em([0.301, 0.0, 0.80]),
            pilar_em([0.0, 0.0, 0.81]),
            pilar_em([0.0, -0.30, 0.80]),
            ElementoBim::PilarCircular {
                id: "C1".to_owned(),
                pavimento: "Térreo".to_owned(),
                base: [0.0, 0.0, 0.80],
                diametro: 0.30,
                altura: 3.0,
                material: civil_bim::MaterialConcreto::padrao(),
            },
        ];
        for pilar in casos {
            let elementos = vec![sapata.clone()];
            let sob = sapatas_sob(&elementos, &pilar).len() == 1;
            let achado = matches!(
                pilar_sobre(std::slice::from_ref(&pilar), &sapata),
                Sobre::Um(_)
            );
            assert_eq!(sob, achado, "{pilar:?}");
        }
        // A borda do topo (0,30) vale; 1 mm fora (0,301) e cota errada (0,81) não.
        assert_eq!(
            sapatas_sob(std::slice::from_ref(&sapata), &pilar_em([0.30, 0.0, 0.80])).len(),
            1
        );
        assert!(
            sapatas_sob(std::slice::from_ref(&sapata), &pilar_em([0.301, 0.0, 0.80])).is_empty()
        );
        assert!(sapatas_sob(std::slice::from_ref(&sapata), &pilar_em([0.0, 0.0, 0.81])).is_empty());
    }

    #[test]
    fn tabela_do_pilar_e_da_viga_tem_os_ids_e_padroes_certos() {
        let pilar_campos = campos_do_pilar();
        let ids: Vec<&str> = pilar_campos.iter().map(|c| c.id).collect();
        assert_eq!(
            ids,
            vec![
                "aco",
                "cobrimento",
                "long_bitola",
                "long_n",
                "inter_n",
                "estribo_aco",
                "estribo_bitola",
                "estribo_esp",
                "zona_ini_comp",
                "zona_ini_esp",
                "zona_fim_comp",
                "zona_fim_esp",
                "espera",
                "brita",
            ]
        );
        let mapa_padrao = mapa_de_campos(&padrao(&pilar_campos));
        let bitola_longitudinal = bitola_de(&mapa_padrao, "long_bitola", Bitola::D8);
        assert_eq!(bitola_longitudinal, Bitola::D12_5);
        assert_eq!(
            bitola_de(&mapa_padrao, "estribo_bitola", Bitola::D8),
            Bitola::D6_3
        );
        assert_eq!(
            pilar_campos
                .iter()
                .find(|c| c.id == "long_n")
                .map(|c| c.rotulo.as_str()),
            Some(ROTULO_LONG_N)
        );
        let viga_campos = campos_da_viga();
        let ids: Vec<&str> = viga_campos.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 20, "{ids:?}");
        let mapa_viga = mapa_de_campos(&padrao(&viga_campos));
        assert_eq!(
            bitola_de(&mapa_viga, "inf_bitola", Bitola::D8),
            Bitola::D12_5
        );
        assert_eq!(bitola_de(&mapa_viga, "sup_bitola", Bitola::D8), Bitola::D10);
        assert_eq!(
            bitola_de(&mapa_viga, "pele_bitola", Bitola::D16),
            Bitola::D8
        );
    }

    #[test]
    fn pedido_do_pilar_com_padroes_faz_duas_fileiras_retas_e_sem_pele() {
        let mapa = mapa_de_campos(&padrao(&campos_do_pilar()));
        let pedido = pedido_pilar(&mapa).expect("padrões");
        assert_eq!(pedido.aco, Aco::CA50);
        assert!(perto(pedido.cobrimento_cm, 3.0));
        assert!(pedido.pele.is_none());
        assert_eq!(pedido.inferior, pedido.superior);
        assert_eq!(pedido.inferior.map(|f| f.n), Some(2));
        assert!(pedido.inferior.is_some_and(|f| f.perna_cm.is_none()));
        assert!(pedido.estribos.zona_inicio.is_none() && pedido.estribos.zona_fim.is_none());
    }

    #[test]
    fn pedido_da_viga_zera_fileira_com_zero_barras_e_le_perna_so_em_u() {
        let mut campos = padrao(&campos_da_viga());
        set_texto(&mut campos, "sup_n", "0");
        set_texto(&mut campos, "inf_perna", "abc");
        set_indice(&mut campos, "inf_ponta", 1);
        assert!(
            pedido_viga(&mapa_de_campos(&campos)).is_err(),
            "em U, a perna é lida"
        );
        set_indice(&mut campos, "inf_ponta", 0);
        let pedido = pedido_viga(&mapa_de_campos(&campos)).expect("reta: a perna não é lida");
        assert!(pedido.superior.is_none());
        assert!(pedido.inferior.is_some_and(|f| f.perna_cm.is_none()));
    }

    #[test]
    fn campos_de_numero_recusam_decimal_negativo_e_acima_do_limite() {
        let mut campos = padrao(&campos_do_pilar());
        set_texto(&mut campos, "long_n", "2,5");
        let erro = pedido_pilar(&mapa_de_campos(&campos)).expect_err("decimal");
        assert_eq!(
            erro,
            "TRS_ARMAR: Barras em cada face perpendicular à profundidade (inclui os cantos): use um número inteiro de 2 a 10000"
        );
        set_texto(&mut campos, "long_n", "-3");
        assert!(pedido_pilar(&mapa_de_campos(&campos)).is_err());
        set_texto(&mut campos, "long_n", "10001");
        assert!(pedido_pilar(&mapa_de_campos(&campos)).is_err());
        set_texto(&mut campos, "long_n", "10000");
        assert!(pedido_pilar(&mapa_de_campos(&campos)).is_ok());
        set_texto(&mut campos, "cobrimento", "abc");
        assert_eq!(
            pedido_pilar(&mapa_de_campos(&campos)).expect_err("abc"),
            "TRS_ARMAR: Cobrimento (cm): número inválido"
        );
        set_texto(&mut campos, "cobrimento", "3");
        set_texto(&mut campos, "estribo_esp", "0");
        assert_eq!(
            pedido_pilar(&mapa_de_campos(&campos)).expect_err("zero"),
            "TRS_ARMAR: Estribos: espaçamento máximo (cm): o valor tem de ser maior que zero"
        );
    }

    #[test]
    fn zona_so_le_espacamento_quando_o_comprimento_e_positivo() {
        let mut campos = padrao(&campos_do_pilar());
        set_texto(&mut campos, "zona_ini_esp", "abc");
        let pedido = pedido_pilar(&mapa_de_campos(&campos)).expect("zona sem comprimento");
        assert!(pedido.estribos.zona_inicio.is_none());
        set_texto(&mut campos, "zona_ini_comp", "50");
        assert!(pedido_pilar(&mapa_de_campos(&campos)).is_err());
        set_texto(&mut campos, "zona_ini_esp", "7");
        let pedido = pedido_pilar(&mapa_de_campos(&campos)).expect("zona");
        assert_eq!(
            pedido.estribos.zona_inicio,
            Some(ZonaDeEstribo {
                comprimento_cm: 50.0,
                espacamento_cm: 7.0
            })
        );
    }

    #[test]
    fn pele_da_viga_sem_as_duas_fileiras_e_erro_do_plugin() {
        let mut campos = padrao(&campos_da_viga());
        set_texto(&mut campos, "inf_n", "0");
        set_texto(&mut campos, "pele_n", "2");
        assert_eq!(
            pedido_viga(&mapa_de_campos(&campos)).expect_err("pele"),
            "TRS_ARMAR: a pele pede as fileiras inferior e superior"
        );
    }

    #[test]
    fn traducao_dos_erros_da_biblioteca_tem_o_prefixo() {
        assert_eq!(
            traduz(ErroPeca::NaoCabe),
            "TRS_ARMAR: as barras não cabem na peça: confira o cobrimento, o número de barras, as bitolas, as pernas e as zonas de estribo"
        );
        let formato = traduz(ErroPeca::Formato(
            aco_lista::formato::ErroFormato::TrechoCurto { indice: 1 },
        ));
        assert!(
            formato.starts_with(
                "TRS_ARMAR: dobra impossível com essas medidas (perna, bitola ou seção): "
            ),
            "{formato}"
        );
    }

    #[test]
    fn peca_curta_e_recusada_antes_da_biblioteca() {
        let campos = padrao(&campos_do_pilar());
        let curto = pilar(0.40, 0.0);
        assert_eq!(
            conta(&curto, TipoArmacao::Pilar, &campos).expect_err("curta"),
            "TRS_ARMAR: peça curta demais para a armação padrão (menos de 50 cm livres); lance as barras com TRS_BARRA"
        );
        let limite = pilar(0.56, 0.0);
        assert!(
            conta(&limite, TipoArmacao::Pilar, &campos).is_ok(),
            "56 cm exatos passam"
        );
    }

    #[test]
    fn conta_do_pilar_tem_tres_papeis_quando_nao_ha_pele_nem_zona() {
        let campos = padrao(&campos_do_pilar());
        let conjuntos = conta(&pilar(3.0, 0.0), TipoArmacao::Pilar, &campos).expect("conta");
        let papeis: Vec<PapelNaPeca> = conjuntos.iter().map(|c| c.papel).collect();
        assert_eq!(
            papeis,
            vec![
                PapelNaPeca::EstriboMeio,
                PapelNaPeca::Inferior,
                PapelNaPeca::Superior
            ]
        );
    }

    /// Troca o texto de um campo (teste).
    fn set_texto(campos: &mut [(String, CampoJanela)], id: &str, valor: &str) {
        for (chave, campo) in campos.iter_mut() {
            if chave == id {
                *campo = CampoJanela::Texto(valor.to_owned());
            }
        }
    }

    /// Troca o índice de um campo de escolha (teste).
    fn set_indice(campos: &mut [(String, CampoJanela)], id: &str, indice: usize) {
        for (chave, campo) in campos.iter_mut() {
            if chave == id {
                *campo = CampoJanela::Indice(indice);
            }
        }
    }
}

//! Escolhas da armadura de área (`TRS_MALHA`, Parte 4B): o mapa da janela vira o pedido da biblioteca
//! (`aco_lista::malha`), o plano 3D e a conta. Aqui também ficam as aberturas (polilinhas e círculos), a mensagem da
//! linha final e os avisos. Não fala com o desenho: quem lê o desenho é `malha.rs` e `malha_editar.rs`.

use std::collections::HashMap;
use std::f64::consts::PI;

use aco_lista::conjunto::RegistroConjuntos;
use aco_lista::encosto::RegraDistribuicao;
use aco_lista::formato::{self, UsoDobra};
use aco_lista::malha::{
    self, DirecaoMalha, ErroMalha, FacesDaMalha, Malha, PedidoMalha, PlanoMalha,
};
use aco_lista::traspasse::{Aderencia, Traspasse, emenda_por_traspasse};
use aco_lista::{Aco, Bitola, excede_comprimento_padrao};
use civil_base::{Ponto2, tol};
use ocs_plugin_api::dialog::DialogValue;
use ocs_plugin_api::host::EntityType;

use crate::barra::{cota_texto, decimal};
use crate::barra_contorno::{self, Referencia};
use crate::traspasse_plano::{self, Resolvida};

/// Fator de centímetros por metro (o contorno do desenho vem em metros, a biblioteca trabalha em cm).
const CM_POR_M: f64 = 100.0;
/// Lados do polígono que substitui um círculo (circunscrito; tradução de `circ` do protótipo).
const LADOS_CIRCULO: usize = 36;

/// Id do campo «plano» da janela.
pub(crate) const ID_PLANO: &str = "plano";
/// Id do campo «cota real do ponto de referência».
pub(crate) const ID_COTA_REF: &str = "cota_ref";
/// Id do campo «espessura da peça».
pub(crate) const ID_ESPESSURA: &str = "espessura";
/// Id do campo «cobrimento».
pub(crate) const ID_COBRIMENTO: &str = "cobrimento";
/// Id do campo «faces».
pub(crate) const ID_FACES: &str = "faces";
/// Id do campo «aço».
pub(crate) const ID_ACO: &str = "aco";
/// Id do campo «ângulo da direção 1».
pub(crate) const ID_ANGULO: &str = "angulo";
/// Id da bitola da direção 1.
pub(crate) const ID_BITOLA1: &str = "bitola1";
/// Id do espaçamento máximo da direção 1.
pub(crate) const ID_ESPACAMENTO1: &str = "espacamento1";
/// Id da bitola da direção 2.
pub(crate) const ID_BITOLA2: &str = "bitola2";
/// Id do espaçamento máximo da direção 2 (vazio = sem direção 2).
pub(crate) const ID_ESPACAMENTO2: &str = "espacamento2";
/// Id do traspasse da emenda da direção 1.
pub(crate) const ID_TRASPASSE1: &str = "traspasse1";
/// Id do traspasse da emenda da direção 2.
pub(crate) const ID_TRASPASSE2: &str = "traspasse2";
/// Id das emendas (alternadas ou na mesma seção).
pub(crate) const ID_EMENDAS: &str = "emendas";
/// Id da direção que fica por fora (a mais perto da face).
pub(crate) const ID_EXTERNA: &str = "externa";
/// Id da ponta na borda da peça (reta ou dobrada).
pub(crate) const ID_PONTA_BORDA: &str = "ponta_borda";
/// Id da ponta nas aberturas (reta ou dobrada).
pub(crate) const ID_PONTA_ABERTURA: &str = "ponta_abertura";
/// Id do comprimento da dobra (perna).
pub(crate) const ID_PERNA: &str = "perna";
/// Id do trecho mínimo que não se arma.
pub(crate) const ID_MINIMO: &str = "minimo";
/// Id das aberturas na edição (manter ou escolher de novo).
pub(crate) const ID_ABERTURAS: &str = "aberturas";

/// Rótulo da espessura (também usado nas mensagens de erro).
pub(crate) const ROTULO_ESPESSURA: &str = "Espessura da peça (cm)";
/// Rótulo do cobrimento.
pub(crate) const ROTULO_COBRIMENTO: &str = "Cobrimento (cm)";
/// Rótulo da cota real de R.
pub(crate) const ROTULO_COTA_REF: &str = "Vista vertical: cota real do ponto de referência (m)";
/// Rótulo do espaçamento da direção 1.
pub(crate) const ROTULO_ESPACAMENTO1: &str = "Direção 1: espaçamento máximo (cm)";
/// Rótulo do espaçamento da direção 2.
pub(crate) const ROTULO_ESPACAMENTO2: &str =
    "Direção 2 (a 90°): espaçamento máximo (cm); vazio = sem direção 2";
/// Rótulo do traspasse da direção 1.
pub(crate) const ROTULO_TRASPASSE1: &str = "Direção 1: traspasse das emendas (cm; vazio = calcular pela bitola e pelo fck; 0 = não emendar)";
/// Rótulo do traspasse da direção 2.
pub(crate) const ROTULO_TRASPASSE2: &str = "Direção 2: traspasse das emendas (cm; vazio = calcular pela bitola e pelo fck; 0 = não emendar)";
/// Rótulo do comprimento da dobra.
pub(crate) const ROTULO_PERNA: &str =
    "Comprimento da dobra (cm); vazio = até o cobrimento da outra face";
/// Rótulo do trecho mínimo.
pub(crate) const ROTULO_MINIMO: &str = "Não armar trecho menor que (cm)";
/// Rótulo do ângulo da direção 1.
pub(crate) const ROTULO_ANGULO: &str =
    "Ângulo da direção 1 no desenho (graus); vazio = lado mais comprido do contorno";

/// Textos do Choice «plano», na ordem de [`PLANOS`].
pub(crate) const TEXTOS_PLANO: [&str; 4] = [
    "Planta: a peça sobe a partir do contorno",
    "Planta: a peça desce a partir do contorno",
    "Vista vertical: nova referência (3 pontos)",
    "Vista vertical: mesma referência do último corte ou malha deste desenho",
];
/// Planos do Choice «plano», na ordem de [`TEXTOS_PLANO`].
pub(crate) const PLANOS: [PlanoJanela; 4] = [
    PlanoJanela::PlantaSobe,
    PlanoJanela::PlantaDesce,
    PlanoJanela::VerticalNova,
    PlanoJanela::VerticalMesma,
];
/// Textos do Choice «faces».
pub(crate) const TEXTOS_FACES: [&str; 3] =
    ["Só a face do contorno", "Só a face oposta", "As duas faces"];
/// Faces do Choice «faces», na ordem de [`TEXTOS_FACES`].
pub(crate) const FACES: [FacesDaMalha; 3] = [
    FacesDaMalha::Contorno,
    FacesDaMalha::Oposta,
    FacesDaMalha::Ambas,
];
/// Aços do Choice «aço».
pub(crate) const ACOS_MALHA: [Aco; 2] = [Aco::CA50, Aco::CA60];
/// Textos do Choice «emendas».
pub(crate) const TEXTOS_EMENDAS: [&str; 2] =
    ["Alternadas entre barras vizinhas", "Todas na mesma seção"];
/// Textos do Choice «barras de fora».
pub(crate) const TEXTOS_EXTERNA: [&str; 2] = ["Direção 1", "Direção 2"];
/// Textos dos Choice de ponta (borda e abertura).
pub(crate) const TEXTOS_PONTA: [&str; 2] = ["Retas", "Dobradas a 90° para dentro"];
/// Textos do Choice «aberturas» (só na edição).
pub(crate) const TEXTOS_ABERTURAS: [&str; 2] = ["Manter as do lançamento", "Escolher de novo"];

/// Plano escolhido na janela: planta (a peça sobe ou desce a partir do contorno) ou vista vertical (com referência
/// nova ou a do último corte ou malha deste desenho).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlanoJanela {
    /// Planta, a peça sobe a partir do contorno.
    PlantaSobe,
    /// Planta, a peça desce a partir do contorno.
    PlantaDesce,
    /// Vista vertical com referência nova (três pontos).
    VerticalNova,
    /// Vista vertical com a referência do último corte ou malha.
    VerticalMesma,
}

impl PlanoJanela {
    /// `true` nas duas vistas verticais.
    pub(crate) const fn vertical(self) -> bool {
        matches!(self, Self::VerticalNova | Self::VerticalMesma)
    }

    /// `true` só na vista vertical com referência nova.
    pub(crate) const fn nova(self) -> bool {
        matches!(self, Self::VerticalNova)
    }
}

/// O que a janela devolve, já validado: números em cm, escolhas da biblioteca e as direções prontas.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Escolhas {
    /// Plano do contorno.
    pub plano: PlanoJanela,
    /// Cota real de R (m); lida só com a referência nova (0 nos outros casos).
    pub cota_ref_m: f64,
    /// Espessura da peça (cm).
    pub espessura_cm: f64,
    /// Cobrimento (cm).
    pub cobrimento_cm: f64,
    /// Faces da malha.
    pub faces: FacesDaMalha,
    /// Aço.
    pub aco: Aco,
    /// Ângulo da direção 1 (rad); `None` = lado mais comprido.
    pub angulo_rad: Option<f64>,
    /// Direção 1.
    pub direcao_1: DirecaoMalha,
    /// Direção 2, se o espaçamento dela foi digitado.
    pub direcao_2: Option<DirecaoMalha>,
    /// `true`: a direção 2 fica por fora.
    pub externa_e_a_2: bool,
    /// Ponta dobrada na borda.
    pub dobra_borda: bool,
    /// Ponta dobrada nas aberturas.
    pub dobra_abertura: bool,
    /// Perna da dobra (cm); `None` = até o cobrimento da outra face.
    pub perna_cm: Option<f64>,
    /// Trecho mínimo que não se arma (cm).
    pub minimo_cm: f64,
    /// `true`: emendas alternadas entre barras vizinhas.
    pub alternadas: bool,
    /// fck da peça, em MPa (a janela; 25 sem o campo).
    pub fck_mpa: f64,
    /// Pedido do traspasse de cada direção (calcular, não emendar ou digitado), na ordem 1 e 2.
    pub traspasses: [Traspasse; 2],
    /// Só na edição: `true` = «Escolher de novo» nas aberturas.
    pub escolher_aberturas: bool,
}

/// Lê um campo Choice pelo índice; ausente ou fora das opções, vale `padrao`.
pub(crate) fn escolha_de<T: Copy>(
    mapa: &HashMap<String, DialogValue>,
    id: &str,
    opcoes: &[T],
    padrao: T,
) -> T {
    match mapa.get(id) {
        Some(DialogValue::Choice { index, .. }) => opcoes.get(*index).copied().unwrap_or(padrao),
        _ => padrao,
    }
}

/// Texto de um campo Text; ausente ou de outro tipo, vazio.
fn texto_de(mapa: &HashMap<String, DialogValue>, id: &str) -> String {
    match mapa.get(id) {
        Some(DialogValue::Text(texto)) => texto.clone(),
        _ => String::new(),
    }
}

/// Número digitado (com vírgula ou ponto). Vazio dá `None`; texto que não é número finito dá erro com o rótulo.
pub(crate) fn numero_de(
    mapa: &HashMap<String, DialogValue>,
    id: &str,
    rotulo: &str,
    comando: &str,
) -> Result<Option<f64>, String> {
    let texto = texto_de(mapa, id);
    let limpo = texto.trim();
    if limpo.is_empty() {
        return Ok(None);
    }
    limpo
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(Some)
        .ok_or_else(|| format!("{comando}: {rotulo}: número inválido"))
}

/// Número obrigatório e maior que zero.
pub(crate) fn positivo_de(
    mapa: &HashMap<String, DialogValue>,
    id: &str,
    rotulo: &str,
    comando: &str,
) -> Result<f64, String> {
    let valor = numero_de(mapa, id, rotulo, comando)?
        .ok_or_else(|| format!("{comando}: {rotulo}: número inválido"))?;
    if valor > 0.0 {
        Ok(valor)
    } else {
        Err(format!(
            "{comando}: {rotulo}: o valor tem de ser maior que zero"
        ))
    }
}

/// Lê a janela da malha (`TRS_MALHA`, ou `TRS_MALHAEDITAR` com `edicao`). Todo erro sai com o prefixo `comando`, e
/// o chamador o mostra antes do clique. A dobra sem pino na norma (aço e bitola) também sai aqui.
pub(crate) fn escolhas_de(
    mapa: &HashMap<String, DialogValue>,
    comando: &str,
    edicao: bool,
) -> Result<Escolhas, String> {
    let plano = escolha_de(mapa, ID_PLANO, &PLANOS, PlanoJanela::PlantaSobe);
    let espessura_cm = numero_de(mapa, ID_ESPESSURA, ROTULO_ESPESSURA, comando)?
        .ok_or_else(|| format!("{comando}: digite a espessura da peça"))?;
    if espessura_cm <= 0.0 {
        return Err(format!(
            "{comando}: {ROTULO_ESPESSURA}: o valor tem de ser maior que zero"
        ));
    }
    let cobrimento_cm = positivo_de(mapa, ID_COBRIMENTO, ROTULO_COBRIMENTO, comando)?;
    let cota_ref_m = if plano.nova() {
        numero_de(mapa, ID_COTA_REF, ROTULO_COTA_REF, comando)?
            .ok_or_else(|| format!("{comando}: {ROTULO_COTA_REF}: número inválido"))?
    } else {
        0.0
    };
    let faces = escolha_de(mapa, ID_FACES, &FACES, FacesDaMalha::Ambas);
    let aco = escolha_de(mapa, ID_ACO, &ACOS_MALHA, Aco::CA50);
    let angulo_rad = numero_de(mapa, ID_ANGULO, ROTULO_ANGULO, comando)?.map(f64::to_radians);
    let bitola1 = escolha_de(mapa, ID_BITOLA1, &Bitola::TODAS, Bitola::D10);
    let espacamento1 = positivo_de(mapa, ID_ESPACAMENTO1, ROTULO_ESPACAMENTO1, comando)?;
    let bitola2 = escolha_de(mapa, ID_BITOLA2, &Bitola::TODAS, Bitola::D10);
    let espacamento2 = match numero_de(mapa, ID_ESPACAMENTO2, ROTULO_ESPACAMENTO2, comando)? {
        None => None,
        Some(v) if v > 0.0 => Some(v),
        Some(_) => {
            return Err(format!(
                "{comando}: {ROTULO_ESPACAMENTO2}: o valor tem de ser maior que zero"
            ));
        }
    };
    let fck_mpa = traspasse_plano::fck_de(mapa, comando)?;
    let traspasse1 =
        traspasse_plano::traspasse_de(mapa, ID_TRASPASSE1, ROTULO_TRASPASSE1, comando)?;
    let traspasse2 =
        traspasse_plano::traspasse_de(mapa, ID_TRASPASSE2, ROTULO_TRASPASSE2, comando)?;
    let alternadas = escolha_de(mapa, ID_EMENDAS, &[true, false], true);
    let externa_e_a_2 = escolha_de(mapa, ID_EXTERNA, &[false, true], false);
    let dobra_borda = escolha_de(mapa, ID_PONTA_BORDA, &[false, true], false);
    let dobra_abertura = escolha_de(mapa, ID_PONTA_ABERTURA, &[false, true], false);
    let perna_cm = match numero_de(mapa, ID_PERNA, ROTULO_PERNA, comando)? {
        None => None,
        Some(v) if v > 0.0 => Some(v),
        Some(_) => {
            return Err(format!(
                "{comando}: {ROTULO_PERNA}: o valor tem de ser maior que zero"
            ));
        }
    };
    let minimo_cm = numero_de(mapa, ID_MINIMO, ROTULO_MINIMO, comando)?
        .ok_or_else(|| format!("{comando}: {ROTULO_MINIMO}: número inválido"))?;
    if minimo_cm < 0.0 {
        return Err(format!(
            "{comando}: {ROTULO_MINIMO}: o valor não pode ser negativo"
        ));
    }
    let escolher_aberturas = edicao && escolha_de(mapa, ID_ABERTURAS, &[false, true], false);

    // Só o digitado vai à direção; o calculado e o «não emendar» saem do resolvedor (`traspasse_plano`).
    let direcao_1 = DirecaoMalha {
        bitola: bitola1,
        regra: RegraDistribuicao::Espacamento(espacamento1),
        traspasse_cm: traspasse_plano::digitado(traspasse1),
    };
    let direcao_2 = espacamento2.map(|s| DirecaoMalha {
        bitola: bitola2,
        regra: RegraDistribuicao::Espacamento(s),
        traspasse_cm: traspasse_plano::digitado(traspasse2),
    });
    let dobra = dobra_borda || dobra_abertura;
    if dobra {
        let mut bitolas = vec![bitola1];
        if direcao_2.is_some() {
            bitolas.push(bitola2);
        }
        for bitola in bitolas {
            formato::raio_eixo_cm(bitola, aco, UsoDobra::Barra)
                .map_err(|erro| format!("{comando}: {erro}"))?;
        }
    }
    Ok(Escolhas {
        plano,
        cota_ref_m,
        espessura_cm,
        cobrimento_cm,
        faces,
        aco,
        angulo_rad,
        direcao_1,
        direcao_2,
        externa_e_a_2,
        dobra_borda,
        dobra_abertura,
        perna_cm,
        minimo_cm,
        alternadas,
        escolher_aberturas,
        fck_mpa,
        traspasses: [traspasse1, traspasse2],
    })
}

/// Pedido da biblioteca, com o contorno e as aberturas já no plano (cm).
pub(crate) fn pedido_de(
    e: &Escolhas,
    contorno: Vec<Ponto2>,
    aberturas: Vec<Vec<Ponto2>>,
) -> PedidoMalha {
    PedidoMalha {
        contorno,
        aberturas,
        aco: e.aco,
        cobrimento_cm: e.cobrimento_cm,
        espessura_cm: e.espessura_cm,
        faces: e.faces,
        angulo_rad: e.angulo_rad,
        direcao_1: e.direcao_1,
        direcao_2: e.direcao_2,
        externa_e_a_2: e.externa_e_a_2,
        dobra_na_borda: e.dobra_borda,
        dobra_na_abertura: e.dobra_abertura,
        perna_cm: e.perna_cm,
        comprimento_minimo_cm: e.minimo_cm,
        emendas_alternadas: e.alternadas,
    }
}

/// Plano 3D e coordenadas no plano do contorno. Planta: origem na elevação do contorno, `u = X`, `v = Y`, a peça sobe
/// (`u × v` = +Z) ou desce. Vista vertical: coordenadas relativas a R (em cm), origem em A na cota de R, `u` é a
/// direção real do +X do desenho do corte, `v = Z`, e a peça fica à esquerda de A→B.
pub(crate) fn posicionar(
    e: &Escolhas,
    contorno_cm: &[Ponto2],
    aberturas_cm: &[Vec<Ponto2>],
    elevacao_m: f64,
    referencia: Option<&Referencia>,
) -> (Vec<Ponto2>, Vec<Vec<Ponto2>>, PlanoMalha) {
    let Some(rf) = referencia else {
        let plano = PlanoMalha {
            origem_m: [0.0, 0.0, elevacao_m],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            fundo_segue_uxv: e.plano != PlanoJanela::PlantaDesce,
        };
        return (contorno_cm.to_vec(), aberturas_cm.to_vec(), plano);
    };
    let [rx, ry] = rf.r;
    let (rx_cm, ry_cm) = (rx * CM_POR_M, ry * CM_POR_M);
    let relativo = |p: &Ponto2| Ponto2::novo(p.x - rx_cm, p.y - ry_cm);
    let contorno: Vec<Ponto2> = contorno_cm.iter().map(relativo).collect();
    let aberturas: Vec<Vec<Ponto2>> = aberturas_cm
        .iter()
        .map(|f| f.iter().map(relativo).collect())
        .collect();
    let [ux, uy] = rf.u;
    let [ax, ay] = rf.a;
    let plano = PlanoMalha {
        origem_m: [ax, ay, rf.cota_m],
        u: [ux, uy, 0.0],
        v: [0.0, 0.0, 1.0],
        fundo_segue_uxv: false,
    };
    (contorno, aberturas, plano)
}

/// Polígono de 36 lados circunscrito a um círculo: vértice `i` a `r/cos(π/36)` no ângulo `2π(i+0,5)/36`.
pub(crate) fn poligono_do_circulo(centro: Ponto2, raio_cm: f64) -> Vec<Ponto2> {
    let lados = LADOS_CIRCULO as f64;
    let raio = raio_cm / (PI / lados).cos();
    (0..LADOS_CIRCULO)
        .map(|i| {
            let angulo = 2.0 * PI * (i as f64 + 0.5) / lados;
            Ponto2::novo(
                centro.x + raio * angulo.cos(),
                centro.y + raio * angulo.sin(),
            )
        })
        .collect()
}

/// Abertura em cm a partir de uma entidade: polilinha fechada de lados retos, ou círculo com normal +Z (vira
/// polígono). Qualquer outra coisa dá `None`.
pub(crate) fn abertura_cm(entidade: &EntityType) -> Option<Vec<Ponto2>> {
    match entidade {
        EntityType::Circle(c) => {
            let normal = c.normal;
            if normal.x.abs() > tol::HV || normal.y.abs() > tol::HV || normal.z <= 0.0 {
                return None;
            }
            let centro = Ponto2::novo(c.center.x * CM_POR_M, c.center.y * CM_POR_M);
            Some(poligono_do_circulo(centro, c.radius * CM_POR_M))
        }
        outra => barra_contorno::contorno_cm(outra)
            .ok()
            .map(|(pontos, _)| pontos),
    }
}

/// Mensagem do objeto da seleção de aberturas que não serve. Na edição, nada mudou; no lançamento, nada foi criado.
pub(crate) fn mensagem_abertura_invalida(comando: &str) -> String {
    let nada = if comando == crate::malha_editar::COMANDO_EDITAR {
        "nada mudou"
    } else {
        "nada foi criado"
    };
    format!(
        "{comando}: há objeto na seleção de aberturas que não é polilinha fechada de lados retos nem círculo; {nada}"
    )
}

/// Aviso das barras de cópias da malha que saíram junto com a malha (além das que o registro previa).
pub(crate) fn aviso_copiadas(quantas: u32) -> String {
    format!("saíram também {quantas} objeto(s) além do previsto (cópia da malha?)")
}

/// Conta de uma malha: a biblioteca e o pedido e o plano que a geraram, mais as aberturas fora do contorno.
#[derive(Debug)]
pub(crate) struct Conta {
    /// Conjuntos da malha, na ordem da biblioteca.
    pub malha: Malha,
    /// Quantas aberturas caem fora do contorno (sem efeito).
    pub fora: usize,
    /// Traspasse de cada direção (1 e depois 2): o usado, o pedido e o aviso.
    pub direcoes: Vec<Resolvida>,
}

/// Tradução do erro da biblioteca, com o prefixo do comando.
fn traduz(erro: &ErroMalha, comando: &str) -> String {
    format!("{comando}: {erro}")
}

/// Aderência de cada direção da malha (9.3.1). Vertical: pelo seno de cada direção e a altura do contorno em Z. Planta:
/// a peça sobe (a face de cima é a oposta) ou desce (a de cima é a do contorno); a direção tem um traspasse só, então
/// vale a pior face usada: a de cima, se a malha a usa; senão a de baixo, que é sempre boa.
fn aderencias_da_malha(e: &Escolhas, contorno: &[Ponto2], plano: &PlanoMalha) -> [Aderencia; 2] {
    let c = e.cobrimento_cm;
    if e.plano.vertical() {
        let (direcao_1, direcao_2) = traspasse_plano::em_pe(contorno, e.angulo_rad, plano, c);
        return [direcao_1, direcao_2];
    }
    let de_cima = match e.plano {
        PlanoJanela::PlantaDesce => FacesDaMalha::Contorno,
        _ => FacesDaMalha::Oposta,
    };
    let usa_de_cima = e.faces == FacesDaMalha::Ambas || e.faces == de_cima;
    let ad = if usa_de_cima {
        traspasse_plano::horizontais(e.espessura_cm, c)
    } else {
        Aderencia::Boa
    };
    [ad, ad]
}

/// Faz a conta da malha. O contorno e as aberturas vêm em cm absolutos (no plano do desenho); a elevação em m. O traspasse
/// de cada direção vem do resolvedor (`traspasse_plano`): calculado, não emendar ou digitado.
pub(crate) fn conta(
    e: &Escolhas,
    contorno_cm: &[Ponto2],
    aberturas_cm: &[Vec<Ponto2>],
    elevacao_m: f64,
    referencia: Option<&Referencia>,
    comando: &str,
) -> Result<Conta, String> {
    let (contorno, aberturas, plano) =
        posicionar(e, contorno_cm, aberturas_cm, elevacao_m, referencia);
    let fora = malha::aberturas_fora(&contorno, &aberturas)
        .map_err(|erro| traduz(&erro, comando))?
        .len();
    let ads = aderencias_da_malha(e, &contorno, &plano);
    let mut direcoes = vec![traspasse_plano::Direcao {
        bitola: e.direcao_1.bitola,
        aderencia: ads[0],
        pedido: e.traspasses[0],
    }];
    if let Some(d2) = e.direcao_2 {
        direcoes.push(traspasse_plano::Direcao {
            bitola: d2.bitola,
            aderencia: ads[1],
            pedido: e.traspasses[1],
        });
    }
    let emendas = traspasse_plano::Emendas {
        aco: e.aco,
        fck_mpa: e.fck_mpa,
        alternadas: e.alternadas,
    };
    let base = pedido_de(e, contorno.clone(), aberturas);
    let (malha, direcoes) = traspasse_plano::resolver(
        &emendas,
        &direcoes,
        |erro: &ErroMalha| matches!(erro, ErroMalha::Traspasse),
        |valores: &[Option<f64>]| {
            let mut pedido = base.clone();
            pedido.direcao_1.traspasse_cm = valores.first().copied().flatten();
            if let Some(d2) = pedido.direcao_2.as_mut() {
                d2.traspasse_cm = valores.get(1).copied().flatten();
            }
            let malha = malha::armar(&pedido, &plano)?;
            let resumos = (0..valores.len())
                .map(|i| {
                    malha
                        .resumos
                        .iter()
                        .find(|r| r.segunda_direcao == (i == 1))
                        .copied()
                })
                .collect();
            Ok((malha, resumos))
        },
    )
    .map_err(|recusa| recusa.texto(comando, |erro| traduz(&erro, comando)))?;
    Ok(Conta {
        malha,
        fora,
        direcoes,
    })
}

/// Um conjunto gravado da malha, com o que a mensagem e os avisos precisam.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ResumoConjunto {
    /// Id do conjunto no registro.
    pub id: u32,
    /// N do conjunto.
    pub pos: u32,
    /// Barras do conjunto (todas as dobras, uma por posição).
    pub n: u32,
    /// Comprimento do eixo, em cm.
    pub comprimento_cm: f64,
    /// Bitola.
    pub bitola: Bitola,
    /// `true` se é da segunda direção.
    pub segunda_direcao: bool,
}

/// Resumo dos conjuntos gravados, na ordem da biblioteca (`ids` = `(id, pos)` que o `trocar_grupo` devolveu).
pub(crate) fn resumo_de(
    registro: &RegistroConjuntos,
    ids: &[(u32, u32)],
    malha: &Malha,
) -> Result<Vec<ResumoConjunto>, String> {
    ids.iter()
        .zip(malha.conjuntos.iter())
        .map(|((id, pos), novo)| {
            let conjunto = registro
                .conjuntos
                .iter()
                .find(|c| c.id == *id)
                .ok_or_else(|| format!("conjunto {id} não está no registro"))?;
            let comprimento_cm = conjunto
                .eixo()
                .map_err(|erro| format!("{erro}"))?
                .comprimento_cm;
            Ok(ResumoConjunto {
                id: *id,
                pos: *pos,
                n: conjunto.distribuicao.n,
                comprimento_cm,
                bitola: conjunto.bitola,
                segunda_direcao: novo.segunda_direcao,
            })
        })
        .collect()
}

/// Posições em faixas: `N1 a N8` para faixas seguidas, `N1, N3 a N5` para as separadas.
pub(crate) fn faixas(posicoes: &[u32]) -> String {
    let mut ordenadas: Vec<u32> = posicoes.to_vec();
    ordenadas.sort_unstable();
    ordenadas.dedup();
    let mut grupos: Vec<(u32, u32)> = Vec::new();
    for p in ordenadas {
        match grupos.last_mut() {
            Some((_, fim)) if *fim + 1 == p => *fim = p,
            _ => grupos.push((p, p)),
        }
    }
    grupos
        .iter()
        .map(|(a, b)| {
            if a == b {
                format!("N{a}")
            } else {
                format!("N{a} a N{b}")
            }
        })
        .collect::<Vec<String>>()
        .join(", ")
}

/// Mensagem final de uma malha: barras, conjuntos, posições, massa e uma parte por direção (o diâmetro e o traspasse
/// usado saem da conta).
pub(crate) fn mensagem(
    comando: &str,
    conta: &Conta,
    resumo: &[ResumoConjunto],
    referencia: Option<&Referencia>,
) -> String {
    let barras: u32 = resumo.iter().map(|r| r.n).sum();
    let massa: f64 = resumo
        .iter()
        .map(|r| f64::from(r.n) * r.comprimento_cm / CM_POR_M * r.bitola.massa_nominal_kg_m())
        .sum();
    let posicoes: Vec<u32> = resumo.iter().map(|r| r.pos).collect();
    let mut texto = format!(
        "{comando}: {barras} barras em {} conjuntos ({}), {} kg",
        resumo.len(),
        faixas(&posicoes),
        decimal(massa, 2)
    );
    let partes: Vec<String> = conta
        .malha
        .resumos
        .iter()
        .filter_map(|r| {
            let numero = if r.segunda_direcao { 2 } else { 1 };
            let direcao = conta.direcoes.get(numero - 1)?;
            let mut parte = format!(
                "direção {numero}: Ø{}, {} linhas a cada {} cm",
                direcao.bitola.diametro_mm(),
                r.linhas,
                decimal(r.passo_cm, 1)
            );
            if let Some(usado) = direcao.usado_cm.filter(|_| r.emendas_por_face > 0) {
                parte.push_str(&format!(
                    ", {} emenda(s) de {} cm por face",
                    r.emendas_por_face,
                    cota_texto(usado)
                ));
            }
            Some(parte)
        })
        .collect();
    if !partes.is_empty() {
        texto.push_str("; ");
        texto.push_str(&partes.join("; "));
    }
    if let Some(r) = referencia {
        texto.push_str(&format!(
            "; referência A ({}; {}), cota {} m",
            decimal(r.a[0], 3),
            decimal(r.a[1], 3),
            decimal(r.cota_m, 3)
        ));
    }
    texto
}

/// Avisos da malha, uma linha cada, só quando há: trechos curtos, aberturas fora, barras de mais de 12 m sem emenda,
/// emendas coincidentes, linhas sem barra e dobra que passa do cobrimento da outra face.
pub(crate) fn avisos(e: &Escolhas, conta: &Conta, resumo: &[ResumoConjunto]) -> Vec<String> {
    let mut linhas = Vec::new();
    let faces: u32 = if e.faces == FacesDaMalha::Ambas { 2 } else { 1 };
    let curtos: u32 = conta
        .malha
        .resumos
        .iter()
        .map(|r| r.curtos_por_face)
        .sum::<u32>()
        * faces;
    if curtos > 0 {
        linhas.push(format!(
            "{curtos} trecho(s) menor(es) que {} cm não armado(s)",
            cota_texto(e.minimo_cm)
        ));
    }
    if conta.fora > 0 {
        linhas.push(format!(
            "{} abertura(s) fora do contorno, sem efeito",
            conta.fora
        ));
    }
    // Só a direção com traspasse 0 e bitola que emenda: a de Ø40 tem o aviso de bitola (`avisos_do_traspasse`).
    let sem_emenda: u32 = resumo
        .iter()
        .filter(|r| {
            let pedido = if r.segunda_direcao {
                e.traspasses[1]
            } else {
                e.traspasses[0]
            };
            let bitola = if r.segunda_direcao {
                e.direcao_2.map(|d| d.bitola)
            } else {
                Some(e.direcao_1.bitola)
            };
            pedido == Traspasse::NaoEmendar
                && bitola.is_some_and(emenda_por_traspasse)
                && excede_comprimento_padrao(r.comprimento_cm.round() as u32)
        })
        .map(|r| r.n)
        .sum();
    if sem_emenda > 0 {
        linhas.push(format!(
            "{sem_emenda} barra(s) com mais de 12 m: com traspasse 0 elas não emendam; deixe o campo vazio para o programa calcular"
        ));
    }
    let coincidentes: u32 = conta
        .malha
        .resumos
        .iter()
        .map(|r| r.coincidentes_por_face)
        .sum();
    if coincidentes > 0 {
        linhas.push(format!(
            "{coincidentes} linha(s) com emendas de barras vizinhas na mesma região"
        ));
    }
    let vazias: u32 = conta.malha.resumos.iter().map(|r| r.linhas_vazias).sum();
    if vazias > 0 {
        linhas.push(format!("{vazias} linha(s) sem barra"));
    }
    if (e.dobra_borda || e.dobra_abertura)
        && e.perna_cm
            .is_some_and(|perna| perna > e.espessura_cm - 2.0 * e.cobrimento_cm)
    {
        linhas.push("a dobra passa do cobrimento da outra face".to_owned());
    }
    linhas
}

/// Avisos do traspasse de cada direção (um por direção que tem aviso): «{comando}: aviso na direção N: {texto}».
pub(crate) fn avisos_do_traspasse(comando: &str, conta: &Conta) -> Vec<String> {
    conta
        .direcoes
        .iter()
        .enumerate()
        .filter_map(|(i, d)| {
            d.aviso
                .as_ref()
                .map(|aviso| format!("{comando}: aviso na direção {}: {}", i + 1, aviso.texto()))
        })
        .collect()
}

/// Conjuntos do registro que a malha usa, pelo id, para a edição e o apagar.
pub(crate) fn ids_do_registro(
    registro: &RegistroConjuntos,
    primeiro: u32,
    ultimo: u32,
) -> Vec<u32> {
    registro
        .conjuntos
        .iter()
        .filter(|c| primeiro <= c.id && c.id <= ultimo)
        .map(|c| c.id)
        .collect()
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;
    use ocs_plugin_api::host::document::entities::{Circle, LwPolyline};
    use ocs_plugin_api::host::document::types::{Vector2, Vector3};

    /// Mapa com os padrões da janela (padrões de `TRS_MALHA`, com os pares dados por cima).
    pub(crate) fn mapa(pares: &[(&str, DialogValue)]) -> HashMap<String, DialogValue> {
        let mut m: HashMap<String, DialogValue> = HashMap::new();
        let escolha = |i: usize| DialogValue::Choice {
            index: i,
            text: String::new(),
        };
        let texto = |t: &str| DialogValue::Text(t.to_owned());
        m.insert(ID_PLANO.into(), escolha(0));
        m.insert(ID_COTA_REF.into(), texto("0"));
        m.insert(ID_ESPESSURA.into(), texto("30"));
        m.insert(ID_COBRIMENTO.into(), texto("5"));
        m.insert(ID_FACES.into(), escolha(2));
        m.insert(ID_ACO.into(), escolha(0));
        m.insert(ID_ANGULO.into(), texto(""));
        m.insert(ID_BITOLA1.into(), escolha(3));
        m.insert(ID_ESPACAMENTO1.into(), texto("15"));
        m.insert(ID_BITOLA2.into(), escolha(3));
        m.insert(ID_ESPACAMENTO2.into(), texto("15"));
        m.insert(ID_TRASPASSE1.into(), texto(""));
        m.insert(ID_TRASPASSE2.into(), texto(""));
        m.insert(ID_EMENDAS.into(), escolha(0));
        m.insert(ID_EXTERNA.into(), escolha(0));
        m.insert(ID_PONTA_BORDA.into(), escolha(0));
        m.insert(ID_PONTA_ABERTURA.into(), escolha(0));
        m.insert(ID_PERNA.into(), texto(""));
        m.insert(ID_MINIMO.into(), texto("30"));
        m.insert(ID_ABERTURAS.into(), escolha(0));
        for (k, v) in pares {
            m.insert((*k).to_owned(), v.clone());
        }
        m
    }

    /// Campo de texto.
    pub(crate) fn texto(t: &str) -> DialogValue {
        DialogValue::Text(t.to_owned())
    }

    /// Campo de escolha pelo índice.
    pub(crate) fn escolha(i: usize) -> DialogValue {
        DialogValue::Choice {
            index: i,
            text: String::new(),
        }
    }

    /// Mensagem de erro de um mapa que deve falhar.
    fn erro_de(pares: &[(&str, DialogValue)]) -> String {
        escolhas_de(&mapa(pares), "TRS_MALHA", false).expect_err("o mapa devia falhar")
    }

    #[test]
    fn padroes_da_janela_lidos_como_a1() {
        let e = escolhas_de(&mapa(&[]), "TRS_MALHA", false).expect("padrões");
        assert_eq!(e.plano, PlanoJanela::PlantaSobe);
        assert_eq!(e.faces, FacesDaMalha::Ambas);
        assert_eq!(e.direcao_1.bitola, Bitola::D10);
        assert_eq!(e.direcao_1.regra, RegraDistribuicao::Espacamento(15.0));
        assert_eq!(e.direcao_2.map(|d| d.bitola), Some(Bitola::D10));
        assert_eq!(
            e.direcao_2.map(|d| d.regra),
            Some(RegraDistribuicao::Espacamento(15.0))
        );
        assert!(e.direcao_1.traspasse_cm.is_none());
        assert!(e.alternadas);
        assert!(!e.externa_e_a_2);
        assert!(!e.dobra_borda && !e.dobra_abertura);
        assert_eq!(e.perna_cm, None);
        assert!((e.minimo_cm - 30.0).abs() < 1e-12);
        assert!(!e.escolher_aberturas);
    }

    #[test]
    fn espessura_vazia_pede_a_espessura() {
        let msg = erro_de(&[(ID_ESPESSURA, texto(""))]);
        assert_eq!(msg, "TRS_MALHA: digite a espessura da peça");
    }

    #[test]
    fn numero_que_nao_le_diz_o_campo() {
        let msg = erro_de(&[(ID_COBRIMENTO, texto("cinco"))]);
        assert_eq!(msg, "TRS_MALHA: Cobrimento (cm): número inválido");
    }

    #[test]
    fn virgula_e_ponto_valem_no_mesmo_numero() {
        let e =
            escolhas_de(&mapa(&[(ID_ESPESSURA, texto("30,5"))]), "TRS_MALHA", false).expect("ok");
        assert!((e.espessura_cm - 30.5).abs() < 1e-12);
        let e =
            escolhas_de(&mapa(&[(ID_ESPESSURA, texto("30.5"))]), "TRS_MALHA", false).expect("ok");
        assert!((e.espessura_cm - 30.5).abs() < 1e-12);
    }

    #[test]
    fn valor_zero_ou_negativo_e_erro() {
        assert!(erro_de(&[(ID_ESPESSURA, texto("0"))]).contains("maior que zero"));
        assert!(erro_de(&[(ID_COBRIMENTO, texto("-1"))]).contains("maior que zero"));
        assert!(erro_de(&[(ID_ESPACAMENTO1, texto("0"))]).contains("maior que zero"));
    }

    #[test]
    fn traspasse_vazio_calcula_e_zero_nao_emenda() {
        let vazio =
            escolhas_de(&mapa(&[(ID_TRASPASSE1, texto(""))]), "TRS_MALHA", false).expect("ok");
        assert_eq!(
            vazio.traspasses[0],
            aco_lista::traspasse::Traspasse::Calcular
        );
        assert!(vazio.direcao_1.traspasse_cm.is_none());
        let zero =
            escolhas_de(&mapa(&[(ID_TRASPASSE1, texto("0"))]), "TRS_MALHA", false).expect("ok");
        assert_eq!(
            zero.traspasses[0],
            aco_lista::traspasse::Traspasse::NaoEmendar
        );
        assert!(zero.direcao_1.traspasse_cm.is_none());
        let setenta =
            escolhas_de(&mapa(&[(ID_TRASPASSE1, texto("70"))]), "TRS_MALHA", false).expect("ok");
        assert_eq!(setenta.direcao_1.traspasse_cm, Some(70.0));
        assert!(erro_de(&[(ID_TRASPASSE1, texto("-1"))]).contains("não pode ser negativo"));
    }

    #[test]
    fn minimo_zero_vale_e_negativo_nao() {
        let e = escolhas_de(&mapa(&[(ID_MINIMO, texto("0"))]), "TRS_MALHA", false).expect("ok");
        assert!(e.minimo_cm.abs() < 1e-12);
        assert!(erro_de(&[(ID_MINIMO, texto("-5"))]).contains("não pode ser negativo"));
    }

    #[test]
    fn vista_vertical_nova_exige_a_cota_e_outras_nao_leem_a_cota() {
        let msg = erro_de(&[(ID_PLANO, escolha(2)), (ID_COTA_REF, texto(""))]);
        assert_eq!(
            msg,
            "TRS_MALHA: Vista vertical: cota real do ponto de referência (m): número inválido"
        );
        let e = escolhas_de(
            &mapa(&[(ID_PLANO, escolha(2)), (ID_COTA_REF, texto("12,5"))]),
            "TRS_MALHA",
            false,
        )
        .expect("ok");
        assert!(e.plano.nova());
        assert!((e.cota_ref_m - 12.5).abs() < 1e-12);
        let planta = escolhas_de(&mapa(&[(ID_COTA_REF, texto("abc"))]), "TRS_MALHA", false)
            .expect("planta não lê a cota");
        assert!(planta.cota_ref_m.abs() < 1e-12);
    }

    #[test]
    fn segunda_direcao_vazia_nao_existe() {
        let e =
            escolhas_de(&mapa(&[(ID_ESPACAMENTO2, texto(""))]), "TRS_MALHA", false).expect("ok");
        assert!(e.direcao_2.is_none());
    }

    #[test]
    fn aberturas_so_na_edicao_e_angulo_em_graus() {
        let pares = [(ID_ABERTURAS, escolha(1))];
        let lancamento = escolhas_de(&mapa(&pares), "TRS_MALHA", false).expect("ok");
        assert!(!lancamento.escolher_aberturas);
        let edicao = escolhas_de(&mapa(&pares), "TRS_MALHAEDITAR", true).expect("ok");
        assert!(edicao.escolher_aberturas);
        let angulo =
            escolhas_de(&mapa(&[(ID_ANGULO, texto("90"))]), "TRS_MALHA", false).expect("ok");
        assert!(
            angulo
                .angulo_rad
                .is_some_and(|r| (r - std::f64::consts::FRAC_PI_2).abs() < 1e-12)
        );
    }

    #[test]
    fn faixas_de_posicoes() {
        assert_eq!(faixas(&[1, 2, 3, 4, 5, 6, 7, 8]), "N1 a N8");
        assert_eq!(faixas(&[1, 3, 4, 5]), "N1, N3 a N5");
        assert_eq!(faixas(&[5, 1, 2]), "N1 a N2, N5");
        assert_eq!(faixas(&[7]), "N7");
        assert_eq!(faixas(&[]), "");
    }

    #[test]
    fn circulo_vira_poligono_circunscrito_de_36_lados() {
        let centro = Ponto2::novo(0.0, 0.0);
        let poligono = poligono_do_circulo(centro, 10.0);
        assert_eq!(poligono.len(), LADOS_CIRCULO);
        let raio = 10.0 / (PI / 36.0).cos();
        for p in &poligono {
            let d = p.x.hypot(p.y);
            assert!((d - raio).abs() < 1e-9, "distância {d}");
        }
        let primeiro = poligono.first().copied().expect("vértice 0");
        let angulo = primeiro.y.atan2(primeiro.x);
        assert!((angulo - PI / 36.0).abs() < 1e-12, "ângulo {angulo}");
    }

    #[test]
    fn circulo_com_normal_para_baixo_nao_serve() {
        let circulo = Circle {
            center: Vector3::new(1.0, 1.0, 0.0),
            radius: 0.4,
            normal: Vector3::new(0.0, 0.0, -1.0),
            ..Default::default()
        };
        assert!(abertura_cm(&EntityType::Circle(circulo)).is_none());
    }

    #[test]
    fn polilinha_fechada_vira_abertura_em_cm() {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(2.0, 1.2),
            Vector2::new(3.2, 1.2),
            Vector2::new(3.2, 2.5),
        ]);
        p.is_closed = true;
        let pontos = abertura_cm(&EntityType::LwPolyline(p)).expect("polilinha fechada serve");
        assert_eq!(pontos.len(), 3);
        assert!(pontos.first().is_some_and(|q| (q.x - 200.0).abs() < 1e-9));
    }

    #[test]
    fn planta_desce_so_inverte_o_sentido_do_fundo() {
        let e = escolhas_de(&mapa(&[(ID_PLANO, escolha(1))]), "TRS_MALHA", false).expect("ok");
        let (_, _, plano) = posicionar(&e, &[], &[], 12.5, None);
        assert!(!plano.fundo_segue_uxv);
        assert!((plano.origem_m[2] - 12.5).abs() < 1e-12);
        let sobe = escolhas_de(&mapa(&[]), "TRS_MALHA", false).expect("ok");
        let (_, _, plano_sobe) = posicionar(&sobe, &[], &[], 12.5, None);
        assert!(plano_sobe.fundo_segue_uxv);
    }

    #[test]
    fn vertical_poe_o_contorno_relativo_a_r_e_a_origem_em_a() {
        let e = escolhas_de(
            &mapa(&[(ID_PLANO, escolha(2)), (ID_COTA_REF, texto("50"))]),
            "TRS_MALHA",
            false,
        )
        .expect("ok");
        let rf = Referencia {
            r: [1.0, 1.0],
            a: [100.0, 200.0],
            u: [1.0, 0.0],
            cota_m: 50.0,
        };
        let contorno = vec![Ponto2::novo(100.0, 100.0), Ponto2::novo(400.0, 100.0)];
        let (rel, _, plano) = posicionar(&e, &contorno, &[], 0.0, Some(&rf));
        assert!(
            rel.first()
                .is_some_and(|p| p.x.abs() < 1e-9 && p.y.abs() < 1e-9)
        );
        assert!(rel.get(1).is_some_and(|p| (p.x - 300.0).abs() < 1e-9));
        assert!(
            (plano.origem_m[0] - 100.0).abs() < 1e-9
                && (plano.origem_m[1] - 200.0).abs() < 1e-9
                && (plano.origem_m[2] - 50.0).abs() < 1e-9
        );
        assert!(
            plano.v[0].abs() < 1e-9 && plano.v[1].abs() < 1e-9 && (plano.v[2] - 1.0).abs() < 1e-9
        );
        assert!(!plano.fundo_segue_uxv);
    }

    #[test]
    fn aviso_de_dobra_que_passa_do_cobrimento() {
        let e = escolhas_de(
            &mapa(&[(ID_PERNA, texto("20")), (ID_PONTA_BORDA, escolha(1))]),
            "TRS_MALHA",
            false,
        )
        .expect("ok");
        // espessura 30 − 2 · cobrimento 5 = 20: a perna de 20 cm não passa; de 21 cm, passa.
        let contorno = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(600.0, 0.0),
            Ponto2::novo(600.0, 400.0),
            Ponto2::novo(0.0, 400.0),
        ];
        let c0 = conta(&e, &contorno, &[], 0.0, None, "TRS_MALHA").expect("conta");
        let resumo: Vec<ResumoConjunto> = Vec::new();
        assert!(
            !avisos(&e, &c0, &resumo)
                .iter()
                .any(|a| a.contains("passa do cobrimento"))
        );
        let e21 = escolhas_de(
            &mapa(&[(ID_PERNA, texto("21")), (ID_PONTA_BORDA, escolha(1))]),
            "TRS_MALHA",
            false,
        )
        .expect("ok");
        let c21 = conta(&e21, &contorno, &[], 0.0, None, "TRS_MALHA").expect("conta");
        assert!(
            avisos(&e21, &c21, &resumo)
                .iter()
                .any(|a| a == "a dobra passa do cobrimento da outra face")
        );
    }
}

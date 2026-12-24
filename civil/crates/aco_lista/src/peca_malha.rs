//! Armação padrão de laje, sapata isolada com arranques, parede e muro de arrimo (Parte 6B do módulo
//! de armaduras): [`armar_laje`], [`armar_sapata`], [`armar_parede`] e [`armar_muro`].
//!
//! Tradução de `prototipo/pecas_b.py` (Diretor, 23/12/2026), função a função, com as mesmas
//! comparações e na mesma ordem (a ordem decide qual recusa sai). O protótipo é a especificação.
//! As barras de malha vêm de [`crate::malha::armar`] (Parte 4) e a estrutura das dobras dos
//! arranques e dos estribos vem de [`crate::peca`] (Parte 6A).
//!
//! Referencial local em centímetros: laje no plano do contorno; sapata com origem no centro da face
//! de baixo, X e Y no plano; parede e muro com L ao longo da parede, T transversal e Z para cima.
//! A [`PoseDaPeca`] leva o local ao 3D; as saídas (origens, eixos) saem em metros no 3D.
//!
//! Limites aceitos (a biblioteca não os resolve; o plugin ou a norma tratam):
//! - o gancho do estribo do arranque atravessa a haste de canto, a fileira superior e a pele, até
//!   cerca de 1,9 cm com Ø32 (a fileira superior, até cerca de 1,7 cm; a pele A+, até cerca de 1,1 cm);
//!   o gancho dos estribos do próprio pilar faz o mesmo com a haste na espera. Só o gancho atravessa,
//!   nunca os ramos;
//! - o estribo do arranque pode atravessar a perna da malha (dobra na borda) com o pilar junto à borda,
//!   até cerca de 1,3 cm;
//! - o pé do arranque só é conferido na ponta; com o pilar girado junto à borda, a raiz pode ficar até
//!   cerca de 0,4 cm abaixo do cobrimento;
//! - a haste vertical do muro atravessa a malha superior da sapata, sem conferência de choque;
//! - as pernas das duas faces da laje ocupam o mesmo lugar (o limite da Parte 4);
//! - pilar com fileira em U na base conflita com o arranque (o plugin trata);
//! - nenhuma barra fora da malha com traspasse é dividida acima de 12 m (vertical, arranque, malha da
//!   sapata isolada e horizontal sem traspasse);
//! - a biblioteca não confere espaçamento mínimo entre barras (quem chama escolhe o espaçamento);
//! - pilar de divisa (barras na face encostada na borda da sapata) é, na prática, sempre recusado
//!   com `PeForaDaSapata`, porque o pé vai para fora;
//! - a conferência haste × haste é quadrática no número de barras do pilar (10 000 barras por fileira
//!   levam segundos);
//! - dentro da projeção do pilar vale o cobrimento do pilar.

use std::f64::consts::FRAC_PI_2;
use std::fmt;

use aco_catalogo::formato::{self, ErroFormato, Receita, UsoDobra};
use civil_base::{Ponto2, Vetor3, tol};

use crate::conjunto::NovoConjunto;
use crate::encosto::{Distribuicao, MAX_BARRAS_CONJUNTO, RegraDistribuicao};
use crate::malha::{self, DirecaoMalha, ErroMalha, FacesDaMalha, PedidoMalha, PlanoMalha};
use crate::peca::{self, ErroPeca};
use crate::{Aco, Bitola};

/// Folga de `1e-9` do protótipo (`TOL` de `pecas_b.py`): a mesma de `tol::FOLGA_ARREDONDAMENTO_CORTE`.
const FOLGA: f64 = tol::FOLGA_ARREDONDAMENTO_CORTE;

/// Tolerância de comprimento do protótipo da malha (`malha.TOL`, `1e-4`): é `tol::COMPRIMENTO`.
const TOL_MALHA: f64 = tol::COMPRIMENTO;

/// Erros da armação padrão de laje, sapata, parede e muro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroPecaMalha {
    /// Número não finito ou fora da faixa, pose que não é base ortonormal, ou pedido sem face
    /// armada, sem as duas direções da sapata, com traspasse ou perna que não são positivos, ou com
    /// traspasse na malha inferior da sapata isolada, ou com dobra na malha da sapata do muro (que
    /// não admite dobra). Na sapata isolada a dobra na borda é aceita.
    ValorInvalido,
    /// A espessura não comporta as camadas de barras com os cobrimentos.
    EspessuraInsuficiente,
    /// A perna digitada, com o cobrimento e a outra face, não cabe na espessura.
    PernaNaoCabe,
    /// O pilar não cabe no topo da sapata.
    PilarForaDoTopo,
    /// As barras, as dobras ou as verticais não cabem na peça (ou no cobrimento).
    NaoCabe,
    /// O pé de um arranque, ou da vertical da parede, sai da sapata.
    PeForaDaSapata,
    /// O estribo do arranque é pequeno demais para as dobras ou os ganchos.
    EstriboPequeno,
    /// Algum conjunto passa de 10 000 barras.
    MuitasBarras,
    /// Erro da armadura de área (Parte 4), com o erro original.
    Malha(ErroMalha),
    /// Erro do motor de formatos (receita de uma dobra que não comporta a própria dobra).
    Formato(ErroFormato),
}

impl fmt::Display for ErroPecaMalha {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ValorInvalido => f.write_str("valor inválido na armação da peça"),
            Self::EspessuraInsuficiente => {
                f.write_str("a espessura não comporta as camadas de barras")
            }
            Self::PernaNaoCabe => f.write_str("a perna da malha não cabe na espessura"),
            Self::PilarForaDoTopo => f.write_str("o pilar não cabe no topo da sapata"),
            Self::NaoCabe => f.write_str("as barras não cabem na peça"),
            Self::PeForaDaSapata => f.write_str("o pé da barra sai da sapata"),
            Self::EstriboPequeno => {
                f.write_str("estribo pequeno demais para as dobras ou os ganchos")
            }
            Self::MuitasBarras => write!(f, "conjunto com mais de {MAX_BARRAS_CONJUNTO} barras"),
            Self::Malha(erro) => write!(f, "malha: {erro}"),
            Self::Formato(erro) => write!(f, "formato: {erro}"),
        }
    }
}

impl std::error::Error for ErroPecaMalha {}

/// Pose da peça: origem (m) do referencial local e os eixos `e1` e `e2` (unitários e
/// perpendiculares); `e3 = e1 × e2`. Um ponto local `(p1, p2, p3)` em cm vai para
/// `origem + 0,01·(p1·e1 + p2·e2 + p3·e3)` em metros.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseDaPeca {
    /// Origem do referencial local, em metros, no 3D.
    pub origem_m: [f64; 3],
    /// Primeiro eixo local (unitário), no 3D.
    pub e1: [f64; 3],
    /// Segundo eixo local (unitário e perpendicular a `e1`), no 3D.
    pub e2: [f64; 3],
}

/// Papel de um conjunto armado na peça (o papel de cada conjunto do protótipo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PapelArmado {
    /// Malha da laje na face do contorno (a direção 1 ou a 2, conforme `segunda_direcao`).
    LajeContorno,
    /// Malha da laje na face oposta.
    LajeOposta,
    /// Malha inferior da sapata isolada.
    SapataMalha,
    /// Arranque da fileira inferior do pilar.
    ArranqueInferior,
    /// Arranque da fileira superior do pilar.
    ArranqueSuperior,
    /// Arranque da pele do lado `A−`.
    ArranquePeleAMenos,
    /// Arranque da pele do lado `A+`.
    ArranquePeleAMais,
    /// Estribos do arranque, dentro da sapata.
    ArranqueEstribo,
    /// Vertical da parede pela face `T+`.
    ParedeMaisVertical,
    /// Horizontais da parede pela face `T+`.
    ParedeMaisHorizontal,
    /// Vertical da parede pela face `T−`.
    ParedeMenosVertical,
    /// Horizontais da parede pela face `T−`.
    ParedeMenosHorizontal,
    /// Malha superior da sapata do muro.
    SapataSuperior,
    /// Malha inferior da sapata do muro.
    SapataInferior,
}

/// Um conjunto da armação da peça: o papel, se é da segunda direção da malha e os dados do conjunto
/// (no formato de [`NovoConjunto`], com origem em metros no 3D).
#[derive(Debug, Clone, PartialEq)]
pub struct ConjuntoArmado {
    /// Papel do conjunto na peça.
    pub papel: PapelArmado,
    /// `true` se o conjunto é da segunda direção da malha.
    pub segunda_direcao: bool,
    /// Dados do conjunto, com a origem já na primeira barra.
    pub novo: NovoConjunto,
}

/// Resumo de uma direção da malha, com o papel da face a que ela pertence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResumoArmado {
    /// Papel da face da malha.
    pub papel: PapelArmado,
    /// Resumo da direção (`resumo.segunda_direcao` diz a direção).
    pub resumo: malha::ResumoDirecao,
}

/// Resultado de uma peça: os conjuntos na ordem de saída e um resumo por direção de malha.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PecaArmada {
    /// Conjuntos, na ordem de saída do protótipo.
    pub conjuntos: Vec<ConjuntoArmado>,
    /// Resumo de cada direção de malha, na mesma ordem.
    pub resumos: Vec<ResumoArmado>,
}

/// Laje: contorno e aberturas no plano (cm) e a espessura (cm). `Ponto2` não tem `PartialEq`, então
/// a laje também não tem.
#[derive(Debug, Clone)]
pub struct Laje {
    /// Contorno da laje, em cm, no plano da peça.
    pub contorno: Vec<Ponto2>,
    /// Aberturas, em cm, no mesmo plano.
    pub aberturas: Vec<Vec<Ponto2>>,
    /// Espessura da laje, em cm.
    pub espessura_cm: f64,
}

/// Pedido da armação da laje.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedidoLaje {
    /// Categoria do aço das barras.
    pub aco: Aco,
    /// Cobrimento, em cm.
    pub cobrimento_cm: f64,
    /// Ângulo da direção 1 (rad); `None` = lado mais comprido do contorno.
    pub angulo_rad: Option<f64>,
    /// Comprimento mínimo de barra, em cm.
    pub comprimento_minimo_cm: f64,
    /// Emendas alternadas nas direções com traspasse.
    pub emendas_alternadas: bool,
    /// Malha na face do contorno, se houver.
    pub face_do_contorno: Option<MalhaDeFace>,
    /// Malha na face oposta, se houver.
    pub face_oposta: Option<MalhaDeFace>,
}

/// Uma face de malha da laje, da sapata ou do muro: as direções e as dobras.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MalhaDeFace {
    /// Primeira direção.
    pub direcao_1: DirecaoMalha,
    /// Segunda direção, se houver.
    pub direcao_2: Option<DirecaoMalha>,
    /// `true` se a segunda direção é a camada externa.
    pub externa_e_a_2: bool,
    /// Dobra nas pontas que encostam na borda do contorno.
    pub dobra_na_borda: bool,
    /// Dobra nas pontas que encostam numa abertura (ignorada na sapata isolada, que não tem abertura).
    pub dobra_na_abertura: bool,
    /// Perna das dobras, em cm; `None` = até o cobrimento da outra face.
    pub perna_cm: Option<f64>,
}

/// Sapata isolada: lados do bloco, altura do bloco e do pescoço, e o topo (cm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sapata {
    /// Lado do bloco em X, em cm.
    pub largura_x_cm: f64,
    /// Lado do bloco em Y, em cm.
    pub largura_y_cm: f64,
    /// Altura do bloco, em cm.
    pub altura_bloco_cm: f64,
    /// Altura do pescoço (tronco de pirâmide), em cm.
    pub altura_pescoco_cm: f64,
    /// Lado do topo em X, em cm.
    pub topo_x_cm: f64,
    /// Lado do topo em Y, em cm.
    pub topo_y_cm: f64,
}

/// Barras de uma fileira (ou de cada lado da pele) do pilar: bitola e número por lado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarrasDoPilar {
    /// Bitola das barras.
    pub bitola: Bitola,
    /// Número de barras (na pele, por lado).
    pub n: u32,
}

/// Pilar sobre a sapata: seção, posição e armação, e o pé e a espera dos arranques.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PilarSobreASapata {
    /// Largura da seção (eixo A), em cm.
    pub largura_cm: f64,
    /// Altura da seção (eixo B), em cm.
    pub altura_cm: f64,
    /// Centro da seção em X, em cm (no plano da sapata).
    pub centro_x_cm: f64,
    /// Centro da seção em Y, em cm (no plano da sapata).
    pub centro_y_cm: f64,
    /// Ângulo do eixo A do pilar em relação a X, em radianos.
    pub angulo_rad: f64,
    /// Cobrimento do pilar, em cm (vale dentro da projeção do pilar).
    pub cobrimento_cm: f64,
    /// Bitola do estribo do pilar.
    pub estribo: Bitola,
    /// Categoria do aço do estribo.
    pub aco_estribo: Aco,
    /// Fileira inferior (`B−`), se houver.
    pub inferior: Option<BarrasDoPilar>,
    /// Fileira superior (`B+`), se houver.
    pub superior: Option<BarrasDoPilar>,
    /// Pele (por lado), se houver; exige as duas fileiras.
    pub pele: Option<BarrasDoPilar>,
    /// Cota externa do pé do arranque, em cm.
    pub pe_cm: f64,
    /// Espera do arranque acima do topo da sapata, em cm.
    pub espera_cm: f64,
    /// Número de estribos do arranque, dentro da sapata.
    pub estribos: u32,
}

/// Pedido da sapata isolada.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedidoSapata {
    /// Categoria do aço das barras.
    pub aco: Aco,
    /// Cobrimento, em cm.
    pub cobrimento_cm: f64,
    /// Malha inferior (as duas direções, sem traspasse).
    pub malha: MalhaDeFace,
    /// Pilar com os arranques, se houver.
    pub pilar: Option<PilarSobreASapata>,
}

/// Face de uma parede: vertical (pela face) e horizontais (por dentro), com o pé da vertical.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceDaParede {
    /// Bitola da vertical.
    pub vertical: Bitola,
    /// Espaçamento máximo das verticais, em cm.
    pub espacamento_vertical_cm: f64,
    /// Bitola das horizontais.
    pub horizontal: Bitola,
    /// Regra de distribuição das horizontais.
    pub regra_horizontal: RegraDistribuicao,
    /// Traspasse das horizontais, em cm (`None` = não emenda).
    pub traspasse_horizontal_cm: Option<f64>,
    /// Cota externa do pé da vertical, em cm (`None` = vertical reta).
    pub pe_cm: Option<f64>,
}

/// Parede reta de seção trapezoidal simétrica: comprimento, altura e espessuras na base e no topo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parede {
    /// Comprimento ao longo de L, em cm.
    pub comprimento_cm: f64,
    /// Altura, em cm.
    pub altura_cm: f64,
    /// Espessura na base, em cm.
    pub espessura_base_cm: f64,
    /// Espessura no topo, em cm.
    pub espessura_topo_cm: f64,
}

/// Pedido da parede.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedidoParede {
    /// Categoria do aço das barras.
    pub aco: Aco,
    /// Cobrimento, em cm.
    pub cobrimento_cm: f64,
    /// Comprimento mínimo de barra, em cm.
    pub comprimento_minimo_cm: f64,
    /// Emendas alternadas nas horizontais com traspasse.
    pub emendas_alternadas: bool,
    /// Face `T+`, se armada.
    pub face_mais: Option<FaceDaParede>,
    /// Face `T−`, se armada.
    pub face_menos: Option<FaceDaParede>,
}

/// Pés das verticais da parede, dados por quem chama (o muro, pela sapata): a cota `z` do eixo do pé
/// (abaixo da base da parede) de cada face, e o limite `|T|` da ponta.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeDaParede {
    /// Cota `z` do eixo do pé da face `T+`, em cm.
    pub z_mais_cm: Option<f64>,
    /// Cota `z` do eixo do pé da face `T−`, em cm.
    pub z_menos_cm: Option<f64>,
    /// Limite de `|T|` da ponta do pé, em cm (`None` = sem limite).
    pub t_max_cm: Option<f64>,
}

/// Muro de arrimo: a parede e a sapata (largura e espessura, em cm), centrada sob a parede.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Muro {
    /// A parede.
    pub parede: Parede,
    /// Largura da sapata na direção T (transversal à parede), em cm.
    pub largura_sapata_cm: f64,
    /// Espessura da sapata, em cm.
    pub espessura_sapata_cm: f64,
}

/// Pedido do muro.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedidoMuro {
    /// Categoria do aço das barras.
    pub aco: Aco,
    /// Cobrimento, em cm.
    pub cobrimento_cm: f64,
    /// Comprimento mínimo de barra, em cm.
    pub comprimento_minimo_cm: f64,
    /// Emendas alternadas.
    pub emendas_alternadas: bool,
    /// Face `T+` da parede (com pé), se armada.
    pub face_mais: Option<FaceDaParede>,
    /// Face `T−` da parede (com pé), se armada.
    pub face_menos: Option<FaceDaParede>,
    /// Malha superior da sapata, sem dobra, se houver.
    pub sapata_superior: Option<MalhaDeFace>,
    /// Malha inferior da sapata, sem dobra, se houver.
    pub sapata_inferior: Option<MalhaDeFace>,
}

// ---------------------------------------------------------------- utilitários de vetor e pose

fn v3(x: f64, y: f64, z: f64) -> Vetor3 {
    Vetor3::novo(x, y, z)
}

fn de_arranjo(a: [f64; 3]) -> Vetor3 {
    let [x, y, z] = a;
    v3(x, y, z)
}

fn arranjo(v: Vetor3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn soma(a: Vetor3, b: Vetor3) -> Vetor3 {
    v3(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn escala(k: f64, a: Vetor3) -> Vetor3 {
    v3(k * a.x, k * a.y, k * a.z)
}

fn neg(a: Vetor3) -> Vetor3 {
    escala(-1.0, a)
}

/// Ponto local (cm) levado ao 3D (m) pela pose.
fn mundo_pt(pose: &PoseDaPeca, p: Vetor3) -> Vetor3 {
    let e1 = de_arranjo(pose.e1);
    let e2 = de_arranjo(pose.e2);
    let e3 = e1.vetorial(e2);
    let o = de_arranjo(pose.origem_m);
    let local = soma(soma(escala(p.x, e1), escala(p.y, e2)), escala(p.z, e3));
    soma(o, escala(0.01, local))
}

/// Direção local levada ao 3D pela pose (sem escala).
fn mundo_dir(pose: &PoseDaPeca, v: Vetor3) -> Vetor3 {
    let e1 = de_arranjo(pose.e1);
    let e2 = de_arranjo(pose.e2);
    let e3 = e1.vetorial(e2);
    soma(soma(escala(v.x, e1), escala(v.y, e2)), escala(v.z, e3))
}

/// Pose com eixos e origem finitos, `e1` e `e2` unitários a menos de `tol::HV` e perpendiculares.
fn pose_valida(pose: &PoseDaPeca) -> bool {
    let finitos = pose
        .origem_m
        .iter()
        .chain(pose.e1.iter())
        .chain(pose.e2.iter())
        .all(|v| v.is_finite());
    let e1 = de_arranjo(pose.e1);
    let e2 = de_arranjo(pose.e2);
    finitos
        && (e1.comprimento() - 1.0).abs() <= tol::HV
        && (e2.comprimento() - 1.0).abs() <= tol::HV
        && e1.escalar(e2).abs() <= tol::HV
}

fn cruz2(p: (f64, f64), q: (f64, f64)) -> f64 {
    p.0 * q.1 - p.1 * q.0
}

fn dist2(p: (f64, f64), q: (f64, f64)) -> f64 {
    (p.0 - q.0).hypot(p.1 - q.1)
}

/// Distância do canto `k` ao arco de centro `cc` e raio `r` que vai de `tf` (tangência no pé) a `ts`
/// (tangência na haste). Pontos 2D `(t, z)`; o arco tem menos de 180°.
fn folga_canto(k: (f64, f64), tf: (f64, f64), ts: (f64, f64), cc: (f64, f64), r: f64) -> f64 {
    let a = (tf.0 - cc.0, tf.1 - cc.1);
    let b = (ts.0 - cc.0, ts.1 - cc.1);
    let kk = (k.0 - cc.0, k.1 - cc.1);
    let s = cruz2(a, b);
    if cruz2(a, kk) * s >= 0.0 && cruz2(kk, b) * s >= 0.0 {
        return (kk.0.hypot(kk.1) - r).abs();
    }
    dist2(k, tf).min(dist2(k, ts))
}

/// Raio do eixo de uma barra longitudinal (uso barra, aço do pedido).
fn raio_barra(bitola: Bitola, aco: Aco) -> Result<f64, ErroPecaMalha> {
    formato::raio_eixo_cm(bitola, aco, UsoDobra::Barra).map_err(ErroPecaMalha::Formato)
}

/// Número de intervalos para cobrir `dist` com passo máximo `s` (pelo menos um); `MuitasBarras` se
/// a conta passa do teto de um conjunto.
fn intervalos(dist: f64, s: f64) -> Result<u32, ErroPecaMalha> {
    let v = (dist / s - FOLGA).ceil().max(1.0);
    if !v.is_finite() || v > f64::from(MAX_BARRAS_CONJUNTO) {
        return Err(ErroPecaMalha::MuitasBarras);
    }
    Ok(v as u32)
}

// ---------------------------------------------------------------- conjuntos de barra

/// Conjunto ainda no referencial local da peça; `leva` o põe no 3D.
struct Esboco {
    papel: PapelArmado,
    bitola: Bitola,
    aco: Aco,
    uso: UsoDobra,
    receita: Receita,
    origem: Vetor3,
    x: Vetor3,
    y: Vetor3,
    passo: f64,
    n: u32,
    cobr: f64,
}

/// Leva o conjunto do local (cm) ao 3D (m): origem pela pose, eixos pela pose, passo zero com uma
/// barra só, e a origem já na primeira barra (`inicio_cm = 0`).
fn leva(e: Esboco, pose: &PoseDaPeca) -> ConjuntoArmado {
    ConjuntoArmado {
        papel: e.papel,
        segunda_direcao: false,
        novo: NovoConjunto {
            aco: e.aco,
            bitola: e.bitola,
            uso: e.uso,
            receita: e.receita,
            origem_m: arranjo(mundo_pt(pose, e.origem)),
            eixo_x: arranjo(mundo_dir(pose, e.x)),
            eixo_y: arranjo(mundo_dir(pose, e.y)),
            distribuicao: Distribuicao {
                inicio_cm: 0.0,
                passo_cm: if e.n > 1 { e.passo } else { 0.0 },
                n: e.n,
            },
            cobrimento_cm: e.cobr,
        },
    }
}

/// Receita de uma barra com as cotas e os desvios dados; recusa (`Formato`) a receita que o motor
/// de formatos não comporta, com o raio e o diâmetro da barra.
fn receita_barra(
    cotas: Vec<f64>,
    desvios: Vec<f64>,
    bitola: Bitola,
    aco: Aco,
) -> Result<Receita, ErroPecaMalha> {
    let receita = Receita {
        cotas_cm: cotas,
        desvios_rad: desvios,
        gancho_inicio: None,
        gancho_fim: None,
    };
    let raio = raio_barra(bitola, aco)?;
    formato::eixo_plano(&receita, raio, bitola.diametro_cm()).map_err(ErroPecaMalha::Formato)?;
    Ok(receita)
}

fn de_estribo(erro: ErroPeca) -> ErroPecaMalha {
    match erro {
        ErroPeca::Formato(f) => ErroPecaMalha::Formato(f),
        _ => ErroPecaMalha::EstriboPequeno,
    }
}

// ---------------------------------------------------------------- malha (uma face)

/// Dados de uma malha que valem para as faces de uma mesma peça.
#[derive(Debug, Clone)]
struct Base {
    contorno: Vec<Ponto2>,
    aberturas: Vec<Vec<Ponto2>>,
    aco: Aco,
    cobrimento_cm: f64,
    espessura_cm: f64,
    angulo_rad: Option<f64>,
    comprimento_minimo_cm: f64,
    emendas_alternadas: bool,
}

/// Soma dos diâmetros das direções da face (cm).
fn soma_dirs(face: &MalhaDeFace) -> f64 {
    face.direcao_1.bitola.diametro_cm() + face.direcao_2.map_or(0.0, |d| d.bitola.diametro_cm())
}

/// Uma face de malha: uma chamada de [`malha::armar`]. Os conjuntos e os resumos saem com o papel
/// da face; o cobrimento de cada conjunto é o do pedido da face, que quem chama pode trocar.
fn malha_da_face(
    base: &Base,
    face: &MalhaDeFace,
    faces: FacesDaMalha,
    plano: &PlanoMalha,
    papel: PapelArmado,
    saida: &mut PecaArmada,
) -> Result<(), ErroPecaMalha> {
    let pedido = PedidoMalha {
        contorno: base.contorno.clone(),
        aberturas: base.aberturas.clone(),
        aco: base.aco,
        cobrimento_cm: base.cobrimento_cm,
        espessura_cm: base.espessura_cm,
        faces,
        angulo_rad: base.angulo_rad,
        direcao_1: face.direcao_1,
        direcao_2: face.direcao_2,
        externa_e_a_2: face.externa_e_a_2,
        dobra_na_borda: face.dobra_na_borda,
        dobra_na_abertura: face.dobra_na_abertura,
        perna_cm: face.perna_cm,
        comprimento_minimo_cm: base.comprimento_minimo_cm,
        emendas_alternadas: base.emendas_alternadas,
    };
    let armada = malha::armar(&pedido, plano).map_err(ErroPecaMalha::Malha)?;
    for c in armada.conjuntos {
        saida.conjuntos.push(ConjuntoArmado {
            papel,
            segunda_direcao: c.segunda_direcao,
            novo: c.novo,
        });
    }
    for r in armada.resumos {
        saida.resumos.push(ResumoArmado { papel, resumo: r });
    }
    Ok(())
}

/// Confere a perna digitada: a ponta da perna de cada direção fica a pelo menos `c` da outra face
/// (fora + perna <= esp − c). Sem dobra ou sem perna digitada, não confere nada.
fn confere_perna(face: &MalhaDeFace, esp: f64, c: f64) -> Result<(), ErroPecaMalha> {
    let Some(perna) = face.perna_cm else {
        return Ok(());
    };
    if !(face.dobra_na_borda || face.dobra_na_abertura) {
        return Ok(());
    }
    let d1 = face.direcao_1.bitola.diametro_cm();
    let (fora_1, fora_2) = match face.direcao_2 {
        None => (c, None),
        Some(d2) if face.externa_e_a_2 => (c + d2.bitola.diametro_cm(), Some(c)),
        Some(_) => (c, Some(c + d1)),
    };
    let limite = esp - c + TOL_MALHA;
    if fora_1 + perna > limite {
        return Err(ErroPecaMalha::PernaNaoCabe);
    }
    if let Some(f2) = fora_2
        && f2 + perna > limite
    {
        return Err(ErroPecaMalha::PernaNaoCabe);
    }
    Ok(())
}

/// Uma placa (laje ou a sapata do muro): as duas faces, com a conferência de espessura e de perna
/// antes de qualquer malha, como em `armar_laje`.
fn placa(
    base: &Base,
    fc: Option<MalhaDeFace>,
    fo: Option<MalhaDeFace>,
    plano: &PlanoMalha,
    papeis: (PapelArmado, PapelArmado),
) -> Result<PecaArmada, ErroPecaMalha> {
    let (c, esp) = (base.cobrimento_cm, base.espessura_cm);
    if fc.is_none() && fo.is_none() {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    if !(c > 0.0 && esp > 0.0) {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    let soma = fc.as_ref().map_or(0.0, soma_dirs) + fo.as_ref().map_or(0.0, soma_dirs);
    if esp < 2.0 * c + soma - TOL_MALHA {
        return Err(ErroPecaMalha::EspessuraInsuficiente);
    }
    if let Some(f) = fc.as_ref() {
        confere_perna(f, esp, c)?;
    }
    if let Some(f) = fo.as_ref() {
        confere_perna(f, esp, c)?;
    }
    let mut saida = PecaArmada::default();
    if let Some(f) = fc {
        malha_da_face(
            base,
            &f,
            FacesDaMalha::Contorno,
            plano,
            papeis.0,
            &mut saida,
        )?;
    }
    if let Some(f) = fo {
        malha_da_face(base, &f, FacesDaMalha::Oposta, plano, papeis.1, &mut saida)?;
    }
    Ok(saida)
}

// ---------------------------------------------------------------- validação comum

fn finito(v: f64) -> bool {
    v.is_finite()
}

fn pontos_finitos(pontos: &[Ponto2]) -> bool {
    pontos.iter().all(|p| p.x.is_finite() && p.y.is_finite())
}

fn traspasse_ok(t: Option<f64>) -> bool {
    t.is_none_or(|v| v.is_finite() && v > 0.0)
}

fn regra_finita(r: RegraDistribuicao) -> bool {
    match r {
        RegraDistribuicao::Espacamento(s) => s.is_finite(),
        RegraDistribuicao::Quantidade(_) => true,
    }
}

/// Números da face finitos, traspasses e pernas dados positivos.
fn face_valida(face: &MalhaDeFace) -> Result<(), ErroPecaMalha> {
    let mut ok = regra_finita(face.direcao_1.regra) && traspasse_ok(face.direcao_1.traspasse_cm);
    if let Some(d2) = face.direcao_2 {
        ok = ok && regra_finita(d2.regra) && traspasse_ok(d2.traspasse_cm);
    }
    ok = ok && face.perna_cm.is_none_or(|p| p.is_finite() && p > 0.0);
    if ok {
        Ok(())
    } else {
        Err(ErroPecaMalha::ValorInvalido)
    }
}

// ---------------------------------------------------------------- LAJE

/// Armação padrão de laje: malha na face do contorno e/ou na face oposta, cada face com as suas
/// direções e dobras. Devolve os conjuntos (face do contorno, depois a oposta) e os resumos.
///
/// # Errors
/// `ValorInvalido` para números não finitos, sem face armada ou com perna/traspasse não positivo;
/// `EspessuraInsuficiente` quando as camadas das duas faces não cabem (folga de `tol::COMPRIMENTO`,
/// a mesma da parede); `PernaNaoCabe` pela conferência da perna digitada; `Malha` pelos erros da
/// armadura de área. Plano (`u`, `v`) inválido (não unitário ou não perpendicular) sai como
/// `Malha(ValorInvalido)`, e não como `ValorInvalido` direto: o plano é conferido pela malha.
pub fn armar_laje(
    laje: &Laje,
    pedido: &PedidoLaje,
    plano: &PlanoMalha,
) -> Result<PecaArmada, ErroPecaMalha> {
    let finitos = finito(laje.espessura_cm)
        && finito(pedido.cobrimento_cm)
        && finito(pedido.comprimento_minimo_cm)
        && pedido.angulo_rad.is_none_or(finito)
        && pontos_finitos(&laje.contorno)
        && laje.aberturas.iter().all(|a| pontos_finitos(a));
    if !finitos {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    for f in pedido
        .face_do_contorno
        .iter()
        .chain(pedido.face_oposta.iter())
    {
        face_valida(f)?;
    }
    let base = Base {
        contorno: laje.contorno.clone(),
        aberturas: laje.aberturas.clone(),
        aco: pedido.aco,
        cobrimento_cm: pedido.cobrimento_cm,
        espessura_cm: laje.espessura_cm,
        angulo_rad: pedido.angulo_rad,
        comprimento_minimo_cm: pedido.comprimento_minimo_cm,
        emendas_alternadas: pedido.emendas_alternadas,
    };
    placa(
        &base,
        pedido.face_do_contorno,
        pedido.face_oposta,
        plano,
        (PapelArmado::LajeContorno, PapelArmado::LajeOposta),
    )
}

// ---------------------------------------------------------------- SAPATA

/// Fileira de barras do pilar no plano da seção (cm), com o lado para dentro e para fora.
struct Fileira {
    papel: PapelArmado,
    bitola: Bitola,
    d: f64,
    n: u32,
    pts: Vec<(f64, f64)>,
    dentro: (f64, f64),
    fora: (f64, f64),
    passo: f64,
}

/// Posições das barras longitudinais do pilar: a fileira inferior, a superior e os dois lados da
/// pele, pelas mesmas regras da Parte 6A (`posicoes_pilar` do protótipo).
fn fileiras(pil: &PilarSobreASapata) -> Result<Vec<Fileira>, ErroPecaMalha> {
    let (a, b, cp) = (pil.largura_cm, pil.altura_cm, pil.cobrimento_cm);
    let f = cp + pil.estribo.diametro_cm();
    let mut g = Vec::new();
    let fileiras_do_pilar = [
        (PapelArmado::ArranqueInferior, pil.inferior, -1.0),
        (PapelArmado::ArranqueSuperior, pil.superior, 1.0),
    ];
    for (papel, barras, sg) in fileiras_do_pilar {
        let Some(bp) = barras else {
            continue;
        };
        let (n, bitola) = (bp.n, bp.bitola);
        let d = bitola.diametro_cm();
        if n < 1 {
            return Err(ErroPecaMalha::ValorInvalido);
        }
        if n > MAX_BARRAS_CONJUNTO {
            return Err(ErroPecaMalha::MuitasBarras);
        }
        if a - 2.0 * f - d < -FOLGA || b - 2.0 * f - d < -FOLGA {
            return Err(ErroPecaMalha::NaoCabe);
        }
        let lo = -a / 2.0 + f + d / 2.0;
        let hi = a / 2.0 - f - d / 2.0;
        let passo = if n > 1 {
            (hi - lo) / (f64::from(n) - 1.0)
        } else {
            0.0
        };
        if n > 1 && passo < d - FOLGA {
            return Err(ErroPecaMalha::NaoCabe);
        }
        let brow = sg * (b / 2.0 - f - d / 2.0);
        let inicio = if n > 1 { lo } else { 0.0 };
        let mut xs: Vec<f64> = (0..n).map(|i| inicio + f64::from(i) * passo).collect();
        if sg > 0.0 {
            xs.reverse();
        }
        g.push(Fileira {
            papel,
            bitola,
            d,
            n,
            pts: xs.into_iter().map(|x| (x, brow)).collect(),
            dentro: (0.0, -sg),
            fora: (0.0, sg),
            passo,
        });
    }
    if let Some(pe) = pil.pele {
        let (Some(inf), Some(sup)) = (pil.inferior, pil.superior) else {
            return Err(ErroPecaMalha::ValorInvalido);
        };
        let (n, bitola) = (pe.n, pe.bitola);
        let d = bitola.diametro_cm();
        if n < 1 {
            return Err(ErroPecaMalha::ValorInvalido);
        }
        if n > MAX_BARRAS_CONJUNTO {
            return Err(ErroPecaMalha::MuitasBarras);
        }
        let di = inf.bitola.diametro_cm();
        let ds = sup.bitola.diametro_cm();
        let b_inf = -(b / 2.0 - f - di / 2.0);
        let b_sup = b / 2.0 - f - ds / 2.0;
        let passo = (b_sup - b_inf) / (f64::from(n) + 1.0);
        if passo < d.max((d + di.max(ds)) / 2.0) - FOLGA {
            return Err(ErroPecaMalha::NaoCabe);
        }
        let bs: Vec<f64> = (0..n)
            .map(|i| b_inf + (f64::from(i) + 1.0) * passo)
            .collect();
        let lados = [
            (PapelArmado::ArranquePeleAMenos, -1.0),
            (PapelArmado::ArranquePeleAMais, 1.0),
        ];
        for (papel, sg) in lados {
            let mut ordem = bs.clone();
            if sg < 0.0 {
                ordem.reverse();
            }
            g.push(Fileira {
                papel,
                bitola,
                d,
                n,
                pts: ordem
                    .iter()
                    .map(|y| (sg * (a / 2.0 - f - d / 2.0), *y))
                    .collect(),
                dentro: (-sg, 0.0),
                fora: (sg, 0.0),
                passo,
            });
        }
    }
    Ok(g)
}

/// As hastes dos arranques não podem ficar a menos de (Ø1 + Ø2)/2 de barra do pilar nem de outra haste.
fn hastes_livres(grupos: &[Fileira]) -> Result<(), ErroPecaMalha> {
    let barras: Vec<((f64, f64), f64)> = grupos
        .iter()
        .flat_map(|g| g.pts.iter().map(move |p| (*p, g.d)))
        .collect();
    let hastes: Vec<((f64, f64), f64)> = grupos
        .iter()
        .flat_map(|g| {
            g.pts
                .iter()
                .map(move |p| ((p.0 + g.dentro.0 * g.d, p.1 + g.dentro.1 * g.d), g.d))
        })
        .collect();
    for (i, (p, d)) in hastes.iter().enumerate() {
        for (q, dq) in &barras {
            if dist2(*p, *q) < (*d + *dq) / 2.0 - FOLGA {
                return Err(ErroPecaMalha::NaoCabe);
            }
        }
        for (j, (q, dq)) in hastes.iter().enumerate() {
            if j > i && dist2(*p, *q) < (*d + *dq) / 2.0 - FOLGA {
                return Err(ErroPecaMalha::NaoCabe);
            }
        }
    }
    Ok(())
}

/// Armação de uma sapata isolada: a malha inferior no bloco, os arranques do pilar (um conjunto por
/// fileira e por lado de pele) e os estribos do arranque.
///
/// # Errors
/// `ValorInvalido` para números não finitos, geometria fora da faixa, uma direção só de malha ou
/// traspasse na malha inferior (a malha isolada não tem emenda; a dobra na borda é aceita);
/// `PilarForaDoTopo` quando o pilar não cabe no topo da sapata; `PeForaDaSapata`; `NaoCabe` para as
/// barras, as hastes e os estribos; `EstriboPequeno`; `Formato` para a dobra de um arranque; `Malha`
/// pela malha inferior.
pub fn armar_sapata(
    sapata: &Sapata,
    pedido: &PedidoSapata,
    pose: &PoseDaPeca,
) -> Result<PecaArmada, ErroPecaMalha> {
    validar_sapata(sapata, pedido, pose)?;
    let (lx, ly) = (sapata.largura_x_cm, sapata.largura_y_cm);
    let (hb, hp) = (sapata.altura_bloco_cm, sapata.altura_pescoco_cm);
    let (tx, ty) = (sapata.topo_x_cm, sapata.topo_y_cm);
    let c = pedido.cobrimento_cm;
    if !(c > 0.0
        && lx > 0.0
        && ly > 0.0
        && hb > 0.0
        && hp >= 0.0
        && tx > 0.0
        && tx <= lx + FOLGA
        && ty > 0.0
        && ty <= ly + FOLGA)
    {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    let m = pedido.malha;
    let Some(dir2) = m.direcao_2 else {
        return Err(ErroPecaMalha::ValorInvalido);
    };
    let h_total = hb + hp;
    let contorno = vec![
        Ponto2::novo(-lx / 2.0, -ly / 2.0),
        Ponto2::novo(lx / 2.0, -ly / 2.0),
        Ponto2::novo(lx / 2.0, ly / 2.0),
        Ponto2::novo(-lx / 2.0, ly / 2.0),
    ];
    let base = Base {
        contorno,
        aberturas: Vec::new(),
        aco: pedido.aco,
        cobrimento_cm: c,
        espessura_cm: hb,
        angulo_rad: Some(0.0),
        comprimento_minimo_cm: 0.0,
        emendas_alternadas: true,
    };
    let plano = PlanoMalha {
        origem_m: pose.origem_m,
        u: pose.e1,
        v: pose.e2,
        fundo_segue_uxv: true,
    };
    // na sapata isolada não há abertura: a dobra na abertura é ignorada
    let face = MalhaDeFace {
        dobra_na_abertura: false,
        ..m
    };
    confere_perna(&face, hb, c)?;
    let mut saida = PecaArmada::default();
    malha_da_face(
        &base,
        &face,
        FacesDaMalha::Contorno,
        &plano,
        PapelArmado::SapataMalha,
        &mut saida,
    )?;
    let Some(pil) = pedido.pilar else {
        return Ok(saida);
    };
    let d1 = m.direcao_1.bitola.diametro_cm();
    let d2 = dir2.bitola.diametro_cm();
    let (a, b, cp, dt) = (
        pil.largura_cm,
        pil.altura_cm,
        pil.cobrimento_cm,
        pil.estribo.diametro_cm(),
    );
    let (pe, espera, n_est) = (pil.pe_cm, pil.espera_cm, pil.estribos);
    if !(a > 0.0
        && b > 0.0
        && cp > 0.0
        && dt > 0.0
        && pe > 0.0
        && espera >= 0.0
        && n_est <= MAX_BARRAS_CONJUNTO)
    {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    let (ca, sa) = (pil.angulo_rad.cos(), pil.angulo_rad.sin());
    let eixo_a = v3(ca, sa, 0.0);
    let eixo_b = v3(-sa, ca, 0.0);
    let eixo_z = v3(0.0, 0.0, 1.0);
    let o = v3(pil.centro_x_cm, pil.centro_y_cm, 0.0);
    // o pilar cabe no topo da sapata
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            let p = soma(
                o,
                soma(escala(sx * a / 2.0, eixo_a), escala(sy * b / 2.0, eixo_b)),
            );
            if p.x.abs() > tx / 2.0 + FOLGA || p.y.abs() > ty / 2.0 + FOLGA {
                return Err(ErroPecaMalha::PilarForaDoTopo);
            }
        }
    }
    let grupos = fileiras(&pil)?;
    if grupos.is_empty() {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    hastes_livres(&grupos)?;
    let mut dmax_bitola = None;
    let mut dmax = 0.0;
    for g in &grupos {
        if g.d > dmax {
            dmax = g.d;
            dmax_bitola = Some(g.bitola);
        }
    }
    let Some(dmax_bitola) = dmax_bitola else {
        return Err(ErroPecaMalha::ValorInvalido);
    };
    // margem da ponta do pé à face lateral do bloco: o cobrimento, ou a dobra da malha
    let marg = if m.dobra_na_borda {
        c + (d1 + raio_barra(m.direcao_1.bitola, pedido.aco)?)
            .max(d2 + raio_barra(dir2.bitola, pedido.aco)?)
    } else {
        c
    };
    for g in &grupos {
        let d = g.d;
        let zp = c + d1 + d2 + d / 2.0;
        if zp + d / 2.0 > hb - c + FOLGA {
            return Err(ErroPecaMalha::NaoCabe);
        }
        // a dobra inteira fica dentro do bloco
        let rd = raio_barra(g.bitola, pedido.aco)?;
        if zp + rd > hb + FOLGA {
            return Err(ErroPecaMalha::NaoCabe);
        }
        let fo = soma(escala(g.fora.0, eixo_a), escala(g.fora.1, eixo_b));
        let de = soma(escala(g.dentro.0, eixo_a), escala(g.dentro.1, eixo_b));
        let ex = neg(fo);
        let ey = eixo_z;
        let w = ex.vetorial(ey);
        let Some(&(p0x, p0y)) = g.pts.first() else {
            return Err(ErroPecaMalha::ValorInvalido);
        };
        let haste = soma(
            soma(o, soma(escala(p0x, eixo_a), escala(p0y, eixo_b))),
            soma(escala(d, de), escala(zp, eixo_z)),
        );
        let ponta = soma(haste, escala(pe - d / 2.0, fo));
        let ultimo = f64::from(g.n.saturating_sub(1));
        for k in [0.0, ultimo] {
            for lado in [-d / 2.0, d / 2.0] {
                let q = soma(ponta, escala(k * g.passo + lado, w));
                if q.x.abs() > lx / 2.0 - marg + FOLGA || q.y.abs() > ly / 2.0 - marg + FOLGA {
                    return Err(ErroPecaMalha::PeForaDaSapata);
                }
            }
        }
        let alt = h_total + espera - (zp - d / 2.0);
        let receita = receita_barra(vec![pe, alt], vec![FRAC_PI_2], g.bitola, pedido.aco)?;
        saida.conjuntos.push(leva(
            Esboco {
                papel: g.papel,
                bitola: g.bitola,
                aco: pedido.aco,
                uso: UsoDobra::Barra,
                receita,
                origem: ponta,
                x: ex,
                y: ey,
                passo: g.passo,
                n: g.n,
                cobr: c,
            },
            pose,
        ));
    }
    if n_est > 0 {
        let ae = a - 2.0 * cp;
        let be = b - 2.0 * cp;
        let receita =
            peca::receita_do_estribo(ae, be, pil.estribo, pil.aco_estribo).map_err(de_estribo)?;
        let za = c + d1 + d2 + dmax + raio_barra(dmax_bitola, pedido.aco)? + dt / 2.0;
        let zb = h_total - c - dt / 2.0;
        let n_f = f64::from(n_est);
        if zb - za < (n_f - 1.0) * dt - FOLGA || zb < za - FOLGA {
            return Err(ErroPecaMalha::NaoCabe);
        }
        let (z0, passo) = if n_est == 1 {
            ((za + zb) / 2.0, 0.0)
        } else {
            (za, (zb - za) / (n_f - 1.0))
        };
        let orig = soma(
            soma(o, escala(-a / 2.0 + cp, eixo_a)),
            soma(escala(-b / 2.0 + cp + dt / 2.0, eixo_b), escala(z0, eixo_z)),
        );
        saida.conjuntos.push(leva(
            Esboco {
                papel: PapelArmado::ArranqueEstribo,
                bitola: pil.estribo,
                aco: pil.aco_estribo,
                uso: UsoDobra::Estribo,
                receita,
                origem: orig,
                x: eixo_a,
                y: eixo_b,
                passo,
                n: n_est,
                cobr: cp,
            },
            pose,
        ));
    }
    Ok(saida)
}

fn validar_sapata(
    sapata: &Sapata,
    pedido: &PedidoSapata,
    pose: &PoseDaPeca,
) -> Result<(), ErroPecaMalha> {
    let finitos = [
        sapata.largura_x_cm,
        sapata.largura_y_cm,
        sapata.altura_bloco_cm,
        sapata.altura_pescoco_cm,
        sapata.topo_x_cm,
        sapata.topo_y_cm,
        pedido.cobrimento_cm,
    ]
    .iter()
    .all(|v| v.is_finite());
    if !finitos || !pose_valida(pose) {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    face_valida(&pedido.malha)?;
    if pedido.malha.direcao_1.traspasse_cm.is_some()
        || pedido
            .malha
            .direcao_2
            .is_some_and(|d| d.traspasse_cm.is_some())
    {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    if let Some(pil) = pedido.pilar {
        let finitos_pilar = [
            pil.largura_cm,
            pil.altura_cm,
            pil.centro_x_cm,
            pil.centro_y_cm,
            pil.angulo_rad,
            pil.cobrimento_cm,
            pil.pe_cm,
            pil.espera_cm,
        ]
        .iter()
        .all(|v| v.is_finite());
        let barras_validas = [pil.inferior, pil.superior, pil.pele]
            .iter()
            .all(|b| b.is_none_or(|bp| bp.n >= 1));
        if !finitos_pilar || !barras_validas {
            return Err(ErroPecaMalha::ValorInvalido);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- PAREDE

/// Geometria da parede usada pelas faces: comprimento, altura, espessuras e a inclinação da face.
#[derive(Debug, Clone, Copy)]
struct GeoParede {
    c: f64,
    comp: f64,
    h: f64,
    eb: f64,
    et: f64,
    dl: f64,
    ln: f64,
    cos_a: f64,
}

/// Uma face da parede: a vertical (pela face, com o pé se houver) e as horizontais (por dentro).
fn face_da_parede(
    geo: &GeoParede,
    pedido: &PedidoParede,
    pose: &PoseDaPeca,
    pe: Option<&PeDaParede>,
    sg: f64,
    f: &FaceDaParede,
    saida: &mut PecaArmada,
) -> Result<(), ErroPecaMalha> {
    let (c, comp, h, eb, dl, ln, cos_a) =
        (geo.c, geo.comp, geo.h, geo.eb, geo.dl, geo.ln, geo.cos_a);
    let aco = pedido.aco;
    let dv = f.vertical.diametro_cm();
    let dh = f.horizontal.diametro_cm();
    let (papel_v, papel_h) = if sg > 0.0 {
        (
            PapelArmado::ParedeMaisVertical,
            PapelArmado::ParedeMaisHorizontal,
        )
    } else {
        (
            PapelArmado::ParedeMenosVertical,
            PapelArmado::ParedeMenosHorizontal,
        )
    };
    let u = v3(0.0, -sg * dl / ln, h / ln);
    let nrm = v3(0.0, -sg * h / ln, -dl / ln);
    let p_base = v3(0.0, sg * eb / 2.0, 0.0);
    let q0 = soma(p_base, escala(c + dv / 2.0, nrm));
    let meia = dv / 2.0 * dl.abs() / ln;
    let s_top = (h - c - meia - q0.z) / u.z;
    let dd = comp - 2.0 * c - dv;
    if dd < -FOLGA {
        return Err(ErroPecaMalha::NaoCabe);
    }
    let dd = dd.max(0.0);
    let k = if dd > FOLGA {
        intervalos(dd, f.espacamento_vertical_cm)?
    } else {
        0
    };
    let n = k + 1;
    if n > MAX_BARRAS_CONJUNTO {
        return Err(ErroPecaMalha::MuitasBarras);
    }
    let passo = if k > 0 { dd / f64::from(k) } else { 0.0 };
    let x0 = c + dv / 2.0;
    match f.pe_cm {
        None => {
            let s_bot = (c + meia - q0.z) / u.z;
            if s_top - s_bot < -FOLGA {
                return Err(ErroPecaMalha::NaoCabe);
            }
            let ex = u;
            let ey = v3(0.0, -u.z, u.y);
            let origem = soma(soma(q0, escala(s_bot, u)), v3(x0, 0.0, 0.0));
            let receita = receita_barra(vec![s_top - s_bot], Vec::new(), f.vertical, aco)?;
            saida.conjuntos.push(leva(
                Esboco {
                    papel: papel_v,
                    bitola: f.vertical,
                    aco,
                    uso: UsoDobra::Barra,
                    receita,
                    origem,
                    x: ex,
                    y: ey,
                    passo,
                    n,
                    cobr: c,
                },
                pose,
            ));
        }
        Some(pe_cm) => {
            let z_pe = match (sg > 0.0, pe) {
                (true, Some(p)) => p.z_mais_cm,
                (false, Some(p)) => p.z_menos_cm,
                (_, None) => None,
            };
            let Some(z_pe) = z_pe else {
                return Err(ErroPecaMalha::ValorInvalido);
            };
            if pe_cm <= 0.0 {
                return Err(ErroPecaMalha::ValorInvalido);
            }
            let s_c = (z_pe - q0.z) / u.z;
            let cc = soma(q0, escala(s_c, u));
            let fo = v3(0.0, sg, 0.0);
            let th = (dl / ln).clamp(-1.0, 1.0).acos();
            let r = raio_barra(f.vertical, aco)?;
            let aj = formato::ajuste_cota_cm(th, r, dv);
            let tg = r * (th / 2.0).tan();
            // a dobra inteira fica abaixo da base da parede
            if z_pe + tg * u.z > FOLGA {
                return Err(ErroPecaMalha::NaoCabe);
            }
            // a curva passa a c + Øv/2 do canto que a face faz com a base
            let tf = (sg * cc.y + tg, cc.z);
            let ts = (sg * cc.y + tg * sg * u.y, cc.z + tg * u.z);
            let centro = (tf.0, tf.1 + r);
            if folga_canto((eb / 2.0, 0.0), tf, ts, centro, r) < c + dv / 2.0 - FOLGA {
                return Err(ErroPecaMalha::NaoCabe);
            }
            let lado_pe = pe_cm - aj + tg;
            let cota_haste = (s_top - s_c) - tg + aj;
            let ponta = soma(cc, escala(lado_pe, fo));
            if let Some(tmax) = pe.and_then(|p| p.t_max_cm)
                && ponta.y.abs() > tmax + FOLGA
            {
                return Err(ErroPecaMalha::PeForaDaSapata);
            }
            let ex = neg(fo);
            let ey = v3(0.0, 0.0, 1.0);
            let xl = if sg > 0.0 { x0 + dd } else { x0 };
            let origem = soma(ponta, v3(xl, 0.0, 0.0));
            let receita = receita_barra(vec![pe_cm, cota_haste], vec![th], f.vertical, aco)?;
            saida.conjuntos.push(leva(
                Esboco {
                    papel: papel_v,
                    bitola: f.vertical,
                    aco,
                    uso: UsoDobra::Barra,
                    receita,
                    origem,
                    x: ex,
                    y: ey,
                    passo,
                    n,
                    cobr: c,
                },
                pose,
            ));
        }
    }
    // horizontais: malha de uma direção no plano da face, com cobrimento c + Øv
    let p = c + dv + dh / 2.0;
    let sen_a = dl / ln;
    let v0 = p * ((1.0 + sen_a) / cos_a - 1.0);
    let v1 = ln + p * (1.0 - (1.0 - sen_a) / cos_a);
    let contorno = vec![
        Ponto2::novo(0.0, v0),
        Ponto2::novo(comp, v0),
        Ponto2::novo(comp, v1),
        Ponto2::novo(0.0, v1),
    ];
    let plano = PlanoMalha {
        origem_m: arranjo(mundo_pt(pose, p_base)),
        u: arranjo(mundo_dir(pose, v3(1.0, 0.0, 0.0))),
        v: arranjo(mundo_dir(pose, u)),
        fundo_segue_uxv: sg > 0.0,
    };
    let base = Base {
        contorno,
        aberturas: Vec::new(),
        aco,
        cobrimento_cm: c + dv,
        espessura_cm: geo.et + dv,
        angulo_rad: Some(0.0),
        comprimento_minimo_cm: pedido.comprimento_minimo_cm,
        emendas_alternadas: pedido.emendas_alternadas,
    };
    let face_h = MalhaDeFace {
        direcao_1: DirecaoMalha {
            bitola: f.horizontal,
            regra: f.regra_horizontal,
            traspasse_cm: f.traspasse_horizontal_cm,
        },
        direcao_2: None,
        externa_e_a_2: false,
        dobra_na_borda: false,
        dobra_na_abertura: false,
        perna_cm: None,
    };
    let inicio = saida.conjuntos.len();
    malha_da_face(
        &base,
        &face_h,
        FacesDaMalha::Contorno,
        &plano,
        papel_h,
        saida,
    )?;
    for cj in saida.conjuntos.iter_mut().skip(inicio) {
        cj.novo.cobrimento_cm = c;
    }
    Ok(())
}

/// Parede reta de seção trapezoidal simétrica: verticais pela face (com pé, se a face tiver) e
/// horizontais por dentro, por `malha::armar` de uma direção. Na ordem do protótipo: face `T+`
/// (vertical, horizontais), depois `T−`.
///
/// # Errors
/// `ValorInvalido` para números não finitos, parede sem face, pé sem cota de pé ou sem `pe`;
/// `EspessuraInsuficiente` quando `min(et, eb)·cos(alfa)` não comporta as camadas (a seção mais fina
/// manda, também quando o topo é mais grosso que a base); `NaoCabe`, `PeForaDaSapata`, `MuitasBarras`,
/// `Formato` e `Malha` como em [`armar_sapata`].
///
/// Nota: com `PeDaParede` dado por fora do muro e face com mais de cerca de 36° de inclinação, a regra
/// do canto (pé contra a base) não vê a face inclinada, e o cobrimento pode cair cerca de 1 cm. Em
/// [`armar_muro`] isso não ocorre, porque o cobrimento do pé afasta a curva da base.
pub fn armar_parede(
    parede: &Parede,
    pedido: &PedidoParede,
    pose: &PoseDaPeca,
    pe: Option<&PeDaParede>,
) -> Result<PecaArmada, ErroPecaMalha> {
    validar_parede(parede, pedido, pose, pe)?;
    let c = pedido.cobrimento_cm;
    let (comp, h) = (parede.comprimento_cm, parede.altura_cm);
    let (eb, et) = (parede.espessura_base_cm, parede.espessura_topo_cm);
    if !(c > 0.0 && comp > 0.0 && h > 0.0 && eb > 0.0 && et > 0.0) {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    let faces = [(1.0, pedido.face_mais), (-1.0, pedido.face_menos)];
    if faces.iter().all(|(_, f)| f.is_none()) {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    let dl = (eb - et) / 2.0;
    let ln = dl.hypot(h);
    let cos_a = h / ln;
    let camadas: f64 = faces
        .iter()
        .filter_map(|(_, f)| f.as_ref())
        .map(|f| f.vertical.diametro_cm() + f.horizontal.diametro_cm())
        .sum();
    if et.min(eb) * cos_a < 2.0 * c + camadas - TOL_MALHA {
        return Err(ErroPecaMalha::EspessuraInsuficiente);
    }
    let geo = GeoParede {
        c,
        comp,
        h,
        eb,
        et,
        dl,
        ln,
        cos_a,
    };
    let mut saida = PecaArmada::default();
    for (sg, f) in faces {
        let Some(f) = f else {
            continue;
        };
        face_da_parede(&geo, pedido, pose, pe, sg, &f, &mut saida)?;
    }
    Ok(saida)
}

/// Números da face da parede finitos, espaçamento positivo, traspasse positivo e pé finito.
fn face_parede_valida(f: &FaceDaParede) -> Result<(), ErroPecaMalha> {
    let ok = f.espacamento_vertical_cm.is_finite()
        && f.espacamento_vertical_cm > 0.0
        && regra_finita(f.regra_horizontal)
        && traspasse_ok(f.traspasse_horizontal_cm)
        && f.pe_cm.is_none_or(finito);
    if ok {
        Ok(())
    } else {
        Err(ErroPecaMalha::ValorInvalido)
    }
}

fn validar_parede(
    parede: &Parede,
    pedido: &PedidoParede,
    pose: &PoseDaPeca,
    pe: Option<&PeDaParede>,
) -> Result<(), ErroPecaMalha> {
    let finitos = [
        parede.comprimento_cm,
        parede.altura_cm,
        parede.espessura_base_cm,
        parede.espessura_topo_cm,
        pedido.cobrimento_cm,
        pedido.comprimento_minimo_cm,
    ]
    .iter()
    .all(|v| v.is_finite());
    if !finitos || !pose_valida(pose) {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    for f in pedido.face_mais.iter().chain(pedido.face_menos.iter()) {
        face_parede_valida(f)?;
    }
    if let Some(p) = pe {
        let finitos_pe = [p.z_mais_cm, p.z_menos_cm, p.t_max_cm]
            .iter()
            .all(|v| v.is_none_or(finito));
        if !finitos_pe {
            return Err(ErroPecaMalha::ValorInvalido);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- MURO

/// Muro de arrimo: a parede (com pé) sobre a sapata, que é uma laje de comprimento × largura. Na ordem
/// do protótipo: parede (`T+`, `T−`), sapata superior, sapata inferior.
///
/// # Errors
/// `ValorInvalido` para o topo mais grosso que a base, a base mais larga que a sapata, dobra nas malhas
/// da sapata, ou face da parede sem pé; `NaoCabe` quando o pé não cabe na sapata; os erros de
/// [`armar_parede`] e de [`armar_laje`].
pub fn armar_muro(
    muro: &Muro,
    pedido: &PedidoMuro,
    pose: &PoseDaPeca,
) -> Result<PecaArmada, ErroPecaMalha> {
    let parede = muro.parede;
    let (ls, es) = (muro.largura_sapata_cm, muro.espessura_sapata_cm);
    let c = pedido.cobrimento_cm;
    let finitos = [
        parede.comprimento_cm,
        parede.altura_cm,
        parede.espessura_base_cm,
        parede.espessura_topo_cm,
        ls,
        es,
        c,
        pedido.comprimento_minimo_cm,
    ]
    .iter()
    .all(|v| v.is_finite());
    if !finitos || !pose_valida(pose) {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    for f in pedido.face_mais.iter().chain(pedido.face_menos.iter()) {
        face_parede_valida(f)?;
    }
    for f in pedido
        .sapata_superior
        .iter()
        .chain(pedido.sapata_inferior.iter())
    {
        face_valida(f)?;
    }
    if !(c > 0.0 && ls > 0.0 && es > 0.0 && parede.espessura_base_cm <= ls + FOLGA) {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    // parede mais grossa no topo: as hastes se cruzariam dentro da sapata
    if parede.espessura_topo_cm > parede.espessura_base_cm + FOLGA {
        return Err(ErroPecaMalha::ValorInvalido);
    }
    let (fs, fi) = (pedido.sapata_superior, pedido.sapata_inferior);
    for f in fs.iter().chain(fi.iter()) {
        if f.dobra_na_borda || f.dobra_na_abertura {
            return Err(ErroPecaMalha::ValorInvalido);
        }
    }
    let zmax = es - c - fs.as_ref().map_or(0.0, soma_dirs);
    let soma_fi = fi.as_ref().map_or(0.0, soma_dirs);
    let pose_par = PoseDaPeca {
        origem_m: arranjo(mundo_pt(pose, v3(0.0, 0.0, es))),
        e1: pose.e1,
        e2: pose.e2,
    };
    let mut pz_mais = None;
    let mut pz_menos = None;
    for (sg, f) in [(1.0, pedido.face_mais), (-1.0, pedido.face_menos)] {
        let Some(f) = f else {
            continue;
        };
        if f.pe_cm.is_none() {
            return Err(ErroPecaMalha::ValorInvalido);
        }
        let meia = f.vertical.diametro_cm() / 2.0;
        let z = c + soma_fi + meia;
        if z + meia > zmax + FOLGA {
            return Err(ErroPecaMalha::NaoCabe);
        }
        if sg > 0.0 {
            pz_mais = Some(z - es);
        } else {
            pz_menos = Some(z - es);
        }
    }
    let pe = PeDaParede {
        z_mais_cm: pz_mais,
        z_menos_cm: pz_menos,
        t_max_cm: Some(ls / 2.0 - c),
    };
    let pedido_parede = PedidoParede {
        aco: pedido.aco,
        cobrimento_cm: c,
        comprimento_minimo_cm: pedido.comprimento_minimo_cm,
        emendas_alternadas: pedido.emendas_alternadas,
        face_mais: pedido.face_mais,
        face_menos: pedido.face_menos,
    };
    let mut saida = armar_parede(&parede, &pedido_parede, &pose_par, Some(&pe))?;
    if fs.is_some() || fi.is_some() {
        let comp = parede.comprimento_cm;
        let contorno = vec![
            Ponto2::novo(0.0, -ls / 2.0),
            Ponto2::novo(comp, -ls / 2.0),
            Ponto2::novo(comp, ls / 2.0),
            Ponto2::novo(0.0, ls / 2.0),
        ];
        let base = Base {
            contorno,
            aberturas: Vec::new(),
            aco: pedido.aco,
            cobrimento_cm: c,
            espessura_cm: es,
            angulo_rad: Some(FRAC_PI_2),
            comprimento_minimo_cm: pedido.comprimento_minimo_cm,
            emendas_alternadas: pedido.emendas_alternadas,
        };
        let plano = PlanoMalha {
            origem_m: pose_par.origem_m,
            u: pose.e1,
            v: pose.e2,
            fundo_segue_uxv: false,
        };
        let sapata = placa(
            &base,
            fs,
            fi,
            &plano,
            (PapelArmado::SapataSuperior, PapelArmado::SapataInferior),
        )?;
        saida.conjuntos.extend(sapata.conjuntos);
        saida.resumos.extend(sapata.resumos);
    }
    Ok(saida)
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]
mod testes {
    //! Casos de `prototipo/casos_b.py` (com os números de `casos_b.txt`), as recusas R1 a R16, cada
    //! regra da validação e a pose girada.

    use super::*;

    const ID: PoseDaPeca = PoseDaPeca {
        origem_m: [0.0, 0.0, 0.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 1.0, 0.0],
    };
    const CA50: Aco = Aco::CA50;

    fn e(s: f64) -> RegraDistribuicao {
        RegraDistribuicao::Espacamento(s)
    }

    fn q(n: u32) -> RegraDistribuicao {
        RegraDistribuicao::Quantidade(n)
    }

    fn dm(bitola: Bitola, regra: RegraDistribuicao) -> DirecaoMalha {
        DirecaoMalha {
            bitola,
            regra,
            traspasse_cm: None,
        }
    }

    fn face(d1: DirecaoMalha, d2: Option<DirecaoMalha>) -> MalhaDeFace {
        MalhaDeFace {
            direcao_1: d1,
            direcao_2: d2,
            externa_e_a_2: false,
            dobra_na_borda: false,
            dobra_na_abertura: false,
            perna_cm: None,
        }
    }

    fn ret(a: f64, b: f64) -> Vec<Ponto2> {
        vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(a, 0.0),
            Ponto2::novo(a, b),
            Ponto2::novo(0.0, b),
        ]
    }

    fn laje(a: f64, b: f64, esp: f64) -> Laje {
        Laje {
            contorno: ret(a, b),
            aberturas: Vec::new(),
            espessura_cm: esp,
        }
    }

    fn pedido_laje(c: f64, cont: Option<MalhaDeFace>, opo: Option<MalhaDeFace>) -> PedidoLaje {
        PedidoLaje {
            aco: CA50,
            cobrimento_cm: c,
            angulo_rad: None,
            comprimento_minimo_cm: 30.0,
            emendas_alternadas: true,
            face_do_contorno: cont,
            face_oposta: opo,
        }
    }

    fn plano_id(fundo: bool) -> PlanoMalha {
        PlanoMalha {
            origem_m: [0.0, 0.0, 0.0],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            fundo_segue_uxv: fundo,
        }
    }

    fn malha_sapata() -> MalhaDeFace {
        MalhaDeFace {
            dobra_na_borda: true,
            ..face(dm(Bitola::D12_5, e(15.0)), Some(dm(Bitola::D12_5, e(15.0))))
        }
    }

    fn pilar_base() -> PilarSobreASapata {
        PilarSobreASapata {
            largura_cm: 30.0,
            altura_cm: 40.0,
            centro_x_cm: 0.0,
            centro_y_cm: 0.0,
            angulo_rad: 0.0,
            cobrimento_cm: 3.0,
            estribo: Bitola::D6_3,
            aco_estribo: CA50,
            inferior: Some(BarrasDoPilar {
                bitola: Bitola::D16,
                n: 3,
            }),
            superior: Some(BarrasDoPilar {
                bitola: Bitola::D16,
                n: 3,
            }),
            pele: Some(BarrasDoPilar {
                bitola: Bitola::D12_5,
                n: 1,
            }),
            pe_cm: 40.0,
            espera_cm: 80.0,
            estribos: 2,
        }
    }

    fn sapata_200(
        pilar: Option<PilarSobreASapata>,
        malha: MalhaDeFace,
    ) -> Result<PecaArmada, ErroPecaMalha> {
        armar_sapata(
            &Sapata {
                largura_x_cm: 200.0,
                largura_y_cm: 200.0,
                altura_bloco_cm: 40.0,
                altura_pescoco_cm: 30.0,
                topo_x_cm: 60.0,
                topo_y_cm: 70.0,
            },
            &PedidoSapata {
                aco: CA50,
                cobrimento_cm: 5.0,
                malha,
                pilar,
            },
            &ID,
        )
    }

    fn vf(
        dv: Bitola,
        sv: f64,
        dh: Bitola,
        sh: f64,
        pe: Option<f64>,
        tr: Option<f64>,
    ) -> FaceDaParede {
        FaceDaParede {
            vertical: dv,
            espacamento_vertical_cm: sv,
            horizontal: dh,
            regra_horizontal: e(sh),
            traspasse_horizontal_cm: tr,
            pe_cm: pe,
        }
    }

    /// Comprimento do eixo de um conjunto, em cm (pelo motor de formatos, como o dourado).
    fn comprimento(c: &ConjuntoArmado) -> f64 {
        let n = &c.novo;
        let raio = formato::raio_eixo_cm(n.bitola, n.aco, n.uso).expect("raio");
        formato::eixo_plano(&n.receita, raio, n.bitola.diametro_cm())
            .expect("eixo")
            .comprimento_cm
    }

    /// Origem do conjunto em cm (a 1ª barra).
    fn origem_cm(c: &ConjuntoArmado) -> [f64; 3] {
        let o = c.novo.origem_m;
        [o[0] * 100.0, o[1] * 100.0, o[2] * 100.0]
    }

    fn perto(a: f64, b: f64, tolerancia: f64) -> bool {
        (a - b).abs() <= tolerancia
    }

    #[test]
    fn caso_l1_laje_600_por_400_com_duas_faces() {
        let r = armar_laje(
            &laje(600.0, 400.0, 12.0),
            &pedido_laje(
                2.5,
                Some(face(dm(Bitola::D8, e(15.0)), Some(dm(Bitola::D8, e(15.0))))),
                Some(face(
                    dm(Bitola::D10, e(15.0)),
                    Some(dm(Bitola::D8, e(20.0))),
                )),
            ),
            &plano_id(false),
        )
        .expect("L1");
        let cs = &r.conjuntos;
        assert_eq!(cs.len(), 4);
        let ns = [28, 41, 28, 31];
        let passos = [14.6, 14.855, 14.5926, 19.8067];
        let zs = [-2.9, -3.7, -9.0, -8.1];
        for i in 0..4 {
            assert_eq!(cs[i].novo.distribuicao.n, ns[i], "n do conjunto {i}");
            assert!(
                perto(cs[i].novo.distribuicao.passo_cm, passos[i], 0.0005),
                "passo {i}"
            );
            assert!(perto(origem_cm(&cs[i])[2], zs[i], 0.0005), "z {i}");
        }
        assert_eq!(cs[0].papel, PapelArmado::LajeContorno);
        assert!(!cs[0].segunda_direcao && cs[1].segunda_direcao);
        assert_eq!(cs[2].papel, PapelArmado::LajeOposta);
        assert_eq!(r.resumos.len(), 4);
    }

    #[test]
    fn caso_l2_laje_com_abertura_e_dobra_na_borda() {
        let mut laje_com_furo = laje(1500.0, 400.0, 15.0);
        laje_com_furo.aberturas = vec![vec![
            Ponto2::novo(700.0, 150.0),
            Ponto2::novo(800.0, 150.0),
            Ponto2::novo(800.0, 230.0),
            Ponto2::novo(700.0, 230.0),
        ]];
        let oposta = MalhaDeFace {
            dobra_na_borda: true,
            direcao_1: DirecaoMalha {
                traspasse_cm: Some(60.0),
                ..dm(Bitola::D20, e(20.0))
            },
            ..face(dm(Bitola::D20, e(20.0)), Some(dm(Bitola::D8, e(20.0))))
        };
        let r = armar_laje(
            &laje_com_furo,
            &pedido_laje(2.5, None, Some(oposta)),
            &plano_id(false),
        )
        .expect("L2");
        assert_eq!(r.conjuntos.len(), 14);
        let dir1 = &r.resumos[0].resumo;
        assert_eq!(dir1.linhas, 21);
        assert_eq!(dir1.barras_por_face, 42);
        assert_eq!(dir1.emendas_por_face, 17);
    }

    #[test]
    fn caso_s1_sapata_com_pilar_e_estribos() {
        let r = sapata_200(Some(pilar_base()), malha_sapata()).expect("S1");
        let cs = &r.conjuntos;
        assert_eq!(cs.len(), 7);
        let inf = &cs[2];
        assert_eq!(inf.papel, PapelArmado::ArranqueInferior);
        assert_eq!(inf.novo.distribuicao.n, 3);
        assert!(perto(inf.novo.distribuicao.passo_cm, 10.57, 0.0005));
        assert!(perto(inf.novo.receita.cotas_cm[0], 40.0, 0.0005));
        assert!(perto(inf.novo.receita.cotas_cm[1], 142.5, 0.0005));
        let o = origem_cm(inf);
        assert!(
            perto(o[0], -10.57, 0.0005) && perto(o[1], -53.17, 0.0005) && perto(o[2], 8.3, 0.0005)
        );
        assert!(perto(comprimento(inf), 178.8398, 0.05));
        let est = &cs[6];
        assert_eq!(est.papel, PapelArmado::ArranqueEstribo);
        assert_eq!(est.novo.uso, UsoDobra::Estribo);
        assert_eq!(est.novo.distribuicao.n, 2);
        assert!(perto(est.novo.distribuicao.passo_cm, 50.47, 0.0005));
        assert!(perto(origem_cm(est)[2], 14.215, 0.0005));
        assert!(
            perto(est.novo.cobrimento_cm, 3.0, 1e-9),
            "cobrimento do estribo é o do pilar"
        );
        assert_eq!(r.resumos.len(), 2);
    }

    #[test]
    fn caso_s2_sapata_sem_pilar_so_a_malha() {
        let r = sapata_200(None, malha_sapata()).expect("S2");
        assert_eq!(r.conjuntos.len(), 2);
        assert!(
            r.conjuntos
                .iter()
                .all(|c| c.papel == PapelArmado::SapataMalha)
        );
    }

    #[test]
    fn caso_s3_pilar_girado_fora_do_centro() {
        let pilar = PilarSobreASapata {
            largura_cm: 20.0,
            altura_cm: 30.0,
            centro_x_cm: 5.0,
            centro_y_cm: -4.0,
            angulo_rad: 30.0_f64.to_radians(),
            cobrimento_cm: 3.0,
            estribo: Bitola::D6_3,
            aco_estribo: CA50,
            inferior: Some(BarrasDoPilar {
                bitola: Bitola::D12_5,
                n: 2,
            }),
            superior: Some(BarrasDoPilar {
                bitola: Bitola::D12_5,
                n: 2,
            }),
            pele: None,
            pe_cm: 30.0,
            espera_cm: 60.0,
            estribos: 1,
        };
        let malha = MalhaDeFace {
            externa_e_a_2: true,
            ..face(dm(Bitola::D10, e(15.0)), Some(dm(Bitola::D10, q(9))))
        };
        let r = armar_sapata(
            &Sapata {
                largura_x_cm: 150.0,
                largura_y_cm: 120.0,
                altura_bloco_cm: 30.0,
                altura_pescoco_cm: 0.0,
                topo_x_cm: 150.0,
                topo_y_cm: 120.0,
            },
            &PedidoSapata {
                aco: CA50,
                cobrimento_cm: 4.0,
                malha,
                pilar: Some(pilar),
            },
            &ID,
        )
        .expect("S3");
        let inf = origem_cm(&r.conjuntos[2]);
        let sup = origem_cm(&r.conjuntos[3]);
        assert!(
            perto(inf[0], 19.4597, 0.0005)
                && perto(inf[1], -40.5349, 0.0005)
                && perto(inf[2], 6.625, 0.0005)
        );
        assert!(
            perto(sup[0], -9.4597, 0.0005)
                && perto(sup[1], 32.5349, 0.0005)
                && perto(sup[2], 6.625, 0.0005)
        );
    }

    #[test]
    fn caso_w1_parede_reta_duas_faces() {
        let r = armar_parede(
            &Parede {
                comprimento_cm: 500.0,
                altura_cm: 300.0,
                espessura_base_cm: 20.0,
                espessura_topo_cm: 20.0,
            },
            &PedidoParede {
                aco: CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(vf(Bitola::D10, 20.0, Bitola::D8, 20.0, None, None)),
                face_menos: Some(vf(Bitola::D10, 20.0, Bitola::D8, 20.0, None, None)),
            },
            &ID,
            None,
        )
        .expect("W1");
        let v = &r.conjuntos[0];
        assert_eq!(v.papel, PapelArmado::ParedeMaisVertical);
        assert_eq!(v.novo.distribuicao.n, 26);
        assert!(perto(v.novo.distribuicao.passo_cm, 19.72, 0.0005));
        assert!(perto(comprimento(v), 294.0, 0.0005));
        let o = origem_cm(v);
        assert!(perto(o[0], 3.5, 0.0005) && perto(o[1], 6.5, 0.0005) && perto(o[2], 3.0, 0.0005));
        let h = &r.conjuntos[1];
        assert_eq!(h.papel, PapelArmado::ParedeMaisHorizontal);
        assert_eq!(h.novo.distribuicao.n, 16);
        assert!(perto(h.novo.distribuicao.passo_cm, 19.4133, 0.0005));
        let oh = origem_cm(h);
        assert!(
            perto(oh[0], 4.0, 0.0005) && perto(oh[1], 5.6, 0.0005) && perto(oh[2], 4.4, 0.0005)
        );
        assert!(h.novo.cobrimento_cm.is_finite() && perto(h.novo.cobrimento_cm, 3.0, 1e-9));
    }

    #[test]
    fn caso_w2_parede_trapezoidal_com_traspasse_nas_horizontais() {
        let r = armar_parede(
            &Parede {
                comprimento_cm: 1500.0,
                altura_cm: 400.0,
                espessura_base_cm: 40.0,
                espessura_topo_cm: 20.0,
            },
            &PedidoParede {
                aco: CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(vf(Bitola::D12_5, 15.0, Bitola::D10, 20.0, None, Some(50.0))),
                face_menos: None,
            },
            &ID,
            None,
        )
        .expect("W2");
        assert_eq!(r.conjuntos.len(), 5);
        let v = &r.conjuntos[0];
        assert_eq!(v.novo.distribuicao.n, 101);
        assert!(perto(comprimento(v), 394.0919, 0.0005));
        let o = origem_cm(v);
        assert!(
            perto(o[0], 3.625, 0.0005)
                && perto(o[1], 16.2985, 0.0005)
                && perto(o[2], 3.0156, 0.0005)
        );
        let ns: Vec<u32> = r.conjuntos[1..]
            .iter()
            .map(|c| c.novo.distribuicao.n)
            .collect();
        assert_eq!(ns, vec![11, 11, 10, 10]);
        assert_eq!(r.resumos[0].resumo.emendas_por_face, 21);
    }

    fn muro_com(
        mais: Option<FaceDaParede>,
        menos: Option<FaceDaParede>,
        sup: Option<MalhaDeFace>,
        inf: Option<MalhaDeFace>,
    ) -> Result<PecaArmada, ErroPecaMalha> {
        armar_muro(
            &Muro {
                parede: Parede {
                    comprimento_cm: 600.0,
                    altura_cm: 300.0,
                    espessura_base_cm: 40.0,
                    espessura_topo_cm: 20.0,
                },
                largura_sapata_cm: 220.0,
                espessura_sapata_cm: 40.0,
            },
            &PedidoMuro {
                aco: CA50,
                cobrimento_cm: 4.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: mais,
                face_menos: menos,
                sapata_superior: sup,
                sapata_inferior: inf,
            },
            &ID,
        )
    }

    fn malha_muro() -> MalhaDeFace {
        face(dm(Bitola::D12_5, e(15.0)), Some(dm(Bitola::D10, e(20.0))))
    }

    fn mais_do_muro() -> FaceDaParede {
        vf(Bitola::D16, 15.0, Bitola::D10, 20.0, Some(60.0), None)
    }

    fn menos_do_muro() -> FaceDaParede {
        vf(Bitola::D10, 20.0, Bitola::D8, 20.0, Some(40.0), None)
    }

    #[test]
    fn caso_m1_muro_com_as_duas_faces_e_a_sapata() {
        let r = muro_com(
            Some(mais_do_muro()),
            Some(menos_do_muro()),
            Some(malha_muro()),
            Some(malha_muro()),
        )
        .expect("M1");
        let cs = &r.conjuntos;
        assert_eq!(cs.len(), 8);
        let vt = &cs[0];
        assert_eq!(vt.papel, PapelArmado::ParedeMaisVertical);
        assert_eq!(vt.novo.distribuicao.n, 41);
        assert!(perto(vt.novo.receita.cotas_cm[0], 60.0, 0.0005));
        assert!(perto(vt.novo.receita.cotas_cm[1], 329.8798, 0.0005));
        assert!(perto(
            vt.novo.receita.desvios_rad[0].to_degrees(),
            88.0908,
            0.0005
        ));
        let o = origem_cm(vt);
        assert!(
            perto(o[0], 595.2, 0.0005) && perto(o[1], 75.5219, 0.0005) && perto(o[2], 7.05, 0.0005)
        );
        assert!(perto(comprimento(vt), 386.4268, 0.05));
        let vm = &cs[2];
        assert_eq!(vm.papel, PapelArmado::ParedeMenosVertical);
        assert_eq!(vm.novo.distribuicao.n, 31);
        assert!(perto(vm.novo.receita.cotas_cm[0], 40.0, 0.0005));
        assert!(perto(vm.novo.receita.cotas_cm[1], 329.8998, 0.0005));
        let om = origem_cm(vm);
        assert!(
            perto(om[0], 4.5, 0.0005)
                && perto(om[1], -56.1222, 0.0005)
                && perto(om[2], 6.75, 0.0005)
        );
        assert_eq!(cs[4].papel, PapelArmado::SapataSuperior);
        assert_eq!(cs[6].papel, PapelArmado::SapataInferior);
    }

    #[test]
    fn caso_m2_muro_so_a_face_mais_e_a_sapata_inferior() {
        let r = muro_com(Some(mais_do_muro()), None, None, Some(malha_muro())).expect("M2");
        assert_eq!(r.conjuntos.len(), 4);
    }

    /// Caso recusado: o erro da peça (`Err`) ou a falha do teste.
    fn recusa(r: Result<PecaArmada, ErroPecaMalha>) -> ErroPecaMalha {
        match r {
            Ok(_) => panic!("a peça devia ser recusada"),
            Err(erro) => erro,
        }
    }

    #[test]
    fn recusas_r1_a_r16_com_o_variante_do_briefing() {
        let mal = || malha_sapata();
        // R1: estribo pequeno demais para os ganchos
        let r1 = sapata_200(
            Some(PilarSobreASapata {
                largura_cm: 10.0,
                altura_cm: 10.0,
                cobrimento_cm: 2.5,
                estribo: Bitola::D10,
                inferior: Some(BarrasDoPilar {
                    bitola: Bitola::D10,
                    n: 1,
                }),
                superior: None,
                pele: None,
                pe_cm: 20.0,
                ..pilar_base()
            }),
            mal(),
        );
        assert_eq!(recusa(r1), ErroPecaMalha::EstriboPequeno);
        // R2: pé curto demais para a dobra
        let r2 = sapata_200(
            Some(PilarSobreASapata {
                pe_cm: 3.0,
                ..pilar_base()
            }),
            mal(),
        );
        assert!(matches!(recusa(r2), ErroPecaMalha::Formato(_)));
        // R3: verticais demais
        let r3 = armar_parede(
            &Parede {
                comprimento_cm: 12000.0,
                altura_cm: 300.0,
                espessura_base_cm: 20.0,
                espessura_topo_cm: 20.0,
            },
            &PedidoParede {
                aco: CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(vf(Bitola::D10, 1.0, Bitola::D8, 20.0, None, None)),
                face_menos: None,
            },
            &ID,
            None,
        );
        assert_eq!(recusa(r3), ErroPecaMalha::MuitasBarras);
        // R4: pé do arranque não cabe na altura do bloco
        let r4 = armar_sapata(
            &Sapata {
                largura_x_cm: 200.0,
                largura_y_cm: 200.0,
                altura_bloco_cm: 12.0,
                altura_pescoco_cm: 0.0,
                topo_x_cm: 200.0,
                topo_y_cm: 200.0,
            },
            &PedidoSapata {
                aco: CA50,
                cobrimento_cm: 5.0,
                malha: face(dm(Bitola::D10, e(15.0)), Some(dm(Bitola::D10, e(15.0)))),
                pilar: Some(PilarSobreASapata {
                    inferior: Some(BarrasDoPilar {
                        bitola: Bitola::D10,
                        n: 2,
                    }),
                    superior: Some(BarrasDoPilar {
                        bitola: Bitola::D10,
                        n: 2,
                    }),
                    pele: None,
                    estribos: 0,
                    ..pilar_base()
                }),
            },
            &ID,
        );
        assert_eq!(recusa(r4), ErroPecaMalha::NaoCabe);
        // R5: uma direção só de malha
        let r5 = sapata_200(None, face(dm(Bitola::D10, e(15.0)), None));
        assert_eq!(recusa(r5), ErroPecaMalha::ValorInvalido);
        // R6: topo mais grosso que a base
        let r6 = armar_muro(
            &Muro {
                parede: Parede {
                    comprimento_cm: 600.0,
                    altura_cm: 300.0,
                    espessura_base_cm: 20.0,
                    espessura_topo_cm: 40.0,
                },
                largura_sapata_cm: 220.0,
                espessura_sapata_cm: 40.0,
            },
            &PedidoMuro {
                aco: CA50,
                cobrimento_cm: 4.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(mais_do_muro()),
                face_menos: Some(menos_do_muro()),
                sapata_superior: Some(malha_muro()),
                sapata_inferior: Some(malha_muro()),
            },
            &ID,
        );
        assert_eq!(recusa(r6), ErroPecaMalha::ValorInvalido);
        // R7: face do muro sem pé
        let r7 = muro_com(
            Some(vf(Bitola::D16, 15.0, Bitola::D10, 20.0, None, None)),
            None,
            None,
            None,
        );
        assert_eq!(recusa(r7), ErroPecaMalha::ValorInvalido);
        // R8: dobra na malha da sapata do muro
        let dobrada = MalhaDeFace {
            dobra_na_borda: true,
            ..face(dm(Bitola::D12_5, e(15.0)), None)
        };
        let r8 = muro_com(Some(mais_do_muro()), None, None, Some(dobrada));
        assert_eq!(recusa(r8), ErroPecaMalha::ValorInvalido);
        // R9: parede curta demais para a vertical
        let r9 = armar_parede(
            &Parede {
                comprimento_cm: 5.0,
                altura_cm: 300.0,
                espessura_base_cm: 20.0,
                espessura_topo_cm: 20.0,
            },
            &PedidoParede {
                aco: CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(vf(Bitola::D10, 20.0, Bitola::D8, 20.0, None, None)),
                face_menos: None,
            },
            &ID,
            None,
        );
        assert_eq!(recusa(r9), ErroPecaMalha::NaoCabe);
        // R10: perna digitada maior que a espessura
        let perna = MalhaDeFace {
            dobra_na_borda: true,
            perna_cm: Some(9.0),
            ..face(dm(Bitola::D8, e(15.0)), None)
        };
        let r10 = armar_laje(
            &laje(600.0, 400.0, 12.0),
            &pedido_laje(2.5, Some(perna), None),
            &plano_id(false),
        );
        assert_eq!(recusa(r10), ErroPecaMalha::PernaNaoCabe);
        // R11: estribos demais para a altura
        let r11 = sapata_200(
            Some(PilarSobreASapata {
                estribos: 100,
                ..pilar_base()
            }),
            mal(),
        );
        assert_eq!(recusa(r11), ErroPecaMalha::NaoCabe);
        // R12: pé do muro passa da sapata
        let mut parede_alta = mais_do_muro();
        parede_alta.pe_cm = Some(120.0);
        let r12 = muro_com(Some(parede_alta), None, None, None);
        assert_eq!(recusa(r12), ErroPecaMalha::PeForaDaSapata);
        // R13: sapata fina demais para a dobra do pé do muro
        let r13 = armar_muro(
            &Muro {
                parede: Parede {
                    comprimento_cm: 600.0,
                    altura_cm: 300.0,
                    espessura_base_cm: 40.0,
                    espessura_topo_cm: 20.0,
                },
                largura_sapata_cm: 220.0,
                espessura_sapata_cm: 12.0,
            },
            &PedidoMuro {
                aco: CA50,
                cobrimento_cm: 4.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(vf(Bitola::D20, 15.0, Bitola::D10, 20.0, Some(40.0), None)),
                face_menos: None,
                sapata_superior: None,
                sapata_inferior: None,
            },
            &ID,
        );
        assert_eq!(recusa(r13), ErroPecaMalha::NaoCabe);
        // R14: pilar maior que o topo da sapata
        let r14 = armar_sapata(
            &Sapata {
                largura_x_cm: 200.0,
                largura_y_cm: 200.0,
                altura_bloco_cm: 40.0,
                altura_pescoco_cm: 30.0,
                topo_x_cm: 25.0,
                topo_y_cm: 70.0,
            },
            &PedidoSapata {
                aco: CA50,
                cobrimento_cm: 5.0,
                malha: malha_sapata(),
                pilar: Some(pilar_base()),
            },
            &ID,
        );
        assert_eq!(recusa(r14), ErroPecaMalha::PilarForaDoTopo);
        // R15: laje sem face
        let r15 = armar_laje(
            &laje(600.0, 400.0, 12.0),
            &pedido_laje(2.5, None, None),
            &plano_id(false),
        );
        assert_eq!(recusa(r15), ErroPecaMalha::ValorInvalido);
        // R16: pé do arranque sai da sapata
        let r16 = sapata_200(
            Some(PilarSobreASapata {
                pe_cm: 90.0,
                ..pilar_base()
            }),
            mal(),
        );
        assert_eq!(recusa(r16), ErroPecaMalha::PeForaDaSapata);
    }

    #[test]
    fn variantes_de_erro_alcancadas_e_com_o_texto_em_portugues() {
        // Malha: contorno com dois vértices
        let contorno_curto = armar_laje(
            &Laje {
                contorno: vec![Ponto2::novo(0.0, 0.0), Ponto2::novo(1.0, 0.0)],
                aberturas: Vec::new(),
                espessura_cm: 12.0,
            },
            &pedido_laje(2.5, Some(face(dm(Bitola::D8, e(15.0)), None)), None),
            &plano_id(false),
        );
        assert!(matches!(recusa(contorno_curto), ErroPecaMalha::Malha(_)));
        // EspessuraInsuficiente: 2c + Ø > e
        let fina = armar_laje(
            &laje(600.0, 400.0, 3.0),
            &pedido_laje(2.5, Some(face(dm(Bitola::D8, e(15.0)), None)), None),
            &plano_id(false),
        );
        assert_eq!(recusa(fina), ErroPecaMalha::EspessuraInsuficiente);
        // Display de cada variante sem texto vazio
        let textos = [
            ErroPecaMalha::ValorInvalido,
            ErroPecaMalha::EspessuraInsuficiente,
            ErroPecaMalha::PernaNaoCabe,
            ErroPecaMalha::PilarForaDoTopo,
            ErroPecaMalha::NaoCabe,
            ErroPecaMalha::PeForaDaSapata,
            ErroPecaMalha::EstriboPequeno,
            ErroPecaMalha::MuitasBarras,
            ErroPecaMalha::Malha(ErroMalha::ContornoInvalido),
            ErroPecaMalha::Formato(ErroFormato::ReceitaInvalida),
        ];
        for t in textos {
            assert!(!t.to_string().is_empty());
        }
    }

    #[test]
    fn validacao_recusa_numero_nao_finito_e_pose_que_nao_e_base() {
        let nan = armar_laje(
            &laje(600.0, 400.0, f64::NAN),
            &pedido_laje(2.5, Some(face(dm(Bitola::D8, e(15.0)), None)), None),
            &plano_id(false),
        );
        assert_eq!(recusa(nan), ErroPecaMalha::ValorInvalido);
        let curvada = PoseDaPeca {
            e1: [1.1, 0.0, 0.0],
            ..ID
        };
        let escala = armar_sapata(
            &Sapata {
                largura_x_cm: 200.0,
                largura_y_cm: 200.0,
                altura_bloco_cm: 40.0,
                altura_pescoco_cm: 30.0,
                topo_x_cm: 60.0,
                topo_y_cm: 70.0,
            },
            &PedidoSapata {
                aco: CA50,
                cobrimento_cm: 5.0,
                malha: malha_sapata(),
                pilar: None,
            },
            &curvada,
        );
        assert_eq!(recusa(escala), ErroPecaMalha::ValorInvalido);
        let torta = PoseDaPeca {
            e2: [0.5, 0.866_025_403_784_438_6, 0.0],
            ..ID
        };
        let nao_perpendicular = armar_sapata(
            &Sapata {
                largura_x_cm: 200.0,
                largura_y_cm: 200.0,
                altura_bloco_cm: 40.0,
                altura_pescoco_cm: 30.0,
                topo_x_cm: 60.0,
                topo_y_cm: 70.0,
            },
            &PedidoSapata {
                aco: CA50,
                cobrimento_cm: 5.0,
                malha: malha_sapata(),
                pilar: None,
            },
            &torta,
        );
        assert_eq!(recusa(nao_perpendicular), ErroPecaMalha::ValorInvalido);
    }

    #[test]
    fn validacao_recusa_perna_traspasse_espacamento_e_barra_zero() {
        let perna_zero = MalhaDeFace {
            dobra_na_borda: true,
            perna_cm: Some(0.0),
            ..face(dm(Bitola::D8, e(15.0)), None)
        };
        assert_eq!(
            recusa(armar_laje(
                &laje(600.0, 400.0, 12.0),
                &pedido_laje(2.5, Some(perna_zero), None),
                &plano_id(false)
            )),
            ErroPecaMalha::ValorInvalido
        );
        let com_traspasse = MalhaDeFace {
            direcao_1: DirecaoMalha {
                traspasse_cm: Some(0.0),
                ..dm(Bitola::D8, e(15.0))
            },
            ..face(dm(Bitola::D8, e(15.0)), None)
        };
        assert_eq!(
            recusa(armar_laje(
                &laje(600.0, 400.0, 12.0),
                &pedido_laje(2.5, Some(com_traspasse), None),
                &plano_id(false)
            )),
            ErroPecaMalha::ValorInvalido
        );
        let parede_sem_espaco = armar_parede(
            &Parede {
                comprimento_cm: 500.0,
                altura_cm: 300.0,
                espessura_base_cm: 20.0,
                espessura_topo_cm: 20.0,
            },
            &PedidoParede {
                aco: CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(vf(Bitola::D10, 0.0, Bitola::D8, 20.0, None, None)),
                face_menos: None,
            },
            &ID,
            None,
        );
        assert_eq!(recusa(parede_sem_espaco), ErroPecaMalha::ValorInvalido);
        let pilar_zero = PilarSobreASapata {
            inferior: Some(BarrasDoPilar {
                bitola: Bitola::D16,
                n: 0,
            }),
            superior: None,
            pele: None,
            ..pilar_base()
        };
        assert_eq!(
            recusa(sapata_200(Some(pilar_zero), malha_sapata())),
            ErroPecaMalha::ValorInvalido
        );
    }

    #[test]
    fn validacao_sapata_sem_traspasse_e_dobra_na_abertura_ignorada() {
        let com_traspasse = MalhaDeFace {
            direcao_1: DirecaoMalha {
                traspasse_cm: Some(60.0),
                ..dm(Bitola::D12_5, e(15.0))
            },
            ..malha_sapata()
        };
        assert_eq!(
            recusa(sapata_200(None, com_traspasse)),
            ErroPecaMalha::ValorInvalido
        );
        // dobra na abertura não tem efeito numa sapata isolada (não há abertura)
        let com_abertura = MalhaDeFace {
            dobra_na_abertura: true,
            ..malha_sapata()
        };
        let a = sapata_200(None, com_abertura).expect("com dobra na abertura");
        let b = sapata_200(None, malha_sapata()).expect("sem");
        assert_eq!(a, b);
    }

    #[test]
    fn validacao_pele_exige_as_duas_fileiras_e_muro_recusa_dobra_na_sapata() {
        let so_inferior = PilarSobreASapata {
            superior: None,
            ..pilar_base()
        };
        assert_eq!(
            recusa(sapata_200(Some(so_inferior), malha_sapata())),
            ErroPecaMalha::ValorInvalido
        );
        let dobrada_abertura = MalhaDeFace {
            dobra_na_abertura: true,
            ..face(dm(Bitola::D12_5, e(15.0)), None)
        };
        assert_eq!(
            recusa(muro_com(
                Some(mais_do_muro()),
                None,
                None,
                Some(dobrada_abertura)
            )),
            ErroPecaMalha::ValorInvalido
        );
    }

    #[test]
    fn espessura_da_parede_conta_o_cobrimento_duas_vezes() {
        // et·cos(alfa) = 6 < 2c + (Øv + Øh) = 6 + 1,8 = 7,8: não cabe (com c uma vez só, 4,8 caberia)
        let r = armar_parede(
            &Parede {
                comprimento_cm: 500.0,
                altura_cm: 300.0,
                espessura_base_cm: 6.0,
                espessura_topo_cm: 6.0,
            },
            &PedidoParede {
                aco: CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(vf(Bitola::D10, 20.0, Bitola::D8, 20.0, None, None)),
                face_menos: None,
            },
            &ID,
            None,
        );
        assert_eq!(recusa(r), ErroPecaMalha::EspessuraInsuficiente);
    }

    #[test]
    fn verticais_com_dez_mil_e_uma_barras_sao_recusadas_no_limite() {
        // D = 10007 − 2·3 − 1 = 10000 com passo de 1 cm: k = 10000 e n = 10001 > 10 000
        let r = armar_parede(
            &Parede {
                comprimento_cm: 10007.0,
                altura_cm: 300.0,
                espessura_base_cm: 20.0,
                espessura_topo_cm: 20.0,
            },
            &PedidoParede {
                aco: CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(vf(Bitola::D10, 1.0, Bitola::D8, 20.0, None, None)),
                face_menos: None,
            },
            &ID,
            None,
        );
        assert_eq!(recusa(r), ErroPecaMalha::MuitasBarras);
    }

    #[test]
    fn pe_da_vertical_sem_cobrimento_junto_da_base_e_recusado() {
        // c = 3, vertical Ø20 (Ø/2 = 1), pé 20, sapata de 15 cm: a curva do pé fica a menos de
        // c + Ø/2 do canto da face com o topo da sapata (só c passaria): não cabe
        let mais = FaceDaParede {
            vertical: Bitola::D20,
            espacamento_vertical_cm: 15.0,
            horizontal: Bitola::D10,
            regra_horizontal: e(20.0),
            traspasse_horizontal_cm: None,
            pe_cm: Some(20.0),
        };
        let sap = face(dm(Bitola::D12_5, e(15.0)), Some(dm(Bitola::D10, e(20.0))));
        let r = armar_muro(
            &Muro {
                parede: Parede {
                    comprimento_cm: 600.0,
                    altura_cm: 300.0,
                    espessura_base_cm: 40.0,
                    espessura_topo_cm: 20.0,
                },
                largura_sapata_cm: 220.0,
                espessura_sapata_cm: 15.0,
            },
            &PedidoMuro {
                aco: CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(mais),
                face_menos: None,
                sapata_superior: None,
                sapata_inferior: Some(sap),
            },
            &ID,
        );
        assert_eq!(recusa(r), ErroPecaMalha::NaoCabe);
    }

    #[test]
    fn pose_girada_leva_origens_e_eixos_da_pose_identidade() {
        let a = 0.7_f64;
        let pose = PoseDaPeca {
            origem_m: [12.345, -7.5, 3.2],
            e1: [a.cos(), a.sin(), 0.0],
            e2: [-a.sin(), a.cos(), 0.0],
        };
        let e3 = [0.0, 0.0, 1.0];
        let leva = |v: [f64; 3]| -> [f64; 3] {
            let mut out = [0.0; 3];
            for (i, slot) in out.iter_mut().enumerate() {
                *slot = v[0] * pose.e1[i] + v[1] * pose.e2[i] + v[2] * e3[i];
            }
            out
        };
        let pares = |id: &ConjuntoArmado, gi: &ConjuntoArmado| {
            let dx = leva(origem_cm(id));
            for (lido, (base, d)) in gi
                .novo
                .origem_m
                .iter()
                .zip(pose.origem_m.iter().zip(dx.iter()))
            {
                assert!(perto(*lido, *base + 0.01 * *d, 1e-9), "origem");
            }
            let ex = leva(id.novo.eixo_x);
            for (lido, esperado) in gi.novo.eixo_x.iter().zip(ex.iter()) {
                assert!(perto(*lido, *esperado, 1e-9), "eixo x");
            }
            let ey = leva(id.novo.eixo_y);
            for (lido, esperado) in gi.novo.eixo_y.iter().zip(ey.iter()) {
                assert!(perto(*lido, *esperado, 1e-9), "eixo y");
            }
        };
        let sapata_id = sapata_200(Some(pilar_base()), malha_sapata()).expect("id");
        let s = Sapata {
            largura_x_cm: 200.0,
            largura_y_cm: 200.0,
            altura_bloco_cm: 40.0,
            altura_pescoco_cm: 30.0,
            topo_x_cm: 60.0,
            topo_y_cm: 70.0,
        };
        let p = PedidoSapata {
            aco: CA50,
            cobrimento_cm: 5.0,
            malha: malha_sapata(),
            pilar: Some(pilar_base()),
        };
        let sapata_girada = armar_sapata(&s, &p, &pose).expect("girada");
        assert_eq!(sapata_girada.conjuntos.len(), sapata_id.conjuntos.len());
        for (x, y) in sapata_id
            .conjuntos
            .iter()
            .zip(sapata_girada.conjuntos.iter())
        {
            pares(x, y);
        }
        let parede_id = armar_parede(
            &Parede {
                comprimento_cm: 500.0,
                altura_cm: 300.0,
                espessura_base_cm: 20.0,
                espessura_topo_cm: 20.0,
            },
            &PedidoParede {
                aco: CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(vf(Bitola::D10, 20.0, Bitola::D8, 20.0, None, None)),
                face_menos: None,
            },
            &ID,
            None,
        )
        .expect("parede id");
        let parede_girada = armar_parede(
            &Parede {
                comprimento_cm: 500.0,
                altura_cm: 300.0,
                espessura_base_cm: 20.0,
                espessura_topo_cm: 20.0,
            },
            &PedidoParede {
                aco: CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais: Some(vf(Bitola::D10, 20.0, Bitola::D8, 20.0, None, None)),
                face_menos: None,
            },
            &pose,
            None,
        )
        .expect("parede girada");
        for (x, y) in parede_id
            .conjuntos
            .iter()
            .zip(parede_girada.conjuntos.iter())
        {
            pares(x, y);
        }
        // laje: o plano do pedido segue a pose (origem e u, v)
        let lj = laje(600.0, 400.0, 20.0);
        let pl = pedido_laje(4.0, Some(malha_muro()), None);
        let plano_girado = PlanoMalha {
            origem_m: pose.origem_m,
            u: pose.e1,
            v: pose.e2,
            fundo_segue_uxv: false,
        };
        let laje_id = armar_laje(&lj, &pl, &plano_id(false)).expect("laje id");
        let laje_girada = armar_laje(&lj, &pl, &plano_girado).expect("laje girada");
        assert!(!laje_id.conjuntos.is_empty());
        assert_eq!(laje_girada.conjuntos.len(), laje_id.conjuntos.len());
        for (x, y) in laje_id.conjuntos.iter().zip(laje_girada.conjuntos.iter()) {
            pares(x, y);
        }
        // muro: parede, sapata superior e inferior, com a pose girada
        let muro = Muro {
            parede: Parede {
                comprimento_cm: 600.0,
                altura_cm: 300.0,
                espessura_base_cm: 40.0,
                espessura_topo_cm: 20.0,
            },
            largura_sapata_cm: 220.0,
            espessura_sapata_cm: 40.0,
        };
        let pedido_muro = PedidoMuro {
            aco: CA50,
            cobrimento_cm: 4.0,
            comprimento_minimo_cm: 30.0,
            emendas_alternadas: true,
            face_mais: Some(mais_do_muro()),
            face_menos: Some(menos_do_muro()),
            sapata_superior: Some(malha_muro()),
            sapata_inferior: Some(malha_muro()),
        };
        let muro_id = armar_muro(&muro, &pedido_muro, &ID).expect("muro id");
        let muro_girado = armar_muro(&muro, &pedido_muro, &pose).expect("muro girado");
        assert!(!muro_id.conjuntos.is_empty());
        assert_eq!(muro_girado.conjuntos.len(), muro_id.conjuntos.len());
        for (x, y) in muro_id.conjuntos.iter().zip(muro_girado.conjuntos.iter()) {
            pares(x, y);
        }
    }
}

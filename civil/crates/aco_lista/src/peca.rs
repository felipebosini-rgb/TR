//! Armação padrão de peça prismática reta de seção retangular, pilar ou viga (Parte 6A do módulo
//! de armaduras): estribos com zonas adensadas e junção, fileiras longitudinais (retas ou em U),
//! pele, espera no fim e recusas, na pose 3D da peça ([`armar_prisma`]).
//!
//! Tradução de `prototipo/prisma.py` (Diretor, 23/12/2026), função a função (`estribos`,
//! `longitudinais` e `armar_prisma`), com as mesmas comparações e na mesma ordem. O protótipo é a
//! especificação. Tudo em centímetros no referencial local; a pose leva ao 3D, em metros.
//!
//! Referencial local destro `(A, B, L)`, com `L = A × B`: `L` é o comprimento (de 0 a
//! `comprimento_cm`), `A` a largura (de −a/2 a +a/2) e `B` a altura da seção (de −b/2 a +b/2). A
//! origem é o centro da seção na face `L = 0`.
//!
//! Limites (a biblioteca não os resolve; o plugin ou a norma tratam):
//! - o gancho do estribo cai sempre no mesmo canto e pode ATRAVESSAR barra interna, pele e a curva
//!   ou a perna da barra em U, também em seção comum, em até cerca de 1,7 cm com barra grossa;
//! - zona única que deixa sobra menor que Øt é recusada (`NaoCabe`); com as duas zonas a mesma sobra
//!   vira junção. Quem chama deve limitar a zona a `D − Øt` ou usar `D` inteiro;
//! - não há comprimento mínimo de corpo reto: em peça muito curta o recuo pode deixar barra de
//!   milímetros, e corpo curto demais para as dobras sai como `Formato(...)`. Quem chama (o plugin)
//!   deve recusar peça curta antes;
//! - tamanho do recuo: `Ø + r(Ø)` = 4Ø até Ø16 (raio 3Ø) e 5,5Ø de Ø20 em diante (CA-50); o da pele soma os
//!   das duas fileiras em U; os estribos dentro do recuo ficam sem a barra de canto da fileira
//!   recuada;
//! - o teste de choque do repositório cobre só longitudinais e pele, em CA-50, pose identidade e até
//!   60 cm das pontas; não cobre estribos.

use std::fmt;

use aco_catalogo::formato::{self, AnguloGancho, ErroFormato, Gancho, Receita, UsoDobra};
use civil_base::{Vetor3, tol};

use crate::conjunto::NovoConjunto;
use crate::encosto::{Distribuicao, MAX_BARRAS_CONJUNTO};
use crate::{Aco, Bitola};

/// Folga de `1e-9` do protótipo, para vãos, comprimentos e conferências de passo. É a mesma
/// constante de `tol::FOLGA_ARREDONDAMENTO_CORTE` (o valor é `1e-9`, sem unidade); o nome da
/// tolerância não muda o número.
const FOLGA_CM: f64 = tol::FOLGA_ARREDONDAMENTO_CORTE;

/// Erros da armação padrão de peça.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroPeca {
    /// Número não finito ou fora da faixa: dimensão, cobrimento, espaçamento, zona, fileira ou
    /// pele sem valor válido, espera negativa ou com perna, pele sem as duas fileiras, ou pose que
    /// não é base ortonormal.
    ValorInvalido,
    /// As barras não cabem: fileiras que se sobrepõem, fileira que não cabe dentro do estribo ou
    /// lado a lado, pele que não cabe entre as fileiras, corpo que some com o recuo das fileiras em
    /// U, estribos vizinhos mais juntos que um diâmetro, ou comprimento que não comporta o estribo
    /// com o cobrimento (`D < 0`).
    NaoCabe,
    /// As zonas adensadas de início e de fim, juntas, passam do comprimento do estribo.
    ZonasMaioresQueAPeca,
    /// O estribo não comporta as dobras ou os ganchos.
    EstriboPequeno,
    /// A perna de uma fileira em U passa de `b − 2c − 2Ø` (a ponta, pelo lado oposto do estribo), ou,
    /// com as duas fileiras em U, a perna da superior passa de `b − 2(c + Ø_estribo) − Ø_inf`.
    PernaMaiorQueASecao,
    /// Algum conjunto passa de [`MAX_BARRAS_CONJUNTO`] barras.
    MuitasBarras,
    /// Erro do motor de formatos (receita, ou pino de dobra que a norma não traz).
    Formato(ErroFormato),
}

impl fmt::Display for ErroPeca {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ValorInvalido => f.write_str("valor inválido na armação da peça"),
            Self::NaoCabe => f.write_str("as barras não cabem na peça"),
            Self::ZonasMaioresQueAPeca => f.write_str("zonas adensadas maiores que a peça"),
            Self::EstriboPequeno => {
                f.write_str("estribo pequeno demais para as dobras ou os ganchos")
            }
            Self::PernaMaiorQueASecao => f.write_str("perna maior que a seção"),
            Self::MuitasBarras => write!(f, "conjunto com mais de {MAX_BARRAS_CONJUNTO} barras"),
            Self::Formato(erro) => write!(f, "formato: {erro}"),
        }
    }
}

impl std::error::Error for ErroPeca {}

/// Dimensões da peça prismática, em cm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prisma {
    /// Largura da seção (`a`, eixo A), em cm.
    pub largura_cm: f64,
    /// Altura da seção (`b`, eixo B), em cm.
    pub altura_cm: f64,
    /// Comprimento da peça (eixo L), em cm.
    pub comprimento_cm: f64,
}

/// Pose da peça no 3D: origem do centro da seção na face `L = 0`, em metros, e os eixos unitários
/// `a` (A) e `b` (B), perpendiculares entre si. `L = a × b`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseDoPrisma {
    /// Origem em metros.
    pub origem_m: [f64; 3],
    /// Direção de A (unitária).
    pub a: [f64; 3],
    /// Direção de B (unitária, perpendicular a `a`).
    pub b: [f64; 3],
}

/// Zona de estribo adensado: comprimento e espaçamento máximo, em cm. O comprimento é medido a
/// partir do eixo do 1º estribo da zona (a `c + Øt/2` da face), e não da face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZonaDeEstribo {
    /// Comprimento da zona, em cm (`> 0`).
    pub comprimento_cm: f64,
    /// Espaçamento máximo dentro da zona, em cm (`> 0`).
    pub espacamento_cm: f64,
}

/// Pedido dos estribos: aço, bitola, espaçamento do meio e zonas adensadas opcionais.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedidoEstribos {
    /// Categoria do aço do estribo.
    pub aco: Aco,
    /// Bitola do estribo.
    pub bitola: Bitola,
    /// Espaçamento máximo fora das zonas, em cm (`> 0`).
    pub espacamento_cm: f64,
    /// Zona adensada do início (face `L = 0`), se houver.
    pub zona_inicio: Option<ZonaDeEstribo>,
    /// Zona adensada do fim (face `L = comprimento`), se houver.
    pub zona_fim: Option<ZonaDeEstribo>,
}

/// Fileira de barras longitudinais numa face (inferior `B−` ou superior `B+`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FileiraLongitudinal {
    /// Bitola das barras da fileira.
    pub bitola: Bitola,
    /// Número de barras (`≥ 1`).
    pub n: u32,
    /// Perna da barra em U, em cm (`> 0`); `None` é a ponta reta.
    pub perna_cm: Option<f64>,
}

/// Pele: barras por lado (`A−` e `A+`), retas, entre as fileiras inferior e superior.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedidoPele {
    /// Bitola das barras de pele.
    pub bitola: Bitola,
    /// Número de barras de pele por lado (`≥ 1`).
    pub n_por_lado: u32,
}

/// Pedido da armação padrão de uma peça prismática.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedidoPrisma {
    /// Categoria do aço das barras longitudinais e da pele.
    pub aco: Aco,
    /// Cobrimento, em cm (`> 0`).
    pub cobrimento_cm: f64,
    /// Estribos.
    pub estribos: PedidoEstribos,
    /// Fileira da face `B−`, se houver.
    pub inferior: Option<FileiraLongitudinal>,
    /// Fileira da face `B+`, se houver.
    pub superior: Option<FileiraLongitudinal>,
    /// Pele, se houver. Exige as duas fileiras.
    pub pele: Option<PedidoPele>,
    /// Espera do fim da barra, além de `L = comprimento`, em cm (`≥ 0`). Só com ponta reta.
    pub espera_cm: f64,
}

/// Papel do conjunto na peça, na ordem de saída.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PapelNaPeca {
    /// Estribos da zona do início.
    EstriboInicio,
    /// Estribos do meio.
    EstriboMeio,
    /// Estribos da zona do fim.
    EstriboFim,
    /// Fileira da face `B−`.
    Inferior,
    /// Fileira da face `B+`.
    Superior,
    /// Pele do lado `A−`.
    PeleAMenos,
    /// Pele do lado `A+`.
    PeleAMais,
}

/// Um conjunto da armação da peça, com o papel que ele faz.
#[derive(Debug, Clone, PartialEq)]
pub struct ConjuntoDaPeca {
    /// Papel do conjunto na peça.
    pub papel: PapelNaPeca,
    /// Conjunto no formato de `NovoConjunto` (origem na 1ª barra, em metros, no 3D).
    pub novo: NovoConjunto,
}

/// Medidas de uma peça que as contas dos conjuntos compartilham, em cm.
#[derive(Debug, Clone, Copy)]
struct Medidas {
    /// Largura `a` da seção.
    largura_cm: f64,
    /// Altura `b` da seção.
    altura_cm: f64,
    /// Comprimento da peça.
    comprimento_cm: f64,
    /// Cobrimento.
    cobrimento_cm: f64,
    /// Diâmetro do estribo (`dt` do protótipo).
    estribo_cm: f64,
    /// Espera do fim.
    espera_cm: f64,
    /// Aço das barras longitudinais e da pele.
    aco: Aco,
}

/// Conjunto antes de virar [`ConjuntoDaPeca`]: a conta da armação, em cm, no referencial local.
/// A origem já está na 1ª barra. A pose só é aplicada depois de todas as recusas.
#[derive(Debug, Clone)]
struct Esboco {
    papel: PapelNaPeca,
    bitola: Bitola,
    aco: Aco,
    uso: UsoDobra,
    receita: Receita,
    origem: [f64; 3],
    eixo_x: [f64; 3],
    eixo_y: [f64; 3],
    passo_cm: f64,
    n: u32,
    cobrimento_cm: f64,
}

/// Face de uma fileira longitudinal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    Inferior,
    Superior,
}

impl Face {
    /// Sentido de `B` em que a face fica: `−1` para `B−`, `+1` para `B+`.
    fn sinal(self) -> f64 {
        match self {
            Self::Inferior => -1.0,
            Self::Superior => 1.0,
        }
    }

    fn papel(self) -> PapelNaPeca {
        match self {
            Self::Inferior => PapelNaPeca::Inferior,
            Self::Superior => PapelNaPeca::Superior,
        }
    }
}

/// Monta a armação padrão de uma peça prismática reta, na ordem de saída: estribos (início, meio,
/// fim), inferior, superior e pele `A−` e `A+`. Cada conjunto sai com a origem na 1ª barra, em
/// metros, no 3D da `pose`.
///
/// Recuos (regra nova, para as pernas e as curvas não atravessarem outra fileira nem a pele). `r(Ø)`
/// é o raio do eixo da dobra da barra (`raio_eixo_cm`, uso barra):
/// - inferior em U: a superior (reta ou em U) recua `Ø_inf + r(Ø_inf)`;
/// - superior em U e inferior reta: a inferior recua `Ø_sup + r(Ø_sup)`;
/// - pele: recua o maior `recuo da fileira em U + Ø + r(Ø)` entre as fileiras em U (0 se nenhuma é
///   em U);
/// - as duas em U: a perna da superior é recusada se passar de `b − 2(c + Øt) − Ø_inf`.
///
/// A ponta da barra fica a `c + recuo` das faces `L = 0` e `L = comprimento`.
///
/// Ordem das recusas: validação dos números; fileiras que se sobrepõem; estribo que não cabe nas
/// dobras ou nos ganchos; `D < 0`; zonas maiores que `D`; estribos vizinhos mais juntos que um
/// diâmetro; depois, com as duas fileiras em U, a perna da superior contra o corpo da inferior;
/// e então cada fileira (inferior, superior) e a pele. O teto de barras por conjunto
/// ([`ErroPeca::MuitasBarras`]) sai dentro dos estribos, antes da conferência de passo; as fileiras
/// e a pele são conferidas por último, antes de devolver a armação.
///
/// # Errors
/// [`ErroPeca::ValorInvalido`] para os números e a pose; [`ErroPeca::NaoCabe`],
/// [`ErroPeca::EstriboPequeno`], [`ErroPeca::ZonasMaioresQueAPeca`] e
/// [`ErroPeca::PernaMaiorQueASecao`] nas recusas geométricas; [`ErroPeca::MuitasBarras`] acima de
/// [`MAX_BARRAS_CONJUNTO`] barras por conjunto; [`ErroPeca::Formato`] pelo motor de formatos.
pub fn armar_prisma(
    prisma: &Prisma,
    pedido: &PedidoPrisma,
    pose: &PoseDoPrisma,
) -> Result<Vec<ConjuntoDaPeca>, ErroPeca> {
    validar(prisma, pedido, pose)?;
    let m = Medidas {
        largura_cm: prisma.largura_cm,
        altura_cm: prisma.altura_cm,
        comprimento_cm: prisma.comprimento_cm,
        cobrimento_cm: pedido.cobrimento_cm,
        estribo_cm: pedido.estribos.bitola.diametro_cm(),
        espera_cm: pedido.espera_cm,
        aco: pedido.aco,
    };
    let sobrepoe = match (pedido.inferior, pedido.superior) {
        (Some(inf), Some(sup)) => {
            m.altura_cm
                - 2.0 * (m.cobrimento_cm + m.estribo_cm)
                - inf.bitola.diametro_cm()
                - sup.bitola.diametro_cm()
                < -FOLGA_CM
        }
        _ => false,
    };
    if sobrepoe {
        return Err(ErroPeca::NaoCabe);
    }
    let mut esbocos = estribos(&m, &pedido.estribos)?;
    // recuos da regra nova (ver a doc de `armar_prisma`): `r_inf` e `r_sup` são as fileiras; `r_pele`
    // é o da pele. A inferior recua só quando a superior é em U e a inferior é reta; a superior
    // recua sempre que a inferior é em U, também quando a superior é em U (ver a regra)
    let em_u_inf = pedido.inferior.is_some_and(|f| f.perna_cm.is_some());
    let em_u_sup = pedido.superior.is_some_and(|f| f.perna_cm.is_some());
    let r_inf = match pedido.superior {
        Some(sup) if em_u_sup && !em_u_inf => recuo_da_dobra(sup.bitola, m.aco)?,
        _ => 0.0,
    };
    let r_sup = match pedido.inferior {
        Some(inf) if em_u_inf => recuo_da_dobra(inf.bitola, m.aco)?,
        _ => 0.0,
    };
    let mut r_pele: f64 = 0.0;
    if let Some(inf) = pedido.inferior.filter(|f| f.perna_cm.is_some()) {
        r_pele = r_pele.max(r_inf + recuo_da_dobra(inf.bitola, m.aco)?);
    }
    if let Some(sup) = pedido.superior.filter(|f| f.perna_cm.is_some()) {
        r_pele = r_pele.max(r_sup + recuo_da_dobra(sup.bitola, m.aco)?);
    }
    // com as duas fileiras em U, a perna da superior para antes do corpo da inferior
    let perna_sup = pedido
        .superior
        .and_then(|f| f.perna_cm)
        .filter(|_| em_u_inf);
    if let (Some(perna), Some(inf)) = (perna_sup, pedido.inferior) {
        let limite =
            m.altura_cm - 2.0 * (m.cobrimento_cm + m.estribo_cm) - inf.bitola.diametro_cm();
        if perna > limite + FOLGA_CM {
            return Err(ErroPeca::PernaMaiorQueASecao);
        }
    }
    if let Some(inf) = pedido.inferior {
        esbocos.push(fileira(Face::Inferior, &m, &inf, r_inf)?);
    }
    if let Some(sup) = pedido.superior {
        esbocos.push(fileira(Face::Superior, &m, &sup, r_sup)?);
    }
    if let Some(p) = pedido.pele {
        let (Some(inf), Some(sup)) = (pedido.inferior, pedido.superior) else {
            return Err(ErroPeca::ValorInvalido);
        };
        esbocos.extend(pele(&m, &inf, &sup, &p, r_pele)?);
    }
    if esbocos.iter().any(|e| e.n > MAX_BARRAS_CONJUNTO) {
        return Err(ErroPeca::MuitasBarras);
    }
    Ok(esbocos.into_iter().map(|e| leva(e, pose)).collect())
}

/// Confere os números antes de calcular: tudo finito; dimensões, cobrimento e espaçamentos `> 0`;
/// zona dada com comprimento e espaçamento `> 0`; `n ≥ 1` em fileira e em pele; perna `> 0` quando
/// dada; espera `≥ 0`, sem perna quando há espera; pele só com as duas fileiras; pose com `a` e `b`
/// unitários e perpendiculares (a menos de `tol::HV`).
fn validar(prisma: &Prisma, pedido: &PedidoPrisma, pose: &PoseDoPrisma) -> Result<(), ErroPeca> {
    let est = &pedido.estribos;
    let dimensoes = positivo(prisma.largura_cm)
        && positivo(prisma.altura_cm)
        && positivo(prisma.comprimento_cm)
        && positivo(pedido.cobrimento_cm)
        && positivo(est.espacamento_cm);
    let zonas = [est.zona_inicio, est.zona_fim]
        .iter()
        .flatten()
        .all(|z| positivo(z.comprimento_cm) && positivo(z.espacamento_cm));
    let fileiras = [pedido.inferior, pedido.superior];
    let fileiras_ok = fileiras
        .iter()
        .flatten()
        .all(|f| f.n >= 1 && f.perna_cm.is_none_or(positivo));
    let tem_perna = fileiras.iter().flatten().any(|f| f.perna_cm.is_some());
    let espera = pedido.espera_cm.is_finite() && pedido.espera_cm >= 0.0;
    let espera_sem_perna = !(pedido.espera_cm > 0.0 && tem_perna);
    let pele_ok = pedido.pele.is_none_or(|p| p.n_por_lado >= 1)
        && (pedido.pele.is_none() || (pedido.inferior.is_some() && pedido.superior.is_some()));
    let a = vetor(pose.a);
    let b = vetor(pose.b);
    // `L = a × b` também tem de ser unitário: o registro de conjuntos recusa a pose que não é
    // base ortonormal (ex.: a e b com norma 1,0000009 passam em `unitario`, mas `a × b` sai a 1,0000018)
    let pose_ok = pose
        .origem_m
        .iter()
        .chain(pose.a.iter())
        .chain(pose.b.iter())
        .all(|v| v.is_finite())
        && unitario(a)
        && unitario(b)
        && a.escalar(b).abs() <= tol::HV
        && unitario(a.vetorial(b));
    if dimensoes && zonas && fileiras_ok && espera && espera_sem_perna && pele_ok && pose_ok {
        Ok(())
    } else {
        Err(ErroPeca::ValorInvalido)
    }
}

/// Número finito e maior que zero.
fn positivo(v: f64) -> bool {
    v.is_finite() && v > 0.0
}

/// Vetor unitário a menos de `tol::HV` (NaN não passa).
fn unitario(v: Vetor3) -> bool {
    (v.comprimento() - 1.0).abs() <= tol::HV
}

/// Número de vãos para cobrir `distancia_cm` com passo máximo `espacamento_cm`, com pelo menos um.
/// Devolve `MuitasBarras` quando a conta passa do teto de um conjunto.
fn vaos(distancia_cm: f64, espacamento_cm: f64) -> Result<u32, ErroPeca> {
    let v = (distancia_cm / espacamento_cm - FOLGA_CM).ceil().max(1.0);
    if !v.is_finite() || v > f64::from(MAX_BARRAS_CONJUNTO) {
        return Err(ErroPeca::MuitasBarras);
    }
    Ok(v as u32)
}

/// Recuo que uma fileira em U impõe à outra face: `Ø + r(Ø)`, com `r(Ø)` o raio do eixo da dobra
/// da barra (pelo motor de formatos, aço das barras, uso barra).
fn recuo_da_dobra(bitola: Bitola, aco: Aco) -> Result<f64, ErroPeca> {
    let raio = formato::raio_eixo_cm(bitola, aco, UsoDobra::Barra).map_err(ErroPeca::Formato)?;
    Ok(bitola.diametro_cm() + raio)
}

/// `n` barras igualmente espaçadas de `lo` a `hi`; com `n = 1`, a barra fica no meio. Devolve
/// (início, passo).
fn linha(n: u32, lo: f64, hi: f64) -> (f64, f64) {
    if n == 1 {
        ((lo + hi) / 2.0, 0.0)
    } else {
        (lo, (hi - lo) / (f64::from(n) - 1.0))
    }
}

/// Zona adensada como (comprimento, espaçamento); sem zona, (0, 0).
fn zona(z: Option<ZonaDeEstribo>) -> (f64, f64) {
    z.map_or((0.0, 0.0), |z| (z.comprimento_cm, z.espacamento_cm))
}

/// Receita do estribo fechado `ae × be` (eixo, em cm) com ganchos de 135° nas duas pontas, e a
/// conferência da caixa do eixo dentro do retângulo dos quatro lados. É a conta compartilhada pelos
/// estribos da peça e pelos estribos do arranque da sapata (Parte 6B). Recusa `EstriboPequeno` se as
/// dobras ou os ganchos não cabem, e `Formato` se o raio do estribo não existe.
pub(crate) fn receita_do_estribo(
    ae: f64,
    be: f64,
    bitola: Bitola,
    aco: Aco,
) -> Result<Receita, ErroPeca> {
    let dt = bitola.diametro_cm();
    // o gancho tem de caber: a caixa do eixo (com ganchos) fica dentro do retângulo dos 4 lados
    let angulo = AnguloGancho::G135;
    let gancho = Gancho {
        desvio_rad: angulo.radianos(),
        ponta_cm: formato::ponta_gancho_cm(bitola, UsoDobra::Estribo, angulo),
    };
    let receita = Receita::estribo(ae, be, gancho);
    let raio = formato::raio_eixo_cm(bitola, aco, UsoDobra::Estribo).map_err(ErroPeca::Formato)?;
    let eixo = formato::eixo_plano(&receita, raio, dt).map_err(|_| ErroPeca::EstriboPequeno)?;
    let [x_lo, x_hi, y_lo, y_hi] = eixo.caixa();
    if x_lo < dt / 2.0 - tol::HV
        || x_hi > ae - dt / 2.0 + tol::HV
        || y_lo < -tol::HV
        || y_hi > be - dt + tol::HV
    {
        return Err(ErroPeca::EstriboPequeno);
    }
    Ok(receita)
}

/// Estribos fechados `(a − 2c) × (b − 2c)` no plano A-B, repetidos ao longo de L. O primeiro
/// estribo fica a `c + dt/2` da face `L = 0`, e o último a `c + dt/2` da face `L = comprimento`
/// (`D = comprimento − 2c − dt`). Zona adensada do início: `[x0, x0 + z_ini]` com passo `≤ s_ini`,
/// pontas incluídas; idem a do fim. Meio: pontos internos de `(x0 + z_ini, x1 − z_fim)` com passo
/// `≤ s`; as pontas são das zonas, ou do próprio meio quando a zona vizinha não existe. Quando as
/// zonas se tocam, o estribo da junção sai uma só vez, na zona do início.
fn estribos(m: &Medidas, pedido: &PedidoEstribos) -> Result<Vec<Esboco>, ErroPeca> {
    let (a, b, comp, c, dt) = (
        m.largura_cm,
        m.altura_cm,
        m.comprimento_cm,
        m.cobrimento_cm,
        m.estribo_cm,
    );
    let ae = a - 2.0 * c;
    let be = b - 2.0 * c;
    let receita = receita_do_estribo(ae, be, pedido.bitola, pedido.aco)?;
    let d = comp - 2.0 * c - dt;
    if d < -FOLGA_CM {
        return Err(ErroPeca::NaoCabe);
    }
    let d = d.max(0.0);
    let (z_ini, s_ini) = zona(pedido.zona_inicio);
    let (z_fim, s_fim) = zona(pedido.zona_fim);
    if z_ini + z_fim > d + FOLGA_CM {
        return Err(ErroPeca::ZonasMaioresQueAPeca);
    }
    let s = pedido.espacamento_cm;
    let x0 = c + dt / 2.0;
    let x1 = x0 + d;
    let xa = x0 + z_ini;
    let xb = x1 - z_fim;
    let origem_a = -a / 2.0 + c;
    let origem_b = -b / 2.0 + c + dt / 2.0;
    let monta = |papel: PapelNaPeca, x: f64, passo: f64, n: u32| Esboco {
        papel,
        bitola: pedido.bitola,
        aco: pedido.aco,
        uso: UsoDobra::Estribo,
        receita: receita.clone(),
        origem: [origem_a, origem_b, x],
        eixo_x: [1.0, 0.0, 0.0],
        eixo_y: [0.0, 1.0, 0.0],
        passo_cm: passo,
        n,
        cobrimento_cm: c,
    };
    let mut out = Vec::with_capacity(3);
    if z_ini > 0.0 {
        let k = vaos(z_ini, s_ini)?;
        out.push(monta(
            PapelNaPeca::EstriboInicio,
            x0,
            z_ini / f64::from(k),
            k + 1,
        ));
    }
    let dm = xb - xa;
    // sobra do meio menor que um diâmetro de estribo, com as duas zonas, é junção: não cabe estribo ali
    let junta = z_ini > 0.0 && z_fim > 0.0 && dm < dt;
    let km = if junta || dm <= FOLGA_CM {
        0
    } else {
        vaos(dm, s)?
    };
    let pm = if km > 0 { dm / f64::from(km) } else { 0.0 };
    if km == 0 {
        // meio de comprimento nulo: só resta um ponto se não há zona nenhuma
        if z_ini <= 0.0 && z_fim <= 0.0 {
            out.push(monta(PapelNaPeca::EstriboMeio, x0, 0.0, 1));
        }
    } else {
        // pontas do meio: entram se a zona vizinha não existe
        let i0: u32 = u32::from(z_ini > 0.0);
        let i1 = if z_fim > 0.0 { km - 1 } else { km };
        if i1 >= i0 {
            let n = i1 - i0 + 1;
            let inicio = xa + f64::from(i0) * pm;
            let passo = if n > 1 { pm } else { 0.0 };
            out.push(monta(PapelNaPeca::EstriboMeio, inicio, passo, n));
        }
    }
    if z_fim > 0.0 {
        let k = vaos(z_fim, s_fim)?;
        if km == 0 && z_ini > 0.0 {
            // as zonas se tocam: o estribo da junção é o da zona do início
            let passo = if k > 1 { z_fim / f64::from(k) } else { 0.0 };
            out.push(monta(
                PapelNaPeca::EstriboFim,
                xb + z_fim / f64::from(k),
                passo,
                k,
            ));
        } else {
            out.push(monta(
                PapelNaPeca::EstriboFim,
                xb,
                z_fim / f64::from(k),
                k + 1,
            ));
        }
    }
    // teto de barras por conjunto, antes de conferir o passo (o conjunto já está montado)
    if out.iter().any(|e| e.n > MAX_BARRAS_CONJUNTO) {
        return Err(ErroPeca::MuitasBarras);
    }
    // nenhum par de estribos vizinhos (de qualquer conjunto) a menos de um diâmetro, eixo a eixo:
    // dentro de cada conjunto basta o passo, e entre conjuntos vizinhos, o último com o 1º do seguinte
    if out.iter().any(|e| e.n > 1 && e.passo_cm < dt - FOLGA_CM) {
        return Err(ErroPeca::NaoCabe);
    }
    let mut ordem: Vec<(f64, f64, u32)> =
        out.iter().map(|e| (e.origem[2], e.passo_cm, e.n)).collect();
    ordem.sort_by(|p, q| p.0.total_cmp(&q.0));
    for par in ordem.windows(2) {
        if let [(inicio, passo, n), (proximo, _, _)] = par {
            let ultimo = inicio + f64::from(n - 1) * passo;
            if proximo - ultimo < dt - FOLGA_CM {
                return Err(ErroPeca::NaoCabe);
            }
        }
    }
    Ok(out)
}

/// Fileira de barras longitudinais numa face. Sem perna, é uma reta de `comprimento − 2c − 2recuo +
/// espera` ao longo de L, com a origem em `L = c + recuo`. Com perna, é um U: duas pernas para dentro
/// da seção (cota externa `perna`) e corpo de `comprimento − 2c − 2recuo`, sem espera. `recuo` afasta
/// a ponta das faces `L = 0` e `L = comprimento` (regra nova: ver `armar_prisma`).
fn fileira(
    face: Face,
    m: &Medidas,
    f: &FileiraLongitudinal,
    recuo: f64,
) -> Result<Esboco, ErroPeca> {
    let (a, b, comp, c, dt) = (
        m.largura_cm,
        m.altura_cm,
        m.comprimento_cm,
        m.cobrimento_cm,
        m.estribo_cm,
    );
    if comp - 2.0 * c - 2.0 * recuo < -FOLGA_CM {
        return Err(ErroPeca::NaoCabe);
    }
    let d = f.bitola.diametro_cm();
    let interna = c + dt; // face interna do estribo
    let sg = face.sinal();
    if a - 2.0 * interna - d < -FOLGA_CM || b - 2.0 * interna - d < -FOLGA_CM {
        return Err(ErroPeca::NaoCabe);
    }
    let (lo, hi) = if f.n == 1 {
        (0.0, 0.0)
    } else {
        (-a / 2.0 + interna + d / 2.0, a / 2.0 - interna - d / 2.0)
    };
    let (ini, passo) = linha(f.n, lo, hi);
    if f.n > 1 && passo < d - FOLGA_CM {
        return Err(ErroPeca::NaoCabe);
    }
    let brow = sg * (b / 2.0 - interna - d / 2.0);
    let (origem, eixo_x, eixo_y, receita) = match f.perna_cm {
        Some(perna) => {
            // a perna acaba antes do lado oposto do estribo (pela ponta, `b − 2c − 2Ø`)
            if perna > b - 2.0 * c - 2.0 * dt + FOLGA_CM {
                return Err(ErroPeca::PernaMaiorQueASecao);
            }
            // 1ª barra na ponta de onde +w parte (w = eixo_x × eixo_y)
            let a0 = if f.n == 1 {
                0.0
            } else if face == Face::Inferior {
                hi
            } else {
                lo
            };
            (
                [a0, brow + sg * d / 2.0 - sg * perna, c + recuo + d / 2.0],
                [0.0, sg, 0.0],
                [0.0, 0.0, 1.0],
                Receita::u(perna, comp - 2.0 * c - 2.0 * recuo, perna),
            )
        }
        None => (
            [ini, brow, c + recuo],
            [0.0, 0.0, 1.0],
            [0.0, -1.0, 0.0],
            Receita::reta(comp - 2.0 * c - 2.0 * recuo + m.espera_cm),
        ),
    };
    let raio =
        formato::raio_eixo_cm(f.bitola, m.aco, UsoDobra::Barra).map_err(ErroPeca::Formato)?;
    formato::eixo_plano(&receita, raio, d).map_err(ErroPeca::Formato)?;
    Ok(Esboco {
        papel: face.papel(),
        bitola: f.bitola,
        aco: m.aco,
        uso: UsoDobra::Barra,
        receita,
        origem,
        eixo_x,
        eixo_y,
        passo_cm: passo,
        n: f.n,
        cobrimento_cm: c,
    })
}

/// Pele: `n` barras retas por lado (`A−` e `A+`), entre a fileira de baixo e a de cima, em partes
/// iguais, com o eixo a `c + dt + d_pele/2` da face lateral.
fn pele(
    m: &Medidas,
    inferior: &FileiraLongitudinal,
    superior: &FileiraLongitudinal,
    p: &PedidoPele,
    recuo: f64,
) -> Result<Vec<Esboco>, ErroPeca> {
    let (a, b, comp, c, dt) = (
        m.largura_cm,
        m.altura_cm,
        m.comprimento_cm,
        m.cobrimento_cm,
        m.estribo_cm,
    );
    if comp - 2.0 * c - 2.0 * recuo < -FOLGA_CM {
        return Err(ErroPeca::NaoCabe);
    }
    let f = c + dt;
    let d_inf = inferior.bitola.diametro_cm();
    let d_sup = superior.bitola.diametro_cm();
    let dp = p.bitola.diametro_cm();
    let b_inf = -(b / 2.0 - f - d_inf / 2.0);
    let b_sup = b / 2.0 - f - d_sup / 2.0;
    let passo = (b_sup - b_inf) / (f64::from(p.n_por_lado) + 1.0);
    if passo < f64::max(dp, (dp + f64::max(d_inf, d_sup)) / 2.0) - FOLGA_CM {
        return Err(ErroPeca::NaoCabe);
    }
    let raio =
        formato::raio_eixo_cm(p.bitola, m.aco, UsoDobra::Barra).map_err(ErroPeca::Formato)?;
    let receita = Receita::reta(comp - 2.0 * c - 2.0 * recuo + m.espera_cm);
    formato::eixo_plano(&receita, raio, dp).map_err(ErroPeca::Formato)?;
    let passo_conjunto = if p.n_por_lado > 1 { passo } else { 0.0 };
    Ok([
        (PapelNaPeca::PeleAMenos, -1.0),
        (PapelNaPeca::PeleAMais, 1.0),
    ]
    .into_iter()
    .map(|(papel, sg)| Esboco {
        papel,
        bitola: p.bitola,
        aco: m.aco,
        uso: UsoDobra::Barra,
        receita: receita.clone(),
        origem: [sg * (a / 2.0 - f - dp / 2.0), b_inf + passo, c + recuo],
        eixo_x: [0.0, 0.0, 1.0],
        eixo_y: [1.0, 0.0, 0.0],
        passo_cm: passo_conjunto,
        n: p.n_por_lado,
        cobrimento_cm: c,
    })
    .collect())
}

/// Vetor 3D a partir de `[f64; 3]`.
fn vetor(v: [f64; 3]) -> Vetor3 {
    let [x, y, z] = v;
    Vetor3::novo(x, y, z)
}

/// `[f64; 3]` a partir de vetor 3D.
fn arranjo(v: Vetor3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// Leva um vetor do referencial local `(A, B, L)` ao 3D: `x·a + y·b + z·L`, com `L = a × b`.
fn leva_vetor(v: [f64; 3], a: Vetor3, b: Vetor3, l: Vetor3) -> Vetor3 {
    let [x, y, z] = v;
    Vetor3::novo(
        x * a.x + y * b.x + z * l.x,
        x * a.y + y * b.y + z * l.y,
        x * a.z + y * b.z + z * l.z,
    )
}

/// Leva o conjunto da conta local ao 3D: origem em metros (origem da pose mais o local em cm sobre
/// 100), eixos pelos vetores locais e distribuição com a origem já na 1ª barra.
fn leva(e: Esboco, pose: &PoseDoPrisma) -> ConjuntoDaPeca {
    let a = vetor(pose.a);
    let b = vetor(pose.b);
    let l = a.vetorial(b);
    let o = vetor(pose.origem_m);
    let p = leva_vetor(e.origem, a, b, l);
    let origem = Vetor3::novo(o.x + p.x / 100.0, o.y + p.y / 100.0, o.z + p.z / 100.0);
    ConjuntoDaPeca {
        papel: e.papel,
        novo: NovoConjunto {
            aco: e.aco,
            bitola: e.bitola,
            uso: e.uso,
            receita: e.receita,
            origem_m: arranjo(origem),
            eixo_x: arranjo(leva_vetor(e.eixo_x, a, b, l)),
            eixo_y: arranjo(leva_vetor(e.eixo_y, a, b, l)),
            distribuicao: Distribuicao {
                inicio_cm: 0.0,
                passo_cm: e.passo_cm,
                n: e.n,
            },
            cobrimento_cm: e.cobrimento_cm,
        },
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn estribos_pedido(bitola: Bitola, espacamento_cm: f64) -> PedidoEstribos {
        PedidoEstribos {
            aco: Aco::CA50,
            bitola,
            espacamento_cm,
            zona_inicio: None,
            zona_fim: None,
        }
    }

    fn zona_de(comprimento_cm: f64, espacamento_cm: f64) -> Option<ZonaDeEstribo> {
        Some(ZonaDeEstribo {
            comprimento_cm,
            espacamento_cm,
        })
    }

    fn fil(bitola: Bitola, n: u32, perna_cm: Option<f64>) -> Option<FileiraLongitudinal> {
        Some(FileiraLongitudinal {
            bitola,
            n,
            perna_cm,
        })
    }

    fn pedido_com(
        estribos: PedidoEstribos,
        inferior: Option<FileiraLongitudinal>,
        superior: Option<FileiraLongitudinal>,
        pele: Option<PedidoPele>,
        espera_cm: f64,
    ) -> PedidoPrisma {
        PedidoPrisma {
            aco: Aco::CA50,
            cobrimento_cm: 3.0,
            estribos,
            inferior,
            superior,
            pele,
            espera_cm,
        }
    }

    fn identidade() -> PoseDoPrisma {
        PoseDoPrisma {
            origem_m: [0.0, 0.0, 0.0],
            a: [1.0, 0.0, 0.0],
            b: [0.0, 1.0, 0.0],
        }
    }

    /// Caso base válido: 30×40×300, estribo Ø6,3 c/15, fileiras Ø12,5 × 2 sem perna.
    fn base() -> (Prisma, PedidoPrisma) {
        let prisma = Prisma {
            largura_cm: 30.0,
            altura_cm: 40.0,
            comprimento_cm: 300.0,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 15.0),
            fil(Bitola::D12_5, 2, None),
            fil(Bitola::D12_5, 2, None),
            None,
            0.0,
        );
        (prisma, pedido)
    }

    fn erro_de(prisma: &Prisma, pedido: &PedidoPrisma, pose: &PoseDoPrisma) -> Option<ErroPeca> {
        armar_prisma(prisma, pedido, pose).err()
    }

    /// Comprimento do eixo do conjunto, pelo motor de formatos (cm).
    fn comprimento_do_eixo(novo: &NovoConjunto) -> f64 {
        let raio = formato::raio_eixo_cm(novo.bitola, novo.aco, novo.uso).unwrap_or(f64::NAN);
        formato::eixo_plano(&novo.receita, raio, novo.bitola.diametro_cm())
            .map_or(f64::NAN, |e| e.comprimento_cm)
    }

    /// Posição ao longo de L (cm) de cada estribo, pela origem na 1ª barra e o passo.
    fn posicoes_estribos(conjs: &[ConjuntoDaPeca]) -> Vec<f64> {
        let mut out = Vec::new();
        for c in conjs.iter().filter(|c| {
            matches!(
                c.papel,
                PapelNaPeca::EstriboInicio | PapelNaPeca::EstriboMeio | PapelNaPeca::EstriboFim
            )
        }) {
            for k in 0..c.novo.distribuicao.n {
                out.push(c.novo.origem_m[2] * 100.0 + f64::from(k) * c.novo.distribuicao.passo_cm);
            }
        }
        out
    }

    fn conta_estribos(conjs: &[ConjuntoDaPeca], papel: PapelNaPeca) -> u32 {
        conjs
            .iter()
            .filter(|c| c.papel == papel)
            .map(|c| c.novo.distribuicao.n)
            .sum()
    }

    /// Pontos do eixo de cada barra do conjunto, no referencial local da peça, em cm.
    fn pontos_locais(conj: &ConjuntoDaPeca, pose: &PoseDoPrisma) -> Vec<[f64; 3]> {
        barras_locais(conj, pose).into_iter().flatten().collect()
    }

    /// Eixo de cada barra do conjunto (uma lista de pontos por barra), no referencial local, em cm.
    fn barras_locais(conj: &ConjuntoDaPeca, pose: &PoseDoPrisma) -> Vec<Vec<[f64; 3]>> {
        let novo = &conj.novo;
        let raio = formato::raio_eixo_cm(novo.bitola, novo.aco, novo.uso).unwrap_or(f64::NAN);
        let eixo = formato::eixo_plano(&novo.receita, raio, novo.bitola.diametro_cm());
        let pts = eixo.and_then(|e| e.polilinha(0.01)).unwrap_or_default();
        let a = vetor(pose.a);
        let b = vetor(pose.b);
        let l = a.vetorial(b);
        let o = vetor(pose.origem_m);
        let dif = Vetor3::novo(
            novo.origem_m[0] - o.x,
            novo.origem_m[1] - o.y,
            novo.origem_m[2] - o.z,
        );
        let origem = [
            dif.escalar(a) * 100.0,
            dif.escalar(b) * 100.0,
            dif.escalar(l) * 100.0,
        ];
        let ex_v = vetor(novo.eixo_x);
        let ey_v = vetor(novo.eixo_y);
        let ex = [ex_v.escalar(a), ex_v.escalar(b), ex_v.escalar(l)];
        let ey = [ey_v.escalar(a), ey_v.escalar(b), ey_v.escalar(l)];
        let w = arranjo(vetor(ex).vetorial(vetor(ey)));
        (0..novo.distribuicao.n)
            .map(|k| {
                let desloc = f64::from(k) * novo.distribuicao.passo_cm;
                pts.iter()
                    .map(|p| {
                        [0_usize, 1, 2]
                            .map(|i| origem[i] + desloc * w[i] + p.x * ex[i] + p.y * ey[i])
                    })
                    .collect()
            })
            .collect()
    }

    /// Pontos de uma barra até 60 cm de uma das faces (`L ≤ 60` ou `L ≥ comprimento − 60`),
    /// densificados a cada 0,25 cm, como em `amostra` do `varrer_prisma.py`.
    fn junto_das_pontas(bar: &[[f64; 3]], comprimento: f64) -> Vec<[f64; 3]> {
        let mut out = Vec::new();
        for par in bar.windows(2) {
            if let [p, q] = par {
                let len = (0..3).map(|i| (q[i] - p[i]).powi(2)).sum::<f64>().sqrt();
                let n = ((len / 0.25).ceil() as usize).max(1);
                for i in 0..=n {
                    let t = i as f64 / n as f64;
                    let s = [0_usize, 1, 2].map(|k| p[k] + (q[k] - p[k]) * t);
                    if s[2] <= 60.0 || s[2] >= comprimento - 60.0 {
                        out.push(s);
                    }
                }
            }
        }
        out
    }

    /// Distância (cm) de um ponto do eixo de uma barra em U à superfície de uma reta finita ao longo
    /// de L, com pontas chatas (`folga` do `varrer_prisma.py`). A reta é `(x, y)` com `L` de `z0` a `z1`.
    fn folga_reta(reta: (f64, f64, f64, f64, f64), q: [f64; 3], raio_q: f64) -> f64 {
        let (x, y, z0, z1, raio) = reta;
        let e = (z0 - q[2]).max(q[2] - z1).max(0.0);
        let rho = ((q[0] - x).powi(2) + (q[1] - y).powi(2)).sqrt();
        (e * e + (rho - raio).max(0.0).powi(2)).sqrt() - raio_q
    }

    /// Confere que o ponto do eixo fica dentro da peça com o cobrimento (eixo a `d/2` da face).
    fn dentro(p: [f64; 3], prisma: &Prisma, c: f64, d: f64, espera: f64) {
        let tol_cm = 1e-6;
        let meia_a = prisma.largura_cm / 2.0 - c - d / 2.0 + tol_cm;
        let meia_b = prisma.altura_cm / 2.0 - c - d / 2.0 + tol_cm;
        let fim = prisma.comprimento_cm - c + espera + tol_cm;
        assert!(p[0].abs() <= meia_a, "A fora da peça: {p:?}");
        assert!(p[1].abs() <= meia_b, "B fora da peça: {p:?}");
        assert!(p[2] >= c - tol_cm && p[2] <= fim, "L fora da peça: {p:?}");
    }

    #[test]
    fn caso_p1_pilar_simples() {
        // casos_prisma.txt P1: 30×40×300, c 3, Ø6,3 c/15, fileiras Ø12,5 × 2
        let (prisma, pedido) = base();
        let conjs = armar_prisma(&prisma, &pedido, &identidade()).expect("P1");
        assert_eq!(conjs.len(), 3);
        let meio = conjs.first().expect("estribo");
        assert_eq!(meio.papel, PapelNaPeca::EstriboMeio);
        assert_eq!(meio.novo.distribuicao.n, 21);
        assert!((meio.novo.distribuicao.passo_cm - 14.6685).abs() <= 1e-4);
        assert!((comprimento_do_eixo(&meio.novo) - 125.2752).abs() <= 0.05);
    }

    #[test]
    fn caso_p2_zonas_pele_e_espera() {
        // P2: 40×60×300, Ø8 c/20, zonas 50 c/10 nas duas pontas; fileiras Ø16 × 3 com espera 80;
        // pele Ø16 × 2 por lado
        let prisma = Prisma {
            largura_cm: 40.0,
            altura_cm: 60.0,
            comprimento_cm: 300.0,
        };
        let mut est = estribos_pedido(Bitola::D8, 20.0);
        est.zona_inicio = zona_de(50.0, 10.0);
        est.zona_fim = zona_de(50.0, 10.0);
        let pedido = pedido_com(
            est,
            fil(Bitola::D16, 3, None),
            fil(Bitola::D16, 3, None),
            Some(PedidoPele {
                bitola: Bitola::D16,
                n_por_lado: 2,
            }),
            80.0,
        );
        let conjs = armar_prisma(&prisma, &pedido, &identidade()).expect("P2");
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboInicio), 6);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboMeio), 9);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboFim), 6);
        let meio = conjs
            .iter()
            .find(|c| c.papel == PapelNaPeca::EstriboMeio)
            .expect("meio");
        assert!((meio.novo.origem_m[2] * 100.0 - 72.72).abs() <= 1e-4);
        assert!((meio.novo.distribuicao.passo_cm - 19.32).abs() <= 1e-4);
        let inf = conjs
            .iter()
            .find(|c| c.papel == PapelNaPeca::Inferior)
            .expect("inferior");
        assert!((comprimento_do_eixo(&inf.novo) - 374.0).abs() <= 0.05);
        assert_eq!(
            conjs
                .iter()
                .filter(|c| matches!(c.papel, PapelNaPeca::PeleAMenos | PapelNaPeca::PeleAMais))
                .count(),
            2
        );
    }

    #[test]
    fn caso_v1_pernas_e_pele() {
        // V1: 20×50×500, c 3, Ø6,3, zonas 80 c/8 nas duas pontas, s 15; inferior 3Ø16 perna 30,
        // superior 2Ø10 perna 30; pele 2 por lado Ø8
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 50.0,
            comprimento_cm: 500.0,
        };
        let mut est = estribos_pedido(Bitola::D6_3, 15.0);
        est.zona_inicio = zona_de(80.0, 8.0);
        est.zona_fim = zona_de(80.0, 8.0);
        let pedido = pedido_com(
            est,
            fil(Bitola::D16, 3, Some(30.0)),
            fil(Bitola::D10, 2, Some(30.0)),
            Some(PedidoPele {
                bitola: Bitola::D8,
                n_por_lado: 2,
            }),
            0.0,
        );
        let conjs = armar_prisma(&prisma, &pedido, &identidade()).expect("V1");
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboInicio), 11);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboMeio), 22);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboFim), 11);
        let inf = conjs
            .iter()
            .find(|c| c.papel == PapelNaPeca::Inferior)
            .expect("inferior");
        assert!((comprimento_do_eixo(&inf.novo) - 546.6796).abs() <= 0.05);
        assert!((inf.novo.distribuicao.passo_cm - 5.57).abs() <= 1e-4);
        assert!((inf.novo.origem_m[2] * 100.0 - 3.8).abs() <= 1e-4);
        assert_eq!(conjs.len(), 3 + 4);
        // recuo (regra nova): a superior em U começa em L = 9,9 (c + Ø_inf + r + Ø/2) e tem corpo de
        // 481,2; a pele começa em L = 13,4 e tem 473,2 (recuo da superior + Ø + r da própria)
        let sup = conjs
            .iter()
            .find(|c| c.papel == PapelNaPeca::Superior)
            .expect("superior");
        assert!((sup.novo.origem_m[2] * 100.0 - 9.9).abs() <= 1e-4);
        assert_eq!(sup.novo.receita.cotas_cm.len(), 3);
        assert!((sup.novo.receita.cotas_cm[1] - 481.2).abs() <= 1e-4);
        assert!((comprimento_do_eixo(&sup.novo) - 536.6248).abs() <= 0.05);
        for pele in conjs
            .iter()
            .filter(|c| matches!(c.papel, PapelNaPeca::PeleAMenos | PapelNaPeca::PeleAMais))
        {
            assert!((pele.novo.origem_m[2] * 100.0 - 13.4).abs() <= 1e-4);
            assert!((pele.novo.receita.cotas_cm[0] - 473.2).abs() <= 1e-4);
        }
    }

    /// Estribos da peça, com a distância entre estribos vizinhos (mínima e máxima), em cm.
    fn vaos_dos_estribos(conjs: &[ConjuntoDaPeca]) -> (f64, f64) {
        let mut pos = posicoes_estribos(conjs);
        pos.sort_by(f64::total_cmp);
        let vaos: Vec<f64> = pos.windows(2).map(|w| w[1] - w[0]).collect();
        let min = vaos.iter().copied().fold(f64::INFINITY, f64::min);
        let max = vaos.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (min, max)
    }

    #[test]
    fn caso_v4_zonas_quase_se_tocam() {
        // V4: 20×40×107, c 3, Ø6,3, zonas 50 c/10 nas duas pontas. A sobra de 0,37 cm é menor que Ø:
        // é junção, e a zona do fim perde o 1º estribo
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 40.0,
            comprimento_cm: 107.0,
        };
        let mut est = estribos_pedido(Bitola::D6_3, 15.0);
        est.zona_inicio = zona_de(50.0, 10.0);
        est.zona_fim = zona_de(50.0, 10.0);
        let pedido = pedido_com(est, fil(Bitola::D10, 2, None), None, None, 0.0);
        let conjs = armar_prisma(&prisma, &pedido, &identidade()).expect("V4");
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboInicio), 6);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboMeio), 0);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboFim), 5);
        let pos = posicoes_estribos(&conjs);
        let ultimo = pos.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!((ultimo - 103.685).abs() <= 1e-4);
        let (_, maior) = vaos_dos_estribos(&conjs);
        assert!((maior - 10.37).abs() <= 1e-4);
    }

    #[test]
    fn caso_v5_sobra_de_um_centimetro_cabe_o_vao() {
        // V5: 20×40×107,63, mesmas zonas: sobra de 1 cm entre as zonas, que cabe um vão de 1 cm
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 40.0,
            comprimento_cm: 107.63,
        };
        let mut est = estribos_pedido(Bitola::D6_3, 15.0);
        est.zona_inicio = zona_de(50.0, 10.0);
        est.zona_fim = zona_de(50.0, 10.0);
        let pedido = pedido_com(est, fil(Bitola::D10, 2, None), None, None, 0.0);
        let conjs = armar_prisma(&prisma, &pedido, &identidade()).expect("V5");
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboInicio), 6);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboFim), 6);
        assert_eq!(conjs.len(), 2 + 1);
        let (menor, _) = vaos_dos_estribos(&conjs);
        assert!((menor - 1.0).abs() <= 1e-4);
        let pos = posicoes_estribos(&conjs);
        assert_eq!(pos.len(), 12);
    }

    #[test]
    fn caso_v6_so_a_superior_em_u_faz_a_inferior_recuar() {
        // V6: 20×50×400, c 3, Ø6,3 c/15; inferior 2Ø12,5 reta; superior 2Ø10 com perna 25; pele 1Ø8.
        // A inferior e a pele começam em L = 7,0 (recuo 4,0 = Ø10 + r), com corpo de 386
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 50.0,
            comprimento_cm: 400.0,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 15.0),
            fil(Bitola::D12_5, 2, None),
            fil(Bitola::D10, 2, Some(25.0)),
            Some(PedidoPele {
                bitola: Bitola::D8,
                n_por_lado: 1,
            }),
            0.0,
        );
        let conjs = armar_prisma(&prisma, &pedido, &identidade()).expect("V6");
        let inf = conjs
            .iter()
            .find(|c| c.papel == PapelNaPeca::Inferior)
            .expect("inferior");
        assert!((inf.novo.origem_m[2] * 100.0 - 7.0).abs() <= 1e-4);
        assert!((inf.novo.receita.cotas_cm[0] - 386.0).abs() <= 1e-4);
        for pele in conjs
            .iter()
            .filter(|c| matches!(c.papel, PapelNaPeca::PeleAMenos | PapelNaPeca::PeleAMais))
        {
            assert!((pele.novo.origem_m[2] * 100.0 - 7.0).abs() <= 1e-4);
            assert!((pele.novo.receita.cotas_cm[0] - 386.0).abs() <= 1e-4);
        }
        // a superior em U não recua: começa em c + Ø/2
        let sup = conjs
            .iter()
            .find(|c| c.papel == PapelNaPeca::Superior)
            .expect("superior");
        assert!((sup.novo.origem_m[2] * 100.0 - 3.5).abs() <= 1e-4);
    }

    #[test]
    fn caso_v7_so_a_inferior_em_u_faz_a_superior_recuar() {
        // V7: 20×50×400; inferior 2Ø16 perna 25; superior 2Ø10 reta. A superior começa em L = 9,4
        // (recuo 6,4 = Ø16 + r), com corpo de 381,2
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 50.0,
            comprimento_cm: 400.0,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 15.0),
            fil(Bitola::D16, 2, Some(25.0)),
            fil(Bitola::D10, 2, None),
            None,
            0.0,
        );
        let conjs = armar_prisma(&prisma, &pedido, &identidade()).expect("V7");
        let sup = conjs
            .iter()
            .find(|c| c.papel == PapelNaPeca::Superior)
            .expect("superior");
        assert!((sup.novo.origem_m[2] * 100.0 - 9.4).abs() <= 1e-4);
        assert!((sup.novo.receita.cotas_cm[0] - 381.2).abs() <= 1e-4);
        assert!((comprimento_do_eixo(&sup.novo) - 381.2).abs() <= 0.05);
    }

    #[test]
    fn caso_r1_espacamento_menor_que_o_diametro_nao_cabe() {
        // R1: 20×40×100, estribo Ø6,3 c/0,2: o passo é menor que o diâmetro
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 40.0,
            comprimento_cm: 100.0,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 0.2),
            fil(Bitola::D10, 2, None),
            None,
            None,
            0.0,
        );
        assert_eq!(
            erro_de(&prisma, &pedido, &identidade()),
            Some(ErroPeca::NaoCabe)
        );
    }

    #[test]
    fn caso_r2_peca_curtissima_nao_cabe() {
        // R2: 20×40×6,9: a sobra de 0,27 cm vira dois estribos a 0,27 cm, menos que Ø
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 40.0,
            comprimento_cm: 6.9,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 15.0),
            fil(Bitola::D10, 2, None),
            None,
            None,
            0.0,
        );
        assert_eq!(
            erro_de(&prisma, &pedido, &identidade()),
            Some(ErroPeca::NaoCabe)
        );
    }

    #[test]
    fn caso_r3_zona_minuscula_nao_cabe() {
        // R3: 20×40×300, zona de 0,2 cm com passo 10: dois estribos a 0,2 cm, menos que Ø
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 40.0,
            comprimento_cm: 300.0,
        };
        let mut est = estribos_pedido(Bitola::D6_3, 15.0);
        est.zona_inicio = zona_de(0.2, 10.0);
        let pedido = pedido_com(est, fil(Bitola::D10, 2, None), None, None, 0.0);
        assert_eq!(
            erro_de(&prisma, &pedido, &identidade()),
            Some(ErroPeca::NaoCabe)
        );
    }

    #[test]
    fn caso_r4_perna_passa_do_novo_limite() {
        // R4: 20×50×500, c 3, Ø6,3: o limite novo é b − 2c − 2Ø = 42,74 cm; a perna 43,5 passa
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 50.0,
            comprimento_cm: 500.0,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 15.0),
            fil(Bitola::D16, 2, Some(43.5)),
            None,
            None,
            0.0,
        );
        assert_eq!(
            erro_de(&prisma, &pedido, &identidade()),
            Some(ErroPeca::PernaMaiorQueASecao)
        );
    }

    #[test]
    fn pose_com_norma_1_0000009_e_recusada() {
        // |a| = |b| = 1,0000009 passam em `unitario` (a menos de tol::HV), mas L = a × b sai com norma
        // 1,0000018, fora de tol::HV: o registro recusaria, então a função recusa antes
        let (prisma, pedido) = base();
        let pose = PoseDoPrisma {
            origem_m: [0.0, 0.0, 0.0],
            a: [1.000_000_9, 0.0, 0.0],
            b: [0.0, 1.000_000_9, 0.0],
        };
        assert_eq!(
            erro_de(&prisma, &pedido, &pose),
            Some(ErroPeca::ValorInvalido)
        );
    }

    #[test]
    fn corpo_que_some_com_o_recuo_nao_cabe() {
        // 20×50×20: a superior em U (perna 15, Ø20) faz a inferior reta recuar Ø + r = 2 + 9 = 11 cm
        // de cada lado (Ø20 tem pino 8Ø); o corpo fica com 20 − 6 − 22 < 0
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 50.0,
            comprimento_cm: 20.0,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 15.0),
            fil(Bitola::D16, 2, None),
            fil(Bitola::D20, 2, Some(15.0)),
            None,
            0.0,
        );
        assert_eq!(
            erro_de(&prisma, &pedido, &identidade()),
            Some(ErroPeca::NaoCabe)
        );
    }

    #[test]
    fn caso_v2_uma_zona_e_vao_que_nao_fecha() {
        // V2: 25×60×437, c 2,5, Ø5 c/17, zona do início 63 c/9; inferior 1Ø20 (fica no meio),
        // superior 4Ø12,5
        let prisma = Prisma {
            largura_cm: 25.0,
            altura_cm: 60.0,
            comprimento_cm: 437.0,
        };
        let mut est = estribos_pedido(Bitola::D5, 17.0);
        est.zona_inicio = zona_de(63.0, 9.0);
        let pedido = PedidoPrisma {
            cobrimento_cm: 2.5,
            ..pedido_com(
                est,
                fil(Bitola::D20, 1, None),
                fil(Bitola::D12_5, 4, None),
                None,
                0.0,
            )
        };
        let conjs = armar_prisma(&prisma, &pedido, &identidade()).expect("V2");
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboInicio), 8);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboMeio), 22);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboFim), 0);
        let pos = posicoes_estribos(&conjs);
        let ultimo = pos.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!((ultimo - 434.25).abs() <= 1e-4);
        // n = 1 em fileira fica no meio da largura
        let inf = conjs
            .iter()
            .find(|c| c.papel == PapelNaPeca::Inferior)
            .expect("inferior");
        assert!(inf.novo.origem_m[0].abs() <= 1e-12);
        assert!((inf.novo.origem_m[1] * 100.0 + 26.0).abs() <= 1e-9);
    }

    #[test]
    fn caso_v3_zonas_que_se_tocam_nao_repetem_a_juncao() {
        // V3: 20×40×106,63, c 3, Ø6,3 c/15, zonas 50 c/10 nas duas pontas, que tomam a peça toda
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 40.0,
            comprimento_cm: 106.63,
        };
        let mut est = estribos_pedido(Bitola::D6_3, 15.0);
        est.zona_inicio = zona_de(50.0, 10.0);
        est.zona_fim = zona_de(50.0, 10.0);
        let pedido = pedido_com(est, fil(Bitola::D10, 2, None), None, None, 0.0);
        let conjs = armar_prisma(&prisma, &pedido, &identidade());
        // sem superior, a fileira inferior basta: a V3 do protótipo tem só a inferior
        let conjs = conjs.expect("V3");
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboInicio), 6);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboMeio), 0);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboFim), 5);
        let pos = posicoes_estribos(&conjs);
        let ultimo = pos.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!((ultimo - 103.315).abs() <= 1e-4);
        assert_eq!(pos.len(), 11);
    }

    #[test]
    fn cada_variante_de_erro_e_alcancada() {
        let (prisma, pedido) = base();
        // ValorInvalido: dimensão zero
        let zero = Prisma {
            largura_cm: 0.0,
            ..prisma
        };
        assert_eq!(
            erro_de(&zero, &pedido, &identidade()),
            Some(ErroPeca::ValorInvalido)
        );
        // NaoCabe: fileiras que se sobrepõem
        let grossas = Prisma {
            altura_cm: 10.0,
            ..prisma
        };
        let sobrepostas = pedido_com(
            pedido.estribos,
            fil(Bitola::D20, 1, None),
            fil(Bitola::D20, 1, None),
            None,
            0.0,
        );
        assert_eq!(
            erro_de(&grossas, &sobrepostas, &identidade()),
            Some(ErroPeca::NaoCabe)
        );
        // NaoCabe: fileira que não cabe lado a lado
        let apertada = pedido_com(pedido.estribos, fil(Bitola::D20, 12, None), None, None, 0.0);
        assert_eq!(
            erro_de(&prisma, &apertada, &identidade()),
            Some(ErroPeca::NaoCabe)
        );
        // EstriboPequeno: o gancho não cabe no estribo de 2 cm de lado
        let pequena = Prisma {
            largura_cm: 3.0,
            altura_cm: 3.0,
            comprimento_cm: 300.0,
        };
        let estribo_dez = pedido_com(estribos_pedido(Bitola::D10, 15.0), None, None, None, 0.0);
        let pedido_pequeno = PedidoPrisma {
            cobrimento_cm: 0.5,
            ..estribo_dez
        };
        assert_eq!(
            erro_de(&pequena, &pedido_pequeno, &identidade()),
            Some(ErroPeca::EstriboPequeno)
        );
        // ZonasMaioresQueAPeca: as duas zonas somam mais que a peça
        let mut est = estribos_pedido(Bitola::D6_3, 15.0);
        est.zona_inicio = zona_de(200.0, 10.0);
        est.zona_fim = zona_de(200.0, 10.0);
        let zonas = pedido_com(est, None, None, None, 0.0);
        assert_eq!(
            erro_de(&prisma, &zonas, &identidade()),
            Some(ErroPeca::ZonasMaioresQueAPeca)
        );
        // PernaMaiorQueASecao: perna 40 numa seção de 30 cm de altura
        let perna = pedido_com(
            pedido.estribos,
            fil(Bitola::D12_5, 2, Some(40.0)),
            None,
            None,
            0.0,
        );
        let quadrada = Prisma {
            largura_cm: 30.0,
            altura_cm: 30.0,
            comprimento_cm: 300.0,
        };
        assert_eq!(
            erro_de(&quadrada, &perna, &identidade()),
            Some(ErroPeca::PernaMaiorQueASecao)
        );
        // MuitasBarras: espaçamento minúsculo gera mais barras que o teto
        let minusculo = pedido_com(estribos_pedido(Bitola::D6_3, 0.001), None, None, None, 0.0);
        assert_eq!(
            erro_de(&prisma, &minusculo, &identidade()),
            Some(ErroPeca::MuitasBarras)
        );
        // Formato: estribo de CA-60 com Ø12,5 não tem pino na norma
        let mut sem_pino = estribos_pedido(Bitola::D12_5, 15.0);
        sem_pino.aco = Aco::CA60;
        let formato_erro = pedido_com(sem_pino, None, None, None, 0.0);
        assert_eq!(
            erro_de(&prisma, &formato_erro, &identidade()),
            Some(ErroPeca::Formato(ErroFormato::SemPinoNaNorma))
        );
    }

    #[test]
    fn valor_invalido_em_cada_regra() {
        let (prisma, pedido) = base();
        let casos: Vec<(&str, Prisma, PedidoPrisma, PoseDoPrisma)> = vec![
            (
                "largura NaN",
                Prisma {
                    largura_cm: f64::NAN,
                    ..prisma
                },
                pedido,
                identidade(),
            ),
            (
                "comprimento negativo",
                Prisma {
                    comprimento_cm: -1.0,
                    ..prisma
                },
                pedido,
                identidade(),
            ),
            (
                "cobrimento zero",
                prisma,
                PedidoPrisma {
                    cobrimento_cm: 0.0,
                    ..pedido
                },
                identidade(),
            ),
            (
                "espaçamento zero",
                prisma,
                PedidoPrisma {
                    estribos: PedidoEstribos {
                        espacamento_cm: 0.0,
                        ..pedido.estribos
                    },
                    ..pedido
                },
                identidade(),
            ),
            (
                "zona sem comprimento",
                prisma,
                PedidoPrisma {
                    estribos: PedidoEstribos {
                        zona_inicio: zona_de(0.0, 10.0),
                        ..pedido.estribos
                    },
                    ..pedido
                },
                identidade(),
            ),
            (
                "zona sem espaçamento",
                prisma,
                PedidoPrisma {
                    estribos: PedidoEstribos {
                        zona_fim: zona_de(50.0, 0.0),
                        ..pedido.estribos
                    },
                    ..pedido
                },
                identidade(),
            ),
            (
                "fileira sem barra",
                prisma,
                PedidoPrisma {
                    inferior: fil(Bitola::D12_5, 0, None),
                    ..pedido
                },
                identidade(),
            ),
            (
                "perna negativa",
                prisma,
                PedidoPrisma {
                    inferior: fil(Bitola::D12_5, 2, Some(-5.0)),
                    ..pedido
                },
                identidade(),
            ),
            (
                "espera negativa",
                prisma,
                PedidoPrisma {
                    espera_cm: -1.0,
                    ..pedido
                },
                identidade(),
            ),
            (
                "espera com perna",
                prisma,
                PedidoPrisma {
                    inferior: fil(Bitola::D12_5, 2, Some(15.0)),
                    espera_cm: 10.0,
                    ..pedido
                },
                identidade(),
            ),
            (
                "pele sem as duas fileiras",
                prisma,
                PedidoPrisma {
                    superior: None,
                    pele: Some(PedidoPele {
                        bitola: Bitola::D8,
                        n_por_lado: 1,
                    }),
                    ..pedido
                },
                identidade(),
            ),
            (
                "pele com zero barras",
                prisma,
                PedidoPrisma {
                    pele: Some(PedidoPele {
                        bitola: Bitola::D8,
                        n_por_lado: 0,
                    }),
                    ..pedido
                },
                identidade(),
            ),
            (
                "eixo A não unitário",
                prisma,
                pedido,
                PoseDoPrisma {
                    a: [2.0, 0.0, 0.0],
                    ..identidade()
                },
            ),
            (
                "eixos A e B não perpendiculares",
                prisma,
                pedido,
                PoseDoPrisma {
                    b: [0.5, 0.75_f64.sqrt(), 0.0],
                    ..identidade()
                },
            ),
            (
                "origem infinita",
                prisma,
                pedido,
                PoseDoPrisma {
                    origem_m: [f64::INFINITY, 0.0, 0.0],
                    ..identidade()
                },
            ),
        ];
        for (nome, pr, pd, pose) in &casos {
            assert_eq!(
                erro_de(pr, pd, pose),
                Some(ErroPeca::ValorInvalido),
                "{nome}"
            );
        }
    }

    #[test]
    fn pilar_girado_30_graus_fica_dentro_com_cobrimento() {
        let t = 30.0_f64.to_radians();
        let pose = PoseDoPrisma {
            origem_m: [10.0, 20.0, 5.0],
            a: [t.cos(), t.sin(), 0.0],
            b: [-t.sin(), t.cos(), 0.0],
        };
        let prisma = Prisma {
            largura_cm: 30.0,
            altura_cm: 40.0,
            comprimento_cm: 300.0,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 15.0),
            fil(Bitola::D12_5, 3, Some(15.0)),
            fil(Bitola::D12_5, 2, None),
            Some(PedidoPele {
                bitola: Bitola::D8,
                n_por_lado: 1,
            }),
            0.0,
        );
        let conjs = armar_prisma(&prisma, &pedido, &pose).expect("pilar girado");
        // 1 estribo (sem zonas), inferior, superior e 2 de pele
        assert_eq!(conjs.len(), 5);
        for conj in &conjs {
            let d = conj.novo.bitola.diametro_cm();
            for p in pontos_locais(conj, &pose) {
                dentro(p, &prisma, 3.0, d, 0.0);
            }
        }
    }

    #[test]
    fn viga_inclinada_com_a_em_z_x_l_fica_dentro() {
        // L = (0,6; 0; 0,8); A = Z × L; B = L × A (sobe)
        let a = [0.0, 1.0, 0.0];
        let b = [-0.8, 0.0, 0.6];
        let pose = PoseDoPrisma {
            origem_m: [1.0, 2.0, 3.0],
            a,
            b,
        };
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 50.0,
            comprimento_cm: 500.0,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 15.0),
            fil(Bitola::D16, 3, Some(15.0)),
            fil(Bitola::D10, 2, None),
            Some(PedidoPele {
                bitola: Bitola::D8,
                n_por_lado: 2,
            }),
            0.0,
        );
        let conjs = armar_prisma(&prisma, &pedido, &pose).expect("viga inclinada");
        for conj in &conjs {
            let d = conj.novo.bitola.diametro_cm();
            for p in pontos_locais(conj, &pose) {
                dentro(p, &prisma, 3.0, d, 0.0);
            }
        }
    }

    #[test]
    fn zonas_que_enchem_o_estribo_inteiro_cabem() {
        // as duas zonas somam D (293,37 cm): a peça comporta, e a junção sai sem erro
        let (prisma, _) = base();
        let mut est = estribos_pedido(Bitola::D6_3, 15.0);
        est.zona_inicio = zona_de(146.685, 10.0);
        est.zona_fim = zona_de(146.685, 10.0);
        let pd = pedido_com(est, None, None, None, 0.0);
        assert!(armar_prisma(&prisma, &pd, &identidade()).is_ok());
    }

    #[test]
    fn juncao_de_zona_fim_com_duas_barras_mantem_o_passo() {
        // D = 70 cm: zona do início 50 c/10 e zona do fim 20 c/10 tomam tudo; a junção sai uma vez
        // e a zona do fim tem 2 barras com passo 10 (a última cai em x1 = 73,315)
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 40.0,
            comprimento_cm: 76.63,
        };
        let mut est = estribos_pedido(Bitola::D6_3, 15.0);
        est.zona_inicio = zona_de(50.0, 10.0);
        est.zona_fim = zona_de(20.0, 10.0);
        let pd = pedido_com(est, fil(Bitola::D10, 2, None), None, None, 0.0);
        let conjs = armar_prisma(&prisma, &pd, &identidade()).expect("junção");
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboInicio), 6);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboMeio), 0);
        assert_eq!(conta_estribos(&conjs, PapelNaPeca::EstriboFim), 2);
        let fim = conjs
            .iter()
            .find(|c| c.papel == PapelNaPeca::EstriboFim)
            .expect("fim");
        assert!((fim.novo.origem_m[2] * 100.0 - 63.315).abs() <= 1e-4);
        assert!((fim.novo.distribuicao.passo_cm - 10.0).abs() <= 1e-4);
        let pos = posicoes_estribos(&conjs);
        let ultimo = pos.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!((ultimo - 73.315).abs() <= 1e-4);
    }

    #[test]
    fn perna_no_limite_da_secao() {
        // seção 30 cm de altura: o limite é b − 2c − 2Ø = 30 − 6 − 1,26 = 22,74 cm (antes era − Ø)
        let prisma = Prisma {
            largura_cm: 30.0,
            altura_cm: 30.0,
            comprimento_cm: 300.0,
        };
        let estribos = estribos_pedido(Bitola::D6_3, 15.0);
        let com_perna = |perna: f64| {
            pedido_com(
                estribos,
                fil(Bitola::D12_5, 2, Some(perna)),
                None,
                None,
                0.0,
            )
        };
        assert_eq!(
            erro_de(&prisma, &com_perna(22.9), &identidade()),
            Some(ErroPeca::PernaMaiorQueASecao)
        );
        assert!(armar_prisma(&prisma, &com_perna(22.7), &identidade()).is_ok());
    }

    #[test]
    fn pele_recusa_pelo_maior_diametro_das_fileiras() {
        // b = 30, c = 3, dt = 0,5: fileiras Ø20 (inferior) e Ø8 (superior). A pele de 20 barras por
        // lado tem passo 1,029 cm: abaixo de (Ø_pele + maior Ø)/2 = 1,4 cm, mesmo com o menor
        // diâmetro dando 0,8 cm
        let prisma = Prisma {
            largura_cm: 30.0,
            altura_cm: 30.0,
            comprimento_cm: 300.0,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D5, 15.0),
            fil(Bitola::D20, 1, None),
            fil(Bitola::D8, 1, None),
            Some(PedidoPele {
                bitola: Bitola::D8,
                n_por_lado: 20,
            }),
            0.0,
        );
        assert_eq!(
            erro_de(&prisma, &pedido, &identidade()),
            Some(ErroPeca::NaoCabe)
        );
    }

    #[test]
    fn passo_menor_que_o_diametro_nao_cabe_mesmo_acima_da_metade() {
        // 20×40×107,63 sem zonas, passo de 0,5 cm com Ø6,3 (0,63 cm): mais que Ø/2, menos que Ø
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 40.0,
            comprimento_cm: 107.63,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 0.5),
            fil(Bitola::D10, 2, None),
            None,
            None,
            0.0,
        );
        assert_eq!(
            erro_de(&prisma, &pedido, &identidade()),
            Some(ErroPeca::NaoCabe)
        );
    }

    #[test]
    fn meio_colado_na_zona_nao_cabe() {
        // V5 (20×40×107,63, zonas 50 c/10) com o meio a 0,6 cm: a sobra de 1 cm vira dois vãos de
        // 0,5 cm, menos que Ø (0,63 cm), e o 1º do meio fica colado no último da zona do início
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 40.0,
            comprimento_cm: 107.63,
        };
        let mut est = estribos_pedido(Bitola::D6_3, 0.6);
        est.zona_inicio = zona_de(50.0, 10.0);
        est.zona_fim = zona_de(50.0, 10.0);
        let pedido = pedido_com(est, fil(Bitola::D10, 2, None), None, None, 0.0);
        assert_eq!(
            erro_de(&prisma, &pedido, &identidade()),
            Some(ErroPeca::NaoCabe)
        );
    }

    #[test]
    fn perna_da_superior_em_u_para_antes_do_corpo_da_inferior() {
        // 40×30×300, c 5, estribo Ø6,3: as duas fileiras em U. A perna da superior tem de caber em
        // b − 2(c + Ø) − Ø_inf = 30 − 11,26 − 1,6 = 17,14 cm (o limite da própria superior é 18,74)
        let prisma = Prisma {
            largura_cm: 40.0,
            altura_cm: 30.0,
            comprimento_cm: 300.0,
        };
        let com_perna_sup = |perna: f64| {
            let pedido = PedidoPrisma {
                cobrimento_cm: 5.0,
                ..pedido_com(
                    estribos_pedido(Bitola::D6_3, 15.0),
                    fil(Bitola::D16, 2, Some(17.0)),
                    fil(Bitola::D12_5, 1, Some(perna)),
                    None,
                    0.0,
                )
            };
            erro_de(&prisma, &pedido, &identidade())
        };
        assert_eq!(com_perna_sup(17.3), Some(ErroPeca::PernaMaiorQueASecao));
        assert_eq!(com_perna_sup(17.0), None);
    }

    #[test]
    fn corpo_da_pele_que_some_com_o_recuo_nao_cabe() {
        // 20×50×26 com as duas fileiras em U: a superior ainda tem corpo (26 − 6 − 12,8 = 7,2, que
        // as dobras comportam), mas a pele recua 10,4 (Ø10 + r) e o corpo dela fica com
        // 26 − 6 − 20,8 = −0,8 < 0
        let prisma = Prisma {
            largura_cm: 20.0,
            altura_cm: 50.0,
            comprimento_cm: 26.0,
        };
        let pedido = pedido_com(
            estribos_pedido(Bitola::D6_3, 15.0),
            fil(Bitola::D16, 2, Some(30.0)),
            fil(Bitola::D10, 2, Some(30.0)),
            Some(PedidoPele {
                bitola: Bitola::D8,
                n_por_lado: 1,
            }),
            0.0,
        );
        assert_eq!(
            erro_de(&prisma, &pedido, &identidade()),
            Some(ErroPeca::NaoCabe)
        );
    }

    /// Peças com pernas e pele para o teste de choque: 0 = V1, 1 = V6, 2 = V7, e três a mais (3 a 5).
    fn peca_do_choque(k: usize) -> (Prisma, PedidoPrisma) {
        let prisma = |a: f64, b: f64, c: f64| Prisma {
            largura_cm: a,
            altura_cm: b,
            comprimento_cm: c,
        };
        let pele = |bitola: Bitola, n: u32| {
            Some(PedidoPele {
                bitola,
                n_por_lado: n,
            })
        };
        match k {
            0 => {
                let mut est = estribos_pedido(Bitola::D6_3, 15.0);
                est.zona_inicio = zona_de(80.0, 8.0);
                est.zona_fim = zona_de(80.0, 8.0);
                (
                    prisma(20.0, 50.0, 500.0),
                    pedido_com(
                        est,
                        fil(Bitola::D16, 3, Some(30.0)),
                        fil(Bitola::D10, 2, Some(30.0)),
                        pele(Bitola::D8, 2),
                        0.0,
                    ),
                )
            }
            1 => (
                prisma(20.0, 50.0, 400.0),
                pedido_com(
                    estribos_pedido(Bitola::D6_3, 15.0),
                    fil(Bitola::D12_5, 2, None),
                    fil(Bitola::D10, 2, Some(25.0)),
                    pele(Bitola::D8, 1),
                    0.0,
                ),
            ),
            2 => (
                prisma(20.0, 50.0, 400.0),
                pedido_com(
                    estribos_pedido(Bitola::D6_3, 15.0),
                    fil(Bitola::D16, 2, Some(25.0)),
                    fil(Bitola::D10, 2, None),
                    None,
                    0.0,
                ),
            ),
            3 => (
                prisma(30.0, 40.0, 300.0),
                pedido_com(
                    estribos_pedido(Bitola::D6_3, 15.0),
                    fil(Bitola::D12_5, 3, Some(20.0)),
                    fil(Bitola::D12_5, 3, Some(20.0)),
                    pele(Bitola::D8, 2),
                    0.0,
                ),
            ),
            4 => {
                let mut est = estribos_pedido(Bitola::D8, 20.0);
                est.zona_inicio = zona_de(60.0, 10.0);
                est.zona_fim = zona_de(60.0, 10.0);
                (
                    prisma(25.0, 60.0, 400.0),
                    PedidoPrisma {
                        cobrimento_cm: 2.5,
                        ..pedido_com(
                            est,
                            fil(Bitola::D16, 4, Some(40.0)),
                            fil(Bitola::D10, 3, None),
                            pele(Bitola::D8, 2),
                            0.0,
                        )
                    },
                )
            }
            _ => (
                prisma(40.0, 50.0, 250.0),
                PedidoPrisma {
                    cobrimento_cm: 4.0,
                    ..pedido_com(
                        estribos_pedido(Bitola::D5, 10.0),
                        fil(Bitola::D20, 2, None),
                        fil(Bitola::D12_5, 2, Some(30.0)),
                        pele(Bitola::D10, 1),
                        0.0,
                    )
                },
            ),
        }
    }

    /// Reta finita de um conjunto sem perna: `(x, y)` do 1º ponto, faixa de `L` e raio.
    fn reta_de(bar: &[[f64; 3]], raio: f64) -> (f64, f64, f64, f64, f64) {
        let z0 = bar.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let z1 = bar.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
        let (x, y) = bar.first().map_or((0.0, 0.0), |p| (p[0], p[1]));
        (x, y, z0, z1, raio)
    }

    /// Raio (cm) do conjunto e se é fileira em U (três cotas).
    fn raio_e_u(conj: &ConjuntoDaPeca) -> (f64, bool) {
        let em_u = matches!(conj.papel, PapelNaPeca::Inferior | PapelNaPeca::Superior)
            && conj.novo.receita.cotas_cm.len() == 3;
        (conj.novo.bitola.diametro_cm() / 2.0, em_u)
    }

    fn fileira_ou_pele(conj: &ConjuntoDaPeca) -> bool {
        matches!(
            conj.papel,
            PapelNaPeca::Inferior
                | PapelNaPeca::Superior
                | PapelNaPeca::PeleAMenos
                | PapelNaPeca::PeleAMais
        )
    }

    /// Menor folga (cm, negativa é sobreposição) entre as barras de dois conjuntos, junto das pontas da
    /// peça. Em U contra reta: distância ao cilindro finito. Em U contra U: distância entre pontos.
    fn menor_folga(ci: &ConjuntoDaPeca, cj: &ConjuntoDaPeca, comprimento: f64) -> f64 {
        let (ri, ui) = raio_e_u(ci);
        let (rj, uj) = raio_e_u(cj);
        let mut melhor = f64::INFINITY;
        for bi in barras_locais(ci, &identidade()) {
            for bj in barras_locais(cj, &identidade()) {
                if ui && uj {
                    let pi = junto_das_pontas(&bi, comprimento);
                    let pj = junto_das_pontas(&bj, comprimento);
                    for p in &pi {
                        for q in &pj {
                            let d = (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt();
                            melhor = melhor.min(d - ri - rj);
                        }
                    }
                } else if ui {
                    let reta = reta_de(&bj, rj);
                    for p in junto_das_pontas(&bi, comprimento) {
                        melhor = melhor.min(folga_reta(reta, p, ri));
                    }
                } else if uj {
                    let reta = reta_de(&bi, ri);
                    for q in junto_das_pontas(&bj, comprimento) {
                        melhor = melhor.min(folga_reta(reta, q, rj));
                    }
                }
            }
        }
        melhor
    }

    #[test]
    fn choque_entre_u_pele_e_reta_respeita_os_raios() {
        // seis peças com pernas e pele (V1, V6, V7 e três a mais): a folga entre o eixo de uma barra
        // em U e o de qualquer barra de outra fileira ou da pele, junto das duas pontas, é ao menos a
        // soma dos raios − 0,02 cm
        let mut pares = 0;
        for k in 0..6 {
            let (prisma, pedido) = peca_do_choque(k);
            let conjs = armar_prisma(&prisma, &pedido, &identidade()).expect("peça de choque");
            for (i, ci) in conjs.iter().enumerate() {
                for cj in conjs.iter().skip(i + 1) {
                    let juntos = fileira_ou_pele(ci)
                        && fileira_ou_pele(cj)
                        && (raio_e_u(ci).1 || raio_e_u(cj).1);
                    if !juntos {
                        continue;
                    }
                    pares += 1;
                    let g = menor_folga(ci, cj, prisma.comprimento_cm);
                    assert!(
                        g >= -0.02,
                        "peça {k}: {:?} x {:?} com folga {g} cm",
                        ci.papel,
                        cj.papel
                    );
                }
            }
        }
        assert!(pares > 0, "nenhum par de U conferido");
    }

    #[test]
    fn muitas_barras_no_estribo_vem_antes_das_fileiras() {
        // D/15 000 cm: 15 000 vãos, acima do teto de 10 000. A fileira de 12 barras Ø20 não cabe
        // lado a lado, mas o teto dos estribos é a primeira recusa
        let (prisma, _) = base();
        let d = 300.0 - 6.0 - 0.63;
        let pd = pedido_com(
            estribos_pedido(Bitola::D6_3, d / 15_000.0),
            fil(Bitola::D20, 12, None),
            None,
            None,
            0.0,
        );
        assert_eq!(
            erro_de(&prisma, &pd, &identidade()),
            Some(ErroPeca::MuitasBarras)
        );
    }

    #[test]
    fn muitas_barras_no_meio_passa_do_teto() {
        // D = 293,37 cm com espaçamento D/10 000: 10 000 vãos e 10 001 estribos, acima do teto
        let (prisma, _) = base();
        let d = 300.0 - 6.0 - 0.63;
        let pd = pedido_com(
            estribos_pedido(Bitola::D6_3, d / 10_000.0),
            None,
            None,
            None,
            0.0,
        );
        assert_eq!(
            erro_de(&prisma, &pd, &identidade()),
            Some(ErroPeca::MuitasBarras)
        );
    }
}

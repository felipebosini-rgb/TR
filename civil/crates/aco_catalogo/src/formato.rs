//! Motor de formatos de barra: da receita de cotas externas e desvios ao eixo com arcos.
//!
//! Uma barra dobrada é cotada fora a fora; o aço se corta pelo eixo (linha do meio). A receita
//! traz as cotas externas de cada lado e o desvio de cada canto; o motor devolve as retas do
//! eixo ligadas por arcos de raio `pino/2 + Ø/2`. Tudo em centímetros e radianos, num plano
//! local 2D: o primeiro lado cotado corre em +x sobre y = 0, e desvio positivo vira à esquerda.
//!
//! A regra da cota (gabarito do Revit, 511 conjuntos) está em [`ajuste_cota_cm`].

use std::f64::consts::{FRAC_PI_2, PI};
use std::fmt;

use civil_base::tol;
use civil_base::{Ponto2, Ponto3, Vetor3};

use crate::{Aco, Bitola};

/// Número máximo de partes de um arco na polilinha. Acima disso o passo é pequeno demais e a
/// polilinha seria grande sem necessidade: `polilinha` devolve `ReceitaInvalida`.
const MAX_PARTES_ARCO: usize = 3600;

/// Uso da dobra: barra longitudinal (pino da Tabela 9.1) ou estribo (pino da Tabela 9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsoDobra {
    /// Barra longitudinal: pino de `Bitola::pino_dobra_cm` (NBR 6118, Tabela 9.1).
    Barra,
    /// Estribo: pino da NBR 6118, Tabela 9.2.
    Estribo,
}

/// Ângulo do gancho na ponta de uma barra ou de um estribo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnguloGancho {
    /// Gancho de 90°.
    G90,
    /// Gancho de 135°.
    G135,
    /// Gancho de 180°.
    G180,
}

impl AnguloGancho {
    /// Ângulo em radianos: π/2, 3π/4 ou π.
    #[must_use]
    pub fn radianos(self) -> f64 {
        match self {
            Self::G90 => FRAC_PI_2,
            Self::G135 => 0.75 * PI,
            Self::G180 => PI,
        }
    }
}

/// Erros do motor de formatos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroFormato {
    /// Receita ou parâmetro inválido: tamanhos que não fecham, valor não finito, cota `<= tol::COMPRIMENTO`
    /// (1e-4 cm), desvio fora de (0, π], ponta de gancho `< 0`, raio `<= 0`, diâmetro `<= 0`, passo `<= 0`,
    /// escala `<= 0` ou eixo com comprimento `<= tol::COMPRIMENTO` na `polilinha_3d`, arco que peça mais de
    /// 3600 partes na polilinha.
    ReceitaInvalida,
    /// Trecho reto do eixo negativo: a cota não comporta as dobras. `indice` é a posição na
    /// lista de retos, que inclui as pontas dos ganchos.
    TrechoCurto {
        /// Posição do trecho negativo na lista de retos do eixo.
        indice: usize,
    },
    /// Combinação de aço e bitola sem pino de dobra na NBR 6118, Tabela 9.2.
    SemPinoNaNorma,
}

impl fmt::Display for ErroFormato {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReceitaInvalida => f.write_str("receita de formato inválida"),
            Self::TrechoCurto { indice } => write!(
                f,
                "trecho {indice} do eixo negativo: a cota não comporta as dobras"
            ),
            Self::SemPinoNaNorma => f.write_str(
                "sem pino de dobra na NBR 6118 (Tabela 9.2) para este aço e esta bitola",
            ),
        }
    }
}

impl std::error::Error for ErroFormato {}

/// Fator do pino de estribo (em diâmetros) pela Tabela 9.2; `None` se a norma não traz pino.
fn fator_pino_estribo(bitola: Bitola, aco: Aco) -> Option<f64> {
    if matches!(bitola, Bitola::D5 | Bitola::D6_3 | Bitola::D8 | Bitola::D10) {
        return Some(3.0);
    }
    match (aco, bitola) {
        (Aco::CA50, Bitola::D12_5 | Bitola::D16) => Some(5.0),
        (Aco::CA50, _) => Some(8.0),
        (Aco::CA60, _) => None,
    }
}

/// Pino de dobra em cm. Barra = `Bitola::pino_dobra_cm` (Tabela 9.1). Estribo = Tabela 9.2:
/// Ø até 10 mm dá `3Ø`; de 10 a 20 mm (exclusive), CA-50 dá `5Ø`; a partir de 20 mm, CA-50
/// dá `8Ø`. CA-60 acima de 10 mm não tem pino na tabela.
///
/// # Errors
/// `SemPinoNaNorma` para estribo de CA-60 com Ø acima de 10 mm.
pub fn pino_cm(bitola: Bitola, aco: Aco, uso: UsoDobra) -> Result<f64, ErroFormato> {
    match uso {
        UsoDobra::Barra => Ok(bitola.pino_dobra_cm(aco)),
        UsoDobra::Estribo => {
            let fator = fator_pino_estribo(bitola, aco).ok_or(ErroFormato::SemPinoNaNorma)?;
            Ok(fator * bitola.diametro_cm())
        }
    }
}

/// Raio do eixo na dobra, em cm: pino/2 + Ø/2.
///
/// # Errors
/// `SemPinoNaNorma` nas mesmas combinações de [`pino_cm`].
pub fn raio_eixo_cm(bitola: Bitola, aco: Aco, uso: UsoDobra) -> Result<f64, ErroFormato> {
    let pino = pino_cm(bitola, aco, uso)?;
    Ok(0.5 * pino + 0.5 * bitola.diametro_cm())
}

/// Ponta reta mínima do gancho, em cm.
///
/// Barra (9.4.2.3): 90° = `8Ø`; 135° = `4Ø`; 180° = `2Ø`.
/// Estribo (9.4.6.1): 90° = `max(10Ø, 7 cm)`; 135° e 180° = `max(5Ø, 5 cm)`.
///
/// A CONFERIR na norma: 2Ø do gancho de barra a 180°; no gancho de estribo, o mínimo de 5 cm e o caso de 180° (os demais valores foram conferidos em 21/12/2026).
#[must_use]
pub fn ponta_gancho_cm(bitola: Bitola, uso: UsoDobra, angulo: AnguloGancho) -> f64 {
    let d = bitola.diametro_cm();
    match (uso, angulo) {
        (UsoDobra::Barra, AnguloGancho::G90) => 8.0 * d,
        (UsoDobra::Barra, AnguloGancho::G135) => 4.0 * d,
        (UsoDobra::Barra, AnguloGancho::G180) => 2.0 * d,
        (UsoDobra::Estribo, AnguloGancho::G90) => (10.0 * d).max(7.0),
        (UsoDobra::Estribo, AnguloGancho::G135 | AnguloGancho::G180) => (5.0 * d).max(5.0),
    }
}

/// Gancho numa ponta do formato: desvio com sinal e ponta reta.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gancho {
    /// Desvio do gancho em radianos, com sinal (+ vira à esquerda); `|desvio|` em (0, π].
    pub desvio_rad: f64,
    /// Ponta reta mínima do gancho, em cm (`>= 0`).
    pub ponta_cm: f64,
}

/// Receita de um formato: cotas externas, desvios dos cantos e ganchos opcionais.
#[derive(Debug, Clone, PartialEq)]
pub struct Receita {
    /// Cotas externas de cada lado, na ordem, em cm.
    pub cotas_cm: Vec<f64>,
    /// Desvio de cada canto em radianos, com sinal (`cotas_cm.len() - 1` valores).
    pub desvios_rad: Vec<f64>,
    /// Gancho na ponta do primeiro lado, se houver.
    pub gancho_inicio: Option<Gancho>,
    /// Gancho na ponta do último lado, se houver.
    pub gancho_fim: Option<Gancho>,
}

impl Receita {
    /// Barra reta de cota externa `a_cm`, sem cantos nem ganchos.
    #[must_use]
    pub fn reta(a_cm: f64) -> Self {
        Self {
            cotas_cm: vec![a_cm],
            desvios_rad: Vec::new(),
            gancho_inicio: None,
            gancho_fim: None,
        }
    }

    /// Barra em L: dois lados cotados `a_cm` e `b_cm` e um canto de +90°.
    #[must_use]
    pub fn l(a_cm: f64, b_cm: f64) -> Self {
        Self {
            cotas_cm: vec![a_cm, b_cm],
            desvios_rad: vec![FRAC_PI_2],
            gancho_inicio: None,
            gancho_fim: None,
        }
    }

    /// Barra em U: três lados `a_cm`, `b_cm`, `c_cm` e dois cantos de +90°.
    #[must_use]
    pub fn u(a_cm: f64, b_cm: f64, c_cm: f64) -> Self {
        Self {
            cotas_cm: vec![a_cm, b_cm, c_cm],
            desvios_rad: vec![FRAC_PI_2, FRAC_PI_2],
            gancho_inicio: None,
            gancho_fim: None,
        }
    }

    /// Estribo retangular fechado `a_cm` x `b_cm` (externas): cotas `[a, b, a, b]`, três
    /// cantos de +90° e o mesmo gancho `gancho` nas duas pontas.
    #[must_use]
    pub fn estribo(a_cm: f64, b_cm: f64, gancho: Gancho) -> Self {
        Self {
            cotas_cm: vec![a_cm, b_cm, a_cm, b_cm],
            desvios_rad: vec![FRAC_PI_2, FRAC_PI_2, FRAC_PI_2],
            gancho_inicio: Some(gancho),
            gancho_fim: Some(gancho),
        }
    }
}

/// Trecho do eixo no plano local: reta ou arco de circunferência.
#[derive(Debug, Clone, Copy)]
pub enum Segmento {
    /// Reta de `p0` a `p1`.
    Reta {
        /// Ponto inicial.
        p0: Ponto2,
        /// Ponto final.
        p1: Ponto2,
    },
    /// Arco de `p0` a `p1`, de raio `raio` em torno de `centro`.
    Arco {
        /// Ponto inicial.
        p0: Ponto2,
        /// Ponto final.
        p1: Ponto2,
        /// Centro da circunferência.
        centro: Ponto2,
        /// Raio do arco, em cm.
        raio: f64,
        /// Ângulo de `p0 - centro`; sem gancho de início é o `atan2`; com gancho de início pode sair de [−π, π] (soma-se −θg), sem mudar o ponto.
        angulo_inicial: f64,
        /// Varredura com sinal, em radianos (+ anti-horário).
        varredura: f64,
    },
}

/// Eixo de uma barra no plano local, com retas, arcos e comprimento.
#[derive(Debug, Clone)]
pub struct EixoPlano {
    /// Retas e arcos, na ordem do caminho.
    pub segmentos: Vec<Segmento>,
    /// Trechos retos do eixo, na ordem, incluindo as pontas dos ganchos. Trecho de
    /// comprimento zero vale 0.
    pub retos_cm: Vec<f64>,
    /// Comprimento do eixo em cm: soma dos retos mais soma de `raio · |varredura|`.
    pub comprimento_cm: f64,
}

impl EixoPlano {
    /// Polilinha do eixo: pontas das retas; cada arco dividido em `n = max(1, teto(|varredura|
    /// / passo - tol::ANGULO))` partes iguais.
    ///
    /// # Errors
    /// `ReceitaInvalida` se `passo_rad` não for finito e positivo, se algum arco pedir mais de 3600
    /// partes (limite por arco: passo mínimo = |varredura|/3600), ou se o eixo não tiver segmentos.
    pub fn polilinha(&self, passo_rad: f64) -> Result<Vec<Ponto2>, ErroFormato> {
        if !passo_rad.is_finite() || passo_rad <= 0.0 {
            return Err(ErroFormato::ReceitaInvalida);
        }
        let inicio = self
            .segmentos
            .first()
            .map(ponto_inicial)
            .ok_or(ErroFormato::ReceitaInvalida)?;
        let mut pts = vec![inicio];
        for seg in &self.segmentos {
            match *seg {
                Segmento::Reta { p1, .. } => pts.push(p1),
                Segmento::Arco {
                    p1,
                    centro,
                    raio,
                    angulo_inicial,
                    varredura,
                    ..
                } => {
                    let partes = (varredura.abs() / passo_rad - tol::ANGULO).ceil().max(1.0);
                    if partes > MAX_PARTES_ARCO as f64 {
                        return Err(ErroFormato::ReceitaInvalida);
                    }
                    let n = partes as usize;
                    for k in 1..=n {
                        if k == n {
                            pts.push(p1);
                        } else {
                            let t = angulo_inicial + varredura * (k as f64) / (partes);
                            pts.push(Ponto2::novo(
                                centro.x + raio * t.cos(),
                                centro.y + raio * t.sin(),
                            ));
                        }
                    }
                }
            }
        }
        Ok(pts)
    }

    /// Caixa envolvente exata `[x_min, x_max, y_min, y_max]`: conta também o extremo dos arcos
    /// (não só as pontas). Eixo vazio dá `[0, 0, 0, 0]`.
    #[must_use]
    pub fn caixa(&self) -> [f64; 4] {
        let mut pts: Vec<Ponto2> = Vec::new();
        for seg in &self.segmentos {
            match *seg {
                Segmento::Reta { p0, p1 } => {
                    pts.push(p0);
                    pts.push(p1);
                }
                Segmento::Arco {
                    p0,
                    p1,
                    centro,
                    raio,
                    angulo_inicial,
                    varredura,
                } => {
                    pts.push(p0);
                    pts.push(p1);
                    let (lo, hi) = if varredura >= 0.0 {
                        (angulo_inicial, angulo_inicial + varredura)
                    } else {
                        (angulo_inicial + varredura, angulo_inicial)
                    };
                    for k in -8..=8 {
                        let ak = f64::from(k) * FRAC_PI_2;
                        if (lo..=hi).contains(&ak) {
                            pts.push(Ponto2::novo(
                                centro.x + raio * ak.cos(),
                                centro.y + raio * ak.sin(),
                            ));
                        }
                    }
                }
            }
        }
        if pts.is_empty() {
            return [0.0; 4];
        }
        let mut caixa = [
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ];
        for p in pts {
            caixa[0] = caixa[0].min(p.x);
            caixa[1] = caixa[1].max(p.x);
            caixa[2] = caixa[2].min(p.y);
            caixa[3] = caixa[3].max(p.y);
        }
        caixa
    }

    /// Polilinha levada ao espaço: `origem + escala · (x · eixo_x + y · eixo_y)`, onde `(x, y)`
    /// são os pontos de [`EixoPlano::polilinha`]. Os eixos não são normalizados.
    ///
    /// # Errors
    /// `ReceitaInvalida` se algum componente de `origem`, `eixo_x` ou `eixo_y`, ou a `escala`, não
    /// for finito; se `escala <= 0`; se `eixo_x` ou `eixo_y` tiver comprimento `<= tol::COMPRIMENTO`;
    /// além disso, as mesmas de [`EixoPlano::polilinha`]. Não confere se os eixos são perpendiculares
    /// nem unitários; quem chama responde por isso. Eixos paralelos ou não ortogonais são aceitos.
    pub fn polilinha_3d(
        &self,
        passo_rad: f64,
        origem: Ponto3,
        eixo_x: Vetor3,
        eixo_y: Vetor3,
        escala: f64,
    ) -> Result<Vec<Ponto3>, ErroFormato> {
        let componentes = [
            origem.x, origem.y, origem.z, eixo_x.x, eixo_x.y, eixo_x.z, eixo_y.x, eixo_y.y,
            eixo_y.z, escala,
        ];
        if componentes.iter().any(|v| !v.is_finite()) {
            return Err(ErroFormato::ReceitaInvalida);
        }
        if escala <= 0.0
            || eixo_x.comprimento() <= tol::COMPRIMENTO
            || eixo_y.comprimento() <= tol::COMPRIMENTO
        {
            return Err(ErroFormato::ReceitaInvalida);
        }
        let plano = self.polilinha(passo_rad)?;
        Ok(plano
            .into_iter()
            .map(|p| {
                let soma = |o: f64, ex: f64, ey: f64| o + escala * (p.x * ex + p.y * ey);
                Ponto3::novo(
                    soma(origem.x, eixo_x.x, eixo_y.x),
                    soma(origem.y, eixo_x.y, eixo_y.y),
                    soma(origem.z, eixo_x.z, eixo_y.z),
                )
            })
            .collect())
    }
}

fn ponto_inicial(seg: &Segmento) -> Ponto2 {
    match *seg {
        Segmento::Reta { p0, .. } | Segmento::Arco { p0, .. } => p0,
    }
}

/// Quanto a cota externa excede o trecho reto do eixo, por canto na ponta do lado, em cm.
///
/// Com `|θ| <= 90°`: `(r + Ø/2) · tan(|θ|/2)` (as faces externas se cruzam). Com `|θ| > 90°`:
/// `r + Ø/2` (a cota vai até a tangente externa da curva). Em 90° as duas fórmulas dão o mesmo.
#[must_use]
pub fn ajuste_cota_cm(desvio_rad: f64, raio_eixo_cm: f64, diametro_cm: f64) -> f64 {
    let raio_externo = raio_eixo_cm + 0.5 * diametro_cm;
    let t = desvio_rad.abs();
    if t <= FRAC_PI_2 {
        raio_externo * (0.5 * t).tan()
    } else {
        raio_externo
    }
}

/// Desvio de canto ou de gancho válido: finito, com `|θ|` em (`tol::ANGULO`, π + `tol::ANGULO`].
fn desvio_valido(desvio_rad: f64) -> bool {
    desvio_rad.is_finite() && desvio_rad.abs() > tol::ANGULO && desvio_rad.abs() <= PI + tol::ANGULO
}

fn validar(receita: &Receita, raio_cm: f64, diametro_cm: f64) -> Result<(), ErroFormato> {
    let n = receita.cotas_cm.len();
    if n == 0 || receita.desvios_rad.len() + 1 != n {
        return Err(ErroFormato::ReceitaInvalida);
    }
    let ganchos: Vec<Gancho> = receita
        .gancho_inicio
        .into_iter()
        .chain(receita.gancho_fim)
        .collect();
    let invalido = receita
        .cotas_cm
        .iter()
        .any(|c| !c.is_finite() || *c <= tol::COMPRIMENTO)
        || receita.desvios_rad.iter().any(|d| !desvio_valido(*d))
        || ganchos
            .iter()
            .any(|g| !desvio_valido(g.desvio_rad) || !g.ponta_cm.is_finite() || g.ponta_cm < 0.0)
        || !raio_cm.is_finite()
        || raio_cm <= 0.0
        || !diametro_cm.is_finite()
        || diametro_cm <= 0.0;
    if invalido {
        Err(ErroFormato::ReceitaInvalida)
    } else {
        Ok(())
    }
}

/// Motor de formatos: da receita ao eixo com arcos.
///
/// `raio_eixo_cm` é o raio do eixo na dobra (pino/2 + Ø/2) e `diametro_cm` o diâmetro da barra.
/// O algoritmo segue o protótipo do diretor: retos `s_i = cota_i - ajuste(canto esquerdo) -
/// ajuste(canto direito)`, caminhada em +x com um arco por desvio, e, com gancho de início, uma
/// transformação rígida que põe o primeiro lado cotado em +x sobre y = 0.
///
/// # Errors
/// `ReceitaInvalida` para receita ou parâmetro inválido; `TrechoCurto` quando um trecho reto do
/// eixo sai negativo (a cota não comporta as dobras).
pub fn eixo_plano(
    receita: &Receita,
    raio_eixo_cm: f64,
    diametro_cm: f64,
) -> Result<EixoPlano, ErroFormato> {
    validar(receita, raio_eixo_cm, diametro_cm)?;
    let n = receita.cotas_cm.len();

    // Desvios do eixo: gancho de início, cantos, gancho de fim.
    let mut desvios: Vec<f64> = Vec::with_capacity(receita.desvios_rad.len() + 2);
    desvios.extend(receita.gancho_inicio.map(|g| g.desvio_rad));
    desvios.extend_from_slice(&receita.desvios_rad);
    desvios.extend(receita.gancho_fim.map(|g| g.desvio_rad));

    // Retos: pontas dos ganchos e um trecho reto por lado cotado.
    let mut retos: Vec<f64> = Vec::with_capacity(n + 2);
    retos.extend(receita.gancho_inicio.map(|g| g.ponta_cm));
    for (i, cota) in receita.cotas_cm.iter().enumerate() {
        let esquerda = if i == 0 {
            receita.gancho_inicio.map(|g| g.desvio_rad)
        } else {
            receita.desvios_rad.get(i - 1).copied()
        };
        let direita = if i + 1 == n {
            receita.gancho_fim.map(|g| g.desvio_rad)
        } else {
            receita.desvios_rad.get(i).copied()
        };
        let aj = |t: f64| ajuste_cota_cm(t, raio_eixo_cm, diametro_cm);
        retos.push(cota - esquerda.map_or(0.0, aj) - direita.map_or(0.0, aj));
    }
    retos.extend(receita.gancho_fim.map(|g| g.ponta_cm));

    // Caminhada: começa em (0, 0) andando em +x.
    let mut segmentos: Vec<Segmento> = Vec::with_capacity(retos.len() + desvios.len());
    let mut retos_cm: Vec<f64> = Vec::with_capacity(retos.len());
    let mut p = Ponto2::novo(0.0, 0.0);
    let mut direcao = 0.0_f64;
    let mut ponto_fim_primeiro_arco = p;
    for (indice, reto) in retos.iter().enumerate() {
        if *reto < -tol::COMPRIMENTO {
            return Err(ErroFormato::TrechoCurto { indice });
        }
        let s = if tol::nulo_comprimento(*reto) {
            0.0
        } else {
            *reto
        };
        retos_cm.push(s);
        if s > 0.0 {
            let (cos_d, sin_d) = (direcao.cos(), direcao.sin());
            let q = Ponto2::novo(p.x + s * cos_d, p.y + s * sin_d);
            segmentos.push(Segmento::Reta { p0: p, p1: q });
            p = q;
        }
        if let Some(&theta) = desvios.get(indice) {
            let sinal = if theta > 0.0 { 1.0 } else { -1.0 };
            let (cos_d, sin_d) = (direcao.cos(), direcao.sin());
            let centro = Ponto2::novo(
                p.x + raio_eixo_cm * sinal * (-sin_d),
                p.y + raio_eixo_cm * sinal * cos_d,
            );
            let angulo_inicial = (p.y - centro.y).atan2(p.x - centro.x);
            let fim_angulo = angulo_inicial + theta;
            let q = Ponto2::novo(
                centro.x + raio_eixo_cm * fim_angulo.cos(),
                centro.y + raio_eixo_cm * fim_angulo.sin(),
            );
            segmentos.push(Segmento::Arco {
                p0: p,
                p1: q,
                centro,
                raio: raio_eixo_cm,
                angulo_inicial,
                varredura: theta,
            });
            if indice == 0 {
                ponto_fim_primeiro_arco = q;
            }
            p = q;
            direcao += theta;
        }
    }
    let arcos_cm: f64 = desvios.iter().map(|t| raio_eixo_cm * t.abs()).sum();
    let comprimento_cm = retos_cm.iter().sum::<f64>() + arcos_cm;

    // Referencial final: com gancho de início, o primeiro lado cotado vai para +x sobre y = 0,
    // com a cota começando em x = ajuste(θg).
    if let Some(gancho) = receita.gancho_inicio {
        let theta_g = gancho.desvio_rad;
        let aj = ajuste_cota_cm(theta_g, raio_eixo_cm, diametro_cm);
        let (c, s) = ((-theta_g).cos(), (-theta_g).sin());
        let origem = ponto_fim_primeiro_arco;
        let f = |q: Ponto2| {
            let (x, y) = (q.x - origem.x, q.y - origem.y);
            Ponto2::novo(c * x - s * y + aj, s * x + c * y)
        };
        for seg in &mut segmentos {
            *seg = match *seg {
                Segmento::Reta { p0, p1 } => Segmento::Reta {
                    p0: f(p0),
                    p1: f(p1),
                },
                Segmento::Arco {
                    p0,
                    p1,
                    centro,
                    raio,
                    angulo_inicial,
                    varredura,
                } => Segmento::Arco {
                    p0: f(p0),
                    p1: f(p1),
                    centro: f(centro),
                    raio,
                    angulo_inicial: angulo_inicial - theta_g,
                    varredura,
                },
            };
        }
    }

    Ok(EixoPlano {
        segmentos,
        retos_cm,
        comprimento_cm,
    })
}

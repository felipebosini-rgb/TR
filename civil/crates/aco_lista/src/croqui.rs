//! Croqui da barra: desenho padronizado de uma barra dobrada a partir do eixo 3D (Parte 7A).
//!
//! Espelha, função por função, o protótipo do diretor (`prototipo/croqui.py` da Parte 7A). Entrada:
//! eixo em metros (uma polilinha 3D por barra) e diâmetro em centímetros. Saída: pontos e lados em
//! centímetros, cada lado com a cota externa (já na face externa do aço), a normal para fora, e as
//! marcas de gancho e de repetida. Esta biblioteca não desenha: quem desenha é a prancha.
//!
//! Regras, em português simples:
//! - Segmento do eixo mais longo que um diâmetro é reta. Retas vizinhas e quase na mesma direção (menos
//!   de 0,5°) viram uma reta só.
//! - Arco: duas ou mais cordas seguidas de mesmo comprimento (até 1,75 Ø) e giro de até 13° entre elas
//!   (10° do passo mais o ruído das 4 casas) são um arco só, e não viram lados. Corda sozinha de até 1 Ø também é corda, menos na ponta da barra
//!   ou encostada num arco (aí é lado curto).
//! - Barra curva (canto vivo de até 10,5° entre retas, trecho curto de arco, ou barra reta que volta
//!   sobre si) não tem croqui: `Curva`. Barra fora do plano (folga de 0,05 cm) é `NaoPlana`, e traz as
//!   cotas mesmo assim.
//! - Barra plana: o lado de maior cota vai deitado, o resto para cima, e a origem fica no menor x e no
//!   menor y. Barra reta: um lado só.
//! - Cota = trecho reto mais o ajuste de cada canto (`formato::ajuste_cota_cm`).
//! - Gancho = canto de mais de 112,5° numa ponta curta: até o maior entre 10 Ø e 10 cm (mais 0,1 cm de
//!   folga), ou de qualquer comprimento num estribo fechado. Gancho não recebe ajuste. Numa barra de dois
//!   lados, só a MENOR das duas pontas pode ser gancho (senão a barra inteira teria dois ganchos e
//!   perderia o ajuste da reta).
//! - Meia volta (dobra de 180° entre dois lados cotados, sem trecho reto na base): a base entra como um
//!   lado de largura `2r + Ø`, entre dois cantos de 90°.
//! - Mais de meia volta sem trecho reto esconderia um lado: `Curva`.
//! - Estribo fechado (retângulo): o 3º e o 4º lados repetem o 1º e o 2º, e saem marcados como repetida.
//! - Cota exibida: inteiro de cima a partir de x,5 cm (com folga de 0,02 cm).
//! - Mesmo N: barras de conjuntos diferentes só são o mesmo desenho se as cotas (até 1 cm, mais a folga
//!   de 0,02 cm) e os giros (até 2°) batem, na mesma ordem ou lidos da outra ponta. Diferente: aviso, e
//!   vale o croqui do 1º conjunto.
//! - Plano de corte: a barra é projetada em `(u, v)` do corte. Ela precisa ser PARALELA ao plano, a
//!   qualquer distância; fora disso (folga de 0,05 cm na normal): `ForaDoCorte`.
//! - Comprimento: o croqui soma `comprimento_cm`. Aviso só se diferir da lista em mais de 1 cm; e, com
//!   `c_unt_modelo_cm` diferente do adotado, um aviso de ajuste (não sai se o ajuste foi desfeito).
//!
//! Igualdade de vértices usa `civil_base::tol::PONTO_REPETIDO_CROQUI_CM`; a grade das escolhas de
//! lado (maior cota, maior reta) é a mesma casa de 0,01 cm. Empate vale o de menor índice.
//! Nenhum número de tolerância fica aqui: todas vêm de `civil_base::tol`. As constantes deste módulo
//! são as do protótipo (ângulos em graus, fatores de forma) e não são tolerâncias.

use std::f64::consts::{FRAC_PI_2, PI};
use std::fmt;

use aco_catalogo::formato::{self, AnguloGancho, Gancho, Receita, UsoDobra};
use civil_base::tol;

use crate::chamadas::TipoDobra;
use crate::corte::{PlanoDeCorte, dividir_eixos};
use crate::{Bitola, ListaDeFerros, PosicaoLista};

/// Segmento do eixo mais longo que este fator (em diâmetros) é reta; o menor é corda de arco.
const FATOR_RETA: f64 = 1.0;
/// Giro menor que isto (0,5°) não é canto: retas com esse desvio são a mesma reta.
const GIRO_NULO_GRAUS: f64 = 0.5;
/// Canto vivo de até este giro (10,5°) entre dois segmentos de um mesmo lado é corda de curva de
/// raio grande: a barra sai `Curva`.
const GIRO_CURVA_GRAUS: f64 = 10.5;
/// Canto de mais deste giro (112,5°) numa ponta sem outro canto é gancho: a cota não leva ajuste.
const GIRO_GANCHO_GRAUS: f64 = 112.5;
/// Ponta de até este fator (em diâmetros), ou de até `GANCHO_MAX_CM`, é gancho; mais longa, é lado cotado.
const GANCHO_MAX_DIAMETROS: f64 = 10.0;
/// Ponta de até isto (10 cm) também é gancho, qualquer que seja o diâmetro.
const GANCHO_MAX_CM: f64 = 10.0;
/// Corda de arco dobrado: no máximo este fator (em diâmetros). É a corda de 10° do raio de eixo de 10 Ø
/// (cobre o pino de 18 Ø das barras curvadas da NBR 6118); acima disso, a barra é curva.
const FATOR_CORDA_MAX: f64 = 1.75;
/// Cordas do mesmo arco têm o mesmo comprimento, a menos disto (coordenadas gravadas com 4 casas).
const DIFERENCA_CORDA_CM: f64 = 0.03;
/// Giro entre cordas do mesmo arco: passo de 10° mais o desvio das coordenadas gravadas com 4 casas.
const GIRO_CORDA_GRAUS: f64 = 13.0;
/// Dobra de meia volta entre dois lados cotados (180° a menos disto) é um U sem trecho reto na base.
const TOL_MEIA_VOLTA_GRAUS: f64 = 1.0;
/// Giros de duas barras do mesmo N são iguais se diferem no máximo isto (2°).
const DIFERENCA_GIRO_GRAUS: f64 = 2.0;
/// Trecho entre cantos menor que este fator (em diâmetros), com giros de mesmo sinal e até
/// `GIRO_TRECHO_CURTO_GRAUS` cada um, é curva (1,5 Ø).
const FATOR_TRECHO_CURTO: f64 = 1.5;
/// Maior giro de cada canto de um trecho curto para ele ser recusado (40°).
const GIRO_TRECHO_CURTO_GRAUS: f64 = 40.0;
/// Acréscimo da tolerância do comprimento remontado, em centímetros por centímetro de arco (0,3%).
const FATOR_ARCO_COMPRIMENTO: f64 = 0.003;
/// Passo da polilinha dos arcos do formato, em graus (10°), para o croqui de formato sem eixo.
const PASSO_POLILINHA_GRAUS: f64 = 10.0;
/// Retângulo fechado: cada giro de 90° vale até esta diferença (1°).
const TOL_RETANGULO_GRAUS: f64 = 1.0;
/// Retângulo fechado: cotas de lados opostos valem até esta diferença (0,1 cm).
const TOL_RETANGULO_COTA_CM: f64 = 0.1;
/// Duas cotas de conjuntos do mesmo N são iguais se diferem no máximo isto (1 cm).
const DIFERENCA_COTA_CM: f64 = 1.0;
/// O comprimento do croqui avisa quando diferir da lista em mais disto (1 cm).
const DIFERENCA_COMPRIMENTO_CM: f64 = 1.0;

type P2 = [f64; 2];
type P3 = [f64; 3];
/// Canto de um lado: giro com sinal (radianos) e raio do eixo (cm).
type Canto = (f64, f64);

/// Lado do croqui, em centímetros, já na face externa do aço.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LadoCroqui {
    /// Início do lado (canto externo), em cm, no plano do croqui.
    pub inicio: [f64; 2],
    /// Fim do lado (canto externo), em cm, no plano do croqui.
    pub fim: [f64; 2],
    /// Normal do lado, unitária, apontando para fora da barra.
    pub normal: [f64; 2],
    /// Cota externa do lado, em cm, sem arredondar.
    pub cota_cm: f64,
    /// Cota externa do lado, em cm inteiros (x,5 sobe, com folga de 0,02 cm).
    pub cota_inteira: u32,
    /// Verdadeiro se o lado é gancho (ponta com canto de mais de 112,5°).
    pub gancho: bool,
    /// Verdadeiro se o lado repete o 1º ou o 2º de um retângulo fechado (estribo).
    pub repetida: bool,
}

/// Croqui de uma barra: pontos do eixo, lados, giros, raios e comprimento, em centímetros.
#[derive(Debug, Clone, PartialEq)]
pub struct Croqui {
    /// Pontos do eixo no plano do croqui, em cm (o primeiro e o último são as pontas).
    pub pontos: Vec<[f64; 2]>,
    /// Lados, na ordem do eixo.
    pub lados: Vec<LadoCroqui>,
    /// Giro de cada canto entre lados, em radianos, com sinal.
    pub giros_rad: Vec<f64>,
    /// Raio do eixo de cada canto, em cm (zero para canto vivo).
    pub raios_cm: Vec<f64>,
    /// Comprimento do aço pelo eixo (retas mais arcos), em cm.
    pub comprimento_cm: f64,
}

/// Motivo de a barra não ter croqui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemCroqui {
    /// Eixo com menos de dois pontos, coordenada não finita ou diâmetro não positivo.
    EixoInvalido,
    /// Barra curva demais para desenhar (trecho de arco ou canto de curva de raio grande).
    Curva,
    /// Barra que não cabe num plano: traz as cotas mesmo assim, em cm inteiros.
    NaoPlana {
        /// Cotas dos lados, em cm inteiros, na ordem do eixo.
        cotas_cm: Vec<u32>,
    },
    /// Barra fora do plano de corte (folga de 0,05 cm).
    ForaDoCorte,
    /// Posição sem medidas: formato sem croqui ou erro do motor de formatos.
    SemMedidas,
}

impl fmt::Display for SemCroqui {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EixoInvalido => {
                write!(
                    f,
                    "eixo inválido: menos de dois pontos ou coordenada não finita"
                )
            }
            Self::Curva => write!(f, "barra curva demais para o croqui"),
            Self::NaoPlana { cotas_cm } => write!(
                f,
                "barra não plana: sem desenho, cotas {} cm",
                cotas_cm
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::ForaDoCorte => write!(f, "barra fora do plano de corte"),
            Self::SemMedidas => write!(f, "posição sem medidas para o croqui"),
        }
    }
}

impl std::error::Error for SemCroqui {}

/// Resultado do croqui de uma posição: o croqui (ou o motivo) e os avisos, uma linha cada.
#[derive(Debug, Clone, PartialEq)]
pub struct CroquiPosicao {
    /// Croqui da posição, ou o motivo de não haver.
    pub croqui: Result<Croqui, SemCroqui>,
    /// Avisos, na ordem: forma ou cotas diferentes entre conjuntos, depois comprimento.
    pub avisos: Vec<String>,
}

// ---------------------------------------------------------------------------------------------
// Álgebra pequena (espelha numpy do protótipo)
// ---------------------------------------------------------------------------------------------

fn sub2(a: P2, b: P2) -> P2 {
    let ([ax, ay], [bx, by]) = (a, b);
    [ax - bx, ay - by]
}

fn add2(a: P2, b: P2) -> P2 {
    let ([ax, ay], [bx, by]) = (a, b);
    [ax + bx, ay + by]
}

fn mul2(a: P2, s: f64) -> P2 {
    let [x, y] = a;
    [x * s, y * s]
}

fn div2(a: P2, s: f64) -> P2 {
    let [x, y] = a;
    [x / s, y / s]
}

fn dot2(a: P2, b: P2) -> f64 {
    let ([ax, ay], [bx, by]) = (a, b);
    ax * bx + ay * by
}

fn norm2(a: P2) -> f64 {
    dot2(a, a).sqrt()
}

fn xx(p: P2) -> f64 {
    let [x, _] = p;
    x
}

fn yy(p: P2) -> f64 {
    let [_, y] = p;
    y
}

fn sub3(a: P3, b: P3) -> P3 {
    let ([ax, ay, az], [bx, by, bz]) = (a, b);
    [ax - bx, ay - by, az - bz]
}

fn dot3(a: P3, b: P3) -> f64 {
    let ([ax, ay, az], [bx, by, bz]) = (a, b);
    ax * bx + ay * by + az * bz
}

fn cross3(a: P3, b: P3) -> P3 {
    let ([ax, ay, az], [bx, by, bz]) = (a, b);
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

fn norm3(a: P3) -> f64 {
    dot3(a, a).sqrt()
}

fn mul3(a: P3, s: f64) -> P3 {
    let [x, y, z] = a;
    [x * s, y * s, z * s]
}

fn div3(a: P3, s: f64) -> P3 {
    let [x, y, z] = a;
    [x / s, y / s, z / s]
}

/// Ângulo entre dois vetores, de 0 a π (`atan2(|a x b|, a . b)`).
fn entre(a: P3, b: P3) -> f64 {
    norm3(cross3(a, b)).atan2(dot3(a, b))
}

/// Elemento `i` de `v`; índice fora da lista (não acontece nas chamadas do módulo) é erro do eixo.
fn at<T: Copy>(v: &[T], i: usize) -> Result<T, SemCroqui> {
    v.get(i).copied().ok_or(SemCroqui::EixoInvalido)
}

/// Casa da grade de 0,01 cm (`q(x)` do protótipo). Arredonda para par, como o `round` do Python.
fn casa(x: f64) -> i64 {
    (x / tol::PONTO_REPETIDO_CROQUI_CM).round_ties_even() as i64
}

/// Cota de um canto de giro `t` e raio `r` (cm) para o diâmetro `d` (cm): o ajuste de
/// `formato::ajuste_cota_cm`, com giro medido de até 90,5° limitado a 90°. Acima de 90,5° vale o
/// raio externo, para o ruído perto de 90° não trocar de fórmula.
fn ajuste(giro: f64, raio: f64, d: f64) -> f64 {
    let t = giro.abs();
    let t = if t <= FRAC_PI_2 + GIRO_NULO_GRAUS.to_radians() {
        t.min(FRAC_PI_2)
    } else {
        t
    };
    formato::ajuste_cota_cm(t, raio, d)
}

/// Cota inteira (cm): `max(1, floor(x + 0,5 + 0,02))`.
fn inteiro(x: f64) -> u32 {
    (x + 0.5 + tol::MEIO_CM_CROQUI).floor().max(1.0) as u32
}

fn validar_diametro(diametro_cm: f64) -> Result<(), SemCroqui> {
    if diametro_cm.is_finite() && diametro_cm > 0.0 {
        Ok(())
    } else {
        Err(SemCroqui::EixoInvalido)
    }
}

// ---------------------------------------------------------------------------------------------
// Eixo, retas e plano
// ---------------------------------------------------------------------------------------------

/// Limpa o eixo: em cm, sem pontos repetidos, todos finitos e pelo menos dois pontos.
fn limpar(barra: &[[f64; 3]]) -> Result<Vec<P3>, SemCroqui> {
    let mut saida: Vec<P3> = Vec::with_capacity(barra.len());
    for p in barra {
        let [x, y, z] = *p;
        let q = [x * 100.0, y * 100.0, z * 100.0];
        if !q.iter().all(|c| c.is_finite()) {
            return Err(SemCroqui::EixoInvalido);
        }
        let novo = saida
            .last()
            .is_none_or(|ult| norm3(sub3(q, *ult)) > tol::PONTO_REPETIDO_CROQUI_CM);
        if novo {
            saida.push(q);
        }
    }
    if saida.len() < 2 {
        return Err(SemCroqui::EixoInvalido);
    }
    Ok(saida)
}

/// Reta do eixo: pontos `i0` e `i1` do eixo limpo e as coordenadas das pontas.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reta {
    /// Índice do 1º ponto da reta no eixo limpo.
    pub(crate) i0: usize,
    /// Índice do último ponto da reta no eixo limpo.
    pub(crate) i1: usize,
    ini: P3,
    fim: P3,
}

/// `true` se a ponta de reto `reto` depois de um canto de giro `giro` é gancho: canto de mais de 112,5°,
/// ponta curta (com 0,1 cm de folga: 10 cm e 10 Ø são medidas de projeto e caem no limite) e, se o outro
/// lado do canto também é ponta (`outra_ponta`), a menor das duas.
fn ponta_e_gancho(giro: f64, reto: f64, outra_ponta: Option<f64>, d: f64) -> bool {
    giro.abs() > GIRO_GANCHO_GRAUS.to_radians()
        && reto <= (GANCHO_MAX_DIAMETROS * d).max(GANCHO_MAX_CM) + TOL_RETANGULO_COTA_CM
        && outra_ponta.is_none_or(|o| reto + TOL_RETANGULO_COTA_CM < o)
}

/// `true` se quatro lados seguidos fecham um retângulo: três cantos de 90° para o mesmo lado e lados
/// opostos iguais, pelo trecho reto ou pela cota (com um gancho só, o lado da outra ponta tem um canto a
/// menos, e só a cota bate). A ponta de um estribo depois de canto de mais de 112,5° é gancho de qualquer
/// comprimento.
fn estribo_fechado(retos: &[f64], giros: &[f64], raios: &[f64], d: f64) -> bool {
    let canto = |k: Option<usize>| {
        k.and_then(|k| giros.get(k).zip(raios.get(k)))
            .map_or(0.0, |(&t, &r)| ajuste(t, r, d))
    };
    let lados: Vec<(f64, f64)> = retos
        .iter()
        .enumerate()
        .map(|(k, &s)| (s, s + canto(k.checked_sub(1)) + canto(Some(k))))
        .collect();
    let iguais = |a: &(f64, f64), b: &(f64, f64)| {
        (a.0 - b.0).abs() <= TOL_RETANGULO_COTA_CM || (a.1 - b.1).abs() <= TOL_RETANGULO_COTA_CM
    };
    lados.windows(4).zip(giros.windows(3)).any(|(l, g)| {
        let ([a, b, c, e], [t0, ..]) = (l, g) else {
            return false;
        };
        iguais(a, c)
            && iguais(b, e)
            && g.iter().all(|t| {
                (t.abs() - FRAC_PI_2).abs() <= TOL_RETANGULO_GRAUS.to_radians() && t * t0 > 0.0
            })
    })
}

/// Marca os segmentos que são corda de arco. Duas ou mais cordas seguidas do mesmo comprimento, com giro
/// pequeno entre elas, são um arco. Segmento sozinho de até um diâmetro é corda (arco de uma corda só),
/// menos na ponta da barra ou encostado num arco: aí é um lado curto.
fn cordas(p: &[P3], d: f64) -> Vec<bool> {
    let seg: Vec<P3> = p
        .windows(2)
        .filter_map(|w| match w {
            [a, b] => Some(sub3(*b, *a)),
            _ => None,
        })
        .collect();
    let comp: Vec<f64> = seg.iter().map(|s| norm3(*s)).collect();
    let mut em_arco = vec![false; seg.len()];
    for k in 1..seg.len() {
        let (Some(&a), Some(&b), Some(&ca), Some(&cb)) =
            (seg.get(k - 1), seg.get(k), comp.get(k - 1), comp.get(k))
        else {
            continue;
        };
        // Até um diâmetro vale a regra antiga (corda é todo segmento curto); acima, só o passo de 10°.
        let giro_max = if ca.max(cb) <= FATOR_RETA * d {
            GIRO_TRECHO_CURTO_GRAUS.to_radians()
        } else {
            GIRO_CORDA_GRAUS.to_radians()
        };
        if (ca - cb).abs() <= DIFERENCA_CORDA_CM
            && ca.max(cb) <= FATOR_CORDA_MAX * d
            && entre(a, b) <= giro_max
        {
            for j in [k - 1, k] {
                if let Some(m) = em_arco.get_mut(j) {
                    *m = true;
                }
            }
        }
    }
    let ultimo = seg.len().saturating_sub(1);
    (0..seg.len())
        .map(|k| {
            let arco = |j: Option<usize>| j.and_then(|j| em_arco.get(j)).copied().unwrap_or(false);
            let curto = comp.get(k).is_some_and(|c| *c <= FATOR_RETA * d);
            arco(Some(k))
                || (curto && k != 0 && k != ultimo && !arco(k.checked_sub(1)) && !arco(Some(k + 1)))
        })
        .collect()
}

/// Agrupa os segmentos em retas. Segmento até um diâmetro é corda e some; retas vizinhas na mesma
/// direção (menos de 0,5°) se juntam. Eixo que não começa na 1ª ponta ou não termina na última é curva.
pub(crate) fn retas(p: &[P3], d: f64) -> Result<Vec<Reta>, SemCroqui> {
    let mut g: Vec<Reta> = Vec::new();
    let corda = cordas(p, d);
    if let [a, b] = p
        && norm3(sub3(*b, *a)) <= FATOR_RETA * d
    {
        return Err(SemCroqui::Curva);
    }
    for (k, par) in p.windows(2).enumerate() {
        let [a, b] = par else { continue };
        let seg = sub3(*b, *a);
        if corda.get(k).copied().unwrap_or(false) {
            continue;
        }
        let juntar = match g.last() {
            Some(r) if r.i1 == k => entre(sub3(*a, r.ini), seg) < GIRO_NULO_GRAUS.to_radians(),
            _ => false,
        };
        if juntar {
            if let Some(r) = g.last_mut() {
                r.i1 = k + 1;
                r.fim = *b;
            }
        } else {
            g.push(Reta {
                i0: k,
                i1: k + 1,
                ini: *a,
                fim: *b,
            });
        }
    }
    let (Some(primeira), Some(ultima)) = (g.first(), g.last()) else {
        return Err(SemCroqui::Curva);
    };
    if primeira.i0 != 0 || ultima.i1 + 1 != p.len() {
        return Err(SemCroqui::Curva);
    }
    Ok(g)
}

/// Situação do eixo em relação a um plano.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Planaridade {
    /// Barra reta: um só lado.
    Reta,
    /// Barra plana, com a direção `ey` do plano (unitária) além de `ex`.
    Plana(P3),
    /// Barra que não cabe num plano (desvio acima de 0,05 cm).
    NaoPlana,
}

/// Base do plano da barra: origem, `ex` ao longo da reta mais comprida e a situação.
fn base_do_plano(p: &[P3], g: &[Reta]) -> Result<(P3, P3, Planaridade), SemCroqui> {
    let mut melhor: Option<(i64, usize)> = None;
    for (k, r) in g.iter().enumerate() {
        let c = casa(norm3(sub3(r.fim, r.ini)));
        if melhor.is_none_or(|(qb, _)| c > qb) {
            melhor = Some((c, k));
        }
    }
    let (_, i) = melhor.ok_or(SemCroqui::Curva)?;
    let r = at(g, i)?;
    let o = r.ini;
    let v = sub3(r.fim, o);
    let ex = div3(v, norm3(v));
    let mut dm = 0.0_f64;
    let mut ey: Option<P3> = None;
    for pt in p {
        let rel = sub3(*pt, o);
        let h = sub3(rel, mul3(ex, dot3(rel, ex)));
        let n = norm3(h);
        if n > dm {
            dm = n;
            ey = Some(div3(h, n));
        }
    }
    if dm <= tol::PLANO_CROQUI_CM {
        return Ok((o, ex, Planaridade::Reta));
    }
    let Some(ey) = ey else {
        return Err(SemCroqui::EixoInvalido);
    };
    let normal = cross3(ex, ey);
    let fora = p
        .iter()
        .map(|pt| dot3(sub3(*pt, o), normal).abs())
        .fold(0.0_f64, f64::max);
    if fora > tol::PLANO_CROQUI_CM {
        Ok((o, ex, Planaridade::NaoPlana))
    } else {
        Ok((o, ex, Planaridade::Plana(ey)))
    }
}

// ---------------------------------------------------------------------------------------------
// Montagem dos lados e acabamento
// ---------------------------------------------------------------------------------------------

/// Lado montado antes do acabamento: pontas na linha do eixo, sem a folga de meio diâmetro.
#[derive(Debug, Clone, Copy)]
struct Lado {
    a: P2,
    b: P2,
    dir: P2,
    reto: f64,
    cota: f64,
    gancho: bool,
    soma: i32,
}

/// Resultado de `montar`: lados, giros, raios e comprimento.
struct Montagem {
    lados: Vec<Lado>,
    giros: Vec<f64>,
    raios: Vec<f64>,
    comprimento: f64,
}

/// Diferença entre ângulos, reduzida a `[-π, π)`.
fn g1(a: f64, b: f64) -> f64 {
    (b - a + PI).rem_euclid(2.0 * PI) - PI
}

/// Monta os lados e os cantos a partir da polilinha `q` (cm) e das retas `g` (pares de índices).
fn montar(q: &[P2], g: &[(usize, usize)], d: f64) -> Result<Montagem, SemCroqui> {
    let mut dirs: Vec<P2> = Vec::with_capacity(g.len());
    for &(a, b) in g {
        let v = sub2(at(q, b)?, at(q, a)?);
        let n = norm2(v);
        if n <= 0.0 {
            return Err(SemCroqui::Curva);
        }
        dirs.push(div2(v, n));
    }
    let mut ang: Vec<f64> = Vec::with_capacity(q.len());
    for w in q.windows(2) {
        let [pa, pb] = w else { continue };
        let [dx, dy] = sub2(*pb, *pa);
        ang.push(dy.atan2(dx));
    }
    let mut giros: Vec<f64> = Vec::new();
    let mut raios: Vec<f64> = Vec::new();
    for par in g.windows(2) {
        let (b, c) = match par {
            [(_, b), (c, _)] => (*b, *c),
            _ => continue,
        };
        let th = if b == c {
            g1(at(&ang, b.saturating_sub(1))?, at(&ang, c)?)
        } else {
            let mut soma = 0.0_f64;
            for k in b.saturating_sub(1)..c {
                soma += g1(at(&ang, k)?, at(&ang, k + 1)?);
            }
            soma
        };
        if th.abs() < GIRO_NULO_GRAUS.to_radians() {
            return Err(SemCroqui::Curva);
        }
        if b == c && th.abs() <= GIRO_CURVA_GRAUS.to_radians() {
            return Err(SemCroqui::Curva);
        }
        // Mais de meia volta sem trecho reto esconde um lado (dois cantos encostados).
        if th.abs() > PI + TOL_MEIA_VOLTA_GRAUS.to_radians() {
            return Err(SemCroqui::Curva);
        }
        giros.push(th);
        let s2 = (th / 2.0).sin().abs();
        let raio = if b != c {
            norm2(sub2(at(q, c)?, at(q, b)?)) / (2.0 * s2)
        } else {
            0.0
        };
        raios.push(raio);
    }
    let mut retos: Vec<f64> = Vec::with_capacity(g.len());
    for &(a, b) in g {
        retos.push(norm2(sub2(at(q, b)?, at(q, a)?)));
    }
    let estribo = estribo_fechado(&retos, &giros, &raios, d);
    let mut lados: Vec<Lado> = Vec::with_capacity(g.len());
    for (i, &(a, b)) in g.iter().enumerate() {
        let s = norm2(sub2(at(q, b)?, at(q, a)?));
        let esq: Option<Canto> = if i > 0 {
            giros
                .get(i - 1)
                .zip(raios.get(i - 1))
                .map(|(&t, &r)| (t, r))
        } else {
            None
        };
        let dir_: Option<Canto> = giros.get(i).zip(raios.get(i)).map(|(&t, &r)| (t, r));
        if let (Some(e), Some(dd)) = (esq, dir_)
            && s < FATOR_TRECHO_CURTO * d
            && e.0 * dd.0 > 0.0
            && e.0.abs().max(dd.0.abs()) <= GIRO_TRECHO_CURTO_GRAUS.to_radians()
        {
            return Err(SemCroqui::Curva);
        }
        let viz: Vec<Canto> = esq.into_iter().chain(dir_).collect();
        let outra_ponta = match g {
            [x, y] => {
                let (ini, fim) = if i == 0 { *y } else { *x };
                Some(norm2(sub2(at(q, fim)?, at(q, ini)?)))
            }
            _ => None,
        };
        let gancho = match viz.as_slice() {
            [unico] => {
                ponta_e_gancho(unico.0, s, outra_ponta, d)
                    || (estribo && unico.0.abs() > GIRO_GANCHO_GRAUS.to_radians())
            }
            _ => false,
        };
        let a0 = match esq {
            Some(e) if !gancho => ajuste(e.0, e.1, d),
            _ => 0.0,
        };
        let a1 = match dir_ {
            Some(e) if !gancho => ajuste(e.0, e.1, d),
            _ => 0.0,
        };
        let soma: i32 = viz.iter().map(|v| if v.0 > 0.0 { 1 } else { -1 }).sum();
        let dir = at(&dirs, i)?;
        let pa = at(q, a)?;
        let pb = at(q, b)?;
        lados.push(Lado {
            a: sub2(pa, mul2(dir, a0)),
            b: add2(pb, mul2(dir, a1)),
            dir,
            reto: s,
            cota: s + a0 + a1,
            gancho,
            soma,
        });
    }
    let soma_retos = lados.iter().fold(0.0_f64, |acc, l| acc + l.reto);
    let arcos = raios
        .iter()
        .zip(giros.iter())
        .fold(0.0_f64, |acc, (r, t)| acc + r * t.abs());
    let comprimento = soma_retos + arcos;
    let poli = q.windows(2).fold(0.0_f64, |acc, w| match w {
        [pa, pb] => acc + norm2(sub2(*pb, *pa)),
        _ => acc,
    });
    if (comprimento - poli).abs() > tol::COMPRIMENTO_CROQUI_CM + FATOR_ARCO_COMPRIMENTO * arcos {
        return Err(SemCroqui::Curva);
    }
    Ok(Montagem {
        lados,
        giros,
        raios,
        comprimento,
    })
}

/// Acabamento: marca o retângulo fechado, põe a normal para fora, desloca os lados meio diâmetro
/// para a face externa e calcula a cota inteira.
fn acabar(q: &[P2], g: &[(usize, usize)], d: f64) -> Result<Croqui, SemCroqui> {
    let m = montar(q, g, d)?;
    let (mut nx, mut ny, mut den) = (0.0_f64, 0.0_f64, 0.0_f64);
    for w in q.windows(2) {
        let [pa, pb] = w else { continue };
        let comp = norm2(sub2(*pb, *pa));
        let [mx, my] = mul2(div2(add2(*pa, *pb), 2.0), comp);
        nx += mx;
        ny += my;
        den += comp;
    }
    if den <= 0.0 {
        return Err(SemCroqui::Curva);
    }
    let cen = [nx / den, ny / den];
    let mut repetidas: Vec<usize> = Vec::new();
    for i in 0..m.lados.len().saturating_sub(3) {
        let Some(g3) = m.giros.get(i..i + 3) else {
            continue;
        };
        let Some(&t0) = g3.first() else { continue };
        let giros_ok = g3.iter().all(|&t| {
            (t.abs() - FRAC_PI_2).abs() <= TOL_RETANGULO_GRAUS.to_radians() && t * t0 > 0.0
        });
        if !giros_ok {
            continue;
        }
        let (Some(l0), Some(l1), Some(l2), Some(l3)) = (
            m.lados.get(i),
            m.lados.get(i + 1),
            m.lados.get(i + 2),
            m.lados.get(i + 3),
        ) else {
            continue;
        };
        if (l0.cota - l2.cota).abs() <= TOL_RETANGULO_COTA_CM
            && (l1.cota - l3.cota).abs() <= TOL_RETANGULO_COTA_CM
        {
            repetidas.extend([i + 2, i + 3]);
            break;
        }
    }
    let mut lados: Vec<LadoCroqui> = Vec::with_capacity(m.lados.len());
    for (i, l) in m.lados.iter().enumerate() {
        let [dx, dy] = l.dir;
        let esq = [-dy, dx];
        let normal = if l.soma > 0 {
            mul2(esq, -1.0)
        } else if l.soma < 0 {
            esq
        } else {
            let meio = div2(add2(l.a, l.b), 2.0);
            if dot2(sub2(meio, cen), esq) > tol::PLANO_CROQUI_CM {
                esq
            } else {
                mul2(esq, -1.0)
            }
        };
        let [ux, uy] = normal;
        let folga = [ux * d / 2.0, uy * d / 2.0];
        lados.push(LadoCroqui {
            inicio: add2(l.a, folga),
            fim: add2(l.b, folga),
            normal,
            cota_cm: l.cota,
            cota_inteira: inteiro(l.cota),
            gancho: l.gancho,
            repetida: repetidas.contains(&i),
        });
    }
    let (lados, giros_rad, raios_cm) = abrir_meia_volta(&lados, &m, d);
    Ok(Croqui {
        pontos: q.to_vec(),
        lados,
        giros_rad,
        raios_cm,
        comprimento_cm: m.comprimento,
    })
}

/// U cuja base é só a dobra (180° entre dois lados cotados, sem trecho reto): a base entra como lado, de
/// largura `2r + Ø`, entre dois cantos de 90°.
fn abrir_meia_volta(
    lados: &[LadoCroqui],
    m: &Montagem,
    d: f64,
) -> (Vec<LadoCroqui>, Vec<f64>, Vec<f64>) {
    let (mut saida, mut giros, mut raios) = (Vec::new(), Vec::new(), Vec::new());
    for (i, l) in lados.iter().enumerate() {
        saida.push(*l);
        let (Some(&t), Some(&r), Some(prox), Some(eixo)) = (
            m.giros.get(i),
            m.raios.get(i),
            lados.get(i + 1),
            m.lados.get(i),
        ) else {
            continue;
        };
        let meia = (t.abs() - PI).abs() <= TOL_MEIA_VOLTA_GRAUS.to_radians();
        if meia && r > d / 2.0 && !l.gancho && !prox.gancho {
            // Lado de fora da dobra: à direita do sentido da barra se ela vira à esquerda.
            let [dx, dy] = eixo.dir;
            let fora = if t > 0.0 { [dy, -dx] } else { [-dy, dx] };
            let cota = 2.0 * r + d;
            let inicio = add2(eixo.b, mul2(fora, d / 2.0));
            saida.push(LadoCroqui {
                inicio,
                fim: sub2(inicio, mul2(fora, cota)),
                normal: eixo.dir,
                cota_cm: cota,
                cota_inteira: inteiro(cota),
                gancho: false,
                repetida: false,
            });
            giros.extend([t / 2.0, t / 2.0]);
            raios.extend([r, r]);
        } else {
            giros.push(t);
            raios.push(r);
        }
    }
    (saida, giros, raios)
}

/// Cotas dos lados de uma barra não plana (mesmo cálculo do croqui, sem desenho), em cm inteiros.
fn cotas_nao_plana(g: &[Reta], d: f64) -> Result<Vec<u32>, SemCroqui> {
    let di: Vec<P3> = g
        .iter()
        .map(|r| {
            let v = sub3(r.fim, r.ini);
            div3(v, norm3(v))
        })
        .collect();
    let mut cant: Vec<Canto> = Vec::new();
    for i in 0..g.len().saturating_sub(1) {
        let (Some(&u), Some(&w), Some(&cur), Some(&prox)) =
            (di.get(i), di.get(i + 1), g.get(i), g.get(i + 1))
        else {
            continue;
        };
        let t = entre(u, w);
        if t < GIRO_NULO_GRAUS.to_radians() {
            return Err(SemCroqui::Curva);
        }
        if cur.i1 == prox.i0 && t <= GIRO_CURVA_GRAUS.to_radians() {
            return Err(SemCroqui::Curva);
        }
        let corda = norm3(sub3(prox.ini, cur.fim));
        cant.push((t, corda / (2.0 * (t / 2.0).sin())));
    }
    let mut cotas: Vec<u32> = Vec::with_capacity(g.len());
    for (i, r) in g.iter().enumerate() {
        let s = norm3(sub3(r.fim, r.ini));
        let mut viz: Vec<Canto> = Vec::new();
        if let Some(&c) = i.checked_sub(1).and_then(|j| cant.get(j)) {
            viz.push(c);
        }
        if let Some(&c) = cant.get(i) {
            viz.push(c);
        }
        let valor = match viz.as_slice() {
            [unico] if ponta_e_gancho(unico.0, s, None, d) => s,
            _ => {
                s + viz
                    .iter()
                    .fold(0.0_f64, |acc, &(t, r)| acc + ajuste(t, r, d))
            }
        };
        cotas.push(inteiro(valor));
    }
    Ok(cotas)
}

/// Barra «reta» que volta sobre si mesma não é reta: o comprimento de ponta a ponta não é o do aço.
fn sem_volta(p: &[P3], ponta_a_ponta: f64) -> Result<(), SemCroqui> {
    let poli = p.windows(2).fold(0.0_f64, |acc, w| match w {
        [a, b] => acc + norm3(sub3(*b, *a)),
        _ => acc,
    });
    if poli - ponta_a_ponta.abs() > tol::COMPRIMENTO_CROQUI_CM {
        return Err(SemCroqui::Curva);
    }
    Ok(())
}

/// Croqui de uma barra já limpa (pontos em cm), no plano da própria barra.
fn croqui_plano(p: &[P3], d: f64) -> Result<Croqui, SemCroqui> {
    let g = retas(p, d)?;
    let (o, ex, plan) = base_do_plano(p, &g)?;
    let pares: Vec<(usize, usize)> = g.iter().map(|r| (r.i0, r.i1)).collect();
    match plan {
        Planaridade::NaoPlana => Err(SemCroqui::NaoPlana {
            cotas_cm: cotas_nao_plana(&g, d)?,
        }),
        Planaridade::Reta => {
            let primeiro = at(p, 0)?;
            let ultimo = at(p, p.len() - 1)?;
            let l = dot3(sub3(ultimo, primeiro), ex);
            sem_volta(p, l)?;
            acabar(&[[0.0, 0.0], [l.abs(), 0.0]], &[(0, 1)], d)
        }
        Planaridade::Plana(ey) => {
            let q: Vec<P2> = p
                .iter()
                .map(|pt| {
                    let rel = sub3(*pt, o);
                    [dot3(rel, ex), dot3(rel, ey)]
                })
                .collect();
            let lados = montar(&q, &pares, d)?.lados;
            let mut melhor: Option<(i64, usize)> = None;
            for (k, l) in lados.iter().enumerate() {
                let c = casa(l.cota);
                if melhor.is_none_or(|(qb, _)| c > qb) {
                    melhor = Some((c, k));
                }
            }
            let (_, i) = melhor.ok_or(SemCroqui::Curva)?;
            let (b_idx, _) = at(&pares, i)?;
            let l_i = at(&lados, i)?;
            let u = l_i.dir;
            let [ux, uy] = u;
            let v = [-uy, ux];
            let b = at(&q, b_idx)?;
            let r: Vec<P2> = q
                .iter()
                .map(|pt| {
                    let rel = sub2(*pt, b);
                    [dot2(rel, u), dot2(rel, v)]
                })
                .collect();
            let (mut num, mut den) = (0.0_f64, 0.0_f64);
            for w in r.windows(2) {
                let [pa, pb] = w else { continue };
                let comp = norm2(sub2(*pb, *pa));
                num += (yy(*pa) + yy(*pb)) / 2.0 * comp;
                den += comp;
            }
            if den <= 0.0 {
                return Err(SemCroqui::Curva);
            }
            let m = num / den;
            let sobe = if m.abs() > tol::PLANO_CROQUI_CM {
                m > 0.0
            } else {
                r.iter()
                    .rev()
                    .map(|pt| yy(*pt))
                    .find(|y| y.abs() > tol::PLANO_CROQUI_CM)
                    .unwrap_or(1.0)
                    > 0.0
            };
            let espelhado: Vec<P2> = if sobe {
                r
            } else {
                r.iter().map(|pt| [xx(*pt), -yy(*pt)]).collect()
            };
            let min_x = espelhado
                .iter()
                .map(|pt| xx(*pt))
                .fold(f64::INFINITY, f64::min);
            let min_y = espelhado
                .iter()
                .map(|pt| yy(*pt))
                .fold(f64::INFINITY, f64::min);
            let deslocado: Vec<P2> = espelhado
                .iter()
                .map(|pt| sub2(*pt, [min_x, min_y]))
                .collect();
            acabar(&deslocado, &pares, d)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// API pública
// ---------------------------------------------------------------------------------------------

/// Croqui de uma barra pelo eixo 3D, em metros, com diâmetro `diametro_cm` em centímetros.
///
/// # Errors
/// `EixoInvalido` (menos de dois pontos, coordenada não finita, diâmetro não positivo); `Curva`;
/// `NaoPlana` (com as cotas); nunca `ForaDoCorte` nem `SemMedidas`.
pub fn croqui_do_eixo(eixo: &[[f64; 3]], diametro_cm: f64) -> Result<Croqui, SemCroqui> {
    validar_diametro(diametro_cm)?;
    let p = limpar(eixo)?;
    croqui_plano(&p, diametro_cm)
}

/// Croqui da barra nas coordenadas `(u, v)` de um plano de corte. A barra inteira precisa ser PARALELA
/// ao plano, a qualquer distância dele (a folga de 0,05 cm vale na direção normal, `w`); se não,
/// `ForaDoCorte`. A origem do plano é usada como está.
///
/// Para um conjunto de uma lista, use [`croqui_do_conjunto_no_corte`]: o Ø do `ConjuntoNoCorte` é o
/// adotado, e o eixo é o do modelo (`VAR.`). Passar o eixo e o Ø direto aqui dá cotas erradas nesse caso.
///
/// # Errors
/// Os de [`croqui_do_eixo`] e `ForaDoCorte`.
pub fn croqui_no_corte(
    eixo: &[[f64; 3]],
    diametro_cm: f64,
    plano: &PlanoDeCorte,
) -> Result<Croqui, SemCroqui> {
    validar_diametro(diametro_cm)?;
    let d = diametro_cm;
    let p = limpar(eixo)?;
    let g = retas(&p, d)?;
    let w = plano.w();
    let p0 = at(&p, 0)?;
    let (menor, maior) = p
        .iter()
        .map(|pt| dot3(sub3(*pt, p0), w))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
            (lo.min(x), hi.max(x))
        });
    if maior - menor > tol::PLANO_CROQUI_CM {
        return Err(SemCroqui::ForaDoCorte);
    }
    let o = mul3(plano.origem(), 100.0);
    let (u, v) = (plano.u(), plano.v());
    let mut q: Vec<P2> = p
        .iter()
        .map(|pt| {
            let rel = sub3(*pt, o);
            [dot3(rel, u), dot3(rel, v)]
        })
        .collect();
    let mut pares: Vec<(usize, usize)> = g.iter().map(|r| (r.i0, r.i1)).collect();
    let (_, _, plan) = base_do_plano(&p, &g)?;
    if matches!(plan, Planaridade::Reta) {
        let primeiro = at(&q, 0)?;
        let ultimo = at(&q, q.len() - 1)?;
        sem_volta(&p, norm2(sub2(ultimo, primeiro)))?;
        q = vec![primeiro, ultimo];
        pares = vec![(0, 1)];
    }
    acabar(&q, &pares, d)
}

/// `indice` é o de `conjuntos_da_lista(lista)`, o mesmo de `ConjuntoNoCorte::indice`.
///
/// Croqui de um conjunto da lista no plano de corte. Usa o Ø do modelo (`bitola_modelo`, ou a bitola
/// adotada se não há ajuste) e a 1ª barra utilizável do conjunto, e chama [`croqui_no_corte`]. Só a
/// posição do índice é dividida em conjuntos; as outras são contadas pelos tamanhos dos conjuntos.
///
/// # Errors
/// `EixoInvalido` se o índice não existe na lista ou se o conjunto não tem barra utilizável; os de
/// [`croqui_no_corte`] no resto.
pub fn croqui_do_conjunto_no_corte(
    lista: &ListaDeFerros,
    indice: usize,
    plano: &PlanoDeCorte,
) -> Result<Croqui, SemCroqui> {
    let mut restante = indice;
    for posicao in &lista.posicoes {
        if posicao.eixos.is_empty() {
            continue;
        }
        let quantos = quantos_conjuntos(posicao.eixos.len(), &posicao.conjuntos);
        if restante >= quantos {
            restante -= quantos;
            continue;
        }
        let grupos = dividir_eixos(&posicao.eixos, &posicao.conjuntos);
        let barra = grupos
            .get(restante)
            .and_then(|barras| barras.iter().find(|b| barra_utilizavel(b)))
            .ok_or(SemCroqui::EixoInvalido)?;
        let d = posicao
            .bitola_modelo
            .unwrap_or(posicao.bitola)
            .diametro_cm();
        return croqui_no_corte(barra, d, plano);
    }
    Err(SemCroqui::EixoInvalido)
}

/// Quantos conjuntos `dividir_eixos` faz de uma posição com `eixos` eixos: soma que não confere (ou lista
/// vazia) é um conjunto só; tamanho 0 não vira conjunto.
fn quantos_conjuntos(eixos: usize, conjuntos: &[u32]) -> usize {
    let soma: u64 = conjuntos.iter().map(|&n| u64::from(n)).sum();
    if conjuntos.is_empty() || usize::try_from(soma).ok() != Some(eixos) {
        1
    } else {
        conjuntos.iter().filter(|&&n| n > 0).count()
    }
}

/// `true` se as duas listas têm o mesmo tamanho e diferem no máximo `tolerancia` item a item.
fn batem(x: &[f64], y: &[f64], tolerancia: f64) -> bool {
    x.len() == y.len() && x.iter().zip(y).all(|(a, b)| (a - b).abs() <= tolerancia)
}

/// As duas barras têm o mesmo desenho: as mesmas cotas (até 1 cm, com a folga do meio centímetro) e os
/// mesmos giros (até 2°), na mesma ordem ou lida da outra ponta, vistas de um lado ou do outro. Barra não
/// plana só é igual a outra não plana de mesmas cotas; erro sem cotas, só ao mesmo erro.
fn mesmo_desenho(a: &Result<Croqui, SemCroqui>, b: &Result<Croqui, SemCroqui>) -> bool {
    let tol_cota = DIFERENCA_COTA_CM + tol::MEIO_CM_CROQUI;
    let cotas = |c: &Croqui| c.lados.iter().map(|l| l.cota_cm).collect::<Vec<f64>>();
    match (a, b) {
        (Ok(x), Ok(y)) => {
            let (cx, mut cy, mut gy) = (cotas(x), cotas(y), y.giros_rad.clone());
            let giros = |gy: &[f64]| {
                let troca: Vec<f64> = gy.iter().map(|g| -g).collect();
                let t = DIFERENCA_GIRO_GRAUS.to_radians();
                batem(&x.giros_rad, gy, t) || batem(&x.giros_rad, &troca, t)
            };
            if batem(&cx, &cy, tol_cota) && giros(&gy) {
                return true;
            }
            cy.reverse();
            gy.reverse();
            batem(&cx, &cy, tol_cota) && giros(&gy)
        }
        (Err(SemCroqui::NaoPlana { cotas_cm: x }), Err(SemCroqui::NaoPlana { cotas_cm: y })) => {
            let f = |v: &[u32]| v.iter().map(|&c| f64::from(c)).collect::<Vec<f64>>();
            let (x, mut y) = (f(x), f(y));
            batem(&x, &y, tol_cota) || {
                y.reverse();
                batem(&x, &y, tol_cota)
            }
        }
        (Err(x), Err(y)) => x == y,
        _ => false,
    }
}

/// Barra com pelo menos dois pontos, todos finitos.
fn barra_utilizavel(barra: &[[f64; 3]]) -> bool {
    barra.len() >= 2 && barra.iter().all(|p| p.iter().all(|c| c.is_finite()))
}

/// Croqui da posição a partir dos eixos dos conjuntos (um desenho por N) ou, sem eixo, pela receita
/// do formato. Ver o módulo para as regras e os avisos.
#[must_use]
pub fn croqui_da_posicao(posicao: &PosicaoLista) -> CroquiPosicao {
    let bitola = posicao.bitola_modelo.unwrap_or(posicao.bitola);
    let diametro_cm = bitola.diametro_cm();
    let mut avisos: Vec<String> = Vec::new();
    let croqui = if posicao.eixos.is_empty() {
        sem_eixo(posicao, bitola, diametro_cm)
    } else {
        com_eixos(posicao, diametro_cm, &mut avisos)
    };
    let c_modelo = posicao.c_unt_modelo_cm.unwrap_or(posicao.c_unt_cm);
    if let Ok(c) = &croqui {
        // Só se o modelo tem outro comprimento: um ajuste desfeito (500 → 510 → 500) não avisa.
        if posicao
            .c_unt_modelo_cm
            .is_some_and(|m| m != posicao.c_unt_cm)
        {
            avisos.push(format!(
                "N{}: comprimento ajustado para {} cm; o croqui segue o modelo ({} cm)",
                posicao.pos, posicao.c_unt_cm, c_modelo
            ));
        }
        if (c.comprimento_cm - f64::from(c_modelo)).abs() > DIFERENCA_COMPRIMENTO_CM {
            avisos.push(format!(
                "N{}: o croqui soma {} cm e a lista diz {} cm",
                posicao.pos,
                c.comprimento_cm.round() as i64,
                c_modelo
            ));
        }
    }
    CroquiPosicao { croqui, avisos }
}

/// Croqui de uma posição com eixos: o do 1º conjunto que tem barra utilizável. Os outros conjuntos
/// só são comparados (um aviso se algum difere).
fn com_eixos(
    posicao: &PosicaoLista,
    d: f64,
    avisos: &mut Vec<String>,
) -> Result<Croqui, SemCroqui> {
    let grupos = dividir_eixos(&posicao.eixos, &posicao.conjuntos);
    let mut barras = grupos.iter().flatten().filter(|b| barra_utilizavel(b));
    let Some(primeira) = barras.next() else {
        return Err(SemCroqui::EixoInvalido);
    };
    let referencia = croqui_do_eixo(primeira, d);
    if barras.any(|b| !mesmo_desenho(&referencia, &croqui_do_eixo(b, d))) {
        avisos.push(format!(
            "N{}: há barras com forma ou cotas diferentes no mesmo N; o croqui é o do 1º conjunto",
            posicao.pos
        ));
    }
    referencia
}

/// Receita de estribo fechado: com gancho de 135° e ponta `gancho_cm` nas duas pontas, ou sem gancho.
fn receita_estribo(a: f64, b: f64, gancho_cm: u32) -> Receita {
    if gancho_cm > 0 {
        let gancho = Gancho {
            desvio_rad: AnguloGancho::G135.radianos(),
            ponta_cm: f64::from(gancho_cm),
        };
        Receita::estribo(a, b, gancho)
    } else {
        Receita {
            cotas_cm: vec![a, b, a, b],
            desvios_rad: vec![FRAC_PI_2; 3],
            gancho_inicio: None,
            gancho_fim: None,
        }
    }
}

/// Croqui de posição sem eixo: pela receita do formato (`TipoDobra`) e pelo motor de formatos.
fn sem_eixo(posicao: &PosicaoLista, bitola: Bitola, d: f64) -> Result<Croqui, SemCroqui> {
    let tipo = TipoDobra::de_posicao(posicao).ok_or(SemCroqui::SemMedidas)?;
    let (receita, uso) = match tipo {
        TipoDobra::Reta { a_cm } => (Receita::reta(f64::from(a_cm)), UsoDobra::Barra),
        TipoDobra::L { a_cm, b_cm } => (
            Receita::l(f64::from(a_cm), f64::from(b_cm)),
            UsoDobra::Barra,
        ),
        TipoDobra::U { a_cm, b_cm, c_cm } => (
            Receita::u(f64::from(a_cm), f64::from(b_cm), f64::from(c_cm)),
            UsoDobra::Barra,
        ),
        TipoDobra::EstriboFechado {
            a_cm,
            b_cm,
            gancho_cm,
        } => (
            receita_estribo(f64::from(a_cm), f64::from(b_cm), gancho_cm),
            UsoDobra::Estribo,
        ),
    };
    let raio =
        formato::raio_eixo_cm(bitola, posicao.aco, uso).map_err(|_| SemCroqui::SemMedidas)?;
    let eixo = formato::eixo_plano(&receita, raio, d).map_err(|_| SemCroqui::SemMedidas)?;
    let pontos = eixo
        .polilinha(PASSO_POLILINHA_GRAUS.to_radians())
        .map_err(|_| SemCroqui::SemMedidas)?;
    let eixo3: Vec<[f64; 3]> = pontos
        .iter()
        .map(|p| [p.x / 100.0, p.y / 100.0, 0.0])
        .collect();
    croqui_do_eixo(&eixo3, d)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::{Aco, Bitola, PosicaoLista};

    /// Posição sem eixo, com o formato e os parâmetros dados.
    fn posicao(
        formato: &str,
        parametros: &[(char, i32)],
        c_unt_cm: u32,
        bitola: Bitola,
    ) -> PosicaoLista {
        PosicaoLista {
            pos: 96,
            aco: Aco::CA50,
            bitola,
            quantidade: 1,
            c_unt_cm,
            formato: formato.to_owned(),
            parametros_cm: parametros.to_vec(),
            avulsa: true,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: Vec::new(),
            conjuntos: Vec::new(),
        }
    }

    /// Eixo 3D (metros) de uma receita, pelo mesmo motor que o croqui sem eixo usa.
    fn eixo_de(receita: &Receita, bitola: Bitola, uso: UsoDobra) -> Vec<[f64; 3]> {
        let raio = formato::raio_eixo_cm(bitola, Aco::CA50, uso).expect("raio");
        let eixo = formato::eixo_plano(receita, raio, bitola.diametro_cm()).expect("eixo");
        eixo.polilinha(10.0_f64.to_radians())
            .expect("polilinha")
            .iter()
            .map(|p| [p.x / 100.0, p.y / 100.0, 0.0])
            .collect()
    }

    fn u_de(a: f64, b: f64, c: f64) -> Receita {
        Receita::u(a, b, c)
    }

    fn cotas_inteiras(c: &Croqui) -> Vec<u32> {
        c.lados.iter().map(|l| l.cota_inteira).collect()
    }

    fn cotas_cm(c: &Croqui) -> Vec<f64> {
        c.lados.iter().map(|l| l.cota_cm).collect()
    }

    fn posicao_com_eixos(
        eixos: Vec<Vec<[f64; 3]>>,
        conjuntos: Vec<u32>,
        c_unt_cm: u32,
    ) -> PosicaoLista {
        let mut p = posicao("00", &[], c_unt_cm, Bitola::D12_5);
        p.eixos = eixos;
        p.conjuntos = conjuntos;
        p
    }

    #[test]
    fn n96_avulsa_cotas_56_394_56_e_comprimento_500_28() {
        let p = posicao("u", &[('A', 56), ('B', 394)], 500, Bitola::D12_5);
        let r = croqui_da_posicao(&p);
        let c = r.croqui.expect("croqui da N96");
        assert_eq!(cotas_inteiras(&c), vec![56, 394, 56]);
        for (obtido, esperado) in cotas_cm(&c).iter().zip([56.0, 394.0, 56.0]) {
            assert!((obtido - esperado).abs() <= 0.02, "cota {obtido}");
        }
        assert!(
            (c.comprimento_cm - 500.28).abs() <= 0.02,
            "comprimento {}",
            c.comprimento_cm
        );
        assert!(r.avisos.is_empty(), "avisos {:?}", r.avisos);
    }

    #[test]
    fn avulsa_com_c_errado_avisa_a_soma() {
        let p = posicao("u", &[('A', 56), ('B', 394)], 480, Bitola::D12_5);
        let r = croqui_da_posicao(&p);
        assert_eq!(
            r.avisos,
            vec!["N96: o croqui soma 500 cm e a lista diz 480 cm".to_owned()]
        );
    }

    #[test]
    fn ajustada_so_avisa_o_ajuste_e_segue_o_modelo() {
        let eixo = eixo_de(&u_de(56.0, 394.0, 56.0), Bitola::D12_5, UsoDobra::Barra);
        let mut p = posicao_com_eixos(vec![eixo], vec![1], 510);
        p.c_unt_modelo_cm = Some(500);
        p.ajustada = true;
        let r = croqui_da_posicao(&p);
        let c = r.croqui.expect("croqui ajustado");
        assert!(
            (c.comprimento_cm - 500.28).abs() <= 0.02,
            "comprimento {}",
            c.comprimento_cm
        );
        assert_eq!(
            r.avisos,
            vec![
                "N96: comprimento ajustado para 510 cm; o croqui segue o modelo (500 cm)"
                    .to_owned()
            ]
        );
    }

    #[test]
    fn ajuste_desfeito_500_510_500_nao_avisa() {
        // O modelo tem 500 cm e o ajuste foi desfeito: o comprimento adotado volta a ser o do modelo.
        let eixo = eixo_de(&u_de(56.0, 394.0, 56.0), Bitola::D12_5, UsoDobra::Barra);
        let mut p = posicao_com_eixos(vec![eixo], vec![1], 500);
        p.c_unt_modelo_cm = Some(500);
        let r = croqui_da_posicao(&p);
        assert!(r.croqui.is_ok(), "croqui {:?}", r.croqui);
        assert!(r.avisos.is_empty(), "avisos {:?}", r.avisos);
    }

    #[test]
    fn bitola_ajustada_desenha_com_o_diametro_do_modelo() {
        let eixo = eixo_de(&u_de(56.0, 394.0, 56.0), Bitola::D12_5, UsoDobra::Barra);
        let mut p = posicao_com_eixos(vec![eixo.clone()], vec![1], 500);
        p.bitola = Bitola::D16;
        p.bitola_modelo = Some(Bitola::D12_5);
        let r = croqui_da_posicao(&p);
        let c = r.croqui.expect("croqui com bitola do modelo");
        let referencia = croqui_do_eixo(&eixo, 1.25).expect("referência");
        assert_eq!(cotas_inteiras(&c), cotas_inteiras(&referencia));
        for (a, b) in cotas_cm(&c).iter().zip(cotas_cm(&referencia)) {
            assert!((a - b).abs() <= 0.02, "cota {a} e {b}");
        }
        assert!(r.avisos.is_empty(), "avisos {:?}", r.avisos);
    }

    #[test]
    fn cotas_diferentes_avisam_uma_vez_e_usam_o_primeiro() {
        let a = eixo_de(&u_de(56.0, 394.0, 56.0), Bitola::D12_5, UsoDobra::Barra);
        let b = eixo_de(&u_de(60.0, 386.0, 60.0), Bitola::D12_5, UsoDobra::Barra);
        let p = posicao_com_eixos(vec![a, b], vec![1, 1], 500);
        let r = croqui_da_posicao(&p);
        let c = r.croqui.expect("croqui do 1º conjunto");
        assert_eq!(cotas_inteiras(&c), vec![56, 394, 56]);
        assert_eq!(
            r.avisos,
            vec![
                "N96: há barras com forma ou cotas diferentes no mesmo N; o croqui é o do 1º conjunto"
                    .to_owned()
            ]
        );
    }

    #[test]
    fn conjunto_invertido_nao_avisa() {
        let ida = eixo_de(&Receita::l(25.0, 338.0), Bitola::D12_5, UsoDobra::Barra);
        let mut volta = ida.clone();
        volta.reverse();
        let p = posicao_com_eixos(vec![ida, volta], vec![1, 1], 360);
        let r = croqui_da_posicao(&p);
        assert!(r.croqui.is_ok(), "croqui {:?}", r.croqui);
        assert!(r.avisos.is_empty(), "avisos {:?}", r.avisos);
    }

    #[test]
    fn estribo_avulso_tem_dois_lados_livres_e_dois_ganchos() {
        let p = posicao("51", &[('A', 20), ('B', 50), ('C', 6)], 150, Bitola::D6_3);
        let c = croqui_da_posicao(&p).croqui.expect("croqui do estribo");
        let ganchos: Vec<u32> = c
            .lados
            .iter()
            .filter(|l| l.gancho)
            .map(|l| l.cota_inteira)
            .collect();
        assert_eq!(ganchos, vec![6, 6]);
        let livres: Vec<u32> = c
            .lados
            .iter()
            .filter(|l| !l.gancho && !l.repetida)
            .map(|l| l.cota_inteira)
            .collect();
        assert_eq!(livres, vec![20, 50]);
    }

    #[test]
    fn formato_sem_croqui_da_sem_medidas() {
        let p = posicao("99", &[('A', 50)], 100, Bitola::D10);
        assert_eq!(croqui_da_posicao(&p).croqui, Err(SemCroqui::SemMedidas));
    }

    #[test]
    fn eixo_invalido_recusa_diametro_e_coordenada() {
        let reta = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        assert_eq!(croqui_do_eixo(&reta, 0.0), Err(SemCroqui::EixoInvalido));
        assert_eq!(
            croqui_do_eixo(&reta, f64::NAN),
            Err(SemCroqui::EixoInvalido)
        );
        let nan = [[0.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0]];
        assert_eq!(croqui_do_eixo(&nan, 1.0), Err(SemCroqui::EixoInvalido));
        assert_eq!(croqui_do_eixo(&[], 1.0), Err(SemCroqui::EixoInvalido));
    }

    #[test]
    fn barra_reta_de_um_lado_so() {
        let reta = [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]];
        let c = croqui_do_eixo(&reta, 1.25).expect("reta");
        assert_eq!(c.lados.len(), 1);
        assert!((c.comprimento_cm - 300.0).abs() <= 1e-9);
    }

    #[test]
    fn trecho_menor_que_um_diametro_nao_e_reta() {
        let curto = [[0.0, 0.0, 0.0], [0.005, 0.0, 0.0]];
        assert_eq!(croqui_do_eixo(&curto, 1.0), Err(SemCroqui::Curva));
    }

    #[test]
    fn trecho_curto_com_giros_do_mesmo_sinal_e_curva() {
        // Reta de 10 cm, trecho de 1,2 cm (entre 1 e 1,5 Ø com Ø = 1 cm) e outra reta: os dois cantos
        // viram para o mesmo lado, 20° cada, e o trecho curto é curva.
        let passo =
            |x: f64, y: f64, g: f64, comp: f64| [x + comp * g.cos(), y + comp * g.sin(), 0.0];
        let p0 = [0.0, 0.0, 0.0];
        let p1 = [10.0, 0.0, 0.0];
        let p2 = passo(p1[0], p1[1], 20.0_f64.to_radians(), 1.2);
        let p3 = passo(p2[0], p2[1], 40.0_f64.to_radians(), 10.0);
        let eixo = [p0, p1, p2, p3].map(|p: [f64; 3]| [p[0] / 100.0, p[1] / 100.0, p[2]]);
        assert_eq!(croqui_do_eixo(&eixo, 1.0), Err(SemCroqui::Curva));
    }

    #[test]
    fn arco_raso_com_desvio_da_corda_cabe_na_folga_do_comprimento() {
        // Meia volta de raio 4,3 cm em cinco cordas de 36° (cada uma com 2,66 cm, menor que o Ø = 4 cm,
        // então some), entre duas retas de 20 cm. O comprimento do arco (raio × ângulo) passa da soma
        // das cordas em 0,221 cm: maior que 0,2 cm e menor que 0,2 cm + 0,3% do arco (0,24 cm).
        let r = 4.3_f64;
        let mut p: Vec<[f64; 3]> = vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0]];
        for k in 1..=5 {
            let fi = (-90.0 + 36.0 * f64::from(k)).to_radians();
            p.push([20.0 + r * fi.cos(), r + r * fi.sin(), 0.0]);
        }
        p.push([0.0, 2.0 * r, 0.0]);
        let eixo: Vec<[f64; 3]> = p
            .iter()
            .map(|q| [q[0] / 100.0, q[1] / 100.0, q[2]])
            .collect();
        let c = croqui_do_eixo(&eixo, 4.0).expect("arco raso com folga");
        assert_eq!(
            c.giros_rad.len(),
            2,
            "duas retas e a base da meia volta: dois cantos de 90°"
        );
        assert!(
            (c.comprimento_cm - (40.0 + r * PI)).abs() <= 0.01,
            "comprimento {}",
            c.comprimento_cm
        );
    }

    #[test]
    fn cotas_a_ate_um_centimetro_contam_como_iguais() {
        // Lado final 0,8 cm maior: as cotas diferem até 1 cm, então o conjunto não avisa.
        let a = eixo_de(&u_de(56.0, 394.0, 56.0), Bitola::D12_5, UsoDobra::Barra);
        let b = eixo_de(&u_de(56.0, 394.0, 56.8), Bitola::D12_5, UsoDobra::Barra);
        let p = posicao_com_eixos(vec![a, b], vec![1, 1], 500);
        let r = croqui_da_posicao(&p);
        assert!(r.avisos.is_empty(), "avisos {:?}", r.avisos);
    }

    #[test]
    fn comprimento_arredonda_a_metade_para_cima() {
        // Ø16: o croqui mede 498,68 cm; o aviso diz 499 (arredondado, e não 498).
        let p = posicao("u", &[('A', 56), ('B', 394)], 480, Bitola::D16);
        let r = croqui_da_posicao(&p);
        assert_eq!(
            r.avisos,
            vec!["N96: o croqui soma 499 cm e a lista diz 480 cm".to_owned()]
        );
    }

    #[test]
    fn g1_fica_em_menos_pi_a_pi() {
        assert!((g1(0.0, 0.1) - 0.1).abs() < 1e-12);
        assert!((g1(3.0, -3.0) - (-6.0 + 2.0 * PI)).abs() < 1e-12);
    }

    /// Posição com eixos e conjuntos, com o número `pos` dado (o N é o único dado que muda).
    fn posicao_n(pos: u32, eixos: Vec<Vec<[f64; 3]>>, conjuntos: Vec<u32>) -> PosicaoLista {
        let mut p = posicao_com_eixos(eixos, conjuntos, 500);
        p.pos = pos;
        p
    }

    fn lista_de(posicoes: Vec<PosicaoLista>) -> ListaDeFerros {
        ListaDeFerros {
            posicoes,
            avisos: Vec::new(),
        }
    }

    /// Plano de planta em z = 0: os eixos de teste estão nele.
    fn plano_do_chao() -> PlanoDeCorte {
        PlanoDeCorte::horizontal(0.0, 1.0, None).expect("plano de planta")
    }

    #[test]
    fn conjunto_no_corte_bate_com_croqui_no_corte_para_todo_indice() {
        use crate::corte::conjuntos_da_lista;
        let u = eixo_de(&u_de(56.0, 394.0, 56.0), Bitola::D12_5, UsoDobra::Barra);
        let l = eixo_de(&Receita::l(25.0, 338.0), Bitola::D12_5, UsoDobra::Barra);
        let u2 = eixo_de(&u_de(60.0, 386.0, 60.0), Bitola::D12_5, UsoDobra::Barra);
        // N1 sem eixo (não entra em conjunto); N2 com [2, 0, 1] (dois conjuntos); N3 com soma que não
        // confere (um conjunto só); N4 com [1, 1] (dois conjuntos, um U e um L).
        let lista = lista_de(vec![
            posicao_n(1, Vec::new(), Vec::new()),
            posicao_n(2, vec![u.clone(), u.clone(), l.clone()], vec![2, 0, 1]),
            posicao_n(3, vec![u.clone(), l.clone(), u2.clone()], vec![2, 2]),
            posicao_n(4, vec![u.clone(), l.clone()], vec![1, 1]),
        ]);
        let plano = plano_do_chao();
        let conjuntos = conjuntos_da_lista(&lista);
        assert_eq!(conjuntos.len(), 5, "conjuntos da lista");
        for (k, cb) in conjuntos.iter().enumerate() {
            let barra = cb
                .barras
                .iter()
                .find(|b| barra_utilizavel(b))
                .expect("barra utilizável");
            let esperado = croqui_no_corte(barra, 1.25, &plano);
            let obtido = croqui_do_conjunto_no_corte(&lista, k, &plano);
            assert_eq!(obtido, esperado, "conjunto {k} da N{}", cb.pos);
        }
        assert_eq!(
            croqui_do_conjunto_no_corte(&lista, conjuntos.len(), &plano),
            Err(SemCroqui::EixoInvalido),
            "índice igual ao total"
        );
    }

    #[test]
    fn conjunto_no_corte_usa_o_diametro_do_modelo() {
        // Eixo do modelo (Ø12,5) com VAR. Ø16: o croqui do conjunto segue o modelo, 394,00 e não 394,35.
        let eixo = eixo_de(&u_de(56.0, 394.0, 56.0), Bitola::D12_5, UsoDobra::Barra);
        let mut p = posicao_n(96, vec![eixo.clone()], vec![1]);
        p.bitola = Bitola::D16;
        p.bitola_modelo = Some(Bitola::D12_5);
        let lista = lista_de(vec![p]);
        let plano = plano_do_chao();
        let c = croqui_do_conjunto_no_corte(&lista, 0, &plano).expect("croqui do conjunto");
        let cotas = cotas_cm(&c);
        assert!(
            (cotas[1] - 394.0).abs() <= 0.02,
            "cota do meio {}",
            cotas[1]
        );
        let adotado = croqui_no_corte(&eixo, 1.6, &plano).expect("croqui com o Ø adotado");
        let cota_adotada = cotas_cm(&adotado)[1];
        assert!(
            (cota_adotada - 394.35).abs() <= 0.02,
            "com o Ø adotado: {cota_adotada}"
        );
    }

    #[test]
    fn conjunto_sem_barra_utilizavel_da_eixo_invalido() {
        // Uma barra com um ponto só não é utilizável: o conjunto não tem croqui.
        let lista = lista_de(vec![posicao_n(96, vec![vec![[0.0, 0.0, 0.0]]], vec![1])]);
        let plano = plano_do_chao();
        assert_eq!(
            croqui_do_conjunto_no_corte(&lista, 0, &plano),
            Err(SemCroqui::EixoInvalido)
        );
        assert_eq!(
            croqui_do_conjunto_no_corte(&lista, 7, &plano),
            Err(SemCroqui::EixoInvalido)
        );
    }
}

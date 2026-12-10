//! Volume entre superfícies: integral da diferença entre o terreno T (e a rocha R) e a
//! superfície de escavação E, na projeção em planta de E.
//!
//! # Método
//!
//! Para cada triângulo `e` de E e cada triângulo `t` de T que toca a caixa de `e` (pelo
//! índice em grade), o pedaço `P = e ∩ t` é recortado em planta (Sutherland–Hodgman,
//! convexo contra convexo). Em `P`, T e E são planos, então `d = T − E` é afim: `P` é
//! dividido pela reta `d = 0` (recorte por semiplano) e `d` é integrado em cada parte por
//! triangulação em leque, cada triângulo contribuindo **área × média de `d` nos três
//! vértices**, que é exato para função afim. (A média simples dos vértices do polígono
//! **não** é a integral: estaria errada para polígono com mais de três vértices.)
//!
//! A rocha entra por pedaço: `Q = P ∩ r` para cada triângulo `r` de R que toca a caixa de
//! `P`. Em `Q`, o corte em rocha é `∫ max(min(R, T) − E, 0)`: `Q` é dividido pela reta
//! `R = T`; onde `R ≤ T` integra-se `max(R − E, 0)`, onde `R > T` integra-se
//! `max(T − E, 0)`. Onde não há R nada vai para a rocha.
//!
//! # Conferência de área
//!
//! TIN com triângulos sobrepostos em planta contaria o volume em dobro sem nenhum sinal. Por
//! isso, para cada triângulo `e`, a soma das áreas de `e ∩ t` não pode passar da área de `e`
//! (com a folga de [`tol::area_cabe`]); idem para cada pedaço `P` contra os triângulos de R.
//! Se passar: [`ErroCivil::AreaInconsistente`].
//!
//! Quando `e` (ou `P`) não está todo coberto por T (ou R), essa soma não pega a sobreposição
//! sozinha: a área duplicada se esconde na parte descoberta. Por isso há uma checagem única,
//! depois do laço: entre os triângulos de T que deram pedaço dentro de E, e entre os de R que
//! deram pedaço, confere-se se algum par se sobrepõe em planta (`se_sobrepoe`, pelo índice em
//! grade da própria TIN). Dois triângulos de T (ou de R) que tocam E e se sobrepõem são erro,
//! mesmo que a sobreposição fique fora de E. Triângulos sobrepostos todos fora de E não são
//! olhados.
//!
//! Os triângulos de E também não podem se sobrepor: a checagem é par a par, antes do cálculo
//! (também `se_sobrepoe`). A soma por triângulo de T não serve para isso: com E duplicada
//! sobre T, a soma por `t` fica igual à área de `t` e não passa do limite.

use civil_base::{ErroCivil, Grandeza, Invalida, Ponto2, Ponto3, Retangulo, tol};

use crate::soma::SomaCompensada;
use crate::tin::Tin;

/// Volumes e áreas entre a escavação E e o terreno T (e a rocha R), em m³ e m².
///
/// Domínio: a projeção em planta de E. Onde E sai do terreno nada é integrado (a área sai em
/// [`VolumesEntreSuperficies::area_fora_do_terreno`]).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VolumesEntreSuperficies {
    /// Corte total, `∫ max(T − E, 0)` sobre a planta de E ∩ T, em m³.
    pub corte_total: f64,
    /// Corte em rocha, `∫ max(min(R, T) − E, 0)` sobre E ∩ T ∩ R, em m³.
    pub corte_rocha: f64,
    /// Corte em solo, `corte_total − corte_rocha` (negativo dentro de [`tol::VOLUME`] vira 0),
    /// em m³.
    pub corte_solo: f64,
    /// Aterro, `∫ max(E − T, 0)` sobre E ∩ T, em m³.
    pub aterro: f64,
    /// Soma das áreas em planta dos triângulos de E, em m².
    pub area_escavacao: f64,
    /// Soma das áreas em planta dos pedaços E ∩ T, em m².
    pub area_dentro_do_terreno: f64,
    /// `area_escavacao − area_dentro_do_terreno` (nunca negativa), em m².
    pub area_fora_do_terreno: f64,
    /// `area_dentro_do_terreno − área de E ∩ T ∩ R` (nunca negativa), em m². Sem rocha, igual
    /// a `area_dentro_do_terreno`.
    pub area_sem_rocha: f64,
}

/// Plano `z = z0 + gx·(x − x0) + gy·(y − y0)`, de um triângulo não degenerado.
#[derive(Debug, Clone, Copy)]
struct Plano {
    p0: Ponto2,
    z0: f64,
    gx: f64,
    gy: f64,
}

impl Plano {
    /// Plano pelos três vértices. O triângulo vem de uma [`Tin`] (área em planta de pelo menos
    /// [`tol::AREA`]). Se algum coeficiente não for finito (cotas tão grandes que a diferença
    /// estoura, por exemplo), o erro sai aqui: depois, `recortar` com NaN descarta o pedaço em
    /// silêncio, e o volume sairia 0 com `Ok`.
    fn do_triangulo(t: &[Ponto3; 3]) -> Result<Plano, ErroCivil> {
        let [a, b, c] = *t;
        let (ab, ac) = (b.xy() - a.xy(), c.xy() - a.xy());
        let (dzb, dzc) = (b.z - a.z, c.z - a.z);
        let det = ab.vetorial(ac);
        let plano = Plano {
            p0: a.xy(),
            z0: a.z,
            gx: (dzb * ac.y - dzc * ab.y) / det,
            gy: (ab.x * dzc - ac.x * dzb) / det,
        };
        if [plano.z0, plano.gx, plano.gy].iter().all(|v| v.is_finite()) {
            Ok(plano)
        } else {
            Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Volume,
            )))
        }
    }

    fn cota(&self, p: Ponto2) -> f64 {
        self.z0 + self.gx * (p.x - self.p0.x) + self.gy * (p.y - self.p0.y)
    }
}

/// Área com sinal (positiva se anti-horário) de um polígono, pelo laço relativo ao primeiro
/// vértice.
pub(crate) fn area_poligono(p: &[Ponto2]) -> f64 {
    let Some(&o) = p.first() else {
        return 0.0;
    };
    let mut dobro = 0.0;
    for par in p.windows(2) {
        if let [u, v] = par {
            dobro += (*u - o).vetorial(*v - o);
        }
    }
    0.5 * dobro
}

/// Recorte de Sutherland–Hodgman pelo semiplano `f(p) >= 0`, com `f` afim. O ponto novo
/// numa aresta que cruza `f = 0` sai da interpolação linear (exata para `f` afim, a menos de
/// arredondamento).
pub(crate) fn recortar<F: Fn(Ponto2) -> f64>(poli: &[Ponto2], f: F) -> Vec<Ponto2> {
    let n = poli.len();
    let mut saida = Vec::with_capacity(n + 2);
    if n == 0 {
        return saida;
    }
    let valores: Vec<f64> = poli.iter().map(|&p| f(p)).collect();
    for (i, (&p, &fp)) in poli.iter().zip(&valores).enumerate() {
        let j = (i + 1) % n;
        let (Some(&q), Some(&fq)) = (poli.get(j), valores.get(j)) else {
            continue;
        };
        if fp >= 0.0 {
            saida.push(p);
        }
        if (fp > 0.0 && fq < 0.0) || (fp < 0.0 && fq > 0.0) {
            let s = fp / (fp - fq);
            saida.push(Ponto2::novo(p.x + s * (q.x - p.x), p.y + s * (q.y - p.y)));
        }
    }
    saida
}

/// Interseção em planta de um polígono com um convexo anti-horário `c` (as arestas de `c` em
/// sequência, sem indexação). Devolve vazio se o recorte cair abaixo de três vértices.
fn recortar_por_convexo(poli: &[Ponto2], c: &[Ponto2]) -> Vec<Ponto2> {
    let n = c.len();
    let mut atual = poli.to_vec();
    for i in 0..n {
        if atual.len() < 3 {
            return Vec::new();
        }
        let (Some(&u), Some(&v)) = (c.get(i), c.get((i + 1) % n)) else {
            return Vec::new();
        };
        let aresta = v - u;
        atual = recortar(&atual, |p| aresta.vetorial(p - u));
    }
    atual
}

/// Interseção em planta de um polígono com um triângulo anti-horário.
fn recortar_por_triangulo(poli: &[Ponto2], t: &[Ponto3; 3]) -> Vec<Ponto2> {
    let [a, b, c] = *t;
    recortar_por_convexo(poli, &[a.xy(), b.xy(), c.xy()])
}

/// Indica se dois triângulos de `tin` se sobrepõem em planta por mais de [`tol::AREA`]. Usa o
/// índice em grade da TIN e olha cada par uma vez (`j > i`). Com `usados`, só entram os
/// triângulos marcados como `true` (os que deram pedaço); com `None`, todos.
///
/// Por que não a soma por triângulo de T: com a mesma face repetida sobre um `t` de área
/// maior, a soma por `t` fica igual à área de `t` e não passa do limite. A soma não vê a
/// sobreposição quando a TIN cobre só parte de `t`; o par a par vê.
pub(crate) fn se_sobrepoe(tin: &Tin, usados: Option<&[bool]>) -> bool {
    let usado = |k: usize| usados.is_none_or(|u| u.get(k).copied().unwrap_or(false));
    for (i, e) in tin.lista_de_triangulos().iter().enumerate() {
        if !usado(i) {
            continue;
        }
        let [a, b, c] = *e;
        let poli = [a.xy(), b.xy(), c.xy()];
        let Some(cx) = caixa(&poli) else {
            continue;
        };
        for j in tin.grade().candidatos_retangulo(&cx) {
            if j <= i || !usado(j) {
                continue;
            }
            let Some(f) = tin.triangulo(j) else {
                continue;
            };
            if !caixas_se_tocam(&cx, f) {
                continue;
            }
            if area_poligono(&recortar_por_triangulo(&poli, f)).abs() > tol::AREA {
                return true;
            }
        }
    }
    false
}

/// Integral de `f` afim sobre o polígono convexo anti-horário, por triangulação em leque a
/// partir do primeiro vértice: Σ área(v0, vi, vi+1) · (f(v0) + f(vi) + f(vi+1)) / 3. Exata
/// para `f` afim.
fn integral<F: Fn(Ponto2) -> f64>(poli: &[Ponto2], f: F) -> f64 {
    let Some(&o) = poli.first() else {
        return 0.0;
    };
    let fo = f(o);
    let mut total = 0.0;
    for par in poli.get(1..).unwrap_or(&[]).windows(2) {
        if let [u, v] = par {
            let area = 0.5 * (*u - o).vetorial(*v - o);
            total += area * (fo + f(*u) + f(*v)) / 3.0;
        }
    }
    total
}

/// `∫ max(f, 0)` sobre o polígono: recorta pela reta `f = 0` e integra a parte `f >= 0`.
fn integral_positiva<F: Fn(Ponto2) -> f64 + Copy>(poli: &[Ponto2], f: F) -> f64 {
    let parte = recortar(poli, f);
    if parte.len() < 3 {
        return 0.0;
    }
    integral(&parte, f)
}

/// Indica se a caixa do triângulo toca o retângulo (bordas inclusivas, sem folga). Só
/// descarta candidatos do índice que não podem dar pedaço de área positiva.
fn caixas_se_tocam(r: &Retangulo, t: &[Ponto3; 3]) -> bool {
    let [a, b, c] = *t;
    let (min, max) = (r.min(), r.max());
    a.x.min(b.x).min(c.x) <= max.x
        && a.x.max(b.x).max(c.x) >= min.x
        && a.y.min(b.y).min(c.y) <= max.y
        && a.y.max(b.y).max(c.y) >= min.y
}

pub(crate) fn caixa(poli: &[Ponto2]) -> Option<Retangulo> {
    Retangulo::de_pontos(poli.iter().copied())
}

/// Acumuladores do cálculo.
#[derive(Default)]
struct Somas {
    corte: SomaCompensada,
    aterro: SomaCompensada,
    rocha: SomaCompensada,
    area_escavacao: SomaCompensada,
    area_dentro: SomaCompensada,
    area_rocha: SomaCompensada,
    /// Triângulos de R que deram pedaço (para a conferência de sobreposição de R).
    rocha_usada: Vec<bool>,
}

/// Corte em rocha no pedaço `p` (já dentro de E ∩ T): `∫ max(min(R, T) − E, 0)` sobre
/// `p ∩ R`, somando a área de `p ∩ R`. Confere a área do pedaço contra a rocha.
fn rocha_no_pedaco(
    rocha: &Tin,
    p: &[Ponto2],
    area_p: f64,
    terreno: Plano,
    escavacao: Plano,
    somas: &mut Somas,
) -> Result<(), ErroCivil> {
    let Some(cx) = caixa(p) else {
        return Ok(());
    };
    let mut soma_area = SomaCompensada::default();
    for j in rocha.grade().candidatos_retangulo(&cx) {
        let Some(r) = rocha.triangulo(j) else {
            continue;
        };
        if !caixas_se_tocam(&cx, r) {
            continue;
        }
        let q = recortar_por_triangulo(p, r);
        let area_q = area_poligono(&q);
        if q.len() < 3 || area_q <= 0.0 {
            continue;
        }
        soma_area.somar(area_q);
        somas.area_rocha.somar(area_q);
        if let Some(u) = somas.rocha_usada.get_mut(j) {
            *u = true;
        }
        let pr = Plano::do_triangulo(r)?;
        // onde R ≤ T, min(R, T) = R: integra max(R − E, 0)
        let abaixo = recortar(&q, |x| terreno.cota(x) - pr.cota(x));
        if abaixo.len() >= 3 {
            somas.rocha.somar(integral_positiva(&abaixo, |x| {
                pr.cota(x) - escavacao.cota(x)
            }));
        }
        // onde R > T, min(R, T) = T: integra max(T − E, 0)
        let acima = recortar(&q, |x| pr.cota(x) - terreno.cota(x));
        if acima.len() >= 3 {
            somas.rocha.somar(integral_positiva(&acima, |x| {
                terreno.cota(x) - escavacao.cota(x)
            }));
        }
    }
    if !tol::area_cabe(soma_area.valor(), area_p) {
        return Err(ErroCivil::AreaInconsistente);
    }
    Ok(())
}

/// Volumes entre a escavação E e o terreno T, com o corte separado em rocha pela superfície
/// R (topo de rocha) quando dada.
///
/// O cálculo é feito na origem de `escavacao`; T e R com outra origem são convertidos para
/// ela pela coordenada global, uma vez, na entrada. Domínio: a projeção em planta de E; a
/// parte de E fora de T não entra no volume (sai em `area_fora_do_terreno`) e a parte de
/// E ∩ T fora de R é toda solo (sai em `area_sem_rocha`).
///
/// Triângulos de E não podem se sobrepor. Em T (e em R), dois triângulos que dão pedaço dentro
/// de E e se sobrepõem são erro, mesmo que a sobreposição fique fora de E; sobreposição só
/// entre triângulos que não tocam E não é olhada.
///
/// # Erros
/// - [`ErroCivil::AreaInconsistente`]: E, T ou R com triângulos sobrepostos em planta (ver a
///   conferência de área no cabeçalho do módulo), ou corte em rocha maior que o corte total
///   além de [`tol::VOLUME`];
/// - `EntradaInvalida(ForaDaFaixa(Volume))`: algum resultado, ou coeficiente de plano de um
///   triângulo, não finito (cotas tão grandes que a conta estoura);
/// - `EntradaInvalida(ForaDaFaixa(Comprimento))` e os do índice espacial: coordenada que
///   deixa de ser finita na conversão de origem.
pub fn integrar(
    terreno: &Tin,
    rocha: Option<&Tin>,
    escavacao: &Tin,
) -> Result<VolumesEntreSuperficies, ErroCivil> {
    let origem = escavacao.origem();
    let terreno = terreno.na_origem(origem)?;
    let rocha = match rocha {
        Some(r) => Some(r.na_origem(origem)?),
        None => None,
    };
    if se_sobrepoe(escavacao, None) {
        return Err(ErroCivil::AreaInconsistente);
    }
    let mut somas = Somas {
        rocha_usada: vec![false; rocha.as_deref().map_or(0, Tin::numero_de_triangulos)],
        ..Somas::default()
    };
    let mut usados_t = vec![false; terreno.numero_de_triangulos()];
    for e in escavacao.lista_de_triangulos() {
        let [a, b, c] = *e;
        let poli_e = [a.xy(), b.xy(), c.xy()];
        let area_e = area_poligono(&poli_e);
        somas.area_escavacao.somar(area_e);
        let Some(cx) = caixa(&poli_e) else {
            continue;
        };
        let pe = Plano::do_triangulo(e)?;
        let mut soma_area = SomaCompensada::default();
        for i in terreno.grade().candidatos_retangulo(&cx) {
            let Some(t) = terreno.triangulo(i) else {
                continue;
            };
            if !caixas_se_tocam(&cx, t) {
                continue;
            }
            let p = recortar_por_triangulo(&poli_e, t);
            let area_p = area_poligono(&p);
            if p.len() < 3 || area_p <= 0.0 {
                continue;
            }
            soma_area.somar(area_p);
            somas.area_dentro.somar(area_p);
            if let Some(u) = usados_t.get_mut(i) {
                *u = true;
            }
            let pt = Plano::do_triangulo(t)?;
            let d = |x: Ponto2| pt.cota(x) - pe.cota(x);
            somas.corte.somar(integral_positiva(&p, d));
            somas.aterro.somar(integral_positiva(&p, |x| -d(x)));
            if let Some(r) = rocha.as_deref() {
                rocha_no_pedaco(r, &p, area_p, pt, pe, &mut somas)?;
            }
        }
        if !tol::area_cabe(soma_area.valor(), area_e) {
            return Err(ErroCivil::AreaInconsistente);
        }
    }
    if se_sobrepoe(&terreno, Some(&usados_t))
        || rocha
            .as_deref()
            .is_some_and(|r| se_sobrepoe(r, Some(&somas.rocha_usada)))
    {
        return Err(ErroCivil::AreaInconsistente);
    }
    fechar(&somas, rocha.is_some())
}

/// Monta o resultado a partir das somas, com os grampos e as conferências.
fn fechar(somas: &Somas, com_rocha: bool) -> Result<VolumesEntreSuperficies, ErroCivil> {
    // Conferência nos valores brutos: `max(0.0)` trocaria NaN por 0 e esconderia o problema.
    let (c, r, a, ar) = (
        somas.corte.valor(),
        somas.rocha.valor(),
        somas.aterro.valor(),
        somas.area_rocha.valor(),
    );
    let area_escavacao = somas.area_escavacao.valor();
    let area_dentro_do_terreno = somas.area_dentro.valor();
    let brutos = [c, r, a, ar, area_escavacao, area_dentro_do_terreno];
    if !brutos.iter().all(|v| v.is_finite()) {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Volume,
        )));
    }
    let corte_total = c.max(0.0);
    let corte_rocha = r.max(0.0);
    let aterro = a.max(0.0);
    let solo = corte_total - corte_rocha;
    if solo < -tol::VOLUME {
        return Err(ErroCivil::AreaInconsistente);
    }
    let area_sem_rocha = if com_rocha {
        (area_dentro_do_terreno - ar).max(0.0)
    } else {
        area_dentro_do_terreno
    };
    Ok(VolumesEntreSuperficies {
        corte_total,
        corte_rocha,
        corte_solo: solo.max(0.0),
        aterro,
        area_escavacao,
        area_dentro_do_terreno,
        area_fora_do_terreno: (area_escavacao - area_dentro_do_terreno).max(0.0),
        area_sem_rocha,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn p(x: f64, y: f64) -> Ponto2 {
        Ponto2::novo(x, y)
    }

    #[test]
    fn integral_em_leque_e_exata_para_funcao_afim_no_quadrado() {
        // Quadrado [0, 2]² e f = x + 3y: ∫ = ∫∫ x + 3y = 2·2 + 3·2·2 = 4 + 12 = 16
        // (∫₀² x dx · 2 = 4; 3 · ∫₀² y dy · 2 = 12). A média simples dos 4 vértices daria
        // f médio = (0 + 2 + 8 + 6)/4 = 4, área 4 → 16 também (quadrado é simétrico); no
        // pentágono abaixo ela erra.
        let q = [p(0.0, 0.0), p(2.0, 0.0), p(2.0, 2.0), p(0.0, 2.0)];
        let v = integral(&q, |x| x.x + 3.0 * x.y);
        assert!((v - 16.0).abs() <= 1e-12);
        // Trapézio (0,0), (4,0), (1,1), (0,1) com f = x: ∫ = ∫₀¹ ∫₀^{4−3y} x dx dy
        // = ∫₀¹ (4 − 3y)²/2 dy = [−(4 − 3y)³/18]₀¹ = (64 − 1)/18 = 3,5. A média simples
        // dos vértices daria (0 + 4 + 1 + 0)/4 · área 2,5 = 3,125 (errado).
        let t = [p(0.0, 0.0), p(4.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)];
        assert!((area_poligono(&t) - 2.5).abs() <= 1e-12);
        assert!((integral(&t, |x| x.x) - 3.5).abs() <= 1e-12);
    }

    #[test]
    fn integral_positiva_divide_na_reta_de_zero() {
        // Quadrado [0, 2]², f = x − 1: parte positiva é [1, 2] × [0, 2], ∫ (x − 1) = 2 · 1/2 = 1.
        let q = [p(0.0, 0.0), p(2.0, 0.0), p(2.0, 2.0), p(0.0, 2.0)];
        assert!((integral_positiva(&q, |x| x.x - 1.0) - 1.0).abs() <= 1e-12);
        assert!((integral_positiva(&q, |x| 1.0 - x.x) - 1.0).abs() <= 1e-12);
        // tudo negativo: zero; polígono vazio: zero
        assert!(integral_positiva(&q, |_| -1.0).abs() <= 0.0);
        assert!(integral(&[], |_| 1.0).abs() <= 0.0);
    }

    #[test]
    fn recorte_por_triangulo_disjunto_e_vazio() {
        let t = [
            Ponto3::novo(10.0, 10.0, 0.0),
            Ponto3::novo(11.0, 10.0, 0.0),
            Ponto3::novo(10.0, 11.0, 0.0),
        ];
        let q = [p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0)];
        assert!(area_poligono(&recortar_por_triangulo(&q, &t)).abs() <= 0.0);
    }

    #[test]
    fn plano_reproduz_os_vertices() {
        let t = [
            Ponto3::novo(1.0, 2.0, 3.0),
            Ponto3::novo(4.0, 2.5, -1.0),
            Ponto3::novo(0.5, 6.0, 7.0),
        ];
        let pl = Plano::do_triangulo(&t).unwrap();
        for v in t {
            assert!((pl.cota(v.xy()) - v.z).abs() <= 1e-12);
        }
    }
}

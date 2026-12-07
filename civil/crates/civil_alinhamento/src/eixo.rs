//! Eixo em planta: tangentes e curvas circulares.
//!
//! Convenções:
//! - Azimute em radianos, medido a partir do norte (+y), no sentido horário, em
//!   `[0, 2π)`: leste é π/2, sul é π, oeste é 3π/2.
//! - Afastamento: positivo à **direita** de quem anda no sentido crescente das estacas,
//!   negativo à esquerda (igual à base).
//! - Estaca: distância em metros desde o início do eixo, somada à estaca inicial dada em
//!   [`EixoPlanta::novo`].

use std::f64::consts::{PI, TAU};

use civil_base::{
    Degeneracao, ErroCivil, Estaca, ForaDoDominio, Grandeza, Invalida, Ponto2, Vetor2, tol,
};

/// Posição e direção do eixo numa estaca.
#[derive(Debug, Clone, Copy)]
pub struct PontoNoEixo {
    /// Posição no plano, nas coordenadas do eixo.
    pub ponto: Ponto2,
    /// Azimute da tangente no sentido crescente das estacas, em radianos, a partir do
    /// norte (+y), horário, em `[0, 2π)`. Numa quebra de direção vale o azimute do
    /// elemento que começa na estaca.
    pub azimute: f64,
}

/// Contrato de um eixo: posição por estaca e projeção de um ponto sobre o eixo.
pub trait Eixo {
    /// Comprimento total do eixo, em metros.
    fn comprimento(&self) -> f64;

    /// Posição e azimute na estaca `e`.
    ///
    /// Numa junção entre elementos (estaca de fim de um = início do seguinte) o azimute é o
    /// do elemento que **começa** na estaca; no fim do eixo, o do último elemento.
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito(Estaca))`: estaca NaN ou infinita;
    /// - `ForaDoDominio(EstacaForaDoEixo)`: estaca fora de `[inicial, inicial +
    ///   comprimento]`, com folga de [`tol::COMPRIMENTO`].
    fn ponto(&self, e: Estaca) -> Result<PontoNoEixo, ErroCivil>;

    /// Estaca e afastamento do pé da perpendicular de `p` ao eixo.
    ///
    /// O afastamento é positivo à direita do sentido do eixo. Só valem pés de
    /// perpendicular que caem dentro de um elemento (pontas incluídas); não há
    /// extrapolação: ponto além das pontas do eixo devolve `None`. Em arco, o pé do lado
    /// oposto do centro (antípoda) também é perpendicular, mas por decisão só vale com `p`
    /// dentro do círculo, para não levar um ponto de fora ao lado oposto da curva. Havendo
    /// mais de um pé, vale o de menor |afastamento| e, em empate dentro de
    /// [`tol::COMPRIMENTO`], o de menor estaca. `None` também se `p` não for finito.
    fn projetar(&self, p: Ponto2) -> Option<(Estaca, f64)>;
}

/// Elemento do eixo em planta, como o leitor o entrega.
#[derive(Debug, Clone, Copy)]
pub enum ElementoPlanta {
    /// Tangente (segmento de reta) de `a` até `b`.
    Reta {
        /// Início.
        a: Ponto2,
        /// Fim.
        b: Ponto2,
    },
    /// Arco de circunferência de `inicio` até `fim` em torno de `centro`.
    ///
    /// O ângulo central é medido de `inicio` a `fim` no sentido indicado por `horario` e
    /// fica em (0, 2π). Início igual ao fim é ambíguo (zero ou volta inteira) e é erro.
    Arco {
        /// Início do arco.
        inicio: Ponto2,
        /// Centro da circunferência.
        centro: Ponto2,
        /// Fim do arco.
        fim: Ponto2,
        /// `true` se o arco é percorrido no sentido horário (curva à direita).
        horario: bool,
    },
}

/// Aviso na construção do eixo (não impede o uso).
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum AvisoEixo {
    /// Os azimutes do fim de um elemento e do início do seguinte diferem.
    QuebraDeDirecao {
        /// Estaca onde os elementos se encontram.
        estaca: Estaca,
        /// Giro do azimute (seguinte menos anterior), em radianos, em `(-π, π]`.
        angulo: f64,
    },
}

/// Geometria interna de um elemento já validado.
#[derive(Debug, Clone, Copy)]
enum Geo {
    Reta {
        a: Ponto2,
        /// Direção unitária.
        dir: Vetor2,
    },
    Arco {
        centro: Ponto2,
        raio: f64,
        /// Ângulo (de `atan2`) do raio que vai do centro ao início.
        theta0: f64,
        /// `+1` anti-horário, `-1` horário.
        sentido: f64,
    },
}

/// Elemento validado do eixo, com suas estacas.
#[derive(Debug, Clone, Copy)]
pub struct ElementoNoEixo {
    elemento: ElementoPlanta,
    geo: Geo,
    /// Distância do início do eixo ao início do elemento.
    inicio_rel: f64,
    comprimento: f64,
    estaca_inicial: f64,
}

impl ElementoNoEixo {
    /// O elemento como foi dado.
    pub fn elemento(&self) -> ElementoPlanta {
        self.elemento
    }

    /// Estaca do início do elemento.
    pub fn estaca_inicio(&self) -> Estaca {
        Estaca(self.estaca_inicial + self.inicio_rel)
    }

    /// Estaca do fim do elemento.
    pub fn estaca_fim(&self) -> Estaca {
        Estaca(self.estaca_inicial + self.inicio_rel + self.comprimento)
    }

    /// Comprimento do elemento, em metros.
    pub fn comprimento(&self) -> f64 {
        self.comprimento
    }

    /// Indica se o elemento é um arco.
    pub fn e_arco(&self) -> bool {
        matches!(self.elemento, ElementoPlanta::Arco { .. })
    }

    fn ponto_em(&self, s: f64) -> Ponto2 {
        match self.geo {
            Geo::Reta { a, dir } => Ponto2::novo(a.x + dir.x * s, a.y + dir.y * s),
            Geo::Arco {
                centro,
                raio,
                theta0,
                sentido,
            } => {
                let theta = theta0 + sentido * s / raio;
                Ponto2::novo(centro.x + raio * theta.cos(), centro.y + raio * theta.sin())
            }
        }
    }

    /// Tangente unitária no sentido crescente das estacas.
    fn tangente_em(&self, s: f64) -> Vetor2 {
        match self.geo {
            Geo::Reta { dir, .. } => dir,
            Geo::Arco {
                raio,
                theta0,
                sentido,
                ..
            } => {
                let theta = theta0 + sentido * s / raio;
                Vetor2::novo(-sentido * theta.sin(), sentido * theta.cos())
            }
        }
    }

    fn azimute_em(&self, s: f64) -> f64 {
        azimute_de(self.tangente_em(s))
    }

    /// Candidatos a pé da perpendicular de `p`: pares (s no elemento, afastamento).
    fn pes(&self, p: Ponto2) -> Vec<(f64, f64)> {
        let mut saida = Vec::new();
        match self.geo {
            Geo::Reta { a, dir } => {
                let v = p - a;
                let t = v.escalar(dir);
                if t >= -tol::COMPRIMENTO && t <= self.comprimento + tol::COMPRIMENTO {
                    saida.push((t.max(0.0).min(self.comprimento), v.vetorial(dir)));
                }
            }
            Geo::Arco {
                centro,
                raio,
                theta0,
                sentido,
            } => {
                let v = p - centro;
                let theta_p = if tol::nulo_comprimento(v.comprimento()) {
                    theta0
                } else {
                    v.y.atan2(v.x)
                };
                // O pé antípoda (do outro lado do centro) também é pé de perpendicular com `p`
                // fora do círculo. Valer só com `p` dentro dele é uma DECISÃO: fora do círculo,
                // o antípoda levaria `p` ao lado oposto da curva (longe do que o usuário vê).
                let dentro = v.comprimento() < raio;
                let candidatos = [(theta_p, true), (theta_p + PI, dentro)];
                for (theta, vale) in candidatos {
                    if !vale {
                        continue;
                    }
                    let ds = normalizar_2pi(sentido * (theta - theta0)) * raio;
                    let s = if ds <= self.comprimento + tol::COMPRIMENTO {
                        ds.min(self.comprimento)
                    } else if TAU * raio - ds <= tol::COMPRIMENTO {
                        0.0
                    } else {
                        continue;
                    };
                    let pe = self.ponto_em(s);
                    let t = self.tangente_em(s);
                    // Normal à direita da tangente (tx, ty) é (ty, -tx).
                    let afastamento = (p - pe).vetorial(t);
                    saida.push((s, afastamento));
                }
            }
        }
        saida
    }
}

/// Eixo em planta: sequência contínua de tangentes e curvas circulares.
///
/// Implementa [`Eixo`]. Espiral não é suportada.
#[derive(Debug, Clone)]
pub struct EixoPlanta {
    estaca_inicial: f64,
    elementos: Vec<ElementoNoEixo>,
    comprimento: f64,
}

impl EixoPlanta {
    /// Constrói e valida o eixo.
    ///
    /// Devolve o eixo e os avisos de quebra de direção. A quebra é aviso (não erro): o
    /// azimute do fim de um elemento difere do início do seguinte além de uma tolerância
    /// angular derivada de [`tol::COMPRIMENTO`] (um erro de posição de 1e-4 m no
    /// comprimento do menor dos dois elementos, nunca menos que [`tol::ANGULO`]).
    /// Elementos curtos (até 10 vezes [`tol::COMPRIMENTO`], 1 mm) são pulados na
    /// comparação: vale o último elemento não curto contra o próximo não curto, e o aviso
    /// leva a estaca do início deste.
    ///
    /// # Erros
    /// - `EntradaInvalida(ElementosInsuficientes)`: lista vazia;
    /// - `EntradaInvalida(NaoFinito(Estaca | Comprimento))`: estaca inicial ou coordenada
    ///   NaN ou infinita;
    /// - `EntradaInvalida(ForaDaFaixa(Comprimento))`: coordenadas tão grandes que o
    ///   comprimento não cabe em `f64`;
    /// - `EntradaInvalida(ForaDaFaixa(Estaca))`: estaca final (`estaca_inicial +
    ///   comprimento`) não finita;
    /// - `Degenerada(SegmentoNulo)`: reta de comprimento nulo (`tol::COMPRIMENTO`);
    /// - `Degenerada(PontosCoincidentes)`: arco de raio nulo (início ou fim no centro) ou
    ///   arco com início igual ao fim;
    /// - `EntradaInvalida(RaiosDiferentes)`: |raio inicial − raio final| acima de
    ///   [`tol::COMPRIMENTO`];
    /// - `EntradaInvalida(ElementosDescontinuos)`: fim de um elemento longe do início do
    ///   seguinte (mais que [`tol::COMPRIMENTO`]).
    pub fn novo(
        estaca_inicial: Estaca,
        elementos: Vec<ElementoPlanta>,
    ) -> Result<(EixoPlanta, Vec<AvisoEixo>), ErroCivil> {
        if !estaca_inicial.0.is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Estaca,
            )));
        }
        if elementos.is_empty() {
            return Err(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes));
        }
        let mut validos: Vec<ElementoNoEixo> = Vec::with_capacity(elementos.len());
        let mut acumulado = 0.0_f64;
        for el in &elementos {
            let (geo, comprimento) = validar(el)?;
            validos.push(ElementoNoEixo {
                elemento: *el,
                geo,
                inicio_rel: acumulado,
                comprimento,
                estaca_inicial: estaca_inicial.0,
            });
            acumulado += comprimento;
        }
        if !acumulado.is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento,
            )));
        }
        if !(estaca_inicial.0 + acumulado).is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Estaca,
            )));
        }
        for par in validos.windows(2) {
            if let [ant, seg] = par
                && !extremos(&ant.elemento)
                    .1
                    .coincide(extremos(&seg.elemento).0)
            {
                return Err(ErroCivil::EntradaInvalida(Invalida::ElementosDescontinuos));
            }
        }
        let avisos = quebras_de_direcao(&validos);
        let eixo = EixoPlanta {
            estaca_inicial: estaca_inicial.0,
            elementos: validos,
            comprimento: acumulado,
        };
        Ok((eixo, avisos))
    }

    /// Elementos do eixo, em ordem, com suas estacas de início e fim.
    pub fn elementos(&self) -> &[ElementoNoEixo] {
        &self.elementos
    }

    /// Estaca do início do eixo.
    pub fn estaca_inicial(&self) -> Estaca {
        Estaca(self.estaca_inicial)
    }

    /// Estaca do fim do eixo (`estaca_inicial + comprimento`).
    pub fn estaca_final(&self) -> Estaca {
        Estaca(self.estaca_inicial + self.comprimento)
    }

    /// Acha o elemento e a distância dentro dele para a estaca `e`.
    fn localizar(&self, e: Estaca) -> Result<(&ElementoNoEixo, f64), ErroCivil> {
        if !e.0.is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Estaca,
            )));
        }
        let d = e.0 - self.estaca_inicial;
        if d < -tol::COMPRIMENTO || d > self.comprimento + tol::COMPRIMENTO {
            return Err(ErroCivil::ForaDoDominio(ForaDoDominio::EstacaForaDoEixo));
        }
        let d = d.max(0.0).min(self.comprimento);
        let el = self
            .elementos
            .iter()
            .find(|el| d < el.inicio_rel + el.comprimento)
            .or_else(|| self.elementos.last())
            .ok_or(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes))?;
        let s = (d - el.inicio_rel).max(0.0).min(el.comprimento);
        Ok((el, s))
    }
}

impl Eixo for EixoPlanta {
    fn comprimento(&self) -> f64 {
        self.comprimento
    }

    fn ponto(&self, e: Estaca) -> Result<PontoNoEixo, ErroCivil> {
        let (el, s) = self.localizar(e)?;
        Ok(PontoNoEixo {
            ponto: el.ponto_em(s),
            azimute: el.azimute_em(s),
        })
    }

    fn projetar(&self, p: Ponto2) -> Option<(Estaca, f64)> {
        if !p.e_finito() {
            return None;
        }
        let mut melhor: Option<(f64, f64)> = None; // (estaca relativa, afastamento)
        for el in &self.elementos {
            for (s, afastamento) in el.pes(p) {
                let candidato = (el.inicio_rel + s, afastamento);
                melhor = match melhor {
                    None => Some(candidato),
                    Some(atual) => Some(escolher(atual, candidato)),
                };
            }
        }
        melhor.map(|(s, afastamento)| (Estaca(self.estaca_inicial + s), afastamento))
    }
}

/// Entre dois candidatos (estaca, afastamento) fica o de menor |afastamento|; em empate
/// dentro de `tol::COMPRIMENTO`, o de menor estaca.
fn escolher(atual: (f64, f64), novo: (f64, f64)) -> (f64, f64) {
    let (a, n) = (atual.1.abs(), novo.1.abs());
    let novo_melhor = if tol::igual_comprimento(a, n) {
        novo.0 < atual.0
    } else {
        n < a
    };
    if novo_melhor { novo } else { atual }
}

/// Elemento é curto se não passa de [`FATOR_ELEMENTO_CURTO`] vezes [`tol::COMPRIMENTO`]
/// (1 mm): o erro de posição de `tol::COMPRIMENTO` já desvia sua direção em ≥ 0,1 rad, ou
/// seja, o azimute dele não é confiável.
const FATOR_ELEMENTO_CURTO: f64 = 10.0;

fn e_curto(el: &ElementoNoEixo) -> bool {
    el.comprimento <= FATOR_ELEMENTO_CURTO * tol::COMPRIMENTO
}

/// Avisos de quebra de direção entre elementos consecutivos **não curtos**.
///
/// Elementos curtos (ver [`FATOR_ELEMENTO_CURTO`]) não entram na comparação: compara-se o
/// azimute de saída do último elemento não curto com o de entrada do próximo não curto, de
/// modo que um trecho minúsculo não esconde (nem causa) uma quebra. O aviso leva a estaca
/// do início do elemento seguinte não curto e há no máximo um por par.
fn quebras_de_direcao(elementos: &[ElementoNoEixo]) -> Vec<AvisoEixo> {
    let mut avisos = Vec::new();
    let mut anterior: Option<&ElementoNoEixo> = None;
    for seg in elementos.iter().filter(|el| !e_curto(el)) {
        if let Some(ant) = anterior {
            let giro = giro_de_azimute(ant.azimute_em(ant.comprimento), seg.azimute_em(0.0));
            let menor = ant.comprimento.min(seg.comprimento);
            let limite = (tol::COMPRIMENTO / menor).max(tol::ANGULO);
            if giro.abs() > limite {
                avisos.push(AvisoEixo::QuebraDeDirecao {
                    estaca: seg.estaca_inicio(),
                    angulo: giro,
                });
            }
        }
        anterior = Some(seg);
    }
    avisos
}

/// Pontos de início e fim de um elemento, como foram dados.
fn extremos(el: &ElementoPlanta) -> (Ponto2, Ponto2) {
    match *el {
        ElementoPlanta::Reta { a, b } => (a, b),
        ElementoPlanta::Arco { inicio, fim, .. } => (inicio, fim),
    }
}

fn nao_finito() -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento))
}

/// Valida um elemento e devolve sua geometria e comprimento.
fn validar(el: &ElementoPlanta) -> Result<(Geo, f64), ErroCivil> {
    match *el {
        ElementoPlanta::Reta { a, b } => {
            if !(a.e_finito() && b.e_finito()) {
                return Err(nao_finito());
            }
            let v = b - a;
            let comprimento = v.comprimento();
            if !comprimento.is_finite() {
                return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                    Grandeza::Comprimento,
                )));
            }
            if tol::nulo_comprimento(comprimento) {
                return Err(ErroCivil::Degenerada(Degeneracao::SegmentoNulo));
            }
            let dir = Vetor2::novo(v.x / comprimento, v.y / comprimento);
            Ok((Geo::Reta { a, dir }, comprimento))
        }
        ElementoPlanta::Arco {
            inicio,
            centro,
            fim,
            horario,
        } => {
            if !(inicio.e_finito() && centro.e_finito() && fim.e_finito()) {
                return Err(nao_finito());
            }
            let r1v = inicio - centro;
            let r2v = fim - centro;
            let (r1, r2) = (r1v.comprimento(), r2v.comprimento());
            if !(r1.is_finite() && r2.is_finite()) {
                return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                    Grandeza::Comprimento,
                )));
            }
            if tol::nulo_comprimento(r1) || tol::nulo_comprimento(r2) {
                return Err(ErroCivil::Degenerada(Degeneracao::PontosCoincidentes));
            }
            if !tol::igual_comprimento(r1, r2) {
                return Err(ErroCivil::EntradaInvalida(Invalida::RaiosDiferentes));
            }
            if inicio.coincide(fim) {
                return Err(ErroCivil::Degenerada(Degeneracao::PontosCoincidentes));
            }
            let sentido = if horario { -1.0 } else { 1.0 };
            let theta0 = r1v.y.atan2(r1v.x);
            let theta1 = r2v.y.atan2(r2v.x);
            let angulo = normalizar_2pi(sentido * (theta1 - theta0));
            let raio = (r1 + r2) / 2.0;
            let comprimento = raio * angulo;
            if tol::nulo_comprimento(comprimento) {
                return Err(ErroCivil::Degenerada(Degeneracao::SegmentoNulo));
            }
            Ok((
                Geo::Arco {
                    centro,
                    raio,
                    theta0,
                    sentido,
                },
                comprimento,
            ))
        }
    }
}

/// Leva um ângulo para `[0, 2π)`, sem `-0.0` (o zero sai sempre com sinal positivo).
fn normalizar_2pi(a: f64) -> f64 {
    let r = a.rem_euclid(TAU);
    // `r > 0.0` também descarta o `-0.0` (que `rem_euclid` preserva): o resultado nunca
    // tem bit de sinal negativo.
    if r > 0.0 && r < TAU { r } else { 0.0 }
}

/// Azimute (a partir do norte, horário, em `[0, 2π)`) de um vetor de direção.
fn azimute_de(t: Vetor2) -> f64 {
    normalizar_2pi(t.x.atan2(t.y))
}

/// Giro de `de` para `para`, em `(-π, π]`.
fn giro_de_azimute(de: f64, para: f64) -> f64 {
    let d = (para - de).rem_euclid(TAU);
    if d > PI { d - TAU } else { d }
}

#[cfg(test)]
mod testes {
    use super::*;

    const R: f64 = 100.0;

    fn p(x: f64, y: f64) -> Ponto2 {
        Ponto2::novo(x, y)
    }

    fn reta(a: (f64, f64), b: (f64, f64)) -> ElementoPlanta {
        ElementoPlanta::Reta {
            a: p(a.0, a.1),
            b: p(b.0, b.1),
        }
    }

    fn arco(i: (f64, f64), c: (f64, f64), f: (f64, f64), horario: bool) -> ElementoPlanta {
        ElementoPlanta::Arco {
            inicio: p(i.0, i.1),
            centro: p(c.0, c.1),
            fim: p(f.0, f.1),
            horario,
        }
    }

    fn eixo(est: f64, els: Vec<ElementoPlanta>) -> (EixoPlanta, Vec<AvisoEixo>) {
        EixoPlanta::novo(Estaca(est), els).unwrap()
    }

    fn dif_ang(a: f64, b: f64) -> f64 {
        giro_de_azimute(a, b).abs()
    }

    fn confere_ponto(e: &EixoPlanta, est: f64, x: f64, y: f64, az: f64) {
        let r = e.ponto(Estaca(est)).unwrap();
        assert!(
            tol::igual_comprimento(r.ponto.x, x) && tol::igual_comprimento(r.ponto.y, y),
            "estaca {est}: ({}, {}) em vez de ({x}, {y})",
            r.ponto.x,
            r.ponto.y
        );
        assert!(
            tol::nulo_angulo(dif_ang(r.azimute, az)),
            "estaca {est}: azimute {} em vez de {az}",
            r.azimute
        );
        assert!((0.0..TAU).contains(&r.azimute));
    }

    /// Reta de (0,0) a (100,0), arco horário de raio 100 e 90°, reta para o sul.
    fn eixo_tres_elementos() -> EixoPlanta {
        let (e, avisos) = eixo(
            0.0,
            vec![
                reta((0.0, 0.0), (100.0, 0.0)),
                arco((100.0, 0.0), (100.0, -R), (200.0, -R), true),
                reta((200.0, -R), (200.0, -300.0)),
            ],
        );
        assert!(avisos.is_empty());
        e
    }

    #[test]
    fn reta_leste_ponto_e_azimute() {
        let (e, avisos) = eixo(0.0, vec![reta((10.0, 20.0), (110.0, 20.0))]);
        assert!(avisos.is_empty());
        assert!(tol::igual_comprimento(e.comprimento(), 100.0));
        confere_ponto(&e, 0.0, 10.0, 20.0, PI / 2.0);
        confere_ponto(&e, 40.0, 50.0, 20.0, PI / 2.0);
        confere_ponto(&e, 100.0, 110.0, 20.0, PI / 2.0);
    }

    #[test]
    fn reta_diagonal_e_azimutes_cardeais() {
        let (e, _) = eixo(0.0, vec![reta((0.0, 0.0), (30.0, 40.0))]);
        confere_ponto(&e, 25.0, 15.0, 20.0, (30.0_f64).atan2(40.0));
        let (n, _) = eixo(0.0, vec![reta((0.0, 0.0), (0.0, 10.0))]);
        assert!(tol::nulo_angulo(dif_ang(
            n.ponto(Estaca(5.0)).unwrap().azimute,
            0.0
        )));
        let (s, _) = eixo(0.0, vec![reta((0.0, 0.0), (0.0, -10.0))]);
        confere_ponto(&s, 5.0, 0.0, -5.0, PI);
        let (o, _) = eixo(0.0, vec![reta((0.0, 0.0), (-10.0, 0.0))]);
        confere_ponto(&o, 5.0, -5.0, 0.0, 3.0 * PI / 2.0);
    }

    #[test]
    fn estaca_inicial_diferente_de_zero() {
        let (e, _) = eixo(1000.0, vec![reta((0.0, 0.0), (100.0, 0.0))]);
        assert!(tol::igual_comprimento(e.estaca_inicial().0, 1000.0));
        assert!(tol::igual_comprimento(e.estaca_final().0, 1100.0));
        confere_ponto(&e, 1040.0, 40.0, 0.0, PI / 2.0);
        assert!(e.ponto(Estaca(40.0)).is_err());
    }

    #[test]
    fn arco_horario_90_graus() {
        let (e, _) = eixo(
            0.0,
            vec![arco((100.0, 0.0), (100.0, -R), (200.0, -R), true)],
        );
        let quarto = R * PI / 2.0;
        assert!(tol::igual_comprimento(e.comprimento(), quarto));
        confere_ponto(&e, 0.0, 100.0, 0.0, PI / 2.0);
        let c = (PI / 4.0).cos() * R;
        confere_ponto(&e, quarto / 2.0, 100.0 + c, -R + c, 3.0 * PI / 4.0);
        confere_ponto(&e, quarto, 200.0, -R, PI);
    }

    #[test]
    fn arco_anti_horario_90_graus() {
        let (e, _) = eixo(0.0, vec![arco((100.0, 0.0), (100.0, R), (200.0, R), false)]);
        let quarto = R * PI / 2.0;
        assert!(tol::igual_comprimento(e.comprimento(), quarto));
        confere_ponto(&e, 0.0, 100.0, 0.0, PI / 2.0);
        let c = (PI / 4.0).cos() * R;
        confere_ponto(&e, quarto / 2.0, 100.0 + c, R - c, PI / 4.0);
        confere_ponto(&e, quarto, 200.0, R, 0.0);
    }

    #[test]
    fn arco_de_270_graus_horario() {
        // De (100,0) a (0,100) em volta de (0,0), horário: 270°.
        let (e, _) = eixo(0.0, vec![arco((100.0, 0.0), (0.0, 0.0), (0.0, R), true)]);
        assert!(tol::igual_comprimento(e.comprimento(), R * 1.5 * PI));
        // Meio caminho: 135° horários a partir de +x, ou seja, ângulo -135° (sudoeste),
        // andando para noroeste (azimute 315°).
        let c = (PI / 4.0).cos() * R;
        confere_ponto(&e, R * 0.75 * PI, -c, -c, 7.0 * PI / 4.0);
    }

    #[test]
    fn tres_elementos_tangentes_sem_aviso() {
        let e = eixo_tres_elementos();
        let quarto = R * PI / 2.0;
        assert!(tol::igual_comprimento(
            e.comprimento(),
            100.0 + quarto + 200.0
        ));
        assert_eq!(e.elementos().len(), 3);
        let els = e.elementos();
        assert!(els.iter().filter(|x| x.e_arco()).count() == 1);
        assert!(tol::igual_comprimento(els[1].estaca_inicio().0, 100.0));
        assert!(tol::igual_comprimento(
            els[1].estaca_fim().0,
            100.0 + quarto
        ));
        confere_ponto(&e, 50.0, 50.0, 0.0, PI / 2.0);
        confere_ponto(&e, 100.0 + quarto + 50.0, 200.0, -150.0, PI);
        // No fim do eixo.
        confere_ponto(&e, e.comprimento(), 200.0, -300.0, PI);
    }

    #[test]
    fn estaca_fora_do_eixo() {
        let e = eixo_tres_elementos();
        let fora = Some(ErroCivil::ForaDoDominio(ForaDoDominio::EstacaForaDoEixo));
        assert_eq!(e.ponto(Estaca(-1.0)).err(), fora);
        assert_eq!(e.ponto(Estaca(e.comprimento() + 1.0)).err(), fora);
        // Folga de tol::COMPRIMENTO nas pontas.
        assert!(e.ponto(Estaca(-tol::COMPRIMENTO / 2.0)).is_ok());
        assert!(
            e.ponto(Estaca(e.comprimento() + tol::COMPRIMENTO / 2.0))
                .is_ok()
        );
        assert!(
            e.ponto(Estaca(e.comprimento() + 2.0 * tol::COMPRIMENTO))
                .is_err()
        );
        assert_eq!(
            e.ponto(Estaca(f64::NAN)).err(),
            Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Estaca
            )))
        );
    }

    #[test]
    fn projetar_e_ponto_ida_e_volta() {
        let e = eixo_tres_elementos();
        let pontos = [
            // Reta 1: dois lados.
            p(30.0, 12.0),
            p(60.0, -7.5),
            // Arco: dentro (lado do centro, à direita) e fora (à esquerda).
            p(150.0, -60.0),
            p(180.0, -20.0),
            p(160.0, 5.0),
            p(140.0, -90.0),
            // Reta final: dois lados.
            p(185.0, -200.0),
            p(212.0, -250.0),
        ];
        for q in pontos {
            let (est, off) = e
                .projetar(q)
                .unwrap_or_else(|| panic!("sem projeção para ({}, {})", q.x, q.y));
            let pe = e.ponto(est).unwrap();
            // Normal à direita do azimute: (cos az, -sin az).
            let x = pe.ponto.x + off * pe.azimute.cos();
            let y = pe.ponto.y - off * pe.azimute.sin();
            assert!(
                tol::igual_comprimento(x, q.x) && tol::igual_comprimento(y, q.y),
                "ida e volta falhou em ({}, {}): voltou ({x}, {y})",
                q.x,
                q.y
            );
        }
    }

    #[test]
    fn afastamento_positivo_a_direita() {
        let (e, _) = eixo(0.0, vec![reta((0.0, 0.0), (100.0, 0.0))]);
        // Eixo para leste: a direita é o sul.
        let (est, off) = e.projetar(p(40.0, -5.0)).unwrap();
        assert!(tol::igual_comprimento(est.0, 40.0));
        assert!(tol::igual_comprimento(off, 5.0));
        let (_, off) = e.projetar(p(40.0, 3.0)).unwrap();
        assert!(tol::igual_comprimento(off, -3.0));

        // Arco horário (centro à direita): ponto mais perto do centro tem afastamento positivo.
        let a = eixo(
            0.0,
            vec![arco((100.0, 0.0), (100.0, -R), (200.0, -R), true)],
        )
        .0;
        let c = (PI / 4.0).cos();
        let (est, off) = a.projetar(p(100.0 + 80.0 * c, -R + 80.0 * c)).unwrap();
        assert!(tol::igual_comprimento(est.0, R * PI / 4.0));
        assert!(tol::igual_comprimento(off, 20.0));
        let (_, off) = a.projetar(p(100.0 + 130.0 * c, -R + 130.0 * c)).unwrap();
        assert!(tol::igual_comprimento(off, -30.0));
        // Arco anti-horário (centro à esquerda): sinal oposto.
        let b = eixo(0.0, vec![arco((100.0, 0.0), (100.0, R), (200.0, R), false)]).0;
        let (_, off) = b.projetar(p(100.0 + 80.0 * c, R - 80.0 * c)).unwrap();
        assert!(tol::igual_comprimento(off, -20.0));
    }

    #[test]
    fn projetar_alem_das_pontas_e_none() {
        let (e, _) = eixo(0.0, vec![reta((0.0, 0.0), (100.0, 0.0))]);
        assert!(e.projetar(p(-5.0, 1.0)).is_none());
        assert!(e.projetar(p(105.0, 1.0)).is_none());
        assert!(e.projetar(p(f64::NAN, 1.0)).is_none());
        // Nas pontas, vale.
        let (est, _) = e.projetar(p(0.0, 2.0)).unwrap();
        assert!(tol::igual_comprimento(est.0, 0.0));
        let (est, _) = e.projetar(p(100.0, 2.0)).unwrap();
        assert!(tol::igual_comprimento(est.0, 100.0));
        // Arco de 90°: ponto na direção radial fora do arco.
        let a = eixo(
            0.0,
            vec![arco((100.0, 0.0), (100.0, -R), (200.0, -R), true)],
        )
        .0;
        assert!(a.projetar(p(100.0 - 50.0, -R + 50.0)).is_none());
    }

    #[test]
    fn projetar_devolve_estaca_com_estaca_inicial() {
        let (e, _) = eixo(500.0, vec![reta((0.0, 0.0), (100.0, 0.0))]);
        let (est, off) = e.projetar(p(25.0, -2.0)).unwrap();
        assert!(tol::igual_comprimento(est.0, 525.0));
        assert!(tol::igual_comprimento(off, 2.0));
    }

    #[test]
    fn varias_respostas_vale_menor_afastamento() {
        // Arco horário de 270° (centro na origem): ponto a 10 m do centro tem pés a 10 m
        // (lado próximo) e a 110 m do outro lado; vale o de menor |afastamento|.
        let a = eixo(0.0, vec![arco((100.0, 0.0), (0.0, 0.0), (0.0, R), true)]).0;
        let (est, off) = a.projetar(p(-10.0, 0.0)).unwrap();
        // Pé próximo: ângulo 180°, que no sentido horário a partir de 0° está a 180°.
        assert!(tol::igual_comprimento(est.0, R * PI));
        assert!(tol::igual_comprimento(off.abs(), 90.0));
        // Empate de afastamento: ponto no centro, todos os pés a |R|; vale a menor estaca.
        let (est, off) = a.projetar(p(0.0, 0.0)).unwrap();
        assert!(tol::igual_comprimento(est.0, 0.0));
        assert!(tol::igual_comprimento(off, R));
    }

    #[test]
    fn eixo_que_volta_sobre_si_menor_estaca_no_empate() {
        // Duas retas paralelas, a segunda de volta: (0,0)->(100,0)->(100,10)->(0,10).
        let (e, avisos) = eixo(
            0.0,
            vec![
                reta((0.0, 0.0), (100.0, 0.0)),
                reta((100.0, 0.0), (100.0, 10.0)),
                reta((100.0, 10.0), (0.0, 10.0)),
            ],
        );
        assert_eq!(avisos.len(), 2);
        // Ponto a meio caminho entre as duas: |afastamento| igual (5 m): vale a menor estaca.
        let (est, off) = e.projetar(p(40.0, 5.0)).unwrap();
        assert!(tol::igual_comprimento(est.0, 40.0));
        assert!(tol::igual_comprimento(off, -5.0));
        // Mais perto da volta: vale a volta.
        let (est, _) = e.projetar(p(40.0, 8.0)).unwrap();
        assert!(tol::igual_comprimento(est.0, 100.0 + 10.0 + 60.0));
    }

    #[test]
    fn quebra_de_direcao_vira_aviso_com_a_estaca() {
        let (e, avisos) = eixo(
            50.0,
            vec![
                reta((0.0, 0.0), (100.0, 0.0)),
                reta((100.0, 0.0), (100.0, 80.0)),
            ],
        );
        assert!(tol::igual_comprimento(e.comprimento(), 180.0));
        assert_eq!(avisos.len(), 1);
        match avisos[0] {
            AvisoEixo::QuebraDeDirecao { estaca, angulo } => {
                assert!(tol::igual_comprimento(estaca.0, 150.0));
                // De leste (90°) para norte (0°): giro de -90°.
                assert!(tol::igual_angulo(angulo, -PI / 2.0));
            }
        }
        // O ponto na quebra usa o azimute do elemento seguinte.
        confere_ponto(&e, 150.0, 100.0, 0.0, 0.0);
    }

    #[test]
    fn quebra_entre_reta_e_arco_nao_tangente() {
        // Reta para leste e arco anti-horário que começa apontando para o norte.
        let (_, avisos) = eixo(
            0.0,
            vec![
                reta((0.0, 0.0), (100.0, 0.0)),
                arco((100.0, 0.0), (200.0, 0.0), (200.0, 100.0), true),
            ],
        );
        assert_eq!(avisos.len(), 1);
    }

    #[test]
    fn erro_lista_vazia() {
        assert_eq!(
            EixoPlanta::novo(Estaca(0.0), vec![]).err(),
            Some(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes))
        );
    }

    #[test]
    fn erro_descontinuidade() {
        let r = EixoPlanta::novo(
            Estaca(0.0),
            vec![
                reta((0.0, 0.0), (100.0, 0.0)),
                reta((100.5, 0.0), (200.0, 0.0)),
            ],
        );
        assert_eq!(
            r.err(),
            Some(ErroCivil::EntradaInvalida(Invalida::ElementosDescontinuos))
        );
        // Dentro da tolerância é aceito.
        let r = EixoPlanta::novo(
            Estaca(0.0),
            vec![
                reta((0.0, 0.0), (100.0, 0.0)),
                reta((100.0 + tol::COMPRIMENTO / 2.0, 0.0), (200.0, 0.0)),
            ],
        );
        assert!(r.is_ok());
    }

    #[test]
    fn erro_comprimento_nulo() {
        let r = EixoPlanta::novo(Estaca(0.0), vec![reta((5.0, 5.0), (5.0, 5.0))]);
        assert_eq!(
            r.err(),
            Some(ErroCivil::Degenerada(Degeneracao::SegmentoNulo))
        );
        let r = EixoPlanta::novo(
            Estaca(0.0),
            vec![reta((5.0, 5.0), (5.0 + tol::COMPRIMENTO / 2.0, 5.0))],
        );
        assert_eq!(
            r.err(),
            Some(ErroCivil::Degenerada(Degeneracao::SegmentoNulo))
        );
    }

    #[test]
    fn erro_raio_nulo() {
        let r = EixoPlanta::novo(
            Estaca(0.0),
            vec![arco((10.0, 10.0), (10.0, 10.0), (10.0, 10.0), true)],
        );
        assert_eq!(
            r.err(),
            Some(ErroCivil::Degenerada(Degeneracao::PontosCoincidentes))
        );
        // Só o início no centro.
        let r = EixoPlanta::novo(
            Estaca(0.0),
            vec![arco((10.0, 10.0), (10.0, 10.0), (20.0, 10.0), true)],
        );
        assert_eq!(
            r.err(),
            Some(ErroCivil::Degenerada(Degeneracao::PontosCoincidentes))
        );
    }

    #[test]
    fn erro_raios_diferentes() {
        let r = EixoPlanta::novo(
            Estaca(0.0),
            vec![arco((100.0, 0.0), (0.0, 0.0), (0.0, -99.0), true)],
        );
        assert_eq!(
            r.err(),
            Some(ErroCivil::EntradaInvalida(Invalida::RaiosDiferentes))
        );
    }

    #[test]
    fn erro_arco_com_inicio_igual_ao_fim() {
        let r = EixoPlanta::novo(
            Estaca(0.0),
            vec![arco((100.0, 0.0), (0.0, 0.0), (100.0, 0.0), false)],
        );
        assert_eq!(
            r.err(),
            Some(ErroCivil::Degenerada(Degeneracao::PontosCoincidentes))
        );
    }

    #[test]
    fn erro_nao_finito() {
        let nf = Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Comprimento,
        )));
        assert_eq!(
            EixoPlanta::novo(Estaca(0.0), vec![reta((f64::NAN, 0.0), (1.0, 1.0))]).err(),
            nf
        );
        assert_eq!(
            EixoPlanta::novo(
                Estaca(0.0),
                vec![arco((1.0, 0.0), (0.0, f64::INFINITY), (0.0, 1.0), true)]
            )
            .err(),
            nf
        );
        assert_eq!(
            EixoPlanta::novo(Estaca(f64::NAN), vec![reta((0.0, 0.0), (1.0, 1.0))]).err(),
            Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Estaca
            )))
        );
        // Coordenadas finitas cujo comprimento estoura.
        assert_eq!(
            EixoPlanta::novo(Estaca(0.0), vec![reta((-f64::MAX, 0.0), (f64::MAX, 0.0))]).err(),
            Some(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento
            )))
        );
    }

    #[test]
    fn coordenadas_utm_mantem_precisao() {
        let (e, avisos) = eixo(
            0.0,
            vec![
                reta((7_500_000.0, 7_500_000.0), (7_500_100.0, 7_500_000.0)),
                arco(
                    (7_500_100.0, 7_500_000.0),
                    (7_500_100.0, 7_499_900.0),
                    (7_500_200.0, 7_499_900.0),
                    true,
                ),
            ],
        );
        assert!(avisos.is_empty());
        let q = p(7_500_150.0, 7_499_950.0);
        let (est, off) = e.projetar(q).unwrap();
        let pe = e.ponto(est).unwrap();
        let x = pe.ponto.x + off * pe.azimute.cos();
        let y = pe.ponto.y - off * pe.azimute.sin();
        assert!(tol::igual_comprimento(x, q.x) && tol::igual_comprimento(y, q.y));
    }

    #[test]
    fn reta_folga_nas_pontas_prende_na_ponta() {
        let (e, _) = eixo(0.0, vec![reta((0.0, 0.0), (100.0, 0.0))]);
        let meia = tol::COMPRIMENTO / 2.0;
        // Um pouco antes do início, dentro da folga: estaca presa em 0, ponto à esquerda.
        let (est, off) = e.projetar(p(-meia, 1.0)).unwrap();
        assert!(est.0.total_cmp(&0.0).is_eq(), "estaca {}", est.0);
        assert!(tol::igual_comprimento(off, -1.0));
        // Idem depois do fim: presa no comprimento.
        let (est, off) = e.projetar(p(100.0 + meia, 1.0)).unwrap();
        assert!(est.0.total_cmp(&100.0).is_eq(), "estaca {}", est.0);
        assert!(tol::igual_comprimento(off, -1.0));
        // Fora da folga: nada.
        assert!(e.projetar(p(-2.0 * tol::COMPRIMENTO, 1.0)).is_none());
        assert!(e.projetar(p(100.0 + 2.0 * tol::COMPRIMENTO, 1.0)).is_none());
    }

    #[test]
    fn arco_folga_nas_pontas_e_volta_inteira() {
        // Arco anti-horário de 90°, centro na origem, raio 100, começa em (100,0).
        let a = eixo(0.0, vec![arco((R, 0.0), (0.0, 0.0), (0.0, R), false)]).0;
        let fim = R * PI / 2.0;
        // 1e-7 rad antes do início (1e-5 m), fora do raio: estaca inicial presa em 0.
        let antes = -1e-7_f64;
        let q = p(150.0 * antes.cos(), 150.0 * antes.sin());
        let (est, off) = a.projetar(q).unwrap();
        assert!(est.0.total_cmp(&0.0).is_eq(), "estaca {}", est.0);
        // Anti-horário: o exterior fica à direita.
        assert!(tol::igual_comprimento(off, 50.0));
        // 1e-7 rad depois do fim, idem na ponta final.
        let depois = PI / 2.0 + 1e-7;
        let q = p(150.0 * depois.cos(), 150.0 * depois.sin());
        let (est, _) = a.projetar(q).unwrap();
        assert!(est.0.total_cmp(&fim).is_eq(), "estaca {}", est.0);
        // 2e-6 rad antes do início (2e-4 m, acima da folga): nada.
        let longe = -2e-6_f64;
        assert!(
            a.projetar(p(150.0 * longe.cos(), 150.0 * longe.sin()))
                .is_none()
        );
    }

    /// Arco anti-horário de 359,94°, raio 50, centro na origem; o vão fica entre 359,94° e 360°.
    fn arco_quase_volta_inteira() -> EixoPlanta {
        let fim = 359.94_f64.to_radians();
        eixo(
            0.0,
            vec![arco(
                (50.0, 0.0),
                (0.0, 0.0),
                (50.0 * fim.cos(), 50.0 * fim.sin()),
                false,
            )],
        )
        .0
    }

    #[test]
    fn antipoda_so_vale_com_o_ponto_dentro_do_circulo() {
        let e = arco_quase_volta_inteira();
        let no_vao = 359.97_f64.to_radians();
        // Fora do círculo, no vão: o pé antípoda não vale (levaria ao lado oposto).
        assert!(
            e.projetar(p(51.0 * no_vao.cos(), 51.0 * no_vao.sin()))
                .is_none()
        );
        // Dentro do círculo, no vão: vale o pé antípoda, a 99 m, com a estaca do ângulo 179,97°.
        let (est, off) = e
            .projetar(p(49.0 * no_vao.cos(), 49.0 * no_vao.sin()))
            .unwrap();
        assert!(tol::igual_comprimento(
            est.0,
            50.0 * 179.97_f64.to_radians()
        ));
        assert!(tol::igual_comprimento(off.abs(), 99.0));
    }

    #[test]
    fn quebra_escondida_por_elemento_curto_e_avisada() {
        // Reta de 100 m a 0°, reta de 2e-4 m a 14°, reta a 28°: 28° de quebra real.
        let a14 = 14.0_f64.to_radians();
        let a28 = 28.0_f64.to_radians();
        let curto = 2e-4_f64;
        let p1 = (100.0, 0.0);
        let p2 = (p1.0 + curto * a14.cos(), p1.1 + curto * a14.sin());
        let p3 = (p2.0 + 100.0 * a28.cos(), p2.1 + 100.0 * a28.sin());
        let (e, avisos) = eixo(0.0, vec![reta((0.0, 0.0), p1), reta(p1, p2), reta(p2, p3)]);
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        match avisos[0] {
            AvisoEixo::QuebraDeDirecao { estaca, angulo } => {
                // Estaca do início do elemento seguinte não curto (o terceiro).
                assert!(tol::igual_comprimento(estaca.0, 100.0 + curto));
                assert!(tol::igual_angulo(angulo, -28.0_f64.to_radians()));
            }
        }
        assert_eq!(e.elementos().len(), 3);
    }

    #[test]
    fn elemento_de_meio_milimetro_ainda_e_curto() {
        // 5e-4 m está entre 2,5e-4 (2,5 x tol) e 1 mm (10 x tol): fixa FATOR_ELEMENTO_CURTO.
        // Tratado como curto, só a quebra real de 28° entre os longos é avisada; se o fator
        // caísse para 2,5 o trecho entraria na comparação e geraria dois avisos de 14°.
        let a14 = 14.0_f64.to_radians();
        let a28 = 28.0_f64.to_radians();
        let curto = 5e-4_f64;
        let p1 = (100.0, 0.0);
        let p2 = (p1.0 + curto * a14.cos(), p1.1 + curto * a14.sin());
        let p3 = (p2.0 + 100.0 * a28.cos(), p2.1 + 100.0 * a28.sin());
        let (_, avisos) = eixo(0.0, vec![reta((0.0, 0.0), p1), reta(p1, p2), reta(p2, p3)]);
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        match avisos[0] {
            AvisoEixo::QuebraDeDirecao { estaca, angulo } => {
                assert!(tol::igual_comprimento(estaca.0, 100.0 + curto));
                assert!(tol::igual_angulo(angulo, -28.0_f64.to_radians()));
            }
        }
        // Logo acima de 1 mm o elemento já conta: vira trecho comparável e gera dois avisos.
        let longo = 1.5e-3_f64;
        let q2 = (p1.0 + longo * a14.cos(), p1.1 + longo * a14.sin());
        let q3 = (q2.0 + 100.0 * a28.cos(), q2.1 + 100.0 * a28.sin());
        let (_, avisos) = eixo(0.0, vec![reta((0.0, 0.0), p1), reta(p1, q2), reta(q2, q3)]);
        assert_eq!(avisos.len(), 2, "{avisos:?}");
    }

    #[test]
    fn elemento_curto_alinhado_nao_gera_aviso() {
        // Mesma geometria, mas o trecho curto e o seguinte seguem a direção do primeiro.
        let (_, avisos) = eixo(
            0.0,
            vec![
                reta((0.0, 0.0), (100.0, 0.0)),
                reta((100.0, 0.0), (100.0002, 0.0)),
                reta((100.0002, 0.0), (200.0, 0.0)),
            ],
        );
        assert!(avisos.is_empty());
        // Curto torto entre dois longos alinhados: é ruído de posição, não quebra.
        let (_, avisos) = eixo(
            0.0,
            vec![
                reta((0.0, 0.0), (100.0, 0.0)),
                reta((100.0, 0.0), (100.0001, 0.0001)),
                reta((100.0001, 0.0001), (200.0, 0.0001)),
            ],
        );
        assert!(avisos.is_empty(), "{avisos:?}");
    }

    #[test]
    fn estaca_final_estourando_e_erro() {
        assert_eq!(
            EixoPlanta::novo(Estaca(1e308), vec![reta((0.0, 0.0), (1e308, 0.0))]).err(),
            Some(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Estaca
            )))
        );
    }

    #[test]
    fn azimute_nunca_e_menos_zero() {
        // Arco anti-horário com início em theta0 = 0: tangente (-0, 1), atan2 dá -0.
        let a = eixo(0.0, vec![arco((R, 0.0), (0.0, 0.0), (0.0, R), false)]).0;
        let az = a.ponto(Estaca(0.0)).unwrap().azimute;
        assert!(az.is_sign_positive(), "azimute {az:?}");
        assert!((0.0..TAU).contains(&az));
        assert!(normalizar_2pi(-0.0).is_sign_positive());
        assert!(normalizar_2pi(0.0).is_sign_positive());
        assert!(normalizar_2pi(TAU).is_sign_positive());
        assert!(azimute_de(Vetor2::novo(-0.0, 1.0)).is_sign_positive());
        assert!(tol::nulo_angulo(normalizar_2pi(TAU)));
    }

    #[test]
    fn juncao_devolve_azimute_do_elemento_que_comeca() {
        let e = eixo_tres_elementos();
        // Junção reta-arco em 100: o arco começa para leste (reta também); a segunda
        // junção (arco-reta) vale o azimute da reta final, para o sul.
        let quarto = R * PI / 2.0;
        let az = e.ponto(Estaca(100.0 + quarto)).unwrap().azimute;
        assert!(tol::nulo_angulo(dif_ang(az, PI)));
        let (q, _) = eixo(
            0.0,
            vec![
                reta((0.0, 0.0), (100.0, 0.0)),
                reta((100.0, 0.0), (100.0, 80.0)),
            ],
        );
        // Leste antes, norte depois: na junção vale o norte (elemento que começa).
        let az = q.ponto(Estaca(100.0)).unwrap().azimute;
        assert!(tol::nulo_angulo(dif_ang(az, 0.0)));
    }
}

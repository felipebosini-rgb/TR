//! Montagem da face acabada de um lado (regras 1 a 8 do plano).
//!
//! Trabalha em coordenadas do lado: x = distância ao eixo (positiva para fora), y = cota.
//! O lado esquerdo chega aqui espelhado.

use civil_base::{ErroCivil, ForaDoDominio, Ponto2, tol};

use crate::geometria::Curva;
use crate::parametros::{Bermas, MAX_BERMAS, ParametrosLado};

/// Limite de voltas da montagem de um lado (proteção contra laço sem fim). Cada volta
/// produz um talude e, no máximo, uma berma; os dois regimes têm até [`MAX_BERMAS`] bermas
/// cada (validado na seção-tipo), mais a transição e o último talude.
const MAX_SEGMENTOS: usize = 2 * MAX_BERMAS + 8;

/// Resultado de um segmento contra uma curva.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Fim {
    /// O segmento encontrou a curva no parâmetro `t`, no ponto `p`.
    Encontro { t: f64, p: Ponto2 },
    /// O segmento saiu do domínio da curva sem encontrá-la.
    SaiuDoDominio { t: f64, p: Ponto2 },
    /// Nada no segmento.
    Nenhum,
}

impl Fim {
    fn t(&self) -> f64 {
        match self {
            Fim::Encontro { t, .. } | Fim::SaiuDoDominio { t, .. } => *t,
            Fim::Nenhum => f64::INFINITY,
        }
    }
}

/// Acompanha uma linha poligonal contra uma curva e acha o primeiro encontro.
///
/// `sinal = +1`: a linha começa abaixo da curva e o encontro é quando chega nela ou a
/// passa. `sinal = −1`: o contrário. Se a linha começa sobre a curva (ou do lado errado,
/// dentro da folga), o encontro só é aceito depois que ela passa para o lado certo; se no
/// primeiro trecho ela já sai pelo lado errado, o encontro é o ponto de partida.
#[derive(Debug)]
pub(crate) struct Rastreador<'a> {
    curva: &'a Curva,
    sinal: f64,
    abaixo: Option<bool>,
}

impl<'a> Rastreador<'a> {
    pub(crate) fn novo(curva: &'a Curva, sinal: f64) -> Rastreador<'a> {
        Rastreador {
            curva,
            sinal,
            abaixo: None,
        }
    }

    fn d(&self, p: Ponto2) -> Option<f64> {
        self.curva.cota(p.x).map(|z| self.sinal * (z - p.y))
    }

    /// Avança pelo segmento `a`-`b`.
    pub(crate) fn avancar(&mut self, a: Ponto2, b: Ponto2) -> Fim {
        let em = |t: f64| Ponto2::novo(a.x + t * (b.x - a.x), a.y + t * (b.y - a.y));
        if !self.curva.contem(a.x) {
            return Fim::SaiuDoDominio { t: 0.0, p: a };
        }
        let dx = b.x - a.x;
        let mut t_fim = 1.0_f64;
        if !self.curva.contem(b.x) {
            let borda = if dx > 0.0 {
                self.curva.fim()
            } else {
                self.curva.inicio()
            };
            t_fim = ((borda - a.x) / dx).clamp(0.0, 1.0);
        }
        let mut ts: Vec<f64> = vec![0.0];
        if dx.abs() > 0.0 {
            let mut q: Vec<f64> = self
                .curva
                .quebras(a.x, b.x)
                .map(|x| (x - a.x) / dx)
                .filter(|&t| t > 0.0 && t < t_fim)
                .collect();
            q.sort_by(f64::total_cmp);
            ts.extend(q);
        }
        ts.push(t_fim);
        let mut anterior: Option<(f64, f64)> = None;
        for &t in &ts {
            let Some(dt) = self.d(em(t)) else {
                return Fim::SaiuDoDominio { t, p: em(t) };
            };
            match anterior {
                None => {
                    if self.abaixo.is_none() {
                        self.abaixo = Some(dt > 0.0);
                    }
                }
                Some((t0, d0)) => {
                    if self.abaixo == Some(true) {
                        if dt <= 0.0 {
                            let tc = if d0 > 0.0 {
                                t0 + (t - t0) * d0 / (d0 - dt)
                            } else {
                                t0
                            };
                            return Fim::Encontro { t: tc, p: em(tc) };
                        }
                    } else if dt > 0.0 {
                        self.abaixo = Some(true);
                    } else {
                        return Fim::Encontro { t: t0, p: em(t0) };
                    }
                }
            }
            anterior = Some((t, dt));
        }
        if t_fim < 1.0 {
            Fim::SaiuDoDominio {
                t: t_fim,
                p: em(t_fim),
            }
        } else {
            Fim::Nenhum
        }
    }
}

/// Regime com que o lado começa na borda do fundo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regime {
    /// Borda acima do terreno: aterro (regra 2).
    Aterro,
    /// Borda abaixo da rocha: regime de rocha (regra 3).
    Rocha,
    /// Regime de solo (regra 4).
    Solo,
}

/// Aviso de um lado (sem o lado; a seção completa o lado).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AvisoLado {
    MargemSemContencao,
    RochaAcimaDoTaludeEmSolo,
    FimDaCoberturaDaRocha,
}

/// Lado montado, em coordenadas do lado.
#[derive(Debug, Clone)]
pub(crate) struct LadoMontado {
    /// Face acabada da borda do fundo até o encontro com o terreno.
    pub(crate) face: Vec<Ponto2>,
    pub(crate) regime: Regime,
    pub(crate) avisos: Vec<AvisoLado>,
}

fn fora() -> ErroCivil {
    ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie)
}

/// Monta um lado. `terreno` e `rochas` (R já limitada a T) em coordenadas do lado.
pub(crate) fn montar_lado(
    par: &ParametrosLado,
    meia_largura: f64,
    cota_fundo: f64,
    faixa: f64,
    terreno: &Curva,
    rochas: &[Curva],
) -> Result<LadoMontado, ErroCivil> {
    let borda = Ponto2::novo(meia_largura, cota_fundo);
    let zt = terreno.cota(meia_largura).ok_or_else(fora)?;
    // Regra 2: borda acima do terreno.
    if cota_fundo > zt + tol::COMPRIMENTO {
        return aterro(par, borda, faixa, terreno);
    }
    // Regra 3: borda abaixo da rocha por mais que a tolerância.
    let rocha = rochas.iter().find(|r| {
        r.cota(meia_largura)
            .is_some_and(|zr| cota_fundo < zr - tol::COMPRIMENTO)
    });
    let mut m = Montador {
        face: vec![borda],
        avisos: Vec::new(),
        terreno,
        rochas,
        rt: Rastreador::novo(terreno, 1.0),
        faixa,
        z_topo: terreno.cota_maxima(),
    };
    let regime = if rocha.is_some() {
        Regime::Rocha
    } else {
        Regime::Solo
    };
    m.cortar(par, rocha)?;
    Ok(LadoMontado {
        face: m.face,
        regime,
        avisos: m.avisos,
    })
}

fn aterro(
    par: &ParametrosLado,
    borda: Ponto2,
    faixa: f64,
    terreno: &Curva,
) -> Result<LadoMontado, ErroCivil> {
    let h = par.talude_aterro.h_por_v();
    let z_base = terreno.cota_minima();
    let mut fim = Ponto2::novo(borda.x + h * (borda.y - z_base), z_base);
    if fim.x > faixa {
        fim = Ponto2::novo(faixa, borda.y - (faixa - borda.x) / h);
    }
    let mut rt = Rastreador::novo(terreno, -1.0);
    match rt.avancar(borda, fim) {
        Fim::Encontro { p, .. } => Ok(LadoMontado {
            face: vec![borda, p],
            regime: Regime::Aterro,
            avisos: vec![AvisoLado::MargemSemContencao],
        }),
        Fim::SaiuDoDominio { .. } => Err(fora()),
        Fim::Nenhum => Err(ErroCivil::TaludeNaoFecha),
    }
}

struct Montador<'a> {
    face: Vec<Ponto2>,
    avisos: Vec<AvisoLado>,
    terreno: &'a Curva,
    rochas: &'a [Curva],
    rt: Rastreador<'a>,
    faixa: f64,
    z_topo: f64,
}

/// O que aconteceu num segmento.
enum Passo {
    /// Lado encerrado no terreno.
    Encerrou,
    /// Encontro com a rocha (o ponto já entrou na face).
    Rocha,
    /// Segmento percorrido até o fim.
    Livre,
}

impl Montador<'_> {
    fn atual(&self) -> Ponto2 {
        self.face
            .last()
            .copied()
            .unwrap_or(Ponto2::novo(f64::NAN, f64::NAN))
    }

    fn aviso(&mut self, a: AvisoLado) {
        if !self.avisos.contains(&a) {
            self.avisos.push(a);
        }
    }

    /// Percorre o segmento atual→`b` contra o terreno (e a rocha, no regime de rocha).
    fn passo(&mut self, b: Ponto2, rr: Option<&mut Rastreador<'_>>) -> Result<Passo, ErroCivil> {
        let a = self.atual();
        let et = self.rt.avancar(a, b);
        let er = rr.map_or(Fim::Nenhum, |r| r.avancar(a, b));
        if let Fim::SaiuDoDominio { t, .. } = et
            && t <= er.t()
        {
            return Err(fora());
        }
        if et.t() <= er.t() {
            if let Fim::Encontro { p, .. } = et {
                self.face.push(p);
                return Ok(Passo::Encerrou);
            }
        } else {
            match er {
                Fim::Encontro { p, .. } | Fim::SaiuDoDominio { p, .. } => {
                    // Rocha aflorante: R = T no ponto, vale o terreno (regra 5).
                    let zt = self.terreno.cota(p.x).ok_or_else(fora)?;
                    if zt - p.y <= tol::COMPRIMENTO {
                        self.face.push(p);
                        return Ok(Passo::Encerrou);
                    }
                    if matches!(er, Fim::SaiuDoDominio { .. }) {
                        self.aviso(AvisoLado::FimDaCoberturaDaRocha);
                    }
                    self.face.push(p);
                    return Ok(Passo::Rocha);
                }
                Fim::Nenhum => {}
            }
        }
        self.face.push(b);
        Ok(Passo::Livre)
    }

    /// Regra 6: rocha acima da linha no regime de solo (só aviso).
    fn conferir_rocha_em_solo(&mut self, a: Ponto2, b: Ponto2) {
        if self.avisos.contains(&AvisoLado::RochaAcimaDoTaludeEmSolo) {
            return;
        }
        let vertical = (b.x - a.x).abs() <= 0.0;
        let z_em = |x: f64| {
            if vertical {
                a.y.max(b.y)
            } else {
                a.y + (x - a.x) / (b.x - a.x) * (b.y - a.y)
            }
        };
        for r in self.rochas {
            let mut xs = vec![a.x, b.x];
            xs.extend(r.quebras(a.x, b.x));
            if xs
                .iter()
                .any(|&x| r.cota(x).is_some_and(|zr| zr > z_em(x) + tol::COMPRIMENTO))
            {
                self.avisos.push(AvisoLado::RochaAcimaDoTaludeEmSolo);
                return;
            }
        }
    }

    /// Talude de corte e bermas, começando no regime de rocha (se `rocha`) ou de solo.
    fn cortar(&mut self, par: &ParametrosLado, rocha: Option<&Curva>) -> Result<(), ErroCivil> {
        let mut rr = rocha.map(|r| Rastreador::novo(r, 1.0));
        let mut z0 = self.atual().y;
        for _ in 0..MAX_SEGMENTOS {
            let em_rocha = rr.is_some();
            let (h, bermas): (f64, Bermas) = if em_rocha {
                (par.talude_rocha.h_por_v(), par.bermas_rocha)
            } else {
                (par.talude_solo.h_por_v(), par.bermas_solo)
            };
            let a = self.atual();
            // Regra 5: no ponto mais alto do terreno (dentro da folga) o ponto atual está
            // sobre T (T ≤ z_topo ≤ a.y + folga e a face nunca passa acima de T além da
            // folga): o lado acaba aqui. Ex.: borda sobre T sendo o topo do terreno.
            if a.y >= self.z_topo - tol::COMPRIMENTO {
                return Ok(());
            }
            if a.x >= self.faixa - tol::COMPRIMENTO {
                return Err(ErroCivil::TaludeNaoFecha);
            }
            // talude até a próxima berma (ou até o topo do terreno da seção)
            let mut z_alvo = self.z_topo;
            let mut ate_berma = false;
            if bermas.ligadas() {
                let k = ((a.y - z0 + tol::COMPRIMENTO) / bermas.altura).floor() + 1.0;
                let zb = z0 + k * bermas.altura;
                if zb < z_alvo {
                    z_alvo = zb;
                    ate_berma = true;
                }
            }
            let mut b = Ponto2::novo(a.x + h * (z_alvo - a.y), z_alvo);
            if b.x > self.faixa {
                b = Ponto2::novo(self.faixa, a.y + (self.faixa - a.x) / h);
                ate_berma = false;
            }
            let r = self.passo(b, rr.as_mut())?;
            if !em_rocha {
                let fim = self.atual();
                self.conferir_rocha_em_solo(a, fim);
            }
            match r {
                Passo::Encerrou => return Ok(()),
                Passo::Rocha => {
                    if self.transicao(par)? {
                        return Ok(());
                    }
                    rr = None;
                    z0 = self.atual().y;
                    continue;
                }
                Passo::Livre => {}
            }
            if !ate_berma {
                continue;
            }
            // berma horizontal
            let a = self.atual();
            let mut b = Ponto2::novo(a.x + bermas.largura, a.y);
            if b.x > self.faixa {
                b.x = self.faixa;
            }
            let r = self.passo(b, rr.as_mut())?;
            if !em_rocha {
                let fim = self.atual();
                self.conferir_rocha_em_solo(a, fim);
            }
            match r {
                Passo::Encerrou => return Ok(()),
                Passo::Rocha => {
                    if self.transicao(par)? {
                        return Ok(());
                    }
                    rr = None;
                    z0 = self.atual().y;
                }
                Passo::Livre => {}
            }
        }
        Err(ErroCivil::TaludeNaoFecha)
    }

    /// Berma de transição no topo da rocha. Devolve `true` se o lado encerrou nela.
    fn transicao(&mut self, par: &ParametrosLado) -> Result<bool, ErroCivil> {
        if tol::nulo_comprimento(par.largura_transicao) {
            return Ok(false);
        }
        let a = self.atual();
        let mut b = Ponto2::novo(a.x + par.largura_transicao, a.y);
        if b.x > self.faixa {
            b.x = self.faixa;
        }
        // a berma de transição já é regime de solo: entra na conferência da regra 6 (no
        // início dela a rocha está na cota da face, sem disparar o aviso)
        let r = self.passo(b, None)?;
        let fim = self.atual();
        self.conferir_rocha_em_solo(a, fim);
        Ok(matches!(r, Passo::Encerrou))
    }
}

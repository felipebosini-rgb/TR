//! Corredor: a seção-tipo aplicada ao longo do eixo e a superfície de escavação.

use std::collections::HashMap;
use std::fmt;

use civil_alinhamento::{Eixo, Perfil};
use civil_base::{ErroCivil, Estaca, ForaDoDominio, Invalida, Ponto2, Ponto3, tol};
use civil_superficie::{AvisosTin, Tin, tin_conforme};

use crate::cava::{ChaveLance, rotulos_do_raio};
use crate::geometria::segmentos_se_tocam;
use crate::montagem::Regime;
use crate::parametros::{Lado, ParametrosLado, SecaoTipoCanal};
use crate::perfil::PerfilTransversal;
use crate::secao::{ErroNaSecao, SecaoCalculada};

/// Erro do corredor com a posição: estaca, lado e, para seções que se cruzam, a outra
/// estaca.
#[derive(Debug, Clone, Copy)]
pub struct ErroNoCorredor {
    /// Estaca em que o erro ocorreu (`None` se for da lista de estacas vazia).
    pub estaca: Option<Estaca>,
    /// A outra estaca, em [`ErroCivil::SecoesSeCruzam`].
    pub outra_estaca: Option<Estaca>,
    /// Lado, quando o erro é de um lado.
    pub lado: Option<Lado>,
    /// O erro.
    pub erro: ErroCivil,
}

impl fmt::Display for ErroNoCorredor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.erro)?;
        if let Some(e) = self.estaca {
            write!(f, " na estaca {:.3} m", e.metros())?;
        }
        if let Some(e) = self.outra_estaca {
            write!(f, " e na estaca {:.3} m", e.metros())?;
        }
        if let Some(l) = self.lado {
            write!(f, " ({l})")?;
        }
        Ok(())
    }
}

impl std::error::Error for ErroNoCorredor {}

/// Uma seção do corredor.
#[derive(Debug, Clone)]
pub struct SecaoNoCorredor {
    /// Estaca da seção.
    pub estaca: Estaca,
    /// Ponto do eixo (coordenada local da superfície de terreno).
    pub ponto: Ponto2,
    /// Azimute do eixo, em rad, a partir do norte, horário.
    pub azimute: f64,
    /// Cota do fundo (perfil de projeto).
    pub cota_fundo: f64,
    /// A seção calculada.
    pub secao: SecaoCalculada,
}

/// Aviso do corredor (não impede o cálculo).
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum AvisoCorredor {
    /// A superfície de escavação (TIN, envoltória inferior de E) conta como escavada a
    /// cunha sobre o topo do revestimento, que a seção não conta: `area` em m², por
    /// seção e lado. Quem soma volumes pela TIN deve descontar essa cunha.
    CunhaNaSuperficie {
        /// Estaca da seção.
        estaca: Estaca,
        /// Lado da seção.
        lado: Lado,
        /// Área da cunha, em m².
        area: f64,
    },
    /// A busca de estacas extras entre duas seções vizinhas falhou (uma seção intermediária
    /// não se calculou): o par ficou sem extras e a ligação é só entre as duas seções.
    LigacaoSemSecoesExtras {
        /// Estaca da seção inicial do par.
        estaca: Estaca,
        /// Estaca da seção final do par.
        outra_estaca: Estaca,
    },
    /// A busca de estacas extras de um lado chegou ao limite de `LIMITE_EXTRAS_POR_PAR` trocas de
    /// assinatura sem alcançar a assinatura da seção final: o par fica com as extras achadas até ali,
    /// e a ligação desse lado é incompleta (a superfície pode ter um degrau).
    LigacaoIncompleta {
        /// Estaca da seção inicial do par.
        estaca: Estaca,
        /// Estaca da seção final do par.
        outra_estaca: Estaca,
        /// Lado da ligação incompleta.
        lado: Lado,
    },
}

impl fmt::Display for AvisoCorredor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CunhaNaSuperficie { estaca, lado, area } => write!(
                f,
                "superfície de escavação com cunha de {area:.4} m² sobre o topo do \
                 revestimento na estaca {:.3} m ({lado})",
                estaca.metros()
            ),
            Self::LigacaoSemSecoesExtras {
                estaca,
                outra_estaca,
            } => write!(
                f,
                "ligação sem seções extras entre as estacas {:.3} m e {:.3} m (seção \
                 intermediária não fechou)",
                estaca.metros(),
                outra_estaca.metros()
            ),
            Self::LigacaoIncompleta {
                estaca,
                outra_estaca,
                lado,
            } => write!(
                f,
                "ligação incompleta entre as estacas {:.3} m e {:.3} m ({lado}): limite de \
                 seções extras atingido",
                estaca.metros(),
                outra_estaca.metros()
            ),
        }
    }
}

/// Corredor calculado: seções e superfície de escavação.
#[derive(Debug, Clone)]
pub struct Corredor {
    secoes: Vec<SecaoNoCorredor>,
    avisos: Vec<AvisoCorredor>,
    escavacao: Tin,
    avisos_escavacao: AvisosTin,
    triangulos_nulos: usize,
    estacas_extras: Vec<Estaca>,
}

fn erro(estaca: Estaca, lado: Option<Lado>, erro: ErroCivil) -> ErroNoCorredor {
    ErroNoCorredor {
        estaca: Some(estaca),
        outra_estaca: None,
        lado,
        erro,
    }
}

/// Direção à direita do eixo para o azimute dado (norte = +y, horário).
fn direita(azimute: f64) -> (f64, f64) {
    (azimute.cos(), -azimute.sin())
}

impl Corredor {
    /// Aplica a seção-tipo em cada estaca e liga as seções vizinhas numa TIN.
    ///
    /// O eixo trabalha em coordenada local da origem do `terreno` ([`Tin::origem`]); a
    /// rocha pode ter outra origem (a conversão passa pela coordenada global). As estacas
    /// devem crescer estritamente e ser pelo menos duas.
    ///
    /// A ligação é feita por lado, entre as linhas de superfície (do eixo para fora), lance a
    /// lance: os rótulos de crista e pé (com o número de vértices) dividem cada linha, e onde
    /// as assinaturas de duas seções vizinhas diferem (berma que aflora, rocha que surge), a
    /// busca insere estacas extras, nos dois lados, até as assinaturas baterem. A assinatura de
    /// um lado inclui o regime com que o lado começa na borda do fundo
    /// ([`SecaoCalculada::regime`]): a berma de transição aparece de uma vez quando a borda entra
    /// na rocha, e com a mesma assinatura a seção muda de forma. A linha não volta em afastamento
    /// (`x_i = max(x_i, x_{i−1})`, só na TIN): o terreno corta o talude a ~1e-5 m do revestimento
    /// e a montagem volta a linha até 1e-4 m. As extras valem para os dois lados do par. Se a
    /// busca de um lado bate em `LIMITE_EXTRAS_POR_PAR` (64 trocas de assinatura por lado, até 128
    /// estacas extras) sem alcançar a estaca seguinte, o par fica com as extras achadas e sai
    /// [`AvisoCorredor::LigacaoIncompleta`]. A superfície é
    /// conforme: a malha passa por [`civil_superficie::tin_conforme`]. Triângulo de área em planta
    /// até [`tol::AREA`] é descartado e contado. As estacas extras ficam só na superfície
    /// ([`Corredor::estacas_extras`]); as seções de [`Corredor::secoes`] são só as pedidas.
    ///
    /// # Erros (com estaca e lado)
    /// - `EntradaInvalida(ElementosInsuficientes)`: menos de duas estacas;
    /// - `EntradaInvalida(EstacasNaoCrescentes)`: estacas fora de ordem;
    /// - `ForaDoDominio(EstacaForaDoEixo)`: estaca fora do perfil de projeto, ou os do eixo;
    /// - `ForaDoDominio(PontoForaDaSuperficie)`: o terreno não cobre o eixo na estaca;
    /// - os de [`SecaoTipoCanal::montar`] (`TaludeNaoFecha` etc.);
    /// - `SecoesSeCruzam` (com as duas estacas e o lado da primeira): duas seções se tocam
    ///   em planta (qualquer par, inclusive de lados opostos), duas faixas da TIN não
    ///   vizinhas se sobrepõem em planta, ou um triângulo da ligação sai invertido;
    /// - os de [`tin_conforme`] (malha da superfície de escavação).
    pub fn calcular<E: Eixo + ?Sized, P: Perfil + ?Sized>(
        eixo: &E,
        perfil: &P,
        terreno: &Tin,
        rocha: Option<&Tin>,
        secao: &SecaoTipoCanal,
        estacas: &[Estaca],
    ) -> Result<Corredor, ErroNoCorredor> {
        let primeira = estacas.first().copied();
        if estacas.len() < 2 {
            return Err(ErroNoCorredor {
                estaca: primeira,
                outra_estaca: None,
                lado: None,
                erro: ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes),
            });
        }
        for par in estacas.windows(2) {
            if let [a, b] = par
                && (b.metros() - a.metros() <= tol::COMPRIMENTO
                    || !(a.metros().is_finite() && b.metros().is_finite()))
            {
                return Err(erro(
                    *b,
                    None,
                    ErroCivil::EntradaInvalida(Invalida::EstacasNaoCrescentes),
                ));
            }
        }
        let mut secoes = Vec::with_capacity(estacas.len());
        for &e in estacas {
            secoes.push(secao_na_estaca(eixo, perfil, terreno, rocha, secao, e)?);
        }
        conferir_cruzamentos(&secoes)?;
        let mut avisos = Vec::new();
        let mut extras: Vec<Vec<SecaoNoCorredor>> = Vec::with_capacity(secoes.len());
        for par in secoes.windows(2) {
            let [s0, s1] = par else { continue };
            let achadas = extras_do_par(s0, s1, secao, &mut |m| {
                secao_na_estaca(eixo, perfil, terreno, rocha, secao, Estaca(m)).ok()
            });
            extras.push(match achadas {
                Ok((v, incompletas)) => {
                    avisos.extend(incompletas);
                    v
                }
                Err(aviso) => {
                    avisos.push(aviso);
                    Vec::new()
                }
            });
        }
        let (pontos, nulos) = triangular(&secoes, &extras, secao)?;
        let tris: Vec<[Ponto3; 3]> = pontos
            .chunks_exact(3)
            .filter_map(|c| c.try_into().ok())
            .collect();
        let ultima = estacas.last().copied().unwrap_or(Estaca(f64::NAN));
        let (escavacao, avisos_escavacao) =
            tin_conforme(terreno.origem(), &tris).map_err(|x| erro(ultima, None, x))?;
        for s in &secoes {
            for lado in [Lado::Esquerdo, Lado::Direito] {
                let area = s.secao.area_cunha_tin(lado);
                if area > tol::AREA {
                    avisos.push(AvisoCorredor::CunhaNaSuperficie {
                        estaca: s.estaca,
                        lado,
                        area,
                    });
                }
            }
        }
        let estacas_extras: Vec<Estaca> = extras.iter().flatten().map(|s| s.estaca).collect();
        Ok(Corredor {
            secoes,
            avisos,
            escavacao,
            avisos_escavacao,
            triangulos_nulos: nulos,
            estacas_extras,
        })
    }

    /// Seções, em ordem de estaca.
    pub fn secoes(&self) -> &[SecaoNoCorredor] {
        &self.secoes
    }

    /// Avisos do corredor (cunha da superfície de escavação sobre o topo do revestimento,
    /// por estaca e lado, quando passa de [`tol::AREA`]).
    pub fn avisos(&self) -> &[AvisoCorredor] {
        &self.avisos
    }

    /// Superfície de escavação (linha E, envoltória inferior), com a origem do terreno. Trecho
    /// vertical da linha de superfície vem afastado 1 mm em planta, para não haver dois pontos
    /// na mesma planta.
    pub fn escavacao(&self) -> &Tin {
        &self.escavacao
    }

    /// Avisos da carga da superfície de escavação.
    pub fn avisos_escavacao(&self) -> AvisosTin {
        self.avisos_escavacao
    }

    /// Triângulos nulos (área em planta até [`tol::AREA`]) descartados na ligação. Inclui as faixas
    /// de 1e-9 m entre R- e R+ (e o R- colado em `e1`), que a malha conforme também descarta.
    pub fn triangulos_nulos(&self) -> usize {
        self.triangulos_nulos
    }

    /// Estacas extras usadas na ligação, ordenadas e sem repetição. Ficam SÓ na superfície de
    /// escavação: não entram em [`Corredor::secoes`], na semissoma, no desenho das seções nem
    /// no relatório.
    pub fn estacas_extras(&self) -> &[Estaca] {
        &self.estacas_extras
    }
}

/// Afasta em planta os trechos verticais da linha (|Δx| ≤ tol::COMPRIMENTO e |Δy| > tol::COMPRIMENTO):
/// o segundo ponto do trecho passa a `x` anterior + `d`, com `d = tol::DEGRAU_TIN`. Se o ponto
/// seguinte está adiante do anterior em mais de `tol::COMPRIMENTO`, `d` é limitado à metade
/// dessa distância, para a linha seguir crescente em `x`; se está na mesma vertical, não há
/// limite. Ponto do meio de dois trechos verticais seguidos é descartado antes (a parede vira
/// uma só, andando `d` uma vez). Os outros pontos não mudam. Percorre do eixo para fora, usando
/// o `x` já afastado do anterior.
///
/// A condição `folga > tol::COMPRIMENTO` (limite pela metade só se `prox` está adiante) é defesa:
/// todo `prox` na mesma vertical do anterior já saiu antes, como ponto do meio de trechos verticais
/// seguidos. O mutante que tira essa condição é equivalente, por isso o teste não a cobre.
pub(crate) fn afastar_degraus(linha: &[Ponto2]) -> Vec<Ponto2> {
    let mut saida: Vec<Ponto2> = Vec::with_capacity(linha.len());
    for (i, &p) in linha.iter().enumerate() {
        let Some(&ant) = saida.last() else {
            saida.push(p);
            continue;
        };
        let meio_de_trechos_verticais = linha.get(i + 1).is_some_and(|prox| {
            (p.x - ant.x).abs() <= tol::COMPRIMENTO && (prox.x - p.x).abs() <= tol::COMPRIMENTO
        });
        if meio_de_trechos_verticais {
            continue;
        }
        if p.x - ant.x <= tol::COMPRIMENTO && (p.y - ant.y).abs() > tol::COMPRIMENTO {
            let mut d = tol::DEGRAU_TIN;
            if let Some(prox) = linha.get(i + 1) {
                let folga = prox.x - ant.x;
                if folga > tol::COMPRIMENTO && folga / 2.0 < d {
                    d = folga / 2.0;
                }
            }
            saida.push(Ponto2::novo(ant.x + d, p.y));
        } else {
            saida.push(p);
        }
    }
    saida
}

/// Força o afastamento a não voltar: `x_i = max(x_i, x_{i−1})`, com `x` em ordem do eixo para
/// fora. O terreno pode cortar o talude a ~1e-5 m abaixo do topo do revestimento, e a montagem
/// então volta a linha até 1e-4 m; a bissecção das estacas extras cai nesses pontos de propósito,
/// e o triângulo da ligação saía invertido (`SecoesSeCruzam`). Só a TIN do corredor usa isto; as
/// seções não mudam.
fn monotona(linha: Vec<Ponto2>) -> Vec<Ponto2> {
    let mut maior = f64::NEG_INFINITY;
    linha
        .into_iter()
        .map(|p| {
            maior = maior.max(p.x);
            Ponto2::novo(maior, p.y)
        })
        .collect()
}

/// Linha de superfície do lado em 3D (coordenada local), com os trechos verticais afastados
/// em planta por [`afastar_degraus`] e depois forçada a não voltar por [`monotona`] (só na TIN de
/// escavação; as seções não mudam).
fn linha_3d(s: &SecaoNoCorredor, lado: Lado) -> Vec<Ponto3> {
    let n = direita(s.azimute);
    let sinal = match lado {
        Lado::Esquerdo => -1.0,
        Lado::Direito => 1.0,
    };
    monotona(afastar_degraus(s.secao.linha_de_superficie(lado)))
        .iter()
        .map(|p| {
            let u = sinal * p.x;
            Ponto3::novo(s.ponto.x + u * n.0, s.ponto.y + u * n.1, p.y)
        })
        .collect()
}

/// Seção do corredor na estaca `e`: ponto e azimute do eixo, cota do fundo, corte do terreno e
/// da rocha pela normal ao eixo, e montagem da seção-tipo. Erros com a estaca e o lado.
fn secao_na_estaca<E: Eixo + ?Sized, P: Perfil + ?Sized>(
    eixo: &E,
    perfil: &P,
    terreno: &Tin,
    rocha: Option<&Tin>,
    secao: &SecaoTipoCanal,
    e: Estaca,
) -> Result<SecaoNoCorredor, ErroNoCorredor> {
    let faixa = secao.faixa_busca();
    let origem = terreno.origem();
    let pe = eixo.ponto(e).map_err(|x| erro(e, None, x))?;
    let cota_fundo = perfil.cota(e).ok_or(erro(
        e,
        None,
        ErroCivil::ForaDoDominio(ForaDoDominio::EstacaForaDoEixo),
    ))?;
    let n = direita(pe.azimute);
    let a = Ponto2::novo(pe.ponto.x - faixa * n.0, pe.ponto.y - faixa * n.1);
    let b = Ponto2::novo(pe.ponto.x + faixa * n.0, pe.ponto.y + faixa * n.1);
    let para_afastamento = |l: Vec<Ponto2>| {
        l.into_iter()
            .map(|p| Ponto2::novo(p.x - faixa, p.y))
            .collect::<Vec<_>>()
    };
    let trechos = terreno.cortar(a, b).map_err(|x| erro(e, None, x))?;
    let t = trechos
        .into_iter()
        .map(para_afastamento)
        .find(|l| {
            l.first().is_some_and(|p| p.x <= tol::COMPRIMENTO)
                && l.last().is_some_and(|p| p.x >= -tol::COMPRIMENTO)
        })
        .ok_or(erro(
            e,
            None,
            ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
        ))?;
    let r: Vec<Vec<Ponto2>> = match rocha {
        Some(rocha) => {
            let conv = |p: Ponto2| rocha.origem().para_local2(origem.para_global2(p));
            rocha
                .cortar(conv(a), conv(b))
                .map_err(|x| erro(e, None, x))?
                .into_iter()
                .map(para_afastamento)
                .collect()
        }
        None => Vec::new(),
    };
    let perfil_t = PerfilTransversal::novo(t, r).map_err(|x| erro(e, None, x))?;
    let s = secao
        .montar(&perfil_t, cota_fundo)
        .map_err(|ErroNaSecao { lado, erro: x }| erro(e, lado, x))?;
    Ok(SecaoNoCorredor {
        estaca: e,
        ponto: pe.ponto,
        azimute: pe.azimute,
        cota_fundo,
        secao: s,
    })
}

/// Maior número de trocas de assinatura buscadas entre duas seções vizinhas, por lado. Cada troca
/// põe duas estacas extras (R- e R+): são até 128 por lado e 256 por par. Ao chegar a ele sem
/// alcançar a seção final, o par sai com as extras achadas e o aviso `LigacaoIncompleta`.
const LIMITE_EXTRAS_POR_PAR: usize = 64;
/// Passos de bissecção de cada estaca extra.
const PASSOS_EXTRA: usize = 60;

/// Assinatura de uma linha para a ligação: as chaves dos rótulos de crista e pé, na ordem, e o
/// número de vértices. Sem o número, a rocha que surge no fundo e a berma de rocha que encosta no
/// topo da rocha passam sem extra e a superfície afunda até 1,95 m.
fn assinatura(linha: &[Ponto3], talude: &ParametrosLado) -> (Vec<ChaveLance>, usize) {
    let chaves = rotulos_do_raio(linha, talude)
        .iter()
        .map(|r| (r.tipo, r.material, r.ordinal))
        .collect();
    (chaves, linha.len())
}

/// Assinatura completa de um lado na ligação: a de [`assinatura`] mais o regime com que o lado
/// começa na borda do fundo ([`SecaoCalculada::regime`]). O regime entra porque, com a mesma
/// assinatura, a seção pode mudar de forma: a berma de transição de 2 m aparece de uma vez quando a
/// borda do fundo entra na rocha, e é exatamente quando o regime vira `Rocha` (no caso "C4 com
/// revestimento" a troca de assinatura vinha 0,15 mm depois, e o desvio local chegava a 2,0 m).
type Assinatura = ((Vec<ChaveLance>, usize), Regime);

/// Assinatura completa de um lado: [`assinatura`] da linha e o regime dado.
fn assinatura_completa(linha: &[Ponto3], talude: &ParametrosLado, regime: Regime) -> Assinatura {
    (assinatura(linha, talude), regime)
}

/// Resultado da busca de extras de um lado: as estacas achadas, em ordem, e se a busca chegou ao
/// alvo ou ao fim do par (`false` só quando parou no limite `LIMITE_EXTRAS_POR_PAR`).
struct BuscaExtras {
    extras: Vec<f64>,
    completa: bool,
}

/// Estacas extras de um lado entre `e0` e `e1`. `inicio` é a linha e o regime do lado em `e0`, e
/// `alvo` a assinatura completa em `e1`. A cada troca de assinatura, bissecção até
/// `tol::PRECISAO_ESTACA_EXTRA` (R-, a última estaca com a assinatura antiga) e um degrau à frente
/// (R+, a primeira com a nova). Para quando a assinatura de `e1` é alcançada, quando o R+ chega
/// perto de `e1`, ou no limite de `LIMITE_EXTRAS_POR_PAR`. `sonda` devolve a linha e o regime do
/// lado na estaca pedida; se alguma sondagem falha (`None`), a busca inteira falha.
fn busca_extras_lado(
    e0: f64,
    e1: f64,
    inicio: (Vec<Ponto3>, Regime),
    alvo: &Assinatura,
    talude: &ParametrosLado,
    sonda: &mut dyn FnMut(f64) -> Option<(Vec<Ponto3>, Regime)>,
) -> Option<BuscaExtras> {
    let mut extras = Vec::new();
    let mut cur_e = e0;
    let (mut cur, mut cur_regime) = inicio;
    let mut completa = false;
    for _ in 0..LIMITE_EXTRAS_POR_PAR {
        let sc = assinatura_completa(&cur, talude, cur_regime);
        if sc == *alvo {
            completa = true;
            break;
        }
        let (mut lo, mut hi) = (cur_e, e1);
        for _ in 0..PASSOS_EXTRA {
            if hi - lo <= tol::PRECISAO_ESTACA_EXTRA {
                break;
            }
            let m = 0.5 * (lo + hi);
            let (linha_m, regime_m) = sonda(m)?;
            if assinatura_completa(&linha_m, talude, regime_m) == sc {
                lo = m;
            } else {
                hi = m;
            }
        }
        extras.push(lo);
        let t_mais = hi.max(lo + tol::DEGRAU_TIN);
        if t_mais >= e1 - tol::DEGRAU_TIN {
            completa = true;
            break;
        }
        extras.push(t_mais);
        (cur, cur_regime) = sonda(t_mais)?;
        cur_e = t_mais;
    }
    if !completa {
        // o laço pode ter saído pelo limite já na assinatura de `e1`
        completa = assinatura_completa(&cur, talude, cur_regime) == *alvo;
    }
    Some(BuscaExtras { extras, completa })
}

/// Seções extras do par de seções vizinhas `s0` e `s1`, com os dois lados juntos. A busca roda em
/// cada lado; as estacas achadas são unidas e ordenadas. Saem só as repetidas exatas (mesmos bits)
/// entre si e as iguais a `s0` ou `s1`.
///
/// Não se descarta por proximidade. Um R- perto de `s1` é o último ponto antes da mudança de
/// assinatura; sem ele, o trecho anterior liga assinaturas diferentes, e no C3 (terreno descendo)
/// o volume perde 2,6 m³. Os pontos muito próximos que sobram (a 1e-7 m ou menos) são soldados
/// pela malha conforme ([`civil_superficie::tin_conforme`]).
///
/// `sec_em` calcula a seção na estaca pedida (`None` se não se calcula). Se qualquer sondagem
/// falha, o par inteiro fica sem extras e o resultado é o aviso `LigacaoSemSecoesExtras` com as
/// duas estacas. Se a busca de um lado bate no limite sem alcançar `s1`, o par fica com as extras
/// achadas e sai um aviso `LigacaoIncompleta` para esse lado (junto, na saída).
fn extras_do_par(
    s0: &SecaoNoCorredor,
    s1: &SecaoNoCorredor,
    secao: &SecaoTipoCanal,
    sec_em: &mut dyn FnMut(f64) -> Option<SecaoNoCorredor>,
) -> Result<(Vec<SecaoNoCorredor>, Vec<AvisoCorredor>), AvisoCorredor> {
    let aviso = AvisoCorredor::LigacaoSemSecoesExtras {
        estaca: s0.estaca,
        outra_estaca: s1.estaca,
    };
    let (e0, e1) = (s0.estaca.metros(), s1.estaca.metros());
    let mut achadas: Vec<f64> = Vec::new();
    let mut incompletas: Vec<AvisoCorredor> = Vec::new();
    for lado in [Lado::Esquerdo, Lado::Direito] {
        let talude = secao.lado(lado);
        let alvo = assinatura_completa(&linha_3d(s1, lado), talude, s1.secao.regime(lado));
        let inicio = (linha_3d(s0, lado), s0.secao.regime(lado));
        let busca = busca_extras_lado(e0, e1, inicio, &alvo, talude, &mut |m| {
            sec_em(m).map(|s| (linha_3d(&s, lado), s.secao.regime(lado)))
        })
        .ok_or(aviso)?;
        if !busca.completa {
            incompletas.push(AvisoCorredor::LigacaoIncompleta {
                estaca: s0.estaca,
                outra_estaca: s1.estaca,
                lado,
            });
        }
        achadas.extend(busca.extras);
    }
    achadas.sort_by(f64::total_cmp);
    let mut aceitas: Vec<f64> = Vec::new();
    for e in achadas {
        if e.to_bits() == e0.to_bits() || e.to_bits() == e1.to_bits() {
            continue;
        }
        if aceitas.last().is_some_and(|&u| u.to_bits() == e.to_bits()) {
            continue;
        }
        aceitas.push(e);
    }
    let mut saida = Vec::with_capacity(aceitas.len());
    for e in aceitas {
        saida.push(sec_em(e).ok_or(aviso)?);
    }
    Ok((saida, incompletas))
}

/// Liga dois raios vizinhos lance a lance: cada lance vai do rótulo comum anterior ao seguinte, e
/// [`ligar`] emenda cada par de pedaços pela fração do próprio pedaço. Depois do último rótulo
/// comum, o lance seguinte e as sobras viram leque. Raio vazio de um dos lados não liga nada.
pub(crate) fn ligar_por_lance_lado(
    a: &[Ponto3],
    b: &[Ponto3],
    talude: &ParametrosLado,
    lado: Lado,
) -> Vec<[Ponto3; 3]> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let ra = rotulos_do_raio(a, talude);
    let rb = rotulos_do_raio(b, talude);
    let comuns = ra
        .iter()
        .zip(rb.iter())
        .take_while(|(x, y)| (x.tipo, x.material, x.ordinal) == (y.tipo, y.material, y.ordinal))
        .count();
    let mut tris = Vec::new();
    let (mut ia, mut ib) = (0_usize, 0_usize);
    for c in 0..comuns {
        let (Some(x), Some(y)) = (ra.get(c), rb.get(c)) else {
            break;
        };
        tris.extend(ligar(
            a.get(ia..=x.indice).unwrap_or_default(),
            b.get(ib..=y.indice).unwrap_or_default(),
            lado,
        ));
        ia = x.indice;
        ib = y.indice;
    }
    let ka = ra
        .get(comuns)
        .map_or(a.len().saturating_sub(1), |r| r.indice);
    let kb = rb
        .get(comuns)
        .map_or(b.len().saturating_sub(1), |r| r.indice);
    tris.extend(ligar(
        a.get(ia..=ka).unwrap_or_default(),
        b.get(ib..=kb).unwrap_or_default(),
        lado,
    ));
    tris.extend(ligar(
        a.get(ka..).unwrap_or_default(),
        b.get(kb..).unwrap_or_default(),
        lado,
    ));
    tris
}

/// Distâncias acumuladas relativas (0 a 1) em planta e no espaço.
fn relativas(l: &[Ponto3]) -> Vec<f64> {
    let mut acc = vec![0.0];
    let mut soma = 0.0;
    for par in l.windows(2) {
        if let [a, b] = par {
            soma += a.distancia(*b);
        }
        acc.push(soma);
    }
    if soma > 0.0 {
        for v in &mut acc {
            *v /= soma;
        }
    }
    acc
}

/// Ligação de duas linhas (A da estaca menor, B da maior), orientada para dar área em
/// planta positiva quando as seções não se cruzam.
pub(crate) fn ligar(a: &[Ponto3], b: &[Ponto3], lado: Lado) -> Vec<[Ponto3; 3]> {
    let (ra, rb) = (relativas(a), relativas(b));
    let (mut i, mut j) = (0_usize, 0_usize);
    let mut tris = Vec::new();
    loop {
        let pode_a = i + 1 < a.len();
        let pode_b = j + 1 < b.len();
        let avanca_a = match (pode_a, pode_b) {
            (false, false) => break,
            (true, false) => true,
            (false, true) => false,
            (true, true) => {
                let (Some(x), Some(y)) = (ra.get(i + 1), rb.get(j + 1)) else {
                    break;
                };
                x <= y
            }
        };
        let (Some(&ai), Some(&bj)) = (a.get(i), b.get(j)) else {
            break;
        };
        if avanca_a {
            let Some(&a1) = a.get(i + 1) else { break };
            tris.push(match lado {
                Lado::Direito => [ai, a1, bj],
                Lado::Esquerdo => [ai, bj, a1],
            });
            i += 1;
        } else {
            let Some(&b1) = b.get(j + 1) else { break };
            tris.push(match lado {
                Lado::Direito => [ai, b1, bj],
                Lado::Esquerdo => [ai, bj, b1],
            });
            j += 1;
        }
    }
    tris
}

fn dobro_area_planta(t: &[Ponto3; 3]) -> f64 {
    let [a, b, c] = *t;
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Pontos (de três em três) dos triângulos da ligação entre seções vizinhas, e o número de
/// triângulos nulos descartados. Para cada par e cada lado, a sequência é `[s0, extras do par,
/// s1]` (`extras[i]` é o do par `i`) e cada par consecutivo da sequência é ligado por lance.
/// Triângulo invertido é `SecoesSeCruzam` com as estacas regulares do par e o lado.
fn triangular(
    secoes: &[SecaoNoCorredor],
    extras: &[Vec<SecaoNoCorredor>],
    secao: &SecaoTipoCanal,
) -> Result<(Vec<Ponto3>, usize), ErroNoCorredor> {
    let mut pontos: Vec<Ponto3> = Vec::new();
    let mut nulos = 0;
    for (i, par) in secoes.windows(2).enumerate() {
        let [s0, s1] = par else { continue };
        let ext: &[SecaoNoCorredor] = extras.get(i).map_or(&[][..], Vec::as_slice);
        for lado in [Lado::Esquerdo, Lado::Direito] {
            let talude = secao.lado(lado);
            let mut sequencia: Vec<Vec<Ponto3>> = Vec::with_capacity(ext.len() + 2);
            sequencia.push(linha_3d(s0, lado));
            sequencia.extend(ext.iter().map(|x| linha_3d(x, lado)));
            sequencia.push(linha_3d(s1, lado));
            for ab in sequencia.windows(2) {
                let [a, b] = ab else { continue };
                for tri in ligar_por_lance_lado(a, b, talude, lado) {
                    let dobro = dobro_area_planta(&tri);
                    if dobro.abs() * 0.5 <= tol::AREA {
                        nulos += 1;
                        continue;
                    }
                    if dobro < 0.0 {
                        return Err(ErroNoCorredor {
                            estaca: Some(s0.estaca),
                            outra_estaca: Some(s1.estaca),
                            lado: Some(lado),
                            erro: ErroCivil::SecoesSeCruzam,
                        });
                    }
                    pontos.extend(tri);
                }
            }
        }
    }
    Ok((pontos, nulos))
}

/// Caixa envolvente em planta.
#[derive(Debug, Clone, Copy)]
struct Caixa {
    xmin: f64,
    ymin: f64,
    xmax: f64,
    ymax: f64,
}

impl Caixa {
    /// Caixa dos pontos, alargada de [`tol::COMPRIMENTO`].
    fn de(pts: &[Ponto2]) -> Caixa {
        let mut c = Caixa {
            xmin: f64::INFINITY,
            ymin: f64::INFINITY,
            xmax: f64::NEG_INFINITY,
            ymax: f64::NEG_INFINITY,
        };
        for p in pts {
            c.xmin = c.xmin.min(p.x - tol::COMPRIMENTO);
            c.ymin = c.ymin.min(p.y - tol::COMPRIMENTO);
            c.xmax = c.xmax.max(p.x + tol::COMPRIMENTO);
            c.ymax = c.ymax.max(p.y + tol::COMPRIMENTO);
        }
        c
    }

    fn toca(&self, o: &Caixa) -> bool {
        self.xmin <= o.xmax && o.xmin <= self.xmax && self.ymin <= o.ymax && o.ymin <= self.ymax
    }
}

/// Máximo de células da grade por lado de uma caixa (limite de trabalho, não tolerância).
const MAX_CELULAS_POR_CAIXA: f64 = 64.0;

/// Pares (i < j) de caixas que se tocam, por grade uniforme: cada caixa entra nas células
/// que cobre e cada par é conferido só na célula do canto inferior da interseção (sem
/// repetição). Custo proporcional a n vezes o número de caixas por célula, em vez de n².
fn pares_que_se_tocam(caixas: &[Caixa]) -> Vec<(usize, usize)> {
    let validas: Vec<&Caixa> = caixas
        .iter()
        .filter(|c| {
            c.xmin.is_finite() && c.xmax.is_finite() && c.ymin.is_finite() && c.ymax.is_finite()
        })
        .collect();
    let (Some(x0), Some(y0)) = (
        validas.iter().map(|c| c.xmin).reduce(f64::min),
        validas.iter().map(|c| c.ymin).reduce(f64::min),
    ) else {
        return Vec::new();
    };
    let mut lados: Vec<f64> = validas
        .iter()
        .map(|c| (c.xmax - c.xmin).max(c.ymax - c.ymin))
        .collect();
    lados.sort_by(f64::total_cmp);
    let mediana = lados.get(lados.len() / 2).copied().unwrap_or(1.0);
    let maior = lados.last().copied().unwrap_or(1.0);
    let g = mediana
        .max(maior / MAX_CELULAS_POR_CAIXA)
        .max(tol::COMPRIMENTO);
    let celula = |x: f64, y: f64| (((x - x0) / g).floor() as i64, ((y - y0) / g).floor() as i64);
    let mut grade: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, c) in caixas.iter().enumerate() {
        if !(c.xmin.is_finite() && c.xmax.is_finite() && c.ymin.is_finite() && c.ymax.is_finite()) {
            continue;
        }
        let (i0, j0) = celula(c.xmin, c.ymin);
        let (i1, j1) = celula(c.xmax, c.ymax);
        for ci in i0..=i1 {
            for cj in j0..=j1 {
                grade.entry((ci, cj)).or_default().push(i);
            }
        }
    }
    let mut pares = Vec::new();
    for (chave, lista) in &grade {
        for (k, &i) in lista.iter().enumerate() {
            for &j in lista.iter().skip(k + 1) {
                let (Some(a), Some(b)) = (caixas.get(i), caixas.get(j)) else {
                    continue;
                };
                if a.toca(b) && celula(a.xmin.max(b.xmin), a.ymin.max(b.ymin)) == *chave {
                    pares.push((i.min(j), i.max(j)));
                }
            }
        }
    }
    pares.sort_unstable();
    pares
}

/// Peça em planta usada na conferência de cruzamentos.
#[derive(Debug, Clone)]
enum Peca {
    /// Meia seção, do eixo à ponta de um lado.
    Secao(Ponto2, Ponto2),
    /// Meia faixa da TIN entre duas seções vizinhas: eixo e ponta na primeira, ponta e eixo
    /// na segunda.
    Faixa([Ponto2; 4]),
}

/// Seções não podem se tocar em planta (qualquer par, inclusive lados opostos), e faixas
/// da TIN que não são vizinhas não podem se sobrepor. Devolve o par de menor estaca.
fn conferir_cruzamentos(secoes: &[SecaoNoCorredor]) -> Result<(), ErroNoCorredor> {
    let ponta = |s: &SecaoNoCorredor, lado: Lado| {
        let alcance = s
            .secao
            .linha_de_superficie(lado)
            .iter()
            .map(|p| p.x)
            .fold(0.0_f64, f64::max);
        let n = direita(s.azimute);
        let u = match lado {
            Lado::Esquerdo => -alcance,
            Lado::Direito => alcance,
        };
        Ponto2::novo(s.ponto.x + u * n.0, s.ponto.y + u * n.1)
    };
    // (índice da seção, lado, peça)
    let mut pecas: Vec<(usize, Lado, Peca)> = Vec::with_capacity(4 * secoes.len());
    for (i, s) in secoes.iter().enumerate() {
        for lado in [Lado::Esquerdo, Lado::Direito] {
            pecas.push((i, lado, Peca::Secao(s.ponto, ponta(s, lado))));
        }
    }
    for (i, par) in secoes.windows(2).enumerate() {
        let [s0, s1] = par else { continue };
        for lado in [Lado::Esquerdo, Lado::Direito] {
            pecas.push((
                i,
                lado,
                Peca::Faixa([s0.ponto, ponta(s0, lado), ponta(s1, lado), s1.ponto]),
            ));
        }
    }
    let caixas: Vec<Caixa> = pecas
        .iter()
        .map(|(_, _, p)| match p {
            Peca::Secao(a, b) => Caixa::de(&[*a, *b]),
            Peca::Faixa(q) => Caixa::de(q),
        })
        .collect();
    let mut pior: Option<(usize, usize, Lado)> = None;
    for (a, b) in pares_que_se_tocam(&caixas) {
        let (Some((ia, la, pa)), Some((ib, lb, pb))) = (pecas.get(a), pecas.get(b)) else {
            continue;
        };
        let toca = match (pa, pb) {
            (Peca::Secao(p, q), Peca::Secao(r, t)) => {
                ia != ib && segmentos_se_tocam(*p, *q, *r, *t)
            }
            (Peca::Faixa(p), Peca::Faixa(q)) => {
                ia.abs_diff(*ib) >= 2 && quadrilateros_se_tocam(p, q)
            }
            _ => false,
        };
        if !toca {
            continue;
        }
        let (i, j, lado) = if ia <= ib {
            (*ia, *ib, *la)
        } else {
            (*ib, *ia, *lb)
        };
        let chave = (i, j, matches!(lado, Lado::Direito));
        if pior.is_none_or(|(pi, pj, pl)| chave < (pi, pj, matches!(pl, Lado::Direito))) {
            pior = Some((i, j, lado));
        }
    }
    if let Some((i, j, lado)) = pior {
        return Err(ErroNoCorredor {
            estaca: secoes.get(i).map(|s| s.estaca),
            outra_estaca: secoes.get(j).map(|s| s.estaca),
            lado: Some(lado),
            erro: ErroCivil::SecoesSeCruzam,
        });
    }
    Ok(())
}

/// Quadriláteros (simples ou degenerados) que se tocam: lados a menos de
/// [`tol::COMPRIMENTO`] ou um vértice de um dentro do outro.
fn quadrilateros_se_tocam(a: &[Ponto2; 4], b: &[Ponto2; 4]) -> bool {
    let lados = |q: &[Ponto2; 4]| {
        let [p0, p1, p2, p3] = *q;
        [(p0, p1), (p1, p2), (p2, p3), (p3, p0)]
    };
    for (p, q) in lados(a) {
        for (r, t) in lados(b) {
            if segmentos_se_tocam(p, q, r, t) {
                return true;
            }
        }
    }
    a.iter().any(|p| dentro(*p, b)) || b.iter().any(|p| dentro(*p, a))
}

/// Ponto dentro do polígono (número de voltas não nulo).
fn dentro(p: Ponto2, poli: &[Ponto2; 4]) -> bool {
    let mut voltas = 0_i32;
    for k in 0..poli.len() {
        let (Some(a), Some(b)) = (poli.get(k), poli.get((k + 1) % poli.len())) else {
            continue;
        };
        let lado = (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y);
        if a.y <= p.y {
            if b.y > p.y && lado > 0.0 {
                voltas += 1;
            }
        } else if b.y <= p.y && lado < 0.0 {
            voltas -= 1;
        }
    }
    voltas != 0
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::parametros::{Bermas, ParametrosLado};
    use crate::perfil::PerfilTransversal;
    use civil_base::{Material, Talude, TipoTalude};

    /// Compara duas linhas com folga de 1e-12 em cada coordenada.
    fn perto(a: &[Ponto2], b: &[Ponto2]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(p, q)| (p.x - q.x).abs() <= 1e-12 && (p.y - q.y).abs() <= 1e-12)
    }

    fn p2(x: f64, y: f64) -> Ponto2 {
        Ponto2::novo(x, y)
    }

    #[test]
    fn afastar_degraus_trecho_vertical_no_meio() {
        let r = afastar_degraus(&[p2(0.0, 0.0), p2(2.0, 0.0), p2(2.0, 3.0), p2(5.0, 6.0)]);
        assert!(
            perto(
                &r,
                &[p2(0.0, 0.0), p2(2.0, 0.0), p2(2.001, 3.0), p2(5.0, 6.0)]
            ),
            "{r:?}"
        );
    }

    #[test]
    fn afastar_degraus_trecho_vertical_no_fim() {
        let r = afastar_degraus(&[p2(0.0, 0.0), p2(1.0, 0.0), p2(1.0, 2.0)]);
        assert!(
            perto(&r, &[p2(0.0, 0.0), p2(1.0, 0.0), p2(1.001, 2.0)]),
            "{r:?}"
        );
    }

    #[test]
    fn afastar_degraus_proximo_ponto_perto_limita_o_afastamento() {
        let r = afastar_degraus(&[p2(0.0, 0.0), p2(1.0, 0.0), p2(1.0, 2.0), p2(1.0004, 3.0)]);
        assert!(
            perto(
                &r,
                &[p2(0.0, 0.0), p2(1.0, 0.0), p2(1.0002, 2.0), p2(1.0004, 3.0)]
            ),
            "{r:?}"
        );
    }

    #[test]
    fn afastar_degraus_linha_sem_trecho_vertical_sai_igual() {
        let entrada = [p2(0.0, 0.0), p2(1.0, 0.5), p2(2.0, 0.7), p2(3.0, 3.0)];
        let r = afastar_degraus(&entrada);
        assert!(
            r.iter()
                .zip(&entrada)
                .all(|(a, b)| { a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits() })
                && r.len() == entrada.len()
        );
    }

    #[test]
    fn afastar_degraus_dois_trechos_verticais_seguidos() {
        let r = afastar_degraus(&[p2(0.0, 0.0), p2(1.0, 0.0), p2(1.0, 1.0), p2(1.0, 2.0)]);
        assert!(
            perto(&r, &[p2(0.0, 0.0), p2(1.0, 0.0), p2(1.001, 2.0)]),
            "{r:?}"
        );
    }

    #[test]
    fn ligacao_descarta_nada_em_linhas_iguais_em_tamanho() {
        let a = vec![Ponto3::novo(0.0, 0.0, 0.0), Ponto3::novo(1.0, 0.0, 0.0)];
        let b = vec![Ponto3::novo(0.0, 1.0, 0.0), Ponto3::novo(1.0, 1.0, 0.0)];
        let t = ligar(&a, &b, Lado::Direito);
        assert_eq!(t.len(), 2);
        // A em y = 0 e B em y = 1: com x para a "direita" e y para "frente" a orientação
        // é anti-horária (positiva)
        assert!(t.iter().all(|t| dobro_area_planta(t) > 0.0));
    }

    /// Seção de 7 m para cada lado (b = 4, 1:1, terreno 5) posta num ponto e azimute dados.
    fn secao_em(estaca: f64, x: f64, y: f64, azimute: f64) -> SecaoNoCorredor {
        let lado = ParametrosLado {
            talude_rocha: Talude::novo(0.5, TipoTalude::Corte, Material::Rocha).unwrap(),
            bermas_rocha: Bermas::NENHUMA,
            largura_transicao: 0.0,
            talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
            bermas_solo: Bermas::NENHUMA,
            talude_aterro: Talude::novo(2.0, TipoTalude::Aterro, Material::Solo).unwrap(),
        };
        let tipo = SecaoTipoCanal::nova(4.0, lado, lado, None, 200.0).unwrap();
        let perfil = PerfilTransversal::novo(
            vec![Ponto2::novo(-300.0, 5.0), Ponto2::novo(300.0, 5.0)],
            vec![],
        )
        .unwrap();
        SecaoNoCorredor {
            estaca: Estaca(estaca),
            ponto: Ponto2::novo(x, y),
            azimute,
            cota_fundo: 0.0,
            secao: tipo.montar(&perfil, 0.0).unwrap(),
        }
    }

    #[test]
    fn cruzamento_entre_secoes_nao_vizinhas() {
        // s0 em (0;0) para o norte: seção leste-oeste em y = 0, x de −7 a 7.
        // s1 em (30;30) para o norte: longe de tudo.
        // s2 em (3;0) para leste: seção norte-sul em x = 3, y de −7 a 7; cruza s0 em (3;0).
        // Só o par não vizinho (0, 2) se toca; o lado reportado é o de s0 que contém o
        // ponto (3;0): direito.
        let s = [
            secao_em(0.0, 0.0, 0.0, 0.0),
            secao_em(10.0, 30.0, 30.0, 0.0),
            secao_em(20.0, 3.0, 0.0, std::f64::consts::FRAC_PI_2),
        ];
        let e = conferir_cruzamentos(&s).unwrap_err();
        assert_eq!(e.erro, ErroCivil::SecoesSeCruzam);
        assert!(e.estaca.unwrap().metros().abs() < 1e-12);
        assert!((e.outra_estaca.unwrap().metros() - 20.0).abs() < 1e-12);
        assert_eq!(e.lado, Some(Lado::Direito));
        // sem s2, nada se toca
        assert!(conferir_cruzamentos(&s[..2]).is_ok());
    }

    #[test]
    fn secao_atras_da_anterior_inverte_triangulos() {
        // s1 (estaca 10) fica 10 m atrás de s0, ambas para o norte: as seções são paralelas
        // e não se tocam, mas a ligação sai com área em planta negativa.
        let s = [secao_em(0.0, 0.0, 10.0, 0.0), secao_em(10.0, 0.0, 0.0, 0.0)];
        assert!(conferir_cruzamentos(&s).is_ok());
        let tipo = tipo_de_teste();
        let e = triangular(&s, &[], &tipo).unwrap_err();
        assert_eq!(e.erro, ErroCivil::SecoesSeCruzam);
        assert!((e.outra_estaca.unwrap().metros() - 10.0).abs() < 1e-12);
        // na ordem certa, nenhum triângulo invertido: 2 lados × 2 segmentos × 2 = 8
        let s = [secao_em(0.0, 0.0, 0.0, 0.0), secao_em(10.0, 0.0, 10.0, 0.0)];
        let (pts, nulos) = triangular(&s, &[], &tipo).unwrap();
        assert_eq!(pts.len() / 3 + nulos, 8);
    }

    /// Seção-tipo de `secao_em` (sem bermas, talude 1 no solo): os mesmos taludes dos testes.
    fn tipo_de_teste() -> SecaoTipoCanal {
        let lado = ParametrosLado {
            talude_rocha: Talude::novo(0.5, TipoTalude::Corte, Material::Rocha).unwrap(),
            bermas_rocha: Bermas::NENHUMA,
            largura_transicao: 0.0,
            talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
            bermas_solo: Bermas::NENHUMA,
            talude_aterro: Talude::novo(2.0, TipoTalude::Aterro, Material::Solo).unwrap(),
        };
        SecaoTipoCanal::nova(4.0, lado, lado, None, 200.0).unwrap()
    }

    #[test]
    fn busca_de_extras_que_falha_na_1a_sondagem_deixa_o_par_sem_extras() {
        // F1: a closure falha logo na 1ª sondagem: o par fica sem extras e o aviso leva as duas
        // estacas do par (0 e 10).
        // s1 tem berma de solo (rótulos diferentes de s0): a busca precisa sondar.
        let s0 = secao_em(0.0, 0.0, 0.0, 0.0);
        let l = ParametrosLado {
            talude_rocha: Talude::novo(0.5, TipoTalude::Corte, Material::Rocha).unwrap(),
            bermas_rocha: Bermas::NENHUMA,
            largura_transicao: 0.0,
            talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
            bermas_solo: Bermas {
                altura: 2.0,
                largura: 1.0,
            },
            talude_aterro: Talude::novo(2.0, TipoTalude::Aterro, Material::Solo).unwrap(),
        };
        let com_berma = SecaoTipoCanal::nova(4.0, l, l, None, 200.0).unwrap();
        let perfil_plano = PerfilTransversal::novo(
            vec![Ponto2::novo(-300.0, 5.0), Ponto2::novo(300.0, 5.0)],
            vec![],
        )
        .unwrap();
        let s1 = SecaoNoCorredor {
            estaca: Estaca(10.0),
            ponto: Ponto2::novo(0.0, 10.0),
            azimute: 0.0,
            cota_fundo: 0.0,
            secao: com_berma.montar(&perfil_plano, 0.0).unwrap(),
        };
        let tipo = tipo_de_teste();
        let mut falha = |_m: f64| -> Option<SecaoNoCorredor> { None };
        let r = extras_do_par(&s0, &s1, &tipo, &mut falha);
        let (e, o) = match r {
            Err(AvisoCorredor::LigacaoSemSecoesExtras {
                estaca,
                outra_estaca,
            }) => (estaca.metros(), outra_estaca.metros()),
            _ => (f64::NAN, f64::NAN),
        };
        assert!(
            (e - 0.0).abs() <= 1e-12 && (o - 10.0).abs() <= 1e-12,
            "{e} {o}"
        );
    }

    #[test]
    fn assinatura_leva_o_numero_de_vertices() {
        // Mesma sequência de rótulos, uma linha com um vértice a mais no meio de um trecho
        // reto: as assinaturas diferem só pelo número de vértices (o defeito do briefing).
        let tipo = tipo_de_teste();
        let reta = |pts: &[(f64, f64)]| -> Vec<Ponto3> {
            pts.iter().map(|&(x, z)| Ponto3::novo(x, 0.0, z)).collect()
        };
        let curta = reta(&[(0.0, 0.0), (1.0, 1.0), (2.0, 2.0)]);
        let longa = reta(&[(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (2.0, 2.0)]);
        let (ca, na) = assinatura(&curta, tipo.lado(Lado::Direito));
        let (cb, nb) = assinatura(&longa, tipo.lado(Lado::Direito));
        assert!(ca == cb, "rótulos iguais");
        assert!(na != nb, "o número de vértices entra na assinatura");
    }

    #[test]
    fn grade_acha_os_mesmos_pares_que_a_forca_bruta() {
        // caixas pseudoaleatórias (gerador congruencial) de tamanhos variados
        let mut g: u64 = 12_345;
        let mut prox = || {
            g = g
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (g >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut caixas = Vec::new();
        for _ in 0..400 {
            let (x, y) = (1000.0 * prox(), 1000.0 * prox());
            let (w, h) = (100.0 * prox() * prox(), 100.0 * prox() * prox());
            caixas.push(Caixa {
                xmin: x,
                ymin: y,
                xmax: x + w,
                ymax: y + h,
            });
        }
        let mut bruta = Vec::new();
        for i in 0..caixas.len() {
            for j in i + 1..caixas.len() {
                if caixas[i].toca(&caixas[j]) {
                    bruta.push((i, j));
                }
            }
        }
        assert!(!bruta.is_empty());
        assert_eq!(pares_que_se_tocam(&caixas), bruta);
    }

    #[test]
    fn ponto_dentro_de_quadrilatero_horario() {
        // Quadrado [0; 2]² percorrido no sentido horário: número de voltas −1 (não nulo),
        // logo (1; 1) está dentro; (3; 1) não. Um quadrado pequeno dentro dele (sem lados se
        // tocando) toca.
        let horario = [
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(0.0, 2.0),
            Ponto2::novo(2.0, 2.0),
            Ponto2::novo(2.0, 0.0),
        ];
        assert!(dentro(Ponto2::novo(1.0, 1.0), &horario));
        assert!(!dentro(Ponto2::novo(3.0, 1.0), &horario));
        let pequeno = [
            Ponto2::novo(0.5, 0.5),
            Ponto2::novo(1.5, 0.5),
            Ponto2::novo(1.5, 1.5),
            Ponto2::novo(0.5, 1.5),
        ];
        assert!(quadrilateros_se_tocam(&pequeno, &horario));
    }

    #[test]
    fn faixas_a_duas_secoes_de_distancia_se_sobrepoem() {
        // Seções de 7 m para cada lado. s0 (0; 0) e s1 (0; 10) para o norte: faixa 0 (s0–s1)
        // cobre x ∈ [−7; 7], y ∈ [0; 10]. s2 (12; 8) e s3 (12; 2) para o sul (direita = oeste):
        // seções em y = 8 e y = 2 com x ∈ [5; 19]; faixa 2 (s2–s3) cobre x ∈ [5; 19],
        // y ∈ [2; 8]. Nenhuma seção toca outra (y diferentes; s2 e s3 ficam em x ≥ 5, entre
        // y = 0 e 10, sem cruzar s0 nem s1). Faixas 0 e 2 (índices a distância 2) se
        // sobrepõem em x ∈ [5; 7], y ∈ [2; 8]: a parte da faixa 0 envolvida é a do lado
        // direito (x ≥ 0). Erro: estacas 0 e 20, lado direito.
        let pi = std::f64::consts::PI;
        let s = [
            secao_em(0.0, 0.0, 0.0, 0.0),
            secao_em(10.0, 0.0, 10.0, 0.0),
            secao_em(20.0, 12.0, 8.0, pi),
            secao_em(30.0, 12.0, 2.0, pi),
        ];
        let e = conferir_cruzamentos(&s).unwrap_err();
        assert_eq!(e.erro, ErroCivil::SecoesSeCruzam);
        assert!(e.estaca.unwrap().metros().abs() < 1e-12);
        assert!((e.outra_estaca.unwrap().metros() - 20.0).abs() < 1e-12);
        assert_eq!(e.lado, Some(Lado::Direito));
    }

    #[test]
    fn varios_cruzamentos_devolvem_o_par_de_menor_estaca() {
        // s0 (0; 0) e s1 (0; 10) para o norte (faixa 0: x ∈ [−7; 7], y ∈ [0; 10]).
        // s2 (3; 0) e s3 (−3; 0) para leste: seções norte-sul em x = 3 e x = −3, y ∈ [−7; 7].
        // Cruzamentos: s0 com s2 (lado direito de s0): (0, 2, direito); s0 com s3 (lado
        // esquerdo): (0, 3, esquerdo); faixa 0 com faixa 2 (s2–s3: x ∈ [−3; 3],
        // y ∈ [−7; 7]), as duas metades da faixa 0: (0, 2, esquerdo) e (0, 2, direito).
        // O menor (estaca, outra estaca, lado esquerdo antes do direito) é (0, 20, esquerdo).
        // A primeira peça encontrada na ordem das peças seria (0, 3, esquerdo).
        let meio_pi = std::f64::consts::FRAC_PI_2;
        let s = [
            secao_em(0.0, 0.0, 0.0, 0.0),
            secao_em(10.0, 0.0, 10.0, 0.0),
            secao_em(20.0, 3.0, 0.0, meio_pi),
            secao_em(30.0, -3.0, 0.0, meio_pi),
        ];
        let e = conferir_cruzamentos(&s).unwrap_err();
        assert!(e.estaca.unwrap().metros().abs() < 1e-12);
        assert!((e.outra_estaca.unwrap().metros() - 20.0).abs() < 1e-12);
        assert_eq!(e.lado, Some(Lado::Esquerdo));
    }

    #[test]
    fn quadrilateros_e_ponto_dentro() {
        let q = |x: f64, y: f64| {
            [
                Ponto2::novo(x, y),
                Ponto2::novo(x + 2.0, y),
                Ponto2::novo(x + 2.0, y + 2.0),
                Ponto2::novo(x, y + 2.0),
            ]
        };
        // um dentro do outro (sem lados se tocando)
        let grande = [
            Ponto2::novo(-10.0, -10.0),
            Ponto2::novo(10.0, -10.0),
            Ponto2::novo(10.0, 10.0),
            Ponto2::novo(-10.0, 10.0),
        ];
        assert!(quadrilateros_se_tocam(&q(0.0, 0.0), &grande));
        assert!(quadrilateros_se_tocam(&grande, &q(0.0, 0.0)));
        assert!(quadrilateros_se_tocam(&q(0.0, 0.0), &q(1.0, 1.0)));
        assert!(!quadrilateros_se_tocam(&q(0.0, 0.0), &q(3.0, 0.0)));
        assert!(!dentro(Ponto2::novo(5.0, 1.0), &q(0.0, 0.0)));
    }

    #[test]
    fn busca_que_nao_alcanca_o_alvo_sai_pelo_limite_e_marca_incompleta() {
        // D2: a assinatura muda a cada milímetro de estaca (a linha ganha um vértice por milímetro,
        // até 500), e o alvo tem um número de vértices que nunca aparece. Cada passo avança pelo
        // menos 1 mm, então a busca não chega a `e1` e tem de sair pelo limite, dizendo que não
        // completou, com duas estacas por passo (lo e R+).
        let tipo = tipo_de_teste();
        let talude = tipo.lado(Lado::Direito);
        let reta = |n: usize| -> Vec<Ponto3> {
            (0..n).map(|i| Ponto3::novo(0.0, 0.0, i as f64)).collect()
        };
        let e0 = 10.0;
        let mut sonda = |m: f64| -> Option<(Vec<Ponto3>, Regime)> {
            let degraus = ((m - e0) / tol::DEGRAU_TIN).floor().clamp(0.0, 500.0) as usize;
            Some((reta(3 + degraus), Regime::Solo))
        };
        let alvo: Assinatura = ((Vec::new(), usize::MAX), Regime::Solo);
        let busca = busca_extras_lado(
            e0,
            210.0,
            (reta(3), Regime::Solo),
            &alvo,
            talude,
            &mut sonda,
        )
        .unwrap();
        assert!(!busca.completa, "a busca devia parar no limite");
        assert_eq!(busca.extras.len(), 2 * LIMITE_EXTRAS_POR_PAR);
    }

    #[test]
    fn busca_que_chega_perto_de_e1_sem_alcancar_o_alvo_conta_como_completa() {
        // A assinatura só muda a 0,5 mm do fim do par (e1 = 210). O R- fica ali e o R+ passa de
        // e1 − tol::DEGRAU_TIN: a busca termina aí, e a ligação é completa (a seção de e1 cabe no
        // último lance, a 1 mm). Sai uma só extra (o R-), e nenhum aviso de incompleta.
        let tipo = tipo_de_teste();
        let talude = tipo.lado(Lado::Direito);
        let reta = |n: usize| -> Vec<Ponto3> {
            (0..n).map(|i| Ponto3::novo(0.0, 0.0, i as f64)).collect()
        };
        let (e0, e1) = (10.0, 210.0);
        let mut sonda = |m: f64| -> Option<(Vec<Ponto3>, Regime)> {
            let n = if m >= e1 - 0.0005 { 4 } else { 3 };
            Some((reta(n), Regime::Solo))
        };
        let alvo: Assinatura = ((Vec::new(), 4), Regime::Solo);
        let busca =
            busca_extras_lado(e0, e1, (reta(3), Regime::Solo), &alvo, talude, &mut sonda).unwrap();
        assert!(
            busca.completa,
            "a busca perto de e1 devia contar como completa"
        );
        assert_eq!(busca.extras.len(), 1, "extras: {:?}", busca.extras);
        assert!(
            (busca.extras[0] - (e1 - 0.0005)).abs() <= 2.0 * tol::DEGRAU_TIN,
            "{:?}",
            busca.extras
        );
    }

    #[test]
    fn limite_fixa_64_trocas_por_lado() {
        // E8: a assinatura do lado (número de vértices) muda a cada 2 m a partir de e0 e para de
        // mudar depois de `trocas` trocas, quando fica igual à de `alvo`. Com 64 trocas a busca
        // chega ao alvo logo depois do laço e não avisa; com 65 o laço sai pelo limite com a
        // assinatura ainda diferente, e a busca fica incompleta (é o que vira `LigacaoIncompleta`).
        let tipo = tipo_de_teste();
        let talude = tipo.lado(Lado::Direito);
        let reta = |n: usize| -> Vec<Ponto3> {
            (0..n).map(|i| Ponto3::novo(0.0, 0.0, i as f64)).collect()
        };
        let e0 = 10.0;
        let rodar = |trocas: usize| -> BuscaExtras {
            let mut sonda = |m: f64| -> Option<(Vec<Ponto3>, Regime)> {
                let degraus = ((m - e0) / 2.0).floor().clamp(0.0, trocas as f64) as usize;
                Some((reta(3 + degraus), Regime::Solo))
            };
            let alvo = assinatura_completa(&reta(3 + trocas), talude, Regime::Solo);
            busca_extras_lado(
                e0,
                210.0,
                (reta(3), Regime::Solo),
                &alvo,
                talude,
                &mut sonda,
            )
            .unwrap()
        };
        // Os números são literais de propósito: com a constante trocada, o teste tem de falhar.
        let com_64 = rodar(64);
        assert!(com_64.completa, "64 trocas devem chegar ao alvo, sem aviso");
        assert_eq!(com_64.extras.len(), 2 * 64);
        let com_65 = rodar(65);
        assert!(!com_65.completa, "65 trocas devem sair pelo limite");
        assert_eq!(com_65.extras.len(), 2 * 64);
    }
}

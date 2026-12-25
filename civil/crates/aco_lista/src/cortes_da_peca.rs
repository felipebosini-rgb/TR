//! Cortes automáticos de uma peça armada, só com as barras dela (Parte 7D1, biblioteca pura).
//!
//! Dados o tipo da peça e os conjuntos de barras dela, propõe os cortes que mostram a armadura:
//! a vista de frente ou de lado, as seções ao longo da peça e as plantas de cada camada. Não fala
//! com o CAD: quem desenha é o plugin. Espelha, função por função, o protótipo do diretor
//! (`cortes_peca.py`, 24/12/2026); o dourado `tests/dados/cortes_peca_dourado.txt` é a saída dele.
//!
//! Regras por tipo de peça:
//! - **Pilar**: a elevação inteira e até três seções em planta, no meio, perto do topo e perto da
//!   base (a base vale antes do topo).
//! - **Viga**: a vista longitudinal inteira e até três seções transversais, no início, no meio e
//!   no fim.
//! - **Laje**: uma planta, ou duas se há duas camadas afastadas por mais de 1,5 diâmetro máximo
//!   (uma de baixo e uma de cima), e uma seção no meio da peça.
//! - **Sapata**: uma planta na altura da malha de baixo e uma seção pelo arranque (os trechos de
//!   barra em pé, com mais de 20 cm; a perna da malha dobrada não conta). Sem arranque, a seção vai
//!   para o meio da peça.
//! - **Muro e parede**: duas elevações, uma de cada lado, se as barras em pé se espalham por mais
//!   de 3 diâmetros máximos; senão uma elevação, com o plano por dentro da parede e olhando para a
//!   malha. E uma seção transversal no meio.
//!
//! Seção ou planta que não mostra nada sai. Um corte só entra se mostra um conjunto que os cortes
//! anteriores não mostraram, e a seção que repete as mesmas posições e espaçamentos de outra sai.
//! Se algum conjunto não aparece em corte nenhum, a última entrada é a «vista complementar». Conjunto
//! sem barra válida, ou com diâmetro não positivo, é ignorado. Nenhuma entrada entra em pânico.
//!
//! Números do protótipo: janela de 15 cm e folga de 5 mm em `civil_base::tol`; as proporções do
//! desenho (camada, ponta, altura em pé, metade e três quartos) são constantes deste módulo.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI};
use std::fmt;

use civil_base::tol;

use crate::corte::{
    ConjuntoBarras, ConjuntoNoCorte, ErroCorte, PlanoDeCorte, barra_valida, cortar, q,
};

type Ponto2 = [f64; 2];
type Ponto3 = [f64; 3];
/// Barra transversal a um eixo: `(conjunto, a, b, raio)`, com `a <= b` na coordenada do eixo.
type Transversal = (usize, f64, f64, f64);

/// Camadas da mesma malha: níveis a até 1,5 diâmetro máximo ficam na mesma camada.
const CAMADA: f64 = 1.5;
/// A seção da ponta mira 10% do comprimento, a partir de cada extremo.
const PONTA: f64 = 0.10;
/// Trecho de barra mais alto que isto, em metros, e mais alto que `FATOR_EM_PE` vezes a sua
/// projeção horizontal, é trecho em pé (arranque, parede).
const ALTURA_EM_PE: f64 = 0.20;
/// Fator entre a altura e a projeção horizontal de um trecho em pé.
const FATOR_EM_PE: f64 = 2.0;
/// Barra transversal ao eixo: extensão nele de até esta fração da maior extensão nos outros dois.
const FRACAO_TRANSVERSAL: f64 = 0.5;
/// Altura, a partir da base, em que se medem as barras em pé de um muro (três quartos).
const FRACAO_ALTURA_MURO: f64 = 0.75;

/// Tipo da peça armada, que escolhe as regras de corte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDaPeca {
    /// Pilar: elevação e seções em planta.
    Pilar,
    /// Viga: longitudinal e seções transversais.
    Viga,
    /// Laje: plantas por camada e uma seção.
    Laje,
    /// Sapata: planta da malha e seção pelo arranque.
    Sapata,
    /// Muro: elevações das faces e seção transversal.
    Muro,
    /// Parede: mesmas regras do muro.
    Parede,
}

/// Plano de um corte proposto, em coordenadas globais (metros).
#[derive(Debug, Clone, PartialEq)]
pub enum PlanoProposto {
    /// Corte vertical de `a` até `b` em planta; olha para a esquerda de `a`->`b`.
    Vertical {
        /// Início da linha em planta.
        a: [f64; 2],
        /// Fim da linha em planta.
        b: [f64; 2],
        /// Profundidade de vista, em metros.
        profundidade: f64,
        /// Cota de baixo e cota de cima da janela, em metros.
        cotas: [f64; 2],
    },
    /// Planta na cota `z`; olha para baixo.
    Planta {
        /// Cota do plano, em metros.
        z: f64,
        /// Profundidade de vista, em metros.
        profundidade: f64,
        /// Janela `(x0, x1, y0, y1)`, em metros.
        janela: [f64; 4],
    },
}

impl PlanoProposto {
    /// Plano de corte que este corte proposto descreve.
    ///
    /// # Errors
    /// [`ErroCorte`] se o plano não vale (A igual a B, profundidade não positiva, coordenada não finita).
    pub fn plano(&self) -> Result<PlanoDeCorte, ErroCorte> {
        match self {
            Self::Vertical {
                a,
                b,
                profundidade,
                cotas,
            } => PlanoDeCorte::vertical(*a, *b, *profundidade, Some(*cotas)),
            Self::Planta {
                z,
                profundidade,
                janela,
            } => PlanoDeCorte::horizontal(*z, *profundidade, Some(*janela)),
        }
    }

    /// O mesmo corte com a janela aumentada, se preciso, até conter `pontos` com a folga da janela.
    /// A janela de [`cortes_da_peca`] só conhece as barras: numa peça armada numa face só ela apara o
    /// concreto (laje de 20 cm só com a malha inferior, sapata sem arranque, parede com uma face). Quem
    /// tem o sólido passa os vértices dele. O plano, a direção de vista e a profundidade não mudam.
    /// Ponto não finito é ignorado.
    #[must_use]
    pub fn com_janela_em(&self, pontos: &[[f64; 3]]) -> Self {
        let j = tol::JANELA_CORTE_PECA;
        let finitos = pontos.iter().filter(|p| p.iter().all(|c| c.is_finite()));
        let mut novo = self.clone();
        match &mut novo {
            Self::Vertical { a, b, cotas, .. } => {
                let ([ax, ay], [bx, by], [z0, z1]) = (*a, *b, *cotas);
                let l = (bx - ax).hypot(by - ay);
                if l > 0.0 {
                    let (ux, uy) = ((bx - ax) / l, (by - ay) / l);
                    let (mut u0, mut u1, mut c0, mut c1) = (0.0_f64, l, z0, z1);
                    for [x, y, z] in finitos {
                        let u = (x - ax) * ux + (y - ay) * uy;
                        u0 = u0.min(u - j);
                        u1 = u1.max(u + j);
                        c0 = c0.min(z - j);
                        c1 = c1.max(z + j);
                    }
                    *a = [ax + u0 * ux, ay + u0 * uy];
                    *b = [ax + u1 * ux, ay + u1 * uy];
                    *cotas = [c0, c1];
                }
            }
            Self::Planta { janela, .. } => {
                let [mut x0, mut x1, mut y0, mut y1] = *janela;
                for [x, y, _] in finitos {
                    x0 = x0.min(x - j);
                    x1 = x1.max(x + j);
                    y0 = y0.min(y - j);
                    y1 = y1.max(y + j);
                }
                *janela = [x0, x1, y0, y1];
            }
        }
        novo
    }
}

/// Um corte proposto: o papel na peça («elevação», «seção meio», ...) e o plano.
#[derive(Debug, Clone, PartialEq)]
pub struct CorteProposto {
    /// Papel do corte na peça, em português.
    pub papel: String,
    /// Plano do corte.
    pub plano: PlanoProposto,
}

/// Erros dos cortes automáticos da peça.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroCortesDaPeca {
    /// Nenhum conjunto tem barra válida para cortar.
    SemBarras,
    /// Um plano proposto não vale como plano de corte.
    Corte(ErroCorte),
}

impl fmt::Display for ErroCortesDaPeca {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SemBarras => write!(f, "a peça não tem barra válida para cortar"),
            Self::Corte(erro) => write!(f, "corte da peça: {erro}"),
        }
    }
}

impl std::error::Error for ErroCortesDaPeca {}

/// Cortes automáticos da peça `tipo`, com os conjuntos de barras dela, na ordem do protótipo.
///
/// Corte que não mostra barra não sai. Se algum conjunto válido não aparece em corte nenhum, a
/// última entrada é a «vista complementar» (a vista inteira).
///
/// # Errors
/// [`ErroCortesDaPeca::SemBarras`] se nenhum conjunto tem barra válida (pelo menos dois pontos, todas
/// as coordenadas finitas) e diâmetro positivo e finito; [`ErroCortesDaPeca::Corte`] se um plano
/// proposto não vale.
pub fn cortes_da_peca(
    tipo: TipoDaPeca,
    conjuntos: &[ConjuntoBarras],
) -> Result<Vec<CorteProposto>, ErroCortesDaPeca> {
    let conj = conjuntos_validos(conjuntos);
    if conj.is_empty() {
        return Err(ErroCortesDaPeca::SemBarras);
    }
    let peca = Peca::new(tipo, conj);
    let mut mostrados: BTreeSet<usize> = BTreeSet::new();
    let mut saida = Vec::new();
    for (papel, plano) in peca.cortes_propostos()? {
        let vistos: BTreeSet<usize> = ve(&peca.conj, &plano)?.iter().map(|c| c.indice).collect();
        if vistos.is_empty() {
            continue;
        }
        mostrados.extend(vistos);
        saida.push(CorteProposto { papel, plano });
    }
    if mostrados.len() < peca.conj.len() {
        let plano = peca.vista_inteira();
        plano.plano().map_err(ErroCortesDaPeca::Corte)?;
        saida.push(CorteProposto {
            papel: "vista complementar".to_owned(),
            plano,
        });
    }
    Ok(saida)
}

/// `true` se `papel` é um dos papéis que [`cortes_da_peca`] dá: elevação (com «lado» ou não), longitudinal, planta
/// (inferior, superior ou só), seção (com topo, meio, base, início ou fim, ou só «seção») e vista complementar. O
/// nome que a pessoa dá a um corte próprio não é um deles.
#[must_use]
pub fn papel_automatico(papel: &str) -> bool {
    matches!(
        papel,
        "elevação"
            | "longitudinal"
            | "planta"
            | "planta inferior"
            | "planta superior"
            | "seção"
            | "seção topo"
            | "seção meio"
            | "seção base"
            | "seção início"
            | "seção fim"
            | "vista complementar"
    ) || papel.starts_with("elevação lado ")
}

/// Conjuntos com diâmetro positivo e finito, e só as barras válidas (ver [`barra_valida`]).
/// Conjunto que sobra sem barra sai.
fn conjuntos_validos(conjuntos: &[ConjuntoBarras]) -> Vec<ConjuntoBarras> {
    let mut saida = Vec::new();
    for c in conjuntos {
        if !(c.diametro_m.is_finite() && c.diametro_m > 0.0) {
            continue;
        }
        let barras: Vec<Vec<Ponto3>> = c
            .barras
            .iter()
            .filter(|b| barra_valida(b))
            .cloned()
            .collect();
        if barras.is_empty() {
            continue;
        }
        let mut valido = c.clone();
        valido.barras = barras;
        saida.push(valido);
    }
    saida
}

/// Peça com os conjuntos já válidos e o referencial local: origem no 1º ponto da 1ª barra, eixo `d`
/// na direção principal e `n = z x d` (à esquerda de `d`). Coordenadas locais `(s, t, z)`.
#[derive(Debug)]
struct Peca {
    tipo: TipoDaPeca,
    conj: Vec<ConjuntoBarras>,
    origem: Ponto3,
    d: Ponto2,
    n: Ponto2,
    /// Conjunto -> barra -> pontos em coordenadas locais.
    local: Vec<Vec<Vec<Ponto3>>>,
    /// Caixa das barras em coordenadas locais.
    mi: Ponto3,
    ma: Ponto3,
    /// Caixa das barras em coordenadas globais.
    gmin: Ponto3,
    gmax: Ponto3,
    dmax: f64,
}

impl Peca {
    fn new(tipo: TipoDaPeca, conj: Vec<ConjuntoBarras>) -> Self {
        let origem = conj
            .first()
            .and_then(|c| c.barras.first())
            .and_then(|b| b.first())
            .copied()
            .unwrap_or([0.0; 3]);
        let d = direcao(&conj, tipo);
        let [dx, dy] = d;
        let n = [-dy, dx];
        let [ox, oy, oz] = origem;
        let local: Vec<Vec<Vec<Ponto3>>> = conj
            .iter()
            .map(|c| {
                c.barras
                    .iter()
                    .map(|b| {
                        b.iter()
                            .map(|p| {
                                let [x, y, z] = *p;
                                let (px, py) = (x - ox, y - oy);
                                [dx * px + dy * py, -dy * px + dx * py, z - oz]
                            })
                            .collect()
                    })
                    .collect()
            })
            .collect();
        let (mi, ma) = caixa3(local.iter().flatten().flatten().copied());
        let (gmin, gmax) = caixa3(conj.iter().flat_map(|c| c.barras.iter()).flatten().copied());
        let dmax = conj
            .iter()
            .map(|c| c.diametro_m)
            .fold(f64::NEG_INFINITY, f64::max);
        Self {
            tipo,
            conj,
            origem,
            d,
            n,
            local,
            mi,
            ma,
            gmin,
            gmax,
            dmax,
        }
    }

    fn lo(&self, k: usize) -> f64 {
        comp(self.mi, k)
    }

    fn hi(&self, k: usize) -> f64 {
        comp(self.ma, k)
    }

    fn glo(&self, k: usize) -> f64 {
        comp(self.gmin, k)
    }

    fn ghi(&self, k: usize) -> f64 {
        comp(self.gmax, k)
    }

    /// Ponto global de coordenadas locais `(s, t)`, em planta.
    fn xy(&self, s: f64, t: f64) -> Ponto2 {
        let [ox, oy, _] = self.origem;
        let [dx, dy] = self.d;
        let [nx, ny] = self.n;
        [ox + s * dx + t * nx, oy + s * dy + t * ny]
    }

    /// Cota de baixo e de cima da peça, com a janela.
    fn cotas(&self) -> [f64; 2] {
        let zo = comp(self.origem, 2);
        let j = tol::JANELA_CORTE_PECA;
        [zo + self.lo(2) - j, zo + self.hi(2) + j]
    }

    /// Plano vertical ao longo de `d`, em `t`, olhando para `+n` (sentido 1) ou `-n` (sentido -1).
    fn longitudinal(&self, t: f64, sentido: f64, prof: f64) -> PlanoProposto {
        let j = tol::JANELA_CORTE_PECA;
        let (mut a, mut b) = (self.lo(0) - j, self.hi(0) + j);
        if sentido < 0.0 {
            std::mem::swap(&mut a, &mut b);
        }
        PlanoProposto::Vertical {
            a: self.xy(a, t),
            b: self.xy(b, t),
            profundidade: prof,
            cotas: self.cotas(),
        }
    }

    /// Plano vertical perpendicular a `d`, em `s`, olhando para `+d`.
    fn transversal(&self, s: f64, prof: f64) -> PlanoProposto {
        let j = tol::JANELA_CORTE_PECA;
        PlanoProposto::Vertical {
            a: self.xy(s, self.hi(1) + j),
            b: self.xy(s, self.lo(1) - j),
            profundidade: prof,
            cotas: self.cotas(),
        }
    }

    /// Planta na cota `z` local, olhando para baixo, com a janela da peça toda.
    fn planta(&self, z: f64, prof: f64) -> PlanoProposto {
        let j = tol::JANELA_CORTE_PECA;
        PlanoProposto::Planta {
            z: comp(self.origem, 2) + z,
            profundidade: prof,
            janela: [
                self.glo(0) - j,
                self.ghi(0) + j,
                self.glo(1) - j,
                self.ghi(1) + j,
            ],
        }
    }

    /// Vista inteira: do cobrimento da frente até o fundo, vê todas as barras.
    fn vista_inteira(&self) -> PlanoProposto {
        let f = self.dmax / 2.0 + tol::FOLGA_CORTE_PECA;
        self.longitudinal(self.lo(1) - f, 1.0, self.hi(1) - self.lo(1) + 2.0 * f)
    }

    /// Barras quase no plano perpendicular ao eixo (0 = `s`, 1 = `t`, 2 = `z`). Devolve
    /// `(conjunto, a, b, raio)` com `a <= b` na coordenada `sinal * eixo`.
    fn transversais(&self, eixo: usize, sinal: f64) -> Vec<Transversal> {
        let mut out = Vec::new();
        for (i, (c, bs)) in self.conj.iter().zip(&self.local).enumerate() {
            for b in bs {
                if e_transversal(b, eixo) {
                    let (a, z) = b
                        .iter()
                        .map(|p| sinal * comp(*p, eixo))
                        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), x| {
                            (a.min(x), z.max(x))
                        });
                    out.push((i, a, z, c.diametro_m / 2.0));
                }
            }
        }
        out
    }

    /// Plano logo antes da barra transversal mais perto de `alvo`, e a profundidade que pega essa
    /// barra e, de cada conjunto que tem barra nessa posição, a barra seguinte. `so`: só esse
    /// conjunto serve para mirar. Sem barra transversal: plano no alvo, 5 cm.
    fn fatia(&self, eixo: usize, alvo: f64, sinal: f64, so: Option<usize>) -> (f64, f64) {
        let tr = self.transversais(eixo, sinal);
        let mira: Vec<Transversal> = tr
            .iter()
            .copied()
            .filter(|x| so.is_none_or(|s| x.0 == s))
            .collect();
        let Some(m) = mira
            .iter()
            .copied()
            .min_by_key(|x| (q(((x.1 + x.2) / 2.0 - alvo).abs()), q(x.1), x.0))
        else {
            return (alvo, tol::PROFUNDIDADE_SEM_TRANSVERSAL_CORTE_PECA);
        };
        let (_, a1, a2, r) = m;
        let pos = a1 - r - tol::FOLGA_CORTE_PECA;
        let mut fim = a2 + r;
        let mut por: BTreeMap<usize, Vec<Transversal>> = BTreeMap::new();
        for x in &tr {
            por.entry(x.0).or_default().push(*x);
        }
        // Cada grupo com o maior vão até a próxima barra dele.
        let mut grupos: Vec<(f64, Vec<Transversal>)> =
            por.into_values().map(|xs| (f64::INFINITY, xs)).collect();
        if self.tipo == TipoDaPeca::Laje && eixo == 1 {
            // Malha com barras de comprimentos diferentes (contorno inclinado): cada barra é um
            // conjunto, e nenhum conjunto «contém» a posição. Vale também a camada (mesma cota), se
            // a próxima barra dela está perto: a faixa de negativos da borda oposta não conta.
            let vao = tol::VAO_CAMADA_CORTE_PECA;
            let mut camada: Vec<Transversal> = Vec::new();
            let mut anterior = f64::NEG_INFINITY;
            for (z, x) in self.por_cota(&tr, eixo) {
                if z - anterior > tol::QUANTUM_DIRECAO_CORTE_PECA {
                    grupos.push((vao, std::mem::take(&mut camada)));
                }
                camada.push(x);
                anterior = z;
            }
            grupos.push((vao, camada));
        }
        let faixa = tol::FAIXA_CORTE_PECA;
        for (vao, xs) in &grupos {
            let min1 = xs.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
            let max1 = xs.iter().map(|x| x.1).fold(f64::NEG_INFINITY, f64::max);
            if min1 - faixa <= a1 && max1 >= a1 - faixa {
                let prox = xs
                    .iter()
                    .filter(|x| x.1 >= a1 - faixa && x.1 - a1 <= *vao)
                    .min_by_key(|x| (q(x.1), q(x.2)));
                if let Some(prox) = prox {
                    fim = fim.max(prox.2 + prox.3);
                }
            }
        }
        (pos, fim - pos + tol::FOLGA_CORTE_PECA)
    }

    /// As barras `tr` de [`Self::transversais`] com a cota do trecho mais comprido, em ordem de cota.
    /// Barras com até 1 mm entre uma cota e a seguinte são da mesma camada; uma grade fixa não serve,
    /// porque Ø5 e Ø12,5 põem a cota em meio milímetro exato e o ruído partiria a camada em duas.
    fn por_cota(&self, tr: &[Transversal], eixo: usize) -> Vec<(f64, Transversal)> {
        let cotas = self
            .local
            .iter()
            .flatten()
            .filter(|b| e_transversal(b, eixo))
            .map(|b| trecho_mais_longo(b).map_or(0.0, |(a, c)| (comp(a, 2) + comp(c, 2)) / 2.0));
        let mut saida: Vec<_> = cotas.zip(tr.iter().copied()).collect();
        saida.sort_by(|a, b| a.0.total_cmp(&b.0));
        saida
    }

    /// Vista de muro ou parede com uma malha só: plano por DENTRO da parede, a `Ø/2` mais a folga da
    /// malha, olhando para ela. O lado de dentro é o das horizontais em relação às verticais. A vista
    /// inteira não serve: no muro ela passa na ponta da sapata e não corta a parede; na parede
    /// inclinada ela sai do concreto no meio da altura. Só valem as verticais que cruzam a cota `zq`,
    /// as mesmas que contam as faces: a espera da outra face e o U do topo não mudam o plano. `None`
    /// sem vertical ou sem horizontal.
    fn vista_de_uma_face(&self, zq: f64) -> Option<PlanoProposto> {
        let f = self.dmax / 2.0 + tol::FOLGA_CORTE_PECA;
        let zm = (self.lo(2) + self.hi(2)) / 2.0;
        let verticais: Vec<(Ponto3, Ponto3)> = self
            .local
            .iter()
            .flatten()
            .flat_map(|b| segs(b))
            .filter(|(a, c)| trecho_em_pe(*a, *c) && cruza(*a, *c, zq))
            .collect();
        let horizontais: Vec<Ponto3> = self
            .local
            .iter()
            .flatten()
            .filter(|b| menor_z(b) > zm && !em_pe(b))
            .flatten()
            .copied()
            .collect();
        let (a, c) = *verticais.first()?;
        if horizontais.is_empty() {
            return None;
        }
        let inclinacao = (comp(c, 1) - comp(a, 1)) / (comp(c, 2) - comp(a, 2));
        let soma: f64 = horizontais
            .iter()
            .map(|p| comp(*p, 1) - (comp(a, 1) + inclinacao * (comp(*p, 2) - comp(a, 2))))
            .sum();
        let dentro = soma / horizontais.len() as f64;
        if dentro.abs() < tol::FAIXA_CORTE_PECA {
            return None;
        }
        let ts = verticais
            .iter()
            .flat_map(|(a, c)| [comp(*a, 1), comp(*c, 1)])
            .chain(horizontais.iter().map(|p| comp(*p, 1)));
        Some(if dentro > 0.0 {
            let t = ts.fold(f64::NEG_INFINITY, f64::max) + f;
            self.longitudinal(t, -1.0, t - self.lo(1) + f)
        } else {
            let t = ts.fold(f64::INFINITY, f64::min) - f;
            self.longitudinal(t, 1.0, self.hi(1) - t + f)
        })
    }

    /// Cotas `z` (locais) do trecho mais comprido de cada barra, se ele é horizontal. Crescente.
    fn niveis(&self) -> Vec<f64> {
        let mut out = Vec::new();
        for b in self.local.iter().flatten() {
            if let Some((a, c)) = trecho_mais_longo(b)
                && horizontal(a, c)
            {
                out.push((comp(a, 2) + comp(c, 2)) / 2.0);
            }
        }
        out.sort_by(f64::total_cmp);
        out
    }

    /// `(topo da camada de baixo, fundo da camada de cima ou None)`; `(None, None)` sem nível.
    fn camada_de_baixo(&self) -> (Option<f64>, Option<f64>) {
        let z = self.niveis();
        let Some((&primeiro, resto)) = z.split_first() else {
            return (None, None);
        };
        let mut topo = primeiro;
        for &x in resto {
            if x - topo > CAMADA * self.dmax {
                return (Some(topo), Some(x));
            }
            topo = x;
        }
        (Some(topo), None)
    }

    /// Até três seções: a da ponta de menor coordenada, a do meio e a da ponta de maior coordenada
    /// (coordenada = `sinal * eixo`). Seção que mostra as mesmas `(pos, espaçamento)` de uma já
    /// aceita sai; a do meio é aceita antes, depois a 1ª e a 2ª. Se só uma sobra, sai como «seção».
    fn secoes<F: Fn(f64, f64) -> PlanoProposto>(
        &self,
        eixo: usize,
        sinal: f64,
        nomes: (&str, &str, &str),
        fazer: F,
        ultima_antes: bool,
    ) -> Result<Vec<(String, PlanoProposto)>, ErroCortesDaPeca> {
        let (va, vb) = (sinal * self.lo(eixo), sinal * self.hi(eixo));
        let (lo, hi) = if va <= vb { (va, vb) } else { (vb, va) };
        let l = hi - lo;
        let (n0, n1, n2) = nomes;
        let tr = self.transversais(eixo, sinal);
        let mut alvos: Vec<(&str, f64, Option<usize>)> = Vec::new();
        if let (Some(ci), Some(cf)) = (
            tr.iter().min_by_key(|x| (q(x.1), x.0)).map(|x| x.0),
            tr.iter()
                .max_by_key(|x| (q(x.2), -(x.0 as i64)))
                .map(|x| x.0),
        ) {
            alvos = vec![
                (n0, lo + PONTA * l, Some(ci)),
                (n2, hi - PONTA * l, Some(cf)),
            ];
        }
        if ultima_antes {
            alvos.reverse();
        }
        let mut ordem: Vec<(&str, f64, Option<usize>)> = vec![(n1, (lo + hi) / 2.0, None)];
        ordem.extend(alvos);
        let mut vistas: Vec<BTreeSet<(u32, Option<i64>)>> = Vec::new();
        let mut saida: Vec<(&str, PlanoProposto)> = Vec::new();
        for (nome, alvo, so) in ordem {
            let (pos, prof) = self.fatia(eixo, alvo, sinal, so);
            let pl = fazer(pos, prof);
            let ass = assinatura(&ve(&self.conj, &pl)?);
            if !ass.is_empty() && !vistas.contains(&ass) {
                vistas.push(ass);
                saida.push((nome, pl));
            }
        }
        if let [(_, pl)] = saida.as_slice() {
            return Ok(vec![("seção".to_owned(), pl.clone())]);
        }
        Ok([n0, n1, n2]
            .into_iter()
            .filter_map(|nome| {
                saida
                    .iter()
                    .find(|(m, _)| *m == nome)
                    .map(|(_, pl)| (nome.to_owned(), pl.clone()))
            })
            .collect())
    }

    /// Cortes propostos pelo tipo da peça, antes da filtragem por barra mostrada.
    fn cortes_propostos(&self) -> Result<Vec<(String, PlanoProposto)>, ErroCortesDaPeca> {
        let f = self.dmax / 2.0 + tol::FOLGA_CORTE_PECA;
        let mut out: Vec<(String, PlanoProposto)> = Vec::new();
        match self.tipo {
            TipoDaPeca::Pilar => {
                out.push(("elevação".into(), self.vista_inteira()));
                out.extend(self.secoes(
                    2,
                    -1.0,
                    ("seção topo", "seção meio", "seção base"),
                    |z, prof| self.planta(-z, prof),
                    true,
                )?);
            }
            TipoDaPeca::Viga => {
                out.push(("longitudinal".into(), self.vista_inteira()));
                out.extend(self.secoes(
                    0,
                    1.0,
                    ("seção início", "seção meio", "seção fim"),
                    |s, prof| self.transversal(s, prof),
                    false,
                )?);
            }
            TipoDaPeca::Laje => {
                let (topo, acima) = self.camada_de_baixo();
                match (topo, acima) {
                    (Some(topo), Some(acima)) => {
                        let meio = (topo + acima) / 2.0;
                        out.push((
                            "planta inferior".into(),
                            self.planta(meio, meio - self.lo(2) + f),
                        ));
                        out.push((
                            "planta superior".into(),
                            self.planta(self.hi(2) + f, self.hi(2) + f - meio),
                        ));
                    }
                    _ => out.push((
                        "planta".into(),
                        self.planta(self.hi(2) + f, self.hi(2) - self.lo(2) + 2.0 * f),
                    )),
                }
                let (pos, prof) = self.fatia(1, (self.lo(1) + self.hi(1)) / 2.0, 1.0, None);
                out.push(("seção".into(), self.longitudinal(pos, 1.0, prof)));
            }
            TipoDaPeca::Sapata => {
                let (topo, acima) = self.camada_de_baixo();
                let topo = topo.unwrap_or(self.hi(2));
                let zp = match acima {
                    None => topo + f,
                    Some(acima) => (topo + f).min((topo + acima) / 2.0),
                };
                out.push(("planta".into(), self.planta(zp, zp - self.lo(2) + f)));
                // Barra da malha: o trecho mais comprido é horizontal, na camada de baixo. A perna dela
                // (dobra na borda) é em pé, mas não é arranque.
                let da_malha = |b: &[Ponto3]| {
                    menor_z(b) <= zp && trecho_mais_longo(b).is_some_and(|(a, c)| horizontal(a, c))
                };
                let mut t: Vec<f64> = self
                    .local
                    .iter()
                    .flatten()
                    .filter(|b| !da_malha(b))
                    .flat_map(|b| segs(b))
                    .filter(|(a, c)| trecho_em_pe(*a, *c))
                    .flat_map(|(a, c)| [comp(a, 1), comp(c, 1)])
                    .collect();
                if t.is_empty() {
                    let (pos, prof) = self.fatia(1, (self.lo(1) + self.hi(1)) / 2.0, 1.0, None);
                    out.push(("seção".into(), self.longitudinal(pos, 1.0, prof)));
                } else {
                    t.extend(
                        self.local
                            .iter()
                            .flatten()
                            .filter(|b| menor_z(b) > zp && !em_pe(b))
                            .flat_map(|b| b.iter().map(|p| comp(*p, 1))),
                    );
                    let tmin = t.iter().copied().fold(f64::INFINITY, f64::min);
                    let tmax = t.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    let pos = tmin - f;
                    let mut fim = tmax + f;
                    // Pilar estreito entre duas barras da malha: a seção vai até a próxima barra de
                    // cada conjunto da malha, senão ele não aparece nela.
                    for (c, bs) in self.conj.iter().zip(&self.local) {
                        let proxima = bs
                            .iter()
                            .filter(|b| da_malha(b) && e_transversal(b, 1))
                            .map(|b| {
                                let (lo, hi) = caixa3(b.iter().copied());
                                (comp(lo, 1), comp(hi, 1))
                            })
                            .filter(|x| x.0 >= pos)
                            .min_by_key(|x| (q(x.0), q(x.1)));
                        if let Some((_, z)) = proxima {
                            fim = fim.max(z + c.diametro_m / 2.0 + tol::FOLGA_CORTE_PECA);
                        }
                    }
                    out.push(("seção".into(), self.longitudinal(pos, 1.0, fim - pos)));
                }
            }
            TipoDaPeca::Muro | TipoDaPeca::Parede => {
                let zq = self.lo(2) + FRACAO_ALTURA_MURO * (self.hi(2) - self.lo(2));
                let mut tz: Vec<f64> = Vec::new();
                for b in self.local.iter().flatten() {
                    for (a, c) in segs(b) {
                        let (za, zc) = (comp(a, 2), comp(c, 2));
                        if trecho_em_pe(a, c) && cruza(a, c, zq) {
                            tz.push(comp(a, 1) + (zq - za) / (zc - za) * (comp(c, 1) - comp(a, 1)));
                        }
                    }
                }
                let (ta, tb) = if tz.is_empty() {
                    (0.0, 0.0)
                } else {
                    (
                        tz.iter().copied().fold(f64::INFINITY, f64::min),
                        tz.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    )
                };
                if tb - ta > 2.0 * CAMADA * self.dmax {
                    let tm = (ta + tb) / 2.0;
                    let [nx, ny] = self.n;
                    out.push((
                        format!("elevação lado {}", lado(self.n)),
                        self.longitudinal(tm, 1.0, self.hi(1) - tm + f),
                    ));
                    out.push((
                        format!("elevação lado {}", lado([-nx, -ny])),
                        self.longitudinal(tm, -1.0, tm - self.lo(1) + f),
                    ));
                } else {
                    out.push((
                        "elevação".into(),
                        self.vista_de_uma_face(zq)
                            .unwrap_or_else(|| self.vista_inteira()),
                    ));
                }
                let (pos, prof) = self.fatia(0, (self.lo(0) + self.hi(0)) / 2.0, 1.0, None);
                out.push(("seção".into(), self.transversal(pos, prof)));
            }
        }
        Ok(out)
    }
}

/// Maior projeção horizontal de um trecho reto. Muro e parede: só trechos acima da meia altura.
/// Empate na grade de 1 mm: menor ângulo `|a|`, depois `a > 0`; ângulo canônico em `(-90°, 90°]`.
fn direcao(conj: &[ConjuntoBarras], tipo: TipoDaPeca) -> Ponto2 {
    let (zmin, zmax) = conj
        .iter()
        .flat_map(|c| c.barras.iter())
        .flatten()
        .map(|p| comp(*p, 2))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| {
            (a.min(z), b.max(z))
        });
    let muro = matches!(tipo, TipoDaPeca::Muro | TipoDaPeca::Parede);
    let zm = if muro {
        (zmin + zmax) / 2.0
    } else {
        f64::NEG_INFINITY
    };
    let mut melhor: Option<((i64, i64, i64), Ponto2, f64)> = None;
    for lim in [zm, f64::NEG_INFINITY] {
        for c in conj {
            for b in &c.barras {
                for (p, r) in segs(b) {
                    if comp(p, 2) < lim || comp(r, 2) < lim {
                        continue;
                    }
                    let (dx, dy) = (comp(r, 0) - comp(p, 0), comp(r, 1) - comp(p, 1));
                    let l = dx.hypot(dy);
                    if l < tol::COMPRIMENTO_MIN_DIRECAO_CORTE_PECA {
                        continue;
                    }
                    let mut a = dy.atan2(dx);
                    if a <= -FRAC_PI_2 + tol::PASSO_ANGULO_CORTE_PECA {
                        a += PI;
                    } else if a > FRAC_PI_2 + tol::PASSO_ANGULO_CORTE_PECA {
                        a -= PI;
                    }
                    let ch = (
                        -arredonda(l / tol::QUANTUM_DIRECAO_CORTE_PECA),
                        arredonda(a.abs() / tol::PASSO_ANGULO_CORTE_PECA),
                        if a > 0.0 { 0 } else { 1 },
                    );
                    if melhor.as_ref().is_none_or(|m| ch < m.0) {
                        melhor = Some((ch, [dx / l, dy / l], a));
                    }
                }
            }
        }
        if melhor.is_some() {
            break;
        }
    }
    let Some((_, [dx, dy], a)) = melhor else {
        return [1.0, 0.0];
    };
    let (dx, dy) = if dx * a.cos() + dy * a.sin() < 0.0 {
        (-dx, -dy)
    } else {
        (dx, dy)
    };
    if dy.abs() < tol::ANGULO {
        return [1.0, 0.0];
    }
    if dx.abs() < tol::ANGULO {
        return [0.0, 1.0];
    }
    [dx, dy]
}

/// Corte vertical ou de planta de um plano proposto, vista pelo corte de verdade: os conjuntos
/// visíveis (índice em `conj`), com o que cada um mostra.
fn ve(
    conj: &[ConjuntoBarras],
    plano: &PlanoProposto,
) -> Result<Vec<ConjuntoNoCorte>, ErroCortesDaPeca> {
    let pl = plano.plano().map_err(ErroCortesDaPeca::Corte)?;
    Ok(cortar(conj, &pl))
}

/// Assinatura de uma seção: os pares `(N, espaçamento)` que ela mostra, com o espaçamento na grade
/// de 0,001 cm (inteiro, não float).
fn assinatura(vistos: &[ConjuntoNoCorte]) -> BTreeSet<(u32, Option<i64>)> {
    vistos
        .iter()
        .map(|c| {
            (
                c.pos,
                c.espacamento_cm
                    .map(|e| arredonda(e / tol::QUANTUM_ESPACAMENTO_CM)),
            )
        })
        .collect()
}

/// Nome do lado de um vetor horizontal: o componente maior (empate: X); sinal dele.
fn lado(v: Ponto2) -> &'static str {
    let [x, y] = v;
    if x.abs() >= y.abs() - tol::EMPATE_LADO_CORTE_PECA {
        if x > 0.0 { "+X" } else { "-X" }
    } else if y > 0.0 {
        "+Y"
    } else {
        "-Y"
    }
}

/// Trecho de barra em pé: mais alto que `ALTURA_EM_PE` e que `FATOR_EM_PE` vezes a sua projeção.
fn trecho_em_pe(a: Ponto3, c: Ponto3) -> bool {
    let dz = (comp(c, 2) - comp(a, 2)).abs();
    let horizontal = (comp(c, 0) - comp(a, 0)).hypot(comp(c, 1) - comp(a, 1));
    dz > ALTURA_EM_PE && dz > FATOR_EM_PE * horizontal
}

/// O trecho passa pela cota `z`.
fn cruza(a: Ponto3, c: Ponto3, z: f64) -> bool {
    let (za, zc) = (comp(a, 2), comp(c, 2));
    za.min(zc) <= z && z <= za.max(zc)
}

/// Barra quase no plano perpendicular ao eixo: extensão nele de até a metade da maior extensão nos
/// outros dois.
fn e_transversal(b: &[Ponto3], eixo: usize) -> bool {
    let (lo, hi) = caixa3(b.iter().copied());
    let ext = sub3(hi, lo);
    let outros = (0..3)
        .filter(|k| *k != eixo)
        .map(|k| comp(ext, k))
        .fold(f64::NEG_INFINITY, f64::max);
    comp(ext, eixo) <= FRACAO_TRANSVERSAL * outros
}

/// Trecho mais comprido da barra (na grade de 1 µm; empate: o primeiro).
fn trecho_mais_longo(b: &[Ponto3]) -> Option<(Ponto3, Ponto3)> {
    segs(b)
        .enumerate()
        .max_by_key(|&(k, (a, c))| (q(norma3(sub3(c, a))), -(k as i64)))
        .map(|(_, t)| t)
}

/// Trecho horizontal: desnível de até 1% do comprimento.
fn horizontal(a: Ponto3, c: Ponto3) -> bool {
    let dz = (comp(c, 2) - comp(a, 2)).abs();
    dz <= tol::HORIZONTAL_CORTE_PECA * norma3(sub3(c, a))
}

fn em_pe(b: &[Ponto3]) -> bool {
    segs(b).any(|(a, c)| trecho_em_pe(a, c))
}

fn menor_z(b: &[Ponto3]) -> f64 {
    b.iter().map(|p| comp(*p, 2)).fold(f64::INFINITY, f64::min)
}

/// Pares de pontos consecutivos de uma barra.
fn segs(b: &[Ponto3]) -> impl Iterator<Item = (Ponto3, Ponto3)> + '_ {
    b.windows(2).filter_map(|w| match w {
        [a, c] => Some((*a, *c)),
        _ => None,
    })
}

/// Caixa (mínimo e máximo por eixo) de uma coleção de pontos. Vazia: infinitos.
fn caixa3(pontos: impl Iterator<Item = Ponto3>) -> (Ponto3, Ponto3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in pontos {
        for ((l, h), v) in lo.iter_mut().zip(hi.iter_mut()).zip(p) {
            *l = l.min(v);
            *h = h.max(v);
        }
    }
    (lo, hi)
}

fn comp(p: Ponto3, k: usize) -> f64 {
    let [x, y, z] = p;
    match k {
        0 => x,
        1 => y,
        _ => z,
    }
}

fn sub3(a: Ponto3, b: Ponto3) -> Ponto3 {
    let [ax, ay, az] = a;
    let [bx, by, bz] = b;
    [ax - bx, ay - by, az - bz]
}

fn norma3(a: Ponto3) -> f64 {
    let [x, y, z] = a;
    (x * x + y * y + z * z).sqrt()
}

/// Casa inteira de uma grandeza já dividida pela grade, arredondada para par (como o protótipo).
fn arredonda(x: f64) -> i64 {
    x.round_ties_even() as i64
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn lado_escolhe_o_componente_maior() {
        assert_eq!(lado([1.0, 0.5]), "+X");
        assert_eq!(lado([-1.0, 0.5]), "-X");
        assert_eq!(lado([0.2, -0.9]), "-Y");
        // Zero não é positivo: sai «-X», como o protótipo (`v[0] > 0`).
        assert_eq!(lado([0.0, 0.0]), "-X");
    }

    #[test]
    fn grade_do_espaco_e_o_arredondamento_de_q() {
        assert_eq!(q(1.0e-6), 1);
        assert_eq!(arredonda(0.5), 0);
        assert_eq!(arredonda(1.5), 2);
    }
    fn conj_de(pos: u32, barras: Vec<Vec<Ponto3>>) -> ConjuntoBarras {
        ConjuntoBarras {
            pos,
            diametro_m: 0.01,
            c_unt_cm: 100,
            espacamento_cm: None,
            barras,
        }
    }

    #[test]
    fn trecho_em_pe_tem_limiares_de_altura_e_de_inclinacao() {
        // 25 cm de altura num ponto só: em pé (passa de 20 cm).
        assert!(trecho_em_pe([0.0, 0.0, 0.0], [0.0, 0.0, 0.25]));
        // 19 cm: ainda não é em pé.
        assert!(!trecho_em_pe([0.0, 0.0, 0.0], [0.0, 0.0, 0.19]));
        // 30 cm de altura com 25 cm na horizontal: não chega ao dobro, não é em pé.
        assert!(!trecho_em_pe([0.0, 0.0, 0.0], [0.25, 0.0, 0.3]));
    }

    #[test]
    fn transversal_passa_de_metade_da_maior_extensao_dos_outros_eixos() {
        // Direção por uma barra de 2 m em x; a outra tem 0,6 m em s e 1,0 m em t: 0,6 passa da metade
        // de 1,0, então não é transversal ao eixo s.
        let longa = conj_de(1, vec![vec![[0.0, -1.0, 0.0], [2.0, -1.0, 0.0]]]);
        let inclinada = conj_de(2, vec![vec![[0.0, 0.0, 0.5], [0.6, 1.0, 0.5]]]);
        let p = Peca::new(TipoDaPeca::Viga, vec![longa, inclinada]);
        assert!(p.transversais(0, 1.0).is_empty());
    }

    #[test]
    fn muro_mede_as_barras_em_pe_a_tres_quartos_da_altura() {
        // Malha horizontal a 0,9 m (define a direção) e duas barras em pé que se afastam em t. Na cota
        // de 3/4 da altura, a segunda está em t = 4,3 m (a 1/2 seria 4,2). Meio entre 0 e 4,3: 2,15 m.
        let horizontal = conj_de(1, vec![vec![[0.0, 0.0, 0.9], [2.0, 0.0, 0.9]]]);
        let em_pe = conj_de(
            2,
            vec![
                vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
                vec![[0.0, 4.0, 0.0], [0.0, 4.4, 1.0]],
            ],
        );
        let cortes = cortes_da_peca(TipoDaPeca::Muro, &[horizontal, em_pe]).expect("muro");
        let elevacoes: Vec<&CorteProposto> = cortes
            .iter()
            .filter(|c| c.papel.starts_with("elevação lado"))
            .collect();
        assert_eq!(elevacoes.len(), 2);
        for c in elevacoes {
            match &c.plano {
                PlanoProposto::Vertical { a, .. } => {
                    assert!((a[1] - 2.15).abs() < 1e-9, "t do plano: {}", a[1]);
                }
                PlanoProposto::Planta { .. } => panic!("elevação não pode ser planta"),
            }
        }
    }
    #[test]
    fn corte_que_nao_mostra_nada_nao_sai() {
        // Muro com duas barras horizontais, em cotas e posições de x diferentes. A seção do meio cai
        // num trecho sem barra e não sai (o protótipo também a tira): fica só a elevação.
        let c = conj_de(
            1,
            vec![
                vec![[0.0, 0.0, 1.0], [1.0, 0.0, 1.0]],
                vec![[3.0, 0.0, 0.0], [4.0, 0.0, 0.0]],
            ],
        );
        let cortes = cortes_da_peca(TipoDaPeca::Muro, &[c]).expect("muro");
        let papeis: Vec<&str> = cortes.iter().map(|c| c.papel.as_str()).collect();
        assert_eq!(papeis, ["elevação"]);
    }

    #[test]
    fn direcao_com_dois_trechos_do_mesmo_tamanho_segue_o_angulo_canonico() {
        // Dois trechos de 1 m, a -100° e a 100°. Canônicos (em (-90°, 90°]) viram 80° e -80°: empatam no
        // |ângulo| e o de sinal positivo (80°) vence. A direção sai com dy > 0.
        let a = (-100.0_f64).to_radians();
        let b = 100.0_f64.to_radians();
        let t1 = conj_de(1, vec![vec![[0.0, 0.0, 0.0], [a.cos(), a.sin(), 0.0]]]);
        let t2 = conj_de(2, vec![vec![[0.0, 0.0, 0.0], [b.cos(), b.sin(), 0.0]]]);
        let d = direcao(&[t1, t2], TipoDaPeca::Viga);
        assert!(d[1] > 0.9, "direção {d:?}");
    }

    #[test]
    fn profundidade_da_fatia_vai_ate_o_fim_mais_longe_do_mesmo_conjunto() {
        // Direção por uma barra de 4 m em x. Duas barras transversais no mesmo conjunto: uma de s = 2,0
        // a 2,2 m (a que a fatia escolhe, pelo meio em 2,1) e outra de s = 2,0 só. A fatia vai até 2,2 m:
        // posição 1,99 m e profundidade 0,22 m (com 2,0 m fechava em 0,02 m).
        let longa = vec![[-1.0, -5.0, 0.0], [3.0, -5.0, 0.0]];
        let x = vec![[1.0, -4.0, 0.0], [1.2, -3.0, 0.0]];
        let y = vec![[1.0, -4.0, 0.0], [1.0, -3.0, 0.0]];
        let p = Peca::new(TipoDaPeca::Viga, vec![conj_de(1, vec![longa, x, y])]);
        let (pos, prof) = p.fatia(0, 2.1, 1.0, None);
        assert!((pos - 1.99).abs() < 1e-9, "posição {pos}");
        assert!((prof - 0.22).abs() < 1e-9, "profundidade {prof}");
    }
    #[test]
    fn fatia_com_conjunto_escolhido_so_mira_nele() {
        // Direção por uma barra de 4 m em x. O conjunto 0 tem uma barra transversal em s = 2,0 m (a mais
        // perto do alvo, 2,0); o conjunto 1, em s = 3,0 m. Escolhido o 1, a fatia mira o 1: posição 2,99 m.
        let c0 = conj_de(
            1,
            vec![
                vec![[0.0, -5.0, 0.0], [4.0, -5.0, 0.0]],
                vec![[2.0, -4.0, 0.0], [2.0, -3.0, 0.0]],
            ],
        );
        let c1 = conj_de(2, vec![vec![[3.0, -4.0, 0.0], [3.0, -3.0, 0.0]]]);
        let p = Peca::new(TipoDaPeca::Viga, vec![c0, c1]);
        let (pos, _) = p.fatia(0, 2.0, 1.0, Some(1));
        assert!((pos - 2.99).abs() < 1e-9, "posição {pos}");
    }

    #[test]
    fn muro_com_duas_faces_separadas_por_mais_de_tres_diametros() {
        // Malha horizontal define a direção; duas barras em pé em t = 0 e t = 0,04 m. A distância, 4 cm,
        // passa de 2 camadas (2 x 1,5 x 1 cm = 3 cm): duas elevações. Com 4 camadas (6 cm), seria uma.
        let horizontal = conj_de(1, vec![vec![[0.0, 0.0, 0.9], [2.0, 0.0, 0.9]]]);
        let em_pe = conj_de(
            2,
            vec![
                vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
                vec![[0.0, 0.04, 0.0], [0.0, 0.04, 1.0]],
            ],
        );
        let cortes = cortes_da_peca(TipoDaPeca::Muro, &[horizontal, em_pe]).expect("muro");
        let elevacoes = cortes
            .iter()
            .filter(|c| c.papel.starts_with("elevação lado"))
            .count();
        assert_eq!(elevacoes, 2);
    }

    fn visto(indice: usize, pos: u32, espacamento_cm: Option<f64>) -> ConjuntoNoCorte {
        ConjuntoNoCorte {
            indice,
            pos,
            diametro_m: 0.01,
            c_unt_cm: 100,
            espacamento_cm,
            cortados: Vec::new(),
            cortados_barra: Vec::new(),
            cortados_ordem: Vec::new(),
            linhas: Vec::new(),
            linhas_cortadas: Vec::new(),
            topos: Vec::new(),
            visiveis: 1,
            em_vista: 1,
        }
    }

    #[test]
    fn assinatura_compara_o_espacamento_na_grade_de_milesimo_de_cm() {
        // Mesmo espaçamento até 0,001 cm é a mesma seção; 10,0 e 10,4 cm são seções diferentes.
        let a = assinatura(&[visto(0, 1, Some(10.0))]);
        let b = assinatura(&[visto(0, 1, Some(10.0 + 1e-6))]);
        let c = assinatura(&[visto(0, 1, Some(10.4))]);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
    #[test]
    fn fatia_sem_barra_transversal_vai_ao_alvo_com_5_cm() {
        // Só uma barra longa em x: nenhuma é transversal a s, então a fatia fica no alvo, com 5 cm.
        let p = Peca::new(
            TipoDaPeca::Viga,
            vec![conj_de(1, vec![vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0]]])],
        );
        let (pos, prof) = p.fatia(0, 1.0, 1.0, None);
        assert!((pos - 1.0).abs() < 1e-9, "posição {pos}");
        assert!((prof - 0.05).abs() < 1e-9, "profundidade {prof}");
    }
}

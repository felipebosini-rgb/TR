//! Corpo 3D por zona da ensecadeira: liga as seções do corredor em malhas fechadas.
//!
//! Por material, cada seção traz os seus polígonos: limpos, canônicos e ordenados pelo `a` do
//! centroide. Um intervalo entre duas estacas consecutivas liga o par `p` quando as duas estacas
//! têm o mesmo número de polígonos, o par casa ([`casam`]) e a fatia ligada passa na conferência
//! de volume e de forma ([`fatia_valida`]). Uma cadeia de pares ligados vira um corpo
//! [`TipoCorpo::Ligado`] (loft entre as seções, tampas só nas pontas). Polígono que não liga para
//! trás e/ou para a frente, com vizinha que tem o material, vira um corpo [`TipoCorpo::Bloco`]:
//! o prisma do polígono da estaca até o meio do intervalo, num corpo só, dobrando no quadro da
//! estaca.
//!
//! Segue o protótipo do diretor (`ensecadeira-3d/prototipo/loft2.py`, versão 2). Coordenadas
//! LOCAIS do terreno: ponto do eixo mais `a · direita(azimute)`, cota `z`. Nada em UTM.
//!
//! Notas sobre arco: o ponto do quadro do meio é a média linear dos pontos das duas estacas. Em
//! arco, ele desvia do eixo verdadeiro pela flecha `R (1 − cos(θ/2))`, com `θ` o ângulo do
//! intervalo (`passo / R`): 0,0156 m com passo de 5 m e R = 200 m; 0,2499 m com passo de 20 m.
//! O azimute do quadro do meio é a média angular (cruza o norte sem inverter o quadro).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use civil_base::{Ponto2, Ponto3, tol};

use crate::corredor_ensecadeira::CorredorEnsecadeira;
use crate::ensecadeira::PoligonosMaterial;

/// Tolerância relativa da forma (protótipo: `TOL_FORMA = 0,6`).
const TOL_FORMA: f64 = 0.6;
/// Razão máxima entre áreas de dois polígonos que casam: `1 / (1 - 0,6) = 2,5`.
const RAZAO_AREA_MAX: f64 = 1.0 / (1.0 - TOL_FORMA);
/// Distância máxima entre centroides, como fração da maior largura em `a`.
const FRACAO_LARGURA: f64 = 0.5;
/// Escala do arredondamento de `z` no vértice canônico (casas decimais de 1e-9 m).
const ESCALA_Z: f64 = 1e9;
/// Limite de iterações da triangulação por orelhas (protótipo: sem limite; guarda de segurança).
const LIMITE_ORELHAS: usize = 10_000;
/// Margem relativa da conferência de volume da fatia ligada (protótipo: `MARGEM = 0,01`).
const MARGEM_VOLUME: f64 = 0.01;
/// Tolerância de toque entre segmentos, em `|cr|` (m²) e na folga da caixa (m). Protótipo:
/// `TOL_TOQUE = 1e-12`; é `tol::AREA²` (revisão 2, I1): `tol::AREA` sozinho aceita 3 mm de
/// afastamento num segmento de 0,3 mm.
const TOL_TOQUE: f64 = tol::AREA * tol::AREA;

/// Motivo de falha de um polígono ou de um corpo (vira aviso, sem o rótulo da estaca).
type Falha = &'static str;

const MOTIVO_SEM_ORELHA: &str = "sem orelha";
const MOTIVO_DEGENERADO: &str = "polígono degenerado";
const MOTIVO_INTERNO: &str = "índice fora do polígono";
const MOTIVO_SEM_FAIXA: &str = "faixa sem dois anéis";
const MOTIVO_COSTURA: &str = "costura sem par de anéis";

/// Malha fechada: vértices em coordenadas locais do terreno e triângulos orientados para fora.
#[derive(Debug, Clone, Default)]
pub struct MalhaFechada {
    /// Vértices `(x, y, z)` locais do terreno, em m.
    pub vertices: Vec<Ponto3>,
    /// Triângulos como índices em `vertices`.
    pub triangulos: Vec<[usize; 3]>,
}

/// Tipo do corpo de uma zona.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoCorpo {
    /// Loft entre seções que casam (trecho contínuo de intervalos ligados).
    Ligado,
    /// Prisma ou meia fatia onde a zona muda demais (recuo a bloco).
    Bloco,
}

/// Corpo 3D de uma zona (um material) entre duas estacas.
#[derive(Debug, Clone)]
pub struct CorpoZona {
    /// Nome do material.
    pub material: String,
    /// Loft ou bloco.
    pub tipo: TipoCorpo,
    /// Estaca inicial do corpo, em m.
    pub estaca_inicial: f64,
    /// Estaca final do corpo, em m.
    pub estaca_final: f64,
    /// Malha fechada do corpo.
    pub malha: MalhaFechada,
}

/// Corpos de um corredor, com os avisos do que não entrou.
#[derive(Debug, Clone, Default)]
pub struct CorposEnsecadeira {
    /// Corpos gerados, por material e por trecho.
    pub corpos: Vec<CorpoZona>,
    /// Avisos: polígono horário ignorado, e corpo não gerado (com a estaca e o motivo).
    pub avisos: Vec<String>,
}

/// Curva fechada de um material: intervalo entre duas seções em que o raio do eixo não é maior
/// que a meia largura da zona, de modo que o corpo pode se atravessar. Cada item é um intervalo
/// e um material; não há fusão de intervalos no motor.
#[derive(Debug, Clone)]
pub struct CurvaFechada {
    /// Nome do material.
    pub material: String,
    /// Estaca da seção inicial do intervalo, em m.
    pub estaca_inicial: f64,
    /// Estaca da seção final do intervalo, em m.
    pub estaca_final: f64,
    /// Raio do eixo no intervalo (`distância entre os pontos do eixo / ângulo`), em m.
    pub raio: f64,
    /// Maior `|a|` dos vértices do material nas duas seções, em m.
    pub meia_largura: f64,
}

/// Seção reduzida ao necessário para montar os corpos.
#[derive(Debug, Clone)]
pub(crate) struct Fatia {
    /// Estaca da seção, em m.
    pub(crate) estaca: f64,
    /// Ponto do eixo em coordenada local do terreno.
    pub(crate) ponto: Ponto2,
    /// Azimute do eixo, em rad, a partir do norte, sentido horário.
    pub(crate) azimute: f64,
    /// Polígonos dos materiais da seção (vazio se a seção é vazia).
    pub(crate) poligonos: Vec<PoligonosMaterial>,
}

/// Quadro de uma seção: estaca, ponto do eixo e azimute.
#[derive(Debug, Clone, Copy)]
struct Quadro {
    s: f64,
    p: Ponto2,
    az: f64,
}

/// Seção de um material numa estaca: quadro e polígonos limpos, canônicos e ordenados.
struct Estacao {
    quadro: Quadro,
    polis: Vec<Vec<Ponto2>>,
}

/// Anel já montado: quadro, índices dos vértices na malha e polígono canônico.
struct Anel {
    quadro: Quadro,
    ids: Vec<usize>,
    poli: Vec<Ponto2>,
}

/// Ponta de uma faixa lateral: vértice do anel de `a` ou de `b`.
#[derive(Debug, Clone, Copy)]
enum Ponta {
    A(usize),
    B(usize),
}

impl Quadro {
    fn de(f: &Fatia) -> Quadro {
        Quadro {
            s: f.estaca,
            p: f.ponto,
            az: f.azimute,
        }
    }

    /// Quadro do meio do intervalo: ponto e estaca por média linear; azimute por média angular
    /// (pelo menor giro de `self` até `outro`), em `[0, 2π)`.
    fn meio(self, outro: Quadro) -> Quadro {
        let giro = (outro.az - self.az + PI).rem_euclid(TAU) - PI;
        Quadro {
            s: (self.s + outro.s) / 2.0,
            p: Ponto2::novo((self.p.x + outro.p.x) / 2.0, (self.p.y + outro.p.y) / 2.0),
            az: (self.az + giro / 2.0).rem_euclid(TAU),
        }
    }

    /// Ponto 3D de `(a, z)` na seção: `ponto + a · direita(azimute)`, cota `z`.
    fn ponto3(self, v: Ponto2) -> Ponto3 {
        let (cos, sin) = (self.az.cos(), self.az.sin());
        Ponto3::novo(self.p.x + v.x * cos, self.p.y - v.x * sin, v.y)
    }
}

/// Corpos 3D de cada zona (material) do corredor de ensecadeira.
///
/// Não devolve erro: o que não sai vai para [`CorposEnsecadeira::avisos`]. Seção vazia conta
/// como zona ausente. Estacas a até `tol::COMPRIMENTO` da anterior são ignoradas. Polígono com
/// vértice repetido seguido (até `tol::COMPRIMENTO`) ou com fecho repetido perde o repetido;
/// polígono com menos de 3 vértices ou área não maior que `tol::AREA` é ignorado, e o horário
/// também vira aviso. Falha ao montar um corpo tira só aquele corpo, com aviso. O volume
/// oficial é o do motor de volume, não o desta malha.
pub fn corpos_por_zona(corredor: &CorredorEnsecadeira) -> CorposEnsecadeira {
    corpos_por_zona_limitado(corredor, usize::MAX)
}

/// Igual a [`corpos_por_zona`], mas cada corpo `Ligado` é partido em segmentos que cabem em
/// `max_vertices` vértices (regra de partição da cadeia de anéis, ver `segmentos`). Segmento
/// que não sai vira aviso e só ele cai. Corpo `Bloco` nunca é partido. Com `usize::MAX`, o
/// resultado é o de [`corpos_por_zona`].
pub fn corpos_por_zona_limitado(
    corredor: &CorredorEnsecadeira,
    max_vertices: usize,
) -> CorposEnsecadeira {
    corpos_de_fatias_limitado(&fatias_do_corredor(corredor), max_vertices)
}

/// Curvas fechadas do corredor: intervalos entre duas seções válidas consecutivas em que o raio
/// do eixo é menor ou igual à meia largura do material (ver [`CurvaFechada`]). Reta, ou curva
/// de raio maior que a zona, não entra.
pub fn curvas_fechadas(corredor: &CorredorEnsecadeira) -> Vec<CurvaFechada> {
    curvas_de_fatias(&fatias_do_corredor(corredor))
}

/// Seções do corredor reduzidas ao necessário para montar os corpos e as curvas.
fn fatias_do_corredor(corredor: &CorredorEnsecadeira) -> Vec<Fatia> {
    corredor
        .secoes()
        .iter()
        .map(|s| Fatia {
            estaca: s.estaca.metros(),
            ponto: s.ponto,
            azimute: s.azimute,
            poligonos: if s.secao.vazia() {
                Vec::new()
            } else {
                s.secao.poligonos().to_vec()
            },
        })
        .collect()
}

/// Indica se a malha é fechada: cada aresta orientada aparece 1 vez, e a oposta também 1 vez.
///
/// Malha sem triângulos não é fechada, e face repetida (aresta orientada 2 vezes) também não.
pub fn malha_fechada(m: &MalhaFechada) -> bool {
    let mut arestas: HashMap<(usize, usize), usize> = HashMap::new();
    for &[a, b, c] in &m.triangulos {
        for aresta in [(a, b), (b, c), (c, a)] {
            *arestas.entry(aresta).or_insert(0) += 1;
        }
    }
    !arestas.is_empty()
        && arestas
            .iter()
            .all(|(&(u, v), &q)| q == 1 && arestas.get(&(v, u)) == Some(&1))
}

/// Volume da malha pela divergência, com sinal (positivo se os triângulos apontam para fora).
///
/// As coordenadas são centradas no 1º vértice antes da conta, para não perder precisão em
/// coordenadas grandes (UTM).
pub fn volume_malha(m: &MalhaFechada) -> f64 {
    let Some(&o) = m.vertices.first() else {
        return 0.0;
    };
    let rel = |v: Ponto3| (v.x - o.x, v.y - o.y, v.z - o.z);
    m.triangulos
        .iter()
        .filter_map(|&[a, b, c]| {
            Some((
                rel(*m.vertices.get(a)?),
                rel(*m.vertices.get(b)?),
                rel(*m.vertices.get(c)?),
            ))
        })
        .map(|((px, py, pz), (qx, qy, qz), (rx, ry, rz))| {
            px * (qy * rz - ry * qz) - qx * (py * rz - ry * pz) + rx * (py * qz - qy * pz)
        })
        .sum::<f64>()
        / 6.0
}

/// Montagem sem limite, sobre seções já reduzidas: é o caso `usize::MAX` de
/// [`corpos_de_fatias_limitado`], usado pelos testes do próprio módulo.
#[cfg(test)]
pub(crate) fn corpos_de_fatias(fatias: &[Fatia]) -> CorposEnsecadeira {
    corpos_de_fatias_limitado(fatias, usize::MAX)
}

/// Núcleo da montagem com limite de vértices por corpo `Ligado` (ver [`corpos_por_zona_limitado`]).
pub(crate) fn corpos_de_fatias_limitado(
    fatias: &[Fatia],
    max_vertices: usize,
) -> CorposEnsecadeira {
    let validas = validas(fatias);

    let mut materiais: Vec<String> = Vec::new();
    for f in &validas {
        for pm in &f.poligonos {
            if !materiais.contains(&pm.material) {
                materiais.push(pm.material.clone());
            }
        }
    }

    let mut corpos = Vec::new();
    let mut avisos = Vec::new();
    for material in &materiais {
        let est: Vec<Estacao> = validas
            .iter()
            .map(|f| estacao(f, material, &mut avisos))
            .collect();
        let (c, a) = corpos_do_material(material, &est, max_vertices);
        corpos.extend(c);
        avisos.extend(a);
    }
    CorposEnsecadeira { corpos, avisos }
}

/// Seções válidas: a estaca que está a até `tol::COMPRIMENTO` da anterior é ignorada.
fn validas(fatias: &[Fatia]) -> Vec<&Fatia> {
    let mut validas: Vec<&Fatia> = Vec::new();
    for f in fatias {
        let nova = validas
            .last()
            .is_none_or(|u| f.estaca - u.estaca > tol::COMPRIMENTO);
        if nova {
            validas.push(f);
        }
    }
    validas
}

/// Núcleo das curvas fechadas, sobre seções já reduzidas (ver [`curvas_fechadas`]).
///
/// Para cada par de seções válidas consecutivas e cada material presente nas duas, o giro do
/// eixo `delta` é o valor absoluto da diferença dos azimutes em `(−π, π]`; se `delta > 1e-9`, o
/// raio é a distância entre os pontos do eixo dividida por `delta`. Entra o item se
/// `raio <= meia_largura`.
pub(crate) fn curvas_de_fatias(fatias: &[Fatia]) -> Vec<CurvaFechada> {
    let validas = validas(fatias);
    let mut saida = Vec::new();
    for par in validas.windows(2) {
        let [a, b] = par else {
            continue;
        };
        let delta = ((b.azimute - a.azimute + PI).rem_euclid(TAU) - PI).abs();
        if delta <= tol::ANGULO {
            continue;
        }
        let raio = a.ponto.distancia(b.ponto) / delta;
        let mut nomes: Vec<&str> = Vec::new();
        for pm in &a.poligonos {
            if !nomes.contains(&pm.material.as_str()) {
                nomes.push(pm.material.as_str());
            }
        }
        for nome in nomes {
            let polis_a = poligonos_do_material(&a.poligonos, nome);
            let polis_b = poligonos_do_material(&b.poligonos, nome);
            if polis_a.is_empty() || polis_b.is_empty() {
                continue;
            }
            let meia_largura = polis_a
                .iter()
                .chain(polis_b.iter())
                .flat_map(|p| p.iter())
                .map(|v| v.x.abs())
                .fold(0.0_f64, f64::max);
            if raio <= meia_largura {
                saida.push(CurvaFechada {
                    material: nome.to_string(),
                    estaca_inicial: a.estaca,
                    estaca_final: b.estaca,
                    raio,
                    meia_largura,
                });
            }
        }
    }
    saida
}

/// Polígonos de um material numa seção (todos os `PoligonosMaterial` com esse nome).
fn poligonos_do_material<'a>(
    poligonos: &'a [PoligonosMaterial],
    nome: &str,
) -> Vec<&'a Vec<Ponto2>> {
    poligonos
        .iter()
        .filter(|pm| pm.material == nome)
        .flat_map(|pm| pm.poligonos.iter())
        .collect()
}

/// Seção de um material: polígonos limpos (com avisos), canônicos e ordenados pelo `a` do
/// centroide.
fn estacao(f: &Fatia, material: &str, avisos: &mut Vec<String>) -> Estacao {
    let rotulo = format!("{material} estaca {:.3}", f.estaca);
    let mut polis: Vec<Vec<Ponto2>> = Vec::new();
    for pm in f.poligonos.iter().filter(|pm| pm.material == material) {
        for p in &pm.poligonos {
            if let Some(q) = limpar(p, avisos, &rotulo) {
                polis.push(canonico(&q));
            }
        }
    }
    polis.sort_by(|u, v| centroide(u).x.total_cmp(&centroide(v).x));
    Estacao {
        quadro: Quadro::de(f),
        polis,
    }
}

/// Limpeza (V1): tira vértice repetido seguido e o fecho repetido. Menos de 3 vértices, ou área
/// não maior que `tol::AREA`, dá `None`; área horária (menor que `-tol::AREA`) dá aviso.
fn limpar(p: &[Ponto2], avisos: &mut Vec<String>, rotulo: &str) -> Option<Vec<Ponto2>> {
    let mut q: Vec<Ponto2> = Vec::new();
    for &v in p {
        if q.last().is_none_or(|u| u.distancia(v) > tol::COMPRIMENTO) {
            q.push(v);
        }
    }
    while q.len() > 1
        && q.first()
            .zip(q.last())
            .is_some_and(|(a, b)| a.distancia(*b) <= tol::COMPRIMENTO)
    {
        q.pop();
    }
    if q.len() < 3 {
        return None;
    }
    let a = area(&q);
    if a <= tol::AREA {
        if a < -tol::AREA {
            avisos.push(format!("{rotulo}: polígono horário ignorado"));
        }
        return None;
    }
    Some(q)
}

/// Corpos de um material: intervalos ligados viram lofts; o resto, meias fatias e blocos. Cada
/// corpo que falha vira aviso e só ele cai.
fn corpos_do_material(
    material: &str,
    est: &[Estacao],
    max_vertices: usize,
) -> (Vec<CorpoZona>, Vec<String>) {
    let liga = ligacoes(est);
    let mut corpos = Vec::new();
    let mut avisos = Vec::new();
    for (k, e) in est.iter().enumerate() {
        let rotulo = format!("{material} estaca {:.3}", e.quadro.s);
        for (p, poli) in e.polis.iter().enumerate() {
            let atras_liga = k > 0 && ligado(&liga, k - 1, p);
            let frente_liga = ligado(&liga, k, p);
            if !atras_liga && frente_liga {
                for resultado in corpo_ligado(material, est, &liga, k, p, max_vertices) {
                    match resultado {
                        Ok(c) => corpos.push(c),
                        Err(m) => avisos.push(format!("{rotulo}: corpo não gerado ({m})")),
                    }
                }
            }
            let anterior = if !atras_liga && k > 0 {
                est.get(k - 1).filter(|v| !v.polis.is_empty())
            } else {
                None
            };
            let posterior = if !frente_liga {
                est.get(k + 1).filter(|v| !v.polis.is_empty())
            } else {
                None
            };
            if anterior.is_some() || posterior.is_some() {
                let mut qs: Vec<Quadro> = Vec::new();
                if let Some(a) = anterior {
                    qs.push(a.quadro.meio(e.quadro));
                }
                qs.push(e.quadro);
                if let Some(b) = posterior {
                    qs.push(e.quadro.meio(b.quadro));
                }
                let aneis: Vec<(Quadro, &[Ponto2])> =
                    qs.into_iter().map(|q| (q, poli.as_slice())).collect();
                match montar(material, TipoCorpo::Bloco, &aneis) {
                    Ok(c) => corpos.push(c),
                    Err(m) => avisos.push(format!("{rotulo}: corpo não gerado ({m})")),
                }
            }
        }
    }
    (corpos, avisos)
}

/// Quais pares ligam: `liga[k][p]` é o par `p` entre as estacas `k` e `k+1`. Só liga com o
/// mesmo número de polígonos nas duas estacas.
fn ligacoes(est: &[Estacao]) -> Vec<Vec<bool>> {
    est.iter()
        .enumerate()
        .map(|(k, e)| match est.get(k + 1) {
            Some(f) if f.polis.len() == e.polis.len() => e
                .polis
                .iter()
                .zip(&f.polis)
                .map(|(a, b)| casam(a, b) && fatia_valida(e.quadro, f.quadro, a, b))
                .collect(),
            _ => vec![false; e.polis.len()],
        })
        .collect()
}

/// Indica se o par `p` liga entre as estacas `k` e `k+1`.
fn ligado(liga: &[Vec<bool>], k: usize, p: usize) -> bool {
    liga.get(k).and_then(|v| v.get(p)).copied().unwrap_or(false)
}

/// Lofts de um trecho contínuo de pares ligados, a partir da estaca `k` do polígono `p`. O trecho
/// é partido em segmentos (ver [`segmentos`]); cada segmento vira um corpo ou um erro, e só o
/// segmento que falha cai.
fn corpo_ligado(
    material: &str,
    est: &[Estacao],
    liga: &[Vec<bool>],
    k: usize,
    p: usize,
    max_vertices: usize,
) -> Vec<Result<CorpoZona, Falha>> {
    let mut fim = k;
    while ligado(liga, fim, p) {
        fim += 1;
    }
    let Some(trecho) = est.get(k..=fim) else {
        return vec![Err(MOTIVO_INTERNO)];
    };
    let mut aneis: Vec<(Quadro, &[Ponto2])> = Vec::new();
    for e in trecho {
        let Some(poli) = e.polis.get(p) else {
            return vec![Err(MOTIVO_INTERNO)];
        };
        aneis.push((e.quadro, poli.as_slice()));
    }
    let custos: Vec<usize> = aneis.iter().map(|(_, poli)| poli.len()).collect();
    segmentos(&custos, max_vertices)
        .into_iter()
        .map(|(i, j)| match aneis.get(i..=j) {
            Some(seg) => montar(material, TipoCorpo::Ligado, seg),
            None => Err(MOTIVO_INTERNO),
        })
        .collect()
}

/// Cortes guloso de uma cadeia de anéis (regra 1.2). Cada segmento `(i, j)` vai do anel `i` ao
/// anel `j`, e o último anel de um segmento é o primeiro do seguinte. `custos[r]` é o nº de
/// vértices do anel `r`. Começa em `i` e sempre aceita o 2º anel, mesmo que não caiba; estende
/// enquanto o segmento com o anel seguinte couber ([`cabe`]). Com `max_vertices = usize::MAX`
/// sai um segmento só, de ponta a ponta.
fn segmentos(custos: &[usize], max_vertices: usize) -> Vec<(usize, usize)> {
    let n = custos.len();
    let mut cortes = Vec::new();
    let mut ini = 0;
    while ini + 1 < n {
        let mut fim = ini + 1;
        while fim + 1 < n && cabe(custos, ini, fim + 1, max_vertices) {
            fim += 1;
        }
        cortes.push((ini, fim));
        ini = fim;
    }
    cortes
}

/// Um segmento `i..=j` cabe se `Σ custo(i..=j) + custo(i) + custo(j) <= max_vertices`. As duas
/// parcelas finais reservam os vértices extras das tampas (no máximo `custo − 2` por tampa).
/// Soma saturada, para não estourar com `usize::MAX`.
fn cabe(custos: &[usize], i: usize, j: usize, max_vertices: usize) -> bool {
    let (Some(trecho), Some(&ci), Some(&cj)) = (custos.get(i..=j), custos.get(i), custos.get(j))
    else {
        return false;
    };
    let soma = trecho
        .iter()
        .fold(0usize, |acumulado, &c| acumulado.saturating_add(c));
    soma.saturating_add(ci).saturating_add(cj) <= max_vertices
}

/// Corpo de anéis em sequência: tampa na primeira, faixas entre anéis consecutivos, tampa na
/// última. Orientado pelo sinal do volume.
fn montar(
    material: &str,
    tipo: TipoCorpo,
    aneis: &[(Quadro, &[Ponto2])],
) -> Result<CorpoZona, Falha> {
    if aneis.len() < 2 {
        return Err(MOTIVO_SEM_FAIXA);
    }
    let (Some(primeiro), Some(ultimo)) = (aneis.first(), aneis.last()) else {
        return Err(MOTIVO_SEM_FAIXA);
    };
    let mut m = MalhaFechada::default();
    let mut anterior: Option<Anel> = None;
    for &(q, poli) in aneis {
        let atual = anel(&mut m, q, poli);
        match anterior.take() {
            None => tampa(&mut m, &atual, true)?,
            Some(ant) => faixa(&mut m, &ant, &atual)?,
        }
        anterior = Some(atual);
    }
    let ult = anterior.ok_or(MOTIVO_SEM_FAIXA)?;
    tampa(&mut m, &ult, false)?;
    orientar(&mut m);
    Ok(CorpoZona {
        material: material.to_string(),
        tipo,
        estaca_inicial: primeiro.0.s,
        estaca_final: ultimo.0.s,
        malha: m,
    })
}

/// Coloca o polígono (já canônico) na seção do quadro e devolve o anel.
fn anel(m: &mut MalhaFechada, q: Quadro, poli: &[Ponto2]) -> Anel {
    let ids: Vec<usize> = poli
        .iter()
        .map(|&v| {
            m.vertices.push(q.ponto3(v));
            m.vertices.len() - 1
        })
        .collect();
    Anel {
        quadro: q,
        ids,
        poli: poli.to_vec(),
    }
}

/// Faixa lateral entre dois anéis, pela costura de menor diagonal em `(a, z)` (ver [`costurar_az`]).
fn faixa(m: &mut MalhaFechada, a: &Anel, b: &Anel) -> Result<(), Falha> {
    for [pa, pb, pc] in costurar_az(&a.poli, &b.poli)? {
        m.triangulos.push([
            resolver(&a.ids, &b.ids, pa)?,
            resolver(&a.ids, &b.ids, pb)?,
            resolver(&a.ids, &b.ids, pc)?,
        ]);
    }
    Ok(())
}

/// Vértice de índice `v` do anel `a` ou `b`, conforme a ponta.
fn resolver(ia: &[usize], ib: &[usize], ponta: Ponta) -> Result<usize, Falha> {
    match ponta {
        Ponta::A(i) => no(ia, i),
        Ponta::B(j) => no(ib, j),
    }
}

/// Distância ao quadrado entre dois pontos de `(a, z)`: a costura só compara distâncias, então
/// não precisa da raiz (protótipo: `d2`, revisão 2, I2 e m1).
fn distancia2(u: Ponto2, v: Ponto2) -> f64 {
    let (dx, dy) = (u.x - v.x, u.y - v.y);
    dx * dx + dy * dy
}

/// Triângulos da faixa entre dois polígonos de `na` e `nb` vértices, em `(a, z)` (protótipo:
/// `costurar_az`, revisão 2, I2). É a costura usada pela faixa (ligada e de bloco) e pelo corte do
/// meio da conferência V4, para que a faixa e a conferência sejam a mesma costura, em reta e em
/// curva.
///
/// `i0` conta os passos de `a` enquanto `j == 0`, e `j0` os passos de `b` enquanto `i == 0`.
/// `a` só dá o passo final (`i + 1 == na`) se `j > j0`; `b` só dá o passo final (`j + 1 == nb`)
/// se `i > i0`. Com os dois passos permitidos, decide a menor diagonal ao quadrado (empate: passo
/// de `a`); com um só, dá esse.
fn costurar_az(pa: &[Ponto2], pb: &[Ponto2]) -> Result<Vec<[Ponta; 3]>, Falha> {
    let (na, nb) = (pa.len(), pb.len());
    if na < 3 || nb < 3 {
        return Err(MOTIVO_COSTURA);
    }
    let (mut i, mut j) = (0usize, 0usize);
    let (mut i0, mut j0) = (0usize, 0usize);
    let mut tris = Vec::new();
    while i < na || j < nb {
        let pode_a = i < na && (i + 1 < na || j > j0);
        let pode_b = j < nb && (j + 1 < nb || i > i0);
        let avanca_a = if pode_a && pode_b {
            let ai = ciclico(pa, i)?;
            let ai1 = ciclico(pa, i + 1)?;
            let bj = ciclico(pb, j)?;
            let bj1 = ciclico(pb, j + 1)?;
            distancia2(ai1, bj) <= distancia2(ai, bj1)
        } else if pode_a || pode_b {
            pode_a
        } else {
            return Err(MOTIVO_COSTURA);
        };
        if avanca_a {
            tris.push([Ponta::A(i), Ponta::A((i + 1) % na), Ponta::B(j % nb)]);
            if j == 0 {
                i0 += 1;
            }
            i += 1;
        } else {
            tris.push([Ponta::A(i % na), Ponta::B((j + 1) % nb), Ponta::B(j)]);
            if i == 0 {
                j0 += 1;
            }
            j += 1;
        }
    }
    Ok(tris)
}

/// Malha de um intervalo, sem orientar: anel de `pa` em `q0`, anel de `pb` em `q1`, faixa
/// pela costura e as duas tampas. Com `pb == pa`, é o prisma do polígono.
fn fatia_bruta(
    q0: Quadro,
    q1: Quadro,
    pa: &[Ponto2],
    pb: &[Ponto2],
) -> Result<MalhaFechada, Falha> {
    let mut m = MalhaFechada::default();
    let a = anel(&mut m, q0, pa);
    let b = anel(&mut m, q1, pb);
    faixa(&mut m, &a, &b)?;
    tampa(&mut m, &a, true)?;
    tampa(&mut m, &b, false)?;
    Ok(m)
}

/// Confere a fatia ligada de um intervalo (faixa e tampas entre `q0` e `q1`) contra o prisma de
/// `pa` no mesmo intervalo (V4). Aceita se: o volume com sinal tem o mesmo sinal do prisma; o
/// módulo fica entre `d · min(A1, A2)` e `d · max(A1, A2)`, com margem `MARGEM_VOLUME`, onde
/// `d = |vol prisma| / A1`; e o corte do meio (ver [`corte_do_meio`]) é polígono simples,
/// anti-horário e com área acima de `tol::AREA`. Erro de tampa dentro da conferência não liga.
fn fatia_valida(q0: Quadro, q1: Quadro, pa: &[Ponto2], pb: &[Ponto2]) -> bool {
    let (Ok(ligada), Ok(prisma)) = (fatia_bruta(q0, q1, pa, pb), fatia_bruta(q0, q1, pa, pa))
    else {
        return false;
    };
    let (v, vref) = (volume_malha(&ligada), volume_malha(&prisma));
    if v * vref <= 0.0 {
        return false;
    }
    let (a1, a2) = (area(pa), area(pb));
    let d = vref.abs() / a1.abs();
    let (d_min, d_max) = (d * a1.min(a2), d * a1.max(a2));
    if !(d_min * (1.0 - MARGEM_VOLUME) <= v.abs() && v.abs() <= d_max * (1.0 + MARGEM_VOLUME)) {
        return false;
    }
    let meio = corte_do_meio(pa, pb);
    simples(&meio) && area(&meio) > tol::AREA
}

/// Pontos médios, em `(a, z)`, das diagonais da costura entre `pa` e `pb`, na ordem da costura
/// (passo de `a` dá a diagonal `(a_{i+1}, b_j)`; passo de `b` dá `(a_i, b_{j+1})`). A costura é
/// a de [`costurar_az`], a mesma que a faixa usa.
fn corte_do_meio(pa: &[Ponto2], pb: &[Ponto2]) -> Vec<Ponto2> {
    let Ok(tris) = costurar_az(pa, pb) else {
        return Vec::new();
    };
    tris.iter()
        .filter_map(|&[t0, t1, t2]| {
            let (i, j) = if matches!(t1, Ponta::A(_)) {
                (indice(t1), indice(t2))
            } else {
                (indice(t0), indice(t1))
            };
            let (u, v) = (pa.get(i)?, pb.get(j)?);
            Some(Ponto2::novo((u.x + v.x) / 2.0, (u.y + v.y) / 2.0))
        })
        .collect()
}

/// Índice dentro do anel, qualquer que seja a ponta.
fn indice(p: Ponta) -> usize {
    match p {
        Ponta::A(i) | Ponta::B(i) => i,
    }
}

/// Polígono simples: nenhum par de arestas não vizinhas se cruza ou se toca.
fn simples(p: &[Ponto2]) -> bool {
    let n = p.len();
    for i in 0..n {
        for j in (i + 1)..n {
            if j == i + 1 || (i == 0 && j + 1 == n) {
                continue;
            }
            let (Some(&a), Some(&b), Some(&c), Some(&d)) =
                (p.get(i), p.get((i + 1) % n), p.get(j), p.get((j + 1) % n))
            else {
                return false;
            };
            if cruzam_ou_tocam(a, b, c, d) {
                return false;
            }
        }
    }
    true
}

/// Indica se o segmento `ab` cruza ou toca o segmento `cd` (cruzamento próprio, ou um ponto de
/// um sobre o outro com a tolerância de `tol::AREA` e `tol::COMPRIMENTO`).
fn cruzam_ou_tocam(a: Ponto2, b: Ponto2, c: Ponto2, d: Ponto2) -> bool {
    let d1 = cruzamento(c, d, a);
    let d2 = cruzamento(c, d, b);
    let d3 = cruzamento(a, b, c);
    let d4 = cruzamento(a, b, d);
    let nao_nulos = [d1, d2, d3, d4].iter().all(|x| x.abs() > 0.0);
    let proprio = (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0) && nao_nulos;
    proprio
        || sobre_segmento(c, d, a, d1)
        || sobre_segmento(c, d, b, d2)
        || sobre_segmento(a, b, c, d3)
        || sobre_segmento(a, b, d, d4)
}

/// Indica se `p`, com produto vetorial `cr` em relação a `ab`, está sobre o segmento `ab`
/// (`|cr| <= TOL_TOQUE` e caixa com folga de `TOL_TOQUE`).
fn sobre_segmento(a: Ponto2, b: Ponto2, p: Ponto2, cr: f64) -> bool {
    cr.abs() <= TOL_TOQUE
        && p.x >= a.x.min(b.x) - TOL_TOQUE
        && p.x <= a.x.max(b.x) + TOL_TOQUE
        && p.y >= a.y.min(b.y) - TOL_TOQUE
        && p.y <= a.y.max(b.y) + TOL_TOQUE
}

/// Tampa de um anel: triangulação robusta (V2), invertida se `inverter`.
fn tampa(m: &mut MalhaFechada, a: &Anel, inverter: bool) -> Result<(), Falha> {
    let (extras, tris) = tampa_robusta(&a.poli)?;
    let mut ids = a.ids.clone();
    for e in extras {
        m.vertices.push(a.quadro.ponto3(e));
        ids.push(m.vertices.len() - 1);
    }
    for [i, j, k] in tris {
        let t = [no(&ids, i)?, no(&ids, j)?, no(&ids, k)?];
        let [ta, tb, tc] = t;
        m.triangulos
            .push(if inverter { [ta, tc, tb] } else { [ta, tb, tc] });
    }
    Ok(())
}

/// Tampa robusta (V2). Tira da triangulação os vértices colineares (`|cr| <= tol::AREA`), em
/// repetição, depois triangula o polígono reduzido por orelhas. Cada triângulo cujo contorno
/// tem vértices colineares sobre as arestas vira um leque a partir do seu centroide (vértice
/// novo, só da tampa), percorrendo a borda na ordem. Devolve os pontos extras (em `(a, z)`) e
/// os triângulos com índices nos vértices do anel, seguidos dos extras.
fn tampa_robusta(p: &[Ponto2]) -> Result<(Vec<Ponto2>, Vec<[usize; 3]>), Falha> {
    let n = p.len();
    let mut vivos: Vec<usize> = (0..n).collect();
    let mut mudou = true;
    while mudou && vivos.len() > 3 {
        mudou = false;
        let m = vivos.len();
        for k in 0..m {
            let (ia, ib, ic) = (
                no(&vivos, (k + m - 1) % m)?,
                no(&vivos, k)?,
                no(&vivos, (k + 1) % m)?,
            );
            let (a, b, c) = (no(p, ia)?, no(p, ib)?, no(p, ic)?);
            if cruzamento(a, b, c).abs() <= tol::AREA {
                vivos.remove(k);
                mudou = true;
                break;
            }
        }
    }
    if vivos.len() < 3 {
        return Err(MOTIVO_DEGENERADO);
    }
    let red: Vec<Ponto2> = vivos
        .iter()
        .map(|&i| no(p, i))
        .collect::<Result<_, Falha>>()?;
    if area(&red) <= tol::AREA {
        return Err(MOTIVO_DEGENERADO);
    }

    // Vértices do anel entre dois vivos consecutivos (na ordem do anel).
    let m = vivos.len();
    let mut entre: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for k in 0..m {
        let (u, v) = (no(&vivos, k)?, no(&vivos, (k + 1) % m)?);
        let mut lst = Vec::new();
        let mut j = (u + 1) % n;
        while j != v {
            lst.push(j);
            j = (j + 1) % n;
        }
        entre.insert((u, v), lst);
    }

    let mut extras: Vec<Ponto2> = Vec::new();
    let mut tris: Vec<[usize; 3]> = Vec::new();
    for t in orelhas(&red)? {
        let [k0, k1, k2] = t;
        let (c0, c1, c2) = (no(&vivos, k0)?, no(&vivos, k1)?, no(&vivos, k2)?);
        let mut borda: Vec<usize> = Vec::new();
        for (u, v) in [(c0, c1), (c1, c2), (c2, c0)] {
            borda.push(u);
            if let Some(l) = entre.get(&(u, v)) {
                borda.extend(l.iter().copied());
            }
        }
        if let [b0, b1, b2] = borda.as_slice() {
            tris.push([*b0, *b1, *b2]);
            continue;
        }
        let (pu, pv, pw) = (no(p, c0)?, no(p, c1)?, no(p, c2)?);
        extras.push(Ponto2::novo(
            (pu.x + pv.x + pw.x) / 3.0,
            (pu.y + pv.y + pw.y) / 3.0,
        ));
        let c = n + extras.len() - 1;
        let nb = borda.len();
        for k in 0..nb {
            tris.push([c, no(&borda, k)?, no(&borda, (k + 1) % nb)?]);
        }
    }
    Ok((extras, tris))
}

/// Triangulação por orelhas de polígono simples anti-horário. Devolve trios de índices.
fn orelhas(p: &[Ponto2]) -> Result<Vec<[usize; 3]>, Falha> {
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut tris = Vec::new();
    let mut guarda = 0;
    while idx.len() > 3 && guarda < LIMITE_ORELHAS {
        guarda += 1;
        let n = idx.len();
        let mut achou = false;
        for k in 0..n {
            let i0 = no(&idx, (k + n - 1) % n)?;
            let i1 = no(&idx, k)?;
            let i2 = no(&idx, (k + 1) % n)?;
            let (a, b, c) = (no(p, i0)?, no(p, i1)?, no(p, i2)?);
            if cruzamento(a, b, c) <= tol::AREA {
                continue;
            }
            let mut dentro = false;
            for &j in &idx {
                if j != i0 && j != i1 && j != i2 && dentro_triangulo(no(p, j)?, a, b, c) {
                    dentro = true;
                    break;
                }
            }
            if dentro {
                continue;
            }
            tris.push([i0, i1, i2]);
            idx.remove(k);
            achou = true;
            break;
        }
        if !achou {
            return Err(MOTIVO_SEM_ORELHA);
        }
    }
    if idx.len() != 3 {
        return Err(MOTIVO_SEM_ORELHA);
    }
    tris.push([no(&idx, 0)?, no(&idx, 1)?, no(&idx, 2)?]);
    Ok(tris)
}

/// Produto vetorial `(q - p) × (r - p)`: positivo se `p, q, r` giram anti-horário.
fn cruzamento(p: Ponto2, q: Ponto2, r: Ponto2) -> f64 {
    (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x)
}

/// Ponto dentro do triângulo anti-horário `abc`, bordas incluídas.
fn dentro_triangulo(pt: Ponto2, a: Ponto2, b: Ponto2, c: Ponto2) -> bool {
    cruzamento(a, b, pt) >= 0.0 && cruzamento(b, c, pt) >= 0.0 && cruzamento(c, a, pt) >= 0.0
}

/// Polígono rodado para começar no vértice canônico: menor `z` (arredondado a 1e-9, somado a
/// `0.0` para tirar o `-0.0`); empate, menor `a`.
fn canonico(p: &[Ponto2]) -> Vec<Ponto2> {
    let inicio = p
        .iter()
        .enumerate()
        .min_by(|(_, u), (_, v)| comparar(chave(**u), chave(**v)))
        .map_or(0, |(i, _)| i);
    p.iter()
        .cycle()
        .skip(inicio)
        .take(p.len())
        .copied()
        .collect()
}

fn chave(v: Ponto2) -> (f64, f64) {
    ((v.y * ESCALA_Z).round() / ESCALA_Z + 0.0, v.x)
}

fn comparar(a: (f64, f64), b: (f64, f64)) -> Ordering {
    a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
}

/// Área pelo laço de Gauss (positiva se anti-horário).
fn area(p: &[Ponto2]) -> f64 {
    0.5 * p
        .iter()
        .zip(p.iter().cycle().skip(1))
        .map(|(u, v)| u.x * v.y - v.x * u.y)
        .sum::<f64>()
}

fn centroide(p: &[Ponto2]) -> Ponto2 {
    let a = area(p);
    let (mut cx, mut cz) = (0.0, 0.0);
    for (u, v) in p.iter().zip(p.iter().cycle().skip(1)) {
        let c = u.x * v.y - v.x * u.y;
        cx += (u.x + v.x) * c;
        cz += (u.y + v.y) * c;
    }
    Ponto2::novo(cx / (6.0 * a), cz / (6.0 * a))
}

fn largura_em_a(p: &[Ponto2]) -> f64 {
    let max = p.iter().map(|v| v.x).fold(f64::NEG_INFINITY, f64::max);
    let min = p.iter().map(|v| v.x).fold(f64::INFINITY, f64::min);
    max - min
}

/// Critério de recuo a bloco: formas parecidas (razão de áreas e distância entre centroides).
fn casam(pa: &[Ponto2], pb: &[Ponto2]) -> bool {
    let (aa, ab) = (area(pa), area(pb));
    let (menor, maior) = (aa.min(ab), aa.max(ab));
    if menor <= 0.0 || maior / menor > RAZAO_AREA_MAX {
        return false;
    }
    let larg = largura_em_a(pa).max(largura_em_a(pb));
    centroide(pa).distancia(centroide(pb)) <= FRACAO_LARGURA * larg
}

/// Elemento `i` de `v`, ou erro interno se não existir.
fn no<T: Copy>(v: &[T], i: usize) -> Result<T, Falha> {
    v.get(i).copied().ok_or(MOTIVO_INTERNO)
}

/// Elemento `i` de `v` em ciclo (módulo o tamanho); erro se `v` estiver vazio.
fn ciclico<T: Copy>(v: &[T], i: usize) -> Result<T, Falha> {
    if v.is_empty() {
        return Err(MOTIVO_INTERNO);
    }
    no(v, i % v.len())
}

/// Inverte a orientação de todos os triângulos se o volume der negativo.
fn orientar(m: &mut MalhaFechada) {
    if volume_malha(m) < 0.0 {
        for t in &mut m.triangulos {
            t.swap(1, 2);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn trapezio(b: f64, c: f64, h: f64, x0: f64) -> Vec<Ponto2> {
        vec![
            Ponto2::novo(x0 - b / 2.0, 0.0),
            Ponto2::novo(x0 + b / 2.0, 0.0),
            Ponto2::novo(x0 + c / 2.0, h),
            Ponto2::novo(x0 - c / 2.0, h),
        ]
    }

    /// Seções sobre o eixo `y` (estacas `s`), com um material "casca" de polígonos dados.
    fn fatias(estacas: &[f64], por_estaca: Vec<Vec<Vec<Ponto2>>>) -> Vec<Fatia> {
        estacas
            .iter()
            .zip(por_estaca)
            .map(|(&s, polis)| Fatia {
                estaca: s,
                ponto: Ponto2::novo(0.0, s),
                azimute: 0.0,
                poligonos: if polis.is_empty() {
                    Vec::new()
                } else {
                    vec![PoligonosMaterial {
                        material: "casca".to_string(),
                        poligonos: polis,
                    }]
                },
            })
            .collect()
    }

    fn soma(corpos: &[CorpoZona]) -> f64 {
        corpos.iter().map(|c| volume_malha(&c.malha)).sum()
    }

    fn conta(corpos: &[CorpoZona], tipo: TipoCorpo) -> usize {
        corpos.iter().filter(|c| c.tipo == tipo).count()
    }

    fn perto(medido: f64, esperado: f64, rotulo: &str) {
        assert!(
            (medido - esperado).abs() <= esperado.abs() * tol::RELATIVA_TESTE,
            "{rotulo}: medido = {medido:.10}, esperado = {esperado:.10}"
        );
    }

    fn fechadas(corpos: &[CorpoZona]) -> bool {
        corpos.iter().all(|c| malha_fechada(&c.malha))
    }

    const E: [f64; 6] = [0.0, 20.0, 40.0, 60.0, 80.0, 100.0];

    #[test]
    fn c3_contagem_de_vertices_muda_num_corpo_so() {
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let t5 = vec![
            Ponto2::novo(-5.0, 0.0),
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(5.0, 0.0),
            Ponto2::novo(2.0, 3.0),
            Ponto2::novo(-2.0, 3.0),
        ];
        let seq = vec![
            vec![t.clone()],
            vec![t5.clone()],
            vec![t.clone()],
            vec![t5.clone()],
            vec![t.clone()],
            vec![t5],
        ];
        let c = corpos_de_fatias(&fatias(&E, seq)).corpos;
        assert_eq!(c.len(), 1);
        perto(soma(&c), 2100.0, "C3");
        assert!(fechadas(&c));
    }

    #[test]
    fn c4_zona_divide_em_dois_gera_2_ligados_e_4_blocos() {
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let ta = trapezio(4.0, 2.0, 3.0, -4.0);
        let tb = trapezio(4.0, 2.0, 3.0, 4.0);
        let seq = vec![
            vec![t.clone()],
            vec![t.clone()],
            vec![t.clone()],
            vec![ta, tb],
            vec![t.clone()],
            vec![t],
        ];
        let c = corpos_de_fatias(&fatias(&E, seq)).corpos;
        assert_eq!(c.len(), 6);
        assert_eq!(conta(&c, TipoCorpo::Ligado), 2);
        assert_eq!(conta(&c, TipoCorpo::Bloco), 4);
        // Faixas de estaca de cada corpo, ordenadas pela estaca inicial.
        let mut faixas: Vec<(bool, f64, f64)> = c
            .iter()
            .map(|x| {
                (
                    x.tipo == TipoCorpo::Ligado,
                    x.estaca_inicial,
                    x.estaca_final,
                )
            })
            .collect();
        faixas.sort_by(|a, b| a.1.total_cmp(&b.1));
        let esperado = [
            (true, 0.0, 40.0),
            (false, 40.0, 50.0),
            (false, 50.0, 70.0),
            (false, 50.0, 70.0),
            (false, 70.0, 80.0),
            (true, 80.0, 100.0),
        ];
        assert_eq!(faixas.len(), esperado.len());
        for (x, e) in faixas.iter().zip(esperado) {
            assert!(x.0 == e.0, "tipo {x:?} != {e:?}");
            assert!(
                (x.1 - e.1).abs() <= 1e-9 && (x.2 - e.2).abs() <= 1e-9,
                "faixa {x:?} != {e:?}"
            );
        }
        perto(soma(&c), 2040.0, "C4");
        assert!(fechadas(&c));
    }

    #[test]
    fn c5_zona_some_na_estaca_40_dois_corpos() {
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let seq = vec![
            vec![t.clone()],
            vec![t.clone()],
            vec![],
            vec![t.clone()],
            vec![t.clone()],
            vec![t],
        ];
        let c = corpos_de_fatias(&fatias(&E, seq)).corpos;
        assert_eq!(c.len(), 2);
        perto(soma(&c), 1260.0, "C5");
        assert!(fechadas(&c));
    }

    #[test]
    fn c8_poligono_concavo_com_entalhe() {
        let cc = vec![
            Ponto2::novo(-6.0, 0.0),
            Ponto2::novo(6.0, 0.0),
            Ponto2::novo(2.0, 4.0),
            Ponto2::novo(1.0, 4.0),
            Ponto2::novo(1.0, 2.0),
            Ponto2::novo(-1.0, 2.0),
            Ponto2::novo(-1.0, 4.0),
            Ponto2::novo(-2.0, 4.0),
        ];
        let seq = vec![vec![cc.clone()]; 6];
        let c = corpos_de_fatias(&fatias(&E, seq)).corpos;
        assert_eq!(c.len(), 1);
        perto(soma(&c), 2800.0, "C8");
        assert!(fechadas(&c));
    }

    #[test]
    fn poligono_com_menos_de_3_vertices_e_ignorado() {
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let linha = vec![Ponto2::novo(0.0, 0.0), Ponto2::novo(1.0, 0.0)];
        let seq = vec![vec![linha.clone()], vec![linha], vec![t]];
        let c = corpos_de_fatias(&fatias(&[0.0, 20.0, 40.0], seq)).corpos;
        assert!(c.is_empty());
    }

    #[test]
    fn estaca_repetida_e_ignorada() {
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let f = fatias(&[0.0, 20.0, 20.0, 40.0], vec![vec![t.clone()]; 4]);
        let c = corpos_de_fatias(&f).corpos;
        perto(soma(&c), 840.0, "estaca repetida: 0-40 com 21 m² de área");
        assert_eq!(c[0].malha.vertices.len(), 12);
        assert!(fechadas(&c));
    }

    #[test]
    fn orelhas_de_poligono_nao_simples_erra() {
        // Dois vértices só: não há como triangular.
        let p = vec![Ponto2::novo(0.0, 0.0), Ponto2::novo(1.0, 0.0)];
        assert!(orelhas(&p).is_err());
    }

    #[test]
    fn malha_vazia_nao_e_fechada_e_volume_zero() {
        let m = MalhaFechada::default();
        assert!(!malha_fechada(&m));
        perto(volume_malha(&m) + 1.0, 1.0, "volume de malha vazia");
    }

    #[test]
    fn tetraedro_fechado_com_volume_positivo() {
        let m = MalhaFechada {
            vertices: vec![
                Ponto3::novo(0.0, 0.0, 0.0),
                Ponto3::novo(1.0, 0.0, 0.0),
                Ponto3::novo(0.0, 1.0, 0.0),
                Ponto3::novo(0.0, 0.0, 1.0),
            ],
            triangulos: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]],
        };
        assert!(malha_fechada(&m));
        perto(volume_malha(&m), 1.0 / 6.0, "tetraedro");
    }

    #[test]
    fn canonico_comeca_no_menor_z_e_depois_menor_a() {
        let p = vec![
            Ponto2::novo(3.0, 1.0),
            Ponto2::novo(-1.0, 0.0),
            Ponto2::novo(1.0, 0.0),
        ];
        let c = canonico(&p);
        assert!((c[0].x + 1.0).abs() <= tol::COMPRIMENTO);
        assert!((c[1].x - 1.0).abs() <= tol::COMPRIMENTO);
    }

    #[test]
    fn malha_aberta_nao_e_fechada() {
        let m = MalhaFechada {
            vertices: vec![
                Ponto3::novo(0.0, 0.0, 0.0),
                Ponto3::novo(1.0, 0.0, 0.0),
                Ponto3::novo(0.0, 1.0, 0.0),
                Ponto3::novo(0.0, 0.0, 1.0),
            ],
            triangulos: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3]],
        };
        assert!(!malha_fechada(&m));
    }

    #[test]
    fn meio_e_media_dos_quadros_e_ponto3_segue_a_direita() {
        let q0 = Quadro {
            s: 0.0,
            p: Ponto2::novo(0.0, 0.0),
            az: 0.0,
        };
        let q1 = Quadro {
            s: 20.0,
            p: Ponto2::novo(2.0, 4.0),
            az: 0.2,
        };
        let m = q0.meio(q1);
        perto(m.s, 10.0, "meio: estaca");
        perto(m.p.x, 1.0, "meio: x");
        perto(m.p.y, 2.0, "meio: y");
        perto(m.az, 0.1, "meio: azimute");
        // Azimute de 90°: a direita aponta para -y.
        let q = Quadro {
            s: 0.0,
            p: Ponto2::novo(0.0, 0.0),
            az: std::f64::consts::FRAC_PI_2,
        };
        let p = q.ponto3(Ponto2::novo(2.0, 5.0));
        assert!(p.x.abs() <= tol::COMPRIMENTO, "ponto3: x = {}", p.x);
        perto(p.y, -2.0, "ponto3: y");
        perto(p.z, 5.0, "ponto3: z");
    }

    #[test]
    fn triangulo_de_area_normal_e_aceito() {
        // Prisma triangular de área 2 m² e 10 m: volume 20 m³.
        let tri = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(2.0, 0.0),
            Ponto2::novo(0.0, 2.0),
        ];
        let c = corpos_de_fatias(&fatias(&[0.0, 10.0], vec![vec![tri.clone()], vec![tri]])).corpos;
        assert_eq!(c.len(), 1);
        perto(soma(&c), 20.0, "triângulo");
        assert!(fechadas(&c));
    }

    #[test]
    fn poligono_de_area_insignificante_e_ignorado() {
        // Área de 5e-9 m², abaixo de tol::AREA.
        let tri = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(1e-4, 0.0),
            Ponto2::novo(0.0, 1e-4),
        ];
        let c = corpos_de_fatias(&fatias(&[0.0, 10.0], vec![vec![tri.clone()], vec![tri]])).corpos;
        assert!(c.is_empty());
    }

    #[test]
    fn estaca_isolada_sem_vizinha_nao_gera_corpo() {
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let seq = vec![vec![t.clone()], vec![], vec![t]];
        let c = corpos_de_fatias(&fatias(&[0.0, 20.0, 40.0], seq)).corpos;
        assert!(c.is_empty());
    }

    #[test]
    fn orelha_quase_colinear_nao_e_cortada() {
        // Vértice 0 quase sobre a reta de 4 a 1: a orelha dele tem área ~5e-9 m² (<= tol::AREA),
        // então a primeira orelha cortada é a do vértice 1.
        let p = vec![
            Ponto2::novo(1.0, 0.0),
            Ponto2::novo(2.0, 1e-8),
            Ponto2::novo(2.0, 2.0),
            Ponto2::novo(0.0, 2.0),
            Ponto2::novo(0.0, 0.0),
        ];
        let tris = orelhas(&p).unwrap();
        assert_eq!(tris.len(), 3);
        assert_eq!(tris[0], [0, 1, 2]);
    }

    #[test]
    fn costura_usa_cada_aresta_dos_aneis_uma_vez() {
        // Faixa entre dois anéis: arestas de anel aparecem 1 vez; as diagonais, 2 vezes.
        for (na, nb) in [(4usize, 3usize), (3, 5), (6, 4), (4, 4), (5, 3)] {
            let anel = |n: usize, raio: f64| -> Vec<Ponto2> {
                (0..n)
                    .map(|i| {
                        let t = std::f64::consts::TAU * i as f64 / n as f64;
                        Ponto2::novo(raio * t.cos(), raio * t.sin())
                    })
                    .collect()
            };
            let pa = anel(na, 1.0);
            let pb = anel(nb, 2.0);
            let ia: Vec<usize> = (0..na).collect();
            let ib: Vec<usize> = (na..na + nb).collect();
            let tris = costurar_az(&pa, &pb).unwrap();
            let tris: Vec<[usize; 3]> = tris
                .iter()
                .map(|t| {
                    [
                        resolver(&ia, &ib, t[0]).unwrap(),
                        resolver(&ia, &ib, t[1]).unwrap(),
                        resolver(&ia, &ib, t[2]).unwrap(),
                    ]
                })
                .collect();
            assert_eq!(tris.len(), na + nb);
            let mut cont: HashMap<(usize, usize), usize> = HashMap::new();
            for t in &tris {
                for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    let chave = (u.min(v), u.max(v));
                    *cont.entry(chave).or_insert(0) += 1;
                }
            }
            let mut aneis: Vec<(usize, usize)> = Vec::new();
            for i in 0..na {
                aneis.push((i.min((i + 1) % na), i.max((i + 1) % na)));
            }
            for j in 0..nb {
                let (u, v) = (na + j, na + (j + 1) % nb);
                aneis.push((u.min(v), u.max(v)));
            }
            for (chave, q) in &cont {
                let esperado = if aneis.contains(chave) { 1 } else { 2 };
                assert_eq!(*q, esperado, "aresta {chave:?} em ({na}, {nb})");
            }
        }
    }

    #[test]
    fn canonico_arredonda_z_antes_de_comparar() {
        // z de 1e-12 arredonda a 0: empate com o outro vértice baixo; vence o menor a (-1).
        let p = vec![
            Ponto2::novo(1.0, 0.0),
            Ponto2::novo(-1.0, 1e-12),
            Ponto2::novo(0.0, 1.0),
        ];
        let c = canonico(&p);
        assert!((c[0].x + 1.0).abs() <= tol::COMPRIMENTO);
    }

    #[test]
    fn intervalo_que_nao_casa_vira_blocos() {
        // Áreas 21 e 2 (razão 10,5 > 2,5): nada liga; três blocos, 210 + 40 + 210 = 460 m³.
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let tri = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(2.0, 0.0),
            Ponto2::novo(0.0, 2.0),
        ];
        let seq = vec![vec![t.clone()], vec![tri], vec![t]];
        let c = corpos_de_fatias(&fatias(&[0.0, 20.0, 40.0], seq)).corpos;
        assert_eq!(conta(&c, TipoCorpo::Ligado), 0);
        assert_eq!(conta(&c, TipoCorpo::Bloco), 3);
        perto(soma(&c), 460.0, "intervalo que não casa");
    }

    #[test]
    fn casamento_usa_a_maior_largura() {
        // Centroides a 2,06 m. Pela maior largura (10 m), o limite é 5 m: casam. Pela menor (4 m),
        // o limite seria 2 m e não casariam.
        let a = vec![
            Ponto2::novo(-5.0, 0.0),
            Ponto2::novo(5.0, 0.0),
            Ponto2::novo(5.0, 2.0),
            Ponto2::novo(-5.0, 2.0),
        ];
        let b = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(4.0, 0.0),
            Ponto2::novo(4.0, 3.0),
            Ponto2::novo(0.0, 3.0),
        ];
        let c = corpos_de_fatias(&fatias(&[0.0, 20.0], vec![vec![a], vec![b]])).corpos;
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].tipo, TipoCorpo::Ligado);
    }

    #[test]
    fn costura_de_aneis_triangulos_conferidos_a_mao() {
        // Triângulo de raio 1 (a0 a 0°, a1 a 120°, a2 a 240°) e triângulo de raio 2 girado 60°
        // (b0, b1, b2 a 60°, 180°, 300°), em (a, z). Antes a segunda seção ficava em z = 1; a
        // distância entre as seções era a mesma constante em todas as diagonais cruzadas, então a
        // costura não mudava. Passos da costura (menor diagonal): A, B, A, B, A, B.
        let pa: Vec<Ponto2> = (0..3)
            .map(|i| {
                let t = std::f64::consts::TAU * i as f64 / 3.0;
                Ponto2::novo(t.cos(), t.sin())
            })
            .collect();
        let pb: Vec<Ponto2> = (0..3)
            .map(|i| {
                let t = std::f64::consts::PI / 3.0 + std::f64::consts::TAU * i as f64 / 3.0;
                Ponto2::novo(2.0 * t.cos(), 2.0 * t.sin())
            })
            .collect();
        let ia = [0, 1, 2];
        let ib = [3, 4, 5];
        let tris: Vec<[usize; 3]> = costurar_az(&pa, &pb)
            .unwrap()
            .iter()
            .map(|t| {
                [
                    resolver(&ia, &ib, t[0]).unwrap(),
                    resolver(&ia, &ib, t[1]).unwrap(),
                    resolver(&ia, &ib, t[2]).unwrap(),
                ]
            })
            .collect();
        assert_eq!(
            tris,
            vec![
                [0, 1, 3],
                [1, 4, 3],
                [1, 2, 4],
                [2, 5, 4],
                [2, 0, 5],
                [0, 3, 5]
            ]
        );
    }

    #[test]
    fn faixa_do_bloco_e_a_costura_de_a_para_b() {
        // Bloco entre dois quadros com azimutes diferentes: as faces laterais (as 2n primeiras)
        // são a costura em (a, z) do polígono com ele mesmo (`costurar_az`), com os mesmos vértices
        // do corpo, qualquer que seja o azimute.
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let q0 = Quadro {
            s: 0.0,
            p: Ponto2::novo(0.0, 0.0),
            az: 0.0,
        };
        let q1 = Quadro {
            s: 20.0,
            p: Ponto2::novo(4.0, 19.0),
            az: 0.6,
        };
        let corpo = fatia_bruta(q0, q1, &t, &t).unwrap();
        let poli = canonico(&t);
        let n = poli.len();
        let ia: Vec<usize> = (0..n).collect();
        let ib: Vec<usize> = (n..2 * n).collect();
        let mut esperado: Vec<[usize; 3]> = costurar_az(&poli, &poli)
            .unwrap()
            .iter()
            .map(|t| {
                [
                    resolver(&ia, &ib, t[0]).unwrap(),
                    resolver(&ia, &ib, t[1]).unwrap(),
                    resolver(&ia, &ib, t[2]).unwrap(),
                ]
            })
            .collect();
        let mut obtido: Vec<[usize; 3]> = corpo.triangulos[..2 * n].to_vec();
        // Orientação pode ter sido invertida no corpo: compara como conjuntos de vértices.
        for t in esperado.iter_mut().chain(obtido.iter_mut()) {
            t.sort_unstable();
        }
        esperado.sort_unstable();
        obtido.sort_unstable();
        assert_eq!(obtido, esperado);
    }

    #[test]
    fn costura_com_anel_menor_fecha_quando_b_se_esgota_antes() {
        // Caso (3 vértices contra 3) em que o anel B termina enquanto A ainda tem um passo: a
        // costura sai com cada aresta de anel uma vez e cada diagonal duas.
        let pa: Vec<Ponto2> = [(-3.0, 0.0), (-3.0, 3.0), (3.0, 3.0)]
            .iter()
            .map(|&(x, z)| Ponto2::novo(x, z))
            .collect();
        let pb: Vec<Ponto2> = [(2.0, -1.0), (-3.0, 3.0), (-4.0, 2.0)]
            .iter()
            .map(|&(x, z)| Ponto2::novo(x, z))
            .collect();
        let ia: Vec<usize> = (0..3).collect();
        let ib: Vec<usize> = (3..6).collect();
        let tris: Vec<[usize; 3]> = costurar_az(&pa, &pb)
            .unwrap()
            .iter()
            .map(|t| {
                [
                    resolver(&ia, &ib, t[0]).unwrap(),
                    resolver(&ia, &ib, t[1]).unwrap(),
                    resolver(&ia, &ib, t[2]).unwrap(),
                ]
            })
            .collect();
        assert_eq!(tris.len(), 6);
        let mut cont: HashMap<(usize, usize), usize> = HashMap::new();
        for t in &tris {
            for (u, w) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *cont.entry((u.min(w), u.max(w))).or_insert(0) += 1;
            }
        }
        let aneis = [(0, 1), (1, 2), (0, 2), (3, 4), (4, 5), (3, 5)];
        for (chave, q) in &cont {
            let esperado = if aneis.contains(chave) { 1 } else { 2 };
            assert_eq!(*q, esperado, "aresta {chave:?}");
        }
        // 6 arestas de anel e 6 diagonais (cada uma em 2 triângulos).
        assert_eq!(cont.len(), 12);
    }

    #[test]
    fn canonico_escolhe_o_menor_z_mesmo_com_x_maior() {
        // Menor z é (0, 0,0); menor a é (-5, 1,0). Vence o menor z.
        let p = vec![
            Ponto2::novo(-5.0, 1.0),
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(1.0, 0.5),
        ];
        let c = canonico(&p);
        assert!(c[0].x.abs() <= tol::COMPRIMENTO);
    }

    #[test]
    fn cruzamento_e_o_produto_vetorial() {
        // (q - p) × (r - p) = (1, 1) × (2, 3) = 1·3 − 1·2 = 1.
        let p = Ponto2::novo(0.0, 0.0);
        let q = Ponto2::novo(1.0, 1.0);
        let r = Ponto2::novo(2.0, 3.0);
        assert!((cruzamento(p, q, r) - 1.0).abs() <= tol::COMPRIMENTO);
    }

    /// Par do protótipo (C9): A = [(-4,0), (-3,0), (-1,2)] na estaca 0 e B = [(-1,0), (0,0), (-4,4)]
    /// na estaca 20. Casa, mas a costura de menor diagonal dava faixa torcida.
    fn par_do_haiku() -> (Vec<Ponto2>, Vec<Ponto2>) {
        let a = vec![
            Ponto2::novo(-4.0, 0.0),
            Ponto2::novo(-3.0, 0.0),
            Ponto2::novo(-1.0, 2.0),
        ];
        let b = vec![
            Ponto2::novo(-1.0, 0.0),
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(-4.0, 4.0),
        ];
        (a, b)
    }

    #[test]
    fn c9_faixa_torcida_vira_blocos() {
        // A conferência de volume recusa o intervalo: 2 blocos, 10·1 + 10·2 = 30.
        let (a, b) = par_do_haiku();
        let c = corpos_de_fatias(&fatias(&[0.0, 20.0], vec![vec![a], vec![b]])).corpos;
        assert_eq!(c.len(), 2);
        assert_eq!(conta(&c, TipoCorpo::Bloco), 2);
        perto(soma(&c), 30.0, "C9");
        assert!(fechadas(&c));
    }

    /// Quadros das estacas 0 e 20 sobre o eixo `y`, azimute 0.
    fn quadros_0_20() -> (Quadro, Quadro) {
        let q0 = Quadro {
            s: 0.0,
            p: Ponto2::novo(0.0, 0.0),
            az: 0.0,
        };
        let q1 = Quadro {
            s: 20.0,
            p: Ponto2::novo(0.0, 20.0),
            az: 0.0,
        };
        (q0, q1)
    }

    #[test]
    fn fatia_valida_recusa_o_par_do_haiku_e_aceita_o_prisma() {
        let (q0, q1) = quadros_0_20();
        let (a, b) = par_do_haiku();
        assert!(!fatia_valida(q0, q1, &a, &b));
        // Prisma de A contra A: o volume é o próprio, 20 · 1 = 20 m³.
        assert!(fatia_valida(q0, q1, &a, &a));
    }

    #[test]
    fn fatia_valida_recusa_volume_de_sinal_oposto() {
        // Triângulos de áreas 0,5 e 1,0: a fatia ligada dá volume −10 e o prisma de A, +10.
        // O módulo 10 cabe em [d·min, d·max] = [10, 20] (d = 20), então só o sinal recusa.
        let (q0, q1) = quadros_0_20();
        let a = vec![
            Ponto2::novo(-2.0, 0.0),
            Ponto2::novo(-1.0, 0.0),
            Ponto2::novo(1.0, 1.0),
        ];
        let b = vec![
            Ponto2::novo(-2.0, 2.0),
            Ponto2::novo(-1.0, 1.0),
            Ponto2::novo(2.0, 0.0),
        ];
        assert!(!fatia_valida(q0, q1, &a, &b));
    }

    #[test]
    fn costura_par_do_haiku_fecha() {
        // Par C9 (estacas 0 e 20), costura sem o desvio de sentido: cada aresta de anel aparece
        // 1 vez e cada diagonal 2 vezes, uma em cada sentido.
        let pa: Vec<Ponto2> = [(-4.0, 0.0), (-3.0, 0.0), (-1.0, 2.0)]
            .iter()
            .map(|&(x, z)| Ponto2::novo(x, z))
            .collect();
        let pb: Vec<Ponto2> = [(-1.0, 0.0), (0.0, 0.0), (-4.0, 4.0)]
            .iter()
            .map(|&(x, z)| Ponto2::novo(x, z))
            .collect();
        let ia: Vec<usize> = (0..3).collect();
        let ib: Vec<usize> = (3..6).collect();
        let tris: Vec<[usize; 3]> = costurar_az(&pa, &pb)
            .unwrap()
            .iter()
            .map(|t| {
                [
                    resolver(&ia, &ib, t[0]).unwrap(),
                    resolver(&ia, &ib, t[1]).unwrap(),
                    resolver(&ia, &ib, t[2]).unwrap(),
                ]
            })
            .collect();
        assert_eq!(tris.len(), 6);
        let mut cont: HashMap<(usize, usize), usize> = HashMap::new();
        for t in &tris {
            for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *cont.entry((u, v)).or_insert(0) += 1;
            }
        }
        for (&(u, v), &q) in &cont {
            assert_eq!(q, 1, "aresta orientada {u}->{v} aparece {q} vezes");
            let mesmo_anel = (u < 3) == (v < 3);
            if !mesmo_anel {
                assert_eq!(
                    cont.get(&(v, u)).copied(),
                    Some(1),
                    "diagonal {u}-{v} sem o outro sentido"
                );
            }
        }
        // 6 arestas de anel (1 vez cada) e 6 diagonais (2 vezes cada, em sentidos opostos).
        assert_eq!(cont.len(), 18);
    }

    /// Gerador xorshift64 determinístico (semente fixa; sem crate nova). Devolve em [0, 1).
    fn sorteio(estado: &mut u64) -> f64 {
        *estado ^= *estado << 13;
        *estado ^= *estado >> 7;
        *estado ^= *estado << 17;
        (*estado >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Polígono de `n` vértices como em `casos.py` (C10): ângulos ordenados, raio e escala
    /// sorteados. `None` se a área é insignificante.
    fn poligono_aleatorio(estado: &mut u64, n: usize) -> Option<Vec<Ponto2>> {
        let mut angs: Vec<f64> = (0..n)
            .map(|_| std::f64::consts::TAU * sorteio(estado))
            .collect();
        angs.sort_by(f64::total_cmp);
        let r = 1.0 + 4.0 * sorteio(estado);
        let cx = -3.0 + 6.0 * sorteio(estado);
        let cz = 5.0 * sorteio(estado);
        let p: Vec<Ponto2> = angs
            .iter()
            .map(|&t| {
                let fx = 0.5 + 0.5 * sorteio(estado);
                let fz = 0.5 + 0.5 * sorteio(estado);
                Ponto2::novo(cx + r * t.cos() * fx, cz + r * t.sin() * fz)
            })
            .collect();
        (area(&p) > tol::AREA).then_some(p)
    }

    /// Retângulo CCW de `x0` a `x0 + larg` e de `0` a `alt`.
    fn retangulo(x0: f64, larg: f64, alt: f64) -> Vec<Ponto2> {
        vec![
            Ponto2::novo(x0, 0.0),
            Ponto2::novo(x0 + larg, 0.0),
            Ponto2::novo(x0 + larg, alt),
            Ponto2::novo(x0, alt),
        ]
    }

    /// Área de um triângulo 3D (metade da norma do produto vetorial).
    fn area_3d(m: &MalhaFechada, t: [usize; 3]) -> f64 {
        let [a, b, c] = t;
        let (p, q, r) = (m.vertices[a], m.vertices[b], m.vertices[c]);
        let (u, v) = (
            (q.x - p.x, q.y - p.y, q.z - p.z),
            (r.x - p.x, r.y - p.y, r.z - p.z),
        );
        let (x, y, z) = (
            u.1 * v.2 - u.2 * v.1,
            u.2 * v.0 - u.0 * v.2,
            u.0 * v.1 - u.1 * v.0,
        );
        0.5 * (x * x + y * y + z * z).sqrt()
    }

    /// Nenhum triângulo de área menor ou igual a 1e-9 m² em nenhum corpo.
    fn sem_triangulo_degenerado(corpos: &[CorpoZona]) {
        for c in corpos {
            for &t in &c.malha.triangulos {
                assert!(
                    area_3d(&c.malha, t) > 1e-9,
                    "triângulo degenerado {t:?} em {}",
                    c.material
                );
            }
        }
    }

    fn fatia_em(estaca: f64, ponto: (f64, f64), az: f64, polis: Vec<Vec<Ponto2>>) -> Fatia {
        Fatia {
            estaca,
            ponto: Ponto2::novo(ponto.0, ponto.1),
            azimute: az,
            poligonos: if polis.is_empty() {
                Vec::new()
            } else {
                vec![PoligonosMaterial {
                    material: "casca".to_string(),
                    poligonos: polis,
                }]
            },
        }
    }

    #[test]
    fn estaca_de_1_mm_fica_e_50_um_some() {
        // 1 mm: a estaca fica (3 anéis de 4 vértices). 50 µm: some (2 anéis).
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let c = corpos_de_fatias(&fatias(&[0.0, 0.001, 20.0], vec![vec![t.clone()]; 3]));
        assert_eq!(c.corpos.len(), 1);
        assert_eq!(c.corpos[0].malha.vertices.len(), 12);
        let c = corpos_de_fatias(&fatias(&[0.0, 0.000_05, 20.0], vec![vec![t]; 3]));
        assert_eq!(c.corpos[0].malha.vertices.len(), 8);
        perto(soma(&c.corpos), 420.0, "estaca de 50 µm");
    }

    #[test]
    fn malha_com_face_repetida_nao_e_fechada() {
        let m = MalhaFechada {
            vertices: vec![
                Ponto3::novo(0.0, 0.0, 0.0),
                Ponto3::novo(1.0, 0.0, 0.0),
                Ponto3::novo(0.0, 1.0, 0.0),
                Ponto3::novo(0.0, 0.0, 1.0),
            ],
            triangulos: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2], [0, 3, 2]],
        };
        assert!(!malha_fechada(&m));
    }

    #[test]
    fn meio_angular_cruza_o_norte() {
        // 359° e 1°: o meio aponta para o norte (0°), não para 180°.
        let q0 = Quadro {
            s: 0.0,
            p: Ponto2::novo(0.0, 0.0),
            az: 359.0_f64.to_radians(),
        };
        let q1 = Quadro {
            s: 20.0,
            p: Ponto2::novo(0.0, 20.0),
            az: 1.0_f64.to_radians(),
        };
        let m = q0.meio(q1);
        assert!(
            (0.0..TAU).contains(&m.az),
            "azimute fora de [0, 2π): {}",
            m.az
        );
        let do_norte = m.az.min(TAU - m.az);
        assert!(do_norte <= tol::ANGULO, "meio aponta para {} rad", m.az);
        perto(m.p.y, 10.0, "meio cruzando o norte: y");
    }

    #[test]
    fn casam_razao_de_area_logo_abaixo_e_acima_de_2_5() {
        let a = retangulo(-0.5, 1.0, 1.0); // área 1, centroide (0, 0,5)
        let b_24 = retangulo(-1.2, 2.4, 1.0); // área 2,4: razão 2,4 (casa)
        let b_26 = retangulo(-1.3, 2.6, 1.0); // área 2,6: razão 2,6 (não casa)
        assert!(casam(&a, &b_24));
        assert!(!casam(&a, &b_26));
    }

    #[test]
    fn casam_centroides_na_borda_da_metade_da_largura() {
        // Largura 2 em `a`: o limite de distância entre centroides é 1,0 m.
        let a = retangulo(-1.0, 2.0, 2.0);
        let perto_do_limite = retangulo(-0.1, 2.0, 2.0); // centroides a 0,9 m
        let alem_do_limite = retangulo(0.1, 2.0, 2.0); // centroides a 1,1 m
        assert!(casam(&a, &perto_do_limite));
        assert!(!casam(&a, &alem_do_limite));
    }

    #[test]
    fn costura_desempate_exato_passo_de_a() {
        // Quadrados iguais, um sobre o outro: no empate exato entre as diagonais, o passo é de a.
        let pa: Vec<Ponto2> = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .iter()
            .map(|&(x, y)| Ponto2::novo(x, y))
            .collect();
        let pb: Vec<Ponto2> = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .iter()
            .map(|&(x, y)| Ponto2::novo(x, y))
            .collect();
        let ia: Vec<usize> = (0..4).collect();
        let ib: Vec<usize> = (4..8).collect();
        let tris: Vec<[usize; 3]> = costurar_az(&pa, &pb)
            .unwrap()
            .iter()
            .map(|t| {
                [
                    resolver(&ia, &ib, t[0]).unwrap(),
                    resolver(&ia, &ib, t[1]).unwrap(),
                    resolver(&ia, &ib, t[2]).unwrap(),
                ]
            })
            .collect();
        assert_eq!(
            tris,
            vec![
                [0, 1, 4],
                [1, 5, 4],
                [1, 2, 5],
                [2, 6, 5],
                [2, 3, 6],
                [3, 7, 6],
                [3, 0, 7],
                [0, 4, 7]
            ]
        );
    }

    #[test]
    fn simples_detecta_cruzamento_e_toque() {
        let quadrado = retangulo(0.0, 2.0, 2.0);
        assert!(simples(&quadrado));
        // Gravata: as arestas 0-1 e 2-3 se cruzam.
        let gravata = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(2.0, 2.0),
            Ponto2::novo(2.0, 0.0),
            Ponto2::novo(0.0, 2.0),
        ];
        assert!(!simples(&gravata));
        // Vértice 3 cai sobre a aresta 0-1 (não vizinha): só toca, e ainda assim não é simples.
        let toque = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(4.0, 0.0),
            Ponto2::novo(4.0, 4.0),
            Ponto2::novo(2.0, 0.0),
            Ponto2::novo(0.0, 4.0),
        ];
        assert!(!simples(&toque));
    }

    #[test]
    fn volume_centrado_em_coordenadas_grandes() {
        // Tetraedro de volume 1/6 deslocado 7e6 m em x, y e z: sem centrar, perde toda a conta.
        const DESLOCAMENTO: f64 = 7.0e6 + 0.3;
        let m = MalhaFechada {
            vertices: vec![
                Ponto3::novo(DESLOCAMENTO, DESLOCAMENTO, DESLOCAMENTO),
                Ponto3::novo(DESLOCAMENTO + 1.0, DESLOCAMENTO, DESLOCAMENTO),
                Ponto3::novo(DESLOCAMENTO, DESLOCAMENTO + 1.0, DESLOCAMENTO),
                Ponto3::novo(DESLOCAMENTO, DESLOCAMENTO, DESLOCAMENTO + 1.0),
            ],
            triangulos: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]],
        };
        perto(volume_malha(&m), 1.0 / 6.0, "tetraedro deslocado");
    }

    #[test]
    fn canonico_zero_menos_nao_engana_o_menor_a() {
        // z = -1e-12 e z = +1e-12 arredondam ambos a zero: empate, vence o menor a (-5).
        let p = vec![
            Ponto2::novo(5.0, -1e-12),
            Ponto2::novo(-5.0, 1e-12),
            Ponto2::novo(2.0, 3.0),
            Ponto2::novo(-2.0, 3.0),
        ];
        let c = canonico(&p);
        assert!(
            (c[0].x + 5.0).abs() <= tol::COMPRIMENTO,
            "início: {:?}",
            c[0]
        );
    }

    #[test]
    fn limpeza_tira_repetido_seguido_e_fecho_repetido() {
        // V1a: vértice repetido seguido e fecho repetido saem; a área é a do polígono limpo.
        let t = vec![
            Ponto2::novo(-5.0, 0.0),
            Ponto2::novo(5.0, 0.0),
            Ponto2::novo(5.0, 0.0),
            Ponto2::novo(2.0, 3.0),
            Ponto2::novo(-2.0, 3.0),
            Ponto2::novo(-5.0, 0.0),
        ];
        let r = corpos_de_fatias(&fatias(&[0.0, 20.0], vec![vec![t.clone()], vec![t]]));
        assert!(r.avisos.is_empty());
        assert_eq!(r.corpos.len(), 1);
        assert_eq!(r.corpos[0].tipo, TipoCorpo::Ligado);
        perto(soma(&r.corpos), 420.0, "V1a");
    }

    #[test]
    fn horario_vira_aviso_e_nao_gera_corpo() {
        // V1b: polígono horário é ignorado com aviso em cada estaca; nenhum corpo.
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let hor: Vec<Ponto2> = t.iter().rev().copied().collect();
        let r = corpos_de_fatias(&fatias(&[0.0, 20.0], vec![vec![hor.clone()], vec![hor]]));
        assert!(r.corpos.is_empty());
        assert_eq!(r.avisos.len(), 2);
        assert_eq!(r.avisos[0], "casca estaca 0.000: polígono horário ignorado");
    }

    /// Polígono do R4 (V2): cadeias colineares, base e talude com ruído de 1e-11 em z.
    fn cadeia_r4() -> Vec<Ponto2> {
        [
            (-23.0, 7.8e-12),
            (-20.0, 8.3e-12),
            (-15.0, 9.1e-12),
            (-10.0, 9.7e-12),
            (-6.5, 9.9e-12),
            (-5.0, 3.0),
            (-3.0, 7.0),
            (-1.5, 10.0),
            (-3.0, 10.0),
            (-5.0, 9.0),
            (-6.5, 8.25),
            (-10.0, 6.5),
            (-15.0, 4.0),
            (-20.0, 1.5),
        ]
        .iter()
        .map(|&(x, z)| Ponto2::novo(x, z))
        .collect()
    }

    #[test]
    fn tampa_com_cadeia_colinear_do_r4_fecha_sem_triangulo_nulo() {
        // V2: nas duas estacas, 1 Ligado, volume de área × 20 e nenhum triângulo degenerado.
        let c = cadeia_r4();
        let r = corpos_de_fatias(&fatias(
            &[0.0, 20.0],
            vec![vec![c.clone()], vec![c.clone()]],
        ));
        assert!(r.avisos.is_empty(), "avisos: {:?}", r.avisos);
        assert_eq!(r.corpos.len(), 1);
        assert_eq!(r.corpos[0].tipo, TipoCorpo::Ligado);
        perto(soma(&r.corpos), area(&c) * 20.0, "V2");
        assert!(fechadas(&r.corpos));
        sem_triangulo_degenerado(&r.corpos);
    }

    #[test]
    fn dois_trapezios_casca_montante_e_jusante_ligam() {
        // V3: dois trapézios (x0 = −4 e +4) em todas as estacas: 2 Ligado, volume 1800.
        let ta = trapezio(4.0, 2.0, 3.0, -4.0);
        let tb = trapezio(4.0, 2.0, 3.0, 4.0);
        let seq = vec![vec![ta.clone(), tb.clone()]; 6];
        let r = corpos_de_fatias(&fatias(&E, seq));
        assert!(r.avisos.is_empty());
        assert_eq!(conta(&r.corpos, TipoCorpo::Ligado), 2);
        perto(soma(&r.corpos), 1800.0, "V3");
        assert!(fechadas(&r.corpos));
        sem_triangulo_degenerado(&r.corpos);
    }

    #[test]
    fn poligonos_fora_de_ordem_sao_pareados_pelo_a() {
        // A ordem da lista não manda: a estaca 0 traz (B, A) e as outras (A, B). Mesmo resultado de V3.
        let ta = trapezio(4.0, 2.0, 3.0, -4.0);
        let tb = trapezio(4.0, 2.0, 3.0, 4.0);
        let mut seq = vec![vec![ta.clone(), tb.clone()]; 6];
        if let Some(primeira) = seq.first_mut() {
            *primeira = vec![tb, ta];
        }
        let r = corpos_de_fatias(&fatias(&E, seq));
        assert_eq!(conta(&r.corpos, TipoCorpo::Ligado), 2);
        perto(soma(&r.corpos), 1800.0, "ordem fora");
        assert!(
            r.corpos
                .iter()
                .filter(|c| c.tipo == TipoCorpo::Ligado)
                .all(|c| (c.estaca_inicial).abs() <= tol::COMPRIMENTO
                    && (c.estaca_final - 100.0).abs() <= tol::COMPRIMENTO)
        );
    }

    /// Par S11 do revisor (V4): a faixa dobra, fecha e tem volume plausível. Não pode ligar.
    fn par_s11() -> (Vec<Ponto2>, Vec<Ponto2>) {
        let a = vec![
            Ponto2::novo(2.098, 4.948),
            Ponto2::novo(0.42, 5.575),
            Ponto2::novo(-1.133, 3.049),
        ];
        let b = vec![
            Ponto2::novo(1.529, 2.012),
            Ponto2::novo(1.678, 3.337),
            Ponto2::novo(1.307, 3.111),
            Ponto2::novo(0.564, 3.776),
            Ponto2::novo(-1.093, 3.577),
        ];
        (a, b)
    }

    #[test]
    fn v4_par_s11_do_revisor_nao_liga() {
        let (a, b) = par_s11();
        let r = corpos_de_fatias(&[
            fatia_em(0.0, (0.0, 0.0), 0.0, vec![a]),
            fatia_em(20.0, (0.0, 20.0), 0.0, vec![b]),
        ]);
        assert!(r.avisos.is_empty());
        assert_eq!(conta(&r.corpos, TipoCorpo::Ligado), 0);
        assert_eq!(conta(&r.corpos, TipoCorpo::Bloco), 2);
    }

    #[test]
    fn v5_s1c_cruza_o_norte_e_divide() {
        // V5 (dados do revisor): azimute 359° → 1° com a zona que divide. Esperado 779,9154749872
        // (1e-6 relativo), 4 blocos, nenhum Ligado. Eixo da estaca 20 e 40 com y ≈ 0 (sem diferença).
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let ta = trapezio(4.0, 2.0, 3.0, -4.0);
        let tb = trapezio(4.0, 2.0, 3.0, 4.0);
        let az0 = 6.265_732_014_659_643;
        let az1 = 0.017_453_292_519_943_295;
        let r = corpos_de_fatias(&[
            fatia_em(0.0, (0.0, 0.0), az0, vec![t.clone()]),
            fatia_em(
                20.0,
                (-0.349_048_128_745_671_2, 19.996_953_903_127_825),
                az1,
                vec![ta, tb],
            ),
            fatia_em(40.0, (0.0, 39.993_907_806_255_65), az1, vec![t]),
        ]);
        assert!(r.avisos.is_empty(), "avisos: {:?}", r.avisos);
        assert_eq!(r.corpos.len(), 4);
        assert_eq!(conta(&r.corpos, TipoCorpo::Ligado), 0);
        let v = soma(&r.corpos);
        assert!(
            (v - 779.915_474_987_2).abs() <= 779.915_474_987_2 * 1e-6,
            "V5: {v:.10}"
        );
        assert!(fechadas(&r.corpos));
    }

    /// Gera `n` pares aleatórios em estrela (C10) e confere cada corpo.
    #[test]
    fn c10_busca_aleatoria_fecha_sem_aviso() {
        const MIN_PARES: usize = 5000;
        const MAX_TENTATIVAS: usize = 400_000;
        const MARGEM_C10: f64 = 0.011;
        let mut estado: u64 = 0x2026_1214;
        let (mut pares, mut tentativas, mut falhas) = (0usize, 0usize, 0usize);
        while pares < MIN_PARES && tentativas < MAX_TENTATIVAS {
            tentativas += 1;
            let n_a = 3 + (sorteio(&mut estado) * 4.0) as usize;
            let n_b = 3 + (sorteio(&mut estado) * 4.0) as usize;
            let (Some(a), Some(b)) = (
                poligono_aleatorio(&mut estado, n_a),
                poligono_aleatorio(&mut estado, n_b),
            ) else {
                continue;
            };
            if !casam(&a, &b) || !simples(&a) || !simples(&b) {
                continue;
            }
            let r = corpos_de_fatias(&fatias(
                &[0.0, 20.0],
                vec![vec![a.clone()], vec![b.clone()]],
            ));
            pares += 1;
            let vt = soma(&r.corpos);
            let (amin, amax) = (area(&a).min(area(&b)), area(&a).max(area(&b)));
            let dentro =
                20.0 * amin * (1.0 - MARGEM_C10) <= vt && vt <= 20.0 * amax * (1.0 + MARGEM_C10);
            let positivos = r.corpos.iter().all(|c| volume_malha(&c.malha) > 0.0);
            if !r.avisos.is_empty() || !fechadas(&r.corpos) || !dentro || !positivos {
                falhas += 1;
            }
        }
        assert!(
            pares >= MIN_PARES,
            "pares = {pares} em {tentativas} tentativas"
        );
        assert_eq!(
            falhas, 0,
            "pares com aviso, abertos, fora da faixa ou não positivos"
        );
    }

    /// Mesmo T e T casam, mas a contagem de polígonos é diferente (1 e 2): nada liga.
    #[test]
    fn contagem_diferente_nao_liga() {
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let longe = vec![
            Ponto2::novo(19.5, 0.0),
            Ponto2::novo(20.5, 0.0),
            Ponto2::novo(20.0, 1.0),
        ];
        let r = corpos_de_fatias(&fatias(&[0.0, 20.0], vec![vec![t.clone()], vec![t, longe]]));
        assert!(r.avisos.is_empty());
        assert_eq!(conta(&r.corpos, TipoCorpo::Ligado), 0);
    }

    /// A faixa entre dois anéis fecha: cada diagonal aparece nos dois sentidos, cada aresta de
    /// anel uma vez.
    fn costura_fecha(pa: &[Ponto2], pb: &[Ponto2]) -> bool {
        let na = pa.len();
        let Ok(tris) = costurar_az(pa, pb) else {
            return false;
        };
        let mut cont: HashMap<(usize, usize), usize> = HashMap::new();
        for t in &tris {
            let v: Vec<usize> = t
                .iter()
                .map(|&p| match p {
                    Ponta::A(i) => i,
                    Ponta::B(j) => na + j,
                })
                .collect();
            for (u, w) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
                *cont.entry((u, w)).or_insert(0) += 1;
            }
        }
        cont.iter().all(|(&(u, w), &q)| {
            let mesmo_anel = (u < na) == (w < na);
            q == 1 && (mesmo_anel || cont.get(&(w, u)) == Some(&1))
        })
    }

    /// Anéis de 3 e 5 vértices (achados por busca): com `j >= j0` no passo final de `a`, a faixa
    /// ficava aberta. A costura certa fecha.
    #[test]
    fn costura_fecha_com_3_e_5_vertices() {
        let a = [
            (-1.7181099992979887, 1.1886804405390259),
            (1.832918288047201, -0.9386412862405045),
            (3.777870184266516, 1.2225262676983801),
        ];
        let b = [
            (3.579745004937634, 5.112185926967062),
            (-1.4045165220113034, 4.724885651041117),
            (-5.314435695101977, 6.441937641677508),
            (0.2309212783305601, -0.9291945512020088),
            (-0.5594268552503573, 0.3990214127224969),
        ];
        let pa: Vec<Ponto2> = a.iter().map(|&(x, z)| Ponto2::novo(x, z)).collect();
        let pb: Vec<Ponto2> = b.iter().map(|&(x, z)| Ponto2::novo(x, z)).collect();
        assert!(costura_fecha(&pa, &pb));
    }

    /// Triângulos da malha como coordenadas exatas (bits), independentes da ordem dos vértices.
    fn triangulos_exatos(m: &MalhaFechada) -> Option<Vec<Vec<(u64, u64, u64)>>> {
        let mut tris: Vec<Vec<(u64, u64, u64)>> = Vec::new();
        for &[i, j, k] in &m.triangulos {
            let mut t: Vec<(u64, u64, u64)> = Vec::new();
            for n in [i, j, k] {
                let p = m.vertices.get(n)?;
                t.push((p.x.to_bits(), p.y.to_bits(), p.z.to_bits()));
            }
            t.sort();
            tris.push(t);
        }
        tris.sort();
        Some(tris)
    }

    #[test]
    fn canonico_torna_a_malha_independente_do_vertice_inicial() {
        // O mesmo trapézio, com o vértice inicial girado em estacas alternadas, gera a mesma malha
        // que sem giro: sem canonizar, a costura pareia cantos diferentes entre estacas vizinhas.
        let t = trapezio(4.0, 2.0, 3.0, -4.0);
        let mut girado = t.clone();
        girado.rotate_left(2);
        let a = corpos_de_fatias(&fatias(&E, vec![vec![t.clone()]; 6]));
        let alternado: Vec<Vec<Vec<Ponto2>>> = (0..6)
            .map(|i| {
                vec![if i % 2 == 0 {
                    t.clone()
                } else {
                    girado.clone()
                }]
            })
            .collect();
        let b = corpos_de_fatias(&fatias(&E, alternado));
        assert!(a.avisos.is_empty());
        assert!(b.avisos.is_empty());
        assert_eq!(a.corpos.len(), 1);
        assert_eq!(b.corpos.len(), 1);
        let (Some(ma), Some(mb)) = (a.corpos.first(), b.corpos.first()) else {
            panic!("corpo ausente");
        };
        assert_eq!(
            triangulos_exatos(&ma.malha),
            triangulos_exatos(&mb.malha),
            "a malha depende do vértice inicial do polígono"
        );
    }

    #[test]
    fn cruzam_ou_tocam_conta_extremo_sobre_o_outro_segmento() {
        // d = (1, 0) cai no interior de ab = (0,0)-(2,0): é toque, mesmo sem cruzamento próprio.
        let a = Ponto2::novo(0.0, 0.0);
        let b = Ponto2::novo(2.0, 0.0);
        let c = Ponto2::novo(1.0, 1.0);
        assert!(cruzam_ou_tocam(a, b, c, Ponto2::novo(1.0, 0.0)));
        // d = (3, 0) está na reta de ab, mas fora do segmento: não toca.
        assert!(!cruzam_ou_tocam(a, b, c, Ponto2::novo(3.0, 0.0)));
    }

    /// Côncavo do caso C8 (`casos2.py`).
    fn concavo_c8() -> Vec<Ponto2> {
        [
            (-6.0, 0.0),
            (6.0, 0.0),
            (2.0, 4.0),
            (1.0, 4.0),
            (1.0, 2.0),
            (-1.0, 2.0),
            (-1.0, 4.0),
            (-2.0, 4.0),
        ]
        .iter()
        .map(|&(x, z)| Ponto2::novo(x, z))
        .collect()
    }

    /// Cada aresta partida em `k` pedaços, com ruído nos pedaços ímpares (como `partir` de
    /// `rev2_dump.rs`; o Q2b do revisor usa `k = 25`).
    fn partido(p: &[Ponto2], k: usize, ruido: f64) -> Vec<Ponto2> {
        let n = p.len();
        let mut out = Vec::new();
        for i in 0..n {
            let (a, b) = (p[i], p[(i + 1) % n]);
            for j in 0..k {
                let t = j as f64 / k as f64;
                let r = if j % 2 == 1 { ruido } else { -ruido * 0.5 };
                let dz = if j == 0 { 0.0 } else { r };
                out.push(Ponto2::novo(
                    a.x + (b.x - a.x) * t,
                    a.y + (b.y - a.y) * t + dz,
                ));
            }
        }
        out
    }

    /// Tampa de um polígono (canônico, como na produção): cada triângulo tem área com sinal
    /// positiva, antes de qualquer inversão, e a soma é a área do polígono.
    fn tampa_mesmo_sentido(p: &[Ponto2]) {
        let p = canonico(p);
        let (extras, tris) = tampa_robusta(&p).unwrap();
        let pts: Vec<Ponto2> = p.iter().chain(extras.iter()).copied().collect();
        let mut soma = 0.0;
        for [i, j, k] in tris {
            let s = 0.5 * cruzamento(pts[i], pts[j], pts[k]);
            assert!(s > 0.0, "triângulo {:?} com área com sinal {s}", [i, j, k]);
            soma += s;
        }
        perto(soma, area(&p), "área da tampa");
    }

    #[test]
    fn tampa_triangulos_do_mesmo_sentido_c8_v2_e_q2b() {
        tampa_mesmo_sentido(&concavo_c8());
        tampa_mesmo_sentido(&cadeia_r4());
        tampa_mesmo_sentido(&partido(&concavo_c8(), 25, tol::AREA * tol::AREA));
    }

    #[test]
    fn sobre_segmento_tolerancia_de_toque_e_tol_area_ao_quadrado() {
        // Segmento de 0,3 m, como o de Q3f: a tolerância de toque é tol::AREA², não tol::AREA
        // nem tol::COMPRIMENTO (revisão 2, I1).
        let t2 = tol::AREA * tol::AREA;
        let a = Ponto2::novo(0.0, 0.0);
        let b = Ponto2::novo(0.3, 0.0);
        assert!(sobre_segmento(a, b, Ponto2::novo(0.15, 0.0), 0.5 * t2));
        assert!(!sobre_segmento(a, b, Ponto2::novo(0.15, 0.0), 2.0 * t2));
        assert!(!sobre_segmento(
            a,
            b,
            Ponto2::novo(0.15, 0.0),
            0.9 * tol::AREA
        ));
        assert!(sobre_segmento(a, b, Ponto2::novo(0.3 + 0.5 * t2, 0.0), 0.0));
        assert!(!sobre_segmento(
            a,
            b,
            Ponto2::novo(0.3 + 2.0 * t2, 0.0),
            0.0
        ));
    }

    /// Q9 (`rev2/dados/Q9_tampa_degenerada_vira_aviso.json`): a estaca 20 tem um polígono de área
    /// 1,3e-6 m², que passa na limpeza e cai na tampa. Sai um aviso; só aquele corpo cai, e o
    /// Bloco que dependia dele também não sai (revisão 2, I3; mata R09).
    #[test]
    fn q9_poligono_degenerado_vira_aviso_e_so_aquele_corpo_cai() {
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let fino = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(1.0, 0.0),
            Ponto2::novo(0.75, tol::AREA * 2.5),
            Ponto2::novo(0.5, tol::AREA * 1.8),
        ];
        let c = corpos_de_fatias(&fatias(
            &[0.0, 10.0, 20.0, 30.0],
            vec![vec![t.clone()], vec![t.clone()], vec![fino], vec![t]],
        ));
        assert_eq!(c.avisos.len(), 1, "avisos: {:?}", c.avisos);
        assert!(c.avisos[0].contains("estaca 20.000"));
        assert!(c.avisos[0].contains("polígono degenerado"));
        assert_eq!(c.corpos.len(), 3);
        assert_eq!(conta(&c.corpos, TipoCorpo::Ligado), 1);
        assert_eq!(conta(&c.corpos, TipoCorpo::Bloco), 2);
        perto(soma(&c.corpos), 420.0, "Q9");
        assert!(fechadas(&c.corpos));
    }

    /// Q3f (`rev2/dados/Q3f_faixa_estreita.json`): faixa de 20 m com 0,2 / 0,3 / 0,2 mm. Tem de
    /// ligar num corpo só, com volume 0,1 m³. Com a tolerância `tol::AREA` (desvio c) saíam 3 blocos
    /// (revisão 2, I1; mata R14).
    #[test]
    fn q3f_faixa_estreita_liga_num_corpo_so() {
        let c = corpos_de_fatias(&fatias(
            &[0.0, 10.0, 20.0],
            vec![
                vec![retangulo(-10.0, 20.0, 0.0002)],
                vec![retangulo(-10.0, 20.0, 0.0003)],
                vec![retangulo(-10.0, 20.0, 0.0002)],
            ],
        ));
        assert!(c.avisos.is_empty(), "avisos: {:?}", c.avisos);
        assert_eq!(c.corpos.len(), 1);
        assert_eq!(conta(&c.corpos, TipoCorpo::Ligado), 1);
        perto(soma(&c.corpos), 0.1, "Q3f");
        assert!(fechadas(&c.corpos));
    }

    /// MG2 (`rev2/mg2b.py`): giro de −0,208730308421455 rad em 0,3797833599471101 m, com os
    /// polígonos A (6 vértices) e B (5). O volume da fatia tem sinal oposto ao do prisma, e o
    /// módulo, o corte do meio e a área do corte passam. Só o sinal recusa o intervalo (revisão 2,
    /// m2; mata R01).
    #[test]
    fn mg2_em_curva_so_o_sinal_do_volume_recusa_a_fatia() {
        let a = vec![
            Ponto2::novo(-1.5142574523818506, -0.6794893832602378),
            Ponto2::novo(1.3316279887455424, 0.4516902291909204),
            Ponto2::novo(0.5343215532112855, 0.35563260536592556),
            Ponto2::novo(1.560478194987824, 1.5150800781120426),
            Ponto2::novo(-3.2623751864385797, 2.9460857137838627),
            Ponto2::novo(-3.7853152387482134, 1.9893528342293927),
        ];
        let b = vec![
            Ponto2::novo(-2.0672018448387797, -0.9005474311808932),
            Ponto2::novo(-2.210917342026169, -0.5453842192710288),
            Ponto2::novo(-2.3859069843582357, 1.4877954877844033),
            Ponto2::novo(-4.558804933077135, 2.1229726820977786),
            Ponto2::novo(-4.332701077590524, -0.5685308306165547),
        ];
        let g: f64 = -0.208730308421455;
        let d: f64 = 0.3797833599471101;
        let q0 = Quadro {
            s: 0.0,
            p: Ponto2::novo(0.0, 0.0),
            az: 0.0,
        };
        let q1 = Quadro {
            s: d,
            p: Ponto2::novo(d * (g / 2.0).sin(), d * (g / 2.0).cos()),
            az: g.rem_euclid(TAU),
        };
        let v = volume_malha(&fatia_bruta(q0, q1, &a, &b).unwrap());
        let vref = volume_malha(&fatia_bruta(q0, q1, &a, &a).unwrap());
        assert!(
            v * vref <= 0.0,
            "os sinais deveriam ser opostos: {v} e {vref}"
        );
        let (a1, a2) = (area(&a), area(&b));
        let dd = vref.abs() / a1.abs();
        assert!(dd * a1.min(a2) * (1.0 - MARGEM_VOLUME) <= v.abs());
        assert!(v.abs() <= dd * a1.max(a2) * (1.0 + MARGEM_VOLUME));
        let meio = corte_do_meio(&a, &b);
        assert!(simples(&meio) && area(&meio) > tol::AREA);
        assert!(!fatia_valida(q0, q1, &a, &b));
    }

    /// G1_005 (`rev2/dados/G1_005.json`): Bloco de um polígono de 13 vértices com giro de ~9° na
    /// meia fatia. Com a faixa costurada em 3D saía torcida (24 pares de triângulos se cruzam).
    /// Protótipo: 3 corpos, 0 Ligado, volume 407,4352157118, sem autointerseção.
    #[test]
    fn g1_005_bloco_em_curva_sem_autointersecao() {
        let estacas = vec![
            fatia_em(
                0.0,
                (0.0, 0.0),
                2.8338902573929046,
                vec![vec![
                    Ponto2::novo(3.5324429913024686, 3.5829923919335283),
                    Ponto2::novo(2.85515622250331, 3.9715370625231623),
                    Ponto2::novo(2.225706337586897, 4.393585523860873),
                    Ponto2::novo(1.6389062947534578, 4.4240165301116035),
                    Ponto2::novo(0.9174409780582579, 4.6771142369581495),
                    Ponto2::novo(-0.05904900526876622, 4.521859342141007),
                    Ponto2::novo(-0.5816634532225784, 3.6244722217846395),
                    Ponto2::novo(0.11700418820079195, 2.835249375955436),
                    Ponto2::novo(0.5870077830358977, 2.2817711822463504),
                    Ponto2::novo(1.2794648530187842, 1.7764563484591944),
                    Ponto2::novo(1.9506080794566447, 1.560736396186692),
                    Ponto2::novo(2.4209898533140106, 2.332927897585588),
                    Ponto2::novo(3.750909467334505, 2.378003854079188),
                ]],
            ),
            fatia_em(
                16.212401027229298,
                (7.020452698855002, -14.613527670307574),
                2.5535923287919635,
                vec![vec![
                    Ponto2::novo(1.6531470111023294, 4.81636549531994),
                    Ponto2::novo(-0.23346622819721907, 6.842726459799357),
                    Ponto2::novo(-2.405949448005629, 6.278105192279845),
                    Ponto2::novo(-4.656223297630561, 4.881079730917462),
                    Ponto2::novo(-3.1884298781996807, 3.0215981598219255),
                    Ponto2::novo(-1.6133079672399702, 1.2199789273921748),
                    Ponto2::novo(0.8184276165843811, 1.227678766848665),
                ]],
            ),
            fatia_em(
                26.305431845844367,
                (13.501288125932943, -22.350971904203224),
                2.3350981871988203,
                vec![vec![
                    Ponto2::novo(0.8206627409838081, 4.29497853085512),
                    Ponto2::novo(0.3883348199175525, 4.9885004776129795),
                    Ponto2::novo(-0.40288279957886486, 5.830862363835882),
                    Ponto2::novo(-1.3933904444281566, 5.779535123777763),
                    Ponto2::novo(-2.5022442759788115, 5.407377073657142),
                    Ponto2::novo(-2.6274215919313906, 4.479457847802963),
                    Ponto2::novo(-2.561039869198785, 3.380333963272281),
                    Ponto2::novo(-1.8643539210580005, 3.055714735465841),
                    Ponto2::novo(-1.0863366482451522, 2.46165904405364),
                    Ponto2::novo(0.15140397110130532, 2.349668371307243),
                    Ponto2::novo(-0.011521151946729646, 3.498232842341115),
                ]],
            ),
            fatia_em(
                43.472476579564585,
                (24.445520924437847, -35.57712755660958),
                2.565552485907538,
                vec![],
            ),
            fatia_em(
                50.186625032245416,
                (27.35366295109079, -41.62878017365985),
                2.8216935777964647,
                vec![vec![
                    Ponto2::novo(2.9118073555992283, 3.535983320998027),
                    Ponto2::novo(2.986714444520463, 5.6940997861570075),
                    Ponto2::novo(0.9523253929092231, 6.5106738514361915),
                    Ponto2::novo(-0.6433538035505516, 6.311781090281119),
                    Ponto2::novo(-2.4819045974202494, 5.482710306923897),
                    Ponto2::novo(-1.795111046972703, 3.6392733065086325),
                    Ponto2::novo(-3.64758345589019, 2.014979319863185),
                    Ponto2::novo(-2.417712855490412, -0.1031773476335549),
                    Ponto2::novo(-0.06570814218227367, 1.0709438872473473),
                    Ponto2::novo(1.1546294479148806, 1.6406574282833672),
                    Ponto2::novo(3.8495429708001434, 0.8933253249735542),
                ]],
            ),
        ];
        let r = corpos_de_fatias(&estacas);
        assert!(r.avisos.is_empty(), "avisos: {:?}", r.avisos);
        assert_eq!(r.corpos.len(), 3);
        assert_eq!(conta(&r.corpos, TipoCorpo::Ligado), 0);
        perto(soma(&r.corpos), 407.4352157118, "G1_005");
        assert!(fechadas(&r.corpos));
        for c in &r.corpos {
            assert_eq!(
                autointersecoes(&c.malha),
                0,
                "autointerseção no corpo {:.4}..{:.4}",
                c.estaca_inicial,
                c.estaca_final
            );
        }
    }

    /// Caixa (mínimo e máximo por eixo) de um triângulo da malha.
    fn caixa_do_triangulo(m: &MalhaFechada, t: [usize; 3]) -> ([f64; 3], [f64; 3]) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for k in t {
            let p = m.vertices[k];
            for (e, v) in [p.x, p.y, p.z].into_iter().enumerate() {
                lo[e] = lo[e].min(v);
                hi[e] = hi[e].max(v);
            }
        }
        (lo, hi)
    }

    /// O segmento `p0 p1` cruza o interior do triângulo `abc` (estrito; só para os testes, como
    /// `_seg_tri` do oráculo do revisor).
    fn segmento_cruza_triangulo(
        p0: [f64; 3],
        p1: [f64; 3],
        a: [f64; 3],
        b: [f64; 3],
        c: [f64; 3],
    ) -> bool {
        let eps = 1e-9;
        let sub = |u: [f64; 3], w: [f64; 3]| [u[0] - w[0], u[1] - w[1], u[2] - w[2]];
        let cross = |u: [f64; 3], w: [f64; 3]| {
            [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ]
        };
        let dot = |u: [f64; 3], w: [f64; 3]| u[0] * w[0] + u[1] * w[1] + u[2] * w[2];
        let n = cross(sub(b, a), sub(c, a));
        let nn = dot(n, n).sqrt();
        if nn < tol::AREA * tol::AREA {
            return false;
        }
        let d0 = dot(n, sub(p0, a)) / nn;
        let d1 = dot(n, sub(p1, a)) / nn;
        if d0 * d1 >= 0.0 || d0.abs() < eps || d1.abs() < eps {
            return false;
        }
        let t = d0 / (d0 - d1);
        let x = [
            p0[0] + t * (p1[0] - p0[0]),
            p0[1] + t * (p1[1] - p0[1]),
            p0[2] + t * (p1[2] - p0[2]),
        ];
        let s1 = dot(n, cross(sub(b, a), sub(x, a)));
        let s2 = dot(n, cross(sub(c, b), sub(x, b)));
        let s3 = dot(n, cross(sub(a, c), sub(x, c)));
        let lim = eps * nn;
        (s1 > lim && s2 > lim && s3 > lim) || (s1 < -lim && s2 < -lim && s3 < -lim)
    }

    /// Pares de triângulos da malha em que uma aresta de um cruza o outro. Pares com dois vértices
    /// comuns ficam de fora; a caixa de cada triângulo filtra os pares antes (só para os testes).
    fn autointersecoes(m: &MalhaFechada) -> usize {
        let tris = &m.triangulos;
        let coord = |k: usize| {
            let p = m.vertices[k];
            [p.x, p.y, p.z]
        };
        let cruza = |tri: [usize; 3], alvo: [usize; 3], comuns: &[usize]| {
            (0..3).any(|x| {
                let (u, w) = (tri[x], tri[(x + 1) % 3]);
                if comuns.contains(&u) || comuns.contains(&w) {
                    return false;
                }
                segmento_cruza_triangulo(
                    coord(u),
                    coord(w),
                    coord(alvo[0]),
                    coord(alvo[1]),
                    coord(alvo[2]),
                )
            })
        };
        let mut n = 0;
        for i in 0..tris.len() {
            for j in (i + 1)..tris.len() {
                let (ta, tb) = (tris[i], tris[j]);
                let (la, ha) = caixa_do_triangulo(m, ta);
                let (lb, hb) = caixa_do_triangulo(m, tb);
                let sobrepoe = (0..3).all(|e| la[e] <= hb[e] + 1e-9 && lb[e] <= ha[e] + 1e-9);
                if !sobrepoe {
                    continue;
                }
                let comuns: Vec<usize> = ta.iter().copied().filter(|k| tb.contains(k)).collect();
                if comuns.len() >= 2 {
                    continue;
                }
                if cruza(ta, tb, &comuns) || cruza(tb, ta, &comuns) {
                    n += 1;
                }
            }
        }
        n
    }

    /// Série de `n` estacas de 1 m (0 a n−1), com o mesmo polígono do material "casca" em todas.
    fn serie_1m(n: usize, poli: &[Ponto2]) -> Vec<Fatia> {
        let estacas: Vec<f64> = (0..n).map(|k| k as f64).collect();
        let seq: Vec<Vec<Vec<Ponto2>>> = estacas.iter().map(|_| vec![poli.to_vec()]).collect();
        fatias(&estacas, seq)
    }

    /// Seção `k` de um arco de raio `r`, com passo de `passo` m ao longo do arco e azimute
    /// tangente (o eixo gira no sentido anti-horário).
    fn fatia_arco(k: usize, r: f64, passo: f64, polis: Vec<Vec<Ponto2>>) -> Fatia {
        let phi = k as f64 * passo / r;
        fatia_em(
            k as f64 * passo,
            (r * phi.cos(), r * phi.sin()),
            (-phi).rem_euclid(TAU),
            polis,
        )
    }

    /// Sequência da C4 (zona que divide em duas e volta), usada nos testes de partição.
    fn sequencia_c4() -> Vec<Fatia> {
        let t = trapezio(10.0, 4.0, 3.0, 0.0);
        let ta = trapezio(4.0, 2.0, 3.0, -4.0);
        let tb = trapezio(4.0, 2.0, 3.0, 4.0);
        let seq = vec![
            vec![t.clone()],
            vec![t.clone()],
            vec![t.clone()],
            vec![ta, tb],
            vec![t.clone()],
            vec![t],
        ];
        fatias(&E, seq)
    }

    /// Blocos de um conjunto: estacas e volume de cada um, na ordem em que saem.
    fn blocos(corpos: &[CorpoZona]) -> Vec<(f64, f64, f64)> {
        corpos
            .iter()
            .filter(|c| c.tipo == TipoCorpo::Bloco)
            .map(|c| (c.estaca_inicial, c.estaca_final, volume_malha(&c.malha)))
            .collect()
    }

    #[test]
    fn p1_particao_conta_vertices_emenda_e_volume() {
        let fat = serie_1m(101, &trapezio(12.0, 4.0, 6.0, 0.0));
        let c = corpos_de_fatias_limitado(&fat, 40).corpos;
        // 14 segmentos de 8 anéis (7 m) e o último de 3 anéis (98 a 100): 15 corpos.
        assert_eq!(c.len(), 15);
        assert_eq!(conta(&c, TipoCorpo::Ligado), 15);
        for (k, corpo) in c.iter().enumerate().take(14) {
            assert!((corpo.estaca_inicial - 7.0 * k as f64).abs() <= 1e-9);
            assert!((corpo.estaca_final - 7.0 * (k + 1) as f64).abs() <= 1e-9);
            assert_eq!(corpo.malha.vertices.len(), 32);
        }
        let ultimo = c.last().expect("há corpos");
        assert!((ultimo.estaca_inicial - 98.0).abs() <= 1e-9);
        assert!((ultimo.estaca_final - 100.0).abs() <= 1e-9);
        assert_eq!(ultimo.malha.vertices.len(), 12);
        // Nenhum corpo passa de 40 vértices.
        assert!(c.iter().all(|x| x.malha.vertices.len() <= 40));
        // Volume: a soma dos segmentos é o do corpo único (48 m² × 100 m).
        let unico = corpos_de_fatias(&fat).corpos;
        assert_eq!(unico.len(), 1);
        assert!((soma(&c) - 4800.0).abs() <= 1e-6, "soma = {}", soma(&c));
        assert!((soma(&c) - soma(&unico)).abs() <= 1e-6);
        // Emenda: a estaca final de um segmento é a inicial do seguinte; todos fechados.
        assert!(c.windows(2).all(|w| matches!(
            w,
            [x, y] if (x.estaca_final - y.estaca_inicial).abs() <= 1e-9
        )));
        assert!(fechadas(&c));
    }

    #[test]
    fn p2_sem_limite_da_o_mesmo_resultado_que_a_montagem_antiga() {
        // Valores fixos, medidos na montagem sem limite (`usize::MAX`) antes desta rodada: o
        // resultado não pode mudar. Caso c4 (zona que divide em duas e volta).
        let c4 = corpos_de_fatias_limitado(&sequencia_c4(), usize::MAX);
        assert!(c4.avisos.is_empty(), "{:?}", c4.avisos);
        let esperado_c4: [(TipoCorpo, f64, f64, usize, usize, f64); 6] = [
            (TipoCorpo::Ligado, 0.0, 40.0, 12, 20, 840.0),
            (TipoCorpo::Bloco, 40.0, 50.0, 8, 12, 210.0),
            (TipoCorpo::Bloco, 50.0, 70.0, 12, 20, 180.0),
            (TipoCorpo::Bloco, 50.0, 70.0, 12, 20, 180.0),
            (TipoCorpo::Ligado, 80.0, 100.0, 8, 12, 420.0),
            (TipoCorpo::Bloco, 70.0, 80.0, 8, 12, 210.0),
        ];
        confere_resumo(&c4.corpos, &esperado_c4);

        // Caso P1: trapézio de 101 estacas (0 a 100), sem limite: um corpo só.
        let p1 =
            corpos_de_fatias_limitado(&serie_1m(101, &trapezio(12.0, 4.0, 6.0, 0.0)), usize::MAX);
        assert!(p1.avisos.is_empty(), "{:?}", p1.avisos);
        let esperado_p1: [(TipoCorpo, f64, f64, usize, usize, f64); 1] =
            [(TipoCorpo::Ligado, 0.0, 100.0, 404, 804, 4800.0)];
        confere_resumo(&p1.corpos, &esperado_p1);
    }

    /// Compara, corpo a corpo, o tipo, as estacas, nº de vértices, nº de triângulos e volume com
    /// os valores fixos (volume com tolerância relativa de 1e-9).
    fn confere_resumo(
        medidos: &[CorpoZona],
        esperados: &[(TipoCorpo, f64, f64, usize, usize, f64)],
    ) {
        assert_eq!(medidos.len(), esperados.len(), "nº de corpos");
        for (x, e) in medidos.iter().zip(esperados) {
            assert_eq!(x.tipo, e.0);
            assert!(
                (x.estaca_inicial - e.1).abs() <= 1e-9,
                "{}",
                x.estaca_inicial
            );
            assert!((x.estaca_final - e.2).abs() <= 1e-9, "{}", x.estaca_final);
            assert_eq!(x.malha.vertices.len(), e.3, "vértices");
            assert_eq!(x.malha.triangulos.len(), e.4, "triângulos");
            perto(volume_malha(&x.malha), e.5, "volume");
        }
    }

    #[test]
    fn p3_limite_menor_que_dois_aneis_da_um_corpo_de_dois_aneis_cada() {
        let fat = serie_1m(11, &trapezio(12.0, 4.0, 6.0, 0.0));
        let c = corpos_de_fatias_limitado(&fat, 4).corpos;
        assert_eq!(c.len(), 10);
        assert_eq!(conta(&c, TipoCorpo::Ligado), 10);
        assert!(c.iter().all(|x| x.malha.vertices.len() == 8));
        assert!(
            c.iter()
                .all(|x| (x.estaca_final - x.estaca_inicial - 1.0).abs() <= 1e-9)
        );
        assert!(fechadas(&c));
    }

    #[test]
    fn p4_bloco_nao_parte_com_limite() {
        let sem = corpos_de_fatias(&sequencia_c4()).corpos;
        let com = corpos_de_fatias_limitado(&sequencia_c4(), 4).corpos;
        let (b_sem, b_com) = (blocos(&sem), blocos(&com));
        assert_eq!(b_sem.len(), 4);
        assert_eq!(b_sem.len(), b_com.len());
        for (x, y) in b_sem.iter().zip(&b_com) {
            assert!((x.0 - y.0).abs() <= 1e-9 && (x.1 - y.1).abs() <= 1e-9);
            assert!((x.2 - y.2).abs() <= 1e-9);
        }
        // O limite só mexe nos Ligados: o trecho 0 a 40 m (3 anéis, a cada 20 m) vira 2 corpos e o
        // trecho 80 a 100 m (2 anéis) continua 1 corpo. Sem limite são 2 Ligados.
        assert_eq!(conta(&com, TipoCorpo::Ligado), 3);
        assert_eq!(conta(&sem, TipoCorpo::Ligado), 2);
        assert!(fechadas(&com));
    }

    #[test]
    fn p6_anel_de_custo_variavel_corta_pela_soma_dos_vertices() {
        assert_eq!(
            segmentos(&[4, 4, 6, 6, 4], 22),
            vec![(0, 1), (1, 2), (2, 3), (3, 4)]
        );
        assert_eq!(segmentos(&[1, 2, 3], usize::MAX), vec![(0, 2)]);
        // O 2º anel entra mesmo sem caber: 6 + 6 + 6 + 6 > 10, e o segmento sai (0, 1).
        assert_eq!(segmentos(&[6, 6], 10), vec![(0, 1)]);

        let quad = trapezio(12.0, 4.0, 6.0, 0.0);
        let hexa = vec![
            Ponto2::novo(-6.0, 0.0),
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(6.0, 0.0),
            Ponto2::novo(2.0, 6.0),
            Ponto2::novo(0.0, 6.0),
            Ponto2::novo(-2.0, 6.0),
        ];
        let seq = vec![
            vec![quad.clone()],
            vec![quad.clone()],
            vec![hexa.clone()],
            vec![hexa],
            vec![quad],
        ];
        let fat = fatias(&[0.0, 1.0, 2.0, 3.0, 4.0], seq);
        let saida = corpos_de_fatias_limitado(&fat, 22);
        assert!(saida.avisos.is_empty(), "{:?}", saida.avisos);
        let faixas: Vec<(f64, f64)> = saida
            .corpos
            .iter()
            .map(|c| (c.estaca_inicial, c.estaca_final))
            .collect();
        assert_eq!(faixas, vec![(0.0, 1.0), (1.0, 2.0), (2.0, 3.0), (3.0, 4.0)]);
        assert!(saida.corpos.iter().all(|c| c.tipo == TipoCorpo::Ligado));
        assert!(fechadas(&saida.corpos));
    }

    #[test]
    fn c1_reta_nao_tem_curva() {
        let t = trapezio(12.0, 4.0, 6.0, 0.0);
        let fat: Vec<Fatia> = (0..5)
            .map(|k| fatia_em(k as f64, (0.0, k as f64), 0.0, vec![t.clone()]))
            .collect();
        assert!(curvas_de_fatias(&fat).is_empty());
    }

    #[test]
    fn c2_arco_r10_duas_curvas_com_raio_da_corda() {
        let t = trapezio(24.0, 4.0, 6.0, 0.0); // |a| máximo 12
        let fat: Vec<Fatia> = (0..3)
            .map(|k| fatia_arco(k, 10.0, 5.0, vec![t.clone()]))
            .collect();
        let c = curvas_de_fatias(&fat);
        assert_eq!(c.len(), 2, "{c:?}");
        // Corda 2·10·sen(0,25) = 4,9481 m, giro de 0,5 rad: raio = 9,896 m.
        let raio = 2.0 * 10.0 * 0.25_f64.sin() / 0.5;
        for item in &c {
            assert_eq!(item.material, "casca");
            assert!(item.raio >= 9.85 && item.raio <= 9.95, "{item:?}");
            assert!((item.raio - raio).abs() <= 1e-9, "{item:?}");
            assert!((item.meia_largura - 12.0).abs() <= 1e-9, "{item:?}");
        }
        assert!((c[0].estaca_inicial - 0.0).abs() <= 1e-9);
        assert!((c[0].estaca_final - 5.0).abs() <= 1e-9);
        assert!((c[1].estaca_inicial - 5.0).abs() <= 1e-9);
        assert!((c[1].estaca_final - 10.0).abs() <= 1e-9);
    }

    #[test]
    fn c2b_meia_largura_vem_das_duas_secoes() {
        // A 1ª seção tem |a| máximo 8; a 2ª, 12. A meia largura do intervalo é 12.
        let fat = vec![
            fatia_arco(0, 10.0, 5.0, vec![trapezio(16.0, 4.0, 6.0, 0.0)]),
            fatia_arco(1, 10.0, 5.0, vec![trapezio(24.0, 4.0, 6.0, 0.0)]),
        ];
        let c = curvas_de_fatias(&fat);
        assert_eq!(c.len(), 1, "{c:?}");
        assert!((c[0].meia_largura - 12.0).abs() <= 1e-9, "{:?}", c[0]);
    }

    #[test]
    fn c3_arco_r200_nao_tem_curva() {
        let t = trapezio(24.0, 4.0, 6.0, 0.0);
        let fat: Vec<Fatia> = (0..3)
            .map(|k| fatia_arco(k, 200.0, 5.0, vec![t.clone()]))
            .collect();
        assert!(curvas_de_fatias(&fat).is_empty());
    }

    #[test]
    fn c4_normaliza_o_giro_ao_cruzar_o_norte() {
        // 359° e 1°: giro de 2°, raio ≈ 143 m > 12 m. Sem normalizar, o giro seria 358°.
        let t = trapezio(24.0, 4.0, 6.0, 0.0);
        let fat = vec![
            fatia_em(0.0, (0.0, 0.0), 359f64.to_radians(), vec![t.clone()]),
            fatia_em(5.0, (0.0, 5.0), 1f64.to_radians(), vec![t]),
        ];
        assert!(curvas_de_fatias(&fat).is_empty());
    }

    #[test]
    fn c5_material_so_numa_secao_nao_gera_curva() {
        let t = trapezio(24.0, 4.0, 6.0, 0.0);
        let mut primeira = fatia_arco(0, 10.0, 5.0, vec![t.clone()]);
        primeira.poligonos.push(PoligonosMaterial {
            material: "X".to_string(),
            poligonos: vec![t.clone()],
        });
        let fat = vec![primeira, fatia_arco(1, 10.0, 5.0, vec![t])];
        let c = curvas_de_fatias(&fat);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].material, "casca");
    }

    #[test]
    fn c6_estaca_repetida_com_azimute_diferente_nao_gera_curva_falsa() {
        // Duas seções na mesma estaca (a 1e-5 m, abaixo de tol::COMPRIMENTO) com azimutes
        // diferentes, antes e depois de um vértice do eixo. Sem o filtro, o par (estaca 0, estaca
        // repetida) tem d = 0 e daria um raio 0 falso; o par válido (0 a 5) não gira.
        let t = trapezio(24.0, 4.0, 6.0, 0.0);
        let fat = vec![
            fatia_em(0.0, (0.0, 0.0), 0.0, vec![t.clone()]),
            fatia_em(1e-5, (0.0, 0.0), 0.5, vec![t.clone()]),
            fatia_em(5.0, (0.0, 5.0), 0.0, vec![t]),
        ];
        assert!(curvas_de_fatias(&fat).is_empty());
    }

    #[test]
    fn c7_raio_igual_a_meia_largura_entra_na_fronteira() {
        // Giro de 0,5 rad (exato em ponto flutuante) sobre 6 m: raio = 6 / 0,5 = 12, igual à meia
        // largura (|a| = 12 nas duas seções). A fronteira entra: é `<=`.
        let t = trapezio(24.0, 4.0, 6.0, 0.0);
        let fat = vec![
            fatia_em(0.0, (0.0, 0.0), 0.0, vec![t.clone()]),
            fatia_em(6.0, (0.0, 6.0), 0.5, vec![t]),
        ];
        let c = curvas_de_fatias(&fat);
        assert_eq!(c.len(), 1, "{c:?}");
        assert!((c[0].raio - 12.0).abs() <= 1e-9, "{:?}", c[0]);
        assert!((c[0].meia_largura - 12.0).abs() <= 1e-9, "{:?}", c[0]);
    }
}

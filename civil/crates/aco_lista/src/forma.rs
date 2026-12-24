//! Forma do concreto do IFC (Parte 6D1): reconhece se um sólido de faces planas é prisma reto (caixa ou
//! extrusão de polígono), propõe a receita (pilar, viga, parede ou laje) e entrega as medidas e a pose
//! prontas para as receitas de armação: [`crate::peca::armar_prisma`], [`crate::peca_malha::armar_parede`]
//! e [`crate::peca_malha::armar_laje`].
//!
//! Tradução, função a função, do protótipo do diretor (`prototipo/forma.py`, fora do repositório, versão 3),
//! que é a especificação: as mesmas comparações, na mesma ordem (a ordem decide o motivo da recusa e os
//! desempates). O sentido das faces e dos laços não é confiável e nada depende dele. Tudo é calculado em
//! coordenadas locais (subtrai-se o 1º ponto do sólido) antes de qualquer produto, por causa do UTM.
//!
//! Proposta de receita para a caixa, com `dv` a medida do eixo mais vertical, `dh1` a do horizontal mais
//! comprido e `dh2` a do outro. `a ≥ b` aqui é `a ≥ b·(1 − 1e-6)` (folga relativa, para que a peça na
//! fronteira caia sempre do mesmo lado). Regras, na ordem (a 1ª que vale decide):
//!
//! | # | Condição | Receita |
//! |---|---|---|
//! | 1 | `dv ≥ 3·dh1`, ou `dv ≥ 2·dh1` com `dh1 < 5·dh2` (seção alongada) | pilar |
//! | 2 | `dh2 ≥ 3·dv` | laje |
//! | 3 | `dh1 ≥ 3·max(dv, dh2)` e `dv ≤ 5·dh2` (razão 5 exata é viga) | viga |
//! | 4 | nenhuma acima: `dh2 ≥ dv` → laje; senão parede | laje ou parede |
//!
//! Prisma que não é caixa: laje se o comprimento não passa do menor lado do contorno; senão nenhuma receita
//! (`None`).
//!
//! Aberturas ([`PrismaReto::com_aberturas`]), em três passos: (1) as que tocam a placa são projetadas, na
//! ordem; (2) ENTALHES primeiro, em passadas enquanto alguma pendente tocar o contorno (a que só encosta por
//! fora, ou está fora sem tocar, é descartada; a que cobre a peça é erro); (3) FUROS depois, na ordem da
//! lista, e furo igual a um que a placa já tem é ignorado. O entalhe sai de 10 a 40 µm maior que a abertura:
//! é alargado de 10 µm e, se o cruzamento cai em posição degenerada, repete com 2, 3 e 4 vezes esse alargamento.
//!
//! Limites:
//! - não confere se o sólido é fechado (sem uma face lateral ainda é reconhecido);
//! - a tampa tem de ser UMA face (tampa triangulada não é reconhecida por aquele eixo);
//! - prisma comprido que não é caixa (seção qualquer extrudada ao longo do comprimento) não tem receita
//!   (`None`), salvo quando o comprimento não passa do menor lado (laje);
//! - parede com recorte no contorno (porta rente ao pé) é proposta como laje: é uma placa em pé;
//! - abertura que não atravessa a espessura é erro (`NaoAtravessa`), e quem chama decide; porta rente ao pé
//!   não é erro: vira entalhe;
//! - vão no vazio de uma peça em L, dentro da caixa do contorno e sem atravessar, ainda é recusado
//!   («não atravessa»); duas janelas encostadas, que não tocam a borda, continuam recusadas (`TocaOutroFuro`);
//! - porta ou janela repetida é ignorada (furo igual, a menos de 2 µm, não entra de novo);
//! - seção fora do esquadro por mais de 1e-6 (cosseno de canto) sai como prisma, sem receita de caixa;
//!   coordenada arredondada a 1 µm não serve;
//! - eixo a 45° exatos é empate entre vertical e horizontal: a proposta cai de um lado ou do outro;
//! - mureta baixa e comprida (6 × 1,2 × 0,3 m) é proposta como viga; a de 6 × 0,3 × 0,3 m também é viga;
//! - tira fina: só é recusada na armação quando a tira é a peça inteira; tira ao lado de furo ou de porta
//!   arma normalmente, sem barra nela;
//! - a classe do IFC não entra na proposta (só a forma e as proporções).
//!
//! Tolerâncias, todas em [`civil_base::tol`]: `PLANO_FORMA` (1 µm), `ANGULO_FORMA`, `AREA_FACE_FORMA`,
//! `COMPRIMENTO` (largura mínima e comprimento mínimo), `EMPATE_FORMA` (empate e folga das regras) e
//! `ALARGA_ABERTURA_FORMA` (10 µm, alargamento da abertura para achar o entalhe).

use std::f64::consts::FRAC_1_SQRT_2;
use std::fmt;

use civil_base::{Ponto2, tol};

use crate::concreto::SolidoConcreto;
use crate::malha::PlanoMalha;
use crate::peca::{PoseDoPrisma, Prisma};
use crate::peca_malha::{Laje, Parede, PoseDaPeca};

/// Tolerância de plano: vértice no plano de uma tampa e pontos iguais, em metros.
const TOL_PLANO: f64 = tol::PLANO_FORMA;
/// Tolerância angular: seno (paralelo) ou cosseno (perpendicular), adimensional.
const TOL_ANG: f64 = tol::ANGULO_FORMA;
/// Área mínima de face ou de tampa, em metros quadrados.
const AREA_MIN: f64 = tol::AREA_FACE_FORMA;
/// Comprimento mínimo do prisma e da largura da caixa do contorno em `u` e em `v`, em metros.
const COMP_MIN: f64 = tol::COMPRIMENTO;
/// Componente de eixo que conta como zero na regra do sinal canônico (a mesma de [`TOL_ANG`]).
const TOL_SINAL: f64 = tol::ANGULO_FORMA;
/// Empate relativo entre medidas e folga das regras da proposta (adimensional).
const TOL_EMPATE: f64 = tol::EMPATE_FORMA;
/// Quanto a abertura convexa é alargada para achar o entalhe na borda, em metros.
const ALARGA: f64 = tol::ALARGA_ABERTURA_FORMA;
/// Cosseno de 45°: abaixo disto o eixo do prisma não é quase vertical.
const COS45: f64 = FRAC_1_SQRT_2;

/// Vetor 3D (metros), uso interno.
type V3 = [f64; 3];

/// Motivo pelo qual um sólido não é prisma reto. O texto de cada variante é fixo ([`fmt::Display`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NaoReconhecido {
    /// Sólido sem faces ou sem pontos.
    SolidoVazio,
    /// Alguma coordenada é NaN ou infinita.
    CoordenadaNaoFinita,
    /// Face com menos de três pontos no laço de fora, ou com área menor que o mínimo.
    FaceSemArea,
    /// Face que não é paralela nem perpendicular à direção do prisma.
    FaceInclinada,
    /// As duas tampas estão a menos de `tol::COMPRIMENTO` uma da outra, ou a caixa do contorno tem
    /// largura menor que isso em `u` ou em `v`.
    SolidoSemEspessura,
    /// Algum vértice não está em nenhuma das duas tampas.
    VerticeForaDasTampas,
    /// Não há exatamente uma tampa em cada extremo (uma tampa dividida em duas faces, por exemplo).
    TampaEmVariasFaces,
    /// Menos de três faces laterais.
    PoucasFacesLaterais,
    /// Não é prisma reto em nenhuma direção (só ocorre se nenhuma direção foi testada).
    NaoEPrismaReto,
    /// A tampa não tem contorno útil: largura menor que `tol::COMPRIMENTO` na tampa escolhida como eixo,
    /// área nula ou menos de três pontos.
    TampaDegenerada,
    /// As duas tampas têm laços diferentes (um vértice de uma não tem par na outra).
    TampasDiferentes,
}

impl fmt::Display for NaoReconhecido {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SolidoVazio => "sólido vazio",
            Self::CoordenadaNaoFinita => "coordenada não finita",
            Self::FaceSemArea => "face sem área",
            Self::FaceInclinada => "face inclinada",
            Self::SolidoSemEspessura => "sólido sem espessura",
            Self::VerticeForaDasTampas => "vértice fora das duas tampas",
            Self::TampaEmVariasFaces => "tampa em mais de uma face",
            Self::PoucasFacesLaterais => "menos de três faces laterais",
            Self::NaoEPrismaReto => "não é prisma reto",
            Self::TampaDegenerada => "tampa degenerada",
            Self::TampasDiferentes => "tampas diferentes",
        })
    }
}

impl std::error::Error for NaoReconhecido {}

/// Caixa reta: centro, três eixos unitários perpendiculares e as três medidas, em metros.
#[derive(Debug, Clone, PartialEq)]
pub struct Caixa {
    /// Centro da caixa, em metros, no mundo.
    pub centro_m: [f64; 3],
    /// Eixos unitários da caixa (perpendiculares entre si), no mundo.
    pub eixos: [[f64; 3]; 3],
    /// Medidas ao longo de cada eixo, em metros.
    pub medidas_m: [f64; 3],
}

/// Prisma reto: a origem e a base `(u, v, w)` no mundo, o comprimento ao longo de `w`, o contorno da
/// tampa de baixo em `(u, v)` (anti-horário, a partir do menor `x`) e os furos, todos em metros.
#[derive(Debug, Clone, PartialEq)]
pub struct PrismaReto {
    /// Canto `(umin, vmin)` da caixa do contorno, na tampa de baixo (`dmin`), em metros, no mundo. Em
    /// contorno que não é retângulo esse canto pode não ser ponto da peça.
    pub origem_m: [f64; 3],
    /// Eixo unitário `u` do plano da tampa.
    pub u: [f64; 3],
    /// Eixo unitário `v` do plano da tampa, `v = w × u`.
    pub v: [f64; 3],
    /// Eixo unitário da extrusão (para cima quando o eixo é quase vertical).
    pub w: [f64; 3],
    /// Comprimento da extrusão, em metros.
    pub comprimento_m: f64,
    /// Contorno externo, em metros, no plano `(u, v)` a partir da origem.
    pub contorno_m: Vec<[f64; 2]>,
    /// Furos, em metros, no mesmo plano, ordenados pelo 1º vértice (grade de 1 µm).
    pub furos_m: Vec<Vec<[f64; 2]>>,
}

/// Forma reconhecida: caixa ou prisma reto.
#[derive(Debug, Clone, PartialEq)]
pub enum Forma {
    /// Caixa reta: prisma de contorno retângulo (quatro cantos retos) e sem furos.
    Caixa(Caixa),
    /// Prisma reto de contorno qualquer (paralelogramo, L, trapézio, com furos ou não).
    Prisma(PrismaReto),
}

/// Receita proposta para a forma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceitaProposta {
    /// Pilar: a caixa é alta e fina.
    Pilar,
    /// Viga: a caixa é comprida na horizontal e alta.
    Viga,
    /// Parede: a caixa é comprida e fina, com altura própria.
    Parede,
    /// Laje: a peça é chata (espessura pequena frente ao plano).
    Laje,
}

/// Motivo pelo qual uma abertura não serve como furo ou entalhe da placa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AberturaNaoServe {
    /// A abertura não é prisma reto.
    NaoEPrismaReto,
    /// A abertura não tem eixo paralelo ao da peça.
    Inclinada,
    /// A abertura é um prisma com furo próprio.
    ComFuro,
    /// A abertura não atravessa a espessura inteira da peça.
    NaoAtravessa,
    /// A abertura toca a borda da peça em posição que não dá entalhe: um vértice da peça, ou um vértice da
    /// abertura já alargada, cai em cima do outro contorno nas quatro tentativas (1×, 2×, 3× e 4× o
    /// alargamento); ou a abertura não é convexa, tem menos de 3 pontos ou tem coordenada não finita.
    NaBorda,
    /// A abertura toca outro furo da peça (ou, depois de um entalhe, um furo deixou de estar dentro).
    TocaOutroFuro,
    /// A abertura cobre a peça inteira: a peça está dentro dela.
    CobreAPeca,
    /// A abertura cruza a borda da peça em mais de duas posições: partiria a peça (também sai quando
    /// sobraria um polígono só, com 4 cruzamentos).
    ParteAPeca,
}

impl fmt::Display for AberturaNaoServe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NaoEPrismaReto => "abertura que não é prisma reto",
            Self::Inclinada => "abertura inclinada em relação à peça",
            Self::ComFuro => "abertura com furo",
            Self::NaoAtravessa => "abertura que não atravessa a peça",
            Self::NaBorda => "abertura na borda da peça",
            Self::TocaOutroFuro => "abertura que toca outro furo",
            Self::CobreAPeca => "abertura que cobre a peça",
            Self::ParteAPeca => "abertura que parte a peça",
        })
    }
}

impl std::error::Error for AberturaNaoServe {}

/// Abertura recusada: o índice dela na lista (a partir de 0) e o motivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AberturaRecusada {
    /// Posição da abertura na lista dada a [`PrismaReto::com_aberturas`], a partir de 0.
    pub indice: usize,
    /// Motivo de a abertura não servir.
    pub motivo: AberturaNaoServe,
}

impl fmt::Display for AberturaRecusada {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "abertura {}: {}",
            self.indice.saturating_add(1),
            self.motivo
        )
    }
}

impl std::error::Error for AberturaRecusada {}

// ------------------------------------------------------------------ álgebra e auxiliares

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn soma(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn esc(k: f64, a: V3) -> V3 {
    [k * a[0], k * a[1], k * a[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norma(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// Eixo `k` de uma caixa (0, 1 ou 2); índice fora da faixa vale o vetor nulo.
fn ax(eixos: &[V3; 3], k: usize) -> V3 {
    eixos.get(k).copied().unwrap_or([0.0; 3])
}

/// Medida `k` de uma caixa (0, 1 ou 2); índice fora da faixa vale zero.
fn med(medidas: &[f64; 3], k: usize) -> f64 {
    medidas.get(k).copied().unwrap_or(0.0)
}

/// Pares consecutivos de um laço fechado: `(p[i], p[i+1])`, com o último fechando no primeiro.
fn pares<T>(p: &[T]) -> impl Iterator<Item = (&T, &T)> + '_ {
    p.iter().zip(p.iter().cycle().skip(1))
}

/// Vetor área de Newell do laço, em torno do 1º ponto do laço.
fn area_vetor(laco: &[V3]) -> V3 {
    let Some(&p0) = laco.first() else {
        return [0.0; 3];
    };
    let mut n = [0.0; 3];
    for (a, b) in pares(laco) {
        n = soma(n, cross(sub(*a, p0), sub(*b, p0)));
    }
    esc(0.5, n)
}

/// Área com sinal (2D) do polígono `(u, v)`: positiva se anti-horário.
fn area2d(p: &[[f64; 2]]) -> f64 {
    let mut s = 0.0;
    for (a, b) in pares(p) {
        s += a[0] * b[1] - a[1] * b[0];
    }
    s / 2.0
}

/// Vira o eixo para que a 1ª componente não nula, na ordem z, x, y, seja positiva.
fn sinal_canonico(e: V3) -> V3 {
    let [x, y, z] = e;
    if z.abs() > TOL_SINAL {
        return if z > 0.0 { e } else { esc(-1.0, e) };
    }
    if x.abs() > TOL_SINAL {
        return if x > 0.0 { e } else { esc(-1.0, e) };
    }
    if y.abs() > TOL_SINAL {
        return if y > 0.0 { e } else { esc(-1.0, e) };
    }
    e
}

/// Tira ponto repetido em sequência e vértice colinear (distância à reta dos vizinhos menor que
/// [`TOL_PLANO`]). Repete até não tirar mais nada: cada vértice tirado recomeça a varredura.
fn limpar_poligono(pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut p = pts.to_vec();
    let mut mudou = true;
    while mudou && p.len() >= 3 {
        mudou = false;
        let k = p.len();
        for i in 0..k {
            let (Some(&a), Some(&b), Some(&c)) =
                (p.get((i + k - 1) % k), p.get(i), p.get((i + 1) % k))
            else {
                break;
            };
            if (b[0] - a[0]).hypot(b[1] - a[1]) < TOL_PLANO {
                p.remove(i);
                mudou = true;
                break;
            }
            let (ux, uy) = (c[0] - a[0], c[1] - a[1]);
            let lu = ux.hypot(uy);
            if lu < TOL_PLANO {
                p.remove(i);
                mudou = true;
                break;
            }
            let d = (ux * (b[1] - a[1]) - uy * (b[0] - a[0])).abs() / lu;
            if d < TOL_PLANO {
                p.remove(i);
                mudou = true;
                break;
            }
        }
    }
    p
}

/// Anti-horário, começando no vértice de menor `x` (empate a menos de [`TOL_PLANO`]: o de menor `y`).
fn normalizar_laco(p: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut v = p.to_vec();
    if area2d(&v) < 0.0 {
        v.reverse();
    }
    let xmin = v.iter().fold(f64::INFINITY, |m, q| m.min(q[0]));
    let mut melhor: Option<(usize, f64)> = None;
    for (i, q) in v.iter().enumerate() {
        if q[0] < xmin + TOL_PLANO && melhor.is_none_or(|(_, y)| q[1] < y) {
            melhor = Some((i, q[1]));
        }
    }
    let i0 = melhor.map_or(0, |(i, _)| i);
    v.rotate_left(i0);
    v
}

/// Ordem dos furos: 1º vértice na grade de 1 micrômetro (metade para par), `(x, y)`.
fn chave_furo(f: &[[f64; 2]]) -> (i64, i64) {
    let [x, y] = f.first().copied().unwrap_or([0.0, 0.0]);
    (
        (x / TOL_PLANO).round_ties_even() as i64,
        (y / TOL_PLANO).round_ties_even() as i64,
    )
}

/// Projeta um laço 3D no plano `(u, v)`.
fn projetar(laco: &[V3], u: V3, v: V3) -> Vec<[f64; 2]> {
    laco.iter().map(|p| [dot(*p, u), dot(*p, v)]).collect()
}

// ------------------------------------------------------------------ reconhecimento

/// Face já em coordenadas locais: vetor normal unitário (do 1º laço) e os laços.
struct Face {
    normal: V3,
    lacos: Vec<Vec<V3>>,
}

/// Tampas e extremos de uma direção que passou.
struct Tampas<'a> {
    dmin: f64,
    dmax: f64,
    tmin: &'a [Vec<V3>],
    tmax: &'a [Vec<V3>],
}

/// Testa a direção `n` como eixo de extrusão. Devolve o primeiro motivo de falha desta direção.
fn candidato<'a>(faces: &'a [Face], pts: &[V3], n: V3) -> Result<Tampas<'a>, NaoReconhecido> {
    let mut tampas: Vec<&'a [Vec<V3>]> = Vec::new();
    let mut lados = 0usize;
    for f in faces {
        let s = norma(cross(f.normal, n));
        let c = dot(f.normal, n).abs();
        if s < TOL_ANG {
            tampas.push(f.lacos.as_slice());
        } else if c < TOL_ANG {
            lados += 1;
        } else {
            return Err(NaoReconhecido::FaceInclinada);
        }
    }
    let d: Vec<f64> = pts.iter().map(|p| dot(*p, n)).collect();
    let dmin = d.iter().fold(f64::INFINITY, |m, x| m.min(*x));
    let dmax = d.iter().fold(f64::NEG_INFINITY, |m, x| m.max(*x));
    if dmax - dmin < COMP_MIN {
        return Err(NaoReconhecido::SolidoSemEspessura);
    }
    for x in &d {
        if (x - dmin).abs() >= TOL_PLANO && (x - dmax).abs() >= TOL_PLANO {
            return Err(NaoReconhecido::VerticeForaDasTampas);
        }
    }
    // a tampa está no plano quando o 1º ponto do 1º laço dela está no extremo
    let no_plano = |t: &[Vec<V3>], alvo: f64| {
        t.first()
            .and_then(|l| l.first())
            .is_some_and(|p| (dot(*p, n) - alvo).abs() < TOL_PLANO)
    };
    let em_min: Vec<&'a [Vec<V3>]> = tampas
        .iter()
        .copied()
        .filter(|t| no_plano(t, dmin))
        .collect();
    let em_max: Vec<&'a [Vec<V3>]> = tampas
        .iter()
        .copied()
        .filter(|t| no_plano(t, dmax))
        .collect();
    if em_min.len() != 1 || em_max.len() != 1 {
        return Err(NaoReconhecido::TampaEmVariasFaces);
    }
    if lados < 3 {
        return Err(NaoReconhecido::PoucasFacesLaterais);
    }
    let (Some(&tmin), Some(&tmax)) = (em_min.first(), em_max.first()) else {
        return Err(NaoReconhecido::TampaEmVariasFaces);
    };
    Ok(Tampas {
        dmin,
        dmax,
        tmin,
        tmax,
    })
}

/// Reconhece o sólido. Devolve a caixa, se o contorno é um retângulo sem furos, ou o prisma reto; ou o
/// motivo da 1ª direção testada que não passa, se nenhuma passa.
///
/// # Errors
/// [`NaoReconhecido`] com o primeiro motivo de falha (ver as variantes).
pub fn reconhecer(solido: &SolidoConcreto) -> Result<Forma, NaoReconhecido> {
    let todos: Vec<V3> = solido.iter().flatten().flatten().copied().collect();
    let Some(&p0) = todos.first() else {
        return Err(NaoReconhecido::SolidoVazio);
    };
    if todos.iter().any(|p| !p.iter().all(|c| c.is_finite())) {
        return Err(NaoReconhecido::CoordenadaNaoFinita);
    }
    let mut faces: Vec<Face> = Vec::with_capacity(solido.len());
    for f in solido {
        let lacos: Vec<Vec<V3>> = f
            .iter()
            .map(|l| l.iter().map(|p| sub(*p, p0)).collect())
            .collect();
        let Some(externo) = lacos.first() else {
            return Err(NaoReconhecido::FaceSemArea);
        };
        if externo.len() < 3 {
            return Err(NaoReconhecido::FaceSemArea);
        }
        let a = area_vetor(externo);
        let na = norma(a);
        if na < AREA_MIN {
            return Err(NaoReconhecido::FaceSemArea);
        }
        faces.push(Face {
            normal: esc(1.0 / na, a),
            lacos,
        });
    }
    let pts_local: Vec<V3> = faces
        .iter()
        .flat_map(|f| f.lacos.iter().flatten())
        .copied()
        .collect();
    // direções distintas, na ordem em que aparecem
    let mut dirs: Vec<V3> = Vec::new();
    for f in &faces {
        if dirs.iter().all(|e| norma(cross(f.normal, *e)) >= TOL_ANG) {
            dirs.push(f.normal);
        }
    }
    // cada direção é testada inteira (candidato e montagem do prisma); a 1ª que passa dá a forma. O
    // motivo que sai é o da 1ª direção testada que não passou.
    let mut motivo: Option<NaoReconhecido> = None;
    for n in &dirs {
        let r = candidato(&faces, &pts_local, *n).and_then(|t| prisma_da_direcao(p0, *n, &t));
        match r {
            Ok(prisma) => {
                return Ok(match caixa_do_prisma(&prisma) {
                    Some(cx) => Forma::Caixa(cx),
                    None => Forma::Prisma(prisma),
                });
            }
            Err(m) => {
                if motivo.is_none() {
                    motivo = Some(m);
                }
            }
        }
    }
    Err(motivo.unwrap_or(NaoReconhecido::NaoEPrismaReto))
}

/// Monta o prisma da direção `n` aprovada por [`candidato`], ou devolve o motivo. Confere a tampa de
/// cada extremo (mesmos laços, já sem os colineares, cada vértice com par), a largura do contorno em `u`
/// e em `v`. Tudo em coordenadas locais, com `p0` o 1º ponto do sólido.
fn prisma_da_direcao(p0: V3, n: V3, t: &Tampas<'_>) -> Result<PrismaReto, NaoReconhecido> {
    let w = sinal_canonico(n);
    let (dmin, dmax, tmin, tmax) = if dot(w, n) < 0.0 {
        (-t.dmax, -t.dmin, t.tmax, t.tmin)
    } else {
        (t.dmin, t.dmax, t.tmin, t.tmax)
    };
    let comprimento = dmax - dmin;
    // eixo u do plano: horizontal se w não é quase vertical; senão o lado mais comprido da tampa
    let Some(fora) = tmin.first() else {
        return Err(NaoReconhecido::TampaDegenerada);
    };
    let u: V3 = if w[2].abs() < COS45 {
        let c = cross([0.0, 0.0, 1.0], w);
        esc(1.0 / norma(c), c)
    } else {
        let mut melhor = -1.0_f64;
        let mut escolhido: Option<V3> = None;
        for (a, b) in pares(fora) {
            let e = sub(*b, *a);
            let e = sub(e, esc(dot(e, w), w));
            let le = norma(e);
            // aresta de comprimento nulo não pode virar eixo (o protótipo levanta erro aqui)
            if le > 0.0 && le > melhor + TOL_PLANO {
                melhor = le;
                escolhido = Some(esc(1.0 / le, e));
            }
        }
        match escolhido {
            Some(u) if melhor >= COMP_MIN => sinal_canonico(u),
            _ => return Err(NaoReconhecido::TampaDegenerada),
        }
    };
    let v = cross(w, u);
    // tampas já passadas por `limpar_poligono`: vértice colinear a mais numa tampa só não recusa
    let limpos = |tampa: &[Vec<V3>]| -> Option<Vec<Vec<[f64; 2]>>> {
        tampa
            .iter()
            .map(|l| {
                let fl = limpar_poligono(&projetar(l, u, v));
                (fl.len() >= 3 && area2d(&fl).abs() >= AREA_MIN).then_some(fl)
            })
            .collect()
    };
    let (Some(lmin), Some(lmax)) = (limpos(tmin), limpos(tmax)) else {
        return Err(NaoReconhecido::TampaDegenerada);
    };
    // a outra tampa tem de ser a mesma: mesmos laços, cada vértice com par a menos de 2·TOL_PLANO
    if lmax.len() != lmin.len() {
        return Err(NaoReconhecido::TampasDiferentes);
    }
    let a_pts: Vec<[f64; 2]> = lmin.iter().flatten().copied().collect();
    let b_pts: Vec<[f64; 2]> = lmax.iter().flatten().copied().collect();
    for (xs, ys) in [(&a_pts, &b_pts), (&b_pts, &a_pts)] {
        for q in xs {
            if !ys
                .iter()
                .any(|r| (q[0] - r[0]).hypot(q[1] - r[1]) < 2.0 * TOL_PLANO)
            {
                return Err(NaoReconhecido::TampasDiferentes);
            }
        }
    }
    let mut lacos = lmin.into_iter();
    let Some(contorno) = lacos.next() else {
        return Err(NaoReconhecido::TampaDegenerada);
    };
    let furos: Vec<Vec<[f64; 2]>> = lacos.collect();
    // peça mais fina que COMP_MIN em u ou em v também não serve
    let (umin, umax) = minmax(contorno.iter().map(|q| q[0]));
    let (vmin, vmax) = minmax(contorno.iter().map(|q| q[1]));
    if umax - umin < COMP_MIN || vmax - vmin < COMP_MIN {
        return Err(NaoReconhecido::SolidoSemEspessura);
    }
    // origem: canto (umin, vmin) da caixa do contorno, na tampa de baixo (dmin)
    let origem = soma(p0, soma(esc(umin, u), soma(esc(vmin, v), esc(dmin, w))));
    let desl = |l: &[[f64; 2]]| -> Vec<[f64; 2]> {
        let deslocado: Vec<[f64; 2]> = l.iter().map(|q| [q[0] - umin, q[1] - vmin]).collect();
        normalizar_laco(&deslocado)
    };
    let contorno_m = desl(&contorno);
    let mut furos_m: Vec<Vec<[f64; 2]>> = furos.iter().map(|f| desl(f)).collect();
    furos_m.sort_by_key(|f| chave_furo(f));
    Ok(PrismaReto {
        origem_m: origem,
        u,
        v,
        w,
        comprimento_m: comprimento,
        contorno_m,
        furos_m,
    })
}

/// Mínimo e máximo de uma sequência de valores (vazia dá `(+∞, −∞)`).
fn minmax(vals: impl Iterator<Item = f64>) -> (f64, f64) {
    vals.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
        (lo.min(x), hi.max(x))
    })
}

/// Se o contorno é um retângulo sem furos, devolve a caixa; senão `None`.
fn caixa_do_prisma(pr: &PrismaReto) -> Option<Caixa> {
    if !pr.furos_m.is_empty() {
        return None;
    }
    let quatro = <[[f64; 2]; 4]>::try_from(pr.contorno_m.as_slice()).ok()?;
    let [c0, c1, c2, c3] = quatro;
    let lados = [
        [c1[0] - c0[0], c1[1] - c0[1]],
        [c2[0] - c1[0], c2[1] - c1[1]],
        [c3[0] - c2[0], c3[1] - c2[1]],
        [c0[0] - c3[0], c0[1] - c3[1]],
    ];
    let comp = lados.map(|l| l[0].hypot(l[1]));
    for ((a, b), (ca, cb)) in pares(&lados).zip(pares(&comp)) {
        if (a[0] * b[0] + a[1] * b[1]).abs() >= TOL_ANG * *ca * *cb {
            return None;
        }
    }
    let [l0, l1, _, _] = lados;
    let [k0, k1, _, _] = comp;
    let (u, v, w) = (pr.u, pr.v, pr.w);
    let d1 = [l0[0] / k0, l0[1] / k0];
    let d2 = [l1[0] / k1, l1[1] / k1];
    let e1 = sinal_canonico(soma(esc(d1[0], u), esc(d1[1], v)));
    let e2 = sinal_canonico(soma(esc(d2[0], u), esc(d2[1], v)));
    let m = [(c0[0] + c2[0]) / 2.0, (c0[1] + c2[1]) / 2.0];
    let centro = soma(
        pr.origem_m,
        soma(
            esc(m[0], u),
            soma(esc(m[1], v), esc(pr.comprimento_m / 2.0, w)),
        ),
    );
    Some(Caixa {
        centro_m: centro,
        eixos: [e1, e2, w],
        medidas_m: [k0, k1, pr.comprimento_m],
    })
}

/// Índice (entre `cands`) do maior valor; empate relativo ([`TOL_EMPATE`]) fica com o primeiro.
fn maior(valor: impl Fn(usize) -> f64, cands: &[usize]) -> usize {
    let Some(&primeiro) = cands.first() else {
        return 0;
    };
    let mut m = primeiro;
    for &i in cands.iter().skip(1) {
        if valor(i) > valor(m) * (1.0 + TOL_EMPATE) {
            m = i;
        }
    }
    m
}

/// `(kv, kh1, kh2)`: eixo mais vertical, o horizontal mais comprido e o outro.
fn eixos_da_caixa(cx: &Caixa) -> (usize, usize, usize) {
    let kv = maior(|i| ax(&cx.eixos, i)[2].abs(), &[0, 1, 2]);
    let resto: Vec<usize> = (0..3).filter(|&i| i != kv).collect();
    let kh1 = maior(|i| med(&cx.medidas_m, i), &resto);
    let kh2 = resto.iter().copied().find(|&i| i != kh1).unwrap_or(0);
    (kv, kh1, kh2)
}

/// `a ≥ b` com a folga relativa [`TOL_EMPATE`]: a peça na fronteira de uma regra cai sempre do mesmo lado.
fn ge(a: f64, b: f64) -> bool {
    a >= b * (1.0 - TOL_EMPATE)
}

/// Receita proposta para a forma (regras na doc do módulo). Prisma que não é caixa só tem laje, se o
/// comprimento não passa do menor lado do contorno; senão `None`.
pub fn propor(forma: &Forma) -> Option<ReceitaProposta> {
    match forma {
        Forma::Caixa(cx) => {
            let (kv, kh1, kh2) = eixos_da_caixa(cx);
            let (dv, dh1, dh2) = (
                med(&cx.medidas_m, kv),
                med(&cx.medidas_m, kh1),
                med(&cx.medidas_m, kh2),
            );
            // 1. pilar; ou seção alongada (30 × 100 com 2,80 m): dv ≥ 2·dh1 com dh1 < 5·dh2
            if ge(dv, 3.0 * dh1) || (ge(dv, 2.0 * dh1) && !ge(dh1, 5.0 * dh2)) {
                return Some(ReceitaProposta::Pilar);
            }
            // 2. laje
            if ge(dh2, 3.0 * dv) {
                return Some(ReceitaProposta::Laje);
            }
            // 3. viga: comprida na horizontal, seção com altura até 5 larguras (razão 5 exata é viga)
            if ge(dh1, 3.0 * dv.max(dh2)) && ge(5.0 * dh2, dv) {
                return Some(ReceitaProposta::Viga);
            }
            // 4. laje se dh2 ≥ dv; senão parede
            Some(if ge(dh2, dv) {
                ReceitaProposta::Laje
            } else {
                ReceitaProposta::Parede
            })
        }
        Forma::Prisma(pr) => {
            let lu = pr
                .contorno_m
                .iter()
                .fold(f64::NEG_INFINITY, |m, q| m.max(q[0]))
                - pr.contorno_m.iter().fold(f64::INFINITY, |m, q| m.min(q[0]));
            let lv = pr
                .contorno_m
                .iter()
                .fold(f64::NEG_INFINITY, |m, q| m.max(q[1]))
                - pr.contorno_m.iter().fold(f64::INFINITY, |m, q| m.min(q[1]));
            if ge(lu.min(lv), pr.comprimento_m) {
                Some(ReceitaProposta::Laje)
            } else {
                None
            }
        }
    }
}

impl Caixa {
    /// Pilar: `L` é o eixo mais vertical (para cima), `A` o horizontal mais comprido e `B = L × A`.
    /// Devolve as dimensões em cm (largura `kh1`, altura `kh2`, comprimento `kv`) e a pose da receita
    /// do prisma (origem na face `L = 0`, em metros).
    pub fn como_pilar(&self) -> (Prisma, PoseDoPrisma) {
        let (kv, kh1, kh2) = eixos_da_caixa(self);
        let l = ax(&self.eixos, kv);
        let a = ax(&self.eixos, kh1);
        let b = cross(l, a);
        let origem = sub(self.centro_m, esc(med(&self.medidas_m, kv) / 2.0, l));
        let prisma = Prisma {
            largura_cm: 100.0 * med(&self.medidas_m, kh1),
            altura_cm: 100.0 * med(&self.medidas_m, kh2),
            comprimento_cm: 100.0 * med(&self.medidas_m, kv),
        };
        (
            prisma,
            PoseDoPrisma {
                origem_m: origem,
                a,
                b,
            },
        )
    }

    /// Viga: `B` é o eixo mais vertical (para cima), `L` o horizontal mais comprido e `A = B × L`.
    /// Dimensões em cm (largura `kh2`, altura `kv`, comprimento `kh1`) e a pose em metros.
    pub fn como_viga(&self) -> (Prisma, PoseDoPrisma) {
        let (kv, kh1, kh2) = eixos_da_caixa(self);
        let b = ax(&self.eixos, kv);
        let l = ax(&self.eixos, kh1);
        let a = cross(b, l);
        let origem = sub(self.centro_m, esc(med(&self.medidas_m, kh1) / 2.0, l));
        let prisma = Prisma {
            largura_cm: 100.0 * med(&self.medidas_m, kh2),
            altura_cm: 100.0 * med(&self.medidas_m, kv),
            comprimento_cm: 100.0 * med(&self.medidas_m, kh1),
        };
        (
            prisma,
            PoseDoPrisma {
                origem_m: origem,
                a,
                b,
            },
        )
    }

    /// Parede: `Z` é o eixo mais vertical, `L` o horizontal mais comprido e `T = Z × L`; a espessura é a
    /// outra horizontal, igual na base e no topo. Origem no início do eixo, na base, no meio da espessura.
    pub fn como_parede(&self) -> (Parede, PoseDaPeca) {
        let (kv, kh1, kh2) = eixos_da_caixa(self);
        let z = ax(&self.eixos, kv);
        let lx = ax(&self.eixos, kh1);
        let t = cross(z, lx);
        let origem = sub(
            sub(self.centro_m, esc(med(&self.medidas_m, kv) / 2.0, z)),
            esc(med(&self.medidas_m, kh1) / 2.0, lx),
        );
        let parede = Parede {
            comprimento_cm: 100.0 * med(&self.medidas_m, kh1),
            altura_cm: 100.0 * med(&self.medidas_m, kv),
            espessura_base_cm: 100.0 * med(&self.medidas_m, kh2),
            espessura_topo_cm: 100.0 * med(&self.medidas_m, kh2),
        };
        (
            parede,
            PoseDaPeca {
                origem_m: origem,
                e1: lx,
                e2: t,
            },
        )
    }

    /// Placa (receita da laje): prisma cujo `w` é a espessura. `eixo` escolhe a espessura. `None` (ou
    /// índice fora de `0..=2`) parte do eixo mais vertical e só troca por medida menor de verdade (folga
    /// `tol::EMPATE_FORMA`), percorrendo 0, 1, 2.
    pub fn como_placa(&self, eixo: Option<usize>) -> PrismaReto {
        let k = match eixo {
            Some(k) if k < 3 => k,
            _ => {
                let mut e = maior(|i| ax(&self.eixos, i)[2].abs(), &[0, 1, 2]);
                for i in 0..3 {
                    if med(&self.medidas_m, i) < med(&self.medidas_m, e) * (1.0 - TOL_EMPATE) {
                        e = i;
                    }
                }
                e
            }
        };
        let w = ax(&self.eixos, k);
        let (ka, kb) = match k {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        let u = if w[2].abs() < COS45 {
            let c = cross([0.0, 0.0, 1.0], w);
            esc(1.0 / norma(c), c)
        } else {
            ax(&self.eixos, maior(|i| med(&self.medidas_m, i), &[ka, kb]))
        };
        let v = cross(w, u);
        let (ea, eb) = (ax(&self.eixos, ka), ax(&self.eixos, kb));
        let (da, db) = (
            med(&self.medidas_m, ka) / 2.0,
            med(&self.medidas_m, kb) / 2.0,
        );
        // os quatro cantos do retângulo, no plano (u, v), em torno do centro da caixa
        let mut cantos: Vec<[f64; 2]> = Vec::with_capacity(4);
        for (sa, sb) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let d = soma(esc(sa * da, ea), esc(sb * db, eb));
            cantos.push([dot(d, u), dot(d, v)]);
        }
        let umin = cantos.iter().fold(f64::INFINITY, |m, q| m.min(q[0]));
        let vmin = cantos.iter().fold(f64::INFINITY, |m, q| m.min(q[1]));
        let lw = med(&self.medidas_m, k);
        let origem = soma(
            self.centro_m,
            soma(esc(umin, u), soma(esc(vmin, v), esc(-lw / 2.0, w))),
        );
        let deslocado: Vec<[f64; 2]> = cantos.iter().map(|q| [q[0] - umin, q[1] - vmin]).collect();
        PrismaReto {
            origem_m: origem,
            u,
            v,
            w,
            comprimento_m: lw,
            contorno_m: normalizar_laco(&deslocado),
            furos_m: Vec::new(),
        }
    }
}

impl Forma {
    /// Placa da forma: o prisma como está, ou a caixa pela menor medida ([`Caixa::como_placa`]).
    pub fn como_placa(&self) -> PrismaReto {
        match self {
            Self::Caixa(cx) => cx.como_placa(None),
            Self::Prisma(pr) => pr.clone(),
        }
    }
}

impl PrismaReto {
    /// Junta à placa as aberturas (sólidos) em três passos:
    /// 1. as que tocam a placa (`toca_a_placa`) são projetadas no plano dela, na ordem da lista; as que não
    ///    tocam são ignoradas (em peça de vários sólidos, o vão é de outro sólido);
    /// 2. ENTALHES primeiro: a lista pendente é percorrida em passadas enquanto alguma abertura tocar o
    ///    contorno (o entalhe de uma pode fazer a vizinha tocar). A que só encosta por fora é descartada;
    ///    a que está fora sem tocar é descartada; a que cobre a peça é erro. Cada entalhe é feito sobre o
    ///    contorno que já tem os entalhes anteriores (sai de 10 a 40 µm maior que a abertura, ver
    ///    [`entalhar`]), e depois dele os furos são conferidos;
    /// 3. FUROS depois, na ordem da lista: abertura inteira dentro vira furo; furo igual a um que a placa
    ///    já tem (a janela já vem furada no sólido, `mesmo_poligono`) é ignorado.
    ///
    /// # Errors
    /// [`AberturaRecusada`] com o índice (na lista) e o motivo da 1ª abertura que não serve. O índice é o
    /// da abertura que falhou, não o da última lida.
    pub fn com_aberturas(
        &self,
        aberturas: &[SolidoConcreto],
    ) -> Result<PrismaReto, AberturaRecusada> {
        let mut contorno = self.contorno_m.clone();
        let mut furos = self.furos_m.clone();
        // 1. projeção das que tocam a placa, na ordem da lista
        let mut pend: Vec<Option<(usize, Vec<[f64; 2]>)>> = Vec::new();
        for (indice, s) in aberturas.iter().enumerate() {
            if toca_a_placa(self, s) {
                let pol = abertura_na_placa(self, s)
                    .map_err(|motivo| AberturaRecusada { indice, motivo })?;
                pend.push(Some((indice, pol)));
            }
        }
        // 2. entalhes, em passadas sucessivas enquanto alguma pendente tocar o contorno
        let mut mudou = true;
        while mudou {
            mudou = false;
            for item in pend.iter_mut() {
                let Some((indice, pol)) = item.clone() else {
                    continue;
                };
                let recusa = |motivo: AberturaNaoServe| AberturaRecusada { indice, motivo };
                if distancia_poligonos(&pol, &contorno) < TOL_PLANO {
                    mudou = true;
                    *item = None;
                    if convexo(&pol) {
                        // encostada por FORA (vão do vizinho rente à borda): encolhida de ALARGA não toca
                        let qm = alargar(&pol, -ALARGA);
                        if convexo(&qm)
                            && distancia_poligonos(&qm, &contorno) >= TOL_PLANO
                            && !dentro(ponto0(&qm), &contorno)
                            && !dentro(ponto0(&contorno), &qm)
                        {
                            continue;
                        }
                    }
                    contorno = entalhar(&contorno, &pol).map_err(recusa)?;
                    for f in &furos {
                        if distancia_poligonos(&contorno, f) < TOL_PLANO
                            || !dentro(ponto0(f), &contorno)
                        {
                            return Err(recusa(AberturaNaoServe::TocaOutroFuro));
                        }
                    }
                } else if !dentro(ponto0(&pol), &contorno) {
                    if dentro(ponto0(&contorno), &pol) {
                        return Err(recusa(AberturaNaoServe::CobreAPeca));
                    }
                    *item = None;
                }
            }
        }
        // 3. furos, na ordem da lista
        for (indice, pol) in pend.iter().flatten() {
            if furos.iter().any(|f| mesmo_poligono(pol, f)) {
                continue;
            }
            for f in &furos {
                if distancia_poligonos(pol, f) < TOL_PLANO
                    || dentro(ponto0(pol), f)
                    || dentro(ponto0(f), pol)
                {
                    return Err(AberturaRecusada {
                        indice: *indice,
                        motivo: AberturaNaoServe::TocaOutroFuro,
                    });
                }
            }
            furos.push(pol.clone());
        }
        furos.sort_by_key(|f| chave_furo(f));
        Ok(PrismaReto {
            origem_m: self.origem_m,
            u: self.u,
            v: self.v,
            w: self.w,
            comprimento_m: self.comprimento_m,
            contorno_m: contorno,
            furos_m: furos,
        })
    }

    /// Laje: contorno, furos e espessura em centímetros (`m × 100`) e o plano da peça, com a peça
    /// seguindo `u × v` a partir do contorno (`fundo_segue_uxv: true`).
    pub fn laje(&self) -> (Laje, PlanoMalha) {
        let para_cm = |q: &[f64; 2]| Ponto2::novo(100.0 * q[0], 100.0 * q[1]);
        let contorno: Vec<Ponto2> = self.contorno_m.iter().map(para_cm).collect();
        let aberturas: Vec<Vec<Ponto2>> = self
            .furos_m
            .iter()
            .map(|f| f.iter().map(para_cm).collect())
            .collect();
        (
            Laje {
                contorno,
                aberturas,
                espessura_cm: 100.0 * self.comprimento_m,
            },
            PlanoMalha {
                origem_m: self.origem_m,
                u: self.u,
                v: self.v,
                fundo_segue_uxv: true,
            },
        )
    }
}

// ------------------------------------------------------------------ aberturas

/// Projeta uma abertura (sólido) no plano da placa: devolve o polígono `(u, v)` da placa (anti-horário,
/// a partir do menor), ou o motivo de não servir.
fn abertura_na_placa(
    placa: &PrismaReto,
    solido: &SolidoConcreto,
) -> Result<Vec<[f64; 2]>, AberturaNaoServe> {
    let forma = reconhecer(solido).map_err(|_| AberturaNaoServe::NaoEPrismaReto)?;
    let w = placa.w;
    let ab: PrismaReto = match forma {
        Forma::Caixa(cx) => {
            // na caixa, qualquer um dos três eixos paralelo à peça serve
            let Some(k) = (0..3).find(|&k| norma(cross(ax(&cx.eixos, k), w)) < TOL_ANG) else {
                return Err(AberturaNaoServe::Inclinada);
            };
            cx.como_placa(Some(k))
        }
        Forma::Prisma(p) => {
            if norma(cross(p.w, w)) >= TOL_ANG {
                return Err(AberturaNaoServe::Inclinada);
            }
            p
        }
    };
    if !ab.furos_m.is_empty() {
        return Err(AberturaNaoServe::ComFuro);
    }
    let o = placa.origem_m;
    let d0 = dot(sub(ab.origem_m, o), w);
    let s = if dot(ab.w, w) > 0.0 { 1.0 } else { -1.0 };
    let d1 = d0 + s * ab.comprimento_m;
    let (lo, hi) = (d0.min(d1), d0.max(d1));
    if lo > TOL_PLANO || hi < placa.comprimento_m - TOL_PLANO {
        return Err(AberturaNaoServe::NaoAtravessa);
    }
    let mut pol: Vec<[f64; 2]> = Vec::with_capacity(ab.contorno_m.len());
    for q in &ab.contorno_m {
        let p = soma(ab.origem_m, soma(esc(q[0], ab.u), esc(q[1], ab.v)));
        let r = sub(p, o);
        pol.push([dot(r, placa.u), dot(r, placa.v)]);
    }
    Ok(normalizar_laco(&pol))
}

/// Primeiro ponto de um polígono 2D (`[0, 0]` se vazio, o que não ocorre com polígono de 3 pontos).
fn ponto0(pol: &[[f64; 2]]) -> [f64; 2] {
    pol.first().copied().unwrap_or([0.0, 0.0])
}

/// Teste grosso, antes de reconhecer a abertura: a nuvem de vértices dela cruza a espessura da placa (por
/// mais que [`TOL_PLANO`]) e a caixa `(u, v)` dela cruza a caixa do contorno (por mais que [`TOL_PLANO`]).
/// Abertura que não toca a placa é ignorada (em peça de vários sólidos, o vão é de outro sólido).
fn toca_a_placa(placa: &PrismaReto, solido: &SolidoConcreto) -> bool {
    let o = placa.origem_m;
    let pts: Vec<V3> = solido
        .iter()
        .flatten()
        .flatten()
        .map(|p| sub(*p, o))
        .collect();
    if pts.is_empty() {
        return false;
    }
    if pts.iter().any(|p| !p.iter().all(|c| c.is_finite())) {
        // o reconhecimento recusa adiante
        return true;
    }
    let (dmin, dmax) = minmax(pts.iter().map(|p| dot(*p, placa.w)));
    if dmax <= TOL_PLANO || dmin >= placa.comprimento_m - TOL_PLANO {
        return false;
    }
    let (umin_s, umax_s) = minmax(pts.iter().map(|p| dot(*p, placa.u)));
    let (vmin_s, vmax_s) = minmax(pts.iter().map(|p| dot(*p, placa.v)));
    let (umin_c, umax_c) = minmax(placa.contorno_m.iter().map(|q| q[0]));
    let (vmin_c, vmax_c) = minmax(placa.contorno_m.iter().map(|q| q[1]));
    if umax_s <= umin_c + TOL_PLANO || umin_s >= umax_c - TOL_PLANO {
        return false;
    }
    if vmax_s <= vmin_c + TOL_PLANO || vmin_s >= vmax_c - TOL_PLANO {
        return false;
    }
    true
}

/// Dois laços normalizados com os mesmos vértices, um a um, a menos de 2 [`TOL_PLANO`] (furo igual).
fn mesmo_poligono(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1]) < 2.0 * TOL_PLANO)
}

/// Polígono convexo anti-horário: todo canto vira à esquerda (produto vetorial estritamente positivo).
fn convexo(pol: &[[f64; 2]]) -> bool {
    pol.iter()
        .zip(pol.iter().cycle().skip(1))
        .zip(pol.iter().cycle().skip(2))
        .all(|((a, b), c)| (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) > 0.0)
}

/// Afasta cada lado do polígono convexo anti-horário de `delta` (para fora se positivo), com cantos em
/// mitra (interseção das retas vizinhas deslocadas).
fn alargar(pol: &[[f64; 2]], delta: f64) -> Vec<[f64; 2]> {
    let retas: Vec<([f64; 2], [f64; 2])> = pares(pol)
        .map(|(a, b)| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = dx.hypot(dy);
            // normal para fora (anti-horário)
            let (nx, ny) = (dy / l, -dx / l);
            ([a[0] + delta * nx, a[1] + delta * ny], [dx / l, dy / l])
        })
        .collect();
    let k = retas.len();
    retas
        .iter()
        .cycle()
        .skip(k.saturating_sub(1))
        .zip(retas.iter())
        .map(|((p, d), (q, e))| {
            let den = d[0] * e[1] - d[1] * e[0];
            let t = ((q[0] - p[0]) * e[1] - (q[1] - p[1]) * e[0]) / den;
            [p[0] + t * d[0], p[1] + t * d[1]]
        })
        .collect()
}

/// Cruzamento próprio de um lado de `P` com um lado de `Q`: o lado e a posição (0 a 1) em cada um, e o ponto.
struct Cruzamento {
    lado_p: usize,
    t: f64,
    lado_q: usize,
    s: f64,
    ponto: [f64; 2],
}

/// Cruzamentos próprios dos lados de `P` com os de `Q`. `None` se algum cruzamento cai a menos de
/// [`TOL_PLANO`] de um vértice de `P` ou de `Q`, ou se há lados paralelos que se tocam (posição degenerada).
fn cruzamentos(p: &[[f64; 2]], q: &[[f64; 2]]) -> Option<Vec<Cruzamento>> {
    let mut out = Vec::new();
    for (i, (a, b)) in pares(p).enumerate() {
        for (j, (c, d)) in pares(q).enumerate() {
            if distancia_segmentos(*a, *b, *c, *d) >= TOL_PLANO {
                continue;
            }
            let (rx, ry) = (b[0] - a[0], b[1] - a[1]);
            let (sx, sy) = (d[0] - c[0], d[1] - c[1]);
            let den = rx * sy - ry * sx;
            let (lr, ls) = (rx.hypot(ry), sx.hypot(sy));
            if den.abs() < TOL_ANG * lr * ls {
                return None;
            }
            let t = ((c[0] - a[0]) * sy - (c[1] - a[1]) * sx) / den;
            let s = ((c[0] - a[0]) * ry - (c[1] - a[1]) * rx) / den;
            if t.min(1.0 - t) * lr < TOL_PLANO || s.min(1.0 - s) * ls < TOL_PLANO {
                return None;
            }
            out.push(Cruzamento {
                lado_p: i,
                t,
                lado_q: j,
                s,
                ponto: [a[0] + t * rx, a[1] + t * ry],
            });
        }
    }
    Some(out)
}

/// Vértices de `pol` estritamente entre o ponto (lado `i0`, posição `t0`) e o ponto (lado `i1`, posição
/// `t1`), andando no sentido do polígono. Inclui `pol[i1]` (início do lado em que cai o 2º ponto). Mesmo
/// lado e `t1 > t0`: nenhum vértice entre.
fn cadeia(pol: &[[f64; 2]], i0: usize, t0: f64, i1: usize, t1: f64) -> Vec<[f64; 2]> {
    let k = pol.len();
    let mut out = Vec::new();
    if k == 0 || (i0 == i1 && t1 > t0) {
        return out;
    }
    let mut i = i0;
    for _ in 0..k {
        i = (i + 1) % k;
        if let Some(q) = pol.get(i) {
            out.push(*q);
        }
        if i == i1 {
            break;
        }
    }
    out
}

/// Tira do contorno a abertura convexa `abertura` que toca ou cruza a borda, e devolve o contorno novo
/// (um polígono só). A abertura é alargada de `tol::ALARGA_ABERTURA_FORMA` para que o lado dela que
/// coincide com a borda (porta rente ao pé da parede) passe a cruzá-la; por isso o entalhe sai de 10 a
/// 40 µm maior que a abertura. Se o cruzamento cai em posição degenerada com esse alargamento (o lado já
/// foi alargado por um entalhe anterior), repete com 2, 3 e 4 vezes o alargamento (quatro tentativas no
/// total); só depois disso recusa.
///
/// # Errors
/// [`AberturaNaoServe::NaBorda`] se a entrada tem número não finito, se o contorno ou a abertura tem
/// menos de 3 pontos, se a abertura não é convexa, ou se o cruzamento fica em posição degenerada nas
/// quatro tentativas (em cima de um vértice ou sobre um lado paralelo); [`AberturaNaoServe::CobreAPeca`]
/// se a abertura contém a peça; [`AberturaNaoServe::ParteAPeca`] se cruza a borda em outro número de
/// pontos que dois.
pub fn entalhar(
    contorno: &[[f64; 2]],
    abertura: &[[f64; 2]],
) -> Result<Vec<[f64; 2]>, AberturaNaoServe> {
    let finito = |pts: &[[f64; 2]]| pts.iter().all(|q| q.iter().all(|c| c.is_finite()));
    if !finito(contorno)
        || !finito(abertura)
        || contorno.len() < 3
        || abertura.len() < 3
        || !convexo(abertura)
    {
        return Err(AberturaNaoServe::NaBorda);
    }
    let mut achado = None;
    for k in 1..=4_u8 {
        let q = alargar(abertura, f64::from(k) * ALARGA);
        if let Some(x) = cruzamentos(contorno, &q) {
            achado = Some((q, x));
            break;
        }
    }
    let Some((q, x)) = achado else {
        return Err(AberturaNaoServe::NaBorda);
    };
    if x.is_empty() {
        // não cruza depois de alargada: ou cobre a peça, ou está inteira dentro, perto da borda
        if dentro(ponto0(contorno), &q) {
            return Err(AberturaNaoServe::CobreAPeca);
        }
        return Err(AberturaNaoServe::NaBorda);
    }
    let [c0, c1] = x.as_slice() else {
        return Err(AberturaNaoServe::ParteAPeca);
    };
    // cadeia do contorno FORA da abertura: de um cruzamento ao outro, no sentido do contorno
    let fora = |a: &Cruzamento, b: &Cruzamento| {
        let c = cadeia(contorno, a.lado_p, a.t, b.lado_p, b.t);
        let prova = c.first().copied().unwrap_or_else(|| {
            [
                (a.ponto[0] + b.ponto[0]) / 2.0,
                (a.ponto[1] + b.ponto[1]) / 2.0,
            ]
        });
        (c, !dentro(prova, &q))
    };
    let (c01, fora01) = fora(c0, c1);
    let (c10, fora10) = fora(c1, c0);
    if fora01 == fora10 {
        return Err(AberturaNaoServe::NaBorda);
    }
    // `a` é o cruzamento de onde sai a cadeia de fora até `b`
    let (a, b, cp) = if fora01 { (c0, c1, c01) } else { (c1, c0, c10) };
    // cadeia da abertura DENTRO do contorno, de `b` de volta a `a`: no sentido de Q ou no contrário
    let q_ida = cadeia(&q, b.lado_q, b.s, a.lado_q, a.s);
    let q_volta: Vec<[f64; 2]> = cadeia(&q, a.lado_q, a.s, b.lado_q, b.s)
        .into_iter()
        .rev()
        .collect();
    let dentro_do_contorno = |c: &[[f64; 2]]| {
        let prova = c.first().copied().unwrap_or_else(|| {
            [
                (a.ponto[0] + b.ponto[0]) / 2.0,
                (a.ponto[1] + b.ponto[1]) / 2.0,
            ]
        });
        dentro(prova, contorno)
    };
    let (d_ida, d_volta) = (dentro_do_contorno(&q_ida), dentro_do_contorno(&q_volta));
    if d_ida == d_volta {
        return Err(AberturaNaoServe::NaBorda);
    }
    let cq = if d_ida { q_ida } else { q_volta };
    let mut lista = Vec::with_capacity(cp.len() + cq.len() + 2);
    lista.push(a.ponto);
    lista.extend(cp);
    lista.push(b.ponto);
    lista.extend(cq);
    let novo = limpar_poligono(&lista);
    if novo.len() < 3 || area2d(&novo) < AREA_MIN {
        return Err(AberturaNaoServe::CobreAPeca);
    }
    Ok(normalizar_laco(&novo))
}

/// Produto vetorial 2D: lado de `r` em relação à reta `pq`.
fn orient(p: [f64; 2], q: [f64; 2], r: [f64; 2]) -> f64 {
    (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
}

/// Distância de um ponto ao segmento `ab` (2D).
fn dist_ponto_segmento(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (ux, uy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = ux * ux + uy * uy;
    let t = if l2 <= 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * ux + (p[1] - a[1]) * uy) / l2).clamp(0.0, 1.0)
    };
    (p[0] - (a[0] + t * ux)).hypot(p[1] - (a[1] + t * uy))
}

/// Distância mínima entre os segmentos `ab` e `cd` (2D); zero se cruzam.
fn distancia_segmentos(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> f64 {
    let (o1, o2) = (orient(a, b, c), orient(a, b, d));
    let (o3, o4) = (orient(c, d, a), orient(c, d, b));
    let cruzam = (o1 > 0.0) != (o2 > 0.0)
        && (o3 > 0.0) != (o4 > 0.0)
        && o1.abs() > 0.0
        && o2.abs() > 0.0
        && o3.abs() > 0.0
        && o4.abs() > 0.0;
    if cruzam {
        return 0.0;
    }
    dist_ponto_segmento(a, c, d)
        .min(dist_ponto_segmento(b, c, d))
        .min(dist_ponto_segmento(c, a, b))
        .min(dist_ponto_segmento(d, a, b))
}

/// Ponto dentro do polígono (regra par-ímpar).
fn dentro(p: [f64; 2], pol: &[[f64; 2]]) -> bool {
    let (x, y) = (p[0], p[1]);
    let mut r = false;
    for (a, b) in pares(pol) {
        if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            r = !r;
        }
    }
    r
}

/// Distância mínima entre os contornos de dois polígonos (2D).
fn distancia_poligonos(p: &[[f64; 2]], q: &[[f64; 2]]) -> f64 {
    let mut m = f64::INFINITY;
    for (a, b) in pares(p) {
        for (c, d) in pares(q) {
            m = m.min(distancia_segmentos(*a, *b, *c, *d));
        }
    }
    m
}

// ------------------------------------------------------------------ testes

#[cfg(test)]
mod testes {
    use super::*;
    use crate::concreto::FaceConcreto;

    const ID: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    type Pol = Vec<[f64; 2]>;

    fn retangulo(a: f64, b: f64) -> Vec<[f64; 2]> {
        vec![[0.0, 0.0], [a, 0.0], [a, b], [0.0, b]]
    }

    /// Prisma reto deterministico: tampa de baixo com `pol` e `furos`, tampa de cima a `l`, laterais.
    fn extrudado(
        o: V3,
        base: [V3; 3],
        pol: &[[f64; 2]],
        furos: &[Vec<[f64; 2]>],
        l: f64,
    ) -> SolidoConcreto {
        let [e1, e2, e3] = base;
        let p3 =
            |q: [f64; 2], z: f64| soma(o, soma(esc(q[0], e1), soma(esc(q[1], e2), esc(z, e3))));
        let mut contornos: Vec<Vec<[f64; 2]>> = vec![pol.to_vec()];
        contornos.extend(furos.iter().cloned());
        let fundo: FaceConcreto = contornos
            .iter()
            .map(|c| c.iter().map(|q| p3(*q, 0.0)).collect())
            .collect();
        let topo: FaceConcreto = contornos
            .iter()
            .map(|c| c.iter().map(|q| p3(*q, l)).collect())
            .collect();
        let mut solido: SolidoConcreto = vec![fundo, topo];
        for c in &contornos {
            for (a, b) in pares(c) {
                solido.push(vec![vec![p3(*a, 0.0), p3(*b, 0.0), p3(*b, l), p3(*a, l)]]);
            }
        }
        solido
    }

    /// Caixa com centro `c`, eixos `base` e medidas `m` (o 1º eixo é `m[0]`, o 3º é `m[2]`).
    fn caixa_solido(c: V3, base: [V3; 3], m: [f64; 3]) -> SolidoConcreto {
        let [e1, e2, e3] = base;
        let o = sub(
            c,
            soma(
                esc(m[0] / 2.0, e1),
                soma(esc(m[1] / 2.0, e2), esc(m[2] / 2.0, e3)),
            ),
        );
        extrudado(o, base, &retangulo(m[0], m[1]), &[], m[2])
    }

    /// Ponto `(x, y, z)` na base `base` a partir de `o`.
    fn ponto(o: V3, base: [V3; 3], x: f64, y: f64, z: f64) -> V3 {
        let [e1, e2, e3] = base;
        soma(o, soma(esc(x, e1), soma(esc(y, e2), esc(z, e3))))
    }

    /// L de lados 2 x 2 com entalhe de 1 x 1 no canto (x em 1..2, y em 1..2 fora).
    fn pol_l() -> Vec<[f64; 2]> {
        vec![
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ]
    }

    /// Faces de um L (espessura `l`) com a tampa de cima partida em duas (`x = 0,5`).
    fn l_com_topo_partido(o: V3, l: f64, base_primeiro: bool) -> SolidoConcreto {
        let b = ID;
        let p = |x: f64, y: f64, z: f64| ponto(o, b, x, y, z);
        let fundo: FaceConcreto = vec![pol_l().iter().map(|q| p(q[0], q[1], 0.0)).collect()];
        let topo_esq: FaceConcreto = vec![vec![
            p(0.0, 0.0, l),
            p(0.5, 0.0, l),
            p(0.5, 2.0, l),
            p(0.0, 2.0, l),
        ]];
        let topo_dir: FaceConcreto = vec![vec![
            p(0.5, 0.0, l),
            p(2.0, 0.0, l),
            p(2.0, 1.0, l),
            p(1.0, 1.0, l),
            p(1.0, 2.0, l),
            p(0.5, 2.0, l),
        ]];
        let mut laterais: Vec<FaceConcreto> = Vec::new();
        let pol = pol_l();
        for (a, bb) in pares(&pol) {
            laterais.push(vec![vec![
                p(a[0], a[1], 0.0),
                p(bb[0], bb[1], 0.0),
                p(bb[0], bb[1], l),
                p(a[0], a[1], l),
            ]]);
        }
        let mut solido: SolidoConcreto = Vec::new();
        if base_primeiro {
            solido.push(fundo);
            solido.push(topo_esq);
            solido.push(topo_dir);
            solido.extend(laterais);
        } else {
            // a 1ª face é a parede x = 2 (normal em x)
            let parede_x2 = laterais.remove(1);
            solido.push(parede_x2);
            solido.push(fundo);
            solido.push(topo_esq);
            solido.push(topo_dir);
            solido.extend(laterais);
        }
        solido
    }

    fn caixa_de(m: [f64; 3]) -> Forma {
        Forma::Caixa(Caixa {
            centro_m: [0.0; 3],
            eixos: ID,
            medidas_m: m,
        })
    }

    fn placa_6x4() -> PrismaReto {
        let forma =
            reconhecer(&caixa_solido([3.0, 2.0, 0.15], ID, [6.0, 4.0, 0.3])).expect("caixa");
        forma.como_placa()
    }

    fn abertura(x0: f64, x1: f64, y0: f64, y1: f64) -> SolidoConcreto {
        caixa_solido(
            [(x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.15],
            ID,
            [x1 - x0, y1 - y0, 0.5],
        )
    }

    // -------- reconhecer: uma variante por teste

    #[test]
    fn nao_reconhecido_solido_vazio() {
        assert_eq!(reconhecer(&Vec::new()), Err(NaoReconhecido::SolidoVazio));
        assert_eq!(
            reconhecer(&vec![Vec::new()]),
            Err(NaoReconhecido::SolidoVazio)
        );
    }

    #[test]
    fn nao_reconhecido_coordenada_nao_finita() {
        let mut s = caixa_solido([0.0; 3], ID, [1.0, 1.0, 1.0]);
        s[0][0][0][0] = f64::NAN;
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::CoordenadaNaoFinita));
    }

    #[test]
    fn nao_reconhecido_face_sem_area() {
        // face com 2 pontos: menos de três pontos no laço de fora
        let s: SolidoConcreto = vec![vec![vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]]];
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::FaceSemArea));
        // face com três pontos colineares: área nula
        let s: SolidoConcreto = vec![vec![vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
        ]]];
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::FaceSemArea));
    }

    #[test]
    fn nao_reconhecido_face_inclinada() {
        // tetraedro: a 4ª face não é paralela nem perpendicular às outras
        let o = [0.0, 0.0, 0.0];
        let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        let s: SolidoConcreto = vec![
            vec![vec![o, x, y]],
            vec![vec![o, x, z]],
            vec![vec![o, y, z]],
            vec![vec![x, y, z]],
        ];
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::FaceInclinada));
    }

    #[test]
    fn nao_reconhecido_solido_sem_espessura() {
        // dois quadrados iguais no plano z = 0, com sentidos opostos
        let q = retangulo(1.0, 1.0)
            .iter()
            .map(|p| [p[0], p[1], 0.0])
            .collect::<Vec<V3>>();
        let mut inverso = q.clone();
        inverso.reverse();
        let s: SolidoConcreto = vec![vec![q], vec![inverso]];
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::SolidoSemEspessura));
    }

    #[test]
    fn nao_reconhecido_vertice_fora_das_tampas() {
        // L com o topo partido e a 1ª face sendo a parede x = 2: a direção x falha por vértice fora
        let s = l_com_topo_partido([0.0; 3], 3.0, false);
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::VerticeForaDasTampas));
    }

    #[test]
    fn nao_reconhecido_tampa_em_varias_faces() {
        // o mesmo L com o topo partido e a base de 1ª: a direção z falha por duas tampas no topo
        let s = l_com_topo_partido([0.0; 3], 3.0, true);
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::TampaEmVariasFaces));
    }

    #[test]
    fn nao_reconhecido_poucas_faces_laterais() {
        // retângulo com só duas paredes (x = 0 e x = a): sólido aberto
        let completo = caixa_solido([0.0; 3], ID, [1.0, 1.0, 1.0]);
        let s: SolidoConcreto = vec![
            completo[0].clone(),
            completo[1].clone(),
            completo[3].clone(),
            completo[5].clone(),
        ];
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::PoucasFacesLaterais));
    }

    #[test]
    fn nao_reconhecido_tampa_degenerada() {
        // tampa de lado 5e-5 m (menor que COMPRIMENTO) e espessura de 1 m
        let s = caixa_solido([0.0; 3], ID, [5e-5, 5e-5, 1.0]);
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::TampaDegenerada));
    }

    #[test]
    fn nao_reconhecido_tampas_diferentes() {
        // L de espessura 3 com a tampa de cima deslocada 0,5 mm em x: não é o mesmo laço da base
        let mut s = extrudado([0.0; 3], ID, &pol_l(), &[], 3.0);
        for q in &mut s[1][0] {
            q[0] += 5e-4;
        }
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::TampasDiferentes));
    }

    #[test]
    fn tampa_com_vertice_colinear_so_no_topo_e_aceita() {
        // L com um vértice extra no meio do topo, colinear: a tampa limpa tem os mesmos 6 vértices da base
        let base = ID;
        let o = [0.0; 3];
        let p = |x: f64, y: f64, z: f64| ponto(o, base, x, y, z);
        let fundo: FaceConcreto = vec![pol_l().iter().map(|q| p(q[0], q[1], 0.0)).collect()];
        let topo: FaceConcreto = vec![vec![
            p(0.0, 0.0, 3.0),
            p(1.0, 0.0, 3.0),
            p(2.0, 0.0, 3.0),
            p(2.0, 1.0, 3.0),
            p(1.0, 1.0, 3.0),
            p(1.0, 2.0, 3.0),
            p(0.0, 2.0, 3.0),
        ]];
        let mut s: SolidoConcreto = vec![fundo, topo];
        for (a, bb) in pares(&pol_l()) {
            s.push(vec![vec![
                p(a[0], a[1], 0.0),
                p(bb[0], bb[1], 0.0),
                p(bb[0], bb[1], 3.0),
                p(a[0], a[1], 3.0),
            ]]);
        }
        match reconhecer(&s) {
            Ok(Forma::Prisma(pr)) => assert_eq!(pr.contorno_m.len(), 6),
            outro => panic!("L com vértice colinear no topo tem de ser prisma: {outro:?}"),
        }
    }

    #[test]
    fn nao_reconhecido_tampa_com_laco_repetido_e_reconhecida_por_outra_direcao() {
        // a tampa de cima tem o mesmo laço duas vezes: a direção z falha por «tampas diferentes» e a
        // direção y reconhece a mesma caixa 2 × 3 × 1 (o reconhecimento não mudou da v2 para a v3)
        let base = ID;
        let o = [0.0; 3];
        let mut s = extrudado(o, base, &retangulo(2.0, 1.0), &[], 3.0);
        let laco = s.get(1).and_then(|t| t.first()).cloned();
        if let (Some(topo), Some(laco)) = (s.get_mut(1), laco) {
            topo.push(laco);
        }
        match reconhecer(&s) {
            Ok(Forma::Caixa(c)) => {
                let mut m = c.medidas_m;
                m.sort_by(f64::total_cmp);
                for (obtido, esperado) in m.iter().zip([1.0, 2.0, 3.0]) {
                    assert!((obtido - esperado).abs() < 1e-9, "{m:?}");
                }
            }
            outro => panic!("tem de ser caixa pela 2ª direção: {outro:?}"),
        }
    }

    #[test]
    fn nao_e_prisma_reto_so_tem_texto() {
        // por construção, `reconhecer` sempre guarda o motivo da 1ª direção; a variante fica para o
        // caso sem motivo, e aqui se confere só o texto fixo
        assert_eq!(
            NaoReconhecido::NaoEPrismaReto.to_string(),
            "não é prisma reto"
        );
    }

    #[test]
    fn textos_dos_motivos_sao_os_do_protótipo() {
        let textos = [
            (NaoReconhecido::SolidoVazio, "sólido vazio"),
            (NaoReconhecido::CoordenadaNaoFinita, "coordenada não finita"),
            (NaoReconhecido::FaceSemArea, "face sem área"),
            (NaoReconhecido::FaceInclinada, "face inclinada"),
            (NaoReconhecido::SolidoSemEspessura, "sólido sem espessura"),
            (
                NaoReconhecido::VerticeForaDasTampas,
                "vértice fora das duas tampas",
            ),
            (
                NaoReconhecido::TampaEmVariasFaces,
                "tampa em mais de uma face",
            ),
            (
                NaoReconhecido::PoucasFacesLaterais,
                "menos de três faces laterais",
            ),
            (NaoReconhecido::NaoEPrismaReto, "não é prisma reto"),
            (NaoReconhecido::TampaDegenerada, "tampa degenerada"),
            (NaoReconhecido::TampasDiferentes, "tampas diferentes"),
        ];
        for (motivo, texto) in textos {
            assert_eq!(motivo.to_string(), texto);
        }
        let aberturas = [
            (
                AberturaNaoServe::NaoEPrismaReto,
                "abertura que não é prisma reto",
            ),
            (
                AberturaNaoServe::Inclinada,
                "abertura inclinada em relação à peça",
            ),
            (AberturaNaoServe::ComFuro, "abertura com furo"),
            (
                AberturaNaoServe::NaoAtravessa,
                "abertura que não atravessa a peça",
            ),
            (AberturaNaoServe::NaBorda, "abertura na borda da peça"),
            (
                AberturaNaoServe::TocaOutroFuro,
                "abertura que toca outro furo",
            ),
        ];
        for (motivo, texto) in aberturas {
            assert_eq!(motivo.to_string(), texto);
        }
    }

    #[test]
    fn cubo_empates_saem_na_ordem_de_aparicao() {
        // a 1ª face (fundo, normal em z) manda: o eixo da caixa de peso 2 é ±z
        let forma = reconhecer(&caixa_solido([1.0, 2.0, 3.0], ID, [0.2, 0.2, 0.2])).expect("cubo");
        let Forma::Caixa(cx) = forma else {
            panic!("cubo tem de ser caixa");
        };
        assert!((cx.eixos[2][2].abs() - 1.0).abs() < 1e-9);
        for m in cx.medidas_m {
            assert!((m - 0.2).abs() < 1e-9);
        }
        assert_eq!(propor(&Forma::Caixa(cx)), Some(ReceitaProposta::Laje));
    }

    #[test]
    fn lado_mais_comprido_so_por_menos_de_um_micrometro_nao_troca_o_eixo() {
        // retângulo 2,0 × 2,0000005: o 2º lado é mais comprido só 0,5 µm, dentro da tolerância de
        // empate; o eixo u continua no 1º lado (x)
        let forma = reconhecer(&caixa_solido([0.0; 3], ID, [2.0, 2.0 + 5e-7, 3.0])).expect("caixa");
        let Forma::Caixa(cx) = forma else {
            panic!("caixa tem de sair como caixa");
        };
        assert!((cx.eixos[0][0].abs() - 1.0).abs() < 1e-9);
        assert!((cx.medidas_m[0] - 2.0).abs() < 1e-9);
    }

    #[test]
    fn chave_furo_arredonda_na_grade_de_um_micrometro() {
        // 0,7 µm vai para 1 (um floor daria 0); o sinal também vale
        assert_eq!(chave_furo(&[[0.7e-6, 0.0]]), (1, 0));
        assert_eq!(chave_furo(&[[-0.7e-6, 0.0]]), (-1, 0));
    }

    #[test]
    fn nao_reconhecido_tampa_de_area_quase_nula() {
        // a face tem 1,125e-9 m² (passa do mínimo), mas o vértice (0,75 mm; 1,8 µm) está a 0,9 µm da
        // aresta BC, abaixo de PLANO_FORMA: sai na limpeza, e o contorno que sobra (triângulo de
        // 9e-10 m²) só é recusado pela checagem de área do contorno
        let pol = vec![[0.0, 0.0], [1e-3, 0.0], [0.75e-3, 1.8e-6], [0.5e-3, 1.8e-6]];
        let s = extrudado([0.0; 3], ID, &pol, &[], 1.0);
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::TampaDegenerada));
    }

    #[test]
    fn caixa_fina_de_meio_milimetro_e_reconhecida() {
        // 0,5 mm entre as tampas: a tolerância de plano é a de PLANO_FORMA, não uma de 1 mm
        let forma = reconhecer(&caixa_solido([0.0; 3], ID, [2.0, 1.0, 5e-4])).expect("caixa fina");
        let Forma::Caixa(cx) = forma else {
            panic!("caixa fina tem de sair como caixa");
        };
        // o eixo de espessura é w = ±z, com a medida de 5e-4 (sem a tolerância certa, sai pelo eixo x)
        assert!((cx.eixos[2][2].abs() - 1.0).abs() < 1e-9);
        assert!((cx.medidas_m[2] - 5e-4).abs() < 1e-9);
    }

    #[test]
    fn caixa_com_tampa_partida_e_reconhecida_por_outro_eixo() {
        // caixa 2 x 1 x 0,5 com a tampa de cima partida em duas faces (em x = 1): a direção z falha
        // por duas tampas no topo, e a caixa sai pelo eixo y
        let p = |x: f64, y: f64, z: f64| ponto([0.0; 3], ID, x, y, z);
        let l = 0.5;
        let mut s: SolidoConcreto = vec![
            vec![vec![
                p(0.0, 0.0, 0.0),
                p(2.0, 0.0, 0.0),
                p(2.0, 1.0, 0.0),
                p(0.0, 1.0, 0.0),
            ]],
            vec![vec![
                p(0.0, 0.0, l),
                p(1.0, 0.0, l),
                p(1.0, 1.0, l),
                p(0.0, 1.0, l),
            ]],
            vec![vec![
                p(1.0, 0.0, l),
                p(2.0, 0.0, l),
                p(2.0, 1.0, l),
                p(1.0, 1.0, l),
            ]],
        ];
        let arestas = [
            ((0.0, 0.0), (2.0, 0.0)),
            ((2.0, 0.0), (2.0, 1.0)),
            ((2.0, 1.0), (0.0, 1.0)),
            ((0.0, 1.0), (0.0, 0.0)),
        ];
        for (a, b) in arestas {
            s.push(vec![vec![
                p(a.0, a.1, 0.0),
                p(b.0, b.1, 0.0),
                p(b.0, b.1, l),
                p(a.0, a.1, l),
            ]]);
        }
        assert!(matches!(reconhecer(&s), Ok(Forma::Caixa(_))));
    }

    #[test]
    fn retangulo_obliquo_vira_prisma_de_paralelogramo() {
        // caixa de 2 x 1 x 0,5 com a tampa de cima deslocada em x: as paredes são paralelogramos
        let base = ID;
        let o = [0.0; 3];
        let p = |x: f64, y: f64, z: f64| ponto(o, base, x, y, z);
        let deslocado = 0.3;
        let fundo: FaceConcreto = vec![vec![
            p(0.0, 0.0, 0.0),
            p(2.0, 0.0, 0.0),
            p(2.0, 1.0, 0.0),
            p(0.0, 1.0, 0.0),
        ]];
        let topo: FaceConcreto = vec![vec![
            p(deslocado, 0.0, 0.5),
            p(2.0 + deslocado, 0.0, 0.5),
            p(2.0 + deslocado, 1.0, 0.5),
            p(deslocado, 1.0, 0.5),
        ]];
        let s: SolidoConcreto = vec![
            fundo,
            topo,
            vec![vec![
                p(0.0, 0.0, 0.0),
                p(2.0, 0.0, 0.0),
                p(2.0 + deslocado, 0.0, 0.5),
                p(deslocado, 0.0, 0.5),
            ]],
            vec![vec![
                p(0.0, 1.0, 0.0),
                p(2.0, 1.0, 0.0),
                p(2.0 + deslocado, 1.0, 0.5),
                p(deslocado, 1.0, 0.5),
            ]],
            vec![vec![
                p(0.0, 0.0, 0.0),
                p(0.0, 1.0, 0.0),
                p(deslocado, 1.0, 0.5),
                p(deslocado, 0.0, 0.5),
            ]],
            vec![vec![
                p(2.0, 0.0, 0.0),
                p(2.0, 1.0, 0.0),
                p(2.0 + deslocado, 1.0, 0.5),
                p(2.0 + deslocado, 0.0, 0.5),
            ]],
        ];
        match reconhecer(&s) {
            Ok(Forma::Prisma(pr)) => assert_eq!(pr.contorno_m.len(), 4),
            outro => panic!("paralelogramo tem de ser prisma: {outro:?}"),
        }
    }

    #[test]
    fn caixa_do_prisma_recusa_quatro_vertices_sem_angulo_reto() {
        // mesmo caso oblíquo: o contorno tem 4 vértices, mas nenhum ângulo reto
        let pr = PrismaReto {
            origem_m: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            w: [0.0, 0.0, 1.0],
            comprimento_m: 0.5,
            contorno_m: vec![[0.0, 0.0], [2.0, 0.0], [2.3, 1.0], [0.3, 1.0]],
            furos_m: Vec::new(),
        };
        assert!(caixa_do_prisma(&pr).is_none());
    }

    #[test]
    fn caixa_do_prisma_aceita_retangulo_com_angulos_retos() {
        let pr = PrismaReto {
            origem_m: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            w: [0.0, 0.0, 1.0],
            comprimento_m: 0.5,
            contorno_m: vec![[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]],
            furos_m: Vec::new(),
        };
        assert!(caixa_do_prisma(&pr).is_some());
    }

    // -------- propor: as cinco regras da caixa e as duas do prisma, nas fronteiras

    #[test]
    fn propor_pilar_na_fronteira() {
        // dv = 3·dh1 (0,75 = 3 · 0,25) é pilar
        assert_eq!(
            propor(&caixa_de([0.25, 0.25, 0.75])),
            Some(ReceitaProposta::Pilar)
        );
    }

    #[test]
    fn propor_logo_abaixo_de_3_vezes_dh1_cai_na_regra_2_vezes_e_pilar() {
        // dv um pouco menor que 3·dh1 (0,7499 < 0,75·(1 − 1e-6)): não vale o 1º termo da regra 1, mas vale o
        // 2º (dv ≥ 2·dh1 e dh1 < 5·dh2: seção 25 × 25) e sai pilar. Antes (v2) saía parede.
        assert_eq!(
            propor(&caixa_de([0.25, 0.25, 0.7499])),
            Some(ReceitaProposta::Pilar)
        );
    }

    #[test]
    fn propor_laje_na_fronteira() {
        // dh2 = 3·dv (0,75 = 3 · 0,25) é laje
        assert_eq!(
            propor(&caixa_de([1.0, 0.75, 0.25])),
            Some(ReceitaProposta::Laje)
        );
    }

    #[test]
    fn propor_logo_abaixo_da_fronteira_da_laje_e_viga() {
        // dh2 = 0,75 vale laje; logo abaixo (0,7499), dh1 = 2,5 ≥ 3·dv e dv < 5·dh2: viga pela 3ª regra
        assert_eq!(
            propor(&caixa_de([2.5, 0.75, 0.25])),
            Some(ReceitaProposta::Laje)
        );
        assert_eq!(
            propor(&caixa_de([2.5, 0.7499, 0.25])),
            Some(ReceitaProposta::Viga)
        );
    }

    #[test]
    fn propor_viga_20_por_70_e_viga() {
        // vão de 6 m, 20 × 70: antes saía parede (regra 3 antiga); agora é viga pela 3ª regra
        assert_eq!(
            propor(&caixa_de([6.0, 0.20, 0.70])),
            Some(ReceitaProposta::Viga)
        );
    }

    #[test]
    fn propor_parede_10_por_3_por_0_3_e_parede() {
        // parede comprida e fina, dv = 3 m: a 3ª regra não vale (dv ≥ 5·dh2), e a 4ª dá parede
        assert_eq!(
            propor(&caixa_de([10.0, 0.3, 3.0])),
            Some(ReceitaProposta::Parede)
        );
    }

    #[test]
    fn propor_dv_igual_a_5_dh2_exato_e_viga() {
        // dh1 = 10 ≥ 3·max(dv, dh2), e dv = 5·dh2 exato (1,0 = 5 · 0,2): a 3ª regra usa `5·dh2 ≥ dv` com a
        // folga, então a razão 5 exata é viga (antes, v2, saía parede)
        assert_eq!(
            propor(&caixa_de([10.0, 0.2, 1.0])),
            Some(ReceitaProposta::Viga)
        );
    }

    #[test]
    fn cubo_laje_com_espessura_no_eixo_mais_vertical() {
        // cubo 0,2 com os eixos embaralhados: a laje sai com w vertical, em qualquer ordem dos eixos
        let m = [0.2, 0.2, 0.2];
        for eixos in [ID, [ID[2], ID[0], ID[1]], [ID[1], ID[2], ID[0]]] {
            let cx = Caixa {
                centro_m: [0.0; 3],
                eixos,
                medidas_m: m,
            };
            assert_eq!(
                propor(&Forma::Caixa(cx.clone())),
                Some(ReceitaProposta::Laje)
            );
            assert!(cx.como_placa(None).w[2].abs() > 0.9, "{:?}", eixos);
        }
    }

    #[test]
    fn peca_de_0_05_mm_de_largura_e_solido_sem_espessura() {
        let s = caixa_solido([0.0; 3], ID, [0.00005, 1.0, 1.0]);
        assert_eq!(reconhecer(&s), Err(NaoReconhecido::SolidoSemEspessura));
    }

    #[test]
    fn propor_parede_na_fronteira() {
        // dv = 3·dh2 (0,75 = 3 · 0,25) é parede
        assert_eq!(
            propor(&caixa_de([0.5, 0.25, 0.75])),
            Some(ReceitaProposta::Parede)
        );
    }

    #[test]
    fn propor_dv_entre_2_e_3_vezes_dh2_e_viga_pela_regra_3() {
        // dv = 0,45 entre 2 e 3 vezes dh2 (0,2): não é parede (a última regra só daria parede com dh2 < dv);
        // dh1 = 1,4 ≥ 3·dv (1,35) e 5·dh2 ≥ dv: é viga pela 3ª regra
        assert_eq!(
            propor(&caixa_de([1.4, 0.2, 0.45])),
            Some(ReceitaProposta::Viga)
        );
    }

    #[test]
    fn propor_viga_na_fronteira() {
        // dh1 = 3·max(dv, dh2) (0,75 = 3 · 0,25) é viga
        assert_eq!(
            propor(&caixa_de([0.75, 0.25, 0.25])),
            Some(ReceitaProposta::Viga)
        );
    }

    #[test]
    fn propor_regra_final_laje_se_dv_nao_passa_de_dh2() {
        // cubo 0,2: dv = dh2, então laje
        assert_eq!(
            propor(&caixa_de([0.2, 0.2, 0.2])),
            Some(ReceitaProposta::Laje)
        );
        // dv maior que dh2 sem regra anterior: parede
        assert_eq!(
            propor(&caixa_de([0.4, 0.4, 0.5])),
            Some(ReceitaProposta::Parede)
        );
    }

    #[test]
    fn propor_prisma_laje_e_nenhuma() {
        let contorno = vec![
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ];
        let mut pr = PrismaReto {
            origem_m: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            w: [0.0, 0.0, 1.0],
            comprimento_m: 1.0,
            contorno_m: contorno.clone(),
            furos_m: Vec::new(),
        };
        // o menor lado da caixa do contorno L é 2,0: comprimento 1,0 não passa dele, é laje
        assert_eq!(
            propor(&Forma::Prisma(pr.clone())),
            Some(ReceitaProposta::Laje)
        );
        // comprimento acima do menor lado (2,5 > 2,0): sem receita
        pr.comprimento_m = 2.5;
        assert_eq!(propor(&Forma::Prisma(pr)), None);
    }

    // -------- receitas da caixa

    #[test]
    fn como_placa_com_indice_fora_da_faixa_vale_como_none() {
        let cx = Caixa {
            centro_m: [1.0, 2.0, 3.0],
            eixos: ID,
            medidas_m: [4.0, 2.0, 0.3],
        };
        assert_eq!(cx.como_placa(Some(7)), cx.como_placa(None));
        assert!((cx.como_placa(None).comprimento_m - 0.3).abs() < 1e-9);
    }

    #[test]
    fn laje_sai_em_centimetros() {
        let placa = PrismaReto {
            origem_m: [1.0, 2.0, 3.0],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            w: [0.0, 0.0, 1.0],
            comprimento_m: 0.12,
            contorno_m: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]],
            furos_m: Vec::new(),
        };
        let (laje, plano) = placa.laje();
        assert!((laje.espessura_cm - 12.0).abs() < 1e-9);
        assert!((laje.contorno[2].x - 500.0).abs() < 1e-9);
        assert!((laje.contorno[2].y - 400.0).abs() < 1e-9);
        assert!(laje.aberturas.is_empty());
        assert!(plano.fundo_segue_uxv);
        assert!((plano.origem_m[2] - 3.0).abs() < 1e-9);
    }

    #[test]
    fn utm_da_mesma_caixa_mesmas_medidas() {
        let m = [0.8, 0.4, 3.0];
        let na_origem = reconhecer(&caixa_solido([0.0; 3], ID, m)).expect("origem");
        let em_utm =
            reconhecer(&caixa_solido([650_000.0, 7_000_000.0, 300.0], ID, m)).expect("utm");
        let (Forma::Caixa(a), Forma::Caixa(b)) = (na_origem, em_utm) else {
            panic!("as duas tem de ser caixa");
        };
        for k in 0..3 {
            assert!((med(&a.medidas_m, k) - med(&b.medidas_m, k)).abs() < 1e-7);
        }
    }

    #[test]
    fn retorno_da_caixa_como_pilar_viga_e_parede_bate_com_as_medidas() {
        let cx = Caixa {
            centro_m: [10.0, 20.0, 5.0],
            eixos: ID,
            medidas_m: [0.3, 0.4, 3.0],
        };
        let (pilar, pose) = cx.como_pilar();
        assert!((pilar.comprimento_cm - 300.0).abs() < 1e-9);
        assert!((pose.origem_m[2] - 3.5).abs() < 1e-9);
        assert!((cross(pose.a, pose.b)[2] - 1.0).abs() < 1e-9);
        // viga: comprimento é o horizontal mais comprido (0,4 m); largura é o outro (0,3 m)
        let (viga, _) = cx.como_viga();
        assert!((viga.comprimento_cm - 40.0).abs() < 1e-9);
        assert!((viga.largura_cm - 30.0).abs() < 1e-9);
        let (parede, pose_p) = cx.como_parede();
        assert!((parede.comprimento_cm - 40.0).abs() < 1e-9);
        assert!((parede.espessura_base_cm - 30.0).abs() < 1e-9);
        assert!((cross(pose_p.e1, pose_p.e2)[2] - 1.0).abs() < 1e-9);
    }

    // -------- aberturas

    /// Erro esperado de `com_aberturas`: a abertura de índice `indice` e o motivo.
    fn recusa(indice: usize, motivo: AberturaNaoServe) -> AberturaRecusada {
        AberturaRecusada { indice, motivo }
    }

    /// Abertura inclinada de 0,5 rad em torno de x, centrada em `c`, sobre a placa 6 × 4 × 0,3.
    fn abertura_inclinada(c: V3) -> SolidoConcreto {
        let a: f64 = 0.5;
        let base = [
            [1.0, 0.0, 0.0],
            [0.0, a.cos(), a.sin()],
            [0.0, -a.sin(), a.cos()],
        ];
        caixa_solido(c, base, [1.0, 1.0, 0.5])
    }

    #[test]
    fn abertura_que_nao_e_prisma_reto() {
        // face de 2 pontos dentro da placa: toca a placa (então é reconhecida) e não é prisma reto. (Sólido
        // vazio não serve: não toca e é ignorado antes de reconhecer, como no protótipo.)
        let placa = placa_6x4();
        let s: SolidoConcreto = vec![vec![vec![[3.0, 2.0, -0.1], [3.0, 2.0, 0.4]]]];
        assert_eq!(
            placa.com_aberturas(&[s]),
            Err(recusa(0, AberturaNaoServe::NaoEPrismaReto))
        );
    }

    #[test]
    fn abertura_vazia_e_ignorada() {
        // sólido sem faces não toca a placa: é ignorado antes de reconhecer, e a placa sai igual
        let placa = placa_6x4();
        let com = placa.com_aberturas(&[Vec::new()]).expect("ignorada");
        assert!(com.furos_m.is_empty());
        assert_eq!(com.contorno_m, placa.contorno_m);
    }

    #[test]
    fn abertura_inclinada_em_relacao_a_peca() {
        let placa = placa_6x4();
        let s = abertura_inclinada([1.5, 1.5, 0.15]);
        assert_eq!(
            placa.com_aberturas(&[s]),
            Err(recusa(0, AberturaNaoServe::Inclinada))
        );
    }

    #[test]
    fn abertura_inclinada_e_acima_da_peca_e_ignorada() {
        // inclinada e inteira acima da peça (z de 1,6 a 2,4): não toca a placa, é ignorada antes de reconhecer
        let placa = placa_6x4();
        let com = placa
            .com_aberturas(&[abertura_inclinada([1.5, 1.5, 2.0])])
            .expect("ignorada");
        assert!(com.furos_m.is_empty());
        assert_eq!(com.contorno_m, placa.contorno_m);
    }

    #[test]
    fn abertura_em_l_inclinada_em_relacao_a_peca() {
        // prisma em L (não é caixa), reto mas girado 0,5 rad em torno de x: inclinado em relação à placa
        let placa = placa_6x4();
        let a: f64 = 0.5;
        let base = [
            [1.0, 0.0, 0.0],
            [0.0, a.cos(), a.sin()],
            [0.0, -a.sin(), a.cos()],
        ];
        let s = extrudado([0.0; 3], base, &pol_l(), &[], 0.5);
        assert_eq!(
            placa.com_aberturas(&[s]),
            Err(recusa(0, AberturaNaoServe::Inclinada))
        );
    }

    #[test]
    fn abertura_com_furo() {
        let placa = placa_6x4();
        let furo = vec![[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]];
        let s = extrudado([1.0, 1.0, -0.1], ID, &retangulo(1.0, 1.0), &[furo], 0.5);
        assert_eq!(
            placa.com_aberturas(&[s]),
            Err(recusa(0, AberturaNaoServe::ComFuro))
        );
    }

    #[test]
    fn abertura_que_nao_atravessa_a_peca() {
        let placa = placa_6x4();
        // z de 0,1 a 0,6: começa acima da face de baixo
        let s = caixa_solido([1.5, 1.5, 0.35], ID, [1.0, 1.0, 0.5]);
        assert_eq!(
            placa.com_aberturas(&[s]),
            Err(recusa(0, AberturaNaoServe::NaoAtravessa))
        );
    }

    #[test]
    fn abertura_que_encosta_na_borda_vira_entalhe() {
        // encosta na borda x = 0 por dentro: o retângulo 1 × 1 no meio da borda esquerda vira entalhe
        // (contorno de 8 vértices, área 23 m²)
        let com = placa_6x4()
            .com_aberturas(&[abertura(0.0, 1.0, 1.0, 2.0)])
            .expect("entalhe");
        assert_eq!(com.contorno_m.len(), 8, "{:?}", com.contorno_m);
        assert!(com.furos_m.is_empty());
        assert!((area2d(&com.contorno_m).abs() - 23.0).abs() < 1e-3);
    }

    #[test]
    fn abertura_que_toca_outro_furo() {
        let placa = placa_6x4();
        // duas aberturas encostadas (x = 2): a 2ª, de índice 1, toca a 1ª
        let r = placa.com_aberturas(&[abertura(1.0, 2.0, 1.0, 2.0), abertura(2.0, 3.0, 1.0, 2.0)]);
        assert_eq!(r, Err(recusa(1, AberturaNaoServe::TocaOutroFuro)));
    }

    /// Área (m²) do contorno de uma placa, em módulo.
    fn area_do(pr: &PrismaReto) -> f64 {
        area2d(&pr.contorno_m).abs()
    }

    #[test]
    fn porta_rente_ao_pe_vira_entalhe_de_8_vertices_com_area_certa() {
        // porta 1,0 × 2,1 com o pé na borda de baixo (y = 0): sai 24 − 2,1 = 21,9 m² de contorno
        let com = placa_6x4()
            .com_aberturas(&[abertura(1.0, 2.0, 0.0, 2.1)])
            .expect("porta");
        assert_eq!(com.contorno_m.len(), 8, "{:?}", com.contorno_m);
        assert!((area_do(&com) - 21.9).abs() < 1e-3, "{}", area_do(&com));
        assert!(com.furos_m.is_empty());
    }

    #[test]
    fn porta_que_passa_5_cm_da_borda_da_o_mesmo_contorno() {
        // a mesma porta, mas com o pé 5 cm abaixo da borda: o contorno sai igual, a menos de 1e-4 m
        let rente = placa_6x4()
            .com_aberturas(&[abertura(1.0, 2.0, 0.0, 2.1)])
            .expect("rente");
        let passa = placa_6x4()
            .com_aberturas(&[abertura(1.0, 2.0, -0.05, 2.1)])
            .expect("passa");
        assert_eq!(passa.contorno_m.len(), rente.contorno_m.len());
        for (a, b) in passa.contorno_m.iter().zip(&rente.contorno_m) {
            assert!(
                (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4,
                "{a:?} {b:?}"
            );
        }
    }

    #[test]
    fn abertura_no_canto_vira_entalhe_em_l() {
        // canto (6, 4): o retângulo 1 × 1 nele corta a peça em L, com 6 vértices e área 23 m²
        let com = placa_6x4()
            .com_aberturas(&[abertura(5.0, 6.0, 3.0, 4.0)])
            .expect("canto");
        assert_eq!(com.contorno_m.len(), 6, "{:?}", com.contorno_m);
        assert!((area_do(&com) - 23.0).abs() < 1e-3, "{}", area_do(&com));
    }

    #[test]
    fn abertura_nao_convexa_na_borda_e_nao_borda() {
        // L que encosta na borda x = 0 por dentro: não é convexa, então não dá entalhe
        let l: Pol = vec![
            [0.0, 1.0],
            [2.0, 1.0],
            [2.0, 2.0],
            [1.0, 2.0],
            [1.0, 3.0],
            [0.0, 3.0],
        ];
        let s = extrudado([0.0, 0.0, -0.1], ID, &l, &[], 0.5);
        assert_eq!(
            placa_6x4().com_aberturas(&[s]),
            Err(recusa(0, AberturaNaoServe::NaBorda))
        );
    }

    #[test]
    fn rasgo_que_cruza_a_peca_e_parte_a_peca() {
        // rasgo de lado a lado (x de −1 a 7, y de 1 a 2): cruza a borda em 4 pontos
        assert_eq!(
            placa_6x4().com_aberturas(&[abertura(-1.0, 7.0, 1.0, 2.0)]),
            Err(recusa(0, AberturaNaoServe::ParteAPeca))
        );
    }

    #[test]
    fn abertura_que_cobre_a_peca_maior_e_cobre() {
        // maior que a peça (B1: −1 a 7 por −1 a 5): contém a peça inteira, dá erro e não Ok sem furo
        assert_eq!(
            placa_6x4().com_aberturas(&[abertura(-1.0, 7.0, -1.0, 5.0)]),
            Err(recusa(0, AberturaNaoServe::CobreAPeca))
        );
    }

    #[test]
    fn abertura_igual_a_peca_cobre_a_peca() {
        // do tamanho exato da peça: a borda coincide, e o alargamento a deixa inteira dentro: cobre
        assert_eq!(
            placa_6x4().com_aberturas(&[abertura(0.0, 6.0, 0.0, 4.0)]),
            Err(recusa(0, AberturaNaoServe::CobreAPeca))
        );
    }

    #[test]
    fn porta_e_janela_dao_1_entalhe_e_1_furo() {
        let com = placa_6x4()
            .com_aberturas(&[abertura(1.0, 2.0, 0.0, 2.1), abertura(3.0, 4.0, 1.0, 2.0)])
            .expect("porta e janela");
        assert_eq!(com.contorno_m.len(), 8);
        assert_eq!(com.furos_m.len(), 1);
    }

    #[test]
    fn entalhe_que_engole_furo_existente_e_toca_outro_furo() {
        // a placa já vem com a janela furada (1,3 a 1,6 por 0,5 a 1,0): a porta entalha e engole o furo
        let mut placa = placa_6x4();
        placa
            .furos_m
            .push(vec![[1.3, 0.5], [1.6, 0.5], [1.6, 1.0], [1.3, 1.0]]);
        let r = placa.com_aberturas(&[abertura(1.0, 2.0, 0.0, 2.1)]);
        assert_eq!(r, Err(recusa(0, AberturaNaoServe::TocaOutroFuro)));
    }

    #[test]
    fn janela_inteira_dentro_do_vao_da_porta_que_vem_depois_e_descartada() {
        // janela (1,3 a 1,6 por 0,5 a 1,0) antes da porta (1 a 2, rente ao pé). Entalhes primeiro: a porta
        // entalha, e a janela, que agora está fora do contorno e não toca nele, é descartada sem erro. Antes
        // (v2, furo na hora) dava «toca outro furo».
        let novo = placa_6x4()
            .com_aberturas(&[abertura(1.3, 1.6, 0.5, 1.0), abertura(1.0, 2.0, 0.0, 2.1)])
            .expect("porta entalha; janela some");
        assert!(novo.furos_m.is_empty());
        assert_eq!(novo.contorno_m.len(), 8);
    }

    #[test]
    fn indice_do_erro_e_a_posicao_na_lista() {
        // a ruim em 2º lugar dá índice 1
        let r = placa_6x4().com_aberturas(&[
            abertura(1.0, 2.0, 1.0, 2.0),
            abertura_inclinada([1.5, 1.5, 0.15]),
        ]);
        assert_eq!(r, Err(recusa(1, AberturaNaoServe::Inclinada)));
        // com uma abertura ignorada (fora da peça) antes, o índice ainda é o da lista
        let r = placa_6x4().com_aberturas(&[
            abertura(7.0, 8.0, 1.0, 2.0),
            abertura_inclinada([1.5, 1.5, 0.15]),
        ]);
        assert_eq!(r, Err(recusa(1, AberturaNaoServe::Inclinada)));
    }

    #[test]
    fn abertura_encostada_por_fora_e_ignorada_e_contorno_sai_igual() {
        // triângulo que só toca o canto (0, 0) por fora, na diagonal: não é furo nem entalhe
        let tri: Pol = vec![[-0.5, 0.5], [0.5, -0.5], [-0.2, -0.3]];
        let s = extrudado([0.0, 0.0, -0.1], ID, &tri, &[], 0.5);
        let placa = placa_6x4();
        let com = placa.com_aberturas(&[s]).expect("ignorada");
        assert_eq!(com.contorno_m, placa.contorno_m);
        assert!(com.furos_m.is_empty());
    }

    #[test]
    fn entalhar_cruzamento_degenerado_repete_com_mais_alargamento() {
        // lado da abertura a 9,6 µm do canto (0, 0), em diagonal. Com 1 × ALARGA o lado alargado cai a 5e-7 do
        // canto (posição degenerada); com 2 × ALARGA o cruzamento sai em x = 14,6 µm: aceito (antes, v2, NaBorda).
        // Sobra uma lasca de 14,6 µm no canto, como nos outros entalhes que passam por perto da borda.
        let c_pol = -5e-7 + 1e-5 * std::f64::consts::SQRT_2;
        let pol: Pol = vec![[-1.0, -1.0 + c_pol], [1.0, 1.0 + c_pol], [-1.0, 3.0]];
        let contorno = placa_6x4().contorno_m;
        let novo = entalhar(&contorno, &pol).expect("repete com 2 × ALARGA");
        assert_eq!(novo.len(), 6, "{novo:?}");
    }

    #[test]
    fn abertura_interna_vira_furo_e_fora_e_ignorada() {
        let placa = placa_6x4();
        let com = placa
            .com_aberturas(&[abertura(1.0, 2.0, 1.0, 2.0)])
            .expect("interna");
        assert_eq!(com.furos_m.len(), 1);
        assert_eq!(com.furos_m[0].len(), 4);
        // abertura inteira fora do contorno é ignorada, não é erro
        let fora = placa
            .com_aberturas(&[abertura(7.0, 8.0, 1.0, 2.0)])
            .expect("fora");
        assert!(fora.furos_m.is_empty());
    }

    #[test]
    fn forma_como_placa_da_caixa_e_do_prisma() {
        let cx = Caixa {
            centro_m: [0.0; 3],
            eixos: ID,
            medidas_m: [2.0, 1.0, 0.2],
        };
        assert_eq!(Forma::Caixa(cx.clone()).como_placa(), cx.como_placa(None));
        let pr = placa_6x4();
        assert_eq!(Forma::Prisma(pr.clone()).como_placa(), pr);
    }

    #[test]
    fn abertura_inclinada_ao_lado_da_peca_e_ignorada() {
        // inclinada e inteira ao lado da peça (x de 6,5 a 7,5), cruzando a espessura: não toca, é ignorada
        let placa = placa_6x4();
        let com = placa
            .com_aberturas(&[abertura_inclinada([7.0, 2.0, 0.15])])
            .expect("ignorada");
        assert!(com.furos_m.is_empty());
        assert_eq!(com.contorno_m, placa.contorno_m);
    }

    #[test]
    fn abertura_inclinada_alem_da_borda_de_cima_e_ignorada() {
        // inclinada e inteira além da borda de cima (y de 4,44 a 5,56), cruzando a espessura: é ignorada
        let placa = placa_6x4();
        let com = placa
            .com_aberturas(&[abertura_inclinada([1.5, 5.0, 0.15])])
            .expect("ignorada");
        assert!(com.furos_m.is_empty());
        assert_eq!(com.contorno_m, placa.contorno_m);
    }

    #[test]
    fn entalhar_lado_paralelo_colado_a_borda_repete_com_mais_alargamento() {
        // lado de baixo da abertura a 10 µm para dentro da borda de baixo: com 1 × ALARGA o lado alargado cai
        // sobre a borda (paralelos que se tocam, degenerado); com 2 × ALARGA cruza. Aceito (antes, v2, NaBorda):
        // o entalhe sai 10 µm maior que a abertura, e a lasca de 10 µm abaixo dela some. Área 24 − 1,00006 m².
        let contorno = retangulo(6.0, 4.0);
        let abertura: Pol = vec![[1.0, 0.00001], [2.0, 0.00001], [2.0, 1.0], [1.0, 1.0]];
        let novo = entalhar(&contorno, &abertura).expect("repete com 2 × ALARGA");
        assert_eq!(novo.len(), 8, "{novo:?}");
        assert!(
            (area2d(&novo) - 22.99994).abs() < 1e-3,
            "área {}",
            area2d(&novo)
        );
    }

    #[test]
    fn entalhe_tira_vertice_colinear_do_contorno() {
        // vértice colinear (3, 0) no meio da borda de baixo: o entalhe da porta sai sem ele (8 vértices)
        let contorno: Pol = vec![[0.0, 0.0], [3.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
        let porta: Pol = vec![[1.0, 0.0], [2.0, 0.0], [2.0, 2.1], [1.0, 2.1]];
        let novo = entalhar(&contorno, &porta).expect("entalhe");
        assert_eq!(novo.len(), 8, "{novo:?}");
        assert!((area2d(&novo).abs() - 21.9).abs() < 1e-3);
    }

    #[test]
    fn sinal_canonico_ignora_componente_menor_que_a_tolerancia() {
        // z = −5e-7 é zero para a tolerância de eixo (1e-6): o sinal sai do x, que é positivo
        let e = [1.0, 0.0, -0.0000005];
        let s = sinal_canonico(e);
        assert!(
            s.iter().zip(e.iter()).all(|(a, b)| (a - b).abs() < 1e-12),
            "{s:?}"
        );
    }

    // -------- Parte 6D1 r4: regras novas de propor, entalhe com alargamento e três passos

    /// Placa 6 × 3 × 0,3 m (parede em pé de 6 m por 3 m), com o canto de baixo em (0, 0).
    fn placa_6x3() -> PrismaReto {
        reconhecer(&caixa_solido([3.0, 1.5, 0.15], ID, [6.0, 3.0, 0.3]))
            .expect("caixa")
            .como_placa()
    }

    /// Dois laços normalizados com os mesmos vértices, a menos de `tol` em cada coordenada.
    fn laco_perto(a: &[[f64; 2]], b: &[[f64; 2]], tol: f64) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b.iter())
                .all(|(p, q)| (p[0] - q[0]).abs() <= tol && (p[1] - q[1]).abs() <= tol)
    }

    #[test]
    fn propor_pilar_dv_igual_a_2_dh1_com_secao_quadrada() {
        // dv = 2·dh1 exato (0,5 = 2 · 0,25) e dh1 < 5·dh2 (0,25 < 1,25): pilar pela 2ª parte da 1ª regra
        assert_eq!(
            propor(&caixa_de([0.25, 0.25, 0.5])),
            Some(ReceitaProposta::Pilar)
        );
    }

    #[test]
    fn propor_pilar_2_dh1_logo_abaixo_de_5_dh2_e_pilar() {
        // dv = 2·dh1 (0,9998), dh1 = 0,4999 < 5 · 0,1: pilar
        assert_eq!(
            propor(&caixa_de([0.4999, 0.1, 0.9998])),
            Some(ReceitaProposta::Pilar)
        );
    }

    #[test]
    fn propor_pilar_2_dh1_com_dh1_entre_4_e_5_dh2_e_pilar() {
        // dh1 = 0,45 está entre 4·dh2 e 5·dh2 (dh2 = 0,1): pilar. Tirar o fator 5 e pôr 4 mudaria a proposta.
        assert_eq!(
            propor(&caixa_de([0.45, 0.1, 0.9])),
            Some(ReceitaProposta::Pilar)
        );
    }

    #[test]
    fn propor_pilar_2_dh1_logo_acima_de_5_dh2_e_parede() {
        // dv = 2·dh1 (1,0002), mas dh1 = 0,5001 ≥ 5·dh2 (0,5): não é pilar; pela 4ª regra, parede
        assert_eq!(
            propor(&caixa_de([0.5001, 0.1, 1.0002])),
            Some(ReceitaProposta::Parede)
        );
    }

    #[test]
    fn propor_pilar_30_por_100_com_2_80_m_e_pilar() {
        // seção alongada do protótipo: 0,30 × 1,00 com 2,80 m (2,8 ≥ 2·1,0 e 1,0 < 5·0,3)
        assert_eq!(
            propor(&caixa_de([1.0, 0.3, 2.8])),
            Some(ReceitaProposta::Pilar)
        );
    }

    #[test]
    fn propor_logo_acima_de_5_dh2_exato_e_parede() {
        // dv = 1,00001 = 5·dh2 + 1e-5: passa do folga (1e-6 relativa): não é viga, sai parede
        assert_eq!(
            propor(&caixa_de([10.0, 0.2, 1.00001])),
            Some(ReceitaProposta::Parede)
        );
    }

    #[test]
    fn propor_sapata_2_0_por_1_5_por_0_6_e_laje() {
        // sapata: a 3ª regra não vale (dh1 = 2 < 3·1,5), e a última dá laje (dh2 ≥ dv)
        assert_eq!(
            propor(&caixa_de([2.0, 1.5, 0.6])),
            Some(ReceitaProposta::Laje)
        );
    }

    #[test]
    fn propor_viga_com_dh1_igual_a_3_vezes_o_maior_de_dv_e_dh2() {
        // dh1 = 0,6 = 3·max(0,2; 0,1): viga; logo abaixo (0,5999) não é viga
        assert_eq!(
            propor(&caixa_de([0.6, 0.1, 0.2])),
            Some(ReceitaProposta::Viga)
        );
        assert_eq!(
            propor(&caixa_de([0.5999, 0.1, 0.2])),
            Some(ReceitaProposta::Parede)
        );
    }

    #[test]
    fn propor_regra_3_compara_dh1_com_o_maior_de_dv_e_dh2() {
        // dv = 0,1 < dh2 = 0,2: dh1 = 0,5 < 3·dh2 (0,6), então não é viga (o fator usaria dv e daria viga)
        assert_eq!(
            propor(&caixa_de([0.5, 0.2, 0.1])),
            Some(ReceitaProposta::Laje)
        );
    }

    #[test]
    fn propor_mureta_6_por_0_3_por_0_3_e_viga() {
        // mureta de 6 m com seção 0,3 × 0,3: viga (dh1 = 6 ≥ 3·0,3 e 5·0,3 ≥ 0,3), não parede
        assert_eq!(
            propor(&caixa_de([6.0, 0.3, 0.3])),
            Some(ReceitaProposta::Viga)
        );
    }

    #[test]
    fn entalhar_com_nan_no_contorno_e_na_borda() {
        // NaN num vértice longe da porta: sem a conferência, a porta na borda de baixo ainda daria 2 cruzamentos
        let contorno: Pol = vec![[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [f64::NAN, 4.0]];
        let porta: Pol = vec![[1.0, 0.0], [2.0, 0.0], [2.0, 2.1], [1.0, 2.1]];
        assert_eq!(entalhar(&contorno, &porta), Err(AberturaNaoServe::NaBorda));
    }

    #[test]
    fn entalhar_com_contorno_de_dois_pontos_e_na_borda() {
        let contorno: Pol = vec![[0.0, 0.0], [6.0, 4.0]];
        let porta: Pol = vec![[1.0, 0.0], [2.0, 0.0], [2.0, 2.1], [1.0, 2.1]];
        assert_eq!(entalhar(&contorno, &porta), Err(AberturaNaoServe::NaBorda));
    }

    #[test]
    fn entalhar_com_tres_tentativas_degeneradas_aceita_na_terceira() {
        // lados em 1e-5 (de y = 0) e em 2e-5 (de x = 6): com 1 e 2 × ALARGA o cruzamento cai em posição
        // degenerada (paralelos coincidentes), e só com 3 × ALARGA sai. Aceito; 24 − 5 = 19 m² (±1e-3).
        let contorno = retangulo(6.0, 4.0);
        let abertura: Pol = vec![
            [1.0, 1e-5],
            [6.0 - 2e-5, 1e-5],
            [6.0 - 2e-5, 1.0],
            [1.0, 1.0],
        ];
        let novo = entalhar(&contorno, &abertura).expect("repete até o 3º alargamento");
        assert_eq!(novo.len(), 6, "{novo:?}");
        assert!(
            (area2d(&novo) - 19.0).abs() < 1e-3,
            "área {}",
            area2d(&novo)
        );
    }

    #[test]
    fn duas_portas_de_mesma_verga_um_entalhe_so_com_10_vertices_e_area_13_8() {
        // parede 6 × 3, portas 1,0 × 2,1 em x de 1 a 2 e de 2 a 3, ambas rente ao pé: 18 − 2 × 2,1 = 13,8 m²
        let portas = [abertura_rente(1.0, 2.0, 2.1), abertura_rente(2.0, 3.0, 2.1)];
        let ida = placa_6x3()
            .com_aberturas(&portas)
            .expect("duas portas de mesma verga");
        assert_eq!(ida.contorno_m.len(), 10, "{:?}", ida.contorno_m);
        assert!(
            (area_do(&ida) - 13.8).abs() < 1e-3,
            "área {}",
            area_do(&ida)
        );
        assert!(ida.furos_m.is_empty());
        // a mesma parede com a lista na ordem inversa: o mesmo contorno, a menos de 1e-4 m
        let inversa: Vec<SolidoConcreto> = portas.iter().rev().cloned().collect();
        let volta = placa_6x3().com_aberturas(&inversa).expect("ordem inversa");
        assert!(
            laco_perto(&ida.contorno_m, &volta.contorno_m, 1e-4),
            "{:?} != {:?}",
            ida.contorno_m,
            volta.contorno_m
        );
    }

    /// Porta 1,0 × 2,1 rente ao pé (y de 0 a 2,1), em x de `x0` a `x0 + 1`, numa placa 6 × 3 ou 6 × 4.
    fn abertura_rente(x0: f64, x1: f64, altura: f64) -> SolidoConcreto {
        abertura(x0, x1, 0.0, altura)
    }

    #[test]
    fn janela_encostada_na_porta_nas_duas_ordens() {
        // porta 1 × 2,1 rente ao pé (x de 1 a 2) e janela logo acima dela (x de 1,2 a 1,6, y de 2,1 a 2,5),
        // encostada na verga: um entalhe só, sem furo; área 24 − 2,1 − 0,16 = 21,74 m²
        let porta = abertura_rente(1.0, 2.0, 2.1);
        let janela = abertura(1.2, 1.6, 2.1, 2.5);
        let ida = placa_6x4()
            .com_aberturas(&[porta.clone(), janela.clone()])
            .expect("porta e janela encostada");
        let volta = placa_6x4()
            .com_aberturas(&[janela, porta])
            .expect("janela e porta encostada");
        assert!(ida.furos_m.is_empty() && volta.furos_m.is_empty());
        assert!(
            (area_do(&ida) - 21.74).abs() < 1e-3,
            "área {}",
            area_do(&ida)
        );
        assert!(
            laco_perto(&ida.contorno_m, &volta.contorno_m, 1e-4),
            "{:?} != {:?}",
            ida.contorno_m,
            volta.contorno_m
        );
    }

    #[test]
    fn porta_com_bandeira_encostada_vira_um_entalhe() {
        // porta 1,0 × 2,1 rente ao pé e bandeira de 1,0 × 0,5 em cima dela (y de 2,1 a 2,6): um entalhe só,
        // de área 24 − 2,6 = 21,4 m²
        let com = placa_6x4()
            .com_aberturas(&[abertura_rente(1.0, 2.0, 2.1), abertura(1.0, 2.0, 2.1, 2.6)])
            .expect("porta com bandeira");
        assert!(com.furos_m.is_empty());
        assert!(
            (area_do(&com) - 21.4).abs() < 1e-3,
            "área {}",
            area_do(&com)
        );
    }

    #[test]
    fn janela_repetida_vira_um_furo_so() {
        // a mesma janela duas vezes na lista: um furo só, e o contorno não muda (furo igual é ignorado)
        let j = abertura(1.3, 1.6, 1.0, 1.5);
        let com = placa_6x4()
            .com_aberturas(&[j.clone(), j])
            .expect("janela repetida");
        assert_eq!(com.furos_m.len(), 1);
        assert_eq!(com.contorno_m.len(), 4);
    }

    #[test]
    fn janela_ja_furada_no_solido_e_a_mesma_na_lista_vira_um_furo_so() {
        // a placa já vem com a janela furada (1,3 a 1,6 por 1,0 a 1,5) e a lista traz a mesma janela
        let mut placa = placa_6x4();
        placa
            .furos_m
            .push(vec![[1.3, 1.0], [1.6, 1.0], [1.6, 1.5], [1.3, 1.5]]);
        let com = placa
            .com_aberturas(&[abertura(1.3, 1.6, 1.0, 1.5)])
            .expect("mesma janela");
        assert_eq!(com.furos_m.len(), 1);
        assert_eq!(com.contorno_m, placa.contorno_m);
    }

    #[test]
    fn duas_janelas_distintas_dao_dois_furos() {
        let com = placa_6x4()
            .com_aberturas(&[abertura(1.3, 1.6, 0.5, 1.0), abertura(3.3, 3.6, 1.5, 2.0)])
            .expect("duas janelas");
        assert_eq!(com.furos_m.len(), 2);
    }

    #[test]
    fn janelas_que_se_sobrepoem_a_1_mm_sao_recusadas_e_nao_iguais() {
        // a 2ª janela está 1 mm à direita da 1ª e se sobrepõe a ela: toca outro furo (não é furo igual)
        let r = placa_6x4().com_aberturas(&[
            abertura(1.3, 1.6, 1.0, 1.5),
            abertura(1.301, 1.601, 1.0, 1.5),
        ]);
        assert_eq!(r, Err(recusa(1, AberturaNaoServe::TocaOutroFuro)));
    }

    #[test]
    fn indice_da_que_falha_nao_e_o_da_ultima() {
        // a inclinada (a 1ª) falha; a janela depois dela não: o índice é 0, não o da última
        let r = placa_6x4().com_aberturas(&[
            abertura_inclinada([1.5, 1.5, 0.15]),
            abertura(3.3, 3.6, 1.5, 2.0),
        ]);
        assert_eq!(r, Err(recusa(0, AberturaNaoServe::Inclinada)));
    }
}

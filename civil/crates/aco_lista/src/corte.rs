//! Corte de armaduras por um plano e chamadas automáticas (Parte 2A: biblioteca pura).
//!
//! Espelha, função por função, o protótipo do diretor (`armadura-corte/prototipo/corte.py`);
//! os números dos testes saem de `casos.py`. Unidades: metros. Um **conjunto** é um grupo de
//! barras iguais distribuídas (um `IfcReinforcingBar` do Revit). Este módulo não fala com o
//! CAD: quem desenha é o comando `TRS_ARMADURACORTE` (Parte 2B).
//!
//! Constantes, todas no topo deste arquivo:
//! - folga da fatia do plano: 1 mm;
//! - seno mínimo para um trecho contar como cortado: 0,5 (30°);
//! - ponto de topo: diagonal menor que 1,5 diâmetro;
//! - vão que quebra uma sequência de cortados: 2,5 vezes o vão mediano;
//! - peças: conjuntos a até 8 alturas de texto uns dos outros;
//! - texto: margem 2, passo de fileira 1,8, folga 1,0, passo lateral 1,6 e largura de letra 0,7,
//!   todas em alturas de texto.
//!
//! Igualdade de vértices usa `civil_base::tol::COMPRIMENTO`. Toda ordenação e todo desempate
//! comparam casas de uma grade de 1 micrômetro (função `q`), nunca o `f64` cru: assim o ruído de
//! ponto flutuante não decide a ordem.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use civil_base::tol;

use crate::ListaDeFerros;

/// Folga da fatia do plano, em metros: ponto até esta distância atrás do plano ainda é visível.
const FOLGA_FATIA: f64 = tol::FOLGA_FATIA_CORTE;
/// Seno mínimo da inclinação de um trecho para ele contar como ponto cortado (sen 30°).
const SEN_MIN_CORTE: f64 = 0.5;
/// Barra cuja caixa tem diagonal menor que este fator vezes o diâmetro é ponto de topo.
const FATOR_TOPO: f64 = 1.5;
/// Vão entre pontos cortados que quebra a sequência: este fator vezes o vão mediano.
const FATOR_VAO: f64 = 2.5;
/// Conjuntos a até este vão (em alturas de texto) entram na mesma peça.
const VAO_PECAS_EM_ALTURAS: f64 = 8.0;
/// Margem entre a peça e o texto, em alturas de texto.
const MARGEM: f64 = 2.0;
/// Passo entre fileiras de texto em cima e embaixo, em alturas de texto.
const PASSO_FILEIRA: f64 = 1.8;
/// Folga horizontal entre textos da mesma fileira, em alturas de texto.
const FOLGA_TEXTO: f64 = 1.0;
/// Passo vertical da pilha de textos nas laterais, em alturas de texto.
const PASSO_LATERAL: f64 = 1.6;
/// Largura de cada caractere do texto, em alturas de texto.
const LARGURA_POR_LETRA: f64 = 0.7;
/// Grade das ordenações e dos desempates, em metros (ver [`q`]).
const QUANTUM: f64 = tol::QUANTUM_ORDEM_CORTE;
/// Folga de arredondamento do espaçamento nominal (sem unidade: vale em cm e em passos).
const FOLGA_ARREDONDAMENTO_CORTE: f64 = tol::FOLGA_ARREDONDAMENTO_CORTE;

/// Tolerância de igualdade de vértices no desenho.
const TOL: f64 = tol::COMPRIMENTO;

type Ponto2 = [f64; 2];
type Ponto3 = [f64; 3];

/// Casa da grade de 1 micrômetro de um número em metros. Toda ordenação e todo desempate do módulo
/// compara casas, não o `f64` cru. Arredonda para par, como o `round` do Python do protótipo.
/// Valor não finito satura (ou vira zero, para NaN): não entra em pânico.
pub(crate) fn q(x: f64) -> i64 {
    (x / QUANTUM).round_ties_even() as i64
}

/// Casas da grade `(q(u), q(v))` de um ponto.
fn q2(p: Ponto2) -> (i64, i64) {
    let [u, v] = p;
    (q(u), q(v))
}

/// Chave de desempate de um ponto perto de `alvo`: distância pela grade, depois `(u, v)` pela grade.
fn chave_ao_alvo(p: Ponto2, alvo: Ponto2) -> (i64, i64, i64) {
    let [u, v] = p;
    (q(distancia2(p, alvo)), q(u), q(v))
}

/// Ponto `i` de `pontos`; índice fora da lista (não acontece nas chamadas do módulo) vira a origem.
fn ponto_em(pontos: &[Ponto2], i: usize) -> Ponto2 {
    pontos.get(i).copied().unwrap_or([0.0, 0.0])
}

/// Erros do corte: plano, janela ou altura de texto inválidos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroCorte {
    /// Plano com A = B, profundidade não positiva ou coordenada não finita.
    PlanoInvalido,
    /// Janela com mínimo não menor que o máximo, ou com NaN.
    JanelaInvalida,
    /// Altura de texto não finita ou não positiva.
    AlturaTextoInvalida,
}

impl fmt::Display for ErroCorte {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlanoInvalido => write!(
                f,
                "plano de corte inválido: A e B devem ser distintos, coordenadas finitas e profundidade > 0"
            ),
            Self::JanelaInvalida => write!(
                f,
                "janela de corte inválida: o mínimo deve ser menor que o máximo, sem NaN"
            ),
            Self::AlturaTextoInvalida => {
                write!(f, "altura do texto inválida: deve ser finita e > 0")
            }
        }
    }
}

impl std::error::Error for ErroCorte {}

// ---------------------------------------------------------------------------------------------
// Conjuntos
// ---------------------------------------------------------------------------------------------

/// Um conjunto de barras iguais, pronto para o corte.
#[derive(Debug, Clone, PartialEq)]
pub struct ConjuntoBarras {
    /// Número da posição (`N`) a que o conjunto pertence.
    pub pos: u32,
    /// Diâmetro da barra, em metros.
    pub diametro_m: f64,
    /// Comprimento unitário da barra, em centímetros inteiros.
    pub c_unt_cm: u32,
    /// Espaçamento nominal entre as barras, em centímetros; `None` sem distribuição medível.
    pub espacamento_cm: Option<f64>,
    /// Eixo de cada barra, em metros: uma polilinha por barra.
    pub barras: Vec<Vec<[f64; 3]>>,
}

/// Divide os eixos de cada posição da lista pelos seus conjuntos.
///
/// Posição sem eixos não gera nada. Se `conjuntos` estiver vazio ou a soma não bater com o número
/// de eixos, a posição inteira vira um conjunto só. O diâmetro é a bitola adotada em metros; o
/// espaçamento é o nominal do número de barras com a distância de distribuição.
#[must_use]
pub fn conjuntos_da_lista(lista: &ListaDeFerros) -> Vec<ConjuntoBarras> {
    let mut saida = Vec::new();
    for posicao in &lista.posicoes {
        if posicao.eixos.is_empty() {
            continue;
        }
        let diametro_m = posicao.bitola.diametro_mm() / 1000.0;
        for barras in dividir_eixos(&posicao.eixos, &posicao.conjuntos) {
            let validas = barras.iter().filter(|b| barra_valida(b)).count();
            let espacamento_cm = espacamento_nominal_cm(validas, distancia_distribuicao(&barras));
            saida.push(ConjuntoBarras {
                pos: posicao.pos,
                diametro_m,
                c_unt_cm: posicao.c_unt_cm,
                espacamento_cm,
                barras,
            });
        }
    }
    saida
}

/// Separa os eixos de uma posição em conjuntos pelos tamanhos; sem soma exata, um conjunto só.
pub(crate) fn dividir_eixos(eixos: &[Vec<Ponto3>], conjuntos: &[u32]) -> Vec<Vec<Vec<Ponto3>>> {
    let soma: u64 = conjuntos.iter().map(|&n| u64::from(n)).sum();
    let confere = usize::try_from(soma).ok() == Some(eixos.len());
    if conjuntos.is_empty() || !confere {
        return vec![eixos.to_vec()];
    }
    let mut partes = Vec::with_capacity(conjuntos.len());
    let mut resto = eixos;
    for &n in conjuntos {
        let tamanho = usize::try_from(n).unwrap_or(usize::MAX).min(resto.len());
        let (parte, depois) = resto.split_at(tamanho);
        if !parte.is_empty() {
            partes.push(parte.to_vec());
        }
        resto = depois;
    }
    partes
}

/// Barra utilizável: pelo menos dois pontos e todas as coordenadas finitas.
pub(crate) fn barra_valida(barra: &[Ponto3]) -> bool {
    barra.len() >= 2 && barra.iter().all(|p| p.iter().all(|c| c.is_finite()))
}

/// Distância entre a primeira e a última barra do conjunto, medida nos primeiros pontos dos eixos.
///
/// A direção vai do primeiro ponto até o mais distante dele; a distância é a amplitude das
/// projeções nessa direção. Menos de duas barras, ou barras todas no mesmo ponto: zero.
#[must_use]
pub fn distancia_distribuicao(barras: &[Vec<Ponto3>]) -> f64 {
    let primeiros: Vec<Ponto3> = barras
        .iter()
        .filter(|b| barra_valida(b))
        .filter_map(|b| b.first().copied())
        .collect();
    if primeiros.len() < 2 {
        return 0.0;
    }
    let Some(&origem) = primeiros.first() else {
        return 0.0;
    };
    let mut indice_longe = 0_usize;
    let mut maior = 0.0_f64;
    for (i, p) in primeiros.iter().enumerate() {
        let d = norma3(sub3(*p, origem));
        if d > maior {
            maior = d;
            indice_longe = i;
        }
    }
    if maior <= TOL {
        return 0.0;
    }
    let Some(&longe) = primeiros.get(indice_longe) else {
        return 0.0;
    };
    let [vx, vy, vz] = sub3(longe, origem);
    let direcao = [vx / maior, vy / maior, vz / maior];
    let mut menor_t = f64::INFINITY;
    let mut maior_t = f64::NEG_INFINITY;
    for p in &primeiros {
        let t = produto3(sub3(*p, origem), direcao);
        menor_t = menor_t.min(t);
        maior_t = maior_t.max(t);
    }
    maior_t - menor_t
}

/// Espaçamento nominal, em centímetros, para `n` barras distribuídas por `dist_m` metros.
///
/// É o menor múltiplo de 5 cm (senão de 2,5 cm) no intervalo `[s, D/(n-2))`, com `s = D/(n-1)`.
/// Sem candidato, vale `s` com uma casa decimal. Menos de duas barras ou distância não positiva: `None`.
#[must_use]
pub fn espacamento_nominal_cm(n: usize, dist_m: f64) -> Option<f64> {
    if n < 2 || !dist_m.is_finite() || dist_m <= 0.0 {
        return None;
    }
    let d_cm = dist_m * 100.0;
    let s = d_cm / (n - 1) as f64;
    let teto = if n > 2 {
        d_cm / (n - 2) as f64
    } else {
        f64::INFINITY
    };
    for passo in [5.0, 2.5] {
        let k = (s / passo - FOLGA_ARREDONDAMENTO_CORTE).ceil() * passo;
        if k < teto - FOLGA_ARREDONDAMENTO_CORTE {
            return Some(k);
        }
    }
    Some(uma_casa(s))
}

fn uma_casa(x: f64) -> f64 {
    format!("{x:.1}").parse::<f64>().unwrap_or(x)
}

// ---------------------------------------------------------------------------------------------
// Plano de corte
// ---------------------------------------------------------------------------------------------

/// Plano de corte: origem, eixos `u` e `v`, direção de vista `w` (`w = v x u`), profundidade e janela.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanoDeCorte {
    origem: Ponto3,
    u: Ponto3,
    v: Ponto3,
    w: Ponto3,
    profundidade: f64,
    janela: Option<[f64; 4]>,
}

impl PlanoDeCorte {
    /// Corte vertical pela linha `a`-`b` em planta. `u` é `AB` unitário, `v` é `+Z` e `w = v x u`
    /// (olha-se para a esquerda de `a`-`b`). A janela é `u` em `[0, |AB|]` e `v` em `cotas`
    /// (zmin, zmax), ou sem limite quando `cotas` é `None`.
    pub fn vertical(
        a: Ponto2,
        b: Ponto2,
        profundidade: f64,
        cotas: Option<[f64; 2]>,
    ) -> Result<Self, ErroCorte> {
        validar_profundidade(profundidade)?;
        if !a.iter().chain(b.iter()).all(|c| c.is_finite()) {
            return Err(ErroCorte::PlanoInvalido);
        }
        let [ax, ay] = a;
        let [bx, by] = b;
        let (dx, dy) = (bx - ax, by - ay);
        let comprimento = (dx * dx + dy * dy).sqrt();
        if comprimento <= TOL {
            return Err(ErroCorte::PlanoInvalido);
        }
        let u = [dx / comprimento, dy / comprimento, 0.0];
        let v = [0.0, 0.0, 1.0];
        let w = cruz3(v, u);
        let (zmin, zmax) = match cotas {
            None => (f64::NEG_INFINITY, f64::INFINITY),
            Some([z0, z1]) => (z0, z1),
        };
        let janela = validar_janela([0.0, comprimento, zmin, zmax])?;
        Ok(Self {
            origem: [ax, ay, 0.0],
            u,
            v,
            w,
            profundidade,
            janela: Some(janela),
        })
    }

    /// Planta na cota `z`, olhando para baixo: `u = +X`, `v = +Y`, `w = -Z`, origem `(0, 0, z)`.
    /// A janela, se houver, é `(u0, u1, v0, v1)`.
    pub fn horizontal(
        z: f64,
        profundidade: f64,
        janela: Option<[f64; 4]>,
    ) -> Result<Self, ErroCorte> {
        validar_profundidade(profundidade)?;
        if !z.is_finite() {
            return Err(ErroCorte::PlanoInvalido);
        }
        let janela = janela.map(validar_janela).transpose()?;
        Ok(Self {
            origem: [0.0, 0.0, z],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            w: [0.0, 0.0, -1.0],
            profundidade,
            janela,
        })
    }

    /// Origem do plano, em metros.
    #[must_use]
    pub fn origem(&self) -> Ponto3 {
        self.origem
    }

    /// Eixo `u` do plano (unitário).
    #[must_use]
    pub fn u(&self) -> Ponto3 {
        self.u
    }

    /// Eixo `v` do plano (unitário).
    #[must_use]
    pub fn v(&self) -> Ponto3 {
        self.v
    }

    /// Direção de vista `w` (unitária, perpendicular ao plano).
    #[must_use]
    pub fn w(&self) -> Ponto3 {
        self.w
    }

    /// Profundidade de vista, em metros.
    #[must_use]
    pub fn profundidade(&self) -> f64 {
        self.profundidade
    }

    /// Janela `(u0, u1, v0, v1)`, ou `None` sem janela.
    #[must_use]
    pub fn janela(&self) -> Option<[f64; 4]> {
        self.janela
    }
}

fn validar_profundidade(profundidade: f64) -> Result<(), ErroCorte> {
    if !profundidade.is_finite() || profundidade <= 0.0 {
        return Err(ErroCorte::PlanoInvalido);
    }
    Ok(())
}

fn validar_janela(janela: [f64; 4]) -> Result<[f64; 4], ErroCorte> {
    let [u0, u1, v0, v1] = janela;
    if janela.iter().any(|x| x.is_nan()) || u0 >= u1 || v0 >= v1 {
        return Err(ErroCorte::JanelaInvalida);
    }
    Ok(janela)
}

// ---------------------------------------------------------------------------------------------
// Corte de conjuntos
// ---------------------------------------------------------------------------------------------

/// Uma polilinha de linha no desenho, em `(u, v)`, com quantas barras iguais ela representa.
#[derive(Debug, Clone, PartialEq)]
pub struct LinhaCorte {
    /// Vértices da linha em `(u, v)`, metros; o primeiro é o de menor `(u, v)`.
    pub pontos: Vec<Ponto2>,
    /// Quantas barras iguais geram esta mesma linha.
    pub multiplicidade: u32,
}

/// Resultado do corte de um conjunto que tem pelo menos uma barra visível.
#[derive(Debug, Clone, PartialEq)]
pub struct ConjuntoNoCorte {
    /// Índice do conjunto em `conjuntos` (a entrada de [`cortar`]).
    pub indice: usize,
    /// Número da posição (`N`).
    pub pos: u32,
    /// Diâmetro da barra, em metros.
    pub diametro_m: f64,
    /// Comprimento unitário da barra, em centímetros inteiros.
    pub c_unt_cm: u32,
    /// Espaçamento nominal, em centímetros.
    pub espacamento_cm: Option<f64>,
    /// Pontos cortados `(u, v)`, na ordem das barras.
    pub cortados: Vec<Ponto2>,
    /// Índice, dentro do conjunto, da barra de cada ponto de `cortados` (mesma ordem). Serve para
    /// contar barras, e não pontos, na quantidade da chamada de corte.
    pub cortados_barra: Vec<u32>,
    /// Ordem de cada ponto de `cortados` ao longo da sua barra, paralela a `cortados` e a
    /// `cortados_barra`: 0 é o 1º cruzamento daquela barra, 1 o 2º, e assim por diante. A ordem conta
    /// TODOS os cruzamentos da barra, também os que caem fora da janela (esses não entram em
    /// `cortados`). Um ponto de mesma ordem em barras diferentes forma uma fileira (um U cortado duas
    /// vezes tem duas fileiras, uma em cada perna). Se `cortados_barra` ou `cortados_ordem` não tem o
    /// tamanho de `cortados`, cada ponto vira uma barra própria, na ordem 0.
    pub cortados_ordem: Vec<u32>,
    /// Linhas das barras sem ponto cortado (vão para a chamada de vista).
    pub linhas: Vec<LinhaCorte>,
    /// Linhas das barras com ponto cortado (só para desenho).
    pub linhas_cortadas: Vec<LinhaCorte>,
    /// Pontos de topo: barras vistas de ponta, sem ponto cortado.
    pub topos: Vec<Ponto2>,
    /// Quantas barras do conjunto têm algo visível.
    pub visiveis: u32,
    /// Quantas barras visíveis não têm ponto cortado (quantidade da chamada de vista).
    pub em_vista: u32,
}

/// Corta todos os conjuntos pelo plano e devolve só os que têm barra visível. Conjunto com diâmetro
/// não finito ou não positivo é ignorado: sem ele, um pedaço de um ponto viraria linha.
#[must_use]
pub fn cortar(conjuntos: &[ConjuntoBarras], plano: &PlanoDeCorte) -> Vec<ConjuntoNoCorte> {
    let mut saida = Vec::new();
    for (indice, conjunto) in conjuntos.iter().enumerate() {
        if !conjunto.diametro_m.is_finite() || conjunto.diametro_m <= 0.0 {
            continue;
        }
        let mut cortados: Vec<Ponto2> = Vec::new();
        let mut cortados_barra: Vec<u32> = Vec::new();
        let mut cortados_ordem: Vec<u32> = Vec::new();
        let mut linhas: Vec<LinhaCorte> = Vec::new();
        let mut linhas_cortadas: Vec<LinhaCorte> = Vec::new();
        let mut topos: Vec<Ponto2> = Vec::new();
        let mut visiveis = 0_u32;
        let mut em_vista = 0_u32;
        for (indice_barra, barra) in conjunto
            .barras
            .iter()
            .enumerate()
            .filter(|(_, b)| barra_valida(b))
        {
            let corte = cortar_barra(barra, plano, conjunto.diametro_m);
            if corte.cortados.is_empty() && corte.linhas.is_empty() && corte.topos.is_empty() {
                continue;
            }
            visiveis = visiveis.saturating_add(1);
            let tem_cortado = !corte.cortados.is_empty();
            let barra_u32 = u32::try_from(indice_barra).unwrap_or(u32::MAX);
            let n_cortados = corte.cortados.len();
            cortados_barra.extend(std::iter::repeat_n(barra_u32, n_cortados));
            cortados_ordem.extend(corte.ordens);
            cortados.extend(corte.cortados);
            if tem_cortado {
                for linha in corte.linhas {
                    juntar(&mut linhas_cortadas, linha);
                }
            } else {
                em_vista = em_vista.saturating_add(1);
                topos.extend(corte.topos);
                for linha in corte.linhas {
                    juntar(&mut linhas, linha);
                }
            }
        }
        if visiveis == 0 {
            continue;
        }
        saida.push(ConjuntoNoCorte {
            indice,
            pos: conjunto.pos,
            diametro_m: conjunto.diametro_m,
            c_unt_cm: conjunto.c_unt_cm,
            espacamento_cm: conjunto.espacamento_cm,
            cortados,
            cortados_barra,
            cortados_ordem,
            linhas,
            linhas_cortadas,
            topos,
            visiveis,
            em_vista,
        });
    }
    saida
}

/// Resultado do corte de uma barra.
struct CorteBarra {
    cortados: Vec<Ponto2>,
    /// Ordem de cada ponto de `cortados` ao longo da barra, paralela a `cortados`. Conta TODO
    /// cruzamento da barra, também o que cai fora da janela (esse não entra em `cortados`).
    ordens: Vec<u32>,
    linhas: Vec<Vec<Ponto2>>,
    topos: Vec<Ponto2>,
}

fn cortar_barra(barra: &[Ponto3], plano: &PlanoDeCorte, diametro_m: f64) -> CorteBarra {
    let projetados: Vec<Ponto3> = barra.iter().map(|p| projetar(plano, p)).collect();

    // Pontos cortados: trecho que troca de lado da fatia, com inclinação de pelo menos SEN_MIN_CORTE.
    // O sinal de d é lido na grade de 1 µm: d só conta como frente se d < −0,5 µm.
    let mut cortados: Vec<Ponto2> = Vec::new();
    let mut ordens: Vec<u32> = Vec::new();
    let mut k: u32 = 0;
    for (originais, proj) in barra.windows(2).zip(projetados.windows(2)) {
        if let ([p0, p1], [a, b]) = (originais, proj) {
            let [u0, v0, d0] = *a;
            let [u1, v1, d1] = *b;
            if (q(d0) < 0) != (q(d1) < 0) {
                let seg = norma3(sub3(*p1, *p0));
                if seg > 0.0 && (d1 - d0).abs() / seg >= SEN_MIN_CORTE {
                    let t = d0 / (d0 - d1);
                    let ponto = [u0 + t * (u1 - u0), v0 + t * (v1 - v0)];
                    if na_janela(ponto, plano.janela) {
                        cortados.push(ponto);
                        ordens.push(k);
                    }
                    k = k.saturating_add(1);
                }
            }
        }
    }

    // Pedaços visíveis: fatia (d >= -FOLGA_FATIA e d <= profundidade) e janela.
    let mut pedacos = vec![projetados];
    pedacos = recortar_todos(&pedacos, |&[_, _, d]| -d, FOLGA_FATIA);
    pedacos = recortar_todos(&pedacos, |&[_, _, d]| d, plano.profundidade);
    if let Some([u0, u1, v0, v1]) = plano.janela {
        pedacos = recortar_todos(&pedacos, |&[u, _, _]| -u, -u0);
        pedacos = recortar_todos(&pedacos, |&[u, _, _]| u, u1);
        pedacos = recortar_todos(&pedacos, |&[_, v, _]| -v, -v0);
        pedacos = recortar_todos(&pedacos, |&[_, v, _]| v, v1);
    }

    let limite = FATOR_TOPO * diametro_m;
    let mut linhas: Vec<Vec<Ponto2>> = Vec::new();
    let mut topos: Vec<Ponto2> = Vec::new();
    for pedaco in &pedacos {
        let mut pts: Vec<Ponto2> = Vec::new();
        for &[u, v, _] in pedaco {
            let p = [u, v];
            let repetido = pts
                .last()
                .is_some_and(|ultimo| distancia2(p, *ultimo) <= TOL);
            if !repetido {
                pts.push(p);
            }
        }
        let (umin, umax, vmin, vmax) = caixa_2d(&pts);
        let (dx, dy) = (umax - umin, vmax - vmin);
        let diagonal = (dx * dx + dy * dy).sqrt();
        if diagonal < limite {
            let centro = [(umin + umax) / 2.0, (vmin + vmax) / 2.0];
            let perto_de_corte = cortados.iter().any(|c| distancia2(centro, *c) < limite);
            if !perto_de_corte {
                topos.push(centro);
            }
        } else {
            linhas.push(pts);
        }
    }
    CorteBarra {
        cortados,
        ordens,
        linhas,
        topos,
    }
}

/// Coordenadas `(u, v, d)` de um ponto: `d` é a distância atrás do plano, `(p - O) . w`.
///
/// Zero negativo vira zero positivo: a ordem total de `f64` então bate com a do Python.
fn projetar(plano: &PlanoDeCorte, p: &Ponto3) -> Ponto3 {
    let rel = sub3(*p, plano.origem);
    [
        produto3(rel, plano.u) + 0.0,
        produto3(rel, plano.v) + 0.0,
        produto3(rel, plano.w) + 0.0,
    ]
}

fn na_janela(p: Ponto2, janela: Option<[f64; 4]>) -> bool {
    let Some([u0, u1, v0, v1]) = janela else {
        return true;
    };
    let [u, v] = p;
    (u0 - TOL..=u1 + TOL).contains(&u) && (v0 - TOL..=v1 + TOL).contains(&v)
}

/// Recorta uma polilinha ao semi-espaço `f(p) <= limite`. Devolve os pedaços que ficam dentro.
fn recortar(pontos: &[Ponto3], f: &impl Fn(&Ponto3) -> f64, limite: f64) -> Vec<Vec<Ponto3>> {
    let valores: Vec<f64> = pontos.iter().map(f).collect();
    let mut pedacos: Vec<Vec<Ponto3>> = Vec::new();
    let mut atual: Vec<Ponto3> = Vec::new();
    for (i, (p, &a)) in pontos.iter().zip(valores.iter()).enumerate() {
        let dentro = a <= limite;
        if dentro {
            atual.push(*p);
        }
        if let (Some(prox), Some(&b)) = (pontos.get(i + 1), valores.get(i + 1))
            && (a <= limite) != (b <= limite)
        {
            let t = (limite - a) / (b - a);
            let no_corte = interpolar3(p, prox, t);
            if dentro {
                atual.push(no_corte);
                pedacos.push(std::mem::take(&mut atual));
            } else {
                atual = vec![no_corte];
            }
        }
    }
    if !atual.is_empty() {
        pedacos.push(atual);
    }
    pedacos
}

fn recortar_todos(
    pedacos: &[Vec<Ponto3>],
    f: impl Fn(&Ponto3) -> f64,
    limite: f64,
) -> Vec<Vec<Ponto3>> {
    pedacos
        .iter()
        .flat_map(|p| recortar(p, &f, limite))
        .collect()
}

/// Forma canônica da linha: o primeiro ponto vem antes do último na ordem `(q(u), q(v))`, pela grade.
fn canonica(mut pontos: Vec<Ponto2>) -> Vec<Ponto2> {
    let inverter = match (pontos.first(), pontos.last()) {
        (Some(a), Some(b)) => q2(*a) > q2(*b),
        _ => false,
    };
    if inverter {
        pontos.reverse();
    }
    pontos
}

/// Soma a linha ao conjunto: uma igual já existente ganha multiplicidade, senão entra nova.
fn juntar(linhas: &mut Vec<LinhaCorte>, linha: Vec<Ponto2>) {
    let forma = canonica(linha);
    match linhas.iter().position(|l| iguais(&l.pontos, &forma)) {
        Some(i) => {
            if let Some(existente) = linhas.get_mut(i) {
                existente.multiplicidade = existente.multiplicidade.saturating_add(1);
            }
        }
        None => linhas.push(LinhaCorte {
            pontos: forma,
            multiplicidade: 1,
        }),
    }
}

/// Mesmo número de vértices e todos a no máximo `TOL` uns dos outros, na mesma ordem.
fn iguais(a: &[Ponto2], b: &[Ponto2]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(p, q)| distancia2(*p, *q) <= TOL)
}

// ---------------------------------------------------------------------------------------------
// Chamadas
// ---------------------------------------------------------------------------------------------

/// Tipo da chamada: corte (barras cortadas) ou vista (barras inteiras vistas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TipoChamada {
    /// Barras cortadas pelo plano, numa sequência de pontos cortados.
    Corte,
    /// Barras visíveis sem ponto cortado (linhas e topos do conjunto).
    Vista,
}

/// Lado da peça em que o texto fica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lado {
    /// Em cima da peça.
    Cima,
    /// Embaixo da peça.
    Baixo,
    /// À esquerda da peça.
    Esquerda,
    /// À direita da peça.
    Direita,
}

/// Estilo do texto da chamada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstiloChamada {
    /// Só a quantidade e a posição: `N7` ou `5N7`.
    Curta,
    /// Quantidade, bitola, espaçamento e comprimento: `5 N7 Ø12.5 mm C/15 cm C=250 cm`.
    Completa,
}

/// Uma chamada do corte, com o texto e, depois de [`posicionar_chamadas`], a posição no desenho.
#[derive(Debug, Clone, PartialEq)]
pub struct ChamadaCorte {
    /// Identificador `N{pos}_{k}`, contado de 1 por posição na ordem final.
    pub id: String,
    /// Número da posição (`N`).
    pub pos: u32,
    /// Corte ou vista.
    pub tipo: TipoChamada,
    /// Quantidade de barras que a chamada representa.
    pub quantidade: u32,
    /// Texto da chamada.
    pub texto: String,
    /// Índice do conjunto em `elementos`.
    pub elemento: usize,
    /// Pontos da sequência cortada (vazio na vista).
    pub sequencia: Vec<Ponto2>,
    /// Âncora final: ponto do elemento mais perto do texto.
    pub ancora: Ponto2,
    /// Índice da peça (ver [`pecas`]); zero antes de [`posicionar_chamadas`].
    pub peca: usize,
    /// Lado da peça em que o texto fica; `Cima` antes de [`posicionar_chamadas`].
    pub lado: Lado,
    /// Fileira do texto em cima ou embaixo (zero nas laterais).
    pub fileira: u32,
    /// Largura do texto, em metros.
    pub largura: f64,
    /// Canto inferior esquerdo do texto, em metros.
    pub insercao: Ponto2,
    /// Ponto onde a linha de chamada encosta no texto.
    pub ponta: Ponto2,
}

/// Texto de uma chamada.
///
/// Curta: `N7` (quantidade menor ou igual a 1) ou `5N7`. Completa: `5 N7 Ø12.5 mm C/15 cm C=250 cm`,
/// sem a parte `C/…` quando não há espaçamento. Diâmetro e espaçamento sem zeros à direita.
#[must_use]
pub fn texto_chamada(
    pos: u32,
    quantidade: u32,
    estilo: EstiloChamada,
    diametro_m: f64,
    espacamento_cm: Option<f64>,
    c_unt_cm: u32,
) -> String {
    match estilo {
        EstiloChamada::Curta => {
            if quantidade <= 1 {
                format!("N{pos}")
            } else {
                format!("{quantidade}N{pos}")
            }
        }
        EstiloChamada::Completa => {
            let mut texto = format!(
                "{quantidade} N{pos} Ø{} mm",
                numero_curto(diametro_m * 1000.0)
            );
            if let Some(espaco) = espacamento_cm.filter(|e| *e > 0.0) {
                texto.push_str(&format!(" C/{} cm", numero_curto(espaco)));
            }
            texto.push_str(&format!(" C={c_unt_cm} cm"));
            texto
        }
    }
}

/// Número com uma casa decimal, sem `.0` no fim.
fn numero_curto(x: f64) -> String {
    let s = format!("{x:.1}");
    s.strip_suffix(".0").map(str::to_owned).unwrap_or(s)
}

/// Gera as chamadas de todos os conjuntos: uma de corte por sequência de cortados e uma de vista
/// por conjunto com linhas ou topos. Os pontos cortados se separam em FILEIRAS pela ordem ao longo
/// da barra (o 1º cruzamento de cada barra forma uma fileira, o 2º outra, e assim por diante); cada
/// fileira é dividida em sequências. A quantidade da chamada de corte conta BARRAS distintas entre
/// os pontos da sequência. Ordem final: posição, âncora pela grade `(q(u), q(v))`, tipo.
#[must_use]
pub fn gerar_chamadas(elementos: &[ConjuntoNoCorte], estilo: EstiloChamada) -> Vec<ChamadaCorte> {
    let mut chamadas: Vec<ChamadaCorte> = Vec::new();
    for (k, e) in elementos.iter().enumerate() {
        let (barras_do_ponto, ordens_do_ponto) = barras_e_ordens(e);
        let ordens: BTreeSet<u32> = ordens_do_ponto.iter().copied().collect();
        for ordem in ordens {
            let da_fileira: Vec<usize> = ordens_do_ponto
                .iter()
                .enumerate()
                .filter(|(_, o)| **o == ordem)
                .map(|(i, _)| i)
                .collect();
            let pontos_da_fileira: Vec<Ponto2> = da_fileira
                .iter()
                .map(|&i| ponto_em(&e.cortados, i))
                .collect();
            for locais in sequencias(&pontos_da_fileira) {
                let indices: Vec<usize> = locais
                    .iter()
                    .filter_map(|&l| da_fileira.get(l).copied())
                    .collect();
                let sequencia: Vec<Ponto2> =
                    indices.iter().map(|&i| ponto_em(&e.cortados, i)).collect();
                let barras: BTreeSet<u32> = indices
                    .iter()
                    .filter_map(|&i| barras_do_ponto.get(i).copied())
                    .collect();
                let quantidade = u32::try_from(barras.len()).unwrap_or(u32::MAX);
                if let Some(ancora) = meio(&sequencia) {
                    chamadas.push(nova_chamada(
                        TipoChamada::Corte,
                        k,
                        e,
                        quantidade,
                        ancora,
                        sequencia,
                    ));
                }
            }
        }
        if !e.linhas.is_empty() || !e.topos.is_empty() {
            let ancora = if e.linhas.is_empty() {
                let mut topos = e.topos.clone();
                topos.sort_by_key(|p| q2(*p));
                meio(&topos)
            } else {
                let mut medios: Vec<Ponto2> =
                    e.linhas.iter().map(|l| ponto_medio(&l.pontos)).collect();
                medios.sort_by_key(|p| q2(*p));
                meio(&medios)
            };
            if let Some(ancora) = ancora {
                chamadas.push(nova_chamada(
                    TipoChamada::Vista,
                    k,
                    e,
                    e.em_vista,
                    ancora,
                    Vec::new(),
                ));
            }
        }
    }
    chamadas.sort_by(|a, b| {
        a.pos
            .cmp(&b.pos)
            .then_with(|| q2(a.ancora).cmp(&q2(b.ancora)))
            .then_with(|| a.tipo.cmp(&b.tipo))
    });
    let mut contagem: BTreeMap<u32, u32> = BTreeMap::new();
    for c in &mut chamadas {
        let n = contagem.entry(c.pos).or_insert(0);
        *n = n.saturating_add(1);
        c.id = format!("N{}_{}", c.pos, n);
        if let Some(e) = elementos.get(c.elemento) {
            c.texto = texto_chamada(
                c.pos,
                c.quantidade,
                estilo,
                e.diametro_m,
                e.espacamento_cm,
                e.c_unt_cm,
            );
        }
    }
    chamadas
}

/// Barra e ordem de cada ponto cortado de um conjunto. Se `cortados_barra` ou `cortados_ordem` não
/// tem o tamanho de `cortados` (conjunto montado à mão, fora de [`cortar`]), cada ponto vira uma
/// barra própria, na ordem 0: a quantidade nunca vira zero por falta de identificação.
fn barras_e_ordens(e: &ConjuntoNoCorte) -> (Vec<u32>, Vec<u32>) {
    let n = e.cortados.len();
    if e.cortados_barra.len() == n && e.cortados_ordem.len() == n {
        return (e.cortados_barra.clone(), e.cortados_ordem.clone());
    }
    let barras = (0..n)
        .map(|i| u32::try_from(i).unwrap_or(u32::MAX))
        .collect();
    (barras, vec![0; n])
}

fn nova_chamada(
    tipo: TipoChamada,
    elemento: usize,
    e: &ConjuntoNoCorte,
    quantidade: u32,
    ancora: Ponto2,
    sequencia: Vec<Ponto2>,
) -> ChamadaCorte {
    ChamadaCorte {
        id: String::new(),
        pos: e.pos,
        tipo,
        quantidade,
        texto: String::new(),
        elemento,
        sequencia,
        ancora,
        peca: 0,
        lado: Lado::Cima,
        fileira: 0,
        largura: 0.0,
        insercao: [0.0, 0.0],
        ponta: [0.0, 0.0],
    }
}

/// Ordena os pontos ao longo da direção principal e quebra nos vãos grandes. Devolve, para cada
/// sequência, os ÍNDICES de `pontos` na ordem da sequência.
///
/// A ordem inicial é por `(q(u), q(v))`; a direção vai do primeiro ao último dessa ordem, com
/// comprimento `sqrt(dx² + dy²)`; a projeção é reordenada por `q(t)`, com sort estável. Vão maior
/// que `FATOR_VAO` vezes o vão mediano (e que a tolerância) separa duas sequências.
fn sequencias(pontos: &[Ponto2]) -> Vec<Vec<usize>> {
    let n = pontos.len();
    if n <= 1 {
        return (0..n).map(|i| vec![i]).collect();
    }
    let mut ordem: Vec<usize> = (0..n).collect();
    ordem.sort_by_key(|&i| q2(ponto_em(pontos, i)));
    let (Some(&primeiro), Some(&ultimo)) = (ordem.first(), ordem.last()) else {
        return vec![ordem];
    };
    let [ax, ay] = ponto_em(pontos, primeiro);
    let [bx, by] = ponto_em(pontos, ultimo);
    let (dx, dy) = (bx - ax, by - ay);
    let comprimento = (dx * dx + dy * dy).sqrt();
    if comprimento <= TOL {
        return vec![ordem];
    }
    let (ux, uy) = (dx / comprimento, dy / comprimento);
    let projecoes: Vec<f64> = ordem
        .iter()
        .map(|&i| {
            let [px, py] = ponto_em(pontos, i);
            (px - ax) * ux + (py - ay) * uy
        })
        .collect();
    let mut com_t: Vec<(f64, usize)> = projecoes.into_iter().zip(ordem).collect();
    com_t.sort_by_key(|(t, _)| q(*t));
    let vaos: Vec<f64> = com_t
        .windows(2)
        .filter_map(|w| match w {
            [(ta, _), (tb, _)] => Some(*tb - *ta),
            _ => None,
        })
        .collect();
    let mediano = mediana(&vaos);

    let mut seqs: Vec<Vec<usize>> = Vec::new();
    let mut atual: Vec<usize> = Vec::new();
    for ((_, indice), &vao) in com_t.iter().zip(vaos.iter()) {
        atual.push(*indice);
        if mediano > TOL && vao > FATOR_VAO * mediano + TOL {
            seqs.push(std::mem::take(&mut atual));
        }
    }
    if let Some((_, ultimo_indice)) = com_t.last() {
        atual.push(*ultimo_indice);
    }
    seqs.push(atual);
    seqs
}

fn mediana(valores: &[f64]) -> f64 {
    let mut ordenados = valores.to_vec();
    ordenados.sort_by(f64::total_cmp);
    let n = ordenados.len();
    match n {
        0 => 0.0,
        _ if n % 2 == 1 => ordenados.get(n / 2).copied().unwrap_or(0.0),
        _ => {
            let a = ordenados.get(n / 2 - 1).copied().unwrap_or(0.0);
            let b = ordenados.get(n / 2).copied().unwrap_or(0.0);
            (a + b) / 2.0
        }
    }
}

/// Ponto do meio da lista: índice `(len - 1) / 2`.
fn meio<T: Copy>(valores: &[T]) -> Option<T> {
    valores.get(valores.len().saturating_sub(1) / 2).copied()
}

/// Ponto médio do trecho mais longo da linha: o primeiro máximo de `q(comprimento)`.
fn ponto_medio(pontos: &[Ponto2]) -> Ponto2 {
    let mut melhor: Option<(i64, Ponto2)> = None;
    for (a, b) in segmentos(pontos) {
        let chave = q(distancia2(a, b));
        let troca = match melhor {
            None => true,
            Some((maior, _)) => chave > maior,
        };
        if troca {
            let [ax, ay] = a;
            let [bx, by] = b;
            melhor = Some((chave, [(ax + bx) / 2.0, (ay + by) / 2.0]));
        }
    }
    melhor.map_or([0.0, 0.0], |(_, p)| p)
}

fn segmentos(pontos: &[Ponto2]) -> impl Iterator<Item = (Ponto2, Ponto2)> + '_ {
    pontos.windows(2).filter_map(|w| match w {
        [a, b] => Some((*a, *b)),
        _ => None,
    })
}

// ---------------------------------------------------------------------------------------------
// Peças e posição do texto
// ---------------------------------------------------------------------------------------------

/// Caixa `(u0, u1, v0, v1)` de um conjunto cortado: pontos cortados, topos e linhas.
fn caixa_de(e: &ConjuntoNoCorte) -> [f64; 4] {
    let (mut u0, mut u1, mut v0, mut v1) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    let todos = e.cortados.iter().chain(e.topos.iter()).chain(
        e.linhas
            .iter()
            .chain(e.linhas_cortadas.iter())
            .flat_map(|l| l.pontos.iter()),
    );
    for &[u, v] in todos {
        u0 = u0.min(u);
        u1 = u1.max(u);
        v0 = v0.min(v);
        v1 = v1.max(v);
    }
    [u0, u1, v0, v1]
}

/// Agrupa os conjuntos em peças: caixas a menos de `vao` uma da outra (ligação simples).
///
/// Devolve `(caixa, índices)` por peça, na ordem do menor índice do grupo.
#[must_use]
pub fn pecas(elementos: &[ConjuntoNoCorte], vao: f64) -> Vec<([f64; 4], Vec<usize>)> {
    let caixas: Vec<[f64; 4]> = elementos.iter().map(caixa_de).collect();
    let n = caixas.len();
    let mut pai: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for j in (i + 1)..n {
            let (Some(&[ui0, ui1, vi0, vi1]), Some(&[uj0, uj1, vj0, vj1])) =
                (caixas.get(i), caixas.get(j))
            else {
                continue;
            };
            let du = (ui0 - uj1).max(uj0 - ui1).max(0.0);
            let dv = (vi0 - vj1).max(vj0 - vi1).max(0.0);
            if du <= vao && dv <= vao {
                let (a, b) = (raiz(&mut pai, i), raiz(&mut pai, j));
                if a != b {
                    let (menor, maior) = (a.min(b), a.max(b));
                    if let Some(slot) = pai.get_mut(maior) {
                        *slot = menor;
                    }
                }
            }
        }
    }
    let mut grupos: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        let r = raiz(&mut pai, i);
        grupos.entry(r).or_default().push(i);
    }
    grupos
        .into_values()
        .map(|indices| {
            let (mut u0, mut u1, mut v0, mut v1) = (
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
            );
            for &i in &indices {
                if let Some(&[a, b, c, d]) = caixas.get(i) {
                    u0 = u0.min(a);
                    u1 = u1.max(b);
                    v0 = v0.min(c);
                    v1 = v1.max(d);
                }
            }
            ([u0, u1, v0, v1], indices)
        })
        .collect()
}

fn raiz(pai: &mut [usize], i: usize) -> usize {
    let mut atual = i;
    loop {
        let Some(&p) = pai.get(atual) else {
            return atual;
        };
        if p == atual {
            return atual;
        }
        let avo = pai.get(p).copied().unwrap_or(p);
        if let Some(slot) = pai.get_mut(atual) {
            *slot = avo;
        }
        atual = avo;
    }
}

/// Pontos do elemento que podem receber a linha de chamada: os cortados da sequência, ou os
/// vértices das linhas e os topos do conjunto.
fn candidatos(c: &ChamadaCorte, e: &ConjuntoNoCorte) -> Vec<Ponto2> {
    match c.tipo {
        TipoChamada::Corte => c.sequencia.clone(),
        TipoChamada::Vista => e
            .linhas
            .iter()
            .flat_map(|l| l.pontos.iter().copied())
            .chain(e.topos.iter().copied())
            .collect(),
    }
}

/// Ponto do elemento mais perto da ponta da chamada. Desempate pela grade:
/// `(q(distância), q(u), q(v))`, primeiro mínimo.
fn ponto_mais_perto(c: &ChamadaCorte, e: &ConjuntoNoCorte) -> Option<Ponto2> {
    let alvo = c.ponta;
    let candidatos: Vec<Ponto2> = match c.tipo {
        TipoChamada::Corte => c.sequencia.clone(),
        TipoChamada::Vista => {
            let mut projetados: Vec<Ponto2> = Vec::new();
            for linha in &e.linhas {
                for (a, b) in segmentos(&linha.pontos) {
                    let [ax, ay] = a;
                    let [bx, by] = b;
                    let [px, py] = alvo;
                    let (dx, dy) = (bx - ax, by - ay);
                    let comprimento2 = dx * dx + dy * dy;
                    let t = if comprimento2 > 0.0 {
                        (((px - ax) * dx + (py - ay) * dy) / comprimento2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    projetados.push([ax + t * dx, ay + t * dy]);
                }
            }
            projetados.extend(e.topos.iter().copied());
            projetados
        }
    };
    candidatos
        .into_iter()
        .min_by_key(|p| chave_ao_alvo(*p, alvo))
}

/// Posiciona o texto de cada chamada na borda da sua peça (R6).
///
/// `altura_texto` é a altura do texto em metros. Preenche `peca`, `lado`, `largura`, `insercao`,
/// `fileira`, `ponta` e a âncora final de cada chamada.
pub fn posicionar_chamadas(
    chamadas: &mut [ChamadaCorte],
    elementos: &[ConjuntoNoCorte],
    altura_texto: f64,
) -> Result<(), ErroCorte> {
    if !altura_texto.is_finite() || altura_texto <= 0.0 {
        return Err(ErroCorte::AlturaTextoInvalida);
    }
    let h = altura_texto;
    let marg = MARGEM * h;
    let passo_fileira = PASSO_FILEIRA * h;
    let folga = FOLGA_TEXTO * h;
    let passo_lateral = PASSO_LATERAL * h;
    let meia = h / 2.0;
    let pecas_ = pecas(elementos, VAO_PECAS_EM_ALTURAS * h);

    let mut peca_de: Vec<usize> = vec![0; elementos.len()];
    for (k, (_, indices)) in pecas_.iter().enumerate() {
        for &i in indices {
            if let Some(slot) = peca_de.get_mut(i) {
                *slot = k;
            }
        }
    }

    // Lado: o candidato mais perto da borda; empate entre lados vale a ordem cima, baixo, esq, dir.
    for c in chamadas.iter_mut() {
        let (Some(e), Some(&k)) = (elementos.get(c.elemento), peca_de.get(c.elemento)) else {
            continue;
        };
        let Some((caixa, _)) = pecas_.get(k) else {
            continue;
        };
        let [u0, u1, v0, v1] = *caixa;
        c.peca = k;
        c.largura = LARGURA_POR_LETRA * h * c.texto.chars().count() as f64;
        let meio_atual = c.ancora;
        let mut cands = candidatos(c, e);
        cands.push(meio_atual);
        let distancia_da_borda = |lado: Lado, p: &Ponto2| -> f64 {
            let [pu, pv] = *p;
            match lado {
                Lado::Cima => v1 - pv,
                Lado::Baixo => pv - v0,
                Lado::Esquerda => pu - u0,
                Lado::Direita => u1 - pu,
            }
        };
        let mut melhor: Option<(f64, Lado)> = None;
        for lado in [Lado::Cima, Lado::Baixo, Lado::Esquerda, Lado::Direita] {
            let dmin = cands
                .iter()
                .map(|p| distancia_da_borda(lado, p))
                .fold(f64::INFINITY, f64::min);
            // Troca de lado só se o novo ganha mais que TOL: diferença menor é empate, e fica o lado
            // anterior (a ordem cima, baixo, esquerda, direita decide o empate).
            let troca = match melhor {
                None => true,
                Some((menor, _)) => q(dmin) < q(menor - TOL),
            };
            if troca {
                melhor = Some((dmin, lado));
            }
        }
        let Some((limite, lado)) = melhor else {
            continue;
        };
        c.lado = lado;
        // «Perto da borda» tem a folga de TOL: candidatos até TOL além do mínimo também contam.
        let limite_q = q(limite + TOL);
        let perto: Vec<Ponto2> = cands
            .iter()
            .copied()
            .filter(|p| q(distancia_da_borda(lado, p)) <= limite_q)
            .collect();
        if let Some(escolhido) = perto
            .iter()
            .copied()
            .min_by_key(|p| chave_ao_alvo(*p, meio_atual))
        {
            c.ancora = escolhido;
        }
    }

    let itens: Vec<Item> = chamadas
        .iter()
        .enumerate()
        .map(|(idx, c)| Item {
            idx,
            peca: c.peca,
            lado: c.lado,
            ancora: c.ancora,
            largura: c.largura,
            id: c.id.clone(),
        })
        .collect();

    for (k, (caixa, _)) in pecas_.iter().enumerate() {
        let [u0, u1, v0, v1] = *caixa;
        // Fileiras em cima e embaixo.
        for lado in [Lado::Cima, Lado::Baixo] {
            let mut grupo: Vec<Item> = itens
                .iter()
                .filter(|it| it.peca == k && it.lado == lado)
                .cloned()
                .collect();
            grupo.sort_by(|a, b| {
                q2(a.ancora)
                    .cmp(&q2(b.ancora))
                    .then_with(|| a.id.cmp(&b.id))
            });
            let mut fim_fileira: Vec<f64> = Vec::new();
            for it in &grupo {
                let [au, _] = it.ancora;
                let x0 = au - it.largura / 2.0;
                let mut r = 0_usize;
                while fim_fileira.get(r).is_some_and(|fim| x0 < fim + folga) {
                    r += 1;
                }
                if r == fim_fileira.len() {
                    fim_fileira.push(0.0);
                }
                if let Some(fim) = fim_fileira.get_mut(r) {
                    *fim = x0 + it.largura;
                }
                let (y, ponta) = if lado == Lado::Cima {
                    let y = v1 + marg + r as f64 * passo_fileira;
                    (y, [au, y])
                } else {
                    let y = v0 - marg - h - r as f64 * passo_fileira;
                    (y, [au, y + h])
                };
                escrever_posicao(chamadas, it.idx, [x0, y], ponta, r);
            }
        }
        // Pilha nas laterais, com recentragem de metade do empurrão médio.
        for lado in [Lado::Esquerda, Lado::Direita] {
            let mut grupo: Vec<Item> = itens
                .iter()
                .filter(|it| it.peca == k && it.lado == lado)
                .cloned()
                .collect();
            grupo.sort_by(|a, b| {
                let [au, av] = a.ancora;
                let [bu, bv] = b.ancora;
                (q(av), q(au))
                    .cmp(&(q(bv), q(bu)))
                    .then_with(|| a.id.cmp(&b.id))
            });
            let mut ys: Vec<f64> = Vec::with_capacity(grupo.len());
            for it in &grupo {
                let [_, av] = it.ancora;
                let base = av - meia;
                let y = match ys.last() {
                    Some(&ultimo) if base < ultimo + passo_lateral => ultimo + passo_lateral,
                    _ => base,
                };
                ys.push(y);
            }
            if !ys.is_empty() {
                let empurrao: f64 = ys
                    .iter()
                    .zip(grupo.iter())
                    .map(|(y, it)| {
                        let [_, av] = it.ancora;
                        y - (av - meia)
                    })
                    .sum::<f64>()
                    / ys.len() as f64;
                ys = ys.iter().map(|y| y - 0.5 * empurrao).collect();
            }
            for (it, y) in grupo.iter().zip(ys.iter()) {
                let (x0, ponta) = if lado == Lado::Esquerda {
                    let x0 = u0 - marg - it.largura;
                    (x0, [x0 + it.largura, y + meia])
                } else {
                    let x0 = u1 + marg;
                    (x0, [x0, y + meia])
                };
                escrever_posicao(chamadas, it.idx, [x0, *y], ponta, 0);
            }
        }
    }

    // Âncora final: ponto do elemento mais perto da ponta.
    for c in chamadas.iter_mut() {
        let Some(e) = elementos.get(c.elemento) else {
            continue;
        };
        if let Some(ancora) = ponto_mais_perto(c, e) {
            c.ancora = ancora;
        }
    }
    Ok(())
}

/// Linha de trabalho do posicionamento: o que a ordenação de cada grupo precisa.
#[derive(Debug, Clone)]
struct Item {
    idx: usize,
    peca: usize,
    lado: Lado,
    ancora: Ponto2,
    largura: f64,
    id: String,
}

fn escrever_posicao(
    chamadas: &mut [ChamadaCorte],
    idx: usize,
    insercao: Ponto2,
    ponta: Ponto2,
    fileira: usize,
) {
    if let Some(c) = chamadas.get_mut(idx) {
        c.insercao = insercao;
        c.ponta = ponta;
        c.fileira = u32::try_from(fileira).unwrap_or(u32::MAX);
    }
}

// ---------------------------------------------------------------------------------------------
// Utilidades de vetor e de ordem
// ---------------------------------------------------------------------------------------------

/// Distância 2D: `sqrt(dx·dx + dy·dy)`.
fn distancia2(a: Ponto2, b: Ponto2) -> f64 {
    let [ax, ay] = a;
    let [bx, by] = b;
    let (dx, dy) = (ax - bx, ay - by);
    (dx * dx + dy * dy).sqrt()
}

fn sub3(a: Ponto3, b: Ponto3) -> Ponto3 {
    let [ax, ay, az] = a;
    let [bx, by, bz] = b;
    [ax - bx, ay - by, az - bz]
}

fn produto3(a: Ponto3, b: Ponto3) -> f64 {
    let [ax, ay, az] = a;
    let [bx, by, bz] = b;
    ax * bx + ay * by + az * bz
}

fn norma3(a: Ponto3) -> f64 {
    produto3(a, a).sqrt()
}

fn cruz3(a: Ponto3, b: Ponto3) -> Ponto3 {
    let [ax, ay, az] = a;
    let [bx, by, bz] = b;
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

fn interpolar3(a: &Ponto3, b: &Ponto3, t: f64) -> Ponto3 {
    let [ax, ay, az] = *a;
    let [bx, by, bz] = *b;
    [ax + t * (bx - ax), ay + t * (by - ay), az + t * (bz - az)]
}

fn caixa_2d(pontos: &[Ponto2]) -> (f64, f64, f64, f64) {
    let (mut umin, mut umax, mut vmin, mut vmax) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for &[u, v] in pontos {
        umin = umin.min(u);
        umax = umax.max(u);
        vmin = vmin.min(v);
        vmax = vmax.max(v);
    }
    (umin, umax, vmin, vmax)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::{Aco, Bitola, PosicaoLista};

    const D: f64 = 0.0125;

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9
    }

    fn perto2(a: Ponto2, b: Ponto2) -> bool {
        perto(a[0], b[0]) && perto(a[1], b[1])
    }

    fn afirma_ponto(obtido: Ponto2, esperado: Ponto2) {
        assert!(
            perto2(obtido, esperado),
            "ponto {obtido:?} != esperado {esperado:?}"
        );
    }

    fn afirma_pontos(obtidos: &[Ponto2], esperados: &[Ponto2]) {
        assert_eq!(
            obtidos.len(),
            esperados.len(),
            "nº de vértices: {obtidos:?}"
        );
        for (o, e) in obtidos.iter().zip(esperados.iter()) {
            afirma_ponto(*o, *e);
        }
    }

    fn afirma_linha(l: &LinhaCorte, esperados: &[Ponto2], mult: u32) {
        afirma_pontos(&l.pontos, esperados);
        assert_eq!(l.multiplicidade, mult, "multiplicidade");
    }

    fn conj(pos: u32, diametro_m: f64, barras: Vec<Vec<Ponto3>>) -> ConjuntoBarras {
        ConjuntoBarras {
            pos,
            diametro_m,
            c_unt_cm: 100,
            espacamento_cm: None,
            barras,
        }
    }

    /// Plano vertical por (0,0)-(10,0): u = +X, v = +Z, w = +Y, sem cotas.
    fn vertical(prof: f64) -> PlanoDeCorte {
        PlanoDeCorte::vertical([0.0, 0.0], [10.0, 0.0], prof, None).expect("plano")
    }

    /// Corta um único conjunto de uma barra por vez e devolve o primeiro elemento visível.
    fn unico(barras: Vec<Vec<Ponto3>>, plano: &PlanoDeCorte) -> Option<ConjuntoNoCorte> {
        cortar(&[conj(1, D, barras)], plano).into_iter().next()
    }

    fn so_barra(pontos: Vec<Ponto3>, prof: f64) -> ConjuntoNoCorte {
        unico(vec![pontos], &vertical(prof)).expect("deveria estar visível")
    }

    // ----- planos -----

    #[test]
    fn plano_vertical_como_na_tabela() {
        let p = PlanoDeCorte::vertical([2.0, 1.0], [2.0, 5.0], 0.5, None).expect("plano");
        afirma_ponto([p.origem()[0], p.origem()[1]], [2.0, 1.0]);
        assert!(perto(p.origem()[2], 0.0));
        assert!(perto(p.u()[1], 1.0) && perto(p.u()[0], 0.0));
        assert!(perto(p.v()[2], 1.0) && perto(p.v()[0], 0.0));
        assert!(perto(p.w()[0], -1.0) && perto(p.w()[1], 0.0) && perto(p.w()[2], 0.0));
    }

    #[test]
    fn plano_vertical_de_casos_c() {
        let p = vertical(0.5);
        assert!(perto(p.u()[0], 1.0) && perto(p.v()[2], 1.0) && perto(p.w()[1], 1.0));
        assert_eq!(
            p.janela(),
            Some([0.0, 10.0, f64::NEG_INFINITY, f64::INFINITY])
        );
    }

    #[test]
    fn plano_horizontal_como_na_tabela() {
        let p = PlanoDeCorte::horizontal(3.0, 0.5, None).expect("plano");
        assert!(perto(p.origem()[2], 3.0));
        assert!(perto(p.u()[0], 1.0) && perto(p.v()[1], 1.0));
        assert!(perto(p.w()[2], -1.0) && perto(p.w()[0], 0.0));
    }

    #[test]
    fn planos_degenerados_viram_erro() {
        assert_eq!(
            PlanoDeCorte::vertical([1.0, 1.0], [1.0, 1.0], 0.5, None),
            Err(ErroCorte::PlanoInvalido),
            "A = B"
        );
        assert_eq!(
            PlanoDeCorte::vertical([0.0, 0.0], [1.0, 0.0], 0.0, None),
            Err(ErroCorte::PlanoInvalido),
            "profundidade zero"
        );
        assert_eq!(
            PlanoDeCorte::vertical([0.0, 0.0], [1.0, 0.0], f64::NAN, None),
            Err(ErroCorte::PlanoInvalido),
            "profundidade NaN"
        );
        assert_eq!(
            PlanoDeCorte::vertical([f64::NAN, 0.0], [1.0, 0.0], 0.5, None),
            Err(ErroCorte::PlanoInvalido),
            "coordenada NaN"
        );
        assert_eq!(
            PlanoDeCorte::horizontal(f64::INFINITY, 0.5, None),
            Err(ErroCorte::PlanoInvalido),
            "cota infinita"
        );
        assert_eq!(
            PlanoDeCorte::horizontal(1.0, 0.5, Some([3.0, 1.0, 0.0, 2.0])),
            Err(ErroCorte::JanelaInvalida),
            "janela invertida"
        );
        assert_eq!(
            PlanoDeCorte::vertical([0.0, 0.0], [1.0, 0.0], 0.5, Some([2.0, 1.0])),
            Err(ErroCorte::JanelaInvalida),
            "cotas invertidas"
        );
        assert_eq!(
            PlanoDeCorte::horizontal(1.0, 0.5, Some([0.0, 1.0, f64::NAN, 2.0])),
            Err(ErroCorte::JanelaInvalida),
            "janela com NaN"
        );
        assert_eq!(
            PlanoDeCorte::horizontal(1.0, 0.5, Some([2.0, 2.0, 0.0, 2.0])),
            Err(ErroCorte::JanelaInvalida),
            "u0 = u1 (janela vazia)"
        );
        assert_eq!(
            PlanoDeCorte::horizontal(1.0, 0.5, Some([0.0, 2.0, 1.0, 1.0])),
            Err(ErroCorte::JanelaInvalida),
            "v0 = v1 (janela vazia)"
        );
    }

    #[test]
    fn erros_tem_mensagem_em_portugues() {
        assert!(
            ErroCorte::AlturaTextoInvalida
                .to_string()
                .contains("altura")
        );
        assert!(ErroCorte::JanelaInvalida.to_string().contains("janela"));
        assert!(ErroCorte::PlanoInvalido.to_string().contains("plano"));
    }

    // ----- casos C1 a C19 -----

    #[test]
    fn c1_perpendicular_cortada() {
        let e = so_barra(vec![[2.0, -1.0, 3.0], [2.0, 1.0, 3.0]], 0.5);
        assert_eq!(e.cortados.len(), 1);
        afirma_ponto(e.cortados[0], [2.0, 3.0]);
        assert!(e.linhas.is_empty() && e.linhas_cortadas.is_empty());
        assert_eq!(e.em_vista, 0);
    }

    #[test]
    fn c2_no_plano_dentro_da_profundidade() {
        let e = so_barra(vec![[1.0, 0.2, 1.0], [4.0, 0.2, 1.0]], 0.5);
        assert!(e.cortados.is_empty());
        assert_eq!(e.linhas.len(), 1);
        afirma_linha(&e.linhas[0], &[[1.0, 1.0], [4.0, 1.0]], 1);
        assert_eq!(e.em_vista, 1);
    }

    #[test]
    fn c3_a_frente_nada_visivel() {
        assert!(
            unico(
                vec![vec![[1.0, -0.2, 1.0], [4.0, -0.2, 1.0]]],
                &vertical(0.5)
            )
            .is_none()
        );
    }

    #[test]
    fn c4_a_frente_dentro_da_folga_e_visivel() {
        let e = so_barra(vec![[1.0, -0.0005, 1.0], [4.0, -0.0005, 1.0]], 0.5);
        afirma_linha(&e.linhas[0], &[[1.0, 1.0], [4.0, 1.0]], 1);
    }

    #[test]
    fn c5_alem_da_profundidade_nada_visivel() {
        assert!(
            unico(
                vec![vec![[1.0, 0.5005, 1.0], [4.0, 0.5005, 1.0]]],
                &vertical(0.5)
            )
            .is_none()
        );
    }

    #[test]
    fn c6_obliqua_rasa_sem_ponto_cortado() {
        let e = so_barra(vec![[0.0, -0.1, 1.0], [1.0, 0.1, 1.0]], 0.5);
        assert!(e.cortados.is_empty());
        afirma_linha(&e.linhas[0], &[[0.495, 1.0], [1.0, 1.0]], 1);
        assert_eq!(e.em_vista, 1);
    }

    #[test]
    fn c7_obliqua_45_graus_com_ponto_e_linha_cortada() {
        let e = so_barra(vec![[1.0, -1.0, 1.0], [3.0, 1.0, 1.0]], 0.5);
        assert_eq!(e.cortados.len(), 1);
        afirma_ponto(e.cortados[0], [2.0, 1.0]);
        assert!(e.linhas.is_empty());
        assert_eq!(e.linhas_cortadas.len(), 1);
        afirma_linha(&e.linhas_cortadas[0], &[[1.999, 1.0], [2.5, 1.0]], 1);
        assert_eq!(e.em_vista, 0);
    }

    #[test]
    fn c8_limite_de_30_graus_conta_como_cortado() {
        let raiz3 = 3.0_f64.sqrt();
        let e = so_barra(vec![[0.0, -0.5, 1.0], [raiz3, 0.5, 1.0]], 2.0);
        assert_eq!(e.cortados.len(), 1, "sen = 0,5 exato conta como cortado");
        afirma_ponto(e.cortados[0], [raiz3 / 2.0, 1.0]);
        // Valor do protótipo com 6 casas: 0,864293 e 1,732051; o exato é 0,499 √3.
        afirma_linha(
            &e.linhas_cortadas[0],
            &[[0.499 * raiz3, 1.0], [raiz3, 1.0]],
            1,
        );
    }

    #[test]
    fn ponto_no_plano_sem_cruzar_nao_e_cortado() {
        // d = 0 no primeiro ponto e d > 0 no segundo: encosta, não atravessa. Inclinação 0,7 (passa do seno).
        let e = so_barra(vec![[0.0, 0.0, 1.0], [1.0, 1.0, 1.0]], 0.5);
        assert!(e.cortados.is_empty());
        assert_eq!(e.linhas.len(), 1);
        afirma_linha(&e.linhas[0], &[[0.0, 1.0], [0.5, 1.0]], 1);
        assert_eq!(e.em_vista, 1);
    }

    #[test]
    fn seno_exatamente_meio_conta_como_cortado_em_ponto_flutuante() {
        // |dd| = 1 e comprimento 2,0 exatos em f64 (1² + 1² + (√2)² arredonda para 4): sen = 0,5 exato.
        let raiz2 = 2.0_f64.sqrt();
        let e = so_barra(vec![[0.0, -0.5, 0.0], [1.0, 0.5, raiz2]], 2.0);
        assert_eq!(e.cortados.len(), 1, "sen = 0,5 exato conta como cortado");
        afirma_ponto(e.cortados[0], [0.5, raiz2 / 2.0]);
    }

    #[test]
    fn c9_l_com_perna_cortada() {
        let e = so_barra(
            vec![[2.0, -0.3, 1.0], [2.0, 0.2, 1.0], [2.0, 0.2, 2.0]],
            0.5,
        );
        afirma_ponto(e.cortados[0], [2.0, 1.0]);
        afirma_linha(&e.linhas_cortadas[0], &[[2.0, 1.0], [2.0, 2.0]], 1);
    }

    #[test]
    fn c10_barra_atras_vista_de_topo() {
        let e = so_barra(vec![[2.0, 0.1, 1.0], [2.0, 0.4, 1.0]], 0.5);
        assert!(e.cortados.is_empty() && e.linhas.is_empty());
        assert_eq!(e.topos.len(), 1);
        afirma_ponto(e.topos[0], [2.0, 1.0]);
        assert_eq!(e.em_vista, 1);
    }

    #[test]
    fn c11_recorte_na_profundidade() {
        let e = so_barra(vec![[0.0, 0.0, 1.0], [4.0, 1.0, 1.0]], 0.5);
        afirma_linha(&e.linhas[0], &[[0.0, 1.0], [2.0, 1.0]], 1);
    }

    #[test]
    fn c12_janela_recorta_a_linha() {
        let mut plano = vertical(0.5);
        plano.janela = Some([1.0, 3.0, 0.0, 2.0]);
        let e = unico(vec![vec![[0.0, 0.1, 1.0], [4.0, 0.1, 1.0]]], &plano).expect("visível");
        afirma_linha(&e.linhas[0], &[[1.0, 1.0], [3.0, 1.0]], 1);
    }

    #[test]
    fn c13_ponto_cortado_fora_da_janela_nada_visivel() {
        let mut plano = vertical(0.5);
        plano.janela = Some([1.0, 3.0, 0.0, 2.0]);
        assert!(unico(vec![vec![[3.5, -1.0, 1.0], [3.5, 1.0, 1.0]]], &plano).is_none());
    }

    #[test]
    fn c14_barra_entra_e_sai_da_fatia() {
        let e = so_barra(
            vec![
                [0.0, 0.2, 1.0],
                [1.0, 0.2, 1.0],
                [1.0, 0.8, 1.0],
                [3.0, 0.8, 1.0],
                [3.0, 0.2, 1.0],
                [4.0, 0.2, 1.0],
            ],
            0.5,
        );
        assert_eq!(e.linhas.len(), 2);
        afirma_linha(&e.linhas[0], &[[0.0, 1.0], [1.0, 1.0]], 1);
        afirma_linha(&e.linhas[1], &[[3.0, 1.0], [4.0, 1.0]], 1);
        assert_eq!(e.em_vista, 1);
    }

    fn cinco_ls(prof_y: &[f64]) -> Vec<Vec<Ponto3>> {
        prof_y
            .iter()
            .map(|&y| vec![[1.0, y, 0.0], [1.0, y, 2.0], [1.5, y, 2.0]])
            .collect()
    }

    #[test]
    fn c15_cinco_ls_iguais_viram_uma_linha_de_multiplicidade_5() {
        let ys = [0.05, 0.20, 0.35, 0.50, 0.65];
        let e = unico(cinco_ls(&ys), &vertical(1.0)).expect("visível");
        assert_eq!(e.linhas.len(), 1);
        afirma_linha(&e.linhas[0], &[[1.0, 0.0], [1.0, 2.0], [1.5, 2.0]], 5);
        assert_eq!(e.em_vista, 5);
    }

    #[test]
    fn c16_com_profundidade_04_tres_visiveis() {
        let ys = [0.05, 0.20, 0.35, 0.50, 0.65];
        let e = unico(cinco_ls(&ys), &vertical(0.4)).expect("visível");
        afirma_linha(&e.linhas[0], &[[1.0, 0.0], [1.0, 2.0], [1.5, 2.0]], 3);
        assert_eq!(e.visiveis, 3);
    }

    #[test]
    fn c17_cinco_cortadas_com_vao_geram_duas_sequencias() {
        let barras: Vec<Vec<Ponto3>> = [0.0, 0.15, 0.30, 1.0, 1.15]
            .iter()
            .map(|&x| vec![[x, -0.5, 1.0], [x, 0.5, 1.0]])
            .collect();
        let e = unico(barras, &vertical(0.5)).expect("visível");
        assert_eq!(e.cortados.len(), 5);
        let ch = gerar_chamadas(std::slice::from_ref(&e), EstiloChamada::Curta);
        let cortes: Vec<&ChamadaCorte> =
            ch.iter().filter(|c| c.tipo == TipoChamada::Corte).collect();
        assert_eq!(cortes.len(), 2);
        assert_eq!(cortes[0].quantidade, 3);
        assert_eq!(cortes[1].quantidade, 2);
    }

    #[test]
    fn c18_duas_iguais_em_sentidos_opostos_viram_uma_linha_mult_2() {
        let barras = vec![
            vec![[1.0, 0.1, 0.0], [1.0, 0.1, 2.0]],
            vec![[1.0, 0.3, 2.0], [1.0, 0.3, 0.0]],
        ];
        let e = unico(barras, &vertical(0.5)).expect("visível");
        assert_eq!(e.linhas.len(), 1);
        afirma_linha(&e.linhas[0], &[[1.0, 0.0], [1.0, 2.0]], 2);
        assert_eq!(e.em_vista, 2);
    }

    #[test]
    fn c18b_ruido_de_ulp_nas_pontas_nao_separa_linhas_iguais() {
        // Duas verticais iguais de sentidos opostos; as pontas de uma têm u com ruído de 1e-15.
        // Sem a grade, a forma canônica decidia pelo ruído e as duas ficavam em linhas separadas.
        let barras = vec![
            vec![[1.0, 0.2, 0.5], [1.0 + 1e-15, 0.2, 1.5]],
            vec![[1.0, 0.2, 1.5], [1.0 + 1e-15, 0.2, 0.5]],
        ];
        let e = unico(barras, &vertical(0.5)).expect("visível");
        assert_eq!(e.linhas.len(), 1, "uma linha só");
        afirma_linha(&e.linhas[0], &[[1.0, 0.5], [1.0, 1.5]], 2);
        assert_eq!(e.em_vista, 2);
    }

    #[test]
    fn u_cortado_duas_vezes_tem_uma_chamada_por_perna() {
        // Cinco U atravessam o plano y = 0 e cada um corta duas vezes (pernas em v = 1,0 e v = 1,4).
        // Cada perna é uma fileira de cinco pontos: duas chamadas de 5 barras, uma por perna.
        let barras: Vec<Vec<Ponto3>> = [1.0, 1.4, 1.8, 2.2, 2.6]
            .iter()
            .map(|&x| vec![[x, -0.2, 1.0], [x, 0.2, 1.0], [x, 0.2, 1.4], [x, -0.2, 1.4]])
            .collect();
        let el = cortar(&[conj(2, D, barras)], &vertical(0.5));
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        assert_eq!(el[0].cortados.len(), 10);
        assert_eq!(el[0].cortados_barra, vec![0, 0, 1, 1, 2, 2, 3, 3, 4, 4]);
        assert_eq!(el[0].cortados_ordem, vec![0, 1, 0, 1, 0, 1, 0, 1, 0, 1]);
        assert_eq!(ch.len(), 2, "uma chamada de corte por perna");
        assert!(ch.iter().all(|c| c.tipo == TipoChamada::Corte));
        assert!(ch.iter().all(|c| c.quantidade == 5 && c.texto == "5N2"));
        let mut vs: Vec<f64> = Vec::new();
        for c in &ch {
            assert_eq!(c.sequencia.len(), 5);
            let v = c.sequencia[0][1];
            assert!(
                c.sequencia.iter().all(|p| perto(p[1], v)),
                "uma perna por chamada"
            );
            vs.push(v);
        }
        vs.sort_by(f64::total_cmp);
        assert!(
            perto(vs[0], 1.0) && perto(vs[1], 1.4),
            "uma em v = 1,0 e outra em v = 1,4"
        );
    }

    #[test]
    fn barra_reta_cortada_uma_vez_tem_ordem_zero() {
        let e = unico(
            vec![vec![[2.0, -0.3, 1.0], [2.0, 0.3, 1.0]]],
            &vertical(0.5),
        )
        .expect("visível");
        assert_eq!(e.cortados.len(), 1);
        assert_eq!(e.cortados_ordem, vec![0]);
    }

    #[test]
    fn identificacao_ausente_vira_barra_propria_e_ordem_zero() {
        // Conjunto montado à mão, sem as listas de barra e de ordem: cada ponto é uma barra, e a
        // quantidade é 3 (nunca zero).
        let pontos = vec![[0.0, 1.0], [0.4, 1.0], [0.8, 1.0]];
        let sem_listas = montado(1, pontos.clone(), vec![], vec![], vec![]);
        let ch = gerar_chamadas(&[sem_listas], EstiloChamada::Curta);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].quantidade, 3, "cada ponto conta como barra própria");
        // Só a lista de ordem tem tamanho errado: o conjunto inteiro cai no mesmo caso, e as três
        // barras (que a lista de barra diz serem uma só) contam como três.
        let ordem_curta = montado(1, pontos, vec![0, 0, 0], vec![0], vec![]);
        let ch = gerar_chamadas(&[ordem_curta], EstiloChamada::Curta);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].quantidade, 3);
    }

    #[test]
    fn diametro_invalido_e_ignorado_no_corte() {
        let barra = vec![[2.0, -0.2, 1.0], [2.0, 0.2, 1.0]];
        for diametro in [0.0, -D, f64::NAN, f64::INFINITY] {
            let saida = cortar(&[conj(1, diametro, vec![barra.clone()])], &vertical(0.5));
            assert!(saida.is_empty(), "diâmetro {diametro} é ignorado");
        }
        let saida = cortar(&[conj(1, D, vec![barra])], &vertical(0.5));
        assert_eq!(saida.len(), 1, "com diâmetro válido o conjunto entra");
        // Conjunto inválido antes de um válido: o índice é a posição na entrada original.
        let barra = vec![[2.0, -0.2, 1.0], [2.0, 0.2, 1.0]];
        let entrada = [conj(1, 0.0, vec![barra.clone()]), conj(1, D, vec![barra])];
        let saida = cortar(&entrada, &vertical(0.5));
        assert_eq!(saida.len(), 1, "só o válido sai");
        assert_eq!(saida[0].indice, 1, "índice da entrada original");
    }

    /// Conjunto já cortado, montado à mão (só para testes de chamada e de posição). Sem pontos
    /// cortados, a vista tem quantidade 1.
    fn montado(
        pos: u32,
        cortados: Vec<Ponto2>,
        cortados_barra: Vec<u32>,
        cortados_ordem: Vec<u32>,
        topos: Vec<Ponto2>,
    ) -> ConjuntoNoCorte {
        let sem_cortado = cortados.is_empty();
        ConjuntoNoCorte {
            indice: 0,
            pos,
            diametro_m: D,
            c_unt_cm: 100,
            espacamento_cm: None,
            cortados,
            cortados_barra,
            cortados_ordem,
            linhas: Vec::new(),
            linhas_cortadas: Vec::new(),
            topos,
            visiveis: 1,
            em_vista: u32::from(sem_cortado),
        }
    }

    #[test]
    fn perto_da_borda_tem_folga_de_01_mm() {
        // Caixa de 0 a 20 m (conjunto dos cantos). Os topos do alvo estão na borda de cima: um a 0 m,
        // um a 0,05 mm e outro a 0,3 mm. Entram os dois primeiros; o de 0,3 mm fica de fora, mesmo
        // sendo o mais perto do topo do meio. Âncora: o de 0,05 mm.
        let cantos = montado(1, vec![], vec![], vec![], vec![[0.0, 0.0], [20.0, 20.0]]);
        let alvo = montado(
            1,
            vec![],
            vec![],
            vec![],
            vec![[5.0, 20.0], [14.0, 19.9997], [15.0, 19.99995]],
        );
        let el = vec![cantos, alvo];
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        let c = ch
            .iter()
            .find(|c| c.elemento == 1)
            .expect("chamada do alvo");
        assert_eq!(c.lado, Lado::Cima);
        assert!(perto2(c.ancora, [15.0, 19.99995]), "âncora {:?}", c.ancora);
    }

    #[test]
    fn troca_de_lado_so_com_ganho_de_mais_de_01_mm_nao_troca() {
        // Topo a 0,4 m da borda de cima e outro a 0,39995 m da borda da esquerda: ganho de 0,05 mm.
        // O lado de cima fica (empate pela folga de 0,1 mm).
        let cantos = montado(1, vec![], vec![], vec![], vec![[0.0, 0.0], [20.0, 20.0]]);
        let alvo = montado(
            1,
            vec![],
            vec![],
            vec![],
            vec![[10.0, 19.6], [0.39995, 10.0]],
        );
        let el = vec![cantos, alvo];
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        let c = ch
            .iter()
            .find(|c| c.elemento == 1)
            .expect("chamada do alvo");
        assert_eq!(c.lado, Lado::Cima);
        assert!(perto2(c.ancora, [10.0, 19.6]), "âncora {:?}", c.ancora);
    }

    #[test]
    fn troca_de_lado_com_ganho_grande_troca() {
        // Controle: o mesmo alvo com o topo da esquerda a 0,3 m ganha 0,1 m e troca para a esquerda.
        let cantos = montado(1, vec![], vec![], vec![], vec![[0.0, 0.0], [20.0, 20.0]]);
        let alvo = montado(1, vec![], vec![], vec![], vec![[10.0, 19.6], [0.3, 10.0]]);
        let el = vec![cantos, alvo];
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        let c = ch
            .iter()
            .find(|c| c.elemento == 1)
            .expect("chamada do alvo");
        assert_eq!(c.lado, Lado::Esquerda);
    }

    #[test]
    fn troca_de_lado_com_ganho_de_015_mm_troca() {
        // Topo da esquerda a 0,39985 m da borda: ganho de 0,15 mm sobre o topo de cima (0,4 m), acima
        // da folga de 0,1 mm. Troca para a esquerda, e a âncora é esse topo.
        let cantos = montado(1, vec![], vec![], vec![], vec![[0.0, 0.0], [20.0, 20.0]]);
        let alvo = montado(
            1,
            vec![],
            vec![],
            vec![],
            vec![[10.0, 19.6], [0.39985, 10.0]],
        );
        let el = vec![cantos, alvo];
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        let c = ch
            .iter()
            .find(|c| c.elemento == 1)
            .expect("chamada do alvo");
        assert_eq!(c.lado, Lado::Esquerda);
        assert!(perto2(c.ancora, [0.39985, 10.0]), "âncora {:?}", c.ancora);
    }

    #[test]
    fn perto_da_borda_folga_exata() {
        // Caixa de 0 a 20 m. Topos do alvo: um na borda de cima (0 m), um a 0,15 mm e outro a 0,08 mm
        // da borda. Entra o de 0,08 mm (folga de 0,1 mm); o de 0,15 mm fica de fora. A âncora é o de
        // 0,08 mm: o «perto» mais perto do topo do meio da ordem, que é o de 0,15 mm.
        let cantos = montado(1, vec![], vec![], vec![], vec![[0.0, 0.0], [20.0, 20.0]]);
        let alvo = montado(
            1,
            vec![],
            vec![],
            vec![],
            vec![[5.0, 20.0], [14.0, 19.99985], [14.5, 19.99992]],
        );
        let el = vec![cantos, alvo];
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        let c = ch
            .iter()
            .find(|c| c.elemento == 1)
            .expect("chamada do alvo");
        assert_eq!(c.lado, Lado::Cima);
        assert!(perto2(c.ancora, [14.5, 19.99992]), "âncora {:?}", c.ancora);
    }

    #[test]
    fn zigue_zague_cortado_3_vezes_da_3_fileiras() {
        // Planta z = 0,5 (prof 0,3, sem janela). Quatro barras em zigue-zague, cada uma cruza o plano
        // três vezes, em u = 0,05; 0,15; 0,25. Cada cruzamento tem a sua fileira (ordem 0, 1, 2) e cada
        // fileira junta as quatro barras: três chamadas «4N1», sem vista.
        let barras: Vec<Vec<Ponto3>> = [0.0, 0.15, 0.3, 0.45]
            .iter()
            .map(|&y| vec![[0.0, y, 0.0], [0.1, y, 1.0], [0.2, y, 0.0], [0.3, y, 1.0]])
            .collect();
        let plano = PlanoDeCorte::horizontal(0.5, 0.3, None).expect("plano");
        let el = cortar(&[conj(1, D, barras)], &plano);
        assert_eq!(el.len(), 1);
        assert_eq!(el[0].cortados.len(), 12);
        assert_eq!(
            el[0].cortados_ordem,
            vec![0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2]
        );
        assert_eq!(el[0].em_vista, 0);
        let ch = gerar_chamadas(&el, EstiloChamada::Curta);
        assert_eq!(ch.len(), 3, "uma chamada de corte por fileira");
        for (i, (c, u)) in ch.iter().zip([0.05, 0.15, 0.25]).enumerate() {
            assert_eq!(c.tipo, TipoChamada::Corte);
            assert_eq!(c.quantidade, 4, "quatro barras");
            assert_eq!(c.texto, "4N1");
            assert_eq!(c.id, format!("N1_{}", i + 1));
            assert_eq!(c.sequencia.len(), 4);
            for (p, v) in c.sequencia.iter().zip([0.0, 0.15, 0.3, 0.45]) {
                assert!(perto2(*p, [u, v]), "ponto {p:?} na fileira u = {u}");
            }
        }
    }

    #[test]
    fn janela_nao_renumera_as_pernas_do_u() {
        // Cinco U em ∩, a barra i deslocada por s = 0,1·i. Planta z = 0,5, prof 0,3. A janela
        // u em [0,15; 1,0] corta a 1ª perna das duas primeiras barras. A ordem conta os cruzamentos
        // antes da janela: as pernas ficam em fileiras certas (3 pontos na fileira 0, 5 na fileira 1).
        let barras: Vec<Vec<Ponto3>> = (0..5_u32)
            .map(|i| {
                let s = 0.1 * f64::from(i);
                vec![
                    [s, s, 0.0],
                    [s, s, 1.0],
                    [s + 0.4, s, 1.0],
                    [s + 0.4, s, 0.0],
                ]
            })
            .collect();
        let com_janela =
            PlanoDeCorte::horizontal(0.5, 0.3, Some([0.15, 1.0, -0.5, 1.0])).expect("plano");
        let el = cortar(&[conj(1, D, barras.clone())], &com_janela);
        let ch = gerar_chamadas(&el, EstiloChamada::Curta);
        assert_eq!(ch.len(), 2, "duas chamadas de corte");
        let tres = ch.iter().find(|c| c.quantidade == 3).expect("«3N1»");
        let cinco = ch.iter().find(|c| c.quantidade == 5).expect("«5N1»");
        assert_eq!(tres.texto, "3N1");
        assert_eq!(cinco.texto, "5N1");
        afirma_pontos(&tres.sequencia, &[[0.2, 0.2], [0.3, 0.3], [0.4, 0.4]]);
        afirma_pontos(
            &cinco.sequencia,
            &[[0.4, 0.0], [0.5, 0.1], [0.6, 0.2], [0.7, 0.3], [0.8, 0.4]],
        );
        let sem_janela = PlanoDeCorte::horizontal(0.5, 0.3, None).expect("plano");
        let el = cortar(&[conj(1, D, barras)], &sem_janela);
        let ch = gerar_chamadas(&el, EstiloChamada::Curta);
        assert_eq!(ch.len(), 2);
        assert!(ch.iter().all(|c| c.quantidade == 5 && c.texto == "5N1"));
    }

    #[test]
    fn cruzamento_raso_nao_conta_na_ordem() {
        // Planta z = 0,5. O 1º cruzamento é raso (seno de cerca de 0,1): não é cortado e não conta
        // na ordem. O 2º, íngreme, é cortado e fica na fileira 0.
        let barra = vec![
            [2.0, 0.0, 0.45],
            [3.0, 0.0, 0.55],
            [3.0, 0.0, 1.0],
            [3.1, 0.0, 1.0],
            [3.1, 0.0, 0.0],
        ];
        let plano = PlanoDeCorte::horizontal(0.5, 0.3, None).expect("plano");
        let el = cortar(&[conj(3, D, vec![barra])], &plano);
        assert_eq!(el[0].cortados.len(), 1);
        assert_eq!(el[0].cortados_ordem, vec![0]);
    }

    #[test]
    fn vertice_no_plano_inclinado_decide_pela_grade() {
        // Plano vertical por A = (0; 0) e B = (3; 1). P = (2,1; 0,7; 1,0) está no plano: o d cru sai
        // de ordem 1e-17 e a grade de 1 µm o zera. Barra que sai do plano para trás não é cortada e
        // vira um topo; barra que vem da frente e termina no plano é cortada e não vira topo.
        let plano = PlanoDeCorte::vertical([0.0, 0.0], [3.0, 1.0], 0.5, None).expect("plano");
        let w = plano.w();
        let p: Ponto3 = [2.1, 0.7, 1.0];
        let desloca = |s: f64| -> Ponto3 { [p[0] + s * w[0], p[1] + s * w[1], p[2] + s * w[2]] };
        let u_esperado = 4.9_f64.sqrt();

        let atras = cortar(&[conj(1, D, vec![vec![p, desloca(0.2)]])], &plano);
        let e = atras.first().expect("barra de trás é visível");
        assert!(e.cortados.is_empty(), "atrás: nenhum ponto cortado");
        assert_eq!(e.topos.len(), 1, "atrás: um topo");
        assert!(
            perto(e.topos[0][0], u_esperado) && perto(e.topos[0][1], 1.0),
            "topo {:?}",
            e.topos[0]
        );

        let frente = cortar(&[conj(1, D, vec![vec![desloca(-0.2), p]])], &plano);
        let e = frente.first().expect("barra da frente é visível");
        assert_eq!(e.cortados.len(), 1, "frente: um ponto cortado");
        assert!(e.topos.is_empty(), "frente: nenhum topo");
        assert!(
            perto(e.cortados[0][0], u_esperado) && perto(e.cortados[0][1], 1.0),
            "cortado {:?}",
            e.cortados[0]
        );
    }

    #[test]
    fn limiar_de_meio_micrometro_no_sinal_de_d() {
        // Planta z = 0,5 (d = 0,5 − z). A barra da frente que termina a d = −0,4 µm está no plano
        // pela grade de 1 µm e é cortada. A que termina a d = −0,6 µm fica na frente: não é cortada
        // e vira topo.
        let plano = PlanoDeCorte::horizontal(0.5, 0.3, None).expect("plano");
        let el = cortar(
            &[
                conj(1, D, vec![vec![[0.0, 0.0, 1.0], [0.0, 0.0, 0.5 + 4e-7]]]),
                conj(2, D, vec![vec![[1.0, 0.0, 1.0], [1.0, 0.0, 0.5 + 6e-7]]]),
            ],
            &plano,
        );
        assert_eq!(el.len(), 2);
        assert_eq!(el[0].cortados.len(), 1, "−0,4 µm: cortada");
        assert!(el[0].topos.is_empty());
        assert!(el[1].cortados.is_empty(), "−0,6 µm: não cortada");
        assert_eq!(el[1].topos.len(), 1);
    }

    #[test]
    fn ponto_cortado_usa_d_cru() {
        // d0 = −0,5000004 e d1 = 0,5: t = 0,5000004 / 1,0000004 (valores crus), não 0,5 (grade).
        // O ponto sai em u = 4,5000001999… (com a grade, 4,5).
        let plano = PlanoDeCorte::horizontal(0.5, 0.3, None).expect("plano");
        let barra = vec![[4.0, 0.0, 1.0000004], [5.0, 0.0, 0.0]];
        let el = cortar(&[conj(4, D, vec![barra])], &plano);
        assert_eq!(el[0].cortados.len(), 1);
        let u = el[0].cortados[0][0];
        assert!(perto(u, 4.500_000_199_999_92), "u = {u:?}");
    }

    #[test]
    fn ids_com_ancora_igual_seguem_a_fileira() {
        // Duas fileiras com a mesma âncora inicial (1; 1): a de ordem 0 vem antes, e fica com N1_1.
        // Cada uma tem duas barras, e a sequência começa no primeiro ponto (menor (u, v)).
        let e = montado(
            1,
            vec![[1.0, 1.0], [1.0, 2.0], [1.0, 1.0], [2.0, 1.0]],
            vec![0, 1, 0, 1],
            vec![0, 0, 1, 1],
            vec![],
        );
        let ch = gerar_chamadas(&[e], EstiloChamada::Curta);
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].id, "N1_1");
        assert_eq!(ch[1].id, "N1_2");
        assert_eq!(ch[0].quantidade, 2);
        assert_eq!(ch[1].quantidade, 2);
        afirma_pontos(&ch[0].sequencia, &[[1.0, 1.0], [1.0, 2.0]]);
        afirma_pontos(&ch[1].sequencia, &[[1.0, 1.0], [2.0, 1.0]]);
        assert!(perto2(ch[0].ancora, [1.0, 1.0]));
        assert!(perto2(ch[1].ancora, [1.0, 1.0]));
    }

    #[test]
    fn grade_de_1_micrometro_ordena_pontos_a_02_mm() {
        // Dois topos a 0,2 mm um do outro em u: o de u = 0 vem antes (grade de 1 µm). Com grade de
        // 1 mm os dois caem na mesma casa e a ordem passa a ser a da entrada (o de 0,2 mm primeiro).
        let a = montado(1, vec![], vec![], vec![], vec![[0.0002, 0.1]]);
        let b = montado(1, vec![], vec![], vec![], vec![[0.0, 0.1]]);
        let ch = gerar_chamadas(&[a, b], EstiloChamada::Curta);
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].elemento, 1, "o de u = 0 é o primeiro");
        assert!(perto2(ch[0].ancora, [0.0, 0.1]));
    }

    #[test]
    fn sequencia_comeca_pelo_menor_u_e_nao_pelo_menor_v() {
        // Quatro pontos numa diagonal descendente, com vãos iguais: a sequência vai de (0; 3) a
        // (3; 0), e a âncora é o 2º ponto. Ordenando por (v, u) ela começaria em (3; 0).
        let pontos = vec![[0.0, 3.0], [1.0, 2.0], [2.0, 1.0], [3.0, 0.0]];
        let e = montado(1, pontos, vec![0, 1, 2, 3], vec![0, 0, 0, 0], vec![]);
        let ch = gerar_chamadas(&[e], EstiloChamada::Curta);
        assert_eq!(ch.len(), 1);
        assert!(perto2(ch[0].sequencia[0], [0.0, 3.0]));
        assert!(
            perto2(ch[0].ancora, [1.0, 2.0]),
            "âncora {:?}",
            ch[0].ancora
        );
    }

    #[test]
    fn ponto_medio_da_linha_empata_no_primeiro_trecho() {
        // Linha de dois trechos de mesmo comprimento (1 m): o ponto médio é o do primeiro trecho.
        let mut e = montado(1, vec![], vec![], vec![], vec![]);
        e.linhas = vec![LinhaCorte {
            pontos: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
            multiplicidade: 1,
        }];
        let ch = gerar_chamadas(&[e], EstiloChamada::Curta);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].tipo, TipoChamada::Vista);
        assert!(
            perto2(ch[0].ancora, [0.5, 0.0]),
            "âncora {:?}",
            ch[0].ancora
        );
    }

    #[test]
    fn topos_da_vista_entram_ordenados_antes_da_ancora() {
        // Três topos dados fora de ordem: a âncora é o do meio na ordem (u, v), que é (2; 1).
        let e = montado(
            1,
            vec![],
            vec![],
            vec![],
            vec![[3.0, 1.0], [1.0, 1.0], [2.0, 1.0]],
        );
        let ch = gerar_chamadas(&[e], EstiloChamada::Curta);
        assert_eq!(ch.len(), 1);
        assert!(
            perto2(ch[0].ancora, [2.0, 1.0]),
            "âncora {:?}",
            ch[0].ancora
        );
    }

    #[test]
    fn vao_de_mais_de_2_5_medianos_quebra_a_sequencia() {
        // Cortes em u = 0,5; 1,5; 2,5; 3,5 e 6,5: vãos 1, 1, 1 e 3, e o mediano é 1. O vão 3 passa de
        // 2,5 vezes e separa uma sequência de 4 barras de outra de 1 (com fator 3,5 não separaria).
        let barras: Vec<Vec<Ponto3>> = [0.5, 1.5, 2.5, 3.5, 6.5]
            .iter()
            .map(|&x| vec![[x, -0.2, 1.0], [x, 0.2, 1.0]])
            .collect();
        let el = cortar(&[conj(3, D, barras)], &vertical(0.5));
        let ch = gerar_chamadas(&el, EstiloChamada::Curta);
        let textos: Vec<&str> = ch.iter().map(|c| c.texto.as_str()).collect();
        assert_eq!(textos, vec!["4N3", "N3"]);
        afirma_ponto(ch[0].ancora, [1.5, 1.0]);
        afirma_ponto(ch[1].ancora, [6.5, 1.0]);
    }

    #[test]
    fn ancora_da_vista_sai_da_linha_do_meio_em_ordem_de_u() {
        // Três linhas visíveis sem corte, inseridas na ordem 5-6, 1-2, 3-4: a do meio em ordem de
        // (u, v) é 3-4. Sem ordenar, a âncora seria a do meio na ordem de inserção (1-2).
        let barras = vec![
            vec![[5.0, 0.2, 1.0], [6.0, 0.2, 1.0]],
            vec![[1.0, 0.2, 1.0], [2.0, 0.2, 1.0]],
            vec![[3.0, 0.2, 1.0], [4.0, 0.2, 1.0]],
        ];
        let el = cortar(&[conj(4, D, barras)], &vertical(0.5));
        let ch = gerar_chamadas(&el, EstiloChamada::Curta);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].tipo, TipoChamada::Vista);
        afirma_ponto(ch[0].ancora, [3.5, 1.0]);
    }

    #[test]
    fn perto_do_texto_empata_pela_grade_de_1_micrometro() {
        // Linha A no topo (v = 1,0) e linha B 0,3 µm acima (v = 1,0000003). Pela grade as duas
        // empatam na borda de cima; a âncora sai do ponto de A (u = 0,75, o meio da linha do meio), e
        // a ponta vai para cima dela. Com comparação exata, só B seria «perto».
        let barras = vec![
            vec![[0.5, 0.2, 1.0], [1.0, 0.2, 1.0]],
            vec![[1.2, 0.2, 1.0000003], [2.0, 0.2, 1.0000003]],
        ];
        let el = cortar(&[conj(5, D, barras)], &vertical(0.5));
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].texto, "2N5");
        afirma_ponto(ch[0].ponta, [0.75, 1.2500003]);
        afirma_ponto(ch[0].ancora, [0.75, 1.0]);
    }

    #[test]
    fn fileira_so_muda_com_a_folga_entre_textos() {
        // Duas cortadas na borda de cima da mesma peça, textos de 0,175 m. A segunda começa 0,0125 m
        // depois do fim da primeira, menos que a folga de uma altura (0,125 m): vai para a fileira 1.
        let cena = [
            conj(2, D, vec![vec![[1.0, -0.2, 1.0], [1.0, 0.2, 1.0]]]),
            conj(2, D, vec![vec![[1.1875, -0.2, 1.0], [1.1875, 0.2, 1.0]]]),
        ];
        let el = cortar(&cena, &vertical(0.5));
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].lado, Lado::Cima);
        assert_eq!(ch[0].fileira, 0);
        assert_eq!(ch[1].fileira, 1);
    }

    #[test]
    fn peca_sai_na_ordem_do_menor_indice_do_grupo() {
        // Conjuntos 0 e 2 são vizinhos (vão 0,1 m) e o 1 fica a 5 m: duas peças, a de {0, 2} primeiro.
        let cena = [
            conj(6, D, vec![vec![[0.0, 0.2, 1.0], [0.1, 0.2, 1.0]]]),
            conj(6, D, vec![vec![[5.0, 0.2, 1.0], [5.1, 0.2, 1.0]]]),
            conj(6, D, vec![vec![[0.2, 0.2, 1.0], [0.3, 0.2, 1.0]]]),
        ];
        let el = cortar(&cena, &vertical(0.5));
        let grupos = pecas(&el, 1.0);
        assert_eq!(grupos.len(), 2);
        assert_eq!(grupos[0].1, vec![0, 2]);
        assert_eq!(grupos[1].1, vec![1]);
    }

    #[test]
    fn pecas_separadas_so_na_altura_nao_se_ligam() {
        // Mesmo u; as cotas diferem em 2 m, mais que o vão de 1 m. Sem olhar a altura, uma peça só.
        let cena = [
            conj(7, D, vec![vec![[0.0, 0.2, 1.0], [0.1, 0.2, 1.0]]]),
            conj(7, D, vec![vec![[0.0, 0.2, 3.0], [0.1, 0.2, 3.0]]]),
        ];
        let el = cortar(&cena, &vertical(0.5));
        let grupos = pecas(&el, 1.0);
        assert_eq!(grupos.len(), 2);
        assert_eq!(grupos[0].1, vec![0]);
        assert_eq!(grupos[1].1, vec![1]);
    }

    #[test]
    fn c19_tolerancia_de_01_mm_junta_e_separa() {
        let barras = vec![
            vec![[1.0, 0.1, 0.0], [1.0, 0.1, 2.0]],
            vec![[1.00005, 0.3, 0.0], [1.00005, 0.3, 2.0]],
            vec![[1.0003, 0.4, 0.0], [1.0003, 0.4, 2.0]],
        ];
        let e = unico(barras, &vertical(0.5)).expect("visível");
        assert_eq!(e.linhas.len(), 2);
        afirma_linha(&e.linhas[0], &[[1.0, 0.0], [1.0, 2.0]], 2);
        afirma_linha(&e.linhas[1], &[[1.0003, 0.0], [1.0003, 2.0]], 1);
    }

    // ----- espaçamento e distância -----

    #[test]
    fn espacamento_nominal_da_tabela() {
        let casos: [(usize, f64, Option<f64>); 10] = [
            (4, 0.35, Some(15.0)),
            (20, 2.7512, Some(15.0)),
            (3, 0.20, Some(10.0)),
            (2, 0.12, Some(15.0)),
            (10, 1.10, Some(12.5)),
            (30, 3.77, Some(13.0)),
            (1, 0.0, None),
            (2, 0.0, None),
            (5, 0.60, Some(15.0)),
            (3, 0.30, Some(15.0)),
        ];
        for (n, d, esperado) in casos {
            let obtido = espacamento_nominal_cm(n, d);
            match (obtido, esperado) {
                (Some(o), Some(e)) => assert!(perto(o, e), "n={n} d={d}: {o} != {e}"),
                (None, None) => {}
                _ => panic!("n={n} d={d}: {obtido:?} != {esperado:?}"),
            }
        }
    }

    #[test]
    fn espacamento_sem_candidato_arredonda_a_uma_casa() {
        // 30 barras em 3,78 m: s = 13,034… cm, teto 13,5 e nenhum múltiplo de 5 ou de 2,5 cabe.
        // Vale s com uma casa (13,0), não 13,034…
        let s = espacamento_nominal_cm(30, 3.78).expect("espaçamento");
        assert!(perto(s, 13.0), "{s}");
    }

    #[test]
    fn espacamento_no_limite_do_teto_cai_no_passo_de_2_5() {
        // D = 5 cm, n = 3: s = 2,5 e o teto D/(n-2) = 5 é exatamente o candidato de 5 cm, que não entra.
        assert!(perto(
            espacamento_nominal_cm(3, 0.05).expect("espaçamento"),
            2.5
        ));
    }

    #[test]
    fn distancia_e_amplitude_mesmo_com_origem_fora_do_meio() {
        // Origem em 0,3; a mais longe é 0,9 (direção +X); projeções 0, 0,6 e -0,3: amplitude 0,9.
        let barras = vec![
            vec![[0.3, 0.0, 0.0], [0.3, 0.0, 1.0]],
            vec![[0.9, 0.0, 0.0], [0.9, 0.0, 1.0]],
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        ];
        assert!(perto(distancia_distribuicao(&barras), 0.9));
    }

    #[test]
    fn distancia_entre_duas_barras_e_a_amplitude() {
        let barras = vec![
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            vec![[0.3, 0.0, 0.0], [0.3, 0.0, 1.0]],
        ];
        assert!(perto(distancia_distribuicao(&barras), 0.3));
    }

    #[test]
    fn distancia_distribuicao_de_um_conjunto_simples() {
        let barras = vec![
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            vec![[0.3, 0.0, 0.0], [0.3, 0.0, 1.0]],
            vec![[0.6, 0.0, 0.0], [0.6, 0.0, 1.0]],
        ];
        assert!(perto(distancia_distribuicao(&barras), 0.6));
        assert!(perto(distancia_distribuicao(&barras[..1]), 0.0));
        assert!(perto(distancia_distribuicao(&[]), 0.0));
    }

    // ----- conjuntos_da_lista -----

    fn posicao_com(eixos: Vec<Vec<Ponto3>>, conjuntos: Vec<u32>) -> PosicaoLista {
        PosicaoLista {
            pos: 4,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            quantidade: 5,
            c_unt_cm: 300,
            formato: "00".to_owned(),
            parametros_cm: Vec::new(),
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos,
            conjuntos,
        }
    }

    fn cinco_eixos() -> Vec<Vec<Ponto3>> {
        (0..5)
            .map(|i| {
                let x = f64::from(i) * 0.1;
                vec![[x, 0.0, 0.0], [x, 0.0, 3.0]]
            })
            .collect()
    }

    #[test]
    fn conjuntos_da_lista_respeita_a_divisao() {
        let lista = ListaDeFerros {
            posicoes: vec![posicao_com(cinco_eixos(), vec![2, 3])],
            avisos: Vec::new(),
        };
        let c = conjuntos_da_lista(&lista);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].barras.len(), 2);
        assert_eq!(c[1].barras.len(), 3);
        assert!(perto(c[0].diametro_m, 0.0125));
        assert_eq!(c[0].c_unt_cm, 300);
        assert!(c[0].espacamento_cm.is_some());
    }

    #[test]
    fn conjuntos_vazio_ou_soma_errada_viram_um_conjunto() {
        for divisao in [vec![], vec![2, 2]] {
            let lista = ListaDeFerros {
                posicoes: vec![posicao_com(cinco_eixos(), divisao)],
                avisos: Vec::new(),
            };
            let c = conjuntos_da_lista(&lista);
            assert_eq!(c.len(), 1);
            assert_eq!(c[0].barras.len(), 5);
        }
    }

    #[test]
    fn posicao_sem_eixo_nao_gera_conjunto() {
        let lista = ListaDeFerros {
            posicoes: vec![posicao_com(Vec::new(), vec![])],
            avisos: Vec::new(),
        };
        assert!(conjuntos_da_lista(&lista).is_empty());
    }

    // ----- texto -----

    #[test]
    fn texto_curto_e_completo() {
        assert_eq!(
            texto_chamada(7, 1, EstiloChamada::Curta, D, Some(15.0), 250),
            "N7"
        );
        assert_eq!(
            texto_chamada(7, 5, EstiloChamada::Curta, D, Some(15.0), 250),
            "5N7"
        );
        assert_eq!(
            texto_chamada(3, 3, EstiloChamada::Completa, D, Some(15.0), 100),
            "3 N3 Ø12.5 mm C/15 cm C=100 cm"
        );
        assert_eq!(
            texto_chamada(9, 1, EstiloChamada::Completa, 0.020, None, 150),
            "1 N9 Ø20 mm C=150 cm"
        );
        assert_eq!(
            texto_chamada(20, 2, EstiloChamada::Completa, 0.020, Some(12.5), 300),
            "2 N20 Ø20 mm C/12.5 cm C=300 cm"
        );
        assert_eq!(
            texto_chamada(20, 2, EstiloChamada::Completa, 0.020, Some(0.0), 300),
            "2 N20 Ø20 mm C=300 cm",
            "espaçamento zero não aparece"
        );
        assert_eq!(
            texto_chamada(20, 1, EstiloChamada::Curta, D, None, 300),
            "N20",
            "quantidade 1 é só N"
        );
    }

    #[test]
    fn vista_conta_so_as_barras_sem_corte() {
        // Uma barra cortada e uma inteira no mesmo conjunto: a vista tem 1, o corte tem 1.
        let e = unico(
            vec![
                vec![[2.0, -1.0, 3.0], [2.0, 1.0, 3.0]],
                vec![[1.0, 0.2, 1.0], [4.0, 0.2, 1.0]],
            ],
            &vertical(0.5),
        )
        .expect("visível");
        let ch = gerar_chamadas(std::slice::from_ref(&e), EstiloChamada::Curta);
        assert_eq!(ch.len(), 2);
        let corte = ch
            .iter()
            .find(|c| c.tipo == TipoChamada::Corte)
            .expect("corte");
        let vista = ch
            .iter()
            .find(|c| c.tipo == TipoChamada::Vista)
            .expect("vista");
        assert_eq!(corte.quantidade, 1);
        assert_eq!(vista.quantidade, 1);
        assert_eq!(e.visiveis, 2);
    }

    // ----- chamadas e posição (cenas S1, S2, S3 de casos.py) -----

    fn cena_s1() -> Vec<ConjuntoBarras> {
        let ps: Vec<Vec<Ponto3>> = [0.0, 0.15, 0.30, 1.0, 1.15]
            .iter()
            .map(|&x| vec![[x, -0.5, 1.0], [x, 0.5, 1.0]])
            .collect();
        let ls = cinco_ls(&[0.05, 0.20, 0.35, 0.50, 0.65]);
        vec![
            ConjuntoBarras {
                pos: 3,
                diametro_m: D,
                c_unt_cm: 100,
                espacamento_cm: Some(15.0),
                barras: ps,
            },
            ConjuntoBarras {
                pos: 7,
                diametro_m: D,
                c_unt_cm: 250,
                espacamento_cm: Some(15.0),
                barras: ls,
            },
            ConjuntoBarras {
                pos: 9,
                diametro_m: 0.020,
                c_unt_cm: 150,
                espacamento_cm: None,
                barras: vec![vec![[0.5, 0.1, 0.0], [2.0, 0.1, 0.0]]],
            },
        ]
    }

    fn achar<'a>(ch: &'a [ChamadaCorte], id: &str) -> &'a ChamadaCorte {
        ch.iter().find(|c| c.id == id).expect("chamada")
    }

    #[test]
    fn s1_curta_posicoes_e_lados() {
        let el = cortar(&cena_s1(), &vertical(1.0));
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        assert_eq!(ch.len(), 4);

        // Ordem final: posição, depois âncora u, depois v, depois tipo.
        let posicoes: Vec<u32> = ch.iter().map(|c| c.pos).collect();
        assert_eq!(posicoes, vec![3, 3, 7, 9]);
        let n31 = achar(&ch, "N3_1");
        assert_eq!(n31.texto, "3N3");
        assert_eq!(n31.lado, Lado::Esquerda);
        afirma_ponto(n31.insercao, [-0.5125, 0.9375]);
        afirma_ponto(n31.ponta, [-0.25, 1.0]);
        afirma_ponto(n31.ancora, [0.0, 1.0]);

        let n32 = achar(&ch, "N3_2");
        assert_eq!(n32.texto, "2N3");
        assert_eq!(n32.lado, Lado::Direita);
        afirma_ponto(n32.insercao, [2.25, 0.9375]);
        afirma_ponto(n32.ancora, [1.15, 1.0]);

        let n7 = achar(&ch, "N7_1");
        assert_eq!(n7.texto, "5N7");
        assert_eq!(n7.tipo, TipoChamada::Vista);
        assert_eq!(n7.lado, Lado::Cima);
        assert_eq!(n7.fileira, 0);
        afirma_ponto(n7.insercao, [0.86875, 2.25]);
        afirma_ponto(n7.ancora, [1.0, 2.0]);

        let n9 = achar(&ch, "N9_1");
        assert_eq!(n9.texto, "N9");
        assert_eq!(n9.lado, Lado::Baixo);
        afirma_ponto(n9.insercao, [1.1625, -0.375]);
        afirma_ponto(n9.ponta, [1.25, -0.25]);
    }

    #[test]
    fn s1_completa_textos_e_larguras() {
        let el = cortar(&cena_s1(), &vertical(1.0));
        let mut ch = gerar_chamadas(&el, EstiloChamada::Completa);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        assert_eq!(achar(&ch, "N3_1").texto, "3 N3 Ø12.5 mm C/15 cm C=100 cm");
        assert_eq!(achar(&ch, "N7_1").texto, "5 N7 Ø12.5 mm C/15 cm C=250 cm");
        assert_eq!(achar(&ch, "N9_1").texto, "1 N9 Ø20 mm C=150 cm");
        assert!(perto(achar(&ch, "N3_1").largura, 2.625));
        assert!(perto(achar(&ch, "N9_1").largura, 1.75));
    }

    #[test]
    fn largura_conta_caracteres_e_nao_bytes() {
        let el = cortar(&cena_s1(), &vertical(1.0));
        let mut ch = gerar_chamadas(&el, EstiloChamada::Completa);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        // "Ø" tem 2 bytes em UTF-8 e 1 caractere: a largura usa caracteres.
        let n9 = achar(&ch, "N9_1");
        assert_eq!(n9.texto.chars().count(), 20);
        assert!(n9.texto.len() > 20);
    }

    #[test]
    fn pecas_do_s1_e_vao_exato() {
        let el = cortar(&cena_s1(), &vertical(1.0));
        let p = pecas(&el, 8.0 * 0.125);
        assert_eq!(p.len(), 1);
        assert!(perto(p[0].0[0], 0.0) && perto(p[0].0[1], 2.0));
        assert!(perto(p[0].0[2], 0.0) && perto(p[0].0[3], 2.0));
        assert_eq!(p[0].1, vec![0, 1, 2]);

        // Caixas em u = 0, 1,0 e 2,0001 (altura 1): 0 e 1 ligam (vão exato 1,0); 1 e 2 não (1,0001).
        let c = |pos: u32, x: f64| conj(pos, D, vec![vec![[x, 0.1, 0.0], [x, 0.1, 1.0]]]);
        let el3 = cortar(&[c(1, 0.0), c(2, 1.0), c(3, 2.0001)], &vertical(0.5));
        let p3 = pecas(&el3, 1.0);
        assert_eq!(p3.len(), 2);
        assert_eq!(p3[0].1, vec![0, 1]);
        assert_eq!(p3[1].1, vec![2]);
    }

    #[test]
    fn fileiras_da_cena_s2() {
        let mut cena: Vec<ConjuntoBarras> = (0..4)
            .map(|i| {
                let x = f64::from(i) * 0.2;
                conj(10 + i, D, vec![vec![[x, -0.5, 3.0], [x, 0.5, 3.0]]])
            })
            .collect();
        cena.push(conj(
            20,
            D,
            vec![
                vec![[0.0, 0.1, 0.0], [0.0, 0.1, 3.0]],
                vec![[0.6, 0.1, 0.0], [0.6, 0.1, 3.0]],
            ],
        ));
        let el = cortar(&cena, &vertical(0.5));
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        assert_eq!(achar(&ch, "N10_1").fileira, 0);
        assert_eq!(achar(&ch, "N11_1").fileira, 2);
        assert_eq!(achar(&ch, "N12_1").fileira, 0);
        assert_eq!(achar(&ch, "N13_1").fileira, 1);
        let n20 = achar(&ch, "N20_1");
        assert_eq!(n20.texto, "2N20");
        assert_eq!(n20.lado, Lado::Cima);
        assert_eq!(n20.fileira, 1);
        afirma_ponto(achar(&ch, "N10_1").insercao, [-0.13125, 3.25]);
        afirma_ponto(achar(&ch, "N11_1").insercao, [0.06875, 3.7]);
        afirma_ponto(achar(&ch, "N12_1").insercao, [0.26875, 3.25]);
        afirma_ponto(achar(&ch, "N13_1").insercao, [0.46875, 3.475]);
        afirma_ponto(n20.insercao, [-0.175, 3.475]);
    }

    #[test]
    fn laterais_da_cena_s3() {
        let mut cena: Vec<ConjuntoBarras> = (0..3)
            .map(|i| {
                let x = 0.05 * f64::from(i);
                let barras = [1.0, 1.15, 1.30, 1.45, 1.60]
                    .iter()
                    .map(|&z| vec![[x, -0.5, z], [x, 0.5, z]])
                    .collect();
                conj(30 + i as u32, D, barras)
            })
            .collect();
        cena.push(conj(
            40,
            D,
            vec![
                vec![[0.0, 0.1, 0.0], [3.0, 0.1, 0.0]],
                vec![[0.0, 0.1, 3.0], [3.0, 0.1, 3.0]],
            ],
        ));
        let el = cortar(&cena, &vertical(0.5));
        let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        let n30 = achar(&ch, "N30_1");
        assert_eq!(n30.texto, "5N30");
        assert_eq!(n30.lado, Lado::Esquerda);
        afirma_ponto(n30.insercao, [-0.6, 1.1375]);
        afirma_ponto(n30.ponta, [-0.25, 1.2]);
        afirma_ponto(n30.ancora, [0.0, 1.15]);
        afirma_ponto(achar(&ch, "N31_1").insercao, [-0.6, 1.3375]);
        afirma_ponto(achar(&ch, "N31_1").ancora, [0.05, 1.45]);
        afirma_ponto(achar(&ch, "N32_1").insercao, [-0.6, 1.5375]);
        afirma_ponto(achar(&ch, "N32_1").ancora, [0.1, 1.6]);
        let n40 = achar(&ch, "N40_1");
        assert_eq!(n40.texto, "2N40");
        assert_eq!(n40.lado, Lado::Cima);
        afirma_ponto(n40.insercao, [-0.175, 3.25]);
    }

    // ----- degenerados -----

    #[test]
    fn degenerados_nao_entram_em_panico() {
        let plano = vertical(0.5);
        assert!(cortar(&[], &plano).is_empty());
        assert!(
            unico(vec![vec![[1.0, 0.1, 1.0]]], &plano).is_none(),
            "barra de 1 ponto"
        );
        assert!(
            unico(vec![vec![[f64::NAN, 0.1, 1.0], [1.0, 0.1, 1.0]]], &plano).is_none(),
            "NaN"
        );
        assert!(gerar_chamadas(&[], EstiloChamada::Curta).is_empty());
        assert!(pecas(&[], 1.0).is_empty());
        let mut vazio: Vec<ChamadaCorte> = Vec::new();
        assert!(posicionar_chamadas(&mut vazio, &[], 0.125).is_ok());
    }

    #[test]
    fn altura_de_texto_invalida_e_erro() {
        let mut vazio: Vec<ChamadaCorte> = Vec::new();
        for h in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                posicionar_chamadas(&mut vazio, &[], h),
                Err(ErroCorte::AlturaTextoInvalida),
                "h = {h}"
            );
        }
    }

    #[test]
    fn vista_unica_recebe_id_n_k_e_vai_para_a_fileira_zero() {
        let e = so_barra(vec![[1.0, 0.1, 0.0], [1.0, 0.1, 1.0]], 0.5);
        let mut ch = gerar_chamadas(std::slice::from_ref(&e), EstiloChamada::Curta);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].id, "N1_1");
        posicionar_chamadas(&mut ch, std::slice::from_ref(&e), 0.125).expect("altura");
        assert_eq!(ch[0].fileira, 0);
    }
}

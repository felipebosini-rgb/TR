//! Encosto de barra num contorno (Parte 3A1 do módulo de armaduras).
//!
//! A forma de concreto no corte é um contorno fechado. A barra encosta por dentro, com o
//! cobrimento (distância da face do concreto à face da barra): o eixo anda sobre o contorno
//! deslocado para dentro de `e = cobrimento + Ø/2`. O encosto devolve a [`Receita`] (cotas
//! externas e desvios, com sinal) e a pose: `G`, origem do plano do formato, e a direção do 1º
//! lado. O motor de formatos (`aco_catalogo::formato`) transforma a receita em eixo com arcos.
//!
//! Tudo em centímetros, no plano 2D do contorno. O algoritmo segue o protótipo do diretor
//! (`prototipo/encosto.py`) linha a linha; onde o protótipo tem um número de tolerância, usa-se a
//! constante de [`civil_base::tol`]. Também aqui ficam a distribuição de barras ([`distribuir`])
//! e a folga do eixo ao contorno ([`folga_minima_cm`]), que só avisa.

use std::f64::consts::PI;
use std::fmt;

use aco_catalogo::formato::{self, EixoPlano, ErroFormato, Gancho, Receita};
use civil_base::tol;
use civil_base::{Ponto2, Vetor2};

/// Teto de barras de um conjunto modelado (distribuição e registro). Protege a alocação dos eixos
/// e da composição: um espaçamento minúsculo ou uma quantidade absurda vira `ValorInvalido`.
pub const MAX_BARRAS_CONJUNTO: u32 = 10_000;

/// Erros do encosto, da distribuição e da folga.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroEncosto {
    /// Contorno com menos de 3 vértices depois de limpar, área não maior que `tol::AREA` ou
    /// coordenada não finita.
    ContornoInvalido,
    /// `primeiro` fora do contorno, `n_lados` fora de `1..=m`, ou cota de fim numa barra de um
    /// lado só.
    LadosInvalidos,
    /// Cruzamento indefinido (`|d × f|` menor que `tol::HV`) ou dois lados seguidos alinhados
    /// (`|θ|` não maior que `tol::ANGULO`).
    LadosParalelos,
    /// Valor fora da faixa: cobrimento, diâmetro, raio ou espaçamento; cota digitada não finita;
    /// quantidade zero; gancho com ângulo não positivo; ou comprimento da peça não finito.
    ValorInvalido,
    /// Alguma cota calculada não passa de `tol::COMPRIMENTO`, ou a peça não comporta a barra. Um lado
    /// calculado da geometria (1º lado com ponta no cobrimento, lado do meio, último com ponta no
    /// cobrimento) é testado pela projeção com sinal, antes da sobra das dobras (regra D2).
    NaoCabe,
    /// Erro do motor de formatos ao montar o eixo.
    Formato(ErroFormato),
}

impl fmt::Display for ErroEncosto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ContornoInvalido => {
                f.write_str("contorno inválido: precisa de 3 vértices, área e coordenadas finitas")
            }
            Self::LadosInvalidos => f.write_str(
                "lados inválidos: índice ou quantidade fora do contorno, ou cota de fim em barra de um lado só",
            ),
            Self::LadosParalelos => {
                f.write_str("lados paralelos ou alinhados: cruzamento ou canto indefinido")
            }
            Self::ValorInvalido => f.write_str(
                "valor inválido: cobrimento, diâmetro, raio, espaçamento, cota, quantidade ou gancho fora da faixa",
            ),
            Self::NaoCabe => {
                f.write_str("a barra não cabe: alguma cota ficou não positiva ou a peça não comporta a barra")
            }
            Self::Formato(e) => write!(f, "motor de formatos: {e}"),
        }
    }
}

impl std::error::Error for ErroEncosto {}

/// Ponta livre do lado: termina a um cobrimento do lado vizinho, ou numa cota externa digitada.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ponta {
    /// A ponta fica a um cobrimento da reta do lado vizinho.
    Cobrimento,
    /// Cota externa digitada, em centímetros, contada a partir do canto.
    Cota(f64),
}

/// Pedido de encosto: qual trecho do contorno a barra acompanha e com que cobrimento e pinos.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedidoEncosto {
    /// Índice, no contorno limpo, da aresta do 1º lado (vai de `V[primeiro]` a `V[primeiro + 1]`).
    pub primeiro: usize,
    /// Número de arestas seguidas, de 1 a `m`.
    pub n_lados: usize,
    /// `false`: sentido dos vértices. `true`: sentido contrário.
    pub inverter: bool,
    /// Cobrimento, em centímetros (distância da face do concreto à face da barra).
    pub cobrimento_cm: f64,
    /// Diâmetro da barra, em centímetros.
    pub diametro_cm: f64,
    /// Raio do eixo na dobra, em centímetros (pino/2 + Ø/2).
    pub raio_eixo_cm: f64,
    /// Ponta do início do 1º lado.
    pub ponta_inicio: Ponta,
    /// Ponta do fim do último lado (tem de ser `Ponta::Cobrimento` numa barra de um lado só).
    pub ponta_fim: Ponta,
    /// Gancho no início. O `desvio_rad` é o ângulo, positivo; o encosto põe o sinal.
    pub gancho_inicio: Option<Gancho>,
    /// Gancho no fim. O `desvio_rad` é o ângulo, positivo; o encosto põe o sinal.
    pub gancho_fim: Option<Gancho>,
}

/// Resultado do encosto: receita para o motor de formatos e a pose no contorno.
#[derive(Debug, Clone)]
pub struct Encosto {
    /// Cotas externas, desvios dos cantos e ganchos, com sinal (`σ · ângulo` nos ganchos).
    pub receita: Receita,
    /// Ponto `G`, origem do plano do formato, nas coordenadas do contorno (cm).
    pub origem: Ponto2,
    /// Direção unitária do 1º lado.
    pub direcao: Vetor2,
    /// `true` quando o lado de dentro do contorno fica à esquerda do caminho (`σ = +1`).
    pub dentro_a_esquerda: bool,
}

impl Encosto {
    /// Eixo com arcos, pelo motor de formatos.
    ///
    /// # Errors
    /// `Formato` quando o motor recusa a receita (ex.: trecho reto negativo).
    pub fn eixo(&self, raio_eixo_cm: f64, diametro_cm: f64) -> Result<EixoPlano, ErroEncosto> {
        formato::eixo_plano(&self.receita, raio_eixo_cm, diametro_cm).map_err(ErroEncosto::Formato)
    }

    /// Polilinha do eixo nas coordenadas do contorno: `G + x·direção + y·esquerda(direção)`,
    /// com `(x, y)` de `EixoPlano::polilinha(passo_rad)`. `esquerda(d) = (−d.y, d.x)`.
    ///
    /// # Errors
    /// `Formato` se o eixo não monta ou se `passo_rad` não é finito e positivo.
    pub fn polilinha_cm(
        &self,
        raio_eixo_cm: f64,
        diametro_cm: f64,
        passo_rad: f64,
    ) -> Result<Vec<Ponto2>, ErroEncosto> {
        let eixo = self.eixo(raio_eixo_cm, diametro_cm)?;
        let pontos = eixo.polilinha(passo_rad).map_err(ErroEncosto::Formato)?;
        let d = self.direcao;
        Ok(pontos
            .into_iter()
            .map(|p| self.origem + Vetor2::novo(p.x * d.x - p.y * d.y, p.x * d.y + p.y * d.x))
            .collect())
    }
}

/// Tira pontos seguidos iguais (distância até `tol::COMPRIMENTO`) e o ponto final repetido.
/// Devolve os vértices e `true` se o contorno é anti-horário (área com sinal positiva).
///
/// # Errors
/// `ContornoInvalido` com menos de 3 vértices depois de limpar, área não maior que `tol::AREA`
/// ou coordenada não finita.
pub fn limpar_contorno(contorno_cm: &[Ponto2]) -> Result<(Vec<Ponto2>, bool), ErroEncosto> {
    if !contorno_cm.iter().all(|p| p.e_finito()) {
        return Err(ErroEncosto::ContornoInvalido);
    }
    let mut vertices: Vec<Ponto2> = Vec::with_capacity(contorno_cm.len());
    for p in contorno_cm {
        if vertices.last().is_none_or(|ultimo| !p.coincide(*ultimo)) {
            vertices.push(*p);
        }
    }
    let fecha_sobre_si = match (vertices.first(), vertices.last()) {
        (Some(primeiro), Some(ultimo)) => vertices.len() > 1 && primeiro.coincide(*ultimo),
        _ => false,
    };
    if fecha_sobre_si {
        vertices.pop();
    }
    if vertices.len() < 3 {
        return Err(ErroEncosto::ContornoInvalido);
    }
    // Área com sinal em coordenadas relativas ao 1º vértice (revisão M1): em UTM, o produto em
    // coordenadas absolutas perde a precisão. Só a área depende disso; os vértices não mudam.
    let origem = *vertices.first().ok_or(ErroEncosto::ContornoInvalido)?;
    let relativos: Vec<Vetor2> = vertices.iter().map(|p| *p - origem).collect();
    let area2: f64 = relativos
        .iter()
        .zip(relativos.iter().cycle().skip(1))
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum();
    let area = 0.5 * area2;
    if !area.is_finite() || area.abs() <= tol::AREA {
        return Err(ErroEncosto::ContornoInvalido);
    }
    Ok((vertices, area2 > 0.0))
}

/// Um lado do caminho: ponto inicial no sentido do caminho, direção unitária e normal para dentro.
#[derive(Debug, Clone, Copy)]
struct Lado {
    a: Ponto2,
    d: Vetor2,
    normal: Vetor2,
}

/// Reta do eixo de um lado: passa por `p`, na direção `d`.
#[derive(Debug, Clone, Copy)]
struct Reta {
    p: Ponto2,
    d: Vetor2,
}

/// Caminho de lados no contorno limpo, com o sentido de dentro (`sigma`).
#[derive(Debug, Clone, Copy)]
struct Caminho<'a> {
    q: &'a [Ponto2],
    sigma: f64,
    inverter: bool,
    primeiro: usize,
}

impl Caminho<'_> {
    /// `k`-ésimo lado do caminho (`k` pode ser −1 ou `n_lados`: os vizinhos).
    fn aresta(&self, k: i64) -> Result<Lado, ErroEncosto> {
        if self.q.is_empty() {
            return Err(ErroEncosto::ContornoInvalido);
        }
        let m = self.q.len() as i64;
        let base = self.primeiro as i64;
        let (ia, ib) = if self.inverter {
            let i = (base - k).rem_euclid(m);
            ((i + 1).rem_euclid(m), i)
        } else {
            let i = (base + k).rem_euclid(m);
            (i, (i + 1).rem_euclid(m))
        };
        let a = *self
            .q
            .get(ia as usize)
            .ok_or(ErroEncosto::ContornoInvalido)?;
        let b = *self
            .q
            .get(ib as usize)
            .ok_or(ErroEncosto::ContornoInvalido)?;
        let d = (b - a)
            .unitario()
            .map_err(|_| ErroEncosto::ContornoInvalido)?;
        Ok(Lado {
            a,
            d,
            normal: Vetor2::novo(self.sigma * -d.y, self.sigma * d.x),
        })
    }

    /// Ponta no cobrimento: cruzamento da reta do eixo `reta` com a reta do vizinho `k`,
    /// deslocada `cobrimento` para dentro.
    fn ponta_cobrimento(&self, k: i64, reta: Reta, cobrimento: f64) -> Result<Ponto2, ErroEncosto> {
        let viz = self.aresta(k)?;
        cruzar(
            reta.p,
            reta.d,
            viz.a + escalar(viz.normal, cobrimento),
            viz.d,
        )
    }
}

fn escalar(v: Vetor2, k: f64) -> Vetor2 {
    Vetor2::novo(v.x * k, v.y * k)
}

/// Ponto de `p + t·d` que está na reta `q + s·f`.
fn cruzar(p: Ponto2, d: Vetor2, q: Ponto2, f: Vetor2) -> Result<Ponto2, ErroEncosto> {
    let den = d.vetorial(f);
    if den.abs() < tol::HV {
        return Err(ErroEncosto::LadosParalelos);
    }
    let t = (q - p).vetorial(f) / den;
    Ok(p + escalar(d, t))
}

/// Sinal do desvio para dentro: `σ = +1` se (anti-horário e não inverter) ou (horário e inverter).
fn sentido_de_dentro(ccw: bool, inverter: bool) -> f64 {
    if ccw != inverter { 1.0 } else { -1.0 }
}

fn ponta_valida(ponta: Ponta) -> bool {
    match ponta {
        Ponta::Cobrimento => true,
        Ponta::Cota(c) => c.is_finite(),
    }
}

fn gancho_valido(gancho: Option<Gancho>) -> bool {
    gancho.is_none_or(|g| g.desvio_rad.is_finite() && g.desvio_rad > 0.0)
}

fn valores_validos(pedido: &PedidoEncosto) -> bool {
    let cob = pedido.cobrimento_cm;
    let diam = pedido.diametro_cm;
    let raio = pedido.raio_eixo_cm;
    cob.is_finite()
        && cob >= 0.0
        && diam.is_finite()
        && diam > 0.0
        && raio.is_finite()
        && raio > 0.0
        && ponta_valida(pedido.ponta_inicio)
        && ponta_valida(pedido.ponta_fim)
        && gancho_valido(pedido.gancho_inicio)
        && gancho_valido(pedido.gancho_fim)
}

/// Encosto da barra no contorno (protótipo `encostar`). Valida também montando o eixo pelo motor
/// de formatos; um erro do motor vira `Formato`.
///
/// # Errors
/// `ContornoInvalido`, `LadosInvalidos`, `ValorInvalido`, `LadosParalelos`, `NaoCabe` e
/// `Formato`, conforme a regra que falhar primeiro.
pub fn encostar(contorno_cm: &[Ponto2], pedido: &PedidoEncosto) -> Result<Encosto, ErroEncosto> {
    let (q, ccw) = limpar_contorno(contorno_cm)?;
    let n = pedido.n_lados;
    if pedido.primeiro >= q.len() || n == 0 || n > q.len() {
        return Err(ErroEncosto::LadosInvalidos);
    }
    if n == 1 && matches!(pedido.ponta_fim, Ponta::Cota(_)) {
        return Err(ErroEncosto::LadosInvalidos);
    }
    if !valores_validos(pedido) {
        return Err(ErroEncosto::ValorInvalido);
    }
    let cob = pedido.cobrimento_cm;
    let diam = pedido.diametro_cm;
    let raio = pedido.raio_eixo_cm;
    let sigma = sentido_de_dentro(ccw, pedido.inverter);
    let caminho = Caminho {
        q: &q,
        sigma,
        inverter: pedido.inverter,
        primeiro: pedido.primeiro,
    };

    let lados = (0..n)
        .map(|k| caminho.aresta(k as i64))
        .collect::<Result<Vec<Lado>, ErroEncosto>>()?;
    let e = cob + diam / 2.0;
    let eixo: Vec<Reta> = lados
        .iter()
        .map(|l| Reta {
            p: l.a + escalar(l.normal, e),
            d: l.d,
        })
        .collect();
    let cruzamentos = eixo
        .iter()
        .zip(eixo.iter().skip(1))
        .map(|(r0, r1)| cruzar(r0.p, r0.d, r1.p, r1.d))
        .collect::<Result<Vec<Ponto2>, ErroEncosto>>()?;
    let desvios = lados
        .iter()
        .zip(lados.iter().skip(1))
        .map(|(l0, l1)| {
            let t = f64::atan2(l0.d.vetorial(l1.d), l0.d.escalar(l1.d));
            if t.abs() <= tol::ANGULO {
                Err(ErroEncosto::LadosParalelos)
            } else {
                Ok(t)
            }
        })
        .collect::<Result<Vec<f64>, ErroEncosto>>()?;

    // Cota externa de um lado menos o trecho da reta do eixo até o vértice, por canto.
    let sobra = |t: f64| formato::ajuste_cota_cm(t, raio, diam) - raio * (0.5 * t.abs()).tan();

    let r0 = *eixo.first().ok_or(ErroEncosto::LadosInvalidos)?;
    let ru = *eixo.last().ok_or(ErroEncosto::LadosInvalidos)?;
    let (origem, cotas) = if n == 1 {
        let g = caminho.ponta_cobrimento(-1, r0, cob)?;
        let cota = match pedido.ponta_inicio {
            Ponta::Cobrimento => (caminho.ponta_cobrimento(1, r0, cob)? - g).escalar(r0.d),
            Ponta::Cota(c) => c,
        };
        (g, vec![cota])
    } else {
        let a0 = *cruzamentos.first().ok_or(ErroEncosto::LadosInvalidos)?;
        let dv0 = *desvios.first().ok_or(ErroEncosto::LadosInvalidos)?;
        let (g, c0) = match pedido.ponta_inicio {
            Ponta::Cobrimento => {
                let g = caminho.ponta_cobrimento(-1, r0, cob)?;
                // Revisão M-N1 (rodada 3): a projeção com sinal vem ANTES da sobra. Se ela não passa
                // de tol::COMPRIMENTO, o lado não cabe: NaoCabe, e não uma cota positiva que o motor recusa.
                let pr = (a0 - g).escalar(r0.d);
                if pr <= tol::COMPRIMENTO {
                    return Err(ErroEncosto::NaoCabe);
                }
                (g, pr + sobra(dv0))
            }
            Ponta::Cota(c) => (a0 + escalar(r0.d, sobra(dv0) - c), c),
        };
        let mut cotas = vec![c0];
        // Lado do meio: projeção COM sinal de `A_j − A_{j−1}` sobre a direção do lado (revisão I1).
        // Com `|·|`, um lado que não cabe (retas do eixo que se cruzam ao contrário) sairia positivo.
        // Revisão M-N1 (rodada 3): a projeção é testada antes de somar as sobras; não passa → NaoCabe.
        let meio = cruzamentos
            .iter()
            .zip(cruzamentos.iter().skip(1))
            .zip(desvios.iter().zip(desvios.iter().skip(1)))
            .zip(lados.iter().skip(1))
            .map(|(((a_ant, a_prox), (t_ant, t_prox)), lado_meio)| {
                let pr = (*a_prox - *a_ant).escalar(lado_meio.d);
                if pr <= tol::COMPRIMENTO {
                    return Err(ErroEncosto::NaoCabe);
                }
                Ok(pr + sobra(*t_ant) + sobra(*t_prox))
            })
            .collect::<Result<Vec<f64>, ErroEncosto>>()?;
        cotas.extend(meio);
        let a_ultimo = *cruzamentos.last().ok_or(ErroEncosto::LadosInvalidos)?;
        let dv_ultimo = *desvios.last().ok_or(ErroEncosto::LadosInvalidos)?;
        let cu = match pedido.ponta_fim {
            Ponta::Cobrimento => {
                let fim = caminho.ponta_cobrimento(n as i64, ru, cob)?;
                // Revisão M-N1 (rodada 3): projeção com sinal antes da sobra, como no 1º lado.
                let pr = (fim - a_ultimo).escalar(ru.d);
                if pr <= tol::COMPRIMENTO {
                    return Err(ErroEncosto::NaoCabe);
                }
                pr + sobra(dv_ultimo)
            }
            Ponta::Cota(c) => c,
        };
        cotas.push(cu);
        (g, cotas)
    };

    if cotas
        .iter()
        .any(|c| !c.is_finite() || *c <= tol::COMPRIMENTO)
    {
        return Err(ErroEncosto::NaoCabe);
    }
    let receita = Receita {
        cotas_cm: cotas,
        desvios_rad: desvios,
        gancho_inicio: pedido.gancho_inicio.map(|g| Gancho {
            desvio_rad: sigma * g.desvio_rad,
            ponta_cm: g.ponta_cm,
        }),
        gancho_fim: pedido.gancho_fim.map(|g| Gancho {
            desvio_rad: sigma * g.desvio_rad,
            ponta_cm: g.ponta_cm,
        }),
    };
    formato::eixo_plano(&receita, raio, diam).map_err(ErroEncosto::Formato)?;
    Ok(Encosto {
        receita,
        origem,
        direcao: r0.d,
        dentro_a_esquerda: sigma > 0.0,
    })
}

/// Ângulo, em radianos, do canto `b` entre o lado `a→b` e o lado `b→c`: `atan2(cruz, escalar)`.
/// Positivo quando a linha vira à esquerda.
fn angulo_do_canto(a: Ponto2, b: Ponto2, c: Ponto2) -> f64 {
    let u = b - a;
    let v = c - b;
    f64::atan2(u.vetorial(v), u.escalar(v))
}

/// `true` se os lados `a→b` e `b→c` estão sobre a mesma reta: `sen θ` nulo por `tol::ANGULO`, ou a ponta
/// do lado mais curto a até `tol::COMPRIMENTO` (a régua do ponto repetido, em cm) da reta do outro.
///
/// A régua de distância existe por causa das coordenadas UTM: ali um vértice posto em cima de uma reta
/// inclinada cai a até ~1e-7 cm dela, o que em lado de poucos metros passa de 1e-9 rad. Só pelo ângulo, a
/// barra reta sairia com dois lados e outro N. Se os lados seguem ou voltam, quem diz é o escalar.
fn sobre_a_mesma_reta(a: Ponto2, b: Ponto2, c: Ponto2) -> bool {
    let u = b - a;
    let v = c - b;
    let t = angulo_do_canto(a, b, c).abs();
    let afastamento = u.vetorial(v).abs() / u.comprimento().max(v.comprimento());
    t.min(PI - t) <= tol::ANGULO || tol::nulo_comprimento(afastamento)
}

/// Limpeza da linha do eixo (protótipo `limpar`): tira ponto a até `tol::COMPRIMENTO` do último
/// guardado e, depois, vértice alinhado com o último guardado ([`sobre_a_mesma_reta`], com a linha
/// seguindo em frente). A volta de 180° fica: quem a recusa é [`desvios_da_linha`]. Pode sobrar menos
/// de 2 pontos: quem recusa é [`pela_linha`].
fn limpar_linha(linha_cm: &[Ponto2]) -> Vec<Ponto2> {
    let mut q: Vec<Ponto2> = Vec::with_capacity(linha_cm.len());
    for p in linha_cm {
        if q.last().is_none_or(|ultimo| !p.coincide(*ultimo)) {
            q.push(*p);
        }
    }
    let mut r: Vec<Ponto2> = Vec::with_capacity(q.len());
    for (i, atual) in q.iter().enumerate() {
        let alinhado = match (r.last(), q.get(i + 1)) {
            (Some(anterior), Some(proximo)) => {
                (*atual - *anterior).escalar(*proximo - *atual) > 0.0
                    && sobre_a_mesma_reta(*anterior, *atual, *proximo)
            }
            _ => false,
        };
        if !alinhado {
            r.push(*atual);
        }
    }
    r
}

/// Desvios com sinal dos cantos da linha já limpa. Depois da limpeza, canto com os dois lados sobre a
/// mesma reta é volta de 180°.
///
/// # Errors
/// `LadosInvalidos` com volta de 180° num canto.
fn desvios_da_linha(r: &[Ponto2]) -> Result<Vec<f64>, ErroEncosto> {
    r.iter()
        .zip(r.iter().skip(1))
        .zip(r.iter().skip(2))
        .map(|((a, b), c)| {
            if sobre_a_mesma_reta(*a, *b, *c) {
                Err(ErroEncosto::LadosInvalidos)
            } else {
                Ok(angulo_do_canto(*a, *b, *c))
            }
        })
        .collect()
}

/// Barra pela linha do eixo (Parte 8A): a polilinha aberta é o EIXO da barra, com cantos vivos (o
/// motor de formatos arredonda as dobras). O protótipo é `prototipo/linha.py`.
///
/// Cota externa de cada lado = distância entre os vértices limpos mais, por canto das pontas do lado,
/// `ajuste_cota_cm(θ, r, Ø) − r·tan(|θ|/2)`. Os desvios saem com sinal (positivo = vira à esquerda).
/// `origem` é o 1º ponto e `direcao` o unitário do 1º lado; `dentro_a_esquerda` vale para o 1º desvio
/// (reta: `true`). Um lado curto demais para as dobras não é recusado aqui: o motor devolve
/// `TrechoCurto` ao montar o eixo ([`Encosto::eixo`]).
///
/// # Errors
/// `ValorInvalido` para coordenada, raio ou diâmetro não finito ou não positivo; `LadosInvalidos`
/// para volta de 180° ou menos de 2 pontos distintos.
pub fn pela_linha(
    linha_cm: &[Ponto2],
    raio_eixo_cm: f64,
    diametro_cm: f64,
) -> Result<Encosto, ErroEncosto> {
    if !linha_cm.iter().all(|p| p.e_finito())
        || !raio_eixo_cm.is_finite()
        || raio_eixo_cm <= 0.0
        || !diametro_cm.is_finite()
        || diametro_cm <= 0.0
    {
        return Err(ErroEncosto::ValorInvalido);
    }
    let r = limpar_linha(linha_cm);
    let desvios = desvios_da_linha(&r)?;
    let sobra = |t: f64| {
        formato::ajuste_cota_cm(t, raio_eixo_cm, diametro_cm) - raio_eixo_cm * (0.5 * t.abs()).tan()
    };
    let cotas: Vec<f64> = r
        .iter()
        .zip(r.iter().skip(1))
        .enumerate()
        .map(|(i, (a, b))| {
            let anterior = i.checked_sub(1).and_then(|j| desvios.get(j));
            let proximo = desvios.get(i);
            a.distancia(*b)
                + anterior
                    .into_iter()
                    .chain(proximo)
                    .map(|t| sobra(*t))
                    .sum::<f64>()
        })
        .collect();
    let (Some(a), Some(b)) = (r.first(), r.get(1)) else {
        return Err(ErroEncosto::LadosInvalidos);
    };
    let direcao = (*b - *a)
        .unitario()
        .map_err(|_| ErroEncosto::LadosInvalidos)?;
    let origem = *a;
    let dentro_a_esquerda = desvios.first().is_none_or(|d| *d > 0.0);
    Ok(Encosto {
        receita: Receita {
            cotas_cm: cotas,
            desvios_rad: desvios,
            gancho_inicio: None,
            gancho_fim: None,
        },
        origem,
        direcao,
        dentro_a_esquerda,
    })
}

/// Forma do clique para escolher os lados (`escolher_lados`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatoClique {
    /// Um lado, começando na ponta mais perto do clique.
    Reta,
    /// Dois lados em L: o lado do clique e o vizinho do canto mais perto.
    L,
    /// Três lados em U: o lado do clique é o do meio.
    U,
    /// Estribo: todos os lados, começando no vértice mais perto do clique.
    Estribo,
}

/// Distância de `c` ao segmento `ab`, com a projeção limitada às pontas.
fn dist_ponto_segmento(c: Ponto2, a: Ponto2, b: Ponto2) -> f64 {
    let ab = b - a;
    let l2 = ab.escalar(ab);
    let t = if l2 <= 0.0 {
        0.0
    } else {
        ((c - a).escalar(ab) / l2).clamp(0.0, 1.0)
    };
    (a + escalar(ab, t)).distancia(c)
}

/// Do clique ao pedido (protótipo `escolher_lados`). Devolve `(primeiro, n_lados, inverter)`.
///
/// O lado de referência é o de menor distância ao clique, na grade de `tol::QUANTUM_ORDEM_CORTE`,
/// com empate para o menor índice. Reta: começa na ponta mais perto do clique. L: o 1º lado
/// anda para o canto mais perto do clique. U: o lado de referência é o do meio. Estribo: começa
/// no vértice mais perto do clique, no sentido dos vértices.
///
/// # Errors
/// `ContornoInvalido` pelo contorno; `ValorInvalido` se o clique não for finito.
pub fn escolher_lados(
    contorno_cm: &[Ponto2],
    clique: Ponto2,
    formato: FormatoClique,
) -> Result<(usize, usize, bool), ErroEncosto> {
    let (q, _) = limpar_contorno(contorno_cm)?;
    if !clique.e_finito() {
        return Err(ErroEncosto::ValorInvalido);
    }
    let m = q.len();
    let grade = |d: f64| (d / tol::QUANTUM_ORDEM_CORTE).round() as i64;
    let arestas: Vec<(Ponto2, Ponto2)> = q
        .iter()
        .copied()
        .zip(q.iter().copied().cycle().skip(1))
        .collect();
    let (_, i) = arestas
        .iter()
        .enumerate()
        .map(|(i, (a, b))| (grade(dist_ponto_segmento(clique, *a, *b)), i))
        .min()
        .ok_or(ErroEncosto::ContornoInvalido)?;
    let (a, b) = *arestas.get(i).ok_or(ErroEncosto::ContornoInvalido)?;
    let perto_a = (clique - a).comprimento() <= (clique - b).comprimento();
    match formato {
        FormatoClique::Reta => Ok((i, 1, !perto_a)),
        FormatoClique::L => Ok((i, 2, perto_a)),
        FormatoClique::U => Ok(((i + m - 1) % m, 3, false)),
        FormatoClique::Estribo => {
            let (_, v) = q
                .iter()
                .enumerate()
                .map(|(k, p)| (grade((*p - clique).comprimento()), k))
                .min()
                .ok_or(ErroEncosto::ContornoInvalido)?;
            Ok((v, m, false))
        }
    }
}

/// Distribuição das barras ao longo da peça: `inicio_cm` da 1ª barra, `passo_cm` entre elas e `n`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Distribuicao {
    /// Posição do eixo da 1ª barra, em centímetros, a partir da face inicial da peça.
    pub inicio_cm: f64,
    /// Passo entre os eixos, em centímetros (zero com uma barra só).
    pub passo_cm: f64,
    /// Número de barras.
    pub n: u32,
}

impl Distribuicao {
    /// Uma barra só: início 0, passo 0, `n` 1.
    pub const fn unica() -> Self {
        Self {
            inicio_cm: 0.0,
            passo_cm: 0.0,
            n: 1,
        }
    }
}

/// Regra de distribuição: espaçamento máximo ou quantidade de barras.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RegraDistribuicao {
    /// Espaçamento máximo, em centímetros.
    Espacamento(f64),
    /// Quantidade de barras.
    Quantidade(u32),
}

/// Distribui as barras de uma peça (protótipo `distribuir`).
///
/// `D = comprimento − 2·cobrimento − Ø`. Se `D` for menor que `−tol::COMPRIMENTO`, a peça não
/// comporta a barra (`NaoCabe`); um `D` negativo dentro dessa tolerância vale zero. Com
/// espaçamento `s`, `n = teto(D/s − tol::FOLGA_ARREDONDAMENTO_CORTE) + 1`, regra medida no Revit.
/// Com quantidade `n`, o passo é `D/(n − 1)`. O início é `cobrimento + Ø/2`; com `n = 1`, o passo é 0.
///
/// # Errors
/// `ValorInvalido` para entrada não finita fora da faixa, espaçamento não positivo, quantidade
/// zero ou número de barras acima de [`MAX_BARRAS_CONJUNTO`]; `NaoCabe` quando a peça não
/// comporta a barra.
pub fn distribuir(
    comprimento_peca_cm: f64,
    cobrimento_cm: f64,
    diametro_cm: f64,
    regra: RegraDistribuicao,
) -> Result<Distribuicao, ErroEncosto> {
    if !comprimento_peca_cm.is_finite()
        || !cobrimento_cm.is_finite()
        || cobrimento_cm < 0.0
        || !diametro_cm.is_finite()
        || diametro_cm <= 0.0
    {
        return Err(ErroEncosto::ValorInvalido);
    }
    let d = comprimento_peca_cm - 2.0 * cobrimento_cm - diametro_cm;
    if d < -tol::COMPRIMENTO {
        return Err(ErroEncosto::NaoCabe);
    }
    let d = d.max(0.0);
    let n = match regra {
        RegraDistribuicao::Espacamento(s) => {
            if !s.is_finite() || s <= 0.0 {
                return Err(ErroEncosto::ValorInvalido);
            }
            // Teto conferido em f64 ANTES da conversão para inteiro (revisão M2): espaçamento
            // minúsculo daria milhões de barras, e o conjunto não as aloca.
            let teto = (d / s - tol::FOLGA_ARREDONDAMENTO_CORTE).ceil();
            if !teto.is_finite() || teto + 1.0 > f64::from(MAX_BARRAS_CONJUNTO) {
                return Err(ErroEncosto::ValorInvalido);
            }
            (teto as u32).saturating_add(1)
        }
        RegraDistribuicao::Quantidade(q) => {
            if q == 0 || q > MAX_BARRAS_CONJUNTO {
                return Err(ErroEncosto::ValorInvalido);
            }
            q
        }
    };
    let inicio_cm = cobrimento_cm + diametro_cm / 2.0;
    if n <= 1 {
        return Ok(Distribuicao {
            inicio_cm,
            passo_cm: 0.0,
            n: 1,
        });
    }
    Ok(Distribuicao {
        inicio_cm,
        passo_cm: d / f64::from(n.saturating_sub(1)),
        n,
    })
}

/// Distância do ponto `p` até o contorno da forma, pela regra par-ímpar (`dentro`).
fn dentro(q: &[Ponto2], p: Ponto2) -> bool {
    let mut dentro = false;
    for (a, b) in q.iter().zip(q.iter().cycle().skip(1)) {
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if x > p.x {
                dentro = !dentro;
            }
        }
    }
    dentro
}

/// Orientação de `w` em relação à reta `uv` (produto vetorial de `v − u` por `w − u`).
fn orientacao(u: Ponto2, v: Ponto2, w: Ponto2) -> f64 {
    (v - u).vetorial(w - u)
}

/// Distância entre os segmentos `p1p2` e `q1q2`; zero quando se cruzam.
fn dist_seg_seg(p1: Ponto2, p2: Ponto2, q1: Ponto2, q2: Ponto2) -> f64 {
    let cruzam = orientacao(p1, p2, q1) * orientacao(p1, p2, q2) < 0.0
        && orientacao(q1, q2, p1) * orientacao(q1, q2, p2) < 0.0;
    if cruzam {
        return 0.0;
    }
    dist_ponto_segmento(p1, q1, q2)
        .min(dist_ponto_segmento(p2, q1, q2))
        .min(dist_ponto_segmento(q1, p1, p2))
        .min(dist_ponto_segmento(q2, p1, p2))
}

/// Menor distância entre a polilinha do eixo e a borda do contorno (protótipo `folga_minima`).
///
/// Devolve `None` se a polilinha cruza a borda, se algum vértice dela cai fora do contorno ou
/// se toca a borda (distância zero), e também com menos de 2 pontos. Serve para avisar: a barra
/// de arranque pode sair do contorno de propósito.
///
/// # Errors
/// `ContornoInvalido` pelo contorno.
pub fn folga_minima_cm(
    contorno_cm: &[Ponto2],
    polilinha_cm: &[Ponto2],
) -> Result<Option<f64>, ErroEncosto> {
    let (q, _) = limpar_contorno(contorno_cm)?;
    if polilinha_cm.len() < 2 {
        return Ok(None);
    }
    let mut menor = f64::INFINITY;
    for (p1, p2) in polilinha_cm.iter().zip(polilinha_cm.iter().skip(1)) {
        for (q1, q2) in q.iter().zip(q.iter().cycle().skip(1)) {
            menor = menor.min(dist_seg_seg(*p1, *p2, *q1, *q2));
        }
    }
    if menor <= 0.0 {
        return Ok(None);
    }
    let todos_dentro = polilinha_cm.iter().all(|p| p.e_finito() && dentro(&q, *p));
    if !todos_dentro {
        return Ok(None);
    }
    Ok(Some(menor))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Caso de clique: contorno, clique, formato e `(primeiro, n_lados, inverter)` esperado.
    type CasoClique = (Vec<Ponto2>, (f64, f64), FormatoClique, (usize, usize, bool));
    /// Caso de distribuição: comprimento, cobrimento, Ø, regra e `(início, passo, n)` esperado (`None`: não cabe).
    type CasoDistribuicao = (f64, f64, f64, RegraDistribuicao, Option<(f64, f64, u32)>);

    /// Tolerância absoluta dos números do prototipo (a tabela traz 6 casas).
    const TOL_TESTE: f64 = 1e-6;

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() <= TOL_TESTE
    }

    fn p(x: f64, y: f64) -> Ponto2 {
        Ponto2::novo(x, y)
    }

    fn perto_ponto(a: Ponto2, b: (f64, f64)) -> bool {
        perto(a.x, b.0) && perto(a.y, b.1)
    }

    /// Parede 400 x 30, anti-horária (E01..E10).
    fn parede() -> Vec<Ponto2> {
        vec![p(0.0, 0.0), p(400.0, 0.0), p(400.0, 30.0), p(0.0, 30.0)]
    }

    /// A mesma parede, horária.
    fn parede_horaria() -> Vec<Ponto2> {
        let mut v = parede();
        v.reverse();
        v
    }

    /// Pilar 40 x 60 (E12, E13, X02).
    fn pilar() -> Vec<Ponto2> {
        vec![p(0.0, 0.0), p(40.0, 0.0), p(40.0, 60.0), p(0.0, 60.0)]
    }

    /// Forma em L com canto reentrante em (30, 30) (E14).
    fn forma_em_l() -> Vec<Ponto2> {
        vec![
            p(0.0, 0.0),
            p(300.0, 0.0),
            p(300.0, 30.0),
            p(30.0, 30.0),
            p(30.0, 200.0),
            p(0.0, 200.0),
        ]
    }

    /// Trapézio com lado inclinado (E15..E17).
    fn trapezio() -> Vec<Ponto2> {
        vec![p(0.0, 0.0), p(200.0, 0.0), p(150.0, 100.0), p(0.0, 100.0)]
    }

    /// Pedido-base: ponta livre nos dois lados, sem ganchos, sentido dos vértices. Raio =
    /// (pino + 1)·Ø/2, como no protótipo.
    fn base(
        primeiro: usize,
        n_lados: usize,
        cobrimento: f64,
        diametro: f64,
        pino: f64,
    ) -> PedidoEncosto {
        PedidoEncosto {
            primeiro,
            n_lados,
            inverter: false,
            cobrimento_cm: cobrimento,
            diametro_cm: diametro,
            raio_eixo_cm: (pino + 1.0) * diametro / 2.0,
            ponta_inicio: Ponta::Cobrimento,
            ponta_fim: Ponta::Cobrimento,
            gancho_inicio: None,
            gancho_fim: None,
        }
    }

    /// Gancho do pedido: ângulo em graus na entrada, convertido para radianos.
    fn gancho(graus: f64, ponta_cm: f64) -> Option<Gancho> {
        Some(Gancho {
            desvio_rad: graus.to_radians(),
            ponta_cm,
        })
    }

    /// Valores esperados de um caso do protótipo. Ângulos em graus, como na tabela.
    struct Esperado {
        cotas: &'static [f64],
        desvios_graus: &'static [f64],
        ganchos: [Option<(f64, f64)>; 2],
        g: (f64, f64),
        dir: (f64, f64),
        comprimento: f64,
        inicio: (f64, f64),
        fim: (f64, f64),
        folga: f64,
        pontos_folga: usize,
    }

    const SEM: Option<(f64, f64)> = None;

    fn confere_caso(nome: &str, contorno: &[Ponto2], pedido: PedidoEncosto, e: &Esperado) {
        let enc = encostar(contorno, &pedido).expect(nome);
        let r = &enc.receita;
        assert_eq!(r.cotas_cm.len(), e.cotas.len(), "{nome}: nº de cotas");
        for (obtido, esperado) in r.cotas_cm.iter().zip(e.cotas) {
            assert!(
                perto(*obtido, *esperado),
                "{nome}: cota {obtido} != {esperado}"
            );
        }
        assert_eq!(
            r.desvios_rad.len(),
            e.desvios_graus.len(),
            "{nome}: nº de desvios"
        );
        for (obtido, esperado) in r.desvios_rad.iter().zip(e.desvios_graus) {
            assert!(
                perto(obtido.to_degrees(), *esperado),
                "{nome}: desvio {} != {esperado}",
                obtido.to_degrees()
            );
        }
        let ganchos = [r.gancho_inicio, r.gancho_fim];
        for (obtido, esperado) in ganchos.iter().zip(e.ganchos) {
            match (obtido, esperado) {
                (None, None) => {}
                (Some(g), Some((graus, ponta))) => {
                    assert!(
                        perto(g.desvio_rad.to_degrees(), graus) && perto(g.ponta_cm, ponta),
                        "{nome}: gancho {:?}",
                        g
                    );
                }
                _ => panic!("{nome}: gancho {obtido:?} != {esperado:?}"),
            }
        }
        assert!(perto_ponto(enc.origem, e.g), "{nome}: G {:?}", enc.origem);
        assert!(
            perto(enc.direcao.x, e.dir.0) && perto(enc.direcao.y, e.dir.1),
            "{nome}: dir {:?}",
            enc.direcao
        );
        let eixo = enc
            .eixo(pedido.raio_eixo_cm, pedido.diametro_cm)
            .expect(nome);
        assert!(
            perto(eixo.comprimento_cm, e.comprimento),
            "{nome}: C {}",
            eixo.comprimento_cm
        );
        let pts = enc
            .polilinha_cm(
                pedido.raio_eixo_cm,
                pedido.diametro_cm,
                10.0_f64.to_radians(),
            )
            .expect(nome);
        assert_eq!(pts.len(), e.pontos_folga, "{nome}: pontos da polilinha");
        let inicio = pts.first().expect(nome);
        let fim = pts.last().expect(nome);
        assert!(perto_ponto(*inicio, e.inicio), "{nome}: início {inicio:?}");
        assert!(perto_ponto(*fim, e.fim), "{nome}: fim {fim:?}");
        let folga = folga_minima_cm(contorno, &pts).expect(nome);
        match folga {
            Some(f) => assert!(perto(f, e.folga), "{nome}: folga {f} != {}", e.folga),
            None => panic!("{nome}: folga None"),
        }
    }

    #[test]
    fn e01_a_e18_casos_do_prototipo() {
        let parede = parede();
        let horaria = parede_horaria();
        let pilar = pilar();
        let em_l = forma_em_l();
        let trap = trapezio();
        let g90 = |d: f64| gancho(90.0, 8.0 * d);
        let g135 = |d: f64| gancho(135.0, (5.0 * d).max(5.0));
        let g180 = |d: f64| gancho(180.0, 2.0 * d);

        // E01 reta no lado de baixo, ponta a ponta.
        confere_caso(
            "E01",
            &parede,
            base(0, 1, 5.0, 1.0, 5.0),
            &Esperado {
                cotas: &[390.0],
                desvios_graus: &[],
                ganchos: [SEM, SEM],
                g: (5.0, 5.5),
                dir: (1.0, 0.0),
                comprimento: 390.0,
                inicio: (5.0, 5.5),
                fim: (395.0, 5.5),
                folga: 5.0,
                pontos_folga: 2,
            },
        );
        // E02 reta no lado esquerdo, contorno horário.
        confere_caso(
            "E02",
            &horaria,
            base(3, 1, 5.0, 1.0, 5.0),
            &Esperado {
                cotas: &[20.0],
                desvios_graus: &[],
                ganchos: [SEM, SEM],
                g: (5.5, 5.0),
                dir: (0.0, 1.0),
                comprimento: 20.0,
                inicio: (5.5, 5.0),
                fim: (5.5, 25.0),
                folga: 5.0,
                pontos_folga: 2,
            },
        );
        // E03 reta com cota digitada 250.
        confere_caso(
            "E03",
            &parede,
            PedidoEncosto {
                ponta_inicio: Ponta::Cota(250.0),
                ..base(0, 1, 5.0, 1.0, 5.0)
            },
            &Esperado {
                cotas: &[250.0],
                desvios_graus: &[],
                ganchos: [SEM, SEM],
                g: (5.0, 5.5),
                dir: (1.0, 0.0),
                comprimento: 250.0,
                inicio: (5.0, 5.5),
                fim: (255.0, 5.5),
                folga: 5.0,
                pontos_folga: 2,
            },
        );
        // E04 reta invertida com cota 250 (começa na direita).
        confere_caso(
            "E04",
            &parede,
            PedidoEncosto {
                inverter: true,
                ponta_inicio: Ponta::Cota(250.0),
                ..base(0, 1, 5.0, 1.0, 5.0)
            },
            &Esperado {
                cotas: &[250.0],
                desvios_graus: &[],
                ganchos: [SEM, SEM],
                g: (395.0, 5.5),
                dir: (-1.0, 0.0),
                comprimento: 250.0,
                inicio: (395.0, 5.5),
                fim: (145.0, 5.5),
                folga: 5.0,
                pontos_folga: 2,
            },
        );
        // E05 reta com ganchos de 90 nas duas pontas.
        confere_caso(
            "E05",
            &parede,
            PedidoEncosto {
                gancho_inicio: g90(1.25),
                gancho_fim: g90(1.25),
                ..base(0, 1, 5.0, 1.25, 5.0)
            },
            &Esperado {
                cotas: &[390.0],
                desvios_graus: &[],
                ganchos: [Some((90.0, 10.0)), Some((90.0, 10.0))],
                g: (5.0, 5.625),
                dir: (1.0, 0.0),
                comprimento: 413.030972450962,
                inicio: (5.625, 19.375),
                fim: (394.375, 19.375),
                folga: 5.625,
                pontos_folga: 22,
            },
        );
        // E06 L no canto (400, 0), pernas no cobrimento.
        confere_caso(
            "E06",
            &parede,
            base(0, 2, 5.0, 1.25, 5.0),
            &Esperado {
                cotas: &[390.0, 20.0],
                desvios_graus: &[90.0],
                ganchos: [SEM, SEM],
                g: (5.0, 5.625),
                dir: (1.0, 0.0),
                comprimento: 407.140486225481,
                inicio: (5.0, 5.625),
                fim: (394.375, 25.0),
                folga: 5.0,
                pontos_folga: 12,
            },
        );
        // E07 L no canto (400, 0), a = 100 e b = 20 digitadas.
        confere_caso(
            "E07",
            &parede,
            PedidoEncosto {
                ponta_inicio: Ponta::Cota(100.0),
                ponta_fim: Ponta::Cota(20.0),
                ..base(0, 2, 5.0, 1.25, 5.0)
            },
            &Esperado {
                cotas: &[100.0, 20.0],
                desvios_graus: &[90.0],
                ganchos: [SEM, SEM],
                g: (295.0, 5.625),
                dir: (1.0, 0.0),
                comprimento: 117.140486225481,
                inicio: (295.0, 5.625),
                fim: (394.375, 25.0),
                folga: 5.0,
                pontos_folga: 12,
            },
        );
        // E08 L invertido no canto (0, 0), a = 100 digitada.
        confere_caso(
            "E08",
            &parede,
            PedidoEncosto {
                inverter: true,
                ponta_inicio: Ponta::Cota(100.0),
                ..base(0, 2, 5.0, 1.25, 5.0)
            },
            &Esperado {
                cotas: &[100.0, 20.0],
                desvios_graus: &[-90.0],
                ganchos: [SEM, SEM],
                g: (105.0, 5.625),
                dir: (-1.0, 0.0),
                comprimento: 117.140486225481,
                inicio: (105.0, 5.625),
                fim: (5.625, 25.0),
                folga: 5.0,
                pontos_folga: 12,
            },
        );
        // E09 U na ponta direita da parede, pernas 56.
        confere_caso(
            "E09",
            &parede,
            PedidoEncosto {
                ponta_inicio: Ponta::Cota(56.0),
                ponta_fim: Ponta::Cota(56.0),
                ..base(0, 3, 5.0, 1.25, 5.0)
            },
            &Esperado {
                cotas: &[56.0, 20.0, 56.0],
                desvios_graus: &[90.0, 90.0],
                ganchos: [SEM, SEM],
                g: (339.0, 5.625),
                dir: (1.0, 0.0),
                comprimento: 126.280972450962,
                inicio: (339.0, 5.625),
                fim: (339.0, 24.375),
                folga: 5.625,
                pontos_folga: 22,
            },
        );
        // E10 U na ponta direita, pernas no cobrimento.
        confere_caso(
            "E10",
            &parede,
            base(0, 3, 5.0, 1.25, 5.0),
            &Esperado {
                cotas: &[390.0, 20.0, 390.0],
                desvios_graus: &[90.0, 90.0],
                ganchos: [SEM, SEM],
                g: (5.0, 5.625),
                dir: (1.0, 0.0),
                comprimento: 794.280972450962,
                inicio: (5.0, 5.625),
                fim: (5.0, 24.375),
                folga: 5.0,
                pontos_folga: 22,
            },
        );
        // E11 U no contorno horário, pernas 56.
        confere_caso(
            "E11",
            &horaria,
            PedidoEncosto {
                ponta_inicio: Ponta::Cota(56.0),
                ponta_fim: Ponta::Cota(56.0),
                ..base(2, 3, 5.0, 1.25, 5.0)
            },
            &Esperado {
                cotas: &[56.0, 20.0, 56.0],
                desvios_graus: &[-90.0, -90.0],
                ganchos: [SEM, SEM],
                g: (61.0, 5.625),
                dir: (-1.0, 0.0),
                comprimento: 126.280972450962,
                inicio: (61.0, 5.625),
                fim: (61.0, 24.375),
                folga: 5.625,
                pontos_folga: 22,
            },
        );
        // E12 estribo do pilar 40 x 60, gancho 135, Ø 10 com pino 3.
        confere_caso(
            "E12",
            &pilar,
            PedidoEncosto {
                gancho_inicio: g135(1.0),
                gancho_fim: g135(1.0),
                ..base(0, 4, 3.0, 1.0, 3.0)
            },
            &Esperado {
                cotas: &[34.0, 54.0, 34.0, 54.0],
                desvios_graus: &[90.0, 90.0, 90.0],
                ganchos: [Some((135.0, 5.0)), Some((135.0, 5.0))],
                g: (3.0, 3.5),
                dir: (1.0, 0.0),
                comprimento: 184.849555921539,
                inicio: (7.62132034356, 10.449747468306),
                fim: (10.449747468306, 7.62132034356),
                folga: 3.5,
                pontos_folga: 62,
            },
        );
        // E13 estribo começando no vértice 2.
        confere_caso(
            "E13",
            &pilar,
            PedidoEncosto {
                gancho_inicio: g135(1.0),
                gancho_fim: g135(1.0),
                ..base(2, 4, 3.0, 1.0, 3.0)
            },
            &Esperado {
                cotas: &[34.0, 54.0, 34.0, 54.0],
                desvios_graus: &[90.0, 90.0, 90.0],
                ganchos: [Some((135.0, 5.0)), Some((135.0, 5.0))],
                g: (37.0, 56.5),
                dir: (-1.0, 0.0),
                comprimento: 184.849555921539,
                inicio: (32.37867965644, 49.550252531694),
                fim: (29.550252531694, 52.37867965644),
                folga: 3.5,
                pontos_folga: 62,
            },
        );
        // E14 L no canto reentrante do contorno em L.
        confere_caso(
            "E14",
            &em_l,
            PedidoEncosto {
                ponta_inicio: Ponta::Cota(80.0),
                ponta_fim: Ponta::Cota(80.0),
                ..base(2, 2, 5.0, 1.25, 5.0)
            },
            &Esperado {
                cotas: &[80.0, 80.0],
                desvios_graus: &[-90.0],
                ganchos: [SEM, SEM],
                g: (103.75, 24.375),
                dir: (-1.0, 0.0),
                comprimento: 157.140486225481,
                inicio: (103.75, 24.375),
                fim: (24.375, 103.75),
                folga: 5.625,
                pontos_folga: 12,
            },
        );
        // E15 L no canto de 116,57 graus do trapézio.
        confere_caso(
            "E15",
            &trap,
            PedidoEncosto {
                ponta_inicio: Ponta::Cota(80.0),
                ponta_fim: Ponta::Cota(60.0),
                ..base(0, 2, 5.0, 1.25, 5.0)
            },
            &Esperado {
                cotas: &[80.0, 60.0],
                desvios_graus: &[116.565051177078],
                ganchos: [SEM, SEM],
                g: (109.20593135547, 5.625),
                dir: (1.0, 0.0),
                comprimento: 138.879164759234,
                inicio: (109.20593135547, 5.625),
                fim: (163.308777072034, 60.804563482495),
                folga: 5.625,
                pontos_folga: 15,
            },
        );
        // E16 L no canto de 63,43 graus do trapézio.
        confere_caso(
            "E16",
            &trap,
            PedidoEncosto {
                ponta_inicio: Ponta::Cota(60.0),
                ponta_fim: Ponta::Cota(80.0),
                ..base(1, 2, 5.0, 1.25, 5.0)
            },
            &Esperado {
                cotas: &[60.0, 80.0],
                desvios_graus: &[63.434948822922],
                ganchos: [SEM, SEM],
                g: (173.183628791873, 41.054860042818),
                dir: (-0.4472135955, 0.894427191),
                comprimento: 138.744010290166,
                inicio: (173.183628791873, 41.054860042818),
                fim: (66.909830056251, 94.375),
                folga: 5.625,
                pontos_folga: 10,
            },
        );
        // E17 reta no lado inclinado do trapézio.
        confere_caso(
            "E17",
            &trap,
            base(1, 1, 5.0, 1.0, 5.0),
            &Esperado {
                cotas: &[100.623058987491],
                desvios_graus: &[],
                ganchos: [SEM, SEM],
                g: (191.350813061876, 5.0),
                dir: (-0.4472135955, 0.894427191),
                comprimento: 100.623058987491,
                inicio: (191.350813061876, 5.0),
                fim: (146.350813061876, 95.0),
                folga: 5.0,
                pontos_folga: 2,
            },
        );
        // E18 U O16 com gancho de 180 no fim.
        confere_caso(
            "E18",
            &parede,
            PedidoEncosto {
                ponta_inicio: Ponta::Cota(60.0),
                ponta_fim: Ponta::Cota(60.0),
                gancho_fim: g180(1.6),
                ..base(0, 3, 4.0, 1.6, 5.0)
            },
            &Esperado {
                cotas: &[60.0, 22.0, 60.0],
                desvios_graus: &[90.0, 90.0],
                ganchos: [SEM, Some((180.0, 3.2))],
                g: (336.0, 4.8),
                dir: (1.0, 0.0),
                comprimento: 147.359289474462,
                inicio: (336.0, 4.8),
                fim: (344.8, 15.6),
                folga: 4.8,
                pontos_folga: 41,
            },
        );
    }

    #[test]
    fn x01_perna_maior_que_o_lado_nao_da_erro_a_cota_manda() {
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(500.0),
            ponta_fim: Ponta::Cota(56.0),
            ..base(0, 3, 5.0, 1.25, 5.0)
        };
        let enc = encostar(&parede(), &pedido).expect("X01");
        let cotas = &enc.receita.cotas_cm;
        assert!(perto(cotas[0], 500.0) && perto(cotas[1], 20.0) && perto(cotas[2], 56.0));
        let eixo = enc
            .eixo(pedido.raio_eixo_cm, pedido.diametro_cm)
            .expect("X01");
        assert!(
            perto(eixo.comprimento_cm, 570.280972450962),
            "C {}",
            eixo.comprimento_cm
        );
        let pts = enc
            .polilinha_cm(
                pedido.raio_eixo_cm,
                pedido.diametro_cm,
                10.0_f64.to_radians(),
            )
            .expect("X01");
        assert!(folga_minima_cm(&parede(), &pts).expect("X01").is_none());
    }

    #[test]
    fn x02_estribo_que_nao_cabe_da_nao_cabe() {
        let pedido = PedidoEncosto {
            gancho_inicio: gancho(135.0, 5.0),
            gancho_fim: gancho(135.0, 5.0),
            ..base(0, 4, 25.0, 1.0, 3.0)
        };
        assert_eq!(
            encostar(&pilar(), &pedido).err(),
            Some(ErroEncosto::NaoCabe)
        );
    }

    #[test]
    fn x03_x04_contorno_invalido() {
        let dois = [p(0.0, 0.0), p(1.0, 0.0)];
        assert_eq!(
            encostar(&dois, &base(0, 1, 5.0, 1.0, 5.0)).err(),
            Some(ErroEncosto::ContornoInvalido)
        );
        let sem_area = [p(0.0, 0.0), p(1.0, 0.0), p(2.0, 0.0)];
        assert_eq!(
            encostar(&sem_area, &base(0, 1, 5.0, 1.0, 5.0)).err(),
            Some(ErroEncosto::ContornoInvalido)
        );
    }

    #[test]
    fn x05_n_lados_maior_que_o_contorno() {
        assert_eq!(
            encostar(&parede(), &base(0, 5, 5.0, 1.0, 5.0)).err(),
            Some(ErroEncosto::LadosInvalidos)
        );
    }

    #[test]
    fn x06_x07_lados_paralelos() {
        let alinhado = [
            p(0.0, 0.0),
            p(100.0, 0.0),
            p(200.0, 0.0),
            p(200.0, 50.0),
            p(0.0, 50.0),
        ];
        assert_eq!(
            encostar(&alinhado, &base(0, 2, 5.0, 1.0, 5.0)).err(),
            Some(ErroEncosto::LadosParalelos)
        );
        assert_eq!(
            encostar(&alinhado, &base(0, 1, 5.0, 1.0, 5.0)).err(),
            Some(ErroEncosto::LadosParalelos)
        );
    }

    #[test]
    fn x08_cota_de_fim_em_barra_de_um_lado() {
        let pedido = PedidoEncosto {
            ponta_fim: Ponta::Cota(100.0),
            ..base(0, 1, 5.0, 1.0, 5.0)
        };
        assert_eq!(
            encostar(&parede(), &pedido).err(),
            Some(ErroEncosto::LadosInvalidos)
        );
    }

    #[test]
    fn primeiro_igual_ao_numero_de_vertices_e_fora() {
        assert_eq!(
            encostar(&parede(), &base(4, 1, 5.0, 1.0, 5.0)).err(),
            Some(ErroEncosto::LadosInvalidos)
        );
    }

    #[test]
    fn estribo_com_todos_os_lados_e_aceito() {
        // n_lados = m é válido (E12); só n_lados > m é erro.
        assert!(encostar(&pilar(), &base(0, 4, 3.0, 1.0, 3.0)).is_ok());
    }

    #[test]
    fn valores_degenerados_viram_valor_invalido() {
        let ok = base(0, 1, 5.0, 1.0, 5.0);
        let cobrimento_negativo = PedidoEncosto {
            cobrimento_cm: -1.0,
            ..ok
        };
        let diametro_zero = PedidoEncosto {
            diametro_cm: 0.0,
            ..ok
        };
        let raio_zero = PedidoEncosto {
            raio_eixo_cm: 0.0,
            ..ok
        };
        let cota_nan = PedidoEncosto {
            ponta_inicio: Ponta::Cota(f64::NAN),
            ..ok
        };
        let gancho_zero = PedidoEncosto {
            gancho_inicio: gancho(0.0, 5.0),
            ..ok
        };
        for pedido in [
            cobrimento_negativo,
            diametro_zero,
            raio_zero,
            cota_nan,
            gancho_zero,
        ] {
            assert_eq!(
                encostar(&parede(), &pedido).err(),
                Some(ErroEncosto::ValorInvalido),
                "{pedido:?}"
            );
        }
    }

    #[test]
    fn contorno_com_nan_e_contorno_invalido() {
        let com_nan = [
            p(0.0, 0.0),
            p(400.0, f64::NAN),
            p(400.0, 30.0),
            p(0.0, 30.0),
        ];
        assert_eq!(
            encostar(&com_nan, &base(0, 1, 5.0, 1.0, 5.0)).err(),
            Some(ErroEncosto::ContornoInvalido)
        );
        assert_eq!(
            limpar_contorno(&com_nan).err(),
            Some(ErroEncosto::ContornoInvalido)
        );
    }

    #[test]
    fn ponto_final_repetido_e_vertice_duplicado_nao_mudam_o_resultado() {
        let sujo = [
            p(0.0, 0.0),
            p(400.0, 0.0),
            p(400.0, 0.0),
            p(400.0, 30.0),
            p(0.0, 30.0),
            p(0.0, 0.0),
        ];
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(56.0),
            ponta_fim: Ponta::Cota(56.0),
            ..base(0, 3, 5.0, 1.25, 5.0)
        };
        let limpo = encostar(&parede(), &pedido).expect("limpo");
        let enc = encostar(&sujo, &pedido).expect("sujo");
        assert_eq!(enc.receita.cotas_cm.len(), 3);
        for (a, b) in enc.receita.cotas_cm.iter().zip(&limpo.receita.cotas_cm) {
            assert!(perto(*a, *b));
        }
        assert!(perto_ponto(enc.origem, (339.0, 5.625)));
        let eixo = enc
            .eixo(pedido.raio_eixo_cm, pedido.diametro_cm)
            .expect("sujo");
        assert!(perto(eixo.comprimento_cm, 126.280972));
    }

    #[test]
    fn horario_e_anti_horario_dao_cotas_iguais_e_desvios_de_sinal_oposto() {
        let pedido_anti = PedidoEncosto {
            ponta_inicio: Ponta::Cota(56.0),
            ponta_fim: Ponta::Cota(56.0),
            ..base(0, 3, 5.0, 1.25, 5.0)
        };
        let pedido_horario = PedidoEncosto {
            primeiro: 2,
            ..pedido_anti
        };
        let anti = encostar(&parede(), &pedido_anti).expect("E09");
        let horario = encostar(&parede_horaria(), &pedido_horario).expect("E11");
        for (a, b) in anti.receita.cotas_cm.iter().zip(&horario.receita.cotas_cm) {
            assert!(perto(*a, *b));
        }
        for (a, b) in anti
            .receita
            .desvios_rad
            .iter()
            .zip(&horario.receita.desvios_rad)
        {
            assert!(perto(*a, -*b));
        }
        assert!(anti.dentro_a_esquerda);
        assert!(!horario.dentro_a_esquerda);
        let ca = anti
            .eixo(pedido_anti.raio_eixo_cm, pedido_anti.diametro_cm)
            .expect("E09");
        let ch = horario
            .eixo(pedido_horario.raio_eixo_cm, pedido_horario.diametro_cm)
            .expect("E11");
        assert!(perto(ca.comprimento_cm, ch.comprimento_cm));
    }

    #[test]
    fn cota_menor_que_o_canto_da_formato_trecho_curto() {
        // Cota de 3 cm num canto de 90° com Ø 1 e raio 3: o canto pede 3,5 cm, sobra −0,5 cm no
        // primeiro trecho reto. A cota é positiva, então quem recusa é o motor (TrechoCurto 0).
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(3.0),
            ponta_fim: Ponta::Cota(4.0),
            ..base(0, 3, 5.0, 1.0, 5.0)
        };
        assert_eq!(
            encostar(&parede(), &pedido).err(),
            Some(ErroEncosto::Formato(ErroFormato::TrechoCurto { indice: 0 }))
        );
    }

    #[test]
    fn limpar_contorno_devolve_sentido_e_fecha_pontos() {
        let (v, ccw) = limpar_contorno(&parede()).expect("parede");
        assert_eq!(v.len(), 4);
        assert!(ccw);
        let (_, ccw_h) = limpar_contorno(&parede_horaria()).expect("horária");
        assert!(!ccw_h);
        let (v2, _) = limpar_contorno(&[
            p(0.0, 0.0),
            p(0.0, 0.0),
            p(400.0, 0.0),
            p(400.0, 30.0),
            p(0.0, 30.0),
            p(0.0, 0.0),
        ])
        .expect("sujo");
        assert_eq!(v2.len(), 4);
    }

    #[test]
    fn escolher_lados_pelos_cliques_do_prototipo() {
        let casos: [CasoClique; 10] = [
            (parede(), (390.0, -3.0), FormatoClique::Reta, (0, 1, true)),
            (parede(), (10.0, 2.0), FormatoClique::Reta, (0, 1, false)),
            (parede(), (390.0, -3.0), FormatoClique::L, (0, 2, false)),
            (parede(), (10.0, 2.0), FormatoClique::L, (0, 2, true)),
            (parede(), (405.0, 15.0), FormatoClique::U, (0, 3, false)),
            (
                parede_horaria(),
                (405.0, 15.0),
                FormatoClique::U,
                (0, 3, false),
            ),
            (pilar(), (38.0, 58.0), FormatoClique::Estribo, (2, 4, false)),
            (parede(), (200.0, 15.0), FormatoClique::Reta, (0, 1, false)),
            (
                parede(),
                (200.0, 15.0001),
                FormatoClique::Reta,
                (2, 1, false),
            ),
            (parede(), (0.0, 0.0), FormatoClique::L, (0, 2, true)),
        ];
        for (contorno, clique, formato, esperado) in casos {
            let obtido = escolher_lados(&contorno, p(clique.0, clique.1), formato).expect("clique");
            assert_eq!(obtido, esperado, "clique {clique:?} {formato:?}");
        }
    }

    #[test]
    fn escolher_lados_com_clique_nao_finito_e_valor_invalido() {
        assert_eq!(
            escolher_lados(&parede(), p(f64::NAN, 0.0), FormatoClique::Reta).err(),
            Some(ErroEncosto::ValorInvalido)
        );
    }

    #[test]
    fn distribuir_pelos_casos_do_prototipo() {
        let casos: [CasoDistribuicao; 10] = [
            (
                300.0,
                5.0,
                1.0,
                RegraDistribuicao::Espacamento(15.0),
                Some((5.5, 14.45, 21)),
            ),
            (
                310.0,
                5.0,
                1.0,
                RegraDistribuicao::Espacamento(15.0),
                Some((5.5, 14.95, 21)),
            ),
            (
                311.0,
                5.0,
                1.0,
                RegraDistribuicao::Espacamento(15.0),
                Some((5.5, 15.0, 21)),
            ),
            (
                161.0,
                5.0,
                1.0,
                RegraDistribuicao::Espacamento(15.0),
                Some((5.5, 15.0, 11)),
            ),
            (
                161.0001,
                5.0,
                1.0,
                RegraDistribuicao::Espacamento(15.0),
                Some((5.5, 13.636372727273, 12)),
            ),
            (
                300.0,
                5.0,
                1.25,
                RegraDistribuicao::Quantidade(10),
                Some((5.625, 32.083333333333, 10)),
            ),
            (
                300.0,
                5.0,
                1.0,
                RegraDistribuicao::Quantidade(1),
                Some((5.5, 0.0, 1)),
            ),
            (
                11.0,
                5.0,
                1.0,
                RegraDistribuicao::Espacamento(15.0),
                Some((5.5, 0.0, 1)),
            ),
            (10.5, 5.0, 1.0, RegraDistribuicao::Espacamento(15.0), None),
            (
                300.0,
                3.0,
                2.0,
                RegraDistribuicao::Espacamento(12.5),
                Some((4.0, 12.166666666667, 25)),
            ),
        ];
        for (comp, cob, diam, regra, esperado) in casos {
            let obtido = distribuir(comp, cob, diam, regra);
            match (obtido, esperado) {
                (Ok(d), Some((ini, passo, n))) => {
                    assert!(perto(d.inicio_cm, ini), "{comp}: início {}", d.inicio_cm);
                    assert!(perto(d.passo_cm, passo), "{comp}: passo {}", d.passo_cm);
                    assert_eq!(d.n, n, "{comp}: n");
                }
                (Err(e), None) => assert_eq!(e, ErroEncosto::NaoCabe),
                (o, e) => panic!("{comp}: {o:?} != {e:?}"),
            }
        }
    }

    #[test]
    fn distribuir_d_negativo_dentro_da_tolerancia_vale_zero() {
        // D = 10,99995 − 10 − 1 = −0,00005: dentro de tol::COMPRIMENTO, vale 0 e cabe uma barra.
        let d = distribuir(10.99995, 5.0, 1.0, RegraDistribuicao::Espacamento(15.0)).expect("cabe");
        assert_eq!(d.n, 1);
        assert!(perto(d.passo_cm, 0.0));
    }

    #[test]
    fn distribuir_degenerados() {
        assert_eq!(
            distribuir(300.0, 5.0, 1.0, RegraDistribuicao::Espacamento(0.0)).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        assert_eq!(
            distribuir(300.0, 5.0, 1.0, RegraDistribuicao::Quantidade(0)).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        assert_eq!(
            distribuir(300.0, -1.0, 1.0, RegraDistribuicao::Quantidade(2)).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        assert_eq!(
            distribuir(300.0, 5.0, 0.0, RegraDistribuicao::Quantidade(2)).err(),
            Some(ErroEncosto::ValorInvalido)
        );
    }

    #[test]
    fn distribuicao_unica_e_zero_passo_e_uma_barra() {
        let u = Distribuicao::unica();
        assert!(perto(u.inicio_cm, 0.0));
        assert!(perto(u.passo_cm, 0.0));
        assert_eq!(u.n, 1);
    }

    #[test]
    fn polilinha_com_passo_invalido_e_formato() {
        let enc = encostar(&parede(), &base(0, 1, 5.0, 1.0, 5.0)).expect("E01");
        assert_eq!(
            enc.polilinha_cm(3.0, 1.0, 0.0).err(),
            Some(ErroEncosto::Formato(ErroFormato::ReceitaInvalida))
        );
    }

    #[test]
    fn folga_com_menos_de_dois_pontos_e_none() {
        assert!(
            folga_minima_cm(&parede(), &[p(5.0, 5.0)])
                .expect("parede")
                .is_none()
        );
        assert!(folga_minima_cm(&parede(), &[]).expect("parede").is_none());
    }

    #[test]
    fn folga_com_eixo_que_cruza_a_borda_e_none() {
        // Dois pontos dentro da forma em L, mas o segmento cruza o canto reentrante.
        let polilinha = [p(100.0, 10.0), p(10.0, 100.0)];
        assert!(
            folga_minima_cm(&forma_em_l(), &polilinha)
                .expect("L")
                .is_none()
        );
    }

    #[test]
    fn folga_com_vertice_sobre_a_borda_e_none() {
        let polilinha = [p(0.0, 15.0), p(100.0, 15.0)];
        assert!(
            folga_minima_cm(&parede(), &polilinha)
                .expect("parede")
                .is_none()
        );
    }

    #[test]
    fn folga_com_vertice_fora_e_none() {
        let polilinha = [p(5.0, 5.0), p(500.0, 5.0)];
        assert!(
            folga_minima_cm(&parede(), &polilinha)
                .expect("parede")
                .is_none()
        );
    }

    #[test]
    fn folga_com_segmento_dentro_da_a_menor_distancia() {
        let polilinha = [p(5.0, 5.5), p(395.0, 5.5)];
        let f = folga_minima_cm(&parede(), &polilinha).expect("parede");
        assert!(f.is_some_and(|v| perto(v, 5.0)), "{f:?}");
    }

    #[test]
    fn folga_com_contorno_invalido_e_erro() {
        assert_eq!(
            folga_minima_cm(&[p(0.0, 0.0), p(1.0, 0.0)], &[p(0.0, 0.0), p(1.0, 1.0)]).err(),
            Some(ErroEncosto::ContornoInvalido)
        );
    }

    #[test]
    fn triangulo_e_contorno_valido() {
        let tri = [p(0.0, 0.0), p(100.0, 0.0), p(0.0, 100.0)];
        let (v, ccw) = limpar_contorno(&tri).expect("triângulo");
        assert_eq!(v.len(), 3);
        assert!(ccw);
        assert!(encostar(&tri, &base(0, 1, 5.0, 1.0, 5.0)).is_ok());
    }

    #[test]
    fn cota_dentro_da_tolerancia_nao_cabe() {
        // Cota digitada de 0,00005 cm: positiva, mas não passa de tol::COMPRIMENTO.
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(0.00005),
            ..base(0, 1, 5.0, 1.0, 5.0)
        };
        assert_eq!(
            encostar(&parede(), &pedido).err(),
            Some(ErroEncosto::NaoCabe)
        );
    }

    #[test]
    fn gancho_acompanha_o_sentido_de_dentro() {
        // Contorno horário: o lado de dentro fica à direita do caminho, então o gancho sai negativo.
        let pedido = PedidoEncosto {
            gancho_inicio: gancho(90.0, 10.0),
            ..base(3, 1, 5.0, 1.25, 5.0)
        };
        let enc = encostar(&parede_horaria(), &pedido).expect("horário");
        let g = enc.receita.gancho_inicio.expect("gancho");
        assert!(
            perto(g.desvio_rad.to_degrees(), -90.0),
            "{}",
            g.desvio_rad.to_degrees()
        );
        assert!(perto(g.ponta_cm, 10.0));
    }

    #[test]
    fn eixo_com_raio_zero_vira_formato() {
        let enc = encostar(&parede(), &base(0, 1, 5.0, 1.0, 5.0)).expect("E01");
        assert_eq!(
            enc.eixo(0.0, 1.0).err(),
            Some(ErroEncosto::Formato(ErroFormato::ReceitaInvalida))
        );
    }

    #[test]
    fn eixo_e_polilinha_com_raio_ou_diametro_trocados_mudam_o_comprimento() {
        // Guarda contra inversão de raio e diâmetro na montagem do eixo.
        let enc = encostar(&parede(), &base(0, 2, 5.0, 1.25, 5.0)).expect("E06");
        let certo = enc.eixo(3.75, 1.25).expect("certo");
        let trocado = enc.eixo(1.25, 3.75).expect("trocado");
        assert!(!perto(certo.comprimento_cm, trocado.comprimento_cm));
    }

    /// Parede 400 x 10, anti-horária (R2-01 a R2-03).
    fn parede_fina() -> Vec<Ponto2> {
        vec![p(0.0, 0.0), p(400.0, 0.0), p(400.0, 10.0), p(0.0, 10.0)]
    }

    /// Valores esperados de um caso R2 (`casos_r2.txt`). Ângulos em graus, como no protótipo.
    struct CasoR2 {
        cotas: &'static [f64],
        desvios_graus: &'static [f64],
        ganchos: [Option<(f64, f64)>; 2],
        g: (f64, f64),
        comprimento: f64,
        fim: (f64, f64),
    }

    /// Confere cotas, desvios, ganchos, G, C e a ponta final de um encosto R2.
    fn confere_r2(nome: &str, contorno: &[Ponto2], pedido: PedidoEncosto, e: &CasoR2) {
        let enc = encostar(contorno, &pedido).expect(nome);
        let r = &enc.receita;
        assert_eq!(r.cotas_cm.len(), e.cotas.len(), "{nome}: nº de cotas");
        for (obtido, esperado) in r.cotas_cm.iter().zip(e.cotas) {
            assert!(
                perto(*obtido, *esperado),
                "{nome}: cota {obtido} != {esperado}"
            );
        }
        assert_eq!(
            r.desvios_rad.len(),
            e.desvios_graus.len(),
            "{nome}: nº de desvios"
        );
        for (obtido, esperado) in r.desvios_rad.iter().zip(e.desvios_graus) {
            assert!(
                perto(obtido.to_degrees(), *esperado),
                "{nome}: desvio {}",
                obtido.to_degrees()
            );
        }
        for (obtido, esperado) in [r.gancho_inicio, r.gancho_fim].iter().zip(e.ganchos) {
            match (obtido, esperado) {
                (None, None) => {}
                (Some(g), Some((graus, ponta))) => assert!(
                    perto(g.desvio_rad.to_degrees(), graus) && perto(g.ponta_cm, ponta),
                    "{nome}: gancho {g:?}"
                ),
                _ => panic!("{nome}: gancho {obtido:?} != {esperado:?}"),
            }
        }
        assert!(perto_ponto(enc.origem, e.g), "{nome}: G {:?}", enc.origem);
        let eixo = enc
            .eixo(pedido.raio_eixo_cm, pedido.diametro_cm)
            .expect(nome);
        assert!(
            perto(eixo.comprimento_cm, e.comprimento),
            "{nome}: C {}",
            eixo.comprimento_cm
        );
        let pts = enc
            .polilinha_cm(
                pedido.raio_eixo_cm,
                pedido.diametro_cm,
                10.0_f64.to_radians(),
            )
            .expect(nome);
        let fim = pts.last().expect(nome);
        assert!(perto_ponto(*fim, e.fim), "{nome}: fim {fim:?}");
    }

    #[test]
    fn r2_01_e_r2_02_perna_do_meio_que_nao_cabe_da_nao_cabe() {
        // Revisão I1: com |A_j − A_{j−1}| a perna do meio saía positiva (+31) e o erro não vinha.
        let fina = parede_fina();
        let r01 = PedidoEncosto {
            ponta_inicio: Ponta::Cota(56.0),
            ponta_fim: Ponta::Cota(56.0),
            ..base(0, 3, 20.0, 1.0, 5.0)
        };
        assert_eq!(encostar(&fina, &r01).err(), Some(ErroEncosto::NaoCabe));
        let r02 = PedidoEncosto {
            ponta_inicio: Ponta::Cota(56.0),
            ponta_fim: Ponta::Cota(56.0),
            ..base(0, 3, 5.0, 1.25, 5.0)
        };
        assert_eq!(encostar(&fina, &r02).err(), Some(ErroEncosto::NaoCabe));
    }

    #[test]
    fn r2_03_u_na_parede_fina_com_cobrimento_pequeno_cabe() {
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(56.0),
            ponta_fim: Ponta::Cota(56.0),
            ..base(0, 3, 2.0, 1.0, 3.0)
        };
        confere_r2(
            "R2-03",
            &parede_fina(),
            pedido,
            &CasoR2 {
                cotas: &[56.0, 6.0, 56.0],
                desvios_graus: &[90.0, 90.0],
                ganchos: [None, None],
                g: (342.0, 2.5),
                comprimento: 114.283185,
                fim: (342.0, 7.5),
            },
        );
    }

    #[test]
    fn r2_04_u_no_trapezio_com_cantos_diferentes() {
        // Cantos de 116,57° e 63,43°: mata R07 (lado do meio com o desvio errado).
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(60.0),
            ponta_fim: Ponta::Cota(50.0),
            ..base(0, 3, 5.0, 1.25, 5.0)
        };
        confere_r2(
            "R2-04",
            &trapezio(),
            pedido,
            &CasoR2 {
                cotas: &[60.0, 97.919160, 50.0],
                desvios_graus: &[116.565051, 63.434949],
                ganchos: [None, None],
                g: (129.205931, 5.625),
                comprimento: 205.542335,
                fim: (96.909830, 94.375),
            },
        );
    }

    #[test]
    fn r2_05_u_invertido_no_trapezio_com_gancho_de_fim() {
        // Mata R08 (último lado com o desvio do 1º canto) e R01 (gancho de fim sem o sinal σ).
        let pedido = PedidoEncosto {
            primeiro: 2,
            inverter: true,
            ponta_inicio: Ponta::Cota(50.0),
            ponta_fim: Ponta::Cota(60.0),
            gancho_fim: gancho(90.0, 10.0),
            ..base(2, 3, 5.0, 1.25, 5.0)
        };
        confere_r2(
            "R2-05",
            &trapezio(),
            pedido,
            &CasoR2 {
                cotas: &[50.0, 97.919160, 60.0],
                desvios_graus: &[-63.434949, -116.565051],
                ganchos: [None, Some((-90.0, 10.0))],
                g: (96.909830, 94.375),
                comprimento: 217.057822,
                fim: (129.830931, 19.375),
            },
        );
    }

    #[test]
    fn r2_05b_u_no_trapezio_com_ponta_de_fim_no_cobrimento() {
        // Caso extra (não está em casos_r2.txt): R2-05 digita a cota de fim, então não passa pela
        // conta do último lado. Aqui a ponta de fim é no cobrimento, com o canto de 63,43° no fim:
        // mata R08 (último lado com o desvio do 1º canto). Valores do protótipo encosto.py.
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(60.0),
            ..base(0, 3, 5.0, 1.25, 5.0)
        };
        confere_r2(
            "R2-05b",
            &trapezio(),
            pedido,
            &CasoR2 {
                cotas: &[60.0, 97.919160, 141.909830],
                desvios_graus: &[116.565051, 63.434949],
                ganchos: [None, None],
                g: (129.205931, 5.625),
                comprimento: 297.452165,
                fim: (5.0, 94.375),
            },
        );
    }

    #[test]
    fn r2_06_l_horario_com_gancho_de_fim_de_135() {
        let horaria = parede_horaria();
        let pedido = PedidoEncosto {
            primeiro: 1,
            n_lados: 2,
            ponta_inicio: Ponta::Cota(20.0),
            ponta_fim: Ponta::Cota(100.0),
            gancho_fim: gancho(135.0, 4.0),
            ..base(1, 2, 5.0, 1.0, 5.0)
        };
        confere_r2(
            "R2-06",
            &horaria,
            pedido,
            &CasoR2 {
                cotas: &[20.0, 100.0],
                desvios_graus: &[-90.0],
                ganchos: [None, Some((-135.0, 4.0))],
                g: (394.5, 25.0),
                comprimento: 125.280972,
                fim: (299.207107, 13.449747),
            },
        );
    }

    #[test]
    fn r2_07_u_em_utm_com_pernas_56() {
        // Coordenadas de UTM (cm): a área e as cotas não podem perder precisão (revisão M1).
        let utm: Vec<Ponto2> = parede()
            .iter()
            .map(|v| p(65_000_000.0 + v.x, 700_000_000.0 + v.y))
            .collect();
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(56.0),
            ponta_fim: Ponta::Cota(56.0),
            ..base(0, 3, 5.0, 1.25, 5.0)
        };
        confere_r2(
            "R2-07",
            &utm,
            pedido,
            &CasoR2 {
                cotas: &[56.0, 20.0, 56.0],
                desvios_graus: &[90.0, 90.0],
                ganchos: [None, None],
                g: (65_000_339.0, 700_000_005.625),
                comprimento: 126.280972,
                fim: (65_000_339.0, 700_000_024.375),
            },
        );
    }

    #[test]
    fn area_de_fatia_fina_em_utm_e_valida_e_anti_horaria() {
        // Fatia 10 × 0,01 cm longe da origem: em coordenadas absolutas o produto perde a área.
        let fatia = [
            p(65_000_000.0, 700_000_000.0),
            p(65_000_010.0, 700_000_000.0),
            p(65_000_010.0, 700_000_000.01),
            p(65_000_000.0, 700_000_000.01),
        ];
        let (_, ccw) = limpar_contorno(&fatia).expect("fatia em UTM");
        assert!(ccw);
    }

    #[test]
    fn folga_com_vertice_na_altura_do_reentrante_fica_dentro() {
        // Vértice (10; 30), na altura do canto reentrante (30; 30) da forma em L, está dentro da
        // perna. Com a regra `>=` num só lado, sairia «fora» (revisão R15).
        let polilinha = [p(10.0, 30.0), p(10.0, 100.0)];
        let f = folga_minima_cm(&forma_em_l(), &polilinha).expect("L");
        assert!(f.is_some_and(|v| perto(v, 10.0)), "{f:?}");
    }

    #[test]
    fn gancho_de_fim_acompanha_o_sentido_de_dentro() {
        // Contorno horário: o gancho de FIM também sai negativo (revisão R01).
        let pedido = PedidoEncosto {
            gancho_fim: gancho(90.0, 10.0),
            ..base(3, 1, 5.0, 1.25, 5.0)
        };
        let enc = encostar(&parede_horaria(), &pedido).expect("horário");
        let g = enc.receita.gancho_fim.expect("gancho de fim");
        assert!(
            perto(g.desvio_rad.to_degrees(), -90.0),
            "{}",
            g.desvio_rad.to_degrees()
        );
    }

    #[test]
    fn distribuir_quantidade_com_d_negativo_na_tolerancia_nao_da_passo_negativo() {
        // D = 10,99995 − 10 − 1 = −0,00005: dentro da tolerância, vale zero. Com Quantidade(2),
        // o passo seria D/(n−1) = −0,00005 se faltasse o `max(0)` (revisão R14).
        let d = distribuir(10.99995, 5.0, 1.0, RegraDistribuicao::Quantidade(2)).expect("cabe");
        assert_eq!(d.n, 2);
        assert!(perto(d.passo_cm, 0.0), "{}", d.passo_cm);
    }

    #[test]
    fn distribuir_teto_de_barras() {
        // Espaçamento minúsculo: 9,89 milhões de barras, acima de MAX_BARRAS_CONJUNTO.
        assert_eq!(
            distribuir(1000.0, 5.0, 1.0, RegraDistribuicao::Espacamento(0.0001)).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        assert_eq!(
            distribuir(1000.0, 5.0, 1.0, RegraDistribuicao::Quantidade(10_001)).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        let no_teto = distribuir(1000.0, 5.0, 1.0, RegraDistribuicao::Quantidade(10_000));
        assert_eq!(no_teto.map(|d| d.n), Ok(10_000));
    }

    #[test]
    fn distribuir_teto_na_borda_exata_pelo_espacamento() {
        // Revisão N05 (rodada 3): D = 1000 − 10 − 1 = 989. Com s = 989/9999 são 9999 vãos, n = 10 000
        // (cabe no teto). Com s = 989/10000 seriam 10 001 barras: ValorInvalido.
        let no_teto = distribuir(
            1000.0,
            5.0,
            1.0,
            RegraDistribuicao::Espacamento(989.0 / 9999.0),
        );
        assert_eq!(no_teto.map(|d| d.n), Ok(10_000));
        assert_eq!(
            distribuir(
                1000.0,
                5.0,
                1.0,
                RegraDistribuicao::Espacamento(989.0 / 10_000.0)
            )
            .err(),
            Some(ErroEncosto::ValorInvalido)
        );
    }

    #[test]
    fn r2_08_u_na_parede_fina_com_cobrimento_45_nao_cabe() {
        // Revisão M-N1 (rodada 3): o eixo do meio tem comprimento 0. A projeção com sinal do lado do
        // meio não passa de tol::COMPRIMENTO: NaoCabe, e não uma cota positiva que o motor recusa.
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(56.0),
            ponta_fim: Ponta::Cota(56.0),
            ..base(0, 3, 4.5, 1.0, 3.0)
        };
        assert_eq!(
            encostar(&parede_fina(), &pedido).err(),
            Some(ErroEncosto::NaoCabe)
        );
    }

    #[test]
    fn r2_09_u_na_parede_fina_com_cobrimento_4_trecho_curto_no_meio() {
        // O eixo do meio tem 1 cm: a cota sai positiva (2), e o motor recusa o trecho reto do meio (−3).
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(56.0),
            ponta_fim: Ponta::Cota(56.0),
            ..base(0, 3, 4.0, 1.0, 3.0)
        };
        assert_eq!(
            encostar(&parede_fina(), &pedido).err(),
            Some(ErroEncosto::Formato(ErroFormato::TrechoCurto { indice: 1 }))
        );
    }

    /// Parede de pé: 10 cm de espessura, 400 de altura (R2-10).
    fn parede_de_pe() -> Vec<Ponto2> {
        vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 400.0), p(0.0, 400.0)]
    }

    #[test]
    fn r2_10_l_com_a_primeira_perna_no_cobrimento_trecho_curto() {
        // Projeção do 1º lado: 0,5 cm. A cota 1,0 é positiva, e o motor recusa o trecho 0 (−1,5).
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cobrimento,
            ponta_fim: Ponta::Cota(56.0),
            ..base(0, 2, 4.5, 1.0, 3.0)
        };
        assert_eq!(
            encostar(&parede_de_pe(), &pedido).err(),
            Some(ErroEncosto::Formato(ErroFormato::TrechoCurto { indice: 0 }))
        );
    }

    #[test]
    fn primeiro_lado_que_nao_cabe_da_nao_cabe() {
        // Revisão M-N1 (rodada 3). Com cobrimento 5 a projeção do 1º lado é −0,5 cm, e o resultado é
        // NaoCabe. Com 4,875 a projeção é −0,25: a cota 0,25 sairia positiva sem o teste, e o erro
        // seria do motor (este caso mata o mutante que tira o teste).
        for cobr in [5.0, 4.875] {
            let pedido = PedidoEncosto {
                ponta_inicio: Ponta::Cobrimento,
                ponta_fim: Ponta::Cota(56.0),
                ..base(0, 2, cobr, 1.0, 3.0)
            };
            assert_eq!(
                encostar(&parede_de_pe(), &pedido).err(),
                Some(ErroEncosto::NaoCabe),
                "cobrimento {cobr}"
            );
        }
    }

    #[test]
    fn ultimo_lado_que_nao_cabe_da_nao_cabe() {
        // Quadrado 10 × 10, L de 2 lados, fim no cobrimento, cobrimento 4,875: a projeção do último
        // lado é −0,25 cm e a sobra (0,5) deixaria a cota positiva (0,25). Com o teste: NaoCabe.
        let quadrado = vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)];
        let pedido = PedidoEncosto {
            ponta_inicio: Ponta::Cota(56.0),
            ponta_fim: Ponta::Cobrimento,
            ..base(0, 2, 4.875, 1.0, 3.0)
        };
        assert_eq!(
            encostar(&quadrado, &pedido).err(),
            Some(ErroEncosto::NaoCabe)
        );
    }

    /// Esperado de um caso de `pela_linha` (`prototipo/casos_linha.txt`, 6 casas).
    struct EsperadoLinha {
        cotas: &'static [f64],
        desvios_graus: &'static [f64],
        dir: (f64, f64),
        comprimento: f64,
        fim_local: (f64, f64),
        tolerancia: f64,
    }

    fn linha_de(pontos: &[(f64, f64)]) -> Vec<Ponto2> {
        pontos.iter().map(|(x, y)| p(*x, *y)).collect()
    }

    /// Ponta final do eixo no plano local (último segmento).
    fn fim_do_eixo(enc: &Encosto, raio: f64, diametro: f64) -> Ponto2 {
        use aco_catalogo::formato::Segmento;
        let eixo = enc.eixo(raio, diametro).expect("eixo");
        match eixo.segmentos.last() {
            Some(Segmento::Reta { p1, .. }) | Some(Segmento::Arco { p1, .. }) => *p1,
            None => panic!("eixo sem segmentos"),
        }
    }

    fn confere_linha(
        nome: &str,
        pontos: &[(f64, f64)],
        raio: f64,
        diametro: f64,
        e: &EsperadoLinha,
    ) {
        let enc = pela_linha(&linha_de(pontos), raio, diametro).expect(nome);
        let t = e.tolerancia;
        let r = &enc.receita;
        assert_eq!(r.cotas_cm.len(), e.cotas.len(), "{nome}: nº de cotas");
        for (obtido, esperado) in r.cotas_cm.iter().zip(e.cotas) {
            assert!(
                (obtido - esperado).abs() <= t,
                "{nome}: cota {obtido} != {esperado}"
            );
        }
        assert_eq!(
            r.desvios_rad.len(),
            e.desvios_graus.len(),
            "{nome}: nº de desvios"
        );
        for (obtido, esperado) in r.desvios_rad.iter().zip(e.desvios_graus) {
            let graus = obtido.to_degrees();
            assert!(
                (graus - esperado).abs() <= t,
                "{nome}: desvio {graus} != {esperado}"
            );
        }
        assert!(
            (enc.direcao.x - e.dir.0).abs() <= t && (enc.direcao.y - e.dir.1).abs() <= t,
            "{nome}: direção"
        );
        let g = pontos.first().copied().unwrap_or((f64::NAN, f64::NAN));
        assert!(
            (enc.origem.x - g.0).abs() <= t && (enc.origem.y - g.1).abs() <= t,
            "{nome}: origem"
        );
        let c = enc.eixo(raio, diametro).expect(nome).comprimento_cm;
        assert!(
            (c - e.comprimento).abs() <= t,
            "{nome}: C {c} != {}",
            e.comprimento
        );
        let fim = fim_do_eixo(&enc, raio, diametro);
        assert!(
            (fim.x - e.fim_local.0).abs() <= t && (fim.y - e.fim_local.1).abs() <= t,
            "{nome}: fim {fim:?} != {:?}",
            e.fim_local
        );
    }

    #[test]
    fn pela_linha_confere_os_9_casos_do_prototipo() {
        let a86 = 420.0 + 45.0 * 86f64.to_radians().cos();
        let b86 = 45.0 * 86f64.to_radians().sin();
        let a120 = 200.0 + 100.0 * 120f64.to_radians().cos();
        let b120 = 100.0 * 120f64.to_radians().sin();
        confere_linha(
            "reta_inclinada",
            &[(10.0, 20.0), (310.0, 420.0)],
            3.75,
            1.25,
            &EsperadoLinha {
                cotas: &[500.0],
                desvios_graus: &[],
                dir: (0.6, 0.8),
                comprimento: 500.0,
                fim_local: (500.0, 0.0),
                tolerancia: 1e-5,
            },
        );
        confere_linha(
            "l_90",
            &[(0.0, 0.0), (300.0, 0.0), (300.0, 50.0)],
            9.0,
            2.0,
            &EsperadoLinha {
                cotas: &[301.0, 51.0],
                desvios_graus: &[90.0],
                dir: (1.0, 0.0),
                comprimento: 346.137167,
                fim_local: (300.0, 50.0),
                tolerancia: 1e-5,
            },
        );
        confere_linha(
            "l_86",
            &[(0.0, 0.0), (420.0, 0.0), (a86, b86)],
            3.75,
            1.25,
            &EsperadoLinha {
                cotas: &[420.582822, 45.582822],
                desvios_graus: &[86.0],
                dir: (1.0, 0.0),
                comprimento: 463.634824,
                fim_local: (423.139041, 44.890382),
                tolerancia: 1e-5,
            },
        );
        confere_linha(
            "l_120_agudo",
            &[(0.0, 0.0), (200.0, 0.0), (a120, b120)],
            4.8,
            1.6,
            &EsperadoLinha {
                cotas: &[197.286156, 97.286156],
                desvios_graus: &[120.0],
                dir: (1.0, 0.0),
                comprimento: 293.425409,
                fim_local: (150.0, 86.602540),
                tolerancia: 1e-5,
            },
        );
        confere_linha(
            "quatro_lados",
            &[
                (0.0, 0.0),
                (0.0, -44.0),
                (177.0, -44.0),
                (177.0, 96.0),
                (127.0, 96.0),
            ],
            9.0,
            2.0,
            &EsperadoLinha {
                cotas: &[45.0, 179.0, 142.0, 51.0],
                desvios_graus: &[90.0, 90.0, 90.0],
                dir: (0.0, -1.0),
                comprimento: 399.411501,
                fim_local: (-96.0, 127.0),
                tolerancia: 1e-5,
            },
        );
        confere_linha(
            "cinco_lados",
            &[
                (0.0, 0.0),
                (0.0, -32.0),
                (177.0, -32.0),
                (177.0, 36.0),
                (103.0, 36.0),
                (103.0, -228.0),
            ],
            9.0,
            2.0,
            &EsperadoLinha {
                cotas: &[33.0, 179.0, 70.0, 76.0, 265.0],
                desvios_graus: &[90.0, 90.0, 90.0, 90.0],
                dir: (0.0, -1.0),
                comprimento: 599.548668,
                fim_local: (228.0, 103.0),
                tolerancia: 1e-5,
            },
        );
        confere_linha(
            "z_sinais_trocados",
            &[(0.0, 0.0), (100.0, 0.0), (130.0, 30.0), (230.0, 30.0)],
            3.0,
            1.0,
            &EsperadoLinha {
                cotas: &[100.207107, 42.84062, 100.207107],
                desvios_graus: &[45.0, -45.0],
                dir: (1.0, 0.0),
                comprimento: 242.168233,
                fim_local: (230.0, 30.0),
                tolerancia: 1e-5,
            },
        );
        confere_linha(
            "repetido_e_alinhado",
            &[
                (0.0, 0.0),
                (0.0, 0.0),
                (100.0, 0.0),
                (300.0, 0.0),
                (300.0, 50.0),
                (300.0, 50.0),
            ],
            9.0,
            2.0,
            &EsperadoLinha {
                cotas: &[301.0, 51.0],
                desvios_graus: &[90.0],
                dir: (1.0, 0.0),
                comprimento: 346.137167,
                fim_local: (300.0, 50.0),
                tolerancia: 1e-5,
            },
        );
        confere_linha(
            "utm",
            &[
                (65_000_000.0, 700_000_000.0),
                (65_000_000.0, 699_999_956.0),
                (65_000_177.0, 699_999_956.0),
                (65_000_177.0, 700_000_096.0),
            ],
            9.0,
            2.0,
            &EsperadoLinha {
                cotas: &[45.0, 179.0, 141.0],
                desvios_graus: &[90.0, 90.0],
                dir: (0.0, -1.0),
                comprimento: 353.274334,
                fim_local: (-96.0, 177.0),
                tolerancia: 1e-4,
            },
        );
    }

    #[test]
    fn pela_linha_invertida_troca_cotas_e_sinais() {
        let ida = [
            (0.0, 0.0),
            (0.0, -44.0),
            (177.0, -44.0),
            (177.0, 96.0),
            (127.0, 96.0),
        ];
        let volta: Vec<Ponto2> = linha_de(&ida).into_iter().rev().collect();
        let direta = pela_linha(&linha_de(&ida), 9.0, 2.0).expect("ida");
        let invertida = pela_linha(&volta, 9.0, 2.0).expect("volta");
        let cotas_ida = &direta.receita.cotas_cm;
        let cotas_volta = &invertida.receita.cotas_cm;
        assert_eq!(cotas_ida.len(), cotas_volta.len());
        for (a, b) in cotas_ida.iter().rev().zip(cotas_volta) {
            assert!((a - b).abs() <= 1e-9, "cota {a} != {b}");
        }
        for (a, b) in direta
            .receita
            .desvios_rad
            .iter()
            .rev()
            .zip(&invertida.receita.desvios_rad)
        {
            assert!((a + b).abs() <= 1e-9, "desvio {a} não é o oposto de {b}");
        }
        let c_ida = direta.eixo(9.0, 2.0).expect("eixo").comprimento_cm;
        let c_volta = invertida.eixo(9.0, 2.0).expect("eixo").comprimento_cm;
        assert!((c_ida - c_volta).abs() <= 1e-9);
        assert!(direta.dentro_a_esquerda);
        assert!(!invertida.dentro_a_esquerda);
        let reta = pela_linha(&linha_de(&[(0.0, 0.0), (5.0, 0.0)]), 3.0, 1.0).expect("reta");
        assert!(reta.dentro_a_esquerda);
    }

    #[test]
    fn pela_linha_limpeza_de_ponto_e_de_vertice_nos_limites() {
        // Ponto a exatamente 1e-4 do anterior sai (distância inclusiva); a 1,01e-4 fica.
        let sai = pela_linha(
            &linha_de(&[(0.0, 0.0), (0.0, 1e-4), (100.0, 0.0)]),
            9.0,
            2.0,
        )
        .expect("ponto a 1e-4");
        assert!(sai.receita.desvios_rad.is_empty());
        assert_eq!(sai.receita.cotas_cm.len(), 1);
        let fica = pela_linha(
            &linha_de(&[(0.0, 0.0), (0.0, 1.01e-4), (100.0, 0.0)]),
            9.0,
            2.0,
        )
        .expect("ponto a 1,01e-4");
        assert_eq!(fica.receita.desvios_rad.len(), 1);
        // Vértice a até 1e-4 cm da reta sai, a 1,01e-4 fica; o lado mais curto (50) é que mede.
        for (y, desvios) in [(0.99e-4, 0), (1.01e-4, 1), (-0.99e-4, 0), (-1.01e-4, 1)] {
            for pontos in [
                [(0.0, 0.0), (100.0, 0.0), (150.0, y)],
                [(150.0, y), (100.0, 0.0), (0.0, 0.0)],
            ] {
                let enc = pela_linha(&linha_de(&pontos), 9.0, 2.0).expect("quase alinhado");
                assert_eq!(enc.receita.desvios_rad.len(), desvios, "y = {y}");
            }
        }
        // Em lado de 10 km a régua é a do ângulo: 5e-10 rad (5e-4 cm) sai, 2e-9 fica.
        for (y, desvios) in [(5e-4, 0), (2e-3, 1)] {
            let linha = linha_de(&[(0.0, 0.0), (1e6, 0.0), (2e6, y)]);
            let enc = pela_linha(&linha, 9.0, 2.0).expect("lado longo");
            assert_eq!(enc.receita.desvios_rad.len(), desvios, "y = {y}");
        }
        // A volta usa a mesma régua: 5e-10 rad de 180° em lado de 10 km é volta; 2e-9, não.
        let quase_volta = |y: f64| linha_de(&[(0.0, 0.0), (1e6, 0.0), (0.0, y)]);
        assert_eq!(
            pela_linha(&quase_volta(5e-4), 9.0, 2.0).err(),
            Some(ErroEncosto::LadosInvalidos)
        );
        assert!(pela_linha(&quase_volta(2e-3), 9.0, 2.0).is_ok());
    }

    #[test]
    fn pela_linha_curva_suave_de_muitos_vertices_nao_vira_corda() {
        // 1000 lados de 1 cm, cada um 5e-5 rad depois do anterior (0,5e-4 cm, abaixo da régua): a flecha é de
        // ~6 cm. O alinhamento é medido do último vértice GUARDADO, e a linha limpa não larga a original.
        let mut pontos = vec![p(0.0, 0.0)];
        for k in 0..1000 {
            let t = 5e-5 * f64::from(k);
            let u = pontos[pontos.len() - 1];
            pontos.push(p(u.x + t.cos(), u.y + t.sin()));
        }
        let limpa = limpar_linha(&pontos);
        assert!(limpa.len() > 2);
        for q in &pontos {
            let i = limpa
                .partition_point(|v| v.x <= q.x)
                .clamp(1, limpa.len() - 1);
            let (a, b) = (limpa[i - 1], limpa[i]);
            let d = (b - a).vetorial(*q - a).abs() / a.distancia(b);
            assert!(d <= 1e-3, "{q:?} a {d} cm da linha limpa");
        }
    }

    #[test]
    fn pela_linha_reta_inclinada_em_utm_com_vertice_no_meio_tem_um_lado() {
        // Metros na UTM, como o desenho guarda: o vértice do meio cai a ~1e-7 cm da reta, e em parte dos
        // ângulos θ passa de 1e-9 rad. Com um vértice a mais, a barra reta teria outro N.
        let mut acima_do_angulo = 0;
        for k in 0..400 {
            let t = 0.0157 * f64::from(k);
            let ponto = |s: f64| {
                let (x, y) = (650_000.123 + s * t.cos(), 7_000_000.456 + s * t.sin());
                p(x * 100.0, y * 100.0)
            };
            let (a, b, c) = (ponto(0.0), ponto(0.4), ponto(1.5));
            acima_do_angulo += usize::from(angulo_do_canto(a, b, c).abs() > tol::ANGULO);
            let enc = pela_linha(&[a, b, c], 3.75, 1.25).expect("reta");
            assert_eq!(enc.receita.cotas_cm.len(), 1, "ângulo {t}");
            assert!((enc.receita.cotas_cm[0] - 150.0).abs() <= 1e-6);
            // Voltar sobre si mesma, com o mesmo ruído, é volta de 180°.
            assert_eq!(
                pela_linha(&[a, c, b], 3.75, 1.25).err(),
                Some(ErroEncosto::LadosInvalidos),
                "ângulo {t}"
            );
        }
        assert!(acima_do_angulo > 0, "o ruído da UTM não se reproduziu");
    }

    #[test]
    fn pela_linha_alinhados_em_sequencia_repetido_no_fim_e_laco() {
        // Quatro vértices alinhados seguidos e o último ponto repetido três vezes: L de 2 lados.
        let l = pela_linha(
            &linha_de(&[
                (0.0, 0.0),
                (10.0, 0.0),
                (20.0, 0.0),
                (30.0, 0.0),
                (40.0, 0.0),
                (300.0, 0.0),
                (300.0, 20.0),
                (300.0, 50.0),
                (300.0, 50.0),
                (300.0, 50.0),
            ]),
            9.0,
            2.0,
        )
        .expect("L sujo");
        assert_eq!(l.receita.cotas_cm.len(), 2);
        assert!((l.receita.cotas_cm[0] - 301.0).abs() <= 1e-9);
        assert!((l.receita.cotas_cm[1] - 51.0).abs() <= 1e-9);
        // Laço: a linha aberta volta ao 1º ponto e o cruza. É barra (o 1º e o último não se fundem).
        let laco = [
            (0.0, 0.0),
            (100.0, 0.0),
            (100.0, 60.0),
            (0.0, 60.0),
            (0.0, 0.0),
            (0.0, -40.0),
        ];
        let enc = pela_linha(&linha_de(&laco), 9.0, 2.0).expect("laço");
        assert_eq!(enc.receita.cotas_cm.len(), 4);
        assert!((enc.receita.cotas_cm[3] - 101.0).abs() <= 1e-9);
        let fim = fim_do_eixo(&enc, 9.0, 2.0);
        assert!(
            fim.x.abs() <= 1e-9 && (fim.y + 40.0).abs() <= 1e-9,
            "{fim:?}"
        );
    }

    #[test]
    fn pela_linha_o_eixo_acaba_no_ultimo_vertice_com_desvios_de_qualquer_angulo() {
        // Propriedade: sem gancho, a ponta do eixo é o último vértice, com desvios dos dois sinais, abaixo e
        // acima de 90°. Lados de 200 a 300 cm cabem nas dobras.
        for k in 0..200 {
            let mut direcao = 0.03 * f64::from(k);
            let mut pontos = vec![p(65_000_000.0, 700_000_000.0)];
            for (i, graus) in [35.0, -140.0, 90.0, 125.0, -60.0].into_iter().enumerate() {
                let ultimo = pontos[i];
                let lado = 200.0 + f64::from((k * 7 + i as i32 * 31) % 100);
                pontos.push(p(
                    ultimo.x + lado * direcao.cos(),
                    ultimo.y + lado * direcao.sin(),
                ));
                direcao += f64::to_radians(graus);
            }
            let enc = pela_linha(&pontos, 9.0, 2.0).expect("linha");
            assert_eq!(enc.receita.desvios_rad.len(), 4);
            assert!((enc.receita.desvios_rad[1].to_degrees() + 140.0).abs() <= 1e-6);
            let fim = fim_do_eixo(&enc, 9.0, 2.0);
            let (d, g) = (enc.direcao, enc.origem);
            let real = p(
                g.x + fim.x * d.x - fim.y * d.y,
                g.y + fim.x * d.y + fim.y * d.x,
            );
            let ultimo = pontos[5];
            assert!(real.distancia(ultimo) <= 1e-5, "{real:?} x {ultimo:?}");
        }
    }

    #[test]
    fn pela_linha_volta_e_poucos_pontos_sao_lados_invalidos() {
        let r = 9.0;
        let d = 2.0;
        for pontos in [
            vec![(0.0, 0.0), (100.0, 0.0), (0.0, 0.0)],
            vec![(0.0, 0.0), (100.0, 0.0), (-100.0, 1e-7)],
            vec![(0.0, 0.0), (100.0, 0.0), (100.0, 0.0), (0.0, 0.0)],
            vec![(1.0, 1.0), (1.0, 1.0)],
            vec![(1.0, 1.0)],
            vec![],
        ] {
            assert_eq!(
                pela_linha(&linha_de(&pontos), r, d).err(),
                Some(ErroEncosto::LadosInvalidos),
                "{pontos:?}"
            );
        }
    }

    #[test]
    fn pela_linha_valores_nao_finitos_ou_nao_positivos_sao_valor_invalido() {
        let linha = linha_de(&[(0.0, 0.0), (100.0, 0.0)]);
        assert_eq!(
            pela_linha(&linha, 0.0, 2.0).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        assert_eq!(
            pela_linha(&linha, -1.0, 2.0).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        assert_eq!(
            pela_linha(&linha, 9.0, 0.0).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        assert_eq!(
            pela_linha(&linha, 9.0, -2.0).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        assert_eq!(
            pela_linha(&linha, f64::NAN, 2.0).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        assert_eq!(
            pela_linha(&linha, 9.0, f64::INFINITY).err(),
            Some(ErroEncosto::ValorInvalido)
        );
        let torta = vec![p(0.0, 0.0), p(f64::NAN, 0.0)];
        assert_eq!(
            pela_linha(&torta, 9.0, 2.0).err(),
            Some(ErroEncosto::ValorInvalido)
        );
    }

    #[test]
    fn pela_linha_lado_curto_so_falha_ao_montar_o_eixo() {
        // 1º lado de 3 cm com canto de 120° (Ø1,6, raio 4,8): a cota sai positiva (0,286), mas o trecho
        // reto do eixo sai negativo. A linha é aceita; o motor recusa ao montar o eixo.
        let linha = linha_de(&[(0.0, 0.0), (3.0, 0.0), (-47.0, 86.602_540_378_443_86)]);
        let enc = pela_linha(&linha, 4.8, 1.6).expect("aceita a linha");
        assert!(enc.receita.cotas_cm.first().is_some_and(|c| *c > 0.0));
        assert!(matches!(
            enc.eixo(4.8, 1.6),
            Err(ErroEncosto::Formato(ErroFormato::TrechoCurto { .. }))
        ));
    }

    #[test]
    fn pela_linha_do_eixo_do_encostar_da_a_mesma_receita_do_l() {
        // Pilar 40 × 60, L de 2 lados, cobrimento 3, Ø2, raio 9: o eixo tem cantos em (3,4), (36,4) e (36,57).
        let enc = encostar(&pilar(), &base(0, 2, 3.0, 2.0, 8.0)).expect("encostar");
        let linha = [p(3.0, 4.0), p(36.0, 4.0), p(36.0, 57.0)];
        let pela = pela_linha(&linha, 9.0, 2.0).expect("pela linha");
        assert_eq!(pela.receita.cotas_cm.len(), enc.receita.cotas_cm.len());
        for (a, b) in pela.receita.cotas_cm.iter().zip(&enc.receita.cotas_cm) {
            assert!((a - b).abs() <= 1e-9, "cota {a} != {b}");
        }
        for (a, b) in pela
            .receita
            .desvios_rad
            .iter()
            .zip(&enc.receita.desvios_rad)
        {
            assert!((a - b).abs() <= 1e-9, "desvio {a} != {b}");
        }
        assert!(perto_ponto(pela.origem, (3.0, 4.0)));
        assert!(perto_ponto(enc.origem, (3.0, 4.0)));
    }
}

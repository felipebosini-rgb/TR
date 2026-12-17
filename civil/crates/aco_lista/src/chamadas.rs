//! Corte de armaduras, agrupamento automático de chamadas, formatação de
//! etiquetas de detalhe e geração de coordenadas para detalhes dobrados.
//!
//! Módulo puro em `std`, sem dependências de UI ou CAD.

use std::collections::BTreeMap;
use std::fmt;

use aco_catalogo::Bitola;
use civil_base::tol;

use crate::{PosicaoLista, normalizar_formato};

/// Erros de validação do módulo de chamadas e detalhes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroChamada {
    /// Plano de corte com vetores nulos, não finitos ou profundidade não positiva.
    PlanoInvalido,
    /// Raio de agrupamento não finito ou não positivo.
    RaioInvalido,
    /// Dimensão ou escala inválida para geração de detalhe dobrado.
    EscalaOuCotaInvalida,
}

impl fmt::Display for ErroChamada {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlanoInvalido => write!(
                f,
                "plano de corte inválido: vetores devem ser finitos e não nulos e profundidade > 0"
            ),
            Self::RaioInvalido => {
                write!(f, "raio de agrupamento inválido: deve ser finito e > 0")
            }
            Self::EscalaOuCotaInvalida => {
                write!(f, "escala ou cota inválida: deve ser finita e > 0")
            }
        }
    }
}

impl std::error::Error for ErroChamada {}

/// Barra de armadura no espaço 3D (segmento reto entre `inicio` e `fim`, em metros).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Barra3D {
    /// Número da posição (`N1..Nn`).
    pub pos: u32,
    /// Extremidade inicial `[x, y, z]`.
    pub inicio: [f64; 3],
    /// Extremidade final `[x, y, z]`.
    pub fim: [f64; 3],
    /// Diâmetro nominal da barra em milímetros.
    pub diametro_mm: f64,
}

/// Plano de corte com profundidade de visão para projeção 2D das armaduras.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanoCorte {
    /// Ponto de origem do plano no espaço 3D.
    pub origem: [f64; 3],
    /// Vetor unitário normal ao plano (sentido positivo da profundidade de visão).
    pub normal: [f64; 3],
    /// Vetor unitário do eixo horizontal 2D no plano.
    pub eixo_u: [f64; 3],
    /// Vetor unitário do eixo vertical 2D no plano.
    pub eixo_v: [f64; 3],
    /// Profundidade de visão a partir do plano, em metros (`> 0`).
    pub profundidade: f64,
}

fn vec_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn vec_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vec_norm(a: [f64; 3]) -> f64 {
    vec_dot(a, a).sqrt()
}

fn vec_finito(a: [f64; 3]) -> bool {
    a[0].is_finite() && a[1].is_finite() && a[2].is_finite()
}

fn normalizar(a: [f64; 3]) -> Result<[f64; 3], ErroChamada> {
    if !vec_finito(a) {
        return Err(ErroChamada::PlanoInvalido);
    }
    let n = vec_norm(a);
    if tol::nulo_comprimento(n) {
        return Err(ErroChamada::PlanoInvalido);
    }
    Ok([a[0] / n, a[1] / n, a[2] / n])
}

impl PlanoCorte {
    /// Cria e valida um plano de corte normalizando seus eixos.
    pub fn novo(
        origem: [f64; 3],
        normal: [f64; 3],
        eixo_u: [f64; 3],
        eixo_v: [f64; 3],
        profundidade: f64,
    ) -> Result<Self, ErroChamada> {
        if !vec_finito(origem) || !profundidade.is_finite() || profundidade <= 0.0 {
            return Err(ErroChamada::PlanoInvalido);
        }
        let n = normalizar(normal)?;
        let u = normalizar(eixo_u)?;
        let v = normalizar(eixo_v)?;
        Ok(Self {
            origem,
            normal: n,
            eixo_u: u,
            eixo_v: v,
            profundidade,
        })
    }

    /// Plano horizontal XY na cota `z`, olhando para `+Z` com `profundidade`.
    pub fn xy(z: f64, profundidade: f64) -> Result<Self, ErroChamada> {
        Self::novo(
            [0.0, 0.0, z],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            profundidade,
        )
    }

    /// Plano vertical XZ na coordenada `y`, olhando para `+Y` com `profundidade`.
    pub fn xz(y: f64, profundidade: f64) -> Result<Self, ErroChamada> {
        Self::novo(
            [0.0, y, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            profundidade,
        )
    }

    /// Plano vertical YZ na coordenada `x`, olhando para `+X` com `profundidade`.
    pub fn yz(x: f64, profundidade: f64) -> Result<Self, ErroChamada> {
        Self::novo(
            [x, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            profundidade,
        )
    }

    fn projetar_uv(&self, p: [f64; 3]) -> [f64; 2] {
        let rel = vec_sub(p, self.origem);
        [vec_dot(rel, self.eixo_u), vec_dot(rel, self.eixo_v)]
    }

    /// Projeta um conjunto de barras 3D no plano de corte dentro da profundidade de visão.
    ///
    /// Barras perpendiculares ao plano (cortadas) viram [`ElementoCorte::Ponto`]; barras no
    /// plano ou oblíquas dentro da profundidade viram [`ElementoCorte::Linha`].
    #[must_use]
    pub fn cortar(&self, barras: &[Barra3D]) -> Vec<ElementoCorte> {
        let mut saida = Vec::new();
        let folga = tol::COMPRIMENTO;

        for b in barras {
            if !vec_finito(b.inicio) || !vec_finito(b.fim) {
                continue;
            }
            let d0 = vec_dot(vec_sub(b.inicio, self.origem), self.normal);
            let d1 = vec_dot(vec_sub(b.fim, self.origem), self.normal);

            if (d0 < -folga && d1 < -folga)
                || (d0 > self.profundidade + folga && d1 > self.profundidade + folga)
            {
                continue;
            }

            // Recorta o segmento ao intervalo [0, profundidade] ao longo da normal.
            let mut t0 = 0.0_f64;
            let mut t1 = 1.0_f64;
            let dd = d1 - d0;
            if !tol::nulo_comprimento(dd) {
                let ta = (0.0 - d0) / dd;
                let tb = (self.profundidade - d0) / dd;
                let (t_min, t_max) = if ta < tb { (ta, tb) } else { (tb, ta) };
                t0 = t0.max(t_min);
                t1 = t1.min(t_max);
            }
            if t0 > t1 + folga {
                continue;
            }
            let t0 = t0.clamp(0.0, 1.0);
            let t1 = t1.clamp(0.0, 1.0);

            let p0 = [
                b.inicio[0] + t0 * (b.fim[0] - b.inicio[0]),
                b.inicio[1] + t0 * (b.fim[1] - b.inicio[1]),
                b.inicio[2] + t0 * (b.fim[2] - b.inicio[2]),
            ];
            let p1 = [
                b.inicio[0] + t1 * (b.fim[0] - b.inicio[0]),
                b.inicio[1] + t1 * (b.fim[1] - b.inicio[1]),
                b.inicio[2] + t1 * (b.fim[2] - b.inicio[2]),
            ];

            let uv0 = self.projetar_uv(p0);
            let uv1 = self.projetar_uv(p1);
            let comp_2d = ((uv1[0] - uv0[0]).powi(2) + (uv1[1] - uv0[1]).powi(2)).sqrt();

            if tol::nulo_comprimento(comp_2d) {
                saida.push(ElementoCorte::Ponto {
                    pos: b.pos,
                    centro: uv0,
                    diametro_mm: b.diametro_mm,
                });
            } else {
                saida.push(ElementoCorte::Linha {
                    pos: b.pos,
                    inicio: uv0,
                    fim: uv1,
                    diametro_mm: b.diametro_mm,
                });
            }
        }
        saida
    }
}

/// Representação 2D de uma barra após passar pelo plano de corte.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ElementoCorte {
    /// Barra cortada pelo plano (perpendicular), desenhada como ponto/círculo.
    Ponto {
        /// Posição da armadura.
        pos: u32,
        /// Centro 2D no plano de corte.
        centro: [f64; 2],
        /// Diâmetro nominal em mm.
        diametro_mm: f64,
    },
    /// Barra contida ou oblíqua no plano de corte, desenhada como linha.
    Linha {
        /// Posição da armadura.
        pos: u32,
        /// Extremidade inicial 2D no plano de corte.
        inicio: [f64; 2],
        /// Extremidade final 2D no plano de corte.
        fim: [f64; 2],
        /// Diâmetro nominal em mm.
        diametro_mm: f64,
    },
}

impl ElementoCorte {
    /// Número da posição da armadura.
    #[must_use]
    pub const fn pos(&self) -> u32 {
        match self {
            Self::Ponto { pos, .. } | Self::Linha { pos, .. } => *pos,
        }
    }

    /// Ponto de ancoragem 2D (centro do ponto ou ponto médio da linha).
    #[must_use]
    pub fn ancora(&self) -> [f64; 2] {
        match self {
            Self::Ponto { centro, .. } => *centro,
            Self::Linha { inicio, fim, .. } => {
                [0.5 * (inicio[0] + fim[0]), 0.5 * (inicio[1] + fim[1])]
            }
        }
    }
}

/// Chamada automática consolidada após agrupar barras vizinhas da mesma posição.
#[derive(Debug, Clone, PartialEq)]
pub struct ChamadaAgrupada {
    /// Identificador determinístico da chamada para carimbo XDATA (ex.: `"N60_1"`, `"N267_1"`).
    pub id_chamada: String,
    /// Número da posição.
    pub pos: u32,
    /// Quantidade de barras agrupadas nesta chamada.
    pub quantidade: usize,
    /// Texto da chamada (ex.: `"N60"` ou `"5N267"`).
    pub texto: String,
    /// Pontos de ancoragem das barras que compõem o grupo.
    pub ancoras: Vec<[f64; 2]>,
    /// Ponto padrão sugerido para o texto da chamada.
    pub ponto_texto: [f64; 2],
}

/// Formata o texto da chamada: `"N60"` para `1` barra e `"5N267"` para `5` barras.
#[must_use]
pub fn formatar_texto_chamada(pos: u32, quantidade: usize) -> String {
    if quantidade <= 1 {
        format!("N{pos}")
    } else {
        format!("{quantidade}N{pos}")
    }
}

fn dist2d(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Agrupa barras vizinhas da mesma posição dentro de `raio_agrupamento` (ligação simples).
///
/// Cada grupo recebe identificador determinístico `N{pos}_{indice}` (ordenado pela âncora
/// média) e texto no padrão `"N60"` (1 barra) ou `"5N267"` (várias barras).
pub fn agrupar_chamadas(
    elementos: &[ElementoCorte],
    raio_agrupamento: f64,
    deslocamento_texto: [f64; 2],
) -> Result<Vec<ChamadaAgrupada>, ErroChamada> {
    if !raio_agrupamento.is_finite() || raio_agrupamento <= 0.0 {
        return Err(ErroChamada::RaioInvalido);
    }
    if !deslocamento_texto[0].is_finite() || !deslocamento_texto[1].is_finite() {
        return Err(ErroChamada::EscalaOuCotaInvalida);
    }

    let mut por_pos: BTreeMap<u32, Vec<[f64; 2]>> = BTreeMap::new();
    for el in elementos {
        let a = el.ancora();
        if a[0].is_finite() && a[1].is_finite() {
            por_pos.entry(el.pos()).or_default().push(a);
        }
    }

    let mut chamadas = Vec::new();
    for (pos, pontos) in por_pos {
        let n = pontos.len();
        let mut visitado = vec![false; n];
        let mut grupos: Vec<Vec<[f64; 2]>> = Vec::new();

        for i in 0..n {
            if visitado.get(i).copied().unwrap_or(true) {
                continue;
            }
            if let Some(v) = visitado.get_mut(i) {
                *v = true;
            }
            let mut fila = vec![i];
            let mut grupo = Vec::new();
            let mut head = 0usize;
            while let Some(&atual) = fila.get(head) {
                head += 1;
                if let Some(&pa) = pontos.get(atual) {
                    grupo.push(pa);
                    for (j, &pb) in pontos.iter().enumerate() {
                        if !visitado.get(j).copied().unwrap_or(true)
                            && dist2d(pa, pb) <= raio_agrupamento + tol::COMPRIMENTO
                        {
                            if let Some(v) = visitado.get_mut(j) {
                                *v = true;
                            }
                            fila.push(j);
                        }
                    }
                }
            }
            grupos.push(grupo);
        }

        // Ordena grupos deterministicamente pelo centróide para estabilidade do id_chamada.
        grupos.sort_by(|ga, gb| {
            let ca = centroide(ga);
            let cb = centroide(gb);
            ca[0]
                .total_cmp(&cb[0])
                .then_with(|| ca[1].total_cmp(&cb[1]))
        });

        for (idx, ancoras) in grupos.into_iter().enumerate() {
            let c = centroide(&ancoras);
            let quantidade = ancoras.len();
            chamadas.push(ChamadaAgrupada {
                id_chamada: format!("N{pos}_{}", idx + 1),
                pos,
                quantidade,
                texto: formatar_texto_chamada(pos, quantidade),
                ancoras,
                ponto_texto: [c[0] + deslocamento_texto[0], c[1] + deslocamento_texto[1]],
            });
        }
    }

    Ok(chamadas)
}

fn centroide(pontos: &[[f64; 2]]) -> [f64; 2] {
    if pontos.is_empty() {
        return [0.0, 0.0];
    }
    let mut sx = 0.0;
    let mut sy = 0.0;
    for p in pontos {
        sx += p[0];
        sy += p[1];
    }
    let n = pontos.len() as f64;
    [sx / n, sy / n]
}

/// Formata a etiqueta de detalhe no padrão do escritório (ponto decimal).
///
/// Exemplo com espaçamento: `"N96 Ø12.5 mm C/15 cm C=500 cm"`.
/// Exemplo sem espaçamento: `"N96 Ø12.5 mm C=500 cm"`.
#[must_use]
pub fn formatar_etiqueta_detalhe(
    pos: u32,
    bitola: Bitola,
    espacamento_cm: Option<u32>,
    c_unt_cm: u32,
) -> String {
    let diam = bitola.texto_mm().replace(',', ".");
    match espacamento_cm {
        Some(esp) if esp > 0 => format!("N{pos} Ø{diam} mm C/{esp} cm C={c_unt_cm} cm"),
        _ => format!("N{pos} Ø{diam} mm C={c_unt_cm} cm"),
    }
}

/// Formato dobrado suportado para geração de detalhe em prancha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDobra {
    /// Barra reta com cota externa `a_cm`.
    Reta {
        /// Comprimento externo em cm.
        a_cm: u32,
    },
    /// Barra em L (uma dobra a 90°) com cotas externas `a_cm` e `b_cm`.
    L {
        /// Perna vertical em cm.
        a_cm: u32,
        /// Perna horizontal em cm.
        b_cm: u32,
    },
    /// Barra em U (duas dobras a 90°) com cotas externas `a_cm`, `b_cm` e `c_cm`.
    U {
        /// Perna esquerda em cm.
        a_cm: u32,
        /// Base horizontal em cm.
        b_cm: u32,
        /// Perna direita em cm.
        c_cm: u32,
    },
    /// Estribo retangular fechado com cotas `a_cm`, `b_cm` e dois ganchos `gancho_cm`.
    EstriboFechado {
        /// Largura externa em cm.
        a_cm: u32,
        /// Altura externa em cm.
        b_cm: u32,
        /// Comprimento de cada gancho em cm.
        gancho_cm: u32,
    },
}

impl TipoDobra {
    /// Infere o tipo de dobra a partir de uma [`PosicaoLista`].
    ///
    /// O formato passa por [`normalizar_formato`] e as letras das
    /// cotas são comparadas sem diferenciar maiúsculas. Devolve `None` quando o formato não é
    /// reconhecido ou falta cota obrigatória (A ou B): nenhuma cota é inventada.
    ///
    /// Códigos: `00`/`01`/`reta` (reta); `11`/`17`/`l` (L); `21`/`16`/`u` (U); `51`/`estribo`
    /// (estribo fechado).
    #[must_use]
    pub fn de_posicao(pos: &PosicaoLista) -> Option<Self> {
        let param = |letra: char| -> Option<u32> {
            pos.parametros_cm
                .iter()
                .find(|(l, _)| l.eq_ignore_ascii_case(&letra))
                .and_then(|(_, v)| u32::try_from(*v).ok())
                .filter(|&v| v > 0)
        };
        let formato = normalizar_formato(&pos.formato);
        let fmt = formato.as_str();
        if fmt.is_empty() || fmt == "00" || fmt == "01" || fmt.eq_ignore_ascii_case("reta") {
            return Some(Self::Reta {
                a_cm: param('A').unwrap_or(pos.c_unt_cm),
            });
        }
        if fmt == "11" || fmt == "17" || fmt.eq_ignore_ascii_case("l") {
            return Some(Self::L {
                a_cm: param('A')?,
                b_cm: param('B')?,
            });
        }
        if fmt == "21" || fmt == "16" || fmt.eq_ignore_ascii_case("u") {
            let a = param('A')?;
            let b = param('B')?;
            return Some(Self::U {
                a_cm: a,
                b_cm: b,
                c_cm: param('C').unwrap_or(a),
            });
        }
        if fmt == "51" || fmt.eq_ignore_ascii_case("estribo") {
            return Some(Self::EstriboFechado {
                a_cm: param('A')?,
                b_cm: param('B')?,
                gancho_cm: param('C').unwrap_or(0),
            });
        }
        None
    }
}

/// Cota externa associada a um trecho do detalhe dobrado.
#[derive(Debug, Clone, PartialEq)]
pub struct CotaExterna {
    /// Início da linha de cota.
    pub inicio: [f64; 2],
    /// Fim da linha de cota.
    pub fim: [f64; 2],
    /// Posição sugerida para o texto da cota.
    pub ponto_texto: [f64; 2],
    /// Valor formatado da cota em cm (ex.: `"394"`).
    pub texto: String,
}

/// Geometria 2D completa de um detalhe dobrado pronto para desenho em prancha.
#[derive(Debug, Clone, PartialEq)]
pub struct DetalheDobrado {
    /// Número da posição.
    pub pos: u32,
    /// Etiqueta formatada (`"N96 Ø12.5 mm C/15 cm C=500 cm"`).
    pub etiqueta: String,
    /// Vértices da polilinha principal da barra (na origem local `(0, 0)`).
    pub vertices: Vec<[f64; 2]>,
    /// Se `true`, a polilinha principal é fechada (estribo).
    pub fechada: bool,
    /// Segmentos de ganchos adicionais (para estribo fechado).
    pub ganchos: Vec<([f64; 2], [f64; 2])>,
    /// Cotas externas dos trechos.
    pub cotas: Vec<CotaExterna>,
    /// Ponto sugerido para o texto da etiqueta.
    pub ponto_etiqueta: [f64; 2],
}

/// Gera coordenadas 2D e cotas externas de um detalhe dobrado em `escala` (por exemplo `0.01`
/// para converter cm em metros do desenho, ou `1.0` para desenho em cm).
pub fn gerar_detalhe_dobrado(
    pos: u32,
    bitola: Bitola,
    espacamento_cm: Option<u32>,
    c_unt_cm: u32,
    dobra: TipoDobra,
    escala: f64,
) -> Result<DetalheDobrado, ErroChamada> {
    if !escala.is_finite() || escala <= 0.0 || c_unt_cm == 0 {
        return Err(ErroChamada::EscalaOuCotaInvalida);
    }

    let s = |cm: u32| -> f64 { f64::from(cm) * escala };
    let off = 10.0 * escala;
    let etiqueta = formatar_etiqueta_detalhe(pos, bitola, espacamento_cm, c_unt_cm);

    match dobra {
        TipoDobra::Reta { a_cm } => {
            if a_cm == 0 {
                return Err(ErroChamada::EscalaOuCotaInvalida);
            }
            let a = s(a_cm);
            Ok(DetalheDobrado {
                pos,
                etiqueta,
                vertices: vec![[0.0, 0.0], [a, 0.0]],
                fechada: false,
                ganchos: Vec::new(),
                cotas: vec![CotaExterna {
                    inicio: [0.0, -off],
                    fim: [a, -off],
                    ponto_texto: [0.5 * a, -1.6 * off],
                    texto: format!("{a_cm}"),
                }],
                ponto_etiqueta: [0.0, off],
            })
        }
        TipoDobra::L { a_cm, b_cm } => {
            if a_cm == 0 || b_cm == 0 {
                return Err(ErroChamada::EscalaOuCotaInvalida);
            }
            let a = s(a_cm);
            let b = s(b_cm);
            Ok(DetalheDobrado {
                pos,
                etiqueta,
                vertices: vec![[0.0, a], [0.0, 0.0], [b, 0.0]],
                fechada: false,
                ganchos: Vec::new(),
                cotas: vec![
                    CotaExterna {
                        inicio: [-off, 0.0],
                        fim: [-off, a],
                        ponto_texto: [-1.8 * off, 0.5 * a],
                        texto: format!("{a_cm}"),
                    },
                    CotaExterna {
                        inicio: [0.0, -off],
                        fim: [b, -off],
                        ponto_texto: [0.5 * b, -1.6 * off],
                        texto: format!("{b_cm}"),
                    },
                ],
                ponto_etiqueta: [0.0, a + off],
            })
        }
        TipoDobra::U { a_cm, b_cm, c_cm } => {
            if a_cm == 0 || b_cm == 0 || c_cm == 0 {
                return Err(ErroChamada::EscalaOuCotaInvalida);
            }
            let a = s(a_cm);
            let b = s(b_cm);
            let c = s(c_cm);
            let h_max = a.max(c);
            Ok(DetalheDobrado {
                pos,
                etiqueta,
                vertices: vec![[0.0, a], [0.0, 0.0], [b, 0.0], [b, c]],
                fechada: false,
                ganchos: Vec::new(),
                cotas: vec![
                    CotaExterna {
                        inicio: [-off, 0.0],
                        fim: [-off, a],
                        ponto_texto: [-1.8 * off, 0.5 * a],
                        texto: format!("{a_cm}"),
                    },
                    CotaExterna {
                        inicio: [0.0, -off],
                        fim: [b, -off],
                        ponto_texto: [0.5 * b, -1.6 * off],
                        texto: format!("{b_cm}"),
                    },
                    CotaExterna {
                        inicio: [b + off, 0.0],
                        fim: [b + off, c],
                        ponto_texto: [b + 1.8 * off, 0.5 * c],
                        texto: format!("{c_cm}"),
                    },
                ],
                ponto_etiqueta: [0.0, h_max + off],
            })
        }
        TipoDobra::EstriboFechado {
            a_cm,
            b_cm,
            gancho_cm,
        } => {
            if a_cm == 0 || b_cm == 0 {
                return Err(ErroChamada::EscalaOuCotaInvalida);
            }
            let a = s(a_cm);
            let b = s(b_cm);
            let g = s(gancho_cm) * std::f64::consts::FRAC_1_SQRT_2;
            let ganchos = if gancho_cm > 0 {
                vec![([0.0, b], [g, b - g]), ([0.0, b], [g, b - 0.5 * g])]
            } else {
                Vec::new()
            };
            Ok(DetalheDobrado {
                pos,
                etiqueta,
                vertices: vec![[0.0, 0.0], [a, 0.0], [a, b], [0.0, b]],
                fechada: true,
                ganchos,
                cotas: vec![
                    CotaExterna {
                        inicio: [0.0, -off],
                        fim: [a, -off],
                        ponto_texto: [0.5 * a, -1.6 * off],
                        texto: format!("{a_cm}"),
                    },
                    CotaExterna {
                        inicio: [a + off, 0.0],
                        fim: [a + off, b],
                        ponto_texto: [a + 1.8 * off, 0.5 * b],
                        texto: format!("{b_cm}"),
                    },
                ],
                ponto_etiqueta: [0.0, b + off],
            })
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn corte_separa_barras_cortadas_em_pontos_e_no_plano_em_linhas() {
        let plano = PlanoCorte::xy(1.0, 0.5).expect("plano válido");
        let barras = vec![
            // Perpendicular ao plano XY (corre em Z atravessando z=1.0..1.5) -> Ponto
            Barra3D {
                pos: 60,
                inicio: [2.0, 3.0, 0.0],
                fim: [2.0, 3.0, 2.0],
                diametro_mm: 12.5,
            },
            // Paralela ao plano XY dentro da profundidade (z=1.2) -> Linha
            Barra3D {
                pos: 96,
                inicio: [0.0, 1.0, 1.2],
                fim: [4.0, 1.0, 1.2],
                diametro_mm: 12.5,
            },
            // Fora da profundidade (z=2.5) -> ignorada
            Barra3D {
                pos: 10,
                inicio: [0.0, 0.0, 2.5],
                fim: [1.0, 0.0, 2.5],
                diametro_mm: 10.0,
            },
        ];

        let elems = plano.cortar(&barras);
        assert_eq!(elems.len(), 2);
        assert!(matches!(
            elems[0],
            ElementoCorte::Ponto {
                pos: 60,
                centro,
                ..
            } if (centro[0] - 2.0).abs() <= 1e-9 && (centro[1] - 3.0).abs() <= 1e-9
        ));
        assert!(matches!(
            elems[1],
            ElementoCorte::Linha {
                pos: 96,
                inicio,
                fim,
                ..
            } if (inicio[0] - 0.0).abs() <= 1e-9 && (fim[0] - 4.0).abs() <= 1e-9
        ));
    }

    #[test]
    fn agrupamento_de_chamadas_1_barra_n60_e_5_barras_5n267() {
        let mut elems = vec![ElementoCorte::Ponto {
            pos: 60,
            centro: [0.5, 0.5],
            diametro_mm: 10.0,
        }];
        // 5 barras vizinhas da posição 267 espaçadas de 0,15 m (dentro do raio 0,30 m)
        for i in 0..5 {
            elems.push(ElementoCorte::Ponto {
                pos: 267,
                centro: [5.0 + (i as f64) * 0.15, 1.0],
                diametro_mm: 16.0,
            });
        }

        let chamadas = agrupar_chamadas(&elems, 0.30, [0.2, 0.3]).expect("agrupamento válido");
        assert_eq!(chamadas.len(), 2);

        assert_eq!(chamadas[0].pos, 60);
        assert_eq!(chamadas[0].quantidade, 1);
        assert_eq!(chamadas[0].texto, "N60");
        assert_eq!(chamadas[0].id_chamada, "N60_1");

        assert_eq!(chamadas[1].pos, 267);
        assert_eq!(chamadas[1].quantidade, 5);
        assert_eq!(chamadas[1].texto, "5N267");
        assert_eq!(chamadas[1].id_chamada, "N267_1");
    }

    #[test]
    fn etiqueta_detalhe_padrao_edsan_ponto_decimal() {
        let etiqueta = formatar_etiqueta_detalhe(96, Bitola::D12_5, Some(15), 500);
        assert_eq!(etiqueta, "N96 Ø12.5 mm C/15 cm C=500 cm");
    }

    #[test]
    fn detalhes_dobrados_reta_l_u_e_estribo_com_cotas() {
        let reta = gerar_detalhe_dobrado(
            1,
            Bitola::D10,
            None,
            200,
            TipoDobra::Reta { a_cm: 200 },
            0.01,
        )
        .expect("reta válida");
        assert_eq!(reta.vertices.len(), 2);
        assert!(!reta.fechada);
        assert_eq!(reta.cotas.len(), 1);
        assert_eq!(reta.cotas[0].texto, "200");

        let em_l = gerar_detalhe_dobrado(
            2,
            Bitola::D12_5,
            Some(20),
            150,
            TipoDobra::L {
                a_cm: 50,
                b_cm: 105,
            },
            0.01,
        )
        .expect("L válido");
        assert_eq!(em_l.vertices.len(), 3);
        assert_eq!(em_l.cotas.len(), 2);

        let em_u = gerar_detalhe_dobrado(
            96,
            Bitola::D12_5,
            Some(15),
            500,
            TipoDobra::U {
                a_cm: 56,
                b_cm: 394,
                c_cm: 56,
            },
            0.01,
        )
        .expect("U válido");
        assert_eq!(em_u.vertices.len(), 4);
        assert_eq!(em_u.cotas.len(), 3);
        assert_eq!(em_u.etiqueta, "N96 Ø12.5 mm C/15 cm C=500 cm");

        let estribo = gerar_detalhe_dobrado(
            3,
            Bitola::D6_3,
            Some(15),
            130,
            TipoDobra::EstriboFechado {
                a_cm: 20,
                b_cm: 40,
                gancho_cm: 7,
            },
            0.01,
        )
        .expect("estribo válido");
        assert!(estribo.fechada);
        assert_eq!(estribo.vertices.len(), 4);
        assert_eq!(estribo.ganchos.len(), 2);
        assert_eq!(estribo.cotas.len(), 2);
    }

    fn pos_teste(formato: &str, c_unt_cm: u32, parametros: &[(char, i32)]) -> PosicaoLista {
        PosicaoLista {
            pos: 1,
            aco: crate::Aco::CA50,
            bitola: Bitola::D10,
            quantidade: 1,
            c_unt_cm,
            formato: formato.to_owned(),
            parametros_cm: parametros.to_vec(),
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: Vec::new(),
            conjuntos: Vec::new(),
        }
    }

    #[test]
    fn de_posicao_reconhece_formatos_e_normaliza_codigo() {
        // Revit: IFCLABEL cru e letras minúsculas; forma 16 é U (c = a quando não há C).
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste("IFCLABEL('16')", 500, &[('a', 56), ('b', 394)])),
            Some(TipoDobra::U {
                a_cm: 56,
                b_cm: 394,
                c_cm: 56
            })
        );
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste("17", 150, &[('A', 50), ('B', 100)])),
            Some(TipoDobra::L {
                a_cm: 50,
                b_cm: 100
            })
        );
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste("51", 130, &[('A', 20), ('B', 40), ('C', 7)])),
            Some(TipoDobra::EstriboFechado {
                a_cm: 20,
                b_cm: 40,
                gancho_cm: 7
            })
        );
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste("00", 200, &[])),
            Some(TipoDobra::Reta { a_cm: 200 })
        );
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste("", 200, &[('A', 180)])),
            Some(TipoDobra::Reta { a_cm: 180 })
        );
    }

    #[test]
    fn de_posicao_ruim_devolve_none_sem_inventar_cota() {
        // Forma 21 (U) com só A: falta B.
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste("21", 300, &[('A', 50)])),
            None
        );
        // Forma 11 (L) com só A: falta B.
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste("11", 150, &[('A', 50)])),
            None
        );
        // Formato que não é código conhecido.
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste(
                "Formato do vergalhão 3",
                300,
                &[('A', 50), ('B', 100)]
            )),
            None
        );
        // Forma 17 com cotas minúsculas: L com A e B.
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste("17", 300, &[('a', 50), ('b', 100)])),
            Some(TipoDobra::L {
                a_cm: 50,
                b_cm: 100
            })
        );
    }

    #[test]
    fn de_posicao_u_com_c_proprio_nao_copia_a() {
        // Forma 21 com A, B e C: a perna C vale o próprio C, não o A.
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste("21", 300, &[('A', 50), ('B', 300), ('C', 30)])),
            Some(TipoDobra::U {
                a_cm: 50,
                b_cm: 300,
                c_cm: 30
            })
        );
    }

    #[test]
    fn estribo_sem_cota_c_tem_gancho_zero() {
        assert_eq!(
            TipoDobra::de_posicao(&pos_teste("51", 130, &[('A', 20), ('B', 40)])),
            Some(TipoDobra::EstriboFechado {
                a_cm: 20,
                b_cm: 40,
                gancho_cm: 0
            })
        );
    }

    #[test]
    fn detalhe_u_perna_c_e_o_ultimo_vertice() {
        // U 50/300/30 em escala 0,01: último vértice é a ponta da perna c, em metros.
        let det = gerar_detalhe_dobrado(
            1,
            Bitola::D10,
            None,
            400,
            TipoDobra::U {
                a_cm: 50,
                b_cm: 300,
                c_cm: 30,
            },
            0.01,
        )
        .expect("U válido");
        let ultimo = det.vertices.last().copied().expect("vértices");
        assert!((ultimo[0] - 3.0).abs() <= 1e-9, "x = {}", ultimo[0]);
        assert!((ultimo[1] - 0.3).abs() <= 1e-9, "y = {}", ultimo[1]);
    }

    #[test]
    fn corte_recorta_barra_inclinada_na_profundidade() {
        // Plano z = 0 olhando para +Z, profundidade 1 m. Barra de z = -1 a z = 3 e x de 0 a 4:
        // dentro de 0 <= z <= 1 vai de x = 1 (z = 0) até x = 2 (z = 1).
        let plano = PlanoCorte::xy(0.0, 1.0).expect("plano válido");
        let barra = Barra3D {
            pos: 7,
            inicio: [0.0, 0.0, -1.0],
            fim: [4.0, 0.0, 3.0],
            diametro_mm: 10.0,
        };
        let elems = plano.cortar(&[barra]);
        assert_eq!(elems.len(), 1);
        let ElementoCorte::Linha { inicio, fim, .. } = elems[0] else {
            panic!("esperada linha, veio {:?}", elems[0]);
        };
        assert!((inicio[0] - 1.0).abs() <= 1e-9, "u0 = {}", inicio[0]);
        assert!((fim[0] - 2.0).abs() <= 1e-9, "u1 = {}", fim[0]);
    }

    #[test]
    fn casos_degenerados_chamadas() {
        assert_eq!(PlanoCorte::xy(0.0, 0.0), Err(ErroChamada::PlanoInvalido));
        assert_eq!(
            PlanoCorte::novo(
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                1.0
            ),
            Err(ErroChamada::PlanoInvalido)
        );
        assert_eq!(
            agrupar_chamadas(&[], 0.0, [0.0, 0.0]),
            Err(ErroChamada::RaioInvalido)
        );
        assert_eq!(
            gerar_detalhe_dobrado(
                1,
                Bitola::D10,
                None,
                100,
                TipoDobra::Reta { a_cm: 100 },
                0.0
            ),
            Err(ErroChamada::EscalaOuCotaInvalida)
        );
    }
}

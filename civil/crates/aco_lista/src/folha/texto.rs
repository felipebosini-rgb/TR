//! Textos da folha: caixa, união, distância entre textos e entre texto e barra, quebra de linha.
//!
//! Regras (espelham `prototipo/folha.py`, na mesma ordem de operações):
//! - Unidades: milímetros de papel, y para cima, origem no canto inferior esquerdo da folha.
//! - Altura do texto em mm. Largura de cada letra = 0,8 da altura. Nº de letras = `chars().count()`.
//! - `Centro`: o ponto é o centro da caixa. `Esquerda`: o ponto é o meio da borda esquerda. Nas duas,
//!   a caixa é centrada na altura do ponto.
//! - Ângulo em radianos, em torno do ponto.
//! - Duas caixas «invadem» quando estão a menos de `g` uma da outra nos dois eixos.
//! - Dois trechos se cruzam quando cada um tem as pontas do outro do lado oposto, com folga de
//!   `FOLHA_MM`: encostar ou correr em cima não conta (`cruza`).
//! - Texto comprido: quebra por palavras, no máximo 4 linhas; quem corta diz que cortou
//!   (`quebrar_marcando`), para o aviso.
//! - Ponto flutuante: comparações com folga de `FOLHA_MM`; nenhum `==` em `f64`.

use civil_base::tol;

/// Caixa `[x0, y0, x1, y1]` em milímetros de papel (ou em metros, onde o campo disser).
pub type Caixa = [f64; 4];

/// Altura do texto comum da folha, em mm.
pub(super) const ALTURA_TEXTO_MM: f64 = 2.5;
/// Largura de cada letra, em alturas do texto.
pub(super) const LETRA_EM_ALTURAS: f64 = 0.8;
/// Altura da legenda do corte, em mm.
pub(super) const ALTURA_LEGENDA_MM: f64 = 3.5;
/// Menor altura da legenda: o título é cortado com «…» para não descer abaixo disso.
pub(super) const ALTURA_LEGENDA_MIN_MM: f64 = 2.0;
/// Folga, em mm, da face da barra ao texto; meia folga entre textos e entre texto e barra.
pub(super) const FOLGA_MM: f64 = 1.0;
/// Número máximo de linhas de uma célula de texto (depois disso, a última termina em «…»).
pub(super) const MAX_LINHAS: usize = 4;

/// Âncora do ponto de um texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AncoraTexto {
    /// O ponto é o centro da caixa.
    Centro,
    /// O ponto é o meio da borda esquerda da caixa.
    Esquerda,
}

/// Texto posto na folha: conteúdo, ponto de ancoragem, altura, ângulo e âncora.
#[derive(Debug, Clone, PartialEq)]
pub struct TextoFolha {
    /// Conteúdo; o número de letras é `chars().count()`.
    pub texto: String,
    /// Ponto de ancoragem, em mm de papel (ou no referencial do quadro onde estiver).
    pub ponto: [f64; 2],
    /// Altura do texto, em mm.
    pub altura_mm: f64,
    /// Ângulo do texto, em radianos, em torno do ponto.
    pub angulo_rad: f64,
    /// Âncora: centro ou meio da borda esquerda.
    pub ancora: AncoraTexto,
}

impl TextoFolha {
    /// Os quatro cantos da caixa do texto, crescida de `folga_mm` em cada lado, em mm de papel.
    #[must_use]
    pub fn cantos(&self, folga_mm: f64) -> [[f64; 2]; 4] {
        let w = larg(&self.texto, self.altura_mm);
        let d = (self.angulo_rad.cos(), self.angulo_rad.sin());
        let n = (-d.1, d.0);
        let (x0, x1) = match self.ancora {
            AncoraTexto::Centro => (-w / 2.0, w / 2.0),
            AncoraTexto::Esquerda => (0.0, w),
        };
        let y = self.altura_mm / 2.0 + folga_mm;
        let x0 = x0 - folga_mm;
        let x1 = x1 + folga_mm;
        let p = self.ponto;
        let ponto_em = |a: f64, b: f64| [p[0] + d.0 * a + n.0 * b, p[1] + d.1 * a + n.1 * b];
        [
            ponto_em(x0, -y),
            ponto_em(x1, -y),
            ponto_em(x1, y),
            ponto_em(x0, y),
        ]
    }
}

/// Cria um texto (âncora e altura explícitas, ângulo em radianos).
pub(super) fn texto(
    t: &str,
    ponto: [f64; 2],
    altura_mm: f64,
    angulo_rad: f64,
    ancora: AncoraTexto,
) -> TextoFolha {
    TextoFolha {
        texto: t.to_string(),
        ponto,
        altura_mm,
        angulo_rad,
        ancora,
    }
}

/// Largura, em mm, de um texto de `t` letras na altura `h`: `n · 0,8 · h`.
pub(super) fn larg(t: &str, h: f64) -> f64 {
    (t.chars().count() as f64) * LETRA_EM_ALTURAS * h
}

/// Caixa envolvente de um conjunto de pontos. Conjunto vazio devolve a caixa invertida (inútil), e
/// quem chama só usa pontos não vazios.
pub(super) fn caixa(ps: &[[f64; 2]]) -> Caixa {
    let mut c = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for p in ps {
        c[0] = c[0].min(p[0]);
        c[1] = c[1].min(p[1]);
        c[2] = c[2].max(p[0]);
        c[3] = c[3].max(p[1]);
    }
    c
}

/// Menor caixa que contém `a` e `b`.
pub(super) fn unir(a: Caixa, b: Caixa) -> Caixa {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// Indica se as caixas `a` e `b` estão a menos de `g` uma da outra nos dois eixos (folga de
/// `FOLHA_MM`). Caixas que só se encostam com folga `g` não invadem.
pub(super) fn invade(a: &Caixa, b: &Caixa, g: f64) -> bool {
    let e = tol::FOLHA_MM;
    a[0] < b[2] + g - e && b[0] < a[2] + g - e && a[1] < b[3] + g - e && b[1] < a[3] + g - e
}

/// Indica se dois polígonos convexos (ou segmentos, com dois pontos) têm um eixo separador: uma
/// das arestas de qualquer um deles, com a normal, deixa os dois lados sem sobreposição (folga de
/// `FOLHA_MM`). Aresta degenerada (menor que `DEGENERADO_FOLHA_MM`) não conta como eixo.
pub(super) fn separados(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    let e = tol::FOLHA_MM;
    for poli in [a, b] {
        for (p, q) in poli.iter().zip(poli.iter().cycle().skip(1)) {
            let n = (p[1] - q[1], q[0] - p[0]);
            let m = n.0.hypot(n.1);
            if m < tol::DEGENERADO_FOLHA_MM {
                continue;
            }
            let proj = |pts: &[[f64; 2]]| -> (f64, f64) {
                let mut lo = f64::INFINITY;
                let mut hi = f64::NEG_INFINITY;
                for r in pts {
                    let v = (r[0] * n.0 + r[1] * n.1) / m;
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
                (lo, hi)
            };
            let (lo_a, hi_a) = proj(a);
            let (lo_b, hi_b) = proj(b);
            if hi_a <= lo_b + e || hi_b <= lo_a + e {
                return true;
            }
        }
    }
    false
}

/// Indica se os segmentos `ab` e `cd` se cortam com folga: cada ponta de um fica a mais de `FOLHA_MM`
/// da reta do outro, em lados opostos. Encostar ou correr em cima não conta.
pub(super) fn cruza(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let e = tol::FOLHA_MM;
    // c e d em lados opostos da reta ab (com folga).
    let opostos = |a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]| -> bool {
        let m = (b[0] - a[0]).hypot(b[1] - a[1]);
        if m < tol::DEGENERADO_FOLHA_MM {
            return false;
        }
        let f = |q: [f64; 2]| ((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])) / m;
        let x = f(c);
        let y = f(d);
        (x > e && y < -e) || (x < -e && y > e)
    };
    opostos(a, b, c, d) && opostos(c, d, a, b)
}

/// Quebra `t` em linhas de até `larg_max` mm na altura `h`, por palavras; palavra maior que a linha
/// é cortada. Mais de `maximo` linhas: corta e a última termina em «…». Sempre ao menos uma linha.
pub(super) fn quebrar(t: &str, larg_max: f64, h: f64, maximo: usize) -> Vec<String> {
    quebrar_marcando(t, larg_max, h, maximo).0
}

/// Como [`quebrar`], e diz também se o texto foi cortado (passou de `maximo` linhas).
pub(super) fn quebrar_marcando(
    t: &str,
    larg_max: f64,
    h: f64,
    maximo: usize,
) -> (Vec<String>, bool) {
    let raw = ((larg_max + tol::FOLHA_MM) / (LETRA_EM_ALTURAS * h)).trunc();
    let n: usize = if raw >= 1.0 { raw as usize } else { 1 };
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for palavra in t.split_whitespace() {
        let mut resto = palavra.to_string();
        loop {
            let len_resto = resto.chars().count();
            if cur.is_empty() && len_resto <= n {
                cur = resto;
                break;
            }
            let len_cur = cur.chars().count();
            if !cur.is_empty() && len_cur + 1 + len_resto <= n {
                cur.push(' ');
                cur.push_str(&resto);
                break;
            }
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            // Palavra maior que a linha e linha vazia: corta n letras e segue com o resto.
            out.push(resto.chars().take(n).collect());
            resto = resto.chars().skip(n).collect();
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    let cortou = out.len() > maximo;
    if cortou {
        out.truncate(maximo);
        if let Some(ultima) = out.last_mut() {
            let corte: String = ultima.chars().take(n - 1).collect();
            *ultima = format!("{corte}…");
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    (out, cortou)
}

/// Maior altura, até `h`, em que `t` cabe na largura `larg_max`.
pub(super) fn caber(t: &str, larg_max: f64, h: f64) -> f64 {
    let letras = t.chars().count().max(1) as f64;
    h.min(larg_max / (letras * LETRA_EM_ALTURAS))
}

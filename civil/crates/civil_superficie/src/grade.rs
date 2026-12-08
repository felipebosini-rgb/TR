//! Índice espacial em grade regular: cada célula lista os triângulos cuja caixa
//! envolvente (acrescida de `tol::COMPRIMENTO`) a toca.

use civil_base::{ErroCivil, Grandeza, Invalida, Ponto2, Ponto3, Retangulo, tol};

/// Teto absoluto de células, para não estourar memória.
const TETO_CELULAS: usize = 4_000_000;
/// Teto absoluto de entradas (triângulo, célula) do índice.
const TETO_ITENS: usize = 16_000_000;
/// Máximo de células por triângulo.
const CELULAS_POR_TRIANGULO: usize = 4;
/// Fator de crescimento do lado da célula quando um teto é excedido.
const CRESCIMENTO: f64 = 1.5;
/// Máximo de tentativas de crescimento do lado da célula.
const MAX_TENTATIVAS: usize = 256;

/// Grade regular em formato compacto (CSR): `inicio[k]..inicio[k + 1]` indexa `itens`.
#[derive(Debug, Clone)]
pub(crate) struct Grade {
    min: Ponto2,
    lado: f64,
    nx: usize,
    ny: usize,
    inicio: Vec<usize>,
    itens: Vec<usize>,
}

fn dimensao(extensao: f64, lado: f64) -> usize {
    ((extensao / lado).floor() as usize).saturating_add(1)
}

fn indice(v: f64, min: f64, lado: f64, n: usize) -> usize {
    let k = ((v - min) / lado).floor();
    if k <= 0.0 {
        0
    } else {
        (k as usize).min(n.saturating_sub(1))
    }
}

impl Grade {
    /// Monta o índice; o lado da célula parte do lado médio dos triângulos.
    pub(crate) fn nova(triangulos: &[[Ponto3; 3]], limite: &Retangulo) -> Result<Self, ErroCivil> {
        let fora_da_faixa =
            ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento));
        let mut soma = 0.0;
        for t in triangulos {
            let [a, b, c] = *t;
            soma += a.xy().distancia(b.xy()) + b.xy().distancia(c.xy()) + c.xy().distancia(a.xy());
        }
        let lado_medio = soma / (3.0 * triangulos.len() as f64);
        if !(lado_medio.is_finite() && lado_medio > 0.0) {
            return Err(fora_da_faixa);
        }
        let max_celulas = triangulos
            .len()
            .saturating_mul(CELULAS_POR_TRIANGULO)
            .clamp(1, TETO_CELULAS);
        let (w, h) = (limite.largura(), limite.altura());
        let mut lado = lado_medio;
        for _ in 0..MAX_TENTATIVAS {
            let (nx, ny) = (dimensao(w, lado), dimensao(h, lado));
            if nx.saturating_mul(ny) <= max_celulas {
                let grade = Self {
                    min: limite.min(),
                    lado,
                    nx,
                    ny,
                    inicio: Vec::new(),
                    itens: Vec::new(),
                };
                if let Some(g) = grade.preenchida(triangulos) {
                    return Ok(g);
                }
            }
            lado *= CRESCIMENTO;
        }
        Err(fora_da_faixa)
    }

    /// Faixa de células (`x0..=x1`, `y0..=y1`) tocada pela caixa do triângulo.
    fn faixa(&self, t: &[Ponto3; 3]) -> (usize, usize, usize, usize) {
        let [a, b, c] = *t;
        let x0 = a.x.min(b.x).min(c.x) - tol::COMPRIMENTO;
        let x1 = a.x.max(b.x).max(c.x) + tol::COMPRIMENTO;
        let y0 = a.y.min(b.y).min(c.y) - tol::COMPRIMENTO;
        let y1 = a.y.max(b.y).max(c.y) + tol::COMPRIMENTO;
        (
            self.coluna(x0),
            self.coluna(x1),
            self.linha(y0),
            self.linha(y1),
        )
    }

    /// Preenche o índice; `None` se passar do teto de entradas (e houver mais de uma célula).
    fn preenchida(mut self, triangulos: &[[Ponto3; 3]]) -> Option<Self> {
        let celulas = self.nx.saturating_mul(self.ny);
        let mut inicio = vec![0usize; celulas.saturating_add(1)];
        let mut total = 0usize;
        for t in triangulos {
            let (x0, x1, y0, y1) = self.faixa(t);
            for iy in y0..=y1 {
                for ix in x0..=x1 {
                    if let Some(c) = inicio.get_mut(iy * self.nx + ix + 1) {
                        *c += 1;
                        total += 1;
                    }
                }
            }
        }
        if total > TETO_ITENS && celulas > 1 {
            return None;
        }
        for k in 1..=celulas {
            let anterior = inicio.get(k - 1).copied().unwrap_or(0);
            if let Some(c) = inicio.get_mut(k) {
                *c += anterior;
            }
        }
        let mut cursor = inicio.clone();
        let mut itens = vec![0usize; total];
        for (i, t) in triangulos.iter().enumerate() {
            let (x0, x1, y0, y1) = self.faixa(t);
            for iy in y0..=y1 {
                for ix in x0..=x1 {
                    if let Some(cur) = cursor.get_mut(iy * self.nx + ix) {
                        if let Some(slot) = itens.get_mut(*cur) {
                            *slot = i;
                        }
                        *cur += 1;
                    }
                }
            }
        }
        self.inicio = inicio;
        self.itens = itens;
        Some(self)
    }

    /// Coluna da célula que contém `x` (limitada às bordas da grade).
    pub(crate) fn coluna(&self, x: f64) -> usize {
        indice(x, self.min.x, self.lado, self.nx)
    }

    /// Linha da célula que contém `y` (limitada às bordas da grade).
    pub(crate) fn linha(&self, y: f64) -> usize {
        indice(y, self.min.y, self.lado, self.ny)
    }

    /// Índices dos triângulos da célula (`ix`, `iy`), em ordem crescente.
    pub(crate) fn celula(&self, ix: usize, iy: usize) -> &[usize] {
        let k = iy * self.nx + ix;
        match (self.inicio.get(k), self.inicio.get(k + 1)) {
            (Some(&a), Some(&b)) => self.itens.get(a..b).unwrap_or(&[]),
            _ => &[],
        }
    }

    /// Índices (sem repetição, em ordem crescente) dos triângulos das células tocadas pelo
    /// retângulo `r` acrescido de [`tol::COMPRIMENTO`]. Conservador: pode incluir triângulos
    /// que não tocam o retângulo. Vazio se o retângulo estiver fora da grade.
    pub(crate) fn candidatos_retangulo(&self, r: &Retangulo) -> Vec<usize> {
        let mut saida = Vec::new();
        let (min, max) = (r.min(), r.max());
        let xmin = min.x - tol::COMPRIMENTO;
        let xmax = max.x + tol::COMPRIMENTO;
        let ymin = min.y - tol::COMPRIMENTO;
        let ymax = max.y + tol::COMPRIMENTO;
        let fim_x = self.min.x + self.nx as f64 * self.lado;
        let fim_y = self.min.y + self.ny as f64 * self.lado;
        if xmax < self.min.x || xmin > fim_x || ymax < self.min.y || ymin > fim_y {
            return saida;
        }
        for iy in self.linha(ymin)..=self.linha(ymax) {
            for ix in self.coluna(xmin)..=self.coluna(xmax) {
                saida.extend_from_slice(self.celula(ix, iy));
            }
        }
        saida.sort_unstable();
        saida.dedup();
        saida
    }

    /// Índices (sem repetição, em ordem crescente) dos triângulos das células que o
    /// segmento `a`-`b` pode tocar. Conservador: pode incluir triângulos que não tocam.
    pub(crate) fn candidatos_segmento(&self, a: Ponto2, b: Ponto2) -> Vec<usize> {
        let mut saida = Vec::new();
        let xmin = a.x.min(b.x) - tol::COMPRIMENTO;
        let xmax = a.x.max(b.x) + tol::COMPRIMENTO;
        let ymin = a.y.min(b.y) - tol::COMPRIMENTO;
        let ymax = a.y.max(b.y) + tol::COMPRIMENTO;
        let fim_x = self.min.x + self.nx as f64 * self.lado;
        let fim_y = self.min.y + self.ny as f64 * self.lado;
        if xmax < self.min.x || xmin > fim_x || ymax < self.min.y || ymin > fim_y {
            return saida;
        }
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let quase_vertical = dx.abs() <= tol::COMPRIMENTO;
        for ix in self.coluna(xmin)..=self.coluna(xmax) {
            let (ylo, yhi) = if quase_vertical {
                (ymin, ymax)
            } else {
                let lo = (self.min.x + ix as f64 * self.lado - tol::COMPRIMENTO).max(xmin);
                let hi = (self.min.x + (ix + 1) as f64 * self.lado + tol::COMPRIMENTO).min(xmax);
                let y1 = a.y + dy * ((lo - a.x) / dx);
                let y2 = a.y + dy * ((hi - a.x) / dx);
                (y1.min(y2) - tol::COMPRIMENTO, y1.max(y2) + tol::COMPRIMENTO)
            };
            for iy in self.linha(ylo)..=self.linha(yhi) {
                saida.extend_from_slice(self.celula(ix, iy));
            }
        }
        saida.sort_unstable();
        saida.dedup();
        saida
    }
}

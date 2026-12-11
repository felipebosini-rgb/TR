//! Geometria pura da planta e das seções transversais de ensecadeira para o desenho (sem `HostApi`).
//!
//! Planta (camada [`CAMADA_ENSECADEIRA`] = `TRS-ENSECADEIRA`):
//! - bordas da crista (montante e jusante), classe `ENSECADEIRA_CRISTA`;
//! - pés dos taludes (montante e jusante), classe `ENSECADEIRA_PE`;
//! - traço transversal de cada estaca entre os pés, classe `ENSECADEIRA_ESTACA`;
//! - rótulo da estaca na ponta do traço, classe `ENSECADEIRA_ROTULO`.
//!
//! Seções transversais (camada [`CAMADA_ENSECADEIRA_SECOES`] = `TRS-ENSECADEIRA-SECOES`, escala 1:1
//! em grade, seguindo o padrão de `TRS_SECOES` com limite `MAX_SECOES`):
//! - terreno (`ENSECADEIRA_SECAO_TERRENO`), rocha quando houver (`ENSECADEIRA_SECAO_ROCHA`),
//!   linha de limpeza (`ENSECADEIRA_SECAO_LIMPEZA`), trincheira quando houver
//!   (`ENSECADEIRA_SECAO_TRINCHEIRA`), contorno externo (`ENSECADEIRA_SECAO_CONTORNO`),
//!   zonas hachuradas por material (`ENSECADEIRA_SECAO_ZONA`), eixo (`ENSECADEIRA_SECAO_EIXO`),
//!   quadro (`ENSECADEIRA_SECAO_QUADRO`), grade (`ENSECADEIRA_SECAO_GRADE`), título com a estaca
//!   (`ENSECADEIRA_SECAO_TITULO`) e quadro de textos com estaca e áreas em m² com 3 casas
//!   (`ENSECADEIRA_SECAO_AREAS`).
//!
//! Seções vazias em ombreira são puladas na planta (quebrando as polilinhas longitudinais em
//! trechos contínuos separados) e desenhadas na grade de seções com terreno, rocha, quadro, grade,
//! título e áreas zeradas.

use civil_base::{Ponto2, tol};
use civil_cli::formato::fixo;
use civil_cli::{CorredorEnsecadeiraDoProjeto, estaca_texto};
use civil_secao::{Lado, SecaoEnsecadeiraNoCorredor};

use crate::desenho_canal::{
    ALTURA_ESTACA, Forma, MAX_SECOES, ligar, no_desenho, recortar, rotulo_da_estaca,
};
use crate::desenho_eixo::{AFASTAMENTO_QUADRO, vertices_do_eixo};

/// Camada da planta da ensecadeira.
pub(crate) const CAMADA_ENSECADEIRA: &str = "TRS-ENSECADEIRA";
/// Camada das seções transversais da ensecadeira (escala 1:1).
pub(crate) const CAMADA_ENSECADEIRA_SECOES: &str = "TRS-ENSECADEIRA-SECOES";

/// Classe XDATA das bordas da crista (montante e jusante).
pub(crate) const CLASSE_CRISTA: &str = "ENSECADEIRA_CRISTA";
/// Classe XDATA dos pés dos taludes (montante e jusante).
pub(crate) const CLASSE_PE: &str = "ENSECADEIRA_PE";
/// Classe XDATA dos traços transversais de estaca.
pub(crate) const CLASSE_ESTACA: &str = "ENSECADEIRA_ESTACA";
/// Classe XDATA dos rótulos de estaca.
pub(crate) const CLASSE_ROTULO: &str = "ENSECADEIRA_ROTULO";

/// Todas as classes gravadas pelo comando `TRS_ENSECADEIRA`.
pub(crate) const CLASSES_ENSECADEIRA: [&str; 4] =
    [CLASSE_CRISTA, CLASSE_PE, CLASSE_ESTACA, CLASSE_ROTULO];

/// Classe XDATA da linha de terreno na seção transversal.
pub(crate) const CLASSE_SECAO_TERRENO: &str = "ENSECADEIRA_SECAO_TERRENO";
/// Classe XDATA do topo de rocha na seção transversal.
pub(crate) const CLASSE_SECAO_ROCHA: &str = "ENSECADEIRA_SECAO_ROCHA";
/// Classe XDATA da linha de limpeza na seção transversal.
pub(crate) const CLASSE_SECAO_LIMPEZA: &str = "ENSECADEIRA_SECAO_LIMPEZA";
/// Classe XDATA da escavação da trincheira na seção transversal.
pub(crate) const CLASSE_SECAO_TRINCHEIRA: &str = "ENSECADEIRA_SECAO_TRINCHEIRA";
/// Classe XDATA do contorno externo da ensecadeira na seção transversal.
pub(crate) const CLASSE_SECAO_CONTORNO: &str = "ENSECADEIRA_SECAO_CONTORNO";
/// Classe XDATA das zonas hachuradas por material na seção transversal.
pub(crate) const CLASSE_SECAO_ZONA: &str = "ENSECADEIRA_SECAO_ZONA";
/// Classe XDATA do eixo vertical da seção transversal.
pub(crate) const CLASSE_SECAO_EIXO: &str = "ENSECADEIRA_SECAO_EIXO";
/// Classe XDATA do quadro da célula de seção transversal.
pub(crate) const CLASSE_SECAO_QUADRO: &str = "ENSECADEIRA_SECAO_QUADRO";
/// Classe XDATA das linhas e rótulos da grade de seção transversal.
pub(crate) const CLASSE_SECAO_GRADE: &str = "ENSECADEIRA_SECAO_GRADE";
/// Classe XDATA do título (estaca) da seção transversal.
pub(crate) const CLASSE_SECAO_TITULO: &str = "ENSECADEIRA_SECAO_TITULO";
/// Classe XDATA dos textos de estaca e áreas da seção transversal.
pub(crate) const CLASSE_SECAO_AREAS: &str = "ENSECADEIRA_SECAO_AREAS";

/// Todas as classes gravadas pelo comando `TRS_ENSECADEIRASECOES`.
pub(crate) const CLASSES_ENSECADEIRA_SECOES: [&str; 11] = [
    CLASSE_SECAO_TERRENO,
    CLASSE_SECAO_ROCHA,
    CLASSE_SECAO_LIMPEZA,
    CLASSE_SECAO_TRINCHEIRA,
    CLASSE_SECAO_CONTORNO,
    CLASSE_SECAO_ZONA,
    CLASSE_SECAO_EIXO,
    CLASSE_SECAO_QUADRO,
    CLASSE_SECAO_GRADE,
    CLASSE_SECAO_TITULO,
    CLASSE_SECAO_AREAS,
];

/// Margem horizontal em torno da seção (m), igual a `desenho_canal`.
const MARGEM: f64 = 5.0;
/// Espaço entre células na mesma linha da grade (m).
const ESPACO_COLUNA: f64 = 10.0;
/// Espaço mínimo entre linhas da grade (m).
const ESPACO_LINHA: f64 = 16.0;
/// Folga horizontal da célula (m).
const FOLGA_LARGURA: f64 = 10.0;
/// Passo de arredondamento da largura da célula (m).
const PASSO_LARGURA: f64 = 10.0;
/// Folga vertical da célula (m).
const FOLGA_ALTURA: f64 = 4.0;
/// Passo de arredondamento da altura da célula (m).
const PASSO_ALTURA: f64 = 5.0;
/// Passo da grade de cotas e afastamentos (m).
const PASSO_GRADE: f64 = 5.0;
/// Altura dos rótulos da grade (m).
const ALTURA_GRADE: f64 = 0.4;
/// Altura dos textos de área (m).
const ALTURA_AREAS: f64 = 0.6;
/// Altura do título da seção (m).
const ALTURA_TITULO: f64 = 1.0;

/// Uma peça geométrica da ensecadeira (planta ou seção), pronta para ser convertida em entidade CAD.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PecaEnsecadeira {
    /// Classe XDATA (`ENSECADEIRA_*` ou `ENSECADEIRA_SECAO_*`).
    pub classe: &'static str,
    /// Camada da entidade (`TRS-ENSECADEIRA` ou `TRS-ENSECADEIRA-SECOES`).
    pub camada: &'static str,
    /// Nome da ensecadeira (gravado no XDATA para isolar o redesenho por ensecadeira).
    pub nome: String,
    /// Estaca em metros, quando a peça pertence a uma única seção.
    pub estaca: Option<f64>,
    /// Lado (`Esquerdo` = montante, `Direito` = jusante), quando aplicável.
    pub lado: Option<Lado>,
    /// Geometria da peça em coordenadas globais.
    pub forma: Forma,
}

fn ponto_3d(
    origem: &civil_base::Origem,
    s: &SecaoEnsecadeiraNoCorredor,
    a: f64,
    z: f64,
) -> [f64; 3] {
    let q = no_desenho(origem, s.ponto, s.azimute, a);
    [q.x, q.y, z]
}

fn pontos_2d(linha: &[Ponto2]) -> Vec<[f64; 2]> {
    linha.iter().map(|p| [p.x, p.y]).collect()
}

fn trechos_validos(trechos: Vec<Vec<[f64; 2]>>) -> Vec<Vec<[f64; 2]>> {
    trechos.into_iter().filter(|t| t.len() >= 2).collect()
}

/// Gera as peças da planta de uma ensecadeira a partir do corredor já calculado.
pub(crate) fn pecas_da_planta(
    c: &CorredorEnsecadeiraDoProjeto,
    comprimento_estaca: f64,
) -> Vec<PecaEnsecadeira> {
    let mut pecas = Vec::new();
    let secoes = c.corredor.secoes();
    let nome = c.nome.as_str();

    let mut crista_m: Vec<Option<[f64; 3]>> = Vec::with_capacity(secoes.len());
    let mut crista_j: Vec<Option<[f64; 3]>> = Vec::with_capacity(secoes.len());
    let mut pe_m: Vec<Option<[f64; 3]>> = Vec::with_capacity(secoes.len());
    let mut pe_j: Vec<Option<[f64; 3]>> = Vec::with_capacity(secoes.len());

    for s in secoes {
        if s.secao.vazia() {
            crista_m.push(None);
            crista_j.push(None);
            pe_m.push(None);
            pe_j.push(None);
            continue;
        }
        let bm = s.secao.borda_crista_montante();
        let bj = s.secao.borda_crista_jusante();
        crista_m.push(Some(ponto_3d(&c.origem, s, bm.x, bm.y)));
        crista_j.push(Some(ponto_3d(&c.origem, s, bj.x, bj.y)));

        let pm = s
            .secao
            .pe_montante()
            .map(|p| ponto_3d(&c.origem, s, p.x, p.y));
        let pj = s
            .secao
            .pe_jusante()
            .map(|p| ponto_3d(&c.origem, s, p.x, p.y));
        pe_m.push(pm);
        pe_j.push(pj);

        if let (Some(a), Some(b)) = (pm, pj) {
            let estaca = s.estaca.metros();
            pecas.push(PecaEnsecadeira {
                classe: CLASSE_ESTACA,
                camada: CAMADA_ENSECADEIRA,
                nome: nome.to_owned(),
                estaca: Some(estaca),
                lado: None,
                forma: Forma::Linha(a, b),
            });
            let (ancora, rotacao) = rotulo_da_estaca(a, b);
            pecas.push(PecaEnsecadeira {
                classe: CLASSE_ROTULO,
                camada: CAMADA_ENSECADEIRA,
                nome: nome.to_owned(),
                estaca: Some(estaca),
                lado: None,
                forma: Forma::Texto {
                    ponto: ancora,
                    altura: ALTURA_ESTACA,
                    rotacao,
                    valor: estaca_texto(s.estaca, comprimento_estaca),
                },
            });
        }
    }

    for (lado, pontos) in [(Lado::Esquerdo, &crista_m), (Lado::Direito, &crista_j)] {
        for trecho in ligar(pontos) {
            pecas.push(PecaEnsecadeira {
                classe: CLASSE_CRISTA,
                camada: CAMADA_ENSECADEIRA,
                nome: nome.to_owned(),
                estaca: None,
                lado: Some(lado),
                forma: Forma::Poli3d(trecho),
            });
        }
    }

    for (lado, pontos) in [(Lado::Esquerdo, &pe_m), (Lado::Direito, &pe_j)] {
        for trecho in ligar(pontos) {
            pecas.push(PecaEnsecadeira {
                classe: CLASSE_PE,
                camada: CAMADA_ENSECADEIRA,
                nome: nome.to_owned(),
                estaca: None,
                lado: Some(lado),
                forma: Forma::Poli3d(trecho),
            });
        }
    }

    pecas
}

/// Dados geométricos recortados de uma seção transversal de ensecadeira.
struct RecorteEnsecadeira {
    terreno: Vec<Vec<[f64; 2]>>,
    rocha: Vec<Vec<[f64; 2]>>,
    contorno: Vec<[f64; 2]>,
    limpeza: Vec<[f64; 2]>,
    trincheira: Vec<[f64; 2]>,
    amin: f64,
    amax: f64,
    zmin: f64,
    zmax: f64,
}

fn recortar_secao_ensecadeira(s: &SecaoEnsecadeiraNoCorredor) -> RecorteEnsecadeira {
    let bm = s.secao.borda_crista_montante();
    let bj = s.secao.borda_crista_jusante();
    let contorno = pontos_2d(s.secao.contorno_externo());
    let limpeza = pontos_2d(s.secao.linha_limpeza());
    let trincheira = if s.secao.area_trincheira() > tol::AREA {
        pontos_2d(s.secao.linha_base())
    } else {
        Vec::new()
    };

    let (a_esq, a_dir) = contorno
        .iter()
        .chain(limpeza.iter())
        .chain(trincheira.iter())
        .map(|p| p[0])
        .fold((bm.x, bj.x), |(a0, a1), x| (a0.min(x), a1.max(x)));

    let (lo, hi) = (a_esq - MARGEM, a_dir + MARGEM);
    let terreno = trechos_validos(recortar(&pontos_2d(s.secao.terreno()), lo, hi));
    let xs_terreno: Vec<f64> = terreno.iter().flatten().map(|p| p[0]).collect();
    let (ext_lo, ext_hi) = if xs_terreno.is_empty() {
        (a_esq, a_dir)
    } else {
        (
            xs_terreno.iter().copied().fold(f64::INFINITY, f64::min),
            xs_terreno.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        )
    };
    let rocha: Vec<Vec<[f64; 2]>> = s
        .secao
        .rocha()
        .iter()
        .flat_map(|trecho| trechos_validos(recortar(&pontos_2d(trecho), ext_lo, ext_hi)))
        .collect();

    let bordas = [[bm.x, bm.y], [bj.x, bj.y]];
    let todos = terreno
        .iter()
        .chain(rocha.iter())
        .flatten()
        .chain(contorno.iter())
        .chain(limpeza.iter())
        .chain(trincheira.iter())
        .chain(bordas.iter());

    let (amin, amax, zmin, zmax) = todos.fold(
        (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ),
        |(a0, a1, z0, z1), p| (a0.min(p[0]), a1.max(p[0]), z0.min(p[1]), z1.max(p[1])),
    );

    RecorteEnsecadeira {
        terreno,
        rocha,
        contorno,
        limpeza,
        trincheira,
        amin,
        amax,
        zmin,
        zmax,
    }
}

/// Célula de uma seção no desenho (escala 1:1).
struct Celula {
    cb: f64,
    zr: f64,
    ex: f64,
}

impl Celula {
    fn mapa(&self, a: f64, z: f64) -> [f64; 2] {
        [self.ex + a, self.cb + (z - self.zr)]
    }

    fn linha(&self, linha: &[[f64; 2]]) -> Vec<[f64; 2]> {
        linha.iter().map(|p| self.mapa(p[0], p[1])).collect()
    }
}

/// Múltiplos inteiros de `passo` em `[lo, hi]`.
fn multiplos(lo: f64, hi: f64, passo: f64) -> Vec<f64> {
    let inicio = ((lo - tol::COMPRIMENTO) / passo).ceil() as i64;
    let fim = ((hi + tol::COMPRIMENTO) / passo).floor() as i64;
    (inicio..=fim).map(|k| k as f64 * passo).collect()
}

fn texto_2d(ponto: [f64; 2], altura: f64, valor: String) -> Forma {
    Forma::Texto {
        ponto: [ponto[0], ponto[1], 0.0],
        altura,
        rotacao: 0.0,
        valor,
    }
}

fn peca_secao(classe: &'static str, nome: &str, estaca: f64, forma: Forma) -> PecaEnsecadeira {
    PecaEnsecadeira {
        classe,
        camada: CAMADA_ENSECADEIRA_SECOES,
        nome: nome.to_owned(),
        estaca: Some(estaca),
        lado: None,
        forma,
    }
}

/// Linhas de texto do quadro de áreas de uma seção de ensecadeira (estaca, materiais, limpeza e
/// trincheira, em m² com 3 casas decimais).
fn textos_de_areas(s: &SecaoEnsecadeiraNoCorredor, comprimento_estaca: f64) -> Vec<String> {
    let mut linhas = Vec::with_capacity(s.secao.areas_materiais().len() + 3);
    linhas.push(format!(
        "Estaca: {}",
        estaca_texto(s.estaca, comprimento_estaca)
    ));
    for am in s.secao.areas_materiais() {
        linhas.push(format!("Aterro ({}): {} m²", am.material, fixo(am.area, 3)));
    }
    linhas.push(format!("Limpeza: {} m²", fixo(s.secao.area_limpeza(), 3)));
    linhas.push(format!(
        "Trincheira: {} m²",
        fixo(s.secao.area_trincheira(), 3)
    ));
    linhas
}

/// Gera as peças das seções transversais de uma ensecadeira (`ENSECADEIRA_SECAO_*`), em grade,
/// na escala 1:1, na camada [`CAMADA_ENSECADEIRA_SECOES`].
///
/// # Erros
/// Mais de [`MAX_SECOES`] seções: nada é desenhado.
pub(crate) fn pecas_das_secoes(
    c: &CorredorEnsecadeiraDoProjeto,
    comprimento_estaca: f64,
) -> Result<Vec<PecaEnsecadeira>, String> {
    let secoes = c.corredor.secoes();
    let n = secoes.len();
    if n > MAX_SECOES {
        return Err(format!(
            "{n} seções passam do limite de {MAX_SECOES}: aumente estacas.intervalo ou recorte com \
             estacas.inicio e estacas.fim"
        ));
    }
    if n == 0 {
        return Ok(Vec::new());
    }

    let recortes: Vec<RecorteEnsecadeira> = secoes.iter().map(recortar_secao_ensecadeira).collect();
    let amin_g = recortes
        .iter()
        .map(|r| r.amin)
        .fold(f64::INFINITY, f64::min);
    let amax_g = recortes
        .iter()
        .map(|r| r.amax)
        .fold(f64::NEG_INFINITY, f64::max);
    let altura_max = recortes
        .iter()
        .map(|r| r.zmax - r.zmin)
        .fold(f64::NEG_INFINITY, f64::max);
    let w = (((amax_g - amin_g + FOLGA_LARGURA) / PASSO_LARGURA).ceil() * PASSO_LARGURA)
        .max(PASSO_LARGURA);
    let h = (((altura_max + FOLGA_ALTURA) / PASSO_ALTURA).ceil() * PASSO_ALTURA).max(PASSO_ALTURA);

    let max_linhas_texto = secoes
        .iter()
        .map(|s| s.secao.areas_materiais().len() + 3)
        .max()
        .unwrap_or(4);
    let espaco_linha = ESPACO_LINHA.max(4.0 + max_linhas_texto as f64);

    let nc = ((n as f64).sqrt().ceil() as usize).max(1);
    let vertices = vertices_do_eixo(&c.eixo, &c.origem);
    let x0 = vertices.iter().map(|v| v.x).fold(f64::INFINITY, f64::min);
    let y0 = vertices.iter().map(|v| v.y).fold(f64::INFINITY, f64::min) - AFASTAMENTO_QUADRO;

    let nome = c.nome.as_str();
    let mut pecas = Vec::new();

    for (i, (s, rec)) in secoes.iter().zip(recortes.iter()).enumerate() {
        let linha = i / nc;
        let coluna = i % nc;
        let cx = x0 + coluna as f64 * (w + ESPACO_COLUNA);
        let cy = y0 - linha as f64 * (h + espaco_linha);
        let cel = Celula {
            cb: cy - h,
            zr: rec.zmin.floor() - 1.0,
            ex: cx + MARGEM - amin_g,
        };
        let estaca = s.estaca.metros();
        let (ex, cb, cy_, zr) = (cel.ex, cel.cb, cy, cel.zr);

        for trecho in &rec.terreno {
            pecas.push(peca_secao(
                CLASSE_SECAO_TERRENO,
                nome,
                estaca,
                Forma::Poli2d {
                    pontos: cel.linha(trecho),
                    fechada: false,
                },
            ));
        }
        for trecho in &rec.rocha {
            pecas.push(peca_secao(
                CLASSE_SECAO_ROCHA,
                nome,
                estaca,
                Forma::Poli2d {
                    pontos: cel.linha(trecho),
                    fechada: false,
                },
            ));
        }
        if !s.secao.vazia() {
            if rec.limpeza.len() >= 2 {
                pecas.push(peca_secao(
                    CLASSE_SECAO_LIMPEZA,
                    nome,
                    estaca,
                    Forma::Poli2d {
                        pontos: cel.linha(&rec.limpeza),
                        fechada: false,
                    },
                ));
            }
            if rec.trincheira.len() >= 2 {
                pecas.push(peca_secao(
                    CLASSE_SECAO_TRINCHEIRA,
                    nome,
                    estaca,
                    Forma::Poli2d {
                        pontos: cel.linha(&rec.trincheira),
                        fechada: false,
                    },
                ));
            }
            if rec.contorno.len() >= 2 {
                pecas.push(peca_secao(
                    CLASSE_SECAO_CONTORNO,
                    nome,
                    estaca,
                    Forma::Poli2d {
                        pontos: cel.linha(&rec.contorno),
                        fechada: false,
                    },
                ));
            }
            for pm in s.secao.poligonos() {
                for poli in &pm.poligonos {
                    if poli.len() >= 3 {
                        let pts = pontos_2d(poli);
                        pecas.push(peca_secao(
                            CLASSE_SECAO_ZONA,
                            nome,
                            estaca,
                            Forma::Hachura(cel.linha(&pts)),
                        ));
                    }
                }
            }
        }

        pecas.push(peca_secao(
            CLASSE_SECAO_EIXO,
            nome,
            estaca,
            Forma::Poli2d {
                pontos: vec![[ex, cb], [ex, cy_]],
                fechada: false,
            },
        ));
        pecas.push(peca_secao(
            CLASSE_SECAO_QUADRO,
            nome,
            estaca,
            Forma::Poli2d {
                pontos: vec![[cx, cb], [cx + w, cb], [cx + w, cy_], [cx, cy_]],
                fechada: true,
            },
        ));

        for cota in multiplos(zr, zr + h, PASSO_GRADE) {
            let y = cb + (cota - zr);
            pecas.push(peca_secao(
                CLASSE_SECAO_GRADE,
                nome,
                estaca,
                Forma::Poli2d {
                    pontos: vec![[cx, y], [cx + w, y]],
                    fechada: false,
                },
            ));
            pecas.push(peca_secao(
                CLASSE_SECAO_GRADE,
                nome,
                estaca,
                texto_2d([cx - 2.0, y], ALTURA_GRADE, fixo(cota, 0)),
            ));
        }
        for afast in multiplos(cx - ex, cx + w - ex, PASSO_GRADE) {
            let x = ex + afast;
            pecas.push(peca_secao(
                CLASSE_SECAO_GRADE,
                nome,
                estaca,
                Forma::Poli2d {
                    pontos: vec![[x, cb], [x, cy_]],
                    fechada: false,
                },
            ));
            pecas.push(peca_secao(
                CLASSE_SECAO_GRADE,
                nome,
                estaca,
                texto_2d([x, cb - 0.8], ALTURA_GRADE, fixo(afast, 0)),
            ));
        }

        pecas.push(peca_secao(
            CLASSE_SECAO_TITULO,
            nome,
            estaca,
            texto_2d(
                [cx, cy_ + 0.5],
                ALTURA_TITULO,
                estaca_texto(s.estaca, comprimento_estaca),
            ),
        ));

        for (k, valor) in textos_de_areas(s, comprimento_estaca)
            .into_iter()
            .enumerate()
        {
            pecas.push(peca_secao(
                CLASSE_SECAO_AREAS,
                nome,
                estaca,
                texto_2d([cx, cb - 2.0 - k as f64], ALTURA_AREAS, valor),
            ));
        }
    }

    Ok(pecas)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use civil_alinhamento::{EixoPlanta, ElementoPlanta};
    use civil_base::{Estaca, Origem, Ponto2, Ponto3, tol};
    use civil_secao::{
        CorredorEnsecadeira, CristaEnsecadeira, ParametrosEnsecadeira, SecaoTipoEnsecadeira,
        TrincheiraEnsecadeira, ZonaEnsecadeira,
    };
    use civil_superficie::Tin;

    fn origem() -> Origem {
        Origem::nova(Ponto2::novo(500_000.0, 7_000_000.0)).unwrap()
    }

    fn eixo_100m() -> EixoPlanta {
        EixoPlanta::novo(
            Estaca(0.0),
            vec![ElementoPlanta::Reta {
                a: Ponto2::novo(0.0, 0.0),
                b: Ponto2::novo(0.0, 100.0),
            }],
        )
        .unwrap()
        .0
    }

    fn tin_plano(z: f64) -> Tin {
        let o = origem().ponto();
        let m = 200.0;
        let pts = [
            Ponto3::novo(o.x - m, o.y - m, z),
            Ponto3::novo(o.x + m, o.y - m, z),
            Ponto3::novo(o.x + m, o.y + m, z),
            Ponto3::novo(o.x - m, o.y + m, z),
        ];
        Tin::de_triangulos(origem(), &pts, &[[0, 1, 2], [0, 2, 3]])
            .unwrap()
            .0
    }

    /// Terreno com vale no início e no fim (z = 0) e crista de ombreira no meio (z = 12 em y = 50).
    fn tin_com_ombreira_no_meio() -> Tin {
        let o = origem().ponto();
        let x0 = o.x - 100.0;
        let x1 = o.x + 100.0;
        let faixas = [
            (o.y - 20.0, 0.0),
            (o.y + 30.0, 0.0),
            (o.y + 45.0, 12.0),
            (o.y + 55.0, 12.0),
            (o.y + 70.0, 0.0),
            (o.y + 120.0, 0.0),
        ];
        let mut pts = Vec::new();
        for &(y, z) in &faixas {
            pts.push(Ponto3::novo(x0, y, z));
            pts.push(Ponto3::novo(x1, y, z));
        }
        let mut tris = Vec::new();
        for i in 0..(faixas.len() - 1) {
            let a = (2 * i) as u32;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            tris.push([a, b, d]);
            tris.push([a, d, c]);
        }
        Tin::de_triangulos(origem(), &pts, &tris).unwrap().0
    }

    fn secao_simples() -> SecaoTipoEnsecadeira {
        SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
            nome: "Montante".to_owned(),
            crista: CristaEnsecadeira::CotaFixa(10.0),
            largura_crista: 6.0,
            afastamento_crista: 0.0,
            talude_montante: 2.0,
            talude_jusante: 1.5,
            material_casca: "enrocamento".to_owned(),
            zonas: Vec::new(),
            espessura_limpeza: 0.0,
            trincheira: None,
            faixa_busca: 100.0,
        })
        .unwrap()
    }

    fn secao_completa() -> SecaoTipoEnsecadeira {
        SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
            nome: "Principal".to_owned(),
            crista: CristaEnsecadeira::CotaFixa(10.0),
            largura_crista: 6.0,
            afastamento_crista: 0.0,
            talude_montante: 2.0,
            talude_jusante: 1.5,
            material_casca: "enrocamento".to_owned(),
            zonas: vec![ZonaEnsecadeira {
                nome: "nucleo".to_owned(),
                material: "argila".to_owned(),
                afastamento: 0.0,
                largura_topo: 3.0,
                rebaixo_topo: 0.5,
                talude_montante: 0.5,
                talude_jusante: 0.5,
            }],
            espessura_limpeza: 0.5,
            trincheira: Some(TrincheiraEnsecadeira {
                largura_fundo: 2.0,
                talude: 1.0,
                afastamento: 0.0,
                material: "argila".to_owned(),
            }),
            faixa_busca: 100.0,
        })
        .unwrap()
    }

    #[test]
    fn planta_gera_cristas_pes_estacas_e_rotulos_na_camada() {
        let eixo = eixo_100m();
        let tin = tin_plano(0.0);
        let secao = secao_simples();
        let estacas = [Estaca(0.0), Estaca(50.0), Estaca(100.0)];
        let corredor = CorredorEnsecadeira::calcular(
            &eixo,
            None::<&civil_alinhamento::PerfilProjeto>,
            &tin,
            None,
            &secao,
            &estacas,
        )
        .unwrap();
        let projeto = CorredorEnsecadeiraDoProjeto {
            id: "montante".to_owned(),
            nome: "Montante".to_owned(),
            corredor,
            origem: tin.origem(),
            eixo,
            avisos: Vec::new(),
        };

        let pecas = pecas_da_planta(&projeto, 20.0);
        assert!(pecas.iter().all(|p| p.camada == CAMADA_ENSECADEIRA));
        assert!(pecas.iter().all(|p| p.nome == "Montante"));

        let cristas: Vec<&PecaEnsecadeira> =
            pecas.iter().filter(|p| p.classe == CLASSE_CRISTA).collect();
        let pes: Vec<&PecaEnsecadeira> = pecas.iter().filter(|p| p.classe == CLASSE_PE).collect();
        let tracos: Vec<&PecaEnsecadeira> =
            pecas.iter().filter(|p| p.classe == CLASSE_ESTACA).collect();
        let rotulos: Vec<&PecaEnsecadeira> =
            pecas.iter().filter(|p| p.classe == CLASSE_ROTULO).collect();

        assert_eq!(cristas.len(), 2, "bordas de montante e jusante da crista");
        assert_eq!(pes.len(), 2, "pés de montante e jusante");
        assert_eq!(tracos.len(), 3, "um traço por estaca");
        assert_eq!(rotulos.len(), 3, "um rótulo por estaca");

        let ox = origem().ponto().x;
        let crista_m = cristas
            .iter()
            .find(|p| p.lado == Some(Lado::Esquerdo))
            .unwrap();
        let Forma::Poli3d(pts_cm) = &crista_m.forma else {
            panic!("esperava Poli3d");
        };
        assert_eq!(pts_cm.len(), 3);
        assert!((pts_cm[0][0] - (ox - 3.0)).abs() <= tol::COMPRIMENTO);
        assert!((pts_cm[0][2] - 10.0).abs() <= tol::COMPRIMENTO);

        let pe_j = pes.iter().find(|p| p.lado == Some(Lado::Direito)).unwrap();
        let Forma::Poli3d(pts_pj) = &pe_j.forma else {
            panic!("esperava Poli3d");
        };
        assert_eq!(pts_pj.len(), 3);
        assert!((pts_pj[0][0] - (ox + 18.0)).abs() <= tol::COMPRIMENTO);
        assert!(pts_pj[0][2].abs() <= tol::COMPRIMENTO);
    }

    #[test]
    fn secao_em_ombreira_e_pulada_e_quebra_as_polilinhas_sem_ligar_por_cima() {
        let eixo = eixo_100m();
        let tin = tin_com_ombreira_no_meio();
        let secao = secao_simples();
        let estacas = [
            Estaca(0.0),
            Estaca(20.0),
            Estaca(50.0),
            Estaca(80.0),
            Estaca(100.0),
        ];
        let corredor = CorredorEnsecadeira::calcular(
            &eixo,
            None::<&civil_alinhamento::PerfilProjeto>,
            &tin,
            None,
            &secao,
            &estacas,
        )
        .unwrap();
        assert!(corredor.secoes()[2].secao.vazia());

        let projeto = CorredorEnsecadeiraDoProjeto {
            id: "montante".to_owned(),
            nome: "Montante".to_owned(),
            corredor,
            origem: tin.origem(),
            eixo,
            avisos: Vec::new(),
        };

        let pecas = pecas_da_planta(&projeto, 20.0);
        let cristas = pecas.iter().filter(|p| p.classe == CLASSE_CRISTA).count();
        let pes = pecas.iter().filter(|p| p.classe == CLASSE_PE).count();
        let tracos = pecas.iter().filter(|p| p.classe == CLASSE_ESTACA).count();
        let rotulos = pecas.iter().filter(|p| p.classe == CLASSE_ROTULO).count();

        assert_eq!(cristas, 4, "2 lados × 2 trechos separados pela ombreira");
        assert_eq!(pes, 4, "2 lados × 2 trechos separados pela ombreira");
        assert_eq!(tracos, 4, "estaca 50 (ombreira) pulada");
        assert_eq!(rotulos, 4, "rótulo da estaca 50 pulado");
    }

    #[test]
    fn secoes_geram_terreno_rocha_limpeza_trincheira_contorno_zonas_e_textos() {
        let eixo = eixo_100m();
        let terreno = tin_plano(0.0);
        let rocha = tin_plano(-3.0);
        let secao = secao_completa();
        let estacas = [Estaca(0.0), Estaca(50.0), Estaca(100.0)];
        let corredor = CorredorEnsecadeira::calcular(
            &eixo,
            None::<&civil_alinhamento::PerfilProjeto>,
            &terreno,
            Some(&rocha),
            &secao,
            &estacas,
        )
        .unwrap();
        let projeto = CorredorEnsecadeiraDoProjeto {
            id: "principal".to_owned(),
            nome: "Principal".to_owned(),
            corredor,
            origem: terreno.origem(),
            eixo,
            avisos: Vec::new(),
        };

        let pecas = pecas_das_secoes(&projeto, 20.0).unwrap();
        assert!(pecas.iter().all(|p| p.camada == CAMADA_ENSECADEIRA_SECOES));
        assert!(pecas.iter().all(|p| p.nome == "Principal"));

        let contar = |cl: &str| pecas.iter().filter(|p| p.classe == cl).count();
        assert_eq!(contar(CLASSE_SECAO_TERRENO), 3);
        assert_eq!(contar(CLASSE_SECAO_ROCHA), 3);
        assert_eq!(contar(CLASSE_SECAO_LIMPEZA), 3);
        assert_eq!(contar(CLASSE_SECAO_TRINCHEIRA), 3);
        assert_eq!(contar(CLASSE_SECAO_CONTORNO), 3);
        assert_eq!(contar(CLASSE_SECAO_EIXO), 3);
        assert_eq!(contar(CLASSE_SECAO_QUADRO), 3);
        assert_eq!(contar(CLASSE_SECAO_TITULO), 3);
        assert!(
            contar(CLASSE_SECAO_ZONA) >= 6,
            "cada seção deve ter hachuras para argila e enrocamento"
        );
        assert!(
            pecas
                .iter()
                .filter(|p| p.classe == CLASSE_SECAO_ZONA)
                .all(|p| matches!(p.forma, Forma::Hachura(ref pts) if pts.len() >= 3))
        );

        let textos_e0: Vec<&str> = pecas
            .iter()
            .filter(|p| p.classe == CLASSE_SECAO_AREAS && p.estaca == Some(0.0))
            .filter_map(|p| match &p.forma {
                Forma::Texto { valor, .. } => Some(valor.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            textos_e0.len(),
            5,
            "estaca + 2 materiais + limpeza + trincheira: {textos_e0:?}"
        );
        assert_eq!(
            textos_e0[0],
            format!("Estaca: {}", estaca_texto(Estaca(0.0), 20.0))
        );
        assert!(textos_e0.iter().any(|t| t.starts_with("Aterro (argila):")));
        assert!(
            textos_e0
                .iter()
                .any(|t| t.starts_with("Aterro (enrocamento):"))
        );
        assert!(textos_e0.iter().any(|t| t.starts_with("Limpeza:")));
        assert!(textos_e0.iter().any(|t| t.starts_with("Trincheira:")));
    }

    #[test]
    fn secoes_desenham_celula_de_ombreira_sem_contorno_nem_hachura() {
        let eixo = eixo_100m();
        let tin = tin_com_ombreira_no_meio();
        let secao = secao_simples();
        let estacas = [Estaca(0.0), Estaca(50.0), Estaca(100.0)];
        let corredor = CorredorEnsecadeira::calcular(
            &eixo,
            None::<&civil_alinhamento::PerfilProjeto>,
            &tin,
            None,
            &secao,
            &estacas,
        )
        .unwrap();
        assert!(corredor.secoes()[1].secao.vazia());
        let projeto = CorredorEnsecadeiraDoProjeto {
            id: "montante".to_owned(),
            nome: "Montante".to_owned(),
            corredor,
            origem: tin.origem(),
            eixo,
            avisos: Vec::new(),
        };

        let pecas = pecas_das_secoes(&projeto, 20.0).unwrap();
        let da_ombreira: Vec<&PecaEnsecadeira> =
            pecas.iter().filter(|p| p.estaca == Some(50.0)).collect();
        assert!(
            da_ombreira.iter().any(|p| p.classe == CLASSE_SECAO_TERRENO),
            "terreno deve aparecer na ombreira"
        );
        assert!(
            da_ombreira.iter().any(|p| p.classe == CLASSE_SECAO_QUADRO),
            "quadro deve aparecer na ombreira"
        );
        assert!(
            da_ombreira.iter().any(|p| p.classe == CLASSE_SECAO_TITULO),
            "título deve aparecer na ombreira"
        );
        assert!(
            !da_ombreira
                .iter()
                .any(|p| p.classe == CLASSE_SECAO_CONTORNO || p.classe == CLASSE_SECAO_ZONA),
            "ombreira não tem contorno nem hachura"
        );
        let areas_ombreira: Vec<&str> = da_ombreira
            .iter()
            .filter(|p| p.classe == CLASSE_SECAO_AREAS)
            .filter_map(|p| match &p.forma {
                Forma::Texto { valor, .. } => Some(valor.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            areas_ombreira
                .iter()
                .any(|t| t == &"Aterro (enrocamento): 0,000 m²"),
            "{areas_ombreira:?}"
        );
    }

    #[test]
    fn secoes_recusam_acima_de_max_secoes() {
        let eixo = eixo_100m();
        let tin = tin_plano(0.0);
        let secao = secao_simples();
        let n = MAX_SECOES + 1;
        let estacas: Vec<Estaca> = (0..n)
            .map(|i| Estaca(i as f64 * 100.0 / (n - 1) as f64))
            .collect();
        let corredor = CorredorEnsecadeira::calcular(
            &eixo,
            None::<&civil_alinhamento::PerfilProjeto>,
            &tin,
            None,
            &secao,
            &estacas,
        )
        .unwrap();
        let projeto = CorredorEnsecadeiraDoProjeto {
            id: "montante".to_owned(),
            nome: "Montante".to_owned(),
            corredor,
            origem: tin.origem(),
            eixo,
            avisos: Vec::new(),
        };

        let erro = pecas_das_secoes(&projeto, 20.0).unwrap_err();
        assert!(erro.contains("passam do limite"), "{erro}");
    }
}

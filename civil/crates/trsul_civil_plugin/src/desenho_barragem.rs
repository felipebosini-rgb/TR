//! Geometria pura da planta e das seções transversais de barragem de aterro (sem `HostApi`).
//!
//! Planta (camada [`CAMADA_BARRAGEM`] = `TRS-BARRAGEM`):
//! - bordas da crista (montante e jusante), classe `BARRAGEM_CRISTA`;
//! - pés dos taludes (montante e jusante), classe `BARRAGEM_PE`;
//! - traço transversal de cada estaca entre os pés, classe `BARRAGEM_ESTACA`;
//! - rótulo da estaca na ponta do traço, classe `BARRAGEM_ROTULO`.
//!
//! Seções transversais (camada [`CAMADA_BARRAGEM_SECOES`] = `TRS-BARRAGEM-SECOES`, escala 1:1):
//! - terreno, rocha, limpeza, trincheira, contorno externo (com bermas), zonas hachuradas
//!   (tapete, zonas medidas/polilinha, proteções e casca), eixo, quadro, grade, título e quadro
//!   de áreas.

use civil_base::{Ponto2, tol};
use civil_cli::formato::fixo;
use civil_cli::{CorredorBarragemDoProjeto, estaca_texto};
use civil_secao::{Lado, SecaoBarragemNoCorredor};

use crate::desenho_canal::{
    ALTURA_ESTACA, Forma, MAX_SECOES, ligar, no_desenho, recortar, rotulo_da_estaca,
};
use crate::desenho_eixo::{AFASTAMENTO_QUADRO, vertices_do_eixo};

/// Camada da planta da barragem.
pub(crate) const CAMADA_BARRAGEM: &str = "TRS-BARRAGEM";
/// Camada das seções transversais da barragem (escala 1:1).
pub(crate) const CAMADA_BARRAGEM_SECOES: &str = "TRS-BARRAGEM-SECOES";

/// Classe XDATA das bordas da crista (montante e jusante).
pub(crate) const CLASSE_CRISTA: &str = "BARRAGEM_CRISTA";
/// Classe XDATA dos pés dos taludes (montante e jusante).
pub(crate) const CLASSE_PE: &str = "BARRAGEM_PE";
/// Classe XDATA dos traços transversais de estaca.
pub(crate) const CLASSE_ESTACA: &str = "BARRAGEM_ESTACA";
/// Classe XDATA dos rótulos de estaca.
pub(crate) const CLASSE_ROTULO: &str = "BARRAGEM_ROTULO";

/// Todas as classes gravadas pelo comando `TRS_BARRAGEM`.
pub(crate) const CLASSES_BARRAGEM: [&str; 4] =
    [CLASSE_CRISTA, CLASSE_PE, CLASSE_ESTACA, CLASSE_ROTULO];

/// Classe XDATA da linha de terreno na seção transversal.
pub(crate) const CLASSE_SECAO_TERRENO: &str = "BARRAGEM_SECAO_TERRENO";
/// Classe XDATA do topo de rocha na seção transversal.
pub(crate) const CLASSE_SECAO_ROCHA: &str = "BARRAGEM_SECAO_ROCHA";
/// Classe XDATA da linha de limpeza na seção transversal.
pub(crate) const CLASSE_SECAO_LIMPEZA: &str = "BARRAGEM_SECAO_LIMPEZA";
/// Classe XDATA da escavação da trincheira na seção transversal.
pub(crate) const CLASSE_SECAO_TRINCHEIRA: &str = "BARRAGEM_SECAO_TRINCHEIRA";
/// Classe XDATA do contorno externo da barragem na seção transversal.
pub(crate) const CLASSE_SECAO_CONTORNO: &str = "BARRAGEM_SECAO_CONTORNO";
/// Classe XDATA das zonas hachuradas por material na seção transversal.
pub(crate) const CLASSE_SECAO_ZONA: &str = "BARRAGEM_SECAO_ZONA";
/// Classe XDATA do eixo vertical da seção transversal.
pub(crate) const CLASSE_SECAO_EIXO: &str = "BARRAGEM_SECAO_EIXO";
/// Classe XDATA do quadro da célula de seção transversal.
pub(crate) const CLASSE_SECAO_QUADRO: &str = "BARRAGEM_SECAO_QUADRO";
/// Classe XDATA das linhas e rótulos da grade de seção transversal.
pub(crate) const CLASSE_SECAO_GRADE: &str = "BARRAGEM_SECAO_GRADE";
/// Classe XDATA do título (estaca) da seção transversal.
pub(crate) const CLASSE_SECAO_TITULO: &str = "BARRAGEM_SECAO_TITULO";
/// Classe XDATA dos textos de estaca e áreas da seção transversal.
pub(crate) const CLASSE_SECAO_AREAS: &str = "BARRAGEM_SECAO_AREAS";

/// Todas as classes gravadas pelo comando `TRS_BARRAGEMSECOES`.
pub(crate) const CLASSES_BARRAGEM_SECOES: [&str; 11] = [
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

const MARGEM: f64 = 5.0;
const ESPACO_COLUNA: f64 = 10.0;
const ESPACO_LINHA: f64 = 16.0;
const FOLGA_LARGURA: f64 = 10.0;
const PASSO_LARGURA: f64 = 10.0;
const FOLGA_ALTURA: f64 = 4.0;
const PASSO_ALTURA: f64 = 5.0;
const PASSO_GRADE: f64 = 5.0;
const ALTURA_GRADE: f64 = 0.4;
const ALTURA_AREAS: f64 = 0.6;
const ALTURA_TITULO: f64 = 1.0;

/// Uma peça geométrica da barragem (planta ou seção), pronta para conversão em entidade CAD.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PecaBarragem {
    /// Classe XDATA (`BARRAGEM_*` ou `BARRAGEM_SECAO_*`).
    pub classe: &'static str,
    /// Camada da entidade (`TRS-BARRAGEM` ou `TRS-BARRAGEM-SECOES`).
    pub camada: &'static str,
    /// Nome da barragem (gravado no XDATA para isolar o redesenho por barragem).
    pub nome: String,
    /// Estaca em metros, quando a peça pertence a uma única seção.
    pub estaca: Option<f64>,
    /// Lado (`Esquerdo` = montante, `Direito` = jusante), quando aplicável.
    pub lado: Option<Lado>,
    /// Geometria da peça em coordenadas globais.
    pub forma: Forma,
}

fn ponto_3d(origem: &civil_base::Origem, s: &SecaoBarragemNoCorredor, a: f64, z: f64) -> [f64; 3] {
    let q = no_desenho(origem, s.ponto, s.azimute, a);
    [q.x, q.y, z]
}

fn pontos_2d(linha: &[Ponto2]) -> Vec<[f64; 2]> {
    linha.iter().map(|p| [p.x, p.y]).collect()
}

fn trechos_validos(trechos: Vec<Vec<[f64; 2]>>) -> Vec<Vec<[f64; 2]>> {
    trechos.into_iter().filter(|t| t.len() >= 2).collect()
}

/// Gera as peças da planta de uma barragem a partir do corredor já calculado.
pub(crate) fn pecas_da_planta(
    c: &CorredorBarragemDoProjeto,
    comprimento_estaca: f64,
) -> Vec<PecaBarragem> {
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
            pecas.push(PecaBarragem {
                classe: CLASSE_ESTACA,
                camada: CAMADA_BARRAGEM,
                nome: nome.to_owned(),
                estaca: Some(estaca),
                lado: None,
                forma: Forma::Linha(a, b),
            });
            let (ancora, rotacao) = rotulo_da_estaca(a, b);
            pecas.push(PecaBarragem {
                classe: CLASSE_ROTULO,
                camada: CAMADA_BARRAGEM,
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
            pecas.push(PecaBarragem {
                classe: CLASSE_CRISTA,
                camada: CAMADA_BARRAGEM,
                nome: nome.to_owned(),
                estaca: None,
                lado: Some(lado),
                forma: Forma::Poli3d(trecho),
            });
        }
    }

    for (lado, pontos) in [(Lado::Esquerdo, &pe_m), (Lado::Direito, &pe_j)] {
        for trecho in ligar(pontos) {
            pecas.push(PecaBarragem {
                classe: CLASSE_PE,
                camada: CAMADA_BARRAGEM,
                nome: nome.to_owned(),
                estaca: None,
                lado: Some(lado),
                forma: Forma::Poli3d(trecho),
            });
        }
    }

    pecas
}

struct RecorteBarragem {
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

fn recortar_secao_barragem(s: &SecaoBarragemNoCorredor) -> RecorteBarragem {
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

    RecorteBarragem {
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

fn peca_secao(classe: &'static str, nome: &str, estaca: f64, forma: Forma) -> PecaBarragem {
    PecaBarragem {
        classe,
        camada: CAMADA_BARRAGEM_SECOES,
        nome: nome.to_owned(),
        estaca: Some(estaca),
        lado: None,
        forma,
    }
}

fn textos_de_areas(s: &SecaoBarragemNoCorredor, comprimento_estaca: f64) -> Vec<String> {
    let mut linhas = Vec::with_capacity(s.secao.areas_materiais().len() + 6);
    linhas.push(format!(
        "Estaca: {}",
        estaca_texto(s.estaca, comprimento_estaca)
    ));
    for am in s.secao.areas_materiais() {
        linhas.push(format!("Aterro ({}): {} m²", am.material, fixo(am.area, 3)));
    }
    linhas.push(format!("Tapete: {} m²", fixo(s.secao.area_tapete(), 3)));
    linhas.push(format!(
        "Proteção M/J: {}/{} m²",
        fixo(s.secao.area_protecao_montante(), 3),
        fixo(s.secao.area_protecao_jusante(), 3)
    ));
    linhas.push(format!("Limpeza: {} m²", fixo(s.secao.area_limpeza(), 3)));
    linhas.push(format!(
        "Trincheira: {} m²",
        fixo(s.secao.area_trincheira(), 3)
    ));
    linhas
}

/// Gera as peças das seções transversais de uma barragem (`BARRAGEM_SECAO_*`), em grade,
/// na escala 1:1, na camada [`CAMADA_BARRAGEM_SECOES`].
///
/// # Erros
/// Mais de [`MAX_SECOES`] seções: nada é desenhado.
pub(crate) fn pecas_das_secoes(
    c: &CorredorBarragemDoProjeto,
    comprimento_estaca: f64,
) -> Result<Vec<PecaBarragem>, String> {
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

    let recortes: Vec<RecorteBarragem> = secoes.iter().map(recortar_secao_barragem).collect();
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
        .map(|s| s.secao.areas_materiais().len() + 5)
        .max()
        .unwrap_or(6);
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

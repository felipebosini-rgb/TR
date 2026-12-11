//! Geometria do canal de desvio para o desenho (passo 4C, C4). Só números, sem `HostApi`: o comando
//! (`canal.rs`, `secoes.rs`) cria as entidades a partir destas peças.
//!
//! Planta (camadas `TRS-DESVIO-CANAL` e `TRS-DESVIO-ESCAVACAO`): pé e crista dos dois lados, bermas,
//! linha de estaca com o texto e a malha de escavação em faces. Seções (`TRS-DESVIO-SECOES`): uma
//! célula por seção, na escala 1:1, em grade, com a área de cada corte. Coordenadas do desenho são
//! globais (`Origem::para_global2`); as da seção são (afastamento, cota) mapeadas para a célula.

use civil_base::{Origem, Ponto2, Ponto3, tol};
use civil_cli::formato::fixo;
use civil_cli::{CorredorDoProjeto, estaca_texto};
use civil_secao::{Lado, SecaoNoCorredor};
use civil_superficie::{Superficie, Tin};

use crate::desenho_eixo::{
    AFASTAMENTO_QUADRO, pontos_do_perfil, quadro_do_perfil, vertices_do_eixo,
};

/// Camada das linhas da planta do canal (pé, crista, bermas, estaca).
pub(crate) const CAMADA_CANAL: &str = "TRS-DESVIO-CANAL";
/// Camada da malha de escavação (faces em planta), desligada na criação.
pub(crate) const CAMADA_ESCAVACAO: &str = "TRS-DESVIO-ESCAVACAO";
/// Camada das seções (escala 1:1).
pub(crate) const CAMADA_SECOES: &str = "TRS-DESVIO-SECOES";
/// Camada do terreno final (o terreno com a escavação colada), desligada na criação.
pub(crate) const CAMADA_TERRENO_FINAL: &str = "TRS-DESVIO-TERRENO-FINAL";

/// Contexto de camadas e classes XDATA de uma estrutura (canal ou acesso).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ContextoDesenho {
    pub camada_planta: &'static str,
    pub camada_escavacao: &'static str,
    pub camada_secoes: &'static str,
    pub camada_terreno_final: Option<&'static str>,
    pub classe_pe: &'static str,
    pub classe_crista: &'static str,
    pub classe_berma: &'static str,
    pub classe_estaca: &'static str,
    pub classe_escavacao: &'static str,
    pub classe_terreno_final: &'static str,
    pub classe_secao_terreno: &'static str,
    pub classe_secao_rocha: &'static str,
    pub classe_secao_face: &'static str,
    pub classe_secao_escavacao: &'static str,
    pub classe_secao_revestimento: &'static str,
    pub classe_secao_eixo: &'static str,
    pub classe_secao_quadro: &'static str,
    pub classe_secao_grade: &'static str,
    pub classe_secao_titulo: &'static str,
    pub classe_secao_areas: &'static str,
}

impl ContextoDesenho {
    pub(crate) fn classes_planta(&self) -> Vec<&'static str> {
        let mut v = vec![
            self.classe_pe,
            self.classe_crista,
            self.classe_berma,
            self.classe_estaca,
            self.classe_escavacao,
        ];
        if self.camada_terreno_final.is_some() {
            v.push(self.classe_terreno_final);
        }
        v
    }

    pub(crate) fn classes_secoes(&self) -> [&'static str; 10] {
        [
            self.classe_secao_terreno,
            self.classe_secao_rocha,
            self.classe_secao_face,
            self.classe_secao_escavacao,
            self.classe_secao_revestimento,
            self.classe_secao_eixo,
            self.classe_secao_quadro,
            self.classe_secao_grade,
            self.classe_secao_titulo,
            self.classe_secao_areas,
        ]
    }
}

/// Contexto padrão do canal de desvio.
pub(crate) const CONTEXTO_CANAL: ContextoDesenho = ContextoDesenho {
    camada_planta: CAMADA_CANAL,
    camada_escavacao: CAMADA_ESCAVACAO,
    camada_secoes: CAMADA_SECOES,
    camada_terreno_final: Some(CAMADA_TERRENO_FINAL),
    classe_pe: "CANAL_PE",
    classe_crista: "CANAL_CRISTA",
    classe_berma: "CANAL_BERMA",
    classe_estaca: "CANAL_ESTACA",
    classe_escavacao: "CANAL_ESCAVACAO",
    classe_terreno_final: "CANAL_TERRENO_FINAL",
    classe_secao_terreno: "SECAO_TERRENO",
    classe_secao_rocha: "SECAO_ROCHA",
    classe_secao_face: "SECAO_FACE",
    classe_secao_escavacao: "SECAO_ESCAVACAO",
    classe_secao_revestimento: "SECAO_REVESTIMENTO",
    classe_secao_eixo: "SECAO_EIXO",
    classe_secao_quadro: "SECAO_QUADRO",
    classe_secao_grade: "SECAO_GRADE",
    classe_secao_titulo: "SECAO_TITULO",
    classe_secao_areas: "SECAO_AREAS",
};

/// Contexto padrão de um acesso de obra.
pub(crate) const CONTEXTO_ACESSO: ContextoDesenho = ContextoDesenho {
    camada_planta: "TRS-ACESSO",
    camada_escavacao: "TRS-ACESSO-ESCAVACAO",
    camada_secoes: "TRS-ACESSO-SECOES",
    camada_terreno_final: None,
    classe_pe: "ACESSO_PE",
    classe_crista: "ACESSO_CRISTA",
    classe_berma: "ACESSO_BERMA",
    classe_estaca: "ACESSO_ESTACA",
    classe_escavacao: "ACESSO_ESCAVACAO",
    classe_terreno_final: "ACESSO_TERRENO_FINAL",
    classe_secao_terreno: "ACESSO_SECAO_TERRENO",
    classe_secao_rocha: "ACESSO_SECAO_ROCHA",
    classe_secao_face: "ACESSO_SECAO_FACE",
    classe_secao_escavacao: "ACESSO_SECAO_ESCAVACAO",
    classe_secao_revestimento: "ACESSO_SECAO_REVESTIMENTO",
    classe_secao_eixo: "ACESSO_SECAO_EIXO",
    classe_secao_quadro: "ACESSO_SECAO_QUADRO",
    classe_secao_grade: "ACESSO_SECAO_GRADE",
    classe_secao_titulo: "ACESSO_SECAO_TITULO",
    classe_secao_areas: "ACESSO_SECAO_AREAS",
};

/// Triângulos da malha de escavação acima dos quais nenhuma face é desenhada.
pub(crate) const MAX_FACES: usize = 100_000;
/// Seções acima das quais o comando recusa o desenho (o card pede todas as estacas: o teto recusa).
pub(crate) const MAX_SECOES: usize = 2_000;

/// Margem, em metros, da janela de recorte em volta da face e da escavação; também a margem à
/// esquerda da célula (`ex = cx + MARGEM - amin`).
const MARGEM: f64 = 5.0;
/// Espaço entre duas células na mesma linha da grade, em metros de desenho.
const ESPACO_COLUNA: f64 = 10.0;
/// Espaço entre duas linhas da grade, em metros de desenho.
const ESPACO_LINHA: f64 = 16.0;
/// Folga horizontal da célula (além da faixa de afastamentos), em metros.
const FOLGA_LARGURA: f64 = 10.0;
/// Passo do arredondamento da largura da célula, em metros.
const PASSO_LARGURA: f64 = 10.0;
/// Folga vertical da célula (além da faixa de cotas), em metros.
const FOLGA_ALTURA: f64 = 4.0;
/// Passo do arredondamento da altura da célula, em metros.
const PASSO_ALTURA: f64 = 5.0;
/// Espaçamento da grade (cota e afastamento), em metros.
const PASSO_GRADE: f64 = 5.0;
/// Altura do texto da estaca na planta, em metros.
pub(crate) const ALTURA_ESTACA: f64 = 1.0;
/// Altura dos rótulos da grade, em metros.
const ALTURA_GRADE: f64 = 0.4;
/// Altura dos textos de área, em metros.
const ALTURA_AREAS: f64 = 0.6;
/// Altura do título da seção, em metros.
const ALTURA_TITULO: f64 = 1.0;

/// Forma de uma peça, em números (sem entidade).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Forma {
    /// Polilinha 3D aberta (só na planta).
    Poli3d(Vec<[f64; 3]>),
    /// Polilinha 2D (seções); `fechada` quando liga o último ponto ao primeiro.
    Poli2d {
        /// Vértices.
        pontos: Vec<[f64; 2]>,
        /// `true` se a polilinha é fechada.
        fechada: bool,
    },
    /// Segmento 3D.
    Linha([f64; 3], [f64; 3]),
    /// Texto: ponto de inserção, altura, rotação em radianos e conteúdo.
    Texto {
        /// Ponto de inserção.
        ponto: [f64; 3],
        /// Altura, em metros de desenho.
        altura: f64,
        /// Rotação em radianos.
        rotacao: f64,
        /// Conteúdo.
        valor: String,
    },
    /// Face 3D; o quarto canto é o terceiro.
    Face([[f64; 3]; 3]),
    /// Contorno fechado de hachura sólida (2D).
    Hachura(Vec<[f64; 2]>),
}

/// Uma peça do desenho: classe (carimbo), camada, estaca e lado quando couber, e a forma.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Peca {
    /// Classe, gravada no carimbo XDATA (ex.: `CANAL_PE`).
    pub classe: &'static str,
    /// Camada da entidade.
    pub camada: &'static str,
    /// Estaca da seção, em metros, quando a peça é de uma seção só.
    pub estaca: Option<f64>,
    /// Lado, quando a peça é de um lado do canal.
    pub lado: Option<Lado>,
    /// Geometria.
    pub forma: Forma,
}

/// Vértices `[a, z]` de uma linha de seção.
fn pontos(linha: &[Ponto2]) -> Vec<[f64; 2]> {
    linha.iter().map(|p| [p.x, p.y]).collect()
}

/// Ponto da seção (afastamento `a`, cota `z`) no desenho, global e em 3D. Mesmo sentido do
/// `direita` do corredor: o afastamento positivo vai para a direita de quem anda no sentido
/// crescente das estacas.
fn ponto_3d(c: &CorredorDoProjeto, s: &SecaoNoCorredor, a: f64, z: f64) -> [f64; 3] {
    let q = no_desenho(&c.origem, s.ponto, s.azimute, a);
    [q.x, q.y, z]
}

/// Afastamento `a` a partir do ponto do eixo, com o azimute dado, em coordenadas globais.
pub(crate) fn no_desenho(origem: &Origem, ponto: Ponto2, azimute: f64, a: f64) -> Ponto2 {
    origem.para_global2(Ponto2::novo(
        ponto.x + a * azimute.cos(),
        ponto.y - a * azimute.sin(),
    ))
}

/// Bermas de um lado, percorrendo a face da borda para fora. Berma: segmento horizontal (|Δz| até a
/// tolerância) com largura maior que a tolerância. Devolve, por berma em ordem, (borda interna,
/// borda externa), a interna é a que está mais perto do eixo. Sem a borda do fundo na face, nenhuma.
pub(crate) fn bermas(face: &[[f64; 2]], meio_fundo: f64, lado: Lado) -> Vec<([f64; 2], [f64; 2])> {
    let trecho: Vec<[f64; 2]> = match lado {
        // Último índice com x <= -b + tol: a borda esquerda do fundo; para fora é indo para trás.
        Lado::Esquerdo => match face
            .iter()
            .rposition(|p| p[0] <= -meio_fundo + tol::COMPRIMENTO)
        {
            Some(i) => face.iter().take(i + 1).rev().copied().collect(),
            None => return Vec::new(),
        },
        // Primeiro índice com x >= b - tol: a borda direita do fundo; para fora é indo para frente.
        Lado::Direito => match face
            .iter()
            .position(|p| p[0] >= meio_fundo - tol::COMPRIMENTO)
        {
            Some(i) => face.iter().skip(i).copied().collect(),
            None => return Vec::new(),
        },
    };
    let mut bermas = Vec::new();
    for par in trecho.windows(2) {
        if let [p, q] = par
            && (p[1] - q[1]).abs() <= tol::COMPRIMENTO
            && (p[0] - q[0]).abs() > tol::COMPRIMENTO
        {
            if p[0].abs() <= q[0].abs() {
                bermas.push((*p, *q));
            } else {
                bermas.push((*q, *p));
            }
        }
    }
    bermas
}

/// Junta os pontos `Some` consecutivos em polilinhas. Um trecho de um ponto só é descartado.
pub(crate) fn ligar(pontos: &[Option<[f64; 3]>]) -> Vec<Vec<[f64; 3]>> {
    let mut trechos = Vec::new();
    let mut atual: Vec<[f64; 3]> = Vec::new();
    for ponto in pontos {
        match ponto {
            Some(p) => atual.push(*p),
            None => {
                if atual.len() >= 2 {
                    trechos.push(std::mem::take(&mut atual));
                }
                atual.clear();
            }
        }
    }
    if atual.len() >= 2 {
        trechos.push(atual);
    }
    trechos
}

/// Distância de `p` ao segmento `ab`.
fn distancia_ao_segmento(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let quadrado = dx * dx + dy * dy;
    let t = if quadrado <= 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / quadrado).clamp(0.0, 1.0)
    };
    let (x, y) = (a[0] + t * dx, a[1] + t * dy);
    ((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt()
}

/// `true` se os dois pontos coincidem na tolerância de comprimento, nos dois eixos.
fn iguais(p: &[f64; 2], q: &[f64; 2]) -> bool {
    (p[0] - q[0]).abs() <= tol::COMPRIMENTO && (p[1] - q[1]).abs() <= tol::COMPRIMENTO
}

/// Contorno da hachura do revestimento, em (afastamento, cota). `e` é a linha de escavação e `f` a
/// face, ambas da esquerda para a direita. Tira o prefixo e o sufixo comuns; o contorno segue `e`
/// no trecho diferente e volta pela face. Início e fim de `e` seguem a mesma regra (o ponto de
/// `e` que está sobre a face conta como do lado comum), para o contorno não ter espigão. Vazio se
/// sobrar menos de 3 pontos distintos.
///
/// A hachura é ilustrativa: a área oficial é a do texto da seção.
pub(crate) fn contorno_do_revestimento(e: &[[f64; 2]], f: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let (n, m) = (e.len(), f.len());
    let k = e
        .iter()
        .zip(f.iter())
        .take_while(|(p, q)| iguais(p, q))
        .count();
    let s = e
        .iter()
        .rev()
        .zip(f.iter().rev())
        .take_while(|(p, q)| iguais(p, q))
        .count()
        .min(n.min(m).saturating_sub(k));
    // O início de E: E[k] se estiver sobre a face entre F[k-1] e F[k]; senão o último comum, E[k-1].
    let sobre_a_face = match (e.get(k), k.checked_sub(1).and_then(|i| f.get(i)), f.get(k)) {
        (Some(ek), Some(a), Some(b)) => distancia_ao_segmento(*ek, *a, *b) <= tol::COMPRIMENTO,
        _ => false,
    };
    let inicio_e = if sobre_a_face { k } else { k.saturating_sub(1) };
    // O fim de E é simétrico ao início: j = n-s-1 é o último índice de E fora do sufixo comum. Se
    // E[j] está sobre o último segmento de F antes do sufixo, E termina em E[j]; senão, em E[n-s].
    let fim_e = if s > 0 {
        let sobre_o_fim = match (
            n.checked_sub(s + 1).and_then(|j| e.get(j)),
            m.checked_sub(s + 1).and_then(|i| f.get(i)),
            f.get(m - s),
        ) {
            (Some(ej), Some(a), Some(b)) => distancia_ao_segmento(*ej, *a, *b) <= tol::COMPRIMENTO,
            _ => false,
        };
        if sobre_o_fim { n - s } else { n - s + 1 }
    } else {
        n
    };
    if fim_e <= inicio_e {
        return Vec::new();
    }
    let mut contorno: Vec<[f64; 2]> = e
        .iter()
        .skip(inicio_e)
        .take(fim_e - inicio_e)
        .copied()
        .collect();
    if m - s > k {
        contorno.extend(f.iter().skip(k).take(m - s - k).rev().copied());
    }
    let mut limpo: Vec<[f64; 2]> = Vec::new();
    for p in contorno {
        if limpo.last().is_none_or(|ultimo| !iguais(ultimo, &p)) {
            limpo.push(p);
        }
    }
    while limpo.len() > 1
        && limpo
            .first()
            .zip(limpo.last())
            .is_some_and(|(a, b)| iguais(a, b))
    {
        limpo.pop();
    }
    if limpo.len() < 3 { Vec::new() } else { limpo }
}

/// Recorte de `linha` à faixa de afastamento `[lo, hi]`. Devolve os trechos dentro da faixa, com a
/// cota interpolada nas bordas. Um trecho é uma sequência contínua; pode sobrar de um ponto só.
pub(crate) fn recortar(linha: &[[f64; 2]], lo: f64, hi: f64) -> Vec<Vec<[f64; 2]>> {
    let mut trechos: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut atual: Vec<[f64; 2]> = Vec::new();
    for par in linha.windows(2) {
        let [p, q] = par else { continue };
        let (p, q) = (*p, *q);
        let dx = q[0] - p[0];
        let (t0, t1) = if dx.abs() <= tol::COMPRIMENTO {
            if (lo..=hi).contains(&p[0]) {
                (0.0, 1.0)
            } else {
                atual = fechar(&mut trechos, atual);
                continue;
            }
        } else {
            let ta = (lo - p[0]) / dx;
            let tb = (hi - p[0]) / dx;
            let (menor, maior) = if ta <= tb { (ta, tb) } else { (tb, ta) };
            let (t0, t1) = (menor.max(0.0), maior.min(1.0));
            if t0 > t1 {
                atual = fechar(&mut trechos, atual);
                continue;
            }
            (t0, t1)
        };
        let ponto = |t: f64| [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])];
        let a = ponto(t0);
        let b = ponto(t1);
        if atual.last().is_none_or(|ultimo| !iguais(ultimo, &a)) {
            atual = fechar(&mut trechos, atual);
            atual.push(a);
        }
        if !iguais(&a, &b) {
            atual.push(b);
        }
        if t1 < 1.0 {
            atual = fechar(&mut trechos, atual);
        }
    }
    if !atual.is_empty() {
        trechos.push(atual);
    }
    trechos
}

/// Guarda o trecho em curso (se houver) e devolve um vazio para o próximo.
fn fechar(trechos: &mut Vec<Vec<[f64; 2]>>, atual: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    if !atual.is_empty() {
        trechos.push(atual);
    }
    Vec::new()
}

/// Trechos com ao menos 2 pontos (os de um ponto não são desenhados).
fn trechos_validos(trechos: Vec<Vec<[f64; 2]>>) -> Vec<Vec<[f64; 2]>> {
    trechos.into_iter().filter(|t| t.len() >= 2).collect()
}

/// Âncora e rotação do texto da estaca, dadas as pontas da linha (crista esquerda `a`, direita `b`).
/// A rotação é a da linha em planta, da esquerda para a direita; se o texto ficaria de cabeça para
/// baixo (cosseno negativo), gira meia volta e ancora na crista direita.
pub(crate) fn rotulo_da_estaca(a: [f64; 3], b: [f64; 3]) -> ([f64; 3], f64) {
    let rotacao = (b[1] - a[1]).atan2(b[0] - a[0]);
    if rotacao.cos() < 0.0 {
        (b, rotacao + std::f64::consts::PI)
    } else {
        (a, rotacao)
    }
}

/// Peças da planta do canal (`CANAL_*`) e avisos (malha acima de `MAX_FACES`).
#[cfg(test)]
pub(crate) fn pecas_da_planta(
    c: &CorredorDoProjeto,
    p: &civil_cli::projeto::Projeto,
) -> (Vec<Peca>, Vec<String>) {
    pecas_da_planta_em(c, p, &CONTEXTO_CANAL)
}

/// Peças da planta da estrutura (`ctx`) e avisos (malha acima de `MAX_FACES`).
pub(crate) fn pecas_da_planta_em(
    c: &CorredorDoProjeto,
    p: &civil_cli::projeto::Projeto,
    ctx: &ContextoDesenho,
) -> (Vec<Peca>, Vec<String>) {
    let mut pecas = Vec::new();
    let mut avisos = Vec::new();
    let secoes = c.corredor.secoes();
    let meio = p.largura_fundo / 2.0;

    for (lado, sinal) in [(Lado::Esquerdo, -meio), (Lado::Direito, meio)] {
        let pe: Vec<[f64; 3]> = secoes
            .iter()
            .map(|s| ponto_3d(c, s, sinal, s.cota_fundo))
            .collect();
        pecas.push(Peca {
            classe: ctx.classe_pe,
            camada: ctx.camada_planta,
            estaca: None,
            lado: Some(lado),
            forma: Forma::Poli3d(pe),
        });
        // Crista: a ponta da face do lado. Em aterro, a ponta é o pé do aterro.
        let crista: Vec<[f64; 3]> = secoes
            .iter()
            .filter_map(|s| {
                let face = pontos(s.secao.face());
                let ponta = match lado {
                    Lado::Esquerdo => face.first().copied(),
                    Lado::Direito => face.last().copied(),
                }?;
                Some(ponto_3d(c, s, ponta[0], ponta[1]))
            })
            .collect();
        pecas.push(Peca {
            classe: ctx.classe_crista,
            camada: ctx.camada_planta,
            estaca: None,
            lado: Some(lado),
            forma: Forma::Poli3d(crista),
        });
    }

    for lado in [Lado::Esquerdo, Lado::Direito] {
        let por_secao: Vec<(&SecaoNoCorredor, Vec<Berma>)> = secoes
            .iter()
            .map(|s| (s, bermas(&pontos(s.secao.face()), meio, lado)))
            .collect();
        let maximo = por_secao.iter().map(|(_, b)| b.len()).max().unwrap_or(0);
        for k in 0..maximo {
            for interna in [true, false] {
                let linha: Vec<Option<[f64; 3]>> = por_secao
                    .iter()
                    .map(|(s, b)| {
                        b.get(k).map(|(int, ext)| {
                            let q = if interna { int } else { ext };
                            ponto_3d(c, s, q[0], q[1])
                        })
                    })
                    .collect();
                for trecho in ligar(&linha) {
                    pecas.push(Peca {
                        classe: ctx.classe_berma,
                        camada: ctx.camada_planta,
                        estaca: None,
                        lado: Some(lado),
                        forma: Forma::Poli3d(trecho),
                    });
                }
            }
        }
    }

    for s in secoes {
        let face = pontos(s.secao.face());
        let (Some(esq), Some(dir)) = (face.first(), face.last()) else {
            continue;
        };
        let (a, b) = (
            ponto_3d(c, s, esq[0], esq[1]),
            ponto_3d(c, s, dir[0], dir[1]),
        );
        let estaca = s.estaca.metros();
        pecas.push(Peca {
            classe: ctx.classe_estaca,
            camada: ctx.camada_planta,
            estaca: Some(estaca),
            lado: None,
            forma: Forma::Linha(a, b),
        });
        let (ancora, rotacao) = rotulo_da_estaca(a, b);
        pecas.push(Peca {
            classe: ctx.classe_estaca,
            camada: ctx.camada_planta,
            estaca: Some(estaca),
            lado: None,
            forma: Forma::Texto {
                ponto: ancora,
                altura: ALTURA_ESTACA,
                rotacao,
                valor: estaca_texto(s.estaca, p.comprimento_estaca),
            },
        });
    }

    let escavacao = c.corredor.escavacao();
    let faces = escavacao.numero_de_triangulos();
    if faces > MAX_FACES {
        avisos.push(format!(
            "malha de escavação com {faces} triângulos (acima de {MAX_FACES}): não desenhada"
        ));
    } else {
        let origem: Origem = escavacao.origem();
        for tri in escavacao.triangulos() {
            let g = tri.map(|v| {
                let q: Ponto3 = origem.para_global(v);
                [q.x, q.y, q.z]
            });
            pecas.push(Peca {
                classe: ctx.classe_escavacao,
                camada: ctx.camada_escavacao,
                estaca: None,
                lado: None,
                forma: Forma::Face(g),
            });
        }
    }
    (pecas, avisos)
}

/// Peças do terreno final (faces `CANAL_TERRENO_FINAL` em planta) e avisos. Acima de `MAX_FACES`
/// nenhuma peça sai e o aviso diz quantos triângulos havia, como na malha de escavação.
pub(crate) fn pecas_do_terreno_final(tin: &Tin) -> (Vec<Peca>, Vec<String>) {
    let mut pecas = Vec::new();
    let mut avisos = Vec::new();
    let faces = tin.numero_de_triangulos();
    if faces > MAX_FACES {
        avisos.push(format!(
            "terreno final com {faces} triângulos (acima de {MAX_FACES}): não desenhado"
        ));
        return (pecas, avisos);
    }
    let origem: Origem = tin.origem();
    for tri in tin.triangulos() {
        let g = tri.map(|v| {
            let q: Ponto3 = origem.para_global(v);
            [q.x, q.y, q.z]
        });
        pecas.push(Peca {
            classe: "CANAL_TERRENO_FINAL",
            camada: CAMADA_TERRENO_FINAL,
            estaca: None,
            lado: None,
            forma: Forma::Face(g),
        });
    }
    (pecas, avisos)
}

/// Uma berma: (borda interna, borda externa), como devolve `bermas`.
type Berma = ([f64; 2], [f64; 2]);

/// Uma seção depois do recorte à janela, com as extensões usadas para a célula.
struct Recorte {
    terreno: Vec<Vec<[f64; 2]>>,
    rocha: Vec<Vec<[f64; 2]>>,
    face: Vec<[f64; 2]>,
    escavacao: Vec<[f64; 2]>,
    amin: f64,
    amax: f64,
    zmin: f64,
    zmax: f64,
}

/// Recorta a seção à janela `[a_esq - MARGEM, a_dir + MARGEM]` (a_esq e a_dir: extremos de face e
/// escavação) e tira as extensões das linhas já recortadas.
fn recortar_secao(s: &SecaoNoCorredor) -> Recorte {
    let face = pontos(s.secao.face());
    let escavacao = pontos(s.secao.escavacao());
    let a_esq = face
        .iter()
        .chain(escavacao.iter())
        .map(|p| p[0])
        .fold(f64::INFINITY, f64::min);
    let a_dir = face
        .iter()
        .chain(escavacao.iter())
        .map(|p| p[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let (lo, hi) = (a_esq - MARGEM, a_dir + MARGEM);
    let terreno = trechos_validos(recortar(&pontos(s.secao.terreno()), lo, hi));
    // A rocha não passa das pontas do terreno já recortado (o motor entrega o terreno só entre as
    // pontas da face). Sem terreno, vale a faixa da face e da escavação.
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
        .flat_map(|trecho| trechos_validos(recortar(&pontos(trecho), ext_lo, ext_hi)))
        .collect();
    let todos = terreno
        .iter()
        .chain(rocha.iter())
        .flatten()
        .chain(face.iter())
        .chain(escavacao.iter());
    let (amin, amax, zmin, zmax) = todos.fold(
        (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ),
        |(a0, a1, z0, z1), p| (a0.min(p[0]), a1.max(p[0]), z0.min(p[1]), z1.max(p[1])),
    );
    Recorte {
        terreno,
        rocha,
        face,
        escavacao,
        amin,
        amax,
        zmin,
        zmax,
    }
}

/// Célula de uma seção no desenho: origem do quadro e o mapeamento (afastamento, cota) → desenho.
struct Celula {
    cb: f64,
    zr: f64,
    ex: f64,
}

impl Celula {
    /// Ponto (afastamento, cota) da seção no desenho.
    fn mapa(&self, a: f64, z: f64) -> [f64; 2] {
        [self.ex + a, self.cb + (z - self.zr)]
    }

    /// Pontos de uma linha da seção no desenho.
    fn linha(&self, linha: &[[f64; 2]]) -> Vec<[f64; 2]> {
        linha.iter().map(|p| self.mapa(p[0], p[1])).collect()
    }
}

/// Múltiplos inteiros de `passo` em `[lo, hi]` (com a tolerância de comprimento nas pontas).
fn multiplos(lo: f64, hi: f64, passo: f64) -> Vec<f64> {
    let inicio = ((lo - tol::COMPRIMENTO) / passo).ceil() as i64;
    let fim = ((hi + tol::COMPRIMENTO) / passo).floor() as i64;
    (inicio..=fim).map(|k| k as f64 * passo).collect()
}

/// Peça de uma seção, na camada das seções do contexto.
fn peca_secao(ctx: &ContextoDesenho, classe: &'static str, estaca: f64, forma: Forma) -> Peca {
    Peca {
        classe,
        camada: ctx.camada_secoes,
        estaca: Some(estaca),
        lado: None,
        forma,
    }
}

/// Texto de seção (altura e conteúdo) num ponto do desenho.
fn texto(ponto: [f64; 2], altura: f64, valor: String) -> Forma {
    Forma::Texto {
        ponto: [ponto[0], ponto[1], 0.0],
        altura,
        rotacao: 0.0,
        valor,
    }
}

/// Peças das seções (`SECAO_*`), em grade, na escala 1:1.
///
/// # Erros
/// Mais de `MAX_SECOES` seções: nada é desenhado.
#[cfg(test)]
pub(crate) fn pecas_das_secoes(
    c: &CorredorDoProjeto,
    p: &civil_cli::projeto::Projeto,
) -> Result<Vec<Peca>, String> {
    pecas_das_secoes_em(c, p, &CONTEXTO_CANAL)
}

/// Peças das seções da estrutura (`ctx`), em grade, na escala 1:1.
pub(crate) fn pecas_das_secoes_em(
    c: &CorredorDoProjeto,
    p: &civil_cli::projeto::Projeto,
    ctx: &ContextoDesenho,
) -> Result<Vec<Peca>, String> {
    let secoes = c.corredor.secoes();
    let n = secoes.len();
    if n > MAX_SECOES {
        return Err(format!(
            "{n} seções passam do limite de {MAX_SECOES}: aumente estacas.intervalo ou recorte com \
             estacas.inicio e estacas.fim"
        ));
    }
    let recortes: Vec<Recorte> = secoes.iter().map(recortar_secao).collect();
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
    let w = ((amax_g - amin_g + FOLGA_LARGURA) / PASSO_LARGURA).ceil() * PASSO_LARGURA;
    let h = ((altura_max + FOLGA_ALTURA) / PASSO_ALTURA).ceil() * PASSO_ALTURA;

    let nc = ((n as f64).sqrt().ceil() as usize).max(1);
    let vertices = vertices_do_eixo(&c.eixo, &c.origem);
    let x0 = vertices.iter().map(|v| v.x).fold(f64::INFINITY, f64::min);
    let pontos_perfil = pontos_do_perfil(&c.perfil, c.eixo.estaca_inicial(), c.eixo.estaca_final());
    let y0 = match quadro_do_perfil(&vertices, &pontos_perfil) {
        Some(q) => q.y0 - 2.0 * AFASTAMENTO_QUADRO,
        None => vertices.iter().map(|v| v.y).fold(f64::INFINITY, f64::min) - AFASTAMENTO_QUADRO,
    };

    let mut pecas = Vec::new();
    for (i, (s, rec)) in secoes.iter().zip(recortes.iter()).enumerate() {
        let linha = i / nc;
        let coluna = i % nc;
        let cx = x0 + coluna as f64 * (w + ESPACO_COLUNA);
        let cy = y0 - linha as f64 * (h + ESPACO_LINHA);
        let cel = Celula {
            cb: cy - h,
            zr: rec.zmin.floor() - 1.0,
            ex: cx + MARGEM - amin_g,
        };
        let estaca = s.estaca.metros();
        let (ex, cb, cy_, zr) = (cel.ex, cel.cb, cy, cel.zr);

        for trecho in &rec.terreno {
            pecas.push(peca_secao(
                ctx,
                ctx.classe_secao_terreno,
                estaca,
                Forma::Poli2d {
                    pontos: cel.linha(trecho),
                    fechada: false,
                },
            ));
        }
        for trecho in &rec.rocha {
            pecas.push(peca_secao(
                ctx,
                ctx.classe_secao_rocha,
                estaca,
                Forma::Poli2d {
                    pontos: cel.linha(trecho),
                    fechada: false,
                },
            ));
        }
        pecas.push(peca_secao(
            ctx,
            ctx.classe_secao_face,
            estaca,
            Forma::Poli2d {
                pontos: cel.linha(&rec.face),
                fechada: false,
            },
        ));
        let tem_revestimento = p.revestimento.is_some();
        let area = s.secao.areas();
        if tem_revestimento {
            pecas.push(peca_secao(
                ctx,
                ctx.classe_secao_escavacao,
                estaca,
                Forma::Poli2d {
                    pontos: cel.linha(&rec.escavacao),
                    fechada: false,
                },
            ));
        }
        if tem_revestimento && area.revestimento > tol::AREA {
            let contorno = contorno_do_revestimento(&rec.escavacao, &rec.face);
            if !contorno.is_empty() {
                pecas.push(peca_secao(
                    ctx,
                    ctx.classe_secao_revestimento,
                    estaca,
                    Forma::Hachura(cel.linha(&contorno)),
                ));
            }
        }

        pecas.push(peca_secao(
            ctx,
            ctx.classe_secao_eixo,
            estaca,
            Forma::Poli2d {
                pontos: vec![[ex, cb], [ex, cy_]],
                fechada: false,
            },
        ));
        pecas.push(peca_secao(
            ctx,
            ctx.classe_secao_quadro,
            estaca,
            Forma::Poli2d {
                pontos: vec![[cx, cb], [cx + w, cb], [cx + w, cy_], [cx, cy_]],
                fechada: true,
            },
        ));

        // Grade: cotas múltiplas de 5 (linhas horizontais, rótulo à esquerda) e afastamentos
        // múltiplos de 5 (linhas verticais, rótulo embaixo). Rótulos só na borda da célula.
        for cota in multiplos(zr, zr + h, PASSO_GRADE) {
            let y = cb + (cota - zr);
            pecas.push(peca_secao(
                ctx,
                ctx.classe_secao_grade,
                estaca,
                Forma::Poli2d {
                    pontos: vec![[cx, y], [cx + w, y]],
                    fechada: false,
                },
            ));
            pecas.push(peca_secao(
                ctx,
                ctx.classe_secao_grade,
                estaca,
                texto([cx - 2.0, y], ALTURA_GRADE, fixo(cota, 0)),
            ));
        }
        for afast in multiplos(cx - ex, cx + w - ex, PASSO_GRADE) {
            let x = ex + afast;
            pecas.push(peca_secao(
                ctx,
                ctx.classe_secao_grade,
                estaca,
                Forma::Poli2d {
                    pontos: vec![[x, cb], [x, cy_]],
                    fechada: false,
                },
            ));
            pecas.push(peca_secao(
                ctx,
                ctx.classe_secao_grade,
                estaca,
                texto([x, cb - 0.8], ALTURA_GRADE, fixo(afast, 0)),
            ));
        }

        pecas.push(peca_secao(
            ctx,
            ctx.classe_secao_titulo,
            estaca,
            texto(
                [cx, cy_ + 0.5],
                ALTURA_TITULO,
                estaca_texto(s.estaca, p.comprimento_estaca),
            ),
        ));

        let mut areas = vec![
            format!("Corte em solo: {} m²", fixo(area.corte_solo, 3)),
            format!("Corte em rocha: {} m²", fixo(area.corte_rocha, 3)),
            format!("Aterro: {} m²", fixo(area.aterro, 3)),
        ];
        if let Some(rev) = &p.revestimento {
            areas.push(format!(
                "Revestimento ({}): {} m²",
                rev.material,
                fixo(area.revestimento, 3)
            ));
        }
        for (k, valor) in areas.into_iter().enumerate() {
            pecas.push(peca_secao(
                ctx,
                ctx.classe_secao_areas,
                estaca,
                texto([cx, cb - 2.0 - k as f64], ALTURA_AREAS, valor),
            ));
        }
    }
    Ok(pecas)
}

/// Dimensões da célula de seção usada pelo `TRS_SECOES`: `(largura_celula_m, altura_celula_m, nc_padrao, x0, y0)`.
pub(crate) fn medida_celula_secao(c: &CorredorDoProjeto) -> (f64, f64, usize, f64, f64) {
    let secoes = c.corredor.secoes();
    let n = secoes.len();
    let recortes: Vec<Recorte> = secoes.iter().map(recortar_secao).collect();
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
    let w = ((amax_g - amin_g + FOLGA_LARGURA) / PASSO_LARGURA).ceil() * PASSO_LARGURA;
    let h = ((altura_max + FOLGA_ALTURA) / PASSO_ALTURA).ceil() * PASSO_ALTURA;
    let nc = ((n as f64).sqrt().ceil() as usize).max(1);
    let vertices = vertices_do_eixo(&c.eixo, &c.origem);
    let x0 = vertices.iter().map(|v| v.x).fold(f64::INFINITY, f64::min);
    let pontos_perfil = pontos_do_perfil(&c.perfil, c.eixo.estaca_inicial(), c.eixo.estaca_final());
    let y0 = match quadro_do_perfil(&vertices, &pontos_perfil) {
        Some(q) => q.y0 - 2.0 * AFASTAMENTO_QUADRO,
        None => vertices.iter().map(|v| v.y).fold(f64::INFINITY, f64::min) - AFASTAMENTO_QUADRO,
    };
    (w + ESPACO_COLUNA, h + ESPACO_LINHA, nc, x0, y0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use civil_cli::corredor_do_projeto;
    use civil_cli::projeto::Projeto;
    use std::path::{Path, PathBuf};

    const TOL: f64 = 1e-9;

    fn pasta_dados() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dados")
    }

    /// Projeto do plano: largura 4, taludes 1 (solo) e 2 (aterro), intervalo 50, sem rocha.
    fn projeto_plano(extra: &str) -> Projeto {
        projeto_com("50", extra)
    }

    /// Como `projeto_plano`, com outro intervalo de estacas (texto como no arquivo).
    fn projeto_com(intervalo: &str, extra: &str) -> Projeto {
        let texto = format!(
            "landxml = plano.xml\nsuperficie.terreno = TERRENO\neixo = Eixo\nperfil = Perfil\n\
             estacas.intervalo = {intervalo}\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
             secao.talude_aterro = 2\nsecao.talude_rocha = 0,25\n{extra}"
        );
        Projeto::ler(&texto, &pasta_dados()).unwrap()
    }

    fn corredor(p: &Projeto) -> CorredorDoProjeto {
        corredor_do_projeto(p).unwrap()
    }

    fn e_perto(a: f64, b: f64) -> bool {
        (a - b).abs() <= TOL
    }

    fn confere3(p: [f64; 3], q: [f64; 3]) {
        assert!(
            e_perto(p[0], q[0]) && e_perto(p[1], q[1]) && e_perto(p[2], q[2]),
            "{p:?} != {q:?}"
        );
    }

    fn por_classe<'a>(pecas: &'a [Peca], classe: &str) -> Vec<&'a Peca> {
        pecas.iter().filter(|p| p.classe == classe).collect()
    }

    fn poli3d(p: &Peca) -> &[[f64; 3]] {
        match &p.forma {
            Forma::Poli3d(v) => v,
            outra => panic!("esperava Poli3d, veio {outra:?}"),
        }
    }

    fn texto_de(p: &Peca) -> (&[f64; 3], f64, f64, &str) {
        match &p.forma {
            Forma::Texto {
                ponto,
                altura,
                rotacao,
                valor,
            } => (ponto, *altura, *rotacao, valor.as_str()),
            outra => panic!("esperava Texto, veio {outra:?}"),
        }
    }

    fn valores_de_area(pecas: &[Peca], estaca: f64) -> Vec<String> {
        pecas
            .iter()
            .filter(|p| p.classe == "SECAO_AREAS" && p.estaca.is_some_and(|e| e_perto(e, estaca)))
            .map(|p| texto_de(p).3.to_owned())
            .collect()
    }

    #[test]
    fn ligar_sem_pontos_e_vazio() {
        assert!(ligar(&[None, Some([0.0; 3]), None]).is_empty());
    }

    #[test]
    fn ligar_separa_trechos_e_descarta_o_de_um_ponto() {
        let p = |x: f64| Some([x, 0.0, 0.0]);
        let v = ligar(&[p(1.0), p(2.0), None, p(3.0), p(4.0), p(5.0)]);
        assert_eq!(v.iter().map(Vec::len).collect::<Vec<_>>(), vec![2, 3]);
        let v2 = ligar(&[p(1.0), p(2.0), None, p(3.0), None, p(4.0), p(5.0), p(6.0)]);
        assert_eq!(v2.iter().map(Vec::len).collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(v2.get(1).and_then(|t| t.first()).map(|q| q[0]), Some(4.0));
    }

    #[test]
    fn t1_planta_plana_pe_crista_e_estacas() {
        let p = projeto_plano("");
        let c = corredor(&p);
        assert_eq!(c.corredor.secoes().len(), 3);
        let (pecas, avisos) = pecas_da_planta(&c, &p);
        assert!(avisos.is_empty(), "{avisos:?}");

        let pe_esq = pecas
            .iter()
            .find(|x| x.classe == "CANAL_PE" && x.lado == Some(Lado::Esquerdo))
            .unwrap();
        let pts = poli3d(pe_esq);
        assert_eq!(pts.len(), 3);
        confere3(pts[0], [-2.0, 0.0, 5.0]);
        confere3(pts[1], [-2.0, 50.0, 5.0]);
        confere3(pts[2], [-2.0, 100.0, 5.0]);
        let pe_dir = pecas
            .iter()
            .find(|x| x.classe == "CANAL_PE" && x.lado == Some(Lado::Direito))
            .unwrap();
        assert!(e_perto(poli3d(pe_dir)[0][0], 2.0));

        let crista_esq = pecas
            .iter()
            .find(|x| x.classe == "CANAL_CRISTA" && x.lado == Some(Lado::Esquerdo))
            .unwrap();
        for q in poli3d(crista_esq) {
            assert!(e_perto(q[0], -7.0) && e_perto(q[2], 10.0), "{q:?}");
        }
        let crista_dir = pecas
            .iter()
            .find(|x| x.classe == "CANAL_CRISTA" && x.lado == Some(Lado::Direito))
            .unwrap();
        for q in poli3d(crista_dir) {
            assert!(e_perto(q[0], 7.0) && e_perto(q[2], 10.0), "{q:?}");
        }

        assert!(por_classe(&pecas, "CANAL_BERMA").is_empty());

        let linhas: Vec<&Peca> = por_classe(&pecas, "CANAL_ESTACA")
            .into_iter()
            .filter(|x| matches!(x.forma, Forma::Linha(..)))
            .collect();
        assert_eq!(linhas.len(), 3);
        for (linha, y) in linhas.iter().zip([0.0, 50.0, 100.0]) {
            match linha.forma {
                Forma::Linha(a, b) => {
                    confere3(a, [-7.0, y, 10.0]);
                    confere3(b, [7.0, y, 10.0]);
                }
                _ => panic!("sem linha"),
            }
        }

        let rotulos: Vec<(String, f64)> = por_classe(&pecas, "CANAL_ESTACA")
            .into_iter()
            .filter(|x| matches!(x.forma, Forma::Texto { .. }))
            .map(|x| {
                let (_, _, rot, valor) = texto_de(x);
                (valor.to_owned(), rot)
            })
            .collect();
        assert_eq!(
            rotulos,
            vec![
                ("E 0+0,000".to_owned(), 0.0),
                ("E 2+10,000".to_owned(), 0.0),
                ("E 5+0,000".to_owned(), 0.0),
            ]
        );
        assert!(por_classe(&pecas, "SECAO_AREAS").is_empty());
    }

    #[test]
    fn t1_textos_de_area_da_secao() {
        let p = projeto_plano("");
        let c = corredor(&p);
        let pecas = pecas_das_secoes(&c, &p).unwrap();
        for estaca in [0.0, 50.0, 100.0] {
            assert_eq!(
                valores_de_area(&pecas, estaca),
                vec![
                    "Corte em solo: 45,000 m²".to_owned(),
                    "Corte em rocha: 0,000 m²".to_owned(),
                    "Aterro: 0,000 m²".to_owned(),
                ],
                "estaca {estaca}"
            );
        }
    }

    #[test]
    fn t1b_talude_direito_assimetrico() {
        let p = projeto_plano("secao.direito.talude_solo = 2\n");
        let c = corredor(&p);
        let (pecas, _) = pecas_da_planta(&c, &p);
        let crista_dir = pecas
            .iter()
            .find(|x| x.classe == "CANAL_CRISTA" && x.lado == Some(Lado::Direito))
            .unwrap();
        for q in poli3d(crista_dir) {
            assert!(e_perto(q[0], 12.0), "{q:?}");
        }
        let linha = pecas
            .iter()
            .find(|x| matches!(x.forma, Forma::Linha(..)))
            .unwrap();
        match linha.forma {
            Forma::Linha(a, b) => {
                confere3(a, [-7.0, 0.0, 10.0]);
                confere3(b, [12.0, 0.0, 10.0]);
            }
            _ => panic!("sem linha"),
        }
        let pecas_s = pecas_das_secoes(&c, &p).unwrap();
        assert_eq!(
            valores_de_area(&pecas_s, 0.0).first().map(String::as_str),
            Some("Corte em solo: 57,500 m²")
        );
    }

    /// Projeto de T2: T1 com bermas de solo (altura 2, largura 1).
    fn projeto_com_bermas() -> Projeto {
        projeto_plano("secao.berma_solo_altura = 2\nsecao.berma_solo_largura = 1\n")
    }

    #[test]
    fn t2_bermas_do_lado_direito_e_esquerdo() {
        let p = projeto_com_bermas();
        let c = corredor(&p);
        let (pecas, _) = pecas_da_planta(&c, &p);
        let bermas_pecas: Vec<&Peca> = por_classe(&pecas, "CANAL_BERMA");
        assert_eq!(bermas_pecas.len(), 8, "bermas: {}", bermas_pecas.len());
        for peca in &bermas_pecas {
            assert_eq!(poli3d(peca).len(), 3);
        }
        let direita: Vec<&Peca> = bermas_pecas
            .iter()
            .copied()
            .filter(|x| x.lado == Some(Lado::Direito))
            .collect();
        assert_eq!(direita.len(), 4);
        // Berma 1: interna x=4, externa x=5, z=7; berma 2: interna x=7, externa x=8, z=9.
        let xs_z: Vec<(f64, f64)> = direita
            .iter()
            .map(|x| (poli3d(x)[0][0], poli3d(x)[0][2]))
            .collect();
        assert!(
            xs_z.iter()
                .any(|(x, z)| e_perto(*x, 4.0) && e_perto(*z, 7.0)),
            "{xs_z:?}"
        );
        assert!(
            xs_z.iter()
                .any(|(x, z)| e_perto(*x, 5.0) && e_perto(*z, 7.0)),
            "{xs_z:?}"
        );
        assert!(
            xs_z.iter()
                .any(|(x, z)| e_perto(*x, 7.0) && e_perto(*z, 9.0)),
            "{xs_z:?}"
        );
        assert!(
            xs_z.iter()
                .any(|(x, z)| e_perto(*x, 8.0) && e_perto(*z, 9.0)),
            "{xs_z:?}"
        );
        let crista = pecas
            .iter()
            .find(|x| x.classe == "CANAL_CRISTA" && x.lado == Some(Lado::Direito))
            .unwrap();
        assert!(e_perto(poli3d(crista)[0][0], 9.0));
        let pecas_s = pecas_das_secoes(&c, &p).unwrap();
        assert_eq!(
            valores_de_area(&pecas_s, 0.0).first().map(String::as_str),
            Some("Corte em solo: 53,000 m²")
        );
    }

    #[test]
    fn t3_ligar_com_none_no_meio_e_no_fim() {
        let p = [1.0, 0.0, 0.0];
        assert!(ligar(&[None, Some(p), None]).is_empty());
        let v = ligar(&[Some(p), Some(p), None, Some(p), Some(p), Some(p)]);
        assert_eq!(v.iter().map(Vec::len).collect::<Vec<_>>(), vec![2, 3]);
    }

    #[test]
    fn t4_malha_tem_uma_face_por_triangulo_e_area_1400() {
        let p = projeto_plano("");
        let c = corredor(&p);
        let (pecas, avisos) = pecas_da_planta(&c, &p);
        assert!(avisos.is_empty());
        let faces: Vec<[[f64; 3]; 3]> = pecas
            .iter()
            .filter_map(|x| match x.forma {
                Forma::Face(f) => Some(f),
                _ => None,
            })
            .collect();
        assert_eq!(faces.len(), c.corredor.escavacao().numero_de_triangulos());
        let mut area = 0.0;
        for f in &faces {
            for v in f {
                assert!((-7.0 - TOL..=7.0 + TOL).contains(&v[0]), "{v:?}");
                assert!((-TOL..=100.0 + TOL).contains(&v[1]), "{v:?}");
            }
            let [a, b, d] = *f;
            area += ((b[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (b[1] - a[1])).abs() / 2.0;
        }
        assert!((area - 1400.0).abs() <= 1e-6, "área {area}");
    }

    #[test]
    fn no_desenho_afastamento_segue_o_azimute() {
        let origem = Origem::nova(Ponto2::novo(100.0, 200.0)).unwrap();
        // Azimute de 90 graus: o afastamento 2 desce 2 no desenho (mesmo sentido do corredor).
        let q = no_desenho(
            &origem,
            Ponto2::novo(0.0, 0.0),
            std::f64::consts::FRAC_PI_2,
            2.0,
        );
        assert!(e_perto(q.x, 100.0) && e_perto(q.y, 198.0), "{q:?}");
    }

    #[test]
    fn contorno_comeca_no_ultimo_ponto_do_prefixo_comum() {
        // Prefixo comum de dois pontos: o contorno começa em E[1], sem repetir a face.
        let f = [[-3.0, 0.0], [-1.0, 0.0], [1.0, 0.0], [3.0, 0.0]];
        let e = [
            [-3.0, 0.0],
            [-1.0, 0.0],
            [-0.5, -0.2],
            [0.5, -0.2],
            [1.0, 0.0],
            [3.0, 0.0],
        ];
        let c = contorno_do_revestimento(&e, &f);
        assert_eq!(c.len(), 4, "{c:?}");
        assert!(e_perto(c[0][0], -1.0) && e_perto(c[0][1], 0.0), "{c:?}");
    }

    #[test]
    fn t5b_tres_secoes_formam_duas_linhas_na_grade() {
        // Três seções: nc = ceil(raiz(3)) = 2 colunas, então duas linhas de células.
        let p = projeto_plano("");
        let c = corredor(&p);
        let pecas = pecas_das_secoes(&c, &p).unwrap();
        let mut alturas: Vec<f64> = por_classe(&pecas, "SECAO_TITULO")
            .into_iter()
            .map(|x| texto_de(x).0[1])
            .collect();
        alturas.sort_by(f64::total_cmp);
        alturas.dedup_by(|a, b| e_perto(*a, *b));
        assert_eq!(alturas.len(), 2, "{alturas:?}");
    }

    #[test]
    fn t5_grade_das_secoes_com_os_numeros_do_plano() {
        let p = projeto_plano("");
        let c = corredor(&p);
        let pecas = pecas_das_secoes(&c, &p).unwrap();
        let titulos: Vec<(f64, f64, f64)> = por_classe(&pecas, "SECAO_TITULO")
            .into_iter()
            .map(|x| {
                let (pt, _, _, _) = texto_de(x);
                (pt[0], pt[1], x.estaca.unwrap_or(f64::NAN))
            })
            .collect();
        assert_eq!(titulos.len(), 3);
        // Célula 1: cx = 0, cy = -150 (título em cy + 0,5); célula 2: cx = 40; célula 3: cy = -176.
        let cel1 = titulos.iter().find(|t| e_perto(t.2, 0.0)).unwrap();
        assert!(e_perto(cel1.0, 0.0) && e_perto(cel1.1, -149.5), "{cel1:?}");
        let cel2 = titulos.iter().find(|t| e_perto(t.2, 50.0)).unwrap();
        assert!(e_perto(cel2.0, 40.0) && e_perto(cel2.1, -149.5), "{cel2:?}");
        let cel3 = titulos.iter().find(|t| e_perto(t.2, 100.0)).unwrap();
        assert!(e_perto(cel3.0, 0.0) && e_perto(cel3.1, -175.5), "{cel3:?}");
        let texto_titulo = por_classe(&pecas, "SECAO_TITULO")
            .into_iter()
            .map(|x| texto_de(x).3.to_owned())
            .collect::<Vec<_>>();
        assert_eq!(texto_titulo, vec!["E 0+0,000", "E 2+10,000", "E 5+0,000"]);
        // Mapeamento da 1ª célula: (a=0, z=5) cai em (12, -159); o eixo vai de cb = -160 a cy = -150.
        let cel = Celula {
            cb: -160.0,
            zr: 4.0,
            ex: 12.0,
        };
        let ponto = cel.mapa(0.0, 5.0);
        assert!(
            e_perto(ponto[0], 12.0) && e_perto(ponto[1], -159.0),
            "{ponto:?}"
        );
        let eixo_1 = pecas
            .iter()
            .find(|x| x.classe == "SECAO_EIXO" && e_perto(x.estaca.unwrap_or(f64::NAN), 0.0))
            .unwrap();
        match &eixo_1.forma {
            Forma::Poli2d { pontos, .. } => {
                assert!(
                    e_perto(pontos[0][0], 12.0) && e_perto(pontos[0][1], -160.0),
                    "{pontos:?}"
                );
                assert!(e_perto(pontos[1][1], -150.0), "{pontos:?}");
            }
            outra => panic!("{outra:?}"),
        }
        // A base da face (a=-2, z=5) fica uma unidade acima de cb, na coluna 10.
        let face_1 = pecas
            .iter()
            .find(|x| x.classe == "SECAO_FACE" && e_perto(x.estaca.unwrap_or(f64::NAN), 0.0))
            .unwrap();
        match &face_1.forma {
            Forma::Poli2d { pontos, .. } => {
                let base = pontos.iter().find(|q| e_perto(q[0], 10.0)).unwrap();
                assert!(e_perto(base[1], -159.0), "{pontos:?}");
            }
            outra => panic!("{outra:?}"),
        }
    }

    #[test]
    fn t6_texto_das_areas_bate_com_o_csv_do_exemplo() {
        let texto = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../civil_cli/exemplos/projeto-exemplo.txt"),
        )
        .unwrap();
        let pasta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../civil_cli/exemplos");
        let p = Projeto::ler(&texto, &pasta).unwrap();
        let c = corredor(&p);
        let csv = civil_cli::volumes_do_projeto(&p).unwrap().csv;
        let linhas: Vec<Vec<String>> = csv
            .lines()
            .skip(1)
            .filter(|l| !l.starts_with("TOTAL;"))
            .map(|l| l.split(';').map(str::to_owned).collect())
            .collect();
        let pecas = pecas_das_secoes(&c, &p).unwrap();
        for (secao, linha) in c.corredor.secoes().iter().zip(linhas.iter()) {
            let textos = valores_de_area(&pecas, secao.estaca.metros());
            let esperado = vec![
                format!("Corte em solo: {} m²", linha[3]),
                format!("Corte em rocha: {} m²", linha[4]),
                format!("Aterro: {} m²", linha[5]),
                format!(
                    "Revestimento ({}): {} m²",
                    p.revestimento.as_ref().unwrap().material,
                    linha[6]
                ),
            ];
            assert_eq!(textos, esperado, "estaca {}", linha[0]);
        }
    }

    #[test]
    fn t7_hachura_do_exemplo_tem_contorno_valido() {
        let texto = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../civil_cli/exemplos/projeto-exemplo.txt"),
        )
        .unwrap();
        let pasta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../civil_cli/exemplos");
        let p = Projeto::ler(&texto, &pasta).unwrap();
        let c = corredor(&p);
        let pecas = pecas_das_secoes(&c, &p).unwrap();
        let hachuras: Vec<&Vec<[f64; 2]>> = pecas
            .iter()
            .filter_map(|x| match &x.forma {
                Forma::Hachura(v) => Some(v),
                _ => None,
            })
            .collect();
        assert!(!hachuras.is_empty());
        for h in hachuras {
            assert!(h.len() >= 3, "{h:?}");
            for (a, b) in h.iter().zip(h.iter().cycle().skip(1)) {
                assert!(!iguais(a, b), "aresta nula em {h:?}");
            }
            assert!(!tem_espigao(h), "espigão em {h:?}");
        }
    }

    #[test]
    fn t7_caso_a_mao_contorno_de_4_mais_2_pontos() {
        let f = [[-3.0, 0.0], [-2.0, 0.0], [2.0, 0.0], [3.0, 0.0]];
        let e = [[-3.0, 0.0], [-2.1, -0.1], [2.1, -0.1], [3.0, 0.0]];
        let c = contorno_do_revestimento(&e, &f);
        let esperado = [
            [-3.0, 0.0],
            [-2.1, -0.1],
            [2.1, -0.1],
            [3.0, 0.0],
            [2.0, 0.0],
            [-2.0, 0.0],
        ];
        assert_eq!(c.len(), 6, "{c:?}");
        for (x, y) in c.iter().zip(esperado.iter()) {
            assert!(e_perto(x[0], y[0]) && e_perto(x[1], y[1]), "{c:?}");
        }
    }

    #[test]
    fn contorno_sem_diferenca_e_vazio() {
        let f = [[-3.0, 0.0], [3.0, 0.0]];
        assert!(contorno_do_revestimento(&f, &f).is_empty());
    }

    #[test]
    fn recortar_interpola_as_bordas() {
        // Linha de (-10, 0) a (10, 20): cota = afastamento + 10.
        let linha = [[-10.0, 0.0], [10.0, 20.0]];
        let trechos = recortar(&linha, -5.0, 5.0);
        assert_eq!(trechos.len(), 1);
        let t = trechos.first().unwrap();
        assert!(e_perto(t[0][0], -5.0) && e_perto(t[0][1], 5.0), "{t:?}");
        assert!(e_perto(t[1][0], 5.0) && e_perto(t[1][1], 15.0), "{t:?}");
    }

    #[test]
    fn recortar_fora_da_faixa_e_vazio() {
        let linha = [[-10.0, 0.0], [-8.0, 1.0]];
        assert!(recortar(&linha, -5.0, 5.0).is_empty());
    }

    #[test]
    fn mais_de_max_secoes_recusa_com_a_mensagem() {
        // 100 m de eixo com intervalo de 0,04 m: 2501 seções, acima de MAX_SECOES.
        let p = projeto_com("0,04", "");
        let c = corredor(&p);
        assert!(c.corredor.secoes().len() > MAX_SECOES);
        let erro = pecas_das_secoes(&c, &p).unwrap_err();
        assert!(erro.contains("seções passam do limite de 2000"), "{erro}");
    }

    #[test]
    fn cabe_no_limite_com_dois_mil_ou_menos() {
        let p = projeto_com("0,1", "");
        let c = corredor(&p);
        assert!(c.corredor.secoes().len() <= MAX_SECOES);
        assert!(pecas_das_secoes(&c, &p).is_ok());
    }

    /// Projeto do plano com revestimento (fundo 0,15, taludes 0,10, altura 3), estaca 0 como na planta.
    fn projeto_plano_com_revestimento() -> Projeto {
        projeto_plano(
            "revestimento.espessura_fundo = 0,15\nrevestimento.espessura_taludes = 0,10\n\
             revestimento.altura = 3\nrevestimento.material = concreto\n",
        )
    }

    /// Projeto do exemplo (projeto-exemplo.txt com o sintetico.xml) e o corredor dele.
    fn exemplo() -> (Projeto, CorredorDoProjeto) {
        let texto = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../civil_cli/exemplos/projeto-exemplo.txt"),
        )
        .unwrap();
        let pasta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../civil_cli/exemplos");
        let p = Projeto::ler(&texto, &pasta).unwrap();
        let c = corredor(&p);
        (p, c)
    }

    fn confere2(p: [f64; 2], q: [f64; 2]) {
        assert!(e_perto(p[0], q[0]) && e_perto(p[1], q[1]), "{p:?} != {q:?}");
    }

    /// Espigão: dois segmentos consecutivos quase opostos (retorno de 180 graus).
    fn tem_espigao(h: &[[f64; 2]]) -> bool {
        let n = h.len();
        (0..n).any(|i| {
            let (a, b, c) = (h[(i + n - 1) % n], h[i], h[(i + 1) % n]);
            let u = [b[0] - a[0], b[1] - a[1]];
            let v = [c[0] - b[0], c[1] - b[1]];
            let cruz = u[0] * v[1] - u[1] * v[0];
            let escalar = u[0] * v[0] + u[1] * v[1];
            let (nu, nv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
            cruz.abs() <= 1e-9 * nu * nv && escalar < 0.0
        })
    }

    /// Abscissas (x do desenho) dos vértices das peças `classe` de uma estaca.
    fn xs_da_classe(pecas: &[Peca], classe: &str, estaca: f64) -> Vec<f64> {
        pecas
            .iter()
            .filter(|x| x.classe == classe && x.estaca.is_some_and(|e| e_perto(e, estaca)))
            .flat_map(|x| match &x.forma {
                Forma::Poli2d { pontos, .. } => pontos.iter().map(|q| q[0]).collect(),
                _ => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn t7b_revestimento_do_plano_contorno_sem_espigao() {
        // Estaca 0 do plano com revestimento: E[1..=9] e depois a face de F[2] até F[1].
        let p = projeto_plano_com_revestimento();
        let c = corredor(&p);
        let s = c.corredor.secoes().first().unwrap();
        let contorno =
            contorno_do_revestimento(&pontos(s.secao.escavacao()), &pontos(s.secao.face()));
        let esperado = [
            [-5.0, 8.0],
            [-5.141_421_356_237, 8.0],
            [-2.0, 4.858_578_643_763],
            [-1.991_421_356_237, 4.85],
            [0.0, 4.85],
            [1.991_421_356_237, 4.85],
            [2.0, 4.858_578_643_763],
            [5.141_421_356_237, 8.0],
            [5.0, 8.0],
            [2.0, 5.0],
            [-2.0, 5.0],
        ];
        assert_eq!(contorno.len(), esperado.len(), "{contorno:?}");
        for (x, y) in contorno.iter().zip(esperado.iter()) {
            confere2(*x, *y);
        }
        assert!(!tem_espigao(&contorno), "{contorno:?}");
    }

    #[test]
    fn contorno_nao_passa_do_ultimo_ponto_do_sufixo_comum() {
        // Sufixo comum de um ponto: E[n-2] = (2,0) está sobre o último segmento da face, então o
        // contorno termina nele e não contém F[m-1] = (3,0).
        let f = [[-3.0, 0.0], [-1.0, 0.0], [1.0, 0.0], [3.0, 0.0]];
        let e = [
            [-3.0, 0.0],
            [-2.0, -1.0],
            [2.0, -1.0],
            [2.0, 0.0],
            [3.0, 0.0],
        ];
        let c = contorno_do_revestimento(&e, &f);
        let esperado = [
            [-3.0, 0.0],
            [-2.0, -1.0],
            [2.0, -1.0],
            [2.0, 0.0],
            [1.0, 0.0],
            [-1.0, 0.0],
        ];
        assert_eq!(c.len(), esperado.len(), "{c:?}");
        for (x, y) in c.iter().zip(esperado.iter()) {
            confere2(*x, *y);
        }
        assert!(
            c.iter()
                .all(|q| !(e_perto(q[0], 3.0) && e_perto(q[1], 0.0)))
        );
    }

    #[test]
    fn t5d_rocha_nao_passa_das_pontas_do_terreno() {
        let (p, c) = exemplo();
        let pecas = pecas_das_secoes(&c, &p).unwrap();
        let mut com_rocha = 0;
        for s in c.corredor.secoes() {
            let estaca = s.estaca.metros();
            let rocha = xs_da_classe(&pecas, "SECAO_ROCHA", estaca);
            if rocha.is_empty() {
                continue;
            }
            com_rocha += 1;
            let terreno = xs_da_classe(&pecas, "SECAO_TERRENO", estaca);
            let lo = terreno.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = terreno.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            assert!(!terreno.is_empty(), "estaca {estaca}: rocha sem terreno");
            for x in rocha {
                assert!(
                    x >= lo - TOL && x <= hi + TOL,
                    "estaca {estaca}: rocha em x={x} fora do terreno [{lo}, {hi}]"
                );
            }
        }
        assert!(com_rocha > 0, "o exemplo deveria ter rocha");
    }

    fn mesma_linha(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(p, q)| e_perto(p[0], q[0]) && e_perto(p[1], q[1]))
    }

    #[test]
    fn t5c_grade_da_primeira_celula_com_os_rotulos() {
        let p = projeto_plano("");
        let c = corredor(&p);
        let pecas = pecas_das_secoes(&c, &p).unwrap();
        let grade: Vec<&Peca> = pecas
            .iter()
            .filter(|x| x.classe == "SECAO_GRADE" && x.estaca.is_some_and(|e| e_perto(e, 0.0)))
            .collect();
        assert_eq!(grade.len(), 16, "{grade:?}");

        let linhas: Vec<Vec<[f64; 2]>> = grade
            .iter()
            .filter_map(|x| match &x.forma {
                Forma::Poli2d { pontos, .. } => Some(pontos.clone()),
                _ => None,
            })
            .collect();
        let mut esperadas: Vec<Vec<[f64; 2]>> = vec![
            vec![[0.0, -159.0], [30.0, -159.0]],
            vec![[0.0, -154.0], [30.0, -154.0]],
        ];
        for x in [2.0, 7.0, 12.0, 17.0, 22.0, 27.0] {
            esperadas.push(vec![[x, -160.0], [x, -150.0]]);
        }
        assert_eq!(linhas.len(), esperadas.len(), "{linhas:?}");
        for esperada in &esperadas {
            assert!(
                linhas.iter().any(|l| mesma_linha(l, esperada)),
                "falta a linha {esperada:?} em {linhas:?}"
            );
        }

        let textos: Vec<(String, [f64; 2], f64)> = grade
            .iter()
            .filter_map(|x| match &x.forma {
                Forma::Texto {
                    ponto,
                    altura,
                    valor,
                    ..
                } => Some((valor.clone(), [ponto[0], ponto[1]], *altura)),
                _ => None,
            })
            .collect();
        let mut rotulos: Vec<(&str, [f64; 2])> =
            vec![("5", [-2.0, -159.0]), ("10", [-2.0, -154.0])];
        for (x, valor) in [
            (2.0, "-10"),
            (7.0, "-5"),
            (12.0, "0"),
            (17.0, "5"),
            (22.0, "10"),
            (27.0, "15"),
        ] {
            rotulos.push((valor, [x, -160.8]));
        }
        assert_eq!(textos.len(), rotulos.len(), "{textos:?}");
        for (valor, ponto) in rotulos {
            assert!(
                textos.iter().any(|(v, q, altura)| v == valor
                    && e_perto(q[0], ponto[0])
                    && e_perto(q[1], ponto[1])
                    && e_perto(*altura, 0.4)),
                "falta o rótulo {valor:?} em {ponto:?}: {textos:?}"
            );
        }
    }

    #[test]
    fn t5e_escavacao_e_revestimento_so_com_revestimento() {
        let p = projeto_plano("");
        let c = corredor(&p);
        let pecas = pecas_das_secoes(&c, &p).unwrap();
        assert!(por_classe(&pecas, "SECAO_ESCAVACAO").is_empty());
        assert!(por_classe(&pecas, "SECAO_REVESTIMENTO").is_empty());

        let p = projeto_plano_com_revestimento();
        let c = corredor(&p);
        let pecas = pecas_das_secoes(&c, &p).unwrap();
        assert_eq!(por_classe(&pecas, "SECAO_ESCAVACAO").len(), 3);
        assert_eq!(por_classe(&pecas, "SECAO_REVESTIMENTO").len(), 3);
    }

    #[test]
    fn rotulo_virado_ancora_na_ponta_que_fica_por_cima() {
        // Rumo sul (a crista esquerda a leste, x = 7): o texto gira meia volta e fica na crista de x = -7.
        let (ancora, rotacao) = rotulo_da_estaca([7.0, 0.0, 10.0], [-7.0, 0.0, 10.0]);
        confere3(ancora, [-7.0, 0.0, 10.0]);
        assert!(
            e_perto(rotacao.cos(), 1.0) && e_perto(rotacao.sin(), 0.0),
            "{rotacao}"
        );
        // Com a e b trocados (rumo norte): âncora em `a`, rotação zero.
        let (ancora, rotacao) = rotulo_da_estaca([-7.0, 0.0, 10.0], [7.0, 0.0, 10.0]);
        confere3(ancora, [-7.0, 0.0, 10.0]);
        assert!(e_perto(rotacao, 0.0), "{rotacao}");
    }

    #[test]
    fn t9_bermas_do_exemplo_contagens_por_lado() {
        let (p, c) = exemplo();
        let (pecas, _) = pecas_da_planta(&c, &p);
        for (lado, contagens) in [
            (Lado::Esquerdo, vec![3, 3, 9, 9, 7, 7]),
            (Lado::Direito, vec![13, 13, 7, 7]),
        ] {
            let bermas: Vec<&Peca> = por_classe(&pecas, "CANAL_BERMA")
                .into_iter()
                .filter(|x| x.lado == Some(lado))
                .collect();
            // Ordem de geração: nível a nível, borda interna e depois externa. Aqui, só o conjunto.
            let mut obtidas: Vec<usize> = bermas.iter().map(|x| poli3d(x).len()).collect();
            obtidas.sort_unstable();
            let mut contagens = contagens;
            contagens.sort_unstable();
            assert_eq!(obtidas, contagens, "lado {lado:?}");
            for x in &bermas {
                let pts = poli3d(x);
                let cota = pts.first().map(|q| fixo(q[2], 3)).unwrap_or_default();
                match (lado, pts.len()) {
                    (Lado::Esquerdo, 9) => assert_eq!(cota, "19,091", "lado {lado:?}"),
                    (Lado::Esquerdo, 7) => assert_eq!(cota, "21,687", "lado {lado:?}"),
                    (Lado::Direito, 13) => assert_eq!(cota, "17,534", "lado {lado:?}"),
                    (Lado::Direito, 7) => assert_eq!(cota, "21,940", "lado {lado:?}"),
                    _ => {}
                }
            }
        }
    }
}

//! Cotas da prancha de fôrma (Parte 2B): sugestão de cortes, cadeias de cota, textos, lugar de
//! cada número, elevações, diâmetros, marcas de corte, parênteses, pontos de locação e quadro de
//! quantitativos.
//!
//! Porta para Rust, linha a linha, o protótipo Python do diretor (`prototipo/sugerir.py`, S1 a S6,
//! e `prototipo/forma_cotas.py`, K0 a K11, com `pecas2b.py::desenhos_da_folha` para a ordem dos
//! desenhos; 28/12/2026). O Python é a especificação. Só conta: devolve traços e letras em mm de
//! papel; ninguém desenha aqui (o plugin é a Parte 2C).
//!
//! Regras (copiadas do protótipo):
//! - K0 caixa do desenho: extremos de `visiveis`, `linhas`, cumes (A10) e círculos (centro ± raio).
//!   LIM = maior entre 10 cm e 5 % da maior medida da caixa, com teto de 50 cm (D11).
//! - K1 candidatas no eixo k (0 horizontal do papel, 1 vertical): retas de `linhas` perpendiculares a
//!   k (que não sejam lado de círculo nem corda de curva), quinas de duas retas compridas (peso LIM),
//!   cumes do eixo k fora de círculo inteiro (peso LIM, com sentido e faixa de `ABERTURA_MIN`).
//! - K2 em ordem de posição, quem está a menos de 1 mm da PRIMEIRA do grupo entra nele; a posição
//!   do grupo é a do cume, se há; senão a da candidata de maior peso. Nunca a média.
//! - K3 sempre entram: os dois extremos; as aberturas; as saliências estreitas; o centro de cada
//!   círculo; os FUNDOS de recuo (ranhura, nicho, rebaixo), que não são ressalto. K4 os ressaltos,
//!   do mais pesado para o mais leve, com peso de 10 cm ou mais, a LIM de toda posição já escolhida
//!   e 1 mm só do centro de círculo (chumbador ao lado do degrau não apaga o degrau).
//! - K5 medida em mm inteiros, `floor(mm + 0,5 + 0,002)`. Cadeia fechada: a parcial de maior erro
//!   acerta de 1 em 1 mm, nenhuma cota a mais de 1 mm da real. Número já cotado num desenho anterior
//!   repete-se (`fechar_cadeia`).
//! - K6 lugar do número: na linha, prolongado, ou em chamada até uma fileira (1 + 4f na horizontal).
//! - K7 elevações (só se o «cima» do papel é o Z): «EL. 109,00», uma por posição da cadeia vertical.
//! - K8 parênteses: na total com mais de uma parcial e na medida já cotada num desenho anterior, mas
//!   só se o número é o mesmo (um número que mudou não leva parênteses).
//! - K9 Ø: um rótulo por diâmetro; «48 x Ø5» quando há mais de um círculo. Chamada do contorno para
//!   fora, na primeira posição livre de `lugares_do_diametro`; sem posição livre, não põe letra nem
//!   chamada (o Ø sai com `livre` falso).
//! - K10 marca de corte: reta do plano no papel, só se o corte é perpendicular ao desenho.
//! - K11 locação: os cantos da base (duas arestas vivas que dobram mais de 30 graus); sem canto
//!   suficiente, o centro do maior círculo da base se ele é a própria base; senão, com dois círculos
//!   ou mais, os centros de menor e de maior x + y; senão, duas pontas (meios dos lados opostos da
//!   caixa da base).
//! - K12 quadro de quantitativos: «Concreto C25» «12,35 m³»; «Fôrma» «45,60 m²».
//! - S1 a S6 sugestão de cortes: seção medida em 200 posições, trecho de maior vazio (98 % do
//!   máximo), pontas por bisseção, meio do trecho arredondado a 5 cm (só se ainda cai no trecho e o
//!   vazio ali não é menor), sentido do olhar.
//!
//! Tolerâncias: ver `civil_base::tol` (`JUNTA_COTA`, `EMPATE_COTA`, `MEIO_COTA_MM`, `NO_COTA`,
//! `VAZIO_MIN_CORTE`, `BISSECAO_CORTE`, `PARALELO_CAIXA`, `DIRECAO_COTA`).
//!
//! # Onde fica a linha de uma cota (M3)
//!
//! `Cota.linha_mm` é a altura da linha de cota a partir da linha das parciais, com sinal: positivo
//! é para cima na horizontal e para a ESQUERDA na vertical. A linha das parciais fica a
//! `DISTANCIA_DA_LINHA_MM` do desenho, embaixo dele na horizontal e à esquerda na vertical. O exemplo é uma peça em L de 5 m × 3 m, com um recorte de 3 m × 2 m no canto, 0,8 m de altura,
//! cotada a 1:50, com total nos dois eixos:
//!
//! ```
//! use aco_lista::forma_cotas::{DesenhoDaFolha, Origem, TipoDeTraco, cotar};
//! use aco_lista::forma_vista::{MalhaForma, PecaForma, PedidoDeVista, SuperficieFace};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let vs = [
//!     [0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 1.0, 0.0], [2.0, 1.0, 0.0], [2.0, 3.0, 0.0],
//!     [0.0, 3.0, 0.0], [0.0, 0.0, 0.8], [5.0, 0.0, 0.8], [5.0, 1.0, 0.8], [2.0, 1.0, 0.8],
//!     [2.0, 3.0, 0.8], [0.0, 3.0, 0.8],
//! ];
//! let tris = [
//!     ([0, 2, 1], 0), ([0, 3, 2], 0), ([0, 4, 3], 0), ([0, 5, 4], 0), ([6, 7, 8], 1),
//!     ([6, 8, 9], 1), ([6, 9, 10], 1), ([6, 10, 11], 1), ([0, 1, 7], 2), ([0, 7, 6], 2),
//!     ([1, 2, 8], 3), ([1, 8, 7], 3), ([2, 3, 9], 4), ([2, 9, 8], 4), ([3, 4, 10], 5),
//!     ([3, 10, 9], 5), ([4, 5, 11], 6), ([4, 11, 10], 6), ([5, 0, 6], 7), ([5, 6, 11], 7),
//! ];
//! let planos = [
//!     ([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]), ([0.0, 0.0, 0.8], [0.0, 0.0, 1.0]),
//!     ([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]), ([5.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
//!     ([5.0, 1.0, 0.0], [0.0, 1.0, 0.0]), ([2.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
//!     ([2.0, 3.0, 0.0], [0.0, 1.0, 0.0]), ([0.0, 3.0, 0.0], [-1.0, 0.0, 0.0]),
//! ];
//! let malha = MalhaForma {
//!     vertices: vs.to_vec(),
//!     triangulos: tris.iter().map(|t| t.0).collect(),
//!     face_do_triangulo: tris.iter().map(|t| t.1).collect(),
//!     superficies: planos
//!         .iter()
//!         .map(|(p, n)| SuperficieFace::Plano { ponto: *p, normal: *n })
//!         .collect(),
//! };
//! let pc = PecaForma::nova(&malha)?;
//! let r = pc.referencial();
//! let vista = pc.vista(&r, &PedidoDeVista { olhar: [0.0, 0.0, -1.0], plano: None, ocultas: true })?;
//! let escala = 50.0;
//! let folha = cotar(&[DesenhoDaFolha { vista: &vista, cortes: &[] }], escala, 0.0, &r)?;
//! let d = folha.first().ok_or("sem desenho")?;
//! let mut total = [false; 2];
//! for (i, c) in d.cotas.iter().enumerate() {
//!     let k = usize::from(c.eixo);
//!     // Posição da cota no papel, em mm, e a linha das parciais (o traço de origem `Cadeia`).
//!     let s = |i: usize| (d.posicoes[k][i].posicao_m - d.canto_m[k]) * 1000.0 / escala;
//!     let base = d
//!         .tracos
//!         .iter()
//!         .find(|t| t.tipo == TipoDeTraco::Cota && t.origem == Origem::Cadeia(c.eixo))
//!         .ok_or("sem a linha das parciais")?
//!         .a[1 - k];
//!     // Horizontal: a linha sobe com `linha_mm`. Vertical: vai para a esquerda com `linha_mm`.
//!     let linha = if k == 0 { base + c.linha_mm } else { base - c.linha_mm };
//!     let (a, b) = (s(c.de), s(c.ate));
//!     assert!(a < b && linha.is_finite());
//!     // Cota com `linha_mm` zero fica na própria linha das parciais; a total tem o traço `Cota` dela,
//!     // paralelo ao eixo `k`, na altura `linha`.
//!     let no_papel = c.linha_mm.abs() < 1e-9
//!         || d.tracos.iter().any(|t| {
//!             t.tipo == TipoDeTraco::Cota
//!                 && t.origem == Origem::Cota(i)
//!                 && (t.a[k] - t.b[k]).abs() > 1e-9
//!                 && (t.a[1 - k] - linha).abs() < 1e-6
//!         });
//!     assert!(no_papel, "a linha {linha} da cota {i} não está no papel");
//!     // A total fica para fora das parciais: embaixo na horizontal, à esquerda na vertical.
//!     if c.total {
//!         assert!(if k == 0 { c.linha_mm < 0.0 } else { c.linha_mm > 0.0 });
//!         total[k] = true;
//!     }
//!     let letra = d.letras.get(c.letra).ok_or("letra fora da lista")?;
//!     assert_eq!(letra.texto, c.texto);
//! }
//! assert!(total.iter().all(|&t| t), "falta a total de um eixo");
//! # Ok(())
//! # }
//! ```

/// Verificador de letras cruzadas e gerador de semente fixa (`tests/forma_cotas_comum`), só nos
/// testes internos de `lugares.rs` (C4 e elevações, que pedem `poe_cadeia` direto).
#[cfg(test)]
#[path = "../../tests/forma_cotas_comum/mod.rs"]
mod comum;

mod cadeia;
mod diametro;
mod folha;
mod locacao;
mod lugares;
mod marcas;
mod sugerir;
mod textos;

use std::error::Error;
use std::fmt;

use crate::forma_vista::{Circulo, ErroFormaVista, Referencial, VistaDaPeca};

pub use cadeia::cadeia;
pub use folha::cotar;
pub use locacao::locacao;
pub use sugerir::sugerir_cortes;
pub use textos::{fechar_cadeia, quadro, texto_cm, texto_elevacao};

/// Ponto no plano (mm de papel ou metros de desenho, conforme o campo).
pub(crate) type P2 = [f64; 2];
/// Segmento no plano.
pub(crate) type Seg2 = [P2; 2];

/// Elemento `i` de uma lista, ou `d` fora dela (sem indexação que possa entrar em pânico).
pub(crate) fn ix<T: Copy>(v: &[T], i: usize, d: T) -> T {
    v.get(i).copied().unwrap_or(d)
}

/// Componente `k` (0 ou 1) de um ponto do plano; `k > 1` é tratado como 1.
pub(crate) fn comp(p: P2, k: usize) -> f64 {
    if k == 0 { p[0] } else { p[1] }
}

/// Componente `k` de um vetor de 3 componentes (`k > 2` devolve 0).
pub(crate) fn comp3(p: [f64; 3], k: usize) -> f64 {
    ix(&p, k, 0.0)
}

/// Módulo máximo aceito para um número de entrada (metros ou milímetros de papel): acima disto a
/// conta estoura e o número não é plausível. Fora dele, `ValorInvalido` ou «-» nos textos.
pub(crate) const LIMITE_VALOR: f64 = 1e6;

/// Número finito e dentro de `LIMITE_VALOR`.
pub(crate) fn valor_ok(x: f64) -> bool {
    x.is_finite() && x.abs() <= LIMITE_VALOR
}

/// Vista com todos os números finitos e dentro de `LIMITE_VALOR` (visíveis, ocultas, linhas, cumes,
/// regiões e flecha; as direções só precisam ser finitas). Qualquer número fora disto é
/// `ValorInvalido`, sem cota nenhuma.
pub(crate) fn vista_ok(v: &VistaDaPeca) -> Result<(), ErroFormaCotas> {
    let pts2 = |p: &[f64; 2]| p.iter().all(|x| valor_ok(*x));
    let ok = v.direita.iter().chain(v.cima.iter()).all(|x| x.is_finite())
        && valor_ok(v.flecha_m)
        && v.visiveis.iter().flatten().all(pts2)
        && v.ocultas.iter().flatten().all(pts2)
        && v.linhas.iter().all(|l| pts2(&l.a) && pts2(&l.b))
        && v.cumes.iter().all(|c| pts2(&c.ponto))
        && v.regioes
            .iter()
            .all(|r| r.fora.iter().all(pts2) && r.vazios.iter().flatten().all(pts2));
    if ok {
        Ok(())
    } else {
        Err(ErroFormaCotas::ValorInvalido)
    }
}

/// Altura da letra, em mm de papel (`ALT`).
pub(crate) const ALT: f64 = 2.5;
/// Largura de um caractere, em fração da altura (`LARG`).
pub(crate) const LARG: f64 = 0.65;
/// Largura de um caractere do rótulo de Ø, em fração da altura (`LARG_DIAMETRO`, I5 da revisão B2).
/// 0,80: «Ø60» ocupa 6,0 mm em letra de 2,5, medido no PDF da tomada; com 0,65 uma linha tracejada
/// passava por dentro do 0. Só o Ø: os números de cota ficam em `LARG`.
pub(crate) const LARG_DIAMETRO: f64 = 0.80;
/// Folga entre o número e a ponta da cota, em mm (`MARGEM`).
pub(crate) const MARGEM: f64 = 1.25;
/// Afastamento do número sobre a linha, em mm (`SOBRE`).
pub(crate) const SOBRE: f64 = 0.5;
/// Distância, em mm de papel, da linha das parciais ao desenho (`DP` do protótipo). A linha das
/// parciais é o traço `Cota` de origem `Cadeia(k)`; o plugin a acha por esta distância. Fica
/// embaixo do desenho na horizontal e à esquerda do desenho na vertical.
pub const DISTANCIA_DA_LINHA_MM: f64 = 9.0;
/// Altura de cada marca de elevação, em mm (`PASSO_EL`).
pub(crate) const PASSO_EL: f64 = 7.0;
/// Quanto a extensão passa da linha de cota, em mm (`PASSA`).
pub(crate) const PASSA: f64 = 1.5;
/// Tamanho do tique (traço a 45 graus), em mm (`TIQUE` = 1,25·√½).
pub(crate) const TIQUE: f64 = 1.25 * std::f64::consts::FRAC_1_SQRT_2;

/// Erros das cotas.
#[derive(Debug, Clone, PartialEq)]
pub enum ErroFormaCotas {
    /// A vista de um pedido falhou (`ErroFormaVista`).
    Vista(ErroFormaVista),
    /// A vista não tem nenhuma linha (visível, oculta ou de contorno).
    SemLinhas,
    /// A escala não é finita ou está fora de `ESCALA_MIN_COTA` a `ESCALA_MAX_COTA` (1:1 000 000 no
    /// máximo, 1:0,001 no mínimo).
    EscalaInvalida,
    /// A cadeia não fecha: menos de 2 posições, posição fora de ordem ou fora de faixa, ou sem acerto
    /// dentro de 1 mm por cota.
    CadeiaNaoFecha,
    /// Um número de entrada não é finito ou passa de `LIMITE_VALOR` (cota, nível, coordenada, plano
    /// ou olhar de um corte marcado).
    ValorInvalido,
}

impl fmt::Display for ErroFormaCotas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vista(e) => write!(f, "vista inválida para as cotas: {e}"),
            Self::SemLinhas => write!(f, "a vista não tem nenhuma linha para cotar"),
            Self::EscalaInvalida => {
                write!(f, "escala inválida: tem de ser finita e entre 1e-3 e 1e6")
            }
            Self::CadeiaNaoFecha => {
                write!(f, "a cadeia de cotas não fecha dentro de 1 mm por cota")
            }
            Self::ValorInvalido => write!(
                f,
                "valor inválido nas cotas: número não finito ou grande demais"
            ),
        }
    }
}

impl Error for ErroFormaCotas {}

impl From<ErroFormaVista> for ErroFormaCotas {
    fn from(e: ErroFormaVista) -> Self {
        Self::Vista(e)
    }
}

/// Corte sugerido (S1 a S6): eixo 0, 1 ou 2 (e0, e1, e2 da peça); `plano` em metros, ao longo de
/// `olhar`; `da_borda_m` a distância do plano à borda mínima do eixo; `vazio_m2` o maior vazio da
/// seção; `trecho_m` as pontas do trecho de maior vazio, da borda (`None` sem vazio).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CorteSugerido {
    /// Eixo da peça: 0 = e0, 1 = e1, 2 = e2.
    pub eixo: u8,
    /// Plano de corte, em metros, local e ao longo do olhar.
    pub plano: f64,
    /// Distância, em metros, da borda mínima do eixo até o plano.
    pub da_borda_m: f64,
    /// Sentido do olhar (vetor unitário local).
    pub olhar: [f64; 3],
    /// Se o corte vem marcado na folha.
    pub marcado: bool,
    /// Maior vazio da seção, em metros quadrados.
    pub vazio_m2: f64,
    /// Pontas do trecho de maior vazio, em metros da borda; `None` quando não há vazio.
    pub trecho_m: Option<(f64, f64)>,
}

/// Tipo de posição de uma cota de cadeia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDePosicao {
    /// Extremo da caixa do desenho.
    Extremo,
    /// Borda de abertura (a peça «cai» e depois «sobe»).
    Abertura,
    /// Borda de saliência estreita (viga, nervura, parede).
    Saliencia,
    /// Centro de um círculo.
    Eixo,
    /// Ressalto de maior peso.
    Ressalto,
}

/// Posição de uma cota de cadeia: `posicao_m` em metros, no eixo do desenho.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PosicaoDeCota {
    /// Posição, em metros, no eixo do desenho (a partir da origem do desenho).
    pub posicao_m: f64,
    /// Tipo da posição.
    pub tipo: TipoDePosicao,
}

/// Cadeia fechada, em milímetros inteiros.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CadeiaFechada {
    /// Parciais, em mm, na ordem das posições.
    pub parciais_mm: Vec<i64>,
    /// Total, em mm.
    pub total_mm: i64,
    /// Índices das parciais acertadas (ordenados, sem repetição).
    pub acertadas: Vec<usize>,
}

/// Corte marcado num desenho: nome (letra), `olhar` (vetor unitário local) e `plano` (metros).
#[derive(Debug, Clone, PartialEq)]
pub struct CorteMarcado {
    /// Nome do corte, usado na marca (a primeira letra).
    pub nome: String,
    /// Sentido do olhar (vetor unitário local).
    pub olhar: [f64; 3],
    /// Plano de corte, em metros, ao longo do olhar.
    pub plano: f64,
}

/// Um desenho da folha: a vista e os cortes a marcar nele.
#[derive(Debug, Clone, Copy)]
pub struct DesenhoDaFolha<'a> {
    /// A vista do desenho.
    pub vista: &'a VistaDaPeca,
    /// Os cortes marcados nesse desenho.
    pub cortes: &'a [CorteMarcado],
}

/// Tipo de traço em mm de papel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDeTraco {
    /// Linha de extensão.
    Extensao,
    /// Linha de cota.
    Cota,
    /// Tique da cota.
    Tique,
    /// Chamada (da cota até a letra).
    Chamada,
    /// Linha de referência da letra.
    Referencia,
    /// Seta (do Ø e da elevação).
    Seta,
    /// Eixo do círculo.
    Eixo,
}

/// De quem é um traço ou uma letra do papel (para desenhar ou apagar só uma cota).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origem {
    /// Cota de `DesenhoCotado.cotas[i]` (o número, a linha da total, a chamada e a referência).
    Cota(usize),
    /// Elevação de `DesenhoCotado.niveis[i]`.
    Nivel(usize),
    /// Diâmetro de `DesenhoCotado.diametros[i]` (a chamada, a referência e a letra).
    Diametro(usize),
    /// Parte comum da cadeia do eixo `k`: extensões, linha das parciais e tiques dela.
    Cadeia(u8),
    /// Eixo do círculo `i` da vista.
    Eixo(usize),
}

/// Traço em mm de papel: `a` e `b` são as pontas, nessa ordem.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Traco {
    /// Tipo do traço.
    pub tipo: TipoDeTraco,
    /// Primeira ponta, em mm.
    pub a: [f64; 2],
    /// Segunda ponta, em mm.
    pub b: [f64; 2],
    /// De que cota, elevação, diâmetro ou parte comum de cadeia ele é.
    pub origem: Origem,
}

/// Letra em mm de papel: `caixa` = `[x0, y0, x1, y1]`, em mm.
#[derive(Debug, Clone, PartialEq)]
pub struct Letra {
    /// Texto da letra.
    pub texto: String,
    /// Caixa da letra `[x0, y0, x1, y1]`, em mm.
    pub caixa: [f64; 4],
    /// Se o texto é escrito na vertical.
    pub vertical: bool,
    /// De que cota, elevação ou diâmetro ela é.
    pub origem: Origem,
}

/// Lugar do número de uma cota: na linha, prolongado, ou em chamada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LugarDaCota {
    /// Número no meio do intervalo, em cima da linha.
    #[default]
    Linha,
    /// Número no prolongamento da linha, na ponta.
    Prolongada,
    /// Número em chamada, numa fileira fora do desenho.
    Chamada,
}

/// Cota em mm: `de` e `ate` são os índices das posições (no total, `0` e o número de parciais).
#[derive(Debug, Clone, PartialEq)]
pub struct Cota {
    /// Eixo do desenho: 0 horizontal, 1 vertical.
    pub eixo: u8,
    /// Índice da posição inicial.
    pub de: usize,
    /// Índice da posição final.
    pub ate: usize,
    /// Medida, em mm.
    pub mm: i64,
    /// Texto da cota, com parênteses quando for o caso.
    pub texto: String,
    /// Lugar do número.
    pub lugar: LugarDaCota,
    /// Se é a total da cadeia.
    pub total: bool,
    /// Altura da linha de cota, em mm de papel, medida a partir da linha das parciais: 0 nas parciais,
    /// e o `n` da total na total. Sinal: positivo é para cima na horizontal e para a ESQUERDA na
    /// vertical (o `n` do Python, em que o `-DP - n` da vertical põe a linha à esquerda).
    /// A linha das parciais fica a `DISTANCIA_DA_LINHA_MM` do desenho.
    pub linha_mm: f64,
    /// Índice, em `DesenhoCotado.letras`, da letra deste número.
    pub letra: usize,
}

/// Elevação de uma posição da cadeia vertical.
#[derive(Debug, Clone, PartialEq)]
pub struct Nivel {
    /// Cota de elevação, em metros (com a origem somada).
    pub z_m: f64,
    /// Posição da linha de extensão, em mm.
    pub y_mm: f64,
    /// Posição da marca, em mm (sobe de `PASSO_EL` quando junta).
    pub y_marca_mm: f64,
    /// Texto «EL. ...».
    pub texto: String,
}

/// Diâmetro: texto «Ø» e ponto do contorno (mm); `livre` falso quando não achou posição sem tocar.
#[derive(Debug, Clone, PartialEq)]
pub struct Diametro {
    /// Texto, como «Ø100».
    pub texto: String,
    /// Ponto do contorno onde a chamada começa, em mm.
    pub contorno: [f64; 2],
    /// Se a letra ficou em posição livre.
    pub livre: bool,
    /// Quantos círculos o rótulo cobre (1 para «Ø60»; 48 para «48 x Ø5»).
    pub quantos: usize,
}

/// Marca de corte: o traço grosso (duas pontas de 9 mm) e os finos entre as letras, em mm.
#[derive(Debug, Clone, PartialEq)]
pub struct MarcaDeCorte {
    /// Nome do corte.
    pub nome: String,
    /// Sentido do olhar, no papel (vetor unitário).
    pub olhar: [f64; 2],
    /// Os dois traços grossos, em mm.
    pub grossos: [[[f64; 2]; 2]; 2],
    /// Os traços finos entre as interrupções das letras, em mm.
    pub finos: Vec<[[f64; 2]; 2]>,
}

/// Desenho cotado, em mm de papel, com a origem no canto de baixo à esquerda da caixa do desenho.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DesenhoCotado {
    /// Canto mínimo do desenho, em metros (x, y), sem a origem da peça.
    pub canto_m: [f64; 2],
    /// Tamanho do desenho, em mm (largura, altura).
    pub tamanho_mm: [f64; 2],
    /// Cadeia de cada eixo (0 horizontal, 1 vertical), em ordem: `Cota.de` e `Cota.ate` são índices
    /// dela.
    pub posicoes: [Vec<PosicaoDeCota>; 2],
    /// Traços em mm.
    pub tracos: Vec<Traco>,
    /// Letras em mm.
    pub letras: Vec<Letra>,
    /// Cotas em mm.
    pub cotas: Vec<Cota>,
    /// Elevações.
    pub niveis: Vec<Nivel>,
    /// Diâmetros.
    pub diametros: Vec<Diametro>,
    /// Marcas de corte.
    pub marcas: Vec<MarcaDeCorte>,
}

impl DesenhoCotado {
    /// Caixa `[x0, y0, x1, y1]` do papel, em mm: a do desenho, dos traços e das letras, mais os
    /// traços das marcas de corte. Não inclui o nome da marca (A, B) nem a seta do olhar, que o
    /// plugin desenha.
    pub fn caixa_mm(&self) -> [f64; 4] {
        let mut c = self.caixa(self.tamanho_mm[0], self.tamanho_mm[1]);
        for m in &self.marcas {
            for p in m.grossos.iter().flatten().chain(m.finos.iter().flatten()) {
                c = [
                    c[0].min(p[0]),
                    c[1].min(p[1]),
                    c[2].max(p[0]),
                    c[3].max(p[1]),
                ];
            }
        }
        c
    }

    /// Caixa sem as marcas, com `[0, w]` e `[0, h]` (mm), traços e letras (`Papel.caixa`).
    pub(crate) fn caixa(&self, w: f64, h: f64) -> [f64; 4] {
        let mut c = [0.0, 0.0, w, h];
        for t in &self.tracos {
            for p in [t.a, t.b] {
                c = [
                    c[0].min(p[0]),
                    c[1].min(p[1]),
                    c[2].max(p[0]),
                    c[3].max(p[1]),
                ];
            }
        }
        for l in &self.letras {
            let k = l.caixa;
            c = [
                c[0].min(k[0]),
                c[1].min(k[1]),
                c[2].max(k[2]),
                c[3].max(k[3]),
            ];
        }
        c
    }
}

/// Ponto de locação (K11), em metros, LOCAL (sem a origem da peça).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PontoDeLocacao {
    /// Ponto em metros, nos eixos do MUNDO, sem a origem da peça: os vértices locais da peça já girados
    /// (o plugin soma a origem: E = origem.x + ponto.x, N = origem.y + ponto.y).
    pub ponto: [f64; 3],
    /// Tipo do ponto.
    pub tipo: TipoDeLocacao,
}

/// Tipo de ponto de locação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDeLocacao {
    /// Canto da base (duas arestas que dobram mais de 30 graus).
    Canto,
    /// Centro de círculo da base, sem canto suficiente: o do maior círculo, se ele é a própria base;
    /// ou um dos dois centros opostos (de menor e de maior `x + y`), com dois círculos ou mais.
    Centro,
    /// Sem círculo inteiro na base: um dos dois meios dos lados opostos da caixa da base, na ponta
    /// da maior medida (um dos dois pontos de um pilar com nariz nas duas pontas).
    Ponta,
}

/// Uma linha do quadro de quantitativos (K12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaDoQuadro {
    /// Rótulo, como «Fôrma».
    pub rotulo: String,
    /// Valor, como «45,60 m²»; «-» quando não é um número válido.
    pub valor: String,
}

/// Círculos inteiros de uma vista, pelas linhas das cotas (K0; o contorno já está na superfície, A9).
/// Vista inválida (número não finito ou maior que `LIMITE_VALOR`): lista vazia, sem pânico.
pub fn circulos_da_vista(v: &VistaDaPeca) -> Vec<Circulo> {
    if vista_ok(v).is_err() {
        return Vec::new();
    }
    let segs: Vec<Seg2> = v.linhas.iter().map(|l| [l.a, l.b]).collect();
    crate::forma_vista::circulos::circulos(&segs)
}

/// Referencial como matriz de linhas `[e0, e1, e2]`.
pub(crate) fn eixos_de(r: &Referencial) -> [[f64; 3]; 3] {
    [r.e0, r.e1, r.e2]
}

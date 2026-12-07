//! Hidráulica da extensão civil do TRSul CAD: escoamento uniforme em canal, tabela do canal
//! de desvio, perda de carga em conduto, perda localizada e circuito de adução.
//!
//! Depende apenas de `civil_base`. Convenção: metros, m², m³/s e segundos; `y` é a
//! profundidade, em metros, medida a partir do fundo.
//!
//! O que fica de fora, de propósito:
//! - remanso (decisão Q8): o nível d'água é a profundidade normal;
//! - hidrologia (decisão Q11): a vazão de projeto é digitada;
//! - tabelas de `n` de Manning, de `K` e de rugosidade: são entradas do usuário;
//! - seção circular parcialmente cheia e seção poligonal: a vazão deixa de crescer sempre com
//!   `y` (a circular passa por um máximo antes de encher), e a bisseção acharia uma raiz errada.
#![forbid(unsafe_code)]

pub mod canal;
mod entrada;
pub mod perda;
pub mod secao;
pub mod tabela;

pub use canal::{Canal, EstadoDoCanal, FAIXA_CRITICA, MAX_ITERACOES, Regime, profundidade_critica};
pub use perda::{
    Aviso, Circuito, DetalheDoConduto, Elemento, Formula, PerdaDeCarga, PerdaDoElemento,
    PerdaLocalizada, REYNOLDS_LAMINAR, REYNOLDS_TURBULENTO, RUGOSIDADE_RELATIVA_MAXIMA,
    ResultadoDoCircuito, TipoDeElemento, TrechoDeCanalUniforme, TrechoDeConduto,
};
pub use secao::{CircularPlena, Retangular, SecaoMolhada, Trapezoidal};
pub use tabela::{LinhaDaTabela, TrechoDoCanal, tabela_do_canal};

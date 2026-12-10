//! Seção-tipo do canal de desvio, seções transversais e corredor.
//!
//! Depende de `civil_base`, `civil_alinhamento` e `civil_superficie`. Tudo em coordenada
//! local da origem única (a do terreno). Na seção, x é o afastamento (positivo à direita
//! de quem anda no sentido crescente das estacas) e y é a cota.
//!
//! - [`SecaoTipoCanal`]: parâmetros da face acabada, por lado, e revestimento; implementa
//!   [`SecaoTipo`]. [`SecaoTipoCanal::montar`] devolve o erro com o lado.
//! - [`PerfilTransversal`]: terreno e topo de rocha numa linha normal ao eixo.
//! - [`SecaoCalculada`]: face acabada, linha de escavação, áreas e avisos.
//! - [`Corredor`]: seções ao longo do eixo e a superfície de escavação como `Tin`.
//!
//! As regras de montagem e de área estão em `docs/civil_secao.md`.
#![forbid(unsafe_code)]

mod cava;
mod corredor;
mod geometria;
mod montagem;
mod parametros;
mod perfil;
mod revestimento;
mod secao;

pub use cava::{
    AvisoCava, CavaCalculada, ErroNaCava, FLECHA_PADRAO, PASSO_PADRAO, ParametrosCava, Patamar,
    RaioDaCava, RegularizacaoDoPatamar, calcular_cava,
};
pub use corredor::{AvisoCorredor, Corredor, ErroNoCorredor, SecaoNoCorredor};
pub use montagem::Regime;
pub use parametros::{
    Bermas, FAIXA_PADRAO, Lado, MAX_BERMAS, ParametrosLado, Revestimento, SecaoTipoCanal,
};
pub use perfil::PerfilTransversal;
pub use secao::{AreasSecao, AvisoSecao, ErroNaSecao, SecaoCalculada, SecaoTipo};

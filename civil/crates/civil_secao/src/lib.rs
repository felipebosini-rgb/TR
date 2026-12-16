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

mod barragem_aterro;
mod cava;
mod contorno;
mod corpo_ensecadeira;
mod corredor;
mod corredor_barragem_aterro;
mod corredor_ensecadeira;
mod ensecadeira;
mod geometria;
mod montagem;
mod parametros;
mod perfil;
mod revestimento;
mod secao;
mod soma;

pub use barragem_aterro::{
    AvisoBarragemAterro, BORDA_LIVRE_MIN_PADRAO, BermaTalude, LadoBarragem, MAX_BERMAS_POR_LADO,
    MAX_ZONAS_BARRAGEM, ParametrosBarragemAterro, ProtecaoTalude, SecaoBarragemAterro,
    SecaoTipoBarragemAterro, TapeteDrenante, ZonaPolilinha,
};
pub use cava::{
    ANGULO_LEQUE_MAXIMO, ANGULO_LEQUE_PADRAO, AvisoCava, CavaCalculada, ErroNaCava, FLECHA_PADRAO,
    LinhaDeLance, PASSO_PADRAO, ParametrosCava, Patamar, RaioDaCava, RegularizacaoDoPatamar,
    TipoLinhaDeLance, calcular_cava,
};
pub use contorno::{VerticePolilinha, cordas_da_polilinha};
pub use corpo_ensecadeira::{
    CorpoZona, CorposEnsecadeira, CurvaFechada, MalhaFechada, TipoCorpo, corpos_por_zona,
    corpos_por_zona_limitado, curvas_fechadas, malha_fechada, volume_malha,
};
pub use corredor::{AvisoCorredor, Corredor, ErroNoCorredor, SecaoNoCorredor};
pub use corredor_barragem_aterro::{
    AvisoCorredorBarragem, CorredorBarragemAterro, SecaoBarragemNoCorredor,
};
pub use corredor_ensecadeira::{
    AvisoCorredorEnsecadeira, CorredorEnsecadeira, SecaoEnsecadeiraNoCorredor,
};
pub use ensecadeira::{
    AreaMaterialEnsecadeira, AvisoEnsecadeira, CristaEnsecadeira, MAX_ZONAS_ENSECADEIRA,
    ParametrosEnsecadeira, PoligonosMaterial, SecaoEnsecadeira, SecaoTipoEnsecadeira,
    TrincheiraEnsecadeira, ZonaEnsecadeira,
};
pub use montagem::Regime;
pub use parametros::{
    Bermas, FAIXA_PADRAO, Lado, MAX_BERMAS, ParametrosLado, Revestimento, SecaoTipoCanal,
};
pub use perfil::PerfilTransversal;
pub use secao::{AreasSecao, AvisoSecao, ErroNaSecao, SecaoCalculada, SecaoTipo};

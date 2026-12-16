//! Superfícies TIN da extensão civil: terreno natural, topo de rocha e superfícies de
//! projeto. Depende apenas da biblioteca padrão e de `civil_base`.
//!
//! # Convenção de coordenadas
//!
//! A [`Tin`] guarda a [`civil_base::Origem`] e os vértices em coordenada **local**
//! (`origem.para_local`). Todos os métodos de [`Superficie`] e [`Tin::cortar`] recebem e
//! devolvem coordenadas **locais** em relação a [`Tin::origem`]. O único ponto que
//! recebe coordenada global é [`Tin::de_triangulos`], que faz a conversão na carga. Para
//! consultar com ponto global, o chamador usa `tin.origem().para_local2(p)` antes e
//! `para_global2` depois.
//!
//! # Limitações
//!
//! - Triângulos que se sobrepõem em planta não são detectados: a consulta devolve a cota
//!   do primeiro triângulo (na ordem de carga) que contém o ponto.
//! - Não há triangulação própria nesta versão: a malha chega pronta.
//!
//! # Volume entre superfícies
//!
//! [`integrar`] dá o corte (total, solo e rocha) e o aterro entre o terreno, a rocha e uma
//! superfície de escavação, na planta da escavação. Triângulos sobrepostos na escavação são
//! erro. No terreno ou na rocha, dois triângulos que tocam a planta da escavação e se sobrepõem
//! são erro, mesmo que a sobreposição fique fora dela (`AreaInconsistente`).
//!
//! # Colagem
//!
//! [`colar`] cola uma superfície de escavação sobre o terreno (o Paste Surface do Civil 3D):
//! recorta os triângulos da base que tocam a escavação e faz leque com os pedaços, sem triangulação
//! própria. Os vértices de borda recebem a cota da escavação, e os pedaços da base ligam o terreno
//! a essa borda; as trocas de cota acima de `tol::COMPRIMENTO` são contadas.
#![forbid(unsafe_code)]

mod borda;
mod colagem;
mod corte;
mod envoltoria;
mod grade;
mod integracao;
mod malha;
mod soma;
mod tin;

use civil_base::{Ponto2, Ponto3, Retangulo};

pub use borda::bordas_externas;
pub use colagem::{AvisosColagem, colar, tin_conforme};
pub use corte::Polilinha2;
pub use envoltoria::{AvisosEnvoltoria, envoltoria_inferior};
pub use integracao::{VolumesEntreSuperficies, integrar};
pub use tin::{AvisosTin, Tin};

/// Superfície que responde cota em ponto, limite e lista de triângulos.
///
/// Todas as coordenadas são locais (ver a documentação da crate).
pub trait Superficie {
    /// Cota da superfície no ponto `p` (planta), ou `None` se o ponto estiver fora da
    /// superfície, em buraco ou não for finito.
    fn cota(&self, p: Ponto2) -> Option<f64>;

    /// Retângulo envolvente da superfície em planta, ou `None` se ela não tiver pontos.
    fn limite(&self) -> Option<Retangulo>;

    /// Triângulos da superfície, em coordenadas locais.
    fn triangulos(&self) -> Box<dyn Iterator<Item = [Ponto3; 3]> + '_>;
}

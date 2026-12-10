//! Parâmetros da seção-tipo do canal: por lado, revestimento e seção inteira.

use std::fmt;

use civil_base::{ErroCivil, Grandeza, Invalida, Material, Talude, TipoTalude, tol};

/// Lado da seção, visto por quem anda no sentido crescente das estacas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lado {
    /// Lado esquerdo (afastamento negativo).
    Esquerdo,
    /// Lado direito (afastamento positivo).
    Direito,
}

impl fmt::Display for Lado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Lado::Esquerdo => write!(f, "lado esquerdo"),
            Lado::Direito => write!(f, "lado direito"),
        }
    }
}

/// Bermas de um regime (solo ou rocha): altura entre bermas e largura da berma.
///
/// Altura ou largura nula (até [`tol::COMPRIMENTO`]) desliga as bermas.
#[derive(Debug, Clone, Copy)]
pub struct Bermas {
    /// Altura entre bermas, em m, contada do início do regime.
    pub altura: f64,
    /// Largura da berma, em m.
    pub largura: f64,
}

impl Bermas {
    /// Sem bermas.
    pub const NENHUMA: Bermas = Bermas {
        altura: 0.0,
        largura: 0.0,
    };

    pub(crate) fn ligadas(&self) -> bool {
        !tol::nulo_comprimento(self.altura) && !tol::nulo_comprimento(self.largura)
    }

    /// Valida; com as bermas ligadas, cada berma avança pelo menos a largura, então a faixa
    /// de busca comporta até `faixa / largura` bermas, que não pode passar de
    /// [`MAX_BERMAS`].
    pub(crate) fn validar(&self, faixa: f64) -> Result<(), ErroCivil> {
        nao_negativo(self.altura)?;
        nao_negativo(self.largura)?;
        if self.ligadas() && faixa / self.largura > MAX_BERMAS as f64 {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento,
            )));
        }
        Ok(())
    }
}

/// Número máximo de bermas que um regime pode ter dentro da faixa de busca (limite de
/// memória e tempo, não tolerância): a largura da berma tem de ser pelo menos
/// `faixa / MAX_BERMAS` (2 mm com a faixa padrão).
pub const MAX_BERMAS: usize = 100_000;

/// Parâmetros de um lado da seção-tipo.
#[derive(Debug, Clone, Copy)]
pub struct ParametrosLado {
    /// Talude de corte em rocha (tipo `Corte`, material `Rocha`).
    pub talude_rocha: Talude,
    /// Bermas no regime de rocha.
    pub bermas_rocha: Bermas,
    /// Largura da berma de transição no topo da rocha, em m (zero: sem berma de transição).
    pub largura_transicao: f64,
    /// Talude de corte em solo (tipo `Corte`, material `Solo`).
    pub talude_solo: Talude,
    /// Bermas no regime de solo.
    pub bermas_solo: Bermas,
    /// Talude de aterro (tipo `Aterro`, qualquer material).
    pub talude_aterro: Talude,
}

impl ParametrosLado {
    pub(crate) fn validar(&self, faixa: f64) -> Result<(), ErroCivil> {
        let talude = ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Talude));
        if self.talude_rocha.tipo() != TipoTalude::Corte
            || self.talude_rocha.material() != Material::Rocha
            || self.talude_solo.tipo() != TipoTalude::Corte
            || self.talude_solo.material() != Material::Solo
            || self.talude_aterro.tipo() != TipoTalude::Aterro
        {
            return Err(talude);
        }
        self.bermas_rocha.validar(faixa)?;
        self.bermas_solo.validar(faixa)?;
        nao_negativo(self.largura_transicao)
    }
}

/// Revestimento do canal (vale para os dois lados).
///
/// Espessura nula (até [`tol::COMPRIMENTO`]) desliga o revestimento naquela parte; as duas
/// nulas desligam o revestimento inteiro.
#[derive(Debug, Clone)]
pub struct Revestimento {
    /// Espessura no fundo, em m (normal à face).
    pub espessura_fundo: f64,
    /// Espessura nos taludes e bermas, em m (normal à face).
    pub espessura_taludes: f64,
    /// Altura revestida, em m, contada da cota do fundo.
    pub altura: f64,
    /// Nome do material (texto livre, só para relatório).
    pub material: String,
}

impl Revestimento {
    fn validar(&self) -> Result<(), ErroCivil> {
        nao_negativo(self.espessura_fundo)?;
        nao_negativo(self.espessura_taludes)?;
        nao_negativo(self.altura)
    }

    pub(crate) fn ligado(&self) -> bool {
        !(tol::nulo_comprimento(self.espessura_fundo)
            && tol::nulo_comprimento(self.espessura_taludes))
    }

    pub(crate) fn e_fundo(&self) -> f64 {
        if tol::nulo_comprimento(self.espessura_fundo) {
            0.0
        } else {
            self.espessura_fundo
        }
    }

    pub(crate) fn e_taludes(&self) -> f64 {
        if tol::nulo_comprimento(self.espessura_taludes) {
            0.0
        } else {
            self.espessura_taludes
        }
    }
}

/// Faixa de busca padrão, em m, contada do eixo para cada lado.
pub const FAIXA_PADRAO: f64 = 200.0;

/// Seção-tipo do canal de desvio. Os parâmetros descrevem a **face acabada**.
#[derive(Debug, Clone)]
pub struct SecaoTipoCanal {
    largura_fundo: f64,
    esquerdo: ParametrosLado,
    direito: ParametrosLado,
    revestimento: Option<Revestimento>,
    faixa_busca: f64,
}

impl SecaoTipoCanal {
    /// Cria e valida a seção-tipo.
    ///
    /// `largura_fundo` é a largura total do fundo, simétrica ao eixo (zero é aceito).
    /// `faixa_busca` é a distância máxima ao eixo, em cada lado, em que o talude deve
    /// encontrar o terreno ([`FAIXA_PADRAO`] = 200 m).
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito(Comprimento))`: algum comprimento NaN ou infinito;
    /// - `EntradaInvalida(ForaDaFaixa(Comprimento))`: comprimento negativo, ou faixa de busca
    ///   que não passa da meia largura do fundo, ou berma mais estreita que
    ///   `faixa_busca / MAX_BERMAS`;
    /// - `EntradaInvalida(ForaDaFaixa(Talude))`: talude com tipo ou material trocado.
    pub fn nova(
        largura_fundo: f64,
        esquerdo: ParametrosLado,
        direito: ParametrosLado,
        revestimento: Option<Revestimento>,
        faixa_busca: f64,
    ) -> Result<SecaoTipoCanal, ErroCivil> {
        nao_negativo(largura_fundo)?;
        nao_negativo(faixa_busca)?;
        if faixa_busca <= 0.5 * largura_fundo + tol::COMPRIMENTO {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento,
            )));
        }
        esquerdo.validar(faixa_busca)?;
        direito.validar(faixa_busca)?;
        if let Some(r) = &revestimento {
            r.validar()?;
        }
        Ok(SecaoTipoCanal {
            largura_fundo,
            esquerdo,
            direito,
            revestimento,
            faixa_busca,
        })
    }

    /// Largura total do fundo, em m.
    pub fn largura_fundo(&self) -> f64 {
        self.largura_fundo
    }

    /// Parâmetros de um lado.
    pub fn lado(&self, lado: Lado) -> &ParametrosLado {
        match lado {
            Lado::Esquerdo => &self.esquerdo,
            Lado::Direito => &self.direito,
        }
    }

    /// Revestimento, se houver.
    pub fn revestimento(&self) -> Option<&Revestimento> {
        self.revestimento.as_ref()
    }

    /// Faixa de busca, em m, para cada lado do eixo.
    pub fn faixa_busca(&self) -> f64 {
        self.faixa_busca
    }
}

fn nao_negativo(v: f64) -> Result<(), ErroCivil> {
    if !v.is_finite() {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Comprimento,
        )));
    }
    if v < 0.0 {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Comprimento,
        )));
    }
    Ok(())
}

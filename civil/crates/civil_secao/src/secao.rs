//! Aplicação da seção-tipo a um perfil transversal: face acabada, linha de escavação e
//! áreas por polígono.

use std::fmt;

use civil_base::{ErroCivil, Grandeza, Invalida, Ponto2, tol};

use crate::geometria::{Curva, area_orientada, area_relativa_a_curva, minimo};
use crate::montagem::{AvisoLado, LadoMontado, Regime, montar_lado};
use crate::parametros::{Lado, SecaoTipoCanal};
use crate::perfil::PerfilTransversal;
use crate::revestimento::{Espessuras, envoltoria_inferior, linha_de_escavacao};

/// Contrato de uma seção-tipo.
pub trait SecaoTipo {
    /// Tipo da seção calculada por esta seção-tipo.
    type Saida;

    /// Aplica a seção-tipo ao perfil transversal na cota de referência dada
    /// (cota do fundo no canal; cota da crista na ensecadeira).
    ///
    /// # Erros
    /// Os da montagem da seção, sem o lado.
    fn aplicar(
        &self,
        terreno: &PerfilTransversal,
        cota_referencia: f64,
    ) -> Result<Self::Saida, ErroCivil>;
}

/// Aviso de uma seção (não impede o cálculo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AvisoSecao {
    /// Borda do fundo acima do terreno: o lado é aterro e não há dique nesta etapa.
    MargemSemContencao(Lado),
    /// No regime de solo, a rocha aparece acima da face (desenho a ignora; o volume por
    /// material sai das linhas).
    RochaAcimaDoTaludeEmSolo(Lado),
    /// A superfície Rocha acabou durante o regime de rocha: contou como topo de rocha.
    FimDaCoberturaDaRocha(Lado),
    /// Não há superfície Rocha na seção: tudo é solo.
    SemRocha,
}

impl fmt::Display for AvisoSecao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MargemSemContencao(l) => write!(f, "margem sem contenção ({l})"),
            Self::RochaAcimaDoTaludeEmSolo(l) => {
                write!(f, "rocha acima do talude em solo ({l})")
            }
            Self::FimDaCoberturaDaRocha(l) => {
                write!(
                    f,
                    "fim da cobertura da superfície Rocha no talude em rocha ({l})"
                )
            }
            Self::SemRocha => write!(f, "seção sem superfície Rocha: tudo solo"),
        }
    }
}

/// Áreas da seção, em m².
#[derive(Debug, Clone, Copy, Default)]
pub struct AreasSecao {
    /// Corte total: onde o terreno está acima da linha de escavação.
    pub corte_total: f64,
    /// Corte em rocha: onde a rocha (limitada ao terreno) está acima da linha de escavação.
    pub corte_rocha: f64,
    /// Corte em solo: corte total menos corte em rocha.
    pub corte_solo: f64,
    /// Aterro: onde a linha de escavação está acima do terreno.
    pub aterro: f64,
    /// Revestimento: entre a face acabada e a linha de escavação, até a altura revestida.
    pub revestimento: f64,
}

/// Erro de uma seção, com o lado quando o erro é de um lado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErroNaSecao {
    /// Lado em que o erro ocorreu (`None` se for da seção inteira).
    pub lado: Option<Lado>,
    /// O erro.
    pub erro: ErroCivil,
}

impl fmt::Display for ErroNaSecao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.lado {
            Some(l) => write!(f, "{} ({l})", self.erro),
            None => write!(f, "{}", self.erro),
        }
    }
}

impl std::error::Error for ErroNaSecao {}

/// Seção calculada, em (afastamento, cota).
#[derive(Debug, Clone)]
pub struct SecaoCalculada {
    face: Vec<Ponto2>,
    escavacao: Vec<Ponto2>,
    terreno: Vec<Ponto2>,
    rocha: Vec<Vec<Ponto2>>,
    regimes: [Regime; 2],
    superficie: [Vec<Ponto2>; 2],
    cunha: [f64; 2],
    cunha_rocha: [f64; 2],
    areas: AreasSecao,
    avisos: Vec<AvisoSecao>,
}

impl SecaoCalculada {
    /// Face acabada, da ponta esquerda (no terreno) à ponta direita.
    pub fn face(&self) -> &[Ponto2] {
        &self.face
    }

    /// Linha de escavação E, da ponta esquerda à direita. Sem revestimento, igual à face.
    /// Pode ter reentrância no topo do revestimento (volta horizontal à face).
    pub fn escavacao(&self) -> &[Ponto2] {
        &self.escavacao
    }

    /// Terreno usado (o trecho do perfil).
    pub fn terreno(&self) -> &[Ponto2] {
        &self.terreno
    }

    /// Rocha limitada ao terreno (R = mín(rocha, terreno)), por trecho.
    pub fn rocha(&self) -> &[Vec<Ponto2>] {
        &self.rocha
    }

    /// Off-set do lado: afastamento em que a face acabada encontra o terreno.
    pub fn offset(&self, lado: Lado) -> f64 {
        match lado {
            Lado::Esquerdo => self.face.first().map_or(f64::NAN, |p| p.x),
            Lado::Direito => self.face.last().map_or(f64::NAN, |p| p.x),
        }
    }

    /// Regime com que o lado começa na borda do fundo.
    pub fn regime(&self, lado: Lado) -> Regime {
        match lado {
            Lado::Esquerdo => self.regimes[0],
            Lado::Direito => self.regimes[1],
        }
    }

    /// Linha de um lado usada na superfície de escavação, em (distância ao eixo, cota),
    /// do eixo para fora: envoltória inferior de E (sem reentrância), começando no eixo.
    pub fn linha_de_superficie(&self, lado: Lado) -> &[Ponto2] {
        match lado {
            Lado::Esquerdo => &self.superficie[0],
            Lado::Direito => &self.superficie[1],
        }
    }

    /// Área da cunha da superfície de escavação num lado, em m²: corte sob a linha de
    /// superfície (envoltória inferior, usada na TIN) menos corte sob a linha de escavação
    /// E, os dois recortados pelo terreno. É o que a TIN conta como escavado sobre o topo
    /// do revestimento e a seção não conta (e²/sen 2θ num talude a θ com T acima;
    /// e·(T − cota do topo) num talude vertical). Zero sem revestimento.
    pub fn area_cunha_tin(&self, lado: Lado) -> f64 {
        match lado {
            Lado::Esquerdo => self.cunha[0],
            Lado::Direito => self.cunha[1],
        }
    }

    /// Parte em rocha da cunha de um lado ([`SecaoCalculada::area_cunha_tin`]), em m²: o
    /// mesmo cálculo com a rocha limitada ao terreno (R = mín(rocha, T), todos os trechos de
    /// rocha, como em [`SecaoCalculada::areas`]) no lugar do terreno: corte em rocha sob a
    /// linha de superfície menos corte em rocha sob E. Zero sem rocha. A parte em solo é
    /// `area_cunha_tin(lado) − area_cunha_tin_rocha(lado)` (a montagem confere que não é
    /// negativa além de [`tol::AREA`]).
    pub fn area_cunha_tin_rocha(&self, lado: Lado) -> f64 {
        match lado {
            Lado::Esquerdo => self.cunha_rocha[0],
            Lado::Direito => self.cunha_rocha[1],
        }
    }

    /// Soma das cunhas dos dois lados, em m².
    pub fn area_cunha_tin_total(&self) -> f64 {
        self.cunha[0] + self.cunha[1]
    }

    /// Áreas da seção.
    pub fn areas(&self) -> AreasSecao {
        self.areas
    }

    /// Avisos da seção.
    pub fn avisos(&self) -> &[AvisoSecao] {
        &self.avisos
    }
}

fn no_lado(lado: Lado) -> impl Fn(ErroCivil) -> ErroNaSecao {
    move |erro| ErroNaSecao {
        lado: Some(lado),
        erro,
    }
}

fn da_secao(erro: ErroCivil) -> ErroNaSecao {
    ErroNaSecao { lado: None, erro }
}

/// Junta pontos tirando os repetidos em sequência (sem folga; ver
/// [`crate::revestimento::mesmo_ponto`]).
fn empurrar(v: &mut Vec<Ponto2>, p: Ponto2) {
    if !v
        .last()
        .is_some_and(|u| crate::revestimento::mesmo_ponto(*u, p))
    {
        v.push(p);
    }
}

/// Junta os dois lados (coordenadas do lado) numa linha em afastamento.
fn juntar(esq: &[Ponto2], dir: &[Ponto2]) -> Vec<Ponto2> {
    let mut v = Vec::with_capacity(esq.len() + dir.len());
    for p in esq.iter().rev() {
        empurrar(&mut v, Ponto2::novo(-p.x, p.y));
    }
    for p in dir {
        empurrar(&mut v, *p);
    }
    v
}

/// E de um lado com o ponto do eixo na frente (na cota do primeiro ponto), se ela começa
/// além do eixo. Canto do fundo antes do eixo (permitido se o outro lado compensa): fica
/// como está.
fn desde_o_eixo(e: &[Ponto2]) -> Vec<Ponto2> {
    match e.first() {
        Some(c) if c.x > 0.0 => [vec![Ponto2::novo(0.0, c.y)], e.to_vec()].concat(),
        _ => e.to_vec(),
    }
}

fn nao_negativa(a: f64) -> Result<f64, ErroNaSecao> {
    if !a.is_finite() || a < -tol::AREA {
        return Err(da_secao(ErroCivil::AreaInconsistente));
    }
    Ok(a.max(0.0))
}

impl SecaoTipoCanal {
    /// Monta a seção sobre o perfil, com o fundo na cota `cota_fundo`.
    ///
    /// # Erros (com o lado, quando é de um lado)
    /// - `EntradaInvalida(NaoFinito(Comprimento))`: cota do fundo não finita;
    /// - `ForaDoDominio(PontoForaDaSuperficie)`: o terreno não cobre a borda do fundo ou
    ///   acaba antes de o talude encontrá-lo;
    /// - `TaludeNaoFecha`: o talude não encontra o terreno dentro da faixa de busca;
    /// - `RevestimentoNaoCabe`: as paralelas do revestimento se dobram sobre si;
    /// - `AreaInconsistente`: área negativa além de [`tol::AREA`] (defeito interno).
    pub fn montar(
        &self,
        perfil: &PerfilTransversal,
        cota_fundo: f64,
    ) -> Result<SecaoCalculada, ErroNaSecao> {
        if !cota_fundo.is_finite() {
            return Err(da_secao(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento,
            ))));
        }
        let b2 = 0.5 * self.largura_fundo();
        let faixa = self.faixa_busca();
        let t_d = perfil.curva_terreno();
        let t_e = t_d.espelhada();
        let rochas_d: Vec<Curva> = perfil
            .curvas_rocha()
            .iter()
            .filter_map(|r| minimo(r, t_d))
            .collect();
        let rochas_e: Vec<Curva> = rochas_d.iter().map(Curva::espelhada).collect();
        let mut avisos = Vec::new();
        if rochas_d.is_empty() {
            avisos.push(AvisoSecao::SemRocha);
        }
        let mut montar = |lado: Lado, t: &Curva, r: &[Curva]| -> Result<_, ErroNaSecao> {
            let m: LadoMontado =
                montar_lado(self.lado(lado), b2, cota_fundo, faixa, t, r).map_err(no_lado(lado))?;
            for a in &m.avisos {
                avisos.push(match a {
                    AvisoLado::MargemSemContencao => AvisoSecao::MargemSemContencao(lado),
                    AvisoLado::RochaAcimaDoTaludeEmSolo => {
                        AvisoSecao::RochaAcimaDoTaludeEmSolo(lado)
                    }
                    AvisoLado::FimDaCoberturaDaRocha => AvisoSecao::FimDaCoberturaDaRocha(lado),
                });
            }
            let e = match self.revestimento().filter(|r| r.ligado()) {
                Some(r) => linha_de_escavacao(
                    &m.face,
                    Espessuras {
                        fundo: r.e_fundo(),
                        taludes: r.e_taludes(),
                        altura: r.altura,
                    },
                    t,
                    faixa,
                    m.regime == Regime::Aterro,
                )
                .map_err(no_lado(lado))?,
                None => m.face.clone(),
            };
            Ok((m, e))
        };
        let (me, ee) = montar(Lado::Esquerdo, &t_e, &rochas_e)?;
        let (md, ed) = montar(Lado::Direito, t_d, &rochas_d)?;
        // os cantos do fundo de E não podem se cruzar no eixo
        let (Some(ce), Some(cd)) = (ee.first(), ed.first()) else {
            return Err(da_secao(ErroCivil::RevestimentoNaoCabe));
        };
        if ce.x + cd.x < -tol::COMPRIMENTO {
            return Err(da_secao(ErroCivil::RevestimentoNaoCabe));
        }
        let face = juntar(&me.face, &md.face);
        // E de cada lado começa no eixo, na cota do seu primeiro ponto (em corte,
        // (0; zf − ef)): com um lado em aterro cuja faixa passa abaixo da paralela do fundo
        // no eixo, a junção é vertical no eixo, não uma reta inclinada (revisão 4, G)
        let escavacao = juntar(&desde_o_eixo(&ee), &desde_o_eixo(&ed));
        let com_eixo_e = [vec![Ponto2::novo(0.0, ce.y)], ee.clone()].concat();
        let com_eixo_d = [vec![Ponto2::novo(0.0, cd.y)], ed.clone()].concat();
        let superficie = [
            envoltoria_inferior(&com_eixo_e, &t_e),
            envoltoria_inferior(&com_eixo_d, t_d),
        ];
        let cunha = [
            cunha(&com_eixo_e, &superficie[0], &t_e)?,
            cunha(&com_eixo_d, &superficie[1], t_d)?,
        ];
        let cunha_rocha = [
            cunha_rocha(&com_eixo_e, &superficie[0], &t_e, &rochas_e)?,
            cunha_rocha(&com_eixo_d, &superficie[1], t_d, &rochas_d)?,
        ];
        // a parte em solo (total − rocha) não pode ser negativa além da tolerância
        for (total, rocha) in cunha.iter().zip(&cunha_rocha) {
            nao_negativa(total - rocha)?;
        }
        let areas = areas(
            &face,
            &escavacao,
            t_d,
            &rochas_d,
            self.revestimento().is_some_and(|r| r.ligado()),
        )?;
        let (Some(f0), Some(f1)) = (face.first(), face.last()) else {
            return Err(da_secao(ErroCivil::AreaInconsistente));
        };
        let terreno = t_d
            .trecho(
                f0.x.min(escavacao_min(&escavacao)),
                f1.x.max(escavacao_max(&escavacao)),
            )
            .unwrap_or_else(|| t_d.pontos().to_vec());
        Ok(SecaoCalculada {
            face,
            escavacao,
            terreno,
            rocha: rochas_d.iter().map(|r| r.pontos().to_vec()).collect(),
            regimes: [me.regime, md.regime],
            superficie,
            cunha,
            cunha_rocha,
            areas,
            avisos,
        })
    }
}

/// Cunha de um lado: corte sob a envoltória inferior (a linha da TIN) menos corte sob E
/// (com o ponto do eixo), os dois recortados pelo terreno. É o que a TIN conta a mais que
/// a seção, mesmo com T inclinado ou com vértice entre o pé e o fim da envoltória.
fn cunha(e: &[Ponto2], env: &[Ponto2], t: &Curva) -> Result<f64, ErroNaSecao> {
    nao_negativa(corte_sob(env, t)? - corte_sob(e, t)?)
}

/// Parte em rocha da cunha de um lado: o mesmo cálculo de [`cunha`], com cada trecho de
/// rocha (já limitado ao terreno) no lugar do terreno como curva de recorte. O laço continua
/// fechado pelo terreno (como em [`areas`]): a região entre a linha e T, recortada abaixo de
/// R = mín(rocha, T), é a região entre a linha e R.
fn cunha_rocha(
    e: &[Ponto2],
    env: &[Ponto2],
    t: &Curva,
    rochas: &[Curva],
) -> Result<f64, ErroNaSecao> {
    let mut total = 0.0;
    for r in rochas {
        total += corte_sob_curva(env, t, r)? - corte_sob_curva(e, t, r)?;
    }
    nao_negativa(total)
}

/// Área onde o terreno fica acima da linha `l` (de x = l₀ até o fim), pelo laço da linha
/// com o terreno de volta.
fn corte_sob(l: &[Ponto2], t: &Curva) -> Result<f64, ErroNaSecao> {
    corte_sob_curva(l, t, t)
}

/// Área do laço da linha `l` com o terreno `t` de volta, recortada abaixo da curva `c`
/// (`c = t`: corte sob `l`; `c` = rocha limitada a T: corte em rocha sob `l`).
fn corte_sob_curva(l: &[Ponto2], t: &Curva, c: &Curva) -> Result<f64, ErroNaSecao> {
    let (Some(l0), Some(l1)) = (l.first(), l.last()) else {
        return Ok(0.0);
    };
    let mut laco = l.to_vec();
    laco.extend(t.trecho(l1.x, l0.x).ok_or_else(|| {
        da_secao(ErroCivil::ForaDoDominio(
            civil_base::ForaDoDominio::PontoForaDaSuperficie,
        ))
    })?);
    Ok(area_relativa_a_curva(&laco, c, true))
}

fn escavacao_min(e: &[Ponto2]) -> f64 {
    e.iter().map(|p| p.x).fold(f64::INFINITY, f64::min)
}

fn escavacao_max(e: &[Ponto2]) -> f64 {
    e.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max)
}

/// Áreas por polígono: laço L = E (da esquerda para a direita) e o terreno de volta. O
/// número de voltas de L é +1 onde o terreno está acima de E e −1 onde E está acima do
/// terreno; cada área é a integral dele recortada abaixo ou acima de uma curva.
fn areas(
    face: &[Ponto2],
    e: &[Ponto2],
    t: &Curva,
    rochas: &[Curva],
    revestido: bool,
) -> Result<AreasSecao, ErroNaSecao> {
    let fora = || {
        da_secao(ErroCivil::ForaDoDominio(
            civil_base::ForaDoDominio::PontoForaDaSuperficie,
        ))
    };
    let (Some(e0), Some(e1)) = (e.first().copied(), e.last().copied()) else {
        return Err(fora());
    };
    let mut laco = e.to_vec();
    laco.extend(t.trecho(e1.x, e0.x).ok_or_else(fora)?);
    let corte_total = nao_negativa(area_relativa_a_curva(&laco, t, true))?;
    let aterro = nao_negativa(-area_relativa_a_curva(&laco, t, false))?;
    let mut corte_rocha = 0.0;
    for r in rochas {
        corte_rocha += area_relativa_a_curva(&laco, r, true);
    }
    let corte_rocha = nao_negativa(corte_rocha)?;
    let corte_solo = nao_negativa(corte_total - corte_rocha)?;
    let revestimento = if revestido {
        let (Some(f0), Some(f1)) = (face.first().copied(), face.last().copied()) else {
            return Err(fora());
        };
        let mut l = e.to_vec();
        l.extend(t.trecho(e1.x, f1.x).ok_or_else(fora)?);
        l.extend(face.iter().rev().copied());
        l.extend(t.trecho(f0.x, e0.x).ok_or_else(fora)?);
        nao_negativa(area_orientada(&l))?
    } else {
        0.0
    };
    Ok(AreasSecao {
        corte_total,
        corte_rocha,
        corte_solo,
        aterro,
        revestimento,
    })
}

impl SecaoTipo for SecaoTipoCanal {
    type Saida = SecaoCalculada;

    fn aplicar(
        &self,
        terreno: &PerfilTransversal,
        cota_fundo: f64,
    ) -> Result<SecaoCalculada, ErroCivil> {
        self.montar(terreno, cota_fundo).map_err(|e| e.erro)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn area_negativa_alem_da_tolerancia_e_inconsistente() {
        assert_eq!(
            nao_negativa(-1e-3).unwrap_err().erro,
            ErroCivil::AreaInconsistente
        );
        assert_eq!(
            nao_negativa(f64::NAN).unwrap_err().erro,
            ErroCivil::AreaInconsistente
        );
        // dentro da tolerância de área: arredonda para zero
        assert!(nao_negativa(-0.5 * tol::AREA).unwrap().abs() <= 0.0);
        assert!((nao_negativa(2.0).unwrap() - 2.0).abs() <= 0.0);
    }
}

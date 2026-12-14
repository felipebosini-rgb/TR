//! Cava por contorno: múltiplos patamares, taludes em solo/rocha com bermas, leques nos
//! cantos convexos e envoltória inferior em TIN conforme.

use std::fmt;

use civil_base::{Degeneracao, ErroCivil, ForaDoDominio, Grandeza, Invalida, Ponto2, Ponto3, tol};
use civil_superficie::{AvisosEnvoltoria, Superficie, Tin, envoltoria_inferior};

use crate::corredor::{afastar_degraus, ligar};
use crate::geometria::{Curva, area_orientada, minimo, segmentos_se_tocam};
use crate::montagem::{AvisoLado, Regime, montar_lado};
use crate::parametros::{Lado, ParametrosLado};

/// Passo padrão entre raios ao longo das arestas do contorno, em metros.
pub const PASSO_PADRAO: f64 = 2.0;

/// Flecha máxima padrão para discretização dos leques nos cantos convexos, em metros.
pub const FLECHA_PADRAO: f64 = 0.05;

/// Número máximo de patamares aceitos em uma cava.
const MAX_PATAMARES: usize = 32;

/// Número mínimo de vértices de um contorno válido (após deduplicação).
const MIN_VERTICES: usize = 3;

/// Número máximo de vértices de um contorno válido (após deduplicação).
const MAX_VERTICES: usize = 2_000;

/// Número máximo de segmentos por leque em canto convexo.
const MAX_PASSOS_LEQUE: usize = 90;

/// Um patamar fechado da cava em planta.
#[derive(Debug, Clone)]
pub struct Patamar {
    /// Nome identificador do patamar.
    pub nome: String,
    /// Vértices do contorno fechado em planta (coordenada local da origem do terreno).
    pub contorno: Vec<Ponto2>,
    /// Cota de projeto do patamar, em metros.
    pub cota: f64,
    /// Espessura de regularização do fundo, em metros (`>= 0.0`). A cota escavada é
    /// `cota - regularizacao`.
    pub regularizacao: f64,
}

impl Patamar {
    /// Cria um patamar sem regularização.
    pub fn novo(nome: impl Into<String>, contorno: Vec<Ponto2>, cota: f64) -> Self {
        Self {
            nome: nome.into(),
            contorno,
            cota,
            regularizacao: 0.0,
        }
    }

    /// Define a regularização do fundo do patamar, em metros.
    pub fn com_regularizacao(mut self, regularizacao: f64) -> Self {
        self.regularizacao = regularizacao;
        self
    }
}

/// Parâmetros de talude e discretização para o cálculo da cava.
#[derive(Debug, Clone, Copy)]
pub struct ParametrosCava {
    /// Parâmetros de corte em solo/rocha, bermas e aterro aplicados ao contorno.
    pub talude: ParametrosLado,
    /// Passo máximo entre raios nas arestas retas do contorno, em metros.
    pub passo: f64,
    /// Flecha máxima dos arcos em leque nos cantos convexos, em metros.
    pub flecha: f64,
    /// Faixa de busca ao longo de cada raio normal, em metros.
    pub faixa_busca: f64,
}

impl ParametrosCava {
    /// Cria os parâmetros da cava com [`PASSO_PADRAO`], [`FLECHA_PADRAO`] e `faixa_busca = 200.0`.
    pub fn com_talude(talude: ParametrosLado) -> Self {
        Self {
            talude,
            passo: PASSO_PADRAO,
            flecha: FLECHA_PADRAO,
            faixa_busca: 200.0,
        }
    }

    fn validar(&self) -> Result<(), ErroCivil> {
        if !self.passo.is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento,
            )));
        }
        if self.passo <= tol::COMPRIMENTO {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
                Grandeza::Comprimento,
            )));
        }
        if !self.flecha.is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento,
            )));
        }
        if self.flecha <= tol::COMPRIMENTO {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
                Grandeza::Comprimento,
            )));
        }
        if !self.faixa_busca.is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento,
            )));
        }
        if self.faixa_busca <= tol::COMPRIMENTO {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
                Grandeza::Comprimento,
            )));
        }
        self.talude.validar(self.faixa_busca)
    }
}

/// Erro no cálculo da cava, com o patamar e o vértice ou raio onde ocorreu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErroNaCava {
    /// Índice do patamar (0-baseado), ou `None` se o erro for global (lista vazia/parâmetros).
    pub patamar: Option<usize>,
    /// Índice do vértice ou raio (0-baseado), quando aplicável.
    pub vertice: Option<usize>,
    /// O erro civil.
    pub erro: ErroCivil,
}

impl fmt::Display for ErroNaCava {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.erro)?;
        if let Some(p) = self.patamar {
            write!(f, " no patamar {}", p + 1)?;
        }
        if let Some(v) = self.vertice {
            write!(f, " (vértice {})", v + 1)?;
        }
        Ok(())
    }
}

impl std::error::Error for ErroNaCava {}

/// Aviso emitido durante o cálculo da cava (não impede o resultado).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AvisoCava {
    /// A cota de fundo do patamar ficou acima do terreno em alguns pontos de partida (`zf > terreno(q) + tol::COMPRIMENTO`);
    /// o talude não foi montado nesses raios. Sai no máximo um aviso por patamar.
    PatamarAcimaDoTerreno {
        /// Índice do patamar.
        patamar: usize,
        /// Quantos raios do patamar deram este aviso.
        raios: usize,
    },
    /// No regime de solo, a rocha aparece acima da face do talude. Sai no máximo um aviso por patamar.
    RochaAcimaDoTaludeEmSolo {
        /// Índice do patamar.
        patamar: usize,
        /// Quantos raios do patamar deram este aviso.
        raios: usize,
    },
    /// A superfície Rocha acabou durante o regime de rocha. Sai no máximo um aviso por patamar.
    FimDaCoberturaDaRocha {
        /// Índice do patamar.
        patamar: usize,
        /// Quantos raios do patamar deram este aviso.
        raios: usize,
    },
    /// A envoltória inferior deixou junções em T sem resolução.
    JuncoesRestantes {
        /// Quantidade de junções em T restantes.
        quantidade: usize,
    },
}

impl fmt::Display for AvisoCava {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PatamarAcimaDoTerreno { patamar, raios } => write!(
                f,
                "patamar {} acima do terreno em {raios} raio(s): talude não montado",
                patamar + 1
            ),
            Self::RochaAcimaDoTaludeEmSolo { patamar, raios } => write!(
                f,
                "rocha acima do talude em solo no patamar {} em {raios} raio(s)",
                patamar + 1
            ),
            Self::FimDaCoberturaDaRocha { patamar, raios } => write!(
                f,
                "fim da cobertura da rocha no patamar {} em {raios} raio(s)",
                patamar + 1
            ),
            Self::JuncoesRestantes { quantidade } => write!(
                f,
                "{quantidade} junção(ões) em T restante(s) na envoltória da cava"
            ),
        }
    }
}

/// Um raio calculado a partir da borda de um patamar.
#[derive(Debug, Clone)]
pub struct RaioDaCava {
    /// Índice do patamar de origem.
    pub patamar: usize,
    /// Ponto de partida sobre o contorno do patamar (coordenada local).
    pub origem: Ponto2,
    /// Direção unitária para fora do contorno `(dx, dy)`.
    pub direcao: (f64, f64),
    /// Indica se o raio pertence a um leque de canto convexo.
    pub em_leque: bool,
    /// Regime inicial do talude (`None` quando o patamar está acima do terreno no ponto).
    pub regime: Option<Regime>,
    /// Linha 3D montada ao longo do raio, após `afastar_degraus` (vazia se acima do terreno).
    pub linha: Vec<Ponto3>,
}

/// Resumo da regularização aplicada a um patamar.
#[derive(Debug, Clone)]
pub struct RegularizacaoDoPatamar {
    /// Índice do patamar.
    pub patamar: usize,
    /// Nome do patamar.
    pub nome: String,
    /// Cota de projeto do patamar, em m.
    pub cota_projeto: f64,
    /// Espessura de regularização descontada, em m.
    pub regularizacao: f64,
    /// Cota efetiva do fundo escavado (`cota_projeto - regularizacao`), em m.
    pub cota_fundo: f64,
    /// Área em planta do fundo do patamar, em m².
    pub area_fundo: f64,
}

/// Resultado completo do cálculo da cava por contorno.
#[derive(Debug, Clone)]
pub struct CavaCalculada {
    escavacao: Tin,
    avisos: Vec<AvisoCava>,
    avisos_envoltoria: AvisosEnvoltoria,
    raios: Vec<RaioDaCava>,
    regularizacoes: Vec<RegularizacaoDoPatamar>,
}

impl CavaCalculada {
    /// Superfície TIN final da escavação (envoltória inferior de todos os patamares e taludes).
    pub fn escavacao(&self) -> &Tin {
        &self.escavacao
    }

    /// Avisos emitidos durante a montagem dos raios e conformação da malha.
    pub fn avisos(&self) -> &[AvisoCava] {
        &self.avisos
    }

    /// Avisos da envoltória inferior final.
    pub fn avisos_envoltoria(&self) -> AvisosEnvoltoria {
        self.avisos_envoltoria
    }

    /// Raios montados ao longo dos contornos e leques.
    pub fn raios(&self) -> &[RaioDaCava] {
        &self.raios
    }

    /// Regularização e cota efetiva de cada patamar.
    pub fn regularizacoes(&self) -> &[RegularizacaoDoPatamar] {
        &self.regularizacoes
    }
}

fn erro_global(erro: ErroCivil) -> ErroNaCava {
    ErroNaCava {
        patamar: None,
        vertice: None,
        erro,
    }
}

fn erro_patamar(patamar: usize, vertice: Option<usize>, erro: ErroCivil) -> ErroNaCava {
    ErroNaCava {
        patamar: Some(patamar),
        vertice,
        erro,
    }
}

/// Calcula a superfície de escavação da cava a partir dos `patamares`, `terreno`, `rocha`
/// opcional e `parametros`.
pub fn calcular_cava(
    patamares: &[Patamar],
    terreno: &Tin,
    rocha: Option<&Tin>,
    parametros: &ParametrosCava,
) -> Result<CavaCalculada, ErroNaCava> {
    if patamares.is_empty() {
        return Err(erro_global(ErroCivil::EntradaInvalida(
            Invalida::ElementosInsuficientes,
        )));
    }
    if patamares.len() > MAX_PATAMARES {
        return Err(erro_global(ErroCivil::EntradaInvalida(
            Invalida::ForaDaFaixa(Grandeza::Comprimento),
        )));
    }
    parametros.validar().map_err(erro_global)?;

    let origem = terreno.origem();
    let mut todos_triangulos: Vec<[Ponto3; 3]> = Vec::new();
    let mut todos_raios: Vec<RaioDaCava> = Vec::new();
    let mut avisos: Vec<AvisoCava> = Vec::new();
    let mut regularizacoes: Vec<RegularizacaoDoPatamar> = Vec::with_capacity(patamares.len());

    for (idx_p, pat) in patamares.iter().enumerate() {
        if !pat.cota.is_finite() || !pat.regularizacao.is_finite() {
            return Err(erro_patamar(
                idx_p,
                None,
                ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento)),
            ));
        }
        if pat.regularizacao < 0.0 {
            return Err(erro_patamar(
                idx_p,
                None,
                ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento)),
            ));
        }
        let contorno = validar_e_orientar_contorno(idx_p, &pat.contorno)?;
        let area_fundo = area_orientada(&contorno);
        let zf = pat.cota - pat.regularizacao;
        if !zf.is_finite() {
            return Err(erro_patamar(
                idx_p,
                None,
                ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento)),
            ));
        }
        regularizacoes.push(RegularizacaoDoPatamar {
            patamar: idx_p,
            nome: pat.nome.clone(),
            cota_projeto: pat.cota,
            regularizacao: pat.regularizacao,
            cota_fundo: zf,
            area_fundo,
        });

        let tris_fundo =
            triangular_contorno(&contorno).map_err(|e| erro_patamar(idx_p, None, e))?;
        for [a, b, c] in tris_fundo {
            todos_triangulos.push([
                Ponto3::novo(a.x, a.y, zf),
                Ponto3::novo(b.x, b.y, zf),
                Ponto3::novo(c.x, c.y, zf),
            ]);
        }

        let n = contorno.len();
        let mut arestas_normais: Vec<(f64, f64)> = Vec::with_capacity(n);
        let mut arestas_comp: Vec<f64> = Vec::with_capacity(n);
        for i in 0..n {
            let (Some(&a), Some(&b)) = (contorno.get(i), contorno.get((i + 1) % n)) else {
                continue;
            };
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let comp = a.distancia(b);
            if comp <= tol::COMPRIMENTO {
                return Err(erro_patamar(
                    idx_p,
                    Some(i),
                    ErroCivil::Degenerada(Degeneracao::SegmentoNulo),
                ));
            }
            arestas_normais.push((dy / comp, -dx / comp));
            arestas_comp.push(comp);
        }

        // Para cada aresta i, gera raios de borda (início e fim) e intermediários a cada `passo`.
        struct ArestaRaios {
            raios: Vec<MontagemRaio>,
        }
        let mut por_aresta: Vec<ArestaRaios> = Vec::with_capacity(n);
        for i in 0..n {
            let (Some(&a), Some(&b), Some(&dir), Some(&comp)) = (
                contorno.get(i),
                contorno.get((i + 1) % n),
                arestas_normais.get(i),
                arestas_comp.get(i),
            ) else {
                continue;
            };
            let passos = ((comp / parametros.passo) - tol::ANGULO).ceil().max(1.0) as usize;
            let mut raios_aresta = Vec::with_capacity(passos + 1);
            for s in 0..=passos {
                let f = s as f64 / passos as f64;
                let q = Ponto2::novo(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f);
                let mont = montar_raio(
                    idx_p,
                    Some(i),
                    q,
                    dir,
                    zf,
                    terreno,
                    rocha,
                    parametros,
                    &mut avisos,
                )?;
                todos_raios.push(RaioDaCava {
                    patamar: idx_p,
                    origem: q,
                    direcao: dir,
                    em_leque: false,
                    regime: mont.regime,
                    linha: mont.linha.clone(),
                });
                raios_aresta.push(mont);
            }
            for par in raios_aresta.windows(2) {
                if let [r0, r1] = par
                    && !r0.linha.is_empty()
                    && !r1.linha.is_empty()
                {
                    todos_triangulos.extend(ligar(&r0.linha, &r1.linha, Lado::Direito));
                }
            }
            por_aresta.push(ArestaRaios {
                raios: raios_aresta,
            });
        }

        // Cantos: entre o último raio da aresta i e o primeiro raio da aresta (i + 1) % n.
        for i in 0..n {
            let j = (i + 1) % n;
            let (Some(ar_ant), Some(ar_prox), Some(&n_ant), Some(&n_prox), Some(&vertice)) = (
                por_aresta.get(i),
                por_aresta.get(j),
                arestas_normais.get(i),
                arestas_normais.get(j),
                contorno.get(j),
            ) else {
                continue;
            };
            let (Some(r_ant), Some(r_prox)) = (ar_ant.raios.last(), ar_prox.raios.first()) else {
                continue;
            };
            if r_ant.linha.is_empty() || r_prox.linha.is_empty() {
                continue;
            }
            let cross = n_ant.0 * n_prox.1 - n_ant.1 * n_prox.0;
            let dot = n_ant.0 * n_prox.0 + n_ant.1 * n_prox.1;
            let giro = cross.atan2(dot);

            if giro > tol::ANGULO {
                let alcance = r_ant.alcance.max(r_prox.alcance);
                let k = if alcance > tol::COMPRIMENTO && parametros.flecha < alcance {
                    let cos_arg = (1.0 - parametros.flecha / alcance).clamp(-1.0, 1.0);
                    let passo_ang = 2.0 * cos_arg.acos();
                    if passo_ang > tol::ANGULO {
                        ((giro / passo_ang) - tol::ANGULO)
                            .ceil()
                            .clamp(1.0, MAX_PASSOS_LEQUE as f64) as usize
                    } else {
                        1
                    }
                } else {
                    1
                };
                let mut anterior = r_ant.linha.clone();
                for step in 1..k {
                    let theta = giro * (step as f64 / k as f64);
                    let (s, c) = theta.sin_cos();
                    let dir = (n_ant.0 * c - n_ant.1 * s, n_ant.0 * s + n_ant.1 * c);
                    let mont = montar_raio(
                        idx_p,
                        Some(j),
                        vertice,
                        dir,
                        zf,
                        terreno,
                        rocha,
                        parametros,
                        &mut avisos,
                    )?;
                    todos_raios.push(RaioDaCava {
                        patamar: idx_p,
                        origem: vertice,
                        direcao: dir,
                        em_leque: true,
                        regime: mont.regime,
                        linha: mont.linha.clone(),
                    });
                    if !mont.linha.is_empty() {
                        todos_triangulos.extend(ligar(&anterior, &mont.linha, Lado::Direito));
                        anterior = mont.linha;
                    }
                }
                todos_triangulos.extend(ligar(&anterior, &r_prox.linha, Lado::Direito));
            }
        }
    }

    let globais: Vec<[Ponto3; 3]> = todos_triangulos
        .iter()
        .map(|&[a, b, c]| {
            [
                origem.para_global(a),
                origem.para_global(b),
                origem.para_global(c),
            ]
        })
        .collect();
    let (escavacao, avisos_envoltoria) =
        envoltoria_inferior(origem, &globais).map_err(erro_global)?;
    if avisos_envoltoria.juncoes_restantes > 0 {
        avisos.push(AvisoCava::JuncoesRestantes {
            quantidade: avisos_envoltoria.juncoes_restantes,
        });
    }

    Ok(CavaCalculada {
        escavacao,
        avisos,
        avisos_envoltoria,
        raios: todos_raios,
        regularizacoes,
    })
}

struct MontagemRaio {
    regime: Option<Regime>,
    linha: Vec<Ponto3>,
    alcance: f64,
}

/// Soma um aviso por patamar: se já há aviso do mesmo tipo para o mesmo patamar, soma os raios;
/// senão acrescenta (na ordem do primeiro raio de cada tipo).
fn registrar_aviso(avisos: &mut Vec<AvisoCava>, novo: AvisoCava) {
    let chave = |a: &AvisoCava| match *a {
        AvisoCava::PatamarAcimaDoTerreno { patamar, .. } => Some((0usize, patamar)),
        AvisoCava::RochaAcimaDoTaludeEmSolo { patamar, .. } => Some((1, patamar)),
        AvisoCava::FimDaCoberturaDaRocha { patamar, .. } => Some((2, patamar)),
        AvisoCava::JuncoesRestantes { .. } => None,
    };
    let Some(k) = chave(&novo) else {
        avisos.push(novo);
        return;
    };
    let existente = avisos.iter_mut().find(|a| chave(a) == Some(k));
    match existente {
        Some(
            AvisoCava::PatamarAcimaDoTerreno { raios, .. }
            | AvisoCava::RochaAcimaDoTaludeEmSolo { raios, .. }
            | AvisoCava::FimDaCoberturaDaRocha { raios, .. },
        ) => *raios += 1,
        _ => avisos.push(novo),
    }
}

#[allow(clippy::too_many_arguments)]
fn montar_raio(
    idx_p: usize,
    vertice: Option<usize>,
    q: Ponto2,
    dir: (f64, f64),
    zf: f64,
    terreno: &Tin,
    rocha: Option<&Tin>,
    parametros: &ParametrosCava,
    avisos: &mut Vec<AvisoCava>,
) -> Result<MontagemRaio, ErroNaCava> {
    let zt = terreno.cota(q).ok_or_else(|| {
        erro_patamar(
            idx_p,
            vertice,
            ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
        )
    })?;
    if zf > zt + tol::COMPRIMENTO {
        registrar_aviso(
            avisos,
            AvisoCava::PatamarAcimaDoTerreno {
                patamar: idx_p,
                raios: 1,
            },
        );
        return Ok(MontagemRaio {
            regime: None,
            linha: Vec::new(),
            alcance: 0.0,
        });
    }

    let faixa = parametros.faixa_busca;
    let fim = Ponto2::novo(q.x + faixa * dir.0, q.y + faixa * dir.1);
    let trechos_t = terreno
        .cortar(q, fim)
        .map_err(|e| erro_patamar(idx_p, vertice, e))?;
    let t_pts = trechos_t
        .into_iter()
        .find(|l| {
            l.first().is_some_and(|p| p.x <= tol::COMPRIMENTO)
                && l.last().is_some_and(|p| p.x > tol::COMPRIMENTO)
        })
        .ok_or_else(|| {
            erro_patamar(
                idx_p,
                vertice,
                ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
            )
        })?;
    let curva_t = Curva::nova(t_pts).ok_or_else(|| {
        erro_patamar(
            idx_p,
            vertice,
            ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
        )
    })?;

    let origem = terreno.origem();
    let curvas_r: Vec<Curva> = match rocha {
        Some(r_tin) => {
            let conv = |p: Ponto2| r_tin.origem().para_local2(origem.para_global2(p));
            let trechos_r = r_tin
                .cortar(conv(q), conv(fim))
                .map_err(|e| erro_patamar(idx_p, vertice, e))?;
            trechos_r
                .into_iter()
                .filter_map(Curva::nova)
                .filter_map(|cr| minimo(&cr, &curva_t))
                .collect()
        }
        None => Vec::new(),
    };

    let montado = montar_lado(&parametros.talude, 0.0, zf, faixa, &curva_t, &curvas_r)
        .map_err(|e| erro_patamar(idx_p, vertice, e))?;
    for av in &montado.avisos {
        match av {
            AvisoLado::RochaAcimaDoTaludeEmSolo => registrar_aviso(
                avisos,
                AvisoCava::RochaAcimaDoTaludeEmSolo {
                    patamar: idx_p,
                    raios: 1,
                },
            ),
            AvisoLado::FimDaCoberturaDaRocha => registrar_aviso(
                avisos,
                AvisoCava::FimDaCoberturaDaRocha {
                    patamar: idx_p,
                    raios: 1,
                },
            ),
            AvisoLado::MargemSemContencao => {}
        }
    }

    let alcance = montado.face.last().map_or(0.0, |p| p.x);
    let linha: Vec<Ponto3> = afastar_degraus(&montado.face)
        .into_iter()
        .map(|p| Ponto3::novo(q.x + p.x * dir.0, q.y + p.x * dir.1, p.y))
        .collect();

    Ok(MontagemRaio {
        regime: Some(montado.regime),
        linha,
        alcance,
    })
}

fn validar_e_orientar_contorno(idx_p: usize, bruto: &[Ponto2]) -> Result<Vec<Ponto2>, ErroNaCava> {
    for (i, p) in bruto.iter().enumerate() {
        if !p.e_finito() {
            return Err(erro_patamar(
                idx_p,
                Some(i),
                ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento)),
            ));
        }
    }

    let mut pts: Vec<Ponto2> = Vec::with_capacity(bruto.len());
    for &p in bruto {
        if pts
            .last()
            .is_none_or(|&q| p.distancia(q) > tol::COMPRIMENTO)
        {
            pts.push(p);
        }
    }
    while pts.len() > 1 {
        if let (Some(&primeiro), Some(&ultimo)) = (pts.first(), pts.last())
            && primeiro.distancia(ultimo) <= tol::COMPRIMENTO
        {
            pts.pop();
            continue;
        }
        break;
    }

    if pts.len() < MIN_VERTICES {
        return Err(erro_patamar(
            idx_p,
            None,
            ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes),
        ));
    }
    if pts.len() > MAX_VERTICES {
        return Err(erro_patamar(
            idx_p,
            None,
            ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento)),
        ));
    }

    let n = pts.len();
    for i in 0..n {
        let (Some(&a0), Some(&a1)) = (pts.get(i), pts.get((i + 1) % n)) else {
            continue;
        };
        for j in (i + 2)..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (Some(&b0), Some(&b1)) = (pts.get(j), pts.get((j + 1) % n)) else {
                continue;
            };
            if segmentos_se_tocam(a0, a1, b0, b1) {
                return Err(erro_patamar(
                    idx_p,
                    Some(i),
                    ErroCivil::EntradaInvalida(Invalida::ContornoSeCruza),
                ));
            }
        }
    }

    let area = area_orientada(&pts);
    if area.abs() <= tol::AREA {
        return Err(erro_patamar(
            idx_p,
            None,
            ErroCivil::Degenerada(Degeneracao::Colineares),
        ));
    }
    if area < 0.0 {
        pts.reverse();
    }
    Ok(pts)
}

/// Triangula um polígono simples anti-horário por corte de orelha.
fn triangular_contorno(contorno: &[Ponto2]) -> Result<Vec<[Ponto2; 3]>, ErroCivil> {
    let mut indices: Vec<usize> = (0..contorno.len()).collect();
    let mut tris = Vec::with_capacity(contorno.len().saturating_sub(2));

    while indices.len() > 3 {
        let m = indices.len();
        let mut cortou = false;
        for i in 0..m {
            let (Some(&ip), Some(&ic), Some(&inext)) = (
                indices.get((i + m - 1) % m),
                indices.get(i),
                indices.get((i + 1) % m),
            ) else {
                continue;
            };
            let (Some(&a), Some(&b), Some(&c)) =
                (contorno.get(ip), contorno.get(ic), contorno.get(inext))
            else {
                continue;
            };
            let dobro = (b - a).vetorial(c - a);
            if dobro <= 0.0 {
                continue;
            }
            let tem_ponto_dentro = indices.iter().any(|&k| {
                if k == ip || k == ic || k == inext {
                    return false;
                }
                let Some(&p) = contorno.get(k) else {
                    return false;
                };
                let e0 = (b - a).vetorial(p - a);
                let e1 = (c - b).vetorial(p - b);
                let e2 = (a - c).vetorial(p - c);
                e0 >= -tol::SOLDA_PLANTA && e1 >= -tol::SOLDA_PLANTA && e2 >= -tol::SOLDA_PLANTA
            });
            if !tem_ponto_dentro {
                if dobro * 0.5 > tol::AREA {
                    tris.push([a, b, c]);
                }
                indices.remove(i);
                cortou = true;
                break;
            }
        }
        if !cortou {
            return Err(ErroCivil::Degenerada(Degeneracao::Colineares));
        }
    }

    if let [ip, ic, inext] = indices.as_slice()
        && let (Some(&a), Some(&b), Some(&c)) =
            (contorno.get(*ip), contorno.get(*ic), contorno.get(*inext))
        && (b - a).vetorial(c - a) * 0.5 > tol::AREA
    {
        tris.push([a, b, c]);
    }
    if tris.is_empty() {
        return Err(ErroCivil::Degenerada(Degeneracao::Colineares));
    }
    Ok(tris)
}

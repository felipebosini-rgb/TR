//! Cava por contorno: múltiplos patamares, taludes em solo/rocha com bermas, leques nos
//! cantos convexos e envoltória inferior em TIN conforme.

use std::fmt;

use civil_base::{
    Degeneracao, ErroCivil, ForaDoDominio, Grandeza, Invalida, Material, Ponto2, Ponto3, tol,
};
use civil_superficie::{AvisosEnvoltoria, Superficie, Tin, envoltoria_inferior};

use crate::corredor::{afastar_degraus, ligar};
use crate::geometria::{Curva, area_orientada, minimo, segmentos_se_tocam};
use crate::montagem::{AvisoLado, Regime, montar_lado};
use crate::parametros::{Lado, ParametrosLado};

/// Passo padrão entre raios ao longo das arestas do contorno, em metros.
pub const PASSO_PADRAO: f64 = 2.0;

/// Flecha máxima padrão para discretização dos arcos do contorno (cordas), em metros. Não vale no leque.
pub const FLECHA_PADRAO: f64 = 0.05;

/// Ângulo máximo padrão entre raios vizinhos do leque nos cantos convexos, em graus (como o cone do
/// grading do Civil 3D).
pub const ANGULO_LEQUE_PADRAO: f64 = 3.0;

/// Maior ângulo, em graus, aceito para o raio vizinho do leque (validação de [`ParametrosCava`]).
pub const ANGULO_LEQUE_MAXIMO: f64 = 45.0;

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
    /// Flecha máxima das cordas que substituem os arcos do contorno, em metros (não vale no leque: ver
    /// `angulo_leque`).
    pub flecha: f64,
    /// Ângulo máximo entre raios vizinhos do leque nos cantos convexos, em graus. O leque tem no máximo
    /// 90 passos por canto: abaixo de giro/90 o ângulo pedido não é atendido (num canto de 90°, 0,5° dá o
    /// mesmo que 1°).
    pub angulo_leque: f64,
    /// Faixa de busca ao longo de cada raio normal, em metros.
    pub faixa_busca: f64,
}

impl ParametrosCava {
    /// Cria os parâmetros da cava com [`PASSO_PADRAO`], [`FLECHA_PADRAO`], [`ANGULO_LEQUE_PADRAO`] e
    /// `faixa_busca = 200.0`.
    pub fn com_talude(talude: ParametrosLado) -> Self {
        Self {
            talude,
            passo: PASSO_PADRAO,
            flecha: FLECHA_PADRAO,
            angulo_leque: ANGULO_LEQUE_PADRAO,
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
        if !self.angulo_leque.is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Angulo,
            )));
        }
        if self.angulo_leque <= 0.0 {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
                Grandeza::Angulo,
            )));
        }
        if self.angulo_leque > ANGULO_LEQUE_MAXIMO {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Angulo,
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

/// Topo (crista) ou base (pé) de um lance de talude.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoLinhaDeLance {
    /// Crista: vértice em que o talude fica mais plano logo depois (topo do lance).
    Crista,
    /// Pé: vértice em que o talude fica mais íngreme logo depois (base do lance).
    Pe,
}

/// Linha de crista ou de pé de um lance de talude, já recortada pela envoltória.
///
/// Um rótulo é `(patamar, tipo, material, ordinal)`: `ordinal` conta do fundo para fora, por
/// tipo e material. Uma linha pode ter mais de um pedaço no mesmo rótulo só quando o recorte
/// a partiu. Ordem dos pedaços de um rótulo: a de criação das corridas, que segue o contorno (a
/// corrida que começa no fim do contorno e absorve a do começo fica na posição dela); dentro de
/// cada corrida, do começo para o fim. Um pedaço juntado no canto côncavo fica na posição da
/// corrida que chega a ele.
#[derive(Debug, Clone)]
pub struct LinhaDeLance {
    /// Índice do patamar (0-baseado).
    pub patamar: usize,
    /// Crista ou pé.
    pub tipo: TipoLinhaDeLance,
    /// Material do lance (`Rocha` ou `Solo`), pela inclinação do trecho do rótulo.
    pub material: Material,
    /// Ordem do lance no raio, 1, 2, 3…, do fundo para fora, por tipo e material.
    pub ordinal: usize,
    /// `true` quando o pedaço é um anel inteiro (o último ponto é o primeiro).
    pub fechada: bool,
    /// Pontos em coordenada local da origem do terreno (vértices originais e as pontas do recorte).
    pub pontos: Vec<Ponto3>,
}

/// Resultado completo do cálculo da cava por contorno.
#[derive(Debug, Clone)]
pub struct CavaCalculada {
    escavacao: Tin,
    avisos: Vec<AvisoCava>,
    avisos_envoltoria: AvisosEnvoltoria,
    raios: Vec<RaioDaCava>,
    regularizacoes: Vec<RegularizacaoDoPatamar>,
    linhas_de_lance: Vec<LinhaDeLance>,
}

impl CavaCalculada {
    /// Linhas de crista e de pé de cada lance de talude, na ordem: patamar, crista antes de
    /// pé, rocha antes de solo, ordinal e, dentro do rótulo, a ordem dos pedaços descrita em
    /// [`LinhaDeLance`].
    pub fn linhas_de_lance(&self) -> &[LinhaDeLance] {
        &self.linhas_de_lance
    }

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
    let mut corridas_lances: Vec<CorridaDeLance> = Vec::new();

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
            /// Raios regulares da aresta com os extras entre eles (regra 3).
            seq: Vec<Option<Vec<Ponto3>>>,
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
            let mut regulares: Vec<(f64, Vec<Ponto3>)> = Vec::with_capacity(passos + 1);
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
                regulares.push((f, mont.linha.clone()));
                raios_aresta.push(mont);
            }
            // Raios extras da aresta: a mesma conta do raio regular, em `t` = fração da aresta.
            let mut mk_aresta = |t: f64| -> Option<Vec<Ponto3>> {
                let q = Ponto2::novo(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                let mut rascunho: Vec<AvisoCava> = Vec::new();
                montar_raio(
                    idx_p,
                    Some(i),
                    q,
                    dir,
                    zf,
                    terreno,
                    rocha,
                    parametros,
                    &mut rascunho,
                )
                .ok()
                .map(|m| m.linha)
                .filter(|l| !l.is_empty())
            };
            let seq = monta_sequencia(&regulares, &mut mk_aresta, comp, &parametros.talude);
            todos_triangulos.extend(liga_sequencia(&seq, &parametros.talude, false));
            por_aresta.push(ArestaRaios {
                raios: raios_aresta,
                seq,
            });
        }

        // Sequência de linhas por canto, na ordem do contorno (`None` = quebra de ligação).
        let mut cantos_seq: Vec<Vec<Option<Vec<Ponto3>>>> = vec![Vec::new(); n];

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
            let cross = n_ant.0 * n_prox.1 - n_ant.1 * n_prox.0;
            let dot = n_ant.0 * n_prox.0 + n_ant.1 * n_prox.1;
            let giro = cross.atan2(dot);

            let Some(seq_canto) = cantos_seq.get_mut(i) else {
                continue;
            };
            if giro < -tol::ANGULO {
                // Canto côncavo: o último raio da aresta i não liga ao primeiro da aresta i + 1.
                seq_canto.push(None);
                continue;
            }
            if r_ant.linha.is_empty() || r_prox.linha.is_empty() {
                continue;
            }

            if giro > tol::ANGULO {
                let canto = CantoConvexo {
                    giro,
                    alcance: r_ant.alcance.max(r_prox.alcance),
                    linha_ant: &r_ant.linha,
                    linha_prox: &r_prox.linha,
                };
                let LequeCalculado { regulares, seq } = sequencia_do_leque(
                    &canto,
                    parametros,
                    &mut |theta: f64| {
                        // D21: os avisos ficam na montagem; só os dos regulares finais são registrados.
                        let mut rascunho: Vec<AvisoCava> = Vec::new();
                        let mut mont = montar_raio(
                            idx_p,
                            Some(j),
                            vertice,
                            dir_do_leque(n_ant, theta),
                            zf,
                            terreno,
                            rocha,
                            parametros,
                            &mut rascunho,
                        )?;
                        mont.avisos = rascunho;
                        Ok(mont)
                    },
                    &mut |theta: f64| {
                        let mut rascunho: Vec<AvisoCava> = Vec::new();
                        montar_raio(
                            idx_p,
                            Some(j),
                            vertice,
                            dir_do_leque(n_ant, theta),
                            zf,
                            terreno,
                            rocha,
                            parametros,
                            &mut rascunho,
                        )
                        .ok()
                        .map(|m| m.linha)
                        .filter(|l| !l.is_empty())
                    },
                )?;
                for mont in regulares {
                    for aviso in mont.avisos {
                        registrar_aviso(&mut avisos, aviso);
                    }
                    todos_raios.push(RaioDaCava {
                        patamar: idx_p,
                        origem: vertice,
                        direcao: mont.direcao,
                        em_leque: true,
                        regime: mont.regime,
                        linha: mont.linha,
                    });
                }
                todos_triangulos.extend(liga_sequencia(&seq, &parametros.talude, true));
                // Só os raios entre os dois regulares do canto vão para a sequência das cristas e pés.
                let fim = seq.len().saturating_sub(1);
                seq_canto.extend(seq.get(1..fim).unwrap_or_default().iter().cloned());
            }
        }

        // Ordem do contorno: aresta 0, canto 0→1, aresta 1, …; base da ligação das cristas e pés.
        let mut seq_patamar: Vec<Option<Vec<Ponto3>>> = Vec::new();
        for (i, ar) in por_aresta.iter().enumerate() {
            seq_patamar.extend(ar.seq.iter().cloned());
            if let Some(seq_canto) = cantos_seq.get(i) {
                seq_patamar.extend(seq_canto.iter().cloned());
            }
        }
        corridas_lances.extend(ligar_lances(idx_p, &seq_patamar, &parametros.talude));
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

    let linhas_de_lance = recortar_lances(&corridas_lances, &escavacao);

    Ok(CavaCalculada {
        escavacao,
        avisos,
        avisos_envoltoria,
        raios: todos_raios,
        regularizacoes,
        linhas_de_lance,
    })
}

/// Passo de amostragem do recorte pela envoltória, em metros (regra 5). Entre duas amostras de
/// visibilidade diferente, a fronteira é achada por bisseção.
const PASSO_RECORTE: f64 = 0.10;
/// Comprimento em planta mínimo de um pedaço visível; pedaço menor sai (regra 5).
const PEDACO_MINIMO: f64 = 0.01;
/// Precisão da bisseção da fronteira de visibilidade, em planta, em metros.
const TOL_BISSECAO: f64 = 0.001;
/// Passos máximos da bisseção: segurança do laço (a precisão de 1 mm é atingida antes).
const PASSOS_BISSECAO: usize = 64;
/// Comprimento, a partir da ponta de um pedaço, em que se procura o cruzamento no canto côncavo.
const JANELA_CANTO: f64 = 1.0;
/// Distância máxima, em planta, de cada ponta até o encontro `X` quando a junção é por prolongamento
/// (retas que não se cruzam dentro dos trechos). Maior que isso, a junção cai na por proximidade.
const JANELA_PROLONGAMENTO: f64 = 0.10;
/// Folga, em planta, para juntar duas pontas de pedaços (e fechar o anel), em metros (três amostras).
const FOLGA_JUNCAO: f64 = 0.03;
/// Afastamento, em planta, usado no teste dos lados inclinados do rótulo no recorte, em metros.
const AFASTAMENTO_LADO: f64 = 0.01;
/// Fração do afastamento que o teste dos lados aceita de folga (0,25 δ / H:V).
const FOLGA_LADO: f64 = 0.25;
/// Tolerância de cota do ponto visível: a envoltória pode ficar até isto abaixo do lance.
const TOL_COTA_LANCE: f64 = 0.001;

/// Rótulo de um vértice interno de um raio, que é crista ou pé. `hv_a` e `hv_b` são o H:V dos
/// trechos antes e depois do vértice (`None` = plano).
#[derive(Debug, Clone, Copy)]
struct RotuloRaio {
    tipo: TipoLinhaDeLance,
    material: Material,
    ordinal: usize,
    /// Posição do vértice na linha do raio.
    indice: usize,
    ponto: Ponto3,
    hv_a: Option<f64>,
    hv_b: Option<f64>,
}

/// Vértice de uma corrida de lance, com o H:V dos trechos vizinhos (usado pelo recorte).
#[derive(Debug, Clone, Copy)]
struct VerticeLance {
    ponto: Ponto3,
    hv_a: Option<f64>,
    hv_b: Option<f64>,
}

/// Chave de um lance dentro do patamar: tipo, material e ordinal.
type ChaveLance = (TipoLinhaDeLance, Material, usize);
/// Chave de ordenação da saída: patamar, tipo, material, ordinal e posição na sequência.
type ChaveDeSaida = (usize, u8, u8, usize, usize);

/// Corrida de um rótulo: vértices seguidos ao longo do contorno, sem quebra de ligação.
#[derive(Debug, Clone)]
struct CorridaDeLance {
    patamar: usize,
    chave: ChaveLance,
    /// Posição na sequência do contorno do raio do primeiro vértice.
    ordem: usize,
    /// Posição na sequência do contorno do raio do último vértice.
    ultimo: usize,
    vertices: Vec<VerticeLance>,
    /// `true` se a corrida faz parte do anel do patamar (fecho ligado ou quebra côncava no fecho).
    anel: bool,
    /// `true` se a corrida foi absorvida por outra no fecho do anel.
    absorvida: bool,
    /// Marcador de canto côncavo (índice `None` na sequência) em que a corrida termina, se termina ali.
    canto_fim: Option<usize>,
    /// Marcador de canto côncavo (índice `None` na sequência) em que a corrida começa, se começa ali.
    canto_ini: Option<usize>,
}

/// Pedaço visível de uma corrida, antes da junção no canto (regra 5b). `inicio_em` e `fim_em` são
/// os cantos côncavos em que o pedaço começa e termina; `fechada` vale para anel já fechado.
#[derive(Debug, Clone)]
struct PedacoBruto {
    pontos: Vec<Ponto3>,
    inicio_em: Option<usize>,
    fim_em: Option<usize>,
    fechada: bool,
}

/// Distância em planta entre dois pontos, em metros.
fn distancia_planta(a: Ponto3, b: Ponto3) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

/// H:V de um trecho do raio, ou `None` se o trecho é plano (`dz <= tol::COMPRIMENTO`).
fn inclinacao_do_trecho(a: Ponto3, b: Ponto3) -> Option<f64> {
    let dz = b.z - a.z;
    if dz <= tol::COMPRIMENTO {
        return None;
    }
    Some(distancia_planta(a, b) / dz)
}

/// Material de um lance pelo H:V: rocha só se estiver mais perto do talude de rocha; empate é solo.
fn material_do_lance(hv: f64, talude: &ParametrosLado) -> Material {
    let hv_rocha = talude.talude_rocha.h_por_v();
    let hv_solo = talude.talude_solo.h_por_v();
    if (hv - hv_rocha).abs() < (hv - hv_solo).abs() {
        Material::Rocha
    } else {
        Material::Solo
    }
}

/// Rótulos de crista e de pé de um raio (regra 3). O primeiro e o último vértice nunca são rótulo.
fn rotulos_do_raio(linha: &[Ponto3], talude: &ParametrosLado) -> Vec<RotuloRaio> {
    let trechos: Vec<Option<f64>> = linha
        .windows(2)
        .map(|par| match par {
            [a, b] => inclinacao_do_trecho(*a, *b),
            _ => None,
        })
        .collect();
    let mut saida: Vec<RotuloRaio> = Vec::new();
    for k in 1..linha.len().saturating_sub(1) {
        let (Some(&hv_a), Some(&hv_b), Some(&ponto)) =
            (trechos.get(k - 1), trechos.get(k), linha.get(k))
        else {
            continue;
        };
        let marca = match (hv_a, hv_b) {
            (Some(ha), hb) if hb.is_none_or(|h| h > ha + tol::HV) => {
                Some((TipoLinhaDeLance::Crista, ha))
            }
            (ha, Some(hb)) if ha.is_none_or(|h| h > hb + tol::HV) => {
                Some((TipoLinhaDeLance::Pe, hb))
            }
            _ => None,
        };
        let Some((tipo, hv)) = marca else {
            continue;
        };
        let material = material_do_lance(hv, talude);
        let ordinal = saida
            .iter()
            .filter(|r| r.tipo == tipo && r.material == material)
            .count()
            + 1;
        saida.push(RotuloRaio {
            tipo,
            material,
            ordinal,
            indice: k,
            ponto,
            hv_a,
            hv_b,
        });
    }
    saida
}

/// Acrescenta um vértice à corrida; um vértice repetido em planta não entra.
fn acrescenta_vertice(c: &mut CorridaDeLance, v: VerticeLance, idx: usize) {
    c.ultimo = idx;
    if c.vertices
        .last()
        .is_some_and(|u| distancia_planta(u.ponto, v.ponto) <= tol::COMPRIMENTO)
    {
        return;
    }
    c.vertices.push(v);
}

/// Fecha a corrida que cobre o anel inteiro: repete o primeiro vértice no fim.
fn fecha_anel(corridas: &mut [CorridaDeLance], i: usize) {
    if let Some(c) = corridas.get_mut(i) {
        if let Some(primeiro) = c.vertices.first().copied() {
            let repetido = c
                .vertices
                .last()
                .is_some_and(|u| distancia_planta(u.ponto, primeiro.ponto) <= tol::COMPRIMENTO);
            if repetido {
                if let Some(u) = c.vertices.last_mut() {
                    *u = primeiro;
                }
            } else {
                c.vertices.push(primeiro);
            }
        }
        c.anel = true;
    }
}

/// Liga a corrida que começa no primeiro raio (`x`) à que termina no último (`y`), pelo fecho
/// do anel: a de `y` segue com os vértices de `x`, e `x` sai da lista.
fn absorve(corridas: &mut [CorridaDeLance], x: usize, y: usize) {
    let (vx, fim_x): (Vec<VerticeLance>, Option<usize>) = corridas
        .get(x)
        .map(|c| (c.vertices.clone(), c.canto_fim))
        .unwrap_or_default();
    if let Some(cy) = corridas.get_mut(y) {
        for v in vx {
            let repetido = cy
                .vertices
                .last()
                .is_some_and(|u| distancia_planta(u.ponto, v.ponto) <= tol::COMPRIMENTO);
            if !repetido {
                cy.vertices.push(v);
            }
        }
        cy.anel = true;
        // A corrida absorvida terminava num canto côncavo: o fim da corrida junta-se a ele.
        cy.canto_fim = fim_x;
    }
    if let Some(cx) = corridas.get_mut(x) {
        cx.absorvida = true;
    }
}

/// Marca a corrida como parte de um anel com quebra (sem fecho ligado).
fn marca_anel(corridas: &mut [CorridaDeLance], i: usize) {
    if let Some(c) = corridas.get_mut(i) {
        c.anel = true;
    }
}

/// Liga os raios de um patamar na ordem do contorno (regra 4). Um rótulo presente em dois raios
/// ligados continua a mesma corrida; ausente, a corrida acaba; reaparecendo, começa outra.
/// No fecho do anel: com ligação, a corrida do fim vira um anel com a do começo; com quebra
/// côncava, as duas ficam como anel com quebra.
fn ligar_lances(
    patamar: usize,
    seq: &[Option<Vec<Ponto3>>],
    talude: &ParametrosLado,
) -> Vec<CorridaDeLance> {
    let mut corridas: Vec<CorridaDeLance> = Vec::new();
    let mut abertas: Vec<(ChaveLance, usize)> = Vec::new();
    for (idx, entrada) in seq.iter().enumerate() {
        if entrada.is_none() {
            // Canto côncavo: as corridas que chegavam a este marcador terminam nele.
            for (_, i) in &abertas {
                if let Some(c) = corridas.get_mut(*i) {
                    c.canto_fim = Some(idx);
                }
            }
        }
        let Some(linha) = entrada.as_deref().filter(|l| !l.is_empty()) else {
            abertas.clear();
            continue;
        };
        // Depois de um marcador de canto côncavo, a corrida nova começa nele.
        let canto_ini = if idx > 0 && seq.get(idx - 1).is_some_and(|e| e.is_none()) {
            Some(idx - 1)
        } else {
            None
        };
        let mut novas: Vec<(ChaveLance, usize)> = Vec::new();
        for r in rotulos_do_raio(linha, talude) {
            let chave = (r.tipo, r.material, r.ordinal);
            let vertice = VerticeLance {
                ponto: r.ponto,
                hv_a: r.hv_a,
                hv_b: r.hv_b,
            };
            let aberta = abertas.iter().find(|(c, _)| *c == chave).map(|(_, i)| *i);
            let i = match aberta {
                Some(i) => i,
                None => {
                    corridas.push(CorridaDeLance {
                        patamar,
                        chave,
                        ordem: idx,
                        ultimo: idx,
                        vertices: Vec::new(),
                        anel: false,
                        absorvida: false,
                        canto_fim: None,
                        canto_ini,
                    });
                    corridas.len() - 1
                }
            };
            if let Some(c) = corridas.get_mut(i) {
                acrescenta_vertice(c, vertice, idx);
            }
            novas.push((chave, i));
        }
        abertas = novas;
    }

    // Fecho do anel: ligado se o primeiro e o último raio têm linha; com quebra côncava se a
    // sequência termina em marcador (`None`) logo depois do último raio com linha.
    let nao_vazio = |e: Option<&Option<Vec<Ponto3>>>| {
        e.and_then(|x| x.as_deref()).is_some_and(|l| !l.is_empty())
    };
    let n = seq.len();
    let primeiro_tem = nao_vazio(seq.first());
    let fecho = if primeiro_tem && nao_vazio(seq.last()) {
        Some((true, n.saturating_sub(1)))
    } else if primeiro_tem
        && n >= 2
        && matches!(seq.last(), Some(None))
        && nao_vazio(seq.get(n - 2))
    {
        Some((false, n - 2))
    } else {
        None
    };
    if let Some((ligado, fim)) = fecho {
        let chaves: Vec<ChaveLance> = corridas
            .iter()
            .filter(|c| c.ordem == 0)
            .map(|c| c.chave)
            .collect();
        for chave in chaves {
            let inicio = corridas
                .iter()
                .position(|c| c.ordem == 0 && c.chave == chave);
            let termino = corridas
                .iter()
                .position(|c| c.ultimo == fim && c.chave == chave && !c.absorvida);
            match (inicio, termino, ligado) {
                (Some(x), Some(y), true) if x == y => fecha_anel(&mut corridas, y),
                (Some(x), Some(y), true) => absorve(&mut corridas, x, y),
                (Some(x), Some(y), false) => {
                    // Quebra côncava no fecho: a corrida do começo também começa no marcador final.
                    if let Some(c) = corridas.get_mut(x) {
                        c.canto_ini = Some(n - 1);
                    }
                    marca_anel(&mut corridas, x);
                    marca_anel(&mut corridas, y);
                }
                _ => {}
            }
        }
    }
    corridas.retain(|c| !c.absorvida);
    corridas
}

/// Voltas máximas de refazer `k` com o maior alcance montado (D17, Parte 1b rodada 4).
const VOLTAS_LEQUE: usize = 2;

/// Número de passos (raios regulares) de um leque de canto convexo, com giro `giro` (rad) e alcance
/// `alcance` (m). Vale o maior de dois critérios, limitado a [`MAX_PASSOS_LEQUE`]:
///
/// - pelo ângulo: o ângulo entre raios vizinhos não passa de `parametros.angulo_leque` (graus). O
///   ângulo não depende do alcance, e por isso só o critério do passo precisa da refação de
///   `sequencia_do_leque`;
/// - pelo passo: os raios regulares ficam a no máximo `parametros.passo` metros no fim do raio, como
///   na aresta. Sem esse critério, com a flecha 0,05 (antes de 16/12/2026), raios de 95 a 125 m deixavam
///   vão de 6 a 9 m entre regulares, e em terreno ondulado uma chave de rótulo aparece e some mais de uma
///   vez nesse vão. A bisseção do afloramento acha só uma troca, e o leque deixava uma corda atravessando
///   vários lances (revisão 3, D13).
///
/// A flecha não entra aqui: ela só transforma arcos do contorno em cordas (`contorno.rs`).
/// O resultado fica em no máximo `MAX_PASSOS_LEQUE` (90) passos. Abaixo de giro/90 o ângulo pedido não é
/// atendido: num canto de 90°, 1° já chega ao teto.
///
/// `alcance` é o maior alcance que o leque vai usar: os dois raios de borda e, depois de montados, os
/// regulares do meio (`sequencia_do_leque`, D17). Os raios do meio podem ser bem mais longos que os de
/// borda, e então o `k` tem de sair do maior deles, não só das bordas.
fn passos_do_leque(giro: f64, alcance: f64, parametros: &ParametrosCava) -> usize {
    if alcance <= tol::COMPRIMENTO {
        return 1;
    }
    let por_angulo = ((giro / parametros.angulo_leque.to_radians()) - tol::ANGULO)
        .ceil()
        .max(1.0);
    let por_passo = ((giro * alcance / parametros.passo) - tol::ANGULO)
        .ceil()
        .max(1.0);
    por_angulo
        .max(por_passo)
        .clamp(1.0, MAX_PASSOS_LEQUE as f64) as usize
}

/// Direção do raio do leque em `theta` (rad) a partir da normal `n_ant` da aresta de origem.
fn dir_do_leque(n_ant: (f64, f64), theta: f64) -> (f64, f64) {
    let (s, c) = theta.sin_cos();
    (n_ant.0 * c - n_ant.1 * s, n_ant.0 * s + n_ant.1 * c)
}

/// Canto convexo de dois raios de borda: o leque vai de θ = 0 (último raio da aresta i, `linha_ant`)
/// a θ = `giro` (primeiro raio da aresta i + 1, `linha_prox`). `alcance` é o maior alcance dos dois.
pub(crate) struct CantoConvexo<'a> {
    giro: f64,
    alcance: f64,
    linha_ant: &'a [Ponto3],
    linha_prox: &'a [Ponto3],
}

/// Saída de `sequencia_do_leque`: os regulares novos do leque (θ interior, com a montagem, que traz a
/// direção) e a sequência de linhas do canto, com os extras entre os regulares.
pub(crate) struct LequeCalculado {
    regulares: Vec<MontagemRaio>,
    seq: Vec<Option<Vec<Ponto3>>>,
}

/// Regulares interiores do leque, θ = `giro·i/k` para i de 1 a k − 1, com a montagem de cada um.
fn regulares_interiores(
    giro: f64,
    k: usize,
    montar_theta: &mut dyn FnMut(f64) -> Result<MontagemRaio, ErroNaCava>,
) -> Result<Vec<(f64, MontagemRaio)>, ErroNaCava> {
    (1..k)
        .map(|passo| {
            let theta = giro * (passo as f64 / k as f64);
            Ok((theta, montar_theta(theta)?))
        })
        .collect()
}

/// Bloco do leque de um canto convexo, extraído de `calcular_cava` (D13, D16 da revisão 3; D17 da
/// revisão 4). O número de passos `k` sai de `passos_do_leque`. Depois de montar os regulares, se
/// `giro·maior_alcance/k` passa de `parametros.passo`, refaz `k` com o maior alcance montado (dos
/// regulares do meio e das bordas), no máximo `VOLTAS_LEQUE` vezes. Os regulares do meio podem ser
/// bem mais longos que os de borda: sem isso, o vão entre regulares no fim do raio passa de `passo`
/// (medido até 7,4 m). Esse mesmo alcance é a escala dos extras (`monta_sequencia`). `montar_theta(θ)`
/// monta o raio regular do leque (erro para o chamador); `mk_extra(θ)` monta um extra e falha em silêncio.
/// Teto: `MAX_PASSOS_LEQUE` (90). Se o teto segura o `k`, o vão pode passar de `passo`; isso é o teto.
/// Um erro (`?`) de regular de volta descartada também aborta a cava; o revisor achou improvável (D21), e fica assim.
pub(crate) fn sequencia_do_leque(
    canto: &CantoConvexo<'_>,
    parametros: &ParametrosCava,
    montar_theta: &mut dyn FnMut(f64) -> Result<MontagemRaio, ErroNaCava>,
    mk_extra: &mut dyn FnMut(f64) -> Option<Vec<Ponto3>>,
) -> Result<LequeCalculado, ErroNaCava> {
    let giro = canto.giro;
    let mut k = passos_do_leque(giro, canto.alcance, parametros);
    let mut novos = regulares_interiores(giro, k, montar_theta)?;
    let mut alcance = canto.alcance;
    let mut voltas = 0_usize;
    loop {
        alcance = novos
            .iter()
            .fold(alcance, |maior, (_, mont)| maior.max(mont.alcance));
        if giro * alcance / k as f64 <= parametros.passo {
            break;
        }
        let k_novo = passos_do_leque(giro, alcance, parametros);
        if k_novo <= k || voltas == VOLTAS_LEQUE {
            break;
        }
        k = k_novo;
        novos = regulares_interiores(giro, k, montar_theta)?;
        voltas += 1;
    }
    let mut regulares: Vec<(f64, Vec<Ponto3>)> = vec![(0.0, canto.linha_ant.to_vec())];
    regulares.extend(
        novos
            .iter()
            .map(|(theta, mont)| (*theta, mont.linha.clone())),
    );
    regulares.push((giro, canto.linha_prox.to_vec()));
    let seq = monta_sequencia(&regulares, mk_extra, alcance, &parametros.talude);
    Ok(LequeCalculado {
        regulares: novos.into_iter().map(|(_, mont)| mont).collect(),
        seq,
    })
}

/// Vão mínimo, em metros, abaixo do qual uma mudança de assinatura sem prefixo não ganha raio no meio.
const VAO_MINIMO_RAIOS: f64 = 0.05;
/// Profundidade máxima da recursão de raios no meio de uma mudança de assinatura.
const PROFUNDIDADE_RAIOS: usize = 40;
/// Passo, em parâmetro, da derivada numérica do degrau no afloramento: 1e-4 de `tol::DEGRAU_TIN`
/// (1e-7 em `t`; não é tolerância, é só o passo da diferença).
const PASSO_DEGRAU: f64 = tol::DEGRAU_TIN / 1e4;
/// Passos da bisseção do parâmetro em que um rótulo aflora (teto; a parada normal é a precisão).
const PASSOS_AFLORAMENTO: usize = 60;
/// Precisão, em metros de planta, em que a bisseção do afloramento para: 1e-9, um centésimo de
/// `tol::SOLDA_PLANTA` (1e-7). Com 1e-6 a origem do R- sobra longe demais da do regular e solta
/// lascas no fundo (revisão 2, item 2).
const PRECISAO_AFLORAMENTO: f64 = tol::SOLDA_PLANTA / 1e2;

/// Assinatura de um raio: as chaves dos seus rótulos, na ordem do raio.
fn assinatura_do_raio(linha: &[Ponto3], talude: &ParametrosLado) -> Vec<ChaveLance> {
    rotulos_do_raio(linha, talude)
        .iter()
        .map(|r| (r.tipo, r.material, r.ordinal))
        .collect()
}

/// `true` se `curto` é o começo de `longo`.
fn e_prefixo(curto: &[ChaveLance], longo: &[ChaveLance]) -> bool {
    longo.get(..curto.len()) == Some(curto)
}

/// Raios quase iguais: mesmo número de pontos e todos a no máximo `tol::COMPRIMENTO` em planta.
fn quase_iguais(a: &[Ponto3], b: &[Ponto3]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| distancia_planta(*p, *q) <= tol::COMPRIMENTO)
}

/// Poda de raio extra contra um vizinho: só vale se os dois são quase iguais em geometria (`quase_iguais`)
/// E têm a mesma assinatura de rótulos. Um extra com a geometria do vizinho e outro rótulo é justamente
/// o R- de um afloramento que a poda não pode apagar (Parte 1b, D14): sem o rótulo, a ligação perde o lance.
fn pode_podar(a: &[Ponto3], b: &[Ponto3], talude: &ParametrosLado) -> bool {
    quase_iguais(a, b) && assinatura_do_raio(a, talude) == assinatura_do_raio(b, talude)
}

/// Liga dois raios vizinhos lance a lance (regra 1 do briefing). Cada lance vai do rótulo comum
/// anterior ao seguinte, e `corredor::ligar` emenda cada par de pedaços pela fração do próprio
/// pedaço. Depois do último rótulo comum, o lance seguinte e as sobras viram leque. Raio vazio
/// de um dos lados não liga nada.
fn ligar_por_lance(a: &[Ponto3], b: &[Ponto3], talude: &ParametrosLado) -> Vec<[Ponto3; 3]> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let ra = rotulos_do_raio(a, talude);
    let rb = rotulos_do_raio(b, talude);
    let comuns = ra
        .iter()
        .zip(rb.iter())
        .take_while(|(x, y)| (x.tipo, x.material, x.ordinal) == (y.tipo, y.material, y.ordinal))
        .count();
    let mut tris = Vec::new();
    let (mut ia, mut ib) = (0_usize, 0_usize);
    for c in 0..comuns {
        let (Some(x), Some(y)) = (ra.get(c), rb.get(c)) else {
            break;
        };
        tris.extend(ligar(
            a.get(ia..=x.indice).unwrap_or_default(),
            b.get(ib..=y.indice).unwrap_or_default(),
            Lado::Direito,
        ));
        ia = x.indice;
        ib = y.indice;
    }
    let ka = ra
        .get(comuns)
        .map_or(a.len().saturating_sub(1), |r| r.indice);
    let kb = rb
        .get(comuns)
        .map_or(b.len().saturating_sub(1), |r| r.indice);
    tris.extend(ligar(
        a.get(ia..=ka).unwrap_or_default(),
        b.get(ib..=kb).unwrap_or_default(),
        Lado::Direito,
    ));
    tris.extend(ligar(
        a.get(ka..).unwrap_or_default(),
        b.get(kb..).unwrap_or_default(),
        Lado::Direito,
    ));
    tris
}

/// Parâmetro em que a chave `chave` aflora ou some entre `t0` e `t1` (bisseção que para quando o
/// intervalo chega a `PRECISAO_AFLORAMENTO` em metros de planta, ou após `PASSOS_AFLORAMENTO`).
/// `tem_em_t0` diz se a chave está no raio em `t0`. `None` se `montar` falhar.
fn acha_afloramento(
    t0: f64,
    t1: f64,
    tem_em_t0: bool,
    chave: &ChaveLance,
    montar: &mut dyn FnMut(f64) -> Option<Vec<Ponto3>>,
    ctx: &ContextoExtras<'_>,
) -> Option<f64> {
    let (mut lo, mut hi) = (t0, t1);
    for _ in 0..PASSOS_AFLORAMENTO {
        if (hi - lo) * ctx.escala <= PRECISAO_AFLORAMENTO {
            break;
        }
        let m = 0.5 * (lo + hi);
        let linha = montar(m)?;
        if assinatura_do_raio(&linha, ctx.talude).contains(chave) == tem_em_t0 {
            lo = m;
        } else {
            hi = m;
        }
    }
    Some(if tem_em_t0 { lo } else { hi })
}

/// Afloramento encostado nos regulares (D14 da revisão 3; D18 da revisão 4). `tem_em_t0` diz de que lado
/// está o rótulo: o regular t0 o tem se `tem_em_t0`, senão é t1. Duas regras, nesta ordem:
///
/// - se `tk` fica a menos de `tol::COMPRIMENTO` em planta do regular que tem o rótulo, devolve esse
///   extremo: o R- passa a ter a origem do regular, e não um raio de origem nova a 1e-6 m dele. A aresta
///   de 2,5e-6 a 5e-6 m entre os dois, acima de `tol::SOLDA_PLANTA` e abaixo de `tol::COMPRIMENTO`, faz a
///   colagem do terreno final acusar sobreposição de triângulos (a base recusa);
/// - se `tk` fica a menos de `tol::COMPRIMENTO` do regular que NÃO tem o rótulo, leva `tk` para um ponto
///   a `tol::COMPRIMENTO` dele, do lado do rótulo. O R- fica a 0,1 mm do regular de fora, e a chave
///   continua presente no raio (o afloramento estava do lado do rótulo, então o ponto a 0,1 mm também
///   está). Não se encosta no regular de fora: ali o R- sumiria e a ligação dos lances perderia o rótulo
///   (forma A, medida: I1 afunda 0,375 m e LAGUDO sobe 0,5 m com flecha 0,002).
///
/// Se o afastamento sai do intervalo (t0, t1), que só acontece com vão menor que `tol::COMPRIMENTO`,
/// devolve `tk` sem mexer.
fn encosta_no_regular(tk: f64, t0: f64, t1: f64, tem_em_t0: bool, escala: f64) -> f64 {
    let (t_reg, t_outro, lado) = if tem_em_t0 {
        (t0, t1, -1.0)
    } else {
        (t1, t0, 1.0)
    };
    if (tk - t_reg).abs() * escala < tol::COMPRIMENTO {
        return t_reg;
    }
    if (tk - t_outro).abs() * escala < tol::COMPRIMENTO {
        let afastado = t_outro + lado * tol::COMPRIMENTO / escala;
        if afastado > t0 && afastado < t1 {
            return afastado;
        }
    }
    tk
}

/// Contexto fixo dos raios extras: escala do trecho (para o vão mínimo) e talude.
struct ContextoExtras<'a> {
    escala: f64,
    talude: &'a ParametrosLado,
}

/// Raios extras entre o raio `a` (em `t0`) e o raio `b` (em `t1`), em ordem crescente de `t`
/// (regra 2). Com prefixo, põe o raio que corta no vértice que aflora e o raio um degrau adiante;
/// sem prefixo, bisseciona até o vão mínimo. `montar(t)` dá a linha do raio em `t`, ou `None` se
/// falhar. Falha de `montar` (regra 2d): se falha no R+ (em `td`), só o R+ sai e o R- fica; se falha
/// em `tk`, em `mais` ou no degrau, nenhum extra daquele cruzamento entra.
fn raios_extras(
    t0: f64,
    a: &[Ponto3],
    t1: f64,
    b: &[Ponto3],
    montar: &mut dyn FnMut(f64) -> Option<Vec<Ponto3>>,
    ctx: &ContextoExtras<'_>,
) -> Vec<(f64, Vec<Ponto3>)> {
    extras_entre(t0, a, t1, b, montar, ctx, 0)
}

/// Recursão de `raios_extras`, com a profundidade `prof` (limite `PROFUNDIDADE_RAIOS`).
fn extras_entre(
    t0: f64,
    a: &[Ponto3],
    t1: f64,
    b: &[Ponto3],
    montar: &mut dyn FnMut(f64) -> Option<Vec<Ponto3>>,
    ctx: &ContextoExtras<'_>,
    prof: usize,
) -> Vec<(f64, Vec<Ponto3>)> {
    let sa = assinatura_do_raio(a, ctx.talude);
    let sb = assinatura_do_raio(b, ctx.talude);
    if sa == sb || prof > PROFUNDIDADE_RAIOS {
        return Vec::new();
    }
    if !(e_prefixo(&sa, &sb) || e_prefixo(&sb, &sa)) {
        // Mudança no meio: nenhuma assinatura é começo da outra (ex.: rocha que aparece).
        if (t1 - t0) * ctx.escala <= VAO_MINIMO_RAIOS {
            return Vec::new();
        }
        let tm = 0.5 * (t0 + t1);
        let Some(m) = montar(tm) else {
            return Vec::new();
        };
        let mut saida = extras_entre(t0, a, tm, &m, montar, ctx, prof + 1);
        let direita = extras_entre(tm, &m, t1, b, montar, ctx, prof + 1);
        saida.push((tm, m));
        saida.extend(direita);
        return saida;
    }

    // Prefixo: o raio longo tem chaves a mais no fim. O raio que corta no vértice que aflora
    // (R-) termina nele; o raio um degrau adiante (R+) fica do outro lado.
    let a_tem_mais = sa.len() > sb.len();
    let (curto, longo) = if a_tem_mais { (&sb, &sa) } else { (&sa, &sb) };
    let sentido = if a_tem_mais { -1.0 } else { 1.0 };
    let mut saida: Vec<(f64, i64, Vec<Ponto3>)> = Vec::new();
    for (ordem, chave) in longo.iter().skip(curto.len()).enumerate() {
        let tem_em_t0 = sa.contains(chave);
        if tem_em_t0 == sb.contains(chave) {
            continue;
        }
        let Some(tk0) = acha_afloramento(t0, t1, tem_em_t0, chave, montar, ctx) else {
            continue;
        };
        let tk = encosta_no_regular(tk0, t0, t1, tem_em_t0, ctx.escala);
        let Some(mais) = montar(tk) else {
            continue;
        };
        let Some(k) = rotulos_do_raio(&mais, ctx.talude)
            .iter()
            .find(|r| (r.tipo, r.material, r.ordinal) == *chave)
            .map(|r| r.indice)
        else {
            continue;
        };
        let Some(menos) = mais.get(..=k).map(<[Ponto3]>::to_vec) else {
            continue;
        };
        let Some(viz) = montar(tk + sentido * PASSO_DEGRAU) else {
            continue;
        };
        // Degrau: o menor afastamento em planta entre R- e o raio vizinho (pontos após a origem).
        let vel = menos
            .iter()
            .skip(1)
            .zip(viz.iter().skip(1))
            .map(|(p, q)| distancia_planta(*p, *q) / PASSO_DEGRAU)
            .filter(|v| *v > 0.0)
            .reduce(f64::min)
            .unwrap_or(0.0);
        let td = if vel > 0.0 {
            tk + sentido * tol::DEGRAU_TIN / vel
        } else {
            tk
        };
        let resto: f64 = mais
            .get(k..)
            .unwrap_or_default()
            .windows(2)
            .map(|w| match w {
                [p, q] => distancia_planta(*p, *q),
                _ => 0.0,
            })
            .sum();
        // No mesmo t, o R- da primeira chave fica do lado de quem não tem a chave.
        let o = if a_tem_mais {
            -(ordem as i64)
        } else {
            ordem as i64
        };
        saida.push((tk, o, menos));
        if resto > tol::DEGRAU_TIN
            && t0 < td
            && td < t1
            && let Some(mtd) = montar(td)
        {
            saida.push((td, o, mtd));
        }
    }
    saida.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
    saida.into_iter().map(|(t, _, l)| (t, l)).collect()
}

/// Sequência de raios de um trecho (regra 3): cada raio regular, seguido dos raios extras até o
/// regular seguinte. Um extra é pulado se for quase igual ao último da sequência; antes do regular
/// seguinte sai o último extra se for quase igual a ele. Raio regular vazio não tem extras.
fn monta_sequencia(
    regulares: &[(f64, Vec<Ponto3>)],
    montar: &mut dyn FnMut(f64) -> Option<Vec<Ponto3>>,
    escala: f64,
    talude: &ParametrosLado,
) -> Vec<Option<Vec<Ponto3>>> {
    let ctx = ContextoExtras { escala, talude };
    let mut seq: Vec<Option<Vec<Ponto3>>> = Vec::with_capacity(regulares.len());
    let mut anterior: Option<&(f64, Vec<Ponto3>)> = None;
    for reg in regulares {
        if let Some(ant) = anterior {
            let (ta, la) = (ant.0, &ant.1);
            let (t, linha) = (reg.0, &reg.1);
            if !la.is_empty() && !linha.is_empty() {
                let mut meio: Vec<(f64, Vec<Ponto3>)> = Vec::new();
                for (te, extra) in raios_extras(ta, la, t, linha, montar, &ctx) {
                    let ultimo: &[Ponto3] =
                        meio.last().map_or(la.as_slice(), |(_, v)| v.as_slice());
                    if !pode_podar(&extra, ultimo, talude) {
                        meio.push((te, extra));
                    }
                }
                if meio
                    .last()
                    .is_some_and(|(_, v)| pode_podar(v, linha, talude))
                {
                    meio.pop();
                }
                seq.extend(meio.into_iter().map(|(_, v)| Some(v)));
            }
        }
        seq.push(Some(reg.1.clone()));
        anterior = Some(reg);
    }
    seq
}

/// Liga os pares vizinhos de uma sequência de raios com `ligar_por_lance` (regra 3). Num trecho de
/// aresta, raio vazio quebra a ligação. No leque (`ponte`), o raio vazio é pulado e a ligação
/// continua do último raio não vazio, como o leque já fazia.
fn liga_sequencia(
    seq: &[Option<Vec<Ponto3>>],
    talude: &ParametrosLado,
    ponte: bool,
) -> Vec<[Ponto3; 3]> {
    let mut tris = Vec::new();
    let mut anterior: Option<&[Ponto3]> = None;
    for entrada in seq {
        let linha: &[Ponto3] = entrada.as_deref().unwrap_or_default();
        if linha.is_empty() {
            if !ponte {
                anterior = None;
            }
            continue;
        }
        if let Some(a) = anterior {
            tris.extend(ligar_por_lance(a, linha, talude));
        }
        anterior = Some(linha);
    }
    tris
}

/// Normal em planta à direita do sentido `a → b` (para fora do contorno anti-horário).
fn normal_direita(a: Ponto3, b: Ponto3, comprimento: f64) -> (f64, f64) {
    if comprimento <= tol::COMPRIMENTO {
        return (0.0, 0.0);
    }
    ((b.y - a.y) / comprimento, -(b.x - a.x) / comprimento)
}

/// Ponto entre `a` e `b` na fração `s` (0 a 1), em 3D.
fn interpola(a: Ponto3, b: Ponto3, s: f64) -> Ponto3 {
    Ponto3::novo(
        a.x + (b.x - a.x) * s,
        a.y + (b.y - a.y) * s,
        a.z + (b.z - a.z) * s,
    )
}

/// Amostra do recorte: parâmetro `t` (parte inteira = trecho, fração = posição nele), ponto,
/// visibilidade e se é um vértice original da corrida.
#[derive(Debug, Clone, Copy)]
struct Amostra {
    t: f64,
    ponto: Ponto3,
    visivel: bool,
    vertice: bool,
}

/// Trecho de uma corrida no recorte: vértices, normal em planta à direita e comprimento em planta.
#[derive(Debug, Clone, Copy)]
struct TrechoDaCorrida {
    a: VerticeLance,
    b: VerticeLance,
    normal: (f64, f64),
    dh: f64,
}

/// Um ponto da corrida é visível (regra 5) se a envoltória não está abaixo dele e, em cada lado
/// inclinado do rótulo, a 1 cm para fora (ou para dentro) a envoltória segue o talude.
fn visivel_no_recorte(
    ponto: Ponto3,
    normal: (f64, f64),
    hv_a: Option<f64>,
    hv_b: Option<f64>,
    escavacao: &Tin,
) -> bool {
    let Some(cota) = escavacao.cota(ponto.xy()) else {
        return false;
    };
    if cota < ponto.z - TOL_COTA_LANCE {
        return false;
    }
    let (nx, ny) = normal;
    if let Some(hv) = hv_b.filter(|h| *h > 0.0) {
        let q = Ponto2::novo(
            ponto.x + AFASTAMENTO_LADO * nx,
            ponto.y + AFASTAMENTO_LADO * ny,
        );
        let Some(cota_q) = escavacao.cota(q) else {
            return false;
        };
        let subida = AFASTAMENTO_LADO / hv;
        if cota_q < ponto.z + subida - FOLGA_LADO * subida {
            return false;
        }
    }
    if let Some(hv) = hv_a.filter(|h| *h > 0.0) {
        let q = Ponto2::novo(
            ponto.x - AFASTAMENTO_LADO * nx,
            ponto.y - AFASTAMENTO_LADO * ny,
        );
        let Some(cota_q) = escavacao.cota(q) else {
            return false;
        };
        let descida = AFASTAMENTO_LADO / hv;
        if cota_q < ponto.z - descida - FOLGA_LADO * descida {
            return false;
        }
    }
    true
}

/// Trechos da corrida; `None` se tem menos de dois vértices.
fn trechos_da_corrida(c: &CorridaDeLance) -> Option<Vec<TrechoDaCorrida>> {
    if c.vertices.len() < 2 {
        return None;
    }
    let trechos = c
        .vertices
        .windows(2)
        .filter_map(|par| match par {
            [a, b] => {
                let dh = distancia_planta(a.ponto, b.ponto);
                Some(TrechoDaCorrida {
                    a: *a,
                    b: *b,
                    normal: normal_direita(a.ponto, b.ponto, dh),
                    dh,
                })
            }
            _ => None,
        })
        .collect();
    Some(trechos)
}

/// H:V (antes, depois) no parâmetro `t`, pela mesma regra de [`visivel_em`]: o do vértice mais
/// próximo do trecho (`t` na metade de cima do trecho usa o vértice final dele).
fn hv_em(trechos: &[TrechoDaCorrida], t: f64) -> (Option<f64>, Option<f64>) {
    let Some(ultimo) = trechos.len().checked_sub(1) else {
        return (None, None);
    };
    let k = (t.floor().max(0.0) as usize).min(ultimo);
    let s = (t - k as f64).clamp(0.0, 1.0);
    match trechos.get(k) {
        Some(trecho) if s < 0.5 => (trecho.a.hv_a, trecho.a.hv_b),
        Some(trecho) => (trecho.b.hv_a, trecho.b.hv_b),
        None => (None, None),
    }
}

/// Ponto e visibilidade no parâmetro `t`: a parte inteira é o trecho e a fração, a posição nele;
/// `t` igual ao número de trechos é o último vértice. Vale o H:V do vértice mais próximo.
fn visivel_em(trechos: &[TrechoDaCorrida], t: f64, escavacao: &Tin) -> Option<(Ponto3, bool)> {
    let ultimo = trechos.len().checked_sub(1)?;
    let k = (t.floor().max(0.0) as usize).min(ultimo);
    let s = (t - k as f64).clamp(0.0, 1.0);
    let trecho = trechos.get(k)?;
    let ponto = interpola(trecho.a.ponto, trecho.b.ponto, s);
    let (hv_a, hv_b) = hv_em(trechos, t);
    let visivel = visivel_no_recorte(ponto, trecho.normal, hv_a, hv_b, escavacao);
    Some((ponto, visivel))
}

/// Fronteira de visibilidade entre `t_fora` (invisível) e `t_dentro` (visível), por bisseção até as
/// duas pontas ficarem a até [`TOL_BISSECAO`] em planta. Devolve o ponto visível do intervalo final.
fn fronteira(
    trechos: &[TrechoDaCorrida],
    t_fora: f64,
    t_dentro: f64,
    escavacao: &Tin,
) -> Option<Ponto3> {
    let (mut fora, mut dentro) = (t_fora, t_dentro);
    let mut p_fora = visivel_em(trechos, fora, escavacao)?.0;
    let mut p_dentro = visivel_em(trechos, dentro, escavacao)?.0;
    for _ in 0..PASSOS_BISSECAO {
        if distancia_planta(p_fora, p_dentro) <= TOL_BISSECAO {
            break;
        }
        let meio = (fora + dentro) / 2.0;
        let (p_meio, visivel) = visivel_em(trechos, meio, escavacao)?;
        if visivel {
            dentro = meio;
            p_dentro = p_meio;
        } else {
            fora = meio;
            p_fora = p_meio;
        }
    }
    Some(p_dentro)
}

/// Pedaço visível entre as amostras `i0` e `i1` (seguidas e visíveis). A ponta inicial é a amostra
/// `i0` se a corrida começa ali; senão, a fronteira com a amostra anterior. O mesmo no fim. No meio
/// saem os vértices originais visíveis.
fn pedaco(
    amostras: &[Amostra],
    trechos: &[TrechoDaCorrida],
    escavacao: &Tin,
    i0: usize,
    i1: usize,
) -> Option<PedacoBruto> {
    let ultimo = amostras.len().checked_sub(1)?;
    let am_ini = *amostras.get(i0)?;
    let am_fim = *amostras.get(i1)?;
    let comeca = i0 == 0;
    let termina = i1 == ultimo;
    let inicio = if comeca {
        am_ini.ponto
    } else {
        let antes = amostras.get(i0.saturating_sub(1))?;
        fronteira(trechos, antes.t, am_ini.t, escavacao)?
    };
    let fim = if termina {
        am_fim.ponto
    } else {
        let depois = amostras.get(i1 + 1)?;
        fronteira(trechos, depois.t, am_fim.t, escavacao)?
    };
    let mut pontos = vec![inicio];
    for (idx, am) in amostras.iter().enumerate().take(i1 + 1).skip(i0) {
        let e_ponta = (comeca && idx == i0) || (termina && idx == i1);
        if am.vertice && !e_ponta {
            pontos.push(am.ponto);
        }
    }
    pontos.push(fim);
    Some(PedacoBruto {
        pontos,
        inicio_em: None,
        fim_em: None,
        fechada: false,
    })
}

/// Pedaços visíveis de uma corrida (regra 5): amostras a cada [`PASSO_RECORTE`] (vértices incluídos),
/// fronteiras por bisseção e descarte dos pedaços com menos de [`PEDACO_MINIMO`] em planta.
fn pedacos_visiveis(c: &CorridaDeLance, escavacao: &Tin) -> Vec<PedacoBruto> {
    let Some(trechos) = trechos_da_corrida(c) else {
        return Vec::new();
    };
    let mut amostras: Vec<Amostra> = Vec::new();
    for (k, trecho) in trechos.iter().enumerate() {
        let passos = ((trecho.dh / PASSO_RECORTE).ceil() as usize).max(1);
        for j in 0..passos {
            let t = k as f64 + j as f64 / passos as f64;
            if let Some((ponto, visivel)) = visivel_em(&trechos, t, escavacao) {
                amostras.push(Amostra {
                    t,
                    ponto,
                    visivel,
                    vertice: j == 0,
                });
            }
        }
    }
    let t_fim = trechos.len() as f64;
    if let Some((ponto, visivel)) = visivel_em(&trechos, t_fim, escavacao) {
        amostras.push(Amostra {
            t: t_fim,
            ponto,
            visivel,
            vertice: true,
        });
    }

    let mut pedacos: Vec<PedacoBruto> = Vec::new();
    let mut inicio: Option<usize> = None;
    for (i, am) in amostras.iter().enumerate() {
        match (am.visivel, inicio) {
            (true, None) => inicio = Some(i),
            (false, Some(ini)) => {
                pedacos.extend(pedaco(
                    &amostras,
                    &trechos,
                    escavacao,
                    ini,
                    i.saturating_sub(1),
                ));
                inicio = None;
            }
            _ => {}
        }
    }
    if let Some(ini) = inicio {
        pedacos.extend(pedaco(
            &amostras,
            &trechos,
            escavacao,
            ini,
            amostras.len().saturating_sub(1),
        ));
    }
    pedacos.retain(|p| comprimento_em_planta(&p.pontos) >= PEDACO_MINIMO);
    // O primeiro e o último pedaço da corrida chegam aos cantos da corrida, mesmo que a ponta
    // não caia no vértice (o vértice do canto pode estar oculto): é o que a junção 5b usa.
    if let Some(primeiro) = pedacos.first_mut() {
        primeiro.inicio_em = c.canto_ini;
    }
    if let Some(ultimo) = pedacos.last_mut() {
        ultimo.fim_em = c.canto_fim;
    }
    pedacos
}

/// Comprimento em planta de uma polilinha, em metros.
fn comprimento_em_planta(pontos: &[Ponto3]) -> f64 {
    pontos
        .windows(2)
        .map(|par| match par {
            [a, b] => distancia_planta(*a, *b),
            _ => 0.0,
        })
        .sum()
}

/// Acrescenta `novo` ao fim de `atual` e fica com UM ponto na junção: o da ponta de `atual`
/// (o pedaço que vem antes); a ponta inicial de `novo` sai.
fn une(atual: &mut Vec<Ponto3>, novo: Vec<Ponto3>) {
    atual.extend(novo.into_iter().skip(1));
}

/// Junta `novo` ao último pedaço se as pontas distam até [`FOLGA_JUNCAO`]; senão, novo pedaço.
fn junta_ou_empilha(pedacos: &mut Vec<(Vec<Ponto3>, bool)>, novo: Vec<Ponto3>) {
    let perto = match (
        pedacos.last().and_then(|(p, _)| p.last().copied()),
        novo.first().copied(),
    ) {
        (Some(f), Some(i)) => distancia_planta(f, i) <= FOLGA_JUNCAO,
        _ => false,
    };
    if perto && let Some((atual, _)) = pedacos.last_mut() {
        une(atual, novo);
        return;
    }
    pedacos.push((novo, false));
}

/// Anel: une o último pedaço ao primeiro pela ponta do fecho (até [`FOLGA_JUNCAO`]); depois,
/// todo pedaço cujas pontas se tocam (até [`FOLGA_JUNCAO`]) vira anel fechado (último ponto = primeiro).
fn fecha_pedacos(pedacos: &mut Vec<(Vec<Ponto3>, bool)>, anel: bool) {
    if !anel {
        return;
    }
    let ponta_inicial = pedacos.first().and_then(|(p, _)| p.first().copied());
    let ponta_final = pedacos.last().and_then(|(p, _)| p.last().copied());
    let abertos =
        pedacos.first().is_some_and(|(_, f)| !f) && pedacos.last().is_some_and(|(_, f)| !f);
    let fecha = pedacos.len() >= 2
        && abertos
        && ponta_inicial
            .zip(ponta_final)
            .is_some_and(|(a, b)| distancia_planta(a, b) <= FOLGA_JUNCAO);
    if fecha {
        let (primeiro, _) = pedacos.remove(0);
        if let Some((ultimo, _)) = pedacos.last_mut() {
            une(ultimo, primeiro);
        }
    }
    for (pontos, fechada) in pedacos.iter_mut() {
        let (Some(a), Some(b)) = (pontos.first().copied(), pontos.last().copied()) else {
            continue;
        };
        if distancia_planta(a, b) <= FOLGA_JUNCAO {
            if let Some(u) = pontos.last_mut() {
                *u = a;
            }
            *fechada = true;
        }
    }
}

/// Ordem de tipo na saída: crista antes de pé.
fn ordem_tipo(tipo: TipoLinhaDeLance) -> u8 {
    match tipo {
        TipoLinhaDeLance::Crista => 0,
        TipoLinhaDeLance::Pe => 1,
    }
}

/// Ordem de material na saída: rocha antes de solo.
fn ordem_material(material: Material) -> u8 {
    match material {
        Material::Rocha => 0,
        _ => 1,
    }
}

/// Pontos de `pontos` com índice de `de` a `ate` (inclusive).
fn parte(pontos: &[Ponto3], de: usize, ate: usize) -> Vec<Ponto3> {
    pontos
        .iter()
        .enumerate()
        .filter(|(k, _)| *k >= de && *k <= ate)
        .map(|(_, p)| *p)
        .collect()
}

/// Tira pontos seguidos a até [`tol::COMPRIMENTO`] em planta (o primeiro de cada par fica).
fn sem_repetidos(pontos: Vec<Ponto3>) -> Vec<Ponto3> {
    let mut saida: Vec<Ponto3> = Vec::with_capacity(pontos.len());
    for p in pontos {
        if saida
            .last()
            .is_none_or(|u| distancia_planta(*u, p) > tol::COMPRIMENTO)
        {
            saida.push(p);
        }
    }
    saida
}

/// Trechos de uma ponta de pedaço, até [`JANELA_CANTO`] de comprimento: índices `k` do trecho
/// `pontos[k] → pontos[k + 1]`, da ponta final para trás (`da_fim`) ou da inicial para frente.
fn trechos_na_janela(pontos: &[Ponto3], da_fim: bool) -> Vec<usize> {
    let total = pontos.len().saturating_sub(1);
    let ordem: Vec<usize> = if da_fim {
        (0..total).rev().collect()
    } else {
        (0..total).collect()
    };
    let mut acumulado = 0.0;
    let mut saida = Vec::new();
    for k in ordem {
        if acumulado >= JANELA_CANTO {
            break;
        }
        if let (Some(p), Some(q)) = (pontos.get(k), pontos.get(k + 1)) {
            acumulado += distancia_planta(*p, *q);
        }
        saida.push(k);
    }
    saida
}

/// Parâmetros (τ no trecho `p1 → p2`, σ no trecho `q1 → q2`) em que as retas se cruzam em planta.
/// `None` se são paralelas ou se um trecho é nulo.
fn parametros_de_cruzamento(p1: Ponto3, p2: Ponto3, q1: Ponto3, q2: Ponto3) -> Option<(f64, f64)> {
    let (rx, ry) = (p2.x - p1.x, p2.y - p1.y);
    let (sx, sy) = (q2.x - q1.x, q2.y - q1.y);
    let (dx, dy) = (q1.x - p1.x, q1.y - p1.y);
    let comp_r = rx.hypot(ry);
    let comp_s = sx.hypot(sy);
    let denom = rx * sy - ry * sx;
    if comp_r <= tol::COMPRIMENTO
        || comp_s <= tol::COMPRIMENTO
        || denom.abs() <= tol::ANGULO * comp_r * comp_s
    {
        return None;
    }
    Some(((dx * sy - dy * sx) / denom, (dx * ry - dy * rx) / denom))
}

/// Corte de duas pontas num canto côncavo (regra 5b). `ct` é o último índice da cauda que fica,
/// `x` é o ponto de encontro e `ch` é o primeiro índice da cabeça que fica. `prolongado` vale se a
/// junção é por prolongamento das retas (o recorte precisa checar os trechos novos).
#[derive(Debug, Clone, Copy)]
struct CorteDoCanto {
    ct: usize,
    x: Ponto3,
    ch: usize,
    prolongado: bool,
}

/// Corte pelo canto côncavo (regra 5b). `a` termina no canto e `b` começa nele; `mesmo` = é o
/// mesmo pedaço nos dois lados (anel inteiro). Procura, da ponta de `a` para trás e da de `b` para
/// frente, até [`JANELA_CANTO`], o primeiro par de trechos que se cruza. Sem cruzamento, prolonga o
/// último trecho de `a` e o primeiro de `b` como retas, se elas se cruzam com `X` a até
/// [`JANELA_PROLONGAMENTO`] de cada ponta (e `X` não fica atrás da cauda nem além de `b1`). No mesmo
/// pedaço, o trecho da cabeça tem de vir antes do da cauda.
fn corte_do_canto(a: &[Ponto3], b: &[Ponto3], mesmo: bool) -> Option<CorteDoCanto> {
    if a.len() < 2 || b.len() < 2 {
        return None;
    }
    for i in trechos_na_janela(a, true) {
        for j in trechos_na_janela(b, false) {
            if mesmo && j >= i {
                continue;
            }
            let (Some(&a0), Some(&a1), Some(&b0), Some(&b1)) =
                (a.get(i), a.get(i + 1), b.get(j), b.get(j + 1))
            else {
                continue;
            };
            if let Some((tau, sigma)) = parametros_de_cruzamento(a0, a1, b0, b1)
                && (0.0..=1.0).contains(&tau)
                && (0.0..=1.0).contains(&sigma)
            {
                return Some(CorteDoCanto {
                    ct: i,
                    x: interpola(a0, a1, tau),
                    ch: j + 1,
                    prolongado: false,
                });
            }
        }
    }
    let m = a.len().checked_sub(1)?;
    let (Some(&a0), Some(&a1), Some(&b0)) = (a.get(m.checked_sub(1)?), a.get(m), b.first()) else {
        return None;
    };
    let b1 = *b.get(1)?;
    let (tau, sigma) = parametros_de_cruzamento(a0, a1, b0, b1)?;
    let x = interpola(a0, a1, tau);
    // X pode cair além da ponta da cauda (τ > 1) ou dentro do último trecho dela (τ ≤ 1), e dentro do
    // primeiro trecho da cabeça (σ ≤ 1) ou antes de `b0` (σ ≤ 0). Espelho: `ct` e `ch`.
    if tau >= 0.0
        && sigma <= 1.0
        && distancia_planta(x, a1) <= JANELA_PROLONGAMENTO
        && distancia_planta(x, b0) <= JANELA_PROLONGAMENTO
    {
        let ct = if tau <= 1.0 { m - 1 } else { m };
        let ch = usize::from(sigma > 0.0);
        return Some(CorteDoCanto {
            ct,
            x,
            ch,
            prolongado: true,
        });
    }
    None
}

/// Visibilidade de um trecho novo da junção por prolongamento (regra 5b, opção A da r5): o segmento
/// de `u` até `v` tem a COTA da envoltória ≥ `z − 0,001` na ponta `u`, no meio e em `v`. O teste
/// lateral (H:V do trecho) não entra: na quina côncava reprova o trecho que vai até a quina
/// (r4, Conflito). Segmento nulo passa.
fn segmento_visivel(u: Ponto3, v: Ponto3, escavacao: &Tin) -> bool {
    let comprimento = distancia_planta(u, v);
    if comprimento <= tol::COMPRIMENTO {
        return true;
    }
    [u, interpola(u, v, 0.5), v].into_iter().all(|q| {
        escavacao
            .cota(q.xy())
            .is_some_and(|c| c >= q.z - TOL_COTA_LANCE)
    })
}

/// O prolongamento só vale se os dois trechos novos (da cauda até `X` e de `X` até a cabeça) passam
/// no teste de cota da envoltória (opção A da r5). Senão a junção cai na por proximidade (5c).
fn prolongamento_visivel(
    a: &PedacoBruto,
    b: &PedacoBruto,
    corte: CorteDoCanto,
    escavacao: &Tin,
) -> bool {
    let (Some(&tras), Some(&frente)) = (a.pontos.get(corte.ct), b.pontos.get(corte.ch)) else {
        return false;
    };
    segmento_visivel(tras, corte.x, escavacao) && segmento_visivel(corte.x, frente, escavacao)
}

/// Junção no canto côncavo (regra 5b). Para cada canto, o pedaço que termina nele e o que começa
/// nele (do mesmo rótulo) se juntam no ponto de encontro. O mesmo pedaço nos dois lados vira anel
/// com o ponto de encontro no começo e no fim. Junção por prolongamento só com os trechos novos
/// visíveis na envoltória (`escavacao`).
fn junta_nos_cantos(pedacos: &mut Vec<PedacoBruto>, escavacao: &Tin) {
    let mut cantos: Vec<usize> = pedacos.iter().filter_map(|p| p.fim_em).collect();
    cantos.sort_unstable();
    cantos.dedup();
    for q in cantos {
        let Some(a) = pedacos.iter().position(|p| p.fim_em == Some(q)) else {
            continue;
        };
        let Some(b) = pedacos.iter().position(|p| p.inicio_em == Some(q)) else {
            continue;
        };
        let (Some(pa), Some(pb)) = (pedacos.get(a).cloned(), pedacos.get(b).cloned()) else {
            continue;
        };
        let mesmo = a == b;
        let Some(corte) = corte_do_canto(&pa.pontos, &pb.pontos, mesmo) else {
            continue;
        };
        if corte.prolongado && !prolongamento_visivel(&pa, &pb, corte, escavacao) {
            continue;
        }
        if mesmo {
            if corte.ch > corte.ct {
                continue;
            }
            let mut meio = sem_repetidos(parte(&pa.pontos, corte.ch, corte.ct));
            while meio
                .first()
                .is_some_and(|p| distancia_planta(*p, corte.x) <= tol::COMPRIMENTO)
            {
                meio.remove(0);
            }
            while meio
                .last()
                .is_some_and(|p| distancia_planta(*p, corte.x) <= tol::COMPRIMENTO)
            {
                meio.pop();
            }
            let mut anel = vec![corte.x];
            anel.extend(meio);
            anel.push(corte.x);
            if anel.len() < 3 {
                continue;
            }
            if let Some(p) = pedacos.get_mut(a) {
                p.pontos = anel;
                p.inicio_em = None;
                p.fim_em = None;
                p.fechada = true;
            }
        } else {
            let mut pontos = parte(&pa.pontos, 0, corte.ct);
            pontos.push(corte.x);
            pontos.extend(parte(&pb.pontos, corte.ch, usize::MAX));
            let pontos = sem_repetidos(pontos);
            if pontos.len() < 2 {
                continue;
            }
            let novo = PedacoBruto {
                pontos,
                inicio_em: pa.inicio_em,
                fim_em: pb.fim_em,
                fechada: false,
            };
            if let Some(slot) = pedacos.get_mut(a) {
                *slot = novo;
            }
            pedacos.remove(b);
        }
    }
}

/// Recorte das corridas pela envoltória (regra 5) e saída ordenada (regra 6). Por grupo (patamar e
/// rótulo): pedaços visíveis, junção no canto côncavo (5b), junção por proximidade e anel (5c).
fn recortar_lances(corridas: &[CorridaDeLance], escavacao: &Tin) -> Vec<LinhaDeLance> {
    let mut grupos: Vec<(usize, ChaveLance, Vec<&CorridaDeLance>)> = Vec::new();
    for c in corridas.iter().filter(|c| !c.absorvida) {
        match grupos
            .iter_mut()
            .find(|(p, k, _)| *p == c.patamar && *k == c.chave)
        {
            Some((_, _, v)) => v.push(c),
            None => grupos.push((c.patamar, c.chave, vec![c])),
        }
    }

    let mut saida: Vec<(ChaveDeSaida, LinhaDeLance)> = Vec::new();
    for (patamar, chave, grupo) in &grupos {
        let (tipo, material, ordinal) = *chave;
        let anel = grupo.iter().any(|c| c.anel);
        let ordem = grupo.iter().map(|c| c.ordem).min().unwrap_or(0);
        let mut brutos: Vec<PedacoBruto> = Vec::new();
        for c in grupo {
            brutos.extend(pedacos_visiveis(c, escavacao));
        }
        junta_nos_cantos(&mut brutos, escavacao);
        let mut pedacos: Vec<(Vec<Ponto3>, bool)> = Vec::new();
        for bruto in brutos {
            if bruto.fechada {
                pedacos.push((bruto.pontos, true));
            } else {
                junta_ou_empilha(&mut pedacos, bruto.pontos);
            }
        }
        fecha_pedacos(&mut pedacos, anel);
        for (pontos, fechada) in pedacos {
            let chave_ordem = (
                *patamar,
                ordem_tipo(tipo),
                ordem_material(material),
                ordinal,
                ordem,
            );
            saida.push((
                chave_ordem,
                LinhaDeLance {
                    patamar: *patamar,
                    tipo,
                    material,
                    ordinal,
                    fechada,
                    pontos,
                },
            ));
        }
    }
    saida.sort_by_key(|(k, _)| *k);
    saida.into_iter().map(|(_, l)| l).collect()
}

/// Um raio montado: o regime, a linha 3D, o alcance (x do último ponto da face, em metros) e a direção
/// com que foi montado. A direção sai da mesma conta da linha: `RaioDaCava` a copia daqui, e não a
/// calcula de novo (Parte 1b, D19a: com duas contas, uma poderia errar sem que nada acusasse).
pub(crate) struct MontagemRaio {
    regime: Option<Regime>,
    linha: Vec<Ponto3>,
    alcance: f64,
    direcao: (f64, f64),
    /// Avisos que a montagem deste raio deu, ainda não registrados no vetor da cava (D21). Só o fecho
    /// do leque preenche (com rascunho); as arestas passam o vetor real e deixam vazio.
    avisos: Vec<AvisoCava>,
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
            direcao: dir,
            avisos: Vec::new(),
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
        direcao: dir,
        avisos: Vec::new(),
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::float_cmp)]
mod testes_lances {
    use super::*;
    use crate::parametros::Bermas;
    use civil_base::{Origem, Ponto2, Talude, TipoTalude};

    fn talude(hv_rocha: f64, hv_solo: f64) -> ParametrosLado {
        ParametrosLado {
            talude_rocha: Talude::novo(hv_rocha, TipoTalude::Corte, Material::Rocha).unwrap(),
            bermas_rocha: Bermas::NENHUMA,
            largura_transicao: 0.0,
            talude_solo: Talude::novo(hv_solo, TipoTalude::Corte, Material::Solo).unwrap(),
            bermas_solo: Bermas::NENHUMA,
            talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
        }
    }

    fn p3(x: f64, y: f64, z: f64) -> Ponto3 {
        Ponto3::novo(x, y, z)
    }

    /// (x do vértice, tipo, material, ordinal) de cada rótulo: o x identifica o vértice no teste.
    fn rotulos(
        pts: &[Ponto3],
        t: &ParametrosLado,
    ) -> Vec<(f64, TipoLinhaDeLance, Material, usize)> {
        rotulos_do_raio(pts, t)
            .iter()
            .map(|r| (r.ponto.x, r.tipo, r.material, r.ordinal))
            .collect()
    }

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9
    }

    #[test]
    fn l8a_rocha_e_solo_com_crista_e_pe() {
        // Talude rocha 0,25 e solo 1: (0,375;1,5) é trecho de rocha; (0,875;1,5)→(4,375;5) é solo.
        let linha = [
            p3(0.0, 0.0, 0.0),
            p3(0.375, 0.0, 1.5),
            p3(0.875, 0.0, 1.5),
            p3(4.375, 0.0, 5.0),
        ];
        let r = rotulos(&linha, &talude(0.25, 1.0));
        assert_eq!(r.len(), 2, "{r:?}");
        assert!(perto(r[0].0, 0.375) && r[0].1 == TipoLinhaDeLance::Crista);
        assert!(r[0].2 == Material::Rocha && r[0].3 == 1);
        assert!(perto(r[1].0, 0.875) && r[1].1 == TipoLinhaDeLance::Pe);
        assert!(r[1].2 == Material::Solo && r[1].3 == 1);
    }

    #[test]
    fn l8b_bermas_de_solo_com_ordinais_do_fundo_para_fora() {
        let linha = [
            p3(0.0, 0.0, 0.0),
            p3(2.0, 0.0, 2.0),
            p3(3.0, 0.0, 2.0),
            p3(5.0, 0.0, 4.0),
            p3(6.0, 0.0, 4.0),
            p3(7.0, 0.0, 5.0),
        ];
        let r = rotulos(&linha, &talude(0.25, 1.0));
        let esperado = [
            (2.0, TipoLinhaDeLance::Crista, Material::Solo, 1),
            (3.0, TipoLinhaDeLance::Pe, Material::Solo, 1),
            (5.0, TipoLinhaDeLance::Crista, Material::Solo, 2),
            (6.0, TipoLinhaDeLance::Pe, Material::Solo, 2),
        ];
        assert_eq!(r.len(), esperado.len(), "{r:?}");
        for (obtido, esp) in r.iter().zip(esperado.iter()) {
            assert!(perto(obtido.0, esp.0), "{r:?}");
            assert!(
                obtido.1 == esp.1 && obtido.2 == esp.2 && obtido.3 == esp.3,
                "{r:?}"
            );
        }
    }

    #[test]
    fn l8c_trecho_de_rocha_seguido_de_solo_gera_so_a_crista() {
        let linha = [p3(0.0, 0.0, 0.0), p3(0.375, 0.0, 1.5), p3(3.875, 0.0, 5.0)];
        let r = rotulos(&linha, &talude(0.25, 1.0));
        assert_eq!(r.len(), 1, "{r:?}");
        assert!(perto(r[0].0, 0.375) && r[0].1 == TipoLinhaDeLance::Crista);
        assert!(r[0].2 == Material::Rocha && r[0].3 == 1);
    }

    #[test]
    fn empate_de_material_e_solo() {
        // Talude de rocha igual ao de solo: o trecho de H:V 1 não tem material certo, vai para solo.
        let linha = [
            p3(0.0, 0.0, 0.0),
            p3(1.0, 0.0, 1.0),
            p3(2.0, 0.0, 1.0),
            p3(3.0, 0.0, 2.0),
        ];
        let r = rotulos(&linha, &talude(1.0, 1.0));
        assert!(!r.is_empty(), "{r:?}");
        assert!(r.iter().all(|x| x.2 == Material::Solo), "{r:?}");
    }

    #[test]
    fn material_pelo_hv_mais_proximo_e_empate_em_solo() {
        let t = talude(0.25, 1.0);
        assert!(material_do_lance(0.3, &t) == Material::Rocha);
        assert!(material_do_lance(0.9, &t) == Material::Solo);
        // Ponto médio exato entre 0,25 e 1,0: empate, vai para solo.
        assert!(material_do_lance(0.625, &t) == Material::Solo);
    }

    #[test]
    fn interpola_na_fracao_em_3d() {
        let m = interpola(p3(0.0, 0.0, 0.0), p3(4.0, 8.0, 2.0), 0.25);
        assert!(
            perto(m.x, 1.0) && perto(m.y, 2.0) && perto(m.z, 0.5),
            "{m:?}"
        );
    }

    #[test]
    fn normal_fica_a_direita_do_sentido() {
        // Trecho para +x: a direita é -y. Trecho para +y: a direita é +x.
        let (nx, ny) = normal_direita(p3(0.0, 0.0, 0.0), p3(3.0, 0.0, 0.0), 3.0);
        assert!(perto(nx, 0.0) && perto(ny, -1.0), "{nx} {ny}");
        let (nx, ny) = normal_direita(p3(0.0, 0.0, 0.0), p3(0.0, 4.0, 0.0), 4.0);
        assert!(perto(nx, 1.0) && perto(ny, 0.0), "{nx} {ny}");
    }

    #[test]
    fn trecho_dentro_da_tolerancia_de_cota_e_plano() {
        // Desnível de 0,05 mm (abaixo de tol::COMPRIMENTO = 0,1 mm) conta como plano: não cria rótulo.
        let linha = [
            p3(0.0, 0.0, 0.0),
            p3(1.0, 0.0, 0.0),
            p3(2.0, 0.0, 0.00005),
            p3(3.0, 0.0, 1.0),
        ];
        let r = rotulos(&linha, &talude(0.25, 1.0));
        assert_eq!(r.len(), 1, "{r:?}");
        assert!(
            perto(r[0].0, 2.0) && r[0].1 == TipoLinhaDeLance::Pe,
            "{r:?}"
        );
    }

    #[test]
    fn pe_quando_o_trecho_de_baixo_fica_mais_inclinado() {
        // Trecho de cima com H:V 1 e o de baixo com H:V 0,25 (mais inclinado): pé de rocha no vértice.
        let linha = [p3(0.0, 0.0, 0.0), p3(1.0, 0.0, 1.0), p3(1.25, 0.0, 2.0)];
        let r = rotulos(&linha, &talude(0.25, 1.0));
        assert_eq!(r.len(), 1, "{r:?}");
        assert!(
            perto(r[0].0, 1.0) && r[0].1 == TipoLinhaDeLance::Pe,
            "{r:?}"
        );
        assert!(r[0].2 == Material::Rocha && r[0].3 == 1, "{r:?}");
    }

    #[test]
    fn distancia_de_planta_ignora_a_cota() {
        let d = distancia_planta(p3(0.0, 0.0, 0.0), p3(3.0, 4.0, 100.0));
        assert!(perto(d, 5.0), "{d}");
    }

    #[test]
    fn comprimento_em_planta_ignora_a_cota() {
        let c = comprimento_em_planta(&[p3(0.0, 0.0, 0.0), p3(3.0, 4.0, 9.0), p3(3.0, 4.0, -2.0)]);
        assert!(perto(c, 5.0), "{c}");
    }

    #[test]
    fn une_fica_com_um_ponto_na_junção() {
        let mut atual = vec![p3(0.0, 0.0, 0.0), p3(1.0, 0.0, 0.0)];
        une(&mut atual, vec![p3(1.02, 0.0, 0.0), p3(2.0, 0.0, 0.0)]);
        assert_eq!(atual.len(), 3, "{atual:?}");
        assert!(
            perto(atual[1].x, 1.0) && perto(atual[2].x, 2.0),
            "{atual:?}"
        );
    }

    #[test]
    fn ordem_de_saida_crista_antes_de_pe_e_rocha_antes_de_solo() {
        assert!(ordem_tipo(TipoLinhaDeLance::Crista) < ordem_tipo(TipoLinhaDeLance::Pe));
        assert!(ordem_material(Material::Rocha) < ordem_material(Material::Solo));
    }

    /// Superfície plana z = a + b·x + c·y sobre [-1; 1]² (para o recorte).
    fn superficie(a: f64, b: f64, c: f64) -> Tin {
        let pts: Vec<Ponto3> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .map(|&(x, y)| Ponto3::novo(x, y, a + b * x + c * y))
            .collect();
        Tin::de_triangulos(
            Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
            &pts,
            &[[0, 1, 2], [0, 2, 3]],
        )
        .unwrap()
        .0
    }

    fn vertice(x: f64, y: f64, z: f64, hv_a: Option<f64>, hv_b: Option<f64>) -> VerticeLance {
        VerticeLance {
            ponto: p3(x, y, z),
            hv_a,
            hv_b,
        }
    }

    fn corrida(vertices: Vec<VerticeLance>) -> CorridaDeLance {
        CorridaDeLance {
            patamar: 0,
            chave: (TipoLinhaDeLance::Crista, Material::Solo, 1),
            ordem: 0,
            ultimo: vertices.len(),
            vertices,
            anel: false,
            absorvida: false,
            canto_fim: None,
            canto_ini: None,
        }
    }

    #[test]
    fn crista_quando_o_trecho_de_baixo_fica_um_pouco_mais_plano() {
        // H:V 1 em cima e 1,2 embaixo: crista (ganho de 0,2, abaixo de meio H:V).
        let linha = [p3(0.0, 0.0, 0.0), p3(1.0, 0.0, 1.0), p3(2.2, 0.0, 2.0)];
        let r = rotulos(&linha, &talude(0.25, 1.0));
        assert_eq!(r.len(), 1, "{r:?}");
        assert!(
            perto(r[0].0, 1.0) && r[0].1 == TipoLinhaDeLance::Crista,
            "{r:?}"
        );
        assert!(r[0].2 == Material::Solo && r[0].3 == 1, "{r:?}");
    }

    #[test]
    fn acrescenta_vertice_ignora_mesma_planta_e_guarda_o_hv() {
        let mut c = corrida(vec![vertice(0.0, 0.0, 0.0, None, None)]);
        acrescenta_vertice(&mut c, vertice(0.0, 0.0, 0.5, Some(0.5), None), 3);
        assert_eq!(c.vertices.len(), 1, "{:?}", c.vertices);
        assert_eq!(c.ultimo, 3);
        acrescenta_vertice(&mut c, vertice(1.0, 0.0, 1.0, Some(0.5), None), 4);
        assert_eq!(c.vertices.len(), 2, "{:?}", c.vertices);
        assert!(c.vertices.get(1).is_some_and(|v| v.hv_a == Some(0.5)));
        assert!(c.vertices.first().is_some_and(|v| v.ponto.x == 0.0));
        assert_eq!(c.ultimo, 4);
    }

    #[test]
    fn fecha_anel_troca_o_ultimo_repetido_pelo_primeiro() {
        let mut corridas = vec![corrida(vec![
            vertice(0.0, 0.0, 0.0, None, None),
            vertice(10.0, 0.0, 0.0, None, None),
            vertice(0.00005, 0.0, 0.0, None, None),
        ])];
        fecha_anel(&mut corridas, 0);
        let c = &corridas[0];
        assert_eq!(c.vertices.len(), 3, "{:?}", c.vertices);
        assert!(c.vertices.last().is_some_and(|v| v.ponto.x == 0.0));
        assert!(c.anel);

        let mut corridas = vec![corrida(vec![
            vertice(0.0, 0.0, 0.0, None, None),
            vertice(10.0, 0.0, 0.0, None, None),
        ])];
        fecha_anel(&mut corridas, 0);
        assert_eq!(corridas[0].vertices.len(), 3, "{:?}", corridas[0].vertices);
    }

    #[test]
    fn absorve_nao_repete_o_ponto_de_juncao() {
        let x = corrida(vec![
            vertice(0.0, 0.0, 0.0, None, None),
            vertice(5.0, 0.0, 0.0, None, None),
        ]);
        let y = corrida(vec![
            vertice(4.0, 0.0, 0.0, None, None),
            vertice(0.0, 0.0, 0.0, None, None),
        ]);
        let mut corridas = vec![x, y];
        absorve(&mut corridas, 0, 1);
        assert!(corridas[0].absorvida);
        assert!(corridas[1].anel);
        let xs: Vec<f64> = corridas[1].vertices.iter().map(|v| v.ponto.x).collect();
        assert_eq!(xs, vec![4.0, 0.0, 5.0]);
    }

    #[test]
    fn junta_ou_empilha_junta_ate_tres_centimetros_e_so_isso() {
        let mut pedacos = vec![(vec![p3(0.0, 0.0, 0.0), p3(1.0, 0.0, 0.0)], false)];
        junta_ou_empilha(&mut pedacos, vec![p3(1.02, 0.0, 0.0), p3(2.0, 0.0, 0.0)]);
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        assert_eq!(pedacos[0].0.len(), 3, "{pedacos:?}");

        let mut pedacos = vec![(vec![p3(0.0, 0.0, 0.0), p3(1.0, 0.0, 0.0)], false)];
        junta_ou_empilha(&mut pedacos, vec![p3(1.04, 0.0, 0.0), p3(2.0, 0.0, 0.0)]);
        assert_eq!(pedacos.len(), 2, "{pedacos:?}");
    }

    #[test]
    fn pedacos_amostram_a_cada_dez_centimetros_no_trecho_curto() {
        // Tenda com cume em x = 0,075 (cota 1,5 − |x − 0,075|). Linha em z = 1,46 de x = 0 a 0,15: visível
        // só em |x − 0,075| ≤ 0,041, uma janela de 8,2 cm no meio do trecho. A amostragem a cada 0,10 m
        // (trecho de 0,15 m, 2 passos, passo de 0,075 m) acha a janela; arredondar para baixo (1 passo)
        // só olha as pontas, que estão fora, e o pedaço some.
        let pts = [
            p3(0.075, -1.0, 1.5),
            p3(0.075, 1.0, 1.5),
            p3(-1.075, -1.0, 0.0),
            p3(-1.075, 1.0, 0.0),
            p3(1.925, -1.0, 0.0),
            p3(1.925, 1.0, 0.0),
        ];
        let tenda = Tin::de_triangulos(
            Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
            &pts,
            &[[2, 0, 1], [2, 1, 3], [0, 4, 5], [0, 5, 1]],
        )
        .unwrap()
        .0;
        let trecho = corrida(vec![
            vertice(0.0, 0.0, 1.46, None, None),
            vertice(0.15, 0.0, 1.46, None, None),
        ]);
        let pedacos = pedacos_visiveis(&trecho, &tenda);
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        let comp = comprimento_em_planta(&pedacos[0].pontos);
        assert!(comp > 0.080 && comp < 0.084, "{comp}");
    }

    #[test]
    fn recortar_junta_corridas_do_mesmo_grupo_com_pontas_a_menos_de_tres_centimetros() {
        // Duas corridas do mesmo rótulo, sem canto: a ponta de uma e a saída da outra a 2 cm viram
        // um pedaço só (5c); a 4 cm ficam em dois. O comprimento em planta de 0 a 1 m é 1 m.
        let plano = superficie(0.0, 0.0, 0.0);
        let linha = |x0: f64, x1: f64| {
            corrida(vec![
                vertice(x0, 0.0, 0.0, None, None),
                vertice(x1, 0.0, 0.0, None, None),
            ])
        };
        let junto = recortar_lances(&[linha(0.0, 0.5), linha(0.52, 1.0)], &plano);
        assert_eq!(junto.len(), 1, "{junto:?}");
        let comp = comprimento_em_planta(&junto[0].pontos);
        assert!((comp - 1.0).abs() < 1e-9, "{comp}");

        let separado = recortar_lances(&[linha(0.0, 0.5), linha(0.54, 1.0)], &plano);
        assert_eq!(separado.len(), 2, "{separado:?}");
    }

    #[test]
    fn fecha_pedacos_junta_pelas_pontas_so_no_anel() {
        let pedacos_base = || {
            vec![
                (vec![p3(0.0, 0.0, 0.0), p3(1.0, 0.0, 0.0)], false),
                (vec![p3(2.0, 0.0, 0.0), p3(0.02, 0.0, 0.0)], false),
            ]
        };
        let mut pedacos = pedacos_base();
        fecha_pedacos(&mut pedacos, true);
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        assert_eq!(pedacos[0].0.len(), 3, "{pedacos:?}");
        assert!(!pedacos[0].1, "{pedacos:?}");

        let mut pedacos = pedacos_base();
        fecha_pedacos(&mut pedacos, false);
        assert_eq!(pedacos.len(), 2, "{pedacos:?}");
    }

    #[test]
    fn fecha_pedacos_fecha_e_iguala_o_ultimo_ao_primeiro() {
        let mut pedacos = vec![(
            vec![p3(0.0, 0.0, 0.0), p3(1.0, 0.0, 0.0), p3(0.02, 0.0, 0.0)],
            false,
        )];
        fecha_pedacos(&mut pedacos, true);
        let (pontos, fechada) = &pedacos[0];
        assert!(*fechada);
        assert!(pontos.last().is_some_and(|q| q.x == 0.0));
    }

    #[test]
    fn visivel_pelo_lado_de_dentro_e_pelo_de_fora() {
        let normal = (0.0, -1.0);
        let p = p3(0.0, 0.0, 0.0);
        // z = -100·y: o lado de fora (y = -0,01) sobe a 1 m; o de dentro (y = +0,01) desce a 1 m.
        let dentro_falha = superficie(0.0, 0.0, -100.0);
        assert!(!visivel_no_recorte(
            p,
            normal,
            Some(2.0),
            Some(2.0),
            &dentro_falha
        ));
        assert!(visivel_no_recorte(
            p,
            normal,
            None,
            Some(2.0),
            &dentro_falha
        ));
        // z = +100·y: o lado de fora desce; o de dentro sobe.
        let fora_falha = superficie(0.0, 0.0, 100.0);
        assert!(!visivel_no_recorte(
            p,
            normal,
            Some(2.0),
            Some(2.0),
            &fora_falha
        ));
        assert!(visivel_no_recorte(p, normal, Some(2.0), None, &fora_falha));
    }

    #[test]
    fn visivel_com_folga_e_subida_de_um_centimetro_por_hv() {
        // z = -0,38·y: o lado de fora sobe 0,0038 m. Com H:V 2, a subida é 0,005 m e a folga 0,00125 m:
        // exige 0,00375 m, e passa. Sem folga (0,005) ou com subida = 0,01·2, não passaria.
        let tin = superficie(0.0, 0.0, -0.38);
        assert!(visivel_no_recorte(
            p3(0.0, 0.0, 0.0),
            (0.0, -1.0),
            None,
            Some(2.0),
            &tin
        ));
    }

    #[test]
    fn pedacos_de_corrida_com_dois_vertices_e_ultimo_ponto_certo() {
        let plano = superficie(0.0, 0.0, 0.0);
        let c = corrida(vec![
            vertice(0.0, 0.0, 0.0, None, None),
            vertice(0.1, 0.0, 0.0, None, None),
        ]);
        let pedacos: Vec<Vec<Ponto3>> = pedacos_visiveis(&c, &plano)
            .into_iter()
            .map(|p| p.pontos)
            .collect();
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        let pontos = &pedacos[0];
        assert_eq!(pontos.len(), 2, "{pontos:?}");
        assert!(pontos.last().is_some_and(|q| perto(q.x, 0.1)), "{pontos:?}");
    }

    #[test]
    fn pedacos_acham_a_fronteira_por_bissecao() {
        // z = 1,2 - 100·x: visível até x = 0,01201 (cota ≥ z − 0,001). A amostra do fim (x = 0,025) é
        // invisível; a fronteira sai por bisseção, a até 1 mm do limite, sempre do lado visível.
        let tin = superficie(1.2, -100.0, 0.0);
        let c = corrida(vec![
            vertice(0.0, 0.0, 0.0, None, None),
            vertice(0.025, 0.0, 0.0, None, None),
        ]);
        let pedacos: Vec<Vec<Ponto3>> = pedacos_visiveis(&c, &tin)
            .into_iter()
            .map(|p| p.pontos)
            .collect();
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        assert!(
            pedacos[0]
                .last()
                .is_some_and(|q| q.x <= 0.01201 && q.x >= 0.01101),
            "{pedacos:?}"
        );
    }

    #[test]
    fn pedacos_usam_o_hv_do_vertice_mais_proximo() {
        // Trecho de (0;0) a (0,1;0). Primeira metade com a do vértice A (H:V 2 no lado de fora);
        // com z = 100·y o lado de fora desce, então a metade inicial fica oculta e o pedaço começa depois.
        let tin = superficie(0.0, 0.0, 100.0);
        let c = corrida(vec![
            vertice(0.0, 0.0, 0.0, None, Some(2.0)),
            vertice(0.1, 0.0, 0.0, None, None),
        ]);
        let pedacos: Vec<Vec<Ponto3>> = pedacos_visiveis(&c, &tin)
            .into_iter()
            .map(|p| p.pontos)
            .collect();
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        assert!(
            pedacos[0].first().is_some_and(|q| q.x >= 0.04),
            "{pedacos:?}"
        );
    }

    fn corrida_com_canto(
        vertices: Vec<VerticeLance>,
        ini: Option<usize>,
        fim: Option<usize>,
    ) -> CorridaDeLance {
        let mut c = corrida(vertices);
        c.canto_ini = ini;
        c.canto_fim = fim;
        c
    }

    fn corte_xy(pontos: &[(f64, f64)]) -> Vec<Ponto3> {
        pontos.iter().map(|&(x, y)| p3(x, y, 0.0)).collect()
    }

    #[test]
    fn parametros_de_cruzamento_acha_tau_e_sigma() {
        let (tau, sigma) = parametros_de_cruzamento(
            p3(0.0, 0.0, 0.0),
            p3(2.0, 0.0, 0.0),
            p3(1.0, -1.0, 0.0),
            p3(1.0, 1.0, 0.0),
        )
        .unwrap();
        assert!(perto(tau, 0.5) && perto(sigma, 0.5), "{tau} {sigma}");
        // Assimétrico: τ = 1/4 no primeiro trecho, σ = 1/3 no segundo.
        let (tau, sigma) = parametros_de_cruzamento(
            p3(0.0, 0.0, 0.0),
            p3(4.0, 0.0, 0.0),
            p3(1.0, -1.0, 0.0),
            p3(1.0, 2.0, 0.0),
        )
        .unwrap();
        assert!(perto(tau, 0.25) && perto(sigma, 1.0 / 3.0), "{tau} {sigma}");
    }

    #[test]
    fn parametros_de_cruzamento_recusa_paralelas_e_trecho_nulo() {
        assert!(
            parametros_de_cruzamento(
                p3(0.0, 0.0, 0.0),
                p3(2.0, 0.0, 0.0),
                p3(0.0, 1.0, 0.0),
                p3(2.0, 1.0, 0.0)
            )
            .is_none()
        );
        assert!(
            parametros_de_cruzamento(
                p3(0.0, 0.0, 0.0),
                p3(0.0, 0.0, 0.0),
                p3(1.0, -1.0, 0.0),
                p3(1.0, 1.0, 0.0)
            )
            .is_none()
        );
    }

    #[test]
    fn trechos_na_janela_para_em_um_metro_de_comprimento() {
        let pontos = corte_xy(&[(0.0, 0.0), (0.6, 0.0), (1.2, 0.0), (1.8, 0.0)]);
        assert_eq!(trechos_na_janela(&pontos, true), vec![2, 1]);
        assert_eq!(trechos_na_janela(&pontos, false), vec![0, 1]);
    }

    #[test]
    fn corte_do_canto_cruzamento_dentro_dos_dois_trechos() {
        let a = corte_xy(&[(3.0, 0.5), (1.0, 0.5)]);
        let b = corte_xy(&[(2.0, 0.0), (2.0, 2.0)]);
        let corte = corte_do_canto(&a, &b, false).unwrap();
        assert_eq!(corte.ct, 0);
        assert_eq!(corte.ch, 1);
        assert!(perto(corte.x.x, 2.0) && perto(corte.x.y, 0.5), "{corte:?}");
    }

    #[test]
    fn corte_do_canto_prolonga_as_retas_com_tau_no_trecho() {
        // X = (2; 0,5) cai dentro do último trecho de `a` (τ = 0,952, a 0,05 da ponta): a cauda fica
        // até o trecho, sem a ponta. `b0` também está a 0,05 de X (janela de 0,10 m).
        let a = corte_xy(&[(3.0, 0.5), (1.95, 0.5)]);
        let b = corte_xy(&[(2.0, 0.55), (2.0, 3.0)]);
        let corte = corte_do_canto(&a, &b, false).unwrap();
        assert_eq!(corte.ct, 0, "{corte:?}");
        assert_eq!(corte.ch, 0, "{corte:?}");
        assert!(corte.prolongado, "{corte:?}");
        assert!(perto(corte.x.x, 2.0) && perto(corte.x.y, 0.5), "{corte:?}");
    }

    #[test]
    fn corte_do_canto_prolonga_alem_da_ponta_da_cauda() {
        // X = (0,5; 0,5) está além da ponta de `a` (τ = 1,02, a 0,05 da ponta): a cauda inteira fica.
        let a = corte_xy(&[(3.0, 0.5), (0.55, 0.5)]);
        let b = corte_xy(&[(0.5, 0.55), (0.5, 3.0)]);
        let corte = corte_do_canto(&a, &b, false).unwrap();
        assert_eq!(corte.ct, 1, "{corte:?}");
        assert_eq!(corte.ch, 0, "{corte:?}");
        assert!(perto(corte.x.x, 0.5) && perto(corte.x.y, 0.5), "{corte:?}");
    }

    #[test]
    fn corte_do_canto_prolonga_com_x_no_primeiro_trecho_da_cabeca() {
        // X = (2; 0,5) cai além da ponta de `a` (τ = 1,05) e dentro do primeiro trecho de `b` (σ = 0,33):
        // a cabeça começa em X e segue por `b1` (ch = 1), sem `b0`. Caso do parecer r2, M-1.
        let a = corte_xy(&[(3.0, 0.5), (2.05, 0.5)]);
        let b = corte_xy(&[(2.0, 0.45), (2.0, 0.6)]);
        let corte = corte_do_canto(&a, &b, false).unwrap();
        assert_eq!(corte.ct, 1, "{corte:?}");
        assert_eq!(corte.ch, 1, "{corte:?}");
        assert!(corte.prolongado, "{corte:?}");
        assert!(perto(corte.x.x, 2.0) && perto(corte.x.y, 0.5), "{corte:?}");
    }

    #[test]
    fn corte_do_canto_recusa_cruzamento_com_tau_negativo() {
        // A reta de `b` cruza `a` em (3,2; 0,5), atrás da ponta inicial de `a` (τ = −0,4): nem cruzamento
        // nem prolongamento valem.
        let a = corte_xy(&[(3.0, 0.5), (2.5, 0.5)]);
        let b = corte_xy(&[(3.2, 0.0), (3.2, 2.0)]);
        assert!(corte_do_canto(&a, &b, false).is_none());
    }

    #[test]
    fn corte_do_canto_recusa_cruzamento_fora_do_trecho_da_cabeca() {
        // A reta de `b` cruza `a` em (2; 0,5), mas `b` (σ = 2,5) não chega lá e a reta não cabe no prolongamento.
        let a = corte_xy(&[(3.0, 0.5), (1.0, 0.5)]);
        let b = corte_xy(&[(2.0, 0.0), (2.0, 0.2)]);
        assert!(corte_do_canto(&a, &b, false).is_none());
    }

    #[test]
    fn corte_do_canto_recusa_prolongamento_alem_de_dez_centimetros() {
        // O encontro (1,7; 0,5) está a 0,15 m da ponta de `a`: fora da janela de 0,10 m (a de 1,0 m aceitaria).
        let a = corte_xy(&[(3.0, 0.5), (1.85, 0.5)]);
        let b = corte_xy(&[(1.7, 0.55), (1.7, 3.0)]);
        assert!(corte_do_canto(&a, &b, false).is_none());
    }

    #[test]
    fn corte_do_canto_recusa_encontro_atras_do_ultimo_trecho() {
        // A reta de `b` cruza `a` em (2,52; 0,5), atrás do começo do último trecho (τ = −0,4, a 0,07 da
        // ponta): só o τ ≥ 0 recusa, a janela não.
        let a = corte_xy(&[(2.5, 0.5), (2.45, 0.5)]);
        let b = corte_xy(&[(2.52, 0.55), (2.52, 3.0)]);
        assert!(corte_do_canto(&a, &b, false).is_none());
    }

    #[test]
    fn corte_do_canto_mesmo_pedaco_guarda_o_trecho_entre_os_cruzamentos() {
        // U fechado em X = (2; 0,5): a cabeça cruza no trecho 0 e a cauda no trecho 3.
        let pedaco = corte_xy(&[(2.0, 0.0), (2.0, 2.0), (4.0, 2.0), (4.0, 0.5), (1.0, 0.5)]);
        let corte = corte_do_canto(&pedaco, &pedaco, true).unwrap();
        assert_eq!(corte.ct, 3, "{corte:?}");
        assert_eq!(corte.ch, 1, "{corte:?}");
        assert!(perto(corte.x.x, 2.0) && perto(corte.x.y, 0.5), "{corte:?}");
    }

    #[test]
    fn junta_nos_cantos_une_dois_pedacos_pelo_encontro_uma_vez() {
        let a = PedacoBruto {
            pontos: corte_xy(&[(3.0, 0.5), (1.95, 0.5)]),
            inicio_em: Some(3),
            fim_em: Some(7),
            fechada: false,
        };
        let b = PedacoBruto {
            pontos: corte_xy(&[(2.0, 0.55), (2.0, 3.0)]),
            inicio_em: Some(7),
            fim_em: Some(9),
            fechada: false,
        };
        let mut pedacos = vec![a, b];
        junta_nos_cantos(&mut pedacos, &envoltoria_plana(0.0));
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        let unido = &pedacos[0];
        assert_eq!(unido.pontos.len(), 4, "{unido:?}");
        assert!(
            perto(unido.pontos[1].x, 2.0) && perto(unido.pontos[1].y, 0.5),
            "{unido:?}"
        );
        assert!(!unido.fechada);
        assert_eq!((unido.inicio_em, unido.fim_em), (Some(3), Some(9)));
    }

    #[test]
    fn junta_nos_cantos_mesmo_pedaco_vira_anel_com_o_encontro_no_inicio_e_no_fim() {
        let u = PedacoBruto {
            pontos: corte_xy(&[(2.0, 0.0), (2.0, 2.0), (4.0, 2.0), (4.0, 0.5), (1.0, 0.5)]),
            inicio_em: Some(5),
            fim_em: Some(5),
            fechada: false,
        };
        let mut pedacos = vec![u];
        junta_nos_cantos(&mut pedacos, &envoltoria_plana(0.0));
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        let anel = &pedacos[0];
        assert!(anel.fechada, "{anel:?}");
        assert_eq!(anel.pontos.len(), 5, "{anel:?}");
        assert!(
            perto(anel.pontos[0].x, 2.0) && perto(anel.pontos[0].y, 0.5),
            "{anel:?}"
        );
        assert!(
            anel.pontos
                .last()
                .is_some_and(|q| perto(q.x, 2.0) && perto(q.y, 0.5)),
            "{anel:?}"
        );
    }

    /// Envoltória plana na cota `z`, cobrindo (−5; 5)² em planta.
    fn envoltoria_plana(z: f64) -> Tin {
        let pts: Vec<Ponto3> = [(-5.0, -5.0), (5.0, -5.0), (5.0, 5.0), (-5.0, 5.0)]
            .iter()
            .map(|&(x, y)| Ponto3::novo(x, y, z))
            .collect();
        Tin::de_triangulos(
            Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
            &pts,
            &[[0, 1, 2], [0, 2, 3]],
        )
        .unwrap()
        .0
    }

    fn pedaco_z(
        pontos: &[(f64, f64)],
        z: f64,
        fim_em: Option<usize>,
        inicio_em: Option<usize>,
    ) -> PedacoBruto {
        PedacoBruto {
            pontos: pontos.iter().map(|&(x, y)| p3(x, y, z)).collect(),
            inicio_em,
            fim_em,
            fechada: false,
        }
    }

    #[test]
    fn junta_nos_cantos_so_prolonga_com_os_trechos_novos_visiveis() {
        // Mesmo caso do M-1: o prolongamento de 0,05 m de cada lado (Y = (2; 0,5)). Com a envoltória em
        // 1,5, os trechos novos estão em cima dela e a junção vale; com a envoltória em 0, ficam escondidos
        // e os dois pedaços continuam separados (a junção cai na por proximidade, 5c).
        let a = || pedaco_z(&[(3.0, 0.5), (2.05, 0.5)], 1.5, Some(7), None);
        let b = || pedaco_z(&[(2.0, 0.45), (2.0, 0.6)], 1.5, None, Some(7));
        let mut visivel = vec![a(), b()];
        junta_nos_cantos(&mut visivel, &envoltoria_plana(1.5));
        assert_eq!(visivel.len(), 1, "{visivel:?}");

        let mut escondido = vec![a(), b()];
        junta_nos_cantos(&mut escondido, &envoltoria_plana(0.0));
        assert_eq!(escondido.len(), 2, "{escondido:?}");
    }

    /// Envoltória triangulada por `pts` (x; y; z) e `tris`.
    fn envoltoria_de(pts: &[(f64, f64, f64)], tris: &[[u32; 3]]) -> Tin {
        let pontos: Vec<Ponto3> = pts.iter().map(|&(x, y, z)| Ponto3::novo(x, y, z)).collect();
        Tin::de_triangulos(Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(), &pontos, tris)
            .unwrap()
            .0
    }

    /// Par do canto do teste de prolongamento: cauda em (2,05; 0,5), cabeça de (2; 0,45) a (2; 0,6), cota 1,5.
    fn par_do_canto_com_cauda() -> Vec<PedacoBruto> {
        vec![
            pedaco_z(&[(3.0, 0.5), (2.05, 0.5)], 1.5, Some(7), None),
            pedaco_z(&[(2.0, 0.45), (2.0, 0.6)], 1.5, None, Some(7)),
        ]
    }

    #[test]
    fn junta_nos_cantos_nao_une_se_so_o_trecho_da_cauda_esta_escondido() {
        // Envoltória z = 3,5 − x: em X (x = 2) a cota é 1,5 e em (2,05; 0,5) é 1,45 (escondido). Só o
        // trecho tras→X está escondido; o X→cabeça (todo em x = 2) passa. Sem olhar o 1º trecho, une.
        let envoltoria = envoltoria_de(
            &[
                (-5.0, -5.0, 8.5),
                (5.0, -5.0, -1.5),
                (5.0, 5.0, -1.5),
                (-5.0, 5.0, 8.5),
            ],
            &[[0, 1, 2], [0, 2, 3]],
        );
        let mut pedacos = par_do_canto_com_cauda();
        junta_nos_cantos(&mut pedacos, &envoltoria);
        assert_eq!(pedacos.len(), 2, "{pedacos:?}");
    }

    #[test]
    fn junta_nos_cantos_nao_une_se_so_o_trecho_da_cabeca_esta_escondido() {
        // Envoltória z = 2 − y: o trecho tras→X fica em y = 0,5 (cota 1,5) e passa; o X→cabeça vai até
        // y = 0,6 (cotas 1,45 e 1,4, escondidas). Sem olhar o 2º trecho, une.
        let envoltoria = envoltoria_de(
            &[
                (-5.0, -5.0, 7.0),
                (5.0, -5.0, 7.0),
                (5.0, 5.0, -3.0),
                (-5.0, 5.0, -3.0),
            ],
            &[[0, 1, 2], [0, 2, 3]],
        );
        let mut pedacos = par_do_canto_com_cauda();
        junta_nos_cantos(&mut pedacos, &envoltoria);
        assert_eq!(pedacos.len(), 2, "{pedacos:?}");
    }

    #[test]
    fn junta_nos_cantos_nao_une_se_o_meio_do_trecho_novo_esta_escondido() {
        // Vale pontual em (2,025; 0,5), cota 1,0, no meio do trecho tras→X; as pontas (2,05; 0,5) e X
        // têm cota 1,5. Sem o ponto do meio, o trecho novo passaria e a junção sairia.
        let envoltoria = envoltoria_de(
            &[
                (1.9, 0.4, 1.5),
                (2.1, 0.4, 1.5),
                (2.1, 0.5, 1.5),
                (2.05, 0.5, 1.5),
                (2.025, 0.5, 1.0),
                (2.0, 0.5, 1.5),
                (1.9, 0.5, 1.5),
                (2.1, 0.7, 1.5),
                (1.9, 0.7, 1.5),
            ],
            &[
                [0, 1, 2],
                [0, 2, 3],
                [0, 3, 4],
                [0, 4, 5],
                [0, 5, 6],
                [8, 6, 5],
                [8, 5, 4],
                [8, 4, 3],
                [8, 3, 2],
                [8, 2, 7],
            ],
        );
        let mut pedacos = par_do_canto_com_cauda();
        junta_nos_cantos(&mut pedacos, &envoltoria);
        assert_eq!(pedacos.len(), 2, "{pedacos:?}");
    }

    #[test]
    fn junta_nos_cantos_nao_une_com_encontro_fora_da_envoltoria() {
        // Envoltória só até x = 1,99: X (x = 2) está fora dela, sem cota. A junção por prolongamento
        // não vale e os pedaços ficam separados.
        let envoltoria = envoltoria_de(
            &[
                (-5.0, -5.0, 1.5),
                (1.99, -5.0, 1.5),
                (1.99, 5.0, 1.5),
                (-5.0, 5.0, 1.5),
            ],
            &[[0, 1, 2], [0, 2, 3]],
        );
        let mut pedacos = par_do_canto_com_cauda();
        junta_nos_cantos(&mut pedacos, &envoltoria);
        assert_eq!(pedacos.len(), 2, "{pedacos:?}");
    }

    #[test]
    fn junta_nos_cantos_tira_repetido_no_encontro_no_vertice() {
        // O cruzamento cai exatamente no vértice (2; 0,5) da cauda (τ = 0): sem tirar o repetido, o
        // pedaço unido teria dois pontos iguais em X.
        let a = PedacoBruto {
            pontos: corte_xy(&[(4.0, 0.5), (2.0, 0.5), (1.0, 0.5)]),
            inicio_em: Some(1),
            fim_em: Some(3),
            fechada: false,
        };
        let b = PedacoBruto {
            pontos: corte_xy(&[(2.0, 0.0), (2.0, 2.0)]),
            inicio_em: Some(3),
            fim_em: Some(4),
            fechada: false,
        };
        let mut pedacos = vec![a, b];
        junta_nos_cantos(&mut pedacos, &envoltoria_plana(0.0));
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        let unido = &pedacos[0];
        assert_eq!(unido.pontos.len(), 3, "{unido:?}");
        assert!(
            unido
                .pontos
                .windows(2)
                .all(|w| distancia_planta(w[0], w[1]) > tol::COMPRIMENTO),
            "{unido:?}"
        );
    }

    #[test]
    fn sem_repetidos_tira_ponto_a_menos_de_um_decimo_de_milimetro() {
        let pontos = corte_xy(&[(0.0, 0.0), (0.0, 0.00005), (1.0, 0.0)]);
        let limpos = sem_repetidos(pontos);
        assert_eq!(limpos.len(), 2, "{limpos:?}");
    }

    #[test]
    fn fecha_pedacos_nao_junta_anel_ja_fechado_a_pedaco_aberto() {
        let anel = corte_xy(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 0.0)]);
        let aberto = corte_xy(&[(0.5, 0.0), (0.01, 0.0)]);
        let mut pedacos = vec![(anel, true), (aberto, false)];
        fecha_pedacos(&mut pedacos, true);
        assert_eq!(pedacos.len(), 2, "{pedacos:?}");
        assert!(pedacos[0].1, "{pedacos:?}");
        assert!(!pedacos[1].1, "{pedacos:?}");
    }

    #[test]
    fn bissecao_acha_a_fronteira_a_um_milimetro_do_lado_visivel() {
        // z = 1,2 − 100·x: visível até x = 0,01201. A bisseção devolve o ponto visível do fim do intervalo.
        let tin = superficie(1.2, -100.0, 0.0);
        let c = corrida(vec![
            vertice(0.0, 0.0, 0.0, None, None),
            vertice(0.025, 0.0, 0.0, None, None),
        ]);
        let trechos = trechos_da_corrida(&c).unwrap();
        let ponto = fronteira(&trechos, 1.0, 0.0, &tin).unwrap();
        assert!(ponto.x <= 0.01201 + 1e-12, "{ponto:?}");
        assert!(ponto.x >= 0.01201 - TOL_BISSECAO - 1e-12, "{ponto:?}");
    }

    #[test]
    fn pedaco_leva_o_vertice_original_do_meio() {
        let plano = superficie(0.0, 0.0, 0.0);
        let c = corrida(vec![
            vertice(0.0, 0.0, 0.0, None, None),
            vertice(0.1, 0.0, 0.0, None, None),
            vertice(0.2, 0.0, 0.0, None, None),
        ]);
        let pedacos = pedacos_visiveis(&c, &plano);
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        assert_eq!(pedacos[0].pontos.len(), 3, "{pedacos:?}");
        assert!(perto(pedacos[0].pontos[1].x, 0.1), "{pedacos:?}");
    }

    #[test]
    fn pedacos_visiveis_passam_os_cantos_da_corrida_ao_primeiro_e_ao_ultimo() {
        let plano = superficie(0.0, 0.0, 0.0);
        let c = corrida_com_canto(
            vec![
                vertice(0.0, 0.0, 0.0, None, None),
                vertice(0.1, 0.0, 0.0, None, None),
                vertice(0.2, 0.0, 0.0, None, None),
            ],
            Some(4),
            Some(6),
        );
        let pedacos = pedacos_visiveis(&c, &plano);
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        assert_eq!(pedacos[0].inicio_em, Some(4));
        assert_eq!(pedacos[0].fim_em, Some(6));
    }

    #[test]
    fn pedaco_menor_que_um_centimetro_sai_e_o_de_um_centimetro_e_meio_fica() {
        // Superfície em tenda: cota = 1,5 − |x − 0,5| ao longo de y = 0 (talude 1:1 dos dois lados).
        let pts = [
            p3(0.5, -1.0, 1.5),
            p3(0.5, 1.0, 1.5),
            p3(-1.0, -1.0, 0.0),
            p3(-1.0, 1.0, 0.0),
            p3(2.0, -1.0, 0.0),
            p3(2.0, 1.0, 0.0),
        ];
        let tenda = Tin::de_triangulos(
            Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
            &pts,
            &[[2, 0, 1], [2, 1, 3], [0, 4, 5], [0, 5, 1]],
        )
        .unwrap()
        .0;
        // z = 1,5: só |x − 0,5| ≤ 0,001 é visível (pedaço de 2 mm, sai).
        let fino = corrida(vec![
            vertice(0.0, 0.0, 1.5, None, None),
            vertice(1.0, 0.0, 1.5, None, None),
        ]);
        assert!(pedacos_visiveis(&fino, &tenda).is_empty());
        // z = 1,49: |x − 0,5| ≤ 0,011 é visível (pedaço de 2,2 cm, fica).
        let largo = corrida(vec![
            vertice(0.0, 0.0, 1.49, None, None),
            vertice(1.0, 0.0, 1.49, None, None),
        ]);
        let pedacos = pedacos_visiveis(&largo, &tenda);
        assert_eq!(pedacos.len(), 1, "{pedacos:?}");
        let comp = comprimento_em_planta(&pedacos[0].pontos);
        assert!(comp > 0.021 && comp < 0.023, "{comp}");
    }

    #[test]
    fn ligar_lances_quebra_a_ligacao_com_raio_vazio_no_meio() {
        let talude = talude(0.25, 1.0);
        let l = vec![p3(0.0, 0.0, 0.0), p3(0.375, 0.0, 1.5), p3(0.875, 0.0, 1.5)];
        // Dois raios cheios com o mesmo rótulo, separados por raio vazio: duas corridas.
        let separados = vec![
            Some(l.clone()),
            Some(Vec::new()),
            Some(l.clone()),
            Some(Vec::new()),
        ];
        assert_eq!(ligar_lances(0, &separados, &talude).len(), 2);
        // Sem o vazio no meio, o rótulo segue: uma corrida.
        let seguidos = vec![Some(l.clone()), Some(l.clone()), Some(Vec::new())];
        assert_eq!(ligar_lances(0, &seguidos, &talude).len(), 1);
    }

    #[test]
    fn ligar_lances_marca_o_canto_concavo_nas_duas_corridas() {
        let talude = talude(0.25, 1.0);
        let l = vec![p3(0.0, 0.0, 0.0), p3(0.375, 0.0, 1.5), p3(0.875, 0.0, 1.5)];
        // Marcador de canto côncavo (None) no índice 1: a corrida que chega termina em 1; a que sai começa em 1.
        let seq = vec![Some(l.clone()), None, Some(l.clone()), Some(Vec::new())];
        let corridas = ligar_lances(0, &seq, &talude);
        assert_eq!(corridas.len(), 2, "{corridas:?}");
        assert_eq!(corridas[0].canto_fim, Some(1), "{corridas:?}");
        assert_eq!(corridas[0].canto_ini, None, "{corridas:?}");
        assert_eq!(corridas[1].canto_ini, Some(1), "{corridas:?}");
        assert_eq!(corridas[1].canto_fim, None, "{corridas:?}");
    }

    #[test]
    fn absorve_no_fecho_repassa_o_canto_do_fim_da_corrida_absorvida() {
        let talude = talude(0.25, 1.0);
        let l = vec![p3(0.0, 0.0, 0.0), p3(0.375, 0.0, 1.5), p3(0.875, 0.0, 1.5)];
        // Anel: a corrida do começo (sem canto antes) termina no marcador 1; a do fim começa ali.
        let seq = vec![Some(l.clone()), None, Some(l.clone()), Some(l.clone())];
        let corridas = ligar_lances(0, &seq, &talude);
        assert_eq!(corridas.len(), 1, "{corridas:?}");
        assert!(corridas[0].anel, "{corridas:?}");
        assert_eq!(corridas[0].canto_ini, Some(1), "{corridas:?}");
        assert_eq!(corridas[0].canto_fim, Some(1), "{corridas:?}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::float_cmp)]
mod testes_ingreme {
    use super::*;
    use crate::parametros::Bermas;
    use civil_base::{Origem, Talude, TipoTalude, tol};
    use std::cell::RefCell;

    /// Talude de I: solo H:V 1, rocha com `hv_rocha`, bermas de solo 2 x 1 (só o H:V importa aqui).
    fn lado(hv_rocha: f64) -> ParametrosLado {
        ParametrosLado {
            talude_rocha: Talude::novo(hv_rocha, TipoTalude::Corte, Material::Rocha).unwrap(),
            bermas_rocha: Bermas::NENHUMA,
            largura_transicao: 0.0,
            talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
            bermas_solo: Bermas {
                altura: 2.0,
                largura: 1.0,
            },
            talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
        }
    }

    fn ctx<'a>(escala: f64, talude: &'a ParametrosLado) -> ContextoExtras<'a> {
        ContextoExtras { escala, talude }
    }

    fn p3(x: f64, y: f64, z: f64) -> Ponto3 {
        Ponto3::novo(x, y, z)
    }

    fn mesmo_ponto(p: Ponto3, q: Ponto3) -> bool {
        (p.x - q.x).abs() <= 1e-12 && (p.y - q.y).abs() <= 1e-12 && (p.z - q.z).abs() <= 1e-12
    }

    fn tris_iguais(a: &[[Ponto3; 3]], b: &[[Ponto3; 3]]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(x, y)| x.iter().zip(y).all(|(p, q)| mesmo_ponto(*p, *q)))
    }

    /// Raio com prefixo: `A(t) = (2+t, 0, 0)` pé, `B(t) = (4+t, 0, 2)` crista só quando `t > 0`
    /// (há o ponto `E` depois dele). Para `t <= 0` o raio acaba em `B`, sem rótulo.
    fn raio_prefixo(t: f64) -> Vec<Ponto3> {
        let mut v = vec![
            p3(0.0, 0.0, 0.0),
            p3(2.0 + t, 0.0, 0.0),
            p3(4.0 + t, 0.0, 2.0),
        ];
        if t > 0.0 {
            v.push(p3(5.0 + t, 0.0, 2.0));
        }
        v
    }

    /// Mudança sem prefixo: talude de solo (H:V 1) para `t < 0` e de rocha (H:V 0,25) para `t >= 0`.
    fn raio_troca(t: f64) -> Vec<Ponto3> {
        let bx = if t < 0.0 { 4.0 } else { 2.5 };
        vec![
            p3(0.0, 0.0, 0.0),
            p3(2.0, 0.0, 0.0),
            p3(bx, 0.0, 2.0),
            p3(bx + 3.0, 0.0, 2.0),
        ]
    }

    /// Crista e pé afloram juntos em `t = 0`: para `t <= 0` o raio é plano; para `t > 0` sobe um
    /// talude de H:V 1 (crista em `B`, pé em `A`, nesta ordem ao longo do raio). Tudo anda com `t`.
    fn raio_crista_e_pe(t: f64) -> Vec<Ponto3> {
        if t <= 0.0 {
            return vec![p3(t, 0.0, 0.0), p3(6.0 + t, 0.0, 0.0)];
        }
        vec![
            p3(t, 0.0, 0.0),
            p3(2.0 + t, 0.0, 2.0),
            p3(3.0 + t, 0.0, 2.0),
            p3(5.0 + t, 0.0, 4.0),
        ]
    }

    #[test]
    fn i5_ligar_por_lance_caso_a_mao() {
        let a = [p3(0.0, 0.0, 0.0), p3(0.0, -1.0, 1.0)];
        let b = [
            p3(1.0, 0.0, 0.0),
            p3(1.0, -2.0, 2.0),
            p3(1.0, -3.0, 2.0),
            p3(1.0, -3.5, 2.5),
        ];
        let tris = ligar_por_lance(&a, &b, &lado(1.0));
        let esperado = [
            [a[0], a[1], b[0]],
            [a[1], b[1], b[0]],
            [a[1], b[2], b[1]],
            [a[1], b[3], b[2]],
        ];
        assert!(tris_iguais(&tris, &esperado), "{tris:?}");
    }

    #[test]
    fn raios_congruentes_dao_os_mesmos_triangulos_de_ligar() {
        let a = raio_prefixo(1.0);
        let b: Vec<Ponto3> = a.iter().map(|q| p3(q.x + 3.0, q.y + 1.0, q.z)).collect();
        let pelo_lance = ligar_por_lance(&a, &b, &lado(0.25));
        let pelo_corredor = ligar(&a, &b, Lado::Direito);
        assert!(!pelo_corredor.is_empty());
        assert!(tris_iguais(&pelo_lance, &pelo_corredor), "{pelo_lance:?}");
    }

    #[test]
    fn ligar_por_lance_recusa_raio_vazio() {
        let a = raio_prefixo(1.0);
        assert!(ligar_por_lance(&a, &[], &lado(0.25)).is_empty());
        assert!(ligar_por_lance(&[], &a, &lado(0.25)).is_empty());
    }

    #[test]
    fn prefixo_com_uma_chave_da_um_r_menos_e_um_r_mais_no_degrau() {
        let talude = lado(0.25);
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(raio_prefixo(t)) };
        let extras = raios_extras(
            -1.0,
            &raio_prefixo(-1.0),
            1.0,
            &raio_prefixo(1.0),
            &mut montar,
            &ctx(10.0, &talude),
        );
        assert_eq!(extras.len(), 2, "{extras:?}");
        let (tk, menos) = (extras[0].0, &extras[0].1);
        let (td, mais) = (extras[1].0, &extras[1].1);
        // R- corta no vértice que aflora (t = 0); R+ fica um degrau adiante.
        assert!(tk.abs() <= 1e-9, "tk {tk}");
        assert_eq!(menos.len(), 3, "{menos:?}");
        assert_eq!(mais.len(), 4, "{mais:?}");
        assert!(td > tk, "td {td} tk {tk}");
        let afastamento = (1..menos.len())
            .map(|i| distancia_planta(menos[i], mais[i]))
            .fold(f64::INFINITY, f64::min);
        assert!(
            (afastamento - tol::DEGRAU_TIN).abs() <= 1e-6,
            "afastamento {afastamento}"
        );
    }

    #[test]
    fn crista_e_pe_juntos_saem_com_r_menos_da_crista_primeiro_e_r_mais_no_mesmo_t() {
        let talude = lado(0.25);
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(raio_crista_e_pe(t)) };
        let extras = raios_extras(
            -1.0,
            &raio_crista_e_pe(-1.0),
            1.0,
            &raio_crista_e_pe(1.0),
            &mut montar,
            &ctx(10.0, &talude),
        );
        assert_eq!(extras.len(), 4, "{extras:?}");
        // Dois R- no mesmo t (crista primeiro, pois é a primeira chave do raio), depois dois R+ no mesmo td.
        assert!(extras[0].0.abs() <= 1e-9, "{extras:?}");
        assert_eq!(extras[0].0, extras[1].0, "{extras:?}");
        assert_eq!(extras[0].1.len(), 2, "R- da crista {:?}", extras[0].1);
        assert_eq!(extras[1].1.len(), 3, "R- do pé {:?}", extras[1].1);
        assert!((extras[2].0 - extras[3].0).abs() <= 1e-6, "{extras:?}");
        assert!(extras[2].0 > extras[1].0, "{extras:?}");
    }

    #[test]
    fn mudanca_no_meio_tem_raio_a_cada_no_maximo_cinco_centimetros() {
        let talude = lado(0.25);
        let escala = 1.0;
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(raio_troca(t)) };
        let extras = raios_extras(
            -1.0,
            &raio_troca(-1.0),
            1.0,
            &raio_troca(1.0),
            &mut montar,
            &ctx(escala, &talude),
        );
        assert!(!extras.is_empty());
        let mut ts = vec![-1.0];
        ts.extend(extras.iter().map(|e| e.0));
        ts.push(1.0);
        assert!(ts.windows(2).all(|w| w[0] <= w[1]), "{ts:?}");
        for w in ts.windows(2) {
            let sa = assinatura_do_raio(&raio_troca(w[0]), &talude);
            let sb = assinatura_do_raio(&raio_troca(w[1]), &talude);
            if sa != sb {
                assert!(
                    (w[1] - w[0]) * escala <= 0.05 + 1e-12,
                    "vão {} entre {} e {}",
                    w[1] - w[0],
                    w[0],
                    w[1]
                );
            }
        }
    }

    /// Leque (D13/D16): na faixa de mudança do leque, raio extra a cada no máximo 0,05 m em
    /// Δθ·alcance. Os regulares do leque vêm de `passos_do_leque`, com θ em radianos e escala
    /// `alcance`. A mudança fica entre dois regulares, fora da grade (o que é o caso de terreno
    /// ondulado com regulares a no máximo `passo`).
    #[test]
    fn leque_com_mudanca_no_meio_tem_raio_a_cada_no_maximo_cinco_centimetros_de_arco() {
        let talude = lado(0.25);
        let par = ParametrosCava::com_talude(lado(0.25));
        for (giro, alcance) in [(std::f64::consts::FRAC_PI_2, 100.0), (1.0, 125.0)] {
            let k = passos_do_leque(giro, alcance, &par);
            assert!(k > 1, "k {k}");
            // Mudança em θ = giro·(0,5 + 0,3/k): entre o regular k/2 e o seguinte.
            let meio = giro * (0.5 + 0.3 / k as f64);
            let linha_em = |th: f64| raio_troca(th - meio);
            let regulares: Vec<(f64, Vec<Ponto3>)> = (0..=k)
                .map(|i| {
                    let th = giro * i as f64 / k as f64;
                    (th, linha_em(th))
                })
                .collect();
            let mut montar = |th: f64| -> Option<Vec<Ponto3>> { Some(linha_em(th)) };
            let ctx_leque = ctx(alcance, &talude);
            let mut vaos_com_mudanca = 0_usize;
            for w in regulares.windows(2) {
                let extras =
                    raios_extras(w[0].0, &w[0].1, w[1].0, &w[1].1, &mut montar, &ctx_leque);
                let mut ts = vec![w[0].0];
                ts.extend(extras.iter().map(|e| e.0));
                ts.push(w[1].0);
                assert!(ts.windows(2).all(|p| p[0] <= p[1]), "{ts:?}");
                for p in ts.windows(2) {
                    let sa = assinatura_do_raio(&linha_em(p[0]), &talude);
                    let sb = assinatura_do_raio(&linha_em(p[1]), &talude);
                    if sa != sb {
                        vaos_com_mudanca += 1;
                        assert!(
                            (p[1] - p[0]) * alcance <= 0.05 + 1e-12,
                            "giro {giro} alcance {alcance}: vão {} em {} e {}",
                            (p[1] - p[0]) * alcance,
                            p[0],
                            p[1]
                        );
                    }
                }
            }
            assert!(vaos_com_mudanca > 0, "giro {giro}: sem mudança na faixa");
        }
    }

    /// Raio do leque para `sequencia_do_leque` (D13/D16, rodada 3): (0,0,0), (2,0,0), (bx,0,2),
    /// (bx+3,0,2). bx vai de 4 (solo, H:V 1) a 2,5 (rocha, H:V 0,25) numa rampa de `meio − 0,05` a
    /// `meio + 0,05` rad: a mudança de talude no meio do canto, sem prefixo. Com `θ >= s` o raio ganha o
    /// ponto (bx+4, 0, 3): o trecho de subida na ponta faz aparecer o rótulo de (bx+3, 0, 2), um prefixo.
    fn raio_do_leque(theta: f64, meio: f64, s: f64) -> Vec<Ponto3> {
        let u = ((theta - (meio - 0.05)) / 0.1).clamp(0.0, 1.0);
        let bx = 4.0 - 1.5 * u;
        let mut v = vec![
            p3(0.0, 0.0, 0.0),
            p3(2.0, 0.0, 0.0),
            p3(bx, 0.0, 2.0),
            p3(bx + 3.0, 0.0, 2.0),
        ];
        if theta >= s {
            v.push(p3(bx + 4.0, 0.0, 3.0));
        }
        v
    }

    /// Igualdade bit a bit (a linha do mesmo `t` é a mesma conta, então tem de sair idêntica).
    fn iguais_bit(a: &[Ponto3], b: &[Ponto3]) -> bool {
        a.len() == b.len()
            && a.iter().zip(b).all(|(p, q)| {
                p.x.to_bits() == q.x.to_bits()
                    && p.y.to_bits() == q.y.to_bits()
                    && p.z.to_bits() == q.z.to_bits()
            })
    }

    /// `sequencia_do_leque` (D13/D16, rodada 3): o bloco do leque de `calcular_cava` com a mudança de
    /// talude no meio do canto e um prefixo em `s`, nas duas posições que pedem os mutantes. Na borda da
    /// rampa (kink: a derivada do lado errado dá vel 0 e mata C11; aí o R- coincide com o regular de trás
    /// e `pode_podar` o tira, então só o R+ é conferido) e 1e-5 rad antes de um regular (td passa do
    /// regular e mata C21; aí o R- é conferido, e o R+ não deve sair). Confere: (a) a sequência sai em
    /// ordem de θ; (b) entre dois raios de assinatura diferente, sem prefixo, há no máximo 0,05 m de arco
    /// (Δθ·alcance) (M3, C05); (c) o R- sai em `s`, a `2·PRECISAO_AFLORAMENTO` em metros (C01); (d) o R+
    /// sai só quando `td` cai no vão, e então a distância mínima positiva em planta entre ele e o raio de
    /// trás é `DEGRAU_TIN` (C11).
    #[test]
    fn sequencia_do_leque_com_mudanca_no_meio_e_prefixo_respeita_a_escala() {
        let par = ParametrosCava::com_talude(lado(0.25));
        let (giro, alcance) = (0.3_f64, 100.0_f64);
        let k = passos_do_leque(giro, alcance, &par);
        assert!(k > 10, "k {k}");
        let meio = giro * (0.5 + 0.3 / k as f64);
        let regs: Vec<f64> = (0..=k).map(|i| giro * (i as f64 / k as f64)).collect();
        let (borda_da_rampa, antes_do_regular) = (meio - 0.05, regs[10] - 1e-5);
        confere_leque_com_prefixo(
            borda_da_rampa,
            meio,
            giro,
            alcance,
            &regs,
            &par,
            false,
            true,
        );
        confere_leque_com_prefixo(
            antes_do_regular,
            meio,
            giro,
            alcance,
            &regs,
            &par,
            true,
            false,
        );
    }

    /// Confere a sequência de `sequencia_do_leque` para um prefixo em `s` (ver o teste acima).
    /// `r_menos` e `r_mais`: se o R- e o R+ têm de sair (o R- pode ser podado quando coincide com o
    /// regular de trás).
    #[allow(clippy::too_many_arguments)]
    fn confere_leque_com_prefixo(
        s: f64,
        meio: f64,
        giro: f64,
        alcance: f64,
        regs: &[f64],
        par: &ParametrosCava,
        r_menos: bool,
        r_mais: bool,
    ) {
        let talude = lado(0.25);
        let linha_em = |th: f64| raio_do_leque(th, meio, s);
        let ant = linha_em(0.0);
        let prox = linha_em(giro);
        let canto = CantoConvexo {
            giro,
            alcance,
            linha_ant: &ant,
            linha_prox: &prox,
        };
        let gravados: RefCell<Vec<(f64, Vec<Ponto3>)>> = RefCell::new(Vec::new());
        let mut montar_theta = |th: f64| -> Result<MontagemRaio, ErroNaCava> {
            Ok(MontagemRaio {
                regime: None,
                linha: linha_em(th),
                alcance,
                direcao: (1.0, 0.0),
                avisos: Vec::new(),
            })
        };
        let mut mk_extra = |th: f64| -> Option<Vec<Ponto3>> {
            let l = linha_em(th);
            gravados.borrow_mut().push((th, l.clone()));
            Some(l)
        };
        let leque = sequencia_do_leque(&canto, par, &mut montar_theta, &mut mk_extra).unwrap();
        let gr = gravados.borrow();
        let e_regular = |l: &[Ponto3]| regs.iter().any(|r| iguais_bit(&linha_em(*r), l));
        // R-: prefixo estrito de um raio montado a 2·PRECISAO_AFLORAMENTO de s em metros.
        let e_r_menos = |l: &[Ponto3]| {
            gr.iter().any(|(t, g)| {
                l.len() < g.len()
                    && (t - s).abs() * alcance <= 2.0 * PRECISAO_AFLORAMENTO
                    && g.get(..l.len()).is_some_and(|c| iguais_bit(l, c))
            })
        };
        // θ de cada linha: regular pela igualdade com `linha_em(θ_i)`; extra pela primeira montagem cuja
        // linha começa por ela (o R- é o raio cortado no rótulo, um prefixo do raio montado em tk).
        let mut ts: Vec<Option<f64>> = Vec::new();
        let mut linhas: Vec<Vec<Ponto3>> = Vec::new();
        for entrada in &leque.seq {
            let linha = entrada.clone().unwrap_or_default();
            let t = regs
                .iter()
                .copied()
                .find(|r| iguais_bit(&linha_em(*r), &linha))
                .or_else(|| {
                    gr.iter()
                        .find(|(_, g)| g.get(..linha.len()).is_some_and(|c| iguais_bit(&linha, c)))
                        .map(|(t, _)| *t)
                });
            ts.push(t);
            linhas.push(linha);
        }
        assert!(ts.iter().all(Option::is_some), "s {s}: linha sem θ: {ts:?}");
        let ts: Vec<f64> = ts.iter().map(|t| t.unwrap_or(f64::NAN)).collect();
        assert!(
            ts.windows(2).all(|p| p[0] <= p[1]),
            "s {s}: fora de ordem: {ts:?}"
        );
        let mut vaos_com_mudanca = 0_usize;
        for (w, lw) in ts.windows(2).zip(linhas.windows(2)) {
            // Só a mudança sem prefixo tem o vão de 0,05 m; com prefixo, um raio é prefixo do vizinho.
            let (sa, sb) = (
                assinatura_do_raio(&lw[0], &talude),
                assinatura_do_raio(&lw[1], &talude),
            );
            if sa != sb && !(e_prefixo(&sa, &sb) || e_prefixo(&sb, &sa)) {
                vaos_com_mudanca += 1;
                assert!(
                    (w[1] - w[0]) * alcance <= 0.05 + 1e-12,
                    "s {s}: vão {} m em {} e {}",
                    (w[1] - w[0]) * alcance,
                    w[0],
                    w[1]
                );
            }
        }
        assert!(vaos_com_mudanca > 0, "s {s}: sem mudança de assinatura");
        // (c) R-.
        if r_menos {
            assert!(
                linhas.iter().any(|l| e_r_menos(l)),
                "s {s}: nenhum R- de prefixo a 2e-9 m de s"
            );
        }
        // (d) R+: não regular, não R-, com t em [s − 1e-9, s + 1e-3): td sai a DEGRAU_TIN de tk.
        let r_mais_j = (0..linhas.len()).find(|&j| {
            let l = &linhas[j];
            !e_regular(l) && !e_r_menos(l) && ts[j] >= s - 1e-9 && ts[j] < s + 1e-3
        });
        assert_eq!(
            r_mais_j.is_some(),
            r_mais,
            "s {s}: R+ {} (linhas {:?})",
            if r_mais_j.is_some() { "saiu" } else { "faltou" },
            r_mais_j
        );
        if let Some(j) = r_mais_j.filter(|&j| j > 0) {
            let dmin = linhas[j - 1]
                .iter()
                .zip(linhas[j].iter())
                .skip(1)
                .map(|(p, q)| distancia_planta(*p, *q))
                .filter(|d| *d > 0.0)
                .reduce(f64::min);
            let degrau = tol::DEGRAU_TIN;
            assert!(
                dmin.is_some_and(|d| (d - degrau).abs() <= 1e-6 * degrau),
                "s {s}: distância R+/anterior {dmin:?}, esperado {degrau}"
            );
        }
    }

    #[test]
    fn passos_do_leque_pega_o_maior_entre_angulo_e_passo() {
        let par = ParametrosCava::com_talude(lado(0.25));
        let giro = std::f64::consts::FRAC_PI_2;
        // Giro de 90° e raio de 1 m: o passo não manda (π/2·1/2 = 0,79 → 1); o ângulo de 3° dá 30 passos.
        assert_eq!(passos_do_leque(giro, 1.0, &par), 30);
        // Giro de 90° e raio de 100 m: pelo passo, π/2·100/2 = 78,54 → 79; pelo ângulo, 30. Manda o passo.
        assert_eq!(passos_do_leque(giro, 100.0, &par), 79);
        // A flecha não entra no leque: com passo 1000 m o critério do passo dá 1, e o ângulo de 3° dá 30
        // (pela flecha de 0,002 seria o teto, 90). Pega a mutação que soma o critério da flecha ao máximo.
        let mut grosso = ParametrosCava::com_talude(lado(0.25));
        grosso.passo = 1000.0;
        grosso.flecha = 0.002;
        assert_eq!(passos_do_leque(giro, 100.0, &grosso), 30);
        // Alcance nulo ou giro nulo: um passo só.
        assert_eq!(passos_do_leque(giro, 0.0, &par), 1);
        assert_eq!(passos_do_leque(0.0, 100.0, &par), 1);
        // Teto de MAX_PASSOS_LEQUE pelo ângulo: giro 3 rad, alcance 1 m, passo 1000 m → 1 pelo passo; o ângulo
        // de 1° daria 172 (3 rad / 1°), e o teto segura em 90.
        let mut fino = ParametrosCava::com_talude(lado(0.25));
        fino.passo = 1000.0;
        fino.angulo_leque = 1.0;
        assert_eq!(passos_do_leque(3.0, 1.0, &fino), MAX_PASSOS_LEQUE);
        // Teto de MAX_PASSOS_LEQUE pelo ângulo: ângulo de 1e-9° também chega a 90.
        let mut minusculo = ParametrosCava::com_talude(lado(0.25));
        minusculo.angulo_leque = 1e-9;
        assert_eq!(passos_do_leque(giro, 1.0, &minusculo), MAX_PASSOS_LEQUE);
        // Teto de MAX_PASSOS_LEQUE pelo passo: π rad com alcance 1000 m (π·1000/2 passa de 90).
        assert_eq!(
            passos_do_leque(std::f64::consts::PI, 1000.0, &par),
            MAX_PASSOS_LEQUE
        );
    }

    /// Alcance do raio do leque de meio longo (D17, rodada 4): 10 m nas bordas e até 40 m no meio.
    fn alc_do_meio(theta: f64, giro: f64) -> f64 {
        10.0 + 30.0 * (std::f64::consts::PI * theta / giro).sin()
    }

    /// Raio do leque com alcance `alc_do_meio` e a mudança de talude de `raio_do_leque` na rampa `meio ± 0,05`.
    fn raio_do_leque_alcance(theta: f64, meio: f64, giro: f64) -> Vec<Ponto3> {
        let u = ((theta - (meio - 0.05)) / 0.1).clamp(0.0, 1.0);
        let bx = 4.0 - 1.5 * u;
        vec![
            p3(0.0, 0.0, 0.0),
            p3(2.0, 0.0, 0.0),
            p3(bx, 0.0, 2.0),
            p3(alc_do_meio(theta, giro), 0.0, 2.0),
        ]
    }

    /// D17 (revisão 4): o `k` do leque sai do maior alcance MONTADO, não só das bordas. Bordas de 10 m e
    /// meio de até 40 m: a 1ª conta (k = 3) dá vão de 6 m; a 2ª (k = 9) ainda passa de `passo`; a 3ª
    /// (k = 10) fecha. Confere (a) giro·alc_max/k ≤ passo (P2 mata: sem a 2ª volta, k fica em 9, vão 2,19 m);
    /// (b) em mudança sem prefixo, arco ≤ 0,05 m em Δθ·alc_max (P3 mata: escala das bordas, 10 m, deixa
    /// vãos de 0,2 m).
    #[test]
    fn sequencia_do_leque_vale_o_maior_alcance_montado_e_nao_so_o_das_bordas() {
        let talude = lado(0.25);
        let par = ParametrosCava::com_talude(lado(0.25));
        let giro = 0.5_f64;
        let meio = giro * 0.55;
        let ant = raio_do_leque_alcance(0.0, meio, giro);
        let prox = raio_do_leque_alcance(giro, meio, giro);
        let canto = CantoConvexo {
            giro,
            alcance: 10.0,
            linha_ant: &ant,
            linha_prox: &prox,
        };
        let gravados: RefCell<Vec<(f64, Vec<Ponto3>)>> = RefCell::new(Vec::new());
        let mut montar_theta = |th: f64| -> Result<MontagemRaio, ErroNaCava> {
            Ok(MontagemRaio {
                regime: None,
                linha: raio_do_leque_alcance(th, meio, giro),
                alcance: alc_do_meio(th, giro),
                direcao: (1.0, 0.0),
                avisos: Vec::new(),
            })
        };
        let mut mk_extra = |th: f64| -> Option<Vec<Ponto3>> {
            let l = raio_do_leque_alcance(th, meio, giro);
            gravados.borrow_mut().push((th, l.clone()));
            Some(l)
        };
        let leque = sequencia_do_leque(&canto, &par, &mut montar_theta, &mut mk_extra).unwrap();
        let k = leque.regulares.len() + 1;
        let alc_max = leque
            .regulares
            .iter()
            .fold(canto.alcance, |m, r| m.max(r.alcance));
        assert!(
            giro * alc_max / k as f64 <= par.passo + 1e-9,
            "k {k}, alc_max {alc_max}: vão {} m",
            giro * alc_max / k as f64
        );
        let gr = gravados.borrow();
        let regs: Vec<f64> = (0..=k).map(|i| giro * i as f64 / k as f64).collect();
        let mut ts: Vec<f64> = Vec::new();
        let mut linhas: Vec<Vec<Ponto3>> = Vec::new();
        for entrada in &leque.seq {
            let linha = entrada.clone().unwrap_or_default();
            let t = regs
                .iter()
                .copied()
                .find(|r| iguais_bit(&raio_do_leque_alcance(*r, meio, giro), &linha))
                .or_else(|| {
                    gr.iter()
                        .find(|(_, g)| g.get(..linha.len()).is_some_and(|c| iguais_bit(&linha, c)))
                        .map(|(t, _)| *t)
                })
                .unwrap();
            ts.push(t);
            linhas.push(linha);
        }
        assert!(ts.windows(2).all(|p| p[0] <= p[1]), "fora de ordem: {ts:?}");
        let mut vaos_com_mudanca = 0_usize;
        for (w, lw) in ts.windows(2).zip(linhas.windows(2)) {
            let (sa, sb) = (
                assinatura_do_raio(&lw[0], &talude),
                assinatura_do_raio(&lw[1], &talude),
            );
            if sa != sb && !(e_prefixo(&sa, &sb) || e_prefixo(&sb, &sa)) {
                vaos_com_mudanca += 1;
                assert!(
                    (w[1] - w[0]) * alc_max <= 0.05 + 1e-12,
                    "vão {} m em {} e {} (alc_max {alc_max})",
                    (w[1] - w[0]) * alc_max,
                    w[0],
                    w[1]
                );
            }
        }
        assert!(vaos_com_mudanca > 0, "sem mudança de assinatura");
    }

    /// Raio de 4 vértices com um pé em `k = 1` só se o trecho 2 for mais íngreme que o 1 por mais de
    /// `tol::HV` (`hb = 2 − 2e-6` tem o pé; `hb = 2 − 0,5e-6` não tem). Os dois ficam a 1,5e-6 m em planta.
    #[test]
    fn pode_podar_nao_apaga_extra_com_outro_rotulo_mesmo_quase_igual() {
        let talude = lado(0.25);
        let raio = |hb: f64| {
            vec![
                p3(0.0, 0.0, 0.0),
                p3(2.0, 0.0, 1.0),
                p3(2.0 + hb, 0.0, 2.0),
                p3(3.0 + hb, 0.0, 3.0),
            ]
        };
        let com_pe = raio(2.0 - 2e-6);
        let sem_pe = raio(2.0 - 0.5e-6);
        assert!(quase_iguais(&com_pe, &sem_pe));
        assert_ne!(
            assinatura_do_raio(&com_pe, &talude),
            assinatura_do_raio(&sem_pe, &talude)
        );
        assert!(!pode_podar(&com_pe, &sem_pe, &talude));
        assert!(pode_podar(&com_pe, &com_pe, &talude));
    }

    #[test]
    fn encosta_no_regular_nos_dois_lados_a_menos_de_tol_comprimento() {
        let perto = |a: f64, b: f64| (a - b).abs() <= 1e-12;
        // Rótulo em t0, tk a 1e-6 de t0: encosta em t0 (lado com rótulo).
        assert_eq!(encosta_no_regular(1e-6, 0.0, 1.0, true, 1.0), 0.0);
        // Rótulo em t1, tk a 1e-6 de t1: encosta em t1.
        assert_eq!(encosta_no_regular(1.0 - 1e-6, 0.0, 1.0, false, 1.0), 1.0);
        // D18: rótulo em t0, tk a 1e-6 de t1 (regular sem rótulo): afasta para t1 − 1e-4, do lado do rótulo.
        assert!(perto(
            encosta_no_regular(1.0 - 1e-6, 0.0, 1.0, true, 1.0),
            1.0 - 1e-4
        ));
        // D18, simétrico: rótulo em t1, tk a 1e-6 de t0: afasta para t0 + 1e-4.
        assert!(perto(encosta_no_regular(1e-6, 0.0, 1.0, false, 1.0), 1e-4));
        // 2e-4 m de t0 (rótulo em t0): longe o bastante, não mexe.
        assert_eq!(encosta_no_regular(2e-4, 0.0, 1.0, true, 1.0), 2e-4);
        // Escala 200: 1e-6 de t0 são 2e-4 m, não encosta; tk a 1e-6 de t1 também não.
        assert_eq!(encosta_no_regular(1e-6, 0.0, 1.0, true, 200.0), 1e-6);
        assert_eq!(
            encosta_no_regular(1.0 - 1e-6, 0.0, 1.0, true, 200.0),
            1.0 - 1e-6
        );
        // Escala 200, tk a 1e-7 de t1 (2e-5 m): afasta para t1 − 1e-4/200.
        assert!(perto(
            encosta_no_regular(1.0 - 1e-7, 0.0, 1.0, true, 200.0),
            1.0 - 5e-7
        ));
        // Meio do intervalo: fica.
        assert_eq!(encosta_no_regular(0.5, 0.0, 1.0, true, 1.0), 0.5);
    }

    /// Par do `pode_podar_…`: o mesmo raio com e sem o rótulo de pé (1,5e-6 m em planta).
    fn raio_com_pe(hb: f64) -> Vec<Ponto3> {
        vec![
            p3(0.0, 0.0, 0.0),
            p3(2.0, 0.0, 1.0),
            p3(2.0 + hb, 0.0, 2.0),
            p3(3.0 + hb, 0.0, 3.0),
        ]
    }

    /// Trio do par de `pode_podar_…` (hb = 2 − 2e-6, 2, 2 + 2e-6): `ra` até t = −0,5, `rm` até 0,25 e `rb`
    /// depois. Os extras que saem são quase iguais entre si (1e-6 m em planta) e o rótulo de pé muda de um
    /// para o outro (D19b, rodada 4).
    fn montar_trio_pe(
        ra: &[Ponto3],
        rm: &[Ponto3],
        rb: &[Ponto3],
    ) -> impl FnMut(f64) -> Option<Vec<Ponto3>> {
        let (ra, rm, rb) = (ra.to_vec(), rm.to_vec(), rb.to_vec());
        move |t: f64| {
            Some(if t < -0.5 {
                ra.clone()
            } else if t < 0.25 {
                rm.clone()
            } else {
                rb.clone()
            })
        }
    }

    /// R8 (D19b, rodada 4): o extra quase igual ao anterior, com outro rótulo, não pode sair. O primeiro
    /// ponto de chamada de `monta_sequencia` usa `pode_podar`; com `quase_iguais` no lugar, o trio perde um
    /// extra (5 raios viram 4). Confere também a precondição: `ra` e `rm` são quase iguais e têm assinaturas
    /// diferentes.
    #[test]
    fn monta_sequencia_nao_poda_extra_quase_igual_ao_anterior_com_outro_rotulo() {
        let talude = lado(0.25);
        let (ra, rm, rb) = (
            raio_com_pe(2.0 - 2e-6),
            raio_com_pe(2.0),
            raio_com_pe(2.0 + 2e-6),
        );
        assert!(quase_iguais(&ra, &rm));
        assert_ne!(
            assinatura_do_raio(&ra, &talude),
            assinatura_do_raio(&rm, &talude)
        );
        let regulares = vec![(-1.0, ra.clone()), (1.0, rb.clone())];
        let mut montar = montar_trio_pe(&ra, &rm, &rb);
        let seq = monta_sequencia(&regulares, &mut montar, 10.0, &talude);
        assert_eq!(seq.len(), 5, "{seq:?}");
    }

    /// R9 (D19b, rodada 4): o extra quase igual ao regular SEGUINTE, com outro rótulo, não pode sair. O
    /// segundo ponto de chamada de `monta_sequencia` usa `pode_podar`; com `quase_iguais` no lugar, o último
    /// extra (com o rótulo de pé) some e o trio fica com 3 raios em vez de 4.
    #[test]
    fn monta_sequencia_nao_tira_extra_quase_igual_ao_seguinte_com_outro_rotulo() {
        let talude = lado(0.25);
        let (ra, rm, rb) = (raio_com_pe(2.0 - 2e-6), raio_com_pe(2.0), raio_com_pe(2.0));
        let regulares = vec![(-1.0, ra.clone()), (1.0, rb.clone())];
        let mut montar = montar_trio_pe(&ra, &rm, &rb);
        let seq = monta_sequencia(&regulares, &mut montar, 10.0, &talude);
        assert_eq!(seq.len(), 4, "{seq:?}");
    }

    #[test]
    fn monta_sequencia_poe_os_extras_entre_os_regulares() {
        let talude = lado(0.25);
        let a = raio_prefixo(-1.0);
        let b = raio_prefixo(1.0);
        let regulares = vec![(-1.0, a.clone()), (1.0, b.clone())];
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(raio_prefixo(t)) };
        let seq = monta_sequencia(&regulares, &mut montar, 10.0, &talude);
        assert_eq!(seq.len(), 4, "{seq:?}");
        let mesma_linha = |l: Option<&[Ponto3]>, r: &[Ponto3]| {
            l.is_some_and(|l| {
                l.len() == r.len() && l.iter().zip(r).all(|(p, q)| mesmo_ponto(*p, *q))
            })
        };
        assert!(mesma_linha(seq[0].as_deref(), &a), "{seq:?}");
        assert!(mesma_linha(seq[3].as_deref(), &b), "{seq:?}");
    }

    #[test]
    fn resto_curto_depois_do_vertice_nao_poe_r_mais() {
        // O trecho depois de B tem 5e-4 m em planta (menos que DEGRAU_TIN): só o R- sai.
        let talude = lado(0.25);
        let fam = |t: f64| -> Vec<Ponto3> {
            let mut v = raio_prefixo(t);
            if t > 0.0 {
                let ultimo = v.len() - 1;
                v[ultimo] = p3(4.0 + t + 0.0005, 0.0, 2.0);
            }
            v
        };
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(fam(t)) };
        let extras = raios_extras(
            -1.0,
            &fam(-1.0),
            1.0,
            &fam(1.0),
            &mut montar,
            &ctx(10.0, &talude),
        );
        assert_eq!(extras.len(), 1, "{extras:?}");
        assert!(extras[0].0.abs() <= 1e-9, "{extras:?}");
    }

    /// Raio com crista só depois de `c` (o ponto `E` existe só para `t > c`).
    fn raio_com_crista_em(t: f64, c: f64) -> Vec<Ponto3> {
        let mut v = vec![
            p3(0.0, 0.0, 0.0),
            p3(2.0 + t, 0.0, 0.0),
            p3(4.0 + t, 0.0, 2.0),
        ];
        if t > c {
            v.push(p3(5.0 + t, 0.0, 2.0));
        }
        v
    }

    #[test]
    fn monta_sequencia_pula_o_extra_quase_igual_ao_regular_anterior() {
        // A crista aflora em c = t0 + 5e-5: o R- sai a 5e-5 do regular anterior e não entra.
        let talude = lado(0.25);
        let c = -1.0 + 5e-5;
        let a = raio_com_crista_em(-1.0, c);
        let b = raio_com_crista_em(1.0, c);
        let regulares = vec![(-1.0, a.clone()), (1.0, b.clone())];
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(raio_com_crista_em(t, c)) };
        let seq = monta_sequencia(&regulares, &mut montar, 10.0, &talude);
        assert_eq!(seq.len(), 3, "{seq:?}");
    }

    #[test]
    fn monta_sequencia_tira_o_extra_quase_igual_ao_regular_seguinte() {
        // O R+ (em t = 1e-3) fica a 5e-5 do regular seguinte (em t = 1,05e-3): sai da sequência.
        let talude = lado(0.25);
        let a = raio_prefixo(-1.0);
        let b = raio_prefixo(0.00105);
        let regulares = vec![(-1.0, a.clone()), (0.00105, b.clone())];
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(raio_prefixo(t)) };
        let seq = monta_sequencia(&regulares, &mut montar, 10.0, &talude);
        assert_eq!(seq.len(), 3, "{seq:?}");
    }

    #[test]
    fn liga_sequencia_raio_vazio_quebra_na_aresta_e_nao_no_leque() {
        let talude = lado(0.25);
        let a = raio_prefixo(1.0);
        let b: Vec<Ponto3> = a.iter().map(|q| p3(q.x + 3.0, q.y, q.z)).collect();
        let seq = vec![Some(a.clone()), None, Some(b.clone())];
        assert!(liga_sequencia(&seq, &talude, false).is_empty());
        let com_ponte = liga_sequencia(&seq, &talude, true);
        assert!(!com_ponte.is_empty());
        let vazio_no_meio = vec![Some(a.clone()), Some(Vec::new()), Some(b.clone())];
        assert!(liga_sequencia(&vazio_no_meio, &talude, false).is_empty());
        let seguidos = vec![Some(a.clone()), Some(b.clone())];
        assert_eq!(
            liga_sequencia(&seguidos, &talude, false).len(),
            ligar_por_lance(&a, &b, &talude).len()
        );
    }

    #[test]
    fn e_prefixo_e_quase_iguais_de_borda() {
        let k1: ChaveLance = (TipoLinhaDeLance::Pe, Material::Solo, 1);
        let k2: ChaveLance = (TipoLinhaDeLance::Crista, Material::Solo, 1);
        assert!(e_prefixo(&[k1], &[k1, k2]));
        assert!(!e_prefixo(&[k2], &[k1, k2]));
        assert!(!e_prefixo(&[k1, k2], &[k1]));
        assert!(e_prefixo(&[], &[k1]));
        let a = [p3(0.0, 0.0, 0.0)];
        assert!(quase_iguais(&a, &[p3(0.00009, 0.0, 5.0)]));
        assert!(!quase_iguais(&a, &[p3(0.00011, 0.0, 0.0)]));
        assert!(!quase_iguais(&a, &[p3(0.0, 0.0, 0.0), p3(0.0, 0.0, 0.0)]));
    }

    /// Raio escalado: `A = (2s, 0, 0)` (pé) e `B = (4s, 0, 2s)` com `s = 2 + t`; `E = (6s, 0, 2s)`
    /// só para `t > 0` (crista em B). Os vértices andam com velocidades diferentes (A: 2, B: 4).
    fn raio_escalado(t: f64) -> Vec<Ponto3> {
        let s = 2.0 + t;
        let mut v = vec![
            p3(0.0, 0.0, 0.0),
            p3(2.0 * s, 0.0, 0.0),
            p3(4.0 * s, 0.0, 2.0 * s),
        ];
        if t > 0.0 {
            v.push(p3(6.0 * s, 0.0, 2.0 * s));
        }
        v
    }

    #[test]
    fn degrau_do_leque_usa_o_vertice_mais_lento() {
        // A anda a 2 m por unidade de t, B a 4: o degrau vale pelo mais lento (A), 2 (td − tk) = DEGRAU.
        let talude = lado(0.25);
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(raio_escalado(t)) };
        let extras = raios_extras(
            -1.0,
            &raio_escalado(-1.0),
            1.0,
            &raio_escalado(1.0),
            &mut montar,
            &ctx(10.0, &talude),
        );
        assert_eq!(extras.len(), 2, "{extras:?}");
        let (menos, mais) = (&extras[0].1, &extras[1].1);
        assert_eq!(menos.len(), 3, "{menos:?}");
        assert_eq!(mais.len(), 4, "{mais:?}");
        let afastamento = (1..menos.len())
            .map(|i| distancia_planta(menos[i], mais[i]))
            .fold(f64::INFINITY, f64::min);
        assert!(
            (afastamento - tol::DEGRAU_TIN).abs() <= 1e-6,
            "afastamento {afastamento}"
        );
    }

    #[test]
    fn a_tem_mais_com_duas_chaves_no_mesmo_t_sai_r_mais_depois_r_menos_pe_e_depois_crista() {
        // Família espelhada: as duas chaves (crista e pé) existem só para t < 0, então `a` é o
        // raio com mais chaves e `a_tem_mais` vale. No mesmo t, o R- do pé vem antes do da crista.
        let talude = lado(0.25);
        let g = |t: f64| raio_crista_e_pe(-t);
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(g(t)) };
        let extras = raios_extras(
            -1.0,
            &g(-1.0),
            1.0,
            &g(1.0),
            &mut montar,
            &ctx(10.0, &talude),
        );
        assert_eq!(extras.len(), 4, "{extras:?}");
        assert!(extras[0].0 < extras[2].0, "{extras:?}");
        assert!(extras[1].0 < extras[2].0, "{extras:?}");
        assert_eq!(extras[2].1.len(), 3, "R- do pé {:?}", extras[2].1);
        assert_eq!(extras[3].1.len(), 2, "R- da crista {:?}", extras[3].1);
        assert!((extras[2].0 - extras[3].0).abs() <= 1e-6, "{extras:?}");
    }

    #[test]
    fn monta_sequencia_compara_o_extra_com_o_ultimo_da_sequencia() {
        // Geometrias constantes por faixa de t: G_a (t < 0), G_b (0 <= t < 0,5), G_c (t >= 0,5).
        // Assinaturas: G_a = [Pé S1, Crista S1], G_b = [Pé R1, Crista R1], G_c = [Crista S1]; não
        // há prefixo entre elas. Os extras de G_b saem várias vezes, iguais entre si: só o primeiro
        // entra; os outros são quase iguais ao último da sequência e somem.
        let talude = lado(0.25);
        let g = |t: f64| -> Vec<Ponto3> {
            if t < 0.0 {
                raio_troca(-1.0)
            } else if t < 0.5 {
                raio_troca(0.0)
            } else {
                vec![p3(0.0, 0.0, 0.0), p3(2.0, 0.0, 2.0), p3(4.0, 0.0, 2.0)]
            }
        };
        let regulares = vec![(-1.0, g(-1.0)), (1.0, g(1.0))];
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(g(t)) };
        let seq = monta_sequencia(&regulares, &mut montar, 10.0, &talude);
        assert_eq!(seq.len(), 3, "{seq:?}");
        let meio = seq.get(1).and_then(|e| e.as_deref()).unwrap_or_default();
        assert_eq!(meio.len(), 4, "{meio:?}");
    }

    #[test]
    fn resto_entre_um_e_dez_milimetros_ainda_poe_r_mais() {
        // O trecho depois de B tem 5 mm em planta: maior que DEGRAU_TIN (1 mm), menor que 10 mm.
        let talude = lado(0.25);
        let fam = |t: f64| -> Vec<Ponto3> {
            let mut v = raio_prefixo(t);
            if t > 0.0 {
                let ultimo = v.len() - 1;
                v[ultimo] = p3(4.0 + t + 0.005, 0.0, 2.0);
            }
            v
        };
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> { Some(fam(t)) };
        let extras = raios_extras(
            -1.0,
            &fam(-1.0),
            1.0,
            &fam(1.0),
            &mut montar,
            &ctx(10.0, &talude),
        );
        assert_eq!(extras.len(), 2, "{extras:?}");
        assert!(extras[1].0 > extras[0].0, "{extras:?}");
    }

    /// Terreno TIN plano `z = z0 + gx·x + gy·y` na caixa de I (−100..150), como nos testes de integração.
    fn tin_plano(z0: f64, gx: f64, gy: f64) -> Tin {
        let pts: Vec<Ponto3> = [
            (-100.0, -100.0),
            (150.0, -100.0),
            (150.0, 150.0),
            (-100.0, 150.0),
        ]
        .iter()
        .map(|&(x, y)| Ponto3::novo(x, y, z0 + gx * x + gy * y))
        .collect();
        Tin::de_triangulos(
            Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
            &pts,
            &[[0, 1, 2], [0, 2, 3]],
        )
        .unwrap()
        .0
    }

    #[test]
    fn mudanca_no_meio_numa_aresta_com_rocha_tem_raio_a_cada_no_maximo_cinco_centimetros() {
        // Aresta (0,0)-(20,0) de I1 com rocha H:V 0,25, transição 0,5 e rocha z = −2 + 0,3·x:
        // os raios reais de `montar_raio` mudam de assinatura sem prefixo, e entre duas linhas
        // de assinatura diferente (sem prefixo) não pode haver mais de 0,05 m em planta.
        let com_transicao = || ParametrosLado {
            largura_transicao: 0.5,
            ..lado(0.25)
        };
        let talude = com_transicao();
        let terreno = tin_plano(3.0, 0.3, 0.1);
        let rocha = tin_plano(-2.0, 0.3, 0.0);
        let par = ParametrosCava {
            passo: 2.0,
            flecha: 0.002,
            ..ParametrosCava::com_talude(com_transicao())
        };
        let mut montar = |t: f64| -> Option<Vec<Ponto3>> {
            let q = Ponto2::novo(20.0 * t, 0.0);
            let mut avisos = Vec::new();
            montar_raio(
                0,
                Some(0),
                q,
                (0.0, -1.0),
                0.0,
                &terreno,
                Some(&rocha),
                &par,
                &mut avisos,
            )
            .ok()
            .map(|m| m.linha)
            .filter(|l| !l.is_empty())
        };
        let regulares: Vec<(f64, Vec<Ponto3>)> = (0..=10)
            .map(|s| {
                let f = f64::from(s) / 10.0;
                (f, montar(f).unwrap_or_default())
            })
            .collect();
        let seq = monta_sequencia(&regulares, &mut montar, 20.0, &talude);
        let mut sem_prefixo = 0_usize;
        let mut anterior: Option<&Vec<Ponto3>> = None;
        for entrada in &seq {
            let Some(l) = entrada else { continue };
            if l.is_empty() {
                continue;
            }
            if let Some(p) = anterior {
                let sa = assinatura_do_raio(p, &talude);
                let sb = assinatura_do_raio(l, &talude);
                if sa != sb && !(e_prefixo(&sa, &sb) || e_prefixo(&sb, &sa)) {
                    sem_prefixo += 1;
                    let vao = distancia_planta(p[0], l[0]);
                    assert!(
                        vao <= 0.05 + 1e-9,
                        "vão {vao} entre raios de assinaturas diferentes"
                    );
                }
            }
            anterior = Some(l);
        }
        assert!(
            sem_prefixo >= 1,
            "a rocha devia mudar a assinatura sem prefixo"
        );
    }
}

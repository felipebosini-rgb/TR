//! Comando `hidraulica`: tabela do canal (uma linha por rampa do perfil) e, se o projeto tem
//! `aducao.*`, a perda de carga do circuito.

use civil_alinhamento::PerfilProjeto;
use civil_base::{ErroCivil, Estaca, Ponto2, tol};
use civil_hidraulica::{
    Canal, Circuito, CircularPlena, Elemento, EstadoDoCanal, Formula, PerdaLocalizada, Regime,
    ResultadoDoCircuito, TipoDeElemento, Trapezoidal, TrechoDeCanalUniforme, TrechoDeConduto,
    TrechoDoCanal, tabela_do_canal,
};
use civil_secao::{Lado, SecaoNoCorredor};

use crate::comum::{
    Calculo, Corpo, Entrada, ErroCli, calcular_com, entrada_do_landxml, estaca_texto, ler_projeto,
};
use crate::formato::{
    CASAS_DECLIVIDADE, CASAS_FINAS, CASAS_METRICAS, CASAS_RUGOSIDADE, CASAS_VELOCIDADE, celula,
    fixo, fixo_opcional,
};
use crate::projeto::{ElementoDaAducao, FormulaDoConduto, Projeto, Sentido, TipoProjeto};

/// Uma linha da tabela do canal, com os números ainda sem formato.
#[derive(Debug, Clone)]
pub struct LinhaCanal {
    /// Estaca inicial do trecho (a menor).
    pub estaca_inicial: Estaca,
    /// Estaca final do trecho (a maior).
    pub estaca_final: Estaca,
    /// Comprimento, em m.
    pub comprimento: f64,
    /// Declividade de fundo no sentido do escoamento, em m/m (positiva quando o fundo
    /// desce a jusante).
    pub declividade: f64,
    /// `n` de Manning.
    pub n: f64,
    /// Largura de fundo, em m.
    pub largura_fundo: f64,
    /// Talude esquerdo adotado (H por V), se a seção do trecho foi montada.
    pub talude_esquerdo: Option<f64>,
    /// Talude direito adotado (H por V), se a seção do trecho foi montada.
    pub talude_direito: Option<f64>,
    /// Altura máxima (até a primeira berma), em m, se a seção do trecho foi montada.
    pub altura_maxima: Option<f64>,
    /// Estado do escoamento uniforme, se o trecho não falhou.
    pub estado: Option<EstadoDoCanal>,
    /// Perda de carga do trecho (declividade vezes comprimento), em m, se não falhou.
    pub perda: Option<f64>,
    /// Texto do erro, se o trecho falhou.
    pub erro: Option<String>,
}

/// Calcula a tabela do canal (e a adução, se houver) do projeto no caminho dado.
///
/// # Erros
/// Projeto ou LandXML inválido, falta de `hidraulica.vazao` ou `canal.n`, erro do corredor
/// (código 1). Trecho que falha não é erro do comando: vai na coluna `erro` e num aviso. Erro
/// no circuito de adução (que usa `aducao.vazao`, nunca `hidraulica.vazao`) devolve a tabela
/// do canal em [`ErroCli::parcial`].
pub fn hidraulica(caminho_projeto: &str) -> Result<Corpo, ErroCli> {
    let projeto = ler_projeto(caminho_projeto)?;
    hidraulica_do_projeto(&projeto)
}

/// Calcula a tabela do canal (e a adução, se houver) de um [`Projeto`] já lido, sem ler arquivo
/// de projeto, e devolve o CSV. A saída é idêntica à do binário com o mesmo projeto.
///
/// # Erros
/// Falta de `hidraulica.vazao` ou `canal.n`, erro do LandXML ou do corredor (código 1). Erro no
/// circuito de adução devolve a tabela do canal em [`ErroCli::parcial`]. Os avisos da leitura do
/// projeto saem junto com o erro, antes dele.
pub fn hidraulica_do_projeto(projeto: &Projeto) -> Result<Corpo, ErroCli> {
    (|| {
        if projeto.tipo == TipoProjeto::Acesso {
            return Err(ErroCli::dados("acesso não tem hidráulica"));
        }
        let _ = projeto
            .vazao
            .ok_or_else(|| ErroCli::dados("falta a chave `hidraulica.vazao`"))?;
        let _ = projeto
            .n_canal
            .ok_or_else(|| ErroCli::dados("falta a chave `canal.n`"))?;
        let entrada = entrada_do_landxml(projeto)?;
        calcular_hidraulica(projeto, &entrada)
    })()
    .map_err(|e| e.com_avisos_antes(&projeto.avisos))
}

/// Calcula a tabela do canal (e a adução, se houver) de um [`Projeto`] com uma [`Entrada`] já carregada.
///
/// # Erros
/// Falta de `hidraulica.vazao` ou `canal.n`, erro do corredor ou da adução (código 1).
pub fn hidraulica_do_projeto_com(projeto: &Projeto, entrada: &Entrada) -> Result<Corpo, ErroCli> {
    calcular_hidraulica(projeto, entrada).map_err(|e| e.com_avisos_antes(&projeto.avisos))
}

fn calcular_hidraulica(projeto: &Projeto, entrada: &Entrada) -> Result<Corpo, ErroCli> {
    if projeto.tipo == TipoProjeto::Acesso {
        return Err(ErroCli::dados("acesso não tem hidráulica"));
    }
    let vazao = projeto
        .vazao
        .ok_or_else(|| ErroCli::dados("falta a chave `hidraulica.vazao`"))?;
    let n_canal = projeto
        .n_canal
        .ok_or_else(|| ErroCli::dados("falta a chave `canal.n`"))?;
    let calculo = calcular_com(projeto, entrada)?;
    // Sem os avisos da leitura (`projeto.avisos`): no sucesso entram na frente (no fim desta
    // função) e, em erro, `hidraulica` os põe antes dos que já existem.
    let mut avisos = calculo.avisos.clone();
    let linhas = tabela(projeto, &calculo, vazao, n_canal, &mut avisos);
    let mut csv = csv_do_canal(&linhas, projeto.comprimento_estaca);
    let tem_aducao = !projeto.aducao.is_empty()
        || projeto.queda_bruta.is_some()
        || projeto.vazao_aducao.is_some();
    if tem_aducao {
        match circuito(projeto) {
            Ok(r) => {
                csv.push('\n');
                csv.push_str(&csv_do_circuito(&r));
                avisos.extend(r.avisos.iter().map(|a| format!("adução: {a}")));
            }
            Err(mensagem) => {
                return Err(ErroCli {
                    codigo: 1,
                    mensagem,
                    parcial: csv,
                    avisos,
                });
            }
        }
    }
    let mut todos = projeto.avisos.clone();
    todos.append(&mut avisos);
    Ok(Corpo { csv, avisos: todos })
}

// ---------------------------------------------------------------------------------------
// Trechos do canal
// ---------------------------------------------------------------------------------------

/// Rampa entre dois PIVs consecutivos, recortada ao intervalo calculado.
#[derive(Debug, Clone, Copy)]
struct Rampa {
    inicio: f64,
    fim: f64,
    /// Subida por metro no sentido das estacas crescentes (m/m).
    rampa: f64,
}

/// Rampas entre PIVs consecutivos do perfil (curvas verticais ignoradas), recortadas a
/// `[de, ate]`; rampa que fica com comprimento até `tol::COMPRIMENTO` é descartada.
fn rampas(perfil: &PerfilProjeto, de: f64, ate: f64) -> Vec<Rampa> {
    perfil
        .pivs()
        .windows(2)
        .filter_map(|w| {
            let [a, b] = w else { return None };
            let inicio = a.estaca.metros().max(de);
            let fim = b.estaca.metros().min(ate);
            (fim - inicio > tol::COMPRIMENTO).then(|| Rampa {
                inicio,
                fim,
                rampa: (b.cota - a.cota) / (b.estaca.metros() - a.estaca.metros()),
            })
        })
        .collect()
}

/// Por que um trecho não tem seção hidráulica.
#[derive(Debug, Clone)]
enum Falha {
    Civil(ErroCivil),
    /// A face desce a partir da borda do fundo (ou o lado acaba na borda): `ForaDoAlcance` por
    /// falta de contenção.
    SemContencao,
    /// A primeira quebra da face (berma ou transição) cai no próprio fundo: não há altura
    /// acima do fundo. `ForaDoAlcance`, mas não é margem sem contenção.
    QuebraNoFundo,
    Texto(String),
}

impl Falha {
    fn texto(&self) -> String {
        match self {
            Falha::Civil(e) => e.to_string(),
            Falha::SemContencao => {
                format!("{} (margem sem contenção)", ErroCivil::ForaDoAlcance)
            }
            Falha::QuebraNoFundo => {
                format!(
                    "{} (a primeira quebra da face está no fundo, sem altura acima dele)",
                    ErroCivil::ForaDoAlcance
                )
            }
            Falha::Texto(t) => t.clone(),
        }
    }
}

/// Altura abaixo da qual a primeira face é "quase nula": a que o CSV (3 casas) já não
/// distingue de zero, 1 mm.
fn altura_util_minima() -> f64 {
    10f64.powi(-(CASAS_METRICAS as i32))
}

/// Seção trapezoidal de um trecho, tirada da face acabada.
#[derive(Debug, Clone, Copy)]
struct SecaoDoTrecho {
    talude_esquerdo: f64,
    talude_direito: f64,
    altura: f64,
}

/// O que a face tem a partir da borda do fundo, de um lado.
#[derive(Debug, Clone, Copy, PartialEq)]
enum PrimeiraFace {
    /// A face sobe: talude (H por V) e altura até a primeira quebra.
    Sobe { talude: f64, altura: f64 },
    /// A primeira quebra (berma, transição) está no próprio fundo: a face sobe no máximo
    /// `tol::COMPRIMENTO` antes de quebrar.
    QuebraNoFundo,
    /// A face desce a partir da borda (aterro) ou o lado acaba na borda: sem contenção.
    Desce,
}

/// Primeiro segmento da face a partir da borda do fundo: talude (|Δx|/Δy) e altura até a
/// primeira quebra (segmentos seguintes de mesmo talude contam como o mesmo segmento).
fn primeira_face<'a>(mut pontos: impl Iterator<Item = &'a Ponto2>) -> PrimeiraFace {
    let (Some(p0), Some(p1)) = (pontos.next(), pontos.next()) else {
        return PrimeiraFace::Desce;
    };
    let dy = p1.y - p0.y;
    if dy < -tol::COMPRIMENTO {
        return PrimeiraFace::Desce;
    }
    if dy <= tol::COMPRIMENTO {
        return PrimeiraFace::QuebraNoFundo;
    }
    let h_por_v = (p1.x - p0.x).abs() / dy;
    let mut altura = dy;
    let mut anterior = p1;
    for p in pontos {
        let dy = p.y - anterior.y;
        if dy > tol::COMPRIMENTO && tol::igual_declividade((p.x - anterior.x).abs() / dy, h_por_v) {
            altura += dy;
            anterior = p;
        } else {
            break;
        }
    }
    PrimeiraFace::Sobe {
        talude: h_por_v,
        altura,
    }
}

/// A primeira face do lado esquerdo e do direito de uma seção do corredor.
fn lados_da_face(s: &SecaoNoCorredor, largura_fundo: f64) -> Result<[PrimeiraFace; 2], String> {
    let face = s.secao.face();
    let meia = 0.5 * largura_fundo;
    let na_borda = |p: &Ponto2, x: f64| {
        tol::igual_comprimento(p.x, x) && tol::igual_comprimento(p.y, s.cota_fundo)
    };
    let (Some(il), Some(ir)) = (
        face.iter().position(|p| na_borda(p, -meia)),
        face.iter().rposition(|p| na_borda(p, meia)),
    ) else {
        return Err("a face acabada não passa pelas bordas do fundo".to_owned());
    };
    let esquerdo = face.get(..=il).map(|f| primeira_face(f.iter().rev()));
    let direito = face.get(ir..).map(|f| primeira_face(f.iter()));
    match (esquerdo, direito) {
        (Some(e), Some(d)) => Ok([e, d]),
        _ => Err("a face acabada não passa pelas bordas do fundo".to_owned()),
    }
}

/// Seção do trecho: o menor talude de cada lado e a menor altura entre as seções do
/// corredor com estaca dentro do trecho (pontas incluídas). Põe os avisos em `avisos`.
fn secao_do_trecho(
    calculo: &Calculo,
    projeto: &Projeto,
    rampa: &Rampa,
    avisos: &mut Vec<String>,
) -> Result<SecaoDoTrecho, Falha> {
    let nome = format!(
        "trecho {} a {}",
        estaca_texto(Estaca(rampa.inicio), projeto.comprimento_estaca),
        estaca_texto(Estaca(rampa.fim), projeto.comprimento_estaca)
    );
    let dentro: Vec<&SecaoNoCorredor> = calculo
        .corredor
        .secoes()
        .iter()
        .filter(|s| {
            s.estaca.metros() >= rampa.inicio - tol::COMPRIMENTO
                && s.estaca.metros() <= rampa.fim + tol::COMPRIMENTO
        })
        .collect();
    if dentro.is_empty() {
        return Err(Falha::Texto(
            "nenhuma seção do corredor dentro do trecho".to_owned(),
        ));
    }
    // (menor, maior) do talude de cada lado e da altura.
    let mut taludes = [(f64::INFINITY, f64::NEG_INFINITY); 2];
    let mut alturas = (f64::INFINITY, f64::NEG_INFINITY);
    let mut sem_altura: Option<(Estaca, Lado, Falha)> = None;
    // Menor altura adotada, com a estaca e o lado onde ocorre.
    let mut menor_altura: Option<(f64, Estaca, Lado)> = None;
    for s in dentro {
        let lados = lados_da_face(s, projeto.largura_fundo).map_err(Falha::Texto)?;
        for (i, (face, lado)) in lados
            .into_iter()
            .zip([Lado::Esquerdo, Lado::Direito])
            .enumerate()
        {
            let (talude, altura) = match face {
                PrimeiraFace::Sobe { talude, altura } => (talude, altura),
                PrimeiraFace::QuebraNoFundo | PrimeiraFace::Desce => (0.0, 0.0),
            };
            if let Some(t) = taludes.get_mut(i) {
                *t = (t.0.min(talude), t.1.max(talude));
            }
            alturas = (alturas.0.min(altura), alturas.1.max(altura));
            if menor_altura.is_none_or(|(m, _, _)| altura < m) {
                menor_altura = Some((altura, s.estaca, lado));
            }
            if altura <= tol::COMPRIMENTO && sem_altura.is_none() {
                let falha = match face {
                    PrimeiraFace::QuebraNoFundo => Falha::QuebraNoFundo,
                    _ => Falha::SemContencao,
                };
                sem_altura = Some((s.estaca, lado, falha));
            }
        }
    }
    if let Some((estaca, lado, falha)) = sem_altura {
        let onde = estaca_texto(estaca, projeto.comprimento_estaca);
        avisos.push(match falha {
            Falha::QuebraNoFundo => format!(
                "{nome}: a primeira quebra da face (berma ou transição) está no fundo na estaca \
                 {onde} ({lado}), sem altura acima dele; trecho não calculado"
            ),
            _ => format!(
                "{nome}: margem sem contenção na estaca {onde} ({lado}): a face desce a partir \
                 da borda do fundo; trecho não calculado"
            ),
        });
        return Err(falha);
    }
    for ((menor, maior), lado) in taludes.iter().zip(["esquerdo", "direito"]) {
        if maior - menor > tol::DECLIVIDADE {
            avisos.push(format!(
                "{nome}: talude {lado} varia de {} a {} (H por V) entre as seções; adotado o menor",
                fixo(*menor, CASAS_METRICAS),
                fixo(*maior, CASAS_METRICAS)
            ));
        }
    }
    if let Some((altura, estaca, lado)) = menor_altura
        && altura < altura_util_minima()
    {
        avisos.push(format!(
            "{nome}: a altura adotada até a primeira quebra da face é de só {} m (na estaca {}, \
             {lado}): a primeira berma ou transição fica logo acima do fundo, então o canal não \
             tem altura útil e a lâmina não cabe; confira `secao.*berma*`, `secao.largura_transicao` \
             e a cota do topo da rocha",
            fixo(altura, CASAS_FINAS),
            estaca_texto(estaca, projeto.comprimento_estaca)
        ));
    }
    if alturas.1 - alturas.0 > tol::COMPRIMENTO {
        avisos.push(format!(
            "{nome}: altura até a primeira quebra da face varia de {} m a {} m entre as \
             seções; adotada a menor",
            fixo(alturas.0, CASAS_METRICAS),
            fixo(alturas.1, CASAS_METRICAS)
        ));
    }
    let [(esq, _), (dir, _)] = taludes;
    Ok(SecaoDoTrecho {
        talude_esquerdo: esq,
        talude_direito: dir,
        altura: alturas.0,
    })
}

/// Monta a tabela: uma linha por rampa do perfil, na ordem das estacas.
fn tabela(
    projeto: &Projeto,
    calculo: &Calculo,
    vazao: f64,
    n: f64,
    avisos: &mut Vec<String>,
) -> Vec<LinhaCanal> {
    let (de, ate) = match (calculo.estacas.first(), calculo.estacas.last()) {
        (Some(a), Some(b)) => (a.metros(), b.metros()),
        _ => return Vec::new(),
    };
    let rampas = rampas(&calculo.perfil, de, ate);
    // Cada rampa vira (rampa, seção montada ou falha, trecho para a tabela).
    let mut preparadas: Vec<(Rampa, f64, Result<SecaoDoTrecho, Falha>)> = Vec::new();
    for r in rampas {
        let declividade = match projeto.sentido {
            Sentido::Crescente => -r.rampa,
            Sentido::Decrescente => r.rampa,
        };
        let secao = secao_do_trecho(calculo, projeto, &r, avisos);
        preparadas.push((r, declividade, secao));
    }
    // Só as rampas com seção vão para `tabela_do_canal`; cada trecho falha sozinho.
    let mut entrada: Vec<TrechoDoCanal<Trapezoidal>> = Vec::new();
    let mut destino: Vec<Option<usize>> = Vec::new();
    let mut falhas: Vec<Option<Falha>> = Vec::new();
    for (r, declividade, secao) in &preparadas {
        let trapezio = match secao {
            Ok(s) => Trapezoidal::nova(
                projeto.largura_fundo,
                s.talude_esquerdo,
                s.talude_direito,
                s.altura,
            )
            .map_err(Falha::Civil),
            Err(f) => Err(f.clone()),
        };
        match trapezio {
            Ok(secao) => {
                destino.push(Some(entrada.len()));
                falhas.push(None);
                entrada.push(TrechoDoCanal {
                    estaca_inicio: Estaca(r.inicio),
                    estaca_fim: Estaca(r.fim),
                    declividade: *declividade,
                    n,
                    secao,
                });
            }
            Err(f) => {
                destino.push(None);
                falhas.push(Some(f));
            }
        }
    }
    let calculadas = tabela_do_canal(&entrada, vazao);
    let mut linhas = Vec::with_capacity(preparadas.len());
    for (((r, declividade, secao), destino), falha) in preparadas.iter().zip(destino).zip(falhas) {
        let calculada = destino.and_then(|i| calculadas.get(i));
        let (estado, perda, mut erro) = match calculada {
            Some(l) => match &l.resultado {
                Ok(e) => (Some(*e), l.perda, None),
                Err(e) => (None, None, Some(e.to_string())),
            },
            None => (None, None, falha.as_ref().map(Falha::texto)),
        };
        if erro.is_none() && estado.is_none() {
            erro = Some("trecho sem resultado".to_owned());
        }
        let s = secao.as_ref().ok();
        let linha = LinhaCanal {
            estaca_inicial: Estaca(r.inicio),
            estaca_final: Estaca(r.fim),
            comprimento: r.fim - r.inicio,
            declividade: *declividade,
            n,
            largura_fundo: projeto.largura_fundo,
            talude_esquerdo: s.map(|s| s.talude_esquerdo),
            talude_direito: s.map(|s| s.talude_direito),
            altura_maxima: s.map(|s| s.altura),
            estado,
            perda,
            erro,
        };
        if let Some(e) = &linha.erro {
            avisos.push(format!(
                "trecho {} a {} sem resultado: {e}",
                estaca_texto(linha.estaca_inicial, projeto.comprimento_estaca),
                estaca_texto(linha.estaca_final, projeto.comprimento_estaca)
            ));
        }
        linhas.push(linha);
    }
    linhas
}

fn regime(r: Regime) -> &'static str {
    match r {
        Regime::Subcritico => "subcritico",
        Regime::Critico => "critico",
        Regime::Supercritico => "supercritico",
    }
}

/// CSV da tabela do canal; `comprimento` é o comprimento da estaca (m) usado para escrever
/// `E n+d`. Trecho que falhou leva o texto do erro na última coluna e deixa
/// vazias as colunas que dependem do resultado; nunca se escreve NaN.
pub fn csv_do_canal(linhas: &[LinhaCanal], comprimento: f64) -> String {
    let mut t = String::from(
        "estaca_inicial;estaca_final;comprimento_m;declividade_m_m;n;largura_fundo_m;\
talude_esquerdo_hv;talude_direito_hv;altura_maxima_m;profundidade_normal_m;\
profundidade_critica_m;velocidade_ms;froude;regime;folga_m;perda_m;erro\n",
    );
    for l in linhas {
        let estado = l.estado.as_ref();
        let c = [
            estaca_texto(l.estaca_inicial, comprimento),
            estaca_texto(l.estaca_final, comprimento),
            fixo(l.comprimento, CASAS_METRICAS),
            fixo(l.declividade, CASAS_DECLIVIDADE),
            fixo(l.n, CASAS_RUGOSIDADE),
            fixo(l.largura_fundo, CASAS_METRICAS),
            fixo_opcional(l.talude_esquerdo, CASAS_METRICAS),
            fixo_opcional(l.talude_direito, CASAS_METRICAS),
            fixo_opcional(l.altura_maxima, CASAS_METRICAS),
            fixo_opcional(estado.map(|e| e.profundidade_normal), CASAS_METRICAS),
            fixo_opcional(estado.and_then(|e| e.profundidade_critica), CASAS_METRICAS),
            fixo_opcional(estado.map(|e| e.velocidade), CASAS_VELOCIDADE),
            fixo_opcional(estado.map(|e| e.froude), CASAS_VELOCIDADE),
            estado.map_or_else(String::new, |e| regime(e.regime).to_owned()),
            fixo_opcional(estado.map(|e| e.folga), CASAS_METRICAS),
            fixo_opcional(l.perda, CASAS_METRICAS),
            celula(l.erro.as_deref().unwrap_or("")),
        ];
        t.push_str(&c.join(";"));
        t.push('\n');
    }
    t
}

// ---------------------------------------------------------------------------------------
// Adução
// ---------------------------------------------------------------------------------------

fn rotulo_de(e: &ElementoDaAducao) -> (&str, usize) {
    match e {
        ElementoDaAducao::Conduto { rotulo, linha, .. }
        | ElementoDaAducao::Localizada { rotulo, linha, .. }
        | ElementoDaAducao::Canal { rotulo, linha, .. } => (rotulo, *linha),
    }
}

fn elemento(e: &ElementoDaAducao) -> Result<Elemento, ErroCivil> {
    match e {
        ElementoDaAducao::Conduto {
            rotulo,
            comprimento,
            diametro,
            formula,
            ..
        } => {
            let formula = match formula {
                FormulaDoConduto::Manning { n } => Formula::manning(*n)?,
                FormulaDoConduto::Darcy { rugosidade } => Formula::darcy(*rugosidade)?,
            };
            Ok(Elemento::Conduto(TrechoDeConduto::novo(
                rotulo.clone(),
                CircularPlena::nova(*diametro)?,
                *comprimento,
                formula,
            )?))
        }
        ElementoDaAducao::Localizada {
            rotulo, k, area, ..
        } => Ok(Elemento::Localizada(PerdaLocalizada::nova(
            rotulo.clone(),
            *k,
            *area,
        )?)),
        ElementoDaAducao::Canal {
            rotulo,
            comprimento,
            largura_fundo,
            talude_esquerdo,
            talude_direito,
            altura_maxima,
            n,
            declividade,
            ..
        } => {
            let secao = Trapezoidal::nova(
                *largura_fundo,
                *talude_esquerdo,
                *talude_direito,
                *altura_maxima,
            )?;
            let canal = Canal::novo(secao, *n, *declividade)?;
            Ok(Elemento::canal(TrechoDeCanalUniforme::novo(
                rotulo.clone(),
                canal,
                *comprimento,
            )?))
        }
    }
}

/// Monta e calcula o circuito de adução. O erro vem em texto, com o elemento e a linha.
fn circuito(projeto: &Projeto) -> Result<ResultadoDoCircuito, String> {
    let vazao = projeto
        .vazao_aducao
        .ok_or_else(|| "falta a chave `aducao.vazao`".to_owned())?;
    let queda = projeto
        .queda_bruta
        .ok_or_else(|| "falta a chave `aducao.queda_bruta`".to_owned())?;
    let mut c = Circuito::novo();
    for (n, e) in projeto.aducao.iter().enumerate() {
        let (rotulo, linha) = rotulo_de(e);
        c.adicionar(
            elemento(e)
                .map_err(|erro| format!("aducao.{} «{rotulo}» (linha {linha}): {erro}", n + 1))?,
        );
    }
    c.calcular(vazao, queda)
        .map_err(|erro| format!("adução: {erro}"))
}

fn tipo(t: TipoDeElemento) -> &'static str {
    match t {
        TipoDeElemento::Conduto => "conduto",
        TipoDeElemento::Canal => "canal",
        TipoDeElemento::Localizada => "localizada",
    }
}

/// CSV do circuito: rótulo, tipo, perda e aviso de cada elemento, e as linhas `TOTAL` e
/// `QUEDA_LIQUIDA`.
pub fn csv_do_circuito(r: &ResultadoDoCircuito) -> String {
    let mut t = String::from("rotulo;tipo;perda_m;aviso\n");
    for p in &r.perdas {
        t.push_str(&format!(
            "{};{};{};{}\n",
            celula(&p.rotulo),
            tipo(p.tipo),
            fixo(p.valor, CASAS_METRICAS),
            celula(&p.aviso.map_or_else(String::new, |a| a.to_string()))
        ));
    }
    t.push_str(&format!("TOTAL;;{};\n", fixo(r.total, CASAS_METRICAS)));
    let aviso = if r.queda_liquida < 0.0 {
        "queda líquida negativa"
    } else {
        ""
    };
    t.push_str(&format!(
        "QUEDA_LIQUIDA;;{};{aviso}\n",
        fixo(r.queda_liquida, CASAS_METRICAS)
    ));
    t
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pts(v: &[(f64, f64)]) -> Vec<Ponto2> {
        v.iter().map(|&(x, y)| Ponto2::novo(x, y)).collect()
    }

    #[test]
    fn primeira_face_distingue_sobe_quebra_no_fundo_e_desce() {
        // Sobe 3 m com talude 0,5 e segue com o mesmo talude até 5 m; depois quebra.
        let sobe = pts(&[(2.0, 4.0), (3.0, 6.0), (4.0, 8.0), (4.0, 9.0)]);
        let PrimeiraFace::Sobe { talude, altura } = primeira_face(sobe.iter()) else {
            panic!("devia subir");
        };
        assert!(tol::igual_declividade(talude, 0.5), "{talude}");
        assert!(tol::igual_comprimento(altura, 4.0), "{altura}");
        // A quebra (berma horizontal) está no próprio fundo: não é margem sem contenção.
        let berma = pts(&[(2.0, 4.0), (5.0, 4.0), (6.0, 6.0)]);
        assert_eq!(primeira_face(berma.iter()), PrimeiraFace::QuebraNoFundo);
        // Sobe menos que `tol::COMPRIMENTO` e quebra: o mesmo caso.
        let quase = pts(&[(2.0, 4.0), (2.0, 4.00005), (5.0, 4.00005)]);
        assert_eq!(primeira_face(quase.iter()), PrimeiraFace::QuebraNoFundo);
        // Desce a partir da borda (aterro) ou o lado acaba na borda: sem contenção.
        let desce = pts(&[(2.0, 4.0), (4.0, 3.0)]);
        assert_eq!(primeira_face(desce.iter()), PrimeiraFace::Desce);
        let so_borda = pts(&[(2.0, 4.0)]);
        assert_eq!(primeira_face(so_borda.iter()), PrimeiraFace::Desce);
        assert_eq!(primeira_face([].iter()), PrimeiraFace::Desce);
    }

    #[test]
    fn mensagens_das_falhas_sao_diferentes() {
        let contencao = Falha::SemContencao.texto();
        let fundo = Falha::QuebraNoFundo.texto();
        assert!(contencao.contains("margem sem contenção"), "{contencao}");
        assert!(!fundo.contains("margem sem contenção"), "{fundo}");
        assert!(fundo.contains("primeira quebra"), "{fundo}");
        // As duas continuam sendo o `ForaDoAlcance` da `civil_hidraulica`.
        let base = ErroCivil::ForaDoAlcance.to_string();
        assert!(contencao.starts_with(&base) && fundo.starts_with(&base));
    }
}

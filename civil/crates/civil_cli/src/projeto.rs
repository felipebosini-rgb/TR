//! Leitor de `projeto.txt`: linhas `chave = valor`; `#` é comentário só quando é o primeiro
//! caractere não branco da linha (no meio do valor, faz parte do valor).
//!
//! Chave desconhecida ou repetida é erro com o número da linha. Números aceitam vírgula ou
//! ponto decimal (`1.000` é 1, com aviso). Caminhos relativos valem a partir da pasta do
//! `projeto.txt`. As chaves estão em `docs/civil_cli.md`.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use civil_base::{Estaca, INTERVALO_PADRAO, Ponto2};
use civil_secao::{
    BORDA_LIVRE_MIN_PADRAO, FAIXA_PADRAO, LadoBarragem, MAX_ZONAS_BARRAGEM, MAX_ZONAS_ENSECADEIRA,
};

use crate::formato::ler_numero;

/// Erro de leitura do `projeto.txt`, com a linha quando há uma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroProjeto {
    /// Linha do arquivo (de 1 em diante), se o erro tem uma.
    pub linha: Option<usize>,
    /// O que está errado, em português.
    pub mensagem: String,
}

impl ErroProjeto {
    fn em(linha: usize, mensagem: impl Into<String>) -> Self {
        ErroProjeto {
            linha: Some(linha),
            mensagem: mensagem.into(),
        }
    }

    fn geral(mensagem: impl Into<String>) -> Self {
        ErroProjeto {
            linha: None,
            mensagem: mensagem.into(),
        }
    }
}

impl fmt::Display for ErroProjeto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.linha {
            Some(l) => write!(f, "linha {l}: {}", self.mensagem),
            None => write!(f, "{}", self.mensagem),
        }
    }
}

impl std::error::Error for ErroProjeto {}

/// Rampa máxima padrão de um acesso, em %.
pub const RAMPA_MAXIMA_PADRAO: f64 = 12.0;
/// Raio mínimo de curva padrão de um acesso, em m.
pub const RAIO_MINIMO_PADRAO: f64 = 25.0;

/// Tipo de estrutura do projeto (`canal` ou `acesso`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TipoProjeto {
    /// Canal de desvio (padrão).
    #[default]
    Canal,
    /// Acesso de obra (estrada de serviço com corte e aterro).
    Acesso,
}

/// Origem dos dados geométricos do projeto (superfícies, eixo e perfil).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fonte {
    /// Lê de um arquivo LandXML (padrão).
    #[default]
    LandXml,
    /// Lê dos objetos civis nativos do próprio desenho no CAD.
    Desenho,
}

/// Sentido do escoamento em relação às estacas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sentido {
    /// A água corre no sentido das estacas crescentes (padrão).
    Crescente,
    /// A água corre no sentido das estacas decrescentes.
    Decrescente,
}

/// Parâmetros de um lado da seção, como o `projeto.txt` os dá.
#[derive(Debug, Clone, Copy)]
pub struct ParametrosDoLado {
    /// Talude de corte em rocha (H por V).
    pub talude_rocha: f64,
    /// Altura entre bermas em rocha (0 desliga).
    pub berma_rocha_altura: f64,
    /// Largura da berma em rocha (0 desliga).
    pub berma_rocha_largura: f64,
    /// Largura da berma de transição (0 sem berma).
    pub largura_transicao: f64,
    /// Talude de corte em solo (H por V).
    pub talude_solo: f64,
    /// Altura entre bermas em solo (0 desliga).
    pub berma_solo_altura: f64,
    /// Largura da berma em solo (0 desliga).
    pub berma_solo_largura: f64,
    /// Talude de aterro (H por V).
    pub talude_aterro: f64,
}

/// Revestimento, como o `projeto.txt` o dá.
#[derive(Debug, Clone)]
pub struct RevestimentoDoProjeto {
    /// Espessura no fundo, em m.
    pub espessura_fundo: f64,
    /// Espessura nos taludes, em m.
    pub espessura_taludes: f64,
    /// Altura revestida contada do fundo, em m.
    pub altura: f64,
    /// Nome do material.
    pub material: String,
}

/// Fórmula de perda de um conduto da adução.
#[derive(Debug, Clone, Copy)]
pub enum FormulaDoConduto {
    /// Manning, com o `n`.
    Manning {
        /// Rugosidade de Manning.
        n: f64,
    },
    /// Darcy-Weisbach, com a rugosidade absoluta em m.
    Darcy {
        /// Rugosidade absoluta, em m.
        rugosidade: f64,
    },
}

/// Um elemento do circuito de adução (`aducao.N`).
#[derive(Debug, Clone)]
pub enum ElementoDaAducao {
    /// Conduto forçado circular.
    Conduto {
        /// Linha do arquivo.
        linha: usize,
        /// Rótulo.
        rotulo: String,
        /// Comprimento, em m.
        comprimento: f64,
        /// Diâmetro, em m.
        diametro: f64,
        /// Fórmula de perda.
        formula: FormulaDoConduto,
    },
    /// Perda localizada.
    Localizada {
        /// Linha do arquivo.
        linha: usize,
        /// Rótulo.
        rotulo: String,
        /// Coeficiente K.
        k: f64,
        /// Área de referência da velocidade, em m².
        area: f64,
    },
    /// Trecho de canal trapezoidal em escoamento uniforme.
    Canal {
        /// Linha do arquivo.
        linha: usize,
        /// Rótulo.
        rotulo: String,
        /// Comprimento, em m.
        comprimento: f64,
        /// Largura de fundo, em m.
        largura_fundo: f64,
        /// Talude esquerdo (H por V).
        talude_esquerdo: f64,
        /// Talude direito (H por V).
        talude_direito: f64,
        /// Altura máxima da seção, em m.
        altura_maxima: f64,
        /// `n` de Manning.
        n: f64,
        /// Declividade de fundo, em m/m.
        declividade: f64,
    },
}

/// Definição da crista de uma ensecadeira no `projeto.txt`.
#[derive(Debug, Clone, PartialEq)]
pub enum CristaDaEnsecadeira {
    /// Cota fixa constante, em m.
    CotaFixa(f64),
    /// Nome de perfil longitudinal no LandXML.
    Perfil(String),
}

/// Zona interna de uma ensecadeira no `projeto.txt` (`ensecadeira.<id>.zona.<N>`).
#[derive(Debug, Clone)]
pub struct ZonaDaEnsecadeira {
    /// Linha do arquivo.
    pub linha: usize,
    /// Nome da zona.
    pub nome: String,
    /// Nome do material de aterro.
    pub material: String,
    /// Afastamento do centro do topo em relação ao eixo, em m.
    pub afastamento: f64,
    /// Largura do topo da zona, em m (`>= 0`).
    pub largura_topo: f64,
    /// Rebaixo do topo em relação à crista, em m (`>= 0`).
    pub rebaixo_topo: f64,
    /// Talude de montante (`H:V`, `>= 0`; zero = face vertical).
    pub talude_montante: f64,
    /// Talude de jusante (`H:V`, `>= 0`; zero = face vertical).
    pub talude_jusante: f64,
}

/// Trincheira de vedação de uma ensecadeira no `projeto.txt`.
#[derive(Debug, Clone)]
pub struct TrincheiraDaEnsecadeira {
    /// Largura do fundo sobre a rocha, em m (`> 0`).
    pub largura_fundo: f64,
    /// Talude das paredes (`H:V`, `> 0`).
    pub talude: f64,
    /// Afastamento do centro do fundo em relação ao eixo, em m.
    pub afastamento: f64,
    /// Nome do material de preenchimento.
    pub material: String,
}

/// Parâmetros de uma ensecadeira nomeada no `projeto.txt` (`ensecadeira.<id>.*`).
#[derive(Debug, Clone)]
pub struct EnsecadeiraDoProjeto {
    /// Identificador curto usado nas chaves (`ensecadeira.<id>.*`).
    pub id: String,
    /// Nome único da ensecadeira (padrão = `id`).
    pub nome: String,
    /// Nome do alinhamento próprio, se informado (senão usa `Projeto::eixo`).
    pub eixo: Option<String>,
    /// Definição da cota da crista (fixa ou por perfil).
    pub crista: CristaDaEnsecadeira,
    /// Largura da crista, em m (`> 0`).
    pub largura_crista: f64,
    /// Afastamento do centro da crista em relação ao eixo, em m.
    pub afastamento_crista: f64,
    /// Talude de montante (`H:V`, `> 0`).
    pub talude_montante: f64,
    /// Talude de jusante (`H:V`, `> 0`).
    pub talude_jusante: f64,
    /// Nome do material da casca externa.
    pub material_casca: String,
    /// Zonas internas em ordem de prioridade (0 a 8).
    pub zonas: Vec<ZonaDaEnsecadeira>,
    /// Espessura de limpeza do terreno, em m (`>= 0`).
    pub espessura_limpeza: f64,
    /// Trincheira de vedação opcional.
    pub trincheira: Option<TrincheiraDaEnsecadeira>,
    /// Faixa de busca lateral, em m (`> 0`).
    pub faixa_busca: f64,
    /// Estaca inicial específica da ensecadeira, se informada.
    pub estaca_inicio: Option<Estaca>,
    /// Estaca final específica da ensecadeira, se informada.
    pub estaca_fim: Option<Estaca>,
    /// Intervalo de cálculo específico da ensecadeira, em m, se informado.
    pub intervalo: Option<f64>,
    /// Superfície de terreno própria; `None` = a do projeto.
    pub terreno: Option<String>,
    /// Superfície de rocha própria; `None` = a do projeto.
    pub rocha: Option<String>,
}

/// Berma horizontal no talude externo de uma barragem (`barragem.<id>.berma.<N>`).
#[derive(Debug, Clone, Copy)]
pub struct BermaDaBarragem {
    /// Linha do arquivo.
    pub linha: usize,
    /// Lado do talude (montante ou jusante).
    pub lado: LadoBarragem,
    /// Cota do patamar da berma, em m.
    pub cota: f64,
    /// Largura horizontal da berma, em m (`> 0`).
    pub largura: f64,
}

/// Proteção superficial de talude de uma barragem (`barragem.<id>.protecao.<N>`).
#[derive(Debug, Clone)]
pub struct ProtecaoDaBarragem {
    /// Linha do arquivo.
    pub linha: usize,
    /// Lado do talude (montante ou jusante).
    pub lado: LadoBarragem,
    /// Espessura perpendicular à face, em m (`> 0`).
    pub espessura: f64,
    /// Cota mínima de aplicação, em m.
    pub cota_minima: f64,
    /// Nome do material.
    pub material: String,
}

/// Tapete drenante na base de uma barragem (`barragem.<id>.tapete.*`).
#[derive(Debug, Clone)]
pub struct TapeteDaBarragem {
    /// Abscissa inicial, em m.
    pub x_inicio: f64,
    /// Abscissa final, em m (`> x_inicio`).
    pub x_fim: f64,
    /// Espessura, em m (`> 0`).
    pub espessura: f64,
    /// Nome do material.
    pub material: String,
}

/// Zona interna por polilinha `(x, z)` de uma barragem (`barragem.<id>.zona_polilinha.<N>`).
#[derive(Debug, Clone)]
pub struct ZonaPolilinhaDaBarragem {
    /// Linha do arquivo.
    pub linha: usize,
    /// Nome da zona.
    pub nome: String,
    /// Nome do material.
    pub material: String,
    /// Vértices `(afastamento, cota)` em m.
    pub pontos_xz: Vec<Ponto2>,
}

/// Parâmetros de uma barragem de aterro nomeada no `projeto.txt` (`barragem.<id>.*`).
#[derive(Debug, Clone)]
pub struct BarragemDoProjeto {
    /// Identificador curto usado nas chaves (`barragem.<id>.*`).
    pub id: String,
    /// Nome único da barragem (padrão = `id`).
    pub nome: String,
    /// Nome do alinhamento próprio, se informado (senão usa `Projeto::eixo`).
    pub eixo: Option<String>,
    /// Superfície de terreno própria (`barragem.<id>.terreno`); `None` = a do projeto.
    pub terreno: Option<String>,
    /// Superfície de rocha própria (`barragem.<id>.rocha`); `None` = a do projeto.
    pub rocha: Option<String>,
    /// Definição da cota da crista (fixa ou por perfil).
    pub crista: CristaDaEnsecadeira,
    /// Largura da crista, em m (`> 0`).
    pub largura_crista: f64,
    /// Afastamento do centro da crista em relação ao eixo, em m.
    pub afastamento_crista: f64,
    /// Talude de montante (`H:V`, `> 0`).
    pub talude_montante: f64,
    /// Talude de jusante (`H:V`, `> 0`).
    pub talude_jusante: f64,
    /// Nome do material da casca externa.
    pub material_casca: String,
    /// Zonas internas por medidas (0 a 8).
    pub zonas: Vec<ZonaDaEnsecadeira>,
    /// Zonas internas por polilinha `(x, z)` (0 a 8).
    pub zonas_polilinha: Vec<ZonaPolilinhaDaBarragem>,
    /// Espessura de limpeza do terreno, em m (`>= 0`).
    pub espessura_limpeza: f64,
    /// Trincheira de vedação opcional.
    pub trincheira: Option<TrincheiraDaEnsecadeira>,
    /// Bermas horizontais nos taludes externos.
    pub bermas: Vec<BermaDaBarragem>,
    /// Proteções superficiais nos taludes externos.
    pub protecoes: Vec<ProtecaoDaBarragem>,
    /// Tapete drenante opcional.
    pub tapete: Option<TapeteDaBarragem>,
    /// Nível d'água máximo opcional, em m.
    pub na_max: Option<f64>,
    /// Borda livre mínima exigida, em m (`>= 0`).
    pub borda_livre_min: f64,
    /// Faixa de busca lateral, em m (`> 0`).
    pub faixa_busca: f64,
    /// Estaca inicial específica da barragem, se informada.
    pub estaca_inicio: Option<Estaca>,
    /// Estaca final específica da barragem, se informada.
    pub estaca_fim: Option<Estaca>,
    /// Intervalo de cálculo específico da barragem, em m, se informado.
    pub intervalo: Option<f64>,
}

/// O `projeto.txt` lido e validado.
#[derive(Debug, Clone)]
pub struct Projeto {
    /// Nome livre do projeto (opcional; usado para identificar acessos no mesmo desenho).
    pub nome: Option<String>,
    /// Tipo do projeto (`canal` ou `acesso`).
    pub tipo: TipoProjeto,
    /// Rampa máxima permitida em acessos, em % (padrão 12).
    pub rampa_maxima: f64,
    /// Raio mínimo de curva horizontal permitido em acessos, em m (padrão 25).
    pub raio_minimo: f64,
    /// Pasta do `projeto.txt` (base dos caminhos relativos).
    pub pasta: PathBuf,
    /// Origem dos dados geométricos (`landxml` ou `desenho`).
    pub fonte: Fonte,
    /// Caminho do LandXML (vazio quando `fonte = desenho`).
    pub landxml: PathBuf,
    /// Nome da superfície do terreno.
    pub superficie_terreno: String,
    /// Nome da superfície da rocha, se houver.
    pub superficie_rocha: Option<String>,
    /// Nome do alinhamento, se informado.
    pub eixo: Option<String>,
    /// Nome do perfil de projeto, se informado.
    pub perfil: Option<String>,
    /// Intervalo das seções calculadas, em m (frequência do cálculo).
    pub intervalo: f64,
    /// Comprimento da estaca, em m: só para ler e escrever estacas no formato `E n+d`
    /// (independente de `intervalo`).
    pub comprimento_estaca: f64,
    /// Estaca inicial do cálculo, se informada.
    pub estaca_inicio: Option<Estaca>,
    /// Estaca final do cálculo, se informada.
    pub estaca_fim: Option<Estaca>,
    /// Largura do fundo, em m.
    pub largura_fundo: f64,
    /// Faixa de busca do talude, em m.
    pub faixa_busca: f64,
    /// Parâmetros do lado esquerdo.
    pub esquerdo: ParametrosDoLado,
    /// Parâmetros do lado direito.
    pub direito: ParametrosDoLado,
    /// Revestimento, se houver.
    pub revestimento: Option<RevestimentoDoProjeto>,
    /// Vazão de projeto, em m³/s (obrigatória só no comando `hidraulica`).
    pub vazao: Option<f64>,
    /// `n` de Manning do canal (obrigatório só no comando `hidraulica`).
    pub n_canal: Option<f64>,
    /// Sentido do escoamento.
    pub sentido: Sentido,
    /// Vazão do circuito de adução, em m³/s (obrigatória se houver qualquer `aducao.*`).
    pub vazao_aducao: Option<f64>,
    /// Queda bruta da adução, em m (obrigatória se houver qualquer `aducao.*`).
    pub queda_bruta: Option<f64>,
    /// Elementos da adução, em ordem.
    pub aducao: Vec<ElementoDaAducao>,
    /// Ensecadeiras nomeadas do projeto, na ordem de aparição no arquivo.
    pub ensecadeiras: Vec<EnsecadeiraDoProjeto>,
    /// Barragens de aterro nomeadas do projeto, na ordem de aparição no arquivo.
    pub barragens: Vec<BarragemDoProjeto>,
    /// Avisos da leitura (com a linha), por exemplo número que parece separador de milhar.
    pub avisos: Vec<String>,
}

/// Chaves por lado: valor comum em `secao.X`, sobrescrita em `secao.esquerdo.X` e
/// `secao.direito.X`.
const CHAVES_POR_LADO: [&str; 8] = [
    "talude_rocha",
    "berma_rocha_altura",
    "berma_rocha_largura",
    "largura_transicao",
    "talude_solo",
    "berma_solo_altura",
    "berma_solo_largura",
    "talude_aterro",
];

/// Chaves fixas (fora as de lado e as `aducao.N`).
const CHAVES_FIXAS: &[&str] = &[
    "nome",
    "tipo",
    "acesso.rampa_maxima",
    "acesso.raio_minimo",
    "fonte",
    "landxml",
    "superficie.terreno",
    "superficie.rocha",
    "eixo",
    "perfil",
    "estacas.intervalo",
    "estacas.comprimento",
    "estacas.inicio",
    "estacas.fim",
    "secao.largura_fundo",
    "secao.faixa_busca",
    "revestimento.espessura_fundo",
    "revestimento.espessura_taludes",
    "revestimento.altura",
    "revestimento.material",
    "hidraulica.vazao",
    "canal.n",
    "canal.sentido",
    "aducao.vazao",
    "aducao.queda_bruta",
];

#[derive(Debug, Clone, Copy)]
enum Dominio {
    Qualquer,
    NaoNegativo,
    Positivo,
}

impl Dominio {
    fn aceita(self, v: f64) -> bool {
        match self {
            Dominio::Qualquer => v.is_finite(),
            Dominio::NaoNegativo => v >= 0.0,
            Dominio::Positivo => v > 0.0,
        }
    }

    fn exigencia(self) -> &'static str {
        match self {
            Dominio::Qualquer => "um número finito",
            Dominio::NaoNegativo => "um número maior ou igual a zero",
            Dominio::Positivo => "um número maior que zero",
        }
    }
}

/// Pares `chave = valor` do arquivo, com a linha de cada um.
struct Mapa {
    itens: BTreeMap<String, (usize, String)>,
    /// Quantidade de `aducao.N` lidos, na ordem.
    aducoes: usize,
    /// Identificadores de ensecadeiras na ordem de primeira aparição.
    ensecadeira_ids: Vec<String>,
    /// Quantidade de `ensecadeira.<id>.zona.N` lidas por id.
    zonas_por_ensecadeira: BTreeMap<String, usize>,
    /// Identificadores de barragens na ordem de primeira aparição.
    barragem_ids: Vec<String>,
    /// Quantidade de `barragem.<id>.zona.N` lidas por id.
    zonas_por_barragem: BTreeMap<String, usize>,
    /// Quantidade de `barragem.<id>.zona_polilinha.N` lidas por id.
    zonas_polilinha_por_barragem: BTreeMap<String, usize>,
    /// Quantidade de `barragem.<id>.berma.N` lidas por id.
    bermas_por_barragem: BTreeMap<String, usize>,
    /// Quantidade de `barragem.<id>.protecao.N` lidas por id.
    protecoes_por_barragem: BTreeMap<String, usize>,
    /// Avisos da leitura, na ordem das linhas.
    avisos: Vec<String>,
}

fn chave_conhecida(chave: &str) -> bool {
    if CHAVES_FIXAS.contains(&chave) {
        return true;
    }
    let sem_prefixo = chave.strip_prefix("secao.").unwrap_or("");
    let sem_lado = sem_prefixo
        .strip_prefix("esquerdo.")
        .or_else(|| sem_prefixo.strip_prefix("direito."))
        .unwrap_or(sem_prefixo);
    CHAVES_POR_LADO.contains(&sem_lado)
}

/// Chaves cujo valor é texto, não número.
fn chave_de_texto(chave: &str) -> bool {
    matches!(
        chave,
        "nome"
            | "tipo"
            | "fonte"
            | "landxml"
            | "superficie.terreno"
            | "superficie.rocha"
            | "eixo"
            | "perfil"
            | "revestimento.material"
            | "canal.sentido"
    ) || chave
        .strip_prefix("aducao.")
        .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
}

/// `1.000`, `12.500`: de 1 a 3 dígitos (sem zero à esquerda), um ponto e exatamente 3 dígitos,
/// o que parece separador de milhar.
fn parece_milhar(texto: &str) -> bool {
    let t = texto.trim();
    let t = t.strip_prefix('-').unwrap_or(t);
    let Some((inteira, fracao)) = t.split_once('.') else {
        return false;
    };
    (1..=3).contains(&inteira.len())
        && inteira.bytes().all(|b| b.is_ascii_digit())
        && !inteira.starts_with('0')
        && fracao.len() == 3
        && fracao.bytes().all(|b| b.is_ascii_digit())
}

/// Aviso de número que parece ter ponto de milhar (o ponto do `projeto.txt` é decimal).
fn aviso_de_milhar(linha: usize, chave: &str, texto: &str) -> Option<String> {
    parece_milhar(texto).then(|| {
        let t = texto.trim();
        format!(
            "linha {linha}: `{chave}`: «{t}» é lido como {} (no projeto.txt o ponto é separador \
             decimal, não de milhar); se queria dizer {}, escreva «{}»",
            t.replace('.', ","),
            t.replace('.', ""),
            t.replace('.', "")
        )
    })
}

/// Número `N` de uma chave `aducao.N` canônica (sem sinal, sem zeros à esquerda).
fn numero_da_aducao(chave: &str) -> Option<usize> {
    let n: usize = chave.strip_prefix("aducao.")?.parse().ok()?;
    (chave == format!("aducao.{n}")).then_some(n)
}

impl Mapa {
    fn ler(texto: &str) -> Result<Mapa, ErroProjeto> {
        let mut mapa = Mapa {
            itens: BTreeMap::new(),
            aducoes: 0,
            ensecadeira_ids: Vec::new(),
            zonas_por_ensecadeira: BTreeMap::new(),
            barragem_ids: Vec::new(),
            zonas_por_barragem: BTreeMap::new(),
            zonas_polilinha_por_barragem: BTreeMap::new(),
            bermas_por_barragem: BTreeMap::new(),
            protecoes_por_barragem: BTreeMap::new(),
            avisos: Vec::new(),
        };
        for (indice, bruta) in texto.trim_start_matches('\u{feff}').lines().enumerate() {
            let linha = indice + 1;
            // `#` só comenta quando abre a linha; no meio do valor ele faz parte do valor.
            let conteudo = bruta.trim();
            if conteudo.is_empty() || conteudo.starts_with('#') {
                continue;
            }
            let Some((chave, valor)) = conteudo.split_once('=') else {
                return Err(ErroProjeto::em(
                    linha,
                    format!("esperado `chave = valor`, achei «{conteudo}»"),
                ));
            };
            let (chave, valor) = (chave.trim(), valor.trim());
            if chave.is_empty() {
                return Err(ErroProjeto::em(linha, "falta o nome da chave antes do `=`"));
            }
            let e_aducao = numero_da_aducao(chave);
            let e_ensecadeira = chave_de_ensecadeira(chave);
            let e_barragem = chave_de_barragem(chave);
            if e_aducao.is_none()
                && e_ensecadeira.is_none()
                && e_barragem.is_none()
                && !chave_conhecida(chave)
            {
                return Err(ErroProjeto::em(
                    linha,
                    format!("chave desconhecida `{chave}`"),
                ));
            }
            if let Some((antes, _)) = mapa.itens.get(chave) {
                return Err(ErroProjeto::em(
                    linha,
                    format!("chave `{chave}` repetida (já dada na linha {antes})"),
                ));
            }
            if valor.is_empty() {
                return Err(ErroProjeto::em(
                    linha,
                    format!("a chave `{chave}` está sem valor"),
                ));
            }
            if let Some(n) = e_aducao {
                if n != mapa.aducoes + 1 {
                    return Err(ErroProjeto::em(
                        linha,
                        format!(
                            "`{chave}` fora de ordem: os elementos da adução são contíguos e \
                             em ordem, esperado `aducao.{}`",
                            mapa.aducoes + 1
                        ),
                    ));
                }
                mapa.aducoes += 1;
                for parte in valor.split(';').skip(1) {
                    if let Some((nome, v)) = parte.split_once('=') {
                        let rotulo = format!("{chave}: {}", nome.trim());
                        if !matches!(nome.trim(), "rotulo" | "formula") {
                            mapa.avisos.extend(aviso_de_milhar(linha, &rotulo, v));
                        }
                    }
                }
            } else if let Some((id, subchave)) = e_ensecadeira {
                if !mapa.ensecadeira_ids.iter().any(|x| x == id) {
                    mapa.ensecadeira_ids.push(id.to_owned());
                }
                if let Some(n) = numero_da_zona(subchave) {
                    let atual = mapa.zonas_por_ensecadeira.get(id).copied().unwrap_or(0);
                    if n == 0 || n > MAX_ZONAS_ENSECADEIRA {
                        return Err(ErroProjeto::em(
                            linha,
                            format!(
                                "`{chave}`: índice de zona fora da faixa (aceito de 1 a \
                                {MAX_ZONAS_ENSECADEIRA})"
                            ),
                        ));
                    }
                    if n != atual + 1 {
                        return Err(ErroProjeto::em(
                            linha,
                            format!(
                                "`{chave}` fora de ordem: as zonas da ensecadeira «{id}» são \
                                contíguas e em ordem, esperado `ensecadeira.{id}.zona.{}`",
                                atual + 1
                            ),
                        ));
                    }
                    mapa.zonas_por_ensecadeira.insert(id.to_owned(), n);
                    for parte in valor.split(';') {
                        if let Some((nome, v)) = parte.split_once('=') {
                            let rotulo = format!("{chave}: {}", nome.trim());
                            if !matches!(nome.trim(), "nome" | "material") {
                                mapa.avisos.extend(aviso_de_milhar(linha, &rotulo, v));
                            }
                        }
                    }
                } else if !subchave_ensecadeira_de_texto(subchave) {
                    mapa.avisos.extend(aviso_de_milhar(linha, chave, valor));
                }
            } else if let Some((id, subchave)) = e_barragem {
                if !mapa.barragem_ids.iter().any(|x| x == id) {
                    mapa.barragem_ids.push(id.to_owned());
                }
                if let Some(n) = numero_da_zona(subchave) {
                    let atual = mapa.zonas_por_barragem.get(id).copied().unwrap_or(0);
                    if n == 0 || n > MAX_ZONAS_BARRAGEM {
                        return Err(ErroProjeto::em(
                            linha,
                            format!(
                                "`{chave}`: índice de zona fora da faixa (aceito de 1 a \
                                {MAX_ZONAS_BARRAGEM})"
                            ),
                        ));
                    }
                    if n != atual + 1 {
                        return Err(ErroProjeto::em(
                            linha,
                            format!(
                                "`{chave}` fora de ordem: as zonas da barragem «{id}» são \
                                contíguas e em ordem, esperado `barragem.{id}.zona.{}`",
                                atual + 1
                            ),
                        ));
                    }
                    mapa.zonas_por_barragem.insert(id.to_owned(), n);
                    for parte in valor.split(';') {
                        if let Some((nome, v)) = parte.split_once('=') {
                            let rotulo = format!("{chave}: {}", nome.trim());
                            if !matches!(nome.trim(), "nome" | "material") {
                                mapa.avisos.extend(aviso_de_milhar(linha, &rotulo, v));
                            }
                        }
                    }
                } else if let Some(n) = numero_da_zona_polilinha(subchave) {
                    let atual = mapa
                        .zonas_polilinha_por_barragem
                        .get(id)
                        .copied()
                        .unwrap_or(0);
                    if n == 0 || n > MAX_ZONAS_BARRAGEM {
                        return Err(ErroProjeto::em(
                            linha,
                            format!(
                                "`{chave}`: índice de zona_polilinha fora da faixa (aceito de 1 \
                                a {MAX_ZONAS_BARRAGEM})"
                            ),
                        ));
                    }
                    if n != atual + 1 {
                        return Err(ErroProjeto::em(
                            linha,
                            format!(
                                "`{chave}` fora de ordem: esperado `barragem.{id}.zona_polilinha.{}`",
                                atual + 1
                            ),
                        ));
                    }
                    mapa.zonas_polilinha_por_barragem.insert(id.to_owned(), n);
                } else if let Some(n) = numero_da_berma(subchave) {
                    let atual = mapa.bermas_por_barragem.get(id).copied().unwrap_or(0);
                    if n == 0 || n > 16 {
                        return Err(ErroProjeto::em(
                            linha,
                            format!("`{chave}`: índice de berma fora da faixa (1 a 16)"),
                        ));
                    }
                    if n != atual + 1 {
                        return Err(ErroProjeto::em(
                            linha,
                            format!(
                                "`{chave}` fora de ordem: esperado `barragem.{id}.berma.{}`",
                                atual + 1
                            ),
                        ));
                    }
                    mapa.bermas_por_barragem.insert(id.to_owned(), n);
                } else if let Some(n) = numero_da_protecao(subchave) {
                    let atual = mapa.protecoes_por_barragem.get(id).copied().unwrap_or(0);
                    if n == 0 || n > 16 {
                        return Err(ErroProjeto::em(
                            linha,
                            format!("`{chave}`: índice de proteção fora da faixa (1 a 16)"),
                        ));
                    }
                    if n != atual + 1 {
                        return Err(ErroProjeto::em(
                            linha,
                            format!(
                                "`{chave}` fora de ordem: esperado `barragem.{id}.protecao.{}`",
                                atual + 1
                            ),
                        ));
                    }
                    mapa.protecoes_por_barragem.insert(id.to_owned(), n);
                } else if !subchave_barragem_de_texto(subchave) {
                    mapa.avisos.extend(aviso_de_milhar(linha, chave, valor));
                }
            } else if !chave_de_texto(chave) {
                mapa.avisos.extend(aviso_de_milhar(linha, chave, valor));
            }
            mapa.itens
                .insert(chave.to_owned(), (linha, valor.to_owned()));
        }
        Ok(mapa)
    }

    fn texto(&self, chave: &str) -> Option<&str> {
        self.itens.get(chave).map(|(_, t)| t.as_str())
    }

    fn linha(&self, chave: &str) -> Option<usize> {
        self.itens.get(chave).map(|(l, _)| *l)
    }

    fn numero(&self, chave: &str, dominio: Dominio) -> Result<Option<f64>, ErroProjeto> {
        let Some((linha, texto)) = self.itens.get(chave) else {
            return Ok(None);
        };
        converter(*linha, chave, texto, dominio).map(Some)
    }

    fn exigir(&self, chave: &str, dominio: Dominio) -> Result<f64, ErroProjeto> {
        self.numero(chave, dominio)?
            .ok_or_else(|| ErroProjeto::geral(format!("falta a chave `{chave}`")))
    }

    /// Valor de um lado: `secao.<lado>.<x>` e, se faltar, `secao.<x>`.
    fn por_lado(&self, lado: &str, x: &str, dominio: Dominio) -> Result<Option<f64>, ErroProjeto> {
        match self.numero(&format!("secao.{lado}.{x}"), dominio)? {
            Some(v) => Ok(Some(v)),
            None => self.numero(&format!("secao.{x}"), dominio),
        }
    }

    fn exigir_por_lado(&self, lado: &str, x: &str, dominio: Dominio) -> Result<f64, ErroProjeto> {
        self.por_lado(lado, x, dominio)?.ok_or_else(|| {
            ErroProjeto::geral(format!("falta a chave `secao.{x}` (ou `secao.{lado}.{x}`)"))
        })
    }
}

fn converter(linha: usize, chave: &str, texto: &str, dominio: Dominio) -> Result<f64, ErroProjeto> {
    let valor = ler_numero(texto)
        .ok_or_else(|| ErroProjeto::em(linha, format!("`{chave}`: «{texto}» não é um número")))?;
    if dominio.aceita(valor) {
        Ok(valor)
    } else {
        Err(ErroProjeto::em(
            linha,
            format!("`{chave}`: «{texto}» deve ser {}", dominio.exigencia()),
        ))
    }
}

impl Projeto {
    /// Lê o texto de um `projeto.txt` que está em `pasta`.
    ///
    /// # Erros
    /// [`ErroProjeto`], com a linha quando o erro é de uma linha: linha sem `=`, chave
    /// desconhecida, repetida ou sem valor, número inválido ou fora do domínio, `aducao.N`
    /// fora de ordem, estaca inválida; e, sem linha, chave obrigatória que falta (inclusive
    /// `aducao.vazao` e `aducao.queda_bruta` quando há qualquer `aducao.*`).
    pub fn ler(texto: &str, pasta: &Path) -> Result<Projeto, ErroProjeto> {
        let mapa = Mapa::ler(texto)?;
        let nome = mapa.texto("nome").map(str::to_owned);
        let tipo = match mapa.texto("tipo") {
            None | Some("canal") => TipoProjeto::Canal,
            Some("acesso") => TipoProjeto::Acesso,
            Some(outro) => {
                return Err(ErroProjeto::em(
                    mapa.linha("tipo").unwrap_or(0),
                    format!("`tipo`: «{outro}» não é `canal` nem `acesso`"),
                ));
            }
        };
        let rampa_maxima = match mapa.numero("acesso.rampa_maxima", Dominio::Positivo)? {
            Some(v) if v > 100.0 => {
                return Err(ErroProjeto::em(
                    mapa.linha("acesso.rampa_maxima").unwrap_or(0),
                    format!(
                        "`acesso.rampa_maxima`: «{}» deve ser no máximo 100",
                        mapa.texto("acesso.rampa_maxima").unwrap_or("")
                    ),
                ));
            }
            Some(v) => v,
            None => RAMPA_MAXIMA_PADRAO,
        };
        let raio_minimo = mapa
            .numero("acesso.raio_minimo", Dominio::Positivo)?
            .unwrap_or(RAIO_MINIMO_PADRAO);
        let fonte = match mapa.texto("fonte") {
            None | Some("landxml") => Fonte::LandXml,
            Some("desenho") => Fonte::Desenho,
            Some(outro) => {
                return Err(ErroProjeto::em(
                    mapa.linha("fonte").unwrap_or(0),
                    format!("`fonte`: «{outro}» não é `landxml` nem `desenho`"),
                ));
            }
        };
        let mut avisos = mapa.avisos.clone();
        let landxml = match fonte {
            Fonte::LandXml => {
                let t = mapa
                    .texto("landxml")
                    .ok_or_else(|| ErroProjeto::geral("falta a chave `landxml`"))?;
                let p = PathBuf::from(t);
                if p.is_absolute() { p } else { pasta.join(p) }
            }
            Fonte::Desenho => {
                if mapa.texto("landxml").is_some() {
                    avisos.push("landxml ignorado porque fonte = desenho".to_owned());
                }
                PathBuf::new()
            }
        };
        let superficie_terreno = mapa
            .texto("superficie.terreno")
            .ok_or_else(|| ErroProjeto::geral("falta a chave `superficie.terreno`"))?
            .to_owned();
        let superficie_rocha = mapa.texto("superficie.rocha").map(str::to_owned);
        let intervalo = mapa
            .numero("estacas.intervalo", Dominio::Positivo)?
            .unwrap_or(INTERVALO_PADRAO);
        let comprimento_estaca = mapa
            .numero("estacas.comprimento", Dominio::Positivo)?
            .unwrap_or(INTERVALO_PADRAO);
        // Só vale o que a notação de estaca aceita: pede à própria API, sem repetir os limites.
        if let Err(e) = Estaca(0.0).formatar(comprimento_estaca) {
            return Err(ErroProjeto::em(
                mapa.linha("estacas.comprimento").unwrap_or(0),
                format!(
                    "`estacas.comprimento`: «{}» não serve como comprimento de estaca ({e}); a \
                     notação `E n+d` aceita de 1 mm a 1e12 m",
                    mapa.texto("estacas.comprimento").unwrap_or("")
                ),
            ));
        }
        let estaca = |chave: &str| -> Result<Option<Estaca>, ErroProjeto> {
            let Some((linha, texto)) = mapa.itens.get(chave) else {
                return Ok(None);
            };
            if let Some(m) = ler_numero(texto) {
                return Ok(Some(Estaca(m)));
            }
            Estaca::ler(texto, comprimento_estaca).map(Some).map_err(|_| {
                ErroProjeto::em(
                    *linha,
                    format!(
                        "`{chave}`: «{texto}» não é metro nem estaca (exemplos: 250 ou E 12+10,000)"
                    ),
                )
            })
        };
        let estaca_inicio = estaca("estacas.inicio")?;
        let estaca_fim = estaca("estacas.fim")?;
        let tem_canal = mapa.itens.keys().any(|k| k.starts_with("secao."));
        let tem_ensecadeiras = !mapa.ensecadeira_ids.is_empty();
        let tem_barragens = !mapa.barragem_ids.is_empty();
        let com_rocha = superficie_rocha.is_some();
        let (largura_fundo, faixa_busca, esquerdo, direito) =
            if tem_canal || (!tem_ensecadeiras && !tem_barragens) {
                let lf = mapa.exigir("secao.largura_fundo", Dominio::NaoNegativo)?;
                let fb = mapa
                    .numero("secao.faixa_busca", Dominio::Positivo)?
                    .unwrap_or(FAIXA_PADRAO);
                let esq = lado(&mapa, "esquerdo", com_rocha)?;
                let dir = lado(&mapa, "direito", com_rocha)?;
                (lf, fb, esq, dir)
            } else {
                let neutro = ParametrosDoLado {
                    talude_rocha: 0.0,
                    berma_rocha_altura: 0.0,
                    berma_rocha_largura: 0.0,
                    largura_transicao: 0.0,
                    talude_solo: 0.0,
                    berma_solo_altura: 0.0,
                    berma_solo_largura: 0.0,
                    talude_aterro: 0.0,
                };
                (0.0, FAIXA_PADRAO, neutro, neutro)
            };
        let revestimento = revestimento(&mapa)?;
        let sentido = match mapa.texto("canal.sentido") {
            None | Some("crescente") => Sentido::Crescente,
            Some("decrescente") => Sentido::Decrescente,
            Some(outro) => {
                return Err(ErroProjeto::em(
                    mapa.linha("canal.sentido").unwrap_or(0),
                    format!("`canal.sentido`: «{outro}» não é `crescente` nem `decrescente`"),
                ));
            }
        };
        let vazao_aducao = mapa.numero("aducao.vazao", Dominio::Positivo)?;
        let queda_bruta = mapa.numero("aducao.queda_bruta", Dominio::NaoNegativo)?;
        let mut aducao = Vec::with_capacity(mapa.aducoes);
        for n in 1..=mapa.aducoes {
            let chave = format!("aducao.{n}");
            if let Some((linha, valor)) = mapa.itens.get(&chave) {
                aducao.push(elemento_da_aducao(n, *linha, valor)?);
            }
        }
        if mapa.aducoes > 0 || vazao_aducao.is_some() || queda_bruta.is_some() {
            match (vazao_aducao, queda_bruta) {
                (Some(_), Some(_)) => {}
                (None, Some(_)) => {
                    return Err(ErroProjeto::geral(
                        "falta a chave `aducao.vazao` (m³/s): a adução tem chaves `aducao.*` e o \
                         circuito usa a própria vazão, nunca a de `hidraulica.vazao`",
                    ));
                }
                (Some(_), None) => {
                    return Err(ErroProjeto::geral(
                        "falta a chave `aducao.queda_bruta` (m): a adução tem chaves `aducao.*`",
                    ));
                }
                (None, None) => {
                    return Err(ErroProjeto::geral(
                        "faltam as chaves `aducao.vazao` (m³/s) e `aducao.queda_bruta` (m): a \
                         adução tem chaves `aducao.*`",
                    ));
                }
            }
        }
        let ensecadeiras = ler_ensecadeiras(&mapa, comprimento_estaca)?;
        let barragens = ler_barragens(&mapa, comprimento_estaca)?;
        Ok(Projeto {
            nome,
            tipo,
            rampa_maxima,
            raio_minimo,
            pasta: pasta.to_path_buf(),
            fonte,
            landxml,
            superficie_terreno,
            superficie_rocha,
            eixo: mapa.texto("eixo").map(str::to_owned),
            perfil: mapa.texto("perfil").map(str::to_owned),
            intervalo,
            comprimento_estaca,
            estaca_inicio,
            estaca_fim,
            largura_fundo,
            faixa_busca,
            esquerdo,
            direito,
            revestimento,
            vazao: mapa.numero("hidraulica.vazao", Dominio::Positivo)?,
            n_canal: mapa.numero("canal.n", Dominio::Positivo)?,
            sentido,
            vazao_aducao,
            queda_bruta,
            aducao,
            ensecadeiras,
            barragens,
            avisos,
        })
    }
}

/// Altura e largura de uma berma: as duas ou nenhuma (valor zero numa delas desliga).
fn berma(mapa: &Mapa, lado: &str, altura: &str, largura: &str) -> Result<(f64, f64), ErroProjeto> {
    let a = mapa.por_lado(lado, altura, Dominio::NaoNegativo)?;
    let l = mapa.por_lado(lado, largura, Dominio::NaoNegativo)?;
    match (a, l) {
        (Some(a), Some(l)) => Ok((a, l)),
        (None, None) => Ok((0.0, 0.0)),
        (Some(a), None) if a > 0.0 => Err(ErroProjeto::geral(format!(
            "falta a chave `secao.{largura}` (ou `secao.{lado}.{largura}`): a berma precisa de \
             altura e largura"
        ))),
        (None, Some(l)) if l > 0.0 => Err(ErroProjeto::geral(format!(
            "falta a chave `secao.{altura}` (ou `secao.{lado}.{altura}`): a berma precisa de \
             altura e largura"
        ))),
        _ => Ok((0.0, 0.0)),
    }
}

fn lado(mapa: &Mapa, nome: &str, com_rocha: bool) -> Result<ParametrosDoLado, ErroProjeto> {
    let talude_solo = mapa.exigir_por_lado(nome, "talude_solo", Dominio::NaoNegativo)?;
    let talude_aterro = mapa.exigir_por_lado(nome, "talude_aterro", Dominio::NaoNegativo)?;
    // Sem superfície de rocha o talude de rocha não é usado: vale o de solo.
    let talude_rocha = if com_rocha {
        mapa.exigir_por_lado(nome, "talude_rocha", Dominio::NaoNegativo)?
    } else {
        mapa.por_lado(nome, "talude_rocha", Dominio::NaoNegativo)?
            .unwrap_or(talude_solo)
    };
    let (berma_rocha_altura, berma_rocha_largura) =
        berma(mapa, nome, "berma_rocha_altura", "berma_rocha_largura")?;
    let (berma_solo_altura, berma_solo_largura) =
        berma(mapa, nome, "berma_solo_altura", "berma_solo_largura")?;
    Ok(ParametrosDoLado {
        talude_rocha,
        berma_rocha_altura,
        berma_rocha_largura,
        largura_transicao: mapa
            .por_lado(nome, "largura_transicao", Dominio::NaoNegativo)?
            .unwrap_or(0.0),
        talude_solo,
        berma_solo_altura,
        berma_solo_largura,
        talude_aterro,
    })
}

fn revestimento(mapa: &Mapa) -> Result<Option<RevestimentoDoProjeto>, ErroProjeto> {
    let chaves = [
        "revestimento.espessura_fundo",
        "revestimento.espessura_taludes",
        "revestimento.altura",
        "revestimento.material",
    ];
    if !chaves.iter().any(|c| mapa.itens.contains_key(*c)) {
        return Ok(None);
    }
    Ok(Some(RevestimentoDoProjeto {
        espessura_fundo: mapa.exigir("revestimento.espessura_fundo", Dominio::NaoNegativo)?,
        espessura_taludes: mapa.exigir("revestimento.espessura_taludes", Dominio::NaoNegativo)?,
        altura: mapa.exigir("revestimento.altura", Dominio::NaoNegativo)?,
        material: mapa
            .texto("revestimento.material")
            .unwrap_or("revestimento")
            .to_owned(),
    }))
}

/// Campos `nome=valor` de um elemento da adução.
struct Campos {
    chave: String,
    linha: usize,
    itens: BTreeMap<String, String>,
}

impl Campos {
    fn texto(&self, nome: &str) -> Option<&str> {
        self.itens.get(nome).map(String::as_str)
    }

    fn numero(&self, nome: &str, dominio: Dominio) -> Result<Option<f64>, ErroProjeto> {
        match self.itens.get(nome) {
            None => Ok(None),
            Some(t) => {
                let rotulo = format!("{}: {nome}", self.chave);
                converter(self.linha, &rotulo, t, dominio).map(Some)
            }
        }
    }

    fn exigir(&self, nome: &str, dominio: Dominio) -> Result<f64, ErroProjeto> {
        self.numero(nome, dominio)?.ok_or_else(|| {
            ErroProjeto::em(
                self.linha,
                format!("{}: falta o campo `{nome}`", self.chave),
            )
        })
    }
}

fn elemento_da_aducao(
    n: usize,
    linha: usize,
    valor: &str,
) -> Result<ElementoDaAducao, ErroProjeto> {
    let chave = format!("aducao.{n}");
    let mut partes = valor.split(';');
    let tipo = partes.next().map_or("", str::trim);
    let permitidos: &[&str] = match tipo {
        "conduto" => &[
            "rotulo",
            "comprimento",
            "diametro",
            "formula",
            "n",
            "rugosidade",
        ],
        "localizada" => &["rotulo", "k", "area"],
        "canal" => &[
            "rotulo",
            "comprimento",
            "largura_fundo",
            "talude_esquerdo",
            "talude_direito",
            "altura_maxima",
            "n",
            "declividade",
        ],
        outro => {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: tipo «{outro}» desconhecido (use conduto, localizada ou canal)"),
            ));
        }
    };
    let mut itens = BTreeMap::new();
    for parte in partes.map(str::trim).filter(|p| !p.is_empty()) {
        let Some((nome, v)) = parte.split_once('=') else {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: esperado `campo=valor`, achei «{parte}»"),
            ));
        };
        let (nome, v) = (nome.trim(), v.trim());
        if !permitidos.contains(&nome) {
            return Err(ErroProjeto::em(
                linha,
                format!(
                    "{chave}: campo `{nome}` desconhecido em `{tipo}` (campos: {})",
                    permitidos.join(", ")
                ),
            ));
        }
        if v.is_empty() {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: o campo `{nome}` está sem valor"),
            ));
        }
        if itens.insert(nome.to_owned(), v.to_owned()).is_some() {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: campo `{nome}` repetido"),
            ));
        }
    }
    let campos = Campos {
        chave: chave.clone(),
        linha,
        itens,
    };
    let rotulo = campos.texto("rotulo").map_or(chave.clone(), str::to_owned);
    match tipo {
        "conduto" => {
            let formula = match campos.texto("formula") {
                Some("manning") => {
                    proibir(&campos, "rugosidade", "manning")?;
                    FormulaDoConduto::Manning {
                        n: campos.exigir("n", Dominio::Positivo)?,
                    }
                }
                Some("darcy") => {
                    proibir(&campos, "n", "darcy")?;
                    FormulaDoConduto::Darcy {
                        rugosidade: campos.exigir("rugosidade", Dominio::NaoNegativo)?,
                    }
                }
                Some(outra) => {
                    return Err(ErroProjeto::em(
                        linha,
                        format!("{chave}: fórmula «{outra}» desconhecida (use manning ou darcy)"),
                    ));
                }
                None => {
                    return Err(ErroProjeto::em(
                        linha,
                        format!("{chave}: falta o campo `formula` (manning ou darcy)"),
                    ));
                }
            };
            Ok(ElementoDaAducao::Conduto {
                linha,
                rotulo,
                comprimento: campos.exigir("comprimento", Dominio::Positivo)?,
                diametro: campos.exigir("diametro", Dominio::Positivo)?,
                formula,
            })
        }
        "localizada" => Ok(ElementoDaAducao::Localizada {
            linha,
            rotulo,
            k: campos.exigir("k", Dominio::NaoNegativo)?,
            area: campos.exigir("area", Dominio::Positivo)?,
        }),
        _ => Ok(ElementoDaAducao::Canal {
            linha,
            rotulo,
            comprimento: campos.exigir("comprimento", Dominio::Positivo)?,
            largura_fundo: campos.exigir("largura_fundo", Dominio::NaoNegativo)?,
            talude_esquerdo: campos.exigir("talude_esquerdo", Dominio::NaoNegativo)?,
            talude_direito: campos.exigir("talude_direito", Dominio::NaoNegativo)?,
            altura_maxima: campos.exigir("altura_maxima", Dominio::Positivo)?,
            n: campos.exigir("n", Dominio::Positivo)?,
            declividade: campos.exigir("declividade", Dominio::Positivo)?,
        }),
    }
}

fn proibir(campos: &Campos, nome: &str, formula: &str) -> Result<(), ErroProjeto> {
    if campos.itens.contains_key(nome) {
        Err(ErroProjeto::em(
            campos.linha,
            format!(
                "{}: o campo `{nome}` não vale para a fórmula {formula}",
                campos.chave
            ),
        ))
    } else {
        Ok(())
    }
}

/// Chaves que [`conferir_rascunho`] completa com um valor provisório quando faltam: o rascunho
/// (projeto incompleto) é permitido, mas o leitor exige estas chaves.
pub const CHAVES_OBRIGATORIAS: [&str; 6] = [
    "landxml",
    "superficie.terreno",
    "secao.largura_fundo",
    "secao.talude_solo",
    "secao.talude_aterro",
    "secao.talude_rocha",
];

/// Confere um projeto incompleto (rascunho) com as regras do [`Projeto::ler`], sem exigir as
/// chaves de [`CHAVES_OBRIGATORIAS`]: as que faltam recebem um valor provisório só para a
/// conferência (o texto não é alterado). Devolve os avisos da leitura.
///
/// O plugin usa esta função antes de gravar um pedido de edição, para que o desenho nunca
/// receba um projeto que o leitor recusaria por causa de um erro de linha ou de domínio.
///
/// # Erros
/// Os mesmos erros de linha do [`Projeto::ler`] (linha sem `=`, chave desconhecida, repetida
/// ou sem valor, número inválido, `aducao.N` fora de ordem). Falta de chave obrigatória não é
/// erro aqui; falta de par da berma e de adução, sim (são regras do leitor).
pub fn conferir_rascunho(texto: &str) -> Result<Vec<String>, ErroProjeto> {
    use std::fmt::Write as _;
    let mapa = Mapa::ler(texto)?;
    let mut completo = texto.to_owned();
    if !texto.is_empty() && !texto.ends_with('\n') {
        completo.push('\n');
    }
    let fonte_desenho = mapa.texto("fonte") == Some("desenho");
    for chave in CHAVES_OBRIGATORIAS {
        if mapa.itens.contains_key(chave) || (chave == "landxml" && fonte_desenho) {
            continue;
        }
        let provisorio = match chave {
            "landxml" => "rascunho.xml",
            "superficie.terreno" => "rascunho",
            "secao.largura_fundo" => "0",
            _ => "1",
        };
        let _ = writeln!(completo, "{chave} = {provisorio}");
    }
    Projeto::ler(&completo, Path::new("")).map(|projeto| projeto.avisos)
}

const SUBCHAVES_ENSECADEIRA: &[&str] = &[
    "nome",
    "eixo",
    "cota_crista",
    "perfil",
    "largura_crista",
    "afastamento_crista",
    "talude_montante",
    "talude_jusante",
    "material_casca",
    "espessura_limpeza",
    "faixa_busca",
    "estacas.inicio",
    "estacas.fim",
    "estacas.intervalo",
    "trincheira.largura_fundo",
    "trincheira.talude",
    "trincheira.afastamento",
    "trincheira.material",
    "terreno",
    "rocha",
];

fn numero_da_zona(subchave: &str) -> Option<usize> {
    let resto = subchave.strip_prefix("zona.")?;
    let n: usize = resto.parse().ok()?;
    (subchave == format!("zona.{n}")).then_some(n)
}

fn chave_de_ensecadeira(chave: &str) -> Option<(&str, &str)> {
    let resto = chave.strip_prefix("ensecadeira.")?;
    let (id, sub) = resto.split_once('.')?;
    if id.is_empty() || id.chars().any(char::is_whitespace) {
        return None;
    }
    if SUBCHAVES_ENSECADEIRA.contains(&sub) || numero_da_zona(sub).is_some() {
        Some((id, sub))
    } else {
        None
    }
}

fn subchave_ensecadeira_de_texto(subchave: &str) -> bool {
    matches!(
        subchave,
        "nome"
            | "eixo"
            | "perfil"
            | "material_casca"
            | "trincheira.material"
            | "estacas.inicio"
            | "estacas.fim"
            | "terreno"
            | "rocha"
    )
}

fn ler_ensecadeiras(
    mapa: &Mapa,
    comprimento_estaca: f64,
) -> Result<Vec<EnsecadeiraDoProjeto>, ErroProjeto> {
    let mut lista = Vec::with_capacity(mapa.ensecadeira_ids.len());
    for id in &mapa.ensecadeira_ids {
        let ch = |sub: &str| format!("ensecadeira.{id}.{sub}");
        let nome = mapa.texto(&ch("nome")).unwrap_or(id).to_owned();
        if lista.iter().any(|e: &EnsecadeiraDoProjeto| e.nome == nome) {
            return Err(ErroProjeto::geral(format!(
                "nome de ensecadeira repetido: «{nome}»"
            )));
        }

        let cota_fixa = mapa.numero(&ch("cota_crista"), Dominio::Qualquer)?;
        let perfil = mapa.texto(&ch("perfil")).map(str::to_owned);
        let crista = match (cota_fixa, perfil) {
            (Some(z), None) => CristaDaEnsecadeira::CotaFixa(z),
            (None, Some(pf)) => CristaDaEnsecadeira::Perfil(pf),
            (Some(_), Some(_)) => {
                return Err(ErroProjeto::geral(format!(
                    "ensecadeira «{nome}»: informe apenas `{}` ou `{}`, não os dois",
                    ch("cota_crista"),
                    ch("perfil")
                )));
            }
            (None, None) => {
                return Err(ErroProjeto::geral(format!(
                    "ensecadeira «{nome}»: falta `{}` ou `{}`",
                    ch("cota_crista"),
                    ch("perfil")
                )));
            }
        };

        let largura_crista = mapa.exigir(&ch("largura_crista"), Dominio::Positivo)?;
        let afastamento_crista = mapa
            .numero(&ch("afastamento_crista"), Dominio::Qualquer)?
            .unwrap_or(0.0);
        let talude_montante = mapa.exigir(&ch("talude_montante"), Dominio::Positivo)?;
        let talude_jusante = mapa.exigir(&ch("talude_jusante"), Dominio::Positivo)?;
        let material_casca = mapa
            .texto(&ch("material_casca"))
            .ok_or_else(|| ErroProjeto::geral(format!("falta a chave `{}`", ch("material_casca"))))?
            .to_owned();
        let espessura_limpeza = mapa
            .numero(&ch("espessura_limpeza"), Dominio::NaoNegativo)?
            .unwrap_or(0.0);
        let faixa_busca = mapa
            .numero(&ch("faixa_busca"), Dominio::Positivo)?
            .unwrap_or(FAIXA_PADRAO);

        let estaca_opt = |sub: &str| -> Result<Option<Estaca>, ErroProjeto> {
            let chave = ch(sub);
            let Some((linha, texto)) = mapa.itens.get(&chave) else {
                return Ok(None);
            };
            if let Some(m) = ler_numero(texto) {
                return Ok(Some(Estaca(m)));
            }
            Estaca::ler(texto, comprimento_estaca).map(Some).map_err(|_| {
                ErroProjeto::em(
                    *linha,
                    format!(
                        "`{chave}`: «{texto}» não é metro nem estaca (exemplos: 250 ou E 12+10,000)"
                    ),
                )
            })
        };
        let estaca_inicio = estaca_opt("estacas.inicio")?;
        let estaca_fim = estaca_opt("estacas.fim")?;
        let intervalo = mapa.numero(&ch("estacas.intervalo"), Dominio::Positivo)?;

        let n_zonas = mapa.zonas_por_ensecadeira.get(id).copied().unwrap_or(0);
        let mut zonas = Vec::with_capacity(n_zonas);
        for n in 1..=n_zonas {
            let chave_z = ch(&format!("zona.{n}"));
            if let Some((linha, valor)) = mapa.itens.get(&chave_z) {
                zonas.push(ler_zona_ensecadeira(&chave_z, n, *linha, valor)?);
            }
        }

        let tr_chaves = [
            ch("trincheira.largura_fundo"),
            ch("trincheira.talude"),
            ch("trincheira.afastamento"),
            ch("trincheira.material"),
        ];
        let trincheira = if tr_chaves.iter().any(|c| mapa.itens.contains_key(c)) {
            Some(TrincheiraDaEnsecadeira {
                largura_fundo: mapa.exigir(&ch("trincheira.largura_fundo"), Dominio::Positivo)?,
                talude: mapa.exigir(&ch("trincheira.talude"), Dominio::Positivo)?,
                afastamento: mapa
                    .numero(&ch("trincheira.afastamento"), Dominio::Qualquer)?
                    .unwrap_or(0.0),
                material: mapa
                    .texto(&ch("trincheira.material"))
                    .ok_or_else(|| {
                        ErroProjeto::geral(format!("falta a chave `{}`", ch("trincheira.material")))
                    })?
                    .to_owned(),
            })
        } else {
            None
        };

        lista.push(EnsecadeiraDoProjeto {
            id: id.clone(),
            nome,
            eixo: mapa.texto(&ch("eixo")).map(str::to_owned),
            crista,
            largura_crista,
            afastamento_crista,
            talude_montante,
            talude_jusante,
            material_casca,
            zonas,
            espessura_limpeza,
            trincheira,
            faixa_busca,
            estaca_inicio,
            estaca_fim,
            intervalo,
            terreno: mapa.texto(&ch("terreno")).map(str::to_owned),
            rocha: mapa.texto(&ch("rocha")).map(str::to_owned),
        });
    }
    Ok(lista)
}

fn ler_zona_ensecadeira(
    chave: &str,
    n: usize,
    linha: usize,
    valor: &str,
) -> Result<ZonaDaEnsecadeira, ErroProjeto> {
    const PERMITIDOS: &[&str] = &[
        "nome",
        "material",
        "afastamento",
        "largura_topo",
        "rebaixo_topo",
        "talude_montante",
        "talude_jusante",
    ];
    let mut itens = BTreeMap::new();
    for parte in valor.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let Some((nome, v)) = parte.split_once('=') else {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: esperado `campo=valor`, achei «{parte}»"),
            ));
        };
        let (nome, v) = (nome.trim(), v.trim());
        if !PERMITIDOS.contains(&nome) {
            return Err(ErroProjeto::em(
                linha,
                format!(
                    "{chave}: campo `{nome}` desconhecido (campos: {})",
                    PERMITIDOS.join(", ")
                ),
            ));
        }
        if v.is_empty() {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: o campo `{nome}` está sem valor"),
            ));
        }
        if itens.insert(nome.to_owned(), v.to_owned()).is_some() {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: campo `{nome}` repetido"),
            ));
        }
    }
    let campos = Campos {
        chave: chave.to_owned(),
        linha,
        itens,
    };
    let nome = campos
        .texto("nome")
        .map_or_else(|| format!("zona.{n}"), str::to_owned);
    let material = campos
        .texto("material")
        .ok_or_else(|| ErroProjeto::em(linha, format!("{chave}: falta o campo `material`")))?
        .to_owned();
    Ok(ZonaDaEnsecadeira {
        linha,
        nome,
        material,
        afastamento: campos
            .numero("afastamento", Dominio::Qualquer)?
            .unwrap_or(0.0),
        largura_topo: campos.exigir("largura_topo", Dominio::NaoNegativo)?,
        rebaixo_topo: campos
            .numero("rebaixo_topo", Dominio::NaoNegativo)?
            .unwrap_or(0.0),
        talude_montante: campos.exigir("talude_montante", Dominio::NaoNegativo)?,
        talude_jusante: campos.exigir("talude_jusante", Dominio::NaoNegativo)?,
    })
}

const SUBCHAVES_BARRAGEM: &[&str] = &[
    "nome",
    "eixo",
    "terreno",
    "rocha",
    "cota_crista",
    "perfil",
    "largura_crista",
    "afastamento_crista",
    "talude_montante",
    "talude_jusante",
    "material_casca",
    "espessura_limpeza",
    "faixa_busca",
    "estacas.inicio",
    "estacas.fim",
    "estacas.intervalo",
    "trincheira.largura_fundo",
    "trincheira.talude",
    "trincheira.afastamento",
    "trincheira.material",
    "tapete.x_inicio",
    "tapete.x_fim",
    "tapete.espessura",
    "tapete.material",
    "na_max",
    "borda_livre_min",
];

fn numero_com_prefixo(subchave: &str, prefixo: &str) -> Option<usize> {
    let resto = subchave.strip_prefix(prefixo)?;
    let n: usize = resto.parse().ok()?;
    (subchave == format!("{prefixo}{n}")).then_some(n)
}

fn numero_da_zona_polilinha(subchave: &str) -> Option<usize> {
    numero_com_prefixo(subchave, "zona_polilinha.")
}

fn numero_da_berma(subchave: &str) -> Option<usize> {
    numero_com_prefixo(subchave, "berma.")
}

fn numero_da_protecao(subchave: &str) -> Option<usize> {
    numero_com_prefixo(subchave, "protecao.")
}

fn chave_de_barragem(chave: &str) -> Option<(&str, &str)> {
    let resto = chave.strip_prefix("barragem.")?;
    let (id, sub) = resto.split_once('.')?;
    if id.is_empty() || id.chars().any(char::is_whitespace) {
        return None;
    }
    if SUBCHAVES_BARRAGEM.contains(&sub)
        || numero_da_zona(sub).is_some()
        || numero_da_zona_polilinha(sub).is_some()
        || numero_da_berma(sub).is_some()
        || numero_da_protecao(sub).is_some()
    {
        Some((id, sub))
    } else {
        None
    }
}

fn subchave_barragem_de_texto(subchave: &str) -> bool {
    subchave_ensecadeira_de_texto(subchave)
        || subchave == "tapete.material"
        || subchave == "terreno"
        || subchave == "rocha"
}

fn ler_barragens(
    mapa: &Mapa,
    comprimento_estaca: f64,
) -> Result<Vec<BarragemDoProjeto>, ErroProjeto> {
    let mut lista = Vec::with_capacity(mapa.barragem_ids.len());
    for id in &mapa.barragem_ids {
        let ch = |sub: &str| format!("barragem.{id}.{sub}");
        let nome = mapa.texto(&ch("nome")).unwrap_or(id).to_owned();
        let terreno = mapa.texto(&ch("terreno")).map(str::to_owned);
        let rocha = mapa.texto(&ch("rocha")).map(str::to_owned);
        if lista.iter().any(|b: &BarragemDoProjeto| b.nome == nome) {
            return Err(ErroProjeto::geral(format!(
                "nome de barragem repetido: «{nome}»"
            )));
        }

        let cota_fixa = mapa.numero(&ch("cota_crista"), Dominio::Qualquer)?;
        let perfil = mapa.texto(&ch("perfil")).map(str::to_owned);
        let crista = match (cota_fixa, perfil) {
            (Some(z), None) => CristaDaEnsecadeira::CotaFixa(z),
            (None, Some(pf)) => CristaDaEnsecadeira::Perfil(pf),
            (Some(_), Some(_)) => {
                return Err(ErroProjeto::geral(format!(
                    "barragem «{nome}»: informe apenas `{}` ou `{}`, não os dois",
                    ch("cota_crista"),
                    ch("perfil")
                )));
            }
            (None, None) => {
                return Err(ErroProjeto::geral(format!(
                    "barragem «{nome}»: falta `{}` ou `{}`",
                    ch("cota_crista"),
                    ch("perfil")
                )));
            }
        };

        let largura_crista = mapa.exigir(&ch("largura_crista"), Dominio::Positivo)?;
        let afastamento_crista = mapa
            .numero(&ch("afastamento_crista"), Dominio::Qualquer)?
            .unwrap_or(0.0);
        let talude_montante = mapa.exigir(&ch("talude_montante"), Dominio::Positivo)?;
        let talude_jusante = mapa.exigir(&ch("talude_jusante"), Dominio::Positivo)?;
        let material_casca = mapa
            .texto(&ch("material_casca"))
            .ok_or_else(|| ErroProjeto::geral(format!("falta a chave `{}`", ch("material_casca"))))?
            .to_owned();
        let espessura_limpeza = mapa
            .numero(&ch("espessura_limpeza"), Dominio::NaoNegativo)?
            .unwrap_or(0.0);
        let faixa_busca = mapa
            .numero(&ch("faixa_busca"), Dominio::Positivo)?
            .unwrap_or(FAIXA_PADRAO);

        let estaca_opt = |sub: &str| -> Result<Option<Estaca>, ErroProjeto> {
            let chave = ch(sub);
            let Some((linha, texto)) = mapa.itens.get(&chave) else {
                return Ok(None);
            };
            if let Some(m) = ler_numero(texto) {
                return Ok(Some(Estaca(m)));
            }
            Estaca::ler(texto, comprimento_estaca).map(Some).map_err(|_| {
                ErroProjeto::em(
                    *linha,
                    format!(
                        "`{chave}`: «{texto}» não é metro nem estaca (exemplos: 250 ou E 12+10,000)"
                    ),
                )
            })
        };
        let estaca_inicio = estaca_opt("estacas.inicio")?;
        let estaca_fim = estaca_opt("estacas.fim")?;
        let intervalo = mapa.numero(&ch("estacas.intervalo"), Dominio::Positivo)?;

        let n_zonas = mapa.zonas_por_barragem.get(id).copied().unwrap_or(0);
        let mut zonas = Vec::with_capacity(n_zonas);
        for n in 1..=n_zonas {
            let chave_z = ch(&format!("zona.{n}"));
            if let Some((linha, valor)) = mapa.itens.get(&chave_z) {
                zonas.push(ler_zona_ensecadeira(&chave_z, n, *linha, valor)?);
            }
        }

        let n_poli = mapa
            .zonas_polilinha_por_barragem
            .get(id)
            .copied()
            .unwrap_or(0);
        let mut zonas_polilinha = Vec::with_capacity(n_poli);
        for n in 1..=n_poli {
            let chave_p = ch(&format!("zona_polilinha.{n}"));
            if let Some((linha, valor)) = mapa.itens.get(&chave_p) {
                zonas_polilinha.push(ler_zona_polilinha_barragem(&chave_p, n, *linha, valor)?);
            }
        }

        let n_bermas = mapa.bermas_por_barragem.get(id).copied().unwrap_or(0);
        let mut bermas = Vec::with_capacity(n_bermas);
        for n in 1..=n_bermas {
            let chave_b = ch(&format!("berma.{n}"));
            if let Some((linha, valor)) = mapa.itens.get(&chave_b) {
                bermas.push(ler_berma_barragem(&chave_b, *linha, valor)?);
            }
        }

        let n_protecoes = mapa.protecoes_por_barragem.get(id).copied().unwrap_or(0);
        let mut protecoes = Vec::with_capacity(n_protecoes);
        for n in 1..=n_protecoes {
            let chave_pr = ch(&format!("protecao.{n}"));
            if let Some((linha, valor)) = mapa.itens.get(&chave_pr) {
                protecoes.push(ler_protecao_barragem(&chave_pr, *linha, valor)?);
            }
        }

        let tr_chaves = [
            ch("trincheira.largura_fundo"),
            ch("trincheira.talude"),
            ch("trincheira.afastamento"),
            ch("trincheira.material"),
        ];
        let trincheira = if tr_chaves.iter().any(|c| mapa.itens.contains_key(c)) {
            Some(TrincheiraDaEnsecadeira {
                largura_fundo: mapa.exigir(&ch("trincheira.largura_fundo"), Dominio::Positivo)?,
                talude: mapa.exigir(&ch("trincheira.talude"), Dominio::Positivo)?,
                afastamento: mapa
                    .numero(&ch("trincheira.afastamento"), Dominio::Qualquer)?
                    .unwrap_or(0.0),
                material: mapa
                    .texto(&ch("trincheira.material"))
                    .ok_or_else(|| {
                        ErroProjeto::geral(format!("falta a chave `{}`", ch("trincheira.material")))
                    })?
                    .to_owned(),
            })
        } else {
            None
        };

        let tp_chaves = [
            ch("tapete.x_inicio"),
            ch("tapete.x_fim"),
            ch("tapete.espessura"),
            ch("tapete.material"),
        ];
        let tapete = if tp_chaves.iter().any(|c| mapa.itens.contains_key(c)) {
            Some(TapeteDaBarragem {
                x_inicio: mapa.exigir(&ch("tapete.x_inicio"), Dominio::Qualquer)?,
                x_fim: mapa.exigir(&ch("tapete.x_fim"), Dominio::Qualquer)?,
                espessura: mapa.exigir(&ch("tapete.espessura"), Dominio::Positivo)?,
                material: mapa
                    .texto(&ch("tapete.material"))
                    .ok_or_else(|| {
                        ErroProjeto::geral(format!("falta a chave `{}`", ch("tapete.material")))
                    })?
                    .to_owned(),
            })
        } else {
            None
        };

        let na_max = mapa.numero(&ch("na_max"), Dominio::Qualquer)?;
        let borda_livre_min = mapa
            .numero(&ch("borda_livre_min"), Dominio::NaoNegativo)?
            .unwrap_or(BORDA_LIVRE_MIN_PADRAO);

        lista.push(BarragemDoProjeto {
            id: id.clone(),
            nome,
            eixo: mapa.texto(&ch("eixo")).map(str::to_owned),
            terreno,
            rocha,
            crista,
            largura_crista,
            afastamento_crista,
            talude_montante,
            talude_jusante,
            material_casca,
            zonas,
            zonas_polilinha,
            espessura_limpeza,
            trincheira,
            bermas,
            protecoes,
            tapete,
            na_max,
            borda_livre_min,
            faixa_busca,
            estaca_inicio,
            estaca_fim,
            intervalo,
        });
    }
    Ok(lista)
}

fn dividir_campos(
    chave: &str,
    linha: usize,
    valor: &str,
    permitidos: &[&str],
) -> Result<Campos, ErroProjeto> {
    let mut itens = BTreeMap::new();
    for parte in valor.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let Some((nome, v)) = parte.split_once('=') else {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: esperado `campo=valor`, achei «{parte}»"),
            ));
        };
        let (nome, v) = (nome.trim(), v.trim());
        if !permitidos.contains(&nome) {
            return Err(ErroProjeto::em(
                linha,
                format!(
                    "{chave}: campo `{nome}` desconhecido (campos: {})",
                    permitidos.join(", ")
                ),
            ));
        }
        if v.is_empty() {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: o campo `{nome}` está sem valor"),
            ));
        }
        if itens.insert(nome.to_owned(), v.to_owned()).is_some() {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: campo `{nome}` repetido"),
            ));
        }
    }
    Ok(Campos {
        chave: chave.to_owned(),
        linha,
        itens,
    })
}

fn ler_lado_barragem(campos: &Campos) -> Result<LadoBarragem, ErroProjeto> {
    match campos.texto("lado") {
        Some("montante") => Ok(LadoBarragem::Montante),
        Some("jusante") => Ok(LadoBarragem::Jusante),
        Some(outro) => Err(ErroProjeto::em(
            campos.linha,
            format!(
                "{}: `lado` «{outro}» deve ser `montante` ou `jusante`",
                campos.chave
            ),
        )),
        None => Err(ErroProjeto::em(
            campos.linha,
            format!(
                "{}: falta o campo `lado` (montante ou jusante)",
                campos.chave
            ),
        )),
    }
}

fn ler_berma_barragem(
    chave: &str,
    linha: usize,
    valor: &str,
) -> Result<BermaDaBarragem, ErroProjeto> {
    const PERMITIDOS: &[&str] = &["lado", "cota", "largura"];
    let campos = dividir_campos(chave, linha, valor, PERMITIDOS)?;
    Ok(BermaDaBarragem {
        linha,
        lado: ler_lado_barragem(&campos)?,
        cota: campos.exigir("cota", Dominio::Qualquer)?,
        largura: campos.exigir("largura", Dominio::Positivo)?,
    })
}

fn ler_protecao_barragem(
    chave: &str,
    linha: usize,
    valor: &str,
) -> Result<ProtecaoDaBarragem, ErroProjeto> {
    const PERMITIDOS: &[&str] = &["lado", "espessura", "cota_minima", "material"];
    let antiga = valor.split(';').any(|parte| {
        parte
            .split_once('=')
            .is_some_and(|(nome, _)| nome.trim() == "espessura_vertical")
    });
    if antiga {
        return Err(ErroProjeto::em(
            linha,
            format!(
                "{chave}: `espessura_vertical` não vale mais: use `espessura` (perpendicular à face)"
            ),
        ));
    }
    let campos = dividir_campos(chave, linha, valor, PERMITIDOS)?;
    let material = campos
        .texto("material")
        .ok_or_else(|| ErroProjeto::em(linha, format!("{chave}: falta o campo `material`")))?
        .to_owned();
    Ok(ProtecaoDaBarragem {
        linha,
        lado: ler_lado_barragem(&campos)?,
        espessura: campos.exigir("espessura", Dominio::Positivo)?,
        cota_minima: campos.exigir("cota_minima", Dominio::Qualquer)?,
        material,
    })
}

fn ler_zona_polilinha_barragem(
    chave: &str,
    n: usize,
    linha: usize,
    valor: &str,
) -> Result<ZonaPolilinhaDaBarragem, ErroProjeto> {
    const PERMITIDOS: &[&str] = &["nome", "material", "pontos"];
    let campos = dividir_campos(chave, linha, valor, PERMITIDOS)?;
    let nome = campos
        .texto("nome")
        .map_or_else(|| format!("zona_polilinha.{n}"), str::to_owned);
    let material = campos
        .texto("material")
        .ok_or_else(|| ErroProjeto::em(linha, format!("{chave}: falta o campo `material`")))?
        .to_owned();
    let texto_pts = campos
        .texto("pontos")
        .ok_or_else(|| ErroProjeto::em(linha, format!("{chave}: falta o campo `pontos`")))?;
    let mut pontos_xz = Vec::new();
    for par in texto_pts
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let Some((xs, zs)) = par.split_once(':') else {
            return Err(ErroProjeto::em(
                linha,
                format!("{chave}: ponto «{par}» inválido; use `x:z` separados por `|`"),
            ));
        };
        let x = converter(linha, &format!("{chave}: x"), xs.trim(), Dominio::Qualquer)?;
        let z = converter(linha, &format!("{chave}: z"), zs.trim(), Dominio::Qualquer)?;
        pontos_xz.push(Ponto2::novo(x, z));
    }
    if pontos_xz.len() < 2 {
        return Err(ErroProjeto::em(
            linha,
            format!("{chave}: informe ao menos 2 pontos em `pontos`"),
        ));
    }
    Ok(ZonaPolilinhaDaBarragem {
        linha,
        nome,
        material,
        pontos_xz,
    })
}

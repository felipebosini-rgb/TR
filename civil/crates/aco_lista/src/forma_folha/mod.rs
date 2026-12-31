//! Folha da prancha de fôrma em mm de papel (Parte 2C2, `forma_folha`): junta as vistas (2A) e as
//! cotas (2B) numa folha. Penas, tracejado, hachura, marcas de corte com letra e seta, títulos, norte,
//! pontos de locação, quadro de notas, escolha de escala e formato, e a posição de cada desenho.
//!
//! Este módulo SÓ CALCULA, em mm de papel. Quem põe no CAD é a Parte 2C3 (plugin), que não é desta
//! crate. Regras D1 a D13 (desenho), T1 e T2 (traços: `traco.rs`), C (coluna da direita: `coluna.rs`)
//! e E1 a E3 (arranjo, escala, formato e avisos: `arranjo.rs`), do contrato 2C2 (versão 1).
//!
//! Uso em duas etapas, porque a parte cara não depende da escala:
//! 1. `calcular_vistas` monta as vistas pedidas (planta, teto, frontal, lateral, cortes) e reparte as
//!    letras. Chama `passo(feitas, total)` antes de cada vista.
//! 2. `montar` cota, desenha e arranja a folha para a escala e o formato (ou automáticos).
//!
//! Convenções: `Desenho.elementos` estão no referencial do desenho, com a origem no canto de baixo à
//! esquerda da caixa do desenho (a mesma do `DesenhoCotado`). Para pôr o desenho no papel, soma-se
//! `canto_mm − caixa_mm[0..2]` a cada ponto. `FolhaDeForma.papel` já está em mm de papel.
//! `Desenho.folha` e `FolhaDeForma.papel` usam o índice da folha a partir de zero (0 é a folha 1).

mod arranjo;
mod coluna;
mod desenho;
mod traco;

use std::fmt;

use civil_base::tol::{DIRECAO_COTA, ESCALA_MAX_COTA, ESCALA_MIN_COTA, FOLHA_MM};

use crate::folha::FormatoFolha;
use crate::forma_cotas::{CorteMarcado, ErroFormaCotas, PontoDeLocacao, locacao};
use crate::forma_vista::{ErroFormaVista, PecaForma, PedidoDeVista, Referencial, VistaDaPeca};

/// Ponto no plano, em mm de papel ou em mm do desenho, conforme o campo.
pub(crate) type P2 = [f64; 2];

/// Altura da letra de cota, Ø, nível, ESC e título de vista de cada cadeia (M1 e M11), em mm.
pub(crate) const ALT_TEXTO_MM: f64 = 2.5;
/// Altura da letra de marca de corte, da letra de vista e do título (M11), em mm.
pub(crate) const ALT_MARCA_MM: f64 = 3.5;
/// Largura de um caractere de número de cota, em fração da altura (`LARG` da 2B). Também para colisões (`toca`)
/// e `forma_cotas`: não muda com a correção 2.
pub(crate) const LARG: f64 = 0.65;
/// Largura de uma letra de título de desenho ou de quadro, em fração da altura (correção 2, item 2): a fonte
/// medida nos PDF dá 0,77 a 0,80 nas maiúsculas, e a Century Gothic do Windows é mais larga ainda.
pub(crate) const LARG_TITULO: f64 = 0.90;
/// Largura de uma letra de nota, ESC., EL., Ø e letra de corte, em fração da altura (correção 2, item 2).
pub(crate) const LARG_NOTA: f64 = 0.80;
/// Passo entre as linhas da hachura a 45 graus, em mm (M10, 1,4 mm ou mais).
pub const PASSO_HACHURA_MM: f64 = 2.0;
/// Quanto a folha se afasta da borda da área útil, em mm por lado (E1).
pub(crate) const FOLGA_AREA_MM: f64 = 3.0;
/// Espaço entre blocos e entre prateleiras, em mm (E1).
pub(crate) const FOLGA_BLOCOS_MM: f64 = 8.0;
/// Largura da coluna da direita, em mm (C).
pub(crate) const LARGURA_COLUNA_MM: f64 = 95.0;
/// Máximo de folhas quando não cabe numa só (E2).
pub(crate) const MAXIMO_FOLHAS: usize = 20;
/// Escalas automáticas, na ordem (M8: 1:50, depois 1:100; nunca 1:75).
pub(crate) const ESCALAS_AUTOMATICAS: [f64; 2] = [50.0, 100.0];
/// Escalas candidatas para sugerir quando um desenho não cabe (E2): só as maiores que a tentada.
pub(crate) const ESCALAS_REDONDAS: [f64; 6] = [50.0, 100.0, 200.0, 250.0, 500.0, 1000.0];
/// Ordem das letras de vista, pulando I, O e Q (D3).
///
/// Pública para a prancha de fôrma do plugin usar a mesma ordem nos cortes (`letra_do_indice`).
pub const LETRAS_VALIDAS: &str = "ABCDEFGHJKLMNPRSTUVWXYZ";

/// Pena de um traço, com a espessura que o plugin usa (M2 e M10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pena {
    /// Contorno cortado, 0,70 mm.
    Corte,
    /// Contorno visível, 0,35 mm.
    Visivel,
    /// Linha oculta tracejada, 0,18 mm.
    Oculta,
    /// Cota, seta do Ø e elevação, 0,18 mm.
    Cota,
    /// Eixo, traço-ponto, 0,18 mm.
    Eixo,
    /// Hachura, 0,18 mm.
    Hachura,
    /// Marca de corte, seta e linha de referência, 0,35 mm.
    Marca,
    /// Letra, 0,25 mm.
    Letra,
}

/// Ponto de ancoragem de um texto (D8, D11 e D13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AncoraForma {
    /// Início da linha de base, à esquerda.
    BaseEsquerda,
    /// Meio da linha de base.
    BaseCentro,
    /// Centro da caixa do texto.
    MeioCentro,
}

/// Elemento de desenho em mm.
#[derive(Debug, Clone, PartialEq)]
pub enum Elemento {
    /// Polilinha (aberta ou fechada) com a pena dada.
    Linha {
        /// Pena do traço.
        pena: Pena,
        /// Pontos, em mm.
        pontos: Vec<P2>,
        /// Se a polilinha volta ao primeiro ponto.
        fechada: bool,
    },
    /// Polígono cheio (ponta de seta).
    Cheio {
        /// Pena do contorno.
        pena: Pena,
        /// Vértices, em mm.
        pontos: Vec<P2>,
    },
    /// Texto. `ponto` é a ancoragem; `vertical` é lido de baixo para cima e a linha de base fica à direita
    /// dos caracteres.
    Texto {
        /// Ancoragem, em mm.
        ponto: P2,
        /// Altura da letra, em mm.
        altura: f64,
        /// Se o texto é vertical.
        vertical: bool,
        /// Ponto de ancoragem do texto.
        ancora: AncoraForma,
        /// O texto.
        valor: String,
        /// Se é título de desenho ou de quadro: a caixa usa `LARG_TITULO` por letra, e não `LARG_NOTA`.
        titulo: bool,
    },
    /// Hachura de uma região: contorno de fora e os vazios (em mm).
    Hachura {
        /// Contorno de fora, em mm.
        fora: Vec<P2>,
        /// Vazios, em mm (furos e as caixas de letra, D5).
        vazios: Vec<Vec<P2>>,
    },
    /// Cota nativa do CAD (linhas de extensão, linha de cota, tiques e número).
    Cota {
        /// Eixo: 0 horizontal, 1 vertical.
        eixo: u8,
        /// Ponto onde sai a extensão de `a`, em mm.
        a: P2,
        /// Ponto onde sai a extensão de `b`, em mm.
        b: P2,
        /// Coordenada da linha de cota (y na horizontal, x na vertical), em mm.
        linha: f64,
        /// Texto da cota.
        texto: String,
        /// Centro da caixa do texto, em mm.
        meio: P2,
    },
}

/// Pedido de uma vista (planta não tem; frontal e lateral têm): mostrar, inverter e nome.
#[derive(Debug, Clone, PartialEq)]
pub struct VistaPedida {
    /// Se a vista sai na folha.
    pub mostrar: bool,
    /// Se a vista sai invertida (frontal: posterior; lateral: o outro lado).
    pub inverter: bool,
    /// Nome do título (em maiúsculas), se dado.
    pub nome: Option<String>,
}

/// Corte pedido: letra, sentido do olhar local e plano local em metros (como `CorteMarcado`).
#[derive(Debug, Clone, PartialEq)]
pub struct CortePedido {
    /// Letra do corte (não vazia, sem repetir).
    pub letra: String,
    /// Sentido do olhar, vetor unitário local.
    pub olhar: [f64; 3],
    /// Plano de corte, em metros, ao longo do olhar (local).
    pub plano: f64,
}

/// Vistas pedidas para a folha.
#[derive(Debug, Clone, PartialEq)]
pub struct PedidoDeVistas {
    /// Planta de cima.
    pub planta: bool,
    /// Planta de teto (arestas voltadas para baixo, desligada por padrão).
    pub teto: bool,
    /// Vista frontal.
    pub frontal: VistaPedida,
    /// Vista lateral.
    pub lateral: VistaPedida,
    /// Cortes, na ordem.
    pub cortes: Vec<CortePedido>,
    /// Se as linhas ocultas entram.
    pub ocultas: bool,
}

/// Textos do quadro de notas (M3 e M10). Campo vazio não sai.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotasDaFolha {
    /// Referência de nível, como «nível da laje, topo».
    pub referencia_de_nivel: String,
    /// Classe de agressividade, como «CAA II».
    pub agressividade: String,
    /// Relação água/cimento máxima, como «0,55».
    pub agua_cimento: String,
    /// Módulo de elasticidade, como «NBR 6118».
    pub modulo: String,
    /// Tolerâncias, como «NBR 14931».
    pub tolerancias: String,
    /// Campo livre: uma nota por linha não vazia.
    pub livre: String,
}

/// Dados da folha: quantitativos, fck, notas e se as coordenadas entram.
#[derive(Debug, Clone, PartialEq)]
pub struct DadosDaFolha {
    /// Volume de concreto, em m³.
    pub volume_m3: f64,
    /// Área de fôrma, em m².
    pub forma_m2: f64,
    /// fck em MPa, se houver.
    pub fck_mpa: Option<f64>,
    /// Notas.
    pub notas: NotasDaFolha,
    /// Se a locação (N e E) entra na coluna e na planta.
    pub coordenadas: bool,
}

/// Um desenho da folha. `elementos` estão no referencial do desenho (ver a doc do módulo).
#[derive(Debug, Clone, PartialEq)]
pub struct Desenho {
    /// Identificador: `planta`, `teto`, `frontal`, `lateral` ou `corte-<letra>`.
    pub id: String,
    /// Título como sai na folha (com a letra, quando há).
    pub titulo: String,
    /// Caixa de tudo que o desenho tem, `[x0, y0, x1, y1]`, no referencial do desenho.
    pub caixa_mm: [f64; 4],
    /// Elementos, em mm do referencial do desenho.
    pub elementos: Vec<Elemento>,
    /// Índice da folha (0 é a folha 1).
    pub folha: usize,
    /// Onde o canto inferior esquerdo da caixa fica no papel, em mm.
    pub canto_mm: P2,
}

/// Folha pronta: escala, formato, número de folhas, desenhos, coluna da direita e avisos.
#[derive(Debug, Clone, PartialEq)]
pub struct FolhaDeForma {
    /// Formato escolhido.
    pub formato: FormatoFolha,
    /// Escala, como 50 (1:50).
    pub escala: f64,
    /// Número de folhas usadas.
    pub folhas: usize,
    /// Desenhos, na ordem da folha.
    pub desenhos: Vec<Desenho>,
    /// Coluna da direita, em mm de papel da folha 1.
    pub papel: Vec<Elemento>,
    /// Avisos (escala, Ø sem rótulo).
    pub avisos: Vec<String>,
}

/// Uma vista já calculada, pronta para cotar e desenhar.
#[derive(Debug, Clone)]
pub(crate) struct Pronta {
    /// Identificador (D1).
    pub(crate) id: String,
    /// Título com a letra (D3).
    pub(crate) titulo: String,
    /// Letra da vista (frontal e lateral), se tem.
    pub(crate) letra: Option<String>,
    /// Tipo da vista.
    pub(crate) tipo: Tipo,
    /// A vista de 2A.
    pub(crate) vista: VistaDaPeca,
    /// Marcas de corte que esta vista leva (D1).
    pub(crate) marcas: Vec<CorteMarcado>,
}

/// Tipo da vista, para as regras de cada uma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tipo {
    /// Planta de cima.
    Planta,
    /// Planta de teto.
    Teto,
    /// Vista frontal.
    Frontal,
    /// Vista lateral.
    Lateral,
    /// Corte.
    Corte,
}

/// Vistas calculadas por `calcular_vistas`, prontas para `montar`.
#[derive(Debug, Clone)]
pub struct VistasProntas {
    /// Vistas na ordem da folha.
    pub(crate) prontas: Vec<Pronta>,
    /// Origem de trabalho da peça, em metros.
    pub(crate) origem: [f64; 3],
    /// Norte na planta, em direção unitária no papel da planta.
    pub(crate) norte: P2,
    /// Pontos de locação (K11), em metros, locais.
    pub(crate) locacao: Vec<PontoDeLocacao>,
    /// Avisos de `calcular_vistas` (M5: corte sem marca).
    pub(crate) avisos: Vec<String>,
}

/// Erros da folha.
#[derive(Debug, Clone, PartialEq)]
pub enum ErroFormaFolha {
    /// Uma vista falhou (`ErroFormaVista`), com o id do desenho.
    Vista {
        /// Identificador do desenho (`planta`, `corte-A`, ...).
        desenho: String,
        /// O erro da vista.
        erro: ErroFormaVista,
    },
    /// A cotagem falhou (`ErroFormaCotas`), com o id do desenho que falhou (vazio se não se achou).
    Cotas {
        /// Identificador do desenho, ou vazio.
        desenho: String,
        /// O erro da cotagem.
        erro: ErroFormaCotas,
    },
    /// Nenhuma vista foi pedida.
    SemDesenho,
    /// Letra de corte vazia.
    LetraVazia,
    /// Letra de corte repetida.
    LetraRepetida(String),
    /// Um desenho não cabe numa folha, nem na maior escala que se tentou.
    NaoCabe {
        /// Identificador do desenho.
        desenho: String,
        /// Tamanho do desenho no papel, em mm, na escala tentada.
        tamanho_mm: P2,
        /// Menor escala redonda, maior que a tentada, em que o desenho caberia numa folha do formato em
        /// jogo (A1 quando é automático); `None` se nenhuma cabe.
        escala_sugerida: Option<f64>,
    },
    /// A coluna da direita é mais alta que a folha.
    ColunaNaoCabe {
        /// Altura da coluna, em mm.
        altura_mm: f64,
        /// Altura útil da folha, em mm.
        limite_mm: f64,
    },
    /// Mais de `maximo` folhas para caber o desenho todo (E2).
    MuitasFolhas {
        /// Número máximo de folhas.
        maximo: usize,
    },
    /// O título de um desenho é mais largo que a folha (E2): mensagem própria, sem escala.
    TituloLargo {
        /// Identificador do desenho.
        desenho: String,
        /// Largura do título, em mm de papel.
        largura_mm: f64,
    },
    /// Não sobrou letra livre para uma vista (M4): as 23 letras (`LETRAS_VALIDAS`) já foram usadas pelos cortes e
    /// pelas vistas.
    SemLetra,
    /// Escala não finita ou fora de `ESCALA_MIN_COTA` a `ESCALA_MAX_COTA`.
    EscalaInvalida(f64),
    /// Número de entrada não finito (campo informado).
    ValorInvalido(&'static str),
}

/// Número com vírgula decimal e `casas` casas, como se lê na folha (a mensagem é a do usuário).
fn decimal_br(x: f64, casas: usize) -> String {
    format!("{:.*}", casas, x).replace('.', ",")
}

impl fmt::Display for ErroFormaFolha {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vista { desenho, erro } => {
                write!(
                    f,
                    "vista do desenho {desenho} inválida para a folha: {erro}"
                )
            }
            Self::Cotas { desenho, erro } if desenho.is_empty() => {
                write!(f, "cotas inválidas para a folha: {erro}")
            }
            Self::Cotas { desenho, erro } => {
                write!(
                    f,
                    "cotas do desenho {desenho} inválidas para a folha: {erro}"
                )
            }
            Self::SemDesenho => write!(f, "a folha não tem nenhum desenho pedido"),
            Self::LetraVazia => write!(f, "letra de corte vazia"),
            Self::LetraRepetida(l) => write!(f, "letra de corte repetida: {l}"),
            Self::NaoCabe {
                desenho,
                tamanho_mm,
                escala_sugerida,
            } => {
                let [w, h] = *tamanho_mm;
                match escala_sugerida {
                    Some(e) => write!(
                        f,
                        "o desenho {desenho} ({} × {} mm de papel) não cabe numa folha; \
                         a menor escala redonda em que caberia é 1:{e:.0}",
                        decimal_br(w, 1),
                        decimal_br(h, 1)
                    ),
                    None => write!(
                        f,
                        "o desenho {desenho} ({} × {} mm de papel) não cabe numa folha, \
                         nem em 1:1000",
                        decimal_br(w, 1),
                        decimal_br(h, 1)
                    ),
                }
            }
            Self::ColunaNaoCabe {
                altura_mm,
                limite_mm,
            } => write!(
                f,
                "a coluna da direita tem {} mm e a folha só tem {} mm de altura",
                decimal_br(*altura_mm, 1),
                decimal_br(*limite_mm, 1)
            ),
            Self::MuitasFolhas { maximo } => write!(
                f,
                "o desenho não cabe em {maximo} folhas; diminua a escala ou divida a peça"
            ),
            Self::TituloLargo {
                desenho,
                largura_mm,
            } => write!(
                f,
                "o título do desenho {desenho} tem {} mm de papel e não cabe na folha; \
                 encurte o nome",
                decimal_br(*largura_mm, 1)
            ),
            Self::SemLetra => write!(
                f,
                "não há letra livre para mais uma vista: cortes e vistas já usam as {} letras; desmarque \
                 um corte ou uma vista",
                LETRAS_VALIDAS.len()
            ),
            Self::EscalaInvalida(e) => write!(
                f,
                "escala inválida: {}; tem de ser finita e entre {} e {}",
                e.to_string().replace('.', ","),
                decimal_br(ESCALA_MIN_COTA, 3),
                decimal_br(ESCALA_MAX_COTA, 0)
            ),
            Self::ValorInvalido(campo) => {
                write!(f, "valor inválido em {campo}: número não finito")
            }
        }
    }
}

impl std::error::Error for ErroFormaFolha {}

/// Próxima letra livre do alfabeto, pulando I, O e Q e as já usadas (D3).
fn proxima_letra(usadas: &[String]) -> Option<String> {
    LETRAS_VALIDAS
        .chars()
        .map(|c| c.to_string())
        .find(|c| !usadas.contains(c))
}

/// Nome do título de uma vista: o nome dado em maiúsculas, com as quebras de linha como espaços; nome
/// vazio ou só de espaços vale o padrão (M3).
fn titulo_da_vista(nome: &Option<String>, padrao: &str) -> String {
    match nome {
        Some(n) => {
            let limpo = n.split_whitespace().collect::<Vec<&str>>().join(" ");
            if limpo.is_empty() {
                padrao.to_string()
            } else {
                limpo.to_uppercase()
            }
        }
        None => padrao.to_string(),
    }
}

/// Calcula as vistas pedidas (D1 a D3): planta, teto, frontal, lateral e os cortes, com as letras e as
/// marcas de cada uma. Não depende da escala. `passo(feitas, total)` é chamado antes de cada vista.
/// Um corte que não pega a peça não derruba aqui: sai na `montar`, com aviso (I4).
pub fn calcular_vistas(
    pc: &PecaForma,
    r: &Referencial,
    p: &PedidoDeVistas,
    passo: &mut dyn FnMut(usize, usize),
) -> Result<VistasProntas, ErroFormaFolha> {
    let mut letras_cortes: Vec<String> = Vec::new();
    for c in &p.cortes {
        // M7: a letra vale em maiúscula («a» é o corte A)
        let l = c.letra.trim().to_uppercase();
        if l.is_empty() {
            return Err(ErroFormaFolha::LetraVazia);
        }
        if letras_cortes.contains(&l) {
            return Err(ErroFormaFolha::LetraRepetida(l));
        }
        letras_cortes.push(l);
    }
    let total = usize::from(p.planta)
        + usize::from(p.teto)
        + usize::from(p.frontal.mostrar)
        + usize::from(p.lateral.mostrar)
        + p.cortes.len();
    if total == 0 {
        return Err(ErroFormaFolha::SemDesenho);
    }
    let e0 = r.e0;
    let e1 = r.e1;
    let e2 = r.e2;
    let mut feitas = 0usize;
    let mut prontas: Vec<Pronta> = Vec::new();
    let mut usadas: Vec<String> = letras_cortes.clone();
    // Letra das vistas: frontal primeiro, depois lateral, nas letras livres (D3).
    let mut letra_frontal: Option<String> = None;
    let mut letra_lateral: Option<String> = None;
    if p.frontal.mostrar {
        let l = proxima_letra(&usadas).ok_or(ErroFormaFolha::SemLetra)?;
        usadas.push(l.clone());
        letra_frontal = Some(l);
    }
    if p.lateral.mostrar {
        let l = proxima_letra(&usadas).ok_or(ErroFormaFolha::SemLetra)?;
        usadas.push(l.clone());
        letra_lateral = Some(l);
    }
    // Direita da frontal: `e0`, ou `−e0` invertida (D2).
    let sinal_frontal = if p.frontal.inverter { -1.0 } else { 1.0 };
    let df = [
        sinal_frontal * e0[0],
        sinal_frontal * e0[1],
        sinal_frontal * e0[2],
    ];
    let olhar_frontal = [
        sinal_frontal * e1[0],
        sinal_frontal * e1[1],
        sinal_frontal * e1[2],
    ];
    let sinal_lateral = if p.lateral.inverter { 1.0 } else { -1.0 };
    let olhar_lateral = [
        sinal_lateral * df[0],
        sinal_lateral * df[1],
        sinal_lateral * df[2],
    ];
    // Marcas: verticais na planta e no teto; horizontais na frontal (ou na lateral, sem frontal) (D1).
    let verticais: Vec<CorteMarcado> = p
        .cortes
        .iter()
        .zip(letras_cortes.iter())
        .filter(|(c, _)| !horizontal(c.olhar, e2))
        .map(|(c, l)| CorteMarcado {
            nome: l.clone(),
            olhar: c.olhar,
            plano: c.plano,
        })
        .collect();
    let horizontais: Vec<CorteMarcado> = p
        .cortes
        .iter()
        .zip(letras_cortes.iter())
        .filter(|(c, _)| horizontal(c.olhar, e2))
        .map(|(c, l)| CorteMarcado {
            nome: l.clone(),
            olhar: c.olhar,
            plano: c.plano,
        })
        .collect();
    let marcas_frontal = if p.frontal.mostrar {
        horizontais.clone()
    } else {
        Vec::new()
    };
    let marcas_lateral = if p.frontal.mostrar {
        Vec::new()
    } else {
        horizontais.clone()
    };
    // M5: corte que não tem onde pôr a marca avisa (horizontal sem frontal nem lateral, ou inclinado).
    let mut avisos: Vec<String> = Vec::new();
    for (c, l) in p.cortes.iter().zip(letras_cortes.iter()) {
        if horizontal(c.olhar, e2) {
            if !p.frontal.mostrar && !p.lateral.mostrar {
                avisos.push(format!(
                    "corte {l}: a marca não sai: o corte é horizontal e a folha não tem frontal nem lateral"
                ));
            }
        } else if produto(c.olhar, e2).abs() > DIRECAO_COTA {
            avisos.push(format!(
                "corte {l}: o plano é inclinado; a marca não sai em nenhum desenho"
            ));
        }
    }
    let vista_de = |id: &str, olhar: [f64; 3], plano: Option<f64>| {
        pc.vista(
            r,
            &PedidoDeVista {
                olhar,
                plano,
                ocultas: p.ocultas,
            },
        )
        .map_err(|erro| ErroFormaFolha::Vista {
            desenho: id.to_string(),
            erro,
        })
    };
    let mut passar = |feitas: &mut usize| {
        passo(*feitas, total);
        *feitas += 1;
    };
    if p.planta {
        passar(&mut feitas);
        let v = vista_de("planta", [0.0, 0.0, -1.0], None)?;
        prontas.push(Pronta {
            id: "planta".into(),
            titulo: "PLANTA (VISTA DE CIMA)".into(),
            letra: None,
            tipo: Tipo::Planta,
            vista: v,
            marcas: verticais.clone(),
        });
    }
    if p.teto {
        passar(&mut feitas);
        let v = pc
            .planta_de_teto(r, p.ocultas)
            .map_err(|erro| ErroFormaFolha::Vista {
                desenho: "teto".into(),
                erro,
            })?;
        prontas.push(Pronta {
            id: "teto".into(),
            titulo: "PLANTA DE TETO".into(),
            letra: None,
            tipo: Tipo::Teto,
            vista: v,
            marcas: verticais.clone(),
        });
    }
    if let Some(l) = letra_frontal.clone() {
        passar(&mut feitas);
        let v = vista_de("frontal", olhar_frontal, None)?;
        let padrao = if p.frontal.inverter {
            "VISTA POSTERIOR"
        } else {
            "VISTA FRONTAL"
        };
        let base = titulo_da_vista(&p.frontal.nome, padrao);
        prontas.push(Pronta {
            id: "frontal".into(),
            titulo: format!("{base} ({l})"),
            letra: Some(l),
            tipo: Tipo::Frontal,
            vista: v,
            marcas: marcas_frontal.clone(),
        });
    }
    if let Some(l) = letra_lateral.clone() {
        passar(&mut feitas);
        let v = vista_de("lateral", olhar_lateral, None)?;
        let padrao = if p.lateral.inverter {
            "VISTA LATERAL ESQUERDA"
        } else {
            "VISTA LATERAL DIREITA"
        };
        let base = titulo_da_vista(&p.lateral.nome, padrao);
        prontas.push(Pronta {
            id: "lateral".into(),
            titulo: format!("{base} ({l})"),
            letra: Some(l),
            tipo: Tipo::Lateral,
            vista: v,
            marcas: marcas_lateral.clone(),
        });
    }
    for (c, l) in p.cortes.iter().zip(letras_cortes.iter()) {
        passar(&mut feitas);
        let id = format!("corte-{l}");
        let v = vista_de(&id, c.olhar, Some(c.plano))?;
        prontas.push(Pronta {
            id,
            titulo: format!("CORTE {l}-{l}"),
            letra: Some(l.clone()),
            tipo: Tipo::Corte,
            vista: v,
            marcas: Vec::new(),
        });
    }
    let locacao_pontos = if p.planta { locacao(pc, r) } else { Vec::new() };
    Ok(VistasProntas {
        prontas,
        origem: pc.origem(),
        norte: direcao_unitaria(r.norte_na_planta()),
        locacao: locacao_pontos,
        avisos,
    })
}

/// Produto escalar de dois vetores de 3 componentes.
fn produto(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Se o olhar é paralelo ao eixo Z do referencial (corte horizontal).
fn horizontal(olhar: [f64; 3], e2: [f64; 3]) -> bool {
    let d = olhar[0] * e2[0] + olhar[1] * e2[1] + olhar[2] * e2[2];
    d.abs() >= 1.0 - DIRECAO_COTA
}

/// Vetor no papel normalizado (ou o próprio, se nulo).
fn direcao_unitaria(v: P2) -> P2 {
    let l = v[0].hypot(v[1]);
    if l > civil_base::tol::DEGENERADO_FOLHA_MM {
        [v[0] / l, v[1] / l]
    } else {
        [0.0, 1.0]
    }
}

/// Validação dos números de entrada de `montar`.
fn validar(d: &DadosDaFolha, escala: Option<f64>) -> Result<(), ErroFormaFolha> {
    if let Some(e) = escala
        && (!e.is_finite() || !(ESCALA_MIN_COTA..=ESCALA_MAX_COTA).contains(&e))
    {
        return Err(ErroFormaFolha::EscalaInvalida(e));
    }
    if !d.volume_m3.is_finite() {
        return Err(ErroFormaFolha::ValorInvalido("volume"));
    }
    if !d.forma_m2.is_finite() {
        return Err(ErroFormaFolha::ValorInvalido("forma"));
    }
    if let Some(fck) = d.fck_mpa
        && !fck.is_finite()
    {
        return Err(ErroFormaFolha::ValorInvalido("fck"));
    }
    Ok(())
}

/// Monta a folha (D1 a D13, E1 a E3): cota, desenha, arranja. Com `formato` e `escala` dados, usa
/// só eles; senão tenta 1:50 e 1:100, nos formatos A3, A2 e A1, e fica com o primeiro em que tudo
/// cabe numa folha. Se nada cabe, A1 (ou o dado) com a última escala, em até 20 folhas.
pub fn montar(
    pc: &PecaForma,
    r: &Referencial,
    v: &VistasProntas,
    d: &DadosDaFolha,
    formato: Option<FormatoFolha>,
    escala: Option<f64>,
) -> Result<FolhaDeForma, ErroFormaFolha> {
    validar(d, escala)?;
    if v.prontas.is_empty() {
        return Err(ErroFormaFolha::SemDesenho);
    }
    let escalas: Vec<f64> = match escala {
        Some(e) => vec![e],
        None => ESCALAS_AUTOMATICAS.to_vec(),
    };
    let formatos: Vec<FormatoFolha> = match formato {
        Some(f) => vec![f],
        None => vec![FormatoFolha::A3, FormatoFolha::A2, FormatoFolha::A1],
    };
    let altura = coluna::altura(d, &locacao_linhas(v, d));
    let mut ultimo: Option<(f64, Vec<desenho::Montado>, Vec<String>)> = None;
    for e in &escalas {
        let (montados, avisos) = desenho::montar_desenhos(pc, r, v, *e, d.coordenadas)?;
        let blocos: Vec<P2> = montados.iter().map(|m| m.tamanho()).collect();
        for f in &formatos {
            if altura > arranjo::altura_util(*f) {
                if formato.is_some() {
                    return Err(ErroFormaFolha::ColunaNaoCabe {
                        altura_mm: altura,
                        limite_mm: arranjo::altura_util(*f),
                    });
                }
                continue;
            }
            if let Ok((posicoes, folhas)) = arranjo::encaixar(&blocos, *f, Some(altura), 1) {
                return Ok(fechar(*f, *e, &montados, &posicoes, folhas, d, v, &avisos));
            }
        }
        ultimo = Some((*e, montados, avisos));
    }
    // Nada coube numa folha: A1 (ou o dado) com a última escala, em várias folhas (E2).
    let (e, montados, avisos) = match ultimo {
        Some(x) => x,
        None => return Err(ErroFormaFolha::SemDesenho),
    };
    let f = formato.unwrap_or(FormatoFolha::A1);
    if altura > arranjo::altura_util(f) {
        return Err(ErroFormaFolha::ColunaNaoCabe {
            altura_mm: altura,
            limite_mm: arranjo::altura_util(f),
        });
    }
    let blocos: Vec<P2> = montados.iter().map(|m| m.tamanho()).collect();
    match arranjo::encaixar(&blocos, f, Some(altura), MAXIMO_FOLHAS) {
        Ok((posicoes, folhas)) => Ok(fechar(f, e, &montados, &posicoes, folhas, d, v, &avisos)),
        Err(i) => Err(erro_do_bloco(i, &montados, f, e, |s| {
            let id = montados.get(i)?.id.clone();
            let (novos, _) = desenho::montar_desenhos(pc, r, v, s, d.coordenadas).ok()?;
            novos.iter().find(|m| m.id == id).map(|m| m.tamanho())
        })),
    }
}

/// Erro do bloco `i` que não coube na folha (E2): `MuitasFolhas` se o bloco cabe numa folha e só
/// faltou folha; `TituloLargo` se o título é o que não cabe; senão `NaoCabe`, com a escala sugerida
/// para o formato `f` (candidatas maiores que `escala`).
fn erro_do_bloco(
    i: usize,
    montados: &[desenho::Montado],
    f: FormatoFolha,
    escala: f64,
    medir: impl Fn(f64) -> Option<P2>,
) -> ErroFormaFolha {
    let Some(m) = montados.get(i) else {
        return ErroFormaFolha::SemDesenho;
    };
    let tamanho = m.tamanho();
    let [x0, y0, x1, y1] = arranjo::area(f);
    let cabe = tamanho[0] <= x1 - x0 + FOLHA_MM && tamanho[1] <= y1 - y0 + FOLHA_MM;
    if cabe {
        return ErroFormaFolha::MuitasFolhas {
            maximo: MAXIMO_FOLHAS,
        };
    }
    let titulo_mm = desenho::largura_titulo(&m.titulo, ALT_MARCA_MM);
    if titulo_mm > x1 - x0 && titulo_mm >= tamanho[0] {
        return ErroFormaFolha::TituloLargo {
            desenho: m.id.clone(),
            largura_mm: titulo_mm,
        };
    }
    ErroFormaFolha::NaoCabe {
        desenho: m.id.clone(),
        tamanho_mm: tamanho,
        escala_sugerida: arranjo::escala_que_cabe(escala, f, medir),
    }
}

/// Linhas da locação do quadro, `P1   E …   N …` (D13, C).
fn locacao_linhas(v: &VistasProntas, d: &DadosDaFolha) -> Vec<(String, f64, f64)> {
    if !d.coordenadas {
        return Vec::new();
    }
    v.locacao
        .iter()
        .enumerate()
        .map(|(i, p)| {
            // O ponto de K11 é o vértice da peça, em eixos alinhados ao mundo, sem a origem: E e N são
            // a origem mais o ponto (uma peça girada não se põe com `e0`/`e1`).
            let e = v.origem[0] + p.ponto[0];
            let n = v.origem[1] + p.ponto[1];
            (format!("P{}", i + 1), e, n)
        })
        .collect()
}

/// Junta a folha: desenhos com a folha e o canto, coluna da direita e avisos (E3, M5, I3 e I4).
#[allow(clippy::too_many_arguments)]
fn fechar(
    formato: FormatoFolha,
    escala: f64,
    montados: &[desenho::Montado],
    posicoes: &[(usize, P2)],
    folhas: usize,
    d: &DadosDaFolha,
    v: &VistasProntas,
    avisos_desenho: &[String],
) -> FolhaDeForma {
    let desenhos: Vec<Desenho> = montados
        .iter()
        .zip(posicoes.iter())
        .map(|(m, (folha, canto))| Desenho {
            id: m.id.clone(),
            titulo: m.titulo.clone(),
            caixa_mm: m.caixa,
            elementos: m.elementos.clone(),
            folha: *folha,
            canto_mm: *canto,
        })
        .collect();
    let locs = locacao_linhas(v, d);
    let papel = coluna::coluna(formato, d, &locs);
    let mut avisos = arranjo::avisos_da_escala(escala);
    avisos.extend(v.avisos.iter().cloned());
    avisos.extend(avisos_desenho.iter().cloned());
    for m in montados {
        for texto in &m.sem_rotulo {
            avisos.push(format!(
                "vista {}: o diâmetro {texto} ficou sem rótulo por falta de lugar",
                m.id
            ));
        }
    }
    FolhaDeForma {
        formato,
        escala,
        folhas,
        desenhos,
        papel,
        avisos,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn letras_pulam_i_o_q() {
        let mut usadas: Vec<String> = vec!["A".into(), "B".into(), "C".into(), "D".into()];
        assert_eq!(proxima_letra(&usadas).as_deref(), Some("E"));
        usadas.extend(
            [
                "E", "F", "G", "H", "J", "K", "L", "M", "N", "P", "R", "S", "T", "U", "V", "W",
                "X", "Y",
            ]
            .map(String::from),
        );
        assert_eq!(proxima_letra(&usadas).as_deref(), Some("Z"));
    }

    #[test]
    fn direcao_unitaria_normaliza_e_trata_o_nulo() {
        let u = direcao_unitaria([3.0, 4.0]);
        assert!(
            (u[0] - 0.6).abs() <= 1e-12 && (u[1] - 0.8).abs() <= 1e-12,
            "{u:?}"
        );
        // nulo (abaixo de DEGENERADO_FOLHA_MM): aponta para cima
        assert_eq!(direcao_unitaria([0.0, 0.0]), [0.0, 1.0]);
        assert_eq!(direcao_unitaria([1e-12, 0.0]), [0.0, 1.0]);
    }

    #[test]
    fn vertical_e_horizontal_pelo_eixo_z() {
        let e2 = [0.0, 0.0, 1.0];
        assert!(horizontal([0.0, 0.0, -1.0], e2));
        assert!(!horizontal([0.0, 1.0, 0.0], e2));
        assert!(!horizontal([0.7, 0.0, 0.7], e2));
    }

    #[test]
    fn mensagens_em_portugues() {
        let e = ErroFormaFolha::EscalaInvalida(0.0).to_string();
        assert!(e.starts_with("escala inválida"));
        let n = ErroFormaFolha::LetraRepetida("A".into()).to_string();
        assert_eq!(n, "letra de corte repetida: A");
    }

    /// Montado de teste: caixa `[0, 0, w, h]` e título dado.
    fn montado_de(id: &str, titulo: &str, w: f64, h: f64) -> desenho::Montado {
        desenho::Montado {
            id: id.to_owned(),
            titulo: titulo.to_owned(),
            caixa: [0.0, 0.0, w, h],
            elementos: Vec::new(),
            sem_rotulo: Vec::new(),
        }
    }

    #[test]
    fn erro_do_bloco_sem_desenho_da_sem_desenho() {
        let e = erro_do_bloco(0, &[], FormatoFolha::A3, 100.0, |_| None);
        assert!(matches!(e, ErroFormaFolha::SemDesenho), "{e:?}");
    }

    #[test]
    fn erro_do_bloco_cabe_na_fronteira_exata_so_faltou_folha() {
        // A3: área útil de 379 × 236 mm; a folga de FOLHA_MM conta nos dois lados. Na fronteira exata o bloco cabe.
        use civil_base::tol::FOLHA_MM;
        let f = FormatoFolha::A3;
        let [x0, y0, x1, y1] = arranjo::area(f);
        let (lw, lh) = (x1 - x0, y1 - y0);
        let largura = [montado_de("planta", "A", lw + FOLHA_MM, 10.0)];
        let altura = [montado_de("planta", "A", 10.0, lh + FOLHA_MM)];
        for m in [largura, altura] {
            let e = erro_do_bloco(0, &m, f, 100.0, |_| None);
            assert!(
                matches!(e, ErroFormaFolha::MuitasFolhas { maximo } if maximo == MAXIMO_FOLHAS),
                "{e:?}"
            );
        }
    }

    #[test]
    fn erro_do_bloco_um_pouco_maior_que_a_folha_nao_cabe_em_nenhum_dos_eixos() {
        use civil_base::tol::FOLHA_MM;
        let f = FormatoFolha::A3;
        let [x0, y0, x1, y1] = arranjo::area(f);
        let (lw, lh) = (x1 - x0, y1 - y0);
        // Só a largura passa do limite: não cabe (com `||` no lugar do `&&` daria MuitasFolhas).
        let so_largura = [montado_de("planta", "A", lw + FOLHA_MM + 0.5, 10.0)];
        let e = erro_do_bloco(0, &so_largura, f, 100.0, |_| Some([1.0, 1.0]));
        assert!(matches!(e, ErroFormaFolha::NaoCabe { .. }), "{e:?}");
        let so_altura = [montado_de("planta", "A", 10.0, lh + FOLHA_MM + 0.5)];
        let e = erro_do_bloco(0, &so_altura, f, 100.0, |_| Some([1.0, 1.0]));
        assert!(matches!(e, ErroFormaFolha::NaoCabe { .. }), "{e:?}");
    }

    #[test]
    fn erro_do_bloco_nao_cabe_da_a_escala_sugerida_e_o_tamanho() {
        // Medir a 200 cabe: a escala sugerida é a 200 (a primeira maior que 100 em que o bloco cabe).
        let m = [montado_de("corte-A", "A", 500.0, 40.0)];
        let e = erro_do_bloco(0, &m, FormatoFolha::A3, 100.0, |s| {
            Some(if s >= 200.0 {
                [100.0, 40.0]
            } else {
                [500.0, 40.0]
            })
        });
        match e {
            ErroFormaFolha::NaoCabe {
                desenho,
                tamanho_mm,
                escala_sugerida,
            } => {
                assert_eq!(desenho, "corte-A");
                assert_eq!(tamanho_mm, [500.0, 40.0]);
                assert_eq!(escala_sugerida, Some(200.0));
            }
            outra => panic!("esperava NaoCabe, veio {outra:?}"),
        }
    }

    #[test]
    fn erro_do_bloco_titulo_largo_so_quando_o_titulo_e_o_que_nao_cabe() {
        let f = FormatoFolha::A3;
        let [x0, _, x1, _] = arranjo::area(f);
        let lw = x1 - x0;
        let titulo = "W".repeat(200);
        let tw = desenho::largura_titulo(&titulo, ALT_MARCA_MM);
        assert!(
            tw > lw,
            "o título de teste precisa ser mais largo que a área: {tw}"
        );
        // O bloco tem a largura do título: o título é o que não cabe.
        let igual = [montado_de("planta", &titulo, tw, 10.0)];
        let e = erro_do_bloco(0, &igual, f, 100.0, |_| None);
        assert!(
            matches!(&e, ErroFormaFolha::TituloLargo { desenho, largura_mm } if desenho == "planta" && (*largura_mm - tw).abs() < FOLHA_MM),
            "{e:?}"
        );
        // O bloco é mais largo que o título: quem não cabe é o bloco, não o título.
        let maior = [montado_de("planta", &titulo, tw + 10.0, 10.0)];
        let e = erro_do_bloco(0, &maior, f, 100.0, |_| None);
        assert!(matches!(e, ErroFormaFolha::NaoCabe { .. }), "{e:?}");
    }

    #[test]
    fn erro_do_bloco_titulo_entre_a_area_e_o_dobro_ainda_e_titulo_largo() {
        // Título de 130 letras (≈ 410 mm com 0,90 por letra; antes 180 letras com 0,65), entre a largura da área
        // (379) e a soma dela com a margem (435): ainda é TituloLargo, com o bloco da mesma largura.
        let f = FormatoFolha::A3;
        let titulo = "W".repeat(130);
        let tw = desenho::largura_titulo(&titulo, ALT_MARCA_MM);
        let [x0, _, x1, _] = arranjo::area(f);
        assert!(
            tw > x1 - x0 && tw < x1 + x0,
            "largura de teste fora da faixa: {tw}"
        );
        let m = [montado_de("planta", &titulo, tw, 10.0)];
        let e = erro_do_bloco(0, &m, f, 100.0, |_| None);
        assert!(matches!(e, ErroFormaFolha::TituloLargo { .. }), "{e:?}");
    }

    #[test]
    fn erro_do_bloco_titulo_pequeno_nao_vira_titulo_largo_so_por_ser_mais_de_15_mm() {
        // Bloco estreito e alto (não cabe pela altura), título de ~82 mm (26 letras · 0,90 · 3,5), menor que a área:
        // o que não cabe é o bloco.
        let f = FormatoFolha::A3;
        let titulo = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let m = [montado_de("planta", titulo, 10.0, 300.0)];
        let e = erro_do_bloco(0, &m, f, 100.0, |_| None);
        assert!(matches!(e, ErroFormaFolha::NaoCabe { .. }), "{e:?}");
    }

    #[test]
    fn mensagens_de_medida_usam_virgula_decimal() {
        let nao_cabe = ErroFormaFolha::NaoCabe {
            desenho: "planta".to_owned(),
            tamanho_mm: [8052.3, 6073.9],
            escala_sugerida: Some(50.0),
        };
        assert_eq!(
            nao_cabe.to_string(),
            "o desenho planta (8052,3 × 6073,9 mm de papel) não cabe numa folha; \
             a menor escala redonda em que caberia é 1:50"
        );
        let coluna = ErroFormaFolha::ColunaNaoCabe {
            altura_mm: 123.0,
            limite_mm: 100.5,
        };
        assert_eq!(
            coluna.to_string(),
            "a coluna da direita tem 123,0 mm e a folha só tem 100,5 mm de altura"
        );
        let escala = ErroFormaFolha::EscalaInvalida(0.5);
        assert_eq!(
            escala.to_string(),
            "escala inválida: 0,5; tem de ser finita e entre 0,001 e 1000000"
        );
    }
}

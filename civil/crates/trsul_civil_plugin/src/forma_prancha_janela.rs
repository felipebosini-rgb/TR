//! Janelas e regras da prancha de fôrma (Parte 2C3). Aqui ficam o rascunho, as janelas (a de desenho, a de notas e selo,
//! e a escolha de refazer e de apagar) e as contas que a janela decide sem tocar no desenho: escala, letras, inversão,
//! coincidência de cortes, corte por dois cliques e por elevação, e os textos da lista.
//!
//! Nada aqui grava. Cada janela guarda a resposta e passa ao próximo passo (`forma_prancha_comando`), que confere o
//! que falta com o desenho e só então muda alguma coisa. A janela de desenho reabre com os textos crus quando a
//! resposta não serve (D12 e «erro volta com os campos»).

use std::collections::HashMap;

use aco_lista::folha::FormatoFolha;
use aco_lista::forma_cotas::sugerir_cortes;
use aco_lista::forma_vista::{PecaForma, Referencial};
use civil_base::tol;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{CommandStep, Handle, InteractiveCommand};

use crate::forma_prancha_comando as comando;
use crate::forma_prancha_desenho::{letra_do_indice, olhar_dot};
use crate::forma_prancha_registro::{
    CorteGravadoForma, PranchaForma, VistaGravada, conferir_escala, nome_valido,
};
use crate::prancha_comando::{CamposPrancha, aplicar_revisao, obra_limpa, texto_limpo};
use crate::prancha_registro::{Revisao, SeloObra, slug};

/// Título da janela de desenho (criar e editar).
pub(crate) const TITULO_DESENHO: &str = "TRSul: prancha de fôrma";
/// Título da janela de notas, cartela e selo.
pub(crate) const TITULO_SELO: &str = "TRSul: prancha de fôrma, notas e selo";
const TITULO_REFAZER: &str = "TRSul: refazer prancha de fôrma";
const TITULO_APAGAR: &str = "TRSul: apagar prancha de fôrma";
/// Escolha da janela de refazer que quer dizer todas as pranchas.
pub(crate) const TODAS: &str = "Todas";
/// Opções de «Formato»: Automático, depois os formatos.
pub(crate) const OPCOES_FORMATO: [&str; 4] = ["Automático", "A1", "A2", "A3"];
/// Opções de «Ao dar OK» na janela de desenho.
pub(crate) const OPCOES_ACAO: [&str; 3] = [
    "Continuar",
    "Acrescentar corte vertical (dois cliques)",
    "Acrescentar corte horizontal",
];
/// Índices de `OPCOES_ACAO`.
pub(crate) const ACAO_CONTINUAR: usize = 0;
pub(crate) const ACAO_VERTICAL: usize = 1;
pub(crate) const ACAO_HORIZONTAL: usize = 2;
/// Quantas notas livres a janela mostra. As seguintes ficam como estão no registro.
pub(crate) const NOTAS_LIVRES_NA_JANELA: usize = 3;
/// A lista não muda enquanto a janela está aberta: quem se marca agora só tem letra (e os outros podem trocar a deles)
/// depois do OK.
const ROTULO_CORTES: &str = "Cortes desta prancha (as letras se acertam no OK)";
const ALTURA_LISTA: f32 = 120.0;
const LARGURA_JANELA: f32 = 880.0;

const ID_NOME: &str = "nome";
const ID_FORMATO: &str = "formato";
const ID_ESCALA: &str = "escala";
const ID_PLANTA: &str = "planta";
const ID_TETO: &str = "teto";
const ID_OCULTAS: &str = "ocultas";
const ID_COORDENADAS: &str = "coordenadas";
const ID_FRONTAL: &str = "frontal";
const ID_FRONTAL_INVERTER: &str = "frontal_inverter";
const ID_FRONTAL_NOME: &str = "frontal_nome";
const ID_LATERAL: &str = "lateral";
const ID_LATERAL_INVERTER: &str = "lateral_inverter";
const ID_LATERAL_NOME: &str = "lateral_nome";
const ID_CORTES: &str = "cortes";
const ID_INVERTER: &str = "inverter";
const ID_ACAO: &str = "acao";
const ID_ELEVACAO: &str = "elevacao";
const ID_PDF: &str = "pdf";
const ID_PRANCHA: &str = "prancha";
const ID_REFERENCIA: &str = "referencia";
const ID_AGRESSIVIDADE: &str = "agressividade";
const ID_AGUA_CIMENTO: &str = "agua_cimento";
const ID_MODULO: &str = "modulo";
const ID_TOLERANCIAS: &str = "tolerancias";
const ID_LIVRE: [&str; NOTAS_LIVRES_NA_JANELA] = ["livre_1", "livre_2", "livre_3"];
const ID_TITULO: &str = "titulo";
const ID_DESENHO: &str = "desenho";
const ID_DATA: &str = "data";
const ID_OBSERVACOES: &str = "observacoes";
const ID_REV_NUMERO: &str = "rev_numero";
const ID_REV_DATA: &str = "rev_data";
const ID_REV_DESCRICAO: &str = "rev_descricao";
const ID_REV_AUTOR: &str = "rev_autor";
const ID_CLIENTE: &str = "cliente";
const ID_OBRA: &str = "obra";
const ID_PROJETO: &str = "projeto";
const ID_RESPONSAVEL: &str = "responsavel";
const ID_REGISTRO: &str = "registro";
const ID_PROJETISTA: &str = "projetista";
const ID_VISTO: &str = "visto";
const ID_DESENHISTA: &str = "desenhista";

/// De onde veio um corte da lista da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OrigemDoCorte {
    Sugerido,
    Gravado,
    Acrescentado,
}

/// Um corte da lista: a letra (só quando marcado), o olhar e o plano no desenho, a origem e a marca.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OpcaoDeCorte {
    pub letra: Option<String>,
    pub olhar: [f64; 3],
    /// Plano no desenho (`olhar · ponto`).
    pub plano: f64,
    pub origem: OrigemDoCorte,
    pub marcado: bool,
}

/// O rascunho de uma prancha de fôrma, entre um passo e outro. Nada disto está no desenho até o fim.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Rascunho {
    /// Sólido da peça no desenho (o handle da leitura).
    pub alvo: Handle,
    pub prancha: PranchaForma,
    pub obra: SeloObra,
    /// Nome da prancha que se edita; `None` na criação.
    pub editando: Option<String>,
    pub cortes: Vec<OpcaoDeCorte>,
    pub pdf: bool,
    pub avisos: Vec<String>,
}

impl Rascunho {
    /// O comando que abriu este rascunho, para as mensagens e a linha de comando.
    pub(crate) fn comando(&self) -> &'static str {
        if self.editando.is_some() {
            comando::COMANDO_REFAZER
        } else {
            comando::COMANDO
        }
    }
}

/// Vista da janela (planta, frontal ou lateral): se aparece, se é invertida e o nome.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VistaCampos {
    pub mostrar: bool,
    pub inverter: bool,
    pub nome: String,
}

/// Textos e marcas como a janela de desenho os devolve. Cópia crua: é o que volta à janela quando algo não serve.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CamposJanela {
    pub nome: String,
    /// Índice de `OPCOES_FORMATO`.
    pub formato: usize,
    /// Texto da escala, cru (vazio = automática).
    pub escala: String,
    pub planta: bool,
    pub teto: bool,
    pub ocultas: bool,
    pub coordenadas: bool,
    pub frontal: VistaCampos,
    pub lateral: VistaCampos,
    /// Índices marcados em «Cortes desta prancha».
    pub cortes: Vec<usize>,
    /// Índices marcados em «Inverter o olhar de».
    pub inverter: Vec<usize>,
    /// Índice de `OPCOES_ACAO`.
    pub acao: usize,
    /// Texto da elevação do corte horizontal, cru.
    pub elevacao: String,
    pub pdf: bool,
}

/// O corte pedido pela janela: por dois pontos (vertical) ou por elevação (horizontal). Os pontos são do desenho.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PedidoDeCorte {
    Vertical { a: [f64; 3], b: [f64; 3] },
    Horizontal { elevacao: String },
}

/// Campos da janela de notas, cartela e selo (textos crus, como digitados). `livre` tem sempre três entradas.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct CamposSelo {
    pub referencia: String,
    pub agressividade: String,
    pub agua_cimento: String,
    pub modulo: String,
    pub tolerancias: String,
    pub livre: Vec<String>,
    pub titulo: String,
    pub desenho: String,
    pub data: String,
    pub observacoes: String,
    pub rev_numero: String,
    pub rev_data: String,
    pub rev_descricao: String,
    pub rev_autor: String,
    pub obra: SeloObra,
}

/// Geometria da peça no desenho, lida do sólido: vértices (no desenho) e os eixos horizontais da peça (`e0`, `e1`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Geometria {
    pub vertices: Vec<[f64; 3]>,
    pub eixos: [[f64; 3]; 2],
}

/// Corte calculado de um pedido: olhar, plano no desenho e se foi alinhado a um eixo da peça.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CorteCalculado {
    pub olhar: [f64; 3],
    pub plano: f64,
    pub alinhado: bool,
}

/// Número com vírgula decimal e `casas` casas (como se lê na folha).
fn decimal(x: f64, casas: usize) -> String {
    format!("{:.*}", casas, x).replace('.', ",")
}

fn norma(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Vetor unitário e o seu módulo, ou `None` se o vetor é nulo (ou não finito).
fn unitario(v: [f64; 3]) -> Option<([f64; 3], f64)> {
    let m = norma(v);
    if m.is_finite() && m > tol::NULO_VISTA {
        Some(([v[0] / m, v[1] / m, v[2] / m], m))
    } else {
        None
    }
}

/// Mínimo e máximo de `olhar · v` sobre os vértices. `None` sem vértice.
fn extremos(vertices: &[[f64; 3]], olhar: [f64; 3]) -> Option<(f64, f64)> {
    let mut valores = vertices
        .iter()
        .map(|v| olhar[0] * v[0] + olhar[1] * v[1] + olhar[2] * v[2]);
    let primeiro = valores.next()?;
    Some(valores.fold((primeiro, primeiro), |(a, b), x| (a.min(x), b.max(x))))
}

/// Texto da escala como a janela a mostra: vazio para `None`, senão com vírgula e sem zeros à direita.
pub(crate) fn texto_da_escala(escala: Option<f64>) -> String {
    match escala {
        None => String::new(),
        Some(e) => format!("{e:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ","),
    }
}

/// Escala digitada: vazio é automática; aceita «50», «1:50», «1 : 50», «33,33». Texto que não é número ou fora do limite do
/// registro é erro.
///
/// # Errors
/// Mensagem para o usuário, em português.
pub(crate) fn escala_do_texto(texto: &str) -> Result<Option<f64>, String> {
    let limpo = texto.trim();
    if limpo.is_empty() {
        return Ok(None);
    }
    let numero = match limpo.split_once(':') {
        Some((um, resto)) if um.trim() == "1" => resto,
        _ => limpo,
    }
    .trim()
    .replace(',', ".");
    let escala: f64 = numero
        .parse()
        .map_err(|_| format!("a escala «{limpo}» não é número (use 50, 1:50 ou 33,33)"))?;
    conferir_escala(Some(escala))?;
    Ok(Some(escala))
}

/// Número digitado com vírgula decimal (a elevação). Não finito é erro.
///
/// # Errors
/// Mensagem para o usuário, em português.
pub(crate) fn numero_do_texto(texto: &str) -> Result<f64, String> {
    let limpo = texto.trim();
    let valor: f64 = limpo
        .replace(',', ".")
        .parse()
        .map_err(|_| format!("a elevação «{limpo}» não é número (use 109,00)"))?;
    if valor.is_finite() {
        Ok(valor)
    } else {
        Err(format!("a elevação «{limpo}» não é número (use 109,00)"))
    }
}

/// `true` se os dois cortes são o mesmo: olhares paralelos nos dois sentidos e planos a menos de 1 mm (com o sentido
/// do olhar levado em conta: `-olhar` com `-plano` é o mesmo corte).
pub(crate) fn coincide(a: [f64; 3], pa: f64, b: [f64; 3], pb: f64) -> bool {
    let (Some((ua, ma)), Some((ub, mb))) = (unitario(a), unitario(b)) else {
        return false;
    };
    let cruzado = ua[1] * ub[2] - ua[2] * ub[1];
    let cruzado_y = ua[2] * ub[0] - ua[0] * ub[2];
    let cruzado_z = ua[0] * ub[1] - ua[1] * ub[0];
    let sen = (cruzado * cruzado + cruzado_y * cruzado_y + cruzado_z * cruzado_z).sqrt();
    if sen > tol::ANGULO_FORMA {
        return false;
    }
    let dot = ua[0] * ub[0] + ua[1] * ub[1] + ua[2] * ub[2];
    let sinal = if dot < 0.0 { -1.0 } else { 1.0 };
    let plano_a = pa / ma;
    let plano_b = sinal * (pb / mb);
    (plano_a - plano_b).abs() <= tol::PLANO_CORTE_FORMA_M
}

/// Inverte um corte: olhar e plano trocam de sinal. A letra fica.
pub(crate) fn inverter(c: &mut OpcaoDeCorte) {
    c.olhar = [-c.olhar[0], -c.olhar[1], -c.olhar[2]];
    c.plano = -c.plano;
}

/// Letras da lista: o corte gravado e marcado mantém a sua; cada um dos outros marcados (o gravado que foi desmarcado
/// e marcado de novo também) recebe, na ordem da lista, a primeira letra livre de `LETRAS_VALIDAS` (sem I, O e Q;
/// depois AA…). Desmarcado não tem letra.
pub(crate) fn atribuir_letras(cortes: &mut [OpcaoDeCorte]) {
    for c in cortes.iter_mut() {
        if !(c.marcado && c.origem == OrigemDoCorte::Gravado) {
            c.letra = None;
        }
    }
    let mut ocupadas: Vec<String> = cortes.iter().filter_map(|c| c.letra.clone()).collect();
    let mut k = 0;
    for c in cortes.iter_mut() {
        if c.marcado && c.letra.is_none() {
            loop {
                let letra = letra_do_indice(k);
                k += 1;
                if !ocupadas.contains(&letra) {
                    ocupadas.push(letra.clone());
                    c.letra = Some(letra);
                    break;
                }
            }
        }
    }
}

/// Lista da edição: os gravados (marcados, com a letra), e depois as sugestões que não coincidem com nenhum deles,
/// desmarcadas e sem letra.
pub(crate) fn lista_da_edicao(
    gravados: Vec<OpcaoDeCorte>,
    sugeridos: Vec<OpcaoDeCorte>,
) -> Vec<OpcaoDeCorte> {
    let mut saida = gravados;
    for s in sugeridos {
        if !saida
            .iter()
            .any(|g| coincide(g.olhar, g.plano, s.olhar, s.plano))
        {
            saida.push(OpcaoDeCorte {
                letra: None,
                marcado: false,
                ..s
            });
        }
    }
    saida
}

/// Os cortes que a varredura sugere no referencial `r` (o da prancha), no desenho (plano local mais `olhar · origem`),
/// com a marca da sugestão.
pub(crate) fn opcoes_sugeridas(pc: &PecaForma, r: &Referencial) -> Vec<OpcaoDeCorte> {
    let origem = pc.origem();
    sugerir_cortes(pc, r)
        .into_iter()
        .map(|c| OpcaoDeCorte {
            letra: None,
            olhar: c.olhar,
            plano: c.plano + olhar_dot(c.olhar, origem),
            origem: OrigemDoCorte::Sugerido,
            marcado: c.marcado,
        })
        .collect()
}

/// Corte vertical pelos dois pontos. O olhar fica à esquerda de quem vai do 1º ao 2º ponto. Se a linha faz menos de
/// 1° com um eixo horizontal da peça, alinha a ele (no meio dos dois pontos). O plano tem de passar pela peça.
///
/// # Errors
/// Pontos a menos de 1 cm; plano que não passa pela peça.
pub(crate) fn corte_vertical(
    p1: [f64; 3],
    p2: [f64; 3],
    eixos: [[f64; 3]; 2],
    vertices: &[[f64; 3]],
) -> Result<CorteCalculado, String> {
    let (dx, dy) = (p2[0] - p1[0], p2[1] - p1[1]);
    let comprimento = dx.hypot(dy);
    if comprimento.is_nan() || comprimento < tol::COMPRIMENTO_MIN_DIRECAO_CORTE_PECA {
        return Err("os dois pontos estão a menos de 1 cm; clique de novo".to_owned());
    }
    let mut u = [dx / comprimento, dy / comprimento];
    let mut alinhado = false;
    for eixo in eixos {
        let na = eixo[0].hypot(eixo[1]);
        if na.is_nan() || na <= tol::NULO_VISTA {
            continue;
        }
        let a = [eixo[0] / na, eixo[1] / na];
        let sen = (u[0] * a[1] - u[1] * a[0]).abs().min(1.0);
        if sen.asin().to_degrees() < tol::ALINHAMENTO_CORTE_FORMA_GRAUS {
            let sinal = if u[0] * a[0] + u[1] * a[1] < 0.0 {
                -1.0
            } else {
                1.0
            };
            u = [sinal * a[0], sinal * a[1]];
            alinhado = true;
            break;
        }
    }
    let meio = [(p1[0] + p2[0]) / 2.0, (p1[1] + p2[1]) / 2.0];
    let olhar = [-u[1], u[0], 0.0];
    let plano = olhar[0] * meio[0] + olhar[1] * meio[1];
    let (minimo, maximo) =
        extremos(vertices, olhar).ok_or_else(|| "a peça não tem vértices".to_owned())?;
    let folga = tol::PLANO_CORTE_FORMA_M;
    if !(plano > minimo + folga && plano < maximo - folga) {
        return Err("o corte não passa pela peça".to_owned());
    }
    Ok(CorteCalculado {
        olhar,
        plano,
        alinhado,
    })
}

/// Corte horizontal na elevação `z` (metros do desenho). Tem de ficar entre o fundo e o topo da peça, a mais de 1 mm
/// deles, como o vertical.
///
/// # Errors
/// Elevação fora da peça (diz de quanto a quanto ela vai).
pub(crate) fn corte_horizontal(z: f64, vertices: &[[f64; 3]]) -> Result<CorteCalculado, String> {
    let (fundo, topo) =
        extremos(vertices, [0.0, 0.0, 1.0]).ok_or_else(|| "a peça não tem vértices".to_owned())?;
    let folga = tol::PLANO_CORTE_FORMA_M;
    if !(z > fundo + folga && z < topo - folga) {
        return Err(format!(
            "a elevação {} está fora da peça (de {} a {})",
            decimal(z, 2),
            decimal(fundo, 2),
            decimal(topo, 2)
        ));
    }
    Ok(CorteCalculado {
        olhar: [0.0, 0.0, -1.0],
        plano: -z,
        alinhado: false,
    })
}

/// Sentido que a sugestão usa em cada eixo horizontal da peça (S6 de `aco_lista::forma_cotas::sugerir`): o corte
/// perpendicular a e0 olha para -e0, o perpendicular a e1 olha para +e1. «Invertido» é o contrário disto.
fn sentido_sugerido(eixo: usize) -> f64 {
    if eixo == 0 { -1.0 } else { 1.0 }
}

/// Eixo horizontal a que o olhar é mais paralelo (`0` ou `1`) e a projeção dele sobre esse eixo, com sinal.
fn eixo_do_olhar(olhar: [f64; 3], eixos: &[[f64; 3]; 2]) -> (usize, f64) {
    let mut melhor = (0_usize, 0.0_f64);
    for (k, e) in eixos.iter().enumerate() {
        let proj = olhar[0] * e[0] + olhar[1] * e[1] + olhar[2] * e[2];
        if proj.abs() > melhor.1.abs() {
            melhor = (k, proj);
        }
    }
    melhor
}

/// Extensão da peça em cada eixo horizontal (máximo menos mínimo dos vértices), ou `None` sem vértices.
fn lados_da_peca(geo: &Geometria) -> Option<[f64; 2]> {
    let mut lados = [0.0_f64; 2];
    for (k, e) in geo.eixos.iter().enumerate() {
        let (eu, _) = unitario(*e)?;
        let (minimo, maximo) = extremos(&geo.vertices, eu)?;
        if let Some(lado) = lados.get_mut(k) {
            *lado = maximo - minimo;
        }
    }
    Some(lados)
}

/// Texto de um corte, sem a repetição: «A-A: transversal, a 1,80 m da borda, sugerido», «B-B: longitudinal, a 4,00 m
/// da borda, gravado, invertido», «horizontal na EL. 109,00», «horizontal na EL. 3,00, olhando para cima»,
/// «vertical inclinado 37,4°, acrescentado». Transversal é o corte perpendicular ao lado maior horizontal da peça;
/// longitudinal, o paralelo a ele; com os lados iguais (1 mm), «direção 1» (olhar a e0) e «direção 2» (a e1).
/// A distância é a do extremo menor da peça naquele eixo dela (a mesma para os dois sentidos do olhar).
pub(crate) fn texto_do_corte(c: &OpcaoDeCorte, geo: &Geometria) -> String {
    let (base, invertido) = descricao_do_corte(c, geo);
    let sufixo = match c.origem {
        OrigemDoCorte::Sugerido => "sugerido",
        OrigemDoCorte::Gravado => "gravado",
        OrigemDoCorte::Acrescentado => "acrescentado",
    };
    let prefixo = c
        .letra
        .as_ref()
        .map_or(String::new(), |l| format!("{l}-{l}: "));
    format!("{prefixo}{base}, {sufixo}{invertido}")
}

/// O que o texto diz do corte, sem a origem: (descrição, «, invertido» ou vazio). Só o corte vertical alinhado a um
/// eixo tem direção e «invertido»; o horizontal diz «olhando para cima» quando olha para cima; o inclinado, como antes.
fn descricao_do_corte(c: &OpcaoDeCorte, geo: &Geometria) -> (String, &'static str) {
    if c.olhar[2].abs() > 0.5 {
        let cima = if c.olhar[2] > 0.0 {
            ", olhando para cima"
        } else {
            ""
        };
        return (
            format!(
                "horizontal na EL. {}{cima}",
                decimal(c.plano / c.olhar[2], 2)
            ),
            "",
        );
    }
    let u = [-c.olhar[1], c.olhar[0]];
    let paralelo = geo.eixos.iter().any(|e| {
        unitario(*e).is_some_and(|(eu, _)| {
            let sen = (u[0] * eu[1] - u[1] * eu[0]).abs();
            sen <= tol::ANGULO_FORMA
        })
    });
    if !paralelo {
        let angulo = geo
            .eixos
            .first()
            .and_then(|e| unitario(*e))
            .map_or(0.0, |(eu, _)| {
                let sen = (u[0] * eu[1] - u[1] * eu[0]).abs().min(1.0);
                sen.asin().to_degrees()
            });
        return (format!("vertical inclinado {}°", decimal(angulo, 1)), "");
    }
    let (minimo, maximo) = extremos(&geo.vertices, c.olhar).unwrap_or((0.0, 0.0));
    let (eixo, proj) = eixo_do_olhar(c.olhar, &geo.eixos);
    // Olhar contra o eixo da peça: o extremo menor do eixo é o maior do olhar.
    let contra = proj < 0.0;
    let distancia = if contra {
        maximo - c.plano
    } else {
        c.plano - minimo
    };
    let direcao = match lados_da_peca(geo) {
        Some([l0, l1]) if (l0 - l1).abs() <= tol::LADO_IGUAL_FORMA_M => {
            format!("direção {}", eixo + 1)
        }
        Some([l0, l1]) => {
            let maior = if l1 > l0 { 1 } else { 0 };
            if eixo == maior {
                "transversal".to_owned()
            } else {
                "longitudinal".to_owned()
            }
        }
        None => format!("direção {}", eixo + 1),
    };
    let invertido = if proj * sentido_sugerido(eixo) < 0.0 {
        ", invertido"
    } else {
        ""
    };
    (
        format!("{direcao}, a {} m da borda", decimal(distancia, 2)),
        invertido,
    )
}

/// Textos da lista. Textos iguais ganham « (2)», « (3)»… a partir do segundo.
pub(crate) fn textos_da_lista(cortes: &[OpcaoDeCorte], geo: &Geometria) -> Vec<String> {
    let base: Vec<String> = cortes.iter().map(|c| texto_do_corte(c, geo)).collect();
    let mut saida = Vec::with_capacity(base.len());
    for (i, texto) in base.iter().enumerate() {
        let antes = base.iter().take(i).filter(|t| *t == texto).count();
        if antes == 0 {
            saida.push(texto.clone());
        } else {
            saida.push(format!("{texto} ({})", antes + 1));
        }
    }
    saida
}

/// Campos da janela de desenho a partir do rascunho (criar: sugeridos marcados; editar: gravados e sugeridos).
pub(crate) fn campos_de_rascunho(r: &Rascunho) -> CamposJanela {
    let formato = match r.prancha.formato {
        None => 0,
        Some(FormatoFolha::A1) => 1,
        Some(FormatoFolha::A2) => 2,
        Some(FormatoFolha::A3) => 3,
    };
    let vistas = &r.prancha.vistas;
    CamposJanela {
        nome: r.prancha.nome.clone(),
        formato,
        escala: texto_da_escala(r.prancha.escala),
        planta: vistas.planta,
        teto: vistas.teto,
        ocultas: vistas.ocultas,
        coordenadas: vistas.coordenadas,
        frontal: VistaCampos {
            mostrar: vistas.frontal.mostrar,
            inverter: vistas.frontal.inverter,
            nome: vistas.frontal.nome.clone(),
        },
        lateral: VistaCampos {
            mostrar: vistas.lateral.mostrar,
            inverter: vistas.lateral.inverter,
            nome: vistas.lateral.nome.clone(),
        },
        cortes: r
            .cortes
            .iter()
            .enumerate()
            .filter(|(_, c)| c.marcado)
            .map(|(i, _)| i)
            .collect(),
        inverter: Vec::new(),
        acao: ACAO_CONTINUAR,
        elevacao: String::new(),
        pdf: r.pdf,
    }
}

/// Aplica a resposta da janela de desenho ao rascunho, sem gravar. Nome (criar): válido e livre. Escala: texto
/// válido. Inversões antes das marcas. Sem vista nem corte marcado, erro. Letras no fim.
///
/// # Errors
/// Nome inválido ou repetido; escala inválida; nada marcado.
pub(crate) fn aplicar_janela(
    r: &Rascunho,
    c: &CamposJanela,
    nomes: &[String],
) -> Result<Rascunho, String> {
    let mut nova = r.clone();
    if r.editando.is_none() {
        let nome = nome_valido(&c.nome)?;
        // As folhas levam o slug do nome: «Ação» e «acao» dariam as mesmas.
        if let Some(outra) = nomes
            .iter()
            .find(|n| slug(n).eq_ignore_ascii_case(&slug(&nome)))
        {
            return Err(format!(
                "já existe a prancha {outra} (acento e maiúscula não fazem diferença); dê outro nome"
            ));
        }
        nova.prancha.nome = nome;
    }
    nova.prancha.formato = match c.formato {
        1 => Some(FormatoFolha::A1),
        2 => Some(FormatoFolha::A2),
        3 => Some(FormatoFolha::A3),
        _ => None,
    };
    // Texto igual ao que a janela mostrou: fica o número gravado, que pode ter mais casas que o texto.
    if c.escala.trim() != texto_da_escala(r.prancha.escala) {
        nova.prancha.escala = escala_do_texto(&c.escala)?;
    }
    nova.pdf = c.pdf;
    nova.prancha.vistas.planta = c.planta;
    nova.prancha.vistas.teto = c.teto;
    nova.prancha.vistas.ocultas = c.ocultas;
    nova.prancha.vistas.coordenadas = c.coordenadas;
    nova.prancha.vistas.frontal = VistaGravada {
        mostrar: c.frontal.mostrar,
        inverter: c.frontal.inverter,
        nome: c.frontal.nome.trim().to_owned(),
    };
    nova.prancha.vistas.lateral = VistaGravada {
        mostrar: c.lateral.mostrar,
        inverter: c.lateral.inverter,
        nome: c.lateral.nome.trim().to_owned(),
    };
    for i in &c.inverter {
        if let Some(corte) = nova.cortes.get_mut(*i) {
            inverter(corte);
        }
    }
    for (i, corte) in nova.cortes.iter_mut().enumerate() {
        corte.marcado = c.cortes.contains(&i);
    }
    let desenho = c.planta || c.teto || c.frontal.mostrar || c.lateral.mostrar;
    if !desenho && !nova.cortes.iter().any(|x| x.marcado) {
        return Err("marque pelo menos uma vista ou um corte".to_owned());
    }
    atribuir_letras(&mut nova.cortes);
    Ok(nova)
}

/// Campos de revisão da janela de selo, na forma que `aplicar_revisao` lê.
fn campos_de_revisao(c: &CamposSelo) -> CamposPrancha {
    CamposPrancha {
        nome: String::new(),
        formato: FormatoFolha::A1,
        cortes: Vec::new(),
        avulsas: false,
        titulo: String::new(),
        desenho: String::new(),
        data: String::new(),
        observacoes: String::new(),
        rev_numero: c.rev_numero.clone(),
        rev_data: c.rev_data.clone(),
        rev_descricao: c.rev_descricao.clone(),
        rev_autor: c.rev_autor.clone(),
        obra: SeloObra::default(),
        refazer_cortes: false,
        pdf: false,
        automatico: false,
        peca: None,
        escala: None,
    }
}

/// Aplica a resposta da janela de notas, cartela e selo ao rascunho. As notas livres passam das três da janela: as que
/// estão depois delas ficam como estão. Campo vazio de nota livre não sai.
///
/// # Errors
/// Revisão sem número.
pub(crate) fn aplicar_selo(r: &Rascunho, c: &CamposSelo) -> Result<Rascunho, String> {
    let mut nova = r.clone();
    let revisoes = aplicar_revisao(&r.prancha.revisoes, &campos_de_revisao(c))?;
    let mut livre: Vec<String> = c
        .livre
        .iter()
        .take(NOTAS_LIVRES_NA_JANELA)
        .map(|t| texto_limpo(t))
        .filter(|t| !t.is_empty())
        .collect();
    livre.extend(
        r.prancha
            .notas
            .livre
            .iter()
            .skip(NOTAS_LIVRES_NA_JANELA)
            .cloned(),
    );
    let notas = &mut nova.prancha.notas;
    notas.referencia_de_nivel = texto_limpo(&c.referencia);
    notas.agressividade = texto_limpo(&c.agressividade);
    notas.agua_cimento = texto_limpo(&c.agua_cimento);
    notas.modulo = texto_limpo(&c.modulo);
    notas.tolerancias = texto_limpo(&c.tolerancias);
    notas.livre = livre;
    nova.prancha.titulo = texto_limpo(&c.titulo);
    nova.prancha.desenho = texto_limpo(&c.desenho);
    nova.prancha.data = texto_limpo(&c.data);
    nova.prancha.observacoes = texto_limpo(&c.observacoes);
    nova.prancha.revisoes = revisoes;
    nova.obra = obra_limpa(&c.obra);
    Ok(nova)
}

/// Campos da janela de selo a partir do rascunho. O título vem «FÔRMA: <peça>» na criação, se estiver vazio.
pub(crate) fn campos_selo_de_rascunho(r: &Rascunho) -> CamposSelo {
    let notas = &r.prancha.notas;
    let ultima: Option<&Revisao> = r.prancha.revisoes.last();
    let titulo = if r.editando.is_none() && r.prancha.titulo.trim().is_empty() {
        format!("FÔRMA: {}", r.prancha.concreto)
    } else {
        r.prancha.titulo.clone()
    };
    CamposSelo {
        referencia: notas.referencia_de_nivel.clone(),
        agressividade: notas.agressividade.clone(),
        agua_cimento: notas.agua_cimento.clone(),
        modulo: notas.modulo.clone(),
        tolerancias: notas.tolerancias.clone(),
        livre: (0..NOTAS_LIVRES_NA_JANELA)
            .map(|k| notas.livre.get(k).cloned().unwrap_or_default())
            .collect(),
        titulo,
        desenho: r.prancha.desenho.clone(),
        data: r.prancha.data.clone(),
        observacoes: r.prancha.observacoes.clone(),
        rev_numero: ultima.map_or_else(String::new, |u| u.numero.clone()),
        rev_data: ultima.map_or_else(String::new, |u| u.data.clone()),
        rev_descricao: ultima.map_or_else(String::new, |u| u.descricao.clone()),
        rev_autor: ultima.map_or_else(String::new, |u| u.autor.clone()),
        obra: r.obra.clone(),
    }
}

/// A prancha que o desenho recebe: o rascunho com só os cortes marcados (com a letra).
///
/// # Errors
/// Corte marcado sem letra (não deveria acontecer: `atribuir_letras` roda em toda resposta).
pub(crate) fn prancha_do_rascunho(r: &Rascunho) -> Result<PranchaForma, String> {
    let mut prancha = r.prancha.clone();
    let mut cortes = Vec::new();
    for c in r.cortes.iter().filter(|c| c.marcado) {
        let letra = c
            .letra
            .clone()
            .ok_or_else(|| "um corte marcado ficou sem letra".to_owned())?;
        cortes.push(CorteGravadoForma {
            letra,
            olhar: c.olhar,
            plano: c.plano,
        });
    }
    prancha.cortes = cortes;
    Ok(prancha)
}

/// Linha «Peça B1: 578,09 m³ de concreto, 482,15 m² de fôrma», com o nome da peça.
pub(crate) fn texto_da_peca(nome: &str, volume_m3: f64, forma_m2: f64) -> String {
    format!(
        "Peça {nome}: {} m³ de concreto, {} m² de fôrma",
        decimal(volume_m3, 2),
        decimal(forma_m2, 2)
    )
}

/// Texto cru de um campo de texto da janela (sem aparar: é o que o usuário digitou).
fn texto_cru(mapa: &HashMap<String, DialogValue>, id: &str) -> String {
    match mapa.get(id) {
        Some(DialogValue::Text(s)) => s.clone(),
        _ => String::new(),
    }
}

fn indice_de(mapa: &HashMap<String, DialogValue>, id: &str) -> usize {
    match mapa.get(id) {
        Some(DialogValue::Choice { index, .. }) => *index,
        _ => 0,
    }
}

fn marcado_de(mapa: &HashMap<String, DialogValue>, id: &str) -> bool {
    matches!(mapa.get(id), Some(DialogValue::Bool(true)))
}

fn indices_de(mapa: &HashMap<String, DialogValue>, id: &str) -> Vec<usize> {
    match mapa.get(id) {
        Some(DialogValue::MultiChoice { indices, .. }) => indices.clone(),
        _ => Vec::new(),
    }
}

/// Campos da janela de desenho a partir da resposta. Na edição o nome é o gravado (o campo é só texto).
fn campos_da_mapa(
    mapa: &HashMap<String, DialogValue>,
    atual: &CamposJanela,
    editando: bool,
) -> CamposJanela {
    let nome = if editando {
        atual.nome.clone()
    } else {
        texto_cru(mapa, ID_NOME)
    };
    CamposJanela {
        nome,
        formato: indice_de(mapa, ID_FORMATO),
        escala: texto_cru(mapa, ID_ESCALA),
        planta: marcado_de(mapa, ID_PLANTA),
        teto: marcado_de(mapa, ID_TETO),
        ocultas: marcado_de(mapa, ID_OCULTAS),
        coordenadas: marcado_de(mapa, ID_COORDENADAS),
        frontal: VistaCampos {
            mostrar: marcado_de(mapa, ID_FRONTAL),
            inverter: marcado_de(mapa, ID_FRONTAL_INVERTER),
            nome: texto_cru(mapa, ID_FRONTAL_NOME),
        },
        lateral: VistaCampos {
            mostrar: marcado_de(mapa, ID_LATERAL),
            inverter: marcado_de(mapa, ID_LATERAL_INVERTER),
            nome: texto_cru(mapa, ID_LATERAL_NOME),
        },
        cortes: indices_de(mapa, ID_CORTES),
        inverter: indices_de(mapa, ID_INVERTER),
        acao: indice_de(mapa, ID_ACAO),
        elevacao: texto_cru(mapa, ID_ELEVACAO),
        pdf: marcado_de(mapa, ID_PDF),
    }
}

fn campos_selo_da_mapa(mapa: &HashMap<String, DialogValue>) -> CamposSelo {
    CamposSelo {
        referencia: texto_cru(mapa, ID_REFERENCIA),
        agressividade: texto_cru(mapa, ID_AGRESSIVIDADE),
        agua_cimento: texto_cru(mapa, ID_AGUA_CIMENTO),
        modulo: texto_cru(mapa, ID_MODULO),
        tolerancias: texto_cru(mapa, ID_TOLERANCIAS),
        livre: ID_LIVRE.iter().map(|id| texto_cru(mapa, id)).collect(),
        titulo: texto_cru(mapa, ID_TITULO),
        desenho: texto_cru(mapa, ID_DESENHO),
        data: texto_cru(mapa, ID_DATA),
        observacoes: texto_cru(mapa, ID_OBSERVACOES),
        rev_numero: texto_cru(mapa, ID_REV_NUMERO),
        rev_data: texto_cru(mapa, ID_REV_DATA),
        rev_descricao: texto_cru(mapa, ID_REV_DESCRICAO),
        rev_autor: texto_cru(mapa, ID_REV_AUTOR),
        obra: SeloObra {
            cliente: texto_cru(mapa, ID_CLIENTE),
            obra: texto_cru(mapa, ID_OBRA),
            projeto: texto_cru(mapa, ID_PROJETO),
            responsavel: texto_cru(mapa, ID_RESPONSAVEL),
            registro: texto_cru(mapa, ID_REGISTRO),
            projetista: texto_cru(mapa, ID_PROJETISTA),
            visto: texto_cru(mapa, ID_VISTO),
            desenhista: texto_cru(mapa, ID_DESENHISTA),
        },
    }
}

fn info(texto: &str) -> DialogRow {
    DialogRow::single(DialogControl::InfoText {
        text: texto.to_owned(),
        align_h: None,
    })
}

fn texto(id: &str, rotulo: &str, valor: &str) -> DialogControl {
    DialogControl::Text {
        id: id.to_owned(),
        label: rotulo.to_owned(),
        default: valor.to_owned(),
    }
}

fn caixa(id: &str, rotulo: &str, marcado: bool) -> DialogControl {
    DialogControl::Checkbox {
        id: id.to_owned(),
        label: rotulo.to_owned(),
        default: marcado,
    }
}

/// Janela 1: a peça, o nome, o formato e a escala; as vistas e as marcas; a lista de cortes e a de inversão; o que
/// fazer ao dar OK (continuar, ou acrescentar corte); o PDF.
pub(crate) struct JanelaDesenho {
    pub rascunho: Rascunho,
    pub campos: CamposJanela,
    pub textos: Vec<String>,
    pub peca: String,
    pub nomes: Vec<String>,
    pub erro: Option<String>,
}

impl JanelaDesenho {
    fn titulo(&self) -> String {
        match &self.rascunho.editando {
            Some(nome) => format!("TRSul: editar prancha de fôrma {nome}"),
            None => TITULO_DESENHO.to_owned(),
        }
    }

    fn dialogo(&self) -> DialogDef {
        let c = &self.campos;
        let mut dialogo = DialogDef::new(self.titulo()).width(LARGURA_JANELA);
        dialogo = dialogo.with_row(info(&self.peca));
        if let Some(erro) = &self.erro {
            dialogo = dialogo.with_row(info(&format!("ERRO: {erro}")));
        }
        let nome = match &self.rascunho.editando {
            Some(n) => DialogControl::InfoText {
                text: format!("Prancha: {n}"),
                align_h: None,
            },
            None => texto(ID_NOME, "Nome", &c.nome),
        };
        dialogo = dialogo.with_row(DialogRow::new(vec![
            nome,
            DialogControl::Choice {
                id: ID_FORMATO.to_owned(),
                label: "Formato".to_owned(),
                options: OPCOES_FORMATO.iter().map(|o| (*o).to_owned()).collect(),
                default_index: c.formato,
            },
            texto(ID_ESCALA, "Escala (vazio = automática)", &c.escala),
        ]));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            caixa(ID_PLANTA, "Planta", c.planta),
            caixa(ID_TETO, "Planta de teto", c.teto),
            caixa(ID_OCULTAS, "Linhas ocultas", c.ocultas),
            caixa(ID_COORDENADAS, "Coordenadas de dois cantos", c.coordenadas),
        ]));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            caixa(ID_FRONTAL, "Vista frontal", c.frontal.mostrar),
            caixa(ID_FRONTAL_INVERTER, "Inverter", c.frontal.inverter),
            texto(ID_FRONTAL_NOME, "Nome da vista frontal", &c.frontal.nome),
        ]));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            caixa(ID_LATERAL, "Vista lateral", c.lateral.mostrar),
            caixa(ID_LATERAL_INVERTER, "Inverter", c.lateral.inverter),
            texto(ID_LATERAL_NOME, "Nome da vista lateral", &c.lateral.nome),
        ]));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            DialogControl::ListBox {
                id: ID_CORTES.to_owned(),
                label: ROTULO_CORTES.to_owned(),
                options: self.textos.clone(),
                default_selected: c.cortes.clone(),
                multi_select: true,
                height: Some(ALTURA_LISTA),
            },
            DialogControl::ListBox {
                id: ID_INVERTER.to_owned(),
                label: "Inverter o olhar de".to_owned(),
                options: self.textos.clone(),
                default_selected: c.inverter.clone(),
                multi_select: true,
                height: Some(ALTURA_LISTA),
            },
        ]));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            DialogControl::Choice {
                id: ID_ACAO.to_owned(),
                label: "Ao dar OK".to_owned(),
                options: OPCOES_ACAO.iter().map(|o| (*o).to_owned()).collect(),
                default_index: c.acao,
            },
            texto(ID_ELEVACAO, "Elevação do corte horizontal (m)", &c.elevacao),
        ]));
        dialogo.with_row(DialogRow::single(caixa(ID_PDF, "Gerar o PDF", c.pdf)))
    }
}

impl InteractiveCommand for JanelaDesenho {
    fn prompt(&self) -> String {
        self.rascunho.comando().into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.dialogo())
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                let mut campos =
                    campos_da_mapa(&mapa, &self.campos, self.rascunho.editando.is_some());
                match aplicar_janela(&self.rascunho, &campos, &self.nomes) {
                    Err(motivo) => {
                        comando::guardar_resposta_janela(
                            self.rascunho.clone(),
                            campos,
                            Some(motivo),
                            None,
                        );
                        CommandStep::Dispatch(comando::COMANDO_JANELA.into())
                    }
                    Ok(aplicado) => {
                        // As inversões já valeram: a janela que reabre não as repete.
                        campos.inverter.clear();
                        match campos.acao {
                            ACAO_VERTICAL => {
                                comando::guardar_pedido_corte(aplicado, campos);
                                CommandStep::Dispatch(comando::COMANDO_CORTE.into())
                            }
                            ACAO_HORIZONTAL => {
                                let elevacao = campos.elevacao.clone();
                                comando::guardar_resposta_janela(
                                    aplicado,
                                    campos,
                                    None,
                                    Some(PedidoDeCorte::Horizontal { elevacao }),
                                );
                                CommandStep::Dispatch(comando::COMANDO_JANELA.into())
                            }
                            _ => {
                                comando::guardar_rascunho(aplicado);
                                CommandStep::Dispatch(comando::COMANDO_SELO.into())
                            }
                        }
                    }
                }
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Janela 2: notas do quadro, cartela (com a revisão) e selo da obra.
pub(crate) struct JanelaSelo {
    pub rascunho: Rascunho,
    pub campos: CamposSelo,
    pub erro: Option<String>,
}

impl JanelaSelo {
    fn dialogo(&self) -> DialogDef {
        let c = &self.campos;
        let mut dialogo = DialogDef::new(TITULO_SELO).width(LARGURA_JANELA);
        if let Some(erro) = &self.erro {
            dialogo = dialogo.with_row(info(&format!("ERRO: {erro}")));
        }
        dialogo = dialogo.with_row(info("NOTAS"));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            texto(ID_REFERENCIA, "Referência de nível", &c.referencia),
            texto(
                ID_AGRESSIVIDADE,
                "Classe de agressividade",
                &c.agressividade,
            ),
            texto(
                ID_AGUA_CIMENTO,
                "Relação água/cimento máxima",
                &c.agua_cimento,
            ),
        ]));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            texto(ID_MODULO, "Módulo de elasticidade", &c.modulo),
            texto(ID_TOLERANCIAS, "Tolerâncias", &c.tolerancias),
        ]));
        dialogo = dialogo.with_row(DialogRow::new(
            ID_LIVRE
                .iter()
                .enumerate()
                .map(|(k, id)| {
                    texto(
                        id,
                        &format!("Nota livre {}", k + 1),
                        c.livre.get(k).map_or("", String::as_str),
                    )
                })
                .collect(),
        ));
        dialogo = dialogo.with_row(info("CARTELA"));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            texto(ID_TITULO, "Título", &c.titulo),
            texto(ID_DESENHO, "Desenho", &c.desenho),
        ]));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            texto(ID_DATA, "Data", &c.data),
            texto(ID_OBSERVACOES, "Observações", &c.observacoes),
        ]));
        dialogo = dialogo.with_row(info("REVISÃO (na edição, a última revisão)"));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            texto(ID_REV_NUMERO, "Nº", &c.rev_numero),
            texto(ID_REV_DATA, "Data da revisão", &c.rev_data),
            texto(ID_REV_DESCRICAO, "Descrição", &c.rev_descricao),
            texto(ID_REV_AUTOR, "Autor", &c.rev_autor),
        ]));
        dialogo = dialogo.with_row(info("SELO DA OBRA (comum a todas as pranchas)"));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            texto(ID_CLIENTE, "Cliente", &c.obra.cliente),
            texto(ID_OBRA, "Obra", &c.obra.obra),
            texto(ID_PROJETO, "Projeto", &c.obra.projeto),
        ]));
        dialogo = dialogo.with_row(DialogRow::new(vec![
            texto(ID_RESPONSAVEL, "Responsável técnico", &c.obra.responsavel),
            texto(ID_REGISTRO, "Registro", &c.obra.registro),
            texto(ID_PROJETISTA, "Projetista", &c.obra.projetista),
        ]));
        dialogo.with_row(DialogRow::new(vec![
            texto(ID_VISTO, "Visto", &c.obra.visto),
            texto(ID_DESENHISTA, "Desenhista", &c.obra.desenhista),
        ]))
    }
}

impl InteractiveCommand for JanelaSelo {
    fn prompt(&self) -> String {
        self.rascunho.comando().into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.dialogo())
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                comando::guardar_resposta_selo(self.rascunho.clone(), campos_selo_da_mapa(&mapa));
                CommandStep::Dispatch(comando::COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Janela de `TRS_FORMAPRANCHAREFAZER`: a prancha («Todas» no fim), e o PDF.
pub(crate) struct JanelaRefazer {
    pub opcoes: Vec<String>,
    pub pdf: bool,
}

impl InteractiveCommand for JanelaRefazer {
    fn prompt(&self) -> String {
        comando::COMANDO_REFAZER.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new(TITULO_REFAZER)
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_PRANCHA.to_owned(),
                    label: "Prancha".to_owned(),
                    options: self.opcoes.clone(),
                    default_index: self.opcoes.len().saturating_sub(1),
                }))
                .with_row(DialogRow::single(caixa(ID_PDF, "Gerar o PDF", self.pdf)))
                .with_row(info(
                    "«Todas» refaz sem perguntar mais nada. Uma prancha abre para editar.",
                )),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                let escolha = self
                    .opcoes
                    .get(indice_de(&mapa, ID_PRANCHA))
                    .cloned()
                    .unwrap_or_else(|| TODAS.to_owned());
                let pdf = marcado_de(&mapa, ID_PDF);
                if escolha == TODAS {
                    comando::guardar_escolha(escolha, pdf);
                    CommandStep::Dispatch(comando::COMANDO_REFAZER_EXECUTAR.into())
                } else {
                    comando::guardar_escolha(escolha, pdf);
                    CommandStep::Dispatch(comando::COMANDO_REFAZER_JANELA.into())
                }
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Janela de `TRS_FORMAPRANCHAAPAGAR`: a prancha a apagar (sem «Todas»).
pub(crate) struct JanelaApagar {
    pub nomes: Vec<String>,
}

impl InteractiveCommand for JanelaApagar {
    fn prompt(&self) -> String {
        comando::COMANDO_APAGAR.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new(TITULO_APAGAR)
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_PRANCHA.to_owned(),
                    label: "Prancha".to_owned(),
                    options: self.nomes.clone(),
                    default_index: 0,
                }))
                .with_row(info(
                    "Saem as folhas e os desenhos dela no Model. Ficam a peça e o que você desenhou.",
                )),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                let escolhido = self
                    .nomes
                    .get(indice_de(&mapa, ID_PRANCHA))
                    .cloned()
                    .unwrap_or_default();
                comando::guardar_apagar(escolhido);
                CommandStep::Dispatch(comando::COMANDO_APAGAR_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

#[cfg(test)]
mod testes;

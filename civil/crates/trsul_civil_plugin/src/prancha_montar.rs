//! Montagem da prancha (Parte 7C1): da lista e dos cortes às peças de papel de cada folha. Sem host.
//!
//! Regras:
//! - `pedidos`: um `PedidoPrancha` por prancha, na ordem. O corte é calculado uma vez só; corte que não existe
//!   ou com plano inválido sai com aviso. A prancha que mostra um conjunto primeiro é a dona dele.
//! - Detalhes (`detalhes_com_pos`): um por posição, do primeiro conjunto da posição que tem croqui. Posição sem
//!   croqui não tem detalhe (a tabela de dobra cobre).
//! - `montar_prancha`: cada corte vira um `CorteParaFolha` com uma opção de escala (a do corte). A caixa do
//!   desenho vai para (u, v) por `uv = desenho − inserção + origem_caixa`. O viewport mostra só o corte, em mm
//!   de papel: `centro(janela) + (uv − centro_uv)·1000/denominador`, com 2 mm de folga em cada lado.
//! - Detalhes e legenda andam com a janela no papel. Tabelas e cortes são arranjados em volta; cada folha tem
//!   selo (também a só de tabelas) e pelo menos uma folha existe.
//! - Janela movida: o corte é arranjado sozinho, o bloco dele é andado para o centro pedido e fica como área
//!   ocupada na folha dele no arranjo dos outros cortes e tabelas.
//! - `outras_que_mudam` compara pelos nomes das pranchas, não pelos índices.
//! - Prancha de peça (`da_peca`): conta só o aço dos conjuntos da peça; o detalhe de dobra sai só para os conjuntos
//!   dela (a barra vizinha mostrada no corte fica só com a chamada).
//! - `escolher_folha`: o formato (e a escala de cada corte) que serve, entre os da lista, sem montar a prancha.

use std::collections::{BTreeMap, BTreeSet};

use aco_lista::ListaDeFerros;
use aco_lista::corte::{ConjuntoBarras, conjuntos_da_lista, cortar};
use aco_lista::croqui::croqui_do_conjunto_no_corte;
use aco_lista::folha::{
    AncoraTexto, AreaOcupada, Caixa, CorteNaFolha, CorteParaFolha, DetalheDoCorte, ErroFolha,
    Folha, FormatoFolha, OpcaoEscala, PedidoFolha, TabelaNaFolha, TextoFolha, arranjar_folhas,
    tabelas_da_prancha,
};
use aco_lista::formatar_etiqueta_detalhe;
use aco_lista::prancha::{AcoDasPranchas, PedidoPrancha};
use ocs_plugin_api::host::EntityType;
use ocs_plugin_api::host::document::entities::{BoundaryEdge, Text};

use crate::armadura_corte::{CorteGravado, plano_de_corte};
use crate::prancha_registro::RegistroPranchas;
use crate::prancha_selo::{
    Ancora, C_BARRA, C_TABELA, C_TEXTO, DadosSelo, Estilo, FormaPapel, PecaPapel, desenhar_selo,
};

/// Folga da janela em volta do desenho do corte, em mm (a mesma da folha).
const MARGEM_JANELA_MM: f64 = 2.0;
/// A legenda («ESC. 1:N») anda este tanto em x, para não encostar na linha da margem esquerda.
const FOLGA_LEGENDA_MM: f64 = 2.0;
/// Altura de uma letra do texto de um `Text`, em alturas (largura estimada = 0,9 · altura · letras).
const FATOR_LETRA_TEXTO: f64 = 0.9;
/// O `Text` começa 0,3 altura abaixo da inserção (descida) e vai até uma altura acima.
const DESCIDA_TEXTO: f64 = 0.3;

/// Um corte da prancha: o corte gravado (inserção atual), a caixa das entidades no modelo (m), a origem da caixa
/// do desenho e, se foi movido, a janela nova.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CorteDaPrancha {
    pub corte: CorteGravado,
    /// Caixa das entidades do corte no modelo, em metros: `[x0, y0, x1, y1]`.
    pub caixa_desenho: [f64; 4],
    /// Canto inferior esquerdo da caixa do desenho em (u, v), em metros (`DesenhoCorte::origem_caixa`).
    pub origem_caixa: [f64; 2],
    pub janela_movida: Option<JanelaMovida>,
}

/// Janela do corte movida para outra posição: folha e centro do viewport no papel, em mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct JanelaMovida {
    pub folha: usize,
    pub centro_mm: [f64; 2],
}

/// Viewport de um corte numa folha: centro e tamanho no papel (mm), alvo no modelo e altura da vista (m).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct JanelaDaFolha {
    pub corte: String,
    pub centro_mm: [f64; 2],
    pub tamanho_mm: [f64; 2],
    pub alvo_modelo: [f64; 2],
    pub altura_vista_m: f64,
}

/// Uma folha montada: as peças de papel e os viewports.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct FolhaMontada {
    pub pecas: Vec<PecaPapel>,
    pub janelas: Vec<JanelaDaFolha>,
}

/// Uma prancha montada: as folhas e os avisos.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PranchaMontada {
    pub folhas: Vec<FolhaMontada>,
    pub avisos: Vec<String>,
}

/// Índices dos conjuntos (da lista completa) que um corte mostra.
///
/// # Errors
/// Plano de corte inválido.
pub(crate) fn conjuntos_mostrados(
    corte: &CorteGravado,
    conjuntos: &[ConjuntoBarras],
) -> Result<Vec<usize>, String> {
    let plano = plano_de_corte(corte)?;
    Ok(cortar(conjuntos, &plano).iter().map(|e| e.indice).collect())
}

/// Um `PedidoPrancha` por prancha (na ordem), com os avisos dos cortes que não entram. Prancha que está em `da_peca`
/// (nome → índices dos conjuntos da peça) conta só esses conjuntos; as demais contam tudo o que mostram.
#[must_use]
pub(crate) fn pedidos_com_pecas(
    registro: &RegistroPranchas,
    cortes: &[CorteGravado],
    lista: &ListaDeFerros,
    da_peca: &BTreeMap<String, Vec<usize>>,
) -> (Vec<PedidoPrancha>, Vec<String>) {
    let conjuntos = conjuntos_da_lista(lista);
    let mut avisos: Vec<String> = Vec::new();
    let mut calculados: BTreeMap<&str, Result<Vec<usize>, String>> = BTreeMap::new();
    let mut saida: Vec<PedidoPrancha> = Vec::new();
    for p in &registro.pranchas {
        let mut mostrados: BTreeSet<usize> = BTreeSet::new();
        for nome in &p.cortes {
            let r = calculados.entry(nome.as_str()).or_insert_with(|| {
                match cortes.iter().find(|c| c.nome == *nome) {
                    Some(c) => conjuntos_mostrados(c, &conjuntos)
                        .map_err(|m| format!("o corte {nome}: {m}")),
                    None => Err(format!("o corte {nome} não existe mais")),
                }
            });
            match r {
                Ok(v) => mostrados.extend(v.iter().copied()),
                Err(m) => avisos.push(format!("prancha {}: {m}", p.nome)),
            }
        }
        let sem_barra: Vec<u32> = if p.avulsas {
            lista
                .posicoes
                .iter()
                .filter(|q| q.eixos.is_empty())
                .map(|q| q.pos)
                .collect()
        } else {
            Vec::new()
        };
        saida.push(PedidoPrancha {
            nome: p.nome.clone(),
            mostrados: mostrados.into_iter().collect(),
            contam: da_peca.get(&p.nome).cloned(),
            sem_barra,
        });
    }
    (saida, avisos)
}

/// `pedidos_com_pecas` sem prancha de peça.
#[cfg(test)]
pub(crate) fn pedidos(
    registro: &RegistroPranchas,
    cortes: &[CorteGravado],
    lista: &ListaDeFerros,
) -> (Vec<PedidoPrancha>, Vec<String>) {
    pedidos_com_pecas(registro, cortes, lista, &BTreeMap::new())
}

/// `detalhes_com_pos_da_peca` sem prancha de peça.
#[cfg(test)]
fn detalhes_com_pos(
    corte: &CorteGravado,
    lista: &ListaDeFerros,
    conjuntos: &[ConjuntoBarras],
) -> Result<Vec<(u32, DetalheDoCorte)>, String> {
    detalhes_com_pos_da_peca(corte, lista, conjuntos, None)
}

/// Detalhes do corte com o número da posição de cada um, por ordem de posição. Com `da_peca` (conjuntos de uma
/// peça), só os elementos desses conjuntos geram detalhe: a posição usa o primeiro deles.
fn detalhes_com_pos_da_peca(
    corte: &CorteGravado,
    lista: &ListaDeFerros,
    conjuntos: &[ConjuntoBarras],
    da_peca: Option<&[usize]>,
) -> Result<Vec<(u32, DetalheDoCorte)>, String> {
    let plano = plano_de_corte(corte)?;
    let elementos = cortar(conjuntos, &plano);
    let mut feitos: BTreeMap<u32, DetalheDoCorte> = BTreeMap::new();
    for el in &elementos {
        if da_peca.is_some_and(|peca| !peca.contains(&el.indice)) {
            continue;
        }
        if feitos.contains_key(&el.pos) {
            continue;
        }
        let Some(posicao) = lista.posicoes.iter().find(|p| p.pos == el.pos) else {
            continue;
        };
        let Ok(croqui) = croqui_do_conjunto_no_corte(lista, el.indice, &plano) else {
            continue;
        };
        let diametro_cm = posicao
            .bitola_modelo
            .unwrap_or(posicao.bitola)
            .diametro_cm();
        let espacamento = el.espacamento_cm.map(|e| e.round().max(0.0) as u32);
        let mut etiqueta =
            formatar_etiqueta_detalhe(el.pos, posicao.bitola, espacamento, el.c_unt_cm);
        if posicao.c_unt_modelo_cm.is_some_and(|m| m != el.c_unt_cm) {
            etiqueta.push_str(" (VAR.)");
        }
        feitos.insert(
            el.pos,
            DetalheDoCorte {
                croqui,
                diametro_cm,
                etiqueta,
            },
        );
    }
    Ok(feitos.into_iter().collect())
}

/// Caixa de uma entidade do desenho, `[x0, y0, x1, y1]`; `None` se o tipo não tem caixa aqui. Hachura: os
/// arcos do contorno; círculo; polilinha pelos vértices; linha; texto pelo retângulo da inserção (largura
/// `0,9 · altura · letras`, de `−0,3 · altura` a `+altura`, girado pela rotação).
#[must_use]
pub(crate) fn caixa_da_entidade(e: &EntityType) -> Option<[f64; 4]> {
    match e {
        EntityType::Hatch(h) => {
            let pontos: Vec<[f64; 2]> = h
                .paths
                .iter()
                .flat_map(|caminho| caminho.edges.iter())
                .filter_map(|borda| match borda {
                    BoundaryEdge::CircularArc(arco) => Some([
                        [arco.center.x - arco.radius, arco.center.y - arco.radius],
                        [arco.center.x + arco.radius, arco.center.y + arco.radius],
                    ]),
                    _ => None,
                })
                .flatten()
                .collect();
            caixa_de_pontos(&pontos)
        }
        EntityType::Circle(c) => caixa_de_pontos(&[
            [c.center.x - c.radius, c.center.y - c.radius],
            [c.center.x + c.radius, c.center.y + c.radius],
        ]),
        EntityType::LwPolyline(p) => {
            let pontos: Vec<[f64; 2]> = p
                .vertices
                .iter()
                .map(|v| [v.location.x, v.location.y])
                .collect();
            caixa_de_pontos(&pontos)
        }
        EntityType::Line(l) => caixa_de_pontos(&[[l.start.x, l.start.y], [l.end.x, l.end.y]]),
        EntityType::Text(t) => caixa_de_texto(t),
        _ => None,
    }
}

/// Retângulo que envolve os pontos; `None` se não há ponto.
fn caixa_de_pontos(pontos: &[[f64; 2]]) -> Option<[f64; 4]> {
    let primeiro = pontos.first()?;
    let inicial = [primeiro[0], primeiro[1], primeiro[0], primeiro[1]];
    Some(pontos.iter().fold(inicial, |c, p| {
        [
            c[0].min(p[0]),
            c[1].min(p[1]),
            c[2].max(p[0]),
            c[3].max(p[1]),
        ]
    }))
}

/// Retângulo do texto: os quatro cantos girados pela rotação, em volta da inserção.
fn caixa_de_texto(t: &Text) -> Option<[f64; 4]> {
    let altura = t.height;
    let largura = FATOR_LETRA_TEXTO * altura * t.value.chars().count() as f64;
    let (seno, cosseno) = t.rotation.sin_cos();
    let [ix, iy] = [t.insertion_point.x, t.insertion_point.y];
    let cantos_locais = [
        (0.0, -DESCIDA_TEXTO * altura),
        (largura, -DESCIDA_TEXTO * altura),
        (largura, altura),
        (0.0, altura),
    ];
    let pontos: Vec<[f64; 2]> = cantos_locais
        .iter()
        .map(|(x, y)| [ix + x * cosseno - y * seno, iy + x * seno + y * cosseno])
        .collect();
    caixa_de_pontos(&pontos)
}

/// Um corte preparado: o pedido de folha e o que é preciso para pôr no papel.
struct Preparado {
    nome: String,
    /// Caixa do desenho em (u, v), em metros.
    caixa_uv: Caixa,
    /// Centro da caixa do corte no modelo.
    alvo_modelo: [f64; 2],
    /// Denominador da escala do corte.
    escala: f64,
    /// Número da posição de cada detalhe (mesma ordem de `pedido.detalhes`).
    posicoes: Vec<u32>,
    pedido: CorteParaFolha,
    janela: Option<JanelaMovida>,
}

/// Escala até a qual um corte com várias opções é escolhido (1:50): acima dela, o formato não serve.
const ESCALA_SERVE: f64 = 50.0;

/// Uma escala possível de um corte: denominador, caixa no desenho e origem da caixa (em metros de modelo).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OpcaoDoCorte {
    pub escala: f64,
    pub caixa_desenho: [f64; 4],
    pub origem_caixa: [f64; 2],
}

/// Um corte com as escalas em que ele pode sair (uma por opção).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CorteComOpcoes {
    pub corte: CorteGravado,
    pub opcoes: Vec<OpcaoDoCorte>,
}

/// Folha escolhida para a prancha: o formato e a escala de cada corte, na ordem dos cortes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FolhaEscolhida {
    pub formato: FormatoFolha,
    pub escalas: Vec<f64>,
}

/// Nome do formato, como vai nas mensagens e na linha `P`.
const fn nome_do_formato(formato: FormatoFolha) -> &'static str {
    match formato {
        FormatoFolha::A1 => "A1",
        FormatoFolha::A2 => "A2",
        FormatoFolha::A3 => "A3",
    }
}

/// Caixa do desenho em (u, v), em metros: a caixa do modelo deslocada da inserção do corte até a origem da caixa.
fn caixa_uv_da_opcao(corte: &CorteGravado, caixa: [f64; 4], origem: [f64; 2]) -> Caixa {
    let deslocamento = [origem[0] - corte.insercao[0], origem[1] - corte.insercao[1]];
    let a = [caixa[0] + deslocamento[0], caixa[1] + deslocamento[1]];
    let b = [caixa[2] + deslocamento[0], caixa[3] + deslocamento[1]];
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[0].max(b[0]),
        a[1].max(b[1]),
    ]
}

/// Número com até 3 casas, sem zeros à direita, vírgula decimal.
fn numero(valor: f64) -> String {
    let texto = format!("{valor:.3}");
    let texto = texto.trim_end_matches('0').trim_end_matches('.');
    texto.replace('.', ",")
}

/// `preparar_da_peca` sem prancha de peça.
#[cfg(test)]
fn preparar(
    c: &CorteDaPrancha,
    lista: &ListaDeFerros,
    conjuntos: &[ConjuntoBarras],
) -> Result<Preparado, String> {
    preparar_da_peca(c, lista, conjuntos, None)
}

/// Prepara um corte: detalhes, caixa em (u, v) e uma opção de escala (a do corte).
fn preparar_da_peca(
    c: &CorteDaPrancha,
    lista: &ListaDeFerros,
    conjuntos: &[ConjuntoBarras],
    da_peca: Option<&[usize]>,
) -> Result<Preparado, String> {
    let nome = c.corte.nome.clone();
    let [x0, y0, x1, y1] = c.caixa_desenho;
    let finitos = [x0, y0, x1, y1, c.origem_caixa[0], c.origem_caixa[1]]
        .iter()
        .all(|v| v.is_finite());
    if !finitos || (x1 - x0 <= 0.0 && y1 - y0 <= 0.0) {
        return Err(format!("o corte {nome}: caixa do desenho inválida"));
    }
    let com_pos = detalhes_com_pos_da_peca(&c.corte, lista, conjuntos, da_peca)
        .map_err(|m| format!("o corte {nome}: {m}"))?;
    let caixa_uv = caixa_uv_da_opcao(&c.corte, c.caixa_desenho, c.origem_caixa);
    let (posicoes, detalhes): (Vec<u32>, Vec<DetalheDoCorte>) = com_pos.into_iter().unzip();
    let pedido = CorteParaFolha {
        titulo: String::new(),
        opcoes: vec![OpcaoEscala {
            denominador: c.corte.escala,
            caixa_m: caixa_uv,
        }],
        detalhes,
    };
    Ok(Preparado {
        nome,
        caixa_uv,
        alvo_modelo: [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
        escala: c.corte.escala,
        posicoes,
        pedido,
        janela: c.janela_movida,
    })
}

/// Um corte posto no papel: peças, viewport e o bloco (área que ocupa).
struct Posto {
    pecas: Vec<PecaPapel>,
    janela: JanelaDaFolha,
    bloco: Caixa,
    aviso: Option<String>,
}

/// Põe o corte `cn` (da folha) no papel, andado por `d` em mm.
fn posto(cn: &CorteNaFolha, p: &Preparado, d: [f64; 2]) -> Posto {
    let g = 1000.0 / cn.denominador;
    let c = cn.centro_uv_m;
    let jc = [
        (cn.janela_mm[0] + cn.janela_mm[2]) / 2.0 + d[0],
        (cn.janela_mm[1] + cn.janela_mm[3]) / 2.0 + d[1],
    ];
    let origem = [jc[0] - c[0] * g, jc[1] - c[1] * g];
    let no_papel = |uv: [f64; 2]| [origem[0] + uv[0] * g, origem[1] + uv[1] * g];
    let cantos = [
        no_papel([p.caixa_uv[0], p.caixa_uv[1]]),
        no_papel([p.caixa_uv[2], p.caixa_uv[3]]),
    ];
    let x0 = cantos[0][0].min(cantos[1][0]);
    let x1 = cantos[0][0].max(cantos[1][0]);
    let y0 = cantos[0][1].min(cantos[1][1]);
    let y1 = cantos[0][1].max(cantos[1][1]);
    let centro = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
    let tamanho = [
        x1 - x0 + 2.0 * MARGEM_JANELA_MM,
        y1 - y0 + 2.0 * MARGEM_JANELA_MM,
    ];
    let janela = JanelaDaFolha {
        corte: p.nome.clone(),
        centro_mm: centro,
        tamanho_mm: tamanho,
        alvo_modelo: p.alvo_modelo,
        altura_vista_m: tamanho[1] * cn.denominador / 1000.0,
    };
    let mut pecas: Vec<PecaPapel> = Vec::new();
    pecas.push(texto_papel(
        &cn.legenda,
        [
            cn.legenda.ponto[0] + d[0] + FOLGA_LEGENDA_MM,
            cn.legenda.ponto[1] + d[1],
        ],
        C_TEXTO,
    ));
    for dp in &cn.detalhes {
        let pontos: Vec<[f64; 2]> = dp
            .pontos
            .iter()
            .map(|q| [origem[0] + q[0], origem[1] + q[1]])
            .collect();
        if pontos.len() >= 2 {
            pecas.push(PecaPapel {
                camada: C_BARRA,
                forma: FormaPapel::Polilinha {
                    pontos,
                    fechada: false,
                },
            });
        }
        for t in &dp.textos {
            let ponto = [origem[0] + t.ponto[0], origem[1] + t.ponto[1]];
            pecas.push(texto_papel(t, ponto, C_TEXTO));
        }
    }
    let bloco = [
        cn.bloco_mm[0] + d[0],
        cn.bloco_mm[1] + d[1],
        cn.bloco_mm[2] + d[0],
        cn.bloco_mm[3] + d[1],
    ];
    let aviso = if cn.detalhes_fora.is_empty() {
        None
    } else {
        let lista: Vec<String> = cn
            .detalhes_fora
            .iter()
            .filter_map(|i| p.posicoes.get(*i))
            .map(|n| format!("N{n}"))
            .collect();
        Some(format!(
            "corte {}: {} não couberam embaixo do corte; estão na tabela de dobra",
            p.nome,
            lista.join(", ")
        ))
    };
    Posto {
        pecas,
        janela,
        bloco,
        aviso,
    }
}

/// Texto no papel, com a camada dada e o estilo da prancha.
fn texto_papel(t: &TextoFolha, ponto: [f64; 2], camada: &'static str) -> PecaPapel {
    let ancora = match t.ancora {
        AncoraTexto::Centro => Ancora::MeioCentro,
        AncoraTexto::Esquerda => Ancora::MeioEsquerda,
    };
    PecaPapel {
        camada,
        forma: FormaPapel::Texto {
            ponto,
            altura: t.altura_mm,
            angulo: t.angulo_rad,
            valor: t.texto.clone(),
            estilo: Estilo::Prancha,
            ancora,
        },
    }
}

/// Peças de uma tabela no papel: linhas, textos e croquis.
fn pecas_da_tabela(t: &TabelaNaFolha) -> Vec<PecaPapel> {
    let mut pecas: Vec<PecaPapel> = Vec::new();
    for [a, b] in &t.linhas {
        pecas.push(PecaPapel {
            camada: C_TABELA,
            forma: FormaPapel::Linha(*a, *b),
        });
    }
    for texto in &t.textos {
        pecas.push(texto_papel(texto, texto.ponto, C_TEXTO));
    }
    for barra in &t.barras {
        pecas.push(PecaPapel {
            camada: C_BARRA,
            forma: FormaPapel::Polilinha {
                pontos: barra.clone(),
                fechada: false,
            },
        });
    }
    pecas
}

/// Mensagem para o usuário de um erro do arranjo, com o nome do corte (e a etiqueta, no detalhe).
fn erro_folha(e: &ErroFolha, cortes: &[&Preparado], formato: FormatoFolha) -> String {
    let nome = |i: usize| {
        cortes
            .get(i)
            .map_or_else(|| "?".to_owned(), |p| p.nome.clone())
    };
    match e {
        ErroFolha::CorteInvalido(i) => format!("corte {} inválido: escala ou caixa", nome(*i)),
        ErroFolha::DetalheInvalido { corte, detalhe } => {
            let etiqueta = cortes
                .get(*corte)
                .and_then(|p| p.pedido.detalhes.get(*detalhe))
                .map_or_else(String::new, |d| d.etiqueta.clone());
            format!("corte {}: detalhe {etiqueta} inválido", nome(*corte))
        }
        ErroFolha::NaoCabe {
            corte,
            largura_mm,
            altura_mm,
        } => {
            let escala = cortes.get(*corte).map_or(0.0, |p| p.escala);
            format!(
                "o corte {} não cabe na folha {} em 1:{} (precisa de {largura_mm:.0} × {altura_mm:.0} mm){}",
                nome(*corte),
                nome_do_formato(formato),
                numero(escala),
                sufixo_de_corte(formato)
            )
        }
        outro => outro.to_string(),
    }
}

/// Texto de uma folha: `1 : N` se os cortes da prancha têm a mesma escala, `INDICADA` se não, vazio sem cortes.
fn escala_da_prancha(preparados: &[Preparado]) -> String {
    let escalas: Vec<String> = preparados.iter().map(|p| numero(p.escala)).collect();
    match escalas.first() {
        None => String::new(),
        Some(primeira) => {
            if escalas.iter().all(|e| e == primeira) {
                format!("1 : {primeira}")
            } else {
                "INDICADA".to_owned()
            }
        }
    }
}

/// Monta a prancha `indice`: folhas com cortes, viewports, tabelas e selo, e os avisos. `da_peca` são os conjuntos
/// da peça (prancha de peça) ou `None`.
///
/// # Errors
/// Prancha inexistente, tabelas (`tabelas_da_prancha`), arranjo (corte que não cabe, dados inválidos).
pub(crate) fn montar_prancha_com(
    registro: &RegistroPranchas,
    indice: usize,
    cortes: &[CorteDaPrancha],
    lista: &ListaDeFerros,
    aco: &AcoDasPranchas,
    perda: f64,
    da_peca: Option<&[usize]>,
) -> Result<PranchaMontada, String> {
    let prancha = registro
        .pranchas
        .get(indice)
        .ok_or_else(|| format!("prancha {indice} não existe"))?;
    let formato = prancha.formato;
    let tab = tabelas_da_prancha(lista, aco, indice, perda).map_err(|e| e.to_string())?;
    let mut avisos: Vec<String> = tab.avisos;
    let conjuntos = conjuntos_da_lista(lista);

    let mut preparados: Vec<Preparado> = Vec::new();
    let mut vistos: BTreeSet<&str> = BTreeSet::new();
    for nome in &prancha.cortes {
        if !vistos.insert(nome.as_str()) {
            continue;
        }
        let Some(c) = cortes.iter().find(|c| c.corte.nome == *nome) else {
            avisos.push(format!(
                "prancha {}: o corte {nome} não existe mais",
                prancha.nome
            ));
            continue;
        };
        match preparar_da_peca(c, lista, &conjuntos, da_peca) {
            Ok(p) => preparados.push(p),
            Err(m) => avisos.push(format!("prancha {}: {m}", prancha.nome)),
        }
    }

    // Cortes movidos: cada um sozinho na folha, e o bloco andado para o centro pedido.
    let mut movidos: Vec<(usize, Posto)> = Vec::new();
    for p in preparados.iter().filter(|p| p.janela.is_some()) {
        let Some(mov) = p.janela else {
            continue;
        };
        let sozinho = PedidoFolha {
            formato,
            cortes: vec![p.pedido.clone()],
            tabelas: Vec::new(),
            ocupado: Vec::new(),
        };
        let folhas = arranjar_folhas(&sozinho).map_err(|e| erro_folha(&e, &[p], formato))?;
        let cn = folhas
            .first()
            .and_then(|f| f.cortes.first())
            .ok_or_else(|| format!("o corte {} não cabe na folha", p.nome))?;
        let base = posto(cn, p, [0.0, 0.0]);
        let d = [
            mov.centro_mm[0] - base.janela.centro_mm[0],
            mov.centro_mm[1] - base.janela.centro_mm[1],
        ];
        movidos.push((mov.folha, posto(cn, p, d)));
    }

    // Cortes fixos e tabelas, arranjados em volta dos blocos movidos.
    let fixos: Vec<&Preparado> = preparados.iter().filter(|p| p.janela.is_none()).collect();
    let pedido = PedidoFolha {
        formato,
        cortes: fixos.iter().map(|p| p.pedido.clone()).collect(),
        tabelas: tab.tabelas,
        ocupado: movidos
            .iter()
            .map(|(folha, pst)| AreaOcupada {
                folha: *folha,
                caixa_mm: pst.bloco,
            })
            .collect(),
    };
    let folhas = arranjar_folhas(&pedido).map_err(|e| erro_folha(&e, &fixos, formato))?;

    let mut montadas: Vec<FolhaMontada> = Vec::new();
    for f in &folhas {
        let mut saida = FolhaMontada::default();
        for cn in &f.cortes {
            let Some(p) = fixos.get(cn.corte) else {
                continue;
            };
            let pst = posto(cn, p, [0.0, 0.0]);
            saida.pecas.extend(pst.pecas);
            saida.janelas.push(pst.janela);
            avisos.extend(pst.aviso);
        }
        for t in &f.tabelas {
            saida.pecas.extend(pecas_da_tabela(t));
        }
        montadas.push(saida);
    }
    for (folha, pst) in movidos {
        while montadas.len() <= folha {
            montadas.push(FolhaMontada::default());
        }
        if let Some(alvo) = montadas.get_mut(folha) {
            alvo.pecas.extend(pst.pecas);
            alvo.janelas.push(pst.janela);
        }
        avisos.extend(pst.aviso);
    }
    if montadas.is_empty() {
        montadas.push(FolhaMontada::default());
    }

    let escala = escala_da_prancha(&preparados);
    let total = montadas.len();
    for (k, f) in montadas.iter_mut().enumerate() {
        let (selo, avisos_selo) = desenhar_selo(&DadosSelo {
            obra: &registro.obra,
            prancha,
            escala: &escala,
            folha: k,
            total,
        });
        f.pecas.extend(selo);
        avisos.extend(avisos_selo);
    }
    Ok(PranchaMontada {
        folhas: montadas,
        avisos,
    })
}

/// `montar_prancha_com` sem prancha de peça.
///
/// # Errors
/// O que `montar_prancha_com` recusa.
#[cfg(test)]
pub(crate) fn montar_prancha(
    registro: &RegistroPranchas,
    indice: usize,
    cortes: &[CorteDaPrancha],
    lista: &ListaDeFerros,
    aco: &AcoDasPranchas,
    perda: f64,
) -> Result<PranchaMontada, String> {
    montar_prancha_com(registro, indice, cortes, lista, aco, perda, None)
}

/// Os cortes de uma prancha com todas as escalas de cada um (a prancha em `formatos`); cada folha candidata é
/// arranjada com as tabelas reais da prancha. Um formato serve se sai uma folha só, nenhum detalhe fica de fora e,
/// nos cortes com mais de uma escala, a escolhida é até 1:50. Devolve o primeiro que serve; se nenhum serve, o último
/// da lista (se arranja).
///
/// # Errors
/// Prancha inexistente, tabelas, detalhe que não se lê, e o erro do último formato quando ele não arranja (corte que
/// não cabe em nenhuma escala com a folha dele: «escolha uma folha maior»).
#[allow(clippy::too_many_arguments)] // oito partes do pedido, sem struct só para isto
pub(crate) fn escolher_folha_com(
    registro: &RegistroPranchas,
    indice: usize,
    formatos: &[FormatoFolha],
    cortes: &[CorteComOpcoes],
    lista: &ListaDeFerros,
    aco: &AcoDasPranchas,
    da_peca: Option<&[usize]>,
    perda: f64,
    pela_janela: bool,
) -> Result<FolhaEscolhida, String> {
    if indice >= registro.pranchas.len() {
        return Err(format!("prancha {indice} não existe"));
    }
    if formatos.is_empty() {
        return Err("nenhum formato de folha para escolher".to_owned());
    }
    let tab = tabelas_da_prancha(lista, aco, indice, perda).map_err(|e| e.to_string())?;
    let conjuntos = conjuntos_da_lista(lista);
    // Os detalhes não dependem da escala: saem uma vez por corte.
    let mut detalhes: Vec<Vec<DetalheDoCorte>> = Vec::new();
    for c in cortes {
        let com_pos = detalhes_com_pos_da_peca(&c.corte, lista, &conjuntos, da_peca)
            .map_err(|m| format!("o corte {}: {m}", c.corte.nome))?;
        detalhes.push(com_pos.into_iter().map(|(_, d)| d).collect());
    }
    let mut ultimo: Option<(FormatoFolha, Result<Vec<Folha>, ErroFolha>)> = None;
    for &formato in formatos {
        let pedido = PedidoFolha {
            formato,
            cortes: cortes
                .iter()
                .zip(detalhes.iter())
                .map(|(c, det)| CorteParaFolha {
                    titulo: String::new(),
                    opcoes: c
                        .opcoes
                        .iter()
                        .map(|o| OpcaoEscala {
                            denominador: o.escala,
                            caixa_m: caixa_uv_da_opcao(&c.corte, o.caixa_desenho, o.origem_caixa),
                        })
                        .collect(),
                    detalhes: det.clone(),
                })
                .collect(),
            tabelas: tab.tabelas.clone(),
            ocupado: Vec::new(),
        };
        let arranjo = arranjar_folhas(&pedido);
        if let Ok(folhas) = &arranjo
            && serve(folhas, cortes)
        {
            return escolhida(formato, folhas, cortes.len());
        }
        ultimo = Some((formato, arranjo));
    }
    let Some((formato, arranjo)) = ultimo else {
        return Err("nenhum formato de folha para escolher".to_owned());
    };
    match arranjo {
        Ok(folhas) => escolhida(formato, &folhas, cortes.len()),
        Err(e) => Err(erro_da_escolha(&e, cortes, formato, pela_janela)),
    }
}

/// [`escolher_folha_com`] para quem escolhe pelos cortes (sem escala da janela).
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn escolher_folha(
    registro: &RegistroPranchas,
    indice: usize,
    formatos: &[FormatoFolha],
    cortes: &[CorteComOpcoes],
    lista: &ListaDeFerros,
    aco: &AcoDasPranchas,
    da_peca: Option<&[usize]>,
    perda: f64,
) -> Result<FolhaEscolhida, String> {
    escolher_folha_com(
        registro, indice, formatos, cortes, lista, aco, da_peca, perda, false,
    )
}

/// `true` se o arranjo é uma folha só, sem detalhe de fora, e cada corte com mais de uma escala sai até 1:50.
fn serve(folhas: &[Folha], cortes: &[CorteComOpcoes]) -> bool {
    let [folha] = folhas else {
        return false;
    };
    folha.cortes.len() == cortes.len()
        && folha.cortes.iter().all(|cn| {
            let com_escolha = cortes.get(cn.corte).is_some_and(|c| c.opcoes.len() > 1);
            cn.detalhes_fora.is_empty() && (!com_escolha || cn.denominador <= ESCALA_SERVE)
        })
}

/// Formato escolhido e a escala de cada corte (na ordem dos cortes). `None` se algum corte não foi posto.
fn escolhida(formato: FormatoFolha, folhas: &[Folha], n: usize) -> Result<FolhaEscolhida, String> {
    let mut escalas: Vec<Option<f64>> = vec![None; n];
    for cn in folhas.iter().flat_map(|f| f.cortes.iter()) {
        if let Some(slot) = escalas.get_mut(cn.corte) {
            *slot = Some(cn.denominador);
        }
    }
    let escalas: Vec<f64> = escalas
        .into_iter()
        .collect::<Option<Vec<f64>>>()
        .ok_or_else(|| "algum corte não foi posto na folha".to_owned())?;
    Ok(FolhaEscolhida { formato, escalas })
}

/// Fim da frase de um corte que não cabe na folha (m4): mais uma escala menor e, se há, a folha maior.
fn sufixo_de_corte(formato: FormatoFolha) -> &'static str {
    match formato {
        FormatoFolha::A1 => "; faça outro corte com escala menor",
        FormatoFolha::A2 => "; faça outro corte com escala menor ou use a folha A1",
        FormatoFolha::A3 => "; faça outro corte com escala menor ou use a folha A2 ou A1",
    }
}

/// Mensagem do erro do arranjo de uma escolha (m4). Pela janela (`pela_janela`), a escala é a da janela: uma opção só
/// pede escala menor, folha maior ou Automático (a folha A1 não tem maior: só escala menor ou Automático, e em 1:100
/// só fazer à mão). Pelos cortes, a escala é a do corte: a frase é a de [`ErroFolha`] («faça outro corte com escala
/// menor», com a folha maior quando há).
fn erro_da_escolha(
    e: &ErroFolha,
    cortes: &[CorteComOpcoes],
    formato: FormatoFolha,
    pela_janela: bool,
) -> String {
    let nome = |i: usize| {
        cortes
            .get(i)
            .map_or_else(|| "?".to_owned(), |c| c.corte.nome.clone())
    };
    match e {
        ErroFolha::NaoCabe {
            corte,
            largura_mm,
            altura_mm,
        } if !pela_janela => {
            let escala = cortes
                .get(*corte)
                .and_then(|c| c.opcoes.first())
                .map_or(0.0, |o| o.escala);
            format!(
                "o corte {} não cabe na folha {} em 1:{} (precisa de {largura_mm:.0} × {altura_mm:.0} mm){}",
                nome(*corte),
                nome_do_formato(formato),
                numero(escala),
                sufixo_de_corte(formato)
            )
        }
        ErroFolha::NaoCabe { corte, .. } => {
            let nome_corte = nome(*corte);
            let fixa = cortes
                .get(*corte)
                .filter(|c| c.opcoes.len() == 1)
                .and_then(|c| c.opcoes.first());
            if let Some(unica) = fixa {
                let em_cem = (unica.escala - 100.0).abs() < 0.5;
                if formato == FormatoFolha::A1 && em_cem {
                    return format!(
                        "o corte {nome_corte} não cabe nem em 1:100 na folha A1; faça os cortes à mão com TRS_ARMADURACORTE"
                    );
                }
                if formato == FormatoFolha::A1 {
                    return format!(
                        "o corte {nome_corte} não cabe na folha A1 em 1:{}; escolha uma escala menor ou Automática",
                        numero(unica.escala)
                    );
                }
                if em_cem {
                    return format!(
                        "o corte {nome_corte} não cabe na folha {} nem em 1:100; escolha uma folha maior ou Automático",
                        nome_do_formato(formato)
                    );
                }
                return format!(
                    "o corte {nome_corte} não cabe na folha {} em 1:{}; escolha uma escala menor, uma folha maior ou Automático",
                    nome_do_formato(formato),
                    numero(unica.escala)
                );
            }
            // Automático: a maior folha (A1) com as escalas; não há folha maior, só fazer à mão.
            if formato == FormatoFolha::A1 {
                return format!(
                    "o corte {nome_corte} não cabe nem em 1:100 na folha A1; faça os cortes à mão com TRS_ARMADURACORTE"
                );
            }
            let menor = cortes
                .get(*corte)
                .and_then(|c| c.opcoes.iter().map(|o| o.escala).max_by(f64::total_cmp))
                .unwrap_or(0.0);
            format!(
                "o corte {nome_corte} não cabe na folha {} nem em 1:{}; escolha uma folha maior",
                nome_do_formato(formato),
                numero(menor)
            )
        }
        ErroFolha::CorteInvalido(i) => format!("corte {} inválido: escala ou caixa", nome(*i)),
        ErroFolha::DetalheInvalido { corte, detalhe } => {
            format!("corte {}: detalhe {detalhe} inválido", nome(*corte))
        }
        outro => outro.to_string(),
    }
}

/// Linhas de uma prancha (posição, quantidade, nomes das pranchas do «ver», barras sem prancha), para comparar.
type LinhaPorNome = (u32, u32, Vec<String>, u32);

/// Linhas da prancha com o `ver` pelos nomes das pranchas de `acoes`.
fn linhas_por_nome(
    acoes: &AcoDasPranchas,
    p: &aco_lista::prancha::AcoDaPrancha,
) -> Vec<LinhaPorNome> {
    p.linhas
        .iter()
        .map(|l| {
            let ver: Vec<String> = l
                .ver
                .iter()
                .filter_map(|i| acoes.pranchas.get(*i).map(|q| q.nome.clone()))
                .collect();
            (l.pos, l.quantidade, ver, l.barras_sem_prancha)
        })
        .collect()
}

/// Nomes das pranchas que estão nos dois conjuntos e cuja lista ou linhas mudaram, fora as de `exceto`.
#[must_use]
pub(crate) fn outras_que_mudam(
    antes: &AcoDasPranchas,
    depois: &AcoDasPranchas,
    exceto: &[String],
) -> Vec<String> {
    let mut nomes: Vec<String> = Vec::new();
    for dep in &depois.pranchas {
        if exceto.contains(&dep.nome) {
            continue;
        }
        let Some(ant) = antes.pranchas.iter().find(|p| p.nome == dep.nome) else {
            continue;
        };
        if ant.lista != dep.lista || linhas_por_nome(antes, ant) != linhas_por_nome(depois, dep) {
            nomes.push(dep.nome.clone());
        }
    }
    nomes
}

#[cfg(test)]
mod testes;

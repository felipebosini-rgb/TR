//! Tabelas da folha: tabela de dobra, quadro de ferros, resumo, e as tabelas de uma prancha.
//!
//! Regras (espelham `prototipo/folha.py`, seções «tabelas» e «colunas»):
//! - Coluna de tabelas com 120 mm de largura. Linha de texto de 5 mm; no máximo 4 linhas por célula.
//! - Tabela de dobra: duas células de 60 mm por linha, com o croqui de cada barra (cota inteira, em
//!   cm). Barra sem desenho sai com o motivo escrito na célula. Motivo com mais de 4 linhas, ou a lista
//!   «cotas …» com mais de 2, é cortado com «…» e a prancha ganha o aviso `N{pos}: texto cortado na
//!   tabela de dobra; {texto inteiro}`.
//! - Croqui sem cota: a célula leva a barra sem cota e a lista «cotas …» embaixo; se o croqui sem cota
//!   também não couber, sai «sem desenho» no lugar do desenho.
//! - Etiqueta da dobra com `(VAR.)` quando o comprimento foi ajustado (`c_unt_modelo_cm` diferente de
//!   `c_unt_cm`).
//! - OBS do quadro: «N barras sem prancha» antes do «ver prancha …».
//! - Quadro de ferros: POS., BIT., QUANT., C.UNT., C.Tot. e OBS. (OBS com até 4 linhas, a última
//!   termina em «…»).
//! - Resumo: aço, diâmetro, total com perda (m) e peso (kg), e a linha TOTAL.
//! - Ordem na prancha: dobra, quadro, resumo. Tabela sem corpo não é desenhada.
//! - Tabelas são empilhadas em colunas de altura da área útil; a tabela de resumo só se parte se não
//!   couber inteira.
//! - Colunas na folha: lidas da esquerda para a direita e encostadas à margem direita; coluna que não
//!   cabe na folha vai à seguinte; folha nova sem coluna é `TabelaNaoCabe`.

use civil_base::tol;

use super::ErroFolha;
use super::celula::{CroquiNaCelula, croqui_na_celula, lista_cotas};
use super::texto::{
    ALTURA_TEXTO_MM, AncoraTexto, MAX_LINHAS, TextoFolha, caber, quebrar, quebrar_marcando, texto,
};
use crate::croqui::{Croqui, croqui_da_posicao};
use crate::{ListaDeFerros, formatar_etiqueta_detalhe};

use crate::prancha::AcoDasPranchas;

/// Largura de uma coluna de tabelas, em mm (igual à soma das colunas do quadro e do resumo).
pub(super) const LARG: f64 = 120.0;
/// Espaço horizontal entre colunas de tabelas, em mm.
pub(super) const GAP_COL: f64 = 5.0;
/// Espaço vertical entre tabelas na mesma coluna, em mm.
pub(super) const GAP_TAB: f64 = 5.0;
/// Altura de uma linha de texto da tabela, em mm.
const LIN: f64 = 5.0;
/// Recuo do texto dentro da célula, em mm.
const PAD: f64 = 1.0;
/// Largura de uma célula da tabela de dobra, em mm.
const CEL_L: f64 = 60.0;
/// Altura de uma linha da tabela de dobra (um croqui), em mm.
const CEL_A: f64 = 28.0;
/// Altura da faixa do nome da barra na tabela de dobra, em mm.
const CAB: f64 = 6.0;
/// Largura das colunas do quadro de ferros, em mm (soma 120).
const COL_Q: [f64; 6] = [15.0, 13.0, 17.0, 17.0, 20.0, 38.0];
/// Largura da coluna OBS do quadro, em mm.
const LARG_OBS: f64 = 38.0;
/// Largura das colunas do resumo, em mm (soma 120).
const COL_R: [f64; 4] = [20.0, 28.0, 34.0, 38.0];
/// Largura, em mm, do croqui dentro da célula da dobra.
const LARG_CROQUI: f64 = CEL_L - 6.0;
/// Altura, em mm, do croqui dentro da célula da dobra (descontada a faixa e as folgas).
const ALT_CROQUI: f64 = CEL_A - CAB - 2.0 * PAD;

/// Uma linha de tabela: altura, divisórias (x), textos e polilinhas (croquis), em coordenadas da linha.
/// `titulo` marca a linha do título da tabela (é a única com faixa de 6 mm).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Linha {
    /// Altura da linha, em mm.
    pub h: f64,
    /// Posição x das divisórias internas, em mm, a partir da borda esquerda da tabela.
    pub v: Vec<f64>,
    /// Textos da linha, com y contado do topo da linha (negativo para baixo).
    pub textos: Vec<TextoFolha>,
    /// Polilinhas (croquis) da linha.
    pub polis: Vec<Vec<[f64; 2]>>,
    /// Verdadeiro para a linha do título.
    pub titulo: bool,
}

/// Tabela pronta para a folha: título, linhas de cabeçalho e de corpo, e se pode ser cortada.
#[derive(Debug, Clone, PartialEq)]
pub struct Tabela {
    /// Título da tabela (sai na faixa do topo).
    pub(super) titulo: String,
    /// Linhas de cabeçalho (repetidas quando a tabela continua em outra coluna).
    pub(super) cabecalho: Vec<Linha>,
    /// Linhas de corpo, na ordem.
    pub(super) corpo: Vec<Linha>,
    /// Verdadeiro se a tabela inteira deve caber na mesma coluna (o resumo).
    pub(super) inteira: bool,
}

/// Barra da tabela de dobra: etiqueta da posição e o croqui, ou o motivo de não haver croqui.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemDobra {
    /// Etiqueta, por exemplo `N96 Ø12.5 mm C/15 cm C=500 cm`.
    pub etiqueta: String,
    /// Croqui da barra, ou o texto do motivo de não haver croqui (vai na célula).
    pub croqui: Result<Croqui, String>,
}

/// Tabelas de uma prancha, na ordem (dobra, quadro, resumo), e os avisos dos croquis.
#[derive(Debug, Clone, PartialEq)]
pub struct TabelasDaPrancha {
    /// Tabelas da prancha; sem aço próprio, só o quadro.
    pub tabelas: Vec<Tabela>,
    /// Avisos dos croquis (forma ou cotas diferentes entre conjuntos, comprimento).
    pub avisos: Vec<String>,
}

/// Entrada de coluna: `(y do topo da linha, linha, comeca_quadro)`, com y = 0 no topo da coluna.
pub(super) type Entrada = (f64, Linha, bool);

/// Uma célula de texto com `t` na coluna que começa em `x`, com a largura `w`, na altura `y`.
fn cel(t: &str, x: f64, w: f64, y: f64, ancora: AncoraTexto, h: f64) -> TextoFolha {
    let a = caber(t, w - 2.0 * PAD, h);
    let ponto = match ancora {
        AncoraTexto::Esquerda => [x + PAD, y],
        AncoraTexto::Centro => [x + w / 2.0, y],
    };
    texto(t, ponto, a, 0.0, ancora)
}

/// Linha de tabela: cada célula é a lista de linhas de texto dela; a altura é a da maior célula.
fn linha_tabela(celulas: &[Vec<String>], larguras: &[f64]) -> Linha {
    let n = celulas.iter().map(Vec::len).max().unwrap_or(0);
    let mut textos: Vec<TextoFolha> = Vec::new();
    let mut x = 0.0f64;
    let mut v: Vec<f64> = Vec::new();
    for (c, w) in celulas.iter().zip(larguras.iter()) {
        for (i, t) in c.iter().enumerate() {
            if !t.is_empty() {
                let y = -((i as f64) + 0.5) * LIN;
                textos.push(cel(t, x, *w, y, AncoraTexto::Esquerda, ALTURA_TEXTO_MM));
            }
        }
        x += w;
        v.push(x);
    }
    v.pop();
    Linha {
        h: (n as f64) * LIN,
        v,
        textos,
        polis: Vec::new(),
        titulo: false,
    }
}

/// Faixa do título de uma tabela (6 mm, texto centrado, 3 mm de altura).
fn titulo(t: &str) -> Linha {
    Linha {
        h: 6.0,
        v: Vec::new(),
        textos: vec![cel(t, 0.0, LARG, -3.0, AncoraTexto::Centro, 3.0)],
        polis: Vec::new(),
        titulo: true,
    }
}

/// Texto de uma célula de cabeçalho (uma linha só).
fn uma_linha(ts: &[&str]) -> Vec<Vec<String>> {
    ts.iter().map(|s| vec![s.to_string()]).collect()
}

/// Quadro de ferros: uma linha por posição, com POS., BIT., QUANT., C.UNT., C.Tot. e OBS.
#[must_use]
pub fn quadro_de_ferros(linhas: &[[String; 6]]) -> Tabela {
    let cab = linha_tabela(
        &uma_linha(&["POS.", "BIT.", "QUANT.", "C.UNT.", "C.Tot.", "OBS."]),
        &COL_Q,
    );
    let corpo: Vec<Linha> = linhas
        .iter()
        .map(|[a, b, c, d, e, f]| {
            let mut cels: Vec<Vec<String>> =
                [a, b, c, d, e].iter().map(|s| vec![(*s).clone()]).collect();
            cels.push(quebrar(
                f,
                LARG_OBS - 2.0 * PAD,
                ALTURA_TEXTO_MM,
                MAX_LINHAS,
            ));
            linha_tabela(&cels, &COL_Q)
        })
        .collect();
    Tabela {
        titulo: "LISTA DE FERROS".to_string(),
        cabecalho: vec![cab],
        corpo,
        inteira: false,
    }
}

/// Resumo de aço com perda: `perda_pct` no título, uma linha por aço e bitola, e a linha TOTAL.
#[must_use]
pub fn quadro_resumo(perda_pct: u32, linhas: &[[String; 4]], total: &str) -> Tabela {
    let cab = linha_tabela(
        &uma_linha(&["Aço", "Diâmetro (mm)", "Total(m)", "Peso(kg)"]),
        &COL_R,
    );
    let mut corpo: Vec<Linha> = linhas
        .iter()
        .map(|[a, b, c, d]| {
            let cels = vec![
                vec![a.clone()],
                vec![b.clone()],
                vec![c.clone()],
                vec![d.clone()],
            ];
            linha_tabela(&cels, &COL_R)
        })
        .collect();
    let total_cels = vec![
        vec![String::new()],
        vec![String::new()],
        vec!["TOTAL".to_string()],
        vec![total.to_string()],
    ];
    corpo.push(linha_tabela(&total_cels, &COL_R));
    Tabela {
        titulo: format!("RESUMO +{perda_pct}%"),
        cabecalho: vec![cab],
        corpo,
        inteira: true,
    }
}

/// Barra já desenhada para a tabela de dobra: etiqueta, croqui e desenho (se coube na célula), ou o
/// texto que vai na célula no lugar do desenho.
struct ItemCelula<'a> {
    etiqueta: &'a str,
    croqui: Option<&'a Croqui>,
    desenho: Option<CroquiNaCelula>,
    motivo: String,
}

/// Corpo da tabela de dobra. Duas células por linha. Croqui sem cota sai com o texto «cotas …»
/// embaixo; sem desenho, com o motivo. Devolve as linhas e, por item (índice), o texto inteiro dos
/// trechos que a célula cortou com «…».
fn dobras(itens: &[ItemCelula]) -> (Vec<Linha>, Vec<(usize, String)>) {
    let w = CEL_L - 2.0 * PAD;
    let cy = -(CAB + (CEL_A - CAB) / 2.0);
    let mut corpo: Vec<Linha> = Vec::new();
    let mut cortados: Vec<(usize, String)> = Vec::new();
    for (linha, par) in itens.chunks(2).enumerate() {
        let mut textos: Vec<TextoFolha> = Vec::new();
        let mut polis: Vec<Vec<[f64; 2]>> = Vec::new();
        for (j, it) in par.iter().enumerate() {
            let idx = 2 * linha + j;
            let x = (j as f64) * CEL_L;
            textos.push(cel(
                it.etiqueta,
                x,
                CEL_L,
                -CAB / 2.0,
                AncoraTexto::Esquerda,
                ALTURA_TEXTO_MM,
            ));
            match (it.croqui, &it.desenho) {
                (Some(c), Some(d)) if d.sem_cota => {
                    let cotas = lista_cotas(c);
                    let (avis2, cortou) = quebrar_marcando(&cotas, w, ALTURA_TEXTO_MM, 2);
                    if cortou {
                        cortados.push((idx, cotas));
                    }
                    let alt = (avis2.len() as f64) * LIN;
                    let mut repetido = c.clone();
                    for l in repetido.lados.iter_mut() {
                        l.repetida = true;
                    }
                    match croqui_na_celula(&repetido, LARG_CROQUI, ALT_CROQUI - alt) {
                        Some(p) => polis.push(
                            p.pontos
                                .iter()
                                .map(|q| [q[0] + x + CEL_L / 2.0, q[1] + cy + alt / 2.0])
                                .collect(),
                        ),
                        None => textos.push(cel(
                            "sem desenho",
                            x,
                            CEL_L,
                            -CAB - LIN / 2.0,
                            AncoraTexto::Esquerda,
                            ALTURA_TEXTO_MM,
                        )),
                    }
                    for (k, s) in avis2.iter().enumerate() {
                        let y = -CEL_A + PAD + alt - ((k as f64) + 0.5) * LIN;
                        textos.push(cel(s, x, CEL_L, y, AncoraTexto::Esquerda, ALTURA_TEXTO_MM));
                    }
                }
                (Some(_), Some(d)) => {
                    polis.push(
                        d.pontos
                            .iter()
                            .map(|q| [q[0] + x + CEL_L / 2.0, q[1] + cy])
                            .collect(),
                    );
                    for u in &d.textos {
                        textos.push(TextoFolha {
                            ponto: [u.ponto[0] + x + CEL_L / 2.0, u.ponto[1] + cy],
                            ..u.clone()
                        });
                    }
                }
                _ => {
                    let (linhas_txt, cortou) =
                        quebrar_marcando(&it.motivo, w, ALTURA_TEXTO_MM, MAX_LINHAS);
                    if cortou {
                        cortados.push((idx, it.motivo.clone()));
                    }
                    for (k, s) in linhas_txt.iter().enumerate() {
                        let y = -CAB - ((k as f64) + 0.5) * LIN;
                        textos.push(cel(s, x, CEL_L, y, AncoraTexto::Esquerda, ALTURA_TEXTO_MM));
                    }
                }
            }
        }
        corpo.push(Linha {
            h: CEL_A,
            v: vec![CEL_L],
            textos,
            polis,
            titulo: false,
        });
    }
    (corpo, cortados)
}

/// Tabela de dobra e, por item (índice), o texto inteiro dos trechos cortados na célula.
pub(super) fn tabela_de_dobra_com_cortes(itens: &[ItemDobra]) -> (Tabela, Vec<(usize, String)>) {
    // Cada croqui é desenhado uma vez: o resultado vai para a célula.
    let norm: Vec<ItemCelula> = itens
        .iter()
        .map(|it| match &it.croqui {
            Ok(c) => match croqui_na_celula(c, LARG_CROQUI, ALT_CROQUI) {
                Some(d) => ItemCelula {
                    etiqueta: &it.etiqueta,
                    croqui: Some(c),
                    desenho: Some(d),
                    motivo: String::new(),
                },
                None => ItemCelula {
                    etiqueta: &it.etiqueta,
                    croqui: None,
                    desenho: None,
                    motivo: "sem desenho".to_string(),
                },
            },
            Err(motivo) => ItemCelula {
                etiqueta: &it.etiqueta,
                croqui: None,
                desenho: None,
                motivo: motivo.clone(),
            },
        })
        .collect();
    let (corpo, cortados) = dobras(&norm);
    let tabela = Tabela {
        titulo: "TABELA DE DOBRA".to_string(),
        cabecalho: Vec::new(),
        corpo,
        inteira: false,
    };
    (tabela, cortados)
}

/// Tabela de dobra: um croqui por barra. Croqui que não cabe na célula sai com o texto «sem desenho».
#[must_use]
pub fn tabela_de_dobra(itens: &[ItemDobra]) -> Tabela {
    tabela_de_dobra_com_cortes(itens).0
}

/// OBS do quadro: o texto da posição (se a posição tem aço nesta prancha), «N barras sem prancha»,
/// e «ver prancha X» ou «ver pranchas X, Y» (com «também» se a posição tem aço aqui).
#[must_use]
pub(super) fn obs(texto_var: &str, ver: &[String], sem: u32, tem: bool) -> String {
    let mut p: Vec<String> = Vec::new();
    if tem && !texto_var.is_empty() {
        p.push(texto_var.to_string());
    }
    if sem > 0 {
        let palavra = if sem == 1 { "barra" } else { "barras" };
        p.push(format!("{sem} {palavra} sem prancha"));
    }
    if !ver.is_empty() {
        let prefixo = if tem { "ver também " } else { "ver " };
        let plural = if ver.len() == 1 {
            "prancha "
        } else {
            "pranchas "
        };
        p.push(format!("{prefixo}{plural}{}", ver.join(", ")));
    }
    p.join(", ")
}

/// Corta as tabelas em colunas de altura `alt`. Cada coluna: `(y do topo, linha, comeca_quadro)`.
pub(super) fn colunas(tabelas: &[Tabela], alt: f64) -> Vec<Vec<Entrada>> {
    fn abre(col: &mut Vec<Entrada>, y0: f64, tb: &Tabela, continua: bool) -> f64 {
        let mut y = y0;
        let sufixo = if continua { " (continuação)" } else { "" };
        let mut linhas = vec![titulo(&format!("{}{sufixo}", tb.titulo))];
        linhas.extend(tb.cabecalho.iter().cloned());
        for r in linhas {
            let (h, topo) = (r.h, r.titulo);
            col.push((y, r, topo));
            y += h;
        }
        y
    }

    let mut cols: Vec<Vec<Entrada>> = Vec::new();
    let mut cur: Vec<Entrada> = Vec::new();
    let mut aberta = false;
    let mut y = alt + 1.0;
    for tb in tabelas {
        if tb.corpo.is_empty() {
            continue;
        }
        let cab: f64 = tb.cabecalho.iter().map(|r| r.h).sum();
        let ini = 6.0 + cab;
        let todo = ini + tb.corpo.iter().map(|r| r.h).sum::<f64>();
        let primeira = tb.corpo.first().map_or(0.0, |r| r.h);
        let quer = if tb.inteira && todo <= alt + tol::FOLHA_MM {
            todo
        } else {
            ini + primeira
        };
        if aberta && y + GAP_TAB + quer <= alt + tol::FOLHA_MM {
            y += GAP_TAB;
        } else {
            if aberta {
                cols.push(std::mem::take(&mut cur));
            }
            aberta = true;
            y = 0.0;
        }
        y = abre(&mut cur, y, tb, false);
        for r in &tb.corpo {
            if y + r.h > alt + tol::FOLHA_MM {
                cols.push(std::mem::take(&mut cur));
                y = abre(&mut cur, 0.0, tb, true);
            }
            cur.push((y, r.clone(), false));
            y += r.h;
        }
    }
    if aberta {
        cols.push(cur);
    }
    cols
}

/// Segmentos da moldura, em pares de pontos.
pub(super) type Segmentos = Vec<[[f64; 2]; 2]>;
/// Polilinhas (croquis) de uma tabela.
pub(super) type Polilinhas = Vec<Vec<[f64; 2]>>;

/// Desenha uma coluna no papel, com `(x0, y0)` no canto superior esquerdo. Devolve as linhas
/// (segmentos), os textos e as polilinhas, em mm de papel.
pub(super) fn desenhar_coluna(
    col: &[Entrada],
    x0: f64,
    y0: f64,
) -> (Segmentos, Vec<TextoFolha>, Polilinhas) {
    let mut segs: Segmentos = Vec::new();
    let mut textos: Vec<TextoFolha> = Vec::new();
    let mut polis: Polilinhas = Vec::new();
    for (y, r, topo) in col {
        let a = y0 - y;
        let b = y0 - y - r.h;
        if *topo {
            segs.push([[x0, a], [x0 + LARG, a]]);
        }
        segs.push([[x0, b], [x0 + LARG, b]]);
        let mut divisorias = vec![0.0f64];
        divisorias.extend(r.v.iter().copied());
        divisorias.push(LARG);
        for v in divisorias {
            segs.push([[x0 + v, a], [x0 + v, b]]);
        }
        for t in &r.textos {
            textos.push(TextoFolha {
                ponto: [t.ponto[0] + x0, t.ponto[1] + a],
                ..t.clone()
            });
        }
        for l in &r.polis {
            polis.push(l.iter().map(|p| [p[0] + x0, p[1] + a]).collect());
        }
    }
    (segs, textos, polis)
}

/// Uma prancha: a tabela de dobra (só com aço próprio), o quadro de ferros e o resumo (só com aço
/// próprio). `indice` é o da prancha em `aco.pranchas`. `completa` é a lista de todo o modelo, de
/// onde vêm bitola e comprimento das posições que a prancha só mostra.
///
/// # Errors
/// `PranchaInexistente` se `indice` não existe; `PosicaoInexistente` se uma linha não tem posição
/// na lista; `PerdaInvalida` se `perda_fracao` não serve para o resumo (checado mesmo sem aço).
pub fn tabelas_da_prancha(
    completa: &ListaDeFerros,
    aco: &AcoDasPranchas,
    indice: usize,
    perda_fracao: f64,
) -> Result<TabelasDaPrancha, ErroFolha> {
    let p = aco
        .pranchas
        .get(indice)
        .ok_or(ErroFolha::PranchaInexistente(indice))?;
    let mut avisos: Vec<String> = Vec::new();
    let mut tabelas: Vec<Tabela> = Vec::new();
    let proprio = !p.lista.posicoes.is_empty();

    if proprio {
        let mut itens: Vec<ItemDobra> = Vec::new();
        let mut numeros: Vec<u32> = Vec::new();
        for pos in p.lista.posicoes.iter().filter(|q| q.quantidade > 0) {
            let cp = croqui_da_posicao(pos);
            avisos.extend(cp.avisos.iter().cloned());
            let mut etiqueta = formatar_etiqueta_detalhe(pos.pos, pos.bitola, None, pos.c_unt_cm);
            // Comprimento ajustado pelo projetista: a célula diz que é o novo (o croqui segue o modelo).
            if pos.c_unt_modelo_cm.is_some_and(|m| m != pos.c_unt_cm) {
                etiqueta.push_str(" (VAR.)");
            }
            numeros.push(pos.pos);
            itens.push(ItemDobra {
                etiqueta,
                croqui: cp.croqui.map_err(|e| e.to_string()),
            });
        }
        let (tabela, cortados) = tabela_de_dobra_com_cortes(&itens);
        for (idx, inteiro) in cortados {
            let n = numeros.get(idx).copied().unwrap_or(0);
            avisos.push(format!("N{n}: texto cortado na tabela de dobra; {inteiro}"));
        }
        tabelas.push(tabela);
    }

    let nomes = |ver: &[usize]| -> Vec<String> {
        ver.iter()
            .filter_map(|&i| aco.pranchas.get(i).map(|q| q.nome.clone()))
            .collect()
    };
    let mut linhas: Vec<[String; 6]> = Vec::new();
    for l in &p.linhas {
        if l.quantidade > 0 {
            let pos = p
                .lista
                .posicoes
                .iter()
                .find(|q| q.pos == l.pos)
                .ok_or(ErroFolha::PosicaoInexistente(l.pos))?;
            let ob = obs(pos.observacao(), &nomes(&l.ver), l.barras_sem_prancha, true);
            linhas.push([
                format!("N{}", pos.pos),
                pos.bitola.texto_mm().to_string(),
                pos.quantidade.to_string(),
                pos.c_unt_cm.to_string(),
                pos.c_tot_cm().to_string(),
                ob,
            ]);
        } else {
            let pos = completa
                .posicoes
                .iter()
                .find(|q| q.pos == l.pos)
                .ok_or(ErroFolha::PosicaoInexistente(l.pos))?;
            let ob = obs(
                pos.observacao(),
                &nomes(&l.ver),
                l.barras_sem_prancha,
                false,
            );
            linhas.push([
                format!("N{}", pos.pos),
                pos.bitola.texto_mm().to_string(),
                "-".to_string(),
                pos.c_unt_cm.to_string(),
                "-".to_string(),
                ob,
            ]);
        }
    }
    tabelas.push(quadro_de_ferros(&linhas));

    let resumo = p
        .lista
        .resumo(perda_fracao)
        .map_err(|_| ErroFolha::PerdaInvalida)?;
    if proprio {
        let fmt2 = |x: f64| format!("{x:.2}").replace('.', ",");
        let r_linhas: Vec<[String; 4]> = resumo
            .linhas
            .iter()
            .map(|l| {
                [
                    l.aco.to_string(),
                    l.bitola.texto_mm().to_string(),
                    fmt2(l.comprimento_com_perda_m),
                    fmt2(l.massa_com_perda_kg),
                ]
            })
            .collect();
        let total = fmt2(resumo.total_com_perda_kg);
        let pct = (perda_fracao * 100.0).round() as u32;
        tabelas.push(quadro_resumo(pct, &r_linhas, &total));
    }
    Ok(TabelasDaPrancha { tabelas, avisos })
}

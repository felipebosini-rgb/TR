//! Arquivo dourado do corte de armaduras (Parte 2A): cenas densas e a saída do protótipo do diretor.
//!
//! `tests/dados/corte_dourado.txt` é cópia sem edição de `prototipo/corte_dourado.txt`, gerado por
//! `prototipo/dourado.py`. Cada `CENA … FIM` traz o plano, a altura do texto, o estilo, as barras
//! de cada conjunto, e o esperado: uma linha `ELEM` por conjunto visível e uma `CH` por chamada,
//! na ordem do protótipo. Números com tolerância de 1e-6; textos e inteiros exatos.
//!
//! A `CH` tem um 15º campo, a sequência (`u,v;u,v;…` na ordem da sequência, ou `-` nas de vista),
//! conferida ponto a ponto. Os totais (8 cenas e 68 chamadas) são afirmados: um analisador que lê
//! zero cenas não passa.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções (as opções
//! `allow-*-in-tests` do clippy só cobrem `#[cfg(test)]`, não a pasta `tests/`).
#![allow(clippy::expect_used, clippy::indexing_slicing)]

use std::fmt::Display;
use std::str::FromStr;

use aco_lista::corte::{
    ChamadaCorte, ConjuntoBarras, ConjuntoNoCorte, EstiloChamada, Lado, PlanoDeCorte, TipoChamada,
    cortar, distancia_distribuicao, espacamento_nominal_cm, gerar_chamadas, posicionar_chamadas,
};

const DOURADO: &str = include_str!("dados/corte_dourado.txt");
const TOL: f64 = 1e-6;
const CENAS_ESPERADAS: usize = 8;
const CHAMADAS_ESPERADAS: usize = 68;

/// Linha `ELEM` do protótipo: um conjunto visível.
#[derive(Debug)]
struct ElemEsperado {
    indice: usize,
    pos: u32,
    visiveis: u32,
    em_vista: u32,
    n_cortados: usize,
    n_linhas: usize,
    n_linhas_cortadas: usize,
    n_topos: usize,
    mults: Vec<u32>,
}

/// Linha `CH` do protótipo: uma chamada, depois de `posicionar`.
#[derive(Debug)]
struct ChEsperada {
    id: String,
    texto: String,
    tipo: TipoChamada,
    quantidade: u32,
    lado: Lado,
    peca: usize,
    fileira: u32,
    largura: f64,
    insercao: [f64; 2],
    ponta: [f64; 2],
    ancora: [f64; 2],
    sequencia: Vec<[f64; 2]>,
}

/// Uma cena do arquivo, já montada para o corte.
struct Cena {
    nome: String,
    plano: PlanoDeCorte,
    altura: f64,
    estilo: EstiloChamada,
    conjuntos: Vec<ConjuntoBarras>,
    elems: Vec<ElemEsperado>,
    chs: Vec<ChEsperada>,
}

/// Conjunto ainda sem espaçamento: `(pos, diâmetro em m, c_unt em cm, barras)`.
type ConjuntoEmMontagem = (u32, f64, u32, Vec<Vec<[f64; 3]>>);

/// Cena em montagem: as linhas da cena vão entrando até o `FIM`.
#[derive(Default)]
struct Montagem {
    nome: String,
    plano: Option<PlanoDeCorte>,
    altura: Option<f64>,
    estilo: Option<EstiloChamada>,
    /// O espaçamento sai ao fechar a cena, quando todas as barras já foram lidas.
    conjuntos: Vec<ConjuntoEmMontagem>,
    elems: Vec<ElemEsperado>,
    chs: Vec<ChEsperada>,
}

fn num<T: FromStr>(texto: &str) -> Result<T, String>
where
    T::Err: Display,
{
    texto
        .parse::<T>()
        .map_err(|e| format!("número inválido «{texto}»: {e}"))
}

fn plano_de(partes: &[&str]) -> Result<PlanoDeCorte, String> {
    match partes {
        ["V", ax, ay, bx, by, prof, zmin, zmax] => {
            let cotas = if *zmin == "-" {
                None
            } else {
                Some([num(zmin)?, num(zmax)?])
            };
            PlanoDeCorte::vertical(
                [num(ax)?, num(ay)?],
                [num(bx)?, num(by)?],
                num(prof)?,
                cotas,
            )
            .map_err(|e| e.to_string())
        }
        ["H", z, prof, u0, u1, v0, v1] => {
            let janela = if *u0 == "-" {
                None
            } else {
                Some([num(u0)?, num(u1)?, num(v0)?, num(v1)?])
            };
            PlanoDeCorte::horizontal(num(z)?, num(prof)?, janela).map_err(|e| e.to_string())
        }
        _ => Err(format!("PLANO inválido: {partes:?}")),
    }
}

fn tipo_de(texto: &str) -> Result<TipoChamada, String> {
    match texto {
        "corte" => Ok(TipoChamada::Corte),
        "vista" => Ok(TipoChamada::Vista),
        outro => Err(format!("tipo desconhecido «{outro}»")),
    }
}

fn lado_de(texto: &str) -> Result<Lado, String> {
    match texto {
        "cima" => Ok(Lado::Cima),
        "baixo" => Ok(Lado::Baixo),
        "esq" => Ok(Lado::Esquerda),
        "dir" => Ok(Lado::Direita),
        outro => Err(format!("lado desconhecido «{outro}»")),
    }
}

fn ponto3(texto: &str) -> Result<[f64; 3], String> {
    let partes: Vec<&str> = texto.split(',').collect();
    match partes.as_slice() {
        [x, y, z] => Ok([num(x)?, num(y)?, num(z)?]),
        _ => Err(format!("ponto com {} coordenadas: «{texto}»", partes.len())),
    }
}

fn linha_elem(resto: &str) -> Result<ElemEsperado, String> {
    let c: Vec<&str> = resto.split_whitespace().collect();
    let [
        indice,
        pos,
        visiveis,
        em_vista,
        ncort,
        nlin,
        nlinc,
        ntop,
        mults,
    ] = c.as_slice()
    else {
        return Err(format!("ELEM com {} campos: «{resto}»", c.len()));
    };
    let mults = if *mults == "-" {
        Vec::new()
    } else {
        mults.split(',').map(num::<u32>).collect::<Result<_, _>>()?
    };
    Ok(ElemEsperado {
        indice: num(indice)?,
        pos: num(pos)?,
        visiveis: num(visiveis)?,
        em_vista: num(em_vista)?,
        n_cortados: num(ncort)?,
        n_linhas: num(nlin)?,
        n_linhas_cortadas: num(nlinc)?,
        n_topos: num(ntop)?,
        mults,
    })
}

fn ponto2(texto: &str) -> Result<[f64; 2], String> {
    let partes: Vec<&str> = texto.split(',').collect();
    match partes.as_slice() {
        [u, v] => Ok([num(u)?, num(v)?]),
        _ => Err(format!("ponto com {} coordenadas: «{texto}»", partes.len())),
    }
}

fn linha_ch(resto: &str) -> Result<ChEsperada, String> {
    let c: Vec<&str> = resto.split('|').collect();
    let [
        id,
        texto,
        tipo,
        qtd,
        lado,
        peca,
        fileira,
        largura,
        iu,
        iv,
        pu,
        pv,
        au,
        av,
        seq,
    ] = c.as_slice()
    else {
        return Err(format!("CH com {} campos: «{resto}»", c.len()));
    };
    let sequencia = if *seq == "-" {
        Vec::new()
    } else {
        seq.split(';').map(ponto2).collect::<Result<_, _>>()?
    };
    Ok(ChEsperada {
        sequencia,
        id: (*id).to_owned(),
        texto: (*texto).to_owned(),
        tipo: tipo_de(tipo)?,
        quantidade: num(qtd)?,
        lado: lado_de(lado)?,
        peca: num(peca)?,
        fileira: num(fileira)?,
        largura: num(largura)?,
        insercao: [num(iu)?, num(iv)?],
        ponta: [num(pu)?, num(pv)?],
        ancora: [num(au)?, num(av)?],
    })
}

fn fechar(m: Montagem) -> Result<Cena, String> {
    let nome = m.nome.clone();
    let plano = m.plano.ok_or_else(|| format!("{nome}: sem PLANO"))?;
    let altura = m.altura.ok_or_else(|| format!("{nome}: sem ALTURA"))?;
    let estilo = m.estilo.ok_or_else(|| format!("{nome}: sem ESTILO"))?;
    let conjuntos = m
        .conjuntos
        .into_iter()
        .map(|(pos, diametro_m, c_unt_cm, barras)| ConjuntoBarras {
            pos,
            diametro_m,
            c_unt_cm,
            espacamento_cm: espacamento_nominal_cm(barras.len(), distancia_distribuicao(&barras)),
            barras,
        })
        .collect();
    Ok(Cena {
        nome,
        plano,
        altura,
        estilo,
        conjuntos,
        elems: m.elems,
        chs: m.chs,
    })
}

/// Lê todas as cenas do arquivo dourado. Erro com o número da linha.
fn ler_cenas(texto: &str) -> Result<Vec<Cena>, String> {
    let mut cenas = Vec::new();
    let mut atual: Option<Montagem> = None;
    for (n, linha) in texto.lines().enumerate().map(|(i, l)| (i + 1, l)) {
        let linha = linha.trim_end();
        if linha.is_empty() || linha.starts_with('#') {
            continue;
        }
        let erro = |e: String| format!("linha {n}: {e}");
        let (chave, resto) = linha.split_once(' ').unwrap_or((linha, ""));
        if chave == "CENA" {
            if atual.is_some() {
                return Err(erro("CENA sem FIM antes".to_owned()));
            }
            atual = Some(Montagem {
                nome: resto.to_owned(),
                ..Montagem::default()
            });
            continue;
        }
        if chave == "FIM" {
            let m = atual
                .take()
                .ok_or_else(|| erro("FIM sem CENA".to_owned()))?;
            cenas.push(fechar(m).map_err(erro)?);
            continue;
        }
        let m = atual
            .as_mut()
            .ok_or_else(|| erro(format!("«{chave}» fora de CENA")))?;
        match chave {
            "PLANO" => {
                let partes: Vec<&str> = resto.split_whitespace().collect();
                m.plano = Some(plano_de(&partes).map_err(erro)?);
            }
            "ALTURA" => m.altura = Some(num(resto).map_err(erro)?),
            "ESTILO" => {
                m.estilo = Some(match resto {
                    "curta" => EstiloChamada::Curta,
                    "completa" => EstiloChamada::Completa,
                    outro => return Err(erro(format!("estilo desconhecido «{outro}»"))),
                })
            }
            "CONJ" => {
                let c: Vec<&str> = resto.split_whitespace().collect();
                let [pos, diametro, ccm] = c.as_slice() else {
                    return Err(erro(format!("CONJ com {} campos", c.len())));
                };
                m.conjuntos.push((
                    num(pos).map_err(erro)?,
                    num(diametro).map_err(erro)?,
                    num(ccm).map_err(erro)?,
                    Vec::new(),
                ));
            }
            "BARRA" => {
                let pontos: Vec<[f64; 3]> = resto
                    .split(';')
                    .map(ponto3)
                    .collect::<Result<_, _>>()
                    .map_err(erro)?;
                let Some(conjunto) = m.conjuntos.last_mut() else {
                    return Err(erro("BARRA antes de CONJ".to_owned()));
                };
                conjunto.3.push(pontos);
            }
            "ELEM" => m.elems.push(linha_elem(resto).map_err(erro)?),
            "CH" => m.chs.push(linha_ch(resto).map_err(erro)?),
            outro => return Err(erro(format!("linha desconhecida «{outro}»"))),
        }
    }
    if atual.is_some() {
        return Err("arquivo acaba com CENA sem FIM".to_owned());
    }
    Ok(cenas)
}

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOL
}

fn perto2(a: [f64; 2], b: [f64; 2]) -> bool {
    perto(a[0], b[0]) && perto(a[1], b[1])
}

fn conferir_elem(cena: &str, obtido: &ConjuntoNoCorte, esperado: &ElemEsperado) {
    let mults: Vec<u32> = obtido.linhas.iter().map(|l| l.multiplicidade).collect();
    let quadro = (
        obtido.indice,
        obtido.pos,
        obtido.visiveis,
        obtido.em_vista,
        obtido.cortados.len(),
        obtido.linhas.len(),
        obtido.linhas_cortadas.len(),
        obtido.topos.len(),
        &mults,
    );
    let esp = (
        esperado.indice,
        esperado.pos,
        esperado.visiveis,
        esperado.em_vista,
        esperado.n_cortados,
        esperado.n_linhas,
        esperado.n_linhas_cortadas,
        esperado.n_topos,
        &esperado.mults,
    );
    assert_eq!(quadro, esp, "{cena}: ELEM {}", esperado.indice);
}

fn conferir_ch(cena: &str, obtido: &ChamadaCorte, esperado: &ChEsperada) {
    let rotulo = format!("{cena}: CH {}", esperado.id);
    assert_eq!(obtido.id, esperado.id, "{rotulo}: id");
    assert_eq!(obtido.texto, esperado.texto, "{rotulo}: texto");
    assert_eq!(obtido.tipo, esperado.tipo, "{rotulo}: tipo");
    assert_eq!(
        obtido.quantidade, esperado.quantidade,
        "{rotulo}: quantidade"
    );
    assert_eq!(obtido.lado, esperado.lado, "{rotulo}: lado");
    assert_eq!(obtido.peca, esperado.peca, "{rotulo}: peça");
    assert_eq!(obtido.fileira, esperado.fileira, "{rotulo}: fileira");
    assert!(
        perto(obtido.largura, esperado.largura),
        "{rotulo}: largura {} != {}",
        obtido.largura,
        esperado.largura
    );
    assert!(
        perto2(obtido.insercao, esperado.insercao),
        "{rotulo}: inserção {:?} != {:?}",
        obtido.insercao,
        esperado.insercao
    );
    assert!(
        perto2(obtido.ponta, esperado.ponta),
        "{rotulo}: ponta {:?} != {:?}",
        obtido.ponta,
        esperado.ponta
    );
    assert!(
        perto2(obtido.ancora, esperado.ancora),
        "{rotulo}: âncora {:?} != {:?}",
        obtido.ancora,
        esperado.ancora
    );
    assert_eq!(
        obtido.sequencia.len(),
        esperado.sequencia.len(),
        "{rotulo}: nº de pontos da sequência"
    );
    for (i, (p, e)) in obtido.sequencia.iter().zip(&esperado.sequencia).enumerate() {
        assert!(
            perto2(*p, *e),
            "{rotulo}: sequência no ponto {i}: {p:?} != {e:?}"
        );
    }
}

/// Roda a cena e confere todos os `ELEM` e `CH`. Devolve o nº de chamadas conferidas.
fn conferir_cena(cena: &Cena) -> usize {
    let el = cortar(&cena.conjuntos, &cena.plano);
    let mut ch = gerar_chamadas(&el, cena.estilo);
    posicionar_chamadas(&mut ch, &el, cena.altura).expect("altura de texto válida");
    assert_eq!(el.len(), cena.elems.len(), "{}: nº de ELEM", cena.nome);
    for (obtido, esperado) in el.iter().zip(&cena.elems) {
        conferir_elem(&cena.nome, obtido, esperado);
    }
    assert_eq!(ch.len(), cena.chs.len(), "{}: nº de CH", cena.nome);
    for (obtido, esperado) in ch.iter().zip(&cena.chs) {
        conferir_ch(&cena.nome, obtido, esperado);
    }
    ch.len()
}

#[test]
fn corte_dourado_passa_inteiro() {
    let cenas = ler_cenas(DOURADO).expect("arquivo dourado legível");
    assert_eq!(
        cenas.len(),
        CENAS_ESPERADAS,
        "nº de cenas no arquivo dourado"
    );
    let total: usize = cenas.iter().map(conferir_cena).sum();
    assert_eq!(
        total, CHAMADAS_ESPERADAS,
        "nº de chamadas no arquivo dourado"
    );
}

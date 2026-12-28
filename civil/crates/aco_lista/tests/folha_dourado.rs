//! Arquivo dourado da folha (Parte 7B): 46 cenas sintéticas e a saída do protótipo do diretor
//! (`prototipo/folha.py`, `arranjar`, com as tabelas de dobra, quadro e resumo de `dourado.py`).
//!
//! `tests/dados/folha_dourado.txt` é cópia sem edição de `prototipo/folha_dourado.txt`. Cada `cena`
//! tem: `corte` (TAB título), `op` (denominador e caixa em m), `det` (TAB diâmetro TAB etiqueta) com o
//! croqui, `ocup`, `item` (TAB etiqueta TAB motivo) com o croqui quando há, `lq` e `lr` (TAB entre
//! campos). Depois de `saida`, a saída esperada até `fim`: `erro`, ou `folha` com `sc` (corte, com a
//! legenda `T`), `sd` (detalhe, com a polilinha `P` e os textos `T`) e `st` (tabela, com `S`, `T`, `P`).
//!
//! Tolerâncias: 1e-4 mm nos números de papel e do corte (o centro, em m, na mesma razão de escala);
//! 1e-6 rad no ângulo dos textos; 1e-6 nos números de `erro`. Textos, âncoras, `fora`, a ordem e a
//! quantidade são exatos. Os totais (46 cenas) são afirmados.
//!
//! Arquivo de teste de integração: `expect`, índice e `panic` aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::croqui::{Croqui, LadoCroqui};
use aco_lista::folha::{
    AncoraTexto, AreaOcupada, CorteParaFolha, DetalheDoCorte, ErroFolha, Folha, FormatoFolha,
    ItemDobra, OpcaoEscala, PedidoFolha, Tabela, arranjar_folhas, quadro_de_ferros, quadro_resumo,
    tabela_de_dobra,
};

const DOURADO: &str = include_str!("dados/folha_dourado.txt");
const CENAS_ESPERADAS: usize = 46;
const TOL_MM: f64 = 1e-4;
const TOL_RAD: f64 = 1e-6;
const TOL_ERRO: f64 = 1e-6;

/// Texto esperado ou obtido: `(x, y, altura, ângulo, âncora, texto)`.
#[derive(Debug, Clone, PartialEq)]
struct Texto {
    x: f64,
    y: f64,
    altura: f64,
    ang: f64,
    ancora: AncoraTexto,
    texto: String,
}

/// Um registro da saída: as mesmas linhas do arquivo, já como números e textos.
#[derive(Debug, Clone, PartialEq)]
enum Reg {
    Erro {
        motivo: String,
        idx: usize,
        nums: Vec<f64>,
    },
    Folha,
    /// Corte: `[escala, bloco (4), janela (4), centro (2)]` e os detalhes que ficaram de fora.
    Corte {
        idx: usize,
        nums: Vec<f64>,
        fora: Vec<usize>,
    },
    /// Detalhe: `[desl (2), caixa (4)]`.
    Detalhe {
        idx: usize,
        nums: Vec<f64>,
    },
    /// Polilinha, em pares x y.
    Poli(Vec<f64>),
    Texto(Texto),
    /// Caixa de tabela (4 números).
    Tabela(Vec<f64>),
    /// Segmento de tabela: dois pontos, 4 números.
    Segmento(Vec<f64>),
}

fn numeros(s: &str) -> Vec<f64> {
    s.split_whitespace()
        .map(|t| t.parse::<f64>().expect("número do dourado"))
        .collect()
}

fn ancora(c: &str) -> AncoraTexto {
    match c {
        "C" => AncoraTexto::Centro,
        "E" => AncoraTexto::Esquerda,
        outra => panic!("âncora desconhecida no dourado: {outra}"),
    }
}

/// Lê um texto de uma linha `T` (já separada por TAB em campos).
fn texto_de(campos: &[&str]) -> Texto {
    let v = numeros(campos[1]);
    Texto {
        x: v[0],
        y: v[1],
        altura: v[2],
        ang: v[3],
        ancora: ancora(campos[2]),
        texto: campos[3].to_string(),
    }
}

/// Separa a tag da linha (até o primeiro espaço ou TAB).
fn separa(linha: &str) -> (&str, &str) {
    match linha.find([' ', '\t']) {
        Some(i) => (&linha[..i], &linha[i + 1..]),
        None => (linha, ""),
    }
}

/// Cursor sobre as linhas do arquivo.
struct Cursor<'a> {
    linhas: Vec<&'a str>,
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn proxima(&mut self) -> Option<&'a str> {
        let l = self.linhas.get(self.pos).copied();
        self.pos += 1;
        l
    }
    fn espia(&self) -> Option<&'a str> {
        self.linhas.get(self.pos).copied()
    }
}

/// Lê um croqui (`croqui np nl`, pontos, lados e giros) da posição atual.
fn ler_croqui(c: &mut Cursor) -> Croqui {
    let cab = c.proxima().expect("croqui");
    let (_, resto) = separa(cab);
    let v = numeros(resto);
    let (np, nl) = (v[0] as usize, v[1] as usize);
    let mut pontos = Vec::new();
    for _ in 0..np {
        let (_, r) = separa(c.proxima().expect("ponto"));
        let v = numeros(r);
        pontos.push([v[0], v[1]]);
    }
    let mut lados = Vec::new();
    for _ in 0..nl {
        let (_, r) = separa(c.proxima().expect("lado"));
        let v = numeros(r);
        lados.push(LadoCroqui {
            inicio: [v[0], v[1]],
            fim: [v[2], v[3]],
            normal: [v[4], v[5]],
            cota_cm: v[6],
            cota_inteira: v[7] as u32,
            gancho: v[8] >= 0.5,
            repetida: v[9] >= 0.5,
        });
    }
    let mut giros = Vec::new();
    let mut raios = Vec::new();
    for _ in 0..nl.saturating_sub(1) {
        let (_, r) = separa(c.proxima().expect("giro"));
        let v = numeros(r);
        giros.push(v[0]);
        raios.push(v[1]);
    }
    Croqui {
        pontos,
        lados,
        giros_rad: giros,
        raios_cm: raios,
        comprimento_cm: 0.0,
    }
}

/// Uma cena: entrada e saída esperada.
struct Cena {
    formato: FormatoFolha,
    cortes: Vec<CorteParaFolha>,
    itens: Vec<ItemDobra>,
    ocupado: Vec<AreaOcupada>,
    lq: Vec<[String; 6]>,
    lr: Vec<[String; 4]>,
    saida: Vec<Reg>,
}

fn formato(s: &str) -> FormatoFolha {
    match s {
        "A1" => FormatoFolha::A1,
        "A3" => FormatoFolha::A3,
        outro => panic!("formato desconhecido: {outro}"),
    }
}

/// Lê a saída de uma cena (depois de `saida`) até `fim`.
fn ler_saida(c: &mut Cursor) -> Vec<Reg> {
    let mut out = Vec::new();
    loop {
        let linha = c.proxima().expect("saída sem fim");
        if linha == "fim" {
            return out;
        }
        let (tag, resto) = separa(linha);
        match tag {
            "erro" => {
                let campos: Vec<&str> = resto.split_whitespace().collect();
                let idx: usize = campos[1].parse().expect("índice do erro");
                let nums = campos[2..]
                    .iter()
                    .map(|t| t.parse::<f64>().expect("número"))
                    .collect();
                out.push(Reg::Erro {
                    motivo: campos[0].to_string(),
                    idx,
                    nums,
                });
            }
            "folha" => out.push(Reg::Folha),
            "sc" => {
                let campos: Vec<&str> = resto.split_whitespace().collect();
                let idx: usize = campos[0].parse().expect("índice do corte");
                let nums: Vec<f64> = campos[1..campos.len() - 1]
                    .iter()
                    .map(|t| t.parse::<f64>().expect("número do corte"))
                    .collect();
                let ultimo = campos[campos.len() - 1];
                let fora = if ultimo == "-" {
                    Vec::new()
                } else {
                    ultimo
                        .split(',')
                        .map(|t| t.parse().expect("fora"))
                        .collect()
                };
                out.push(Reg::Corte { idx, nums, fora });
            }
            "sd" => {
                let campos: Vec<&str> = resto.split_whitespace().collect();
                let idx: usize = campos[0].parse().expect("índice do detalhe");
                let nums = campos[1..]
                    .iter()
                    .map(|t| t.parse::<f64>().expect("número do detalhe"))
                    .collect();
                out.push(Reg::Detalhe { idx, nums });
            }
            "st" => out.push(Reg::Tabela(numeros(resto))),
            "S" => out.push(Reg::Segmento(numeros(resto))),
            "P" => out.push(Reg::Poli(numeros(resto))),
            "T" => {
                let campos: Vec<&str> = linha.split('\t').collect();
                out.push(Reg::Texto(texto_de(&campos)));
            }
            outra => panic!("tag de saída desconhecida: {outra}"),
        }
    }
}

/// Lê todas as cenas do arquivo.
fn ler_cenas(texto: &str) -> Vec<Cena> {
    let mut c = Cursor {
        linhas: texto.lines().collect(),
        pos: 0,
    };
    let mut cenas = Vec::new();
    while let Some(linha) = c.proxima() {
        let (tag, fmt) = separa(linha);
        assert_eq!(tag, "cena", "esperava cena, veio {linha}");
        let mut cena = Cena {
            formato: formato(fmt),
            cortes: Vec::new(),
            itens: Vec::new(),
            ocupado: Vec::new(),
            lq: Vec::new(),
            lr: Vec::new(),
            saida: Vec::new(),
        };
        loop {
            let linha = c.proxima().expect("cena sem saída");
            if linha == "saida" {
                cena.saida = ler_saida(&mut c);
                break;
            }
            let (tag, resto) = separa(linha);
            match tag {
                "corte" => cena.cortes.push(CorteParaFolha {
                    titulo: resto.to_string(),
                    opcoes: Vec::new(),
                    detalhes: Vec::new(),
                }),
                "op" => {
                    let v = numeros(resto);
                    let corte = cena.cortes.last_mut().expect("op sem corte");
                    corte.opcoes.push(OpcaoEscala {
                        denominador: v[0],
                        caixa_m: [v[1], v[2], v[3], v[4]],
                    });
                }
                "det" => {
                    let campos: Vec<&str> = resto.split('\t').collect();
                    let diametro_cm: f64 = campos[0].parse().expect("diâmetro");
                    let croqui = ler_croqui(&mut c);
                    let corte = cena.cortes.last_mut().expect("det sem corte");
                    corte.detalhes.push(DetalheDoCorte {
                        croqui,
                        diametro_cm,
                        etiqueta: campos[1].to_string(),
                    });
                }
                "ocup" => {
                    let v = numeros(resto);
                    cena.ocupado.push(AreaOcupada {
                        folha: v[0] as usize,
                        caixa_mm: [v[1], v[2], v[3], v[4]],
                    });
                }
                "item" => {
                    let campos: Vec<&str> = resto.split('\t').collect();
                    let etiqueta = campos[0].to_string();
                    let motivo = campos.get(1).copied().unwrap_or("").to_string();
                    let croqui = if c.espia().is_some_and(|l| l.starts_with("croqui")) {
                        Ok(ler_croqui(&mut c))
                    } else {
                        Err(motivo)
                    };
                    cena.itens.push(ItemDobra { etiqueta, croqui });
                }
                "lq" => {
                    let campos: Vec<String> = resto.split('\t').map(str::to_string).collect();
                    let linha6: [String; 6] = campos.try_into().expect("lq com 6 campos");
                    cena.lq.push(linha6);
                }
                "lr" => {
                    let campos: Vec<String> = resto.split('\t').map(str::to_string).collect();
                    let linha4: [String; 4] = campos.try_into().expect("lr com 4 campos");
                    cena.lr.push(linha4);
                }
                outra => panic!("tag de cena desconhecida: {outra}"),
            }
        }
        cenas.push(cena);
    }
    cenas
}

/// Converte a saída do arranjo nos mesmos registros do arquivo.
fn registros(folhas: &[Folha]) -> Vec<Reg> {
    let mut out = Vec::new();
    for f in folhas {
        out.push(Reg::Folha);
        for c in &f.cortes {
            let mut nums = vec![c.denominador];
            nums.extend_from_slice(&c.bloco_mm);
            nums.extend_from_slice(&c.janela_mm);
            nums.extend_from_slice(&c.centro_uv_m);
            out.push(Reg::Corte {
                idx: c.corte,
                nums,
                fora: c.detalhes_fora.clone(),
            });
            out.push(Reg::Texto(texto_registro(&c.legenda)));
            for d in &c.detalhes {
                let mut nums = d.deslocamento_mm.to_vec();
                nums.extend_from_slice(&d.caixa_mm);
                out.push(Reg::Detalhe {
                    idx: d.indice,
                    nums,
                });
                out.push(Reg::Poli(pares(&d.pontos)));
                for t in &d.textos {
                    out.push(Reg::Texto(texto_registro(t)));
                }
            }
        }
        for t in &f.tabelas {
            out.push(Reg::Tabela(t.caixa_mm.to_vec()));
            for s in &t.linhas {
                let mut v = s[0].to_vec();
                v.extend_from_slice(&s[1]);
                out.push(Reg::Segmento(v));
            }
            for tx in &t.textos {
                out.push(Reg::Texto(texto_registro(tx)));
            }
            for b in &t.barras {
                out.push(Reg::Poli(pares(b)));
            }
        }
    }
    out
}

fn pares(p: &[[f64; 2]]) -> Vec<f64> {
    p.iter().flat_map(|q| q.iter().copied()).collect()
}

fn texto_registro(t: &aco_lista::folha::TextoFolha) -> Texto {
    Texto {
        x: t.ponto[0],
        y: t.ponto[1],
        altura: t.altura_mm,
        ang: t.angulo_rad,
        ancora: t.ancora,
        texto: t.texto.clone(),
    }
}

/// Registro de erro, como no arquivo.
fn registro_erro(e: &ErroFolha) -> Reg {
    match e {
        ErroFolha::CorteInvalido(i) => Reg::Erro {
            motivo: "corte_invalido".to_string(),
            idx: *i,
            nums: Vec::new(),
        },
        ErroFolha::NaoCabe {
            corte,
            largura_mm,
            altura_mm,
        } => Reg::Erro {
            motivo: "nao_cabe".to_string(),
            idx: *corte,
            nums: vec![*largura_mm, *altura_mm],
        },
        outro => panic!("erro inesperado no dourado: {outro}"),
    }
}

fn casa(a: &[f64], b: &[f64], tol: f64) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= tol)
}

/// Compara um registro obtido com o esperado, com as tolerâncias do cabeçalho.
fn casam(a: &Reg, b: &Reg) -> bool {
    match (a, b) {
        (Reg::Folha, Reg::Folha) => true,
        (
            Reg::Erro {
                motivo: ma,
                idx: ia,
                nums: na,
            },
            Reg::Erro {
                motivo: mb,
                idx: ib,
                nums: nb,
            },
        ) => ma == mb && ia == ib && casa(na, nb, TOL_ERRO),
        (
            Reg::Corte {
                idx: ia,
                nums: na,
                fora: fa,
            },
            Reg::Corte {
                idx: ib,
                nums: nb,
                fora: fb,
            },
        ) => {
            // Escala exata; mm com 1e-4; centro (em m, nos últimos 2) com 1e-4 mm convertido pela escala.
            let escala = na.first().copied().unwrap_or(1.0);
            ia == ib
                && fa == fb
                && na.len() == nb.len()
                && (escala - nb.first().copied().unwrap_or(0.0)).abs() <= 1e-9
                && casa(&na[1..9], &nb[1..9], TOL_MM)
                && casa(&na[9..11], &nb[9..11], TOL_MM * escala / 1000.0)
        }
        (Reg::Detalhe { idx: ia, nums: na }, Reg::Detalhe { idx: ib, nums: nb }) => {
            ia == ib && casa(na, nb, TOL_MM)
        }
        (Reg::Poli(pa), Reg::Poli(pb)) => casa(pa, pb, TOL_MM),
        (Reg::Tabela(pa), Reg::Tabela(pb)) => casa(pa, pb, TOL_MM),
        (Reg::Segmento(pa), Reg::Segmento(pb)) => casa(pa, pb, TOL_MM),
        (Reg::Texto(ta), Reg::Texto(tb)) => {
            ta.ancora == tb.ancora
                && ta.texto == tb.texto
                && (ta.x - tb.x).abs() <= TOL_MM
                && (ta.y - tb.y).abs() <= TOL_MM
                && (ta.altura - tb.altura).abs() <= TOL_MM
                && (ta.ang - tb.ang).abs() <= TOL_RAD
        }
        _ => false,
    }
}

#[test]
fn dourado_das_46_cenas_bate_com_o_prototipo() {
    let cenas = ler_cenas(DOURADO);
    assert_eq!(cenas.len(), CENAS_ESPERADAS, "cenas lidas do dourado");
    let mut erros = 0usize;
    for (n, cena) in cenas.iter().enumerate() {
        let mut tabelas: Vec<Tabela> =
            vec![tabela_de_dobra(&cena.itens), quadro_de_ferros(&cena.lq)];
        if !cena.lr.is_empty() {
            tabelas.push(quadro_resumo(10, &cena.lr, "99,99"));
        }
        let pedido = PedidoFolha {
            formato: cena.formato,
            cortes: cena.cortes.clone(),
            tabelas,
            ocupado: cena.ocupado.clone(),
        };
        let ours: Vec<Reg> = match arranjar_folhas(&pedido) {
            Ok(folhas) => registros(&folhas),
            Err(e) => {
                erros += 1;
                vec![registro_erro(&e)]
            }
        };
        assert_eq!(
            ours.len(),
            cena.saida.len(),
            "cena {n}: nº de registros (obtido {ours:?})"
        );
        for (k, (a, b)) in ours.iter().zip(cena.saida.iter()).enumerate() {
            assert!(
                casam(a, b),
                "cena {n}, registro {k}: obtido {a:?}, esperado {b:?}"
            );
        }
    }
    // Ao menos o caso de não caber e o de corte inválido do dourado são saídas de erro.
    assert!(erros >= 2, "casos de erro do dourado: {erros}");
}

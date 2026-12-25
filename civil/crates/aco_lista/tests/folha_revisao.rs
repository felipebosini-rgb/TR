//! Testes da revisão da Parte 7B (Opus): passam na entrega e matam os mutantes que sobreviveram.
//!
//! O principal é o oráculo das tabelas da prancha: a distribuição do aço é refeita aqui, conjunto a conjunto,
//! e comparada com o que está ESCRITO na folha (quadro e resumo), lido de volta pelos textos.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::BTreeMap;
use std::f64::consts::PI;

use aco_lista::croqui::{Croqui, LadoCroqui, croqui_do_eixo};
use aco_lista::folha::{
    AncoraTexto, AreaOcupada, CorteParaFolha, DetalheDoCorte, ErroFolha, Folha, FormatoFolha,
    ItemDobra, OpcaoEscala, PedidoFolha, Tabela, TextoFolha, arranjar_folhas, croqui_na_celula,
    quadro_de_ferros, quadro_resumo, tabela_de_dobra, tabelas_da_prancha,
};
use aco_lista::formato::{Gancho, Receita, eixo_plano};
use aco_lista::prancha::{PedidoPrancha, distribuir_aco};
use aco_lista::{Aco, AjustePosicao, Bitola, ListaDeFerros, PosicaoLista};

/// Gerador determinístico (xorshift64).
struct Sorteio(u64);

impl Sorteio {
    fn ate(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % (n as u64)) as usize
    }
    fn chance(&mut self, por_cento: usize) -> bool {
        self.ate(100) < por_cento
    }
}

fn arranja(formato: FormatoFolha, cortes: Vec<CorteParaFolha>, tabelas: Vec<Tabela>) -> Vec<Folha> {
    arranjar_folhas(&PedidoFolha {
        formato,
        cortes,
        tabelas,
        ocupado: Vec::new(),
    })
    .expect("arranjo")
}

/// Corte de `w × h` metros com as escalas dadas, sem título.
fn corte(w: f64, h: f64, escalas: &[f64], detalhes: Vec<DetalheDoCorte>) -> CorteParaFolha {
    CorteParaFolha {
        titulo: String::new(),
        opcoes: escalas
            .iter()
            .map(|e| OpcaoEscala {
                denominador: *e,
                caixa_m: [0.0, 0.0, w, h],
            })
            .collect(),
        detalhes,
    }
}

/// Croqui com os pontos dados (cm), um lado por trecho, cotas do comprimento e giros entre os trechos.
fn croqui_de(pontos: &[[f64; 2]]) -> Croqui {
    let ang = |k: usize| {
        let (a, b) = (pontos[k], pontos[k + 1]);
        (b[1] - a[1]).atan2(b[0] - a[0])
    };
    let lados: Vec<LadoCroqui> = (0..pontos.len() - 1)
        .map(|k| {
            let (a, b) = (pontos[k], pontos[k + 1]);
            let m = (b[0] - a[0]).hypot(b[1] - a[1]);
            LadoCroqui {
                inicio: a,
                fim: b,
                normal: [-(b[1] - a[1]) / m, (b[0] - a[0]) / m],
                cota_cm: m,
                cota_inteira: m.round() as u32,
                gancho: false,
                repetida: false,
            }
        })
        .collect();
    let giros = (1..lados.len())
        .map(|k| (ang(k) - ang(k - 1) + PI).rem_euclid(2.0 * PI) - PI)
        .collect::<Vec<f64>>();
    Croqui {
        pontos: pontos.to_vec(),
        raios_cm: vec![0.0; giros.len()],
        giros_rad: giros,
        lados,
        comprimento_cm: 0.0,
    }
}

fn detalhe(croqui: Croqui, etiqueta: &str) -> DetalheDoCorte {
    DetalheDoCorte {
        croqui,
        diametro_cm: 0.1,
        etiqueta: etiqueta.to_owned(),
    }
}

// ---------------------------------------------------------------------------------------------
// Tabelas da prancha
// ---------------------------------------------------------------------------------------------

/// Linhas de corpo da tabela `titulo`, lidas da folha: os textos entre dois traços horizontais são uma linha,
/// a que começa por texto centrado é o título, e a seguinte é o cabeçalho. `colunas`: onde cada célula começa.
fn ler_tabela(folhas: &[Folha], titulo: &str, colunas: &[f64]) -> Vec<Vec<String>> {
    let mut saida = Vec::new();
    for t in folhas.iter().flat_map(|f| &f.tabelas) {
        let mut ys: Vec<f64> = t
            .linhas
            .iter()
            .filter(|l| (l[0][1] - l[1][1]).abs() < 0.01)
            .map(|l| l[0][1])
            .collect();
        ys.sort_by(|a, b| b.total_cmp(a));
        let (mut dentro, mut cabecalho) = (false, false);
        for faixa in ys.windows(2) {
            let textos: Vec<&TextoFolha> = t
                .textos
                .iter()
                .filter(|x| x.ponto[1] < faixa[0] && x.ponto[1] > faixa[1])
                .collect();
            let Some(primeiro) = textos.first() else {
                continue;
            };
            if primeiro.ancora == AncoraTexto::Centro {
                dentro = primeiro.texto.starts_with(titulo);
                cabecalho = true;
                continue;
            }
            if dentro && !cabecalho {
                let mut linha = vec![String::new(); colunas.len()];
                for x in textos {
                    let rel = x.ponto[0] - t.caixa_mm[0] - 1.0;
                    let c = colunas.iter().position(|c| (c - rel).abs() < 0.01);
                    let celula = &mut linha[c.expect("coluna")];
                    if !celula.is_empty() {
                        celula.push(' ');
                    }
                    celula.push_str(&x.texto);
                }
                saida.push(linha);
            }
            cabecalho = false;
        }
    }
    saida
}

fn virgula(x: f64) -> String {
    format!("{x:.2}").replace('.', ",")
}

/// Refaz a conta de cada prancha conjunto a conjunto e lê o quadro e o resumo escritos na folha.
#[test]
fn quadro_e_resumo_escritos_batem_com_a_conta_refeita() {
    let bitolas = [Bitola::D8, Bitola::D12_5, Bitola::D20];
    let mut s = Sorteio(0x7b7b_2026);
    let (mut com_ver, mut com_sem, mut com_var, mut divididas) = (0, 0, 0, 0);
    for cena in 0..400 {
        let mut lista = ListaDeFerros {
            posicoes: Vec::new(),
            avisos: Vec::new(),
        };
        let mut conjuntos: Vec<(usize, u32)> = Vec::new(); // posição e barras de cada conjunto
        for i in 0..1 + s.ate(6) {
            let tamanhos: Vec<u32> = (0..s.ate(4)).map(|_| 1 + s.ate(9) as u32).collect();
            let c_unt = 100 + 10 * s.ate(80) as u32;
            let total: u32 = tamanhos.iter().sum();
            let reta = vec![[0.0, 0.0, 0.0], [f64::from(c_unt) / 100.0, 0.0, 0.0]];
            conjuntos.extend(tamanhos.iter().map(|t| (i, *t)));
            lista.posicoes.push(PosicaoLista {
                pos: 1 + 3 * i as u32,
                aco: if s.chance(20) { Aco::CA60 } else { Aco::CA50 },
                bitola: bitolas[s.ate(3)],
                quantidade: if total == 0 { 7 } else { total },
                c_unt_cm: c_unt,
                formato: "Reta".to_owned(),
                parametros_cm: vec![('A', c_unt as i32)],
                avulsa: total == 0,
                ajustada: false,
                quant_modelo: None,
                c_unt_modelo_cm: None,
                bitola_modelo: None,
                eixos: vec![reta; total as usize],
                conjuntos: tamanhos,
            });
        }
        for i in 0..lista.posicoes.len() {
            if s.chance(35) {
                let (pos, q) = (lista.posicoes[i].pos, lista.posicoes[i].quantidade);
                let ajuste = AjustePosicao {
                    quantidade: s.chance(50).then_some(q + 5),
                    c_unt_cm: s.chance(50).then_some(lista.posicoes[i].c_unt_cm + 50),
                    bitola: None,
                };
                lista.ajustar_posicao(pos, ajuste).expect("ajuste");
            }
        }
        let n = 1 + s.ate(3);
        let pedidos: Vec<PedidoPrancha> = (0..n)
            .map(|k| PedidoPrancha {
                nome: format!("P{k}"),
                mostrados: (0..conjuntos.len()).filter(|_| s.chance(60)).collect(),
                contam: s
                    .chance(30)
                    .then(|| (0..conjuntos.len()).filter(|_| s.chance(50)).collect()),
                sem_barra: lista
                    .posicoes
                    .iter()
                    .filter(|p| p.eixos.is_empty() && s.chance(60))
                    .map(|p| p.pos)
                    .collect(),
            })
            .collect();
        let conta = |k: usize, c: usize| {
            pedidos[k].mostrados.contains(&c)
                && pedidos[k].contam.as_ref().is_none_or(|v| v.contains(&c))
        };
        let dono = |c: usize| (0..n).find(|&k| conta(k, c));
        let perda = [0.0, 0.07, 0.10, 0.29][s.ate(4)];
        let aco = distribuir_aco(&lista, &pedidos).expect("distribuição");
        for k in 0..n {
            let mut quadro: Vec<Vec<String>> = Vec::new();
            let mut aco_cm: BTreeMap<(Aco, Bitola), u64> = BTreeMap::new();
            let mut avisos = 0;
            for (i, p) in lista.posicoes.iter().enumerate() {
                let meus: Vec<usize> = (0..conjuntos.len())
                    .filter(|&c| conjuntos[c].0 == i)
                    .collect();
                let (mut q, mut ver, mut sem, mut inteira) = (0, Vec::new(), 0, true);
                if meus.is_empty() {
                    match (0..n).find(|&j| pedidos[j].sem_barra.contains(&p.pos)) {
                        Some(d) if d == k => q = p.quantidade,
                        Some(d) if pedidos[k].sem_barra.contains(&p.pos) => ver.push(d),
                        _ => {}
                    }
                } else {
                    inteira = meus.iter().all(|&c| dono(c) == Some(k));
                    for &c in &meus {
                        match dono(c) {
                            Some(d) if d == k => q += conjuntos[c].1,
                            d if pedidos[k].mostrados.contains(&c) => match d {
                                Some(d) => ver.push(d),
                                None => sem += conjuntos[c].1,
                            },
                            _ => {}
                        }
                    }
                    if inteira {
                        q = p.quantidade;
                    }
                }
                ver.sort_unstable();
                ver.dedup();
                if q == 0 && ver.is_empty() && sem == 0 {
                    continue;
                }
                // Dividida perde o `VAR.` da quantidade, mas não o do comprimento.
                let var = if inteira {
                    p.ajustada
                } else {
                    p.c_unt_modelo_cm.is_some()
                };
                let mut obs: Vec<String> = Vec::new();
                if q > 0 && p.avulsa {
                    obs.push("avulsa".to_owned());
                }
                if q > 0 && var {
                    obs.push("VAR.".to_owned());
                    com_var += 1;
                }
                // Ordem da OBS: «N barras sem prancha» antes do «ver …» (regra M3 da revisão).
                if sem > 0 {
                    obs.push(format!(
                        "{sem} {} sem prancha",
                        if sem == 1 { "barra" } else { "barras" }
                    ));
                    com_sem += 1;
                }
                if !ver.is_empty() {
                    let nomes: Vec<String> = ver.iter().map(|d| format!("P{d}")).collect();
                    obs.push(format!(
                        "ver {}{} {}",
                        if q > 0 { "também " } else { "" },
                        if ver.len() == 1 {
                            "prancha"
                        } else {
                            "pranchas"
                        },
                        nomes.join(", ")
                    ));
                    com_ver += 1;
                }
                divididas += usize::from(!inteira && q > 0);
                let c_tot = u64::from(q) * u64::from(p.c_unt_cm);
                let traco = |x: String| if q > 0 { x } else { "-".to_owned() };
                quadro.push(vec![
                    format!("N{}", p.pos),
                    p.bitola.texto_mm().to_owned(),
                    traco(q.to_string()),
                    p.c_unt_cm.to_string(),
                    traco(c_tot.to_string()),
                    obs.join(", "),
                ]);
                if q > 0 {
                    *aco_cm.entry((p.aco, p.bitola)).or_default() += c_tot;
                    avisos += usize::from(p.c_unt_modelo_cm.is_some_and(|m| m != p.c_unt_cm));
                }
            }
            let t = tabelas_da_prancha(&lista, &aco, k, perda).expect("tabelas");
            assert_eq!(
                t.avisos.len(),
                avisos,
                "cena {cena} prancha {k}: {:?}",
                t.avisos
            );
            let folhas = arranja(FormatoFolha::A1, Vec::new(), t.tabelas);
            assert_eq!(
                ler_tabela(
                    &folhas,
                    "LISTA DE FERROS",
                    &[0.0, 15.0, 28.0, 45.0, 62.0, 82.0]
                ),
                quadro,
                "cena {cena} prancha {k}: quadro"
            );
            let mut resumo: Vec<Vec<String>> = Vec::new();
            let mut total = 0.0;
            for ((a, b), cm) in &aco_cm {
                let m = *cm as f64 / 100.0 * (1.0 + perda);
                total += m * b.massa_nominal_kg_m();
                resumo.push(vec![
                    a.to_string(),
                    b.texto_mm().to_owned(),
                    virgula(m),
                    virgula(m * b.massa_nominal_kg_m()),
                ]);
            }
            if !resumo.is_empty() {
                let vazio = String::new;
                resumo.push(vec![vazio(), vazio(), "TOTAL".to_owned(), virgula(total)]);
            }
            assert_eq!(
                ler_tabela(&folhas, "RESUMO", &[0.0, 20.0, 48.0, 82.0]),
                resumo,
                "cena {cena} prancha {k}: resumo"
            );
            let pct = [(0.0, "+0%"), (0.07, "+7%"), (0.10, "+10%"), (0.29, "+29%")]
                .iter()
                .find(|(p, _)| (p - perda).abs() < 1e-9)
                .expect("perda")
                .1;
            let titulos = folhas
                .iter()
                .flat_map(|f| &f.tabelas)
                .flat_map(|t| &t.textos)
                .filter(|x| x.texto == format!("RESUMO {pct}"))
                .count();
            assert_eq!(
                titulos,
                usize::from(!aco_cm.is_empty()),
                "título do resumo {pct}"
            );
        }
    }
    assert!(com_ver > 100 && com_sem > 100 && com_var > 100 && divididas > 100);
}

/// Resumo mais alto que a coluna não abre coluna nova: continua a do quadro e se parte.
#[test]
fn resumo_maior_que_a_coluna_aproveita_a_coluna_do_quadro() {
    let linha = |t: &str| [t.to_owned(), t.to_owned(), t.to_owned(), t.to_owned()];
    let quadro = quadro_de_ferros(&[["N1", "8", "1", "1", "1", ""].map(str::to_owned)]);
    let resumo = quadro_resumo(10, &vec![linha("1"); 60], "9");
    let folhas = arranja(FormatoFolha::A3, Vec::new(), vec![quadro, resumo]);
    assert_eq!(folhas.len(), 1);
    assert_eq!(
        folhas[0].tabelas.len(),
        2,
        "quadro + começo do resumo, e a continuação"
    );
}

/// Croqui sem lugar para as cotas: a lista fica em no máximo duas linhas, e cortada termina em «…».
#[test]
fn lista_de_cotas_ocupa_no_maximo_duas_linhas() {
    let pontos: Vec<[f64; 2]> = (0..40)
        .map(|k| [3.0 * f64::from(k), if k % 2 == 0 { 0.0 } else { 200.0 }])
        .collect();
    let c = croqui_de(&pontos);
    assert!(croqui_na_celula(&c, 54.0, 20.0).expect("desenho").sem_cota);
    let item = ItemDobra {
        etiqueta: "N1".to_owned(),
        croqui: Ok(c),
    };
    let folhas = arranja(FormatoFolha::A1, Vec::new(), vec![tabela_de_dobra(&[item])]);
    let t = &folhas[0].tabelas[0];
    let textos: Vec<&str> = t.textos.iter().skip(2).map(|x| x.texto.as_str()).collect();
    assert_eq!(textos.len(), 2, "{textos:?}");
    assert!(textos[0].starts_with("cotas 200, ") && textos[1].ends_with('…'));
    assert_eq!(t.barras.len(), 1, "a barra sai mesmo sem cota");
}

// ---------------------------------------------------------------------------------------------
// Textos, células e detalhes
// ---------------------------------------------------------------------------------------------

/// Texto ancorado à esquerda: a caixa vai de `x` a `x + letras · 0,8 · altura`.
#[test]
fn cantos_do_texto_a_esquerda() {
    let t = TextoFolha {
        texto: "ABCDE".to_owned(),
        ponto: [10.0, 20.0],
        altura_mm: 2.5,
        angulo_rad: 0.0,
        ancora: AncoraTexto::Esquerda,
    };
    let quer = [[9.0, 17.75], [21.0, 17.75], [21.0, 22.25], [9.0, 22.25]];
    for (c, q) in t.cantos(1.0).iter().zip(quer) {
        assert!(
            (c[0] - q[0]).abs() < 1e-9 && (c[1] - q[1]).abs() < 1e-9,
            "{c:?}"
        );
    }
}

/// Giro não finito ou lado nulo no meio da barra: sem desenho.
#[test]
fn croqui_com_giro_nao_finito_ou_lado_nulo_nao_tem_desenho() {
    let bom = croqui_de(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [40.0, 50.0]]);
    assert!(croqui_na_celula(&bom, 54.0, 20.0).is_some());
    for g in [f64::NAN, f64::INFINITY] {
        let mut c = bom.clone();
        c.giros_rad[1] = g;
        assert!(croqui_na_celula(&c, 54.0, 20.0).is_none(), "giro {g}");
    }
    let mut c = bom.clone();
    c.lados[1].fim = c.lados[1].inicio;
    assert!(croqui_na_celula(&c, 54.0, 20.0).is_none(), "lado nulo");
}

/// Outro trecho da barra a 0,1 mm da caixa da cota (já com a folga) não a empurra, de nenhum dos lados.
#[test]
fn cota_fica_no_lugar_com_vizinho_encostado_na_folga() {
    // 1:10, 1 cm = 1 mm. Lado de 40 mm com a cota «40»: caixa com folga de x 17,45 a 22,55 e y até 4,05.
    for vizinho in [
        [[22.65, 20.0], [22.65, 3.0]],
        [[17.35, 20.0], [17.35, 3.0]],
        [[10.0, 4.15], [30.0, 4.15]],
        [[30.0, 4.15], [10.0, 4.15]],
    ] {
        for normal in [[0.0, 1.0], [0.0, -1.0]] {
            let y = |p: [f64; 2]| [p[0], p[1] * normal[1]];
            let mut c = croqui_de(&[[0.0, 0.0], [40.0, 0.0]]);
            c.lados[0].normal = normal;
            c.pontos
                .extend([[60.0, 0.0], [60.0, 20.0], [30.0, 20.0]].map(y));
            c.pontos.extend(vizinho.map(y));
            let folhas = arranja(
                FormatoFolha::A1,
                vec![corte(1.0, 1.0, &[10.0], vec![detalhe(c, "N1")])],
                Vec::new(),
            );
            let d = &folhas[0].cortes[0].detalhes[0];
            let cota = &d.textos[0];
            assert_eq!(cota.texto, "40");
            assert!(
                (cota.ponto[0] - d.deslocamento_mm[0] - 20.0).abs() < 1e-9,
                "{vizinho:?}"
            );
            let dy = cota.ponto[1] - d.deslocamento_mm[1];
            assert!(
                (dy - 2.25 * normal[1]).abs() < 1e-9,
                "{vizinho:?} {normal:?}: {dy}"
            );
        }
    }
}

/// Detalhe tão alto quanto largo vai embaixo do corte.
#[test]
fn detalhe_quadrado_vai_embaixo() {
    let c = croqui_de(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]]);
    let folhas = arranja(
        FormatoFolha::A1,
        vec![corte(5.0, 3.0, &[50.0], vec![detalhe(c, "N1")])],
        Vec::new(),
    );
    let d = &folhas[0].cortes[0].detalhes[0];
    assert!(
        d.deslocamento_mm[0].abs() < f64::MIN_POSITIVE && d.caixa_mm[3] < 0.0,
        "{d:?}"
    );
}

/// Dois detalhes de pé, um acima do outro com 2 mm entre as pontas, ficam a 4 mm um do outro, em qualquer ordem.
#[test]
fn detalhes_de_pe_quase_em_linha_ficam_a_4_mm() {
    let de_pe = |v: f64| croqui_de(&[[50.0, v], [50.0, v + 300.0]]);
    for [v0, v1] in [[0.0, 310.0], [310.0, 0.0]] {
        let detalhes = vec![detalhe(de_pe(v0), "N1"), detalhe(de_pe(v1), "N2")];
        let folhas = arranja(
            FormatoFolha::A1,
            vec![corte(5.0, 6.2, &[50.0], detalhes)],
            Vec::new(),
        );
        let d = &folhas[0].cortes[0].detalhes;
        let (a, b) = (d[0].caixa_mm, d[1].caixa_mm);
        let dx = (b[0] - a[2]).max(a[0] - b[2]);
        let dy = (b[1] - a[3]).max(a[1] - b[3]);
        assert!(dx.max(dy) > 4.0 - 0.002, "{a:?} {b:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Escala, folhas e entradas ruins
// ---------------------------------------------------------------------------------------------

fn escalas(folhas: &[Folha]) -> Vec<f64> {
    let mut v: Vec<(usize, f64)> = folhas
        .iter()
        .flat_map(|f| &f.cortes)
        .map(|c| (c.corte, c.denominador))
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// Ao juntar numa folha só, o corte pequeno só reduz o que precisa: 1:25 ao lado de um corte de 1:50.
#[test]
fn corte_pequeno_so_reduz_o_que_precisa_para_juntar() {
    let folhas = arranja(
        FormatoFolha::A1,
        vec![
            corte(30.0, 15.0, &[25.0, 50.0], Vec::new()),
            corte(5.0, 5.2, &[20.0, 25.0, 50.0], Vec::new()),
        ],
        Vec::new(),
    );
    assert_eq!(folhas.len(), 1);
    assert_eq!(format!("{:?}", escalas(&folhas)), "[50.0, 25.0]");
}

/// Folha 1 já em uso: dois cortes nas folhas 0 e 1 não são reduzidos; com três, que abririam a folha 2, são.
#[test]
fn folha_ja_em_uso_conta_antes_de_reduzir_a_escala() {
    let ocupado = AreaOcupada {
        folha: 1,
        caixa_mm: [800.0, 50.0, 830.0, 60.0],
    };
    for (cortes, ocupado, folhas, escala) in [
        (2, vec![], 1, 50.0),
        (2, vec![ocupado], 2, 20.0),
        (3, vec![ocupado], 2, 50.0),
    ] {
        let r = arranjar_folhas(&PedidoFolha {
            formato: FormatoFolha::A1,
            cortes: vec![corte(14.0, 10.0, &[20.0, 50.0], Vec::new()); cortes],
            tabelas: Vec::new(),
            ocupado,
        })
        .expect("arranjo");
        assert_eq!(r.len(), folhas, "{cortes} cortes");
        assert_eq!(
            format!("{:?}", escalas(&r)),
            format!("{:?}", vec![escala; cortes])
        );
    }
}

/// Diâmetro zero ou negativo, e área ocupada invertida só na vertical: erro próprio.
#[test]
fn diametro_nulo_e_ocupado_invertido_na_vertical() {
    for d in [0.0, -1.0] {
        let mut det = detalhe(croqui_de(&[[0.0, 0.0], [100.0, 0.0]]), "N1");
        det.diametro_cm = d;
        let p = PedidoFolha {
            formato: FormatoFolha::A1,
            cortes: vec![corte(5.0, 3.0, &[50.0], vec![det])],
            tabelas: Vec::new(),
            ocupado: Vec::new(),
        };
        let quer = ErroFolha::DetalheInvalido {
            corte: 0,
            detalhe: 0,
        };
        assert_eq!(arranjar_folhas(&p), Err(quer));
    }
    let p = PedidoFolha {
        formato: FormatoFolha::A1,
        cortes: Vec::new(),
        tabelas: Vec::new(),
        ocupado: vec![AreaOcupada {
            folha: 0,
            caixa_mm: [100.0, 200.0, 300.0, 150.0],
        }],
    };
    assert_eq!(arranjar_folhas(&p), Err(ErroFolha::OcupadoInvalido(0)));
}

// ---------------------------------------------------------------------------------------------
// 7A: estribo com um gancho só
// ---------------------------------------------------------------------------------------------

/// Quase retângulo com um gancho só de 14 cm: 3º canto para o outro lado ou de 45°, ou um lado 0,5 a 1,5 cm
/// maior que o oposto. Não é estribo fechado: a ponta é lado cotado (16 cm com o ajuste do canto).
#[test]
fn quase_retangulo_com_um_gancho_so_nao_e_estribo() {
    let casos: [([f64; 4], [f64; 3]); 5] = [
        ([20.0, 50.0, 20.0, 50.0], [90.0, 90.0, -90.0]),
        ([20.0, 50.0, 20.0, 50.0], [90.0, 90.0, 45.0]),
        ([20.0, 50.0, 20.5, 50.0], [90.0; 3]),
        ([20.0, 50.0, 21.5, 50.0], [90.0; 3]),
        ([20.0, 50.0, 20.0, 51.5], [90.0; 3]),
    ];
    for (cotas, graus) in casos {
        for no_fim in [true, false] {
            let g = Some(Gancho {
                desvio_rad: 135.0_f64.to_radians(),
                ponta_cm: 14.0,
            });
            let receita = Receita {
                cotas_cm: cotas.to_vec(),
                desvios_rad: graus.iter().map(|g| g.to_radians()).collect(),
                gancho_inicio: if no_fim { None } else { g },
                gancho_fim: if no_fim { g } else { None },
            };
            let eixo: Vec<[f64; 3]> = eixo_plano(&receita, 1.6, 0.8)
                .expect("eixo")
                .polilinha(PI / 18.0)
                .expect("polilinha")
                .iter()
                .map(|p| [p.x / 100.0, p.y / 100.0, 0.0])
                .collect();
            let c = croqui_do_eixo(&eixo, 0.8).expect("croqui");
            assert_eq!(c.lados.len(), 5);
            assert!(
                c.lados.iter().all(|l| !l.gancho),
                "{cotas:?} {graus:?} {no_fim}"
            );
        }
    }
}

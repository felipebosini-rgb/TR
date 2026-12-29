//! Regras das cotas da prancha de fôrma (Parte 2B), conta à mão, copiadas de `testes2b.py` do
//! protótipo (que tem as esperadas): tabela `ESPERADO` das 9 peças nos giros 0, 37,437 e 30,05
//! graus (com deslocamento de UTM); textos (C2); cadeias sorteadas e de cadeia fechada (C3); letras
//! livres nas 26 peças a 1:50 e 1:100 (C6); deslocamento; galeria; laje com viga no teto; locação;
//! quadro; erros; determinismo e tempo.
//!
//! As cadeias sorteadas com letras (C4, elevações juntas) ficam nos testes internos de
//! `forma_cotas/lugares.rs`, porque `poe_cadeia` não é pública.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr
)]

mod forma_cotas_comum;
mod forma_vista_comum;

// Cada teste usa só parte do auxiliar.
#[allow(dead_code)]
#[path = "forma_vista_comum/ajuda.rs"]
mod ajuda;

use std::collections::BTreeSet;
use std::time::Instant;

use aco_lista::forma_cotas::{
    CadeiaFechada, CorteMarcado, DesenhoCotado, DesenhoDaFolha, ErroFormaCotas, Origem,
    TipoDeLocacao, TipoDeTraco, cadeia, circulos_da_vista, cotar, fechar_cadeia, locacao, quadro,
    sugerir_cortes, texto_cm, texto_elevacao,
};
use aco_lista::forma_vista::{ErroFormaVista, PecaForma, PedidoDeVista, Referencial, VistaDaPeca};
use forma_cotas_comum as gc;

/// Coordenadas da origem UTM usadas nos giros de 30,05 graus (`UTM` do protótipo).
const UTM: [f64; 3] = [712345.67, 7012345.67, 812.3];
/// Nomes dos cortes sugeridos, na ordem da folha.
const NOMES_CORTES: [&str; 3] = ["A-A", "B-B", "C-C"];

/// Peça do dourado de vista, girada em planta e deslocada (`roda` do protótipo, sem a volta à origem
/// que `PecaForma::nova` já faz).
/// Malha do dourado: a do arquivo de cotas (os 17 novos) ou a de `tests/dados/forma_vista/`.
fn peca_de_vista(nome: &str) -> forma_vista_comum::Peca {
    match gc::texto_da_malha(nome) {
        Some(t) => forma_vista_comum::ler(&t).expect("malha do dourado de cotas"),
        None => forma_vista_comum::carregar(nome),
    }
}

fn peca(nome: &str, graus: f64, o: [f64; 3]) -> PecaForma {
    let arq = peca_de_vista(nome);
    let m = ajuda::malha_de(&arq);
    PecaForma::nova(&ajuda::gira_malha(&m, graus, o)).expect("a malha do dourado de vista é aceita")
}

/// Vista com olhar e plano dados, com as linhas ocultas.
fn vista(pc: &PecaForma, r: &Referencial, olhar: [f64; 3], plano: Option<f64>) -> VistaDaPeca {
    pc.vista(
        r,
        &PedidoDeVista {
            olhar,
            plano,
            ocultas: true,
        },
    )
    .expect("vista da peça")
}

/// Marcas dos cortes marcados (A e B), como na folha.
fn marcas_da_folha(cortes: &[aco_lista::forma_cotas::CorteSugerido; 3]) -> Vec<CorteMarcado> {
    cortes
        .iter()
        .zip(NOMES_CORTES.iter())
        .filter(|(c, _)| c.marcado)
        .map(|(c, n)| CorteMarcado {
            nome: n[..1].to_string(),
            olhar: c.olhar,
            plano: c.plano,
        })
        .collect()
}

/// Folha inteira da peça, na ordem planta, [teto], frente, lateral, A-A, B-B, C-C, cotada na escala e
/// z0 dados. Devolve cada desenho com a vista e o desenho cotado.
fn folha(
    pc: &PecaForma,
    escala: f64,
    z0: f64,
    teto: bool,
) -> Vec<(&'static str, VistaDaPeca, DesenhoCotado)> {
    let r = pc.referencial();
    let cortes = sugerir_cortes(pc, &r);
    let marcas = marcas_da_folha(&cortes);
    let mut ds: Vec<(&'static str, VistaDaPeca, Vec<CorteMarcado>)> = vec![(
        "planta",
        vista(pc, &r, [0.0, 0.0, -1.0], None),
        marcas.clone(),
    )];
    if teto {
        ds.push((
            "teto",
            pc.planta_de_teto(&r, true).expect("planta de teto"),
            marcas.clone(),
        ));
    }
    ds.push(("frente", vista(pc, &r, r.e1, None), Vec::new()));
    ds.push((
        "lateral",
        vista(pc, &r, [-r.e0[0], -r.e0[1], -r.e0[2]], None),
        Vec::new(),
    ));
    for (c, n) in cortes.iter().zip(NOMES_CORTES.iter()) {
        ds.push((*n, vista(pc, &r, c.olhar, Some(c.plano)), Vec::new()));
    }
    let entrada: Vec<DesenhoDaFolha<'_>> = ds
        .iter()
        .map(|(_, v, m)| DesenhoDaFolha {
            vista: v,
            cortes: m,
        })
        .collect();
    let cotados = cotar(&entrada, escala, z0, &r).expect("folha cotada");
    ds.into_iter()
        .zip(cotados)
        .map(|((nome, v, _), c)| (nome, v, c))
        .collect()
}

/// Textos de um eixo (0 horizontal, 1 vertical), na ordem das cotas.
fn textos(p: &DesenhoCotado, eixo: u8) -> Vec<String> {
    p.cotas
        .iter()
        .filter(|c| c.eixo == eixo)
        .map(|c| c.texto.clone())
        .collect()
}

/// Mesmos textos, sem olhar a ordem (como `esp_ok` do protótipo).
fn iguais_sem_ordem(a: &[String], b: &[&str]) -> bool {
    let mut x: Vec<String> = a.to_vec();
    let mut y: Vec<String> = b.iter().map(|s| s.to_string()).collect();
    x.sort();
    y.sort();
    x == y
}

/// Textos das parciais de uma cadeia, em cm, como `textos(pos)` do protótipo.
fn textos_da_cadeia(pos: &[f64]) -> Vec<String> {
    fechar_cadeia(pos, &[], None)
        .expect("cadeia fecha")
        .parciais_mm
        .iter()
        .map(|u| texto_cm(*u as f64 / 1000.0))
        .collect()
}

/// Tabela `ESPERADO` do protótipo: peça, desenho, textos horizontais e verticais, nos giros 0.
/// Um desenho esperado: nome, textos horizontais e verticais.
type Esperado = (&'static str, Vec<&'static str>, Vec<&'static str>);

/// Tabela de uma peça: nome da peça e os desenhos esperados.
fn esperado() -> Vec<(&'static str, Vec<Esperado>)> {
    vec![
        (
            "pilar40",
            vec![
                ("planta", vec!["40"], vec!["40"]),
                ("frente", vec!["(40)"], vec!["300"]),
                ("lateral", vec!["(40)"], vec!["(300)"]),
            ],
        ),
        (
            "dente_250",
            vec![
                ("planta", vec!["250", "300", "250", "(800)"], vec!["200"]),
                (
                    "frente",
                    vec!["(250)", "(300)", "(250)", "(800)"],
                    vec!["200", "100", "(300)"],
                ),
                ("lateral", vec!["(200)"], vec!["(200)", "(100)", "(300)"]),
            ],
        ),
        (
            "terco_333",
            vec![
                (
                    "planta",
                    vec!["200"],
                    vec!["33,3", "33,3", "33,3", "(99,9)"],
                ),
                ("frente", vec!["(200)"], vec!["100", "50", "(150)"]),
                (
                    "lateral",
                    vec!["(33,3)", "(33,3)", "(33,3)", "(99,9)"],
                    vec!["(100)", "(50)", "(150)"],
                ),
            ],
        ),
        (
            "quebrada",
            vec![
                ("planta", vec!["200"], vec!["33,4", "33,3", "33,3", "(100)"]),
                ("frente", vec!["(200)"], vec!["100", "50", "(150)"]),
            ],
        ),
        ("galeria", vec![("planta", vec!["800"], vec!["600"])]),
        ("nariz", vec![("planta", vec!["675"], vec!["150"])]),
        ("nariz_torto", vec![("planta", vec!["675"], vec!["150"])]),
        (
            "laje_viga",
            vec![
                ("planta", vec!["400"], vec!["500"]),
                ("frente", vec!["(400)"], vec!["40", "15", "(55)"]),
                (
                    "lateral",
                    vec!["380", "20", "100", "(500)"],
                    vec!["(40)", "(15)", "(55)"],
                ),
            ],
        ),
        ("placa_fina", vec![("planta", vec!["200"], vec!["12"])]),
    ]
}

/// Tabela `ESPERADO`: 9 peças, nos giros 0, 37,437 graus (com e sem UTM) e 30,05 graus com UTM.
#[test]
fn tabela_esperado_nos_giros() {
    let giros: [(f64, [f64; 3]); 4] = [
        (0.0, [0.0, 0.0, 0.0]),
        (37.437, [0.0123, 0.0047, 0.0031]),
        (37.437, UTM),
        (30.05, UTM),
    ];
    for (nome, desenhos) in esperado() {
        for (graus, o) in giros {
            let pc = peca(nome, graus, o);
            let cotados = folha(&pc, 50.0, 0.0, false);
            for (d, h, v) in &desenhos {
                let (_, _, p) = cotados
                    .iter()
                    .find(|(n, _, _)| n == d)
                    .unwrap_or_else(|| panic!("{nome}: falta o desenho {d}"));
                let hh = textos(p, 0);
                let vv = textos(p, 1);
                assert!(
                    iguais_sem_ordem(&hh, h) && iguais_sem_ordem(&vv, v),
                    "{nome} giro {graus} {o:?} {d}: horizontal {hh:?} contra {h:?}; vertical {vv:?} contra {v:?}"
                );
            }
        }
    }
}

/// C2: textos em cm, elevações e quadro.
#[test]
fn textos_em_cm_e_elevacao() {
    let esp: [(f64, &str); 11] = [
        (0.333, "33,3"),
        (1.403, "140,3"),
        (1.4, "140"),
        (0.8, "80"),
        (0.1225, "12,3"),
        (0.12249, "12,2"),
        (0.0004, "0"),
        (0.0005, "0,1"),
        (10.0, "1000"),
        (0.3334, "33,3"),
        (1.2345, "123,5"),
    ];
    for (d, t) in esp {
        assert_eq!(texto_cm(d), t, "cm de {d}");
    }
    assert_eq!(texto_cm(0.0), "0", "zero vira «0»");
    let esp_el: [(f64, &str); 9] = [
        (109.0, "EL. 109,00"),
        (104.755, "EL. 104,755"),
        (-3.5, "EL. -3,50"),
        (0.0, "EL. 0,00"),
        (-0.004, "EL. -0,004"),
        (812.3, "EL. 812,30"),
        (99.9996, "EL. 100,00"),
        (-0.0001, "EL. 0,00"),
        (7.05, "EL. 7,05"),
    ];
    for (z, t) in esp_el {
        assert_eq!(texto_elevacao(z), t, "elevação de {z}");
    }
    assert_eq!(
        texto_elevacao(-0.0001),
        "EL. 0,00",
        "−0,1 mm não leva sinal"
    );
}

/// C3: cadeias sorteadas fecham, e nenhuma cota (nem a total) fica a mais de 1 mm da medida real.
#[test]
fn cadeias_sorteadas_fecham_a_1_mm() {
    let mut g = gc::Lcg::novo(3);
    let mut pior = 0.0_f64;
    for _ in 0..20_000 {
        let n = g.inteiro(1, 11);
        let mut pos = vec![0.0];
        for _ in 0..n {
            let d = g.entre(0.0015, 3.0);
            pos.push(pos.last().copied().unwrap_or(0.0) + d);
        }
        let c = fechar_cadeia(&pos, &[], None).expect("cadeia sorteada fecha");
        assert_eq!(
            c.parciais_mm.iter().sum::<i64>(),
            c.total_mm,
            "a soma das parciais é a total"
        );
        let real: Vec<f64> = pos.windows(2).map(|w| (w[1] - w[0]) * 1000.0).collect();
        let total_real =
            (pos.last().copied().unwrap_or(0.0) - pos.first().copied().unwrap_or(0.0)) * 1000.0;
        for (u, r) in c.parciais_mm.iter().zip(real.iter()) {
            pior = pior.max((*u as f64 - r).abs());
        }
        pior = pior.max((c.total_mm as f64 - total_real).abs());
    }
    assert!(pior <= 1.002, "pior erro {pior:.4} mm");
}

/// C3: número já cotado repete-se; número que não fecha é esquecido.
#[test]
fn numero_ja_cotado() {
    let pos = [0.0, 0.3334, 0.6668, 1.0002];
    let a = fechar_cadeia(&pos, &[None, None, Some(334)], Some(1000)).expect("fecha");
    assert_eq!(a.parciais_mm, vec![333, 333, 334]);
    assert_eq!(a.total_mm, 1000);
    assert!(a.acertadas.is_empty());
    let b = fechar_cadeia(&pos, &[Some(333), Some(333), Some(333)], Some(1000)).expect("fecha");
    assert_eq!(
        b.parciais_mm,
        vec![334, 333, 333],
        "a total de 1000 não cabe nos três de 333"
    );
}

/// C6: nenhuma letra cruzada nas 49 peças, a 1:20, 1:50, 1:100 e 1:200 (com giro de 37,437 graus nas
/// de 1:100 e 1:20), com 0,3 mm de folga para toda linha; e a chamada de cada Ø a 0,4 mm ou mais de
/// toda letra de outra cota. Verificador por amostra, independente de `seg_caixa`.
#[test]
fn nenhuma_letra_cruzada_nas_49_pecas() {
    let pasta = format!("{}/tests/dados/forma_cotas", env!("CARGO_MANIFEST_DIR"));
    let mut nomes: Vec<String> = std::fs::read_dir(&pasta)
        .expect("pasta das cotas")
        .filter_map(|e| e.ok())
        .map(|e| {
            e.file_name()
                .to_string_lossy()
                .trim_end_matches(".txt")
                .to_string()
        })
        .collect();
    nomes.sort();
    assert_eq!(nomes.len(), 49);
    for nome in &nomes {
        for (escala, graus) in [(20.0, 37.437), (50.0, 0.0), (100.0, 37.437), (200.0, 0.0)] {
            let pc = peca(nome, graus, [0.0, 0.0, 0.0]);
            for (d, v, p) in folha(&pc, escala, 0.0, true) {
                let f = 1000.0 / escala;
                let m = |q: [f64; 2]| [(q[0] - p.canto_m[0]) * f, (q[1] - p.canto_m[1]) * f];
                let mut segs: Vec<[[f64; 2]; 2]> = Vec::new();
                for s in v.visiveis.iter().chain(v.ocultas.iter()) {
                    segs.push([m(s[0]), m(s[1])]);
                }
                for reg in &v.regioes {
                    let mut laco = vec![reg.fora.clone()];
                    laco.extend(reg.vazios.iter().cloned());
                    for l in laco {
                        if let Some(&ult) = l.last() {
                            let mut ant = ult;
                            for &q in &l {
                                segs.push([m(ant), m(q)]);
                                ant = q;
                            }
                        }
                    }
                }
                segs.extend(p.tracos.iter().map(|t| [t.a, t.b]));
                for mk in &p.marcas {
                    segs.extend(mk.grossos.iter().copied());
                    segs.extend(mk.finos.iter().copied());
                }
                let caixas: Vec<[f64; 4]> = p.letras.iter().map(|l| l.caixa).collect();
                let ruins = gc::conflitos(&caixas, &segs, 0.3);
                assert!(ruins.is_empty(), "{nome} 1:{escala} {d}: {ruins:?}");
                assert!(
                    p.diametros.iter().all(|x| x.livre),
                    "{nome} 1:{escala} {d}: Ø sem posição livre"
                );
                // Chamada e referência de cada Ø: 0,4 mm ou mais de toda letra de outra cota.
                for tr in &p.tracos {
                    let Origem::Diametro(dono) = tr.origem else {
                        continue;
                    };
                    if !matches!(tr.tipo, TipoDeTraco::Chamada | TipoDeTraco::Referencia) {
                        continue;
                    }
                    for l in &p.letras {
                        if l.origem == Origem::Diametro(dono) {
                            continue;
                        }
                        let ruins = gc::conflitos(&[l.caixa], &[[tr.a, tr.b]], 0.4);
                        assert!(
                            ruins.is_empty(),
                            "{nome} 1:{escala} {d}: chamada do Ø {dono} a menos de 0,4 mm de «{}»",
                            l.texto
                        );
                    }
                }
            }
        }
    }
}

/// Deslocamento: `parede_furo` e `bloco_vao` deslocados 5 mm e girados 30,05 graus dão as mesmas
/// cotas em texto (por desenho, sem olhar a ordem dentro de cada eixo).
#[test]
fn deslocamento_nao_muda_as_cotas() {
    for nome in ["parede_furo", "bloco_vao"] {
        let base = folha(&peca(nome, 0.0, [0.0, 0.0, 0.0]), 50.0, 0.0, false);
        for o in [[0.005, 0.0, 0.0], UTM] {
            let movida = folha(&peca(nome, 30.05, o), 50.0, 0.0, false);
            assert_eq!(base.len(), movida.len(), "{nome}: número de desenhos");
            for ((n1, _, a), (n2, _, b)) in base.iter().zip(movida.iter()) {
                assert_eq!(n1, n2);
                for eixo in [0, 1] {
                    assert!(
                        iguais_sem_ordem(
                            &textos(a, eixo),
                            &textos(b, eixo)
                                .iter()
                                .map(String::as_str)
                                .collect::<Vec<_>>()
                        ),
                        "{nome} {n1} eixo {eixo}: {:?} contra {:?}",
                        textos(a, eixo),
                        textos(b, eixo)
                    );
                }
            }
        }
    }
}

/// `bloco_vao`: a cadeia tem o vão «250» e o corte A-A sugerido passa por ele. `barragem`: corte pelo
/// meio, sem trecho de vazio.
#[test]
fn bloco_vao_e_barragem() {
    let pc = peca("bloco_vao", 0.0, [0.0, 0.0, 0.0]);
    let cortes = sugerir_cortes(&pc, &pc.referencial());
    let trecho = cortes[0]
        .trecho_m
        .expect("bloco com vão tem trecho de vazio");
    assert!(
        trecho.0 < cortes[0].da_borda_m && cortes[0].da_borda_m < trecho.1,
        "o corte passa pelo vão"
    );
    let f = folha(&pc, 50.0, 0.0, false);
    let (_, _, frente) = f.iter().find(|(n, _, _)| *n == "frente").expect("frente");
    assert!(
        textos(frente, 0).iter().any(|t| t == "250"),
        "a cadeia da frente tem o vão «250»"
    );

    let barragem = peca("barragem", 0.0, [0.0, 0.0, 0.0]);
    let c = sugerir_cortes(&barragem, &barragem.referencial());
    assert!(
        c.iter().all(|x| x.trecho_m.is_none()),
        "barragem: corte pelo meio, sem trecho"
    );
}

/// Galeria: piso 100, vão até o cume 350 e resto 50, com e sem corte no meio (giros 0 e 37,437 graus).
#[test]
fn galeria_nos_giros() {
    for (graus, o) in [(0.0, [0.0, 0.0, 0.0]), (37.437, [0.0123, 0.0047, 0.0031])] {
        let pc = peca("galeria", graus, o);
        let t = graus.to_radians();
        let r: [f64; 3] = [-t.sin(), t.cos(), 0.0];
        let rf = pc.referencial();
        let v = pc
            .vista(
                &rf,
                &PedidoDeVista {
                    olhar: r,
                    plano: None,
                    ocultas: true,
                },
            )
            .expect("vista");
        let pos: Vec<f64> = cadeia(&v, 1)
            .expect("cadeia")
            .iter()
            .map(|p| p.posicao_m)
            .collect();
        assert_eq!(
            textos_da_cadeia(&pos),
            vec!["100", "350", "50"],
            "giro {graus}"
        );
        let malha = ajuda::malha_de(&forma_vista_comum::carregar("galeria"));
        let m = ajuda::gira_malha(&malha, graus, o);
        let n = m.vertices.len() as f64;
        let o0 = pc.origem();
        let media = m.vertices.iter().fold([0.0_f64; 3], |a, q| {
            [a[0] + q[0] / n, a[1] + q[1] / n, a[2] + q[2] / n]
        });
        let meio =
            (media[0] - o0[0]) * r[0] + (media[1] - o0[1]) * r[1] + (media[2] - o0[2]) * r[2];
        let vc = pc
            .vista(
                &rf,
                &PedidoDeVista {
                    olhar: r,
                    plano: Some(meio),
                    ocultas: true,
                },
            )
            .expect("vista cortada");
        let pos2: Vec<f64> = cadeia(&vc, 1)
            .expect("cadeia")
            .iter()
            .map(|p| p.posicao_m)
            .collect();
        assert_eq!(
            textos_da_cadeia(&pos2),
            vec!["100", "350", "50"],
            "cortada, giro {graus}"
        );
    }
}

/// Laje com viga: no teto, a viga aparece nas posições em que a planta de cima a mostra oculta; e a
/// cadeia vertical do teto cota a viga (20).
#[test]
fn laje_viga_no_teto() {
    let pc = peca("laje_viga", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let planta = vista(&pc, &r, [0.0, 0.0, -1.0], None);
    let teto = pc.planta_de_teto(&r, true).expect("teto");
    fn horizontais(v: &VistaDaPeca, q: &[[[f64; 2]; 2]]) -> Vec<i64> {
        let ymin = v
            .visiveis
            .iter()
            .flat_map(|s| s.iter().map(|p| p[1]))
            .fold(f64::INFINITY, f64::min);
        let set: BTreeSet<i64> = q
            .iter()
            .filter(|s| (s[0][1] - s[1][1]).abs() < 1e-6)
            .map(|s| ((s[0][1] - ymin) * 10_000.0).round_ties_even() as i64)
            .collect();
        set.into_iter().collect()
    }
    let x = horizontais(&teto, &teto.visiveis);
    let y = horizontais(&planta, &planta.ocultas);
    assert!(
        x.len() >= 3 && x.get(1..3).map(|s| s.to_vec()) == Some(y.clone()),
        "viga no teto {x:?} contra oculta na planta {y:?}"
    );
    let dot: f64 = teto
        .direita
        .iter()
        .zip(planta.direita.iter())
        .map(|(a, b)| a * b)
        .sum();
    assert!(dot > 0.999, "direita do teto é a da planta");

    let f = folha(&pc, 50.0, 0.0, true);
    let (_, _, t) = f.iter().find(|(n, _, _)| *n == "teto").expect("teto");
    assert_eq!(
        textos(t, 1),
        vec!["380", "20", "100", "(500)"],
        "a viga no teto"
    );
}

/// Locação: pilar, nariz e laje com viga têm dois cantos; cilindro girado tem um centro.
#[test]
fn locacao_de_cantos_e_centro() {
    for nome in ["pilar40", "nariz", "laje_viga"] {
        let pc = peca(nome, 0.0, [0.0, 0.0, 0.0]);
        let l = locacao(&pc, &pc.referencial());
        assert!(
            l.len() == 2 && l.iter().all(|p| p.tipo == TipoDeLocacao::Canto),
            "{nome}: dois cantos, {l:?}"
        );
    }
    let pc = peca("cilindro", 37.437, [0.0, 0.0, 0.0]);
    let l = locacao(&pc, &pc.referencial());
    assert!(
        l.len() == 1 && l[0].tipo == TipoDeLocacao::Centro,
        "cilindro: um centro, {l:?}"
    );
}

/// Quadro: «Concreto C25», «12,35 m³»; «Fôrma» «45,60 m²»; fck 27,5 vira «C27,5»; sem fck, «Concreto»;
/// NaN vira «-».
#[test]
fn quadro_de_quantitativos() {
    let q = quadro(12.345, 45.6, Some(25.0));
    assert_eq!(q[0].rotulo, "Concreto C25");
    assert_eq!(q[0].valor, "12,35 m³");
    assert_eq!(q[1].rotulo, "Fôrma");
    assert_eq!(q[1].valor, "45,60 m²");
    assert_eq!(quadro(1.0, 1.0, Some(27.5))[0].rotulo, "Concreto C27,5");
    assert_eq!(quadro(1.0, 1.0, None)[0].rotulo, "Concreto");
    assert_eq!(quadro(f64::NAN, 1.0, None)[0].valor, "-");
}

/// Erros: escala 0 e NaN; lista vazia (vazio, sem erro); vista vazia; cadeia com 0 ou 1 posição e
/// com NaN.
#[test]
fn erros() {
    let pc = peca("placa_fina", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let v = vista(&pc, &r, [0.0, 0.0, -1.0], None);
    let entrada = [DesenhoDaFolha {
        vista: &v,
        cortes: &[],
    }];
    assert_eq!(
        cotar(&entrada, 0.0, 0.0, &r),
        Err(ErroFormaCotas::EscalaInvalida)
    );
    assert_eq!(
        cotar(&entrada, f64::NAN, 0.0, &r),
        Err(ErroFormaCotas::EscalaInvalida)
    );
    assert_eq!(cotar(&[], 0.0, 0.0, &r), Ok(Vec::new()));
    let vazia = VistaDaPeca {
        direita: [1.0, 0.0, 0.0],
        cima: [0.0, 1.0, 0.0],
        olhar: [0.0, 0.0, -1.0],
        visiveis: Vec::new(),
        ocultas: Vec::new(),
        cadeias_ocultas: Vec::new(),
        linhas: Vec::new(),
        cumes: Vec::new(),
        flecha_m: 0.0,
        regioes: Vec::new(),
        area_m2: None,
    };
    let entrada_vazia = [DesenhoDaFolha {
        vista: &vazia,
        cortes: &[],
    }];
    assert_eq!(
        cotar(&entrada_vazia, 50.0, 0.0, &r),
        Err(ErroFormaCotas::SemLinhas)
    );
    assert_eq!(
        fechar_cadeia(&[], &[], None),
        Err(ErroFormaCotas::CadeiaNaoFecha)
    );
    assert_eq!(
        fechar_cadeia(&[1.0], &[], None),
        Err(ErroFormaCotas::CadeiaNaoFecha)
    );
    assert_eq!(
        fechar_cadeia(&[0.0, f64::NAN], &[], None),
        Err(ErroFormaCotas::CadeiaNaoFecha)
    );
    assert_eq!(
        fechar_cadeia(&[0.0, 1.0, f64::NAN], &[], None),
        Err(ErroFormaCotas::CadeiaNaoFecha)
    );
}

/// Determinismo: duas chamadas de `cotar` dão o mesmo resultado.
#[test]
fn cotar_e_determinista() {
    let pc = peca("laje_viga", 0.0, [0.0, 0.0, 0.0]);
    let a = folha(&pc, 50.0, 0.0, true);
    let b = folha(&pc, 50.0, 0.0, true);
    let x: Vec<DesenhoCotado> = a.into_iter().map(|(_, _, c)| c).collect();
    let y: Vec<DesenhoCotado> = b.into_iter().map(|(_, _, c)| c).collect();
    assert!(x == y, "mesma entrada, mesmo resultado");
}

/// Tempo: `cotar` da tomada a 1:50 abaixo de 0,5 s em `--release` (em depuração só roda).
#[test]
fn cotar_tomada_tempo() {
    let pc = peca("tomada", 0.0, [0.0, 0.0, 0.0]);
    let inicio = Instant::now();
    let f = folha(&pc, 50.0, 0.0, true);
    let t = inicio.elapsed().as_secs_f64();
    assert!(!f.is_empty());
    if !cfg!(debug_assertions) {
        assert!(t < 0.5, "cotar da tomada a 1:50 levou {t:.3} s");
    }
    eprintln!("cotar da tomada a 1:50: {t:.3} s");
}

/// Tempo: `sugerir_cortes` da tomada abaixo de 0,5 s em `--release` (teste lento, rodar com `--ignored`).
#[test]
#[ignore = "tempo: rodar com --release --ignored"]
fn sugerir_cortes_tempo() {
    let pc = peca("tomada", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let inicio = Instant::now();
    let _ = sugerir_cortes(&pc, &r);
    let t = inicio.elapsed().as_secs_f64();
    assert!(t < 0.5, "sugerir_cortes da tomada levou {t:.3} s");
    eprintln!("sugerir_cortes da tomada: {t:.3} s");
}

/// Textos de uma lista de `&str`, como `String`.
fn strs(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// Nomes das 49 peças do dourado, na ordem do diretório (como `nenhuma_letra_cruzada_nas_49_pecas`).
fn nomes_dos_49() -> Vec<String> {
    let pasta = format!("{}/tests/dados/forma_cotas", env!("CARGO_MANIFEST_DIR"));
    let mut nomes: Vec<String> = std::fs::read_dir(&pasta)
        .expect("pasta das cotas")
        .filter_map(|e| e.ok())
        .map(|e| {
            e.file_name()
                .to_string_lossy()
                .trim_end_matches(".txt")
                .to_string()
        })
        .collect();
    nomes.sort();
    nomes
}

/// Confere os textos horizontais e verticais de um desenho da folha, na ordem das cotas (como `H` e
/// `V` do protótipo).
fn confere_desenho(
    peca_nome: &str,
    f: &[(&'static str, VistaDaPeca, DesenhoCotado)],
    desenho: &str,
    h: &[&str],
    v: &[&str],
) {
    let (_, _, d) = f
        .iter()
        .find(|(n, _, _)| *n == desenho)
        .expect("desenho da folha");
    assert_eq!(textos(d, 0), strs(h), "{peca_nome} {desenho} horizontal");
    assert_eq!(textos(d, 1), strs(v), "{peca_nome} {desenho} vertical");
}

/// C7 (revisor): contas à mão de nove peças a 1:50, sem teto. Os textos saem na ordem do protótipo.
#[test]
fn c7_pecas_do_revisor_a_1_50() {
    // Peça, e por desenho: nome, textos horizontais e verticais.
    type Caso = (
        &'static str,
        Vec<(&'static str, Vec<&'static str>, Vec<&'static str>)>,
    );
    let casos: Vec<Caso> = vec![
        (
            "ranhura6",
            vec![(
                "planta",
                vec!["280", "40", "280", "(600)"],
                vec!["20", "160", "20", "(200)"],
            )],
        ),
        (
            "rebaixo",
            vec![(
                "A-A",
                vec!["(400)", "(200)", "(400)", "(1000)"],
                vec!["35", "5", "(40)"],
            )],
        ),
        (
            "bloco_nicho_lado",
            vec![(
                "B-B",
                vec!["385", "15", "(400)"],
                vec!["(80)", "(40)", "(30)", "(150)"],
            )],
        ),
        (
            "base80x30_h20",
            vec![
                (
                    "planta",
                    vec!["320", "80", "600", "(1000)"],
                    vec!["610", "30", "360", "(1000)"],
                ),
                (
                    "frente",
                    vec!["(320)", "(80)", "(600)", "(1000)"],
                    vec!["20", "20", "(40)"],
                ),
            ],
        ),
        (
            "pilarete",
            vec![
                (
                    "planta",
                    vec!["300", "60", "440", "(800)"],
                    vec!["400", "20", "380", "(800)"],
                ),
                (
                    "frente",
                    vec!["(300)", "(60)", "(440)", "(800)"],
                    vec!["100", "30", "(130)"],
                ),
            ],
        ),
        (
            "tubo60",
            vec![("B-B", vec!["220", "60", "220", "(500)"], vec!["(30)"])],
        ),
        (
            "laje_recorte_canto",
            vec![(
                "planta",
                vec!["2860", "140", "(3000)"],
                vec!["1060", "140", "(1200)"],
            )],
        ),
        ("chanfro_topo", vec![("frente", vec!["(500)"], vec!["100"])]),
        (
            "friso3",
            vec![(
                "planta",
                vec!["97", "3", "100", "(200)"],
                vec!["97", "3", "(100)"],
            )],
        ),
    ];
    for (nome, esp) in casos {
        let pc = peca(nome, 0.0, [0.0, 0.0, 0.0]);
        let f = folha(&pc, 50.0, 0.0, false);
        for (desenho, h, v) in esp {
            confere_desenho(nome, &f, desenho, &h, &v);
        }
    }
}

/// C7: os chumbadores de 48 furos têm um rótulo só, «48 x Ø5», livre (a conta do revisor).
#[test]
fn chumbadores_um_rotulo_so() {
    let pc = peca("chumb48", 0.0, [0.0, 0.0, 0.0]);
    let f = folha(&pc, 50.0, 0.0, false);
    let (_, _, planta) = &f[0];
    let rotulos: Vec<(String, bool)> = planta
        .diametros
        .iter()
        .map(|d| (d.texto.clone(), d.livre))
        .collect();
    assert_eq!(rotulos, vec![("48 x Ø5".to_string(), true)]);
}

/// C7: a locação de um pilar com dois narizes tem duas pontas, não um centro.
#[test]
fn pilar_dois_narizes_duas_pontas() {
    let pc = peca("pilar_dois_narizes", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let tipos: Vec<TipoDeLocacao> = locacao(&pc, &r).iter().map(|p| p.tipo).collect();
    assert_eq!(tipos, vec![TipoDeLocacao::Ponta, TipoDeLocacao::Ponta]);
}

/// C7: só a total já cotada é esquecida; as parciais continuam como estavam.
#[test]
fn so_a_total_e_esquecida() {
    let c = fechar_cadeia(
        &[0.0, 1.0003, 2.0006],
        &[Some(1000), Some(1001)],
        Some(2000),
    )
    .expect("cadeia fecha");
    assert_eq!(
        c,
        CadeiaFechada {
            parciais_mm: vec![1000, 1001],
            total_mm: 2001,
            acertadas: vec![],
        }
    );
}

/// I2: textos de número não finito, grande demais, ou negativo além do meio milímetro, saem «-».
#[test]
fn textos_de_valor_ruim_viram_traco() {
    assert_eq!(texto_cm(f64::NAN), "-");
    assert_eq!(texto_cm(f64::INFINITY), "-");
    assert_eq!(texto_cm(1e7), "-");
    assert_eq!(texto_cm(-0.001), "-");
    assert_eq!(texto_cm(-0.0000004), "0");
    assert_eq!(texto_elevacao(f64::NAN), "-");
    assert_eq!(texto_elevacao(f64::NEG_INFINITY), "-");
    assert_eq!(texto_elevacao(1e7), "-");
}

/// I2: `cotar` recusa z0 e coordenadas não finitas ou grandes demais (`ValorInvalido`).
#[test]
fn cotar_recusa_valor_ruim() {
    let pc = peca("pilar40", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let base = vista(&pc, &r, [0.0, 0.0, -1.0], None);
    let com = |v: &VistaDaPeca, z0: f64| {
        cotar(
            &[DesenhoDaFolha {
                vista: v,
                cortes: &[],
            }],
            50.0,
            z0,
            &r,
        )
    };
    let ruim = Err(ErroFormaCotas::ValorInvalido);
    assert_eq!(com(&base, f64::NAN), ruim);
    assert_eq!(com(&base, f64::INFINITY), ruim);
    assert_eq!(com(&base, 1e7), ruim);
    let mut v = base.clone();
    v.direita[0] = f64::NAN;
    assert_eq!(com(&v, 0.0), ruim);
    let mut v = base.clone();
    v.cima[1] = f64::INFINITY;
    assert_eq!(com(&v, 0.0), ruim);
    let mut v = base.clone();
    v.flecha_m = f64::NAN;
    assert_eq!(com(&v, 0.0), ruim);
    let mut v = base.clone();
    v.flecha_m = 1e7;
    assert_eq!(com(&v, 0.0), ruim);
    let mut v = base.clone();
    if let Some(l) = v.linhas.first_mut() {
        l.a[0] = f64::NAN;
    }
    assert_eq!(com(&v, 0.0), ruim);
    let mut v = base.clone();
    if let Some(s) = v.visiveis.first_mut() {
        s[0][0] = 1e300;
    }
    assert_eq!(com(&v, 0.0), ruim);
    let mut v = base.clone();
    v.ocultas.push([[0.0, 0.0], [f64::NEG_INFINITY, 1.0]]);
    assert_eq!(com(&v, 0.0), ruim);
    let mut v = base.clone();
    v.direita = [f64::NAN; 3];
    v.cima = [f64::NAN; 3];
    assert_eq!(com(&v, f64::NAN), ruim);
}

/// I2: `fechar_cadeia` recusa posições fora de ordem, repetidas, não finitas, grandes demais, e ja
/// ou total fora de 0 a 2e9.
#[test]
fn fechar_recusa_cadeia_ruim() {
    let nao: Result<CadeiaFechada, ErroFormaCotas> = Err(ErroFormaCotas::CadeiaNaoFecha);
    assert_eq!(fechar_cadeia(&[0.0, 1e300, 2e300], &[], None), nao);
    assert_eq!(fechar_cadeia(&[0.0, 1.0], &[Some(i64::MAX)], None), nao);
    assert_eq!(fechar_cadeia(&[0.0, 1.0], &[], Some(i64::MIN)), nao);
    assert_eq!(
        fechar_cadeia(&[0.0, 1.0], &[Some(2_000_000_001)], None),
        nao
    );
    assert_eq!(fechar_cadeia(&[1.0, 0.0], &[], None), nao);
    assert_eq!(fechar_cadeia(&[0.0, 0.0], &[], None), nao);
    assert_eq!(fechar_cadeia(&[0.0, f64::INFINITY], &[], None), nao);
}

/// I2: quadro com fck fora de 5 a 150 MPa sai só «Concreto»; volume e área acima de 1e9 saem «-».
#[test]
fn quadro_limites() {
    assert_eq!(quadro(1.0, 1.0, Some(4.0))[0].rotulo, "Concreto");
    assert_eq!(quadro(1.0, 1.0, Some(151.0))[0].rotulo, "Concreto");
    assert_eq!(quadro(1.0, 1.0, Some(f64::NAN))[0].rotulo, "Concreto");
    assert_eq!(quadro(1.0, 1.0, Some(5.0))[0].rotulo, "Concreto C5");
    assert_eq!(quadro(1.0, 1.0, Some(150.0))[0].rotulo, "Concreto C150");
    assert_eq!(quadro(1e9 + 1.0, 1.0, None)[0].valor, "-");
    assert_eq!(quadro(1.0, 1e9 + 1.0, None)[1].valor, "-");
}

/// I2: entradas ruins sorteadas (NaN, infinito, 1e300) não causam pânico em nenhuma função pública.
#[test]
fn entradas_ruins_nao_entram_em_panico() {
    let pc = peca("pilar40", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let base = vista(&pc, &r, [0.0, 0.0, -1.0], None);
    let valores = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        1e300,
        -1e300,
        1e6,
        -1e6,
        0.0,
        0.5,
    ];
    let mut g = gc::Lcg::novo(7);
    for _ in 0..5000 {
        let x = valores
            .get(((g.proximo() * 9.0) as usize).min(8))
            .copied()
            .unwrap_or(0.0);
        let z0 = valores
            .get(((g.proximo() * 9.0) as usize).min(8))
            .copied()
            .unwrap_or(0.0);
        let mut v = base.clone();
        match ((g.proximo() * 4.0) as usize).min(3) {
            0 => v.flecha_m = x,
            1 => v.direita[0] = x,
            2 => {
                if let Some(l) = v.linhas.first_mut() {
                    l.a[1] = x;
                }
            }
            _ => {
                if let Some(s) = v.visiveis.first_mut() {
                    s[1][0] = x;
                }
            }
        }
        let entrada = [DesenhoDaFolha {
            vista: &v,
            cortes: &[],
        }];
        let _ = cotar(&entrada, 50.0, z0, &r);
        let _ = cadeia(&v, 0);
        let _ = cadeia(&v, 1);
        let _ = texto_cm(x);
        let _ = texto_elevacao(x);
        let _ = quadro(x, z0, Some(x));
        let _ = fechar_cadeia(&[0.0, x, z0], &[Some(i64::MAX)], Some(i64::MIN));
        let _ = fechar_cadeia(&[0.0, x], &[None, Some(-1)], None);
    }
}

/// Origem válida para `Origem`: o índice existe no desenho (ou no número de círculos, para `Eixo`).
fn origem_valida(o: Origem, d: &DesenhoCotado, circulos: usize) -> bool {
    match o {
        Origem::Cota(i) => i < d.cotas.len(),
        Origem::Nivel(i) => i < d.niveis.len(),
        Origem::Diametro(i) => i < d.diametros.len(),
        Origem::Cadeia(k) => k < 2,
        Origem::Eixo(i) => i < circulos,
    }
}

/// Conta à parte (correção 3, I3) nas 49 peças a 1:50 com teto: `Cota.letra` aponta para a letra de
/// mesmo texto e origem `Cota(i)`; toda origem existe; toda extensão `Cadeia(k)` cai em cima de uma
/// posição da cadeia (medida em mm: (posição - canto) * 1000 / escala); `linha_mm` é 0 nas parciais
/// e finito na total (pode ficar do outro lado das parciais, com n negativo).
#[test]
fn origens_posicoes_e_letras_conferem() {
    for (escala, graus) in [(20.0, 37.437), (50.0, 0.0), (100.0, 37.437), (200.0, 0.0)] {
        for nome in nomes_dos_49() {
            conta_origens(&nome, escala, graus);
        }
    }
}

/// Uma peça, uma escala e um giro: as contas de `origens_posicoes_e_letras_conferem`.
fn conta_origens(nome: &str, escala: f64, graus: f64) {
    let f = 1000.0 / escala;
    {
        let pc = peca(nome, graus, [0.0, 0.0, 0.0]);
        for (d, v, p) in folha(&pc, escala, 0.0, true) {
            let circulos = circulos_da_vista(&v).len();
            for (i, c) in p.cotas.iter().enumerate() {
                let ok = p
                    .letras
                    .get(c.letra)
                    .is_some_and(|l| l.texto == c.texto && l.origem == Origem::Cota(i));
                assert!(ok, "{nome} {d}: letra da cota {i}");
                let linha_ok = if c.total {
                    c.linha_mm.is_finite()
                } else {
                    c.linha_mm.abs() <= 1e-12
                };
                assert!(linha_ok, "{nome} {d}: linha_mm da cota {i}");
            }
            for l in &p.letras {
                assert!(
                    origem_valida(l.origem, &p, circulos),
                    "{nome} {d}: origem de letra"
                );
            }
            // Letras de origens diferentes não se encostam (folga de 0,3 mm em volta de cada uma).
            for (a, la) in p.letras.iter().enumerate() {
                for lb in p.letras.iter().skip(a + 1) {
                    if la.origem != lb.origem {
                        let (x, y) = (la.caixa, lb.caixa);
                        let cruza = x[0] < y[2] + 0.3
                            && y[0] < x[2] + 0.3
                            && x[1] < y[3] + 0.3
                            && y[1] < x[3] + 0.3;
                        assert!(!cruza, "{nome} {d}: letras {la:?} e {lb:?} se encostam");
                    }
                }
            }
            for t in &p.tracos {
                assert!(
                    origem_valida(t.origem, &p, circulos),
                    "{nome} {d}: origem de traço"
                );
                if let (TipoDeTraco::Extensao, Origem::Cadeia(k)) = (t.tipo, t.origem) {
                    let k = usize::from(k);
                    let cai = p.posicoes[k]
                        .iter()
                        .any(|q| ((q.posicao_m - p.canto_m[k]) * f - t.a[k]).abs() <= 1e-6);
                    assert!(cai, "{nome} {d}: extensão fora de posição (eixo {k})");
                }
            }
        }
    }
}

/// `caixa_mm` inclui as marcas de corte: cada ponto de marca cabe na caixa da folha.
#[test]
fn caixa_mm_inclui_as_marcas() {
    let pc = peca("bloco_vao", 0.0, [0.0, 0.0, 0.0]);
    let f = folha(&pc, 50.0, 0.0, false);
    let (_, _, planta) = &f[0];
    assert!(!planta.marcas.is_empty(), "a planta tem marcas de corte");
    let c = planta.caixa_mm();
    for m in &planta.marcas {
        for p in m.grossos.iter().flatten().chain(m.finos.iter().flatten()) {
            let dentro = p[0] >= c[0] && p[0] <= c[2] && p[1] >= c[1] && p[1] <= c[3];
            assert!(dentro, "marca {p:?} fora da caixa {c:?}");
        }
    }
}

/// Malha de texto de um sólido convexo: vértices `V`, uma face por polígono (em leque, `T`) e o
/// plano de cada face (`S`), com as normais para fora. Para as peças de teste feitas à mão.
fn malha_de_faces(vs: &[[f64; 3]], faces: &[Vec<usize>]) -> String {
    let n = vs.len().max(1) as f64;
    let c = [
        vs.iter().map(|v| v[0]).sum::<f64>() / n,
        vs.iter().map(|v| v[1]).sum::<f64>() / n,
        vs.iter().map(|v| v[2]).sum::<f64>() / n,
    ];
    let normal = |a: [f64; 3], b: [f64; 3], q: [f64; 3]| {
        let (u, w) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [q[0] - a[0], q[1] - a[1], q[2] - a[2]],
        );
        [
            u[1] * w[2] - u[2] * w[1],
            u[2] * w[0] - u[0] * w[2],
            u[0] * w[1] - u[1] * w[0],
        ]
    };
    let mut s = String::new();
    for v in vs {
        s += &format!("V {} {} {}\n", v[0], v[1], v[2]);
    }
    for (f, face) in faces.iter().enumerate() {
        for k in 1..face.len().saturating_sub(1) {
            let idx = [face[0], face[k], face[k + 1]];
            let p = idx.map(|i| vs[i]);
            let mut nn = normal(p[0], p[1], p[2]);
            let cen = [0, 1, 2].map(|j| (p[0][j] + p[1][j] + p[2][j]) / 3.0);
            if nn[0] * (cen[0] - c[0]) + nn[1] * (cen[1] - c[1]) + nn[2] * (cen[2] - c[2]) < 0.0 {
                nn = [-nn[0], -nn[1], -nn[2]];
                s += &format!("T {} {} {} {}\n", idx[0], idx[2], idx[1], f);
            } else {
                s += &format!("T {} {} {} {}\n", idx[0], idx[1], idx[2], f);
            }
        }
    }
    for face in faces {
        let p = face.iter().take(3).map(|&i| vs[i]).collect::<Vec<_>>();
        let mut nn = normal(p[0], p[1], p[2]);
        let cen = face.iter().fold([0.0; 3], |acc, &i| {
            [acc[0] + vs[i][0], acc[1] + vs[i][1], acc[2] + vs[i][2]]
        });
        let m = face.len() as f64;
        let cen = [cen[0] / m, cen[1] / m, cen[2] / m];
        if nn[0] * (cen[0] - c[0]) + nn[1] * (cen[1] - c[1]) + nn[2] * (cen[2] - c[2]) < 0.0 {
            nn = [-nn[0], -nn[1], -nn[2]];
        }
        s += &format!(
            "S plano {} {} {} {} {} {}\n",
            p[0][0], p[0][1], p[0][2], nn[0], nn[1], nn[2]
        );
    }
    s
}

/// Peça feita à mão (malha de texto), como `peca`.
fn peca_de_texto(t: &str) -> PecaForma {
    let arq = forma_vista_comum::ler(t).expect("malha de texto");
    let m = ajuda::malha_de(&arq);
    PecaForma::nova(&m).expect("peça de teto aceita")
}

/// Prisma de base triangular: base em `z0` (vértices `base`) e topo 1 m acima.
fn prisma_triangulo(base: [[f64; 3]; 3]) -> String {
    let [a, b, c] = base;
    let up = |v: [f64; 3]| [v[0], v[1], v[2] + 1.0];
    let vs = [a, b, c, up(a), up(b), up(c)];
    let faces = vec![
        vec![0, 2, 1],
        vec![3, 4, 5],
        vec![0, 1, 4, 3],
        vec![1, 2, 5, 4],
        vec![2, 0, 3, 5],
    ];
    malha_de_faces(&vs, &faces)
}

/// Cantos pela regra K11 (oráculo, com as mesmas palavras do protótipo): de menor e de maior
/// `x + y` no referencial, com 1 mm de empate e, no empate, o de menor x. Parte dos vértices da base.
fn cantos_pela_regra(base: &[[f64; 3]], r: &Referencial) -> Vec<[f64; 3]> {
    let loc = |p: &[f64; 3]| {
        (
            p[0] * r.e0[0] + p[1] * r.e0[1] + p[2] * r.e0[2],
            p[0] * r.e1[0] + p[1] * r.e1[1] + p[2] * r.e1[2],
        )
    };
    let mut out = Vec::new();
    for s in [1.0, -1.0] {
        let soma = |p: &[f64; 3]| {
            let (x, y) = loc(p);
            s * (x + y)
        };
        let m = base.iter().map(soma).fold(f64::INFINITY, f64::min);
        let mut melhor: Option<[f64; 3]> = None;
        for p in base {
            if soma(p) <= m + 1e-3 {
                melhor = match melhor {
                    Some(q) if loc(&q).0 <= loc(p).0 => Some(q),
                    _ => Some(*p),
                };
            }
        }
        out.extend(melhor);
    }
    out
}

/// Pontos de canto da locação, só o plano (x, y) e a cota z, como saem de `locacao`.
fn cantos_da_locacao(pc: &PecaForma) -> Vec<[f64; 3]> {
    let r = pc.referencial();
    locacao(pc, &r).iter().map(|p| p.ponto).collect()
}

/// Confere a locação de canto de uma base triangular contra a regra (o canto é o vértice da peça).
fn confere_cantos(base: [[f64; 3]; 3]) {
    let pc = peca_de_texto(&prisma_triangulo(base));
    let r = pc.referencial();
    let esp = cantos_pela_regra(&base, &r);
    let got = cantos_da_locacao(&pc);
    assert_eq!(got.len(), 2, "{got:?}");
    for (g, e) in got.iter().zip(esp.iter()) {
        assert!(
            (0..3).all(|k| (g[k] - e[k]).abs() < 1e-9),
            "{got:?} contra {esp:?}"
        );
    }
}

/// I10 (locação): empate exato do maior `x + y`: vale o de menor x (regra K11).
#[test]
fn locacao_empate_do_maior_x_mais_y_vale_o_menor_x() {
    confere_cantos([[0.0, 0.0, 1.3], [2.0, 0.0, 1.3], [1.0, 1.0, 1.3]]);
}

/// I10 (locação): empate de 1 mm no maior x + y (1,9995 contra 2,0, com menor x) também é empate.
#[test]
fn locacao_empate_de_1_mm_no_maior_x_mais_y() {
    confere_cantos([[0.0, 0.0, 1.3], [2.0, 0.0, 1.3], [1.0, 0.9995, 1.3]]);
}

/// I10 (locação): vértice da base a 0,5 mm do Z mínimo entra na base (folga de 1 mm).
#[test]
fn locacao_vertice_a_0_5_mm_entra_na_base() {
    confere_cantos([[0.0, 0.0, 1.3], [2.0, 0.0, 1.3], [1.0, 1.0, 1.3005]]);
}

/// Prisma de base poligonal (convexa, em ordem), com a base em `z0` e topo `h` acima.
fn prisma_poligono(base: &[[f64; 2]], z0: f64, h: f64) -> String {
    let n = base.len();
    let mut vs: Vec<[f64; 3]> = base.iter().map(|p| [p[0], p[1], z0]).collect();
    vs.extend(base.iter().map(|p| [p[0], p[1], z0 + h]));
    let mut faces: Vec<Vec<usize>> = vec![(0..n).collect(), (n..2 * n).rev().collect()];
    for i in 0..n {
        let j = (i + 1) % n;
        faces.push(vec![i, j, n + j, n + i]);
    }
    malha_de_faces(&vs, &faces)
}

/// I10 (locação): sem cantos (base elíptica de 24 lados, curvatura abaixo de 30 graus) a locação
/// são duas pontas, no meio dos lados opostos da caixa da base, na cota da base (1,30 m).
#[test]
fn locacao_ponta_sem_cantos_sai_na_cota_da_base() {
    let base: Vec<[f64; 2]> = (0..24)
        .map(|k| {
            let t = std::f64::consts::TAU * k as f64 / 24.0;
            [2.0 * t.cos(), t.sin()]
        })
        .collect();
    let pc = peca_de_texto(&prisma_poligono(&base, 1.3, 1.0));
    let r = pc.referencial();
    let got: Vec<[f64; 3]> = locacao(&pc, &r).iter().map(|p| p.ponto).collect();
    // oráculo: extremos da base no referencial, pontas no meio do lado mais comprido
    let loc = |p: [f64; 2]| {
        let w = [p[0], p[1], 1.3];
        (
            w[0] * r.e0[0] + w[1] * r.e0[1] + w[2] * r.e0[2],
            w[0] * r.e1[0] + w[1] * r.e1[1] + w[2] * r.e1[2],
        )
    };
    let xs: Vec<f64> = base.iter().map(|p| loc(*p).0).collect();
    let ys: Vec<f64> = base.iter().map(|p| loc(*p).1).collect();
    let ext = |v: &[f64]| {
        (
            v.iter().copied().fold(f64::INFINITY, f64::min),
            v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        )
    };
    let ((x0, x1), (y0, y1)) = (ext(&xs), ext(&ys));
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let esp_local = if x1 - x0 >= y1 - y0 - 1e-3 {
        [(x0, my), (x1, my)]
    } else {
        [(mx, y0), (mx, y1)]
    };
    let esp: Vec<[f64; 3]> = esp_local
        .iter()
        .map(|&(a, b)| [0, 1, 2].map(|i| a * r.e0[i] + b * r.e1[i] + 1.3 * r.e2[i]))
        .collect();
    assert_eq!(got.len(), 2, "duas pontas: {got:?}");
    for (g, e) in got.iter().zip(esp.iter()) {
        assert!(
            (0..3).all(|k| (g[k] - e[k]).abs() < 1e-9),
            "{got:?} contra {esp:?}"
        );
    }
}

/// Segmentos de um círculo, em poligonal de `n` lados (a vista é feita à mão).
fn segs_de_circulo(c: [f64; 2], r: f64, n: usize) -> Vec<[[f64; 2]; 2]> {
    let pt = |k: usize| {
        let t = std::f64::consts::TAU * k as f64 / n as f64;
        [c[0] + r * t.cos(), c[1] + r * t.sin()]
    };
    (0..n).map(|k| [pt(k), pt((k + 1) % n)]).collect()
}

/// Vista à mão: as linhas dadas como visíveis e como linhas de desenho, olhar para -Y da planta.
fn vista_de_segmentos(segs: &[[[f64; 2]; 2]]) -> VistaDaPeca {
    VistaDaPeca {
        direita: [1.0, 0.0, 0.0],
        cima: [0.0, 1.0, 0.0],
        olhar: [0.0, 0.0, -1.0],
        visiveis: segs.to_vec(),
        ocultas: Vec::new(),
        cadeias_ocultas: Vec::new(),
        linhas: segs
            .iter()
            .map(|s| aco_lista::forma_vista::LinhaDaVista {
                a: s[0],
                b: s[1],
                alto: 0,
            })
            .collect(),
        cumes: Vec::new(),
        flecha_m: 0.0,
        regioes: Vec::new(),
        area_m2: None,
    }
}

/// I10 (Ø × letra de outra cota) e item 2: dois círculos concêntricos de diâmetros diferentes na
/// mesma vista: nenhuma letra toca outra letra (folga de 0 mm), e o Ø do segundo não cai na letra
/// do primeiro.
#[test]
fn dois_diametros_concentricos_nao_se_tocam() {
    let mut segs = segs_de_circulo([0.1, 0.1], 0.02, 24);
    segs.extend(segs_de_circulo([0.1, 0.1], 0.03, 24));
    segs.extend(segs_de_circulo([0.5, 0.1], 0.02, 24));
    segs.push([[0.0, 0.0], [0.8, 0.0]]);
    segs.push([[0.0, 0.0], [0.0, 0.3]]);
    let v = vista_de_segmentos(&segs);
    let pc = peca("pilar40", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let entrada = [DesenhoDaFolha {
        vista: &v,
        cortes: &[],
    }];
    let cot = cotar(&entrada, 20.0, 0.0, &r).expect("vista à mão cotada");
    let d = &cot[0];
    let letras = &d.letras;
    for (a, la) in letras.iter().enumerate() {
        for lb in letras.iter().skip(a + 1) {
            let (x, y) = (la.caixa, lb.caixa);
            let toca = x[0] < y[2] && y[0] < x[2] && x[1] < y[3] && y[1] < x[3];
            assert!(!toca, "letras {:?} e {:?} se tocam", la.texto, lb.texto);
        }
    }
    let diametros: Vec<&str> = d.diametros.iter().map(|x| x.texto.as_str()).collect();
    assert!(
        diametros.len() >= 2,
        "um rótulo por diâmetro: {diametros:?}"
    );
}

/// I10 (Ø × letra de outra cota): em várias disposições de dois círculos vizinhos de diâmetros
/// diferentes, nenhuma letra toca outra letra (a letra do segundo Ø procura posição livre).
#[test]
fn letras_de_dois_diametros_vizinhos_nao_se_tocam() {
    let pc = peca("pilar40", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let mut casos = 0_usize;
    for r1 in [0.01, 0.015, 0.02] {
        for r2 in [0.005, 0.012, 0.025] {
            for gap in [0.0, 0.004, 0.01, 0.02, 0.03, 0.045] {
                for dy in [0.0, 0.006, 0.02] {
                    let mut segs = segs_de_circulo([0.1, 0.1], r1, 24);
                    let x2 = 0.1 + r1 + gap + r2;
                    segs.extend(segs_de_circulo([x2, 0.1 + dy], r2, 24));
                    segs.push([[0.0, 0.0], [0.5, 0.0]]);
                    let v = vista_de_segmentos(&segs);
                    let entrada = [DesenhoDaFolha {
                        vista: &v,
                        cortes: &[],
                    }];
                    let cot = cotar(&entrada, 20.0, 0.0, &r).expect("vista à mão cotada");
                    let letras = &cot[0].letras;
                    casos += 1;
                    for (a, la) in letras.iter().enumerate() {
                        for lb in letras.iter().skip(a + 1) {
                            let (x, y) = (la.caixa, lb.caixa);
                            let toca = x[0] < y[2] && y[0] < x[2] && x[1] < y[3] && y[1] < x[3];
                            assert!(
                                !toca,
                                "caso r1 {r1} r2 {r2} gap {gap} dy {dy}: {:?} e {:?} se tocam",
                                la.texto, lb.texto
                            );
                        }
                    }
                }
            }
        }
    }
    assert_eq!(casos, 3 * 3 * 6 * 3);
}

/// I10 (fechar): a total já cotada vale (2000) quando as parciais a acertam; a parcial já cotada
/// (334) não é mexida, e as outras fecham a soma.
#[test]
fn fechar_respeita_total_e_parcial_ja_cotada() {
    let c = fechar_cadeia(&[0.0, 1.0003, 2.0006], &[None, None], Some(2000)).expect("fecha");
    assert_eq!(c.total_mm, 2000, "{c:?}");
    assert_eq!(c.parciais_mm, vec![1000, 1000], "{c:?}");
    let d = fechar_cadeia(
        &[0.0, 0.3334, 0.6668, 1.0002],
        &[Some(334), None, None],
        Some(1000),
    )
    .expect("fecha");
    assert_eq!(d.parciais_mm, vec![334, 333, 333], "{d:?}");
    assert_eq!(d.total_mm, 1000, "{d:?}");
}

/// I10 (corte oblíquo): corte que não é perpendicular ao desenho não gera marca; o perpendicular gera.
#[test]
fn corte_obliquo_nao_gera_marca() {
    let segs = [
        [[0.0, 0.0], [0.5, 0.0]],
        [[0.5, 0.0], [0.5, 0.3]],
        [[0.5, 0.3], [0.0, 0.3]],
        [[0.0, 0.3], [0.0, 0.0]],
    ];
    let v = vista_de_segmentos(&segs);
    let pc = peca("pilar40", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let marcar = |olhar: [f64; 3]| {
        let corte = CorteMarcado {
            nome: "A-A".to_string(),
            olhar,
            plano: 0.25,
        };
        let cortes = [corte];
        let entrada = [DesenhoDaFolha {
            vista: &v,
            cortes: &cortes,
        }];
        cotar(&entrada, 20.0, 0.0, &r).expect("vista à mão cotada")[0]
            .marcas
            .len()
    };
    assert_eq!(marcar([1.0, 0.0, 0.0]), 1, "o perpendicular marca");
    assert_eq!(marcar([0.6, 0.0, 0.8]), 0, "o oblíquo não marca");
}

/// I10 (peso do grupo): dois trechos de 6 cm, alinhados no mesmo x, pesam 12 cm juntos (mais que
/// os 10 cm de LIM): o ressalto entra. Pelo maior só, de 6 cm, não entrava.
#[test]
fn ressalto_pesa_a_soma_do_grupo() {
    let segs = [
        [[0.0, 0.0], [1.0, 0.0]],
        [[1.0, 0.0], [1.0, 1.0]],
        [[1.0, 1.0], [0.0, 1.0]],
        [[0.0, 1.0], [0.0, 0.0]],
        [[0.5, 0.2], [0.5, 0.26]],
        [[0.5, 0.5], [0.5, 0.56]],
    ];
    let v = vista_de_segmentos(&segs);
    let pos = cadeia(&v, 0).expect("cadeia");
    assert!(
        pos.iter().any(|p| (p.posicao_m - 0.5).abs() < 1e-9
            && p.tipo == aco_lista::forma_cotas::TipoDePosicao::Ressalto),
        "{pos:?}"
    );
}

/// I10 (lado de círculo): os lados de um círculo de 12 lados não entram na cadeia como ressaltos:
/// a corda do círculo não é reta de cota. (Os lados verticais do dodecágono ficam em 1,017 e 1,983.)
#[test]
fn lado_de_circulo_nao_entra_na_cadeia() {
    let mut segs = vec![
        [[0.0, 0.0], [3.0, 0.0]],
        [[3.0, 0.0], [3.0, 1.0]],
        [[3.0, 1.0], [0.0, 1.0]],
        [[0.0, 1.0], [0.0, 0.0]],
    ];
    // dodecágono com vértices em 15, 45, ... graus: os lados ±15 graus são verticais
    let pt = |k: usize| {
        let t = (15.0 + 30.0 * k as f64).to_radians();
        [1.5 + 0.5 * t.cos(), 0.5 + 0.5 * t.sin()]
    };
    segs.extend((0..12).map(|k| [pt(k), pt((k + 1) % 12)]));
    let v = vista_de_segmentos(&segs);
    assert_eq!(circulos_da_vista(&v).len(), 1, "o círculo é reconhecido");
    let pos = cadeia(&v, 0).expect("cadeia");
    for x in [1.01704, 1.98296] {
        assert!(
            pos.iter().all(|p| (p.posicao_m - x).abs() > 0.005),
            "lado do círculo em {x}: {pos:?}"
        );
    }
}

/// I10 (Ø dentro do círculo): a chamada do Ø parte do contorno e vai para fora; nenhuma posição do
/// Ø fica dentro do círculo (o ponto de fora está a mais de um raio do centro).
#[test]
fn chamada_do_diametro_sai_para_fora() {
    let c = [0.1, 0.1];
    let r = 0.02;
    let mut segs = segs_de_circulo(c, r, 24);
    segs.push([[0.0, 0.0], [0.5, 0.0]]);
    segs.push([[0.0, 0.0], [0.0, 0.3]]);
    let v = vista_de_segmentos(&segs);
    let pc = peca("pilar40", 0.0, [0.0, 0.0, 0.0]);
    let rf = pc.referencial();
    let entrada = [DesenhoDaFolha {
        vista: &v,
        cortes: &[],
    }];
    let cot = cotar(&entrada, 20.0, 0.0, &rf).expect("vista à mão cotada");
    let d = &cot[0];
    let f = 1000.0 / 20.0;
    let centro = [(c[0] - d.canto_m[0]) * f, (c[1] - d.canto_m[1]) * f];
    let rmm = r * f;
    let chamadas: Vec<_> = d
        .tracos
        .iter()
        .filter(|t| t.tipo == TipoDeTraco::Chamada && matches!(t.origem, Origem::Diametro(_)))
        .collect();
    assert!(!chamadas.is_empty(), "o Ø tem chamada");
    for t in chamadas {
        let dist = |p: [f64; 2]| ((p[0] - centro[0]).powi(2) + (p[1] - centro[1]).powi(2)).sqrt();
        assert!(
            (dist(t.a) - rmm).abs() < 1e-3,
            "a chamada parte do contorno: {t:?}"
        );
        assert!(dist(t.b) > rmm + 1e-3, "a chamada vai para fora: {t:?}");
    }
}

/// Tempo de `cotar` com 300 círculos (grade de 20 por 15, 12 lados cada): até 1 s em `--release`.
/// Roda com `cargo test --release -- --ignored cotar_300_circulos_tempo --nocapture`.
#[test]
#[ignore]
fn cotar_300_circulos_tempo() {
    let mut segs = vec![
        [[0.0, 0.0], [4.0, 0.0]],
        [[4.0, 0.0], [4.0, 3.0]],
        [[4.0, 3.0], [0.0, 3.0]],
        [[0.0, 3.0], [0.0, 0.0]],
    ];
    for i in 0..20 {
        for j in 0..15 {
            let c = [0.1 + 0.19 * i as f64, 0.1 + 0.19 * j as f64];
            let r = 0.02 + 0.001 * ((i + j) % 5) as f64;
            segs.extend(segs_de_circulo(c, r, 12));
        }
    }
    let v = vista_de_segmentos(&segs);
    let pc = peca("pilar40", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let entrada = [DesenhoDaFolha {
        vista: &v,
        cortes: &[],
    }];
    let t0 = Instant::now();
    let cot = cotar(&entrada, 50.0, 0.0, &r).expect("vista de 300 círculos cotada");
    let s = t0.elapsed().as_secs_f64();
    eprintln!(
        "cotar com 300 círculos: {s:.3} s ({} Ø)",
        cot[0].diametros.len()
    );
    assert_eq!(
        circulos_da_vista(&v).len(),
        300,
        "os 300 círculos são reconhecidos"
    );
    // um rótulo por diâmetro: são 5 raios diferentes (0,020 a 0,024 m)
    assert_eq!(cot[0].diametros.len(), 5, "um rótulo por diâmetro");
    if !cfg!(debug_assertions) {
        assert!(s < 1.0, "{s} s");
    }
}

/// Quarta rodada (correção 5, I2d): o chumbador de `chumb48` é um rótulo de 48 círculos.
#[test]
fn chumb48_conta_48_circulos() {
    let pc = peca("chumb48", 0.0, [0.0, 0.0, 0.0]);
    let f = folha(&pc, 50.0, 0.0, false);
    let (_, _, planta) = &f[0];
    assert_eq!(planta.diametros.len(), 1, "um rótulo só");
    assert_eq!(planta.diametros[0].quantos, 48);
}

/// Quarta rodada (I2g): `narizes_tubo` (dois narizes com um tubo no meio) tem duas pontas, não um
/// centro: o tubo não é a base.
#[test]
fn narizes_tubo_duas_pontas() {
    let pc = peca("narizes_tubo", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let tipos: Vec<TipoDeLocacao> = locacao(&pc, &r).iter().map(|p| p.tipo).collect();
    assert_eq!(tipos, vec![TipoDeLocacao::Ponta, TipoDeLocacao::Ponta]);
}

/// Junta malhas de texto (V, T, S), com os índices deslocados; cada uma tem os seus triângulos.
fn junta_malhas(partes: &[String]) -> String {
    let (mut nv, mut nf) = (0usize, 0usize);
    let mut s = String::new();
    for p in partes {
        for linha in p.lines() {
            let t: Vec<&str> = linha.split_whitespace().collect();
            match t.first().copied() {
                Some("T") => {
                    let v: Vec<usize> = t[1..].iter().filter_map(|c| c.parse().ok()).collect();
                    if let [a, b, c, f] = v.as_slice() {
                        s += &format!("T {} {} {} {}\n", a + nv, b + nv, c + nv, f + nf);
                    }
                }
                Some("V") | Some("S") => {
                    s += linha;
                    s.push('\n');
                }
                _ => {}
            }
        }
        nv += p.lines().filter(|l| l.starts_with("V ")).count();
        nf += p.lines().filter(|l| l.starts_with("S ")).count();
    }
    s
}

/// Pilares redondos de 24 lados, cada um (centro, raio), de z 0 a `h`. A malha inteira gira `giro`
/// graus em torno da origem e se desloca por `off` (as coordenadas de UTM, por exemplo). Os lados
/// são superfície de cilindro (`S cone` com seno 0), como na malha do Civil 3D, e não planos: sem
/// face plana vertical, o referencial da peça é o do desenho, como no protótipo com `curvas`.
fn malha_de_pilares(pilares: &[([f64; 2], f64)], h: f64, giro: f64, off: [f64; 3]) -> String {
    let (seno, cosseno) = giro.to_radians().sin_cos();
    let n = 24;
    let partes: Vec<String> = pilares
        .iter()
        .map(|&(c, r)| {
            let pt = |k: usize, z: f64| {
                let t = std::f64::consts::TAU * k as f64 / n as f64;
                let (x, y) = (c[0] + r * t.cos(), c[1] + r * t.sin());
                [
                    x * cosseno - y * seno + off[0],
                    x * seno + y * cosseno + off[1],
                    z + off[2],
                ]
            };
            let centro = [
                c[0] * cosseno - c[1] * seno + off[0],
                c[0] * seno + c[1] * cosseno + off[1],
                off[2],
            ];
            let mut s = String::new();
            for k in 0..n {
                let p = pt(k, 0.0);
                s += &format!("V {} {} {}\n", p[0], p[1], p[2]);
            }
            for k in 0..n {
                let p = pt(k, h);
                s += &format!("V {} {} {}\n", p[0], p[1], p[2]);
            }
            // face 0: lado (cilindro); 1: base (z = 0, normal para baixo); 2: topo (normal para cima).
            s += &format!(
                "S cone {} {} {} 0 0 1 {} 0 1\n",
                centro[0], centro[1], centro[2], r
            );
            s += &format!(
                "S plano {} {} {} 0 0 -1\n",
                pt(0, 0.0)[0],
                pt(0, 0.0)[1],
                off[2]
            );
            s += &format!(
                "S plano {} {} {} 0 0 1\n",
                pt(0, h)[0],
                pt(0, h)[1],
                pt(0, h)[2]
            );
            for k in 1..n - 1 {
                s += &format!("T 0 {} {} 1\n", k + 1, k);
            }
            for k in 1..n - 1 {
                s += &format!("T {} {} {} 2\n", n, n + k, n + k + 1);
            }
            for i in 0..n {
                let j = (i + 1) % n;
                s += &format!("T {} {} {} 0\n", i, j, n + j);
                s += &format!("T {} {} {} 0\n", i, n + j, n + i);
            }
            s
        })
        .collect();
    junta_malhas(&partes)
}

/// Locação (K11) de uma malha de texto, na frame da malha: soma-se a origem de trabalho da peça e
/// desfazem-se o deslocamento `off` e o giro `giro` da malha. Devolve (x, y) e o tipo de cada ponto.
fn locacao_na_malha(texto: &str, giro: f64, off: [f64; 3]) -> Vec<([f64; 2], TipoDeLocacao)> {
    let pc = peca_de_texto(texto);
    let o = pc.origem();
    let (seno, cosseno) = (-giro).to_radians().sin_cos();
    locacao(&pc, &pc.referencial())
        .iter()
        .map(|p| {
            let (x, y) = (p.ponto[0] + o[0] - off[0], p.ponto[1] + o[1] - off[1]);
            ([x * cosseno - y * seno, x * seno + y * cosseno], p.tipo)
        })
        .collect()
}

/// Confere a locação: a quantidade, e que cada ponto esperado (x, y) está lá com o tipo, a `tol`.
fn confere_locacao(
    got: &[([f64; 2], TipoDeLocacao)],
    tipo: TipoDeLocacao,
    esp: &[[f64; 2]],
    tol: f64,
) {
    assert_eq!(got.len(), esp.len(), "{got:?} contra {esp:?}");
    for e in esp {
        let achou = got
            .iter()
            .any(|(g, t)| *t == tipo && (g[0] - e[0]).abs() <= tol && (g[1] - e[1]).abs() <= tol);
        assert!(achou, "{got:?} sem {e:?} como {tipo:?}");
    }
}

/// Base da peça da fôrma «9 × 1»: um nariz de raio 0,5 m em cada ponta (x = 0 e x = 8), de z 0 a 6.
fn capsula_9_por_1() -> String {
    let arco = |cx: f64, a0: f64, a1: f64| -> Vec<[f64; 2]> {
        (0..=24)
            .map(|k| {
                let t = (a0 + (a1 - a0) * k as f64 / 24.0).to_radians();
                [cx + 0.5 * t.cos(), 0.5 * t.sin()]
            })
            .collect()
    };
    let mut base = arco(0.0, 90.0, 270.0);
    base.extend(arco(8.0, -90.0, 90.0));
    prisma_poligono(&base, 0.0, 6.0)
}

/// I1 (locação), linha 1 da tabela: dois pilares Ø40 a 6 m, alinhados com os eixos da peça: os 2
/// centros, não um só.
#[test]
fn i1_dois_pilares_em_linha_dao_os_dois_centros() {
    let texto = malha_de_pilares(&[([0.0, 0.0], 0.2), ([6.0, 0.0], 0.2)], 1.0, 0.0, [0.0; 3]);
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(&got, TipoDeLocacao::Centro, &[[0.0, 0.0], [6.0, 0.0]], 1e-9);
}

/// I1, linha 2: três pilares Ø40 em linha: os 2 das pontas, (0, 0) e (12, 0).
#[test]
fn i1_tres_pilares_em_linha_dao_os_centros_das_pontas() {
    let texto = malha_de_pilares(
        &[([0.0, 0.0], 0.2), ([6.0, 0.0], 0.2), ([12.0, 0.0], 0.2)],
        1.0,
        0.0,
        [0.0; 3],
    );
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(
        &got,
        TipoDeLocacao::Centro,
        &[[0.0, 0.0], [12.0, 0.0]],
        1e-9,
    );
}

/// I1, linha 3: Ø100 e Ø60 em linha: os 2 centros.
#[test]
fn i1_r100_e_r60_em_linha_dao_os_dois_centros() {
    let texto = malha_de_pilares(&[([0.0, 0.0], 0.5), ([6.0, 0.0], 0.3)], 1.0, 0.0, [0.0; 3]);
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(&got, TipoDeLocacao::Centro, &[[0.0, 0.0], [6.0, 0.0]], 1e-9);
}

/// I1, linha 4: dois pilares em (0; 4) e (4; 0), com x + y igual: os 2 centros (não duas pontas
/// no vazio). Os dois têm o mesmo `x + y`, então só a regra do mais distante os separa.
#[test]
fn i1_dois_pilares_na_diagonal_de_mesma_soma_dao_os_dois_centros() {
    let texto = malha_de_pilares(&[([0.0, 4.0], 0.2), ([4.0, 0.0], 0.2)], 1.0, 0.0, [0.0; 3]);
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(&got, TipoDeLocacao::Centro, &[[0.0, 4.0], [4.0, 0.0]], 1e-9);
}

/// I1, linha 5: pilar 9 × 1 com dois narizes e dois tubos Ø10 a 20 cm: as 2 pontas, a 9 m uma da
/// outra (de x = -0,5 a x = 8,5), e não um centro a 20 cm do outro.
#[test]
fn i1_pilar_9_por_1_com_tubos_dao_duas_pontas_a_9_m() {
    let tubos = malha_de_pilares(
        &[([4.0, 0.0], 0.05), ([4.2, 0.0], 0.05)],
        6.0,
        0.0,
        [0.0; 3],
    );
    let texto = junta_malhas(&[capsula_9_por_1(), tubos]);
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(&got, TipoDeLocacao::Ponta, &[[-0.5, 0.0], [8.5, 0.0]], 1e-9);
}

/// I1, círculo só: um pilar de Ø80 é a base toda: um centro.
#[test]
fn i1_circulo_so_da_um_centro() {
    let texto = malha_de_pilares(&[([1.0, 1.0], 0.4)], 1.0, 0.0, [0.0; 3]);
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(&got, TipoDeLocacao::Centro, &[[1.0, 1.0]], 1e-9);
}

/// I1, anéis concêntricos (dois círculos com o mesmo centro): um centro.
#[test]
fn i1_aneis_concentricos_dao_um_centro() {
    let texto = malha_de_pilares(&[([1.0, 1.0], 0.8), ([1.0, 1.0], 0.5)], 1.0, 0.0, [0.0; 3]);
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(&got, TipoDeLocacao::Centro, &[[1.0, 1.0]], 1e-9);
}

/// I1, a mesma linha de dois pilares girada em 37,437 graus: os mesmos centros, a 10 µm depois de
/// desfazer o giro.
#[test]
fn i1_dois_pilares_em_linha_girados_37_437_graus() {
    let texto = malha_de_pilares(
        &[([0.0, 0.0], 0.2), ([6.0, 0.0], 0.2)],
        1.0,
        37.437,
        [0.0; 3],
    );
    let got = locacao_na_malha(&texto, 37.437, [0.0; 3]);
    confere_locacao(&got, TipoDeLocacao::Centro, &[[0.0, 0.0], [6.0, 0.0]], 1e-5);
}

/// I1, a mesma linha em UTM (sem giro): os mesmos centros, a 10 µm depois de tirar a UTM.
#[test]
fn i1_dois_pilares_em_linha_em_utm() {
    let texto = malha_de_pilares(&[([0.0, 0.0], 0.2), ([6.0, 0.0], 0.2)], 1.0, 0.0, UTM);
    let got = locacao_na_malha(&texto, 0.0, UTM);
    confere_locacao(&got, TipoDeLocacao::Centro, &[[0.0, 0.0], [6.0, 0.0]], 1e-5);
}

/// I1, a mesma linha girada em 37,437 graus e em UTM ao mesmo tempo: os mesmos centros, a 10 µm.
#[test]
fn i1_dois_pilares_em_linha_girados_e_em_utm() {
    let texto = malha_de_pilares(&[([0.0, 0.0], 0.2), ([6.0, 0.0], 0.2)], 1.0, 37.437, UTM);
    let got = locacao_na_malha(&texto, 37.437, UTM);
    confere_locacao(&got, TipoDeLocacao::Centro, &[[0.0, 0.0], [6.0, 0.0]], 1e-5);
}

/// I1, a base tem um pedaço que não é círculo (uma elipse de 6,4 m por 4 m, sem cantos), que sai
/// da caixa dos círculos só em y: a caixa dos círculos não cobre a base, então são duas pontas (no
/// meio dos lados da caixa da base, no referencial da peça), não os centros. Mata a regra que
/// confere só um eixo. O oráculo é a caixa da base no referencial, como em
/// `locacao_ponta_sem_cantos_sai_na_cota_da_base`.
#[test]
fn i1_base_com_elipse_que_sai_em_y_dao_duas_pontas() {
    let mut base: Vec<[f64; 2]> = (0..24)
        .map(|k| {
            let t = std::f64::consts::TAU * k as f64 / 24.0;
            [3.0 + 3.2 * t.cos(), 2.0 * t.sin()]
        })
        .collect();
    for c in [[0.0, 0.0], [6.0, 0.0]] {
        base.extend((0..24).map(|k| {
            let t = std::f64::consts::TAU * k as f64 / 24.0;
            [c[0] + 0.2 * t.cos(), c[1] + 0.2 * t.sin()]
        }));
    }
    let circulos = malha_de_pilares(&[([0.0, 0.0], 0.2), ([6.0, 0.0], 0.2)], 1.0, 0.0, [0.0; 3]);
    let texto = junta_malhas(&[prisma_poligono(&base[..24], 0.0, 1.0), circulos]);
    let pc = peca_de_texto(&texto);
    let r = pc.referencial();
    let lx = |p: &[f64; 2]| p[0] * r.e0[0] + p[1] * r.e0[1];
    let ly = |p: &[f64; 2]| p[0] * r.e1[0] + p[1] * r.e1[1];
    let x0 = base.iter().map(lx).fold(f64::INFINITY, f64::min);
    let x1 = base.iter().map(lx).fold(f64::NEG_INFINITY, f64::max);
    let y0 = base.iter().map(ly).fold(f64::INFINITY, f64::min);
    let y1 = base.iter().map(ly).fold(f64::NEG_INFINITY, f64::max);
    let my = (y0 + y1) / 2.0;
    let no_global = |x: f64, y: f64| [r.e0[0] * x + r.e1[0] * y, r.e0[1] * x + r.e1[1] * y];
    let esp = [no_global(x0, my), no_global(x1, my)];
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(&got, TipoDeLocacao::Ponta, &esp, 1e-9);
}

/// I1, dois círculos cujos `x + y` diferem de 5 cm: não é empate, vale o de menor `x + y` (1,0), e
/// o de maior é (0; 1,05), os dois centros. Mata a folga de empate de 100 mm (JUNTA × 100).
#[test]
fn i1_soma_diferente_por_5_cm_nao_e_empate() {
    let texto = malha_de_pilares(&[([1.0, 0.0], 0.2), ([0.0, 1.05], 0.2)], 1.0, 0.0, [0.0; 3]);
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(
        &got,
        TipoDeLocacao::Centro,
        &[[1.0, 0.0], [0.0, 1.05]],
        1e-9,
    );
}

/// I1, três pilares que não se tocam: A (1; 0) com `x + y` = 1, B (-0,5; 1,55) com 1,05 (menor x) e
/// C (5; 5) com 10. A locação é A e C: o menor `x + y` é A, a 5 cm de B não é empate. Com a folga de
/// 100 mm (JUNTA × 100), B ganharia pelo menor x e sairia no lugar de A. Mata essa folga.
#[test]
fn i1_tres_pilares_com_soma_a_5_cm_nao_trocam_a_locacao() {
    let texto = malha_de_pilares(
        &[([1.0, 0.0], 0.2), ([-0.5, 1.55], 0.2), ([5.0, 5.0], 0.2)],
        1.0,
        0.0,
        [0.0; 3],
    );
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(&got, TipoDeLocacao::Centro, &[[1.0, 0.0], [5.0, 5.0]], 1e-9);
}

/// I1, quatro pilares redondos (Ø 40 cm) em (1, 1), (5, 1), (1, 4) e (5, 4), sem nada que os una:
/// os centros de menor e de maior `x + y`, (1, 1) e (5, 4), não um dos pilares.
#[test]
fn quatro_circulos_na_base_dao_dois_centros_opostos() {
    let texto = malha_de_pilares(
        &[
            ([1.0, 1.0], 0.2),
            ([5.0, 1.0], 0.2),
            ([1.0, 4.0], 0.2),
            ([5.0, 4.0], 0.2),
        ],
        1.0,
        0.0,
        [0.0; 3],
    );
    let got = locacao_na_malha(&texto, 0.0, [0.0; 3]);
    confere_locacao(&got, TipoDeLocacao::Centro, &[[1.0, 1.0], [5.0, 4.0]], 1e-6);
}

/// M1 (tabela): `circulos_da_vista` com uma vista que tem um número ruim devolve lista vazia, sem
/// pânico. O controle é a mesma vista sem o número ruim: acha o círculo.
fn vista_com_circulo() -> VistaDaPeca {
    vista_de_segmentos(&segs_de_circulo([0.0, 0.0], 1.0, 24))
}

#[test]
fn circulos_vista_controle_acha_o_circulo() {
    assert_eq!(circulos_da_vista(&vista_com_circulo()).len(), 1);
}

/// M1, linha 1: uma ponta de linha NaN.
#[test]
fn circulos_vista_com_nan_em_linha_e_vazia() {
    let mut v = vista_com_circulo();
    if let Some(l) = v.linhas.first_mut() {
        l.a[0] = f64::NAN;
    }
    assert!(circulos_da_vista(&v).is_empty());
}

/// M1, linha 2: uma ponta de linha infinita.
#[test]
fn circulos_vista_com_infinito_em_linha_e_vazia() {
    let mut v = vista_com_circulo();
    if let Some(l) = v.linhas.first_mut() {
        l.b[1] = f64::INFINITY;
    }
    assert!(circulos_da_vista(&v).is_empty());
}

/// M1, linha 3: uma coordenada de 1e300 (estoura a soma dos quadrados, que o círculo faz).
#[test]
fn circulos_vista_com_1e300_em_linha_e_vazia() {
    let mut v = vista_com_circulo();
    if let Some(l) = v.linhas.last_mut() {
        l.a[0] = 1e300;
    }
    assert!(circulos_da_vista(&v).is_empty());
}

/// M1, linha 4: a flecha não finita (a vista não é válida mesmo com as linhas boas).
#[test]
fn circulos_vista_com_flecha_nan_e_vazia() {
    let mut v = vista_com_circulo();
    v.flecha_m = f64::NAN;
    assert!(circulos_da_vista(&v).is_empty());
}

/// M1, linha 5: a direção «direita» infinita.
#[test]
fn circulos_vista_com_direita_infinita_e_vazia() {
    let mut v = vista_com_circulo();
    v.direita[0] = f64::INFINITY;
    assert!(circulos_da_vista(&v).is_empty());
}

/// M2 (tabela), cotar. Um desenho de `pilar40` com um corte marcado; o resultado do `cotar`.
fn cotar_com_corte(corte: CorteMarcado, escala: f64) -> Result<Vec<DesenhoCotado>, ErroFormaCotas> {
    let pc = peca("pilar40", 0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let base = vista(&pc, &r, [0.0, 0.0, -1.0], None);
    let cortes = [corte];
    cotar(
        &[DesenhoDaFolha {
            vista: &base,
            cortes: &cortes,
        }],
        escala,
        0.0,
        &r,
    )
}

/// Corte marcado de referência: olhar para +Z, plano a 0,5 m.
fn corte_ok() -> CorteMarcado {
    CorteMarcado {
        nome: "A".to_string(),
        olhar: [0.0, 0.0, 1.0],
        plano: 0.5,
    }
}

/// M2, linha 1: plano NaN é `ValorInvalido`.
#[test]
fn cotar_corte_com_plano_nan() {
    let mut c = corte_ok();
    c.plano = f64::NAN;
    assert_eq!(
        cotar_com_corte(c, 50.0).err(),
        Some(ErroFormaCotas::ValorInvalido)
    );
}

/// M2, linha 2: plano infinito é `ValorInvalido`.
#[test]
fn cotar_corte_com_plano_infinito() {
    let mut c = corte_ok();
    c.plano = f64::INFINITY;
    assert_eq!(
        cotar_com_corte(c, 50.0).err(),
        Some(ErroFormaCotas::ValorInvalido)
    );
}

/// M2, linha 3: olhar com NaN é `ValorInvalido`.
#[test]
fn cotar_corte_com_olhar_nan() {
    let mut c = corte_ok();
    c.olhar = [f64::NAN, 0.0, 1.0];
    assert_eq!(
        cotar_com_corte(c, 50.0).err(),
        Some(ErroFormaCotas::ValorInvalido)
    );
}

/// M2, linha 4: plano de módulo acima de 1e6 m é `ValorInvalido`.
#[test]
fn cotar_corte_com_plano_acima_de_1e6() {
    let mut c = corte_ok();
    c.plano = 1e7;
    assert_eq!(
        cotar_com_corte(c, 50.0).err(),
        Some(ErroFormaCotas::ValorInvalido)
    );
}

/// M2, linha 5: escala de 1e-305 (tamanho infinito no papel) é `EscalaInvalida`.
#[test]
fn cotar_escala_de_1e_menos_305() {
    assert_eq!(
        cotar_com_corte(corte_ok(), 1e-305).err(),
        Some(ErroFormaCotas::EscalaInvalida)
    );
}

/// M2, linha 6: escala acima de 1e6 é `EscalaInvalida`.
#[test]
fn cotar_escala_acima_de_1e6() {
    assert_eq!(
        cotar_com_corte(corte_ok(), 2e6).err(),
        Some(ErroFormaCotas::EscalaInvalida)
    );
}

/// M2, linha 7: a escala nas duas bordas (1e-3 e 1e6) passa; o controle é o corte bom.
#[test]
fn cotar_escala_nas_bordas_passa() {
    assert!(cotar_com_corte(corte_ok(), 1e-3).is_ok());
    assert!(cotar_com_corte(corte_ok(), 1e6).is_ok());
}

/// Malha de uma caixa de `lado` m de lado, de canto em `o` (os seis planos).
fn caixa_texto(o: [f64; 3], lado: [f64; 3]) -> String {
    let c = |i: usize| {
        [
            o[0] + if i & 1 == 1 { lado[0] } else { 0.0 },
            o[1] + if i & 2 == 2 { lado[1] } else { 0.0 },
            o[2] + if i & 4 == 4 { lado[2] } else { 0.0 },
        ]
    };
    let vs: Vec<[f64; 3]> = (0..8).map(c).collect();
    let faces = vec![
        vec![0, 2, 3, 1],
        vec![4, 5, 7, 6],
        vec![0, 1, 5, 4],
        vec![2, 6, 7, 3],
        vec![0, 4, 6, 2],
        vec![1, 3, 7, 5],
    ];
    malha_de_faces(&vs, &faces)
}

/// M2, linha 8: vértice com módulo acima de 1e6 m, já sem a origem de trabalho, é recusado com
/// `CoordenadaNaoFinita` (a variante de vértice ruim). A caixa tem 2e6 m de comprimento, de canto
/// em (0, 0, 0): a origem é zero, e o vértice passa de 1e6.
#[test]
fn peca_vertice_acima_de_1e6_sem_origem_e_recusada() {
    let m = peca_de_texto_malha(&caixa_texto([0.0, 0.0, 0.0], [2e6, 1.0, 1.0]));
    assert!(
        matches!(m, Err(ErroFormaVista::CoordenadaNaoFinita { .. })),
        "{m:?}"
    );
}

/// M2, linha 8b: o limite é do módulo do vértice (a norma), não de cada coordenada: (9e5, 9e5, 9e5),
/// com cada coordenada abaixo de 1e6, tem módulo de 1,56e6 e é recusado.
#[test]
fn peca_vertice_de_modulo_acima_de_1e6_e_recusada_mesmo_com_coordenadas_menores() {
    let m = peca_de_texto_malha(&caixa_texto([0.0, 0.0, 0.0], [9e5, 9e5, 9e5]));
    assert!(
        matches!(m, Err(ErroFormaVista::CoordenadaNaoFinita { .. })),
        "{m:?}"
    );
}

/// M2, linha 9 (controle): coordenada de arquivo grande (UTM, 7 milhões) continua aceita, porque a
/// origem de trabalho a tira antes: a caixa de 1 m fica com vértices de até 1 m.
#[test]
fn peca_utm_de_7_milhoes_continua_aceita() {
    let m = peca_de_texto_malha(&caixa_texto([7e6, 7e6, 0.0], [1.0, 1.0, 1.0]));
    assert!(m.is_ok(), "{m:?}");
}

/// Só a `PecaForma::nova` de uma malha de texto, para os testes de M2.
fn peca_de_texto_malha(t: &str) -> Result<PecaForma, ErroFormaVista> {
    let arq = forma_vista_comum::ler(t).expect("malha de texto");
    PecaForma::nova(&ajuda::malha_de(&arq))
}

//! Dourado da vista da peça (Parte 2A, parte 2): cada uma das 39 peças de `tests/dados/forma_vista/`
//! contra o que o protótipo Python desenhou (`exporta.py`), com o referencial calculado. Confere REF,
//! cada bloco `D` (vista ou corte) e cada `E` (seção aberta, que tem de dar `SecaoAberta`).
//!
//! `grandes` só roda com `TR_FORMA_VISTA_GRANDES` apontando para a pasta com `esfera.txt` e `toro.txt`
//! (sem a variável, passa sem fazer nada, como `converter_sfq.rs`).
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr
)]

mod forma_vista_comum;

// Cada teste usa só parte do auxiliar.
#[allow(dead_code)]
#[path = "forma_vista_comum/ajuda.rs"]
mod ajuda;

use std::path::Path;

use aco_lista::forma_vista::{ErroFormaVista, PecaForma, PedidoDeVista, VistaDaPeca};
use ajuda::{Diferenca, area_bate, compara, malha_de};
use forma_vista_comum as comum;

/// Tolerância do REF (componente a componente) e da área do REF.
const TOL_REF: f64 = 1e-9;
const TOL_AREA_REF: f64 = 1e-6;

/// Maior de duas diferenças, família a família.
fn maior(a: Diferenca, b: Diferenca) -> Diferenca {
    Diferenca {
        visiveis: a.visiveis.max(b.visiveis),
        ocultas: a.ocultas.max(b.ocultas),
        linhas: a.linhas.max(b.linhas),
        sem_par: a.sem_par.max(b.sem_par),
    }
}

/// Confere um arquivo dourado inteiro e devolve a maior diferença medida (em metros).
fn confere_arquivo(arq: &comum::Peca) -> Diferenca {
    let malha = malha_de(arq);
    let pc = PecaForma::nova(&malha).expect("malha do dourado deve ser aceita");
    let r = pc.referencial();

    let gold = arq.referencial.as_ref().expect("o dourado tem REF");
    for (ours, g) in [r.e0, r.e1, r.e2].iter().zip(gold.eixos.iter()) {
        for k in 0..3 {
            assert!(
                (ours[k] - g[k]).abs() <= TOL_REF,
                "REF: componente {k} difere: {} contra {}",
                ours[k],
                g[k]
            );
        }
    }
    let empate = r.frente.as_ref().map_or(0, |f| f.empate);
    assert_eq!(empate, gold.empate, "REF: empate");
    let simetrica = r.frente.as_ref().map_or(0, |f| usize::from(f.simetrica));
    assert_eq!(simetrica, gold.simetrica, "REF: simetrica");
    match (r.frente.as_ref().map(|f| f.area_m2), gold.area) {
        (None, None) => {}
        (Some(a), Some(b)) => assert!((a - b).abs() <= TOL_AREA_REF, "REF: área {a} contra {b}"),
        other => panic!("REF: área presente só de um lado: {other:?}"),
    }

    let mut pior = Diferenca {
        visiveis: 0.0,
        ocultas: 0.0,
        linhas: 0.0,
        sem_par: 0,
    };
    for v in &arq.vistas {
        if v.secao {
            let plano = pc
                .plano_local(v.olhar, v.plano.expect("E tem plano"))
                .expect("olhar e plano do E são válidos");
            let pedido = PedidoDeVista {
                olhar: v.olhar,
                plano: Some(plano),
                ocultas: true,
            };
            let res = pc.vista(&r, &pedido);
            assert_eq!(
                res.map(|_| ()),
                Err(ErroFormaVista::SecaoAberta),
                "{}: a seção aberta tem de dar SecaoAberta",
                v.nome
            );
            continue;
        }
        let plano = v.plano.map(|p| {
            pc.plano_local(v.olhar, p)
                .expect("olhar e plano do dourado são válidos")
        });
        let pedido = PedidoDeVista {
            olhar: v.olhar,
            plano,
            ocultas: true,
        };
        let nossa = pc.vista(&r, &pedido).expect("a vista do dourado sai");
        let d = compara(&nossa, v, false).unwrap_or_else(|e| panic!("{}: {e}", v.nome));
        assert!(
            area_bate(nossa.area_m2, v.area),
            "{}: área da seção {:?} contra {:?}",
            v.nome,
            nossa.area_m2,
            v.area
        );
        pior = maior(pior, d);
    }
    pior
}

/// Confere uma peça pelo nome e informa a maior diferença (µm).
fn confere_peca(nome: &str) {
    let arq = comum::carregar(nome);
    let d = confere_arquivo(&arq);
    let total = d.visiveis.max(d.ocultas).max(d.linhas);
    eprintln!("{nome}: maior diferença {:.3} µm", total * 1e6);
    assert!(
        total <= ajuda::TOL_SEM_GIRO,
        "{nome}: maior diferença {:.3} µm, limite 1 µm",
        total * 1e6
    );
}

/// Um teste por peça do dourado.
macro_rules! caso {
    ($nome_do_teste:ident, $arquivo:literal) => {
        #[test]
        fn $nome_do_teste() {
            confere_peca($arquivo);
        }
    };
}

caso!(dourado_ancora, "ancora");
caso!(dourado_ancora_sem_leitor, "ancora_sem_leitor");
caso!(dourado_arco_quina, "arco_quina");
caso!(dourado_aresta_comum, "aresta_comum");
caso!(dourado_barragem, "barragem");
caso!(dourado_bloco_vao, "bloco_vao");
caso!(dourado_caimento_01, "caimento_01");
caso!(dourado_caimento_05, "caimento_05");
caso!(dourado_caixa, "caixa");
caso!(dourado_caixa_furo, "caixa_furo");
caso!(dourado_caixa_furo_cego, "caixa_furo_cego");
caso!(dourado_cilindro, "cilindro");
caso!(dourado_cilindro_cone, "cilindro_cone");
caso!(dourado_cilindro_cone_apice, "cilindro_cone_apice");
caso!(dourado_cone_aberto, "cone_aberto");
caso!(dourado_consolo, "consolo");
caso!(dourado_cunha, "cunha");
caso!(dourado_duas_caixas, "duas_caixas");
caso!(dourado_esfera_64, "esfera_64");
caso!(dourado_rampa_10, "rampa_10");
caso!(dourado_retangulo_arredondado, "retangulo_arredondado");
caso!(dourado_tomada, "tomada");
caso!(dourado_toro_96, "toro_96");
caso!(dourado_chanfro, "chanfro");
caso!(dourado_furo_obliquo_cruz, "furo_obliquo_cruz");
caso!(dourado_ilha_no_vazio, "ilha_no_vazio");
caso!(dourado_quase_iguais, "quase_iguais");
caso!(dourado_sapata_divisa, "sapata_divisa");
caso!(dourado_pilar40, "pilar40");
caso!(dourado_dente_250, "dente_250");
caso!(dourado_terco_333, "terco_333");
caso!(dourado_quebrada, "quebrada");
caso!(dourado_galeria, "galeria");
caso!(dourado_nariz, "nariz");
caso!(dourado_nariz_torto, "nariz_torto");
caso!(dourado_laje_viga, "laje_viga");
caso!(dourado_degraus, "degraus");
caso!(dourado_placa_fina, "placa_fina");
caso!(dourado_parede_furo, "parede_furo");

/// Os 39 arquivos (28 de antes e as 11 da Parte 2B) têm 251 desenhos (`D`) no total e uma seção
/// aberta (`E`).
#[test]
fn total_de_desenhos_251() {
    let nomes = [
        "ancora",
        "ancora_sem_leitor",
        "arco_quina",
        "aresta_comum",
        "barragem",
        "bloco_vao",
        "caimento_01",
        "caimento_05",
        "caixa",
        "caixa_furo",
        "caixa_furo_cego",
        "cilindro",
        "cilindro_cone",
        "cilindro_cone_apice",
        "cone_aberto",
        "consolo",
        "chanfro",
        "cunha",
        "duas_caixas",
        "esfera_64",
        "furo_obliquo_cruz",
        "ilha_no_vazio",
        "quase_iguais",
        "rampa_10",
        "retangulo_arredondado",
        "sapata_divisa",
        "tomada",
        "toro_96",
        "pilar40",
        "dente_250",
        "terco_333",
        "quebrada",
        "galeria",
        "nariz",
        "nariz_torto",
        "laje_viga",
        "degraus",
        "placa_fina",
        "parede_furo",
    ];
    let mut desenhos = 0usize;
    let mut secoes = 0usize;
    for nome in nomes {
        let arq = comum::carregar(nome);
        desenhos += arq.vistas.iter().filter(|v| !v.secao).count();
        secoes += arq.vistas.iter().filter(|v| v.secao).count();
    }
    assert_eq!(desenhos, 251, "desenhos D no dourado");
    assert_eq!(secoes, 1, "seções abertas E no dourado");
}

/// Esfera e toro do CAD (`grandes/`), só com a variável `TR_FORMA_VISTA_GRANDES`.
#[test]
fn grandes() {
    let Ok(pasta) = std::env::var("TR_FORMA_VISTA_GRANDES") else {
        return;
    };
    for nome in ["esfera", "toro"] {
        let caminho = Path::new(&pasta).join(format!("{nome}.txt"));
        let texto = std::fs::read_to_string(&caminho)
            .unwrap_or_else(|e| panic!("{}: {e}", caminho.display()));
        let arq = comum::ler(&texto).unwrap_or_else(|e| panic!("{nome}: {e}"));
        let d = confere_arquivo(&arq);
        let total = d.visiveis.max(d.ocultas).max(d.linhas);
        eprintln!("grandes {nome}: maior diferença {:.3} µm", total * 1e6);
        assert!(
            total <= ajuda::TOL_SEM_GIRO,
            "grandes {nome}: {:.3} µm",
            total * 1e6
        );
    }
}

/// Primeira vista (sem seção) das peças escolhidas que atende ao filtro, com a vista do dourado.
fn vista_com(filtro: impl Fn(&VistaDaPeca) -> bool) -> (VistaDaPeca, comum::Vista) {
    for nome in ["caixa_furo", "tomada", "barragem", "cilindro", "ancora"] {
        let arq = comum::carregar(nome);
        let pc = PecaForma::nova(&malha_de(&arq)).expect("malha");
        let r = ajuda::referencial_de(arq.referencial.as_ref().expect("REF"));
        for v in arq.vistas.into_iter().filter(|v| !v.secao) {
            let plano = v.plano.map(|p| pc.plano_local(v.olhar, p).expect("plano"));
            let pedido = PedidoDeVista {
                olhar: v.olhar,
                plano,
                ocultas: true,
            };
            let nossa = pc.vista(&r, &pedido).expect("vista");
            if filtro(&nossa) {
                return (nossa, v);
            }
        }
    }
    panic!("nenhuma vista atende ao filtro");
}

/// Comprimento de uma linha oculta da vista.
fn comp(s: &[[f64; 2]; 2]) -> f64 {
    (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])
}

/// Mutante (a): tirar um segmento visível falha sem giro e com giro.
#[test]
fn mutante_visivel_removida_falha_nos_dois_modos() {
    let (nossa, gold) = vista_com(|n| !n.visiveis.is_empty());
    assert!(
        compara(&nossa, &gold, false).is_ok(),
        "sem mutação, sem giro"
    );
    assert!(
        compara(&nossa, &gold, true).is_ok(),
        "sem mutação, com giro"
    );
    let mut m = nossa.clone();
    m.visiveis.remove(0);
    assert!(
        compara(&m, &gold, false).is_err(),
        "visível tirada, sem giro"
    );
    assert!(
        compara(&m, &gold, true).is_err(),
        "visível tirada, com giro"
    );
}

/// Mutante (b): um vazio deslocado 0,1 mm falha com giro (o contorno tem de bater a 6 µm).
#[test]
fn mutante_vazio_deslocado_falha_no_giro() {
    let (nossa, gold) = vista_com(|n| n.regioes.iter().any(|r| !r.vazios.is_empty()));
    assert!(
        compara(&nossa, &gold, true).is_ok(),
        "sem mutação, com giro"
    );
    let mut m = nossa.clone();
    let vazio = m
        .regioes
        .iter_mut()
        .find_map(|r| r.vazios.first_mut())
        .expect("um vazio");
    for p in vazio.iter_mut() {
        p[0] += 0.0001;
    }
    let erro = compara(&m, &gold, true).expect_err("vazio de 0,1 mm tem de falhar no giro");
    assert!(erro.contains("contorno"), "erro: {erro}");
}

/// Mutante (c): uma oculta de 10 cm afastada 10 µm falha com giro (o par tem de bater a 2 µm).
#[test]
fn mutante_oculta_deslocada_falha_no_giro() {
    let (nossa, gold) = vista_com(|n| n.ocultas.iter().any(|s| comp(s) >= 0.1));
    assert!(
        compara(&nossa, &gold, true).is_ok(),
        "sem mutação, com giro"
    );
    let mut m = nossa.clone();
    let s = m
        .ocultas
        .iter_mut()
        .find(|s| comp(s) >= 0.1)
        .expect("uma oculta de 10 cm");
    for p in s.iter_mut() {
        p[0] += 0.00001;
    }
    let erro = compara(&m, &gold, true).expect_err("oculta afastada 10 µm tem de falhar no giro");
    assert!(erro.contains("oculta"), "erro: {erro}");
}

/// Linhas com giro (rodada 3): uma linha do corte da âncora C-C deslocada 1 mm para o lado tem de
/// falhar. Sem mutação, a vista passa com giro (é a mesma peça sem girar).
#[test]
fn mutante_linha_do_corte_deslocada_falha_no_giro() {
    let arq = comum::carregar("ancora");
    let pc = PecaForma::nova(&malha_de(&arq)).expect("malha");
    let r = ajuda::referencial_de(arq.referencial.as_ref().expect("REF"));
    let gold = arq
        .vistas
        .into_iter()
        .find(|v| v.nome == "C-C")
        .expect("vista C-C da âncora");
    let plano = gold
        .plano
        .map(|p| pc.plano_local(gold.olhar, p).expect("plano"));
    let pedido = PedidoDeVista {
        olhar: gold.olhar,
        plano,
        ocultas: true,
    };
    let nossa = pc.vista(&r, &pedido).expect("C-C");
    assert!(
        compara(&nossa, &gold, true).is_ok(),
        "sem mutação, com giro"
    );
    let mut m = nossa.clone();
    let l = m
        .linhas
        .iter_mut()
        .find(|l| (l.b[0] - l.a[0]).hypot(l.b[1] - l.a[1]) > 0.01)
        .expect("uma linha do corte");
    let (dx, dy) = (l.b[0] - l.a[0], l.b[1] - l.a[1]);
    let c = dx.hypot(dy);
    let (nx, ny) = (-dy / c, dx / c);
    for p in [&mut l.a, &mut l.b] {
        p[0] += 0.001 * nx;
        p[1] += 0.001 * ny;
    }
    let erro = compara(&m, &gold, true).expect_err("linha deslocada 1 mm tem de falhar com giro");
    assert!(erro.contains("linha"), "erro: {erro}");
}

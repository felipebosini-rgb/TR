//! Giros da vista da peça (Parte 2A, parte 2): a mesma peça girada em planta e levada para UTM tem
//! de dar o mesmo desenho, com o olhar, o referencial e o plano passados pelo dourado girado. A
//! origem de trabalho sai sozinha (coordenadas acima de 100 m).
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

use aco_lista::forma_vista::{PecaForma, PedidoDeVista, Referencial};
use ajuda::{FOLGA_ANCORA, aplica, compara_com, folga_da_peca, gira_malha, malha_de, produto};
use forma_vista_comum as comum;

/// Canto de UTM somado a todas as peças: a origem de trabalho tem de sair dele.
const UTM: [f64; 3] = [712345.67, 7012345.67, 812.3];

/// Giros em planta, em graus: um caso geral, um quase zero, um de costas e um comum.
const GIROS: [f64; 4] = [37.437, -0.001, 100.0, 30.05];

/// Peças do giro: as do enunciado da Parte 2A e as 11 da Parte 2B.
const PECAS: [&str; 16] = [
    "tomada",
    "ancora",
    "rampa_10",
    "caixa_furo",
    "retangulo_arredondado",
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

/// Cada peça, cada giro: todo `D` do dourado, com olhar e referencial girados e o plano por
/// `plano_local`, tem de dar o mesmo desenho (2 µm, cada um levado ao seu canto mínimo), a mesma
/// quantidade de linhas e a mesma área.
#[test]
fn giros() {
    let mut pior = 0.0_f64;
    for nome in PECAS {
        let arq = comum::carregar(nome);
        let base = malha_de(&arq);
        let gold = arq.referencial.as_ref().expect("REF");
        for graus in GIROS {
            let rot = ajuda::giro_z(graus);
            let pc = PecaForma::nova(&gira_malha(&base, graus, UTM)).expect("malha girada");
            let refe = Referencial {
                e0: aplica(&rot, gold.eixos[0]),
                e1: aplica(&rot, gold.eixos[1]),
                e2: aplica(&rot, gold.eixos[2]),
                frente: None,
            };
            let mut sem_par = 0usize;
            for v in arq.vistas.iter().filter(|v| !v.secao) {
                let olhar = aplica(&rot, v.olhar);
                let plano = match v.plano {
                    Some(p) => {
                        // Plano no espaço do arquivo girado: p·d + UTM·d, com d = R·d0.
                        let global = p + produto(UTM, olhar);
                        Some(pc.plano_local(olhar, global).expect("plano válido"))
                    }
                    None => None,
                };
                let pedido = PedidoDeVista {
                    olhar,
                    plano,
                    ocultas: true,
                };
                let nossa = pc.vista(&refe, &pedido).expect("vista girada");
                let d = compara_com(&nossa, v, true, folga_da_peca(nome))
                    .unwrap_or_else(|e| panic!("{nome} giro {graus} {}: {e}", v.nome));
                let area_ok = ajuda::area_bate(nossa.area_m2, v.area);
                assert!(
                    area_ok,
                    "{nome} giro {graus} {}: área {:?} contra {:?}",
                    v.nome, nossa.area_m2, v.area
                );
                let total = d.visiveis.max(d.ocultas).max(d.linhas);
                sem_par += d.sem_par;
                pior = pior.max(total);
                assert!(
                    total <= ajuda::TOL_DOURADO,
                    "{nome} giro {graus} {}: {:.3} µm",
                    v.nome,
                    total * 1e6
                );
            }
            eprintln!("giros {nome} giro {graus}: {sem_par} linhas sem par a 2 µm");
        }
    }
    eprintln!("giros: maior diferença {:.3} µm", pior * 1e6);
}

/// O referencial da peça girada (calculado pela peça, sem o dourado) é o do dourado girado, a 1e-6.
#[test]
fn referencial_gira() {
    for nome in ["tomada", "ancora", "rampa_10"] {
        let arq = comum::carregar(nome);
        let base = malha_de(&arq);
        let gold = arq.referencial.as_ref().expect("REF");
        for graus in GIROS {
            let rot = ajuda::giro_z(graus);
            let pc = PecaForma::nova(&gira_malha(&base, graus, UTM)).expect("malha girada");
            let r = pc.referencial();
            for (ours, g) in [(r.e0, gold.eixos[0]), (r.e1, gold.eixos[1])] {
                let esperado = aplica(&rot, g);
                for k in 0..3 {
                    assert!(
                        (ours[k] - esperado[k]).abs() <= 1e-6,
                        "{nome} giro {graus}: componente {k} de e0/e1"
                    );
                }
            }
        }
    }
}

/// Vistas de `nome` girada a `graus`: cada `D` do dourado com a vista da peça já calculada.
fn vistas_giradas(
    nome: &str,
    graus: f64,
) -> Vec<(comum::Vista, aco_lista::forma_vista::VistaDaPeca)> {
    let arq = comum::carregar(nome);
    let base = malha_de(&arq);
    let gold = arq.referencial.as_ref().expect("REF");
    let rot = ajuda::giro_z(graus);
    let pc = PecaForma::nova(&gira_malha(&base, graus, UTM)).expect("malha girada");
    let refe = Referencial {
        e0: aplica(&rot, gold.eixos[0]),
        e1: aplica(&rot, gold.eixos[1]),
        e2: aplica(&rot, gold.eixos[2]),
        frente: None,
    };
    let mut out = Vec::new();
    for v in arq.vistas.iter().filter(|v| !v.secao) {
        let olhar = aplica(&rot, v.olhar);
        let plano = v.plano.map(|p| {
            pc.plano_local(olhar, p + produto(UTM, olhar))
                .expect("plano válido")
        });
        let pedido = PedidoDeVista {
            olhar,
            plano,
            ocultas: true,
        };
        let nossa = pc.vista(&refe, &pedido).expect("vista girada");
        out.push((v.clone(), nossa));
    }
    out
}

/// Índice da maior linha de cota (por comprimento) do dourado.
fn maior_linha(v: &comum::Vista) -> Option<usize> {
    v.linhas
        .iter()
        .enumerate()
        .max_by(|(_, (a, _)), (_, (b, _))| {
            let ca = (a[2] - a[0]).hypot(a[3] - a[1]);
            let cb = (b[2] - b[0]).hypot(b[3] - b[1]);
            ca.total_cmp(&cb)
        })
        .map(|(k, _)| k)
}

/// Em cada vista com linhas de cota de `ancora` girada, muda a maior linha do dourado de um jeito
/// e confere que a comparação com giro falha (a linha tem de ser pega, não passar pela folga).
fn mutante_na_maior_linha(mutar: impl Fn(&mut ([f64; 4], i32))) {
    let mut conferidas = 0usize;
    for (v, nossa) in vistas_giradas("ancora", 37.437) {
        let Some(k) = maior_linha(&v) else {
            continue;
        };
        // Sem mutação, a vista tem de passar: assim o erro do mutante é só o da linha.
        if let Err(e) = compara_com(&nossa, &v, true, FOLGA_ANCORA) {
            panic!("ancora giro 37,437 {}: sem mutação já falha: {e}", v.nome);
        }
        let mut mutado = v.clone();
        mutar(&mut mutado.linhas[k]);
        let erro = compara_com(&nossa, &mutado, true, FOLGA_ANCORA)
            .err()
            .unwrap_or_default();
        assert!(
            erro.contains("linha"),
            "ancora giro 37,437 {}: a maior linha mutada não foi pega (erro: {erro:?})",
            v.nome
        );
        conferidas += 1;
    }
    assert!(conferidas > 0, "nenhuma vista com linha de cota");
}

/// T-E: trocar o lado alto da maior linha tem de falhar com giro (I5, folga de 0,1 mm ao longo da
/// linha inteira contra linhas com o mesmo lado alto).
#[test]
fn t_e_alto_da_maior_linha_trocado_falha() {
    mutante_na_maior_linha(|(_, alto)| *alto = if *alto == 0 { 1 } else { -*alto });
}

/// T-E: trocar a maior linha por uma diagonal (mesmo ponto de partida, ponta deslocada no eixo X
/// pelo próprio comprimento) tem de falhar com giro.
#[test]
fn t_e_maior_linha_trocada_por_diagonal_falha() {
    mutante_na_maior_linha(|(l, _)| {
        let comprimento = (l[2] - l[0]).hypot(l[3] - l[1]);
        l[2] += comprimento;
        l[3] += comprimento;
    });
}

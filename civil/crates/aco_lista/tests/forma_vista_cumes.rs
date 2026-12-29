//! Cumes e planta de teto da vista (Parte 2B): o diâmetro de um cilindro cortado sai exato nas cotas,
//! os cumes da galeria e do nariz caem onde a geometria manda, reta não tem cume, o desenho não muda,
//! e a planta de teto espelha sem trocar a direita, a cima e o lado alto. Conta à parte, sem dourado.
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

use aco_lista::forma_vista::{
    CumeDaVista, LinhaDaVista, PecaForma, PedidoDeVista, Referencial, RegiaoCortada,
    SuperficieFace, VistaDaPeca,
};
use ajuda::{aplica, gira_malha, malha_de};
use forma_vista_comum as comum;

/// Giros do cilindro e do cone (graus): zero, um caso geral e o de 37,437.
const GIROS_CILINDRO: [f64; 3] = [0.0, 11.3, 37.437];

/// Peça girada em planta (sem origem de UTM): a malha, o referencial e a matriz de giro.
fn pc_girada(nome: &str, graus: f64) -> (PecaForma, Referencial, [[f64; 3]; 3]) {
    let arq = comum::carregar(nome);
    let base = malha_de(&arq);
    let gold = arq.referencial.as_ref().expect("o dourado tem REF");
    let rot = ajuda::giro_z(graus);
    let pc = PecaForma::nova(&gira_malha(&base, graus, [0.0; 3])).expect("malha girada");
    let refe = Referencial {
        e0: aplica(&rot, gold.eixos[0]),
        e1: aplica(&rot, gold.eixos[1]),
        e2: aplica(&rot, gold.eixos[2]),
        frente: None,
    };
    (pc, refe, rot)
}

/// Plano de corte (global, ao longo de `olhar` fixo) que passa pelo eixo da peça girada: o eixo
/// original está em `x_eixo` e vai para `R · (x_eixo, 0, 0)` com o giro. `folga` afasta o plano do
/// eixo na direção de `-olhar` (unitário), depois do giro.
fn plano_pelo_eixo(rot: &[[f64; 3]; 3], x_eixo: f64, olhar: [f64; 3], folga: f64) -> f64 {
    ajuda::produto(aplica(rot, [x_eixo, 0.0, 0.0]), olhar) - folga
}

/// Vista com corte no plano `plano` (global, ao longo do olhar) e linhas ocultas.
fn vista_com_corte(pc: &PecaForma, refe: &Referencial, olhar: [f64; 3], plano: f64) -> VistaDaPeca {
    let plano_local = pc.plano_local(olhar, plano).expect("plano válido");
    let pedido = PedidoDeVista {
        olhar,
        plano: Some(plano_local),
        ocultas: true,
    };
    pc.vista(refe, &pedido).expect("vista com corte")
}

/// Distância de `p` ao segmento `a-b`.
fn dist_ponto_seg(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let e = [b[0] - a[0], b[1] - a[1]];
    let l2 = e[0] * e[0] + e[1] * e[1];
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * e[0]).hypot(p[1] - a[1] - t * e[1])
}

/// Distância de `p` ao contorno das regiões (arestas dos laços de fora e dos vazios).
fn dist_ao_contorno(p: [f64; 2], regioes: &[RegiaoCortada]) -> f64 {
    let mut m = f64::INFINITY;
    for r in regioes {
        for laco in std::iter::once(&r.fora).chain(r.vazios.iter()) {
            let n = laco.len();
            for i in 0..n {
                let a = laco[i];
                let b = laco[(i + 1) % n];
                m = m.min(dist_ponto_seg(p, a, b));
            }
        }
    }
    m
}

/// Linhas da vista que estão sobre o contorno da seção (as duas pontas a até 1 mm dele). As linhas
/// visíveis além do corte ficam a mais de 2 mm, e a face exata fica a até a flecha da malha.
fn linhas_do_contorno(v: &VistaDaPeca) -> Vec<LinhaDaVista> {
    v.linhas
        .iter()
        .copied()
        .filter(|l| {
            dist_ao_contorno(l.a, &v.regioes) <= 1e-3 && dist_ao_contorno(l.b, &v.regioes) <= 1e-3
        })
        .collect()
}

/// Maior menos menor abscissa (no papel) entre os pontos dados.
fn largura(pontos: &[[f64; 2]]) -> f64 {
    let mx = pontos
        .iter()
        .map(|p| p[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let mn = pontos.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    mx - mn
}

/// Cilindro (Ø 2 m, altura 3 m) cortado pelo eixo: a medida de fora, nas cotas, sai 2,000 exato.
#[test]
fn cilindro_cortado_mede_o_diametro() {
    for graus in GIROS_CILINDRO {
        let (pc, refe, rot) = pc_girada("cilindro", graus);
        let olhar = [-1.0, 0.0, 0.0];
        let v = vista_com_corte(&pc, &refe, olhar, plano_pelo_eixo(&rot, 10.0, olhar, 0.0));
        let contorno = linhas_do_contorno(&v);
        let pontos: Vec<[f64; 2]> = contorno
            .iter()
            .filter(|l| l.alto == 1)
            .flat_map(|l| [l.a, l.b])
            .collect();
        assert!(!pontos.is_empty(), "giro {graus}: sem linha de contorno");
        let ext = largura(&pontos);
        assert!(
            (ext - 2.0).abs() <= 5e-6,
            "giro {graus}: diâmetro {ext:.9} m, esperado 2,000 (5 µm)"
        );
    }
}

/// Mesmo cilindro com o plano a 0,30 m do eixo: a corda é 2·√(1 − 0,09) = 1,907878 m.
#[test]
fn cilindro_cortado_fora_do_eixo() {
    for graus in GIROS_CILINDRO {
        let (pc, refe, rot) = pc_girada("cilindro", graus);
        let olhar = [-1.0, 0.0, 0.0];
        let v = vista_com_corte(&pc, &refe, olhar, plano_pelo_eixo(&rot, 10.0, olhar, 0.3));
        let pontos: Vec<[f64; 2]> = linhas_do_contorno(&v)
            .iter()
            .filter(|l| l.alto == 1)
            .flat_map(|l| [l.a, l.b])
            .collect();
        let ext = largura(&pontos);
        let esperado = 2.0 * (1.0_f64 - 0.09).sqrt();
        assert!(
            (ext - esperado).abs() <= 2e-5,
            "giro {graus}: corda {ext:.9} m, esperado {esperado:.9} (20 µm)"
        );
    }
}

/// Cone (base Ø 2 m em z = 0, topo Ø 1 m em z = 5) cortado pelo eixo e girado: as larguras nas cotas
/// são 2,000 na base e 1,000 no topo, com 5 µm.
#[test]
fn cone_cortado() {
    let (pc, refe, rot) = pc_girada("cilindro_cone", 37.437);
    let olhar = [-1.0, 0.0, 0.0];
    let v = vista_com_corte(&pc, &refe, olhar, plano_pelo_eixo(&rot, 40.0, olhar, 0.0));
    let pontos: Vec<[f64; 2]> = linhas_do_contorno(&v)
        .iter()
        .flat_map(|l| [l.a, l.b])
        .collect();
    let base: Vec<[f64; 2]> = pontos
        .iter()
        .copied()
        .filter(|p| p[1].abs() <= 1e-4)
        .collect();
    let topo: Vec<[f64; 2]> = pontos
        .iter()
        .copied()
        .filter(|p| (p[1] - 5.0).abs() <= 1e-4)
        .collect();
    assert!(
        !base.is_empty() && !topo.is_empty(),
        "sem pontos na base e no topo"
    );
    let (lb, lt) = (largura(&base), largura(&topo));
    assert!((lb - 2.0).abs() <= 5e-6, "base {lb:.9} m, esperado 2,000");
    assert!((lt - 1.0).abs() <= 5e-6, "topo {lt:.9} m, esperado 1,000");
}

/// Cumes verticais de `v` (eixo 1) em `z` perto de `alvo`, com o sentido de cada um.
fn cumes_verticais_em(cumes: &[CumeDaVista], alvo: f64) -> Vec<i8> {
    cumes
        .iter()
        .filter(|c| c.eixo == 1 && (c.ponto[1] - alvo).abs() <= 2e-5)
        .map(|c| c.sentido)
        .collect()
}

/// A galeria (abóbada de raio 1,5 m, centro em z = 3) vista ao longo do vão, com e sem corte no meio:
/// um cume vertical em z = 4,5 e sentido +1, nos dois giros.
#[test]
fn cume_da_galeria() {
    for graus in [0.0, 37.437] {
        let (pc, refe, rot) = pc_girada("galeria", graus);
        let olhar = aplica(&rot, [0.0, 1.0, 0.0]);
        let sem_corte = pc
            .vista(
                &refe,
                &PedidoDeVista {
                    olhar,
                    plano: None,
                    ocultas: true,
                },
            )
            .expect("vista sem corte");
        let com_corte = vista_com_corte(&pc, &refe, olhar, 4.0);
        for (nome, v) in [("sem corte", &sem_corte), ("com corte", &com_corte)] {
            let sentidos = cumes_verticais_em(&v.cumes, 4.5);
            assert_eq!(
                sentidos.len(),
                1,
                "giro {graus} {nome}: cumes verticais em z = 4,5: {sentidos:?}"
            );
            assert_eq!(
                sentidos.first().copied(),
                Some(1),
                "giro {graus} {nome}: sentido"
            );
        }
    }
}

/// Nariz (ponta redonda de raio 0,75 m) e nariz torto, em planta: a ponta é um cume horizontal, a
/// 6,75 m da face reta.
#[test]
fn cume_do_nariz() {
    for nome in ["nariz", "nariz_torto"] {
        let (pc, refe, _rot) = pc_girada(nome, 0.0);
        let v = pc
            .vista(
                &refe,
                &PedidoDeVista {
                    olhar: [0.0, 0.0, -1.0],
                    plano: None,
                    ocultas: true,
                },
            )
            .expect("planta");
        let xs: Vec<f64> = v.visiveis.iter().flat_map(|s| [s[0][0], s[1][0]]).collect();
        let x0 = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let x1 = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        // A linha visível vai pela corda da malha, e a ponta exata fica um pouco além dela: o cume é que
        // marca a ponta de verdade.
        assert!(x1 > x0 + 6.7, "{nome}: contorno de {} m", x1 - x0);
        // A face reta é plana e fica em `x0` (exata); a ponta, a 6,75 dela, é o cume horizontal.
        let na_ponta = v
            .cumes
            .iter()
            .any(|c| c.eixo == 0 && ((c.ponto[0] - x0) - 6.75).abs() <= 2e-5);
        assert!(
            na_ponta,
            "{nome}: sem cume horizontal a 6,75 da face: {:?}",
            v.cumes
        );
    }
}

/// Caixa e degraus (só retas): nenhuma vista, com ou sem corte, tem cume.
#[test]
fn reta_nao_tem_cume() {
    for nome in ["caixa", "degraus"] {
        let arq = comum::carregar(nome);
        let pc = PecaForma::nova(&malha_de(&arq)).expect("malha");
        let refe = pc.referencial();
        for d in arq.vistas.iter().filter(|v| !v.secao) {
            let plano = d.plano.map(|p| pc.plano_local(d.olhar, p).expect("plano"));
            let v = pc
                .vista(
                    &refe,
                    &PedidoDeVista {
                        olhar: d.olhar,
                        plano,
                        ocultas: true,
                    },
                )
                .expect("vista da reta");
            assert!(v.cumes.is_empty(), "{nome} {}: cumes {:?}", d.nome, v.cumes);
        }
    }
}

/// Cilindro girado, cortado pelo eixo: a área e as regiões são as da seção da malha. A altura do
/// cilindro é 3 m, e a área exata é 2 · 3 = 6 m². A seção da malha é inscrita e fica abaixo dela. A área é a soma com sinal dos laços que saem em `regioes`.
#[test]
fn desenho_nao_muda() {
    for graus in [11.3, 37.437] {
        desenho_do_cilindro_no_giro(graus);
    }
}

fn desenho_do_cilindro_no_giro(graus: f64) {
    let (pc, refe, rot) = pc_girada("cilindro", graus);
    let olhar = [-1.0, 0.0, 0.0];
    let v = vista_com_corte(&pc, &refe, olhar, plano_pelo_eixo(&rot, 10.0, olhar, 0.0));
    let area = v.area_m2.expect("corte tem área");
    // A seção da malha é um polígono inscrito: sai menor que a área exata, não maior.
    assert!(
        area < 6.0 - 1e-3,
        "área {area} não é a da seção inscrita (menor que 2 · 3 m² em 1 mm²)"
    );
    let contorno = linhas_do_contorno(&v);
    let pontos: Vec<[f64; 2]> = contorno
        .iter()
        .filter(|l| l.alto == 1)
        .flat_map(|l| [l.a, l.b])
        .collect();
    let ext = largura(&pontos);
    assert!(
        (ext - 2.0).abs() <= 5e-6,
        "linhas do contorno com {ext:.9} m, esperado 2,000 (5 µm)"
    );
    let mut soma = 0.0;
    for r in &v.regioes {
        soma += laco_area(&r.fora);
        for z in &r.vazios {
            soma += laco_area(z);
        }
    }
    assert!(
        (soma - area).abs() <= 1e-9,
        "área das regiões {soma} contra {area}"
    );
}

/// Abscissas (menor e maior) de um segmento horizontal, para comparar posições.
fn abscissas(s: &[[f64; 2]; 2]) -> [f64; 2] {
    [s[0][0].min(s[1][0]), s[0][0].max(s[1][0])]
}

/// Área com sinal de um laço (fórmula dos cadarços), em m².
fn laco_area(l: &[[f64; 2]]) -> f64 {
    let n = l.len();
    let mut s = 0.0;
    for i in 0..n {
        let a = l[(i + n - 1) % n];
        let b = l[i];
        s += a[0] * b[1] - b[0] * a[1];
    }
    s / 2.0
}

/// Laje com viga, planta e planta de teto: a direita e a cima são as da planta, e a viga (duas linhas
/// ocultas na planta, a 3,80 e 4,00 m da borda de baixo) aparece visível no teto nas mesmas posições.
#[test]
fn teto_nao_espelha() {
    let arq = comum::carregar("laje_viga");
    let pc = PecaForma::nova(&malha_de(&arq)).expect("malha");
    let refe = pc.referencial();
    let planta = pc
        .vista(
            &refe,
            &PedidoDeVista {
                olhar: [0.0, 0.0, -1.0],
                plano: None,
                ocultas: true,
            },
        )
        .expect("planta");
    let teto = pc.planta_de_teto(&refe, true).expect("planta de teto");
    for k in 0..3 {
        assert!(
            (teto.direita[k] - planta.direita[k]).abs() <= 1e-12,
            "direita difere em {k}"
        );
        assert!(
            (teto.cima[k] - planta.cima[k]).abs() <= 1e-12,
            "cima difere em {k}"
        );
    }
    let fundo = planta
        .visiveis
        .iter()
        .flat_map(|s| [s[0][1], s[1][1]])
        .fold(f64::INFINITY, f64::min);
    for alvo in [fundo + 3.80, fundo + 4.00] {
        // Mesma linha (mesmo y, mesmas abscissas) na planta oculta e no teto visível.
        let na_planta = planta
            .ocultas
            .iter()
            .find(|s| (s[0][1] - alvo).abs() <= 5e-6 && (s[1][1] - alvo).abs() <= 5e-6)
            .map(abscissas);
        let no_teto = teto
            .visiveis
            .iter()
            .find(|s| (s[0][1] - alvo).abs() <= 5e-6 && (s[1][1] - alvo).abs() <= 5e-6)
            .map(abscissas);
        let (Some(pl), Some(te)) = (na_planta, no_teto) else {
            panic!("a viga em {alvo}: oculta na planta {na_planta:?}, visível no teto {no_teto:?}");
        };
        assert!(
            (pl[0] - te[0]).abs() <= 5e-6 && (pl[1] - te[1]).abs() <= 5e-6,
            "a viga em {alvo}: planta {pl:?}, teto {te:?}"
        );
    }
}

/// No teto, cada linha comprida da viga tem o lado alto do lado da viga, isto é, do lado em que está
/// a outra linha comprida.
#[test]
fn teto_lado_alto() {
    let arq = comum::carregar("laje_viga");
    let pc = PecaForma::nova(&malha_de(&arq)).expect("malha");
    let refe = pc.referencial();
    let teto = pc.planta_de_teto(&refe, true).expect("planta de teto");
    // As duas linhas da viga são as horizontais a 3,80 e 4,00 da borda de baixo, compridas (a laje
    // também tem linhas compridas, nas bordas, que não entram).
    let fundo = teto
        .visiveis
        .iter()
        .flat_map(|s| [s[0][1], s[1][1]])
        .fold(f64::INFINITY, f64::min);
    let compridas: Vec<&LinhaDaVista> = teto
        .linhas
        .iter()
        .filter(|l| {
            let no_alvo = [fundo + 3.80, fundo + 4.00]
                .iter()
                .any(|y| (l.a[1] - y).abs() <= 5e-6 && (l.b[1] - y).abs() <= 5e-6);
            no_alvo && (l.b[0] - l.a[0]).hypot(l.b[1] - l.a[1]) > 1.0
        })
        .collect();
    assert_eq!(compridas.len(), 2, "duas linhas da viga no teto");
    for (i, l) in compridas.iter().enumerate() {
        let outra = compridas.get(1 - i).copied().expect("a outra linha");
        let meio = [
            (outra.a[0] + outra.b[0]) / 2.0,
            (outra.a[1] + outra.b[1]) / 2.0,
        ];
        let e = [l.b[0] - l.a[0], l.b[1] - l.a[1]];
        let lado = e[0] * (meio[1] - l.a[1]) - e[1] * (meio[0] - l.a[0]);
        let esperado: i8 = if lado > 0.0 { 1 } else { -1 };
        assert_eq!(l.alto, esperado, "lado alto da linha {i} do teto");
    }
}

/// Abertura da tomada (receita da correção 4a, conflito A): com olhar (0, 1, 0) e plano y, entre
/// todas as linhas com lado alto, de comprimento acima de 0,3 m e verticais, pegam-se os x distintos;
/// a abertura é a diferença dos dois do meio. Cortes de 3,05 a 3,30 com as faces como são; corte de
/// 3,415 com as faces que não são plano trocadas por sem leitor (|Δx| < 1 mm).
fn abertura_da_tomada(pc: &PecaForma, refe: &Referencial, y: f64, tol_x: f64) -> Vec<f64> {
    let olhar = [0.0, 1.0, 0.0];
    let plano = pc.plano_local(olhar, y).expect("plano válido");
    let v = pc
        .vista(
            refe,
            &PedidoDeVista {
                olhar,
                plano: Some(plano),
                ocultas: true,
            },
        )
        .expect("vista do corte");
    let mut xs: Vec<f64> = v
        .linhas
        .iter()
        .filter(|l| l.alto != 0 && (l.a[0] - l.b[0]).abs() < tol_x && (l.a[1] - l.b[1]).abs() > 0.3)
        .map(|l| (l.a[0] * 1e5).round() / 1e5)
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    xs
}

/// Tomada com as faces que não são plano trocadas por sem leitor.
fn tomada_sem_leitor() -> PecaForma {
    let arq = comum::carregar("tomada");
    let mut m = malha_de(&arq);
    for s in &mut m.superficies {
        if !matches!(s, SuperficieFace::Plano { .. }) {
            *s = SuperficieFace::SemLeitor;
        }
    }
    PecaForma::nova(&m).expect("malha sem leitor")
}

/// Tomada: a abertura dos cortes (receita da correção 4a) é 3,9875; 3,9750; 3,94422; 3,92500 a 20 µm,
/// e no corte de 3,415 sem leitor é 3,89624 a 1 mm.
#[test]
fn tomada_abertura_no_corte() {
    let arq = comum::carregar("tomada");
    let pc = PecaForma::nova(&malha_de(&arq)).expect("malha");
    let refe = pc.referencial();
    for (y, esperado) in [
        (3.05, 3.9875),
        (3.10, 3.975),
        (3.2231, 3.94422),
        (3.30, 3.925),
    ] {
        let xs = abertura_da_tomada(&pc, &refe, y, 1e-4);
        assert_eq!(xs.len(), 4, "corte y = {y}: xs {xs:?}");
        let ab = xs[2] - xs[1];
        assert!(
            (ab - esperado).abs() <= 2e-5,
            "corte y = {y}: abertura {ab:.6} m, esperado {esperado} (20 µm), xs {xs:?}"
        );
    }
    let sem = tomada_sem_leitor();
    let refe_sem = sem.referencial();
    let xs = abertura_da_tomada(&sem, &refe_sem, 3.415, 1e-3);
    assert_eq!(xs.len(), 4, "sem leitor y = 3,415: xs {xs:?}");
    let ab = xs[2] - xs[1];
    assert!(
        (ab - 3.8963).abs() <= 1e-3,
        "sem leitor y = 3,415: abertura {ab:.6} m, esperado 3,8963 (1 mm)"
    );
}

/// Distância de `p` ao segmento `a-b`.
fn dist_ponto_seg_b(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    dist_ponto_seg(p, a, b)
}

/// Mesma cobertura (I3, ocultas): cada extremo de um lado cai sobre algum segmento do outro, a `tol`,
/// nos dois sentidos, e o comprimento total é o mesmo.
fn cobre(a: &[[[f64; 2]; 2]], b: &[[[f64; 2]; 2]], tol: f64) -> bool {
    let sobre = |xs: &[[[f64; 2]; 2]], ys: &[[[f64; 2]; 2]]| {
        xs.iter().all(|s| {
            [s[0], s[1]]
                .iter()
                .all(|p| ys.iter().any(|t| dist_ponto_seg_b(*p, t[0], t[1]) <= tol))
        })
    };
    let comp = |xs: &[[[f64; 2]; 2]]| -> f64 {
        xs.iter()
            .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
            .sum()
    };
    sobre(a, b) && sobre(b, a) && (comp(a) - comp(b)).abs() <= 1e-5
}

/// Ponta menor primeiro (x, depois y, com 1 µm de folga no x); o lado alto troca de sinal se a
/// ordem inverte (conflito B da correção 4a).
fn norma_linha(a: [f64; 2], b: [f64; 2], alto: i8) -> ([f64; 2], [f64; 2], i8) {
    let troca = if (a[0] - b[0]).abs() > 1e-6 {
        a[0] > b[0]
    } else {
        a[1] > b[1]
    };
    if troca { (b, a, -alto) } else { (a, b, alto) }
}

/// Casamento um a um de segmentos (nos dois sentidos) a `tol`: mesmo número, cada um de `a` acha um
/// de `b` ainda livre.
fn segs_batem(a: &[[[f64; 2]; 2]], b: &[[[f64; 2]; 2]], tol: f64) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let perto = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).abs() <= tol && (p[1] - q[1]).abs() <= tol;
    let mut livre = vec![true; b.len()];
    for s in a {
        let achado = b.iter().enumerate().position(|(k, t)| {
            livre[k]
                && ((perto(s[0], t[0]) && perto(s[1], t[1]))
                    || (perto(s[0], t[1]) && perto(s[1], t[0])))
        });
        match achado {
            Some(k) => livre[k] = false,
            None => return false,
        }
    }
    true
}

/// Teto (I3): a planta de teto da peça é a vista para −Z da peça espelhada em z, com a mesma
/// posição, nas visíveis, nas ocultas (cobertura), nas linhas, nos cumes e nas cadeias, a 2 µm. Vale para `furo_obliquo_cruz`, `nariz_torto` e `laje_viga`. Com `ocultas = false`, não há
/// linhas ocultas no teto.
#[test]
fn teto_e_a_vista_da_peca_espelhada() {
    for nome in ["furo_obliquo_cruz", "nariz_torto", "laje_viga"] {
        let arq = comum::carregar(nome);
        let pc = PecaForma::nova(&malha_de(&arq)).expect("malha");
        let refe = pc.referencial();
        let teto = pc.planta_de_teto(&refe, true).expect("planta de teto");
        let espelho = PecaForma::nova(&ajuda::reflete_z(&malha_de(&arq))).expect("espelhada");
        let vista_espelho = espelho
            .vista(
                &espelho.referencial(),
                &PedidoDeVista {
                    olhar: [0.0, 0.0, -1.0],
                    plano: None,
                    ocultas: true,
                },
            )
            .expect("vista espelhada");
        assert!(
            segs_batem(&teto.visiveis, &vista_espelho.visiveis, 2e-6),
            "{nome}: visíveis do teto diferem da peça espelhada"
        );
        // As ocultas são comparadas por cobertura: onde a linha se parte depende da ordem dos
        // triângulos, e a espelhada tem a ordem invertida. Cada extremo cai sobre a outra e o
        // comprimento total bate.
        assert!(
            cobre(&teto.ocultas, &vista_espelho.ocultas, 2e-6),
            "{nome}: ocultas (cobertura) diferem"
        );
        let linhas_do_teto: Vec<[[f64; 2]; 2]> = teto.linhas.iter().map(|l| [l.a, l.b]).collect();
        let linhas_espelho: Vec<[[f64; 2]; 2]> =
            vista_espelho.linhas.iter().map(|l| [l.a, l.b]).collect();
        assert!(
            segs_batem(&linhas_do_teto, &linhas_espelho, 2e-6),
            "{nome}: linhas diferem"
        );
        // Lado alto (conflito B): cada linha sai com a menor ponta primeiro (x, depois y; 1 µm de folga
        // no x), com o sinal de `alto` trocado se a ordem inverteu. Assim a mesma linha dá o mesmo lado.
        for l in &teto.linhas {
            let (a, b, al) = norma_linha(l.a, l.b, l.alto);
            let achou = vista_espelho.linhas.iter().find_map(|m| {
                let (c, d, bl) = norma_linha(m.a, m.b, m.alto);
                let perto = |p: [f64; 2], q: [f64; 2]| {
                    (p[0] - q[0]).abs() <= 2e-6 && (p[1] - q[1]).abs() <= 2e-6
                };
                (perto(a, c) && perto(b, d)).then_some(bl)
            });
            assert_eq!(achou, Some(al), "{nome}: lado alto da linha {a:?}-{b:?}");
        }
        assert_eq!(
            teto.cumes.len(),
            vista_espelho.cumes.len(),
            "{nome}: número de cumes"
        );
        for c in &teto.cumes {
            let achou = vista_espelho.cumes.iter().any(|d| {
                d.eixo == c.eixo
                    && d.sentido == c.sentido
                    && (d.ponto[0] - c.ponto[0]).abs() <= 2e-6
                    && (d.ponto[1] - c.ponto[1]).abs() <= 2e-6
            });
            assert!(achou, "{nome}: cume {:?} sem par no espelho", c.ponto);
        }
        assert_eq!(
            teto.cadeias_ocultas.len(),
            vista_espelho.cadeias_ocultas.len(),
            "{nome}: número de cadeias"
        );
        // Cadeias pela cobertura (como as ocultas): a ordem e a subdivisão dependem dos triângulos.
        let segs_de = |cs: &[Vec<[f64; 2]>]| -> Vec<[[f64; 2]; 2]> {
            cs.iter()
                .flat_map(|c| c.windows(2).map(|w| [w[0], w[1]]).collect::<Vec<_>>())
                .collect()
        };
        assert!(
            cobre(
                &segs_de(&teto.cadeias_ocultas),
                &segs_de(&vista_espelho.cadeias_ocultas),
                2e-6
            ),
            "{nome}: cadeias ocultas diferem da peça espelhada"
        );
        let sem_ocultas = pc
            .planta_de_teto(&refe, false)
            .expect("planta de teto sem ocultas");
        assert!(
            sem_ocultas.ocultas.is_empty(),
            "{nome}: ocultas = false ainda traz {} linhas ocultas",
            sem_ocultas.ocultas.len()
        );
        assert!(
            segs_batem(&sem_ocultas.visiveis, &teto.visiveis, 2e-6),
            "{nome}: visíveis mudam com ocultas = false"
        );
    }
}

/// A flecha da vista é a da peça (I6): `flecha_m` do desenho é `flecha_maxima_m` da peça.
#[test]
fn flecha_da_vista_e_a_da_peca() {
    for nome in ["cilindro", "galeria", "nariz"] {
        let arq = comum::carregar(nome);
        let pc = PecaForma::nova(&malha_de(&arq)).expect("malha");
        let refe = pc.referencial();
        let v = pc
            .vista(
                &refe,
                &PedidoDeVista {
                    olhar: [0.0, 0.0, -1.0],
                    plano: None,
                    ocultas: true,
                },
            )
            .expect("planta");
        assert_eq!(v.flecha_m, pc.flecha_maxima_m(), "{nome}: flecha da vista");
    }
}

/// Volta à malha (correção 5, I2a): `furo_obliquo_cruz` (malha do dourado de vista), olhar (0, 0, 1),
/// plano 2,08068. O nó da seção que sai da malha tem de cair em (−2,238922; 2) (a 2 µm), e nenhuma
/// ponta de `linhas` pode cair em (−2,315253; 2) (a 1 mm): é onde ele cairia sem a volta.
#[test]
fn volta_a_malha_leva_o_no_para_a_superficie_exata() {
    let arq = comum::carregar("furo_obliquo_cruz");
    let pc = PecaForma::nova(&malha_de(&arq)).expect("malha do furo oblíquo");
    let refe = pc.referencial();
    let v = vista_com_corte(&pc, &refe, [0.0, 0.0, 1.0], 2.08068);
    let pontas: Vec<[f64; 2]> = v.linhas.iter().flat_map(|l| [l.a, l.b]).collect();
    let dist = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
    assert!(
        pontas.iter().any(|p| dist(*p, [-2.238922, 2.0]) < 2e-6),
        "nenhuma ponta a 2 µm de (−2,238922; 2): {pontas:?}"
    );
    assert!(
        pontas.iter().all(|p| dist(*p, [-2.315253, 2.0]) >= 1e-3),
        "uma ponta ficou no lugar sem a volta (−2,315253; 2)"
    );
}

//! Regras da folha da prancha de fôrma (`aco_lista::forma_folha`, Parte 2C2 A): a tabela do contrato.
//!
//! Os valores esperados vêm da tabela do contrato ou de conta escrita no próprio teste, nunca da
//! saída do programa. Peças de teste: tomada e âncora (`tests/dados/forma_vista/`) e duas peças feitas
//! à mão (malha de texto): um L de 5 × 3 m e um pilar de 0,40 × 0,40 m. T1 e T2 (os traços) estão nos
//! testes internos de `forma_folha/traco.rs`.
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

use std::time::Instant;

use aco_lista::folha::FormatoFolha;
use aco_lista::forma_cotas::{locacao, sugerir_cortes};
use aco_lista::forma_folha::{
    AncoraForma, CortePedido, DadosDaFolha, Desenho, Elemento, ErroFormaFolha, FolhaDeForma,
    NotasDaFolha, PedidoDeVistas, Pena, VistaPedida, calcular_vistas, montar,
};
use aco_lista::forma_vista::{PecaForma, PedidoDeVista, Referencial, VistaDaPeca};

/// Ponto em mm.
type P2 = [f64; 2];

/// Tolerância das contas de comprimento e de posição, em mm (ou m, onde o texto diz).
const TOL: f64 = 1e-6;

/// Largura média de um caractere, em alturas (D8, C): 0,65 · altura.
const LARGURA_CARACTERE: f64 = 0.65;

// --- peças -----------------------------------------------------------------------------------

/// Prisma de base poligonal anti-horária (vista de cima), base em `z0` e topo `h` acima. A base é
/// fan-triangulada a partir do vértice 0 (vale para o L e o quadrado). As faces saem com a orientação
/// certa por construção (normal para fora), sem comparação com o centro da malha.
fn prisma(base: &[P2], z0: f64, h: f64) -> String {
    let n = base.len();
    let mut s = String::new();
    for p in base {
        s += &format!("V {} {} {}\n", p[0], p[1], z0);
    }
    for p in base {
        s += &format!("V {} {} {}\n", p[0], p[1], z0 + h);
    }
    // face 0: base de baixo (normal −Z): triângulos invertidos em relação ao sentido anti-horário
    for k in 1..n - 1 {
        s += &format!("T 0 {} {} 0\n", k + 1, k);
    }
    // face 1: topo (normal +Z)
    for k in 1..n - 1 {
        s += &format!("T {} {} {} 1\n", n, n + k, n + k + 1);
    }
    // faces laterais: aresta i → j, normal para fora (d × Z, com d = j − i)
    for i in 0..n {
        let j = (i + 1) % n;
        let f = 2 + i;
        s += &format!("T {} {} {} {}\n", i, j, n + j, f);
        s += &format!("T {} {} {} {}\n", i, n + j, n + i, f);
    }
    // planos (S): uma linha por face, na ordem das faces
    s += &format!("S plano {} {} {} 0 0 -1\n", base[0][0], base[0][1], z0);
    s += &format!("S plano {} {} {} 0 0 1\n", base[0][0], base[0][1], z0 + h);
    for i in 0..n {
        let j = (i + 1) % n;
        let d = [base[j][0] - base[i][0], base[j][1] - base[i][1]];
        let m = (d[0] * d[0] + d[1] * d[1]).sqrt();
        s += &format!(
            "S plano {} {} {} {} {} 0\n",
            base[i][0],
            base[i][1],
            z0,
            d[1] / m,
            -d[0] / m
        );
    }
    s
}

/// Peça de uma malha de texto, como o auxiliar de 2A a lê.
fn peca_de_texto(t: &str) -> PecaForma {
    let arq = forma_vista_comum::ler(t).expect("malha de texto");
    PecaForma::nova(&ajuda::malha_de(&arq)).expect("peça de texto aceita")
}

/// Peça do arquivo dourado da 2A (`tests/dados/forma_vista/<nome>.txt`).
fn peca_dourada(nome: &str) -> PecaForma {
    let arq = forma_vista_comum::carregar(nome);
    PecaForma::nova(&ajuda::malha_de(&arq)).expect("peça do dourado aceita")
}

/// Peça em L de 5 × 3 m (contorno: 5 + 1 + 3 + 2 + 2 + 3 = 16 m) e 0,30 m de altura.
fn peca_em_l() -> PecaForma {
    let base: [P2; 6] = [
        [0.0, 0.0],
        [5.0, 0.0],
        [5.0, 1.0],
        [2.0, 1.0],
        [2.0, 3.0],
        [0.0, 3.0],
    ];
    peca_de_texto(&prisma(&base, 0.0, 0.3))
}

/// Pilar de 0,40 × 0,40 m e 3 m de altura, girado `graus` em torno de Z e deslocado por `o`.
fn pilar(graus: f64, o: [f64; 3]) -> PecaForma {
    let base: [P2; 4] = [[0.0, 0.0], [0.4, 0.0], [0.4, 0.4], [0.0, 0.4]];
    let arq = forma_vista_comum::ler(&prisma(&base, 0.0, 3.0)).expect("malha do pilar");
    let m = ajuda::gira_malha(&ajuda::malha_de(&arq), graus, o);
    PecaForma::nova(&m).expect("pilar aceito")
}

/// Pedido com só a planta.
fn so_planta() -> PedidoDeVistas {
    PedidoDeVistas {
        planta: true,
        teto: false,
        frontal: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        lateral: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        cortes: Vec::new(),
        ocultas: true,
    }
}

/// Pedido com planta, frontal e lateral (e os cortes dados).
fn tres_vistas(cortes: Vec<CortePedido>) -> PedidoDeVistas {
    PedidoDeVistas {
        planta: true,
        teto: false,
        frontal: VistaPedida {
            mostrar: true,
            inverter: false,
            nome: None,
        },
        lateral: VistaPedida {
            mostrar: true,
            inverter: false,
            nome: None,
        },
        cortes,
        ocultas: true,
    }
}

/// Cortes sugeridos pela 2B (os `n` primeiros), com as letras `A`, `B`, ...
fn cortes_sugeridos(pc: &PecaForma, r: &Referencial, n: usize) -> Vec<CortePedido> {
    let letras = ["A", "B", "C"];
    sugerir_cortes(pc, r)
        .iter()
        .take(n)
        .enumerate()
        .map(|(i, s)| CortePedido {
            letra: letras[i].to_string(),
            olhar: s.olhar,
            plano: s.plano,
        })
        .collect()
}

/// Dados da folha com fck, notas e a locação (se `coordenadas`).
fn dados(pc: &PecaForma, coordenadas: bool) -> DadosDaFolha {
    DadosDaFolha {
        volume_m3: pc.volume_m3(),
        forma_m2: 10.0,
        fck_mpa: Some(30.0),
        notas: NotasDaFolha {
            referencia_de_nivel: "nível da laje, topo".into(),
            agressividade: "CAA II".into(),
            agua_cimento: "0,55".into(),
            modulo: "NBR 6118".into(),
            tolerancias: "NBR 14931".into(),
            livre: "Nota livre um\n\nNota livre dois".into(),
        },
        coordenadas,
    }
}

// --- geometria auxiliar ------------------------------------------------------------------------

/// Pontos de uma linha, com o fechamento quando `fechada`.
fn segmentos(pontos: &[P2], fechada: bool) -> Vec<(P2, P2)> {
    let mut v: Vec<(P2, P2)> = pontos.windows(2).map(|w| (w[0], w[1])).collect();
    if fechada && pontos.len() > 2 {
        v.push((pontos[pontos.len() - 1], pontos[0]));
    }
    v
}

fn dist(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Área de um polígono (fórmula de Gauss), em mm².
fn area_poligono(p: &[P2]) -> f64 {
    let n = p.len();
    if n < 3 {
        return 0.0;
    }
    let mut s = 0.0;
    for i in 0..n {
        let j = (i + 1) % n;
        s += p[i][0] * p[j][1] - p[j][0] * p[i][1];
    }
    s.abs() / 2.0
}

/// Caixa do texto no mesmo critério de `desenho.rs` (D8 e C): largura = 0,65 · altura · caracteres.
fn caixa_do_texto(
    ponto: P2,
    altura: f64,
    vertical: bool,
    ancora: AncoraForma,
    valor: &str,
) -> [f64; 4] {
    let w = LARGURA_CARACTERE * altura * valor.chars().count() as f64;
    let [px, py] = ponto;
    if vertical {
        let (x0, x1) = match ancora {
            AncoraForma::MeioCentro => (px - altura / 2.0, px + altura / 2.0),
            _ => (px - altura, px),
        };
        let (y0, y1) = match ancora {
            AncoraForma::BaseEsquerda => (py, py + w),
            _ => (py - w / 2.0, py + w / 2.0),
        };
        [x0, y0, x1, y1]
    } else {
        let (x0, x1) = match ancora {
            AncoraForma::BaseEsquerda => (px, px + w),
            _ => (px - w / 2.0, px + w / 2.0),
        };
        let (y0, y1) = match ancora {
            AncoraForma::MeioCentro => (py - altura / 2.0, py + altura / 2.0),
            _ => (py, py + altura),
        };
        [x0, y0, x1, y1]
    }
}

/// Segmento toca (ou entra em) caixa: método dos eixos (Liang-Barsky).
fn seg_toca_caixa(a: P2, b: P2, c: [f64; 4]) -> bool {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let d = [b[0] - a[0], b[1] - a[1]];
    let p = [-d[0], d[0], -d[1], d[1]];
    let q = [a[0] - c[0], c[2] - a[0], a[1] - c[1], c[3] - a[1]];
    for (pi, qi) in p.iter().zip(q.iter()) {
        if *pi == 0.0 {
            if *qi < 0.0 {
                return false;
            }
        } else {
            let r = qi / pi;
            if *pi < 0.0 {
                if r > t1 {
                    return false;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return false;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    t0 <= t1
}

fn caixas_se_cruzam(a: [f64; 4], b: [f64; 4]) -> bool {
    // área comum com interior não vazio
    let ex = a[2].min(b[2]) - a[0].max(b[0]);
    let ey = a[3].min(b[3]) - a[1].max(b[1]);
    ex > TOL && ey > TOL
}

/// Caixa do desenho no papel: canto inferior esquerdo em `canto_mm`, com as dimensões de `caixa_mm`.
fn caixa_no_papel(d: &Desenho) -> [f64; 4] {
    let [x0, y0, x1, y1] = d.caixa_mm;
    let [cx, cy] = d.canto_mm;
    [cx, cy, cx + (x1 - x0), cy + (y1 - y0)]
}

/// Textos de um elemento: a caixa de cada um.
fn textos(elementos: &[Elemento]) -> Vec<([f64; 4], String)> {
    elementos
        .iter()
        .filter_map(|e| match e {
            Elemento::Texto {
                ponto,
                altura,
                vertical,
                ancora,
                valor,
                ..
            } => Some((
                caixa_do_texto(*ponto, *altura, *vertical, *ancora, valor),
                valor.clone(),
            )),
            _ => None,
        })
        .collect()
}

/// Segmentos de linhas e de cheios (as arestas que as letras não podem tocar).
fn segmentos_de(elementos: &[Elemento]) -> Vec<(P2, P2)> {
    let mut v = Vec::new();
    for e in elementos {
        match e {
            Elemento::Linha {
                pontos, fechada, ..
            } => v.extend(segmentos(pontos, *fechada)),
            Elemento::Cheio { pontos, .. } => v.extend(segmentos(pontos, true)),
            _ => {}
        }
    }
    v
}

fn perto(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn monta(
    pc: &PecaForma,
    r: &Referencial,
    pedido: &PedidoDeVistas,
    d: &DadosDaFolha,
    formato: Option<FormatoFolha>,
    escala: Option<f64>,
) -> FolhaDeForma {
    let mut passo = |_: usize, _: usize| {};
    let v = calcular_vistas(pc, r, pedido, &mut passo).expect("vistas calculadas");
    montar(pc, r, &v, d, formato, escala).expect("folha montada")
}

fn desenho<'a>(f: &'a FolhaDeForma, id: &str) -> &'a Desenho {
    f.desenhos
        .iter()
        .find(|d| d.id == id)
        .unwrap_or_else(|| panic!("desenho {id} ausente"))
}

/// Vista de 2A (para as áreas de corte), com as linhas ocultas.
fn vista(pc: &PecaForma, r: &Referencial, olhar: [f64; 3], plano: f64) -> VistaDaPeca {
    pc.vista(
        r,
        &PedidoDeVista {
            olhar,
            plano: Some(plano),
            ocultas: true,
        },
    )
    .expect("vista da peça")
}

// --- tabela ----------------------------------------------------------------------------------

/// Peça em L, só planta, 1:50: desenho 100 × 60 mm; as linhas visíveis somam 320 mm (16 m a 1:50).
#[test]
fn peca_em_l_so_planta_1_50() {
    let pc = peca_em_l();
    let r = pc.referencial();
    let f = monta(
        &pc,
        &r,
        &so_planta(),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let d = desenho(&f, "planta");

    let mut soma = 0.0;
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for e in &d.elementos {
        if let Elemento::Linha {
            pena: Pena::Visivel,
            pontos,
            fechada,
        } = e
        {
            for (a, b) in segmentos(pontos, *fechada) {
                soma += dist(a, b);
            }
            for p in pontos {
                x0 = x0.min(p[0]);
                y0 = y0.min(p[1]);
                x1 = x1.max(p[0]);
                y1 = y1.max(p[1]);
            }
        }
    }
    // conta: perímetro do L = 5 + 1 + 3 + 2 + 2 + 3 = 16 m; a 1:50 são 320 mm
    assert!(perto(soma, 320.0, TOL), "soma das visíveis: {soma}");
    // conta: bbox 5 m × 3 m a 1:50 = 100 × 60 mm
    assert!(perto(x1 - x0, 100.0, TOL), "largura visível: {}", x1 - x0);
    assert!(perto(y1 - y0, 60.0, TOL), "altura visível: {}", y1 - y0);
}

/// Cotas do L: cada `Cota` tem |b − a| · 50/1000 igual à medida real (o texto está em cm); as
/// parciais horizontais têm `linha` −9.
#[test]
fn cotas_da_peca_em_l() {
    let pc = peca_em_l();
    let r = pc.referencial();
    let f = monta(
        &pc,
        &r,
        &so_planta(),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let d = desenho(&f, "planta");
    let mut cotas = 0;
    for e in &d.elementos {
        if let Elemento::Cota {
            eixo,
            a,
            b,
            linha,
            texto,
            ..
        } = e
        {
            cotas += 1;
            // texto em centímetros: 500 é 5 m (conta: 5 m = 500 cm)
            // total entre parênteses, como "(500)": tira os parênteses
            let limpo = texto.trim().trim_start_matches('(').trim_end_matches(')');
            let cm: f64 = limpo.replace(',', ".").parse().expect("cota numérica");
            let real_m = cm / 100.0;
            let medida = if *eixo == 0 {
                (b[0] - a[0]).abs()
            } else {
                (b[1] - a[1]).abs()
            };
            assert!(
                perto(medida * 50.0 / 1000.0, real_m, TOL),
                "cota {texto}: {medida} mm de papel a 1:50 contra {real_m} m"
            );
            if *eixo == 0 && real_m < 5.0 - TOL {
                assert!(
                    perto(*linha, -9.0, TOL),
                    "parcial {texto} com linha {linha}"
                );
            }
        }
    }
    // o L tem pelo menos as duas totais e duas parciais em cada eixo
    assert!(cotas >= 4, "cotas no L: {cotas}");
}

/// Pilar de 0,40 × 0,40 m girado 30°: o norte da planta é unitário e, contra a conta à parte (o norte
/// do mundo projetado nos eixos `direita` e `cima` da planta de 2A), tem o mesmo sentido.
/// A locação E/N é os cantos da malha: `origem + e0·p0 + e1·p1`, com os cantos `R·p + o`.
#[test]
fn pilar_janela_de_cada_desenho_contem_o_titulo_com_0_90_por_letra() {
    // Correção 2, item 2: título de desenho com 0,90 da altura por letra (fonte medida nos PDF). A caixa do
    // desenho, que vira a janela, tem de conter o título inteiro, centrado na ancoragem da base.
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let pedido = tres_vistas(cortes_com_letras(&pc, &r, 3));
    let f = monta(&pc, &r, &pedido, &dados(&pc, true), None, None);
    assert!(!f.desenhos.is_empty(), "sem desenhos");
    for d in &f.desenhos {
        let (ponto, altura) = d
            .elementos
            .iter()
            .find_map(|e| match e {
                Elemento::Texto {
                    ponto,
                    altura,
                    valor,
                    ..
                } if *valor == d.titulo => Some((*ponto, *altura)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("sem texto do título de {}", d.id));
        let meia = d.titulo.chars().count() as f64 * 0.90 * altura / 2.0;
        let [x0, _, x1, _] = d.caixa_mm;
        assert!(
            x0 <= ponto[0] - meia + 1e-9 && x1 >= ponto[0] + meia - 1e-9,
            "{}: título «{}» ({:.2} mm de meia largura) fora da caixa [{x0:.2}, {x1:.2}]",
            d.id,
            d.titulo,
            meia
        );
    }
}

#[test]
fn pilar_girado_norte_e_locacao() {
    let o = [0.0, 0.0, 0.0];
    let graus = 30.0_f64;
    let pc = pilar(graus, o);
    let r = pc.referencial();
    let pl = pc.vista(
        &r,
        &PedidoDeVista {
            olhar: [0.0, 0.0, -1.0],
            plano: None,
            ocultas: true,
        },
    );
    let pl = pl.expect("planta do pilar");
    // conta: norte do mundo (0, 1, 0) projetado nos eixos da planta
    let norte_conta = [pl.direita[1], pl.cima[1]];
    let n = (norte_conta[0] * norte_conta[0] + norte_conta[1] * norte_conta[1]).sqrt();
    let esperado = [norte_conta[0] / n, norte_conta[1] / n];

    let f = monta(
        &pc,
        &r,
        &so_planta(),
        &dados(&pc, true),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let d = desenho(&f, "planta");
    // a haste do norte: a linha de 12 mm pena Marca (conta: haste de 12 mm, D12)
    let haste = d
        .elementos
        .iter()
        .find_map(|e| match e {
            Elemento::Linha {
                pena: Pena::Marca,
                pontos,
                fechada: false,
            } if pontos.len() == 2 && perto(dist(pontos[0], pontos[1]), 12.0, 1e-3) => {
                Some((pontos[0], pontos[1]))
            }
            _ => None,
        })
        .expect("haste do norte de 12 mm");
    let v = [haste.1[0] - haste.0[0], haste.1[1] - haste.0[1]];
    let m = (v[0] * v[0] + v[1] * v[1]).sqrt();
    let dir = [v[0] / m, v[1] / m];
    let cos = dir[0] * esperado[0] + dir[1] * esperado[1];
    assert!(
        perto(cos.abs(), 1.0, 1e-6),
        "norte: cosseno {cos} contra a conta à parte (dir {dir:?}, esperado {esperado:?})"
    );

    // locação: os quatro cantos da malha no mundo, por R·p + o, e por origem + e0·p0 + e1·p1
    let pts = locacao(&pc, &r);
    let cantos: [P2; 4] = [[0.0, 0.0], [0.4, 0.0], [0.4, 0.4], [0.0, 0.4]];
    let g = graus.to_radians();
    let mundo: Vec<P2> = cantos
        .iter()
        .map(|p| {
            [
                g.cos() * p[0] - g.sin() * p[1] + o[0],
                g.sin() * p[0] + g.cos() * p[1] + o[1],
            ]
        })
        .collect();
    let origem = pc.origem();
    assert!(!pts.is_empty(), "locação sem pontos");
    for lp in &pts {
        // conta: E = origem_x + ponto_x, N = origem_y + ponto_y (o ponto é o vértice, em eixos do mundo)
        let (e, n) = (origem[0] + lp.ponto[0], origem[1] + lp.ponto[1]);
        let achou = mundo
            .iter()
            .any(|c| perto(c[0], e, 1e-6) && perto(c[1], n, 1e-6));
        assert!(achou, "locação ({e}, {n}) fora dos cantos {mundo:?}");
    }
}

/// A mesma peça (pilar girado 30°) deslocada para UTM (500000, 7000000): a locação E/N é a da peça
/// sem UTM mais a translação; os pontos da folha são os mesmos (comparados como conjunto, porque a ordem
/// das cadeias pode mudar com a origem).
#[test]
fn mesma_peca_em_utm() {
    let g = pilar(30.0, [0.0, 0.0, 0.0]);
    let u = pilar(30.0, [500000.0, 7000000.0, 0.0]);
    let (rg, ru) = (g.referencial(), u.referencial());
    let fg = monta(
        &g,
        &rg,
        &so_planta(),
        &dados(&g, true),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let fu = monta(
        &u,
        &ru,
        &so_planta(),
        &dados(&u, true),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let pontos = |f: &FolhaDeForma| -> Vec<P2> {
        let mut v = Vec::new();
        for e in &desenho(f, "planta").elementos {
            if let Elemento::Linha { pontos, .. } = e {
                v.extend(pontos.iter().copied());
            }
        }
        v
    };
    let (pg, pu) = (pontos(&fg), pontos(&fu));
    assert_eq!(pg.len(), pu.len(), "mesmo número de pontos");
    for p in &pg {
        assert!(
            pu.iter()
                .any(|q| perto(p[0], q[0], 2e-6) && perto(p[1], q[1], 2e-6)),
            "ponto {p:?} sem par na peça em UTM"
        );
    }
    // E/N: o ponto de locação mais a origem; em UTM, a diferença é a translação (500000, 7000000)
    let lg = locacao(&g, &rg);
    let lu = locacao(&u, &ru);
    let (og, ou) = (g.origem(), u.origem());
    assert_eq!(lg.len(), lu.len());
    for (a, b) in lg.iter().zip(lu.iter()) {
        let (ea, na) = (og[0] + a.ponto[0], og[1] + a.ponto[1]);
        let (eb, nb) = (ou[0] + b.ponto[0], ou[1] + b.ponto[1]);
        assert!(
            perto(eb - ea, 500000.0, 2e-6),
            "E: {} contra 500000",
            eb - ea
        );
        assert!(
            perto(nb - na, 7000000.0, 2e-6),
            "N: {} contra 7000000",
            nb - na
        );
    }
}

/// Letras: cortes A e B; a frontal leva a letra seguinte (C) e a lateral (D).
#[test]
fn letras_com_cortes_a_b() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let cortes = cortes_sugeridos(&pc, &r, 2);
    let f = monta(
        &pc,
        &r,
        &tres_vistas(cortes),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let frontal = desenho(&f, "frontal");
    let lateral = desenho(&f, "lateral");
    assert!(
        frontal.titulo.ends_with("(C)"),
        "título frontal: {}",
        frontal.titulo
    );
    assert!(
        lateral.titulo.ends_with("(D)"),
        "título lateral: {}",
        lateral.titulo
    );
    assert!(f.desenhos.iter().any(|d| d.id == "corte-A"));
    assert!(f.desenhos.iter().any(|d| d.id == "corte-B"));
}

/// Cortes A e H: as vistas levam B e C (a letra H já está em uso, e a ordem segue o alfabeto).
#[test]
fn letras_com_cortes_a_h() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let sug = sugerir_cortes(&pc, &r);
    let cortes = vec![
        CortePedido {
            letra: "A".into(),
            olhar: sug[0].olhar,
            plano: sug[0].plano,
        },
        CortePedido {
            letra: "H".into(),
            olhar: sug[1].olhar,
            plano: sug[1].plano,
        },
    ];
    let f = monta(
        &pc,
        &r,
        &tres_vistas(cortes),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert!(desenho(&f, "frontal").titulo.ends_with("(B)"));
    assert!(desenho(&f, "lateral").titulo.ends_with("(C)"));
}

/// Pula I, O e Q: com cortes de A a H, a frontal leva J e a lateral K.
#[test]
fn letras_pulam_i_o_q_na_folha() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let sug = sugerir_cortes(&pc, &r);
    let letras = ["A", "B", "C", "D", "E", "F", "G", "H"];
    let cortes: Vec<CortePedido> = letras
        .iter()
        .enumerate()
        .map(|(i, l)| CortePedido {
            letra: (*l).into(),
            olhar: sug[i % 3].olhar,
            plano: sug[i % 3].plano + i as f64 * 0.001,
        })
        .collect();
    let f = monta(
        &pc,
        &r,
        &tres_vistas(cortes),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert!(
        desenho(&f, "frontal").titulo.ends_with("(J)"),
        "{}",
        desenho(&f, "frontal").titulo
    );
    assert!(
        desenho(&f, "lateral").titulo.ends_with("(K)"),
        "{}",
        desenho(&f, "lateral").titulo
    );
}

/// Lateral: normal sai «DIREITA»; invertida sai «ESQUERDA»; com a frontal invertida a lateral normal
/// continua «DIREITA» (a direita da frontal passa a ser −e0).
#[test]
fn lateral_direita_esquerda_e_frontal_invertida() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let dd = dados(&pc, false);
    let mut p = tres_vistas(Vec::new());
    let f1 = monta(&pc, &r, &p, &dd, Some(FormatoFolha::A1), Some(50.0));
    assert!(desenho(&f1, "lateral").titulo.contains("DIREITA"));

    p.lateral.inverter = true;
    let f2 = monta(&pc, &r, &p, &dd, Some(FormatoFolha::A1), Some(50.0));
    assert!(desenho(&f2, "lateral").titulo.contains("ESQUERDA"));

    let mut q = tres_vistas(Vec::new());
    q.frontal.inverter = true;
    let f3 = monta(&pc, &r, &q, &dd, Some(FormatoFolha::A1), Some(50.0));
    assert!(desenho(&f3, "frontal").titulo.contains("POSTERIOR"));
    assert!(desenho(&f3, "lateral").titulo.contains("DIREITA"));
}

/// Lado do olhar da lateral pela seta da planta (D9): a letra «D» fica do lado de onde o observador
/// olha, que é o oposto ao olhar. Normal: olhar −df = −e0, observador à direita (x maior). Lateral
/// invertida ou frontal invertida: observador à esquerda.
#[test]
fn lateral_seta_na_planta_do_lado_do_observador() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let dd = dados(&pc, false);
    // com cortes A e B, a frontal leva C e a lateral D
    let cortes = cortes_sugeridos(&pc, &r, 2);
    let lado = |p: &PedidoDeVistas| -> f64 {
        let f = monta(&pc, &r, p, &dd, Some(FormatoFolha::A1), Some(50.0));
        let pl = desenho(&f, "planta");
        let [x0, _, x1, _] = pl.caixa_mm;
        let meio = (x0 + x1) / 2.0;
        let letra = pl
            .elementos
            .iter()
            .find_map(|e| match e {
                Elemento::Texto { ponto, valor, .. } if valor == "D" => Some(ponto[0]),
                _ => None,
            })
            .expect("letra D na seta da planta");
        letra - meio
    };
    let mut normal = tres_vistas(cortes.clone());
    assert!(
        lado(&normal) > 0.0,
        "lateral normal: a seta deveria estar à direita"
    );
    normal.lateral.inverter = true;
    assert!(
        lado(&normal) < 0.0,
        "lateral invertida: a seta deveria estar à esquerda"
    );
    let mut frontal_inv = tres_vistas(cortes);
    frontal_inv.frontal.inverter = true;
    assert!(
        lado(&frontal_inv) < 0.0,
        "frontal invertida: a lateral olha +e0, seta à esquerda"
    );
}

/// `passo` é chamado antes de cada vista, com o total certo (planta, frontal, lateral e os cortes).
#[test]
fn passo_conta_todas_as_vistas() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let cortes = cortes_sugeridos(&pc, &r, 2);
    let mut chamadas: Vec<(usize, usize)> = Vec::new();
    let mut passo = |feitas: usize, total: usize| chamadas.push((feitas, total));
    calcular_vistas(&pc, &r, &tres_vistas(cortes), &mut passo).expect("vistas");
    // 3 vistas (planta, frontal, lateral) e 2 cortes: 5 vistas, feitas de 0 a 4
    let esperado: Vec<(usize, usize)> = (0..5).map(|k| (k, 5)).collect();
    assert_eq!(chamadas, esperado);
}

/// Olhar da lateral pela haste da seta na planta (D9), contra a conta à parte: o olhar do mundo sai do
/// referencial (normal: −e0; lateral invertida: +e0; frontal invertida: +e0) e vai ao papel da planta
/// pelos eixos `direita` e `cima` da própria planta.
#[test]
fn lateral_haste_segue_o_olhar_no_papel() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let planta = pc
        .vista(
            &r,
            &PedidoDeVista {
                olhar: [0.0, 0.0, -1.0],
                plano: None,
                ocultas: true,
            },
        )
        .expect("planta");
    let dd = dados(&pc, false);
    let cortes = cortes_sugeridos(&pc, &r, 2);
    let no_papel = |v: [f64; 3]| -> (f64, f64) {
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        (dot(v, planta.direita), dot(v, planta.cima))
    };
    let confere = |p: &PedidoDeVistas, olhar_mundo: [f64; 3], nome: &str| {
        let f = monta(&pc, &r, p, &dd, Some(FormatoFolha::A1), Some(50.0));
        let pl = desenho(&f, "planta");
        let letra = pl
            .elementos
            .iter()
            .find_map(|e| match e {
                Elemento::Texto { ponto, valor, .. } if valor == "D" => Some(*ponto),
                _ => None,
            })
            .expect("letra D");
        // a haste mais perto da letra D: linha de duas pontas pena Marca
        let haste = pl
            .elementos
            .iter()
            .filter_map(|e| match e {
                Elemento::Linha {
                    pena: Pena::Marca,
                    pontos,
                    fechada: false,
                } if pontos.len() == 2 => {
                    let m = [
                        (pontos[0][0] + pontos[1][0]) / 2.0,
                        (pontos[0][1] + pontos[1][1]) / 2.0,
                    ];
                    Some((dist(m, letra), pontos[0], pontos[1]))
                }
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .expect("haste da seta D");
        let (_, a, b) = haste;
        let v = [b[0] - a[0], b[1] - a[1]];
        let m = (v[0] * v[0] + v[1] * v[1]).sqrt();
        let (ox, oy) = no_papel(olhar_mundo);
        let mo = (ox * ox + oy * oy).sqrt();
        let cos = (v[0] * ox + v[1] * oy) / (m * mo);
        // com sinal: a haste aponta no sentido do olhar (b − a = +4 · olhar, D8 e D9)
        assert!(
            cos > 1.0 - 1e-6,
            "{nome}: haste {v:?} contra olhar {ox},{oy} (cos {cos})"
        );
    };
    let neg_e0 = [-r.e0[0], -r.e0[1], -r.e0[2]];
    confere(&tres_vistas(cortes.clone()), neg_e0, "lateral normal");
    let mut lat = tres_vistas(cortes.clone());
    lat.lateral.inverter = true;
    confere(&lat, r.e0, "lateral invertida");
    let mut fr = tres_vistas(cortes);
    fr.frontal.inverter = true;
    confere(&fr, r.e0, "frontal invertida");
}

/// Corte horizontal (olhar em Z) é marcado na frontal, não na planta (D1). Com o corte vertical A, a
/// planta leva a letra A e não a H.
#[test]
fn corte_horizontal_marca_na_frontal() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let sug = sugerir_cortes(&pc, &r);
    let vertical = CortePedido {
        letra: "A".into(),
        olhar: sug[0].olhar,
        plano: sug[0].plano,
    };
    // o corte horizontal sugerido pela 2B (eixo 2, olhar −Z)
    let horizontal = CortePedido {
        letra: "H".into(),
        olhar: sug[2].olhar,
        plano: sug[2].plano,
    };
    let f = monta(
        &pc,
        &r,
        &tres_vistas(vec![vertical, horizontal]),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let tem = |id: &str, letra: &str| {
        desenho(&f, id)
            .elementos
            .iter()
            .any(|e| matches!(e, Elemento::Texto { valor, .. } if valor == letra))
    };
    assert!(
        tem("planta", "A"),
        "a letra A do corte vertical fica na planta"
    );
    assert!(!tem("planta", "H"), "o corte horizontal não vai à planta");
    assert!(tem("frontal", "H"), "o corte horizontal vai à frontal");
}

/// Coluna alta demais (notas com 200 linhas) não cabe: erro `ColunaNaoCabe`, com a folha pedida e
/// sem ela (A3 e, na automática, o formato de maior altura útil).
#[test]
fn coluna_alta_demais_nao_cabe() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let mut d = dados(&pc, false);
    d.notas.livre = (0..200).map(|k| format!("linha {k}\n")).collect();
    let mut passo = |_: usize, _: usize| {};
    let v = calcular_vistas(&pc, &r, &so_planta(), &mut passo).expect("planta");
    let e_a3 =
        montar(&pc, &r, &v, &d, Some(FormatoFolha::A3), Some(50.0)).expect_err("A3 não cabe");
    assert!(
        matches!(e_a3, ErroFormaFolha::ColunaNaoCabe { .. }),
        "{e_a3}"
    );
    let e_auto = montar(&pc, &r, &v, &d, None, None).expect_err("nenhum formato cabe");
    assert!(
        matches!(e_auto, ErroFormaFolha::ColunaNaoCabe { .. }),
        "{e_auto}"
    );
}

/// `passo` com planta e teto: o total é 2, e as chamadas vão de 0 a 1.
#[test]
fn passo_com_teto_conta_as_duas() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let mut chamadas: Vec<(usize, usize)> = Vec::new();
    let mut passo = |feitas: usize, total: usize| chamadas.push((feitas, total));
    let p = PedidoDeVistas {
        teto: true,
        ..so_planta()
    };
    calcular_vistas(&pc, &r, &p, &mut passo).expect("vistas");
    assert_eq!(chamadas, vec![(0, 2), (1, 2)]);
}

/// Coluna LOCAÇÃO (C): com coordenadas, uma linha por ponto, `P1   E x,xxx   N y,yyy`, em 3 casas, com
/// E e N iguais a origem mais o ponto de K11 (conta à parte: pilar 30° em UTM). Sem coordenadas, nada.
#[test]
fn coluna_locacao_leva_e_e_n() {
    let o = [500000.0, 7000000.0, 0.0];
    let pc = pilar(30.0, o);
    let r = pc.referencial();
    let f = monta(
        &pc,
        &r,
        &so_planta(),
        &dados(&pc, true),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let textos: Vec<String> = f
        .papel
        .iter()
        .filter_map(|e| match e {
            Elemento::Texto { valor, .. } => Some(valor.clone()),
            _ => None,
        })
        .collect();
    assert!(
        textos.iter().any(|t| t == "LOCAÇÃO"),
        "falta o título LOCAÇÃO: {textos:?}"
    );
    let pts = locacao(&pc, &r);
    let origem = pc.origem();
    let esperados: Vec<(f64, f64)> = pts
        .iter()
        .map(|p| (origem[0] + p.ponto[0], origem[1] + p.ponto[1]))
        .collect();
    let mut lidos: Vec<(f64, f64)> = Vec::new();
    for t in &textos {
        let tok: Vec<&str> = t.split_whitespace().collect();
        if let [nome, "E", e, "N", n] = tok.as_slice()
            && nome.starts_with('P')
        {
            // 3 casas: a leitura tem arredondamento de 0,5 mm
            let e: f64 = e.replace(',', ".").parse().expect("E numérico");
            let n: f64 = n.replace(',', ".").parse().expect("N numérico");
            lidos.push((e, n));
        }
    }
    assert_eq!(
        lidos.len(),
        esperados.len(),
        "linhas de locação: {textos:?}"
    );
    for (e, n) in &esperados {
        assert!(
            lidos
                .iter()
                .any(|(le, ln)| perto(*le, *e, 5e-4) && perto(*ln, *n, 5e-4)),
            "locação ({e}, {n}) não está na coluna: {lidos:?}"
        );
    }
    // sem coordenadas, nada de LOCAÇÃO
    let f2 = monta(
        &pc,
        &r,
        &so_planta(),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert!(
        !f2.papel
            .iter()
            .any(|e| matches!(e, Elemento::Texto { valor, .. } if valor == "LOCAÇÃO"))
    );
}

/// Tomada, automático: 3 vistas (planta, frontal, lateral) com A-A e B-B cabem em A1, 1:50, 1 folha.
#[test]
fn tomada_automatica_a1_1_50() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let cortes = cortes_sugeridos(&pc, &r, 2);
    let f = monta(
        &pc,
        &r,
        &tres_vistas(cortes),
        &dados(&pc, false),
        None,
        None,
    );
    eprintln!(
        "tomada: formato {:?}, escala {}, folhas {}, desenhos {:?}",
        f.formato,
        f.escala,
        f.folhas,
        f.desenhos
            .iter()
            .map(|d| (d.id.clone(), d.caixa_mm))
            .collect::<Vec<_>>()
    );
    assert_eq!(f.formato, FormatoFolha::A1);
    assert!(perto(f.escala, 50.0, TOL), "escala {}", f.escala);
    assert_eq!(f.folhas, 1);
}

/// Bloco de 60 × 20 × 5 m, automático: 1:50 daria 1200 mm (maior que A1), então 1:100.
#[test]
fn bloco_60_20_5_escala_100() {
    let base: [P2; 4] = [[0.0, 0.0], [60.0, 0.0], [60.0, 20.0], [0.0, 20.0]];
    let pc = peca_de_texto(&prisma(&base, 0.0, 5.0));
    let r = pc.referencial();
    let f = monta(&pc, &r, &so_planta(), &dados(&pc, false), None, None);
    assert!(perto(f.escala, 100.0, TOL), "escala {}", f.escala);
    assert_eq!(f.folhas, 1);
}

/// Bloco de 100 m, automático: nem 1:50 nem 1:100 cabem (1000 mm > área de A1). `NaoCabe` com a
/// sugestão de 1:200 (500 mm).
#[test]
fn bloco_de_100_m_nao_cabe_com_sugestao_200() {
    let base: [P2; 4] = [[0.0, 0.0], [100.0, 0.0], [100.0, 20.0], [0.0, 20.0]];
    let pc = peca_de_texto(&prisma(&base, 0.0, 5.0));
    let r = pc.referencial();
    let mut passo = |_: usize, _: usize| {};
    let v = calcular_vistas(&pc, &r, &so_planta(), &mut passo).expect("vistas");
    let err = aco_lista::forma_folha::montar(&pc, &r, &v, &dados(&pc, false), None, None)
        .expect_err("o bloco de 100 m não cabe");
    match err {
        ErroFormaFolha::NaoCabe {
            desenho,
            escala_sugerida,
            ..
        } => {
            assert_eq!(desenho, "planta");
            assert_eq!(escala_sugerida, Some(200.0));
        }
        outro => panic!("erro inesperado: {outro}"),
    }
}

/// Notas: numeração de 1 a 9 sem pular, e nenhuma linha de texto mais larga que 95 mm (com o campo
/// livre de 200 letras, quebrado por palavra).
#[test]
fn notas_numeracao_e_largura() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let mut d = dados(&pc, false);
    d.notas.livre = "abcdefghij ".repeat(18);
    let f = monta(
        &pc,
        &r,
        &so_planta(),
        &d,
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let mut numeros = Vec::new();
    for e in &f.papel {
        if let Elemento::Texto {
            altura: a,
            valor,
            vertical: false,
            ..
        } = e
            && perto(*a, 2.5, TOL)
            && let Some(prim) = valor.split(|c: char| !c.is_ascii_digit()).next()
            && let Ok(n) = prim.parse::<usize>()
        {
            numeros.push(n);
        }
        if let Elemento::Texto { altura, valor, .. } = e
            && perto(*altura, 2.5, TOL)
        {
            let larg = LARGURA_CARACTERE * altura * valor.chars().count() as f64;
            assert!(larg <= 95.0 + 1e-6, "linha de {larg} mm: {valor}");
        }
    }
    // 1..=9 sem pular (o primeiro item de cada linha; as continuações não começam com número)
    for k in 1..=8 {
        assert!(numeros.contains(&k), "falta o item {k} em {numeros:?}");
    }
}

/// Sobreposição: tomada, âncora, L e pilar, nas escalas 50 e 100. Nenhum par de caixas de desenho se
/// toca; tudo dentro da área útil; nada sobre a coluna; a caixa contém todo elemento.
#[test]
fn sobreposicao_tomada_ancora_l_pilar() {
    let casos: Vec<(&str, PecaForma)> = vec![
        ("tomada", peca_dourada("tomada")),
        ("ancora", peca_dourada("ancora")),
        ("L", peca_em_l()),
        ("pilar", pilar(30.0, [0.0, 0.0, 0.0])),
    ];
    for (nome, pc) in &casos {
        let r = pc.referencial();
        let cortes = cortes_sugeridos(pc, &r, 2);
        let pedido = if *nome == "L" || *nome == "pilar" {
            so_planta()
        } else {
            tres_vistas(cortes)
        };
        for escala in [50.0, 100.0] {
            let f = monta(pc, &r, &pedido, &dados(pc, true), None, Some(escala));
            let area = f.formato.area_util_mm();
            let area = [area[0] + 3.0, area[1] + 3.0, area[2] - 3.0, area[3] - 3.0];
            let caixas: Vec<(usize, [f64; 4])> = f
                .desenhos
                .iter()
                .map(|d| (d.folha, caixa_no_papel(d)))
                .collect();
            for (i, (fi, a)) in caixas.iter().enumerate() {
                assert!(
                    a[0] >= area[0] - TOL
                        && a[1] >= area[1] - TOL
                        && a[2] <= area[2] + TOL
                        && a[3] <= area[3] + TOL,
                    "{nome} {escala}: caixa {i} fora da área útil: {a:?} contra {area:?}"
                );
                for (j, (fj, b)) in caixas.iter().enumerate() {
                    if j > i && fi == fj {
                        assert!(
                            !caixas_se_cruzam(*a, *b),
                            "{nome} {escala}: caixas {i} e {j} se tocam: {a:?} {b:?}"
                        );
                    }
                }
            }
            // a caixa contém todo elemento (pontos e âncoras dos textos)
            for d in &f.desenhos {
                let [x0, y0, x1, y1] = d.caixa_mm;
                for e in &d.elementos {
                    let pts: Vec<P2> = match e {
                        Elemento::Linha { pontos, .. } | Elemento::Cheio { pontos, .. } => {
                            pontos.clone()
                        }
                        Elemento::Hachura { fora, vazios } => {
                            let mut v = fora.clone();
                            for w in vazios {
                                v.extend(w.iter().copied());
                            }
                            v
                        }
                        Elemento::Cota { a, b, meio, .. } => vec![*a, *b, *meio],
                        Elemento::Texto { ponto, .. } => vec![*ponto],
                    };
                    for p in pts {
                        assert!(
                            p[0] >= x0 - 1e-6
                                && p[0] <= x1 + 1e-6
                                && p[1] >= y0 - 1e-6
                                && p[1] <= y1 + 1e-6,
                            "{nome} {escala}: {} com ponto {p:?} fora de {:?}",
                            d.id,
                            d.caixa_mm
                        );
                    }
                }
            }
            // nada da folha 1 sobre a coluna da direita (caixas do papel contra as dos textos da coluna)
            let mut col: Vec<[f64; 4]> = Vec::new();
            for e in &f.papel {
                if let Elemento::Texto {
                    ponto,
                    altura,
                    vertical,
                    ancora,
                    valor,
                    ..
                } = e
                {
                    col.push(caixa_do_texto(*ponto, *altura, *vertical, *ancora, valor));
                }
            }
            for (fi, a) in &caixas {
                if *fi == 0 {
                    for c in &col {
                        assert!(
                            !caixas_se_cruzam(*a, *c),
                            "{nome} {escala}: desenho sobre a coluna"
                        );
                    }
                }
            }
        }
    }
}

/// Hachura do corte A da tomada: a área (fora − vazios) no papel, na escala, é a área de 2A
/// (`area_m2`). Conta: 1 mm² de papel = (escala/1000)² m².
#[test]
fn hachura_area_corte_a_da_tomada() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let cortes = cortes_sugeridos(&pc, &r, 1);
    let escala = 50.0;
    let f = monta(
        &pc,
        &r,
        &tres_vistas(cortes.clone()),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(escala),
    );
    let d = desenho(&f, "corte-A");
    let mut mm2 = 0.0;
    for e in &d.elementos {
        if let Elemento::Hachura { fora, vazios } = e {
            let v: f64 = vazios.iter().map(|w| area_poligono(w)).sum();
            mm2 += area_poligono(fora) - v;
        }
    }
    let real = mm2 * (escala / 1000.0).powi(2);
    let v = vista(&pc, &r, cortes[0].olhar, cortes[0].plano);
    let esperado = v.area_m2.expect("corte A tem área");
    eprintln!("hachura A: {real} m2 contra {esperado} m2");
    assert!(
        perto(real, esperado, 1e-3),
        "área da hachura {real} m² contra {esperado} m²"
    );
}

/// Texto: nenhuma letra toca linha ou outra letra no desenho (D8, D9, D11, D13 e D7).
#[test]
fn texto_sem_colisao_tomada_e_ancora() {
    for nome in ["tomada", "ancora"] {
        let pc = peca_dourada(nome);
        let r = pc.referencial();
        let cortes = cortes_sugeridos(&pc, &r, 2);
        let f = monta(
            &pc,
            &r,
            &tres_vistas(cortes),
            &dados(&pc, true),
            Some(FormatoFolha::A1),
            Some(50.0),
        );
        let mut colisoes = 0usize;
        for d in &f.desenhos {
            let letras = textos(&d.elementos);
            let segs = segmentos_de(&d.elementos);
            for (i, (a, va)) in letras.iter().enumerate() {
                for (s0, s1) in &segs {
                    if seg_toca_caixa(*s0, *s1, *a) {
                        colisoes += 1;
                        eprintln!("{nome} {}: letra {va} toca linha", d.id);
                    }
                }
                for (j, (b, vb)) in letras.iter().enumerate() {
                    if j > i && caixas_se_cruzam(*a, *b) {
                        colisoes += 1;
                        eprintln!("{nome} {}: letras {va} e {vb} se cruzam", d.id);
                    }
                }
            }
        }
        assert_eq!(colisoes, 0, "{nome}: colisões de texto");
    }
}

/// Entradas ruins: sem desenho, letra vazia, letra repetida, escala 0, escala NaN e fck NaN.
#[test]
fn entradas_ruins() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let mut passo = |_: usize, _: usize| {};
    let nada = PedidoDeVistas {
        planta: false,
        teto: false,
        frontal: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        lateral: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        cortes: Vec::new(),
        ocultas: true,
    };
    assert_eq!(
        calcular_vistas(&pc, &r, &nada, &mut passo).err(),
        Some(ErroFormaFolha::SemDesenho)
    );
    let vazia = PedidoDeVistas {
        cortes: vec![CortePedido {
            letra: "  ".into(),
            olhar: [1.0, 0.0, 0.0],
            plano: 0.0,
        }],
        ..so_planta()
    };
    assert_eq!(
        calcular_vistas(&pc, &r, &vazia, &mut passo).err(),
        Some(ErroFormaFolha::LetraVazia)
    );
    let repetida = PedidoDeVistas {
        cortes: vec![
            CortePedido {
                letra: "A".into(),
                olhar: [1.0, 0.0, 0.0],
                plano: 0.0,
            },
            CortePedido {
                letra: "A".into(),
                olhar: [1.0, 0.0, 0.0],
                plano: 0.1,
            },
        ],
        ..so_planta()
    };
    assert_eq!(
        calcular_vistas(&pc, &r, &repetida, &mut passo).err(),
        Some(ErroFormaFolha::LetraRepetida("A".into()))
    );
    let v = calcular_vistas(&pc, &r, &so_planta(), &mut passo).expect("planta");
    let d = dados(&pc, false);
    assert_eq!(
        montar(&pc, &r, &v, &d, None, Some(0.0)).err(),
        Some(ErroFormaFolha::EscalaInvalida(0.0))
    );
    assert!(matches!(
        montar(&pc, &r, &v, &d, None, Some(f64::NAN)),
        Err(ErroFormaFolha::EscalaInvalida(_))
    ));
    let mut ruim = dados(&pc, false);
    ruim.fck_mpa = Some(f64::NAN);
    assert_eq!(
        montar(&pc, &r, &v, &ruim, None, None).err(),
        Some(ErroFormaFolha::ValorInvalido("fck"))
    );
}

/// Montar (sem `calcular_vistas`) da tomada em até 1 s em debug.
#[test]
fn montar_tomada_em_ate_um_segundo() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let cortes = cortes_sugeridos(&pc, &r, 2);
    let mut passo = |_: usize, _: usize| {};
    let v = calcular_vistas(&pc, &r, &tres_vistas(cortes), &mut passo).expect("vistas");
    let d = dados(&pc, false);
    let t = Instant::now();
    let _f = montar(&pc, &r, &v, &d, None, None).expect("folha");
    let s = t.elapsed().as_secs_f64();
    eprintln!("montar da tomada: {s:.3} s");
    assert!(s <= 1.0, "montar levou {s} s");
}

// --- conferência visual (ignorado: gera SVG na pasta de TR_SVG_SAIDA) ----------------------------

/// Espessura da pena no SVG, em mm (contrato: Corte 0,70; Visível e Marca 0,35; Letra 0,25; o resto 0,18).
fn espessura(p: Pena) -> f64 {
    match p {
        Pena::Corte => 0.70,
        Pena::Visivel | Pena::Marca => 0.35,
        Pena::Letra => 0.25,
        Pena::Oculta | Pena::Cota | Pena::Eixo | Pena::Hachura => 0.18,
    }
}

/// Linhas da hachura a 45° (passo de 2 mm perpendicular) dentro de `fora` e fora dos `vazios`
/// (regra par-ímpar sobre todas as arestas).
fn hachura_linhas(fora: &[P2], vazios: &[Vec<P2>]) -> Vec<(P2, P2)> {
    let mut arestas: Vec<(P2, P2)> = segmentos(fora, true);
    for w in vazios {
        arestas.extend(segmentos(w, true));
    }
    let (mut xmin, mut xmax) = (f64::MAX, f64::MIN);
    let (mut ymin, mut ymax) = (f64::MAX, f64::MIN);
    for p in fora {
        xmin = xmin.min(p[0]);
        xmax = xmax.max(p[0]);
        ymin = ymin.min(p[1]);
        ymax = ymax.max(p[1]);
    }
    let passo = 2.0 * std::f64::consts::SQRT_2; // distância entre retas x + y = c
    let mut out = Vec::new();
    let mut c = xmin + ymin;
    while c <= xmax + ymax {
        // reta x + y = c: parâmetro x; cruzamentos com as arestas
        let mut xs: Vec<f64> = Vec::new();
        for (a, b) in &arestas {
            let fa = a[0] + a[1] - c;
            let fb = b[0] + b[1] - c;
            if (fa > 0.0) != (fb > 0.0) {
                let t = fa / (fa - fb);
                xs.push(a[0] + t * (b[0] - a[0]));
            }
        }
        xs.sort_by(|p, q| p.total_cmp(q));
        for par in xs.chunks(2) {
            if let [x0, x1] = par {
                out.push(([*x0, c - x0], [*x1, c - x1]));
            }
        }
        c += passo;
    }
    out
}

/// SVG de uma folha, em mm de papel (y para baixo no SVG): desenhos com o deslocamento do canto, a
/// coluna da direita e o contorno da folha e da área de desenho.
/// SVG de uma folha (`n`, a partir de zero): só os desenhos dela, e a coluna na folha 1.
fn svg_da_folha(f: &FolhaDeForma, n: usize) -> String {
    let [px0, py0, px1, py1] = f.formato.area_util_mm();
    let (w, h) = (f.formato.papel_mm()[0], f.formato.papel_mm()[1]);
    let mut s = String::new();
    s += &format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\" font-family=\"DejaVu Sans, Arial, sans-serif\">\n"
    );
    s += &format!(
        "<rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"white\" stroke=\"#999\" stroke-width=\"0.3\"/>\n"
    );
    s += &format!(
        "<rect x=\"{px0}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#bbb\" stroke-width=\"0.2\" stroke-dasharray=\"2 2\"/>\n",
        h - py1,
        px1 - px0,
        py1 - py0
    );
    let y = |v: f64| h - v;
    for d in f.desenhos.iter().filter(|d| d.folha == n) {
        let [cx, cy] = d.canto_mm;
        let (ox, oy) = (cx - d.caixa_mm[0], cy - d.caixa_mm[1]);
        let pt = |p: P2| -> (f64, f64) { (p[0] + ox, y(p[1] + oy)) };
        s += &format!("<g id=\"{}\">\n", d.id);
        for e in &d.elementos {
            match e {
                Elemento::Linha {
                    pena,
                    pontos,
                    fechada,
                } => {
                    let mut pts: Vec<(f64, f64)> = pontos.iter().map(|p| pt(*p)).collect();
                    if *fechada && pontos.len() > 2 {
                        pts.push(pt(pontos[0]));
                    }
                    let lista: Vec<String> = pts
                        .iter()
                        .map(|(x, yy)| format!("{x:.3},{yy:.3}"))
                        .collect();
                    let cor = "#000";
                    s += &format!(
                        "<polyline points=\"{}\" fill=\"none\" stroke=\"{cor}\" stroke-width=\"{}\" stroke-linejoin=\"round\"/>\n",
                        lista.join(" "),
                        espessura(*pena)
                    );
                }
                Elemento::Cheio { pontos, .. } => {
                    let lista: Vec<String> = pontos
                        .iter()
                        .map(|p| {
                            let (x, yy) = pt(*p);
                            format!("{x:.3},{yy:.3}")
                        })
                        .collect();
                    s += &format!("<polygon points=\"{}\" fill=\"#000\"/>\n", lista.join(" "));
                }
                Elemento::Hachura { fora, vazios } => {
                    for (a, b) in hachura_linhas(fora, vazios) {
                        let (x1, y1) = pt(a);
                        let (x2, y2) = pt(b);
                        s += &format!(
                            "<line x1=\"{x1:.3}\" y1=\"{y1:.3}\" x2=\"{x2:.3}\" y2=\"{y2:.3}\" stroke=\"#555\" stroke-width=\"0.18\"/>\n"
                        );
                    }
                }
                Elemento::Cota {
                    eixo,
                    a,
                    b,
                    linha,
                    texto,
                    meio,
                } => {
                    // linha de cota com extensões e o número; sem setas (o contrato pede linha + texto)
                    let (p1, p2): (P2, P2) = if *eixo == 0 {
                        ([a[0], *linha], [b[0], *linha])
                    } else {
                        ([*linha, a[1]], [*linha, b[1]])
                    };
                    // linha de cota e as duas extensões, de a e b até a linha
                    let segs: [(P2, P2); 3] = [(p1, p2), (*a, p1), (*b, p2)];
                    for (u, v) in segs {
                        let (x1, y1) = pt(u);
                        let (x2, y2) = pt(v);
                        s += &format!(
                            "<line x1=\"{x1:.3}\" y1=\"{y1:.3}\" x2=\"{x2:.3}\" y2=\"{y2:.3}\" stroke=\"#000\" stroke-width=\"0.18\"/>\n"
                        );
                    }
                    let (mx, my) = pt(*meio);
                    // cota no eixo 1 (vertical): o número gira -90° em volta do próprio centro (I5)
                    let rot = if *eixo == 1 {
                        format!(" transform=\"rotate(-90 {mx:.3} {my:.3})\"")
                    } else {
                        String::new()
                    };
                    s += &format!(
                        "<text x=\"{mx:.3}\" y=\"{my:.3}\" font-size=\"2.5\" text-anchor=\"middle\" dominant-baseline=\"middle\" fill=\"#000\"{rot}>{texto}</text>\n"
                    );
                }
                Elemento::Texto {
                    ponto,
                    altura,
                    vertical,
                    ancora,
                    valor,
                    ..
                } => {
                    let (x, yy) = pt(*ponto);
                    let anc = match ancora {
                        AncoraForma::BaseEsquerda => "start",
                        _ => "middle",
                    };
                    let base = match ancora {
                        AncoraForma::MeioCentro => "middle",
                        _ => "alphabetic",
                    };
                    let rot = if *vertical {
                        format!(" transform=\"rotate(-90 {x:.3} {yy:.3})\"")
                    } else {
                        String::new()
                    };
                    s += &format!(
                        "<text x=\"{x:.3}\" y=\"{yy:.3}\" font-size=\"{altura}\" text-anchor=\"{anc}\" dominant-baseline=\"{base}\" fill=\"#000\"{rot}>{valor}</text>\n"
                    );
                }
            }
        }
        s += "</g>\n";
    }
    s += "<g id=\"coluna\">\n";
    for e in f.papel.iter().filter(|_| n == 0) {
        match e {
            Elemento::Texto {
                ponto,
                altura,
                valor,
                vertical,
                ancora,
                ..
            } => {
                let (x, yy) = (ponto[0], y(ponto[1]));
                let anc = match ancora {
                    AncoraForma::BaseEsquerda => "start",
                    _ => "middle",
                };
                let rot = if *vertical {
                    format!(" transform=\"rotate(-90 {x:.3} {yy:.3})\"")
                } else {
                    String::new()
                };
                s += &format!(
                    "<text x=\"{x:.3}\" y=\"{yy:.3}\" font-size=\"{altura}\" text-anchor=\"{anc}\" fill=\"#000\"{rot}>{valor}</text>\n"
                );
            }
            Elemento::Linha { pontos, pena, .. } => {
                let lista: Vec<String> = pontos
                    .iter()
                    .map(|p| format!("{:.3},{:.3}", p[0], y(p[1])))
                    .collect();
                s += &format!(
                    "<polyline points=\"{}\" fill=\"none\" stroke=\"#000\" stroke-width=\"{}\"/>\n",
                    lista.join(" "),
                    espessura(*pena)
                );
            }
            _ => {}
        }
    }
    s += "</g>\n</svg>\n";
    s
}

/// Gera as duas folhas (tomada e âncora) em SVG, para a conferência visual. Não roda por padrão:
/// `cargo test -p aco_lista --test forma_folha_regras -- --ignored svg_da_folha`.
#[test]
#[ignore]
fn svg_da_folha_tomada_e_ancora() {
    let Some(saida) = std::env::var_os("TR_SVG_SAIDA") else {
        eprintln!("defina TR_SVG_SAIDA com a pasta dos SVG");
        return;
    };
    let saida = std::path::Path::new(&saida);
    std::fs::create_dir_all(saida).expect("pasta do svg");
    for nome in ["tomada", "ancora"] {
        let pc = peca_dourada(nome);
        let r = pc.referencial();
        let cortes = cortes_sugeridos(&pc, &r, 2);
        let f = monta(&pc, &r, &tres_vistas(cortes), &dados(&pc, true), None, None);
        let caminho = saida.join(format!("folha-{nome}.svg"));
        std::fs::write(&caminho, svg_da_folha(&f, 0)).expect("escreve svg");
        eprintln!(
            "{nome}: {:?} 1:{} folhas {} -> {}",
            f.formato,
            f.escala,
            f.folhas,
            caminho.display()
        );
    }
}

// --- correção 1, rodada 2: B1, I1 a I4, M1 a M7 (valores por conta escrita no teste) ----------

/// Altura da letra de cota, em mm (M1).
const ALT_COTA_MM: f64 = 2.5;

/// Se os intervalos cobrem `[a, b]` (com a folga `TOL`).
fn cobre(mut ints: Vec<(f64, f64)>, a: f64, b: f64) -> bool {
    ints.sort_by(|p, q| p.0.total_cmp(&q.0));
    let mut cur = a;
    for (s, e) in ints {
        if s <= cur + TOL {
            cur = cur.max(e);
        }
    }
    cur >= b - TOL
}

/// Se o elemento é a marca do norte (D12): a haste de 12 mm, a seta e a letra «N».
fn e_norte(e: &Elemento) -> bool {
    match e {
        Elemento::Linha {
            pena: Pena::Marca,
            pontos,
            fechada: false,
        } => pontos.len() == 2 && perto(dist(pontos[0], pontos[1]), 12.0, 1e-3),
        Elemento::Cheio {
            pena: Pena::Marca, ..
        } => true,
        Elemento::Texto { valor, .. } => valor == "N",
        _ => false,
    }
}

/// Topo do que está no desenho, sem o norte, o título e a escala (para o D11: ESC. a 4 mm).
fn topo_do_resto(d: &Desenho) -> f64 {
    let mut topo = f64::NEG_INFINITY;
    for e in &d.elementos {
        if e_norte(e) {
            continue;
        }
        match e {
            Elemento::Texto { valor, .. }
                if valor.starts_with("ESC.") || valor.starts_with("PLANTA") => {}
            Elemento::Texto {
                ponto,
                altura,
                vertical,
                ancora,
                valor,
                ..
            } => {
                topo = topo.max(caixa_do_texto(*ponto, *altura, *vertical, *ancora, valor)[3]);
            }
            Elemento::Linha { pontos, .. } | Elemento::Cheio { pontos, .. } => {
                for p in pontos {
                    topo = topo.max(p[1]);
                }
            }
            Elemento::Hachura { fora, vazios } => {
                for p in fora.iter().chain(vazios.iter().flatten()) {
                    topo = topo.max(p[1]);
                }
            }
            Elemento::Cota {
                eixo,
                linha,
                meio,
                texto,
                ..
            } => {
                let w = LARGURA_CARACTERE * ALT_COTA_MM * texto.chars().count() as f64;
                let alt = if *eixo == 0 { ALT_COTA_MM } else { w };
                topo = topo.max(*linha).max(meio[1] + alt / 2.0);
            }
        }
    }
    topo
}

/// B1: a cota que não cabe no vão (fora de a–b) tem uma linha de referência que vai da ponta do
/// vão até o fim do texto (M9, item 2). Pilar de 0,40 m a 1:50: a cota sai do vão (8 mm no papel).
#[test]
fn pilar_40_numero_fora_do_vao_tem_linha_ate_o_texto() {
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    // pedido completo: planta, teto, frontal, lateral e três cortes (a reprodução do revisor)
    let mut pedido = tres_vistas(cortes_sugeridos(&pc, &r, 3));
    pedido.teto = true;
    let f = monta(
        &pc,
        &r,
        &pedido,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let mut fora = 0usize;
    for d in &f.desenhos {
        for e in &d.elementos {
            let Elemento::Cota {
                eixo,
                a,
                b,
                linha,
                texto,
                meio,
            } = e
            else {
                continue;
            };
            let k = usize::from(*eixo);
            let (lo, hi) = (a[k].min(b[k]), a[k].max(b[k]));
            let m = meio[k];
            if m >= lo && m <= hi {
                continue;
            }
            fora += 1;
            // conta: o centro do número fica a 1,85 mm da linha de cota (0,1 mm para fora, D6)
            let afast = (meio[1 - k] - linha).abs();
            assert!(perto(afast, 1.85, TOL), "número {texto} a {afast} da linha");
            // conta: o texto tem 0,65 · 2,5 · caracteres de largura; a linha vai do vão até a borda dele
            let w = LARGURA_CARACTERE * ALT_COTA_MM * texto.chars().count() as f64;
            let (ponta, fim) = if m > hi {
                (hi, m + w / 2.0)
            } else {
                (lo, m - w / 2.0)
            };
            let ints: Vec<(f64, f64)> = d
                .elementos
                .iter()
                .filter_map(|x| match x {
                    Elemento::Linha {
                        pena: Pena::Cota,
                        pontos,
                        ..
                    } if pontos.len() >= 2
                        && pontos.iter().all(|p| perto(p[1 - k], *linha, TOL)) =>
                    {
                        let s = pontos.first()?[k];
                        let t = pontos.last()?[k];
                        Some((s.min(t), s.max(t)))
                    }
                    _ => None,
                })
                .collect();
            assert!(
                cobre(ints, ponta.min(fim), ponta.max(fim)),
                "{}: número {texto} sem linha de referência do vão até o fim do texto",
                d.id
            );
        }
    }
    assert!(
        fora > 0,
        "o pilar de 40 não tem número fora do vão: teste sem efeito"
    );
}

/// I1 (D11 e D12): ESC. a 4 mm do que está no desenho (sem norte, título e escala), com o norte a
/// 0, 90 e 217 graus; e o norte não toca o título.
#[test]
fn esc_a_4_mm_do_resto_e_norte_nao_toca_o_titulo() {
    for graus in [0.0_f64, 90.0, 217.0] {
        let pc = pilar(graus, [0.0, 0.0, 0.0]);
        let r = pc.referencial();
        let f = monta(
            &pc,
            &r,
            &so_planta(),
            &dados(&pc, false),
            Some(FormatoFolha::A1),
            Some(50.0),
        );
        let d = desenho(&f, "planta");
        let esc = d
            .elementos
            .iter()
            .find_map(|e| match e {
                Elemento::Texto { ponto, valor, .. } if valor.starts_with("ESC.") => Some(*ponto),
                _ => None,
            })
            .expect("texto ESC.");
        let topo = topo_do_resto(d);
        assert!(
            perto(esc[1], topo + 4.0, TOL),
            "{graus}°: ESC. na base {} e o resto acaba em {topo}",
            esc[1]
        );
        let tit = d
            .elementos
            .iter()
            .find_map(|e| match e {
                Elemento::Texto {
                    ponto,
                    altura,
                    valor,
                    ..
                } if valor.starts_with("PLANTA") => Some(caixa_do_texto(
                    *ponto,
                    *altura,
                    false,
                    AncoraForma::BaseCentro,
                    valor,
                )),
                _ => None,
            })
            .expect("título da planta");
        for e in &d.elementos {
            if !e_norte(e) {
                continue;
            }
            match e {
                Elemento::Linha { pontos, .. } | Elemento::Cheio { pontos, .. } => {
                    for w in pontos.windows(2) {
                        assert!(
                            !seg_toca_caixa(w[0], w[1], tit),
                            "{graus}°: o norte toca o título"
                        );
                    }
                }
                Elemento::Texto {
                    ponto,
                    altura,
                    vertical,
                    ancora,
                    valor,
                    ..
                } => {
                    let c = caixa_do_texto(*ponto, *altura, *vertical, *ancora, valor);
                    assert!(!caixas_se_cruzam(c, tit), "{graus}°: o N toca o título");
                }
                _ => {}
            }
        }
    }
}

/// I1 (D12): o norte aponta para o norte da planta com sinal (não só na reta): o cosseno contra a
/// conta à parte passa de 1 − 1e-6 nos giros 0, 90, 137 e 217 graus.
#[test]
fn norte_aponta_para_o_norte_com_sinal() {
    for graus in [0.0_f64, 90.0, 137.0, 217.0] {
        let pc = pilar(graus, [0.0, 0.0, 0.0]);
        let r = pc.referencial();
        let f = monta(
            &pc,
            &r,
            &so_planta(),
            &dados(&pc, false),
            Some(FormatoFolha::A1),
            Some(50.0),
        );
        let d = desenho(&f, "planta");
        let haste = d
            .elementos
            .iter()
            .find_map(|e| match e {
                Elemento::Linha {
                    pena: Pena::Marca,
                    pontos,
                    fechada: false,
                } if pontos.len() == 2 && perto(dist(pontos[0], pontos[1]), 12.0, 1e-3) => {
                    Some((pontos[0], pontos[1]))
                }
                _ => None,
            })
            .expect("haste do norte");
        // conta à parte: o norte do mundo (0, 1, 0) nos eixos da planta, que são direita e cima dela
        let pl = pc
            .vista(
                &r,
                &PedidoDeVista {
                    olhar: [0.0, 0.0, -1.0],
                    plano: None,
                    ocultas: true,
                },
            )
            .expect("planta do pilar");
        let (nx, ny) = (pl.direita[1], pl.cima[1]);
        let n = (nx * nx + ny * ny).sqrt();
        let norte_plano = [nx / n, ny / n];
        let v = [haste.1[0] - haste.0[0], haste.1[1] - haste.0[1]];
        let m = (v[0] * v[0] + v[1] * v[1]).sqrt();
        let cos = (v[0] * norte_plano[0] + v[1] * norte_plano[1]) / m;
        assert!(cos > 1.0 - 1e-6, "{graus}°: cosseno {cos} do norte");
    }
}

/// I2: a escala sugerida cabe no formato em jogo, e a anterior não cabe. Planta de 60 × 50 m no A3: a
/// 1:100 não cabe; a sugestão é 1:250, porque a 1:200 não cabe na altura do A3 (233 mm de caixa com
/// 236 mm de altura útil só para a planta de 60 × 40 m; com 50 m a conta passa). No A1 bastaria 1:200.
#[test]
fn escala_sugerida_cabe_no_formato_em_jogo_a3() {
    let pc = peca_de_texto(&prisma(
        &[[0.0, 0.0], [60.0, 0.0], [60.0, 50.0], [0.0, 50.0]],
        0.0,
        0.3,
    ));
    let r = pc.referencial();
    let mut passo = |_: usize, _: usize| {};
    let v = calcular_vistas(&pc, &r, &so_planta(), &mut passo).expect("vistas");
    let d = dados(&pc, false);
    match montar(&pc, &r, &v, &d, Some(FormatoFolha::A3), Some(100.0)) {
        Err(ErroFormaFolha::NaoCabe {
            escala_sugerida, ..
        }) => assert_eq!(escala_sugerida, Some(250.0)),
        outro => panic!("A3 a 1:100 devia não caber: {outro:?}"),
    }
    assert!(
        matches!(
            montar(&pc, &r, &v, &d, Some(FormatoFolha::A3), Some(200.0)),
            Err(ErroFormaFolha::NaoCabe { .. })
        ),
        "A3 a 1:200 devia não caber"
    );
    assert!(montar(&pc, &r, &v, &d, Some(FormatoFolha::A3), Some(250.0)).is_ok());
}

/// I2: viga de 42 m por 0,30 × 0,60 m (840 mm a 1:50, mais que a folha A1): no A1 a 1:50 não cabe, e
/// a sugestão é 1:100, que é a menor escala redonda maior que 1:50 em que o desenho cabe.
#[test]
fn escala_sugerida_viga_42_m_e_1_100() {
    let pc = peca_de_texto(&prisma(
        &[[0.0, 0.0], [42.0, 0.0], [42.0, 0.3], [0.0, 0.3]],
        0.0,
        0.6,
    ));
    let r = pc.referencial();
    let mut passo = |_: usize, _: usize| {};
    let v = calcular_vistas(&pc, &r, &so_planta(), &mut passo).expect("vistas");
    let d = dados(&pc, false);
    match montar(&pc, &r, &v, &d, Some(FormatoFolha::A1), Some(50.0)) {
        Err(ErroFormaFolha::NaoCabe {
            escala_sugerida, ..
        }) => assert_eq!(escala_sugerida, Some(100.0)),
        outro => panic!("viga a 1:50 devia não caber: {outro:?}"),
    }
    assert!(montar(&pc, &r, &v, &d, Some(FormatoFolha::A1), Some(100.0)).is_ok());
}

/// I2: mais de 20 folhas tem erro próprio. Parede de 680 × 10 m e 450 m de altura, 21 cortes de
/// 680 × 450 mm a 1:1000: cada corte pede uma folha.
#[test]
fn mais_de_20_folhas_tem_erro_proprio() {
    let pc = peca_de_texto(&prisma(
        &[[0.0, 0.0], [680.0, 0.0], [680.0, 10.0], [0.0, 10.0]],
        0.0,
        450.0,
    ));
    let r = pc.referencial();
    let cortes: Vec<CortePedido> = "ABCDEFGHJKLMNPRSTUVWXYZ"
        .chars()
        .take(21)
        .map(|l| CortePedido {
            letra: l.to_string(),
            olhar: [0.0, 1.0, 0.0],
            plano: 5.0,
        })
        .collect();
    let pedido = PedidoDeVistas {
        planta: false,
        teto: false,
        frontal: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        lateral: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        cortes,
        ocultas: true,
    };
    let mut passo = |_: usize, _: usize| {};
    let v = calcular_vistas(&pc, &r, &pedido, &mut passo).expect("vistas");
    match montar(
        &pc,
        &r,
        &v,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(1000.0),
    ) {
        Err(ErroFormaFolha::MuitasFolhas { maximo }) => assert_eq!(maximo, 20),
        outro => panic!("devia dar MuitasFolhas: {outro:?}"),
    }
}

/// I2: título largo demais tem erro próprio (nome de 500 letras: 504 caracteres a 3,5 mm dão
/// 1147 mm, mais que a folha A1).
#[test]
fn titulo_largo_demais_tem_erro_proprio() {
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let pedido = PedidoDeVistas {
        planta: true,
        teto: false,
        frontal: VistaPedida {
            mostrar: true,
            inverter: false,
            nome: Some("X".repeat(500)),
        },
        lateral: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        cortes: Vec::new(),
        ocultas: true,
    };
    let mut passo = |_: usize, _: usize| {};
    let v = calcular_vistas(&pc, &r, &pedido, &mut passo).expect("vistas");
    match montar(
        &pc,
        &r,
        &v,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    ) {
        Err(ErroFormaFolha::TituloLargo {
            desenho,
            largura_mm,
        }) => {
            assert_eq!(desenho, "frontal");
            assert!(largura_mm > 800.0, "{largura_mm}");
        }
        outro => panic!("devia dar TituloLargo: {outro:?}"),
    }
}

/// I4: corte que não pega a peça sai da folha com aviso; a letra dele fica reservada (a frontal é C).
#[test]
fn corte_fora_da_peca_sai_com_aviso_e_letra_reservada() {
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let pedido = PedidoDeVistas {
        planta: true,
        teto: false,
        frontal: VistaPedida {
            mostrar: true,
            inverter: false,
            nome: None,
        },
        lateral: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        cortes: vec![
            CortePedido {
                letra: "A".into(),
                olhar: [0.0, 1.0, 0.0],
                plano: 50.0,
            },
            CortePedido {
                letra: "B".into(),
                olhar: [0.0, 1.0, 0.0],
                plano: 0.2,
            },
        ],
        ocultas: true,
    };
    let f = monta(
        &pc,
        &r,
        &pedido,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert!(
        f.desenhos.iter().all(|d| d.id != "corte-A"),
        "o corte A não devia sair"
    );
    assert!(
        f.avisos
            .iter()
            .any(|a| a == "o corte A não passa pela peça; ficou fora da folha"),
        "avisos: {:?}",
        f.avisos
    );
    assert_eq!(desenho(&f, "frontal").titulo, "VISTA FRONTAL (C)");
    // sem nenhum desenho que sobre: erro
    let so_fora = PedidoDeVistas {
        planta: false,
        teto: false,
        frontal: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        lateral: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        cortes: vec![CortePedido {
            letra: "A".into(),
            olhar: [0.0, 1.0, 0.0],
            plano: 50.0,
        }],
        ocultas: true,
    };
    let mut passo = |_: usize, _: usize| {};
    let v = calcular_vistas(&pc, &r, &so_fora, &mut passo).expect("vistas");
    assert_eq!(
        montar(
            &pc,
            &r,
            &v,
            &dados(&pc, false),
            Some(FormatoFolha::A1),
            Some(50.0)
        ),
        Err(ErroFormaFolha::SemDesenho)
    );
}

/// M3, M4, M6 e M7: nome vazio ou só com espaços não entra no título; quebra de linha vira espaço;
/// letra minúscula vale como maiúscula; 23 letras esgotadas dão erro próprio; escala com vírgula e
/// até duas casas.
#[test]
fn nomes_letras_e_escala_na_folha() {
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let vista = |nome: Option<String>| PedidoDeVistas {
        planta: false,
        teto: false,
        frontal: VistaPedida {
            mostrar: true,
            inverter: false,
            nome,
        },
        lateral: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        cortes: Vec::new(),
        ocultas: true,
    };
    for nome in [Some(String::new()), Some(" \n  ".to_string())] {
        let f = monta(
            &pc,
            &r,
            &vista(nome),
            &dados(&pc, false),
            Some(FormatoFolha::A1),
            Some(50.0),
        );
        assert_eq!(desenho(&f, "frontal").titulo, "VISTA FRONTAL (A)");
    }
    let f = monta(
        &pc,
        &r,
        &vista(Some("Vista\n  dupla".into())),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert_eq!(desenho(&f, "frontal").titulo, "VISTA DUPLA (A)");

    // M7: «a» minúscula é o corte A; a vista frontal ganha a letra seguinte (B)
    let com_a = PedidoDeVistas {
        cortes: vec![CortePedido {
            letra: "a".into(),
            olhar: [0.0, 1.0, 0.0],
            plano: 0.2,
        }],
        ..vista(None)
    };
    let f = monta(
        &pc,
        &r,
        &com_a,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert_eq!(desenho(&f, "frontal").titulo, "VISTA FRONTAL (B)");
    assert_eq!(desenho(&f, "corte-A").titulo, "CORTE A-A");
    let repetido = PedidoDeVistas {
        cortes: vec![
            CortePedido {
                letra: "a".into(),
                olhar: [0.0, 1.0, 0.0],
                plano: 0.2,
            },
            CortePedido {
                letra: "A".into(),
                olhar: [0.0, 1.0, 0.0],
                plano: 0.3,
            },
        ],
        ..vista(None)
    };
    let mut passo = |_: usize, _: usize| {};
    assert_eq!(
        calcular_vistas(&pc, &r, &repetido, &mut passo).err(),
        Some(ErroFormaFolha::LetraRepetida("A".into()))
    );

    // M4: 23 letras de corte esgotam o alfabeto; a frontal não tem letra: erro próprio
    let esgotado = PedidoDeVistas {
        cortes: "ABCDEFGHJKLMNPRSTUVWXYZ"
            .chars()
            .map(|l| CortePedido {
                letra: l.to_string(),
                olhar: [0.0, 1.0, 0.0],
                plano: 0.2,
            })
            .collect(),
        ..vista(None)
    };
    let mut passo = |_: usize, _: usize| {};
    assert_eq!(
        calcular_vistas(&pc, &r, &esgotado, &mut passo).err(),
        Some(ErroFormaFolha::SemLetra)
    );
    assert_eq!(
        ErroFormaFolha::SemLetra.to_string(),
        "não há letra livre para mais uma vista: cortes e vistas já usam as 23 letras; desmarque um corte ou uma vista"
    );

    // M6: escala digitada com vírgula e no máximo duas casas
    let f = monta(
        &pc,
        &r,
        &vista(None),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(100.0 / 3.0),
    );
    let esc = desenho(&f, "frontal")
        .elementos
        .iter()
        .find_map(|e| match e {
            Elemento::Texto { valor, .. } if valor.starts_with("ESC.") => Some(valor.clone()),
            _ => None,
        })
        .expect("texto da escala");
    assert_eq!(esc, "ESC. 1:33,33");
}

/// M5: corte horizontal sem frontal nem lateral, e corte inclinado, saem sem marca: há aviso.
#[test]
fn corte_sem_marca_tem_aviso() {
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let horizontal = PedidoDeVistas {
        planta: true,
        teto: false,
        frontal: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        lateral: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        cortes: vec![CortePedido {
            letra: "A".into(),
            olhar: [0.0, 0.0, 1.0],
            plano: 0.15,
        }],
        ocultas: true,
    };
    let f = monta(
        &pc,
        &r,
        &horizontal,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert!(
        f.avisos.iter().any(|a| a.starts_with("corte A:")),
        "horizontal sem frontal: {:?}",
        f.avisos
    );
    let inclinado = PedidoDeVistas {
        cortes: vec![CortePedido {
            letra: "A".into(),
            olhar: [0.707_106_781_186_547_5, 0.0, 0.707_106_781_186_547_5],
            plano: 0.1,
        }],
        ..horizontal
    };
    let f = monta(
        &pc,
        &r,
        &inclinado,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert!(
        f.avisos.iter().any(|a| a.starts_with("corte A:")),
        "corte inclinado: {:?}",
        f.avisos
    );
}

/// Letras de corte de um desenho (texto de 3,5 mm, um caractere) que tocam marca de outro corte: traço
/// ou seta de pena Marca que não é a da própria letra (I3). Devolve o valor de cada letra que toca.
fn letras_que_tocam_outra_marca(d: &Desenho) -> Vec<String> {
    let mut tocam: Vec<String> = Vec::new();
    for e in &d.elementos {
        let Elemento::Texto {
            ponto,
            altura,
            valor,
            ..
        } = e
        else {
            continue;
        };
        if !perto(*altura, 3.5, TOL) || valor.chars().count() != 1 {
            continue;
        }
        let c = *ponto;
        // a ponta da seta dela: a que está a 11 mm da letra (t − 11 · olhar)
        let Some(ponta) = d.elementos.iter().find_map(|x| match x {
            Elemento::Cheio {
                pena: Pena::Marca,
                pontos,
            } if pontos
                .first()
                .is_some_and(|t| perto(dist(*t, c), 11.0, 1e-6)) =>
            {
                pontos.first().copied()
            }
            _ => None,
        }) else {
            continue;
        };
        // a própria marca: o traço grosso cujo meio é a ponta, a haste (8 a 4 mm) e a seta
        let dono = |x: &Elemento| match x {
            Elemento::Linha {
                pena: Pena::Marca,
                pontos,
                fechada: false,
            } if pontos.len() == 2 => {
                let m = [
                    (pontos[0][0] + pontos[1][0]) / 2.0,
                    (pontos[0][1] + pontos[1][1]) / 2.0,
                ];
                perto(dist(m, ponta), 0.0, TOL)
                    || (perto(dist(pontos[0], ponta), 8.0, 1e-6)
                        && perto(dist(pontos[1], ponta), 4.0, 1e-6))
            }
            Elemento::Cheio { pontos, .. } => pontos
                .first()
                .is_some_and(|t| perto(dist(*t, ponta), 0.0, TOL)),
            _ => false,
        };
        let caixa = caixa_do_texto(c, 3.5, false, AncoraForma::MeioCentro, valor);
        let toca = d.elementos.iter().filter(|x| !dono(x)).any(|x| match x {
            Elemento::Linha {
                pena: Pena::Marca,
                pontos,
                ..
            }
            | Elemento::Cheio {
                pena: Pena::Marca,
                pontos,
            } => pontos.windows(2).any(|w| seg_toca_caixa(w[0], w[1], caixa)),
            _ => false,
        });
        if toca {
            tocam.push(valor.clone());
        }
    }
    tocam
}

/// I3 (D8, pedido na correção): três cortes paralelos a 2 mm no papel (0,1, 0,2 e 0,3 m). Não há lugar
/// livre para as três setas: a letra que toca marca de outro corte tem de vir com aviso «a marca ficou
/// sobre a do corte X na planta» (nenhum passo livre: aviso, pelo contrato).
#[test]
fn marcas_de_cortes_colados_avisam() {
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let cortes: Vec<CortePedido> = [("A", 0.1), ("B", 0.2), ("C", 0.3)]
        .iter()
        .map(|(l, p)| CortePedido {
            letra: l.to_string(),
            olhar: [1.0, 0.0, 0.0],
            plano: *p,
        })
        .collect();
    let pedido = PedidoDeVistas {
        cortes,
        ..so_planta()
    };
    let f = monta(
        &pc,
        &r,
        &pedido,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let d = desenho(&f, "planta");
    let tocam = letras_que_tocam_outra_marca(d);
    for l in &tocam {
        let prefixo = format!("corte {l}: a marca ficou sobre a do corte ");
        assert!(
            f.avisos
                .iter()
                .any(|a| a.starts_with(&prefixo) && a.ends_with(" na planta")),
            "letra {l} toca marca de outro corte sem aviso: {:?}",
            f.avisos
        );
    }
    assert!(
        f.avisos.iter().any(|a| a.contains("a marca ficou sobre")) || tocam.is_empty(),
        "avisos: {:?}",
        f.avisos
    );
}

/// I3 (D8, pedido na correção): dois cortes em 0,1 e 0,35 m. Há lugar: a ponta do segundo se alonga
/// para fora até a seta sair das linhas do primeiro. Nenhuma letra toca marca, e não há aviso.
#[test]
fn marcas_de_cortes_com_lugar_se_afastam() {
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let cortes: Vec<CortePedido> = [("A", 0.1), ("B", 0.35)]
        .iter()
        .map(|(l, p)| CortePedido {
            letra: l.to_string(),
            olhar: [1.0, 0.0, 0.0],
            plano: *p,
        })
        .collect();
    let pedido = PedidoDeVistas {
        cortes,
        ..so_planta()
    };
    let f = monta(
        &pc,
        &r,
        &pedido,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let d = desenho(&f, "planta");
    let tocam = letras_que_tocam_outra_marca(d);
    assert!(tocam.is_empty(), "letras que tocam marca: {tocam:?}");
    assert!(
        !f.avisos.iter().any(|a| a.contains("a marca ficou sobre")),
        "avisos: {:?}",
        f.avisos
    );
}

/// Cortes sugeridos, com letras A a H (para as folhas de conferência com mais de três cortes).
fn cortes_com_letras(pc: &PecaForma, r: &Referencial, n: usize) -> Vec<CortePedido> {
    const LETRAS: [&str; 8] = ["A", "B", "C", "D", "E", "F", "G", "H"];
    sugerir_cortes(pc, r)
        .iter()
        .take(n)
        .enumerate()
        .filter_map(|(i, s)| {
            LETRAS.get(i).map(|l| CortePedido {
                letra: (*l).to_string(),
                olhar: s.olhar,
                plano: s.plano,
            })
        })
        .collect()
}

/// Gera a folha do pilar 0,40 × 0,40 × 3 m girado 30° (com teto, vistas e 3 cortes) e a folha da tomada
/// com 8 cortes (I3), em SVG, para a conferência visual. Não roda por padrão:
/// `cargo test -p aco_lista --test forma_folha_regras -- --ignored gera_folhas_pilar_e_8_cortes`.
#[test]
#[ignore]
fn gera_folhas_pilar_e_8_cortes() {
    let Some(saida) = std::env::var_os("TR_SVG_SAIDA") else {
        eprintln!("defina TR_SVG_SAIDA com a pasta dos SVG");
        return;
    };
    let saida = std::path::Path::new(&saida);
    std::fs::create_dir_all(saida).expect("pasta do svg");
    // pilar: formato e escala automáticos (correção 2, item 4), com a locação na coluna
    let pilar_pc = pilar(30.0, [0.0, 0.0, 0.0]);
    let r = pilar_pc.referencial();
    let mut pedido = tres_vistas(cortes_com_letras(&pilar_pc, &r, 3));
    pedido.teto = true;
    let f = monta(&pilar_pc, &r, &pedido, &dados(&pilar_pc, true), None, None);
    let caminho = saida.join("folha-pilar.svg");
    std::fs::write(&caminho, svg_da_folha(&f, 0)).expect("escreve svg");
    eprintln!(
        "pilar: {:?} 1:{} {} cortes -> {}",
        f.formato,
        f.escala,
        f.desenhos.len(),
        caminho.display()
    );

    // tomada com 8 cortes, A1 1:50: uma folha por SVG (correção 2, item 5)
    let tomada = peca_dourada("tomada");
    let r = tomada.referencial();
    // 8 cortes como na reprodução do revisor (I3): três olhares sugeridos, com planos paralelos a
    // cada 0,30 m (3 + 3 + 2), em 1:50
    let mut cortes: Vec<CortePedido> = Vec::new();
    let letras = ["A", "B", "C", "D", "E", "F", "G", "H"];
    for (k, sug) in sugerir_cortes(&tomada, &r).iter().take(3).enumerate() {
        let n = if k < 2 { 3 } else { 2 };
        for j in 0..n {
            if let Some(l) = letras.get(cortes.len()) {
                cortes.push(CortePedido {
                    letra: (*l).to_string(),
                    olhar: sug.olhar,
                    plano: sug.plano + 0.3 * j as f64,
                });
            }
        }
    }
    eprintln!("tomada: {} cortes pedidos", cortes.len());
    let f = monta(
        &tomada,
        &r,
        &tres_vistas(cortes),
        &dados(&tomada, true),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    for n in 0..f.folhas {
        let caminho = saida.join(format!("folha-8-cortes-{}.svg", n + 1));
        std::fs::write(&caminho, svg_da_folha(&f, n)).expect("escreve svg");
        eprintln!("tomada 8 cortes: folha {} -> {}", n + 1, caminho.display());
    }
    eprintln!(
        "tomada 8 cortes: {:?} 1:{} folhas {}",
        f.formato, f.escala, f.folhas
    );
}

// --- correção 2 (testes que faltavam, revisão Opus de A1) ------------------------------------------

/// Peça em L de 5 × 3 m (como `peca_em_l`), girada `graus` em torno de Z e deslocada por `o`.
fn peca_em_l_girada(graus: f64, o: [f64; 3]) -> PecaForma {
    let base: [P2; 6] = [
        [0.0, 0.0],
        [5.0, 0.0],
        [5.0, 1.0],
        [2.0, 1.0],
        [2.0, 3.0],
        [0.0, 3.0],
    ];
    let arq = forma_vista_comum::ler(&prisma(&base, 0.0, 0.3)).expect("malha do L");
    let m = ajuda::gira_malha(&ajuda::malha_de(&arq), graus, o);
    PecaForma::nova(&m).expect("L girado aceito")
}

/// Centros das cruzes de locação: linhas de 3 mm da pena Marca, com o mesmo ponto médio (D13).
fn centros_de_cruz(elementos: &[Elemento]) -> Vec<P2> {
    let mut v: Vec<P2> = Vec::new();
    for e in elementos {
        if let Elemento::Linha {
            pena: Pena::Marca,
            pontos,
            fechada: false,
        } = e
            && let [a, b] = pontos.as_slice()
            && perto(dist(*a, *b), 3.0, 1e-6)
        {
            let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            if !v.iter().any(|c| dist(*c, m) < 1e-9) {
                v.push(m);
            }
        }
    }
    v
}

/// Posição de um texto pelo valor exato.
fn ponto_do_texto(elementos: &[Elemento], valor: &str) -> Option<P2> {
    elementos.iter().find_map(|e| match e {
        Elemento::Texto {
            ponto, valor: v, ..
        } if v == valor => Some(*ponto),
        _ => None,
    })
}

/// Se a caixa `b` fica livre de qualquer linha e de qualquer texto de `elementos` (exceto o de valor
/// `ignora`), com a folga de 0,5 mm (D13).
fn livre_com_folga(elementos: &[Elemento], b: [f64; 4], ignora: &str) -> bool {
    let b = [b[0] - 0.5, b[1] - 0.5, b[2] + 0.5, b[3] + 0.5];
    let linhas_ok = segmentos_de(elementos)
        .iter()
        .all(|(p, q)| !seg_toca_caixa(*p, *q, b));
    let textos_ok = textos(elementos)
        .iter()
        .all(|(c, v)| v == ignora || !caixas_se_cruzam(*c, b));
    linhas_ok && textos_ok
}

/// Caixa do que não é seta, marca nem texto de folha (com o contorno visível, que é a caixa do
/// desenho quando a peça é um prisma): linhas que não são de marca e as cotas nativas.
fn caixa_sem_setas(d: &Desenho) -> [f64; 4] {
    let mut pts: Vec<P2> = Vec::new();
    for e in &d.elementos {
        match e {
            Elemento::Linha { pena, pontos, .. } if *pena != Pena::Marca => {
                pts.extend(pontos.iter().copied());
            }
            Elemento::Cota {
                eixo,
                a,
                b,
                linha,
                texto,
                meio,
            } => {
                // a extensão passa 1,5 mm da linha de cota, para fora (M2)
                let alem = *linha + 1.5 * linha.signum();
                let (pa, pb, qa, qb) = if *eixo == 0 {
                    ([a[0], *linha], [b[0], *linha], [a[0], alem], [b[0], alem])
                } else {
                    ([*linha, a[1]], [*linha, b[1]], [alem, a[1]], [alem, b[1]])
                };
                pts.extend([*a, *b, pa, pb, qa, qb]);
                let vertical = *eixo == 1;
                let c =
                    caixa_do_texto(*meio, ALT_COTA_MM, vertical, AncoraForma::MeioCentro, texto);
                pts.extend([[c[0], c[1]], [c[2], c[3]]]);
            }
            _ => {}
        }
    }
    let x0 = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let y0 = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let x1 = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    let y1 = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    [x0, y0, x1, y1]
}

/// Contorno visível do desenho (linhas da pena Visível): a caixa dele, em mm.
fn caixa_do_contorno(d: &Desenho) -> [f64; 4] {
    let mut pts: Vec<P2> = Vec::new();
    for e in &d.elementos {
        if let Elemento::Linha {
            pena: Pena::Visivel,
            pontos,
            ..
        } = e
        {
            pts.extend(pontos.iter().copied());
        }
    }
    let x0 = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let y0 = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let x1 = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    let y1 = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    [x0, y0, x1, y1]
}

/// G1 (grupo 1): P1 e P2 da planta com o L girado 30° e em UTM (500000, 7000000). Conta: 1 m a 1:50
/// são 20 mm no papel; E e N saem com 3 casas (meio milímetro de metro, 0,0005 m = 0,01 mm no papel).
/// Cada cruz fica no canto do L (no contorno visível), E/N impressos são cantos da malha girada, e a
/// letra fica livre a 5, 8 ou 11 mm do centro (D13).
#[test]
fn locacao_p1_p2_no_canto_l_girado_30_utm() {
    let o = [500000.0, 7000000.0, 0.0];
    let graus = 30.0_f64;
    let pc = peca_em_l_girada(graus, o);
    let r = pc.referencial();
    let pl = pc
        .vista(
            &r,
            &PedidoDeVista {
                olhar: [0.0, 0.0, -1.0],
                plano: None,
                ocultas: true,
            },
        )
        .expect("planta do L");
    let (dir, cim) = (pl.direita, pl.cima);
    let f = monta(
        &pc,
        &r,
        &so_planta(),
        &dados(&pc, true),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let d = desenho(&f, "planta");

    // E e N impressos na coluna: `P1   E 500000,000   N 7000000,000`
    let impressos: Vec<(String, f64, f64)> = f
        .papel
        .iter()
        .filter_map(|e| match e {
            Elemento::Texto { valor, .. } => {
                let t: Vec<&str> = valor.split_whitespace().collect();
                match t.as_slice() {
                    [nome, "E", e, "N", n] if nome.starts_with('P') => Some((
                        nome.to_string(),
                        e.replace(',', ".").parse::<f64>().ok()?,
                        n.replace(',', ".").parse::<f64>().ok()?,
                    )),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect();
    assert!(impressos.len() >= 2, "locação impressa: {impressos:?}");

    // conta à parte: os seis cantos do L no mundo são R·v + o (R: giro de 30° em Z)
    let g = graus.to_radians();
    let vertices: [P2; 6] = [
        [0.0, 0.0],
        [5.0, 0.0],
        [5.0, 1.0],
        [2.0, 1.0],
        [2.0, 3.0],
        [0.0, 3.0],
    ];
    let mundo: Vec<P2> = vertices
        .iter()
        .map(|p| {
            [
                g.cos() * p[0] - g.sin() * p[1] + o[0],
                g.sin() * p[0] + g.cos() * p[1] + o[1],
            ]
        })
        .collect();
    for (nome, e, n) in impressos.iter().take(2) {
        // 0,0006 m: meio milímetro de arredondamento a 3 casas, com folga
        assert!(
            mundo
                .iter()
                .any(|c| perto(c[0], *e, 6e-4) && perto(c[1], *n, 6e-4)),
            "{nome}: ({e}, {n}) não é canto do L {mundo:?}"
        );
    }

    let cruzes = centros_de_cruz(&d.elementos);
    let contorno: Vec<P2> = d
        .elementos
        .iter()
        .filter_map(|e| match e {
            Elemento::Linha {
                pena: Pena::Visivel,
                pontos,
                ..
            } => Some(pontos.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    let mut centros: Vec<P2> = Vec::new();
    for (nome, _, _) in impressos.iter().take(2) {
        let lp = ponto_do_texto(&d.elementos, nome).expect("letra da locação");
        // a cruz mais perto da letra, a 5, 8 ou 11 mm (D13 com lugar livre)
        let c = *cruzes
            .iter()
            .min_by(|a, b| dist(**a, lp).total_cmp(&dist(**b, lp)))
            .expect("cruz de locação");
        let dl = dist(c, lp);
        assert!(
            [5.0, 8.0, 11.0].iter().any(|x| perto(dl, *x, 1e-6)),
            "{nome}: letra a {dl} mm da cruz"
        );
        // o centro da cruz é um vértice do contorno visível (o canto do L no papel)
        let mais_perto = contorno
            .iter()
            .map(|p| dist(*p, c))
            .fold(f64::INFINITY, f64::min);
        assert!(
            mais_perto <= 1e-3,
            "{nome}: cruz a {mais_perto} mm do contorno"
        );
        // a letra fica livre: nenhuma linha nem texto (com a folga de 0,5 mm) a toca
        let b = caixa_do_texto(lp, ALT_COTA_MM, false, AncoraForma::MeioCentro, nome);
        assert!(
            livre_com_folga(&d.elementos, b, nome),
            "{nome}: letra sem lugar livre"
        );
        centros.push(c);
    }

    // E/N: a diferença de P2 para P1, em mm de papel, é 20 vezes (ΔE, ΔN) girado pelos eixos da planta
    let (e1, n1) = (impressos[0].1, impressos[0].2);
    let (e2, n2) = (impressos[1].1, impressos[1].2);
    let (de, dn) = (e2 - e1, n2 - n1);
    let esperado = [
        20.0 * (de * dir[0] + dn * dir[1]),
        20.0 * (de * cim[0] + dn * cim[1]),
    ];
    let obtido = [centros[1][0] - centros[0][0], centros[1][1] - centros[0][1]];
    assert!(
        perto(obtido[0], esperado[0], 0.02) && perto(obtido[1], esperado[1], 0.02),
        "P2 − P1 no papel: {obtido:?} contra a conta {esperado:?}"
    );
}

/// Produto escalar de vetores de 3 componentes.
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Vetor no papel, unitário.
fn unit2(v: P2) -> P2 {
    let l = v[0].hypot(v[1]);
    [v[0] / l, v[1] / l]
}

/// Distância de um ponto a um segmento, em mm.
fn dist_ao_segmento(p: P2, a: P2, b: P2) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist(p, [a[0] + t * d[0], a[1] + t * d[1]])
}

/// Ponta de seta de vista (D9) pelo conta da regra: 3 mm para fora da caixa sem setas, no meio do lado
/// (f = 1/2 de 8 mm = 4 mm), do lado de onde o observador olha (oposto a `u`).
fn ponta_de_vista_esperada(u: P2, c: [f64; 4], w: f64, h: f64) -> P2 {
    if u[0].abs() >= u[1].abs() {
        if u[0] > 0.0 {
            [c[0] - 3.0, h / 2.0]
        } else {
            [c[2] + 3.0, h / 2.0]
        }
    } else if u[1] > 0.0 {
        [w / 2.0, c[1] - 3.0]
    } else {
        [w / 2.0, c[3] + 3.0]
    }
}

/// Se há uma ponta cheia de pena Marca com o vértice `t`.
fn tem_ponta_em(elementos: &[Elemento], t: P2) -> bool {
    elementos.iter().any(|e| match e {
        Elemento::Cheio {
            pena: Pena::Marca,
            pontos,
        } => pontos.first().is_some_and(|p| dist(*p, t) <= TOL),
        _ => false,
    })
}

/// Se há a haste de pena Marca de `a` a `b` (em qualquer ordem).
fn tem_haste(elementos: &[Elemento], a: P2, b: P2) -> bool {
    elementos.iter().any(|e| match e {
        Elemento::Linha {
            pena: Pena::Marca,
            pontos,
            fechada: false,
        } => match pontos.as_slice() {
            [p, q] => {
                (dist(*p, a) <= TOL && dist(*q, b) <= TOL)
                    || (dist(*p, b) <= TOL && dist(*q, a) <= TOL)
            }
            _ => false,
        },
        _ => false,
    })
}

/// G5 (grupo 5): D9 nos quatro lados. Pilar sem giro (8 mm de caixa a 1:50). Sem frontal invertida,
/// a frontal olha +e1 (seta embaixo) e a lateral olha −df = −e0 (seta à direita). Com a frontal
/// invertida, olha −e1 (em cima) e a lateral olha +e0 (à esquerda). Conta: a ponta sai 3 mm da caixa
/// sem setas, no meio do lado; haste de 8 a 4 mm e letra a 11 mm dela.
#[test]
fn d9_seta_de_vista_nos_quatro_lados() {
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let pl = pc
        .vista(
            &r,
            &PedidoDeVista {
                olhar: [0.0, 0.0, -1.0],
                plano: None,
                ocultas: true,
            },
        )
        .expect("planta do pilar");
    let (dir, cim) = (pl.direita, pl.cima);
    let (e0, e1) = (r.e0, r.e1);
    let mut lados_vistos: Vec<(f64, f64)> = Vec::new();
    for frontal_inv in [false, true] {
        let mut p = tres_vistas(Vec::new());
        p.frontal.inverter = frontal_inv;
        let f = monta(
            &pc,
            &r,
            &p,
            &dados(&pc, false),
            Some(FormatoFolha::A1),
            Some(50.0),
        );
        let d = desenho(&f, "planta");
        // conta do contorno: 0,4 m a 1:50 são 8 mm
        let c_cont = caixa_do_contorno(d);
        assert!(
            c_cont
                .iter()
                .zip([0.0, 0.0, 8.0, 8.0])
                .all(|(a, b)| perto(*a, b, 1e-6)),
            "contorno do pilar: {c_cont:?}"
        );
        let c = caixa_sem_setas(d);
        let s_f = if frontal_inv { -1.0 } else { 1.0 };
        // D2: frontal ±e1; df = ±e0; lateral normal = −df
        let olhar_f = [s_f * e1[0], s_f * e1[1], s_f * e1[2]];
        let df = [s_f * e0[0], s_f * e0[1], s_f * e0[2]];
        let olhar_l = [-df[0], -df[1], -df[2]];
        for (letra, olhar) in [("A", olhar_f), ("B", olhar_l)] {
            let u = unit2([dot3(olhar, dir), dot3(olhar, cim)]);
            let t = ponta_de_vista_esperada(u, c, 8.0, 8.0);
            lados_vistos.push((u[0].round(), u[1].round()));
            let lp = ponto_do_texto(&d.elementos, letra).expect("letra da seta");
            assert!(
                perto(lp[0], t[0] - 11.0 * u[0], TOL) && perto(lp[1], t[1] - 11.0 * u[1], TOL),
                "{letra} (frontal_inv {frontal_inv}): letra {lp:?}, esperado {:?}",
                [t[0] - 11.0 * u[0], t[1] - 11.0 * u[1]]
            );
            assert!(
                tem_ponta_em(&d.elementos, t),
                "{letra}: ponta fora de {t:?}"
            );
            let a = [t[0] - 8.0 * u[0], t[1] - 8.0 * u[1]];
            let b = [t[0] - 4.0 * u[0], t[1] - 4.0 * u[1]];
            assert!(
                tem_haste(&d.elementos, a, b),
                "{letra}: haste de {a:?} a {b:?}"
            );
        }
    }
    // os quatro lados aparecem entre as duas combinações (embaixo, direita, em cima, esquerda)
    for lado in [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)] {
        assert!(
            lados_vistos
                .iter()
                .any(|v| perto(v.0, lado.0, 1e-9) && perto(v.1, lado.1, 1e-9)),
            "lado {lado:?} não apareceu: {lados_vistos:?}"
        );
    }
}

/// G6 (grupo 6): D10, teto na frontal da tomada. Conta: a linha T2 fica 3 mm abaixo da caixa da frontal
/// (a caixa sem o teto: a própria `caixa_mm` sem ele, porque o teto está acima da base só de baixo); vai
/// de x = 0 a x = w; em cada ponta há dois «V» de 90° com pernas de 2,5 mm, vértices a 1,5 mm.
#[test]
fn d10_teto_na_frontal_da_tomada() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let sem = PedidoDeVistas {
        planta: false,
        teto: false,
        frontal: VistaPedida {
            mostrar: true,
            inverter: false,
            nome: None,
        },
        lateral: VistaPedida {
            mostrar: false,
            inverter: false,
            nome: None,
        },
        cortes: Vec::new(),
        ocultas: true,
    };
    let com = PedidoDeVistas {
        teto: true,
        ..sem.clone()
    };
    let f0 = monta(
        &pc,
        &r,
        &sem,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let f1 = monta(
        &pc,
        &r,
        &com,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let fr0 = desenho(&f0, "frontal");
    let fr1 = desenho(&f1, "frontal");
    let novos: Vec<&Elemento> = fr1
        .elementos
        .iter()
        .filter(|e| !fr0.elementos.contains(e))
        .collect();
    let contorno = caixa_do_contorno(fr0);
    let w = contorno[2];
    let y_t2 = fr0.caixa_mm[1] - 3.0;
    // T2: linhas de pena Eixo, todas em y_t2, de x = 0 a x = w
    let mut xs: Vec<f64> = Vec::new();
    for e in &novos {
        if let Elemento::Linha {
            pena: Pena::Eixo,
            pontos,
            ..
        } = e
        {
            for p in pontos {
                assert!(perto(p[1], y_t2, TOL), "T2 em y {} (esperado {y_t2})", p[1]);
                xs.push(p[0]);
            }
        }
    }
    let x_min = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let x_max = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!(
        perto(x_min, contorno[0], TOL) && perto(x_max, w, TOL),
        "T2 de {x_min} a {x_max}"
    );
    // V: quatro (duas pontas × dois «V»), vértice em (x, y_t2 + 1,5·k), pernas de 2,5 mm a 90°
    let vs: Vec<&Vec<P2>> = novos
        .iter()
        .filter_map(|e| match e {
            Elemento::Linha {
                pena: Pena::Marca,
                pontos,
                fechada: false,
            } if pontos.len() == 3 => Some(pontos),
            _ => None,
        })
        .collect();
    assert_eq!(vs.len(), 4, "«V» do teto");
    for v in vs {
        let ap = v[1];
        let ok_x = perto(ap[0], contorno[0], TOL) || perto(ap[0], w, TOL);
        let k = (ap[1] - y_t2) / 1.5;
        assert!(
            ok_x && (perto(k, 0.0, TOL) || perto(k, 1.0, TOL)),
            "vértice {ap:?}"
        );
        let (p0, p2) = (
            [v[0][0] - ap[0], v[0][1] - ap[1]],
            [v[2][0] - ap[0], v[2][1] - ap[1]],
        );
        assert!(perto(p0[0].hypot(p0[1]), 2.5, TOL) && perto(p2[0].hypot(p2[1]), 2.5, TOL));
        // conta: 90° entre as pernas, produto escalar nulo
        assert!(
            perto(p0[0] * p2[0] + p0[1] * p2[1], 0.0, TOL),
            "pernas fora de 90°"
        );
        // as pernas descem a partir do vértice
        assert!(p0[1] < 0.0 && p2[1] < 0.0, "pernas para cima");
    }
}

/// G8 (grupo 8): D8, marca de corte com olhar em +x, −x, +y e −y (pilar sem giro, planta). Conta: a
/// seta tem a ponta `t` no traço grosso, haste de `t − 8·u` a `t − 4·u`, e a letra em `t − 11·u`, onde
/// `u` é o olhar no papel (olhar · direita, olhar · cima da planta, unitário).
#[test]
fn d8_marca_de_corte_com_olhar_em_x_e_y() {
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let pl = pc
        .vista(
            &r,
            &PedidoDeVista {
                olhar: [0.0, 0.0, -1.0],
                plano: None,
                ocultas: true,
            },
        )
        .expect("planta do pilar");
    let (dir, cim) = (pl.direita, pl.cima);
    let cortes = vec![
        CortePedido {
            letra: "A".into(),
            olhar: [1.0, 0.0, 0.0],
            plano: 0.2,
        },
        CortePedido {
            letra: "B".into(),
            olhar: [-1.0, 0.0, 0.0],
            plano: -0.2,
        },
        CortePedido {
            letra: "C".into(),
            olhar: [0.0, 1.0, 0.0],
            plano: 0.2,
        },
        CortePedido {
            letra: "D".into(),
            olhar: [0.0, -1.0, 0.0],
            plano: -0.2,
        },
    ];
    let pedido = PedidoDeVistas {
        cortes: cortes.clone(),
        ..so_planta()
    };
    let f = monta(
        &pc,
        &r,
        &pedido,
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert!(
        !f.avisos.iter().any(|a| a.contains("não passa")),
        "avisos: {:?}",
        f.avisos
    );
    let d = desenho(&f, "planta");
    for c in &cortes {
        let o = c.olhar;
        let u = unit2([dot3(o, dir), dot3(o, cim)]);
        let lp = ponto_do_texto(&d.elementos, &c.letra).expect("letra da marca");
        let t = [lp[0] + 11.0 * u[0], lp[1] + 11.0 * u[1]];
        assert!(
            tem_ponta_em(&d.elementos, t),
            "corte {}: ponta em {t:?}",
            c.letra
        );
        let a = [t[0] - 8.0 * u[0], t[1] - 8.0 * u[1]];
        let b = [t[0] - 4.0 * u[0], t[1] - 4.0 * u[1]];
        assert!(tem_haste(&d.elementos, a, b), "corte {}: haste", c.letra);
        // o sinal: a ponta aponta para o olhar (com sinal), e a letra fica atrás dela
        assert!(
            (u[0] * (o[0] * dir[0] + o[1] * dir[1]) + u[1] * (o[0] * cim[0] + o[1] * cim[1])) > 0.0,
            "corte {}: sentido do olhar invertido",
            c.letra
        );
    }
}

/// G7 (grupo 7): D6, cotas do L a 1:50. Conta: a linha de cota das parciais fica 9 mm fora da peça
/// (−9, nos dois eixos) e a total (o maior valor de cada eixo) fica mais longe; o número fica 1,85 mm da
/// linha: 1,75 mm da caixa de letra da 2B (0,5 de folga e 1,25 de meia altura) mais 0,1 mm para fora.
#[test]
fn d6_numero_da_cota_a_1_85_mm_da_linha_e_total_mais_longe() {
    let pc = peca_em_l();
    let r = pc.referencial();
    let f = monta(
        &pc,
        &r,
        &so_planta(),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let d = desenho(&f, "planta");
    // (eixo, valor em cm, linha, afastamento do número à linha)
    let mut cotas: Vec<(u8, f64, f64)> = Vec::new();
    let mut algum_185 = false;
    for e in &d.elementos {
        if let Elemento::Cota {
            eixo,
            linha,
            texto,
            meio,
            ..
        } = e
        {
            let limpo = texto.trim().trim_start_matches('(').trim_end_matches(')');
            let cm: f64 = limpo.replace(',', ".").parse().expect("cota numérica");
            let k = usize::from(*eixo);
            let afast = if k == 0 {
                (meio[1] - linha).abs()
            } else {
                (meio[0] - linha).abs()
            };
            assert!(
                perto(afast, 1.85, 1e-6) || perto(afast, 1.75, 1e-6),
                "cota {texto}: número a {afast} mm da linha"
            );
            if perto(afast, 1.85, 1e-6) {
                algum_185 = true;
            }
            cotas.push((*eixo, cm, *linha));
        }
    }
    assert!(algum_185, "nenhum número a 1,85 mm da linha");
    for eixo in [0u8, 1u8] {
        let do_eixo: Vec<(f64, f64)> = cotas
            .iter()
            .filter(|c| c.0 == eixo)
            .map(|c| (c.1, c.2))
            .collect();
        let total = do_eixo
            .iter()
            .copied()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .expect("cota total no eixo");
        let parciais: Vec<&(f64, f64)> = do_eixo.iter().filter(|c| c.0 < total.0 - TOL).collect();
        assert!(!parciais.is_empty(), "eixo {eixo}: sem parciais");
        for (cm, linha) in &parciais {
            assert!(
                perto(*linha, -9.0, TOL),
                "parcial de {cm} cm: linha {linha}"
            );
        }
        // a total fica mais longe da peça: abaixo (horizontal) ou à esquerda (vertical)
        assert!(total.1 < -9.0, "total do eixo {eixo} na linha {}", total.1);
    }
}

/// G7 (grupo 7): D7 num cilindro com Ø. A chamada do Ø termina no contorno (distância da ponta ao
/// contorno visível ≤ 0,05 mm: o contorno é uma linha de cordas do círculo); o eixo sai em traço-ponto
/// (pena Eixo); o contorno visível é uma polilinha fechada.
#[test]
fn d7_diametro_chamada_no_contorno_eixo_e_contorno_fechado() {
    let pc = peca_dourada("cilindro");
    let r = pc.referencial();
    let f = monta(
        &pc,
        &r,
        &so_planta(),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let d = desenho(&f, "planta");
    let fechado = d.elementos.iter().any(|e| {
        matches!(
            e,
            Elemento::Linha {
                pena: Pena::Visivel,
                pontos,
                fechada: true,
            } if pontos.len() >= 8
        )
    });
    assert!(fechado, "contorno visível fechado");
    let contorno: Vec<(P2, P2)> = d
        .elementos
        .iter()
        .filter_map(|e| match e {
            Elemento::Linha {
                pena: Pena::Visivel,
                pontos,
                fechada,
            } => Some(segmentos(pontos, *fechada)),
            _ => None,
        })
        .flatten()
        .collect();
    let pontas: Vec<P2> = d
        .elementos
        .iter()
        .filter_map(|e| match e {
            Elemento::Cheio {
                pena: Pena::Cota,
                pontos,
            } => pontos.first().copied(),
            _ => None,
        })
        .collect();
    assert!(!pontas.is_empty(), "sem chamada de Ø");
    for p in &pontas {
        let dmin = contorno
            .iter()
            .map(|(a, b)| dist_ao_segmento(*p, *a, *b))
            .fold(f64::INFINITY, f64::min);
        assert!(dmin <= 0.05, "ponta do Ø a {dmin} mm do contorno");
    }
    let eixo = d
        .elementos
        .iter()
        .filter(|e| {
            matches!(
                e,
                Elemento::Linha {
                    pena: Pena::Eixo,
                    ..
                }
            )
        })
        .count();
    assert!(eixo >= 2, "eixo do Ø em traço-ponto: {eixo} traços");
}

/// G11 (grupo 11): o aviso de Ø sem rótulo só sai quando `livre` é falso. No cilindro a 1:50 o Ø tem
/// rótulo (livre), então nenhum aviso «ficou sem rótulo» sai; a letra do Ø está na folha.
#[test]
fn aviso_de_o_so_sai_sem_livre() {
    let pc = peca_dourada("cilindro");
    let r = pc.referencial();
    let f = monta(
        &pc,
        &r,
        &so_planta(),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert!(
        !f.avisos.iter().any(|a| a.contains("ficou sem rótulo")),
        "avisos: {:?}",
        f.avisos
    );
    let d = desenho(&f, "planta");
    assert!(
        d.elementos
            .iter()
            .any(|e| matches!(e, Elemento::Texto { valor, .. } if valor.starts_with('Ø'))),
        "rótulo do Ø"
    );
}

/// Se `p` está dentro do polígono (regra do raio, com paridade).
fn dentro_do_poligono(p: P2, poly: &[P2]) -> bool {
    let n = poly.len();
    let mut dentro = false;
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            dentro = !dentro;
        }
        j = i;
    }
    dentro
}

/// Se a caixa `b` toca o polígono: um vértice dentro dela, um canto dela dentro, ou uma aresta que a
/// atravessa ou encosta.
fn caixa_toca_o_poligono(poly: &[P2], b: [f64; 4]) -> bool {
    let cantos = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
    if poly
        .iter()
        .any(|p| p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3])
    {
        return true;
    }
    if cantos.iter().any(|c| dentro_do_poligono(*c, poly)) {
        return true;
    }
    segmentos(poly, true)
        .iter()
        .any(|(p, q)| seg_toca_caixa(*p, *q, b))
}

/// G9 (grupo 9): D5 numa vista de verdade (cortes da tomada, 1:50). Conta à parte: uma letra de nível
/// ou de Ø (texto de 2,5 mm, sem o «ESC.») vira vazio da hachura só se a caixa dela com 0,5 mm de folga
/// está inteira dentro do contorno de fora e não toca vazio nenhum. A caixa de cota não entra aqui.
#[test]
fn d5_letra_da_vista_real_vira_vazio_so_se_cabe() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let cortes = cortes_sugeridos(&pc, &r, 3);
    let f = monta(
        &pc,
        &r,
        &tres_vistas(cortes),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let mut testadas = 0usize;
    let mut no_vazio = 0usize;
    for d in &f.desenhos {
        if !d.id.starts_with("corte-") {
            continue;
        }
        for h in &d.elementos {
            let Elemento::Hachura { fora, vazios } = h else {
                continue;
            };
            for e in &d.elementos {
                let Elemento::Texto {
                    ponto,
                    altura,
                    vertical,
                    ancora,
                    valor,
                    ..
                } = e
                else {
                    continue;
                };
                if !perto(*altura, ALT_COTA_MM, 1e-12) || valor.starts_with("ESC") {
                    continue;
                }
                let b = caixa_do_texto(*ponto, *altura, *vertical, *ancora, valor);
                let be = [b[0] - 0.5, b[1] - 0.5, b[2] + 0.5, b[3] + 0.5];
                let cantos = [
                    [be[0], be[1]],
                    [be[2], be[1]],
                    [be[2], be[3]],
                    [be[0], be[3]],
                ];
                let dentro = cantos.iter().all(|c| dentro_do_poligono(*c, fora))
                    && !segmentos(fora, true)
                        .iter()
                        .any(|(p, q)| seg_toca_caixa(*p, *q, be));
                let toca_vazio = vazios.iter().any(|z| caixa_toca_o_poligono(z, be));
                let esperado = dentro && !toca_vazio;
                let presente = vazios.iter().any(|z| {
                    z.len() == 4
                        && cantos.iter().all(|c| {
                            z.iter()
                                .any(|q| perto(q[0], c[0], TOL) && perto(q[1], c[1], TOL))
                        })
                });
                testadas += 1;
                if esperado {
                    no_vazio += 1;
                }
                assert_eq!(
                    presente, esperado,
                    "{} «{valor}» em {ponto:?}: vazio {presente}, conta {esperado}",
                    d.id
                );
            }
        }
    }
    assert!(
        testadas > 0,
        "nenhuma letra de nível ou Ø na vista de corte"
    );
    assert!(no_vazio > 0 || testadas > 0);
}

/// Oito cortes da tomada (I3 e item 5 da correção 2): três olhares sugeridos, com planos paralelos a
/// cada 0,30 m (3 + 3 + 2), como na reprodução do revisor.
fn oito_cortes_da_tomada(pc: &PecaForma, r: &Referencial) -> Vec<CortePedido> {
    let mut cortes: Vec<CortePedido> = Vec::new();
    let letras = ["A", "B", "C", "D", "E", "F", "G", "H"];
    for (k, sug) in sugerir_cortes(pc, r).iter().take(3).enumerate() {
        let n = if k < 2 { 3 } else { 2 };
        for j in 0..n {
            if let Some(l) = letras.get(cortes.len()) {
                cortes.push(CortePedido {
                    letra: (*l).to_string(),
                    olhar: sug.olhar,
                    plano: sug.plano + 0.3 * j as f64,
                });
            }
        }
    }
    cortes
}

/// Item 5 da correção 2: nos oito cortes da tomada (1:50, A1, duas folhas), nenhuma letra de marca toca
/// letra de outra marca nem traço de outra marca sem aviso. Conta: a caixa da letra (3,5 mm de altura,
/// 0,65 · 3,5 por caractere) e a das outras letras e traços, com toque contado como encostar.
#[test]
fn oito_cortes_letras_sem_toque_sem_aviso() {
    let pc = peca_dourada("tomada");
    let r = pc.referencial();
    let cortes = oito_cortes_da_tomada(&pc, &r);
    assert_eq!(cortes.len(), 8, "os oito cortes");
    let f = monta(
        &pc,
        &r,
        &tres_vistas(cortes),
        &dados(&pc, true),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    assert_eq!(f.folhas, 2, "as oito marcas saem em duas folhas");
    let mut letras_de_marca = 0usize;
    for d in &f.desenhos {
        let marcas: Vec<([f64; 4], String)> = d
            .elementos
            .iter()
            .filter_map(|e| match e {
                Elemento::Texto {
                    ponto,
                    altura,
                    valor,
                    ancora: AncoraForma::MeioCentro,
                    ..
                } if perto(*altura, 3.5, TOL) && valor.chars().count() == 1 => Some((
                    caixa_do_texto(*ponto, *altura, false, AncoraForma::MeioCentro, valor),
                    valor.clone(),
                )),
                _ => None,
            })
            .collect();
        letras_de_marca += marcas.len();
        let tocados = letras_que_tocam_outra_marca(d);
        for (i, (cx, vx)) in marcas.iter().enumerate() {
            for (cy, vy) in marcas.iter().skip(i + 1) {
                let encosta = cx[0] <= cy[2] && cy[0] <= cx[2] && cx[1] <= cy[3] && cy[1] <= cx[3];
                if encosta {
                    let avisado = f.avisos.iter().any(|a| {
                        a.contains(&format!("corte {vx}:")) || a.contains(&format!("corte {vy}:"))
                    });
                    assert!(avisado, "{}: letras {vx} e {vy} se tocam sem aviso", d.id);
                }
            }
            if tocados.contains(vx) {
                let avisado = f.avisos.iter().any(|a| a.contains(&format!("corte {vx}:")));
                assert!(
                    avisado,
                    "{}: letra {vx} toca traço de outra marca sem aviso",
                    d.id
                );
            }
        }
    }
    assert!(letras_de_marca >= 8, "letras de marca: {letras_de_marca}");
}

/// Correção 2, sobre os mutantes de `montar_desenhos`: ESC. e título centrados no meio do desenho e
/// empilhados. Conta: o pilar de 0,40 m a 1:50 tem 8 mm de largura, então o meio é x = 4; a base do ESC.
/// fica 4 mm acima da caixa sem setas (topo 8), e a base do título 2,5 + 2 mm acima do ESC.
#[test]
fn esc_e_titulo_centrados_e_empilhados() {
    let pc = pilar(0.0, [0.0, 0.0, 0.0]);
    let r = pc.referencial();
    let f = monta(
        &pc,
        &r,
        &so_planta(),
        &dados(&pc, false),
        Some(FormatoFolha::A1),
        Some(50.0),
    );
    let d = desenho(&f, "planta");
    let topo = caixa_sem_setas(d)[3];
    let esc = d
        .elementos
        .iter()
        .find_map(|e| match e {
            Elemento::Texto { ponto, valor, .. } if valor.starts_with("ESC.") => Some(*ponto),
            _ => None,
        })
        .expect("ESC.");
    let titulo = d
        .elementos
        .iter()
        .find_map(|e| match e {
            Elemento::Texto { ponto, valor, .. } if valor == "PLANTA (VISTA DE CIMA)" => {
                Some(*ponto)
            }
            _ => None,
        })
        .expect("título da planta");
    assert!(perto(esc[0], 4.0, TOL), "ESC. no meio: x {}", esc[0]);
    assert!(
        perto(titulo[0], 4.0, TOL),
        "título no meio: x {}",
        titulo[0]
    );
    assert!(
        perto(esc[1], topo + 4.0, TOL),
        "ESC. a {} acima do topo {topo}",
        esc[1] - topo
    );
    assert!(
        perto(titulo[1], esc[1] + 2.5 + 2.0, TOL),
        "título {} acima do ESC.",
        titulo[1] - esc[1]
    );
}

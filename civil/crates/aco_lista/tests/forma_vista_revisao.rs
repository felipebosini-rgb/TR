//! Rodada 4 da vista da peça (contrato-4, achados B1, B2, I1 e I3 da revisão do opus-reviewer):
//! T-A sapata de divisa à mão; T-B varredura de cortes da tomada (um teste por eixo, com a área pela
//! soma dos triângulos); T-C lado alto pela conta independente de `prototipo/lado.py`; T-D entrada
//! com face de sentido trocado; T-H tempo de peças grandes (ignorado; rodar em release com
//! `--ignored`).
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

use std::collections::HashMap;
use std::time::Instant;

use aco_lista::forma_vista::{
    MalhaForma, PecaForma, PedidoDeVista, Referencial, SuperficieFace, VistaDaPeca,
};
use ajuda::{Seg, malha_de};
use forma_vista_comum as comum;

/// Referencial identidade (X, Y e Z da peça).
fn identidade() -> Referencial {
    Referencial {
        e0: [1.0, 0.0, 0.0],
        e1: [0.0, 1.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        frente: None,
    }
}

fn produto(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cruz(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unitaria(a: [f64; 3]) -> [f64; 3] {
    let m = produto(a, a).sqrt();
    [a[0] / m, a[1] / m, a[2] / m]
}

/// Dois segmentos são o mesmo quando as pontas batem uma a uma (em qualquer ordem), a `tol`.
fn seg_bate(s: &Seg, t: &Seg, tol: f64) -> bool {
    let perto = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).abs() <= tol && (p[1] - q[1]).abs() <= tol;
    (perto(s[0], t[0]) && perto(s[1], t[1])) || (perto(s[0], t[1]) && perto(s[1], t[0]))
}

/// Confere o conjunto de segmentos da vista contra o esperado à mão: mesma quantidade e, nos dois
/// sentidos, cada segmento tem par a `tol` por coordenada.
fn conjunto_bate(nome: &str, nossos: &[Seg], esperados: &[Seg], tol: f64) {
    assert_eq!(
        nossos.len(),
        esperados.len(),
        "{nome}: quantidade (nossos {nossos:?}, esperados {esperados:?})"
    );
    for s in nossos {
        assert!(
            esperados.iter().any(|t| seg_bate(s, t, tol)),
            "{nome}: {s:?} não está no esperado"
        );
    }
    for t in esperados {
        assert!(
            nossos.iter().any(|s| seg_bate(s, t, tol)),
            "{nome}: {t:?} falta na saída"
        );
    }
}

/// Caixa `lo..hi` com doze triângulos (duas por face), normais para fora. A ordem dos vértices é a
/// mesma de `regras`: 0..4 em z0 e 4..8 em z1.
fn caixa(lo: [f64; 3], hi: [f64; 3]) -> MalhaForma {
    let x_alto = [false, true, true, false, false, true, true, false];
    let y_alto = [false, false, true, true, false, false, true, true];
    let z_alto = [false, false, false, false, true, true, true, true];
    let vertices: Vec<[f64; 3]> = (0..8usize)
        .map(|k| {
            [
                if x_alto[k] { hi[0] } else { lo[0] },
                if y_alto[k] { hi[1] } else { lo[1] },
                if z_alto[k] { hi[2] } else { lo[2] },
            ]
        })
        .collect();
    type Face = ([[usize; 3]; 2], [f64; 3], [f64; 3]);
    let faces: [Face; 6] = [
        ([[0, 2, 1], [0, 3, 2]], lo, [0.0, 0.0, -1.0]),
        (
            [[4, 5, 6], [4, 6, 7]],
            [lo[0], lo[1], hi[2]],
            [0.0, 0.0, 1.0],
        ),
        ([[0, 1, 5], [0, 5, 4]], lo, [0.0, -1.0, 0.0]),
        (
            [[3, 7, 6], [3, 6, 2]],
            [lo[0], hi[1], lo[2]],
            [0.0, 1.0, 0.0],
        ),
        ([[0, 4, 7], [0, 7, 3]], lo, [-1.0, 0.0, 0.0]),
        (
            [[1, 2, 6], [1, 6, 5]],
            [hi[0], lo[1], lo[2]],
            [1.0, 0.0, 0.0],
        ),
    ];
    let mut m = MalhaForma {
        vertices,
        triangulos: Vec::new(),
        face_do_triangulo: Vec::new(),
        superficies: Vec::new(),
    };
    for (k, (tris, ponto, normal)) in faces.iter().enumerate() {
        m.superficies.push(SuperficieFace::Plano {
            ponto: *ponto,
            normal: *normal,
        });
        for t in tris {
            m.triangulos.push(*t);
            m.face_do_triangulo.push(k);
        }
    }
    m
}

// ---------------------------------------------------------------------------------------------
// T-A: sapata de divisa, esperado à mão (não do dourado)
// ---------------------------------------------------------------------------------------------

/// Base 3×3×1 com pedestal 1×1×2 rente à frente (x de 1 a 2), olhando de frente (+Y, cima Z). A
/// aresta escondida atrás do pedestal, (1;1)-(2;1), tem de sair tracejada e a faixa cheia (1;1)-(2;1)
/// não pode aparecer. Visíveis (u = X, v = Z): 8 segmentos. Folga 1,5e-5 por coordenada.
#[test]
fn t_a_sapata_divisa_frente_a_mao() {
    let arq = comum::carregar("sapata_divisa");
    let pc = PecaForma::nova(&malha_de(&arq)).expect("malha da sapata");
    let v = pc
        .vista(
            &identidade(),
            &PedidoDeVista {
                olhar: [0.0, 1.0, 0.0],
                plano: None,
                ocultas: true,
            },
        )
        .expect("vista da frente");
    let visiveis_esperados: [Seg; 8] = [
        [[0.0, 0.0], [0.0, 1.0]],
        [[0.0, 0.0], [3.0, 0.0]],
        [[0.0, 1.0], [1.0, 1.0]],
        [[1.0, 1.0], [1.0, 3.0]],
        [[1.0, 3.0], [2.0, 3.0]],
        [[2.0, 1.0], [2.0, 3.0]],
        [[2.0, 1.0], [3.0, 1.0]],
        [[3.0, 0.0], [3.0, 1.0]],
    ];
    conjunto_bate("sapata: visíveis", &v.visiveis, &visiveis_esperados, 1.5e-5);
    conjunto_bate(
        "sapata: ocultas",
        &v.ocultas,
        &[[[1.0, 1.0], [2.0, 1.0]]],
        1.5e-5,
    );
}

// ---------------------------------------------------------------------------------------------
// T-B: varredura de cortes da tomada (cotas inteiras em cm)
// ---------------------------------------------------------------------------------------------

/// Área da seção pela soma dos triângulos, sem laço nem grade (`area_direta` de `testes.py`). `m`
/// está nas coordenadas do arquivo, e o plano `p` também; devolve `(área, menor |h| dos vértices)`.
fn area_direta(m: &MalhaForma, d: [f64; 3], p: f64) -> (f64, f64) {
    let auxiliar = if d[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let x = unitaria(cruz(d, auxiliar));
    let y = cruz(d, x);
    let n = m.vertices.len() as f64;
    let mut c = [0.0_f64; 3];
    for v in &m.vertices {
        for (k, ck) in c.iter_mut().enumerate() {
            *ck += v[k] / n;
        }
    }
    let h: Vec<f64> = m.vertices.iter().map(|v| produto(*v, d) - p).collect();
    let xy: Vec<[f64; 2]> = m
        .vertices
        .iter()
        .map(|v| {
            let w = [v[0] - c[0], v[1] - c[1], v[2] - c[2]];
            [produto(w, x), produto(w, y)]
        })
        .collect();
    let menor = h.iter().fold(f64::INFINITY, |a, b| a.min(b.abs()));
    let mut s = 0.0_f64;
    for t in &m.triangulos {
        let pos = [h[t[0]] > 0.0, h[t[1]] > 0.0, h[t[2]] > 0.0];
        if pos.iter().all(|&b| b) || pos.iter().all(|&b| !b) {
            continue;
        }
        let mut e: [Option<[f64; 2]>; 2] = [None, None];
        for i in 0..3 {
            let j = (i + 1) % 3;
            if pos[i] != pos[j] {
                let (a, b) = (t[i], t[j]);
                let f = h[a] / (h[a] - h[b]);
                let p0 = xy[a];
                let p1 = xy[b];
                let ponto = [p0[0] + (p1[0] - p0[0]) * f, p0[1] + (p1[1] - p0[1]) * f];
                e[usize::from(pos[i])] = Some(ponto);
            }
        }
        if let [Some(f), Some(tt)] = e {
            s += (tt[0] * f[1] - tt[1] * f[0]) / 2.0;
        }
    }
    (s.abs(), menor)
}

/// Faixa de cotas `h = vértice · olhar`, em cm inteiros: de `ceil(min·100)` a `floor(max·100)`.
fn faixa_do_olhar(m: &MalhaForma, olhar: [f64; 3]) -> (f64, f64) {
    let hs = m
        .vertices
        .iter()
        .map(|v| v[0] * olhar[0] + v[1] * olhar[1] + v[2] * olhar[2]);
    let hmin = hs.clone().fold(f64::INFINITY, f64::min);
    let hmax = hs.fold(f64::NEG_INFINITY, f64::max);
    (hmin, hmax)
}

/// Varre os cortes do eixo `olhar` (0 = X, 1 = Y, 2 = Z com olhar -Z) em todas as cotas inteiras em
/// cm da faixa da própria peça, e confere cada um: sem erro, e a área do corte bate com a soma dos
/// triângulos a 1e-4 m² (a comparação de área fica de fora se algum vértice está a menos de 1e-5 do
/// plano). Cortes estritamente dentro da peça (1 cm dentro das pontas) têm área > 0.01 m², e a maior
/// diferença tem de ser > 0 (senão a varredura não comparou nada).
fn varre_cortes(eixo: usize) {
    let arq = comum::carregar("tomada");
    let m = malha_de(&arq);
    let pc = PecaForma::nova(&m).expect("malha da tomada");
    let mut olhar = [0.0_f64; 3];
    olhar[eixo] = if eixo == 2 { -1.0 } else { 1.0 };
    let (hmin, hmax) = faixa_do_olhar(&m, olhar);
    let de = (hmin * 100.0).ceil() as i64;
    let ate = (hmax * 100.0).floor() as i64;
    let mut erros: Vec<String> = Vec::new();
    let mut maior_area = 0.0_f64;
    let mut cortes = 0usize;
    let mut internos = 0usize;
    for cm in de..=ate {
        let p = cm as f64 / 100.0;
        let interno = p > hmin + 0.01 && p < hmax - 0.01;
        if interno {
            internos += 1;
        }
        let pedido = PedidoDeVista {
            olhar,
            plano: Some(pc.plano_local(olhar, p).expect("olhar e plano válidos")),
            ocultas: false,
        };
        cortes += 1;
        let v = match pc.vista(&identidade(), &pedido) {
            Ok(v) => v,
            Err(e) => {
                erros.push(format!("cm {cm}: {e}"));
                continue;
            }
        };
        let Some(area) = v.area_m2 else {
            erros.push(format!("cm {cm}: corte sem área"));
            continue;
        };
        if interno && area <= 0.01 {
            erros.push(format!(
                "cm {cm}: corte por dentro da peça com área {area} m²"
            ));
        }
        let (direta, menor) = area_direta(&m, olhar, p);
        if menor >= 1e-5 {
            let diferenca = (area - direta).abs();
            maior_area = maior_area.max(diferenca);
            if diferenca > 1e-4 {
                erros.push(format!("cm {cm}: área {area} contra {direta}"));
            }
        }
    }
    assert!(
        erros.is_empty(),
        "eixo {eixo}: {} de {cortes} cortes falharam, os primeiros: {:?}",
        erros.len(),
        &erros[..erros.len().min(5)]
    );
    assert!(
        maior_area > 0.0,
        "eixo {eixo}: nenhum corte foi comparado com a soma dos triângulos"
    );
    eprintln!(
        "tomada eixo {eixo}: {cortes} cortes ({internos} por dentro), maior diferença de área {maior_area:e} m²"
    );
}

#[test]
fn t_b_varredura_de_cortes_da_tomada_x() {
    varre_cortes(0);
}

#[test]
fn t_b_varredura_de_cortes_da_tomada_y() {
    varre_cortes(1);
}

#[test]
fn t_b_varredura_de_cortes_da_tomada_z() {
    varre_cortes(2);
}

// ---------------------------------------------------------------------------------------------
// T-C: lado alto pela conta independente (`prototipo/lado.py`)
// ---------------------------------------------------------------------------------------------

/// Profundidade mínima de um ponto da malha em torno de `q` (2D), como `z` de `lado.py`: menor
/// profundidade entre os triângulos que cobrem `q`, interpolada; `1e9` se nenhum cobre.
fn profundidade_em(tri: &[[[f64; 3]; 3]], q: [f64; 2]) -> f64 {
    let mut melhor = f64::INFINITY;
    for t in tri {
        let ar =
            (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]);
        if ar.abs() <= 1e-9 {
            continue;
        }
        let mut w = [0.0_f64; 3];
        for (j, wj) in w.iter_mut().enumerate() {
            let p0 = t[(j + 1) % 3];
            let p1 = t[(j + 2) % 3];
            *wj = ((p1[0] - p0[0]) * (q[1] - p0[1]) - (p1[1] - p0[1]) * (q[0] - p0[0])) / ar;
        }
        if w.iter().all(|&x| x >= -1e-9) {
            let z: f64 = (0..3).map(|j| w[j] * t[j][2]).sum();
            melhor = melhor.min(z);
        }
    }
    melhor
}

/// Lado de uma linha pela conta independente: `+1`/`-1` se os três pontos ao longo da linha dão o
/// mesmo sinal (com 0,06 de folga na profundidade), `0` se não.
fn lado_independente(tri: &[[[f64; 3]; 3]], a: [f64; 2], b: [f64; 2]) -> i8 {
    const RH: f64 = 8e-4;
    const FOLGA: f64 = 0.06;
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy);
    let m = [-dy / l * RH, dx / l * RH];
    let mut s = [0_i8; 3];
    for (k, t) in [0.23, 0.5, 0.81].iter().enumerate() {
        let p = [a[0] + dx * t, a[1] + dy * t];
        let x = profundidade_em(tri, [p[0] - m[0], p[1] - m[1]])
            - profundidade_em(tri, [p[0] + m[0], p[1] + m[1]]);
        s[k] = if x.abs() < FOLGA {
            0
        } else if x > 0.0 {
            1
        } else {
            -1
        };
    }
    if s[0] == s[1] && s[1] == s[2] {
        s[0]
    } else {
        0
    }
}

/// Para uma peça e um olhar, compara o lado alto de cada linha com a conta independente. Devolve
/// `(linhas com lado decidido, linhas com lado contrário)`.
fn confere_lado(
    nome: &str,
    olhar: [f64; 3],
    e: &Referencial,
    m: &MalhaForma,
    pc: &PecaForma,
) -> (usize, usize) {
    let v: VistaDaPeca = pc
        .vista(
            e,
            &PedidoDeVista {
                olhar,
                plano: None,
                ocultas: true,
            },
        )
        .expect("vista para o lado alto");
    // Base da vista (V1): `direita = d × cima`, cima = e1 na vertical e Z no resto.
    let d = unitaria(olhar);
    let cima = if d[2].abs() > 0.99 {
        e.e1
    } else {
        [0.0, 0.0, 1.0]
    };
    let r = unitaria(cruz(d, cima));
    let u = cruz(r, d);
    let tri: Vec<[[f64; 3]; 3]> = m
        .triangulos
        .iter()
        .map(|t| {
            let p = |i: usize| {
                let q = m.vertices[t[i]];
                [produto(q, r), produto(q, u), produto(q, d)]
            };
            [p(0), p(1), p(2)]
        })
        .collect();
    let mut decididas = 0usize;
    let mut contrarias = 0usize;
    for l in &v.linhas {
        let (a, b) = (l.a, l.b);
        let comprimento = (b[0] - a[0]).hypot(b[1] - a[1]);
        if comprimento < 0.02 {
            continue;
        }
        let s = lado_independente(&tri, a, b);
        if s != 0 {
            decididas += 1;
            if s != l.alto {
                contrarias += 1;
                eprintln!("{nome}: linha {a:?}-{b:?} alto {} contra {s}", l.alto);
            }
        }
    }
    (decididas, contrarias)
}

/// 15 peças, 4 vistas (planta, frente, lateral, oblíqua); sem `tomada` lateral nem `furo_obliquo_cruz`
/// lateral (duas linhas a menos de 0,2 mm). Nenhuma linha decidida pode ter sinal contrário.
#[test]
fn t_c_lado_alto_pela_conta_independente() {
    let pecas = [
        "tomada",
        "ancora",
        "caixa",
        "caixa_furo",
        "caixa_furo_cego",
        "cilindro",
        "cilindro_cone",
        "cilindro_cone_apice",
        "duas_caixas",
        "rampa_10",
        "retangulo_arredondado",
        "sapata_divisa",
        "ilha_no_vazio",
        "chanfro",
        "furo_obliquo_cruz",
    ];
    let mut total = 0usize;
    let mut contrarias_total = 0usize;
    for nome in pecas {
        let arq = comum::carregar(nome);
        let m = malha_de(&arq);
        let pc = PecaForma::nova(&m).expect("malha da peça");
        let e = pc.referencial();
        let mut vistas: Vec<(&str, [f64; 3])> = vec![
            ("planta", [0.0, 0.0, -1.0]),
            ("frente", e.e1),
            ("obl2", [0.6, 0.64, -0.48]),
        ];
        if !(nome == "tomada" || nome == "furo_obliquo_cruz") {
            vistas.push(("lateral", [-e.e0[0], -e.e0[1], -e.e0[2]]));
        }
        for (vista, olhar) in vistas {
            let (decididas, contrarias) =
                confere_lado(&format!("{nome} {vista}"), olhar, &e, &m, &pc);
            total += decididas;
            contrarias_total += contrarias;
            if contrarias > 0 {
                eprintln!("{nome} {vista}: {contrarias} linhas com lado contrário");
            }
        }
    }
    eprintln!("lado alto: {total} linhas decididas, {contrarias_total} contrárias");
    // Piso de 80 % do total medido na rodada 5 (1720 linhas decididas). Se a conta cair abaixo
    // disso, o teste perdeu linhas que antes eram decididas.
    const PISO_DECIDIDAS: usize = 1376;
    assert!(
        total >= PISO_DECIDIDAS,
        "linhas decididas pela conta independente: {total}, piso {PISO_DECIDIDAS}"
    );
    assert_eq!(
        contrarias_total, 0,
        "linhas com lado alto contrário à conta independente"
    );
}

// ---------------------------------------------------------------------------------------------
// T-D: face de sentido trocado é erro
// ---------------------------------------------------------------------------------------------

/// `canto_virado.txt` (retangulo_arredondado com um canto curvo invertido) tem de dar o erro de
/// faces em sentidos misturados. Também uma caixa com a face de cima virada.
#[test]
fn t_d_face_com_sentido_trocado_e_erro() {
    let texto = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/dados/forma_vista/erro/canto_virado.txt"
    ))
    .expect("arquivo canto_virado.txt");
    let arq = comum::ler(&texto).expect("leitura do canto virado");
    let erro = PecaForma::nova(&malha_de(&arq)).expect_err("canto virado tem de ser recusado");
    let texto_erro = erro.to_string();
    assert!(
        texto_erro.contains("faces em sentidos misturados"),
        "mensagem: {texto_erro}"
    );
    assert!(texto_erro.contains("48 arestas"), "mensagem: {texto_erro}");

    let mut m = caixa([0.0; 3], [1.0; 3]);
    // Os dois triângulos da face z0 (índices 0 e 1) viram para dentro.
    for t in m.triangulos.iter_mut().take(2) {
        t.swap(1, 2);
    }
    let erro = PecaForma::nova(&m).expect_err("caixa com face virada tem de ser recusada");
    assert!(
        erro.to_string().contains("faces em sentidos misturados"),
        "caixa com face virada: {erro}"
    );
}

// ---------------------------------------------------------------------------------------------
// T-H: tempo de peças grandes (ignorado; rodar em release)
// ---------------------------------------------------------------------------------------------

/// Ponto de malha com coordenadas em micrômetros como chave, para soldar os vértices (vértices de
/// mesma posição viram um só, com o mesmo índice).
#[derive(Default)]
struct Malha {
    v: Vec<[f64; 3]>,
    t: Vec<[usize; 3]>,
    f: Vec<usize>,
    s: Vec<SuperficieFace>,
    chave: HashMap<[i64; 3], usize>,
}

impl Malha {
    fn p(&mut self, x: f64, y: f64, z: f64) -> usize {
        let c = [
            (x * 1e6).round() as i64,
            (y * 1e6).round() as i64,
            (z * 1e6).round() as i64,
        ];
        if let Some(&i) = self.chave.get(&c) {
            return i;
        }
        self.v.push([x, y, z]);
        self.chave.insert(c, self.v.len() - 1);
        self.v.len() - 1
    }
    fn plano(&mut self, ponto: [f64; 3], normal: [f64; 3]) -> usize {
        self.s.push(SuperficieFace::Plano { ponto, normal });
        self.s.len() - 1
    }
    fn quad(&mut self, a: usize, b: usize, c: usize, d: usize, f: usize) {
        for t in [[a, b, c], [a, c, d]] {
            self.t.push(t);
            self.f.push(f);
        }
    }
    fn tri(&mut self, a: usize, b: usize, c: usize, f: usize) {
        self.t.push([a, b, c]);
        self.f.push(f);
    }
    fn fim(self) -> MalhaForma {
        MalhaForma {
            vertices: self.v,
            triangulos: self.t,
            face_do_triangulo: self.f,
            superficies: self.s,
        }
    }
}

/// Laje nervurada: `n × n` cubetas abertas embaixo, com a capa de `capa` no topo.
fn nervurada(n: usize, passo: f64, nerv: f64, h: f64, capa: f64) -> MalhaForma {
    let mut m = Malha::default();
    let l = passo * n as f64;
    let fb = m.plano([0.0; 3], [0.0, 0.0, -1.0]);
    let ft = m.plano([0.0, 0.0, h], [0.0, 0.0, 1.0]);
    let (a, b, c, d) = (
        m.p(0.0, 0.0, h),
        m.p(l, 0.0, h),
        m.p(l, l, h),
        m.p(0.0, l, h),
    );
    m.quad(a, b, c, d, ft);
    for i in 0..n {
        for j in 0..n {
            let (x, y) = (i as f64 * passo, j as f64 * passo);
            let g = nerv / 2.0;
            let o = [
                m.p(x, y, 0.0),
                m.p(x + passo, y, 0.0),
                m.p(x + passo, y + passo, 0.0),
                m.p(x, y + passo, 0.0),
            ];
            let q = [
                (x + g, y + g),
                (x + passo - g, y + g),
                (x + passo - g, y + passo - g),
                (x + g, y + passo - g),
            ];
            let e: Vec<usize> = q.iter().map(|q| m.p(q.0, q.1, 0.0)).collect();
            let w: Vec<usize> = q.iter().map(|q| m.p(q.0, q.1, h - capa)).collect();
            for k in 0..4 {
                let z = (k + 1) % 4;
                m.quad(o[z], o[k], e[k], e[z], fb);
                let nn = [
                    [0.0, 1.0, 0.0],
                    [-1.0, 0.0, 0.0],
                    [0.0, -1.0, 0.0],
                    [1.0, 0.0, 0.0],
                ][k];
                let f = m.plano([q[k].0, q[k].1, 0.0], nn);
                m.quad(e[z], e[k], w[k], w[z], f);
            }
            let f = m.plano([0.0, 0.0, h - capa], [0.0, 0.0, -1.0]);
            m.quad(w[3], w[2], w[1], w[0], f);
        }
    }
    let cs = [(0.0, 0.0), (l, 0.0), (l, l), (0.0, l)];
    for (k, nn) in [
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [-1.0, 0.0, 0.0],
    ]
    .into_iter()
    .enumerate()
    {
        let f = m.plano([cs[k].0, cs[k].1, 0.0], nn);
        let z = cs[(k + 1) % 4];
        let top = [a, b, c, d];
        for i in 0..n {
            let u = i as f64 / n as f64;
            let w = (i + 1) as f64 / n as f64;
            let p = m.p(
                cs[k].0 + (z.0 - cs[k].0) * u,
                cs[k].1 + (z.1 - cs[k].1) * u,
                0.0,
            );
            let q = m.p(
                cs[k].0 + (z.0 - cs[k].0) * w,
                cs[k].1 + (z.1 - cs[k].1) * w,
                0.0,
            );
            m.tri(p, q, top[(k + 1) % 4], f);
            if i == 0 {
                m.tri(p, top[(k + 1) % 4], top[k], f);
            }
        }
    }
    m.fim()
}

/// Placa com `n × n` furos redondos de `nl` lados, de altura `h`.
fn furada(n: usize, nl: usize, passo: f64, r: f64, h: f64) -> MalhaForma {
    let mut m = Malha::default();
    let l = passo * n as f64;
    let fb = m.plano([0.0; 3], [0.0, 0.0, -1.0]);
    let ft = m.plano([0.0, 0.0, h], [0.0, 0.0, 1.0]);
    let an = |k: usize| {
        std::f64::consts::TAU * (k % nl) as f64 / nl as f64 + std::f64::consts::FRAC_PI_4
    };
    let g = passo / 2.0;
    let co = [(g, g), (-g, g), (-g, -g), (g, -g)];
    for i in 0..n {
        for j in 0..n {
            let (cx, cy) = ((i as f64 + 0.5) * passo, (j as f64 + 0.5) * passo);
            m.s.push(SuperficieFace::Cone {
                centro: [cx, cy, 0.0],
                eixo: [0.0, 0.0, 1.0],
                raio: r,
                seno_semi: 0.0,
                cos_semi: 1.0,
            });
            let fc = m.s.len() - 1;
            for (z, f, topo) in [(0.0, fb, false), (h, ft, true)] {
                for k in 0..nl {
                    let q = (k * 4) / nl;
                    let a = m.p(cx + r * an(k).cos(), cy + r * an(k).sin(), z);
                    let b = m.p(cx + r * an(k + 1).cos(), cy + r * an(k + 1).sin(), z);
                    let c = m.p(cx + co[q].0, cy + co[q].1, z);
                    let c = if (k * 4) % nl < nl / 2 {
                        c
                    } else {
                        m.p(cx + co[(q + 1) % 4].0, cy + co[(q + 1) % 4].1, z)
                    };
                    if topo {
                        m.tri(a, c, b, f);
                    } else {
                        m.tri(a, b, c, f);
                    }
                    if (k * 4) % nl == nl / 2 - 4 || ((k * 4) % nl + 4 == nl / 2) {
                        let c1 = m.p(cx + co[q].0, cy + co[q].1, z);
                        let c2 = m.p(cx + co[(q + 1) % 4].0, cy + co[(q + 1) % 4].1, z);
                        if topo {
                            m.tri(b, c1, c2, f);
                        } else {
                            m.tri(b, c2, c1, f);
                        }
                    }
                }
            }
            for k in 0..nl {
                let ponto = |m: &mut Malha, k: usize, z: f64| {
                    m.p(cx + r * an(k).cos(), cy + r * an(k).sin(), z)
                };
                let a = ponto(&mut m, k, 0.0);
                let b = ponto(&mut m, k + 1, 0.0);
                let c = ponto(&mut m, k + 1, h);
                let d = ponto(&mut m, k, h);
                m.quad(b, a, d, c, fc);
            }
        }
    }
    let cs = [(0.0, 0.0), (l, 0.0), (l, l), (0.0, l)];
    for (k, nn) in [
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [-1.0, 0.0, 0.0],
    ]
    .into_iter()
    .enumerate()
    {
        let f = m.plano([cs[k].0, cs[k].1, 0.0], nn);
        let z = cs[(k + 1) % 4];
        for i in 0..n {
            let e = |m: &mut Malha, i: usize, hh: f64| {
                let u = i as f64 / n as f64;
                m.p(
                    cs[k].0 + (z.0 - cs[k].0) * u,
                    cs[k].1 + (z.1 - cs[k].1) * u,
                    hh,
                )
            };
            let a = e(&mut m, i, 0.0);
            let b = e(&mut m, i + 1, 0.0);
            let c = e(&mut m, i + 1, h);
            let d = e(&mut m, i, h);
            m.quad(a, b, c, d, f);
        }
    }
    m.fim()
}

/// Vista oblíqua e corte horizontal (z = -0,15, olhando para baixo) de uma peça grande: cada um tem
/// de sair em menos de 5 s em release.
fn tempo_de(nome: &str, m: &MalhaForma, corte_em: f64) {
    let t = Instant::now();
    let pc = PecaForma::nova(m).expect("malha grande");
    let nova = t.elapsed().as_secs_f64();
    let r = pc.referencial();
    let t = Instant::now();
    let obl = pc
        .vista(
            &r,
            &PedidoDeVista {
                olhar: [0.6, 0.64, -0.48],
                plano: None,
                ocultas: true,
            },
        )
        .expect("vista oblíqua");
    let t_obl = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let corte = pc
        .vista(
            &r,
            &PedidoDeVista {
                olhar: [0.0, 0.0, -1.0],
                plano: Some(pc.plano_local([0.0, 0.0, -1.0], corte_em).expect("plano")),
                ocultas: false,
            },
        )
        .expect("corte horizontal");
    let t_corte = t.elapsed().as_secs_f64();
    eprintln!(
        "{nome}: {} triângulos, nova {nova:.3} s, oblíqua {t_obl:.3} s ({} visíveis), corte z={corte_em} {t_corte:.3} s (área {:?})",
        m.triangulos.len(),
        obl.visiveis.len(),
        corte.area_m2
    );
    assert!(t_obl < 5.0, "{nome}: vista oblíqua {t_obl} s");
    assert!(t_corte < 5.0, "{nome}: corte horizontal {t_corte} s");
}

/// Corte vertical (0; 1; 0) em `y` (olhar +Y, plano em y), com o tempo medido e o limite de 5 s.
fn tempo_corte_vertical(nome: &str, m: &MalhaForma, y: f64) {
    let pc = PecaForma::nova(m).expect("malha grande");
    let t = Instant::now();
    let corte = pc
        .vista(
            &pc.referencial(),
            &PedidoDeVista {
                olhar: [0.0, 1.0, 0.0],
                plano: Some(pc.plano_local([0.0, 1.0, 0.0], y).expect("plano")),
                ocultas: false,
            },
        )
        .expect("corte vertical");
    let t_corte = t.elapsed().as_secs_f64();
    eprintln!(
        "{nome}: corte vertical y={y} {t_corte:.3} s (área {:?})",
        corte.area_m2
    );
    assert!(t_corte < 5.0, "{nome}: corte vertical {t_corte} s");
}

#[test]
#[ignore = "tempo: rodar em release com --ignored"]
fn tempo_laje_nervurada_e_placa_furada() {
    let laje = nervurada(75, 0.8, 0.15, 0.35, 0.05);
    tempo_de("laje nervurada 75x75", &laje, -0.15);
    // Corte vertical em l/2 + 0,03, com l = ymax - ymin da laje (60 m).
    let ymin = laje
        .vertices
        .iter()
        .map(|v| v[1])
        .fold(f64::INFINITY, f64::min);
    let ymax = laje
        .vertices
        .iter()
        .map(|v| v[1])
        .fold(f64::NEG_INFINITY, f64::max);
    let l = ymax - ymin;
    tempo_corte_vertical("laje nervurada 75x75", &laje, ymin + l / 2.0 + 0.03);
    let placa = furada(22, 48, 0.5, 0.1, 0.3);
    tempo_de("placa 22x22 furos de 48 lados", &placa, -0.15);
}

// ---------------------------------------------------------------------------------------------
// Ressalvas da 2ª revisão (rodada 6): casos em `dados/forma_vista/revisao/`, fora dos dourados
// ---------------------------------------------------------------------------------------------

/// Lê um caso de `dados/forma_vista/revisao/` (só a malha é usada; os desenhos dele não são o
/// esperado, que está escrito no teste).
fn carregar_revisao(nome: &str) -> comum::Peca {
    let texto = std::fs::read_to_string(format!(
        "{}/tests/dados/forma_vista/revisao/{nome}.txt",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("caso de revisão legível");
    comum::ler(&texto).expect("caso de revisão no formato")
}

/// I2: `vale_0.015` (rasgo em V com 24 mm de boca e 0,8 m de fundo), planta. O fundo do rasgo,
/// de (0; 1,5) a (2; 1,5), é visível e tem de sair como uma linha cheia. Os triângulos de perfil
/// não podem contar na segunda passada da V6: se contarem, a linha some. Mutante: tirar o
/// `sem_perfil` da segunda passada tem de falhar aqui.
///
/// Referencial: o REF do próprio arquivo (e0 = (0;-1;0), e1 = (1;0;0)), o do desenho onde a linha
/// tem essas coordenadas. Na identidade a mesma linha é (1,5;-2)-(1,5;0) (desvio
/// do contrato, relatado na rodada 6).
#[test]
fn t_i2_vale_0_015_linha_do_fundo_e_visivel() {
    let arq = carregar_revisao("vale_0.015");
    let pc = PecaForma::nova(&malha_de(&arq)).expect("malha do vale");
    let refe = ajuda::referencial_de(arq.referencial.as_ref().expect("REF do vale"));
    let v = pc
        .vista(
            &refe,
            &PedidoDeVista {
                olhar: [0.0, 0.0, -1.0],
                plano: None,
                ocultas: true,
            },
        )
        .expect("vista da planta");
    let fundo: Seg = [[0.0, 1.5], [2.0, 1.5]];
    assert!(
        v.visiveis.iter().any(|s| seg_bate(s, &fundo, 2e-5)),
        "vale: nenhuma linha visível cheia de (0; 1,5) a (2; 1,5) a 2e-5 m; visíveis: {:?}",
        v.visiveis
    );
}

/// I1: `toca_face_parcial`, bloco 1×1×1 sobre laje 3×3×1 (os dois encostados numa parte da face,
/// sem sólido unido). Corte (0; 1; 0) em y = 1,5. Conta à mão: laje 3 × 1 = 3,0 m² e bloco
/// 1 × 1 = 1,0 m², total 4,0 m². Saem duas regiões, uma por sólido, sem vazio: a junta aparece
/// como borda entre elas. Isto fixa a decisão do gerente: sólido unido é obrigação de quem chama
/// (`MalhaForma`); com sólidos encostados, a junta sai desenhada, e não se trata.
#[test]
fn t_i1_solidos_encostados_saem_com_a_junta_desenhada() {
    let arq = carregar_revisao("toca_face_parcial");
    let m = malha_de(&arq);
    let pc = PecaForma::nova(&m).expect("malha do bloco sobre laje");
    let v = pc
        .vista(
            &identidade(),
            &PedidoDeVista {
                olhar: [0.0, 1.0, 0.0],
                plano: Some(pc.plano_local([0.0, 1.0, 0.0], 1.5).expect("plano")),
                ocultas: false,
            },
        )
        .expect("corte em y = 1,5");
    let area = v.area_m2.expect("corte com área");
    assert!(
        (area - 4.0).abs() <= 1e-6,
        "área {area} contra 4,0 m² (laje 3,0 + bloco 1,0)"
    );
    assert_eq!(v.regioes.len(), 2, "regiões: {:?}", v.regioes);
    assert!(
        v.regioes.iter().all(|r| r.vazios.is_empty()),
        "vazio num corte de sólidos encostados: {:?}",
        v.regioes
    );
}

/// M2: `aleta_200um`, corte horizontal em z = 1,5 (olhar +Z). São 5 aletas de 0,2 mm de espessura
/// (x = 0,5; 0,9; 1,3; 1,7; 2,1) e 1,4 m de comprimento (y de 0,3 a 1,7). Conta à mão:
/// 5 × 0,0002 m × 1,4 m = 0,0014 m², cada aleta uma região. O laço fino tem de ficar: mutante com
/// `LACO_FINO_EM_QUANTA` × 100 apaga as aletas e falha aqui.
#[test]
fn t_m2_aleta_de_200_micrometros_fica_no_corte() {
    let arq = carregar_revisao("aleta_200um");
    let m = malha_de(&arq);
    let pc = PecaForma::nova(&m).expect("malha da aleta");
    let olhar = [0.0, 0.0, 1.0];
    let v = pc
        .vista(
            &identidade(),
            &PedidoDeVista {
                olhar,
                plano: Some(pc.plano_local(olhar, 1.5).expect("plano")),
                ocultas: false,
            },
        )
        .expect("corte em z = 1,5");
    let area = v.area_m2.expect("corte com área");
    let (direta, _) = area_direta(&m, olhar, 1.5);
    assert!(
        (area - direta).abs() <= 1e-6,
        "área {area} contra {direta} (soma dos triângulos)"
    );
    assert!(
        (direta - 0.0014).abs() <= 1e-6,
        "soma dos triângulos {direta} contra 0,0014 m² da conta à mão"
    );
    assert_eq!(v.regioes.len(), 5, "regiões: {}", v.regioes.len());
}

//! Oráculo de ponta a ponta da forma do concreto (Parte 6D1): gera sólidos com um LCG determinístico (sem
//! crate nova), faces com os sentidos embaralhados, chama `reconhecer`, a receita (`como_pilar`,
//! `como_viga`, `como_parede`, `como_placa().laje()`, `com_aberturas`) e a armação. A armação tem de cair
//! DENTRO do sólido reconhecido:
//!
//! - A1 pilar (60 caixas, seção 20 a 80 cm, altura 250 a 600 cm): folga às 6 faces ≥ c − 0,2 mm e a nuvem
//!   chega a menos de c + 6 cm de cada face; o eixo L da pose aponta para cima.
//! - A2 viga (60 caixas, 20 a 60 × 30 a 100 cm, vão 300 a 800 cm): as mesmas conferências; a fileira
//!   `Inferior` fica na metade de baixo da caixa e a `Superior` na de cima.
//! - A3 parede (60 caixas, espessura 20 a 60 cm, comprimento 200 a 1000, altura 200 a 500): as mesmas
//!   conferências, sem pé.
//! - A4 laje (60 placas: 30 caixas e 30 prismas em L, deitadas, em pé e inclinadas; metade em UTM): cada
//!   eixo dentro do prisma com folga ≥ c − 0,2 mm às duas tampas e, no plano, dentro do contorno com folga
//!   ≥ c − 0,2 mm à borda.
//! - A5 laje com abertura (20 placas 6 × 4 × 0,3 m com uma abertura quadrada interna; metade em UTM): nenhum
//!   eixo dentro do furo (folga ≥ c − 0,2 mm) e menos aço (soma dos comprimentos) que a mesma placa sem
//!   abertura.
//! - A6 parede com porta (20 paredes 6 × 3 × 0,3 m em pé, porta 1,0 × 2,1 rente ao pé, em planta girada;
//!   metade em UTM): `como_placa().com_aberturas().laje()` nas duas faces; cada eixo dentro da parede com
//!   folga ≥ c − 0,2 mm à borda e ao vão da porta (medido contra o vão de ENTRADA); e menos aço que a
//!   parede cheia.
//! - A7 parede com duas portas de mesma verga (20 paredes 6 × 3 × 0,3 m em pé, portas 1,0 × 2,1 rente ao pé em
//!   x de 1 a 2 e de 2 a 3; metade em UTM, metade com a lista na ordem inversa): nenhum eixo dentro de nenhum
//!   dos dois vãos (folga ≥ c − 0,2 mm), todos dentro da parede, e menos aço que a parede com uma porta só.
//!
//! As folgas de A1 a A7 são medidas contra o SÓLIDO DE ENTRADA (os parâmetros sorteados), nunca contra a
//! forma que `reconhecer` devolve. Recusas da receita (`NaoCabe` etc.) são contadas; até 10% por grupo. Os
//! valores medidos saem em `eprintln!` (rodar com `--nocapture`).
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::fmt::Write as _;

use aco_lista::concreto::{FaceConcreto, SolidoConcreto};
use aco_lista::conjunto::{NovoConjunto, RegistroConjuntos};
use aco_lista::encosto::RegraDistribuicao;
use aco_lista::forma::{Caixa, Forma, PrismaReto, reconhecer};
use aco_lista::malha::DirecaoMalha;
use aco_lista::peca::{
    FileiraLongitudinal, PapelNaPeca, PedidoEstribos, PedidoPrisma, PoseDoPrisma, armar_prisma,
};
use aco_lista::peca_malha::{
    FaceDaParede, MalhaDeFace, PedidoLaje, PedidoParede, armar_laje, armar_parede,
};
use aco_lista::{Aco, Bitola, ListaDeFerros};

type V3 = [f64; 3];

/// Cobrimento dos pedidos, em metros.
const C: f64 = 0.03;
/// Folga mínima de um eixo a uma face: `c − 0,2 mm`.
const FOLGA_MIN: f64 = C - 0.0002;
/// Distância máxima da nuvem a cada face: `c + 6 cm`.
const NUVEM_MAX: f64 = C + 0.06;
const BITOLAS: [Bitola; 3] = [Bitola::D10, Bitola::D12_5, Bitola::D16];
const ESPACAMENTOS: [f64; 3] = [15.0, 17.5, 20.0];

/// Gerador determinístico (LCG de Knuth, 64 bits): mesmo sorteio a cada execução.
struct Sorteio(u64);

impl Sorteio {
    fn u(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn entre(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.u()
    }

    fn indice(&mut self, n: usize) -> usize {
        ((self.u() * n as f64) as usize).min(n.saturating_sub(1))
    }

    fn escolha<T: Copy>(&mut self, itens: &[T]) -> T {
        itens[self.indice(itens.len())]
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn soma(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn esc(k: f64, a: V3) -> V3 {
    [k * a[0], k * a[1], k * a[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norma(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// Base destra com `z` para cima e `x` a partir de um ângulo em planta.
fn rot_z(a: f64) -> [V3; 3] {
    [
        [a.cos(), a.sin(), 0.0],
        [-a.sin(), a.cos(), 0.0],
        [0.0, 0.0, 1.0],
    ]
}

/// Base ortonormal livre (Gram-Schmidt sobre um sorteio).
fn base_livre(s: &mut Sorteio) -> [V3; 3] {
    loop {
        let a0: V3 = [s.entre(-1.0, 1.0), s.entre(-1.0, 1.0), s.entre(-1.0, 1.0)];
        let na = norma(a0);
        if na < 0.1 {
            continue;
        }
        let a = esc(1.0 / na, a0);
        let b0: V3 = [s.entre(-1.0, 1.0), s.entre(-1.0, 1.0), s.entre(-1.0, 1.0)];
        let b1 = sub(b0, esc(dot(a, b0), a));
        let nb = norma(b1);
        if nb < 0.1 {
            continue;
        }
        let b = esc(1.0 / nb, b1);
        return [a, b, cross(a, b)];
    }
}

/// Base com a espessura (3º eixo) na horizontal: `[y, z, x]` girado em planta.
fn base_em_pe(a: f64) -> [V3; 3] {
    let r = rot_z(a);
    [r[1], [0.0, 0.0, 1.0], r[0]]
}

/// Gira o laço: começo sorteado e sentido sorteado (o sólido não depende disso).
fn giro(s: &mut Sorteio, laco: Vec<V3>) -> Vec<V3> {
    let k = s.indice(laco.len());
    let mut v: Vec<V3> = laco[k..].iter().chain(laco[..k].iter()).copied().collect();
    if s.u() < 0.5 {
        v.reverse();
    }
    v
}

/// Prisma reto de contorno `pol` (com furos) na base `base`, da origem `o` ao comprimento `l`, com as
/// faces embaralhadas (sentidos e posição).
fn prisma_solido(
    s: &mut Sorteio,
    o: V3,
    base: [V3; 3],
    pol: &[[f64; 2]],
    furos: &[Vec<[f64; 2]>],
    l: f64,
) -> SolidoConcreto {
    let [e1, e2, e3] = base;
    let p3 = |q: [f64; 2], z: f64| soma(o, soma(esc(q[0], e1), soma(esc(q[1], e2), esc(z, e3))));
    let mut contornos: Vec<Vec<[f64; 2]>> = vec![pol.to_vec()];
    contornos.extend(furos.iter().cloned());
    let mut fundo: FaceConcreto = Vec::new();
    let mut topo: FaceConcreto = Vec::new();
    for c in &contornos {
        let f0: Vec<V3> = c.iter().map(|q| p3(*q, 0.0)).collect();
        let f1: Vec<V3> = c.iter().map(|q| p3(*q, l)).collect();
        fundo.push(giro(s, f0));
        topo.push(giro(s, f1));
    }
    let mut faces: Vec<FaceConcreto> = vec![fundo, topo];
    for c in &contornos {
        let n = c.len();
        for i in 0..n {
            let (a, b) = (c[i], c[(i + 1) % n]);
            faces.push(vec![giro(
                s,
                vec![p3(a, 0.0), p3(b, 0.0), p3(b, l), p3(a, l)],
            )]);
        }
    }
    for i in (1..faces.len()).rev() {
        let j = s.indice(i + 1);
        faces.swap(i, j);
    }
    faces
}

/// Prisma de entrada, como foi sorteado (o que o teste sabe antes de reconhecer): origem `o`, base
/// `[e1, e2, e3]`, contorno `pol` e furos em `(e1, e2)` a partir de `o`, extrudado de 0 a `l` em `e3`.
#[derive(Clone)]
struct PrismaEntrada {
    o: V3,
    base: [V3; 3],
    pol: Vec<[f64; 2]>,
    furos: Vec<Vec<[f64; 2]>>,
    l: f64,
}

impl PrismaEntrada {
    /// Caixa `m` (horizontal, horizontal, vertical) com centro `c` na base `base`: contorno retangular de
    /// canto `o` (centro menos metade de cada medida).
    fn caixa(c: V3, base: [V3; 3], m: [f64; 3]) -> Self {
        let [e1, e2, e3] = base;
        let o = sub(
            c,
            soma(
                esc(m[0] / 2.0, e1),
                soma(esc(m[1] / 2.0, e2), esc(m[2] / 2.0, e3)),
            ),
        );
        let pol = vec![[0.0, 0.0], [m[0], 0.0], [m[0], m[1]], [0.0, m[1]]];
        Self {
            o,
            base,
            pol,
            furos: Vec::new(),
            l: m[2],
        }
    }

    /// Sólido por faces (com os sentidos embaralhados) deste prisma.
    fn solido(&self, s: &mut Sorteio) -> SolidoConcreto {
        prisma_solido(s, self.o, self.base, &self.pol, &self.furos, self.l)
    }
}

/// Caixa de medidas `m` (horizontal, horizontal, vertical) com centro `c` na base `base`.
fn caixa_solido(s: &mut Sorteio, c: V3, base: [V3; 3], m: [f64; 3]) -> SolidoConcreto {
    PrismaEntrada::caixa(c, base, m).solido(s)
}

/// Centro sorteado: perto da origem, ou em UTM (650 000; 7 000 000; 300) quando `utm`; `altura` é o z
/// relativo ao piso (ou ao nível 300 m, em UTM).
fn centro_de(s: &mut Sorteio, utm: bool, altura: f64) -> V3 {
    let (x0, y0, z0) = if utm {
        (650_000.0, 7_000_000.0, 300.0)
    } else {
        (0.0, 0.0, 0.0)
    };
    [
        x0 + s.entre(-20.0, 20.0),
        y0 + s.entre(-20.0, 20.0),
        z0 + altura,
    ]
}

/// Caixa numa das três poses do pilar e da viga: identidade, girada em planta e em UTM. Devolve o sólido e
/// a caixa sorteada (centro, eixos e medidas do sólido de entrada).
fn caixa_na_pose(s: &mut Sorteio, i: usize, m: [f64; 3]) -> (SolidoConcreto, Caixa) {
    let h = m[2] / 2.0;
    let (c, base) = match i % 3 {
        0 => ([0.0, 0.0, h], rot_z(0.0)),
        1 => {
            let a = s.entre(0.0, 2.0 * std::f64::consts::PI);
            let c = [s.entre(-30.0, 30.0), s.entre(-30.0, 30.0), h];
            (c, rot_z(a))
        }
        _ => {
            let a = s.entre(0.0, 2.0 * std::f64::consts::PI);
            let c = [
                650_000.0 + s.entre(0.0, 500.0),
                7_000_000.0 + s.entre(0.0, 500.0),
                300.0 + h,
            ];
            (c, rot_z(a))
        }
    };
    let solido = caixa_solido(s, c, base, m);
    let entrada = Caixa {
        centro_m: c,
        eixos: base,
        medidas_m: m,
    };
    (solido, entrada)
}

/// Eixos de um conjunto, em metros (a mesma leitura dos testes de `peca_malha`).
fn eixos_do(novo: &NovoConjunto) -> Vec<Vec<V3>> {
    let mut reg = RegistroConjuntos::default();
    reg.inserir(&ListaDeFerros::default(), novo.clone())
        .expect("inserir conjunto");
    reg.conjuntos[0].eixos_m(0.05).expect("eixos do conjunto")
}

fn pontos_de(novos: &[&NovoConjunto]) -> Vec<V3> {
    novos
        .iter()
        .flat_map(|n| eixos_do(n).into_iter().flatten())
        .collect()
}

fn aco_total(novos: &[&NovoConjunto]) -> f64 {
    novos
        .iter()
        .flat_map(|n| eixos_do(n))
        .map(|eixo| eixo.windows(2).map(|w| norma(sub(w[1], w[0]))).sum::<f64>())
        .sum()
}

/// Folga e nuvem de uma caixa: a menor folga dos pontos às 6 faces, e a menor distância de cada face
/// (a pior delas vai para a conferência da nuvem).
fn medir_caixa(cx: &Caixa, pts: &[V3]) -> (f64, f64) {
    let mut folga = f64::INFINITY;
    let mut faces = [f64::INFINITY; 6];
    for p in pts {
        let d = sub(*p, cx.centro_m);
        for k in 0..3 {
            let t = dot(d, cx.eixos[k]);
            let h = cx.medidas_m[k] / 2.0;
            let (mais, menos) = (h - t, h + t);
            folga = folga.min(mais).min(menos);
            faces[2 * k] = faces[2 * k].min(mais);
            faces[2 * k + 1] = faces[2 * k + 1].min(menos);
        }
    }
    let pior = faces.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    (folga, pior)
}

/// Ponto dentro do polígono (par-ímpar).
fn dentro(q: [f64; 2], pol: &[[f64; 2]]) -> bool {
    let mut r = false;
    let n = pol.len();
    for i in 0..n {
        let (a, b) = (pol[i], pol[(i + 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1])
            && q[0] < a[0] + (q[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
        {
            r = !r;
        }
    }
    r
}

/// Distância de um ponto à borda (menor distância aos segmentos do laço).
fn dist_borda(q: [f64; 2], pol: &[[f64; 2]]) -> f64 {
    let n = pol.len();
    let mut m = f64::INFINITY;
    for i in 0..n {
        let (a, b) = (pol[i], pol[(i + 1) % n]);
        let (ux, uy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = ux * ux + uy * uy;
        let t = if l2 <= 0.0 {
            0.0
        } else {
            (((q[0] - a[0]) * ux + (q[1] - a[1]) * uy) / l2).clamp(0.0, 1.0)
        };
        m = m.min((q[0] - (a[0] + t * ux)).hypot(q[1] - (a[1] + t * uy)));
    }
    m
}

/// Folga de uma placa contra o prisma de ENTRADA: cada eixo entre as tampas (com folga às duas) e, no
/// plano, dentro do contorno e longe da borda; dentro de cada furo de entrada, fora dele e longe da
/// borda. Devolve a pior folga (negativa quando algum eixo cai fora do contorno ou dentro de um furo).
fn medir_placa(e: &PrismaEntrada, pts: &[V3]) -> f64 {
    let mut folga = f64::INFINITY;
    for p in pts {
        let d = sub(*p, e.o);
        let t = dot(d, e.base[2]);
        folga = folga.min(t).min(e.l - t);
        let q = [dot(d, e.base[0]), dot(d, e.base[1])];
        if !dentro(q, &e.pol) {
            return -1.0;
        }
        folga = folga.min(dist_borda(q, &e.pol));
        for f in &e.furos {
            if dentro(q, f) {
                return -1.0;
            }
            folga = folga.min(dist_borda(q, f));
        }
    }
    folga
}

/// Acumulado de um grupo do oráculo.
struct Grupo {
    nome: &'static str,
    total: usize,
    recusas: usize,
    folga_min: f64,
    nuvem_pior: f64,
    falhas: Vec<String>,
}

impl Grupo {
    fn novo(nome: &'static str) -> Self {
        Self {
            nome,
            total: 0,
            recusas: 0,
            folga_min: f64::INFINITY,
            nuvem_pior: f64::NEG_INFINITY,
            falhas: Vec::new(),
        }
    }

    fn folga(&mut self, f: f64, amostra: usize) {
        self.folga_min = self.folga_min.min(f);
        if f < FOLGA_MIN {
            self.falhas
                .push(format!("amostra {amostra}: folga {f:.9} m"));
        }
    }

    fn nuvem(&mut self, pior: f64, amostra: usize) {
        self.nuvem_pior = self.nuvem_pior.max(pior);
        if pior > NUVEM_MAX {
            self.falhas
                .push(format!("amostra {amostra}: nuvem a {pior:.6} m"));
        }
    }

    /// Fecha o grupo: recusas até 10%, nenhuma falha de folga ou nuvem, e imprime os valores medidos.
    #[allow(clippy::print_stderr)]
    fn fecha(&self) {
        let mut linha = String::new();
        let _ = write!(
            linha,
            "{}: {} amostras, {} recusas, folga mínima {:.6} m (limite {:.6})",
            self.nome, self.total, self.recusas, self.folga_min, FOLGA_MIN
        );
        if self.nuvem_pior.is_finite() {
            let _ = write!(
                linha,
                ", nuvem pior {:.6} m (limite {:.6})",
                self.nuvem_pior, NUVEM_MAX
            );
        }
        eprintln!("{linha}");
        assert!(
            self.recusas * 10 <= self.total,
            "{}: {} recusas de {} (acima de 10%)",
            self.nome,
            self.recusas,
            self.total
        );
        assert!(
            self.falhas.is_empty(),
            "{}: {}",
            self.nome,
            self.falhas.join("; ")
        );
    }
}

/// Pedido do pilar e da viga: fileiras inferior e superior com bitolas diferentes, estribo e espaçamento.
fn pedido_prisma(s: &mut Sorteio) -> PedidoPrisma {
    let i = s.indice(3);
    let j = (i + 1 + s.indice(2)) % 3;
    let estribo = s.escolha(&[Bitola::D6_3, Bitola::D10]);
    let espacamento = s.escolha(&ESPACAMENTOS);
    let n_inf = 2 + s.indice(2) as u32;
    let n_sup = 2 + s.indice(2) as u32;
    PedidoPrisma {
        aco: Aco::CA50,
        cobrimento_cm: 3.0,
        estribos: PedidoEstribos {
            aco: Aco::CA50,
            bitola: estribo,
            espacamento_cm: espacamento,
            zona_inicio: None,
            zona_fim: None,
        },
        inferior: Some(FileiraLongitudinal {
            bitola: BITOLAS[i],
            n: n_inf,
            perna_cm: None,
        }),
        superior: Some(FileiraLongitudinal {
            bitola: BITOLAS[j],
            n: n_sup,
            perna_cm: None,
        }),
        pele: None,
        espera_cm: 0.0,
    }
}

/// Pedido da parede: a face `T+` e a face `T−` com bitolas e espaçamentos diferentes, sem pé.
fn pedido_parede(s: &mut Sorteio) -> PedidoParede {
    let i = s.indice(3);
    let j = (i + 1 + s.indice(2)) % 3;
    let (ea, eb) = (s.escolha(&ESPACAMENTOS), s.escolha(&ESPACAMENTOS));
    let (ha, hb) = (s.escolha(&ESPACAMENTOS), s.escolha(&ESPACAMENTOS));
    PedidoParede {
        aco: Aco::CA50,
        cobrimento_cm: 3.0,
        comprimento_minimo_cm: 30.0,
        emendas_alternadas: false,
        face_mais: Some(FaceDaParede {
            vertical: BITOLAS[i],
            espacamento_vertical_cm: ea,
            horizontal: BITOLAS[j],
            regra_horizontal: RegraDistribuicao::Espacamento(ha),
            traspasse_horizontal_cm: None,
            pe_cm: None,
        }),
        face_menos: Some(FaceDaParede {
            vertical: BITOLAS[j],
            espacamento_vertical_cm: eb,
            horizontal: BITOLAS[i],
            regra_horizontal: RegraDistribuicao::Espacamento(hb),
            traspasse_horizontal_cm: None,
            pe_cm: None,
        }),
    }
}

/// Malha de uma face da laje: duas direções com bitolas e espaçamentos diferentes.
fn malha_face(i: usize, espacos: [f64; 2]) -> MalhaDeFace {
    let d1 = DirecaoMalha {
        bitola: BITOLAS[i % 3],
        regra: RegraDistribuicao::Espacamento(espacos[0]),
        traspasse_cm: None,
    };
    let d2 = DirecaoMalha {
        bitola: BITOLAS[(i + 1) % 3],
        regra: RegraDistribuicao::Espacamento(espacos[1]),
        traspasse_cm: None,
    };
    MalhaDeFace {
        direcao_1: d1,
        direcao_2: Some(d2),
        externa_e_a_2: false,
        dobra_na_borda: false,
        dobra_na_abertura: false,
        perna_cm: None,
    }
}

/// Pedido da laje: a face do contorno e a oposta com malhas diferentes.
fn pedido_laje(s: &mut Sorteio) -> PedidoLaje {
    let i = s.indice(3);
    let j = (i + 1 + s.indice(2)) % 3;
    let ea = [s.escolha(&ESPACAMENTOS), s.escolha(&ESPACAMENTOS)];
    let eb = [s.escolha(&ESPACAMENTOS), s.escolha(&ESPACAMENTOS)];
    PedidoLaje {
        aco: Aco::CA50,
        cobrimento_cm: 3.0,
        angulo_rad: None,
        comprimento_minimo_cm: 30.0,
        emendas_alternadas: false,
        face_do_contorno: Some(malha_face(i, ea)),
        face_oposta: Some(malha_face(j, eb)),
    }
}

fn pose_do_prisma(p: &PoseDoPrisma) -> V3 {
    cross(p.a, p.b)
}

fn e_caixa(forma: Forma, nome: &str) -> Caixa {
    match forma {
        Forma::Caixa(cx) => cx,
        Forma::Prisma(_) => panic!("{nome}: a caixa saiu como prisma"),
    }
}

#[test]
fn forma_armar_a1_pilar() {
    let mut s = Sorteio(0x0006_D1A1);
    let mut g = Grupo::novo("A1 pilar");
    for i in 0..60 {
        g.total += 1;
        let (a, b) = (s.entre(0.20, 0.80), s.entre(0.20, 0.80));
        let l = s.entre(2.50, 6.00);
        let (solido, entrada) = caixa_na_pose(&mut s, i, [a, b, l]);
        let cx = e_caixa(reconhecer(&solido).expect("caixa reconhecida"), "A1");
        let (prisma, pose) = cx.como_pilar();
        let pedido = pedido_prisma(&mut s);
        match armar_prisma(&prisma, &pedido, &pose) {
            Err(_) => g.recusas += 1,
            Ok(conjuntos) => {
                let novos: Vec<&NovoConjunto> = conjuntos.iter().map(|c| &c.novo).collect();
                let (f, pior) = medir_caixa(&entrada, &pontos_de(&novos));
                g.folga(f, i);
                g.nuvem(pior, i);
                if pose_do_prisma(&pose)[2] <= 0.0 {
                    g.falhas
                        .push(format!("amostra {i}: L da pose não aponta para cima"));
                }
            }
        }
    }
    g.fecha();
}

#[test]
fn forma_armar_a2_viga() {
    let mut s = Sorteio(0x0006_D1A2);
    let mut g = Grupo::novo("A2 viga");
    for i in 0..60 {
        g.total += 1;
        let (vao, largura, altura) = (
            s.entre(3.00, 8.00),
            s.entre(0.20, 0.60),
            s.entre(0.30, 1.00),
        );
        let (solido, entrada) = caixa_na_pose(&mut s, i, [vao, largura, altura]);
        let cx = e_caixa(reconhecer(&solido).expect("caixa reconhecida"), "A2");
        let (prisma, pose) = cx.como_viga();
        let pedido = pedido_prisma(&mut s);
        match armar_prisma(&prisma, &pedido, &pose) {
            Err(_) => g.recusas += 1,
            Ok(conjuntos) => {
                let novos: Vec<&NovoConjunto> = conjuntos.iter().map(|c| &c.novo).collect();
                let (f, pior) = medir_caixa(&entrada, &pontos_de(&novos));
                g.folga(f, i);
                g.nuvem(pior, i);
                let zc = entrada.centro_m[2];
                for c in &conjuntos {
                    let pts = pontos_de(&[&c.novo]);
                    let media = pts.iter().map(|p| p[2]).sum::<f64>() / pts.len().max(1) as f64;
                    match c.papel {
                        PapelNaPeca::Inferior if media >= zc => {
                            g.falhas
                                .push(format!("amostra {i}: Inferior acima do centro"));
                        }
                        PapelNaPeca::Superior if media <= zc => {
                            g.falhas
                                .push(format!("amostra {i}: Superior abaixo do centro"));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    g.fecha();
}

#[test]
fn forma_armar_a3_parede() {
    let mut s = Sorteio(0x0006_D1A3);
    let mut g = Grupo::novo("A3 parede");
    for i in 0..60 {
        g.total += 1;
        let (comp, espessura, altura) = (
            s.entre(2.00, 10.00),
            s.entre(0.20, 0.60),
            s.entre(2.00, 5.00),
        );
        let (solido, entrada) = caixa_na_pose(&mut s, i, [comp, espessura, altura]);
        let cx = e_caixa(reconhecer(&solido).expect("caixa reconhecida"), "A3");
        let (parede, pose) = cx.como_parede();
        let pedido = pedido_parede(&mut s);
        match armar_parede(&parede, &pedido, &pose, None) {
            Err(_) => g.recusas += 1,
            Ok(peca) => {
                let novos: Vec<&NovoConjunto> = peca.conjuntos.iter().map(|c| &c.novo).collect();
                let (f, pior) = medir_caixa(&entrada, &pontos_de(&novos));
                g.folga(f, i);
                g.nuvem(pior, i);
            }
        }
    }
    g.fecha();
}

/// Uma placa da A4 e da A5: caixa (espessura pelo menor lado) ou prisma em L; orientação sorteada; metade
/// em UTM. Devolve a placa reconhecida (`como_placa`, para a laje) e o prisma de entrada (para medir).
fn placa_da_a4(s: &mut Sorteio, i: usize) -> (PrismaReto, PrismaEntrada) {
    let esp = s.entre(0.12, 0.30);
    let orient = (i / 2) % 3;
    let base = match orient {
        0 => rot_z(s.entre(0.0, 2.0 * std::f64::consts::PI)),
        1 => base_em_pe(s.entre(0.0, 2.0 * std::f64::consts::PI)),
        _ => base_livre(s),
    };
    let altura = s.entre(0.0, 5.0);
    let centro = centro_de(s, i % 4 >= 2, altura);
    let entrada = if i.is_multiple_of(2) {
        let (a, b) = (s.entre(2.0, 8.0), s.entre(2.0, 8.0));
        PrismaEntrada::caixa(centro, base, [a, b, esp])
    } else {
        let (a, b) = (s.entre(3.0, 8.0), s.entre(3.0, 8.0));
        let (c, d) = (a * s.entre(0.3, 0.7), b * s.entre(0.3, 0.7));
        let pol = vec![[0.0, 0.0], [a, 0.0], [a, d], [c, d], [c, b], [0.0, b]];
        PrismaEntrada {
            o: centro,
            base,
            pol,
            furos: Vec::new(),
            l: esp,
        }
    };
    let solido = entrada.solido(s);
    let placa = reconhecer(&solido).expect("placa reconhecida").como_placa();
    (placa, entrada)
}

#[test]
fn forma_armar_a4_laje() {
    let mut s = Sorteio(0x0006_D1A4);
    let mut g = Grupo::novo("A4 laje");
    for i in 0..60 {
        g.total += 1;
        let (placa, entrada) = placa_da_a4(&mut s, i);
        let (laje, plano) = placa.laje();
        let pedido = pedido_laje(&mut s);
        match armar_laje(&laje, &pedido, &plano) {
            Err(_) => g.recusas += 1,
            Ok(peca) => {
                let novos: Vec<&NovoConjunto> = peca.conjuntos.iter().map(|c| &c.novo).collect();
                let f = medir_placa(&entrada, &pontos_de(&novos));
                g.folga(f, i);
            }
        }
    }
    g.fecha();
}

#[test]
fn forma_armar_a5_laje_com_abertura() {
    let mut s = Sorteio(0x0006_D1A5);
    let mut g = Grupo::novo("A5 laje com abertura");
    for i in 0..20 {
        g.total += 1;
        let base = base_livre(&mut s);
        let altura = s.entre(0.0, 5.0);
        let centro = centro_de(&mut s, i % 2 == 1, altura);
        let entrada = PrismaEntrada::caixa(centro, base, [6.0, 4.0, 0.3]);
        let placa_solido = entrada.solido(&mut s);
        let placa_base = reconhecer(&placa_solido)
            .expect("placa 6x4x0,3 reconhecida")
            .como_placa();
        // quadrado de 1 m dentro da placa, atravessando a espessura inteira (de −0,2 a 0,5 m); no
        // referencial da placa de entrada, `(x0, y0)` é o canto do vão
        let (x0, y0) = (s.entre(1.0, 3.5), s.entre(0.8, 2.3));
        let [e1, e2, e3] = base;
        let o_furo = soma(
            entrada.o,
            soma(esc(x0, e1), soma(esc(y0, e2), esc(-0.2, e3))),
        );
        let quadrado = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let furo_solido = PrismaEntrada {
            o: o_furo,
            base,
            pol: quadrado,
            furos: Vec::new(),
            l: 0.7,
        }
        .solido(&mut s);
        let vao_de_entrada = vec![
            [x0, y0],
            [x0 + 1.0, y0],
            [x0 + 1.0, y0 + 1.0],
            [x0, y0 + 1.0],
        ];
        let mut placa_entrada = entrada.clone();
        placa_entrada.furos.push(vao_de_entrada);
        let placa_furada = match placa_base.com_aberturas(&[furo_solido]) {
            Ok(p) => p,
            Err(e) => panic!("A5 {i}: abertura interna recusada: {e}"),
        };
        let pedido = pedido_laje(&mut s);
        let (laje_sem, plano_sem) = placa_base.laje();
        let (laje_com, plano_com) = placa_furada.laje();
        let sem = armar_laje(&laje_sem, &pedido, &plano_sem);
        let com = armar_laje(&laje_com, &pedido, &plano_com);
        match (sem, com) {
            (Ok(sem), Ok(com)) => {
                let novos_com: Vec<&NovoConjunto> = com.conjuntos.iter().map(|c| &c.novo).collect();
                let novos_sem: Vec<&NovoConjunto> = sem.conjuntos.iter().map(|c| &c.novo).collect();
                let f = medir_placa(&placa_entrada, &pontos_de(&novos_com));
                g.folga(f, i);
                let (aco_com, aco_sem) = (aco_total(&novos_com), aco_total(&novos_sem));
                if aco_com >= aco_sem {
                    g.falhas.push(format!(
                        "amostra {i}: aço com abertura {aco_com:.3} >= sem {aco_sem:.3}"
                    ));
                }
            }
            _ => g.recusas += 1,
        }
    }
    g.fecha();
}

#[test]
fn forma_armar_a6_parede_com_porta() {
    let mut s = Sorteio(0x0006_D1A6);
    let mut g = Grupo::novo("A6 parede com porta");
    for i in 0..20 {
        g.total += 1;
        // parede em pé: a espessura (3º eixo) é horizontal, o comprimento (1º) também, a altura é vertical
        let a = s.entre(0.0, 2.0 * std::f64::consts::PI);
        let base = base_em_pe(a);
        let centro = centro_de(&mut s, i % 2 == 1, 1.5);
        let parede = PrismaEntrada::caixa(centro, base, [6.0, 3.0, 0.3]);
        let parede_solido = parede.solido(&mut s);
        let parede_base = reconhecer(&parede_solido)
            .expect("parede 6x3x0,3 reconhecida")
            .como_placa();
        // porta 1,0 × 2,1 com o pé na borda de baixo (y = 0), atravessando a espessura inteira
        let x0 = s.entre(0.5, 4.5);
        let [e1, _, e3] = base;
        let o_porta = soma(parede.o, soma(esc(x0, e1), esc(-0.2, e3)));
        let porta_entrada = PrismaEntrada {
            o: o_porta,
            base,
            pol: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 2.1], [0.0, 2.1]],
            furos: Vec::new(),
            l: 0.7,
        };
        let porta_solido = porta_entrada.solido(&mut s);
        // vão de entrada, no referencial da parede (mesma origem e eixos de `parede`)
        let mut parede_com_vao = parede.clone();
        parede_com_vao
            .furos
            .push(vec![[x0, 0.0], [x0 + 1.0, 0.0], [x0 + 1.0, 2.1], [x0, 2.1]]);
        let parede_furada = match parede_base.com_aberturas(&[porta_solido]) {
            Ok(p) => p,
            Err(e) => panic!("A6 {i}: porta rente ao pé recusada: {e}"),
        };
        let pedido = pedido_laje(&mut s);
        let (laje_cheia, plano_cheia) = parede_base.laje();
        let (laje_porta, plano_porta) = parede_furada.laje();
        let cheia = armar_laje(&laje_cheia, &pedido, &plano_cheia);
        let porta = armar_laje(&laje_porta, &pedido, &plano_porta);
        match (cheia, porta) {
            (Ok(cheia), Ok(porta)) => {
                let novos_porta: Vec<&NovoConjunto> =
                    porta.conjuntos.iter().map(|c| &c.novo).collect();
                let novos_cheia: Vec<&NovoConjunto> =
                    cheia.conjuntos.iter().map(|c| &c.novo).collect();
                let f = medir_placa(&parede_com_vao, &pontos_de(&novos_porta));
                g.folga(f, i);
                let (aco_porta, aco_cheia) = (aco_total(&novos_porta), aco_total(&novos_cheia));
                if aco_porta >= aco_cheia {
                    g.falhas.push(format!(
                        "amostra {i}: aço com porta {aco_porta:.3} >= parede cheia {aco_cheia:.3}"
                    ));
                }
            }
            _ => g.recusas += 1,
        }
    }
    g.fecha();
}

/// Porta 1,0 × 2,1 rente ao pé da parede `parede`, em x de `x0` a `x0 + 1` (no referencial da parede).
fn porta_na_parede(parede: &PrismaEntrada, x0: f64) -> PrismaEntrada {
    let [e1, _, e3] = parede.base;
    PrismaEntrada {
        o: soma(parede.o, soma(esc(x0, e1), esc(-0.2, e3))),
        base: parede.base,
        pol: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 2.1], [0.0, 2.1]],
        furos: Vec::new(),
        l: 0.7,
    }
}

#[test]
fn forma_armar_a7_parede_com_duas_portas_de_mesma_verga() {
    let mut s = Sorteio(0x0007_D1A7);
    let mut g = Grupo::novo("A7 parede com duas portas de mesma verga");
    for i in 0..20 {
        g.total += 1;
        // parede em pé como na A6; portas de 1,0 × 2,1 rente ao pé, em x de 1 a 2 e de 2 a 3
        let a = s.entre(0.0, 2.0 * std::f64::consts::PI);
        let base = base_em_pe(a);
        // UTM e ordem inversa cruzadas (`i % 4`): as quatro combinações, em amostras diferentes
        let centro = centro_de(&mut s, i % 4 >= 2, 1.5);
        let parede = PrismaEntrada::caixa(centro, base, [6.0, 3.0, 0.3]);
        let parede_solido = parede.solido(&mut s);
        let parede_base = reconhecer(&parede_solido)
            .expect("parede 6x3x0,3 reconhecida")
            .como_placa();
        // vãos de entrada, no referencial da parede (para a medida de folga)
        let mut parede_com_vaos = parede.clone();
        for x0 in [1.0, 2.0] {
            parede_com_vaos.furos.push(vec![
                [x0, 0.0],
                [x0 + 1.0, 0.0],
                [x0 + 1.0, 2.1],
                [x0, 2.1],
            ]);
        }
        let porta_1 = porta_na_parede(&parede, 1.0).solido(&mut s);
        let porta_2 = porta_na_parede(&parede, 2.0).solido(&mut s);
        // metade das amostras com a lista na ordem inversa
        let lista = if i % 2 == 0 {
            vec![porta_1.clone(), porta_2]
        } else {
            vec![porta_2, porta_1.clone()]
        };
        let duas = match parede_base.com_aberturas(&lista) {
            Ok(p) => p,
            Err(e) => panic!("A7 {i}: duas portas de mesma verga recusadas: {e}"),
        };
        let uma = match parede_base.com_aberturas(&[porta_1]) {
            Ok(p) => p,
            Err(e) => panic!("A7 {i}: porta 1 recusada: {e}"),
        };
        let pedido = pedido_laje(&mut s);
        let (laje_duas, plano_duas) = duas.laje();
        let (laje_uma, plano_uma) = uma.laje();
        match (
            armar_laje(&laje_duas, &pedido, &plano_duas),
            armar_laje(&laje_uma, &pedido, &plano_uma),
        ) {
            (Ok(com_duas), Ok(com_uma)) => {
                let novos_duas: Vec<&NovoConjunto> =
                    com_duas.conjuntos.iter().map(|c| &c.novo).collect();
                let novos_uma: Vec<&NovoConjunto> =
                    com_uma.conjuntos.iter().map(|c| &c.novo).collect();
                let f = medir_placa(&parede_com_vaos, &pontos_de(&novos_duas));
                g.folga(f, i);
                let (aco_duas, aco_uma) = (aco_total(&novos_duas), aco_total(&novos_uma));
                if aco_duas >= aco_uma {
                    g.falhas.push(format!(
                        "amostra {i}: aço com duas portas {aco_duas:.3} >= com uma porta {aco_uma:.3}"
                    ));
                }
            }
            _ => g.recusas += 1,
        }
    }
    g.fecha();
}

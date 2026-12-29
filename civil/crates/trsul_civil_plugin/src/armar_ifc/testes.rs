//! Testes de `armar_ifc` (Parte 6D2a): receitas, lado, nomes, assinatura e os oráculos de placa, parede, pilar e
//! viga. Os oráculos passam pelo caminho público (`solido_ifc` e `conta_ifc`), e conferem a armação contra o sólido
//! de ENTRADA (os parâmetros sorteados), nunca contra a forma reconhecida.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::print_stderr,
    clippy::panic
)]

use std::fmt::Write as _;

use aco_lista::concreto::{FaceConcreto, PecaConcreto, SolidoConcreto};
use aco_lista::conjunto::{NovoConjunto, RegistroConjuntos};
use aco_lista::{Bitola, ListaDeFerros};

use super::*;
use crate::armar_peca::{campos_da_laje, padroes_da_tabela};
use crate::conjunto_janela::CampoJanela;

type V3 = [f64; 3];

/// Cobrimento dos pedidos, em metros.
const C: f64 = 0.03;
/// Folga mínima de um eixo a uma face: `c − 0,2 mm`.
const FOLGA_MIN: f64 = C - 0.0002;
/// Limite de recusas da biblioteca por grupo do oráculo (10%).
const RECUSAS_MAX_DIVISOR: usize = 10;
/// Centro em UTM (metros): as amostras «em UTM» são deslocadas para cá.
const UTM: V3 = [650_000.0, 7_000_000.0, 300.0];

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

fn unit(a: V3) -> V3 {
    esc(1.0 / norma(a), a)
}

/// Base destra com `z` para cima e `x` girado em planta.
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
        if norma(a0) < 0.1 {
            continue;
        }
        let a = unit(a0);
        let b0: V3 = [s.entre(-1.0, 1.0), s.entre(-1.0, 1.0), s.entre(-1.0, 1.0)];
        let b1 = sub(b0, esc(dot(a, b0), a));
        if norma(b1) < 0.1 {
            continue;
        }
        let b = unit(b1);
        return [a, b, cross(a, b)];
    }
}

/// Prisma de entrada, como foi sorteado: origem `o`, base `[e1, e2, e3]`, contorno `pol` e furos em `(e1, e2)`
/// a partir de `o`, extrudado de 0 a `l` em `e3`.
#[derive(Clone)]
struct Entrada {
    o: V3,
    base: [V3; 3],
    pol: Vec<[f64; 2]>,
    furos: Vec<Vec<[f64; 2]>>,
    l: f64,
}

impl Entrada {
    /// Caixa de medidas `m` (em `e1`, `e2`, `e3`) com centro `c`.
    fn caixa(c: V3, base: [V3; 3], m: [f64; 3]) -> Self {
        let [e1, e2, e3] = base;
        let o = sub(
            c,
            soma(
                esc(m[0] / 2.0, e1),
                soma(esc(m[1] / 2.0, e2), esc(m[2] / 2.0, e3)),
            ),
        );
        Self {
            o,
            base,
            pol: vec![[0.0, 0.0], [m[0], 0.0], [m[0], m[1]], [0.0, m[1]]],
            furos: Vec::new(),
            l: m[2],
        }
    }

    /// A mesma peça com a extrusão para o outro lado (`e3` trocado, origem deslocada): mesmo sólido, outra frame.
    fn invertida(&self) -> Self {
        let [e1, e2, e3] = self.base;
        Self {
            o: soma(self.o, esc(self.l, e3)),
            base: [e1, e2, esc(-1.0, e3)],
            pol: self.pol.clone(),
            furos: self.furos.clone(),
            l: self.l,
        }
    }

    /// Ponto do sólido de entrada: `o + q0·e1 + q1·e2 + z·e3`.
    fn ponto(&self, q: [f64; 2], z: f64) -> V3 {
        let [e1, e2, e3] = self.base;
        soma(self.o, soma(esc(q[0], e1), soma(esc(q[1], e2), esc(z, e3))))
    }

    /// Sólido por faces, com a orientação de cada face sorteada (o sentido das faces não é confiável).
    fn solido(&self, s: &mut Sorteio) -> SolidoConcreto {
        let mut contornos: Vec<Vec<[f64; 2]>> = vec![self.pol.clone()];
        contornos.extend(self.furos.iter().cloned());
        let mut faces: Vec<FaceConcreto> = Vec::new();
        let tampa = |z: f64| -> FaceConcreto {
            contornos
                .iter()
                .map(|c| c.iter().map(|q| self.ponto(*q, z)).collect())
                .collect()
        };
        faces.push(tampa(0.0));
        faces.push(tampa(self.l));
        for c in &contornos {
            let n = c.len();
            for i in 0..n {
                let (a, b) = (c[i], c[(i + 1) % n]);
                faces.push(vec![vec![
                    self.ponto(a, 0.0),
                    self.ponto(b, 0.0),
                    self.ponto(b, self.l),
                    self.ponto(a, self.l),
                ]]);
            }
        }
        for face in faces.iter_mut() {
            if s.u() < 0.5 {
                for laco in face.iter_mut() {
                    laco.reverse();
                }
            }
        }
        faces
    }
}

/// Folga mínima dos pontos às faces de um prisma de entrada (`-1` se algum ponto está fora dele ou num furo).
fn medir(e: &Entrada, pts: &[V3]) -> f64 {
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

/// Ponto dentro do polígono (par-ímpar).
fn dentro(q: [f64; 2], pol: &[[f64; 2]]) -> bool {
    let mut r = false;
    let n = pol.len();
    for i in 0..n {
        let (a, b) = (pol[i], pol[(i + 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1]) {
            let x = a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if q[0] < x {
                r = !r;
            }
        }
    }
    r
}

/// Distância do ponto à borda do polígono.
fn dist_borda(q: [f64; 2], pol: &[[f64; 2]]) -> f64 {
    let n = pol.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pol[i], pol[(i + 1) % n]);
            let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = vx * vx + vy * vy;
            let t = if len2 > 0.0 {
                (((q[0] - a[0]) * vx + (q[1] - a[1]) * vy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (px, py) = (a[0] + t * vx - q[0], a[1] + t * vy - q[1]);
            (px * px + py * py).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// Eixos de um conjunto, em metros (a mesma leitura dos testes de `aco_lista`).
fn eixos_do(novo: &NovoConjunto) -> Vec<Vec<V3>> {
    let mut reg = RegistroConjuntos::default();
    reg.inserir(&ListaDeFerros::default(), novo.clone())
        .expect("inserir conjunto");
    reg.conjuntos[0].eixos_m(0.05).expect("eixos do conjunto")
}

fn pontos_de(novos: &[NovoConjunto]) -> Vec<V3> {
    novos
        .iter()
        .flat_map(|n| eixos_do(n).into_iter().flatten())
        .collect()
}

fn peca_de(solido: SolidoConcreto, aberturas: Vec<SolidoConcreto>) -> PecaConcreto {
    PecaConcreto {
        id: "#1".to_owned(),
        tipo: "laje".to_owned(),
        nome: "peça de teste".to_owned(),
        solidos: vec![solido],
        aberturas,
    }
}

/// Valor padrão de cada campo da receita, pelo mesmo caminho da janela.
fn padroes(s: &SolidoIfc, tipo: TipoArmacao) -> Vec<(String, CampoJanela)> {
    padroes_da_tabela(&campos_da_receita(s, tipo))
}

/// Põe o valor de um campo (pelo id) na lista de padrões.
fn ajusta(campos: &mut [(String, CampoJanela)], id: &str, valor: CampoJanela) {
    for (chave, v) in campos.iter_mut() {
        if chave == id {
            *v = valor.clone();
        }
    }
}

/// Índice de uma bitola em `Bitola::TODAS` (o do Choice).
fn indice(b: Bitola) -> usize {
    Bitola::TODAS.iter().position(|x| *x == b).unwrap_or(0)
}

/// Acumulado de um grupo do oráculo: recusas (até 10%) e falhas de folga ou de lado.
struct Grupo {
    nome: &'static str,
    total: usize,
    recusas: usize,
    folga_min: f64,
    falhas: Vec<String>,
}

impl Grupo {
    fn novo(nome: &'static str) -> Self {
        Self {
            nome,
            total: 0,
            recusas: 0,
            folga_min: f64::INFINITY,
            falhas: Vec::new(),
        }
    }

    fn folga(&mut self, f: f64, amostra: usize) {
        self.folga_min = self.folga_min.min(f);
        if f < FOLGA_MIN {
            self.falha(format!("amostra {amostra}: folga {f:.9} m"));
        }
    }

    fn falha(&mut self, texto: String) {
        // guarda só as primeiras falhas: o resto vira contagem na mensagem final
        if self.falhas.len() < 10 {
            self.falhas.push(texto);
        } else {
            self.falhas.push(String::from("…"));
        }
    }

    /// Fecha o grupo: recusas até 10% e nenhuma falha; imprime os valores medidos.
    #[allow(clippy::print_stderr)]
    fn fecha(&self) {
        let mut linha = String::new();
        let _ = write!(
            linha,
            "{}: {} amostras, {} recusas, folga mínima {:.6} m (limite {:.6})",
            self.nome, self.total, self.recusas, self.folga_min, FOLGA_MIN
        );
        eprintln!("{linha}");
        assert!(
            self.recusas * RECUSAS_MAX_DIVISOR <= self.total,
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

/// Direção do lado positivo (`s_w·e3`) e da direção 1 esperada, segundo a regra do módulo.
fn direcao_1_esperada(e3: V3, angulo: f64) -> (V3, V3) {
    let (sinal, eixo) = lado(e3);
    let np = esc(sinal, e3);
    let r = if eixo == Eixo::Z {
        unit(sub([1.0, 0.0, 0.0], esc(dot([1.0, 0.0, 0.0], np), np)))
    } else {
        unit(cross([0.0, 0.0, 1.0], np))
    };
    let d = soma(esc(angulo.cos(), r), esc(angulo.sin(), cross(np, r)));
    (np, d)
}

/// Um eixo de barra é paralelo (ou perpendicular) à direção `d`, com folga de 1e-6 (seno ou cosseno).
fn paralelo_ou_perpendicular(eixo: &[V3], d: V3) -> (bool, bool) {
    let Some(v) = eixo
        .first()
        .zip(eixo.last())
        .map(|(a, b)| unit(sub(*b, *a)))
    else {
        return (false, false);
    };
    let par = norma(cross(v, d)) < 1e-6;
    let perp = dot(v, d).abs() < 1e-6;
    (par, perp)
}

/// Confere a direção 1 de uma placa: cada barra é paralela ou perpendicular a `d`, e há ao menos uma paralela.
fn confere_direcao(novos: &[NovoConjunto], d: V3) -> Result<(), String> {
    let mut alguma_paralela = false;
    for novo in novos {
        for eixo in eixos_do(novo) {
            let (par, perp) = paralelo_ou_perpendicular(&eixo, d);
            if !par && !perp {
                return Err("barra fora da direção 1 e da 2".to_owned());
            }
            alguma_paralela |= par;
        }
    }
    if alguma_paralela {
        Ok(())
    } else {
        Err("nenhuma barra na direção 1".to_owned())
    }
}

// ----------------------------------------------------------------- receitas, proposta, lado e nomes

fn solido_de(e: &Entrada, s: &mut Sorteio) -> SolidoIfc {
    let peca = peca_de(e.solido(s), Vec::new());
    solido_ifc(&peca, 0).expect("sólido reconhecido")
}

#[test]
fn receitas_e_proposta_de_caixas_de_cada_tipo() {
    let mut s = Sorteio(0x6D2A_0001);
    let casos = [
        // (medidas em m, receita proposta esperada)
        ([0.3, 0.3, 3.0], TipoArmacao::Pilar),
        ([6.0, 0.3, 0.6], TipoArmacao::Viga),
        ([10.0, 0.3, 3.0], TipoArmacao::Parede),
        ([6.0, 4.0, 0.3], TipoArmacao::Laje),
    ];
    for (m, esperado) in casos {
        let e = Entrada::caixa([0.0, 0.0, 0.0], rot_z(0.4), m);
        let sol = solido_de(&e, &mut s);
        assert_eq!(proposta(&sol), esperado, "medidas {m:?}");
        assert_eq!(
            receitas(&sol),
            vec![
                TipoArmacao::Pilar,
                TipoArmacao::Viga,
                TipoArmacao::Parede,
                TipoArmacao::Laje
            ]
        );
        assert!(!sem_proposta(&sol));
    }
}

#[test]
fn parede_com_janela_so_tem_laje() {
    let mut s = Sorteio(0x6D2A_0002);
    let parede = Entrada::caixa([0.0, 0.0, 0.0], rot_z(0.0), [6.0, 0.3, 3.0]);
    let janela = Entrada::caixa([0.0, 0.0, 0.0], rot_z(0.0), [1.0, 1.0, 1.0]);
    let peca = peca_de(parede.solido(&mut s), vec![janela.solido(&mut s)]);
    let sol = solido_ifc(&peca, 0).expect("parede com janela");
    assert!(sol.vazada);
    assert_eq!(receitas(&sol), vec![TipoArmacao::Laje]);
    assert_eq!(proposta(&sol), TipoArmacao::Laje);
    let erro = conta_ifc(&sol, TipoArmacao::Parede, &padroes(&sol, TipoArmacao::Laje)).unwrap_err();
    assert_eq!(erro, "a peça com vãos só tem a receita de placa");
}

#[test]
fn prisma_em_l_deitado_so_tem_laje() {
    let mut s = Sorteio(0x6D2A_0003);
    let pol = vec![
        [0.0, 0.0],
        [6.0, 0.0],
        [6.0, 1.0],
        [1.0, 1.0],
        [1.0, 4.0],
        [0.0, 4.0],
    ];
    let e = Entrada {
        o: [0.0, 0.0, 0.0],
        base: rot_z(0.0),
        pol,
        furos: Vec::new(),
        l: 0.3,
    };
    let sol = solido_de(&e, &mut s);
    assert!(!sol.vazada);
    assert_eq!(receitas(&sol), vec![TipoArmacao::Laje]);
    assert_eq!(proposta(&sol), TipoArmacao::Laje);
    assert!(!sem_proposta(&sol));
    let erro = conta_ifc(&sol, TipoArmacao::Viga, &padroes(&sol, TipoArmacao::Laje)).unwrap_err();
    assert_eq!(erro, "a peça não é uma caixa; só tem a receita de placa");
}

#[test]
fn prisma_comprido_de_secao_l_nao_tem_receita() {
    let mut s = Sorteio(0x6D2A_0004);
    let pol = vec![
        [0.0, 0.0],
        [0.3, 0.0],
        [0.3, 0.1],
        [0.1, 0.1],
        [0.1, 0.3],
        [0.0, 0.3],
    ];
    let e = Entrada {
        o: [0.0, 0.0, 0.0],
        base: rot_z(0.0),
        pol,
        furos: Vec::new(),
        l: 6.0,
    };
    let sol = solido_de(&e, &mut s);
    assert!(sem_proposta(&sol));
    assert_eq!(receitas(&sol), vec![TipoArmacao::Laje]);
}

#[test]
fn lado_dos_eixos_e_empates() {
    assert_eq!(lado([0.0, 0.0, 1.0]), (1.0, Eixo::Z));
    assert_eq!(lado([0.0, 0.0, -1.0]), (-1.0, Eixo::Z));
    assert_eq!(lado([1.0, 0.0, 0.0]), (1.0, Eixo::X));
    assert_eq!(lado([-1.0, 0.0, 0.0]), (-1.0, Eixo::X));
    assert_eq!(lado([0.0, 1.0, 0.0]), (1.0, Eixo::Y));
    assert_eq!(lado([0.0, -1.0, 0.0]), (-1.0, Eixo::Y));
    // 45° exato na vertical: cai em Z (o cosseno de 45° vale com a folga da tolerância)
    let r = std::f64::consts::FRAC_1_SQRT_2;
    assert_eq!(lado([r, 0.0, r]), (1.0, Eixo::Z));
    // empate horizontal (|x| = |y|) vai para X
    assert_eq!(lado([r, r, 0.0]), (1.0, Eixo::X));
    // 30° do plano horizontal: horizontal, com a componente X dominante
    let (c30, s30) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    assert_eq!(lado([c30, 0.0, s30]), (1.0, Eixo::X));
    assert_eq!(lado([s30, c30, 0.0]), (1.0, Eixo::Y));
    assert_eq!(lado([-c30, 0.0, -s30]), (-1.0, Eixo::X));
}

#[test]
fn nomes_do_lado_e_do_nome_da_receita() {
    assert_eq!(nomes_do_lado(Eixo::Z), ("Inferior", "Superior"));
    assert_eq!(nomes_do_lado(Eixo::X), ("Lado −X", "Lado +X"));
    assert_eq!(nomes_do_lado(Eixo::Y), ("Lado −Y", "Lado +Y"));
    let mut s = Sorteio(0x6D2A_0005);
    let deitada = solido_de(
        &Entrada::caixa([0.0; 3], rot_z(0.0), [6.0, 4.0, 0.3]),
        &mut s,
    );
    assert_eq!(nome_da_receita(&deitada, TipoArmacao::Laje), "laje");
    assert_eq!(nome_da_receita(&deitada, TipoArmacao::Pilar), "pilar");
    let base_em_pe = [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
    let em_pe = solido_de(
        &Entrada::caixa([0.0; 3], base_em_pe, [6.0, 3.0, 0.3]),
        &mut s,
    );
    assert_eq!(nome_da_receita(&em_pe, TipoArmacao::Laje), "placa");
}

#[test]
fn origem_e_nome_curto() {
    assert_eq!(ler_origem_ifc("#803.0"), Some(("#803".to_owned(), 0)));
    assert_eq!(ler_origem_ifc("a.b.3"), Some(("a.b".to_owned(), 3)));
    assert_eq!(ler_origem_ifc("#803"), None);
    assert_eq!(ler_origem_ifc("#803.x"), None);
    assert_eq!(nome_curto("   "), "sem nome");
    assert_eq!(nome_curto("  Pilar P1  "), "Pilar P1");
    let quarenta = "a".repeat(40);
    assert_eq!(nome_curto(&quarenta), quarenta);
    let quarenta_e_um = format!("{}b", "a".repeat(40));
    let curto = nome_curto(&quarenta_e_um);
    assert_eq!(curto.chars().count(), 40);
    assert_eq!(
        curto,
        format!("{}…{}", "a".repeat(25), "a".repeat(13) + "b")
    );
}

// ----------------------------------------------------------------- assinatura

fn peca_com_caixa(o: V3, m: [f64; 3], aberturas: Vec<SolidoConcreto>) -> PecaConcreto {
    let mut s = Sorteio(0x6D2A_00A1);
    let e = Entrada::caixa(o, rot_z(0.0), m);
    peca_de(e.solido(&mut s), aberturas)
}

#[test]
fn assinatura_ida_e_volta_de_texto() {
    let peca = peca_com_caixa([1.0, 2.0, 0.5], [2.0, 1.0, 3.0], Vec::new());
    let a = assinatura(&peca, 0).expect("assinatura");
    let texto = a.para_texto();
    assert_eq!(texto.split_whitespace().count(), 14);
    let volta = Assinatura::de_texto(&texto).expect("texto lido");
    assert!(a.iguais(&volta));
    assert!(Assinatura::de_texto("1 2 3").is_none());
    assert!(Assinatura::de_texto("1 2 3 4 5 6 7 8 9 10 11 12 13 14 15").is_none());
    assert!(Assinatura::de_texto("1 2 3 4 5 6 7 8 9 10 11 12 13 x").is_none());
    assert!(Assinatura::de_texto("1 2 3 4 5 6 7 8 9 10 11 12 13 NaN").is_none());
}

#[test]
fn assinatura_transladada_meio_mm_e_igual_e_2_mm_e_outra() {
    let base = assinatura(
        &peca_com_caixa([1.0, 2.0, 0.5], [2.0, 1.0, 3.0], Vec::new()),
        0,
    )
    .expect("base");
    let meio = assinatura(
        &peca_com_caixa([1.0005, 2.0, 0.5], [2.0, 1.0, 3.0], Vec::new()),
        0,
    )
    .expect("meio mm");
    let dois = assinatura(
        &peca_com_caixa([1.002, 2.0, 0.5], [2.0, 1.0, 3.0], Vec::new()),
        0,
    )
    .expect("dois mm");
    assert!(base.mesma_peca(&meio));
    assert!(base.iguais(&meio));
    assert!(!base.mesma_peca(&dois));
}

#[test]
fn assinatura_com_janela_a_mais_e_mesma_peca_mas_nao_igual() {
    let sem = assinatura(&peca_com_caixa([0.0; 3], [4.0, 1.0, 3.0], Vec::new()), 0).expect("s");
    let janela = {
        let mut s = Sorteio(0x6D2A_00A2);
        // atravessa a espessura (eixo Y) e fica dentro do contorno
        Entrada::caixa([0.5, 0.0, 0.2], rot_z(0.0), [1.0, 2.0, 1.0]).solido(&mut s)
    };
    let com = assinatura(&peca_com_caixa([0.0; 3], [4.0, 1.0, 3.0], vec![janela]), 0).expect("c");
    assert!(sem.mesma_peca(&com));
    assert!(!sem.iguais(&com));
}

#[test]
fn assinatura_nao_muda_com_ordem_e_sentido_das_faces() {
    let mut s1 = Sorteio(0x6D2A_00A3);
    let mut s2 = Sorteio(0x6D2A_00A4);
    let e = Entrada::caixa([0.0; 3], rot_z(0.3), [2.0, 1.5, 4.0]);
    let a = assinatura(&peca_de(e.solido(&mut s1), Vec::new()), 0).expect("a");
    let mut invertido = e.solido(&mut s2);
    invertido.reverse();
    let b = assinatura(&peca_de(invertido, Vec::new()), 0).expect("b");
    assert!(a.iguais(&b));
}

#[test]
fn assinatura_em_utm_tem_area_de_coordenada_local() {
    let local = assinatura(&peca_com_caixa([0.0; 3], [2.0, 1.0, 3.0], Vec::new()), 0).expect("l");
    let utm = assinatura(&peca_com_caixa(UTM, [2.0, 1.0, 3.0], Vec::new()), 0).expect("u");
    // caixa 2 × 1 × 3: superfície 2·(2·1 + 2·3 + 1·3) = 22 m²
    assert!((local.area - 22.0).abs() < 1e-6);
    assert!((local.area - utm.area).abs() < 1e-9);
    assert!((local.liquida - utm.liquida).abs() < 1e-9);
}

#[test]
fn assinatura_sem_solido_ou_com_coordenada_nao_finita_e_none() {
    let peca = peca_com_caixa([0.0; 3], [1.0, 1.0, 1.0], Vec::new());
    assert!(assinatura(&peca, 1).is_none());
    let mut ruim = peca.clone();
    if let Some(p) = ruim.solidos[0][0][0].get_mut(0) {
        p[0] = f64::NAN;
    }
    assert!(assinatura(&ruim, 0).is_none());
    let vazia = PecaConcreto {
        solidos: vec![Vec::new()],
        ..peca
    };
    assert!(assinatura(&vazia, 0).is_none());
}

// ----------------------------------------------------------------- recusas e textos

#[test]
fn solido_que_nao_e_prisma_reto_sai_com_o_texto() {
    let mut s = Sorteio(0x6D2A_0006);
    let mut sol = Entrada::caixa([0.0; 3], rot_z(0.0), [2.0, 2.0, 2.0]).solido(&mut s);
    // uma face sai do plano: a caixa vira um sólido inclinado (não é prisma reto)
    if let Some(p) = sol[0][0].get_mut(2) {
        p[2] += 0.5;
    }
    let peca = PecaConcreto {
        nome: "viga V1".to_owned(),
        ..peca_de(sol, Vec::new())
    };
    let erro = solido_ifc(&peca, 0).unwrap_err();
    assert!(
        erro.starts_with("o sólido 1 da peça «viga V1» não é prisma reto ("),
        "{erro}"
    );
    assert!(
        erro.ends_with("); arme com TRS_BARRA ou TRS_MALHA"),
        "{erro}"
    );
}

#[test]
fn abertura_que_nao_atravessa_sai_com_o_nome_da_peca() {
    let mut s = Sorteio(0x6D2A_0007);
    let placa = Entrada::caixa([0.0; 3], rot_z(0.0), [4.0, 3.0, 0.2]);
    let janela_curta = Entrada::caixa([1.0, 1.0, 0.1], rot_z(0.0), [1.0, 1.0, 0.05]);
    let peca = peca_de(placa.solido(&mut s), vec![janela_curta.solido(&mut s)]);
    let erro = solido_ifc(&peca, 0).unwrap_err();
    assert_eq!(
        erro,
        "peça «peça de teste»: abertura 1: abertura que não atravessa a peça; arme com TRS_BARRA ou TRS_MALHA"
    );
}

#[test]
fn medidas_e_receitas_em_texto() {
    let mut s = Sorteio(0x6D2A_0008);
    let pilar = solido_de(
        &Entrada::caixa([0.0; 3], rot_z(0.0), [0.3, 0.4, 3.0]),
        &mut s,
    );
    assert_eq!(
        medidas_texto(&pilar, TipoArmacao::Pilar),
        "largura 40 × profundidade 30 × altura 300 cm"
    );
    let viga = solido_de(
        &Entrada::caixa([0.0; 3], rot_z(0.0), [6.0, 0.3, 0.6]),
        &mut s,
    );
    assert_eq!(
        medidas_texto(&viga, TipoArmacao::Viga),
        "largura 30 × altura 60 × comprimento 600 cm"
    );
    let laje = solido_de(
        &Entrada::caixa([0.0; 3], rot_z(0.0), [6.0, 4.0, 0.3]),
        &mut s,
    );
    assert_eq!(
        medidas_texto(&laje, TipoArmacao::Laje),
        "espessura 30 cm, contorno com 4 lados, 0 vão(s)"
    );
}

#[test]
fn laje_bim_campos_intocados_pela_placa_do_ifc() {
    // A laje BIM e a placa do IFC deitada partilham os mesmos campos (ids, rótulos e padrões).
    let mut s = Sorteio(0x6D2A_0009);
    let deitada = solido_de(
        &Entrada::caixa([0.0; 3], rot_z(0.0), [6.0, 4.0, 0.3]),
        &mut s,
    );
    assert_eq!(
        campos_da_receita(&deitada, TipoArmacao::Laje),
        campos_da_laje()
    );
}

#[test]
fn conta_ifc_recusa_receita_que_o_solido_nao_tem() {
    let mut s = Sorteio(0x6D2A_000A);
    let prisma = Entrada {
        o: [0.0; 3],
        base: rot_z(0.0),
        pol: vec![
            [0.0, 0.0],
            [6.0, 0.0],
            [6.0, 1.0],
            [1.0, 1.0],
            [1.0, 4.0],
            [0.0, 4.0],
        ],
        furos: Vec::new(),
        l: 3.0,
    };
    let sol = solido_de(&prisma, &mut s);
    let erro = conta_ifc(&sol, TipoArmacao::Parede, &padroes(&sol, TipoArmacao::Laje)).unwrap_err();
    assert_eq!(erro, "a peça não é uma caixa; só tem a receita de placa");
    let erro = conta_ifc(&sol, TipoArmacao::Sapata, &[]).unwrap_err();
    assert_eq!(erro, "a peça não é uma caixa; só tem a receita de placa");
}

// ----------------------------------------------------------------- oráculos

/// Placa de entrada da amostra `i`: tipo (deitada, em pé ou inclinada), sinal de `w`, UTM e janela no meio.
fn placa_da_amostra(s: &mut Sorteio, i: usize) -> (Entrada, bool) {
    let esp = s.entre(0.12, 0.30);
    let base = match i % 3 {
        0 => rot_z(s.entre(0.0, 2.0 * std::f64::consts::PI)),
        1 => {
            let a = s.entre(0.0, 2.0 * std::f64::consts::PI);
            [
                [0.0, 0.0, 1.0],
                [-a.sin(), a.cos(), 0.0],
                [a.cos(), a.sin(), 0.0],
            ]
        }
        _ => base_livre(s),
    };
    let utm = (i / 6) % 2 == 1;
    let com_janela = (i / 12) % 2 == 1;
    let altura = s.entre(0.0, 5.0);
    let centro = [
        (if utm { UTM[0] } else { 0.0 }) + s.entre(-20.0, 20.0),
        (if utm { UTM[1] } else { 0.0 }) + s.entre(-20.0, 20.0),
        (if utm { UTM[2] } else { 0.0 }) + altura,
    ];
    let (a, b) = (s.entre(2.0, 8.0), s.entre(2.0, 8.0));
    let mut e = Entrada::caixa(centro, base, [a, b, esp]);
    if (i / 3) % 2 == 1 {
        e = e.invertida();
    }
    if com_janela {
        // o vão fica no meio da placa, na frame da entrada (já invertida, se for o caso)
        e.furos = vec![vec![
            [3.0 * a / 8.0, 3.0 * b / 8.0],
            [5.0 * a / 8.0, 3.0 * b / 8.0],
            [5.0 * a / 8.0, 5.0 * b / 8.0],
            [3.0 * a / 8.0, 5.0 * b / 8.0],
        ]];
    }
    (e, com_janela)
}

/// Vão da placa: a caixa que atravessa a espessura no lugar do furo da entrada.
fn janela_da(e: &Entrada, s: &mut Sorteio) -> SolidoConcreto {
    let furo = e.furos[0].clone();
    let o_janela = e.ponto([furo[0][0], furo[0][1]], -0.1);
    let l = e.l + 0.2;
    let pol: Vec<[f64; 2]> = vec![
        [0.0, 0.0],
        [furo[2][0] - furo[0][0], 0.0],
        [furo[2][0] - furo[0][0], furo[2][1] - furo[0][1]],
        [0.0, furo[2][1] - furo[0][1]],
    ];
    Entrada {
        o: o_janela,
        base: e.base,
        pol,
        furos: Vec::new(),
        l,
    }
    .solido(s)
}

#[test]
fn oraculo_placa_do_ifc() {
    let mut s = Sorteio(0x6D2A_1001);
    let mut g = Grupo::novo("placa do IFC");
    let mut amostras_em_pe = 0usize;
    let mut amostras_com_janela = 0usize;
    for i in 0..200 {
        g.total += 1;
        let (e, com_janela) = placa_da_amostra(&mut s, i);
        if com_janela {
            amostras_com_janela += 1;
        }
        // o sólido vem sem o vão; o vão entra como abertura (é o caminho do IFC com porta ou janela)
        let mut sem_vao = e.clone();
        sem_vao.furos.clear();
        let aberturas = if com_janela {
            vec![janela_da(&e, &mut s)]
        } else {
            Vec::new()
        };
        let peca = peca_de(sem_vao.solido(&mut s), aberturas);
        let Ok(sol) = solido_ifc(&peca, 0) else {
            g.recusas += 1;
            continue;
        };
        let campos = padroes(&sol, TipoArmacao::Laje);
        // as duas faces, com 30°: a direção 1 no ângulo digitado
        let (sinal, eixo) = lado(e.base[2]);
        if eixo != Eixo::Z {
            amostras_em_pe += 1;
        }
        let s_w = sinal;
        let (_, d0) = direcao_1_esperada(e.base[2], 0.0);
        let mut camp0 = campos.clone();
        ajusta(&mut camp0, "angulo", CampoJanela::Texto("0".to_owned()));
        let duas = match conta_ifc(&sol, TipoArmacao::Laje, &camp0) {
            Ok(novos) => novos,
            Err(_) => {
                g.recusas += 1;
                continue;
            }
        };
        let f = medir(&e, &pontos_de(&duas));
        g.folga(f, i);
        if let Err(motivo) = confere_direcao(&duas, d0) {
            g.falha(format!("amostra {i}: ângulo 0: {motivo}"));
        }
        // 30° na direção 1
        let mut camp30 = campos.clone();
        ajusta(&mut camp30, "angulo", CampoJanela::Texto("30".to_owned()));
        if let Ok(novos) = conta_ifc(&sol, TipoArmacao::Laje, &camp30) {
            let (_, d30) = direcao_1_esperada(e.base[2], 30f64.to_radians());
            if let Err(motivo) = confere_direcao(&novos, d30) {
                g.falha(format!("amostra {i}: 30°: {motivo}"));
            }
        }
        // só a face positiva: todas as barras no lado positivo; só a negativa: no negativo
        for (lado_ligado, sinal_esperado) in [("sup", 1.0), ("inf", -1.0)] {
            let mut camp = campos.clone();
            let desligada = if lado_ligado == "sup" { "inf" } else { "sup" };
            ajusta(&mut camp, desligada, CampoJanela::Indice(1));
            let Ok(novos) = conta_ifc(&sol, TipoArmacao::Laje, &camp) else {
                g.recusas += 1;
                continue;
            };
            let centro_meio = e.ponto([0.0, 0.0], e.l / 2.0);
            for p in pontos_de(&novos) {
                // s_w · (p − meio)·e3 > 0 é o lado do sup; < 0, o do inf
                let lado_pontos = s_w * dot(sub(p, centro_meio), e.base[2]);
                let deve = sinal_esperado;
                if lado_pontos * deve <= 0.0 {
                    g.falha(format!(
                        "amostra {i}: barra de {lado_ligado} no lado errado"
                    ));
                    break;
                }
            }
        }
    }
    eprintln!("placa: {amostras_em_pe} em pé ou inclinadas, {amostras_com_janela} com janela");
    g.fecha();
}

#[test]
fn oraculo_parede_do_ifc() {
    let mut s = Sorteio(0x6D2A_2001);
    let mut g = Grupo::novo("parede do IFC");
    for i in 0..100 {
        g.total += 1;
        let a = s.entre(0.0, 2.0 * std::f64::consts::PI);
        let base = rot_z(a);
        let (comp, alt, esp) = (s.entre(2.0, 10.0), s.entre(2.0, 5.0), s.entre(0.2, 0.6));
        let centro = if i % 2 == 0 {
            [s.entre(-30.0, 30.0), s.entre(-30.0, 30.0), alt / 2.0]
        } else {
            [
                UTM[0] + s.entre(0.0, 300.0),
                UTM[1] + s.entre(0.0, 300.0),
                UTM[2] + alt / 2.0,
            ]
        };
        let e = Entrada::caixa(centro, base, [comp, esp, alt]);
        let peca = peca_de(e.solido(&mut s), Vec::new());
        let Ok(sol) = solido_ifc(&peca, 0) else {
            g.recusas += 1;
            continue;
        };
        let mut campos = padroes(&sol, TipoArmacao::Parede);
        // bitolas diferentes nos dois lados: o lado «mais» leva Ø16 e Ø12,5; o «menos», Ø10
        ajusta(
            &mut campos,
            "mais_v_bitola",
            CampoJanela::Indice(indice(Bitola::D16)),
        );
        ajusta(
            &mut campos,
            "mais_h_bitola",
            CampoJanela::Indice(indice(Bitola::D12_5)),
        );
        ajusta(
            &mut campos,
            "menos_v_bitola",
            CampoJanela::Indice(indice(Bitola::D10)),
        );
        ajusta(
            &mut campos,
            "menos_h_bitola",
            CampoJanela::Indice(indice(Bitola::D10)),
        );
        let novos = match conta_ifc(&sol, TipoArmacao::Parede, &campos) {
            Ok(n) => n,
            Err(_) => {
                g.recusas += 1;
                continue;
            }
        };
        g.folga(medir(&e, &pontos_de(&novos)), i);
        // «mais» é o lado positivo de `e2` (a espessura): sinal_T · (p − c)·e2 > 0 para as barras de Ø16 e Ø12,5
        let (sinal_t, _) = lado(e.base[1]);
        for novo in &novos {
            let mais = matches!(novo.bitola, Bitola::D16 | Bitola::D12_5);
            for eixo in eixos_do(novo) {
                for p in eixo {
                    let t = sinal_t * dot(sub(p, centro), e.base[1]);
                    if (t > 0.0) != mais {
                        g.falha(format!(
                            "amostra {i}: barra {:?} no lado errado",
                            novo.bitola
                        ));
                    }
                }
            }
        }
    }
    g.fecha();
}

#[test]
fn oraculo_pilar_e_viga_do_ifc() {
    let mut s = Sorteio(0x6D2A_3001);
    let mut gp = Grupo::novo("pilar do IFC");
    let mut gv = Grupo::novo("viga do IFC");
    for i in 0..60 {
        // pilar: seção 20 a 80 cm, altura 250 a 600 cm
        gp.total += 1;
        let a = s.entre(0.0, 2.0 * std::f64::consts::PI);
        let (sx, sy, h) = (s.entre(0.2, 0.8), s.entre(0.2, 0.8), s.entre(2.5, 6.0));
        let centro = if i % 2 == 0 {
            [s.entre(-30.0, 30.0), s.entre(-30.0, 30.0), h / 2.0]
        } else {
            [UTM[0] + 3.0, UTM[1] + 4.0, UTM[2] + h / 2.0]
        };
        let e = Entrada::caixa(centro, rot_z(a), [sx, sy, h]);
        let peca = peca_de(e.solido(&mut s), Vec::new());
        match solido_ifc(&peca, 0) {
            Ok(sol) => {
                let campos = padroes(&sol, TipoArmacao::Pilar);
                match conta_ifc(&sol, TipoArmacao::Pilar, &campos) {
                    Ok(novos) => gp.folga(medir(&e, &pontos_de(&novos)), i),
                    Err(_) => gp.recusas += 1,
                }
            }
            Err(_) => gp.recusas += 1,
        }
        // viga: largura 20 a 60 cm, altura 30 a 100 cm, vão 300 a 800 cm; inferior Ø16, superior Ø10
        gv.total += 1;
        let (l, w, hv) = (s.entre(3.0, 8.0), s.entre(0.2, 0.6), s.entre(0.3, 1.0));
        let c = if i % 2 == 0 {
            [s.entre(-30.0, 30.0), s.entre(-30.0, 30.0), hv / 2.0]
        } else {
            [UTM[0] + 3.0, UTM[1] + 4.0, UTM[2] + hv / 2.0]
        };
        let ev = Entrada::caixa(c, rot_z(a), [l, w, hv]);
        let peca_v = peca_de(ev.solido(&mut s), Vec::new());
        match solido_ifc(&peca_v, 0) {
            Ok(sol) => {
                let mut campos = padroes(&sol, TipoArmacao::Viga);
                ajusta(
                    &mut campos,
                    "inf_bitola",
                    CampoJanela::Indice(indice(Bitola::D16)),
                );
                ajusta(
                    &mut campos,
                    "sup_bitola",
                    CampoJanela::Indice(indice(Bitola::D10)),
                );
                match conta_ifc(&sol, TipoArmacao::Viga, &campos) {
                    Ok(novos) => {
                        gv.folga(medir(&ev, &pontos_de(&novos)), i);
                        // a viga: `inf` (Ø16) embaixo, `sup` (Ø10) em cima; estribos e pele (outras bitolas) cruzam a altura
                        for novo in novos
                            .iter()
                            .filter(|n| matches!(n.bitola, Bitola::D16 | Bitola::D10))
                        {
                            let embaixo = novo.bitola == Bitola::D16;
                            for eixo in eixos_do(novo) {
                                for p in eixo {
                                    if (p[2] < c[2]) != embaixo {
                                        gv.falha(format!(
                                            "amostra {i}: barra de {:?} no lugar errado",
                                            novo.bitola
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    Err(_) => gv.recusas += 1,
                }
            }
            Err(_) => gv.recusas += 1,
        }
    }
    gp.fecha();
    gv.fecha();
}

#[test]
fn enderecos_de_aberturas_e_o_texto_da_origem() {
    // ida e volta da origem `<id>.<k>` e o índice da peça com dois sólidos
    let mut s = Sorteio(0x6D2A_4001);
    let e = Entrada::caixa([0.0; 3], rot_z(0.0), [1.0, 1.0, 1.0]);
    let peca = PecaConcreto {
        id: "#803".to_owned(),
        solidos: vec![e.solido(&mut s), e.solido(&mut s)],
        ..peca_de(Vec::new(), Vec::new())
    };
    let sol = solido_ifc(&peca, 1).expect("segundo sólido");
    assert_eq!(sol.origem_texto(), "#803.1");
    assert_eq!(sol.solidos, 2);
    assert_eq!(
        ler_origem_ifc(&sol.origem_texto()),
        Some(("#803".to_owned(), 1))
    );
}

#[test]
fn rotulos_da_placa_em_pe_sao_os_do_briefing() {
    // placa em pé (w no eixo X): as faces são «Malha no lado −X» e «Malha no lado +X»; direções com «Lado −X, …»
    let mut s = Sorteio(0x6D2A_000B);
    let base_em_pe = [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
    let em_pe = solido_de(
        &Entrada::caixa([0.0; 3], base_em_pe, [6.0, 3.0, 0.3]),
        &mut s,
    );
    let campos = campos_da_receita(&em_pe, TipoArmacao::Laje);
    let rotulo = |id: &str| {
        campos
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.rotulo.clone())
            .unwrap_or_default()
    };
    assert_eq!(rotulo("inf"), "Malha no lado −X");
    assert_eq!(rotulo("sup"), "Malha no lado +X");
    assert_eq!(rotulo("inf_bitola1"), "Lado −X, direção 1: bitola");
    assert_eq!(
        rotulo("sup_esp2"),
        "Lado +X, direção 2: espaçamento máximo (cm)"
    );
    assert_eq!(
        rotulo("angulo"),
        "Ângulo da direção 1 em relação à horizontal (graus)"
    );
    // os ids são os da laje BIM
    let ids: Vec<&str> = campos.iter().map(|c| c.id).collect();
    let ids_bim: Vec<&str> = campos_da_laje().iter().map(|c| c.id).collect();
    assert_eq!(ids, ids_bim);
}

/// Oráculo da revisão da 6D2a: mede contra o POLIEDRO de entrada (faces do sólido e dos vãos), sem usar nenhuma
/// função de `armar_ifc` (nem `lado`), e percorre a barra inteira (os testes de cima só olham os vértices do eixo,
/// e uma barra reta que atravessa um vão não tem vértice nele).
mod revisao {
    use super::*;

    /// Passo da amostragem ao longo da barra, em metros.
    const PASSO: f64 = 0.05;

    struct FacePlana {
        n: V3,
        p: V3,
        lacos: Vec<Vec<V3>>,
        /// Eixos do plano, para o par-ímpar.
        a: V3,
        b: V3,
    }

    /// Sólido por faces, em coordenadas relativas a `p0`.
    pub(super) struct Poliedro {
        p0: V3,
        faces: Vec<FacePlana>,
    }

    fn dist_seg(p: V3, a: V3, b: V3) -> f64 {
        let ab = sub(b, a);
        let l2 = dot(ab, ab);
        let t = if l2 > 0.0 {
            (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        norma(sub(p, soma(a, esc(t, ab))))
    }

    impl FacePlana {
        /// Ponto do plano da face dentro dela (par-ímpar sobre todos os laços: o sentido deles não conta).
        fn contem(&self, q: V3) -> bool {
            let r = sub(q, self.p);
            let q2 = [dot(r, self.a), dot(r, self.b)];
            self.lacos.iter().fold(false, |acc, laco| {
                let pol: Vec<[f64; 2]> = laco
                    .iter()
                    .map(|v| {
                        let d = sub(*v, self.p);
                        [dot(d, self.a), dot(d, self.b)]
                    })
                    .collect();
                acc != dentro(q2, &pol)
            })
        }

        fn dist(&self, p: V3) -> f64 {
            let h = dot(sub(p, self.p), self.n);
            if self.contem(sub(p, esc(h, self.n))) {
                return h.abs();
            }
            self.lacos
                .iter()
                .flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()])))
                .map(|(a, b)| dist_seg(p, a, b))
                .fold(f64::INFINITY, f64::min)
        }
    }

    impl Poliedro {
        pub(super) fn novo(s: &SolidoConcreto) -> Self {
            let p0 = s[0][0][0];
            let faces = s
                .iter()
                .map(|f| {
                    let lacos: Vec<Vec<V3>> = f
                        .iter()
                        .map(|l| l.iter().map(|p| sub(*p, p0)).collect())
                        .collect();
                    let l = &lacos[0];
                    let mut nn = [0.0; 3];
                    for i in 0..l.len() {
                        nn = soma(nn, cross(sub(l[i], l[0]), sub(l[(i + 1) % l.len()], l[0])));
                    }
                    let n = unit(nn);
                    let ajuda = if n[0].abs() < 0.6 {
                        [1.0, 0.0, 0.0]
                    } else {
                        [0.0, 1.0, 0.0]
                    };
                    let a = unit(cross(n, ajuda));
                    FacePlana {
                        n,
                        p: l[0],
                        a,
                        b: cross(n, a),
                        lacos,
                    }
                })
                .collect();
            Self { p0, faces }
        }

        /// Dentro do sólido (paridade de três raios, por maioria).
        pub(super) fn dentro(&self, p: V3) -> bool {
            let p = sub(p, self.p0);
            let raios = [
                unit([0.312_7, 0.541_3, 0.779_1]),
                unit([-0.713_1, 0.219_7, 0.665_3]),
                unit([0.123_1, -0.871_9, 0.473_7]),
            ];
            let votos = raios
                .iter()
                .filter(|r| {
                    let n = self
                        .faces
                        .iter()
                        .filter(|f| {
                            let den = dot(**r, f.n);
                            if den.abs() < 1e-9 {
                                return false;
                            }
                            let t = dot(sub(f.p, p), f.n) / den;
                            t > 0.0 && f.contem(soma(p, esc(t, **r)))
                        })
                        .count();
                    n % 2 == 1
                })
                .count();
            votos >= 2
        }

        pub(super) fn dist(&self, p: V3) -> f64 {
            let p = sub(p, self.p0);
            self.faces
                .iter()
                .map(|f| f.dist(p))
                .fold(f64::INFINITY, f64::min)
        }
    }

    /// Pontos ao longo das barras (vértices e pontos a cada `PASSO`).
    pub(super) fn amostrar(novos: &[NovoConjunto], passo: f64) -> Vec<V3> {
        let mut pts = Vec::new();
        for novo in novos {
            for eixo in eixos_do(novo) {
                for w in eixo.windows(2) {
                    let n = (norma(sub(w[1], w[0])) / passo).ceil().max(1.0) as usize;
                    for i in 0..n {
                        pts.push(soma(w[0], esc(i as f64 / n as f64, sub(w[1], w[0]))));
                    }
                }
                pts.push(*eixo.last().unwrap());
            }
        }
        pts
    }

    /// Folga mínima ao sólido e aos vãos; `Err` com o 1º ponto fora do concreto.
    pub(super) fn folga(
        solido: &SolidoConcreto,
        vaos: &[SolidoConcreto],
        novos: &[NovoConjunto],
        passo: f64,
    ) -> Result<f64, String> {
        let s = Poliedro::novo(solido);
        let vs: Vec<Poliedro> = vaos.iter().map(Poliedro::novo).collect();
        let mut m = f64::INFINITY;
        for p in amostrar(novos, passo) {
            if !s.dentro(p) {
                return Err(format!("fora do sólido: {p:?}"));
            }
            m = m.min(s.dist(p));
            for (j, v) in vs.iter().enumerate() {
                if v.dentro(p) {
                    return Err(format!("dentro do vão {j}: {p:?}"));
                }
                m = m.min(v.dist(p));
            }
        }
        Ok(m)
    }

    /// Inteiro de 0 a `n − 1`.
    fn sorteia(s: &mut Sorteio, n: usize) -> usize {
        ((s.u() * n as f64) as usize).min(n - 1)
    }

    fn em_ordem_qualquer(mut sol: SolidoConcreto, s: &mut Sorteio) -> SolidoConcreto {
        for i in (1..sol.len()).rev() {
            let j = sorteia(s, i + 1);
            sol.swap(i, j);
        }
        for f in sol.iter_mut() {
            for l in f.iter_mut() {
                let k = sorteia(s, l.len());
                l.rotate_left(k);
            }
        }
        sol
    }

    fn muda(campos: &mut [(String, CampoJanela)], pares: &[(&str, &str)]) {
        for (id, v) in pares {
            assert!(campos.iter().any(|(c, _)| c == id), "campo {id}");
            ajusta(campos, id, CampoJanela::Texto((*v).to_owned()));
        }
    }

    fn bit(campos: &mut [(String, CampoJanela)], id: &str, b: Bitola) {
        assert!(campos.iter().any(|(c, _)| c == id), "campo {id}");
        ajusta(campos, id, CampoJanela::Indice(indice(b)));
    }

    /// Placa: a face certa, com a bitola certa em cada direção, no ângulo certo, dentro e fora dos vãos. A normal do
    /// lado positivo e os nomes saem do sorteio, não de `lado`.
    #[test]
    fn placa_contra_o_poliedro_de_entrada() {
        let mut s = Sorteio(0x0_6D2A);
        let (mut recusas, mut conferidas, mut folga_min) = (0, 0, f64::INFINITY);
        let mut em_pe = 0;
        // a malha encosta a direção pedida num lado do contorno quase paralelo a ela (regra da biblioteca)
        let alinhada = tol::ALINHAMENTO_BARRA_GRAUS.to_radians() + 1e-6;
        for i in 0..60 {
            let (a, b, l) = (s.entre(2.5, 7.0), s.entre(2.5, 7.0), s.entre(0.16, 0.35));
            let az = s.entre(0.0, std::f64::consts::TAU);
            // normal positiva `np` e o nome esperado dela
            let (np, nome_mais, deitada) = match i % 4 {
                0 => ([0.0, 0.0, 1.0], "Superior", true),
                1 | 2 => {
                    // em pé, ou inclinada até 40° da vertical da parede; azimute longe da diagonal
                    let t = if i % 4 == 1 { 0.0 } else { s.entre(-0.7, 0.7) };
                    let quad = sorteia(&mut s, 2);
                    let d = s.entre(-0.75, 0.75);
                    let h: V3 = if quad == 0 {
                        [d.cos(), d.sin(), 0.0]
                    } else {
                        [d.sin(), d.cos(), 0.0]
                    };
                    let n = unit([h[0], h[1], t.tan()]);
                    (n, if quad == 0 { "Lado +X" } else { "Lado +Y" }, false)
                }
                _ => {
                    // rampa: até 40° da horizontal
                    let t: f64 = s.entre(0.05, 0.7);
                    (
                        [az.cos() * t.sin(), az.sin() * t.sin(), t.cos()],
                        "Superior",
                        true,
                    )
                }
            };
            if !deitada {
                em_pe += 1;
            }
            // base do plano: girada de um ângulo qualquer em torno da normal
            let ajuda = if np[2].abs() < 0.9 {
                [0.0, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            let h0 = unit(cross(ajuda, np));
            let v0 = cross(np, h0);
            let g = if i % 5 == 0 { 0.0 } else { s.entre(0.0, 3.0) };
            let e1 = soma(esc(g.cos(), h0), esc(g.sin(), v0));
            let mut base = [e1, cross(np, e1), np];
            if s.u() < 0.5 {
                base = [base[1], base[0], esc(-1.0, np)];
            }
            let c: V3 = if i % 2 == 0 {
                [3.0, -2.0, 1.0]
            } else {
                [650_123.456, 7_000_987.654, 312.3]
            };
            let e = Entrada::caixa(c, base, [a, b, l]);
            let solido = em_ordem_qualquer(e.solido(&mut s), &mut s);
            // vãos: janela no meio e porta na borda, atravessando com sobra
            let mut vaos = Vec::new();
            if i % 3 > 0 {
                let mut vao = |de: [f64; 2], ate: [f64; 2]| {
                    let v = Entrada {
                        o: e.ponto(de, -0.07),
                        base,
                        pol: vec![
                            [0.0, 0.0],
                            [ate[0] - de[0], 0.0],
                            [ate[0] - de[0], ate[1] - de[1]],
                            [0.0, ate[1] - de[1]],
                        ],
                        furos: Vec::new(),
                        l: l + 0.2,
                    };
                    let cru = v.solido(&mut s);
                    vaos.push(em_ordem_qualquer(cru, &mut s));
                };
                vao([0.4 * a, 0.45 * b], [0.6 * a, 0.7 * b]);
                if i % 3 == 2 {
                    vao([0.1 * a, 0.0], [0.3 * a, 0.35 * b]);
                }
            }
            let peca = peca_de(solido.clone(), vaos.clone());
            let sol = solido_ifc(&peca, 0).unwrap_or_else(|m| panic!("amostra {i}: {m}"));
            assert_eq!(sol.vazada, !vaos.is_empty());
            // direção 1 com ângulo 0, visto do lado positivo: +X projetado (deitada) ou a horizontal para a direita
            let r = if deitada {
                unit(sub([1.0, 0.0, 0.0], esc(np[0], np)))
            } else {
                unit(cross([0.0, 0.0, 1.0], np))
            };
            for (graus, face) in [(0.0f64, "sup"), (0.0, "inf"), (30.0, "sup"), (-70.0, "inf")] {
                let mut campos = padroes(&sol, TipoArmacao::Laje);
                muda(&mut campos, &[("angulo", &format!("{graus}"))]);
                let outra = if face == "sup" { "inf" } else { "sup" };
                ajusta(&mut campos, outra, CampoJanela::Indice(1));
                bit(&mut campos, &format!("{face}_bitola1"), Bitola::D16);
                bit(&mut campos, &format!("{face}_bitola2"), Bitola::D8);
                let nome = campos_da_receita(&sol, TipoArmacao::Laje)
                    .iter()
                    .find(|k| k.id == "sup_bitola1")
                    .map(|k| k.rotulo.clone())
                    .unwrap();
                assert!(nome.starts_with(nome_mais), "amostra {i}: {nome}");
                let Ok(novos) = conta_ifc(&sol, TipoArmacao::Laje, &campos) else {
                    recusas += 1;
                    continue;
                };
                let f = folga(&solido, &vaos, &novos, PASSO)
                    .unwrap_or_else(|m| panic!("amostra {i} {face} {graus}: {m}"));
                assert!(f > 0.03 - 2e-4, "amostra {i}: folga {f}");
                folga_min = folga_min.min(f);
                let gr = graus.to_radians();
                let d1 = soma(esc(gr.cos(), r), esc(gr.sin(), cross(np, r)));
                let d2 = cross(np, d1);
                let sinal = if face == "sup" { 1.0 } else { -1.0 };
                assert!(novos.iter().any(|n| n.bitola == Bitola::D16));
                assert!(novos.iter().any(|n| n.bitola == Bitola::D8));
                for n in &novos {
                    let d = if n.bitola == Bitola::D16 { d1 } else { d2 };
                    let raio = n.bitola.diametro_cm() / 200.0;
                    for eixo in eixos_do(n) {
                        let v = unit(sub(eixo[eixo.len() - 1], eixo[0]));
                        assert!(
                            norma(cross(v, d)) < alinhada,
                            "amostra {i} {face} {graus}°: {:?} fora da direção: {v:?} × {d1:?} {d2:?} np {np:?} L {}",
                            n.bitola,
                            norma(sub(eixo[eixo.len() - 1], eixo[0]))
                        );
                        for p in eixo {
                            // profundidade a partir da face do lado pedido: no máximo c + 16 + 8 mm
                            let z = l / 2.0 - sinal * dot(sub(p, c), np);
                            assert!(
                                z > 0.03 + raio - 1e-4 && z < 0.03 + 0.025,
                                "amostra {i} {face}: {:?} a {z} m da face",
                                n.bitola
                            );
                        }
                    }
                }
                conferidas += 1;
            }
        }
        eprintln!(
            "placa (revisão): {conferidas} contas conferidas, {recusas} recusas, {em_pe} em pé, folga mínima {folga_min:.6}"
        );
        assert!(recusas * 10 <= conferidas);
    }

    /// Parede: cada lado com a sua bitola, vertical por fora e horizontal por dentro, à distância certa da face do
    /// nome da janela; uma face só; rótulos.
    #[test]
    fn parede_contra_o_poliedro_de_entrada() {
        let mut s = Sorteio(0x1_6D2A);
        for i in 0..60 {
            let (comp, alt, esp) = (s.entre(2.5, 9.0), s.entre(2.0, 5.0), s.entre(0.2, 0.5));
            let quad = sorteia(&mut s, 2);
            let d = s.entre(-0.75, 0.75);
            let np: V3 = if quad == 0 {
                [d.cos(), d.sin(), 0.0]
            } else {
                [d.sin(), d.cos(), 0.0]
            };
            let (mais, menos) = if quad == 0 {
                ("Lado +X", "Lado −X")
            } else {
                ("Lado +Y", "Lado −Y")
            };
            let sg = if s.u() < 0.5 { 1.0 } else { -1.0 };
            let z = [0.0, 0.0, if s.u() < 0.5 { 1.0 } else { -1.0 }];
            let e2 = esc(sg, np);
            let base = [cross(e2, z), e2, z];
            let c: V3 = if i % 2 == 0 {
                [1.0, 2.0, 3.0]
            } else {
                [650_123.4, 7_000_987.6, 312.3]
            };
            let e = Entrada::caixa(c, base, [comp, esp, alt]);
            let solido = em_ordem_qualquer(e.solido(&mut s), &mut s);
            let sol = solido_ifc(&peca_de(solido.clone(), Vec::new()), 0).unwrap();
            let rot = |id: &str| {
                campos_da_receita(&sol, TipoArmacao::Parede)
                    .iter()
                    .find(|k| k.id == id)
                    .map(|k| k.rotulo.clone())
                    .unwrap()
            };
            assert_eq!(rot("mais"), format!("{mais} da parede"));
            assert_eq!(rot("menos"), format!("{menos} da parede"));
            assert_eq!(
                rot("menos_h_bitola"),
                format!("{menos}, horizontais: bitola")
            );
            let mut campos = padroes(&sol, TipoArmacao::Parede);
            bit(&mut campos, "mais_v_bitola", Bitola::D16);
            bit(&mut campos, "mais_h_bitola", Bitola::D12_5);
            bit(&mut campos, "menos_v_bitola", Bitola::D8);
            bit(&mut campos, "menos_h_bitola", Bitola::D10);
            muda(&mut campos, &[("mais_v_esp", "25"), ("menos_v_esp", "12")]);
            let novos = conta_ifc(&sol, TipoArmacao::Parede, &campos).unwrap();
            let f = folga(&solido, &[], &novos, PASSO).unwrap();
            assert!(f > 0.03 - 2e-4, "amostra {i}: folga {f}");
            for (b, sinal, vertical, prof) in [
                (Bitola::D16, 1.0, true, 0.03 + 0.008),
                (Bitola::D12_5, 1.0, false, 0.03 + 0.016 + 0.006_25),
                (Bitola::D8, -1.0, true, 0.03 + 0.004),
                (Bitola::D10, -1.0, false, 0.03 + 0.008 + 0.005),
            ] {
                let do_grupo: Vec<&NovoConjunto> = novos.iter().filter(|n| n.bitola == b).collect();
                assert!(!do_grupo.is_empty(), "amostra {i}: sem {b:?}");
                for n in do_grupo {
                    if vertical {
                        let max = if sinal > 0.0 { 25.0 } else { 12.0 };
                        assert!(n.distribuicao.passo_cm <= max + 1e-6);
                        assert!(n.distribuicao.passo_cm > max * 0.7, "amostra {i}");
                    }
                    for eixo in eixos_do(n) {
                        let v = unit(sub(eixo[eixo.len() - 1], eixo[0]));
                        assert_eq!(v[2].abs() > 0.999_999, vertical);
                        for p in eixo {
                            let z = esp / 2.0 - sinal * dot(sub(p, c), np);
                            assert!((z - prof).abs() < 2e-4, "amostra {i} {b:?}: {z} × {prof}");
                        }
                    }
                }
            }
            // uma face só
            for (desliga, sinal) in [("menos", 1.0), ("mais", -1.0)] {
                let mut camp = padroes(&sol, TipoArmacao::Parede);
                ajusta(&mut camp, desliga, CampoJanela::Indice(1));
                let novos = conta_ifc(&sol, TipoArmacao::Parede, &camp).unwrap();
                assert!(!novos.is_empty());
                assert!(
                    pontos_de(&novos)
                        .iter()
                        .all(|p| sinal * dot(sub(*p, c), np) > 0.0)
                );
            }
        }
    }

    /// Pilar e viga: a barra inteira dentro do poliedro, com a folga; pilar com barras em pé e viga com barras deitadas
    /// ao longo do comprimento.
    #[test]
    fn pilar_e_viga_contra_o_poliedro_de_entrada() {
        let mut s = Sorteio(0x2_6D2A);
        for i in 0..30 {
            let az = s.entre(0.0, std::f64::consts::TAU);
            let c: V3 = if i % 2 == 0 {
                [1.0, 2.0, 3.0]
            } else {
                [650_123.4, 7_000_987.6, 312.3]
            };
            for (tipo, m) in [
                (
                    TipoArmacao::Pilar,
                    [s.entre(0.2, 0.8), s.entre(0.2, 0.8), s.entre(2.5, 6.0)],
                ),
                (
                    TipoArmacao::Viga,
                    [s.entre(3.0, 8.0), s.entre(0.2, 0.6), s.entre(0.3, 1.0)],
                ),
            ] {
                let e = Entrada::caixa(c, rot_z(az), m);
                let solido = em_ordem_qualquer(e.solido(&mut s), &mut s);
                let sol = solido_ifc(&peca_de(solido.clone(), Vec::new()), 0).unwrap();
                let novos = conta_ifc(&sol, tipo, &padroes(&sol, tipo)).unwrap();
                let f = folga(&solido, &[], &novos, PASSO).unwrap();
                assert!(f > 0.03 - 2e-4, "amostra {i} {tipo:?}: folga {f}");
                let longe = if tipo == TipoArmacao::Pilar {
                    [0.0, 0.0, 1.0]
                } else {
                    [az.cos(), az.sin(), 0.0]
                };
                let reta = |n: &&NovoConjunto| {
                    let x = &eixos_do(n)[0];
                    norma(cross(unit(sub(x[x.len() - 1], x[0])), longe)) < 1e-6
                };
                assert!(novos.iter().filter(reta).count() >= 2);
                assert!(!medidas_texto(&sol, tipo).contains("lados"));
            }
        }
    }

    /// Peça de dois sólidos (duas camadas de parede, lado a lado) com vão só na segunda: cada sólido é armado só no
    /// que é dele, e o vão entra só onde toca.
    #[test]
    fn vao_de_um_solido_nao_tira_receita_do_outro() {
        let mut s = Sorteio(0x3_6D2A);
        let p1 = Entrada::caixa([0.0, 0.0, 1.5], rot_z(0.0), [6.0, 0.3, 3.0]);
        let p2 = Entrada::caixa([10.0, 0.0, 1.5], rot_z(0.0), [6.0, 0.3, 3.0]);
        let vao = Entrada::caixa([10.0, 0.0, 1.5], rot_z(0.0), [1.0, 0.6, 1.0]).solido(&mut s);
        let peca = PecaConcreto {
            solidos: vec![p1.solido(&mut s), p2.solido(&mut s)],
            ..peca_de(Vec::new(), vec![vao.clone()])
        };
        let (a, b) = (solido_ifc(&peca, 0).unwrap(), solido_ifc(&peca, 1).unwrap());
        assert!(!a.vazada && b.vazada);
        assert_eq!(receitas(&a).len(), 4);
        assert_eq!(receitas(&b), vec![TipoArmacao::Laje]);
        for (k, sol, tipo) in [
            (0, &a, TipoArmacao::Parede),
            (0, &a, TipoArmacao::Laje),
            (1, &b, TipoArmacao::Laje),
        ] {
            let novos = conta_ifc(sol, tipo, &padroes(sol, tipo)).unwrap();
            folga(&peca.solidos[k], &peca.aberturas, &novos, PASSO).unwrap();
        }
    }

    /// Vão em pilar e em viga de seção quadrada: atravessa numa das duas direções iguais. A resposta não pode depender
    /// da ordem das faces no IFC.
    #[test]
    fn vao_em_secao_quadrada_nao_depende_da_ordem_das_faces() {
        let mut s = Sorteio(0x4_6D2A);
        let mut quadro = Vec::new();
        for (nome, m, furo) in [
            ("pilar, vão em X", [0.4, 0.4, 3.0], [1.0, 0.15, 0.3]),
            ("pilar, vão em Y", [0.4, 0.4, 3.0], [0.15, 1.0, 0.3]),
            ("viga em X, vão em Y", [6.0, 0.4, 0.4], [0.3, 1.0, 0.15]),
            ("viga em X, vão em Z", [6.0, 0.4, 0.4], [0.3, 0.15, 1.0]),
        ] {
            let (mut sim, mut nao) = (0, 0);
            for _ in 0..40 {
                let sol = em_ordem_qualquer(
                    Entrada::caixa([0.0; 3], rot_z(0.0), m).solido(&mut s),
                    &mut s,
                );
                let vao = Entrada::caixa([0.0; 3], rot_z(0.0), furo).solido(&mut s);
                match solido_ifc(&peca_de(sol.clone(), vec![vao.clone()]), 0) {
                    Ok(si) => {
                        sim += 1;
                        let campos = padroes(&si, TipoArmacao::Laje);
                        let novos = conta_ifc(&si, TipoArmacao::Laje, &campos).unwrap();
                        assert!(folga(&sol, &[vao], &novos, PASSO).unwrap() > 0.03 - 2e-4);
                    }
                    Err(_) => nao += 1,
                }
            }
            quadro.push((nome, sim, nao));
        }
        eprintln!("vão em seção quadrada (aceita, recusa): {quadro:?}");
        assert!(quadro.iter().all(|(_, sim, nao)| *sim == 0 || *nao == 0));
        assert!(quadro.iter().all(|(_, sim, _)| *sim > 0));
    }

    fn assina(e: &Entrada, vaos: Vec<SolidoConcreto>, s: &mut Sorteio) -> Assinatura {
        let sol = em_ordem_qualquer(e.solido(s), s);
        assinatura(&peca_de(sol, vaos), 0).unwrap()
    }

    /// Em L: a mesma caixa envolvente e a mesma área para as quatro posições (espelhado, girado 180°).
    #[test]
    fn assinatura_separa_o_l_espelhado_e_o_girado() {
        let mut s = Sorteio(0x5_6D2A);
        let l_em = |fx: bool, fy: bool| {
            let mut pol: Vec<[f64; 2]> = vec![
                [0.0, 0.0],
                [6.0, 0.0],
                [6.0, 1.0],
                [1.0, 1.0],
                [1.0, 4.0],
                [0.0, 4.0],
            ];
            for q in pol.iter_mut() {
                if fx {
                    q[0] = 6.0 - q[0];
                }
                if fy {
                    q[1] = 4.0 - q[1];
                }
            }
            Entrada {
                o: [0.0; 3],
                base: rot_z(0.0),
                pol,
                furos: Vec::new(),
                l: 0.3,
            }
        };
        let a = assina(&l_em(false, false), Vec::new(), &mut s);
        for (fx, fy) in [(true, false), (false, true), (true, true)] {
            let b = assina(&l_em(fx, fy), Vec::new(), &mut s);
            assert!(!a.mesma_peca(&b), "espelhado x={fx} y={fy} dito igual");
        }
    }

    /// Janela que muda de lugar sem mudar de tamanho: a peça é a mesma, os vãos não.
    #[test]
    fn assinatura_ve_a_janela_que_andou() {
        let mut s = Sorteio(0x6_6D2A);
        let parede = Entrada::caixa([0.0; 3], rot_z(0.0), [6.0, 0.3, 3.0]);
        let janela = |x: f64, s: &mut Sorteio| {
            Entrada::caixa([x, 0.0, 0.0], rot_z(0.0), [1.0, 0.6, 1.0]).solido(s)
        };
        let (j1, j2) = (janela(-1.0, &mut s), janela(1.0, &mut s));
        let a = assina(&parede, vec![j1], &mut s);
        let b = assina(&parede, vec![j2], &mut s);
        assert!(a.mesma_peca(&b));
        assert!(
            !a.iguais(&b),
            "a janela andou 2 m e a assinatura disse iguais"
        );
    }

    /// Mesma peça relida com as faces e os laços em outra ordem, passando pelo texto, em UTM e com qualquer azimute.
    #[test]
    fn assinatura_da_mesma_peca_relida_e_igual_depois_do_texto() {
        let mut s = Sorteio(0x7_6D2A);
        for i in 0..200 {
            let c: V3 = [
                650_000.0 + s.entre(0.0, 999.0),
                7_000_000.0 + s.entre(0.0, 999.0),
                s.entre(0.0, 900.0),
            ];
            let m = [s.entre(0.05, 12.0), s.entre(0.05, 12.0), s.entre(0.05, 1.0)];
            let e = Entrada::caixa(c, base_livre(&mut s), m);
            let a = assina(&e, Vec::new(), &mut s);
            let b = assina(&e, Vec::new(), &mut s);
            let lida = Assinatura::de_texto(&a.para_texto()).unwrap();
            assert!(
                lida.iguais(&b) && b.iguais(&lida),
                "amostra {i}: {a:?} {b:?}"
            );
        }
    }

    /// Recusas de `conta_ifc` e avisos em casos que a janela pode produzir, com o texto por extenso.
    #[test]
    fn recusas_da_janela_por_extenso() {
        let mut s = Sorteio(0x8_6D2A);
        let em_pe = solido_de(
            &Entrada::caixa([0.0; 3], rot_z(0.0), [6.0, 0.3, 3.0]),
            &mut s,
        );
        let mut campos = padroes(&em_pe, TipoArmacao::Laje);
        ajusta(&mut campos, "inf", CampoJanela::Indice(1));
        ajusta(&mut campos, "sup", CampoJanela::Indice(1));
        assert_eq!(
            conta_ifc(&em_pe, TipoArmacao::Laje, &campos).unwrap_err(),
            "TRS_ARMAR: ligue ao menos uma face da placa"
        );
        let mut campos = padroes(&em_pe, TipoArmacao::Parede);
        ajusta(&mut campos, "mais", CampoJanela::Indice(1));
        ajusta(&mut campos, "menos", CampoJanela::Indice(1));
        assert_eq!(
            conta_ifc(&em_pe, TipoArmacao::Parede, &campos).unwrap_err(),
            "TRS_ARMAR: ligue ao menos uma face da parede"
        );
        let mut campos = padroes(&em_pe, TipoArmacao::Laje);
        muda(&mut campos, &[("angulo", "x")]);
        assert!(
            conta_ifc(&em_pe, TipoArmacao::Laje, &campos)
                .unwrap_err()
                .contains("em relação à horizontal")
        );
        assert_eq!(
            medidas_texto(&em_pe, TipoArmacao::Parede),
            "comprimento 600 × altura 300 × espessura 30 cm"
        );
        assert_eq!(nome_da_receita(&em_pe, TipoArmacao::Viga), "viga");
        assert_eq!(nome_da_receita(&em_pe, TipoArmacao::Parede), "parede");
        // tipo fora das receitas: campos vazios
        let peca = peca_de(
            Entrada::caixa([0.0; 3], rot_z(0.0), [6.0, 0.3, 3.0]).solido(&mut s),
            vec![Entrada::caixa([0.0; 3], rot_z(0.0), [1.0, 0.6, 1.0]).solido(&mut s)],
        );
        let vazada = solido_ifc(&peca, 0).unwrap();
        for tipo in [TipoArmacao::Pilar, TipoArmacao::Viga, TipoArmacao::Parede] {
            assert!(campos_da_receita(&vazada, tipo).is_empty());
            assert!(conta_ifc(&vazada, tipo, &[]).is_err());
        }
        assert!(!sem_proposta(&vazada));
    }

    /// Assinatura: lê o texto de volta campo a campo, e a área com furo na face.
    #[test]
    fn assinatura_campo_a_campo() {
        let mut s = Sorteio(0x9_6D2A);
        let e = Entrada {
            furos: vec![vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0]]],
            ..Entrada::caixa([650_002.0, 7_000_001.5, 0.1], rot_z(0.0), [4.0, 3.0, 0.2])
        };
        let a = assina(&e, Vec::new(), &mut s);
        // 2·(12 − 1) nas tampas, 14 · 0,2 por fora e 4 · 0,2 no furo
        assert!((a.area - (22.0 + 2.8 + 0.8)).abs() < 1e-6, "{}", a.area);
        assert!((a.liquida - 11.0).abs() < 1e-6, "{}", a.liquida);
        let esperada = [650_000.0, 7_000_000.0, 0.0, 650_004.0, 7_000_003.0, 0.2];
        let volta = Assinatura::de_texto(&a.para_texto()).unwrap();
        for (x, y) in volta.caixa.iter().zip(esperada) {
            assert!((x - y).abs() < 1e-3, "{x} × {y}");
        }
        // mesma caixa, área diferente (um pilar no lugar da placa cheia) e área igual, caixa diferente
        let oca = a;
        let cheia = assina(
            &Entrada {
                furos: Vec::new(),
                ..e.clone()
            },
            Vec::new(),
            &mut s,
        );
        assert!(!oca.mesma_peca(&cheia));
        let longe = assina(
            &Entrada {
                o: soma(e.o, [0.0, 0.0, 5.0]),
                ..e
            },
            Vec::new(),
            &mut s,
        );
        assert!(!oca.iguais(&longe));
        // sólido que não é prisma: líquida −1, e ainda tem assinatura
        let mut torto = Entrada::caixa([0.0; 3], rot_z(0.0), [2.0, 2.0, 2.0]).solido(&mut s);
        torto[0][0][2][2] += 0.5;
        let t = assinatura(&peca_de(torto, Vec::new()), 0).unwrap();
        assert_eq!(t.liquida, -1.0);
    }

    /// Área em UTM com a peça girada: sem coordenada local o produto perde vários dígitos.
    #[test]
    fn area_em_utm_girada_e_a_da_origem() {
        let mut s = Sorteio(0xA_6D2A);
        let m = [2.3, 1.7, 3.1];
        let area = 2.0 * (m[0] * m[1] + m[1] * m[2] + m[0] * m[2]);
        let e = Entrada::caixa([650_123.4, 7_000_987.6, 312.3], rot_z(0.77), m);
        let a = assina(&e, Vec::new(), &mut s);
        assert!((a.area - area).abs() < 1e-6, "{} × {area}", a.area);
    }

    /// Textos que o usuário lê: vão na medida, o sólido que falta, dica da dobra só na placa dobrada, lado do campo ruim.
    #[test]
    fn textos_com_vao_dobra_e_lado() {
        let mut s = Sorteio(0xB_6D2A);
        let parede = Entrada::caixa([0.0; 3], rot_z(0.0), [6.0, 0.08, 3.0]);
        let vao = Entrada::caixa([0.0; 3], rot_z(0.0), [1.0, 0.6, 1.0]).solido(&mut s);
        let peca = peca_de(parede.solido(&mut s), vec![vao]);
        let sol = solido_ifc(&peca, 0).unwrap();
        assert_eq!(
            medidas_texto(&sol, TipoArmacao::Laje),
            "espessura 8 cm, contorno com 4 lados, 1 vão(s)"
        );
        assert_eq!(
            solido_ifc(&peca, 1).unwrap_err(),
            "a peça «peça de teste» não tem o sólido 2"
        );
        let mut campos = padroes(&sol, TipoArmacao::Laje);
        muda(&mut campos, &[("cobrimento", "2")]);
        ajusta(&mut campos, "sup", CampoJanela::Indice(1));
        assert!(conta_ifc(&sol, TipoArmacao::Laje, &campos).is_ok());
        ajusta(&mut campos, "dobra", CampoJanela::Indice(1));
        bit(&mut campos, "inf_bitola1", Bitola::D16);
        bit(&mut campos, "inf_bitola2", Bitola::D16);
        let erro = conta_ifc(&sol, TipoArmacao::Laje, &campos).unwrap_err();
        assert!(erro.ends_with("use pontas retas ou bitola menor"), "{erro}");
        let reta = solido_de(
            &Entrada::caixa([0.0; 3], rot_z(0.0), [6.0, 0.3, 3.0]),
            &mut s,
        );
        for (id, lado) in [
            ("mais_v_esp", "Lado +Y"),
            ("menos_v_esp", "Lado −Y"),
            ("menos_h_esp", "Lado −Y"),
        ] {
            let mut campos = padroes(&reta, TipoArmacao::Parede);
            muda(&mut campos, &[(id, "x")]);
            let erro = conta_ifc(&reta, TipoArmacao::Parede, &campos).unwrap_err();
            assert!(erro.contains(lado), "{id}: {erro}");
        }
        for (id, lado) in [("inf_esp1", "Lado −Y"), ("sup_esp2", "Lado +Y")] {
            let mut campos = padroes(&reta, TipoArmacao::Laje);
            muda(&mut campos, &[(id, "x")]);
            let erro = conta_ifc(&reta, TipoArmacao::Laje, &campos).unwrap_err();
            assert!(erro.contains(lado), "{id}: {erro}");
        }
    }

    /// Porta (vão na borda) conta como vão na medida, junto com a janela.
    #[test]
    fn porta_e_janela_contam_como_dois_vaos() {
        let mut s = Sorteio(0xC_6D2A);
        let parede = Entrada::caixa([0.0, 0.0, 1.5], rot_z(0.0), [6.0, 0.3, 3.0]);
        let porta = Entrada::caixa([-2.0, 0.0, 1.0], rot_z(0.0), [1.0, 0.6, 2.0]).solido(&mut s);
        let janela = Entrada::caixa([1.0, 0.0, 1.5], rot_z(0.0), [1.0, 0.6, 1.0]).solido(&mut s);
        let peca = peca_de(parede.solido(&mut s), vec![porta, janela]);
        let sol = solido_ifc(&peca, 0).unwrap();
        assert_eq!(
            medidas_texto(&sol, TipoArmacao::Laje),
            "espessura 30 cm, contorno com 8 lados, 2 vão(s)"
        );
    }

    /// Centros por extenso, em planta em U (o leque de triângulos tem partes negativas), e placa engrossada no mesmo eixo.
    #[test]
    fn centros_da_assinatura_por_extenso() {
        let mut s = Sorteio(0xD_6D2A);
        let u = |esp: f64| Entrada {
            o: [650_000.0, 7_000_000.0, -esp / 2.0],
            base: rot_z(0.0),
            pol: vec![
                [0.0, 0.0],
                [6.0, 0.0],
                [6.0, 4.0],
                [5.0, 4.0],
                [5.0, 1.0],
                [1.0, 1.0],
                [1.0, 4.0],
                [0.0, 4.0],
            ],
            furos: Vec::new(),
            l: esp,
        };
        let a = assina(&u(0.3), Vec::new(), &mut s);
        // placa: (6·0,5 + 6·2,5) / 12 = 1,5
        for (x, y) in a.centro_liquido.iter().zip([650_003.0, 7_000_001.5, 0.0]) {
            assert!((x - y).abs() < 1e-6, "{:?}", a.centro_liquido);
        }
        // superfície: duas tampas de 12 m² em y = 1,5, e os 26 m de lados × 0,3 m, cada um no seu meio
        let lados = 2.0 * (4.0 * 2.0) + 2.0 * (1.0 * 4.0) + 2.0 * (3.0 * 2.5) + 4.0 * 1.0;
        let y = (24.0 * 1.5 + 0.3 * lados) / (24.0 + 0.3 * 26.0);
        for (x, y) in a.centro.iter().zip([650_003.0, 7_000_000.0 + y, 0.0]) {
            assert!((x - y).abs() < 1e-6, "{:?}", a.centro);
        }
        let grossa = assina(&u(0.31), Vec::new(), &mut s);
        assert!(!a.iguais(&grossa), "a placa engrossou 1 cm");
    }

    /// Só a seção de medidas iguais tenta o outro eixo: a placa não sai por uma medida que não é a menor.
    #[test]
    fn vao_na_medida_maior_continua_recusado() {
        let mut s = Sorteio(0xE_6D2A);
        let viga = Entrada::caixa([0.0; 3], rot_z(0.0), [6.0, 0.5, 0.4]).solido(&mut s);
        let vao = Entrada::caixa([0.0; 3], rot_z(0.0), [0.3, 1.0, 0.15]).solido(&mut s);
        assert!(solido_ifc(&peca_de(viga, vec![vao]), 0).is_err());
    }
}

/// `usado_cm` de cada direção da conta da placa, arredondado (cm), com a janela `campos` dada.
fn usados_da_placa(s: &SolidoIfc, campos: &[(String, CampoJanela)]) -> Vec<Option<i64>> {
    let conta = conta_placa(s, &mapa_de_campos(campos)).expect("conta da placa");
    conta
        .traspasses
        .expect("traspasses da placa")
        .direcoes
        .iter()
        .map(|r| r.usado_cm.map(|v| v.round() as i64))
        .collect()
}

#[test]
fn placa_por_face_e_direcao() {
    let mut s = Sorteio(0x6D2A_00B1);
    // Laje 15 × 4 × 0,4 deitada: a face de baixo (Boa) dá 68 cm, a de cima (Má) 97 cm, nas duas direções.
    let deitada = solido_de(
        &Entrada::caixa([0.0; 3], rot_z(0.0), [15.0, 4.0, 0.4]),
        &mut s,
    );
    let campos = padroes(&deitada, TipoArmacao::Laje);
    assert_eq!(
        usados_da_placa(&deitada, &campos),
        [Some(68), Some(68), Some(97), Some(97)]
    );
    // A mesma placa virada à mão: o reconhecimento sempre dá w para cima, então a virada se testa com o w trocado de
    // sinal. As faces trocam de valor.
    let mut virada = solido_de(
        &Entrada::caixa([0.0; 3], rot_z(0.0), [15.0, 4.0, 0.4]),
        &mut s,
    );
    virada.placa.w = esc(-1.0, virada.placa.w);
    let campos = padroes(&virada, TipoArmacao::Laje);
    assert_eq!(
        usados_da_placa(&virada, &campos),
        [Some(97), Some(97), Some(68), Some(68)]
    );
    // Só a face de baixo (68) e só a de cima (97).
    let mut so_inf = padroes(&deitada, TipoArmacao::Laje);
    ajusta(&mut so_inf, "sup", CampoJanela::Indice(1));
    assert!(
        usados_da_placa(&deitada, &so_inf)
            .iter()
            .all(|v| *v == Some(68))
    );
    let mut so_sup = padroes(&deitada, TipoArmacao::Laje);
    ajusta(&mut so_sup, "inf", CampoJanela::Indice(1));
    assert!(
        usados_da_placa(&deitada, &so_sup)
            .iter()
            .all(|v| *v == Some(97))
    );
    // Em pé 15 × 14 × 0,2, com o ângulo da direção 1: 0 e 44 dão 97 e 68 nas duas faces; 46 e 90, 68 e 97.
    let em_pe = solido_de(
        &Entrada::caixa([0.0; 3], rot_z(0.0), [15.0, 0.2, 14.0]),
        &mut s,
    );
    // Cada face tem (direção 1, direção 2): as duas faces saem iguais.
    for (angulo, dir1, dir2) in [
        ("0", 97, 68),
        ("44", 97, 68),
        ("46", 68, 97),
        ("90", 68, 97),
    ] {
        let mut campos = padroes(&em_pe, TipoArmacao::Laje);
        ajusta(&mut campos, "angulo", CampoJanela::Texto(angulo.to_owned()));
        let usados = usados_da_placa(&em_pe, &campos);
        let esperado = [Some(dir1), Some(dir2), Some(dir1), Some(dir2)];
        assert_eq!(usados, esperado, "ângulo {angulo}");
    }
}

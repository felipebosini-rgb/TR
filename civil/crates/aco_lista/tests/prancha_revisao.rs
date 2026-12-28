//! Testes da revisão da Parte 7A (Opus) que passam na entrega e matam os mutantes que sobreviveram:
//! oráculo barra a barra da prancha, oráculo do croqui pela receita do motor e casos de limite.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI};

use aco_lista::corte::PlanoDeCorte;
use aco_lista::croqui::{Croqui, SemCroqui, croqui_da_posicao, croqui_do_eixo, croqui_no_corte};
use aco_lista::formato::{AnguloGancho, Gancho, Receita, UsoDobra, eixo_plano, raio_eixo_cm};
use aco_lista::prancha::{PedidoPrancha, distribuir_aco};
use aco_lista::{Aco, Bitola, ListaDeFerros, PosicaoLista};

type Eixo = Vec<[f64; 3]>;

/// Gerador determinístico (xorshift64).
struct Sorteio(u64);

impl Sorteio {
    fn unidade(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }
    fn faixa(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unidade()
    }
    fn ate(&mut self, n: u32) -> u32 {
        (self.unidade() * f64::from(n)) as u32
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unidade() < p
    }
}

fn posicao(
    pos: u32,
    bitola: Bitola,
    c_unt_cm: u32,
    eixos: Vec<Eixo>,
    conj: &[u32],
) -> PosicaoLista {
    PosicaoLista {
        pos,
        aco: Aco::CA50,
        bitola,
        quantidade: u32::try_from(eixos.len()).expect("poucas barras"),
        c_unt_cm,
        formato: "Livre".to_owned(),
        parametros_cm: Vec::new(),
        avulsa: false,
        ajustada: false,
        quant_modelo: None,
        c_unt_modelo_cm: None,
        bitola_modelo: None,
        eixos,
        conjuntos: conj.to_vec(),
    }
}

fn eixo_da(receita: &Receita, bitola: Bitola, uso: UsoDobra) -> Eixo {
    let raio = raio_eixo_cm(bitola, Aco::CA50, uso).expect("raio");
    eixo_plano(receita, raio, bitola.diametro_cm())
        .expect("eixo")
        .polilinha(PI / 18.0)
        .expect("polilinha")
        .iter()
        .map(|p| [p.x / 100.0, p.y / 100.0, 0.0])
        .collect()
}

fn dobrada(cotas: &[f64], giros: &[f64]) -> Receita {
    Receita {
        cotas_cm: cotas.to_vec(),
        desvios_rad: giros.to_vec(),
        gancho_inicio: None,
        gancho_fim: None,
    }
}

fn cotas(c: &Croqui) -> Vec<f64> {
    c.lados.iter().map(|l| l.cota_cm).collect()
}

// ---------------------------------------------------------------------------------------------
// Prancha
// ---------------------------------------------------------------------------------------------

/// Oráculo barra a barra: cada barra tem uma coordenada própria, e a conta é feita olhando para que
/// folha cada barra foi, não para os conjuntos.
#[test]
fn oraculo_barra_a_barra_da_prancha() {
    let mut s = Sorteio(0x7a7a_2026);
    for cena in 0..3000 {
        let mut posicoes = Vec::new();
        let mut barra = 0.0_f64;
        // dono esperado de cada barra, pela marca (x do 1º ponto); posição de cada marca.
        let mut conjunto_da_marca: BTreeMap<u32, usize> = BTreeMap::new();
        let mut conjuntos_total = 0_usize;
        let mut n = 0;
        for _ in 0..=s.ate(5) {
            n += 1 + s.ate(3);
            let tamanhos: Vec<u32> = (0..s.ate(4)).map(|_| 1 + s.ate(5)).collect();
            let mut eixos = Vec::new();
            for &t in &tamanhos {
                for _ in 0..t {
                    conjunto_da_marca.insert(barra as u32, conjuntos_total);
                    eixos.push(vec![[barra, 0.0, 0.0], [barra, 5.0, 0.0]]);
                    barra += 1.0;
                }
                conjuntos_total += 1;
            }
            let mut p = posicao(n, Bitola::D12_5, 100 + 7 * n, eixos, &tamanhos);
            if tamanhos.is_empty() {
                p.quantidade = 1 + s.ate(9);
            } else if s.chance(0.3) {
                p.quant_modelo = Some(p.quantidade);
                p.quantidade += 1 + s.ate(4);
                p.ajustada = true;
            }
            if s.chance(0.2) {
                p.c_unt_modelo_cm = Some(p.c_unt_cm - 3);
                p.ajustada = true;
            }
            if s.chance(0.2) {
                p.bitola_modelo = Some(Bitola::D10);
                p.ajustada = true;
            }
            posicoes.push(p);
        }
        let lista = ListaDeFerros {
            posicoes,
            avisos: vec!["aviso da lista".to_owned()],
        };
        let sorteia = |s: &mut Sorteio| -> Vec<usize> {
            (0..conjuntos_total)
                .flat_map(|c| vec![c; s.ate(3) as usize])
                .collect()
        };
        let pedidos: Vec<PedidoPrancha> = (0..s.ate(5))
            .map(|k| PedidoPrancha {
                nome: format!("folha {}", 10 - k),
                mostrados: sorteia(&mut s),
                contam: s.chance(0.4).then(|| sorteia(&mut s)),
                sem_barra: lista
                    .posicoes
                    .iter()
                    .filter(|p| p.eixos.is_empty())
                    .map(|p| p.pos)
                    .filter(|_| s.chance(0.5))
                    .collect(),
            })
            .collect();
        let r = distribuir_aco(&lista, &pedidos).expect("distribuição");

        // Folha de cada barra: a 1ª que a mostra e a conta; `pedidos.len()` é a sobra.
        let sobra = pedidos.len();
        let folha_da_marca = |m: u32| -> usize {
            let c = conjunto_da_marca[&m];
            pedidos
                .iter()
                .position(|p| {
                    p.mostrados.contains(&c) && p.contam.as_ref().is_none_or(|v| v.contains(&c))
                })
                .unwrap_or(sobra)
        };
        let mut folhas: Vec<&ListaDeFerros> = r.pranchas.iter().map(|p| &p.lista).collect();
        folhas.push(&r.sobra);
        for (k, folha) in folhas.iter().enumerate() {
            assert!(folha.avisos.is_empty(), "cena {cena}: folha com avisos");
            let mut kg_esperado = 0.0;
            let mut vistas = Vec::new();
            for p in &lista.posicoes {
                let minhas: Vec<&Eixo> = p
                    .eixos
                    .iter()
                    .filter(|e| folha_da_marca(e[0][0] as u32) == k)
                    .collect();
                let sem_barra = p.eixos.is_empty()
                    && pedidos
                        .iter()
                        .position(|q| q.sem_barra.contains(&p.pos))
                        .unwrap_or(sobra)
                        == k;
                if minhas.is_empty() && !sem_barra {
                    continue;
                }
                vistas.push(p.pos);
                let achada = folha
                    .posicoes
                    .iter()
                    .find(|q| q.pos == p.pos)
                    .expect("posição na folha");
                let inteira = minhas.len() == p.eixos.len();
                let quantidade = if inteira {
                    p.quantidade
                } else {
                    u32::try_from(minhas.len()).expect("poucas")
                };
                assert_eq!(achada.quantidade, quantidade, "cena {cena}, N{}", p.pos);
                assert_eq!(
                    achada.eixos.iter().collect::<Vec<_>>(),
                    minhas,
                    "cena {cena}"
                );
                assert_eq!(
                    achada.conjuntos.iter().sum::<u32>() as usize,
                    minhas.len(),
                    "cena {cena}: conjuntos da peça"
                );
                assert_eq!(achada.c_unt_cm, p.c_unt_cm);
                assert_eq!(achada.bitola, p.bitola);
                if inteira {
                    assert_eq!(achada, p, "posição inteira é cópia");
                } else {
                    assert_eq!(achada.quant_modelo, None, "cena {cena}");
                    assert_eq!(
                        achada.ajustada,
                        p.c_unt_modelo_cm.is_some() || p.bitola_modelo.is_some(),
                        "cena {cena}"
                    );
                }
                kg_esperado += f64::from(quantidade) * f64::from(p.c_unt_cm) / 100.0 * 0.963;
            }
            assert_eq!(
                folha.posicoes.iter().map(|p| p.pos).collect::<Vec<_>>(),
                vistas,
                "cena {cena}: posições da folha, na ordem da lista"
            );
            let kg = folha.resumo(0.0).expect("resumo").total_sem_perda_kg;
            assert!(
                (kg - kg_esperado).abs() < 1e-6,
                "cena {cena}: {kg} {kg_esperado}"
            );
        }
        for (k, (prancha, pedido)) in r.pranchas.iter().zip(&pedidos).enumerate() {
            assert_eq!(prancha.nome, pedido.nome);
            for linha in &prancha.linhas {
                let p = lista
                    .posicoes
                    .iter()
                    .find(|p| p.pos == linha.pos)
                    .expect("N");
                let mostradas: Vec<usize> = p
                    .eixos
                    .iter()
                    .map(|e| e[0][0] as u32)
                    .filter(|m| pedido.mostrados.contains(&conjunto_da_marca[m]))
                    .map(folha_da_marca)
                    .collect();
                let sem = mostradas.iter().filter(|&&f| f == sobra).count();
                assert_eq!(linha.barras_sem_prancha as usize, sem, "cena {cena}");
                if !p.eixos.is_empty() {
                    let mut ver: Vec<usize> = mostradas
                        .into_iter()
                        .filter(|&f| f != sobra && f != k)
                        .collect();
                    ver.sort_unstable();
                    ver.dedup();
                    assert_eq!(linha.ver, ver, "cena {cena}");
                }
            }
        }
    }
}

/// O aviso (b) cita cada N uma vez, mesmo com dois conjuntos dele fora das pranchas.
#[test]
fn aviso_de_conjuntos_fora_cita_cada_n_uma_vez() {
    let reta: Eixo = vec![[0.0; 3], [5.0, 0.0, 0.0]];
    let l = ListaDeFerros {
        posicoes: vec![posicao(4, Bitola::D10, 500, vec![reta; 5], &[2, 3])],
        avisos: Vec::new(),
    };
    let r = distribuir_aco(&l, &[]).expect("sem pedidos");
    assert_eq!(
        r.avisos,
        vec!["2 conjuntos, 5 barras, fora de todas as pranchas: N4".to_owned()]
    );
}

// ---------------------------------------------------------------------------------------------
// Croqui
// ---------------------------------------------------------------------------------------------

/// Oráculo do croqui: a cota de cada lado é a cota da receita, e o gancho de 135° ou 180° mostra a ponta
/// reta. Só receitas sem lado curto (reto de 1,6 Ø ou mais) e sem os casos dos testes vermelhos.
#[test]
fn oraculo_do_croqui_pela_receita() {
    let mut s = Sorteio(0x0c0f_fee7);
    let mut feitos = 0;
    for _ in 0..6000 {
        let bitola = Bitola::TODAS[s.ate(11) as usize % 11];
        let d = bitola.diametro_cm();
        let estribo = s.chance(0.4);
        let uso = if estribo {
            UsoDobra::Estribo
        } else {
            UsoDobra::Barra
        };
        let raio = raio_eixo_cm(bitola, Aco::CA50, uso).expect("raio");
        let angulo =
            [AnguloGancho::G90, AnguloGancho::G135, AnguloGancho::G180][s.ate(3) as usize % 3];
        let gancho = Gancho {
            desvio_rad: angulo.radianos(),
            ponta_cm: (6.0 * d).max(5.0),
        };
        let receita = if estribo {
            Receita::estribo(s.faixa(30.0, 120.0).round(), s.faixa(40.0, 90.0), gancho)
        } else {
            let n = 1 + s.ate(5) as usize;
            let mut r = dobrada(&[], &[]);
            r.cotas_cm = (0..n).map(|_| s.faixa(20.0, 400.0).round()).collect();
            r.desvios_rad = (1..n)
                .map(|_| {
                    let g = if s.chance(0.5) {
                        FRAC_PI_2
                    } else {
                        s.faixa(12.0, 110.0).to_radians()
                    };
                    if s.chance(0.6) { g } else { -g }
                })
                .collect();
            if s.chance(0.4) {
                r.gancho_inicio = Some(gancho);
                r.gancho_fim = Some(gancho);
            }
            r
        };
        let Ok(plano) = eixo_plano(&receita, raio, d) else {
            continue;
        };
        if plano.retos_cm.iter().any(|r| *r < 1.6 * d) {
            continue;
        }
        feitos += 1;
        // Pose em UTM, girada em planta e inclinada, com as 4 casas do XRecord.
        let (a, b) = (s.faixa(0.0, 2.0 * PI), s.faixa(0.0, PI));
        let ex = [a.cos(), a.sin(), 0.0];
        let ey = [-a.sin() * b.cos(), a.cos() * b.cos(), b.sin()];
        let o = [s.faixa(2e5, 8e5), s.faixa(6.6e6, 7e6), s.faixa(0.0, 900.0)];
        let mut eixo: Eixo = plano
            .polilinha(PI / 18.0)
            .expect("polilinha")
            .iter()
            .map(|p| {
                [0, 1, 2]
                    .map(|i| ((o[i] + (p.x * ex[i] + p.y * ey[i]) / 100.0) * 1e4).round() / 1e4)
            })
            .collect();
        let mut esperado: Vec<(f64, bool)> = Vec::new();
        let ponta = |g: &Gancho| {
            if matches!(angulo, AnguloGancho::G90) {
                (g.ponta_cm + raio + d / 2.0, false)
            } else {
                (g.ponta_cm, true)
            }
        };
        esperado.extend(receita.gancho_inicio.iter().map(ponta));
        esperado.extend(receita.cotas_cm.iter().map(|c| (*c, false)));
        esperado.extend(receita.gancho_fim.iter().map(ponta));
        if s.chance(0.5) {
            eixo.reverse();
            esperado.reverse();
        }
        let c = croqui_do_eixo(&eixo, d).unwrap_or_else(|e| panic!("{receita:?} Ø{d}: {e}"));
        assert_eq!(c.lados.len(), esperado.len(), "{receita:?} Ø{d}");
        for (l, (cota, g)) in c.lados.iter().zip(&esperado) {
            assert!(
                (l.cota_cm - cota).abs() <= 0.05,
                "{receita:?} Ø{d}: {} e {cota}",
                l.cota_cm
            );
            assert_eq!(l.gancho, *g, "{receita:?}");
            // A linha do lado tem o tamanho da cota.
            let v = [l.fim[0] - l.inicio[0], l.fim[1] - l.inicio[1]];
            assert!((v[0].hypot(v[1]) - l.cota_cm).abs() <= 1e-6);
        }
        assert!(
            (c.comprimento_cm - plano.comprimento_cm).abs() <= 0.15,
            "{receita:?}"
        );
        assert_eq!(
            c.lados.iter().filter(|l| l.repetida).count(),
            if estribo { 2 } else { 0 },
            "{receita:?}"
        );
    }
    assert!(feitos > 3000, "sorteio com {feitos} casos");
}

/// O retângulo fechado pede três cantos de 90° para o mesmo lado e cotas opostas iguais.
#[test]
fn so_o_retangulo_fechado_tem_lados_repetidos() {
    let d = Bitola::D10;
    let rep = |cotas: &[f64], giros: &[f64]| {
        let c = croqui_do_eixo(&eixo_da(&dobrada(cotas, giros), d, UsoDobra::Barra), 1.0)
            .expect("croqui");
        c.lados.iter().map(|l| l.repetida).collect::<Vec<_>>()
    };
    let q = FRAC_PI_2;
    let nada = vec![false; 4];
    assert_eq!(
        rep(&[40.0, 60.0, 40.0, 60.0], &[q, q, q]),
        [false, false, true, true]
    );
    // Escada: mesmas cotas, giros alternados.
    assert_eq!(rep(&[40.0, 60.0, 40.0, 60.0], &[q, -q, q]), nada);
    // Lados opostos com 2 cm de diferença: as quatro cotas aparecem.
    assert_eq!(rep(&[40.0, 60.0, 42.0, 60.0], &[q, q, q]), nada);
    assert_eq!(rep(&[40.0, 60.0, 40.0, 62.0], &[q, q, q]), nada);
    // Paralelogramo quase reto (cantos de 87°, 93°, 87°).
    let g = 3.0_f64.to_radians();
    assert_eq!(rep(&[40.0, 60.0, 40.0, 60.0], &[q - g, q + g, q - g]), nada);
}

/// Base de 1,2 Ø entre dois cantos de 90° é um U, não uma curva; o mesmo com giros opostos pequenos.
#[test]
fn trecho_curto_entre_cantos_grandes_ou_opostos_tem_croqui() {
    let d = Bitola::D16;
    let base = 2.0 * 4.8 + 1.6 + 1.2 * 1.6;
    let u = eixo_da(&Receita::u(100.0, base, 100.0), d, UsoDobra::Barra);
    let c = croqui_do_eixo(&u, 1.6).expect("U estreito");
    assert_eq!(c.lados.len(), 3);
    assert!((cotas(&c)[1] - base).abs() <= 0.02);
    let g = 30.0_f64.to_radians();
    let trecho = 2.0 * (4.8 + 0.8) * (g / 2.0).tan() + 1.2 * 1.6;
    let s = eixo_da(
        &dobrada(&[100.0, trecho, 100.0], &[g, -g]),
        d,
        UsoDobra::Barra,
    );
    assert_eq!(croqui_do_eixo(&s, 1.6).expect("desvio").lados.len(), 3);
}

/// Canto vivo de 1,5° não some nem vira a mesma reta: a barra sai `Curva`.
#[test]
fn quebra_de_um_grau_e_meio_nao_e_reta() {
    let g = 1.5_f64.to_radians();
    let eixo = [
        [0.0; 3],
        [2.0, 0.0, 0.0],
        [2.0 + 2.0 * g.cos(), 2.0 * g.sin(), 0.0],
    ];
    assert_eq!(croqui_do_eixo(&eixo, 1.0), Err(SemCroqui::Curva));
}

/// Barra não plana com gancho de 135° na ponta: a ponta mostra o reto, sem ajuste.
#[test]
fn nao_plana_com_gancho_mostra_a_ponta_reta() {
    // Reta de 60 cm em X, 80 em Y, e uma ponta de 6 cm a 135° saindo do plano.
    let h = 0.06 * (0.5_f64).sqrt();
    let eixo = [
        [0.6, 0.0, 0.0],
        [0.0; 3],
        [0.0, 0.8, 0.0],
        [0.0, 0.8 - h, h],
    ];
    let Err(SemCroqui::NaoPlana { cotas_cm }) = croqui_do_eixo(&eixo, 1.0) else {
        panic!("esperada barra não plana");
    };
    assert_eq!(cotas_cm, vec![61, 81, 6]);
}

/// Fora do corte com 1 mm de desvio (a folga é 0,5 mm).
#[test]
fn um_milimetro_fora_do_plano_do_corte_recusa() {
    let plano = PlanoDeCorte::vertical([0.0, 0.0], [10.0, 0.0], 1.0, None).expect("plano");
    let barra = |y: f64| [[1.0, 0.0, 1.0], [4.0, y, 1.0]];
    assert!(croqui_no_corte(&barra(0.0004), 1.0, &plano).is_ok());
    assert_eq!(
        croqui_no_corte(&barra(0.001), 1.0, &plano),
        Err(SemCroqui::ForaDoCorte)
    );
}

/// O estribo avulso usa o pino de estribo: o comprimento é o do motor (`2·(20 + 50)`, ganchos de 135°).
#[test]
fn estribo_avulso_soma_o_comprimento_do_motor() {
    let g = Gancho {
        desvio_rad: AnguloGancho::G135.radianos(),
        ponta_cm: 6.0,
    };
    let raio = raio_eixo_cm(Bitola::D6_3, Aco::CA50, UsoDobra::Estribo).expect("raio");
    let motor = eixo_plano(&Receita::estribo(20.0, 50.0, g), raio, 0.63).expect("motor");
    let mut p = posicao(7, Bitola::D6_3, 151, Vec::new(), &[]);
    p.formato = "51".to_owned();
    p.parametros_cm = vec![('A', 20), ('B', 50), ('C', 6)];
    let r = croqui_da_posicao(&p);
    let c = r.croqui.expect("estribo");
    assert!((c.comprimento_cm - motor.comprimento_cm).abs() <= 0.02);
}

/// O aviso de comprimento sai a partir de 1 cm de diferença, não antes.
#[test]
fn aviso_de_comprimento_no_limite_de_um_centimetro() {
    let avisos = |c_unt: u32| {
        let reta: Eixo = vec![[0.0; 3], [3.005, 0.0, 0.0]];
        croqui_da_posicao(&posicao(9, Bitola::D10, c_unt, vec![reta], &[1])).avisos
    };
    assert!(avisos(300).is_empty());
    assert!(avisos(301).is_empty());
    assert_eq!(
        avisos(299),
        ["N9: o croqui soma 301 cm e a lista diz 299 cm"]
    );
    assert_eq!(avisos(302).len(), 1);
}

/// Barra ilegível no começo do conjunto não esconde a posição: vale a 1ª barra utilizável.
#[test]
fn a_primeira_barra_utilizavel_do_conjunto_da_o_croqui() {
    let boa = eixo_da(&Receita::l(30.0, 200.0), Bitola::D10, UsoDobra::Barra);
    let ruim: Eixo = vec![[f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]];
    let p = posicao(
        3,
        Bitola::D10,
        228,
        vec![ruim.clone(), boa.clone(), boa],
        &[3],
    );
    let r = croqui_da_posicao(&p);
    assert_eq!(r.croqui.expect("croqui").lados.len(), 2);
    assert!(r.avisos.is_empty(), "{:?}", r.avisos);
    let so_ruim = posicao(3, Bitola::D10, 228, vec![ruim], &[1]);
    assert_eq!(
        croqui_da_posicao(&so_ruim).croqui,
        Err(SemCroqui::EixoInvalido)
    );
}

/// Conjunto com outro número de lados, ou não plano com outras cotas, avisa.
#[test]
fn conjunto_com_outro_numero_de_lados_avisa() {
    let l = eixo_da(&Receita::l(56.0, 394.0), Bitola::D12_5, UsoDobra::Barra);
    let u = eixo_da(
        &Receita::u(56.0, 394.0, 56.0),
        Bitola::D12_5,
        UsoDobra::Barra,
    );
    let anel: Eixo = (0..=36)
        .map(|k| {
            let t = f64::from(k) * PI / 18.0;
            [0.5 * t.cos(), 0.5 * t.sin(), 0.0]
        })
        .collect();
    for outro in [u, anel] {
        let p = posicao(5, Bitola::D12_5, 447, vec![l.clone(), outro], &[1, 1]);
        let r = croqui_da_posicao(&p);
        assert_eq!(r.croqui.expect("L").lados.len(), 2);
        assert_eq!(
            r.avisos,
            ["N5: há barras com forma ou cotas diferentes no mesmo N; o croqui é o do 1º conjunto"]
        );
    }
    let nao_plana = |c: f64| vec![[0.45, 0.0, 0.0], [0.0; 3], [0.0, c, 0.0], [0.0, c, 0.76]];
    let p = |c: f64| {
        posicao(
            5,
            Bitola::D20,
            301,
            vec![nao_plana(1.8), nao_plana(c)],
            &[1, 1],
        )
    };
    assert!(croqui_da_posicao(&p(1.8)).avisos.is_empty());
    assert_eq!(croqui_da_posicao(&p(1.7)).avisos.len(), 1);
}

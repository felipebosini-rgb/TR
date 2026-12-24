//! Arquivo dourado da armação padrão de laje, sapata isolada, parede e muro (Parte 6B): 449 casos
//! sorteados e a saída do protótipo `pecas_b.py`.
//!
//! `tests/dados/pecas_b_dourado.txt` é cópia sem edição de `prototipo/pecas_b_dourado.txt` (gerado por
//! `prototipo/dourado_b.py`, formato no topo dele; SHA-256 `7a3665398cc3cbd0df8c2fe2a12eacbb46b87712334245317c31fcfdd9877096`,
//! o mesmo da cópia). O arquivo não traz `np.float64(`: cada número é texto `f64` puro. Cada caso é uma linha
//! `K` (a peça e o pedido), uma linha `P` (a pose ou o plano), e depois `E|tipo|texto` (recusada) ou
//! as linhas `C|` (um conjunto cada, na ordem de saída) e `R|` (um resumo por direção de malha).
//!
//! Tolerâncias: passo, comprimento do eixo e cotas ± 1e-6 cm; origem ± 2e-8 m; eixos ± 1e-9; desvios
//! ± 1e-9 rad; cobrimento ± 1e-9. Os totais são afirmados: 449 casos (79 laje, 170 sapata, 80 parede,
//! 120 muro), 340 aceitos, 109 recusados, 4 013 linhas `C|` e 935 linhas `R|`. Em `E|`, confere-se o
//! variante do erro com o tipo do protótipo.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::encosto::RegraDistribuicao;
use aco_lista::formato::{self, UsoDobra};
use aco_lista::malha::{DirecaoMalha, PlanoMalha};
use aco_lista::peca_malha::{
    BarrasDoPilar, ConjuntoArmado, ErroPecaMalha, FaceDaParede, Laje, MalhaDeFace, Muro,
    PapelArmado, Parede, PecaArmada, PedidoLaje, PedidoMuro, PedidoParede, PedidoSapata,
    PilarSobreASapata, PoseDaPeca, ResumoArmado, Sapata, armar_laje, armar_muro, armar_parede,
    armar_sapata,
};
use aco_lista::{Aco, Bitola};
use civil_base::Ponto2;

const DOURADO: &str = include_str!("dados/pecas_b_dourado.txt");
const CASOS_ESPERADOS: usize = 449;
const LAJES_ESPERADAS: usize = 79;
const SAPATAS_ESPERADAS: usize = 170;
const PAREDES_ESPERADAS: usize = 80;
const MUROS_ESPERADOS: usize = 120;
const ACEITOS_ESPERADOS: usize = 340;
const RECUSADOS_ESPERADOS: usize = 109;
const CONJUNTOS_ESPERADOS: usize = 4013;
const RESUMOS_ESPERADOS: usize = 935;
const TOL_CM: f64 = 1e-6;
const TOL_ORIGEM_M: f64 = 0.000_000_02;
const TOL_EIXO: f64 = 1e-9;

/// Número do dourado: texto `f64` puro (o arquivo não traz invólucro de numpy).
fn num(texto: &str) -> f64 {
    texto
        .parse::<f64>()
        .unwrap_or_else(|_| panic!("número inválido no dourado: {texto:?}"))
}

fn inteiro(texto: &str) -> u32 {
    texto.parse::<u32>().expect("inteiro")
}

fn perto(a: f64, b: f64, tolerancia: f64) -> bool {
    (a - b).abs() <= tolerancia
}

fn vetor3(texto: &str) -> [f64; 3] {
    let v: Vec<f64> = texto.split(',').map(num).collect();
    [v[0], v[1], v[2]]
}

fn bitola(texto: &str) -> Bitola {
    Bitola::de_mm(num(texto)).expect("bitola do dourado")
}

fn opcao(texto: &str) -> Option<&str> {
    if texto == "-" { None } else { Some(texto) }
}

fn regra(texto: &str) -> RegraDistribuicao {
    match texto.strip_prefix('e') {
        Some(e) => RegraDistribuicao::Espacamento(num(e)),
        None => {
            RegraDistribuicao::Quantidade(inteiro(texto.strip_prefix('q').expect("regra e ou q")))
        }
    }
}

fn pontos(texto: &str) -> Vec<Ponto2> {
    texto
        .split(';')
        .map(|p| {
            let (x, y) = p.split_once(',').expect("ponto");
            Ponto2::novo(num(x), num(y))
        })
        .collect()
}

/// Face de malha `d:regra+d:regra~externa~dobra_borda~dobra_furo~perna~trasp1~trasp2`.
fn face(texto: &str) -> Option<MalhaDeFace> {
    if texto == "-" {
        return None;
    }
    let p: Vec<&str> = texto.split('~').collect();
    let dirs: Vec<(Bitola, RegraDistribuicao)> = p[0]
        .split('+')
        .map(|d| {
            let (mm, r) = d.split_once(':').expect("direção");
            (bitola(mm), regra(r))
        })
        .collect();
    let trasp = |i: usize| opcao(p[5 + i]).map(num);
    let (b1, r1) = dirs[0];
    let d2 = dirs.get(1).map(|&(b, r)| DirecaoMalha {
        bitola: b,
        regra: r,
        traspasse_cm: trasp(1),
    });
    Some(MalhaDeFace {
        direcao_1: DirecaoMalha {
            bitola: b1,
            regra: r1,
            traspasse_cm: trasp(0),
        },
        direcao_2: d2,
        externa_e_a_2: p[1] == "1",
        dobra_na_borda: p[2] == "1",
        dobra_na_abertura: p[3] == "1",
        perna_cm: opcao(p[4]).map(num),
    })
}

/// Vertical da parede `dv~sv~dh~regra~trasp~pe`.
fn vert(texto: &str) -> Option<FaceDaParede> {
    if texto == "-" {
        return None;
    }
    let p: Vec<&str> = texto.split('~').collect();
    Some(FaceDaParede {
        vertical: bitola(p[0]),
        espacamento_vertical_cm: num(p[1]),
        horizontal: bitola(p[2]),
        regra_horizontal: regra(p[3]),
        traspasse_horizontal_cm: opcao(p[4]).map(num),
        pe_cm: opcao(p[5]).map(num),
    })
}

/// Pilar `a~b~cx~cy~ang~c~dt~inf~sup~pele~pe~espera~estribos`; fileiras `n,d`.
fn pilar(texto: &str) -> Option<PilarSobreASapata> {
    if texto == "-" {
        return None;
    }
    let p: Vec<&str> = texto.split('~').collect();
    let barras = |s: &str| -> Option<BarrasDoPilar> {
        opcao(s).map(|v| {
            let (n, d) = v.split_once(',').expect("fileira");
            BarrasDoPilar {
                bitola: bitola(d),
                n: inteiro(n),
            }
        })
    };
    Some(PilarSobreASapata {
        largura_cm: num(p[0]),
        altura_cm: num(p[1]),
        centro_x_cm: num(p[2]),
        centro_y_cm: num(p[3]),
        angulo_rad: num(p[4]),
        cobrimento_cm: num(p[5]),
        estribo: bitola(p[6]),
        aco_estribo: Aco::CA50,
        inferior: barras(p[7]),
        superior: barras(p[8]),
        pele: barras(p[9]),
        pe_cm: num(p[10]),
        espera_cm: num(p[11]),
        estribos: inteiro(p[12]),
    })
}

fn pose_do(linha: &str) -> PoseDaPeca {
    let f: Vec<&str> = linha.split('|').collect();
    PoseDaPeca {
        origem_m: [num(f[1]), num(f[2]), num(f[3])],
        e1: vetor3(f[4]),
        e2: vetor3(f[5]),
    }
}

/// Uma peça do dourado, pronta para chamar a função da biblioteca.
enum Entrada {
    Laje(Laje, PedidoLaje, PlanoMalha),
    Sapata(Sapata, PedidoSapata, PoseDaPeca),
    Parede(Parede, PedidoParede, PoseDaPeca),
    Muro(Muro, PedidoMuro, PoseDaPeca),
}

impl Entrada {
    fn armar(&self) -> Result<PecaArmada, ErroPecaMalha> {
        match self {
            Self::Laje(l, p, plano) => armar_laje(l, p, plano),
            Self::Sapata(s, p, pose) => armar_sapata(s, p, pose),
            Self::Parede(par, p, pose) => armar_parede(par, p, pose, None),
            Self::Muro(m, p, pose) => armar_muro(m, p, pose),
        }
    }
}

/// Monta a entrada a partir da linha `K` e da linha `P` do dourado.
fn monta(k: &str, p: &str) -> (&'static str, Entrada) {
    let f: Vec<&str> = k.split('|').collect();
    let pose = pose_do(p);
    match f[1] {
        "laje" => {
            let laje = Laje {
                contorno: pontos(f[9]),
                aberturas: opcao(f[10])
                    .map_or_else(Vec::new, |s| s.split('/').map(pontos).collect()),
                espessura_cm: num(f[3]),
            };
            let pedido = PedidoLaje {
                aco: Aco::CA50,
                cobrimento_cm: num(f[4]),
                angulo_rad: opcao(f[5]).map(num),
                comprimento_minimo_cm: num(f[6]),
                emendas_alternadas: f[7] == "1",
                face_do_contorno: face(f[11]),
                face_oposta: face(f[12]),
            };
            let plano = PlanoMalha {
                origem_m: pose.origem_m,
                u: pose.e1,
                v: pose.e2,
                fundo_segue_uxv: f[8] == "1",
            };
            ("laje", Entrada::Laje(laje, pedido, plano))
        }
        "sapata" => {
            let sapata = Sapata {
                largura_x_cm: num(f[3]),
                largura_y_cm: num(f[4]),
                altura_bloco_cm: num(f[5]),
                altura_pescoco_cm: num(f[6]),
                topo_x_cm: num(f[7]),
                topo_y_cm: num(f[8]),
            };
            let pedido = PedidoSapata {
                aco: Aco::CA50,
                cobrimento_cm: num(f[9]),
                malha: face(f[10]).expect("malha da sapata"),
                pilar: pilar(f[11]),
            };
            ("sapata", Entrada::Sapata(sapata, pedido, pose))
        }
        "parede" => {
            let parede = Parede {
                comprimento_cm: num(f[3]),
                altura_cm: num(f[4]),
                espessura_base_cm: num(f[5]),
                espessura_topo_cm: num(f[6]),
            };
            let pedido = PedidoParede {
                aco: Aco::CA50,
                cobrimento_cm: num(f[7]),
                comprimento_minimo_cm: num(f[8]),
                emendas_alternadas: f[9] == "1",
                face_mais: vert(f[10]),
                face_menos: vert(f[11]),
            };
            ("parede", Entrada::Parede(parede, pedido, pose))
        }
        "muro" => {
            let muro = Muro {
                parede: Parede {
                    comprimento_cm: num(f[3]),
                    altura_cm: num(f[4]),
                    espessura_base_cm: num(f[5]),
                    espessura_topo_cm: num(f[6]),
                },
                largura_sapata_cm: num(f[7]),
                espessura_sapata_cm: num(f[8]),
            };
            let pedido = PedidoMuro {
                aco: Aco::CA50,
                cobrimento_cm: num(f[9]),
                comprimento_minimo_cm: num(f[10]),
                emendas_alternadas: f[11] == "1",
                face_mais: vert(f[12]),
                face_menos: vert(f[13]),
                sapata_superior: face(f[14]),
                sapata_inferior: face(f[15]),
            };
            ("muro", Entrada::Muro(muro, pedido, pose))
        }
        outro => panic!("tipo de peça desconhecido: {outro}"),
    }
}

/// Papel de um `C|` sem o sufixo `_dir1`/`_dir2`, e se é da segunda direção.
fn papel_c(texto: &str) -> (&str, bool) {
    if let Some(base) = texto.strip_suffix("_dir2") {
        (base, true)
    } else if let Some(base) = texto.strip_suffix("_dir1") {
        (base, false)
    } else {
        (texto, false)
    }
}

fn papel_de(texto: &str) -> PapelArmado {
    match texto {
        "laje_contorno" => PapelArmado::LajeContorno,
        "laje_oposta" => PapelArmado::LajeOposta,
        "sapata_malha" => PapelArmado::SapataMalha,
        "arranque_inf" => PapelArmado::ArranqueInferior,
        "arranque_sup" => PapelArmado::ArranqueSuperior,
        "arranque_pele-" => PapelArmado::ArranquePeleAMenos,
        "arranque_pele+" => PapelArmado::ArranquePeleAMais,
        "arranque_estribo" => PapelArmado::ArranqueEstribo,
        "parede_mais_vertical" => PapelArmado::ParedeMaisVertical,
        "parede_mais_horizontal" => PapelArmado::ParedeMaisHorizontal,
        "parede_menos_vertical" => PapelArmado::ParedeMenosVertical,
        "parede_menos_horizontal" => PapelArmado::ParedeMenosHorizontal,
        "sapata_superior" => PapelArmado::SapataSuperior,
        "sapata_inferior" => PapelArmado::SapataInferior,
        outro => panic!("papel desconhecido: {outro}"),
    }
}

/// O variante do erro bate com o tipo do protótipo (tabela 1 do briefing).
fn variante_bate(e: &ErroPecaMalha, tipo: &str) -> bool {
    match tipo {
        "valor" => matches!(e, ErroPecaMalha::ValorInvalido),
        "espessura" => matches!(e, ErroPecaMalha::EspessuraInsuficiente),
        "perna" => matches!(e, ErroPecaMalha::PernaNaoCabe),
        "malha" => matches!(e, ErroPecaMalha::Malha(_)),
        "pilar" => matches!(e, ErroPecaMalha::PilarForaDoTopo),
        "pe" => matches!(e, ErroPecaMalha::PeForaDaSapata),
        "gancho" => matches!(e, ErroPecaMalha::EstriboPequeno),
        "formato" => matches!(e, ErroPecaMalha::Formato(_)),
        "muitas" => matches!(e, ErroPecaMalha::MuitasBarras),
        "cabe" => matches!(e, ErroPecaMalha::NaoCabe),
        _ => false,
    }
}

fn confere_conjunto(k: &str, conj: &ConjuntoArmado, linha: &str) {
    let f: Vec<&str> = linha.split('|').collect();
    let (base, segunda) = papel_c(f[1]);
    assert!(
        conj.papel == papel_de(base) && conj.segunda_direcao == segunda,
        "{k}: papel {linha}"
    );
    let uso = if f[2] == "barra" {
        UsoDobra::Barra
    } else {
        UsoDobra::Estribo
    };
    assert!(conj.novo.uso == uso, "{k}: uso {linha}");
    assert!(conj.novo.bitola == bitola(f[3]), "{k}: bitola {linha}");
    assert!(conj.novo.distribuicao.n == inteiro(f[4]), "{k}: n {linha}");
    assert!(
        perto(conj.novo.distribuicao.passo_cm, num(f[5]), TOL_CM),
        "{k}: passo {linha}"
    );
    let raio = formato::raio_eixo_cm(conj.novo.bitola, conj.novo.aco, uso).expect("raio");
    let eixo = formato::eixo_plano(&conj.novo.receita, raio, conj.novo.bitola.diametro_cm())
        .expect("eixo do conjunto");
    assert!(
        perto(eixo.comprimento_cm, num(f[6]), TOL_CM),
        "{k}: comprimento {linha}"
    );
    let origem = conj.novo.origem_m;
    for i in 0..3 {
        assert!(
            perto(origem[i], num(f[7 + i]), TOL_ORIGEM_M),
            "{k}: origem {linha}"
        );
    }
    let eixo_x = conj.novo.eixo_x;
    let eixo_y = conj.novo.eixo_y;
    let ex = vetor3(f[10]);
    let ey = vetor3(f[11]);
    for i in 0..3 {
        assert!(perto(eixo_x[i], ex[i], TOL_EIXO), "{k}: eixo_x {linha}");
        assert!(perto(eixo_y[i], ey[i], TOL_EIXO), "{k}: eixo_y {linha}");
    }
    let cotas: Vec<f64> = f[12].split(';').map(num).collect();
    let cotas_rust = &conj.novo.receita.cotas_cm;
    assert!(cotas_rust.len() == cotas.len(), "{k}: nº de cotas {linha}");
    for (a, b) in cotas_rust.iter().zip(cotas.iter()) {
        assert!(perto(*a, *b, TOL_CM), "{k}: cota {linha}");
    }
    let desvios: Vec<f64> = if f[13] == "-" {
        Vec::new()
    } else {
        f[13].split(';').map(num).collect()
    };
    let desvios_rust = &conj.novo.receita.desvios_rad;
    assert!(
        desvios_rust.len() == desvios.len(),
        "{k}: nº de desvios {linha}"
    );
    for (a, b) in desvios_rust.iter().zip(desvios.iter()) {
        assert!(perto(*a, *b, TOL_EIXO), "{k}: desvio {linha}");
    }
    assert!(
        perto(conj.novo.cobrimento_cm, num(f[14]), TOL_EIXO),
        "{k}: cobrimento {linha}"
    );
    assert!(conj.novo.aco == Aco::CA50, "{k}: aço");
    assert!(
        perto(conj.novo.distribuicao.inicio_cm, 0.0, TOL_EIXO),
        "{k}: inicio_cm"
    );
    let r = &conj.novo.receita;
    if uso == UsoDobra::Barra {
        assert!(
            r.gancho_inicio.is_none() && r.gancho_fim.is_none(),
            "{k}: barra com gancho"
        );
    } else {
        assert!(
            r.gancho_inicio.is_some() && r.gancho_fim.is_some(),
            "{k}: estribo sem os dois ganchos"
        );
    }
}

fn confere_resumo(k: &str, res: &ResumoArmado, linha: &str) {
    let f: Vec<&str> = linha.split('|').collect();
    let r = &res.resumo;
    assert!(res.papel == papel_de(f[1]), "{k}: papel do resumo {linha}");
    assert!(r.segunda_direcao == (f[2] == "2"), "{k}: direção {linha}");
    assert!(r.linhas == inteiro(f[3]), "{k}: linhas {linha}");
    assert!(
        perto(r.passo_cm, num(f[4]), TOL_CM),
        "{k}: passo do resumo {linha}"
    );
    assert!(r.barras_por_face == inteiro(f[5]), "{k}: barras {linha}");
    assert!(r.curtos_por_face == inteiro(f[6]), "{k}: curtos {linha}");
    assert!(r.linhas_vazias == inteiro(f[7]), "{k}: vazias {linha}");
    assert!(r.emendas_por_face == inteiro(f[8]), "{k}: emendas {linha}");
    assert!(
        r.coincidentes_por_face == inteiro(f[9]),
        "{k}: coincidentes {linha}"
    );
}

#[test]
fn dourado_6b_confere_cada_caso_com_o_prototipo() {
    let mut it = DOURADO.lines().peekable();
    let (mut casos, mut lajes, mut sapatas, mut paredes, mut muros) = (0, 0, 0, 0, 0);
    let (mut aceitos, mut recusados, mut conjuntos, mut resumos) = (0, 0, 0, 0);
    while let Some(k) = it.next() {
        assert!(k.starts_with("K|"), "linha K esperada: {k}");
        let p = it.next().expect("linha P");
        let saida: Vec<&str> =
            std::iter::from_fn(|| it.next_if(|l| !l.starts_with("K|"))).collect();
        let (tipo, entrada) = monta(k, p);
        casos += 1;
        match tipo {
            "laje" => lajes += 1,
            "sapata" => sapatas += 1,
            "parede" => paredes += 1,
            _ => muros += 1,
        }
        let resultado = entrada.armar();
        if let Some(linha) = saida.first().filter(|l| l.starts_with("E|")) {
            recusados += 1;
            let tipo_erro = linha.split('|').nth(1).expect("tipo do E");
            let Err(e) = &resultado else {
                panic!("{k}: o protótipo recusa e a biblioteca aceitou");
            };
            assert!(
                variante_bate(e, tipo_erro),
                "{k}: variante {e} para {linha}"
            );
            continue;
        }
        aceitos += 1;
        let peca = match &resultado {
            Ok(peca) => peca,
            Err(e) => panic!("{k}: o protótipo aceita e a biblioteca recusou com {e}"),
        };
        let cs: Vec<&str> = saida
            .iter()
            .filter(|l| l.starts_with("C|"))
            .copied()
            .collect();
        let rs: Vec<&str> = saida
            .iter()
            .filter(|l| l.starts_with("R|"))
            .copied()
            .collect();
        assert!(peca.conjuntos.len() == cs.len(), "{k}: nº de conjuntos");
        assert!(peca.resumos.len() == rs.len(), "{k}: nº de resumos");
        conjuntos += cs.len();
        resumos += rs.len();
        for (conj, linha) in peca.conjuntos.iter().zip(cs) {
            confere_conjunto(k, conj, linha);
        }
        for (res, linha) in peca.resumos.iter().zip(rs) {
            confere_resumo(k, res, linha);
        }
    }
    assert!(casos == CASOS_ESPERADOS, "casos: {casos}");
    assert!(lajes == LAJES_ESPERADAS, "lajes: {lajes}");
    assert!(sapatas == SAPATAS_ESPERADAS, "sapatas: {sapatas}");
    assert!(paredes == PAREDES_ESPERADAS, "paredes: {paredes}");
    assert!(muros == MUROS_ESPERADOS, "muros: {muros}");
    assert!(aceitos == ACEITOS_ESPERADOS, "aceitos: {aceitos}");
    assert!(recusados == RECUSADOS_ESPERADOS, "recusados: {recusados}");
    assert!(conjuntos == CONJUNTOS_ESPERADOS, "linhas C: {conjuntos}");
    assert!(resumos == RESUMOS_ESPERADOS, "linhas R: {resumos}");
}

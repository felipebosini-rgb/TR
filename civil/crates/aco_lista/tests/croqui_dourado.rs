//! Arquivo dourado do croqui da barra (Parte 7A): 181 casos sintéticos e a saída do protótipo do diretor.
//!
//! `tests/dados/croqui_dourado.txt` é cópia sem edição de `prototipo/croqui_dourado.txt`, gerado por
//! `prototipo/dourado.py`. Cada `caso` traz o nome e o diâmetro (cm); `corte` (origem, u, v) quando o
//! caso é no plano de corte; as pontas do eixo em metros (`p`); e então `erro motivo cotas` ou o
//! croqui (`croqui L n`, `pontas`, um `lado` por lado e um `canto` por canto).
//!
//! Tolerâncias: 1e-4 cm em comprimentos e cotas, 1e-6 rad em giros e 1e-6 em vetores unitários. Cotas
//! inteiras, ganchos, repetidas e motivos de erro são exatos. Os totais (181 casos) são afirmados.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::corte::PlanoDeCorte;
use aco_lista::croqui::{Croqui, SemCroqui, croqui_do_eixo, croqui_no_corte};

const DOURADO: &str = include_str!("dados/croqui_dourado.txt");
const CASOS_ESPERADOS: usize = 181;
const TOL_CM: f64 = 1e-4;
const TOL_RAD: f64 = 1e-6;
const TOL_VETOR: f64 = 1e-6;

/// Lado esperado, como no arquivo.
#[derive(Debug)]
struct LadoEsperado {
    inicio: [f64; 2],
    fim: [f64; 2],
    normal: [f64; 2],
    cota: f64,
    cm: u32,
    gancho: bool,
    repetida: bool,
}

/// Resultado esperado de um caso.
#[derive(Debug)]
enum Esperado {
    Erro {
        motivo: String,
        cotas: Vec<u32>,
    },
    Croqui {
        comprimento: f64,
        pontos: usize,
        pontas: [f64; 4],
        lados: Vec<LadoEsperado>,
        cantos: Vec<(f64, f64)>,
    },
}

/// Um caso do arquivo.
#[derive(Debug)]
struct Caso {
    nome: String,
    diametro: f64,
    corte: Option<[[f64; 3]; 3]>,
    eixo: Vec<[f64; 3]>,
    esperado: Esperado,
}

fn real(t: &str) -> f64 {
    t.parse::<f64>().expect("número do dourado")
}

fn reais(ts: &[&str]) -> Vec<f64> {
    ts.iter().map(|t| real(t)).collect()
}

fn lado_de(ts: &[&str]) -> LadoEsperado {
    let v = reais(&ts[..7]);
    LadoEsperado {
        inicio: [v[0], v[1]],
        fim: [v[2], v[3]],
        normal: [v[4], v[5]],
        cota: v[6],
        cm: ts[7].parse().expect("cota inteira"),
        gancho: ts[8] == "1",
        repetida: ts[9] == "1",
    }
}

/// Lê o arquivo dourado. Um caso começa em `caso`; o corpo acaba no caso seguinte ou no fim.
fn ler(texto: &str) -> Vec<Caso> {
    let mut casos: Vec<Caso> = Vec::new();
    for linha in texto.lines() {
        let partes: Vec<&str> = linha.split_whitespace().collect();
        let Some((&marca, resto)) = partes.split_first() else {
            continue;
        };
        match marca {
            "caso" => casos.push(Caso {
                nome: resto[0].to_owned(),
                diametro: real(resto[1]),
                corte: None,
                eixo: Vec::new(),
                esperado: Esperado::Erro {
                    motivo: String::new(),
                    cotas: Vec::new(),
                },
            }),
            "corte" => {
                let v = reais(resto);
                let caso = casos.last_mut().expect("corte depois de caso");
                caso.corte = Some([[v[0], v[1], v[2]], [v[3], v[4], v[5]], [v[6], v[7], v[8]]]);
            }
            "p" => {
                let v = reais(resto);
                let caso = casos.last_mut().expect("ponto depois de caso");
                caso.eixo.push([v[0], v[1], v[2]]);
            }
            "erro" => {
                let caso = casos.last_mut().expect("erro depois de caso");
                caso.esperado = Esperado::Erro {
                    motivo: resto[0].to_owned(),
                    cotas: resto[1..]
                        .iter()
                        .map(|t| t.parse().expect("cota do erro"))
                        .collect(),
                };
            }
            "croqui" => {
                let caso = casos.last_mut().expect("croqui depois de caso");
                caso.esperado = Esperado::Croqui {
                    comprimento: real(resto[0]),
                    pontos: resto[1].parse().expect("número de pontos"),
                    pontas: [0.0; 4],
                    lados: Vec::new(),
                    cantos: Vec::new(),
                };
            }
            "pontas" => {
                let v = reais(resto);
                if let Esperado::Croqui { pontas, .. } =
                    &mut casos.last_mut().expect("pontas").esperado
                {
                    *pontas = [v[0], v[1], v[2], v[3]];
                }
            }
            "lado" => {
                let lado = lado_de(resto);
                if let Esperado::Croqui { lados, .. } =
                    &mut casos.last_mut().expect("lado").esperado
                {
                    lados.push(lado);
                }
            }
            "canto" => {
                let v = reais(resto);
                if let Esperado::Croqui { cantos, .. } =
                    &mut casos.last_mut().expect("canto").esperado
                {
                    cantos.push((v[0], v[1]));
                }
            }
            _ => {}
        }
    }
    casos
}

/// Plano de corte do caso: vertical se `v` aponta para cima (+Z), senão planta na cota de `origem`.
fn plano_do_caso(corte: [[f64; 3]; 3]) -> (PlanoDeCorte, f64) {
    let [o, u, v] = corte;
    if v[2] > 0.5 {
        let a = [o[0], o[1]];
        let b = [o[0] + 10.0 * u[0], o[1] + 10.0 * u[1]];
        let plano = PlanoDeCorte::vertical(a, b, 1.0, None).expect("plano vertical do dourado");
        // `vertical` põe a origem em z = 0: a diferença para o protótipo é a cota da origem em v.
        (plano, o[2])
    } else {
        let plano = PlanoDeCorte::horizontal(o[2], 1.0, None).expect("plano de planta do dourado");
        (plano, 0.0)
    }
}

fn motivo_bate(erro: &SemCroqui, motivo: &str) -> bool {
    matches!(
        (erro, motivo),
        (SemCroqui::EixoInvalido, "invalida")
            | (SemCroqui::Curva, "curva")
            | (SemCroqui::NaoPlana { .. }, "nao_plana")
            | (SemCroqui::ForaDoCorte, "fora_do_corte")
    )
}

/// Confere um caso contra o protótipo; devolve a descrição da primeira diferença.
fn conferir(caso: &Caso) -> Result<(), String> {
    let (obtido, desconto_v) = match caso.corte {
        None => (croqui_do_eixo(&caso.eixo, caso.diametro), 0.0),
        Some(corte) => {
            let (plano, desconto) = plano_do_caso(corte);
            (croqui_no_corte(&caso.eixo, caso.diametro, &plano), desconto)
        }
    };
    match (&caso.esperado, obtido) {
        (Esperado::Erro { motivo, cotas }, Err(erro)) => {
            if !motivo_bate(&erro, motivo) {
                return Err(format!("motivo {erro:?}, esperado {motivo}"));
            }
            if let SemCroqui::NaoPlana { cotas_cm } = &erro
                && cotas_cm != cotas
            {
                return Err(format!("cotas {cotas_cm:?}, esperado {cotas:?}"));
            }
            Ok(())
        }
        (Esperado::Erro { motivo, .. }, Ok(_)) => {
            Err(format!("saiu croqui, esperado erro {motivo}"))
        }
        (Esperado::Croqui { .. }, Err(erro)) => Err(format!("erro {erro:?}, esperado croqui")),
        (
            Esperado::Croqui {
                comprimento,
                pontos,
                pontas,
                lados,
                cantos,
            },
            Ok(c),
        ) => comparar(
            &c,
            *comprimento,
            *pontos,
            *pontas,
            lados,
            cantos,
            desconto_v,
        ),
    }
}

fn perto(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn comparar(
    c: &Croqui,
    comprimento: f64,
    pontos: usize,
    pontas: [f64; 4],
    lados: &[LadoEsperado],
    cantos: &[(f64, f64)],
    desconto_v: f64,
) -> Result<(), String> {
    if !perto(c.comprimento_cm, comprimento, TOL_CM) {
        return Err(format!(
            "comprimento {} esperado {comprimento}",
            c.comprimento_cm
        ));
    }
    if c.pontos.len() != pontos {
        return Err(format!("{} pontos, esperado {pontos}", c.pontos.len()));
    }
    let (Some(primeiro), Some(ultimo)) = (c.pontos.first(), c.pontos.last()) else {
        return Err("croqui sem pontos".to_owned());
    };
    let [px0, py0] = *primeiro;
    let [px1, py1] = *ultimo;
    let [qx0, qy0, qx1, qy1] = pontas;
    if !(perto(px0, qx0, TOL_CM) && perto(py0 - desconto_v, qy0, TOL_CM)) {
        return Err("primeira ponta".to_owned());
    }
    if !(perto(px1, qx1, TOL_CM) && perto(py1 - desconto_v, qy1, TOL_CM)) {
        return Err("última ponta".to_owned());
    }
    if c.lados.len() != lados.len() {
        return Err(format!("{} lados, esperado {}", c.lados.len(), lados.len()));
    }
    for (i, (l, e)) in c.lados.iter().zip(lados).enumerate() {
        let [ax, ay] = l.inicio;
        let [bx, by] = l.fim;
        let [nx, ny] = l.normal;
        let ok = perto(ax, e.inicio[0], TOL_CM)
            && perto(ay - desconto_v, e.inicio[1], TOL_CM)
            && perto(bx, e.fim[0], TOL_CM)
            && perto(by - desconto_v, e.fim[1], TOL_CM)
            && perto(nx, e.normal[0], TOL_VETOR)
            && perto(ny, e.normal[1], TOL_VETOR)
            && perto(l.cota_cm, e.cota, TOL_CM)
            && l.cota_inteira == e.cm
            && l.gancho == e.gancho
            && l.repetida == e.repetida;
        if !ok {
            return Err(format!("lado {i}: {l:?} esperado {e:?}"));
        }
    }
    if c.giros_rad.len() != cantos.len() || c.raios_cm.len() != cantos.len() {
        return Err(format!(
            "{} cantos, esperado {}",
            c.giros_rad.len(),
            cantos.len()
        ));
    }
    for (i, ((g, r), (ge, re))) in c.giros_rad.iter().zip(&c.raios_cm).zip(cantos).enumerate() {
        if !(perto(*g, *ge, TOL_RAD) && perto(*r, *re, TOL_CM)) {
            return Err(format!("canto {i}: giro {g} raio {r} esperado {ge} {re}"));
        }
    }
    Ok(())
}

#[test]
fn croqui_bate_com_o_prototipo_nos_181_casos() {
    let casos = ler(DOURADO);
    assert_eq!(casos.len(), CASOS_ESPERADOS, "casos lidos do dourado");
    let falhas: Vec<String> = casos
        .iter()
        .filter_map(|c| conferir(c).err().map(|e| format!("{}: {e}", c.nome)))
        .collect();
    assert!(
        falhas.is_empty(),
        "{} casos diferem:\n{}",
        falhas.len(),
        falhas.join("\n")
    );
}

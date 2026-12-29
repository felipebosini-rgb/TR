//! K5 e K12: textos das cotas, cadeia fechada e quadro de quantitativos (`forma_cotas.py`, K5 `mm`,
//! `txt`, `cm`, `elevacao`, `fechar`; K12 é só da Rust).
//!
//! Armadilhas da tradução: `floor` (não `trunc`); `//` e `%` do Python são de piso (`div_euclid` e
//! `rem_euclid`); `round()` do Python é meio para o par (`round_ties_even`).

use civil_base::tol::{EMPATE_COTA, JUNTA_COTA, MEIO_COTA_MM};

use super::{CadeiaFechada, ErroFormaCotas, LinhaDoQuadro, valor_ok};

/// Metros para milímetros inteiros: `floor(d·1000 + 0,5 + MEIO)`, também com negativo (elevação).
pub(crate) fn mm(d: f64) -> i64 {
    (d * 1000.0 + 0.5 + MEIO_COTA_MM).floor() as i64
}

/// Milímetros inteiros para texto em cm: sem casa se é múltiplo de 10, senão com uma casa e vírgula.
pub(crate) fn txt(un: i64) -> String {
    let (q, r) = (un.div_euclid(10), un.rem_euclid(10));
    if r == 0 {
        q.to_string()
    } else {
        format!("{q},{r}")
    }
}

/// Texto de uma medida em metros, em cm (`cm`).
pub(crate) fn cm(d: f64) -> String {
    txt(mm(d))
}

/// Elevação em metros: «EL. 109,00»; com 3 casas só quando o milímetro não é zero.
pub(crate) fn elevacao(z: f64) -> String {
    let u0 = mm(z);
    let s = if u0 < 0 { "-" } else { "" };
    let u = u0.abs();
    let (k, r) = (u.div_euclid(1000), u.rem_euclid(1000));
    if u % 10 == 0 {
        format!("EL. {s}{k},{:02}", r.div_euclid(10))
    } else {
        format!("EL. {s}{k},{r:03}")
    }
}

/// Maior número de cota aceito, em mm (2e9): acima disto a soma não é confiável.
const COTA_MAX_MM: i64 = 2_000_000_000;

/// Texto de uma cota em metros, em cm (K5). «-» se o número não é válido ou é negativo além do meio
/// milímetro (uma cota não tem medida negativa).
pub fn texto_cm(d_m: f64) -> String {
    if !valor_ok(d_m) || mm(d_m) < 0 {
        return "-".to_string();
    }
    cm(d_m)
}

/// Texto de uma elevação em metros (K7): «EL. 109,00», «EL. -3,50», «EL. 0,00». «-» se o número não
/// é válido.
pub fn texto_elevacao(z_m: f64) -> String {
    if !valor_ok(z_m) {
        return "-".to_string();
    }
    elevacao(z_m)
}

/// Pares de posições consecutivas.
pub(crate) fn pares(pos: &[f64]) -> Vec<(f64, f64)> {
    pos.iter()
        .zip(pos.iter().skip(1))
        .map(|(a, b)| (*a, *b))
        .collect()
}

/// Fecha a cadeia (K5 `fechar`). `ja[i]`: milímetros já cotados para a parcial `i`, ou `None`.
/// Três passadas: com os números de `ja` e a total de `tot_ja`; com os de `ja` e a total refeita
/// (esquece a total); e sem nenhum número de `ja`. Em cada uma, a parcial de maior erro acerta de 1 em
/// 1 mm no sentido que falta. Devolve `(parciais, total, índices das acertadas)`.
///
/// Erro `CadeiaNaoFecha` se as posições não são finitas, em faixa (até `LIMITE_VALOR`), em ordem
/// estritamente crescente, se os números de `ja` ou `tot_ja` estão fora de 0 a 2e9, ou se nenhuma
/// passada fecha.
pub(crate) fn fechar(
    pos: &[f64],
    ja: &[Option<i64>],
    tot_ja: Option<i64>,
) -> Result<(Vec<i64>, i64, Vec<usize>), ErroFormaCotas> {
    let faixa = 0..=COTA_MAX_MM;
    if pos.len() < 2
        || pos.iter().any(|p| !valor_ok(*p))
        || pos.windows(2).any(|w| matches!(w, [a, b] if b <= a))
        || ja.iter().flatten().any(|j| !faixa.contains(j))
        || tot_ja.is_some_and(|t| !faixa.contains(&t))
    {
        return Err(ErroFormaCotas::CadeiaNaoFecha);
    }
    let segs = pares(pos);
    let real: Vec<f64> = segs.iter().map(|(a, b)| (b - a) * 1000.0).collect();
    let n = real.len();
    let ja_i = |i: usize| ja.get(i).copied().flatten();
    let primeiro = pos.first().copied().unwrap_or(0.0);
    let ultimo = pos.last().copied().unwrap_or(0.0);
    let tot_mm = mm(ultimo - primeiro);
    // Python: (livre, sem_tot) = (F, F), (F, T), (T, T); aqui `usa_ja` = não livre.
    for (usa_ja, sem_tot) in [(true, false), (true, true), (false, true)] {
        let mut un: Vec<i64> = (0..n)
            .map(|i| match ja_i(i) {
                Some(j) if usa_ja => j,
                _ => segs.get(i).map_or(0, |(a, b)| mm(b - a)),
            })
            .collect();
        let pode: Vec<usize> = (0..n).filter(|&i| !usa_ja || ja_i(i).is_none()).collect();
        let tot = match tot_ja {
            Some(t) if !sem_tot => t,
            _ => tot_mm,
        };
        let soma: i64 = un.iter().sum();
        let Some(mut falta) = tot.checked_sub(soma) else {
            continue;
        };
        let mut mexidas: Vec<usize> = Vec::new();
        // Teto: cada passo reduz |falta| em 1, então |falta| inicial + 1 nunca corta conta certa.
        let mut passos = falta.unsigned_abs() + 1;
        while falta != 0 && passos > 0 {
            passos -= 1;
            let s: i64 = if falta > 0 { 1 } else { -1 };
            let ok: Vec<usize> = pode
                .iter()
                .copied()
                .filter(|&i| {
                    let u = un.get(i).copied().unwrap_or(0);
                    let r = real.get(i).copied().unwrap_or(0.0);
                    u.checked_add(s)
                        .is_some_and(|nu| (nu as f64 - r).abs() <= 1.0 + MEIO_COTA_MM)
                })
                .collect();
            if ok.is_empty() {
                break;
            }
            let valor = |i: usize| {
                let u = un.get(i).copied().unwrap_or(0);
                let r = real.get(i).copied().unwrap_or(0.0);
                (s as f64) * (r - u as f64)
            };
            let m = ok
                .iter()
                .map(|&i| valor(i))
                .fold(f64::NEG_INFINITY, f64::max);
            let Some(i) = ok.iter().copied().find(|&i| valor(i) >= m - JUNTA_COTA) else {
                break;
            };
            if let Some(slot) = un.get_mut(i) {
                *slot += s;
            }
            falta -= s;
            mexidas.push(i);
        }
        if falta == 0 {
            mexidas.sort();
            mexidas.dedup();
            return Ok((un, tot, mexidas));
        }
    }
    Err(ErroFormaCotas::CadeiaNaoFecha)
}

/// Cadeia fechada (K5): posições em metros, em ordem; `ja[i]` são os milímetros já cotados para a
/// parcial `i` (`None` para nenhum; vazio = nenhuma); `total_ja` é a total já cotada, se há.
///
/// Erro `CadeiaNaoFecha` com menos de 2 posições, posição não finita ou fora de faixa, posições fora
/// de ordem estrita, ou sem acerto dentro de 1 mm por cota.
pub fn fechar_cadeia(
    pos: &[f64],
    ja: &[Option<i64>],
    total_ja: Option<i64>,
) -> Result<CadeiaFechada, ErroFormaCotas> {
    let (parciais_mm, total_mm, acertadas) = fechar(pos, ja, total_ja)?;
    Ok(CadeiaFechada {
        parciais_mm,
        total_mm,
        acertadas,
    })
}

/// Maior valor do quadro aceito, em m² ou m³ (1e9): acima disto sai «-».
const QUADRO_MAX: f64 = 1e9;

/// Valor do quadro em duas casas, com vírgula e meio para cima; «-» se não é número válido.
fn valor_do_quadro(x: f64, unidade: &str) -> String {
    if !x.is_finite() || !(0.0..=QUADRO_MAX).contains(&x) {
        return "-".to_string();
    }
    let n = (x * 100.0 + 0.5 + EMPATE_COTA).floor() as i64;
    format!("{},{:02} {unidade}", n.div_euclid(100), n.rem_euclid(100))
}

/// Rótulo do concreto: «Concreto C25» (fck inteiro, sem casa), «Concreto C27,5» (uma casa). Fora de
/// 5 a 150 MPa, ou sem fck, só «Concreto».
fn rotulo_do_concreto(fck: Option<f64>) -> String {
    match fck {
        Some(f) if f.is_finite() && (5.0..=150.0).contains(&f) => {
            let d = (f * 10.0 + 0.5 + EMPATE_COTA).floor() as i64;
            if d % 10 == 0 {
                format!("Concreto C{}", d.div_euclid(10))
            } else {
                format!("Concreto C{},{}", d.div_euclid(10), d.rem_euclid(10))
            }
        }
        _ => "Concreto".to_string(),
    }
}

/// Quadro de quantitativos (K12): «Concreto C25» «12,35 m³» e «Fôrma» «45,60 m²».
pub fn quadro(volume_m3: f64, forma_m2: f64, fck_mpa: Option<f64>) -> Vec<LinhaDoQuadro> {
    vec![
        LinhaDoQuadro {
            rotulo: rotulo_do_concreto(fck_mpa),
            valor: valor_do_quadro(volume_m3, "m³"),
        },
        LinhaDoQuadro {
            rotulo: "Fôrma".to_string(),
            valor: valor_do_quadro(forma_m2, "m²"),
        },
    ]
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mm_tem_meio_micrometro_de_folga_no_arredondamento() {
        // 12,4985 mm: a folga de MEIO leva a 13 mm; sem ela daria 12
        assert_eq!(mm(0.0124985), 13);
    }
}

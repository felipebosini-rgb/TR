//! Traços de linha (T1 e T2 do contrato 2C2): tracejado à mão para as linhas ocultas (M10: traço 2,2,
//! vão 0,55) e traço-ponto para eixos e planos de corte (4,3 / 0,55 / 0,18 / 0,55).
//!
//! Conta por comprimento de arco ao longo da polilinha, de modo que o traço dobra na quina. Começa e
//! acaba em traço (assim as tracejadas se encontram num traço, M10). Segmento de comprimento nulo
//! não entra na conta; polilinha nula não dá traço nenhum.

use civil_base::tol::DEGENERADO_FOLHA_MM;

use super::P2;

/// Traço do tracejado (T1), em mm.
pub(crate) const T1_TRACO_MM: f64 = 2.2;
/// Vão do tracejado (T1), em mm.
pub(crate) const T1_VAO_MM: f64 = 0.55;
/// Traço longo do traço-ponto (T2), em mm.
pub(crate) const T2_LONGO_MM: f64 = 4.3;
/// Vão do traço-ponto (T2), em mm.
pub(crate) const T2_VAO_MM: f64 = 0.55;
/// Ponto do traço-ponto (T2), em mm.
pub(crate) const T2_PONTO_MM: f64 = 0.18;

/// Distância entre dois pontos.
pub(crate) fn dist(a: P2, b: P2) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Comprimento de uma polilinha (soma dos lados).
pub(crate) fn comprimento(pts: &[P2]) -> f64 {
    pts.windows(2)
        .map(|w| match w {
            [a, b] => dist(*a, *b),
            _ => 0.0,
        })
        .sum()
}

/// Acrescenta `p` a `v` se não repete o último ponto.
fn empurra(v: &mut Vec<P2>, p: P2) {
    match v.last() {
        Some(q) if dist(*q, p) <= DEGENERADO_FOLHA_MM => {}
        _ => v.push(p),
    }
}

/// Sub-polilinha entre os comprimentos de arco `s0` e `s1` (ao longo de `pts`). Os cantos entre os
/// dois entram; `s0` e `s1` fora da polilinha são cortados a ela.
pub(crate) fn sub_polilinha(pts: &[P2], s0: f64, s1: f64) -> Vec<P2> {
    let mut out: Vec<P2> = Vec::new();
    let mut ini = 0.0_f64;
    for w in pts.windows(2) {
        let [a, b] = w else {
            continue;
        };
        let l = dist(*a, *b);
        let fim = ini + l;
        let t0 = s0.max(ini);
        let t1 = s1.min(fim);
        if t1 >= t0 && l > DEGENERADO_FOLHA_MM {
            let f0 = ((t0 - ini) / l).clamp(0.0, 1.0);
            let f1 = ((t1 - ini) / l).clamp(0.0, 1.0);
            empurra(
                &mut out,
                [a[0] + (b[0] - a[0]) * f0, a[1] + (b[1] - a[1]) * f0],
            );
            empurra(
                &mut out,
                [a[0] + (b[0] - a[0]) * f1, a[1] + (b[1] - a[1]) * f1],
            );
        }
        ini = fim;
    }
    out
}

/// Número de traços inteiros para a conta de T1 e T2: arredondado, de no mínimo 1.
fn conta(v: f64) -> usize {
    let n = v.round().max(1.0);
    // `n` é finito e pelo menos 1; o tamanho de uma cadeia de traços é pequeno.
    n as usize
}

/// T1: tracejado de uma cadeia de comprimento `L`. `n = max(1, round((L + v)/(t + v)))` traços,
/// `k = L/(n·t + (n−1)·v)`; cada traço mede `k·t` e cada vão `k·v`, medidos ao longo da cadeia.
/// Devolve os traços (cada um uma polilinha). `L` nulo: nada.
pub(crate) fn tracejado(pts: &[P2]) -> Vec<Vec<P2>> {
    let l = comprimento(pts);
    if l <= DEGENERADO_FOLHA_MM {
        return Vec::new();
    }
    let (t, v) = (T1_TRACO_MM, T1_VAO_MM);
    let n = conta((l + v) / (t + v));
    let nf = n as f64;
    let k = l / (nf * t + (nf - 1.0) * v);
    let passo = k * (t + v);
    (0..n)
        .map(|i| {
            let s0 = i as f64 * passo;
            sub_polilinha(pts, s0, s0 + k * t)
        })
        .collect()
}

/// T2: traço-ponto de uma cadeia de comprimento `L`. Longo, vão, ponto, vão, longo, … ; `n` traços
/// longos e `n − 1` pontos, `n = max(1, round((L + 1,28)/5,58))`, `k = L/(n·4,3 + (n−1)·1,28)`.
/// Começa e acaba em traço longo. `L` nulo: nada.
pub(crate) fn traco_ponto(pts: &[P2]) -> Vec<Vec<P2>> {
    let l = comprimento(pts);
    if l <= DEGENERADO_FOLHA_MM {
        return Vec::new();
    }
    let entre = 2.0 * T2_VAO_MM + T2_PONTO_MM;
    let ciclo = T2_LONGO_MM + entre;
    let n = conta((l + entre) / ciclo);
    let nf = n as f64;
    let k = l / (nf * T2_LONGO_MM + (nf - 1.0) * entre);
    let mut out: Vec<Vec<P2>> = Vec::new();
    for i in 0..n {
        let s0 = i as f64 * ciclo * k;
        out.push(sub_polilinha(pts, s0, s0 + T2_LONGO_MM * k));
        if i + 1 < n {
            let p0 = s0 + (T2_LONGO_MM + T2_VAO_MM) * k;
            out.push(sub_polilinha(pts, p0, p0 + T2_PONTO_MM * k));
        }
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Tolerância da tabela de testes do contrato, em mm.
    const TOL: f64 = 1e-5;

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() <= TOL
    }

    #[test]
    fn t1_reto_dez_mm() {
        // Conta à mão: (10 + 0,55)/2,75 = 3,84 → 4 traços; k = 10/10,45; traço = 2,2·k; vão = 0,55·k
        let d = tracejado(&[[0.0, 0.0], [10.0, 0.0]]);
        assert_eq!(d.len(), 4);
        let traco = 2.2 * 10.0 / 10.45;
        let vao = 0.55 * 10.0 / 10.45;
        for t in &d {
            assert!(perto(comprimento(t), traco), "traço {}", comprimento(t));
        }
        let pontas: Vec<f64> = d.iter().flat_map(|t| t.iter().map(|p| p[0])).collect();
        assert!(perto(pontas[0], 0.0));
        assert!(perto(pontas[pontas.len() - 1], 10.0));
        // três vãos entre os quatro traços
        for i in 0..3 {
            let fim = d[i].last().map_or(0.0, |p| p[0]);
            let ini = d[i + 1].first().map_or(0.0, |p| p[0]);
            assert!(perto(ini - fim, vao), "vão {}", ini - fim);
        }
        assert!(perto(traco, 2.10526));
        assert!(perto(vao, 0.52632));
    }

    #[test]
    fn t1_curto_um_traco() {
        let d = tracejado(&[[0.0, 0.0], [2.0, 0.0]]);
        assert_eq!(d.len(), 1);
        let t = d.first().cloned().unwrap_or_default();
        assert!(perto(t.first().map_or(9.0, |p| p[0]), 0.0));
        assert!(perto(t.last().map_or(9.0, |p| p[0]), 2.0));
    }

    #[test]
    fn t1_quina_soma_dos_tracos() {
        // (0,0)-(5,0)-(5,5): mesma conta de L = 10; a soma dos traços é 4 × 2,10526 = 8,42105.
        let d = tracejado(&[[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]]);
        assert_eq!(d.len(), 4);
        let soma: f64 = d.iter().map(|t| comprimento(t)).sum();
        assert!(perto(soma, 8.42105), "soma {soma}");
    }

    #[test]
    fn t1_nulo_nada() {
        assert!(tracejado(&[[1.0, 1.0], [1.0, 1.0]]).is_empty());
        assert!(tracejado(&[]).is_empty());
    }

    #[test]
    fn t2_vinte_mm() {
        // n = round(21,28/5,58) = 4 longos e 3 pontos; k = 20/21,04
        let d = traco_ponto(&[[0.0, 0.0], [20.0, 0.0]]);
        let longos: Vec<f64> = d
            .iter()
            .map(|t| comprimento(t))
            .filter(|l| *l > 1.0)
            .collect();
        let pontos: Vec<f64> = d
            .iter()
            .map(|t| comprimento(t))
            .filter(|l| *l < 1.0)
            .collect();
        assert_eq!(longos.len(), 4);
        assert_eq!(pontos.len(), 3);
        for l in &longos {
            assert!(perto(*l, 4.08745), "longo {l}");
        }
        for p in &pontos {
            assert!(perto(*p, 0.17110), "ponto {p}");
        }
        let primeiro = d.first().and_then(|t| t.first()).map_or(9.0, |p| p[0]);
        let ultimo = d.last().and_then(|t| t.last()).map_or(9.0, |p| p[0]);
        assert!(perto(primeiro, 0.0));
        assert!(perto(ultimo, 20.0));
    }

    #[test]
    fn t1_quina_segundo_traco_com_tres_pontos() {
        // L = 10 (3,5 + 6,5), n = 4, k = 10/(4·2,2 + 3·0,55) = 0,956938; passo = k·2,75 = 2,631579.
        // 2º traço: de (2,63158; 0) a (3,5; 0), quina, e até 1,23684 no segundo lado (2,10526 de traço)
        let d = tracejado(&[[0.0, 0.0], [3.5, 0.0], [3.5, 6.5]]);
        assert_eq!(d.len(), 4);
        let seg = d.get(1).map_or(Vec::new(), |t| t.clone());
        assert_eq!(seg.len(), 3, "pontos {seg:?}");
        if let [a, b, c] = seg.as_slice() {
            assert!(perto(a[0], 2.63158) && perto(a[1], 0.0), "início {a:?}");
            assert!(perto(b[0], 3.5) && perto(b[1], 0.0), "quina {b:?}");
            assert!(perto(c[0], 3.5) && perto(c[1], 1.23684), "fim {c:?}");
        }
    }

    #[test]
    fn t2_ponto_entre_os_longos_na_posicao_da_conta() {
        // L = 20, n = 4, k = 20/21,04 = 0,950570. O 1º ponto começa em k·(4,3 + 0,55) = 4,61027 e
        // acaba em k·(4,3 + 0,55 + 0,18) = 4,78137 (o ponto tem 0,17110 de comprimento).
        let d = traco_ponto(&[[0.0, 0.0], [20.0, 0.0]]);
        let ponto = d.get(1).map_or(Vec::new(), |t| t.clone());
        assert!(ponto.len() >= 2, "ponto {ponto:?}");
        let ini = ponto.first().map_or(-1.0, |p| p[0]);
        let fim = ponto.last().map_or(-1.0, |p| p[0]);
        assert!(perto(ini, 4.61027), "início {ini}");
        assert!(perto(fim, 4.78137), "fim {fim}");
    }
}

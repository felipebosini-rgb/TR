//! K10 (`forma_cotas.py`, `recorta`, `retas_de_corte`, `poe_marcas`): marcas de corte no papel.
//!
//! A marca é a reta do plano no papel (só para corte perpendicular ao desenho): um traço grosso de
//! 9 mm para fora da caixa e o fino entre as pontas, interrompido a 0,5 mm de cada letra.
//! Armadilhas: `recorta` devolve a ponta com menor (x, y) (ou menor y se vertical); a interrupção
//! das letras ordena por `(início, fim)`.

use civil_base::tol::{DIRECAO_COTA, EMPATE_COTA};

use super::{CorteMarcado, DesenhoCotado, MarcaDeCorte};

/// Traço grosso para fora da caixa, em mm.
const GROSSO_MM: f64 = 9.0;
/// Folga da caixa do desenho até o retângulo das marcas, em mm.
const FOLGA_CAIXA_MM: f64 = 3.0;
/// Folga da interrupção do fino em volta de cada letra, em mm.
const FOLGA_LETRA_MM: f64 = 0.5;

/// Trecho da reta `n·p = q` dentro da caixa `c = [x0, y0, x1, y1]`: `(a, b, u)`, com `a` de menor
/// (x, y) e `u` a direção. `None` se a reta não passa pela caixa.
pub(crate) fn recorta(n: [f64; 2], q: f64, c: [f64; 4]) -> Option<([f64; 2], [f64; 2], [f64; 2])> {
    let o = [n[0] * q, n[1] * q];
    let mut u = [-n[1], n[0]];
    let mut t0 = f64::NEG_INFINITY;
    let mut t1 = f64::INFINITY;
    for (oi, ui, c0, c1) in [(o[0], u[0], c[0], c[2]), (o[1], u[1], c[1], c[3])] {
        if ui.abs() < DIRECAO_COTA {
            if oi < c0 || oi > c1 {
                return None;
            }
            continue;
        }
        let x = (c0 - oi) / ui;
        let y = (c1 - oi) / ui;
        t0 = t0.max(x.min(y));
        t1 = t1.min(x.max(y));
    }
    if t0 >= t1 {
        return None;
    }
    if u[0] < -DIRECAO_COTA || (u[0].abs() <= DIRECAO_COTA && u[1] < 0.0) {
        u = [-u[0], -u[1]];
        let (nt0, nt1) = (-t1, -t0);
        t0 = nt0;
        t1 = nt1;
    }
    Some((
        [o[0] + u[0] * t0, o[1] + u[1] * t0],
        [o[0] + u[0] * t1, o[1] + u[1] * t1],
        u,
    ))
}

/// Retas dos cortes no papel (`retas_de_corte`): `(nome, n, q)` com `n` o sentido do olhar no papel
/// e `q` o plano em mm. Só corte perpendicular ao desenho (`|n| >= 1`).
pub(crate) fn retas_de_corte(
    direita: [f64; 3],
    cima: [f64; 3],
    cortes: &[CorteMarcado],
    lo: [f64; 2],
    f: f64,
) -> Vec<(String, [f64; 2], f64)> {
    let mut out = Vec::new();
    for c in cortes {
        let n0 = dot(c.olhar, direita);
        let n1 = dot(c.olhar, cima);
        let l = n0.hypot(n1);
        if l < 1.0 - EMPATE_COTA {
            continue;
        }
        let n = [n0 / l, n1 / l];
        let q = (c.plano / l - n[0] * lo[0] - n[1] * lo[1]) * f;
        out.push((c.nome.clone(), n, q));
    }
    out
}

/// Produto escalar de dois vetores de 3 componentes.
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Marcas de corte no desenho (`poe_marcas`): a caixa é a sem as marcas, com 3 mm de folga.
pub(crate) fn poe_marcas(
    pp: &mut DesenhoCotado,
    retas: &[(String, [f64; 2], f64)],
    w: f64,
    h: f64,
) {
    let [x0, y0, x1, y1] = pp.caixa(w, h);
    let cx = [
        x0 - FOLGA_CAIXA_MM,
        y0 - FOLGA_CAIXA_MM,
        x1 + FOLGA_CAIXA_MM,
        y1 + FOLGA_CAIXA_MM,
    ];
    for (nome, n, q) in retas {
        let Some((a, b, u)) = recorta(*n, *q, cx) else {
            continue;
        };
        let comp = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut tira: Vec<(f64, f64)> = Vec::new();
        for l in &pp.letras {
            let c = l.caixa;
            let jan = [
                c[0] - FOLGA_LETRA_MM,
                c[1] - FOLGA_LETRA_MM,
                c[2] + FOLGA_LETRA_MM,
                c[3] + FOLGA_LETRA_MM,
            ];
            if let Some((i0, i1, _)) = recorta(*n, *q, jan) {
                tira.push((dist(a, i0), dist(a, i1)));
            }
        }
        tira.sort_by(|p, r| p.0.total_cmp(&r.0).then(p.1.total_cmp(&r.1)));
        let mut fino: Vec<[[f64; 2]; 2]> = Vec::new();
        let mut t = 0.0_f64;
        let mut marcos = tira.clone();
        marcos.push((comp, comp));
        for (i, j) in marcos {
            if i - t > EMPATE_COTA {
                fino.push([
                    [a[0] + u[0] * t, a[1] + u[1] * t],
                    [a[0] + u[0] * i, a[1] + u[1] * i],
                ]);
            }
            t = t.max(j);
        }
        pp.marcas.push(MarcaDeCorte {
            nome: nome.clone(),
            olhar: *n,
            grossos: [
                [[a[0] - GROSSO_MM * u[0], a[1] - GROSSO_MM * u[1]], a],
                [b, [b[0] + GROSSO_MM * u[0], b[1] + GROSSO_MM * u[1]]],
            ],
            finos: fino,
        });
    }
}

/// Distância entre dois pontos.
fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

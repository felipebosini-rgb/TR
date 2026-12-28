//! Croqui da barra dentro de uma célula da tabela de dobra, e as cotas que ele leva.
//!
//! Regras (espelham `prototipo/folha.py`, funções `andar`, `cruzamentos`, `na_celula`, `cotar`):
//! - Em escala se todo lado cabe com a cota inteira (cota de cada lado em cm, passo de 0,95 por
//!   tentativa, 60 tentativas). Senão, fora de escala, com os ângulos certos e os lados de tamanho
//!   mínimo de 7, 5,5 ou 4 mm (o gancho só usa o mínimo de 4 mm). Por último, a maior escala que cabe.
//! - Fora de escala, a barra não cruza mais vezes que a real, e a que fecha (estribo de qualquer forma)
//!   continua fechada; senão, vai à maior escala que cabe.
//! - Cota sem lugar: a célula sai sem cota no desenho (`sem_cota`), com a lista «cotas …» no texto.
//! - Cota: texto com a cota inteira em cm, ao lado do lado, sem bater na barra nem em outra cota.
//! - Cota não atravessa outro trecho da barra: o traço do lado até o texto não pode cruzar a barra. Senão,
//!   o lugar não serve. O traço nasce 2 µm de papel além da face (cota de fora) ou além da outra face, ou do
//!   eixo na célula, que não tem espessura (cota de dentro): a própria barra não conta.
//! - No detalhe em escala, lado que só tem lugar atravessando fica com o primeiro deles (o gancho cotado por
//!   fora do canto): é melhor que tirar todas as cotas do desenho. Na célula não: lá há o fora de escala.
//! - Coordenadas: mm de papel, centradas na célula (origem no centro do retângulo `w × h`).
//! - Croqui sem lados, com coordenada não finita, com lado de comprimento até
//!   `DEGENERADO_FOLHA_MM`, ou com `giros.len() + 1 != lados.len()`: sem desenho (`None`).
//! - Nenhum laço sem fim: as tentativas têm limite fixo.

use std::f64::consts::{FRAC_PI_2, PI};

use civil_base::tol;

use super::texto::{
    ALTURA_TEXTO_MM, AncoraTexto, Caixa, FOLGA_MM, TextoFolha, caixa, cruza, separados, texto,
};
use crate::croqui::Croqui;

/// Menor lado de um croqui fora de escala, em mm; o maior lado se distingue do menor.
pub(super) const LMIN_MAIOR_MM: f64 = 7.0;
/// Segundo tamanho mínimo de lado, em mm.
pub(super) const LMIN_MEIO_MM: f64 = 5.5;
/// Menor tamanho de lado (e o do gancho), em mm.
pub(super) const LMIN_MENOR_MM: f64 = 4.0;
/// Raio, em mm, do canto no croqui fora de escala.
const RAIO_ESQUEMA_MM: f64 = 1.5;
/// Fator de cada tentativa de escala (0,95 da anterior).
const PASSO: f64 = 0.95;
/// Número de tentativas de escala; depois disso o croqui vai ao menor tamanho que ainda cabe.
const NPASSOS: usize = 60;
/// Barra fechada: vão entre o primeiro e o último lado de até esta fração do maior lado.
const FECHA: f64 = 0.05;
/// Escala de «sem limite»: lado nulo não restringe a conta da escala.
const SEM_LIMITE: f64 = 1e9;

/// Lado do croqui em trabalho: pontos das pontas (no referencial de quem chama), normal, cota em cm
/// (real e inteira), gancho e repetição (estribo).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Lado {
    /// Início do lado, em mm ou cm (conforme a escala de quem chama).
    pub a: [f64; 2],
    /// Fim do lado.
    pub b: [f64; 2],
    /// Normal do lado, unitária, para fora da barra.
    pub n: [f64; 2],
    /// Cota externa real, sem arredondar (só serve para a escala).
    pub cota: f64,
    /// Cota externa inteira, em cm: é o número escrito.
    pub cm: u32,
    /// Verdadeiro se o lado é gancho.
    pub gancho: bool,
    /// Verdadeiro se o lado repete outro (estribo): não recebe cota.
    pub rep: bool,
}

/// Croqui da barra pronto para a célula: pontos e textos centrados em (0, 0), em mm de papel.
#[derive(Debug, Clone, PartialEq)]
pub struct CroquiNaCelula {
    /// Pontos do desenho (polilinha do eixo), em mm, centrados na célula.
    pub pontos: Vec<[f64; 2]>,
    /// Textos das cotas, em mm, centrados na célula.
    pub textos: Vec<TextoFolha>,
    /// Verdadeiro se o desenho saiu sem cota (o texto «cotas …» é que as leva).
    pub sem_cota: bool,
}

/// Lados do croqui de entrada (em cm), na ordem do eixo.
pub(super) fn lados_de(c: &Croqui) -> Vec<Lado> {
    c.lados
        .iter()
        .map(|l| Lado {
            a: l.inicio,
            b: l.fim,
            n: l.normal,
            cota: l.cota_cm,
            cm: l.cota_inteira,
            gancho: l.gancho,
            rep: l.repetida,
        })
        .collect()
}

/// Multiplica cada ponto por `k`.
pub(super) fn escala_pts(p: &[[f64; 2]], k: f64) -> Vec<[f64; 2]> {
    p.iter().map(|q| [q[0] * k, q[1] * k]).collect()
}

/// Multiplica as pontas dos lados por `k` (normal, cota e cm não mudam).
pub(super) fn escala_lados(l: &[Lado], k: f64) -> Vec<Lado> {
    l.iter()
        .map(|x| Lado {
            a: [x.a[0] * k, x.a[1] * k],
            b: [x.b[0] * k, x.b[1] * k],
            ..*x
        })
        .collect()
}

/// Ângulo do texto de uma cota: o da reta do lado, virado para ler da direita (até 15° além da
/// vertical). Devolve radianos.
fn legivel(d: [f64; 2]) -> f64 {
    let mut a = d[1].atan2(d[0]);
    if a > 105.0f64.to_radians() {
        a -= PI;
    } else if a <= (-75.0f64).to_radians() {
        a += PI;
    }
    a
}

/// Texto «cotas a, b, c» com as cotas dos lados que não se repetem, em cm inteiros.
pub(super) fn lista_cotas(c: &Croqui) -> String {
    let cotas: Vec<String> = c
        .lados
        .iter()
        .filter(|l| !l.repetida)
        .map(|l| l.cota_inteira.to_string())
        .collect();
    format!("cotas {}", cotas.join(", "))
}

/// Cotas dos lados (sem repetidos) em torno da polilinha `pts`, sem bater na barra nem entre si.
/// Devolve `None` se algum lado não tem lugar. `diam` zero é a célula da tabela de dobra; maior que zero, o
/// detalhe em escala, em que o lugar que atravessa a barra serve de reserva.
pub(super) fn cotar(pts: &[[f64; 2]], lados: &[Lado], diam: f64) -> Option<Vec<TextoFolha>> {
    let mut out: Vec<TextoFolha> = Vec::new();
    // Da face ao fim da barra desenhada: o diâmetro ou, na célula em escala, até o eixo (o 1º lado começa no
    // 1º ponto do eixo, meio diâmetro para fora).
    let ate_eixo = match (pts.first(), lados.first()) {
        (Some(p), Some(l)) => (p[0] - l.a[0]).hypot(p[1] - l.a[1]),
        _ => 0.0,
    };
    let espessura = diam.max(ate_eixo);
    for l in lados {
        if l.rep {
            continue;
        }
        let v = [l.b[0] - l.a[0], l.b[1] - l.a[1]];
        let mut achou: Option<TextoFolha> = None;
        let mut reserva: Option<TextoFolha> = None;
        'busca: for sg in [1.0f64, -1.0] {
            for k in 0..4usize {
                for f in [0.0f64, 0.25, -0.25] {
                    let o = sg
                        * (FOLGA_MM + ALTURA_TEXTO_MM / 2.0 + (k as f64) * (ALTURA_TEXTO_MM / 2.0))
                        - if sg > 0.0 { 0.0 } else { diam };
                    let ponto = [
                        (l.a[0] + l.b[0]) / 2.0 + v[0] * f + l.n[0] * o,
                        (l.a[1] + l.b[1]) / 2.0 + v[1] * f + l.n[1] * o,
                    ];
                    let t = texto(
                        &l.cm.to_string(),
                        ponto,
                        ALTURA_TEXTO_MM,
                        legivel(v),
                        AncoraTexto::Centro,
                    );
                    // Traço da cota: de 2 µm além da face (ou do outro lado da barra, se a cota está do
                    // lado de dentro) até o centro do texto. Se outro trecho da barra o cruza, o lugar não
                    // serve, ou só serve de reserva (detalhe em escala).
                    let ini = sg * 2.0 * tol::FOLHA_MM - if sg > 0.0 { 0.0 } else { espessura };
                    let de = [
                        (l.a[0] + l.b[0]) / 2.0 + v[0] * f + l.n[0] * ini,
                        (l.a[1] + l.b[1]) / 2.0 + v[1] * f + l.n[1] * ini,
                    ];
                    let atravessa = pts
                        .windows(2)
                        .any(|w| matches!(w, [p, q] if cruza(de, t.ponto, *p, *q)));
                    if atravessa && (diam <= 0.0 || reserva.is_some()) {
                        continue;
                    }
                    let c = t.cantos(FOLGA_MM / 2.0);
                    let cb = t.cantos(FOLGA_MM / 2.0 + diam / 2.0);
                    let livre_de_cotas = out.iter().all(|u| separados(&c, &u.cantos(0.0)));
                    let livre_da_barra = pts.windows(2).all(|w| match w {
                        [p, q] => separados(&cb, &[*p, *q]),
                        _ => true,
                    });
                    if livre_de_cotas && livre_da_barra {
                        if atravessa {
                            reserva = Some(t);
                            continue;
                        }
                        achou = Some(t);
                        break 'busca;
                    }
                }
            }
        }
        out.push(achou.or(reserva)?);
    }
    Some(out)
}

/// Pontas `(a, b)` de um lado no desenho esquemático.
type Pontas = ([f64; 2], [f64; 2]);

/// Barra esquemática: lados de comprimento `comps` (mm, até a quina; gancho: só o reto), com
/// cantos de raio `r`. Devolve os pontos e as pontas `(a, b)` de cada lado.
fn andar(
    dirs: &[[f64; 2]],
    comps: &[f64],
    giros: &[f64],
    ganchos: &[bool],
    r: f64,
) -> (Vec<[f64; 2]>, Vec<Pontas>) {
    let t: Vec<f64> = giros
        .iter()
        .map(|g| r * (g.abs().min(FRAC_PI_2) / 2.0).tan())
        .collect();
    let (mut x, mut y) = (0.0f64, 0.0f64);
    let mut p: Vec<[f64; 2]> = vec![[x, y]];
    let mut ab: Vec<Pontas> = Vec::new();
    for (i, (u, c)) in dirs.iter().zip(comps.iter()).enumerate() {
        let gancho = ganchos.get(i).copied().unwrap_or(false);
        let t0 = if i > 0 && !gancho {
            t.get(i - 1).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        let t1 = if i < giros.len() && !gancho {
            t.get(i).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        let s = c - t0 - t1;
        let a = [x - u[0] * t0, y - u[1] * t0];
        x += u[0] * s;
        y += u[1] * s;
        ab.push((a, [x + u[0] * t1, y + u[1] * t1]));
        p.push([x, y]);
        if let Some(&g) = giros.get(i) {
            let raw = (g.abs() / 15.0f64.to_radians() - tol::PASSO_ARCO_FOLHA).ceil();
            let n: usize = if raw >= 1.0 { raw as usize } else { 1 };
            let ang = u[1].atan2(u[0]);
            let sg = if g > 0.0 { 1.0 } else { -1.0 };
            let cx = x - ang.sin() * r * sg;
            let cy = y + ang.cos() * r * sg;
            for k in 1..=n {
                let h = ang + g * (k as f64) / (n as f64);
                p.push([cx + h.sin() * r * sg, cy - h.cos() * r * sg]);
            }
            if let Some(&ult) = p.last() {
                x = ult[0];
                y = ult[1];
            }
        }
    }
    (p, ab)
}

/// Número de pares de trechos não vizinhos que se cruzam (ver `texto::cruza`).
fn cruzamentos(p: &[[f64; 2]]) -> usize {
    let segs: Vec<([f64; 2], [f64; 2])> = p
        .windows(2)
        .filter_map(|w| match w {
            [a, b] => Some((*a, *b)),
            _ => None,
        })
        .collect();
    let mut n = 0usize;
    for (i, s) in segs.iter().enumerate() {
        for t in segs.iter().skip(i + 2) {
            if cruza(s.0, s.1, t.0, t.1) {
                n += 1;
            }
        }
    }
    n
}

/// Distância do ponto `p` ao segmento `s` (de comprimento não nulo).
fn dist_segmento(p: [f64; 2], s: Pontas) -> f64 {
    let (a, b) = s;
    let v = [b[0] - a[0], b[1] - a[1]];
    let t = ((p[0] - a[0]) * v[0] + (p[1] - a[1]) * v[1]) / (v[0] * v[0] + v[1] * v[1]);
    let t = t.clamp(0.0, 1.0);
    (p[0] - a[0] - v[0] * t).hypot(p[1] - a[1] - v[1] * t)
}

/// Indica se a barra fecha: sem contar os ganchos, são pelo menos três lados e o último cruza o primeiro
/// ou chega a até `folga` dele (na unidade dos lados).
fn fecha(lados: &[Lado], folga: f64) -> bool {
    let corpo: Vec<Pontas> = lados
        .iter()
        .filter(|l| !l.gancho)
        .map(|l| (l.a, l.b))
        .collect();
    let [a, _, .., b] = corpo.as_slice() else {
        return false;
    };
    cruzamentos(&[a.0, a.1, b.0, b.1]) > 0
        || [
            dist_segmento(a.0, *b),
            dist_segmento(a.1, *b),
            dist_segmento(b.0, *a),
            dist_segmento(b.1, *a),
        ]
        .iter()
        .any(|d| *d <= folga)
}

/// Resultado de [`na_celula`]: pontos, textos e se saiu sem cota.
pub(super) type Desenho = (Vec<[f64; 2]>, Vec<TextoFolha>, bool);

/// Fecha um desenho: cotas (com `exige`, sem cota é recusa), caixa do conjunto dentro de `w × h` e
/// centralização em (0, 0). `None` se não cabe ou se não há cota exigida.
fn fechar(
    p: Vec<[f64; 2]>,
    lados: &[Lado],
    w: f64,
    h: f64,
    exige: bool,
) -> Option<(Vec<[f64; 2]>, Vec<TextoFolha>)> {
    let e = tol::FOLHA_MM;
    let mut t = match cotar(&p, lados, 0.0) {
        Some(t) => t,
        None => {
            if exige {
                return None;
            }
            Vec::new()
        }
    };
    let mut todos = p.clone();
    for x in &t {
        todos.extend_from_slice(&x.cantos(0.0));
    }
    let b: Caixa = caixa(&todos);
    if b[2] - b[0] > w + e || b[3] - b[1] > h + e {
        return None;
    }
    let dx = -(b[0] + b[2]) / 2.0;
    let dy = -(b[1] + b[3]) / 2.0;
    let mover = |q: [f64; 2]| [q[0] + dx, q[1] + dy];
    let pm: Vec<[f64; 2]> = p.iter().map(|q| mover(*q)).collect();
    for x in t.iter_mut() {
        x.ponto = mover(x.ponto);
    }
    Some((pm, t))
}

/// Desenho da barra (pontos e cotas) num retângulo `w × h` centrado em (0, 0). Tenta a escala das
/// cotas, depois o croqui fora de escala, e por último a maior escala que cabe sem cota. `None` se
/// nem isso cabe.
pub(super) fn na_celula(
    p0: &[[f64; 2]],
    l0: &[Lado],
    giros: &[f64],
    w: f64,
    h: f64,
) -> Option<Desenho> {
    let e = tol::FOLHA_MM;
    let deg = tol::DEGENERADO_FOLHA_MM;
    let b = caixa(p0);
    let lw = b[2] - b[0];
    let lh = b[3] - b[1];
    let mx = l0.iter().map(|l| l.cota).fold(f64::NEG_INFINITY, f64::max);
    let kmax = (if lw > deg { w / lw } else { SEM_LIMITE }).min(if lh > deg {
        h / lh
    } else {
        SEM_LIMITE
    });

    // 1º: em escala, com as cotas inteiras; para quando um lado ficaria menor que o mínimo.
    for j in 0..NPASSOS {
        let k = kmax * PASSO.powf(j as f64);
        let pequeno = l0.iter().any(|l| {
            let minimo = if l.gancho {
                LMIN_MENOR_MM
            } else {
                LMIN_MAIOR_MM
            };
            l.cota * k < minimo
        });
        if pequeno {
            break;
        }
        if let Some((p, t)) = fechar(escala_pts(p0, k), &escala_lados(l0, k), w, h, true) {
            return Some((p, t, false));
        }
    }

    // 2º: fora de escala, com os ângulos certos.
    let dirs: Vec<[f64; 2]> = l0
        .iter()
        .map(|l| {
            let v = [l.b[0] - l.a[0], l.b[1] - l.a[1]];
            let m = v[0].hypot(v[1]);
            [v[0] / m, v[1] / m]
        })
        .collect();
    let ganchos: Vec<bool> = l0.iter().map(|l| l.gancho).collect();
    let x0 = cruzamentos(p0);
    let fechada = fecha(l0, FECHA * mx);
    let minimos = [LMIN_MAIOR_MM, LMIN_MEIO_MM, LMIN_MENOR_MM];
    let combos: Vec<(bool, f64)> = minimos
        .iter()
        .map(|&m| (true, m))
        .chain(minimos.iter().map(|&m| (false, m)))
        .collect();
    for (proporcional, lm) in combos {
        for j in (0..NPASSOS).map(Some).chain(std::iter::once(None)) {
            let k = match j {
                None => 0.0,
                Some(j) => kmax * PASSO.powf(j as f64),
            };
            if proporcional && k * mx < lm {
                break;
            }
            let comps: Vec<f64> = l0.iter().map(|l| lm + k * l.cota).collect();
            let (pp, ab) = andar(&dirs, &comps, giros, &ganchos, RAIO_ESQUEMA_MM);
            let bb = caixa(&pp);
            if bb[2] - bb[0] > w + e || bb[3] - bb[1] > h + e || cruzamentos(&pp) > x0 {
                continue;
            }
            let lados: Vec<Lado> = ab
                .iter()
                .zip(l0.iter())
                .map(|((a, q), l)| Lado { a: *a, b: *q, ..*l })
                .collect();
            if fechada && !fecha(&lados, 2.0 * RAIO_ESQUEMA_MM) {
                continue;
            }
            if let Some((p, t)) = fechar(pp, &lados, w, h, true) {
                return Some((p, t, false));
            }
        }
    }

    // 3º: sem cota, na maior escala que cabe.
    for j in 0..NPASSOS {
        if let Some((p, t)) = fechar(
            escala_pts(p0, kmax * PASSO.powf(j as f64)),
            &escala_lados(l0, kmax * PASSO.powf(j as f64)),
            w,
            h,
            true,
        ) {
            return Some((p, t, false));
        }
    }
    let (p, t) = fechar(escala_pts(p0, kmax), &[], w, h, false)?;
    Some((p, t, true))
}

/// Croqui da barra numa célula de `largura_mm × altura_mm`, centrado em (0, 0), em mm de papel.
/// `None` quando não há o que desenhar: sem lados, medida não finita ou não positiva, `giros.len() + 1
/// != lados.len()`, coordenada não finita, ou lado de comprimento até `DEGENERADO_FOLHA_MM`.
#[must_use]
pub fn croqui_na_celula(
    croqui: &Croqui,
    largura_mm: f64,
    altura_mm: f64,
) -> Option<CroquiNaCelula> {
    let finito = |p: &[f64; 2]| p[0].is_finite() && p[1].is_finite();
    let medidas_ok =
        largura_mm.is_finite() && altura_mm.is_finite() && largura_mm > 0.0 && altura_mm > 0.0;
    if croqui.lados.is_empty() || !medidas_ok || croqui.giros_rad.len() + 1 != croqui.lados.len() {
        return None;
    }
    if !croqui.pontos.iter().all(finito) || !croqui.giros_rad.iter().all(|g| g.is_finite()) {
        return None;
    }
    for l in &croqui.lados {
        if !finito(&l.inicio) || !finito(&l.fim) || !finito(&l.normal) || !l.cota_cm.is_finite() {
            return None;
        }
        let comp = (l.fim[0] - l.inicio[0]).hypot(l.fim[1] - l.inicio[1]);
        if comp <= tol::DEGENERADO_FOLHA_MM {
            return None;
        }
    }
    let lados = lados_de(croqui);
    let (pontos, textos, sem_cota) = na_celula(
        &croqui.pontos,
        &lados,
        &croqui.giros_rad,
        largura_mm,
        altura_mm,
    )?;
    Some(CroquiNaCelula {
        pontos,
        textos,
        sem_cota,
    })
}

#[cfg(test)]
mod testes_unitarios {
    use super::*;

    #[test]
    fn legivel_vira_o_angulo_de_exatamente_menos_75_graus() {
        // Acha y com atan2(y, 1) == -75 graus exatos, varrendo em passos de 1 ulp.
        let theta = (-75.0f64).to_radians();
        let mut y = theta.tan();
        for _ in 0..400 {
            let a = y.atan2(1.0);
            if (a - theta).abs() < f64::MIN_POSITIVE {
                break;
            }
            y = if a < theta {
                y.next_up()
            } else {
                y.next_down()
            };
        }
        assert!(
            (y.atan2(1.0) - theta).abs() < f64::MIN_POSITIVE,
            "sem angulo exato"
        );
        // No limite, <= manda somar pi: 105 graus.
        assert!((legivel([1.0, y]) - (theta + PI)).abs() < 1e-12);
    }

    #[test]
    fn escala_proporcional_no_limite_exato_ainda_e_tentada() {
        // Com k = 14 e cota 0,5, k * mx = 7,0 = LMIN_MAIOR_MM exato. A escala cheia (j = 0) tem de ser
        // tentada: o lado 1 sai com 7 + 14 * 0,5 = 14 mm. Com o limite trocado, sai 5,5 + 7 = 12,5 mm.
        let p0 = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0]];
        let l0 = vec![
            Lado {
                a: [0.0, 0.0],
                b: [100.0, 0.0],
                n: [0.0, -1.0],
                cota: 0.5,
                cm: 1,
                gancho: false,
                rep: false,
            },
            Lado {
                a: [100.0, 0.0],
                b: [100.0, 50.0],
                n: [1.0, 0.0],
                cota: 0.25,
                cm: 1,
                gancho: false,
                rep: false,
            },
        ];
        let (pontos, _, sem_cota) = na_celula(&p0, &l0, &[FRAC_PI_2], 1400.0, 700.0).expect("cabe");
        assert!(!sem_cota);
        // Largura da caixa dos pontos = comprimento do lado 1 (o canto arredondado não muda o x máximo).
        let x0 = pontos.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let x1 = pontos
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!((x1 - x0 - 14.0).abs() < 1e-9, "largura {}", x1 - x0);
    }
}

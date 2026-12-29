//! K0 a K4 (`forma_cotas.py`, `circulos`, `medidas`, `cadeia`): caixa do desenho, candidatas no
//! eixo, grupos por posição, aberturas, saliências, eixos dos círculos e ressaltos.
//!
//! Armadilhas da tradução: o grupo compara com a PRIMEIRA posição; a posição do grupo é a do
//! cume se há; `max` do Python devolve o primeiro no empate (aqui, `find` e `fold(f64::max)`);
//! a ordenação é estável (`sort_by`), e as candidatas entram na ordem das linhas, depois as
//! quinas (por nó crescente), depois os cumes.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use civil_base::tol::{CUME_REPETIDO_VISTA, EMPATE_COTA, FOLGA_CIRCULO, JUNTA_COTA, NO_COTA};

use super::{ErroFormaCotas, P2, PosicaoDeCota, Seg2, TipoDePosicao, comp, ix, vista_ok};
use crate::forma_vista::circulos::{circulos as circulos_de, corda_de_circulo};
use crate::forma_vista::plano::Nos;
use crate::forma_vista::{Circulo, VistaDaPeca};

/// Limite absoluto do peso de uma cota (LIM_ABS, 10 cm).
const LIM_ABS: f64 = 0.10;
/// Limite relativo do peso de uma cota (LIM_REL, 5 % da maior medida da caixa).
const LIM_REL: f64 = 0.05;
/// Teto do limite relativo (LIM_MAX, 50 cm): sem ele um recorte de 1,40 m some numa laje de 30 m.
const LIM_MAX: f64 = 0.50;
/// Abertura mínima de uma cota de borda, em metros (ABERTURA_MIN, 2 cm).
pub(crate) const ABERTURA_MIN: f64 = 0.02;
/// Seno do ângulo de uma quina: |produto em cruz| acima disto (QUINA, `> .02`).
const QUINA: f64 = 0.02;

/// Caixa do desenho (K0): círculos inteiros, extremos, e o limite LIM da cota.
#[derive(Debug, Clone)]
pub(crate) struct Caixa {
    /// Círculos inteiros do desenho.
    pub(crate) circ: Vec<Circulo>,
    /// Canto mínimo `(x, y)`, em metros.
    pub(crate) lo: P2,
    /// Canto máximo `(x, y)`, em metros.
    pub(crate) hi: P2,
    /// Limite LIM das cotas, em metros.
    pub(crate) lim: f64,
}

/// Candidata a posição de cota (K1): posição, peso, sentido do lado alto, faixa na outra direção
/// e se é um cume.
#[derive(Debug, Clone, Copy)]
struct Cand {
    pos: f64,
    peso: f64,
    sentido: i8,
    faixa: Option<(f64, f64)>,
    cume: bool,
}

/// Retas da vista como segmentos.
fn segs_das_linhas(v: &VistaDaPeca) -> Vec<Seg2> {
    v.linhas.iter().map(|l| [l.a, l.b]).collect()
}

/// Caixa do desenho (K0). `None` se a vista não tem nenhum ponto.
pub(crate) fn caixa_do_desenho(v: &VistaDaPeca) -> Option<Caixa> {
    let circ = circulos_de(&segs_das_linhas(v));
    let mut pts: Vec<P2> = Vec::new();
    for s in &v.visiveis {
        pts.extend(s.iter().copied());
    }
    for l in &v.linhas {
        pts.push(l.a);
        pts.push(l.b);
    }
    for c in &v.cumes {
        pts.push(c.ponto);
    }
    for c in &circ {
        for s in [-1.0, 1.0] {
            pts.push([
                comp(c.centro, 0) + s * c.raio,
                comp(c.centro, 1) + s * c.raio,
            ]);
        }
    }
    if pts.is_empty() {
        return None;
    }
    let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
    let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &[x, y] in &pts {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    let (lo, hi) = ([x0, y0], [x1, y1]);
    let maior = (x1 - x0).max(y1 - y0);
    let lim = lim_da_caixa(maior);
    Some(Caixa { circ, lo, hi, lim })
}

/// LIM de uma caixa cuja maior medida é `maior` (metros): 5 %, nunca menos de 10 cm nem mais de
/// 50 cm (D11). Caixa de 30 m dá 0,50; de 9 m, 0,45; de 1 m, 0,10.
fn lim_da_caixa(maior: f64) -> f64 {
    LIM_ABS.max(LIM_MAX.min(LIM_REL * maior))
}

/// Ressalto livre (K4): a `lim` ou mais de toda posição já escolhida, menos as de eixo de círculo,
/// de que basta 1 mm (`JUNTA_COTA`): o chumbador ao lado do degrau não apaga o degrau.
fn livre_ressalto(out: &[(f64, TipoDePosicao)], x: f64, lim: f64) -> bool {
    out.iter().all(|(p, t)| {
        let folga = if *t == TipoDePosicao::Eixo {
            JUNTA_COTA
        } else {
            lim - EMPATE_COTA
        };
        (x - p).abs() >= folga
    })
}

/// Cai (sentido negativo) e sobe (positivo) de um grupo, com peso de abertura e faixa.
fn faixas_com_sentido(g: &[Cand], negativo: bool) -> Vec<(f64, f64)> {
    g.iter()
        .filter(|c| {
            let sentido_ok = if negativo {
                c.sentido < 0
            } else {
                c.sentido > 0
            };
            sentido_ok && c.peso >= ABERTURA_MIN - EMPATE_COTA
        })
        .filter_map(|c| c.faixa)
        .collect()
}

/// Duas faixas se sobrepõem em mais de 1 mm.
fn sobrepoe(x: (f64, f64), y: (f64, f64)) -> bool {
    let ((x0, x1), (y0, y1)) = (x, y);
    x1.min(y1) - x0.max(y0) > JUNTA_COTA
}

/// Posição de um grupo: a do cume, se há; senão a da candidata de maior peso (a primeira no empate).
fn posicao_do_grupo(gr: &[Cand]) -> f64 {
    let com_cume: Vec<Cand> = gr.iter().copied().filter(|c| c.cume).collect();
    let base: Vec<Cand> = if com_cume.is_empty() {
        gr.to_vec()
    } else {
        com_cume
    };
    let m = base
        .iter()
        .map(|c| c.peso)
        .fold(f64::NEG_INFINITY, f64::max);
    base.iter()
        .find(|c| c.peso >= m - EMPATE_COTA)
        .map_or(0.0, |c| c.pos)
}

/// Um ponto está livre: a pelo menos `folga` de toda posição já escolhida.
fn livre(out: &[(f64, TipoDePosicao)], x: f64, folga: f64) -> bool {
    out.iter().all(|(p, _)| (x - p).abs() >= folga)
}

/// Candidatas do eixo `k` (K1): retas perpendiculares, quinas e cumes.
fn candidatas(v: &VistaDaPeca, k: usize, c: &Caixa) -> Vec<Cand> {
    let mut cand: Vec<Cand> = Vec::new();
    let mut retas: Vec<(P2, P2, f64)> = Vec::new();
    for l in &v.linhas {
        let (a, b, alto) = (l.a, l.b, l.alto);
        if corda_de_circulo(a, b, &c.circ) {
            continue;
        }
        let [ax, ay] = a;
        let [bx, by] = b;
        let len = (bx - ax).hypot(by - ay);
        if len >= c.lim {
            retas.push((a, b, len));
        }
        let (ak, bk) = (comp(a, k), comp(b, k));
        let (ao, bo) = (comp(a, 1 - k), comp(b, 1 - k));
        if (ak - bk).abs() < NO_COTA {
            let (x, y) = (ao.min(bo), ao.max(bo));
            let meio = (ak + bk) / 2.0;
            let tapada = v.cumes.iter().any(|cu| {
                usize::from(cu.eixo) == k
                    && x <= comp(cu.ponto, 1 - k)
                    && comp(cu.ponto, 1 - k) <= y
                    && (comp(cu.ponto, k) - meio).abs() <= 2.0 * v.flecha_m + CUME_REPETIDO_VISTA
            });
            if tapada {
                continue;
            }
            let esq = if k == 0 { -(by - ay) } else { bx - ax };
            let sentido = if esq > 0.0 { alto } else { -alto };
            cand.push(Cand {
                pos: meio,
                peso: (ao - bo).abs(),
                sentido,
                faixa: Some((x, y)),
                cume: false,
            });
        }
    }
    let mut nos = Nos::com_solda(NO_COTA);
    let mut em: BTreeMap<usize, Vec<P2>> = BTreeMap::new();
    for &(a, b, len) in &retas {
        for (p, o) in [(a, b), (b, a)] {
            let no = nos.no(p);
            let [px, py] = p;
            let [ox, oy] = o;
            em.entry(no)
                .or_default()
                .push([(ox - px) / len, (oy - py) / len]);
        }
    }
    for (no, ds) in &em {
        let quina = ds.iter().any(|x| {
            ds.iter().any(|y| {
                let [x0, x1] = *x;
                let [y0, y1] = *y;
                (x0 * y1 - x1 * y0).abs() > QUINA
            })
        });
        if quina && let Some(p) = nos.pontos().get(*no) {
            cand.push(Cand {
                pos: comp(*p, k),
                peso: c.lim,
                sentido: 0,
                faixa: None,
                cume: false,
            });
        }
    }
    for cu in &v.cumes {
        if usize::from(cu.eixo) != k {
            continue;
        }
        let em_circulo = c.circ.iter().any(|ci| {
            let d = (comp(cu.ponto, 0) - comp(ci.centro, 0))
                .hypot(comp(cu.ponto, 1) - comp(ci.centro, 1));
            (d - ci.raio).abs() <= FOLGA_CIRCULO * ci.raio
        });
        if !em_circulo {
            let fx = comp(cu.ponto, 1 - k);
            cand.push(Cand {
                pos: comp(cu.ponto, k),
                peso: c.lim,
                sentido: cu.sentido,
                faixa: Some((fx - ABERTURA_MIN / 2.0, fx + ABERTURA_MIN / 2.0)),
                cume: true,
            });
        }
    }
    cand
}

/// Agrupa as candidatas (já ordenadas): entra no grupo do último se está a menos de JUNTA do
/// primeiro dele.
fn agrupa(cand: Vec<Cand>) -> Vec<Vec<Cand>> {
    let mut grupos: Vec<Vec<Cand>> = Vec::new();
    for x in cand {
        let junta = grupos
            .last()
            .and_then(|g| g.first())
            .is_some_and(|p| x.pos - p.pos < JUNTA_COTA);
        match grupos.last_mut() {
            Some(g) if junta => g.push(x),
            _ => grupos.push(vec![x]),
        }
    }
    grupos
}

/// Par de saliência (K3): a distância entre os grupos está entre 10 cm (LIM_ABS) e o LIM da cota.
fn saliencia_na_faixa(dif: f64, lim: f64) -> bool {
    LIM_ABS - EMPATE_COTA <= dif && dif < lim - EMPATE_COTA
}

/// Índice, em `resto`, do ressalto mais pesado (o primeiro entre os de peso máximo).
fn mais_pesado(resto: &[usize], peso_de: &impl Fn(usize) -> f64) -> Option<usize> {
    let m = resto
        .iter()
        .map(|&i| peso_de(i))
        .fold(f64::NEG_INFINITY, f64::max);
    resto.iter().position(|&i| peso_de(i) >= m - EMPATE_COTA)
}

/// Grupos de candidatas do eixo `k` (K1 e K2) e a posição de cada grupo.
fn grupos_do_eixo(v: &VistaDaPeca, k: usize, c: &Caixa) -> (Vec<Vec<Cand>>, Vec<f64>) {
    let mut cand = candidatas(v, k, c);
    cand.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(Ordering::Equal));
    let grupos = agrupa(cand);
    let pos: Vec<f64> = grupos.iter().map(|g| posicao_do_grupo(g)).collect();
    (grupos, pos)
}

/// Pares de bordas que se defrontam no eixo `k` (K3 `pares`), em metros: `(posição, posição)`.
/// A borda que «cai» (lado alto do lado de -k) é seguida pela primeira, mais adiante, que «sobe»
/// em frente (2 cm ou mais entre as duas); a que «sobe», pela primeira que «cai» (10 cm ou mais).
fn pares(v: &VistaDaPeca, k: usize, c: &Caixa) -> Vec<(f64, f64)> {
    let (grupos, pos) = grupos_do_eixo(v, k, c);
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (i, gr) in grupos.iter().enumerate() {
        for x in gr {
            if x.cume || x.sentido == 0 || x.peso < ABERTURA_MIN - EMPATE_COTA {
                continue;
            }
            let Some(fx) = x.faixa else {
                continue;
            };
            let oposto = x.sentido.saturating_neg();
            let par = grupos.iter().enumerate().skip(i + 1).find(|(_, gj)| {
                gj.iter().any(|z| {
                    z.sentido == oposto
                        && !z.cume
                        && z.peso >= ABERTURA_MIN - EMPATE_COTA
                        && z.faixa.is_some_and(|fz| sobrepoe(fz, fx))
                })
            });
            if let Some((j, _)) = par {
                let limite = if x.sentido < 0 { ABERTURA_MIN } else { LIM_ABS };
                let (pi, pj) = (ix(&pos, i, 0.0), ix(&pos, j, 0.0));
                if pj - pi >= limite - EMPATE_COTA {
                    out.push((pi, pj));
                }
            }
        }
    }
    out
}

/// Posições de uma cadeia no eixo `k` (K0 a K4), ordenadas, com o tipo de cada uma.
pub(crate) fn cadeia_k(v: &VistaDaPeca, k: usize, c: &Caixa) -> Vec<(f64, TipoDePosicao)> {
    let (grupos, pos) = grupos_do_eixo(v, k, c);
    let peso: Vec<f64> = grupos
        .iter()
        .map(|g| g.iter().map(|x| x.peso).sum())
        .collect();
    let pos_de = |i: usize| ix(&pos, i, 0.0);
    let peso_de = |i: usize| ix(&peso, i, 0.0);

    // K3: aberturas, em que a peça cai e depois sobe.
    let mut fixo: BTreeSet<usize> = BTreeSet::new();
    for (i, gi) in grupos.iter().enumerate() {
        let cai = faixas_com_sentido(gi, true);
        if cai.is_empty() {
            continue;
        }
        for (j, gj) in grupos.iter().enumerate().skip(i + 1) {
            let sobe = faixas_com_sentido(gj, false);
            if cai.iter().any(|x| sobe.iter().any(|y| sobrepoe(*x, *y))) {
                fixo.insert(i);
                fixo.insert(j);
            }
        }
    }
    // K3: saliências estreitas, em que a peça sobe e depois cai, com 10 cm até LIM.
    let mut sal: BTreeSet<usize> = BTreeSet::new();
    for (i, gi) in grupos.iter().enumerate() {
        let sobe = faixas_com_sentido(gi, false);
        for (j, gj) in grupos.iter().enumerate().skip(i + 1) {
            let dif = pos_de(j) - pos_de(i);
            if !saliencia_na_faixa(dif, c.lim) {
                continue;
            }
            let cai = faixas_com_sentido(gj, true);
            if sobe.iter().any(|x| cai.iter().any(|y| sobrepoe(*x, *y))) {
                sal.insert(i);
                sal.insert(j);
            }
        }
    }
    // K3: fundos de recuo (ranhura, nicho, rebaixo) e topos de saliência: uma linha perpendicular a
    // k cujas pontas, na outra direção, são as bordas de um par dela. Se o par são os dois extremos
    // do desenho, é topo (`inteiro`); senão é fundo e entra sempre.
    let ko = if k == 0 { 1 } else { 0 };
    let op = pares(v, ko, c);
    let (lo_o, hi_o) = (comp(c.lo, ko), comp(c.hi, ko));
    let mut inteiro: BTreeSet<usize> = BTreeSet::new();
    for (i, gr) in grupos.iter().enumerate() {
        for x in gr {
            if x.cume || x.sentido == 0 {
                continue;
            }
            let Some(fx) = x.faixa else {
                continue;
            };
            for &(px, py) in &op {
                if (fx.0 - px).abs() < JUNTA_COTA && (fx.1 - py).abs() < JUNTA_COTA {
                    if px - lo_o < JUNTA_COTA && hi_o - py < JUNTA_COTA {
                        inteiro.insert(i);
                    } else {
                        fixo.insert(i);
                    }
                }
            }
        }
    }

    let mut out: Vec<(f64, TipoDePosicao)> = vec![
        (comp(c.lo, k), TipoDePosicao::Extremo),
        (comp(c.hi, k), TipoDePosicao::Extremo),
    ];
    for &i in &fixo {
        let p = pos_de(i);
        if livre(&out, p, JUNTA_COTA) {
            out.push((p, TipoDePosicao::Abertura));
        }
    }
    for &i in sal.difference(&fixo) {
        let p = pos_de(i);
        if livre(&out, p, JUNTA_COTA) {
            out.push((p, TipoDePosicao::Saliencia));
        }
    }
    for ci in &c.circ {
        let p = comp(ci.centro, k);
        if livre(&out, p, JUNTA_COTA) {
            out.push((p, TipoDePosicao::Eixo));
        }
    }
    // K3: fundos (o que não é abertura nem saliência), a 10 cm ou mais de toda posição.
    for &i in &inteiro {
        if fixo.contains(&i) || sal.contains(&i) {
            continue;
        }
        let p = pos_de(i);
        if livre(&out, p, LIM_ABS - EMPATE_COTA) {
            out.push((p, TipoDePosicao::Ressalto));
        }
    }
    // K4: ressaltos, do mais pesado para o mais leve, de 10 cm ou mais de peso e a LIM de toda posição.
    let mut resto: Vec<usize> = (0..pos.len())
        .filter(|i| !fixo.contains(i) && !sal.contains(i) && peso_de(*i) >= LIM_ABS - EMPATE_COTA)
        .collect();
    while !resto.is_empty() {
        let Some(idx) = mais_pesado(&resto, &peso_de) else {
            break;
        };
        let i = resto.remove(idx);
        let p = pos_de(i);
        if livre_ressalto(&out, p, c.lim) {
            out.push((p, TipoDePosicao::Ressalto));
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
    out
}

/// Cadeia de cotas no eixo `eixo` do desenho (K0 a K4). `eixo > 1` é tratado como 1.
///
/// Erro `SemLinhas` se a vista não tem nenhum ponto (nem linha, nem visível, nem cume, nem círculo).
pub fn cadeia(v: &VistaDaPeca, eixo: usize) -> Result<Vec<PosicaoDeCota>, ErroFormaCotas> {
    vista_ok(v)?;
    let k = if eixo > 1 { 1 } else { eixo };
    let c = caixa_do_desenho(v).ok_or(ErroFormaCotas::SemLinhas)?;
    Ok(cadeia_k(v, k, &c)
        .into_iter()
        .map(|(posicao_m, tipo)| PosicaoDeCota { posicao_m, tipo })
        .collect())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cand(pos: f64, peso: f64, cume: bool) -> Cand {
        Cand {
            pos,
            peso,
            sentido: 0,
            faixa: None,
            cume,
        }
    }

    #[test]
    fn cume_manda_na_posicao_do_grupo() {
        // o cume (peso 0,3) vence a aresta mais pesada (0,5) do mesmo grupo
        let gr = [cand(0.1, 0.5, false), cand(0.2, 0.3, true)];
        assert!((posicao_do_grupo(&gr) - 0.2).abs() < EMPATE_COTA);
    }

    /// Faixas se sobrepõem só com mais de 1 mm (`JUNTA_COTA`): 0,5 mm de encontro não conta.
    #[test]
    fn sobrepoe_so_com_mais_de_1_mm() {
        assert!(!sobrepoe((0.0, 1.0), (0.9995, 2.0)));
        assert!(sobrepoe((0.0, 1.0), (0.5, 2.0)));
        assert!(!sobrepoe((0.0, 1.0), (1.0, 2.0)));
    }

    #[test]
    fn agrupa_compara_com_o_primeiro_do_grupo_e_nao_com_a_media() {
        // 0 / 0,9 / 0,9 mm entram juntos; 1,5 mm está a 1,5 mm do primeiro, então abre grupo novo
        let cs = vec![
            cand(0.0, 0.1, false),
            cand(0.0009, 0.1, false),
            cand(0.0009, 0.1, false),
            cand(0.0015, 0.1, false),
        ];
        let lens: Vec<usize> = agrupa(cs).iter().map(Vec::len).collect();
        assert_eq!(lens, [3, 1]);
    }

    #[test]
    fn saliencia_so_entre_10_cm_e_o_lim() {
        assert!(!saliencia_na_faixa(0.05, 0.25));
        assert!(saliencia_na_faixa(0.12, 0.25));
        assert!(!saliencia_na_faixa(0.25, 0.25));
    }

    #[test]
    fn ressalto_mais_pesado_vem_antes_mesmo_fora_de_ordem() {
        let pesos = |i: usize| match i {
            0 => 0.2,
            _ => 0.5,
        };
        assert_eq!(mais_pesado(&[0, 1, 2], &pesos), Some(1));
    }

    /// LIM da caixa (K0, D11): 5 % da maior medida, nunca menos de 10 cm nem mais de 50 cm. Caixa de
    /// 30 m dá 0,50 (o teto); de 9 m, 0,45; de 1 m, 0,10 (o piso).
    #[test]
    fn lim_da_caixa_tem_piso_de_10_cm_e_teto_de_50_cm() {
        assert!((lim_da_caixa(30.0) - 0.50).abs() < 1e-12);
        assert!((lim_da_caixa(9.0) - 0.45).abs() < 1e-12);
        assert!((lim_da_caixa(1.0) - 0.10).abs() < 1e-12);
    }
}

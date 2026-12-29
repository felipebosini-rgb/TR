//! K8 (`forma_cotas.py`, `cotar`): a folha inteira. Cada desenho recebe as cadeias dos dois eixos,
//! os parênteses das medidas já cotadas num desenho anterior, as elevações, os diâmetros e as marcas.
//!
//! Armadilhas da tradução: `s` é o sinal da direção do desenho contra o primeiro eixo da peça com
//! produto acima de 1e-6 em módulo; as medidas NOVAS do desenho entram em `ja` só depois de cotar os
//! dois eixos (não casa com ele mesmo); no `achou` vale o primeiro; a total leva parênteses quando
//! há mais de uma parcial.

use civil_base::tol::{DIRECAO_COTA, EMPATE_COTA, ESCALA_MAX_COTA, ESCALA_MIN_COTA, JUNTA_COTA};

use super::cadeia::{cadeia_k, caixa_do_desenho};
use super::diametro::poe_diametros;
use super::lugares::{poe_cadeia, poe_elevacoes};
use super::marcas::{poe_marcas, recorta, retas_de_corte};
use super::textos::{fechar, pares};
use super::{
    DesenhoCotado, DesenhoDaFolha, ErroFormaCotas, P2, PosicaoDeCota, Seg2, comp, eixos_de,
    valor_ok, vista_ok,
};
use crate::forma_vista::Referencial;

/// Medida já cotada num desenho anterior: direção (com o sinal do desenho), pontas em mm e o
/// número, em mm.
#[derive(Debug, Clone, Copy)]
struct Ja {
    dir: [f64; 3],
    x: f64,
    y: f64,
    mm: i64,
}

/// Parênteses da cota (K8): só quando o número é o MESMO de antes, medida já cotada num desenho
/// anterior (`j[i] == Some(un[i])`). Um número que mudou não leva parênteses.
fn parenteses(j: &[Option<i64>], un: &[i64]) -> Vec<bool> {
    j.iter()
        .zip(un.iter())
        .map(|(x, u)| *x == Some(*u))
        .collect()
}

/// Produto escalar.
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Sinal (K8) do eixo `d`: o do primeiro eixo de `eixos` que não é perpendicular a `d`.
fn sinal_do_eixo(d: [f64; 3], eixos: &[[f64; 3]]) -> f64 {
    eixos
        .iter()
        .find(|e| dot(d, **e).abs() > EMPATE_COTA)
        .map_or(1.0, |e| if dot(d, *e) > 0.0 { 1.0 } else { -1.0 })
}

/// Medida já cotada que casa com `[a, b]` na direção `d` (com o sinal `s`): o número dela, se há.
/// No empate vale o primeiro (`achou`, K8).
fn achou(ja: &[Ja], d: [f64; 3], s: f64, a: f64, b: f64) -> Option<i64> {
    let (x0, x1) = (s * a, s * b);
    let (x, y) = (x0.min(x1), x0.max(x1));
    ja.iter()
        .find(|j| {
            (dot(j.dir, d) * s - 1.0).abs() < DIRECAO_COTA
                && (j.x - x).abs() < JUNTA_COTA
                && (j.y - y).abs() < JUNTA_COTA
        })
        .map(|j| j.mm)
}

/// Folha inteira (K8): um desenho cotado por entrada, na ordem da lista. `escala` é a do desenho
/// (50 é 1:50), `z0` o Z da origem de trabalho, `r` o referencial da peça.
///
/// Erros: `EscalaInvalida` se a escala não é finita ou está fora de `ESCALA_MIN_COTA` a
/// `ESCALA_MAX_COTA`; `ValorInvalido` se `z0` não é finito ou passa de `LIMITE_VALOR`, ou se um corte
/// marcado tem `plano` ou `olhar` não finito, ou `plano` com módulo acima de `LIMITE_VALOR`;
/// `SemLinhas` se uma vista não tem nenhuma linha. Lista vazia: `Ok` com lista vazia.
pub fn cotar(
    desenhos: &[DesenhoDaFolha<'_>],
    escala: f64,
    z0: f64,
    r: &Referencial,
) -> Result<Vec<DesenhoCotado>, ErroFormaCotas> {
    if desenhos.is_empty() {
        return Ok(Vec::new());
    }
    if !escala.is_finite() || !(ESCALA_MIN_COTA..=ESCALA_MAX_COTA).contains(&escala) {
        return Err(ErroFormaCotas::EscalaInvalida);
    }
    if !valor_ok(z0) {
        return Err(ErroFormaCotas::ValorInvalido);
    }
    for des in desenhos {
        for c in des.cortes {
            if !(valor_ok(c.plano) && c.olhar.iter().all(|x| x.is_finite())) {
                return Err(ErroFormaCotas::ValorInvalido);
            }
        }
    }
    let eixos = eixos_de(r);
    let f = 1000.0 / escala;
    let mut ja: Vec<Ja> = Vec::new();
    let mut out: Vec<DesenhoCotado> = Vec::with_capacity(desenhos.len());
    for des in desenhos {
        let v = des.vista;
        vista_ok(v)?;
        if v.visiveis.is_empty() && v.ocultas.is_empty() && v.linhas.is_empty() {
            return Err(ErroFormaCotas::SemLinhas);
        }
        let cx = caixa_do_desenho(v).ok_or(ErroFormaCotas::SemLinhas)?;
        let mut pp = DesenhoCotado::default();
        let mut novas: Vec<Ja> = Vec::new();
        let mut pos1: Vec<f64> = Vec::new();
        for k in 0..2 {
            let d = if k == 0 { v.direita } else { v.cima };
            let s: f64 = sinal_do_eixo(d, &eixos);
            let cadeia = cadeia_k(v, k, &cx);
            let pos: Vec<f64> = cadeia.iter().map(|(p, _)| *p).collect();
            if let Some(slot) = pp.posicoes.get_mut(k) {
                *slot = cadeia
                    .iter()
                    .map(|(posicao_m, tipo)| PosicaoDeCota {
                        posicao_m: *posicao_m,
                        tipo: *tipo,
                    })
                    .collect();
            }
            pos1 = pos.clone();
            let j: Vec<Option<i64>> = pares(&pos)
                .into_iter()
                .map(|(a, b)| achou(&ja, d, s, a, b))
                .collect();
            let (primeiro, ultimo) = (
                pos.first().copied().unwrap_or(0.0),
                pos.last().copied().unwrap_or(0.0),
            );
            let jt = achou(&ja, d, s, primeiro, ultimo);
            let (un, tot, _) = fechar(&pos, &j, jt)?;
            let par = parenteses(&j, &un);
            let lo_k = comp(cx.lo, k);
            poe_cadeia(&mut pp, k, &pos, lo_k, f, &un, tot, &par, true);
            let dir = [s * d[0], s * d[1], s * d[2]];
            for ((a, b), u) in pares(&pos).into_iter().zip(un.iter()) {
                novas.push(Ja {
                    dir,
                    x: (s * a).min(s * b),
                    y: (s * a).max(s * b),
                    mm: *u,
                });
            }
            if un.len() > 1 {
                novas.push(Ja {
                    dir,
                    x: (s * primeiro).min(s * ultimo),
                    y: (s * primeiro).max(s * ultimo),
                    mm: tot,
                });
            }
        }
        let w = (cx.hi[0] - cx.lo[0]) * f;
        let h = (cx.hi[1] - cx.lo[1]) * f;
        let lo = cx.lo;
        let m = move |p: P2| [(p[0] - lo[0]) * f, (p[1] - lo[1]) * f];
        if v.cima[2] > 1.0 - DIRECAO_COTA {
            poe_elevacoes(&mut pp, &pos1, comp(lo, 1), f, w, z0);
        }
        let rc = retas_de_corte(v.direita, v.cima, des.cortes, lo, f);
        let mut segs: Vec<Seg2> = Vec::new();
        for s in v.visiveis.iter().chain(v.ocultas.iter()) {
            segs.push([m(s[0]), m(s[1])]);
        }
        let mut lacos: Vec<Vec<P2>> = Vec::new();
        for reg in &v.regioes {
            lacos.push(reg.fora.clone());
            lacos.extend(reg.vazios.iter().cloned());
        }
        for l in &lacos {
            if let Some(&ult) = l.last() {
                let mut ant = ult;
                for &p in l {
                    segs.push([m(ant), m(p)]);
                    ant = p;
                }
            }
        }
        for (_, n, q) in &rc {
            if let Some((a, b, _)) = recorta(*n, *q, [-500.0, -500.0, w + 500.0, h + 500.0]) {
                segs.push([a, b]);
            }
        }
        poe_diametros(&mut pp, &cx.circ, &m, f, &segs);
        poe_marcas(&mut pp, &rc, w, h);
        pp.canto_m = lo;
        pp.tamanho_mm = [w, h];
        out.push(pp);
        ja.extend(novas);
    }
    Ok(out)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn parenteses_so_com_o_mesmo_numero() {
        // a primeira casa com o mesmo número; a segunda mudou (1921 virou 1920); a sem nada não tem
        let j = [None, Some(2333), Some(1921)];
        assert_eq!(parenteses(&j, &[4533, 2333, 1920]), [false, true, false]);
        assert_eq!(parenteses(&j, &[4533, 2333, 1921]), [false, true, true]);
    }

    #[test]
    fn sinal_segue_o_sentido_do_desenho() {
        let eixos = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        assert!(sinal_do_eixo([-1.0, 0.0, 0.0], &eixos) < 0.0);
        assert!(sinal_do_eixo([0.0, 1.0, 0.0], &eixos) > 0.0);
        assert!(sinal_do_eixo([0.0, -1.0, 0.0], &eixos) < 0.0);
    }
}

/// Número já cotado (`achou`): só casa a 1 mm da posição e na mesma direção, e com duas entradas
/// que casam vale a primeira (correção 4b, I10).
#[cfg(test)]
mod testes_achou {
    use super::*;

    fn ja(x: f64, y: f64, mm: i64) -> Ja {
        Ja {
            dir: [1.0, 0.0, 0.0],
            x,
            y,
            mm,
        }
    }

    #[test]
    fn achou_so_casa_a_1_mm() {
        let lista = [ja(0.0, 1.0, 40)];
        assert_eq!(achou(&lista, [1.0, 0.0, 0.0], 1.0, 0.0, 1.0), Some(40));
        assert_eq!(
            achou(&lista, [1.0, 0.0, 0.0], 1.0, 0.0002, 1.0004),
            Some(40)
        );
        assert_eq!(achou(&lista, [1.0, 0.0, 0.0], 1.0, 0.005, 1.0), None);
        assert_eq!(achou(&lista, [1.0, 0.0, 0.0], 1.0, 0.0, 0.99), None);
        assert_eq!(achou(&lista, [0.0, 1.0, 0.0], 1.0, 0.0, 1.0), None);
    }

    #[test]
    fn achou_com_duas_entradas_vale_a_primeira() {
        let lista = [ja(0.0, 1.0, 40), ja(0.0, 1.0, 41)];
        assert_eq!(achou(&lista, [1.0, 0.0, 0.0], 1.0, 0.0, 1.0), Some(40));
    }
}

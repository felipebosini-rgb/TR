//! Linha de escavação E de um lado: a face acabada deslocada para fora pela espessura do
//! revestimento, até a altura revestida, recortada pelo terreno T.
//!
//! Coordenadas do lado (x = distância ao eixo, y = cota). Regras (ver `docs/civil_secao.md`):
//! - cada segmento revestido vira uma reta paralela, deslocada para o lado do material
//!   (à direita de quem percorre a face do eixo para fora); fundo com a espessura do fundo,
//!   taludes e bermas com a espessura dos taludes; retas vizinhas se ligam pela interseção
//!   (canto vivo); paralela que se dobra sobre si é [`ErroCivil::RevestimentoNaoCabe`];
//! - sem talude revestido (altura revestida nula, ou o lado acaba na borda): E é a
//!   paralela do fundo até a borda e sobe na vertical até ela; depois, a face;
//! - corte: sob o fundo (x ≤ borda) o caminho de E nunca é recortado por T (regra (i));
//!   da vertical da borda para fora, onde o caminho passaria acima de T, E segue T. Se a
//!   face alcança a altura revestida em Q, E sobe pela paralela até essa cota, volta a Q
//!   na horizontal e segue a face; se não alcança, a última paralela é prolongada até o
//!   primeiro encontro com T, procurado só da vertical da borda para fora (regra (ii));
//! - aterro (todo o talude revestido): E é a envoltória inferior da faixa do fundo e da
//!   faixa do talude (fechada pela normal no pé); além da borda, onde a faixa passaria
//!   abaixo de T, E segue T, e termina onde passa a seguir T até o pé;
//! - E fora do domínio do terreno é `ForaDoDominio`; prolongamento que não encontra T
//!   dentro da faixa de busca é `TaludeNaoFecha`.

use civil_base::{ErroCivil, ForaDoDominio, Ponto2, tol};

use crate::geometria::{Curva, intersecao_retas};

#[derive(Debug, Clone, Copy)]
struct Reta {
    p: Ponto2,
    d: (f64, f64),
    e: f64,
}

impl Reta {
    /// Ponto da reta deslocada.
    fn origem(&self) -> Ponto2 {
        self.deslocar(self.p)
    }

    fn deslocar(&self, q: Ponto2) -> Ponto2 {
        Ponto2::novo(q.x + self.e * self.d.1, q.y - self.e * self.d.0)
    }
}

fn nao_cabe() -> ErroCivil {
    ErroCivil::RevestimentoNaoCabe
}

fn fora() -> ErroCivil {
    ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie)
}

/// Parâmetros já resolvidos do revestimento.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Espessuras {
    pub(crate) fundo: f64,
    pub(crate) taludes: f64,
    pub(crate) altura: f64,
}

/// Ponto de E com a marca de estar sobre o terreno (escolhido por ser T). Na saída de
/// [`recortar_por_cima`], o ponto em que E deixa T por baixo de uma lombada fica sem a
/// marca: o último ponto livre separa o trecho final sobre T.
#[derive(Debug, Clone, Copy)]
struct Marcado {
    p: Ponto2,
    em_t: bool,
}

/// Mesmo ponto (sem folga): pontos distintos dentro da tolerância de comprimento ficam,
/// porque tirá-los muda a área em até tolerância × comprimento do lado.
pub(crate) fn mesmo_ponto(a: Ponto2, b: Ponto2) -> bool {
    (a.x - b.x).abs() <= 0.0 && (a.y - b.y).abs() <= 0.0
}

fn empurrar(v: &mut Vec<Ponto2>, p: Ponto2) {
    if !v.last().is_some_and(|u| mesmo_ponto(*u, p)) {
        v.push(p);
    }
}

fn empurrar_marcado(v: &mut Vec<Marcado>, m: Marcado) {
    match v.last_mut() {
        Some(u) if mesmo_ponto(u.p, m.p) => u.em_t = u.em_t || m.em_t,
        _ => v.push(m),
    }
}

/// Monta E de um lado. `face` começa na borda do fundo; `aterro` diz se o lado é aterro.
pub(crate) fn linha_de_escavacao(
    face: &[Ponto2],
    esp: Espessuras,
    terreno: &Curva,
    faixa: f64,
    aterro: bool,
) -> Result<Vec<Ponto2>, ErroCivil> {
    let (Some(&borda), Some(&pe)) = (face.first(), face.last()) else {
        return Err(nao_cabe());
    };
    let tem_talude = face
        .windows(2)
        .any(|w| matches!(w, [a, b] if a.distancia(*b) > tol::COMPRIMENTO));
    if !tem_talude || tol::nulo_comprimento(esp.altura) {
        return Ok(so_fundo(face, esp));
    }
    if aterro {
        em_aterro(borda, pe, esp, terreno)
    } else {
        em_corte(face, esp, terreno, faixa)
    }
}

/// Só o fundo revestido: paralela do fundo até a borda, vertical até ela e a face.
fn so_fundo(face: &[Ponto2], esp: Espessuras) -> Vec<Ponto2> {
    let mut e = Vec::with_capacity(face.len() + 1);
    if let Some(&borda) = face.first() {
        empurrar(&mut e, Ponto2::novo(borda.x, borda.y - esp.fundo));
    }
    for &p in face {
        empurrar(&mut e, p);
    }
    e
}

/// Lado em corte (a face sobe da borda até o terreno).
fn em_corte(
    face: &[Ponto2],
    esp: Espessuras,
    terreno: &Curva,
    faixa: f64,
) -> Result<Vec<Ponto2>, ErroCivil> {
    let Some(&borda) = face.first() else {
        return Err(nao_cabe());
    };
    let z_h = borda.y + esp.altura;
    // recorte da face na altura revestida
    let mut revestida: Vec<Ponto2> = vec![borda];
    let mut q: Option<Ponto2> = None;
    let mut resto: Vec<Ponto2> = Vec::new();
    for (i, par) in face.windows(2).enumerate() {
        let [a, b] = par else { continue };
        if b.y >= z_h - tol::COMPRIMENTO {
            let ponto = if b.y <= z_h + tol::COMPRIMENTO {
                *b
            } else {
                let t = (z_h - a.y) / (b.y - a.y);
                Ponto2::novo(a.x + t * (b.x - a.x), z_h)
            };
            revestida.push(ponto);
            q = Some(ponto);
            if !ponto.coincide(*b) {
                resto.push(*b);
            }
            resto.extend(face.iter().skip(i + 2).copied());
            break;
        }
        revestida.push(*b);
    }
    // retas deslocadas: fundo e segmentos revestidos
    let mut retas = vec![Reta {
        p: borda,
        d: (1.0, 0.0),
        e: esp.fundo,
    }];
    for par in revestida.windows(2) {
        let [a, b] = par else { continue };
        let l = a.distancia(*b);
        if l <= tol::COMPRIMENTO {
            continue;
        }
        retas.push(Reta {
            p: *a,
            d: ((b.x - a.x) / l, (b.y - a.y) / l),
            e: esp.taludes,
        });
    }
    if retas.len() < 2 {
        return Ok(so_fundo(face, esp));
    }
    let mut cantos: Vec<Ponto2> = Vec::with_capacity(retas.len() + 2);
    for par in retas.windows(2) {
        let [r, s] = par else { continue };
        let c = match intersecao_retas(r.origem(), r.d, s.origem(), s.d) {
            Some(c) => c,
            None => {
                let mesmo_sentido = r.d.0 * s.d.0 + r.d.1 * s.d.1 > 0.0;
                if !mesmo_sentido || !tol::igual_comprimento(r.e, s.e) {
                    return Err(nao_cabe());
                }
                s.origem()
            }
        };
        cantos.push(c);
    }
    let ultima = retas.last().copied().ok_or_else(nao_cabe)?;
    let primeiro = cantos.first().copied().ok_or_else(nao_cabe)?;
    // canto C1 além da borda (corte raso, talude suave, fundo fino): a paralela do fundo
    // sai da vertical da borda e, além dela, também é recortada por T. Sem folga: assim o
    // caminho sempre tem um ponto em x ≤ borda e o recorte recebe pelo menos dois pontos.
    let fundo_alem = primeiro.x > borda.x;
    let inicio = if fundo_alem {
        Ponto2::novo(borda.x, borda.y - esp.fundo)
    } else {
        primeiro
    };
    let com_fundo = |v: Vec<Ponto2>| {
        if fundo_alem {
            [vec![inicio], v].concat()
        } else {
            v
        }
    };
    let mut e: Vec<Ponto2> = vec![inicio];
    if let Some(q) = q {
        // E sobe pela paralela até z_h (H) e volta a Q pela horizontal
        let h = if ultima.d.1.abs() <= tol::ANGULO {
            ultima.deslocar(q)
        } else {
            intersecao_retas(ultima.origem(), ultima.d, q, (1.0, 0.0)).ok_or_else(nao_cabe)?
        };
        let mut caminho = cantos;
        caminho.push(h);
        conferir_sentido(&caminho, &retas)?;
        caminho.push(q);
        for m in recortar_alem_da_borda(&com_fundo(caminho), borda.x, terreno)? {
            empurrar(&mut e, m.p);
        }
        for p in resto {
            empurrar(&mut e, p);
        }
        return Ok(e);
    }
    // a face não alcança a altura revestida: prolonga a última paralela até T
    conferir_sentido(&cantos, &retas)?;
    let rec = recortar_alem_da_borda(&com_fundo(cantos), borda.x, terreno)?;
    let ultimo_livre = rec.iter().rposition(|m| !m.em_t);
    match ultimo_livre {
        Some(i) if i + 1 == rec.len() => {
            for m in &rec {
                empurrar(&mut e, m.p);
            }
            let mut ini = rec.get(i).map_or(inicio, |m| m.p);
            if ini.x < borda.x && ultima.d.0 > tol::ANGULO {
                // o último canto está sob o fundo: a paralela segue sem recorte até a
                // vertical da borda, e o primeiro encontro é procurado dali para fora
                let s = (borda.x - ini.x) / ultima.d.0;
                ini = Ponto2::novo(borda.x, ini.y + s * ultima.d.1);
                empurrar(&mut e, ini);
            }
            empurrar(&mut e, primeiro_encontro(ini, ultima.d, terreno, faixa)?);
        }
        _ => {
            // a paralela já termina sobre T: E acaba no início desse trecho sobre T
            let fim = ultimo_livre.map_or(0, |i| i + 1);
            for m in rec.iter().take(fim + 1) {
                empurrar(&mut e, m.p);
            }
        }
    }
    Ok(e)
}

/// Lado em aterro (a face desce da borda até o pé, no terreno), com o talude revestido.
fn em_aterro(
    borda: Ponto2,
    pe: Ponto2,
    esp: Espessuras,
    terreno: &Curva,
) -> Result<Vec<Ponto2>, ErroCivil> {
    let l = borda.distancia(pe);
    let r = Reta {
        p: borda,
        d: ((pe.x - borda.x) / l, (pe.y - borda.y) / l),
        e: esp.taludes,
    };
    // faixa do talude: fundo dela = paralela de B' a N e normal de N ao pé
    let (b1, n) = (r.deslocar(borda), r.deslocar(pe));
    let mut banda: Vec<Ponto2> = Vec::with_capacity(3);
    for p in [b1, n, pe] {
        match banda.last() {
            Some(u) if p.x <= u.x => {
                // vertical (talude vertical ou espessura nula): fica o ponto mais baixo
                if p.y < u.y
                    && let Some(u) = banda.last_mut()
                {
                    *u = p;
                }
            }
            _ => banda.push(p),
        }
    }
    let fundo_y = borda.y - esp.fundo;
    let fundo = if borda.x > tol::COMPRIMENTO {
        vec![Ponto2::novo(0.0, fundo_y), Ponto2::novo(borda.x, fundo_y)]
    } else {
        Vec::new()
    };
    // até a borda: envoltória inferior do fundo e da faixa (só afastamento ≥ 0)
    let banda_esq = trecho_em_x(&banda, 0.0, borda.x);
    let mut e: Vec<Ponto2> = Vec::new();
    for (p, _) in combinar(&fundo, &banda_esq, false) {
        empurrar(&mut e, p);
    }
    if e.is_empty() {
        e.push(Ponto2::novo(borda.x, fundo_y));
    }
    // além da borda: máx(faixa, T); termina onde passa a seguir T até o pé
    let banda_dir = trecho_em_x(&banda, borda.x, pe.x);
    let t_dir = terreno.trecho(borda.x, pe.x).ok_or_else(fora)?;
    let mut dir: Vec<Marcado> = Vec::new();
    for (p, de_t) in combinar(&banda_dir, &t_dir, true) {
        let sobre_t = de_t
            || terreno
                .cota(p.x)
                .is_some_and(|z| (p.y - z).abs() <= tol::COMPRIMENTO);
        empurrar_marcado(&mut dir, Marcado { p, em_t: sobre_t });
    }
    let fim = dir.iter().rposition(|m| !m.em_t).map_or(0, |i| i + 1);
    for m in dir.iter().take(fim + 1) {
        empurrar(&mut e, m.p);
    }
    // talude vertical mais baixo que o fundo revestido: fecha na vertical até o terreno
    if dir.is_empty()
        && let Some(&u) = e.last()
    {
        let z = terreno.cota(u.x).ok_or_else(fora)?;
        if z > u.y {
            empurrar(&mut e, Ponto2::novo(u.x, z));
        }
    }
    Ok(e)
}

/// Cada segmento de E deve andar no sentido da face correspondente (senão a paralela se
/// dobrou sobre si).
fn conferir_sentido(e: &[Ponto2], retas: &[Reta]) -> Result<(), ErroCivil> {
    for (k, par) in e.windows(2).enumerate().take(retas.len().saturating_sub(1)) {
        let [a, b] = par else { continue };
        let Some(r) = retas.get(k + 1) else { continue };
        let avanco = (b.x - a.x) * r.d.0 + (b.y - a.y) * r.d.1;
        if avanco < -tol::COMPRIMENTO {
            return Err(nao_cabe());
        }
    }
    Ok(())
}

/// Regra (i): a parte do caminho com x ≤ `xb` (sob a face do fundo) fica inteira, livre;
/// da vertical `xb` para fora, [`recortar_por_cima`]. O caminho anda com x crescente até
/// passar de `xb` (paralelas do fundo e do primeiro talude).
fn recortar_alem_da_borda(
    caminho: &[Ponto2],
    xb: f64,
    terreno: &Curva,
) -> Result<Vec<Marcado>, ErroCivil> {
    let k = caminho
        .iter()
        .position(|p| p.x > xb)
        .unwrap_or(caminho.len());
    let mut saida: Vec<Marcado> = caminho
        .iter()
        .take(k)
        .map(|&p| Marcado { p, em_t: false })
        .collect();
    let (Some(&b), Some(&a)) = (
        caminho.get(k),
        k.checked_sub(1).and_then(|i| caminho.get(i)),
    ) else {
        // tudo sob o fundo, ou nada (caminho que já começa além da borda não ocorre: o
        // início é C1 ≤ borda ou a vertical da borda)
        if k == 0 {
            return recortar_por_cima(caminho, terreno);
        }
        return Ok(saida);
    };
    // ponto na vertical da borda (b.x > xb ≥ a.x, então b.x − a.x > 0)
    let c = if a.x < xb {
        Ponto2::novo(xb, a.y + (xb - a.x) / (b.x - a.x) * (b.y - a.y))
    } else {
        a
    };
    let mut alem = vec![c];
    alem.extend(caminho.iter().skip(k).copied());
    for m in recortar_por_cima(&alem, terreno)? {
        empurrar_marcado(&mut saida, m);
    }
    Ok(saida)
}

/// Caminho com cada trecho acima de T trocado por T (mín(caminho, T) segmento a
/// segmento). Pontos consecutivos sobre T com T abaixo do caminho entre eles viram o
/// trecho de T entre as pontas do trecho (sem ida e volta pelo terreno); onde o caminho
/// passa sob uma lombada de T, entre dois cruzamentos, o trecho acaba e o ponto em que E
/// deixa T sai marcado como livre (`em_t` falso).
fn recortar_por_cima(caminho: &[Ponto2], terreno: &Curva) -> Result<Vec<Marcado>, ErroCivil> {
    let mut out: Vec<Marcado> = Vec::new();
    for par in caminho.windows(2) {
        let [a, b] = par else { continue };
        for m in minimo_com_terreno(*a, *b, terreno)? {
            empurrar_marcado(&mut out, m);
        }
    }
    // compacta os trechos sobre T
    let mut saida: Vec<Marcado> = Vec::with_capacity(out.len());
    let mut i = 0;
    while let Some(m) = out.get(i) {
        if !m.em_t {
            empurrar_marcado(&mut saida, *m);
            i += 1;
            continue;
        }
        // junta o vizinho só se T ficar por baixo do caminho entre os dois (lombada de T
        // entre dois cruzamentos: ali E é o caminho)
        let mut j = i;
        let mut sai = false;
        while let (Some(a), Some(b)) = (out.get(j), out.get(j + 1)) {
            if !b.em_t {
                break;
            }
            if !t_por_baixo(a.p, b.p, terreno)? {
                sai = true;
                break;
            }
            j += 1;
        }
        let fim = out.get(j).map_or(m.p, |n| n.p);
        for p in terreno.trecho(m.p.x, fim.x).ok_or_else(fora)? {
            empurrar_marcado(&mut saida, Marcado { p, em_t: true });
        }
        if sai && let Some(u) = saida.last_mut() {
            // E deixa T aqui: marca como livre, para separar este trecho do próximo
            u.em_t = false;
        }
        i = j + 1;
    }
    Ok(saida)
}

/// Entre dois pontos consecutivos de mín(caminho, T), ambos sobre T, o caminho é reto e
/// T não muda de lado: no ponto médio, T abaixo da corda (com folga) quer dizer que E segue
/// T; acima, que o caminho passa sob uma lombada de T e E é o próprio caminho.
fn t_por_baixo(a: Ponto2, b: Ponto2, terreno: &Curva) -> Result<bool, ErroCivil> {
    let z = terreno.cota(0.5 * (a.x + b.x)).ok_or_else(fora)?;
    Ok(z <= 0.5 * (a.y + b.y) + tol::COMPRIMENTO)
}

/// mín(segmento, T) ao longo do segmento `a`-`b`, com os cruzamentos e os vértices de T
/// onde T fica abaixo do segmento.
fn minimo_com_terreno(a: Ponto2, b: Ponto2, terreno: &Curva) -> Result<Vec<Marcado>, ErroCivil> {
    let marcar = |p: Ponto2, z: f64| Marcado {
        p: Ponto2::novo(p.x, p.y.min(z)),
        em_t: z <= p.y,
    };
    let dx = b.x - a.x;
    if dx.abs() <= 0.0 {
        let z = terreno.cota(a.x).ok_or_else(fora)?;
        return Ok(vec![marcar(a, z), marcar(b, z)]);
    }
    let em = |t: f64| Ponto2::novo(a.x + t * dx, a.y + t * (b.y - a.y));
    let mut ts: Vec<f64> = terreno
        .quebras(a.x, b.x)
        .map(|x| (x - a.x) / dx)
        .filter(|&t| t > 0.0 && t < 1.0)
        .collect();
    ts.sort_by(f64::total_cmp);
    ts.insert(0, 0.0);
    ts.push(1.0);
    let mut saida = Vec::with_capacity(ts.len() + 2);
    let mut anterior: Option<(f64, f64)> = None;
    for &t in &ts {
        let p = em(t);
        let z = terreno.cota(p.x).ok_or_else(fora)?;
        let d = z - p.y;
        if let Some((t0, d0)) = anterior
            && ((d0 < 0.0 && d > 0.0) || (d0 > 0.0 && d < 0.0))
        {
            let tc = t0 + (t - t0) * d0 / (d0 - d);
            saida.push(Marcado {
                p: em(tc),
                em_t: true,
            });
        }
        let interno = t > 0.0 && t < 1.0;
        if !interno || d <= 0.0 {
            saida.push(marcar(p, z));
        }
        anterior = Some((t, d));
    }
    Ok(saida)
}

/// Primeiro encontro com T da semirreta que sai de `ini` (abaixo de T) na direção `d`,
/// até a faixa de busca (ou até a cota máxima do terreno, se vertical).
fn primeiro_encontro(
    ini: Ponto2,
    d: (f64, f64),
    terreno: &Curva,
    faixa: f64,
) -> Result<Ponto2, ErroCivil> {
    let alcance = if d.0 > tol::ANGULO {
        (faixa - ini.x) / d.0
    } else if d.1 > 0.0 {
        terreno.cota_maxima() - ini.y
    } else {
        return Err(ErroCivil::TaludeNaoFecha);
    };
    if alcance.is_nan() || alcance <= 0.0 {
        return Err(ErroCivil::TaludeNaoFecha);
    }
    let fim = Ponto2::novo(ini.x + alcance * d.0, ini.y + alcance * d.1);
    let dx = fim.x - ini.x;
    let em = |t: f64| Ponto2::novo(ini.x + t * dx, ini.y + t * (fim.y - ini.y));
    let mut ts: Vec<f64> = vec![0.0];
    if dx.abs() > 0.0 {
        let mut q: Vec<f64> = terreno
            .quebras(ini.x, fim.x)
            .map(|x| (x - ini.x) / dx)
            .filter(|&t| t > 0.0 && t < 1.0)
            .collect();
        q.sort_by(f64::total_cmp);
        ts.extend(q);
    }
    ts.push(1.0);
    let mut anterior: Option<(f64, f64)> = None;
    for &t in &ts {
        let p = em(t);
        let z = terreno.cota(p.x).ok_or_else(fora)?;
        let dist = z - p.y;
        if dist <= 0.0 {
            let tc = match anterior {
                Some((t0, d0)) if d0 > 0.0 => t0 + (t - t0) * d0 / (d0 - dist),
                _ => t,
            };
            return Ok(em(tc));
        }
        anterior = Some((t, dist));
    }
    Err(ErroCivil::TaludeNaoFecha)
}

/// Polilinha (x estritamente crescente) restrita a `lo ≤ x ≤ hi`, com as pontas
/// interpoladas. Vazia se não houver interseção com largura.
fn trecho_em_x(poli: &[Ponto2], lo: f64, hi: f64) -> Vec<Ponto2> {
    let (Some(p0), Some(p1)) = (poli.first(), poli.last()) else {
        return Vec::new();
    };
    let (lo, hi) = (lo.max(p0.x), hi.min(p1.x));
    if hi <= lo {
        return Vec::new();
    }
    let (Some(a), Some(b)) = (valor(poli, lo), valor(poli, hi)) else {
        return Vec::new();
    };
    let mut v = vec![Ponto2::novo(lo, a)];
    v.extend(poli.iter().filter(|p| p.x > lo && p.x < hi).copied());
    v.push(Ponto2::novo(hi, b));
    v
}

/// Valor da polilinha em x (dentro do domínio).
fn valor(poli: &[Ponto2], x: f64) -> Option<f64> {
    let i = poli.partition_point(|p| p.x < x);
    match (poli.get(i.wrapping_sub(1)), poli.get(i)) {
        (Some(a), Some(b)) => Some(a.y + (x - a.x) / (b.x - a.x) * (b.y - a.y)),
        (None, Some(b)) if x >= b.x => Some(b.y),
        (Some(a), None) if x <= a.x => Some(a.y),
        _ => None,
    }
}

/// Valores da polilinha nas pontas `x0` e `x1` de uma faixa sem vértice interno, pelo
/// segmento que contém a faixa. `None` se a faixa estiver fora do domínio.
fn nas_pontas(poli: &[Ponto2], x0: f64, x1: f64) -> Option<(f64, f64)> {
    let (p0, p1) = (poli.first()?, poli.last()?);
    let xm = 0.5 * (x0 + x1);
    if xm < p0.x || xm > p1.x {
        return None;
    }
    let i = poli.partition_point(|p| p.x <= xm);
    let (a, b) = (poli.get(i.checked_sub(1)?)?, poli.get(i)?);
    let f = |x: f64| a.y + (x - a.x) / (b.x - a.x) * (b.y - a.y);
    Some((f(x0), f(x1)))
}

/// Envoltória inferior (`maior = false`) ou superior de duas polilinhas com x
/// estritamente crescente. Onde só uma existe, vale ela; onde o valor salta, há um
/// trecho vertical. Cada ponto diz se veio de `b` (no cruzamento: sim).
fn combinar(a: &[Ponto2], b: &[Ponto2], maior: bool) -> Vec<(Ponto2, bool)> {
    let mut xs: Vec<f64> = a.iter().chain(b).map(|p| p.x).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|p, q| (*p - *q).abs() <= 0.0);
    let mut saida: Vec<(Ponto2, bool)> = Vec::new();
    let mut empurra = |p: Ponto2, de_b: bool| match saida.last_mut() {
        Some((u, f)) if mesmo_ponto(*u, p) => *f = *f || de_b,
        _ => saida.push((p, de_b)),
    };
    let escolhe_b = |da: f64, db: f64| if maior { db > da } else { db < da };
    for w in xs.windows(2) {
        let [x0, x1] = *w else { continue };
        match (nas_pontas(a, x0, x1), nas_pontas(b, x0, x1)) {
            (None, None) => {}
            (Some((v0, v1)), None) => {
                empurra(Ponto2::novo(x0, v0), false);
                empurra(Ponto2::novo(x1, v1), false);
            }
            (None, Some((v0, v1))) => {
                empurra(Ponto2::novo(x0, v0), true);
                empurra(Ponto2::novo(x1, v1), true);
            }
            (Some((a0, a1)), Some((b0, b1))) => {
                let (d0, d1) = (a0 - b0, a1 - b1);
                if (d0 < 0.0 && d1 > 0.0) || (d0 > 0.0 && d1 < 0.0) {
                    let s = d0 / (d0 - d1);
                    let xc = x0 + s * (x1 - x0);
                    let yc = a0 + s * (a1 - a0);
                    let ini_b = escolhe_b(a0, b0);
                    empurra(Ponto2::novo(x0, if ini_b { b0 } else { a0 }), ini_b);
                    empurra(Ponto2::novo(xc, yc), true);
                    let fim_b = escolhe_b(a1, b1);
                    empurra(Ponto2::novo(x1, if fim_b { b1 } else { a1 }), fim_b);
                } else {
                    let usa_b = escolhe_b(a0 + a1, b0 + b1);
                    let (v0, v1) = if usa_b { (b0, b1) } else { (a0, a1) };
                    empurra(Ponto2::novo(x0, v0), usa_b);
                    empurra(Ponto2::novo(x1, v1), usa_b);
                }
            }
        }
    }
    saida
}

/// Envoltória inferior de E no sentido do lado: onde E volta para dentro (topo do
/// revestimento), vale o ponto mais baixo em cada distância ao eixo. É a linha usada na
/// superfície de escavação (TIN), que não representa reentrância. Se E termina dentro da
/// reentrância, a linha sobe na vertical, no ponto mais externo, até o terreno nessa
/// distância (a superfície acaba no terreno, nunca abaixo dele); fora do domínio do
/// terreno, até a cota final de E.
pub(crate) fn envoltoria_inferior(e: &[Ponto2], terreno: &Curva) -> Vec<Ponto2> {
    let mut saida: Vec<Ponto2> = Vec::with_capacity(e.len());
    let mut x_max = f64::NEG_INFINITY;
    let mut fora = false;
    let mut anterior: Option<Ponto2> = None;
    for &p in e {
        if p.x >= x_max - tol::COMPRIMENTO {
            if fora && let Some(a) = anterior {
                // volta além do ponto mais externo: degrau vertical em x_max
                let dx = p.x - a.x;
                let z = if dx.abs() > 0.0 {
                    a.y + (x_max - a.x) / dx * (p.y - a.y)
                } else {
                    p.y
                };
                saida.push(Ponto2::novo(x_max, z));
            }
            fora = false;
            saida.push(p);
            x_max = x_max.max(p.x);
        } else {
            fora = true;
        }
        anterior = Some(p);
    }
    if fora && let (Some(a), Some(u)) = (anterior, saida.last().copied()) {
        // terminou dentro da reentrância: sobe na vertical até o terreno
        let z = terreno.cota(u.x).unwrap_or(a.y);
        if z > u.y {
            saida.push(Ponto2::novo(u.x, z));
        }
    }
    saida
}

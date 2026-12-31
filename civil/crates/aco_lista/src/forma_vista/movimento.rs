//! Movimento da peça desde a gravação da marca (Parte 2C2, D13): os cortes e a frente ficam gravados em relação à peça.
//! Se a peça foi movida ou girada em torno do Z, eles vão junto; se só mudou de forma, no mesmo lugar, ficam onde estão.
//!
//! A marca (`PecaForma::marca`) está em coordenadas do desenho: o centro de massa, a frente (normal X, Y e área da maior
//! face plana vertical) e até 32 quinas (vértices em que se encontram três faces ou mais), escolhidas espalhadas pela peça.
//! `PecaForma::movimento_desde` compara essa marca com a peça atual. Cada hipótese (a peça parada, e cada candidata) tem
//! quantos pontos da marca caem a até `QUINA_IGUAL` de uma quina atual, e um erro em metros: o maior entre o centro de
//! massa, os pontos que bateram e a inércia (`Hipotese`). As quinas sozinhas não bastam: bloco quadrado com furo redondo
//! fora do centro, girado 90°, tem as mesmas quinas; o centro e a inércia dizem que girou.
//! 1. candidatas: cada face plana vertical atual com área até `AREA_FACE_MOVIMENTO` da gravada dá um giro em Z que leva
//!    a normal gravada à dela (mais o giro nulo), com translação pelo centro de massa. Vence a de mais pontos; empate,
//!    a de menor erro (`EMPATE_MOVIMENTO`); empate, o menor giro;
//! 2. a parada vence a melhor candidata se bate mais pontos, ou os mesmos sem erro maior;
//! 3. parada com todos os pontos e erro até `QUINA_IGUAL` → `NoLugar`;
//! 4. candidata vencedora com `PARTE_MOVIDA` ou mais dos pontos (e `PONTOS_MINIMOS_MOVIDA`) → `Movida`;
//! 5. parada que bate em `PARTE_NO_LUGAR` ou mais, com o centro antigo dentro da caixa atual → `MudouNoLugar`: os cortes
//!    ficam, e quem chama avisa;
//! 6. senão, sem giro, translação pelo centro de massa → `Incerta`. Sem pontos na marca: o centro e a inércia decidem
//!    entre `NoLugar`, `MudouNoLugar` e `Incerta`.
//!
//! A conta é em coordenada local (menos a origem de trabalho da peça atual, nos dois lados), e a marca e o `Movimento`
//! ficam em coordenada do desenho. A busca de quina que cai perto de um ponto é por grade de células de `QUINA_IGUAL`,
//! não quadrática em peça grande.

use std::collections::{HashMap, HashSet};

use civil_base::tol;

use super::referencial::{centro_de_massa, faces_verticais};
use super::superficie::{V3, cruz, norma, produto, soma, sub, unitaria};
use super::{PecaForma, Referencial};

/// Quinas no máximo na marca.
const QUINAS_NA_MARCA: usize = 32;
/// Pontos mínimos da marca para a regra de `PARTE_MOVIDA` valer (com menos, o movimento não é `Movida`).
const PONTOS_MINIMOS_MOVIDA: usize = 4;

/// Marca de uma peça, em coordenadas do desenho (o que o registro grava).
#[derive(Debug, Clone, PartialEq)]
pub struct MarcaDaPeca {
    /// Centro de massa do sólido, no sistema do desenho.
    pub centro: [f64; 3],
    /// Inércia: média de `x·x, y·y, z·z, x·y, x·z, y·z` no volume, com `x, y, z` a partir do centro, em m².
    pub inercia: [f64; 6],
    /// Normal (X, Y) e área da frente (maior face plana vertical), se a peça tem uma.
    pub frente: Option<([f64; 2], f64)>,
    /// Até 32 quinas escolhidas, no sistema do desenho; vazio se a peça não tem quina.
    pub pontos: Vec<[f64; 3]>,
}

/// Como o movimento foi classificado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Certeza {
    /// A peça é a mesma e ficou no lugar: os cortes não se mexem.
    NoLugar,
    /// A peça mudou de forma no lugar: os cortes não se mexem, e quem chama avisa para conferir.
    MudouNoLugar,
    /// A peça foi movida ou girada e a marca bate: os cortes vão junto.
    Movida,
    /// Não dá para dizer com segurança: só a translação pelo centro de massa.
    Incerta,
}

/// Movimento de uma peça: giro `cos`/`sen` em torno do Z e a translação entre os centros (no sistema do desenho).
/// `ponto` leva `centro_antes` a `centro_depois` pelo giro. `NoLugar` é a identidade exata.
#[derive(Debug, Clone, PartialEq)]
pub struct Movimento {
    /// Cosseno do giro em torno do Z.
    pub cos: f64,
    /// Seno do giro em torno do Z.
    pub sen: f64,
    /// Centro de massa de antes, no sistema do desenho.
    pub centro_antes: [f64; 3],
    /// Centro de massa de agora, no sistema do desenho.
    pub centro_depois: [f64; 3],
    /// Como o movimento foi classificado.
    pub certeza: Certeza,
}

impl Movimento {
    /// `true` se os cortes não se mexem (identidade exata).
    fn parado(&self) -> bool {
        matches!(self.certeza, Certeza::NoLugar | Certeza::MudouNoLugar)
    }

    /// Leva um ponto (no sistema do desenho) pelo movimento. `NoLugar` devolve o próprio ponto.
    pub fn ponto(&self, p: [f64; 3]) -> [f64; 3] {
        if self.parado() {
            return p;
        }
        soma(
            self.centro_depois,
            gira(sub(p, self.centro_antes), self.cos, self.sen),
        )
    }

    /// Leva uma direção pelo giro (sem translação). `NoLugar` devolve a própria direção.
    pub fn direcao(&self, d: [f64; 3]) -> [f64; 3] {
        if self.parado() {
            return d;
        }
        gira(d, self.cos, self.sen)
    }

    /// Plano `olhar · x = plano` levado pelo movimento, para `olhar` de qualquer módulo: `plano` menos o centro de antes
    /// mais o de agora, cada um medido na sua direção. Parada: o próprio plano.
    pub fn plano(&self, olhar: [f64; 3], plano: f64) -> f64 {
        if self.parado() {
            return plano;
        }
        plano - produto(olhar, self.centro_antes) + produto(self.direcao(olhar), self.centro_depois)
    }
}

/// Giro `(cos, sen)` em torno do Z de um vetor.
fn gira(v: [f64; 3], c: f64, s: f64) -> [f64; 3] {
    let [x, y, z] = v;
    [c * x - s * y, s * x + c * y, z]
}

/// Ordem de (x, y, z) para o desempate de quina.
fn cmp_xyz(a: V3, b: V3) -> std::cmp::Ordering {
    a[0].partial_cmp(&b[0])
        .unwrap_or(std::cmp::Ordering::Equal)
        .then(a[1].partial_cmp(&b[1]).unwrap_or(std::cmp::Ordering::Equal))
        .then(a[2].partial_cmp(&b[2]).unwrap_or(std::cmp::Ordering::Equal))
}

/// Grade de células de `QUINA_IGUAL` com as quinas atuais: pergunta se um ponto cai a até `QUINA_IGUAL` de alguma.
struct Grade {
    celulas: HashMap<(i64, i64, i64), Vec<V3>>,
}

impl Grade {
    /// Chave da célula de `p`.
    fn chave(p: V3) -> (i64, i64, i64) {
        let celula = |x: f64| (x / tol::QUINA_IGUAL).floor() as i64;
        (celula(p[0]), celula(p[1]), celula(p[2]))
    }

    /// Grade com `quinas`.
    fn de(quinas: &[V3]) -> Grade {
        let mut celulas: HashMap<(i64, i64, i64), Vec<V3>> = HashMap::new();
        for q in quinas {
            celulas.entry(Self::chave(*q)).or_default().push(*q);
        }
        Grade { celulas }
    }

    /// Distância de `p` à quina mais perto, se está a até `QUINA_IGUAL` (olha as 27 células em volta).
    fn distancia(&self, p: V3) -> Option<f64> {
        let (x, y, z) = Self::chave(p);
        let mut menor = f64::INFINITY;
        for dx in -1..=1_i64 {
            for dy in -1..=1_i64 {
                for dz in -1..=1_i64 {
                    let c = (
                        x.saturating_add(dx),
                        y.saturating_add(dy),
                        z.saturating_add(dz),
                    );
                    if let Some(lista) = self.celulas.get(&c) {
                        for q in lista {
                            menor = menor.min(norma(sub(p, *q)));
                        }
                    }
                }
            }
        }
        (menor <= tol::QUINA_IGUAL).then_some(menor)
    }
}

/// Quinas da peça, em coordenada local: vértices em que se encontram três normais diferentes ou mais (acima de
/// `ARESTA_LISA_GRAUS`). Conta a normal, não o número da face: o CAD parte ou junta pedaços do mesmo cilindro quando a
/// peça gira, e a emenda deles não é quina.
fn quinas_da_peca(pc: &PecaForma) -> Vec<V3> {
    let limite = 2.0 * (tol::ARESTA_LISA_GRAUS.to_radians() / 2.0).sin();
    let mut normais: Vec<Vec<V3>> = vec![Vec::new(); pc.vertices.len()];
    for (tr, ns) in pc.triangulos.iter().zip(pc.normais.iter()) {
        for (v, n) in tr.iter().zip(ns.iter()) {
            if let Some(lista) = normais.get_mut(*v)
                && lista.len() < 3
                && lista.iter().all(|m| norma(sub(*m, *n)) > limite)
            {
                lista.push(*n);
            }
        }
    }
    pc.vertices
        .iter()
        .zip(normais)
        .filter_map(|(p, ns)| (ns.len() >= 3).then_some(*p))
        .collect()
}

/// Inércia da peça em torno do centro de massa `cg` (coordenada local), dividida pelo volume: ver `MarcaDaPeca`.
fn inercia_da_peca(pc: &PecaForma, cg: V3) -> [f64; 6] {
    let ponto = |i: usize| sub(pc.vertices.get(i).copied().unwrap_or(cg), cg);
    let mut v6_total = 0.0_f64;
    let mut soma6 = [0.0_f64; 6];
    for tr in &pc.triangulos {
        let [a, b, c] = tr.map(ponto);
        let v6 = produto(a, cruz(b, c));
        v6_total += v6;
        for p in [a, b, c, soma(soma(a, b), c)] {
            for (acc, x) in soma6.iter_mut().zip(quadrados(p)) {
                *acc += v6 * x;
            }
        }
    }
    soma6.map(|x| x / (20.0 * v6_total))
}

/// Produtos `x·x, y·y, z·z, x·y, x·z, y·z`.
fn quadrados([x, y, z]: V3) -> [f64; 6] {
    [x * x, y * y, z * z, x * y, x * z, y * z]
}

/// Inércia depois de um giro `(c, s)` em torno do Z.
fn gira_inercia([xx, yy, zz, xy, xz, yz]: [f64; 6], c: f64, s: f64) -> [f64; 6] {
    [
        c * c * xx - 2.0 * c * s * xy + s * s * yy,
        s * s * xx + 2.0 * c * s * xy + c * c * yy,
        zz,
        c * s * (xx - yy) + (c * c - s * s) * xy,
        c * xz - s * yz,
        s * xz + c * yz,
    ]
}

/// Diferença entre duas inércias, em metros: a maior diferença de termo sobre o raio de giração.
fn erro_da_inercia(a: [f64; 6], b: [f64; 6]) -> f64 {
    let [xx, yy, zz, ..] = b;
    let raio = (xx + yy + zz).abs().sqrt().max(tol::QUINA_IGUAL);
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max)
        / raio
}

/// Até `QUINAS_NA_MARCA` quinas, da mais longe do centro e depois da mais longe das já escolhidas (distância mínima às
/// escolhidas). Empate a `QUINA_IGUAL`: a de menor (x, y, z).
fn escolhidas(quinas: &[V3], centro: V3) -> Vec<V3> {
    let mut saida: Vec<V3> = Vec::new();
    let mut usada = vec![false; quinas.len()];
    // Distância de cada quina à escolhida mais perto; antes da 1ª escolha, a distância ao centro.
    let mut perto: Vec<f64> = quinas.iter().map(|q| norma(sub(*q, centro))).collect();
    while saida.len() < QUINAS_NA_MARCA {
        let mut maior = f64::NEG_INFINITY;
        for (d, u) in perto.iter().zip(usada.iter()) {
            if !*u && *d > maior {
                maior = *d;
            }
        }
        if !maior.is_finite() {
            break;
        }
        let Some((i, _)) = quinas
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                !usada.get(*i).copied().unwrap_or(true)
                    && perto.get(*i).copied().unwrap_or(f64::NEG_INFINITY)
                        >= maior - tol::QUINA_IGUAL
            })
            .min_by(|(_, a), (_, b)| cmp_xyz(**a, **b))
        else {
            break;
        };
        let Some(q) = quinas.get(i).copied() else {
            break;
        };
        if let Some(u) = usada.get_mut(i) {
            *u = true;
        }
        // Depois da 1ª escolha, a distância de cada quina é só às escolhidas (não ao centro): é a mais distante delas.
        let primeira = saida.is_empty();
        saida.push(q);
        for (d, p) in perto.iter_mut().zip(quinas.iter()) {
            let ate_q = norma(sub(*p, q));
            *d = if primeira { ate_q } else { d.min(ate_q) };
        }
    }
    saida
}

/// A peça atual e a marca, em coordenada local, para medir cada hipótese.
struct Comparacao<'a> {
    pontos: &'a [V3],
    inercia_antes: [f64; 6],
    inercia: [f64; 6],
    centro_antes: V3,
    centro: V3,
    grade: Grade,
}

/// Uma hipótese de movimento: quantos pontos da marca caem numa quina atual e o erro, em metros.
#[derive(Debug, Clone, Copy)]
struct Hipotese {
    cos: f64,
    sen: f64,
    batem: usize,
    erro: f64,
}

impl Comparacao<'_> {
    /// Mede o giro `(cos, sen)` em volta do centro de antes, que vai a `destino`.
    fn medir(&self, cos: f64, sen: f64, destino: V3) -> Hipotese {
        let mut batem = 0;
        let mut erro = norma(sub(destino, self.centro)).max(erro_da_inercia(
            gira_inercia(self.inercia_antes, cos, sen),
            self.inercia,
        ));
        for p in self.pontos {
            let levado = soma(destino, gira(sub(*p, self.centro_antes), cos, sen));
            if let Some(d) = self.grade.distancia(levado) {
                batem += 1;
                erro = erro.max(d);
            }
        }
        Hipotese {
            cos,
            sen,
            batem,
            erro,
        }
    }

    /// `true` se o giro com translação pelo centro mexe algum ponto (ou o centro) mais de `QUINA_IGUAL`.
    fn mexe(&self, cos: f64, sen: f64) -> bool {
        norma(sub(self.centro, self.centro_antes)) >= tol::QUINA_IGUAL
            || self.pontos.iter().any(|p| {
                let r = sub(*p, self.centro_antes);
                norma(sub(gira(r, cos, sen), r)) >= tol::QUINA_IGUAL
            })
    }
}

impl Hipotese {
    /// Mais pontos; com os mesmos, erro menor por mais de `EMPATE_MOVIMENTO`.
    fn ganha_de(&self, outra: &Hipotese) -> bool {
        self.batem > outra.batem
            || (self.batem == outra.batem && self.erro < outra.erro - tol::EMPATE_MOVIMENTO)
    }
}

/// `true` se `p` está na caixa dos vértices da peça, com folga de `QUINA_IGUAL`.
fn na_caixa(pc: &PecaForma, p: V3) -> bool {
    (0..3).all(|k| {
        let eixo = |v: &V3| v.get(k).copied().unwrap_or(0.0);
        let (menor, maior) = pc
            .vertices
            .iter()
            .map(eixo)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
                (a.min(x), b.max(x))
            });
        let x = eixo(&p);
        x >= menor - tol::QUINA_IGUAL && x <= maior + tol::QUINA_IGUAL
    })
}

impl PecaForma {
    /// Marca da peça, em coordenadas do desenho: centro de massa, inércia, frente e quinas escolhidas (`MarcaDaPeca`).
    pub fn marca(&self) -> MarcaDaPeca {
        let s = self.origem();
        let cg = centro_de_massa(self);
        let frente = self
            .referencial()
            .frente
            .map(|f| ([f.normal[0], f.normal[1]], f.area_m2));
        let pontos = escolhidas(&quinas_da_peca(self), cg)
            .into_iter()
            .map(|p| soma(p, s))
            .collect();
        MarcaDaPeca {
            centro: soma(cg, s),
            inercia: inercia_da_peca(self, cg),
            frente,
            pontos,
        }
    }

    /// Movimento da peça desde a marca `antes` (regras no topo do módulo).
    pub fn movimento_desde(&self, antes: &MarcaDaPeca) -> Movimento {
        let s = self.origem();
        let centro = centro_de_massa(self);
        let pontos: Vec<V3> = antes.pontos.iter().map(|p| sub(*p, s)).collect();
        let comparacao = Comparacao {
            pontos: &pontos,
            inercia_antes: antes.inercia,
            inercia: inercia_da_peca(self, centro),
            centro_antes: sub(antes.centro, s),
            centro,
            grade: Grade::de(&quinas_da_peca(self)),
        };
        let saida = |cos: f64, sen: f64, certeza: Certeza| Movimento {
            cos,
            sen,
            centro_antes: antes.centro,
            centro_depois: soma(centro, s),
            certeza,
        };
        let total = pontos.len();
        let parada = comparacao.medir(1.0, 0.0, comparacao.centro_antes);
        let melhor = self.melhor_candidata(antes, &comparacao);
        let ganhou = melhor.filter(|m| m.ganha_de(&parada) && comparacao.mexe(m.cos, m.sen));
        if ganhou.is_none() && parada.batem == total && parada.erro <= tol::QUINA_IGUAL {
            return saida(1.0, 0.0, Certeza::NoLugar);
        }
        if let Some(m) = ganhou
            && total >= PONTOS_MINIMOS_MOVIDA
            && (m.batem as f64) >= tol::PARTE_MOVIDA * (total as f64)
        {
            return saida(m.cos, m.sen, Certeza::Movida);
        }
        let no_lugar = if total == 0 {
            norma(sub(centro, comparacao.centro_antes)) < tol::QUINA_IGUAL
        } else {
            (parada.batem as f64) >= tol::PARTE_NO_LUGAR * (total as f64)
                && na_caixa(self, comparacao.centro_antes)
        };
        if no_lugar {
            return saida(1.0, 0.0, Certeza::MudouNoLugar);
        }
        saida(1.0, 0.0, Certeza::Incerta)
    }

    /// A melhor candidata a movimento: o giro nulo e o que leva a frente gravada a cada face vertical de área parecida,
    /// com translação pelo centro. Giro repetido é medido uma vez.
    fn melhor_candidata(&self, antes: &MarcaDaPeca, com: &Comparacao) -> Option<Hipotese> {
        let mut giros: Vec<(f64, f64)> = vec![(1.0, 0.0)];
        if let Some((n_antes, area_antes)) = antes.frente {
            let g = unitaria([n_antes[0], n_antes[1], 0.0]);
            for face in faces_verticais(self) {
                if (face.area - area_antes).abs() > tol::AREA_FACE_MOVIMENTO * area_antes {
                    continue;
                }
                let k = unitaria([face.n[0], face.n[1], 0.0]);
                giros.push((g[0] * k[0] + g[1] * k[1], g[0] * k[1] - g[1] * k[0]));
            }
        }
        // Peça com milhares de faces iguais: cada giro (a 1e-9) é medido uma vez.
        let mut vistos: HashSet<(i64, i64)> = HashSet::new();
        giros.retain(|(c, s)| vistos.insert(((c * 1e9).round() as i64, (s * 1e9).round() as i64)));
        // O menor giro primeiro: no empate, fica.
        giros.sort_by(|a, b| a.1.atan2(a.0).abs().total_cmp(&b.1.atan2(b.0).abs()));
        let mut melhor: Option<Hipotese> = None;
        for (cos, sen) in giros {
            let h = com.medir(cos, sen, com.centro);
            if melhor.as_ref().is_none_or(|m| h.ganha_de(m)) {
                melhor = Some(h);
            }
        }
        melhor
    }
}

impl Referencial {
    /// Referencial de uma vista com a frontal olhando para `olhar_da_frontal` (X, Y, normalizado aqui): `e1` é esse
    /// olhar, `e2` é Z e `e0 = e1 × e2`, com o mesmo sentido de `PecaForma::referencial`. Sem face de frente.
    ///
    /// # Errors
    /// `OlharInvalido` se o vetor é nulo ou não finito.
    pub fn com_frente(olhar_da_frontal: [f64; 2]) -> Result<Referencial, super::ErroFormaVista> {
        let [x, y] = olhar_da_frontal;
        let m = x.hypot(y);
        if !(m.is_finite() && m > tol::NULO_VISTA) {
            return Err(super::ErroFormaVista::OlharInvalido);
        }
        let e1 = [x / m, y / m, 0.0];
        let e2 = [0.0, 0.0, 1.0];
        Ok(Referencial {
            e0: cruz(e1, e2),
            e1,
            e2,
            frente: None,
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn gira_leva_o_eixo_x_ao_y_no_quarto_de_volta() {
        assert_eq!(gira([1.0, 0.0, 2.0], 0.0, 1.0), [0.0, 1.0, 2.0]);
    }

    #[test]
    fn escolhidas_sem_quinas_e_vazio() {
        assert!(escolhidas(&[], [0.0; 3]).is_empty());
    }

    #[test]
    fn grade_acha_ponto_a_um_milimetro_e_nao_a_dois() {
        let g = Grade::de(&[[0.0, 0.0, 0.0]]);
        assert!(g.distancia([0.0009, 0.0, 0.0]).is_some());
        assert!(g.distancia([0.002, 0.0, 0.0]).is_none());
    }

    #[test]
    fn grade_nao_acha_a_um_milimetro_e_meio_e_acha_a_meio() {
        let g = Grade::de(&[[0.0, 0.0, 0.0]]);
        assert!(g.distancia([0.0005, 0.0, 0.0]).is_some());
        assert!(g.distancia([0.0015, 0.0, 0.0]).is_none());
    }

    #[test]
    fn chave_da_grade_e_a_celula_de_um_milimetro() {
        assert_eq!(Grade::chave([0.0015, 0.0, -0.0005]), (1, 0, -1));
        assert_eq!(Grade::chave([-0.0015, 0.0025, 0.0]), (-2, 2, 0));
        assert_eq!(Grade::chave([0.0, 0.0, 0.0]), (0, 0, 0));
    }

    #[test]
    fn escolhidas_comeca_pela_mais_longe_do_centro_e_segue_a_mais_longe_das_escolhidas() {
        // Quadrado de 10 m com o centro no meio. Conta à mão: (0,0,0) empata com os outros três de canto e vence
        // pelo (x, y, z); depois (10,10,0), que é a mais longe de (0,0,0); depois (0,10,0) pelo mesmo critério; por
        // fim (10,0,0) e o centro.
        let quinas = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [0.0, 10.0, 0.0],
            [10.0, 10.0, 0.0],
            [5.0, 5.0, 0.0],
        ];
        let esperado = [
            [0.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
            [10.0, 0.0, 0.0],
            [5.0, 5.0, 0.0],
        ];
        let ordem = escolhidas(&quinas, [5.0, 5.0, 0.0]);
        assert_eq!(ordem.len(), esperado.len());
        for (a, b) in ordem.iter().zip(esperado.iter()) {
            assert!(norma(sub(*a, *b)) <= 1e-12, "{a:?} != {b:?}");
        }
    }

    #[test]
    fn escolhidas_para_em_trinta_e_duas_quinas() {
        let quinas: Vec<V3> = (0..40).map(|i| [f64::from(i), 0.0, 0.0]).collect();
        assert_eq!(escolhidas(&quinas, [19.5, 0.0, 0.0]).len(), 32);
    }

    #[test]
    fn gira_inercia_e_a_inercia_do_ponto_girado() {
        assert_eq!(
            quadrados([2.0, 3.0, 5.0]),
            [4.0, 9.0, 25.0, 6.0, 10.0, 15.0]
        );
        // 0,6 e 0,8: giro de 53,13°. Um ponto fora de todos os eixos usa os seis termos.
        let p = [2.0, -3.0, 5.0];
        let girada = gira_inercia(quadrados(p), 0.6, 0.8);
        for (a, b) in girada.iter().zip(quadrados(gira(p, 0.6, 0.8))) {
            assert!((a - b).abs() <= 1e-12, "{a} != {b}");
        }
    }

    #[test]
    fn erro_da_inercia_e_a_maior_diferenca_sobre_o_raio_de_giracao() {
        // Raio de giração √(1 + 1 + 2) = 2; maior diferença 3: 1,5 m.
        let b = [1.0, 1.0, 2.0, 0.0, 0.0, 0.0];
        let a = [2.0, 1.0, 2.0, 0.0, -3.0, 0.0];
        assert!((erro_da_inercia(a, b) - 1.5).abs() <= 1e-12);
    }
}

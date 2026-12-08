//! Propriedade com semente fixa: as áreas da crate (recorte por faixas + laço) conferem com
//! dois caminhos de código independentes, escritos aqui:
//! - laço direto sobre E e o terreno (dá corte − aterro);
//! - integral por faixas de max(0, T − E) quando E é função do afastamento (sem
//!   revestimento), que dá o corte total sozinho.
//!
//! Números gerados por um gerador congruencial linear (sem dependência externa).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{Material, Ponto2, Talude, TipoTalude};
use civil_secao::{
    Bermas, ParametrosLado, PerfilTransversal, Revestimento, SecaoCalculada, SecaoTipoCanal,
};

/// Gerador congruencial linear (constantes de Knuth, MMIX).
struct Lcg(u64);

impl Lcg {
    fn proximo(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn entre(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.proximo()
    }

    fn sim(&mut self, chance: f64) -> bool {
        self.proximo() < chance
    }
}

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

fn laco_direto(s: &SecaoCalculada) -> f64 {
    let e = s.escavacao();
    let t = s.terreno();
    let (e0, e1) = (e[0].x, e[e.len() - 1].x);
    let mut l: Vec<Ponto2> = e.to_vec();
    l.push(p(e1, cota(t, e1)));
    for q in t.iter().rev() {
        if q.x < e1 && q.x > e0 {
            l.push(*q);
        }
    }
    l.push(p(e0, cota(t, e0)));
    let n = l.len();
    let mut s2 = 0.0;
    for i in 0..n {
        let (a, b) = (l[i], l[(i + 1) % n]);
        s2 += a.x * b.y - b.x * a.y;
    }
    0.5 * s2
}

fn cota(t: &[Ponto2], x: f64) -> f64 {
    let i = t
        .iter()
        .position(|q| q.x >= x)
        .unwrap_or(t.len() - 1)
        .max(1);
    let (a, b) = (t[i - 1], t[i]);
    a.y + (x - a.x) / (b.x - a.x) * (b.y - a.y)
}

/// ∫ max(0, T − E) du, com E função do afastamento (trechos verticais não têm largura).
fn corte_por_faixas(s: &SecaoCalculada) -> f64 {
    let e = s.escavacao();
    let t = s.terreno();
    let (e0, e1) = (e[0].x, e[e.len() - 1].x);
    let mut xs: Vec<f64> = e.iter().map(|q| q.x).collect();
    xs.extend(t.iter().map(|q| q.x).filter(|&x| x > e0 && x < e1));
    xs.sort_by(f64::total_cmp);
    let mut total = 0.0;
    for w in xs.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b - a <= 1e-12 {
            continue;
        }
        // segmento de E que cobre a faixa (não vertical)
        let seg = e
            .windows(2)
            .find(|s| s[0].x <= a + 1e-12 && s[1].x >= b - 1e-12 && s[1].x - s[0].x > 1e-12)
            .expect("E cobre a faixa");
        let ze = |x: f64| seg[0].y + (x - seg[0].x) / (seg[1].x - seg[0].x) * (seg[1].y - seg[0].y);
        let (da, db) = (cota(t, a) - ze(a), cota(t, b) - ze(b));
        total += if da >= 0.0 && db >= 0.0 {
            0.5 * (da + db) * (b - a)
        } else if da <= 0.0 && db <= 0.0 {
            0.0
        } else {
            let xc = a + (b - a) * da / (da - db);
            if da > 0.0 {
                0.5 * da * (xc - a)
            } else {
                0.5 * db * (b - xc)
            }
        };
    }
    total
}

fn caminhada(g: &mut Lcg, base: f64, amplitude: f64, passo: (f64, f64)) -> Vec<Ponto2> {
    let mut v = Vec::new();
    let mut x = -300.0;
    let mut z = base;
    while x < 300.0 {
        v.push(p(x, z));
        x += g.entre(passo.0, passo.1);
        z += g.entre(-amplitude, amplitude);
    }
    v.push(p(300.0, z));
    v
}

fn lado(g: &mut Lcg) -> ParametrosLado {
    let talude = |g: &mut Lcg, m: Material| {
        let h = if g.sim(0.15) { 0.0 } else { g.entre(0.2, 3.0) };
        Talude::novo(h, TipoTalude::Corte, m).unwrap()
    };
    let bermas = |g: &mut Lcg| {
        if g.sim(0.5) {
            Bermas {
                altura: g.entre(1.0, 6.0),
                largura: g.entre(0.5, 4.0),
            }
        } else {
            Bermas::NENHUMA
        }
    };
    ParametrosLado {
        talude_rocha: talude(g, Material::Rocha),
        bermas_rocha: bermas(g),
        largura_transicao: if g.sim(0.5) { g.entre(0.5, 3.0) } else { 0.0 },
        talude_solo: talude(g, Material::Solo),
        bermas_solo: bermas(g),
        talude_aterro: Talude::novo(
            if g.sim(0.15) { 0.0 } else { g.entre(1.0, 3.0) },
            TipoTalude::Aterro,
            Material::Solo,
        )
        .unwrap(),
    }
}

#[test]
fn corte_total_confere_com_o_laco_direto() {
    rodar(20_261_207, (2.0, 15.0), 1.0);
}

/// Terreno e rocha com vértices a menos de 1 m (passos de 0,1 a 1,5 m): as faixas curtas
/// da integral por recorte também contam.
#[test]
fn corte_total_confere_com_passos_curtos() {
    rodar(7_121_226, (0.1, 1.5), 0.3);
}

fn rodar(semente: u64, passo: (f64, f64), amplitude: f64) {
    let mut g = Lcg(semente);
    let (mut ok, mut com_rev, mut com_aterro, mut com_rocha) = (0, 0, 0, 0);
    for _ in 0..400 {
        let b = if g.sim(0.1) { 0.0 } else { g.entre(1.0, 12.0) };
        let rev = g.sim(0.4).then(|| Revestimento {
            espessura_fundo: g.entre(0.1, 0.6),
            espessura_taludes: g.entre(0.1, 0.6),
            altura: g.entre(0.0, 12.0),
            material: "concreto".into(),
        });
        let (le, ld) = (lado(&mut g), lado(&mut g));
        let Ok(sec) = SecaoTipoCanal::nova(b, le, ld, rev.clone(), 200.0) else {
            continue;
        };
        let base_t = g.entre(5.0, 15.0);
        let t = caminhada(&mut g, base_t, amplitude, passo);
        let rocha = if g.sim(0.6) {
            let base = g.entre(-5.0, 10.0);
            vec![caminhada(&mut g, base, 1.5 * amplitude, passo)]
        } else {
            vec![]
        };
        let tem_rocha = !rocha.is_empty();
        let perfil = PerfilTransversal::novo(t, rocha).unwrap();
        let zf = g.entre(-3.0, 12.0);
        let Ok(s) = sec.montar(&perfil, zf) else {
            continue;
        };
        ok += 1;
        let a = s.areas();
        assert!(a.corte_total >= 0.0 && a.aterro >= 0.0 && a.revestimento >= 0.0);
        assert!(a.corte_rocha >= 0.0 && a.corte_solo >= 0.0);
        let escala = 1e-9 * (1.0 + a.corte_total + a.aterro);
        let direto = laco_direto(&s);
        assert!(
            (a.corte_total - a.aterro - direto).abs() <= escala,
            "corte {} aterro {} laço {}",
            a.corte_total,
            a.aterro,
            direto
        );
        assert!((a.corte_solo + a.corte_rocha - a.corte_total).abs() <= escala);
        if rev.is_none() {
            let faixas = corte_por_faixas(&s);
            assert!(
                (a.corte_total - faixas).abs() <= escala,
                "corte {} faixas {}",
                a.corte_total,
                faixas
            );
        } else {
            com_rev += 1;
        }
        if a.aterro > 0.0 {
            com_aterro += 1;
        }
        if tem_rocha && a.corte_rocha > 0.0 {
            com_rocha += 1;
        }
    }
    // a amostra precisa exercitar os casos (senão a propriedade não diz nada)
    assert!(ok >= 150, "só {ok} seções montadas");
    assert!(com_rev >= 30, "só {com_rev} com revestimento");
    assert!(com_aterro >= 20, "só {com_aterro} com aterro");
    assert!(com_rocha >= 30, "só {com_rocha} com rocha");
}

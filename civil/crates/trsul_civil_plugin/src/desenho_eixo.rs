//! Geometria do eixo e do perfil que o `TRS_IMPORTARLANDXML` desenha (passo 4B, B3). Só números,
//! sem entidades: o comando monta as `LwPolyline`, `Line` e `Text` com estes valores.
//!
//! Coordenadas do desenho são globais (`Origem::para_global2`). O perfil vai num quadro abaixo da
//! planta, com exagero vertical 10 (D7) e números fixos.

use civil_alinhamento::{Eixo, EixoPlanta, ElementoPlanta, Perfil, PerfilProjeto};
use civil_base::{Estaca, Origem, tol};

/// Exagero vertical do quadro do perfil (D7).
pub(crate) const EXAGERO_VERTICAL: f64 = 10.0;

/// Afastamento, em metros de desenho, entre a planta e o quadro do perfil.
pub(crate) const AFASTAMENTO_QUADRO: f64 = 50.0;

/// Tamanho máximo, em metros, de um trecho de curva vertical entre dois pontos do perfil.
const PASSO_PERFIL: f64 = 1.0;

/// Vértice da polilinha do eixo: posição global e bulge do trecho que sai dele.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct VerticeEixo {
    /// Coordenada x global.
    pub x: f64,
    /// Coordenada y global.
    pub y: f64,
    /// Bulge do trecho que começa aqui (0 em reta; negativo em arco horário).
    pub bulge: f64,
}

/// Vértices do eixo para uma `LwPolyline`: um por início de elemento e um no fim do último.
pub(crate) fn vertices_do_eixo(eixo: &EixoPlanta, origem: &Origem) -> Vec<VerticeEixo> {
    let mut vertices = Vec::with_capacity(eixo.elementos().len() + 1);
    for el in eixo.elementos() {
        let (inicio, bulge) = match el.elemento() {
            ElementoPlanta::Reta { a, .. } => (a, 0.0),
            ElementoPlanta::Arco {
                inicio,
                centro,
                horario,
                ..
            } => {
                let raio = inicio.distancia(centro);
                let delta = if raio > tol::COMPRIMENTO {
                    el.comprimento() / raio
                } else {
                    0.0
                };
                let b = (delta / 4.0).tan();
                (inicio, if horario { -b } else { b })
            }
        };
        let g = origem.para_global2(inicio);
        vertices.push(VerticeEixo {
            x: g.x,
            y: g.y,
            bulge,
        });
    }
    if let Ok(fim) = eixo.ponto(eixo.estaca_final()) {
        let g = origem.para_global2(fim.ponto);
        vertices.push(VerticeEixo {
            x: g.x,
            y: g.y,
            bulge: 0.0,
        });
    }
    vertices
}

/// Pontos (estaca, cota) do perfil entre `de` e `ate`, recortados ao perfil: pontas, PIVs e, dentro
/// de cada curva vertical, pontos a cada no máximo 1 m. Ordenados por estaca, sem repetição. Ponto
/// sem cota é pulado. Intervalo vazio dá lista vazia.
pub(crate) fn pontos_do_perfil(perfil: &PerfilProjeto, de: Estaca, ate: Estaca) -> Vec<(f64, f64)> {
    let lo = de.0.max(perfil.estaca_inicial().0);
    let hi = ate.0.min(perfil.estaca_final().0);
    if !lo.is_finite() || !hi.is_finite() || hi < lo - tol::COMPRIMENTO {
        return Vec::new();
    }
    let hi = hi.max(lo);
    let mut estacas = vec![lo, hi];
    for piv in perfil.pivs() {
        if piv.estaca.0 >= lo && piv.estaca.0 <= hi {
            estacas.push(piv.estaca.0);
        }
    }
    for curva in perfil.curvas() {
        let a = curva.pcv().0.max(lo);
        let b = curva.ptv().0.min(hi);
        if b <= a {
            continue;
        }
        let partes = ((b - a) / PASSO_PERFIL).ceil().max(1.0);
        let n = partes as usize;
        for k in 0..=n {
            estacas.push(a + (b - a) * (k as f64) / partes);
        }
    }
    estacas.sort_by(f64::total_cmp);
    estacas.dedup_by(|x, anterior| (*x - *anterior).abs() <= tol::COMPRIMENTO);
    estacas
        .into_iter()
        .filter_map(|e| perfil.cota(Estaca(e)).map(|c| (e, c)))
        .collect()
}

/// Quadro do perfil: onde a estaca `estaca0` e a cota `cota0` caem no desenho, e a escala vertical.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct QuadroPerfil {
    /// x do desenho da primeira estaca do perfil.
    pub x0: f64,
    /// y do desenho da cota `cota0`.
    pub y0: f64,
    /// Estaca do primeiro ponto do perfil.
    pub estaca0: f64,
    /// Cota de referência (piso da cota mínima do perfil).
    pub cota0: f64,
}

/// Quadro do perfil abaixo da planta. `None` se falta vértice ou ponto.
pub(crate) fn quadro_do_perfil(
    vertices: &[VerticeEixo],
    pontos: &[(f64, f64)],
) -> Option<QuadroPerfil> {
    let (estaca0, _) = *pontos.first()?;
    let cota_min = pontos.iter().map(|(_, c)| *c).fold(f64::INFINITY, f64::min);
    let cota_max = pontos
        .iter()
        .map(|(_, c)| *c)
        .fold(f64::NEG_INFINITY, f64::max);
    let x_min = vertices.iter().map(|v| v.x).fold(f64::INFINITY, f64::min);
    let y_min = vertices.iter().map(|v| v.y).fold(f64::INFINITY, f64::min);
    if !x_min.is_finite() || !y_min.is_finite() || !cota_min.is_finite() {
        return None;
    }
    let cota0 = cota_min.floor();
    Some(QuadroPerfil {
        x0: x_min,
        y0: y_min - AFASTAMENTO_QUADRO - EXAGERO_VERTICAL * (cota_max - cota0),
        estaca0,
        cota0,
    })
}

/// Ponto do desenho de uma (estaca, cota) do perfil, no quadro.
pub(crate) fn no_quadro(q: &QuadroPerfil, estaca: f64, cota: f64) -> (f64, f64) {
    (
        q.x0 + (estaca - q.estaca0),
        q.y0 + EXAGERO_VERTICAL * (cota - q.cota0),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use civil_alinhamento::Piv;
    use civil_base::Ponto2;

    const SINT: &str = include_str!("../../civil_cli/tests/dados/sintetico.xml");
    const TOL: f64 = 1e-9;

    fn origem() -> Origem {
        Origem::nova(Ponto2::novo(1000.0, 2000.0)).unwrap()
    }

    /// Reta de (0,0) a (100,0) e arco de 90° de raio 50 (início (100,0), centro (100,−50)).
    fn eixo_com_arco(horario: bool) -> EixoPlanta {
        let (eixo, _) = EixoPlanta::novo(
            Estaca(0.0),
            vec![
                ElementoPlanta::Reta {
                    a: Ponto2::novo(0.0, 0.0),
                    b: Ponto2::novo(100.0, 0.0),
                },
                if horario {
                    ElementoPlanta::Arco {
                        inicio: Ponto2::novo(100.0, 0.0),
                        centro: Ponto2::novo(100.0, -50.0),
                        fim: Ponto2::novo(150.0, -50.0),
                        horario: true,
                    }
                } else {
                    ElementoPlanta::Arco {
                        inicio: Ponto2::novo(100.0, 0.0),
                        centro: Ponto2::novo(100.0, -50.0),
                        fim: Ponto2::novo(50.0, -50.0),
                        horario: false,
                    }
                },
            ],
        )
        .unwrap();
        eixo
    }

    #[test]
    fn eixo_com_arco_horario_tem_bulge_negativo_e_coordenadas_globais() {
        let v = vertices_do_eixo(&eixo_com_arco(true), &origem());
        assert_eq!(v.len(), 3);
        assert!((v[0].x - 1000.0).abs() < TOL && (v[0].y - 2000.0).abs() < TOL);
        assert!(v[0].bulge.abs() < TOL);
        assert!((v[1].x - 1100.0).abs() < TOL && (v[1].y - 2000.0).abs() < TOL);
        assert!(
            (v[1].bulge + std::f64::consts::FRAC_PI_8.tan()).abs() < 1e-9,
            "{}",
            v[1].bulge
        );
        assert!((v[2].x - 1150.0).abs() < TOL && (v[2].y - 1950.0).abs() < TOL);
        assert!(v[2].bulge.abs() < TOL);
    }

    #[test]
    fn arco_anti_horario_tem_bulge_positivo() {
        let v = vertices_do_eixo(&eixo_com_arco(false), &origem());
        assert!((v[1].bulge - std::f64::consts::FRAC_PI_8.tan()).abs() < 1e-9);
    }

    #[test]
    fn eixo_do_sintetico_tem_um_vertice_a_mais_e_o_ultimo_bate_com_o_fim() {
        let arquivo = civil_landxml::ler(SINT, None).unwrap();
        let al = arquivo
            .alinhamentos
            .iter()
            .find(|a| a.nome == "Eixo Desvio")
            .unwrap();
        let v = vertices_do_eixo(&al.eixo, &arquivo.origem);
        assert_eq!(v.len(), al.eixo.elementos().len() + 1);
        let fim = al.eixo.ponto(al.eixo.estaca_final()).unwrap().ponto;
        let g = arquivo.origem.para_global2(fim);
        let ultimo = v.last().unwrap();
        assert!((ultimo.x - g.x).abs() < 1e-6 && (ultimo.y - g.y).abs() < 1e-6);
        assert!(ultimo.bulge.abs() < TOL);
    }

    fn perfil_reto() -> PerfilProjeto {
        PerfilProjeto::novo(vec![
            Piv {
                estaca: Estaca(0.0),
                cota: 100.0,
                curva: None,
            },
            Piv {
                estaca: Estaca(100.0),
                cota: 102.0,
                curva: None,
            },
        ])
        .unwrap()
    }

    #[test]
    fn perfil_sem_curva_tem_so_as_pontas() {
        let p = pontos_do_perfil(&perfil_reto(), Estaca(0.0), Estaca(100.0));
        assert_eq!(p.len(), 2);
        assert!((p[0].0 - 0.0).abs() < TOL && (p[1].0 - 100.0).abs() < TOL);
    }

    #[test]
    fn perfil_com_curva_de_10_m_tem_pontos_de_no_maximo_1_m_e_cotas_do_perfil() {
        let perfil = PerfilProjeto::novo(vec![
            Piv {
                estaca: Estaca(0.0),
                cota: 100.0,
                curva: None,
            },
            Piv {
                estaca: Estaca(50.0),
                cota: 105.0,
                curva: Some(10.0),
            },
            Piv {
                estaca: Estaca(100.0),
                cota: 100.0,
                curva: None,
            },
        ])
        .unwrap();
        let p = pontos_do_perfil(&perfil, Estaca(0.0), Estaca(100.0));
        let estacas: Vec<f64> = p.iter().map(|(e, _)| *e).collect();
        let na_curva = estacas
            .iter()
            .filter(|e| **e >= 45.0 - TOL && **e <= 55.0 + TOL)
            .count();
        assert!(na_curva >= 11, "{estacas:?}");
        assert!(
            estacas.iter().any(|e| (e - 45.0).abs() < TOL),
            "{estacas:?}"
        );
        assert!(
            estacas.iter().any(|e| (e - 55.0).abs() < TOL),
            "{estacas:?}"
        );
        for par in p.windows(2) {
            let (a, b) = (par[0].0, par[1].0);
            if a < 55.0 && b > 45.0 {
                assert!(b - a <= 1.0 + 1e-9, "{a} {b}");
            }
        }
        for (e, c) in &p {
            assert!((perfil.cota(Estaca(*e)).unwrap() - c).abs() < TOL);
        }
    }

    #[test]
    fn intervalo_fora_do_perfil_da_lista_vazia() {
        assert!(pontos_do_perfil(&perfil_reto(), Estaca(150.0), Estaca(200.0)).is_empty());
    }

    #[test]
    fn de_e_ate_cortam_o_perfil() {
        let p = pontos_do_perfil(&perfil_reto(), Estaca(10.0), Estaca(60.0));
        assert!((p.first().unwrap().0 - 10.0).abs() < TOL);
        assert!((p.last().unwrap().0 - 60.0).abs() < TOL);
    }

    #[test]
    fn quadro_com_numeros_a_mao() {
        let vertices = [
            VerticeEixo {
                x: 10.0,
                y: 20.0,
                bulge: 0.0,
            },
            VerticeEixo {
                x: 110.0,
                y: 20.0,
                bulge: 0.0,
            },
        ];
        let pontos = [(0.0, 101.5), (100.0, 104.2)];
        let q = quadro_do_perfil(&vertices, &pontos).unwrap();
        assert!((q.cota0 - 101.0).abs() < TOL);
        assert!((q.y0 + 62.0).abs() < 1e-9, "{}", q.y0);
        let (x, y) = no_quadro(&q, 100.0, 104.2);
        assert!(
            (x - 110.0).abs() < 1e-9 && (y + 30.0).abs() < 1e-9,
            "{x} {y}"
        );
    }

    #[test]
    fn sem_vertice_ou_sem_ponto_nao_ha_quadro() {
        assert!(quadro_do_perfil(&[], &[]).is_none());
        let v = [VerticeEixo {
            x: 0.0,
            y: 0.0,
            bulge: 0.0,
        }];
        assert!(quadro_do_perfil(&v, &[]).is_none());
        assert!(quadro_do_perfil(&[], &[(0.0, 1.0)]).is_none());
    }
}

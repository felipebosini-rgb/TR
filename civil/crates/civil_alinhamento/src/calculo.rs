//! Estacas de cálculo: onde seções e volumes devem ser calculados.

use civil_base::{ErroCivil, Estaca, Grandeza, Invalida, tol};

use crate::eixo::EixoPlanta;
use crate::perfil::PerfilProjeto;

/// Número máximo de múltiplos do intervalo aceito numa chamada.
const MAX_MULTIPLOS: f64 = 5.0e6;
/// Maior |estaca / intervalo| aceito (acima disso `f64` não conta inteiros com exatidão).
const MAX_INDICE: f64 = 1.0e15;

/// Estacas de cálculo no intervalo comum entre o eixo e o perfil.
///
/// Reúne, ordenadas e sem repetição dentro de [`tol::COMPRIMENTO`]:
/// - os múltiplos inteiros de `intervalo`, contados da estaca 0 absoluta (não do início do
///   eixo): com estaca inicial 5 e intervalo 20, a primeira é 20;
/// - o início e o fim do intervalo comum (as pontas do eixo ou do perfil, a que for mais
///   interna);
/// - o início e o fim de cada arco do eixo;
/// - os PIVs e o início e o fim de cada curva vertical.
///
/// Só entram estacas dentro do intervalo comum (`[max(inícios), min(fins)]`). Quando uma
/// estaca notável coincide com um múltiplo, fica a notável. Se eixo e perfil não se
/// sobrepõem, devolve lista vazia.
///
/// # Erros
/// - `EntradaInvalida(NaoFinito(Intervalo))`: intervalo NaN ou infinito;
/// - `EntradaInvalida(NaoPositivo(Intervalo))`: intervalo zero ou negativo;
/// - `EntradaInvalida(ForaDaFaixa(Intervalo))`: intervalo menor ou igual a
///   [`tol::COMPRIMENTO`], ou que geraria mais de 5 milhões de múltiplos;
/// - `EntradaInvalida(ForaDaFaixa(Estaca))`: estaca tão grande que o múltiplo não é exato.
pub fn estacas_de_calculo(
    eixo: &EixoPlanta,
    perfil: &PerfilProjeto,
    intervalo: f64,
) -> Result<Vec<Estaca>, ErroCivil> {
    if !intervalo.is_finite() {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Intervalo,
        )));
    }
    if intervalo <= 0.0 {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
            Grandeza::Intervalo,
        )));
    }
    if intervalo <= tol::COMPRIMENTO {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Intervalo,
        )));
    }
    let lo = eixo.estaca_inicial().0.max(perfil.estaca_inicial().0);
    let hi = eixo.estaca_final().0.min(perfil.estaca_final().0);
    if lo > hi + tol::COMPRIMENTO {
        return Ok(Vec::new());
    }
    if (hi - lo) / intervalo > MAX_MULTIPLOS {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Intervalo,
        )));
    }
    if lo.abs() / intervalo > MAX_INDICE || hi.abs() / intervalo > MAX_INDICE {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Estaca,
        )));
    }

    // (estaca, é notável). Os valores a até `tol::COMPRIMENTO` das pontas viram a ponta.
    let encaixar = |x: f64| -> Option<f64> {
        if x < lo - tol::COMPRIMENTO || x > hi + tol::COMPRIMENTO {
            None
        } else if x - lo <= tol::COMPRIMENTO {
            Some(lo)
        } else if hi - x <= tol::COMPRIMENTO {
            Some(hi)
        } else {
            Some(x)
        }
    };
    let mut candidatas: Vec<(f64, bool)> = Vec::new();
    let mut notavel = |x: f64| {
        if let Some(v) = encaixar(x) {
            candidatas.push((v, true));
        }
    };
    notavel(lo);
    notavel(hi);
    for el in eixo.elementos() {
        if el.e_arco() {
            notavel(el.estaca_inicio().0);
            notavel(el.estaca_fim().0);
        }
    }
    for v in perfil.pivs() {
        notavel(v.estaca.0);
    }
    for c in perfil.curvas() {
        notavel(c.pcv().0);
        notavel(c.ptv().0);
    }
    let k_ini = ((lo - tol::COMPRIMENTO) / intervalo).ceil();
    let k_fim = ((hi + tol::COMPRIMENTO) / intervalo).floor();
    let mut k = k_ini;
    while k <= k_fim {
        if let Some(v) = encaixar(k * intervalo) {
            candidatas.push((v, false));
        }
        k += 1.0;
    }

    candidatas.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut saida: Vec<(f64, bool)> = Vec::with_capacity(candidatas.len());
    for (x, notavel) in candidatas {
        match saida.last_mut() {
            Some(ultima) if x - ultima.0 <= tol::COMPRIMENTO => {
                if notavel && !ultima.1 {
                    *ultima = (x, true);
                }
            }
            _ => saida.push((x, notavel)),
        }
    }
    Ok(saida.into_iter().map(|(x, _)| Estaca(x)).collect())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::eixo::ElementoPlanta;
    use crate::perfil::Piv;
    use civil_base::Ponto2;
    use std::f64::consts::PI;

    const R: f64 = 100.0;

    fn p(x: f64, y: f64) -> Ponto2 {
        Ponto2::novo(x, y)
    }

    /// Eixo com estaca inicial 5: reta [5,105], arco horário de 90° [105, 262,08], reta.
    fn eixo(estaca_inicial: f64) -> EixoPlanta {
        let (e, avisos) = EixoPlanta::novo(
            Estaca(estaca_inicial),
            vec![
                ElementoPlanta::Reta {
                    a: p(0.0, 0.0),
                    b: p(100.0, 0.0),
                },
                ElementoPlanta::Arco {
                    inicio: p(100.0, 0.0),
                    centro: p(100.0, -R),
                    fim: p(200.0, -R),
                    horario: true,
                },
                ElementoPlanta::Reta {
                    a: p(200.0, -R),
                    b: p(200.0, -200.0),
                },
            ],
        )
        .unwrap();
        assert!(avisos.is_empty());
        e
    }

    fn piv(e: f64, z: f64, c: Option<f64>) -> Piv {
        Piv {
            estaca: Estaca(e),
            cota: z,
            curva: c,
        }
    }

    fn perfil(ini: f64, fim: f64) -> PerfilProjeto {
        PerfilProjeto::novo(vec![
            piv(ini, 100.0, None),
            piv(100.0, 110.0, Some(40.0)),
            piv(fim, 105.0, None),
        ])
        .unwrap()
    }

    fn contem(v: &[Estaca], x: f64) -> bool {
        v.iter().any(|e| tol::igual_comprimento(e.0, x))
    }

    fn sem_repeticao_e_ordenada(v: &[Estaca]) -> bool {
        v.windows(2)
            .all(|w| matches!(w, [a, b] if b.0 - a.0 > tol::COMPRIMENTO))
    }

    #[test]
    fn estaca_inicial_diferente_de_zero_e_pontos_notaveis() {
        let e = eixo(5.0);
        let fim_arco = 105.0 + R * PI / 2.0;
        let fim_eixo = e.estaca_final().0;
        assert!(tol::igual_comprimento(fim_eixo, fim_arco + 100.0));
        let pf = perfil(20.0, 300.0);
        let v = estacas_de_calculo(&e, &pf, 20.0).unwrap();
        assert!(sem_repeticao_e_ordenada(&v));
        // Comum: [20, 300]. A estaca 5 (início do eixo) fica de fora.
        assert!(tol::igual_comprimento(v.first().unwrap().0, 20.0));
        assert!(tol::igual_comprimento(v.last().unwrap().0, 300.0));
        // Múltiplos de 20 contados da estaca 0: 20, 40, ..., 300 (15 valores).
        for k in 1..=15 {
            assert!(contem(&v, 20.0 * f64::from(k)), "falta {}", 20 * k);
        }
        // Notáveis: início e fim do arco; PIV (100) e PCV/PTV (80, 120) coincidem com múltiplos.
        assert!(contem(&v, 105.0));
        assert!(contem(&v, fim_arco));
        // 15 múltiplos + 2 do arco; PIV, PCV e PTV não duplicam.
        assert_eq!(v.len(), 17);
    }

    #[test]
    fn pontas_do_eixo_quando_o_perfil_cobre_tudo() {
        let e = eixo(5.0);
        let pf = perfil(0.0, 1000.0);
        let v = estacas_de_calculo(&e, &pf, 50.0).unwrap();
        assert!(tol::igual_comprimento(v.first().unwrap().0, 5.0));
        assert!(tol::igual_comprimento(
            v.last().unwrap().0,
            e.estaca_final().0
        ));
        assert!(contem(&v, 50.0) && contem(&v, 100.0) && contem(&v, 250.0));
        assert!(!contem(&v, 0.0) && !contem(&v, 300.5));
        // PIV em 100 e PCV 80 e PTV 120 (não múltiplos de 50, exceto o PIV).
        assert!(contem(&v, 80.0) && contem(&v, 120.0));
        assert!(sem_repeticao_e_ordenada(&v));
    }

    #[test]
    fn nota_coincidente_com_multiplo_nao_duplica() {
        let e = eixo(0.0);
        // Perfil com PIV exatamente num múltiplo (100) e outro a 1e-5 de um (60,00001).
        let pf = PerfilProjeto::novo(vec![
            piv(0.0, 0.0, None),
            piv(60.000_01, 1.0, None),
            piv(100.0, 2.0, None),
            piv(200.0, 3.0, None),
        ])
        .unwrap();
        let v = estacas_de_calculo(&e, &pf, 20.0).unwrap();
        assert!(sem_repeticao_e_ordenada(&v));
        assert_eq!(v.iter().filter(|x| (x.0 - 60.0).abs() < 1.0).count(), 1);
        // Fica a notável (o PIV), não o múltiplo.
        assert!(v.iter().any(|x| (x.0 - 60.000_01).abs() < 1e-12));
    }

    #[test]
    fn sem_sobreposicao_devolve_vazio() {
        let e = eixo(0.0);
        let pf = PerfilProjeto::novo(vec![piv(1000.0, 1.0, None), piv(2000.0, 2.0, None)]).unwrap();
        assert!(estacas_de_calculo(&e, &pf, 20.0).unwrap().is_empty());
    }

    #[test]
    fn intervalo_invalido() {
        let e = eixo(0.0);
        let pf = perfil(0.0, 200.0);
        for ruim in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                estacas_de_calculo(&e, &pf, ruim).err(),
                Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                    Grandeza::Intervalo
                )))
            );
        }
        for ruim in [0.0, -0.0, -20.0] {
            assert_eq!(
                estacas_de_calculo(&e, &pf, ruim).err(),
                Some(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
                    Grandeza::Intervalo
                )))
            );
        }
        // Intervalo minúsculo ou que geraria milhões de estacas.
        assert!(estacas_de_calculo(&e, &pf, tol::COMPRIMENTO).is_err());
        assert!(estacas_de_calculo(&e, &pf, 0.001).is_ok());
        let (longo, _) = EixoPlanta::novo(
            Estaca(0.0),
            vec![ElementoPlanta::Reta {
                a: p(0.0, 0.0),
                b: p(100_000.0, 0.0),
            }],
        )
        .unwrap();
        let pf_longo = perfil(0.0, 100_000.0);
        assert_eq!(
            estacas_de_calculo(&longo, &pf_longo, 0.001).err(),
            Some(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Intervalo
            )))
        );
    }
}

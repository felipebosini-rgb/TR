//! Perfil longitudinal de projeto: PIVs, rampas e curvas verticais parabólicas.
//!
//! Declividade em m/m, positiva subindo no sentido crescente das estacas. A curva vertical
//! é uma parábola simétrica centrada no PIV: com comprimento `L`, vai do PCV (`estaca −
//! L/2`) ao PTV (`estaca + L/2`), com declividade variando linearmente da rampa anterior
//! `g1` à seguinte `g2`. A cota no PIV fica `(g2 − g1)·L/8` acima da interseção das rampas.

use civil_base::{ErroCivil, Estaca, Grandeza, Invalida, tol};

/// Ponto de interseção vertical (PIV) do perfil.
#[derive(Debug, Clone, Copy)]
pub struct Piv {
    /// Estaca do PIV.
    pub estaca: Estaca,
    /// Cota do PIV, em metros.
    pub cota: f64,
    /// Comprimento da parábola simétrica centrada no PIV, em metros. `None` ou nulo
    /// (dentro de [`tol::COMPRIMENTO`]) é sem curva. O primeiro e o último PIV não podem
    /// ter curva.
    pub curva: Option<f64>,
}

/// Contrato de um perfil longitudinal.
pub trait Perfil {
    /// Cota na estaca `e`, em metros; `None` fora do perfil (folga de
    /// [`tol::COMPRIMENTO`] nas pontas) ou se `e` não for finita.
    fn cota(&self, e: Estaca) -> Option<f64>;

    /// Declividade na estaca `e`, em m/m, positiva subindo; `None` fora do perfil.
    ///
    /// Num PIV sem curva (descontinuidade da declividade) vale a rampa **seguinte**, como o
    /// azimute do eixo vale o do elemento que começa; no último PIV vale a rampa anterior.
    /// Dentro de uma curva vertical a declividade varia continuamente.
    fn declividade(&self, e: Estaca) -> Option<f64>;
}

/// Curva vertical parabólica já validada.
#[derive(Debug, Clone, Copy)]
pub struct CurvaVertical {
    pcv: f64,
    ptv: f64,
    piv: f64,
    cota_pcv: f64,
    g1: f64,
    g2: f64,
}

impl CurvaVertical {
    /// Estaca do início da curva (PCV).
    pub fn pcv(&self) -> Estaca {
        Estaca(self.pcv)
    }

    /// Estaca do fim da curva (PTV).
    pub fn ptv(&self) -> Estaca {
        Estaca(self.ptv)
    }

    /// Estaca do PIV.
    pub fn piv(&self) -> Estaca {
        Estaca(self.piv)
    }

    /// Comprimento da curva, em metros.
    pub fn comprimento(&self) -> f64 {
        self.ptv - self.pcv
    }

    /// Cota e declividade na estaca `x` (dentro da curva).
    fn avaliar(&self, x: f64) -> (f64, f64) {
        let l = self.ptv - self.pcv;
        let dx = x - self.pcv;
        let cota = self.cota_pcv + self.g1 * dx + (self.g2 - self.g1) * dx * dx / (2.0 * l);
        let decl = self.g1 + (self.g2 - self.g1) * dx / l;
        (cota, decl)
    }
}

/// Perfil de projeto: PIVs ligados por rampas, com curvas verticais parabólicas opcionais.
///
/// Implementa [`Perfil`]. Fora de curvas a cota é linear entre os PIVs.
#[derive(Debug, Clone)]
pub struct PerfilProjeto {
    pivs: Vec<Piv>,
    curvas: Vec<CurvaVertical>,
}

impl PerfilProjeto {
    /// Constrói e valida o perfil.
    ///
    /// # Erros
    /// - `EntradaInvalida(ElementosInsuficientes)`: menos de 2 PIVs;
    /// - `EntradaInvalida(NaoFinito(Estaca | Comprimento))`: estaca, cota ou curva NaN ou
    ///   infinita;
    /// - `EntradaInvalida(ForaDaFaixa(Comprimento))`: curva negativa;
    /// - `EntradaInvalida(ForaDaFaixa(Estaca))`: diferença entre estacas que não cabe em
    ///   `f64`;
    /// - `EntradaInvalida(ForaDaFaixa(Declividade))`: rampa (ou rampa × comprimento de
    ///   curva) que estoura `f64`, mesmo com cotas finitas;
    /// - `EntradaInvalida(EstacasNaoCrescentes)`: estacas não estritamente crescentes
    ///   (a diferença entre PIVs consecutivos deve passar de [`tol::COMPRIMENTO`]);
    /// - `EntradaInvalida(CurvaVerticalSobreposta)`: curva no primeiro ou no último PIV
    ///   (passaria da ponta), curva que passa do PIV vizinho ou parábolas que se
    ///   sobrepõem (tocar-se no PTV/PCV é aceito, com folga de [`tol::COMPRIMENTO`]).
    pub fn novo(pivs: Vec<Piv>) -> Result<PerfilProjeto, ErroCivil> {
        if pivs.len() < 2 {
            return Err(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes));
        }
        for v in &pivs {
            if !v.estaca.0.is_finite() {
                return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                    Grandeza::Estaca,
                )));
            }
            let curva_ruim = v.curva.is_some_and(|c| !c.is_finite());
            if !v.cota.is_finite() || curva_ruim {
                return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                    Grandeza::Comprimento,
                )));
            }
            if v.curva.is_some_and(|c| c < -tol::COMPRIMENTO) {
                return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                    Grandeza::Comprimento,
                )));
            }
        }
        for par in pivs.windows(2) {
            if let [a, b] = par
                && b.estaca.0 - a.estaca.0 <= tol::COMPRIMENTO
            {
                return Err(ErroCivil::EntradaInvalida(Invalida::EstacasNaoCrescentes));
            }
        }
        // Estacas e cotas finitas podem ter diferença ou rampa que estoura `f64`.
        for par in pivs.windows(2) {
            if let [a, b] = par {
                if !(b.estaca.0 - a.estaca.0).is_finite() {
                    return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                        Grandeza::Estaca,
                    )));
                }
                if !rampa(a, b).is_finite() {
                    return Err(fora_da_faixa_declividade());
                }
            }
        }
        let meia = |v: &Piv| comprimento_da_curva(v) / 2.0;
        let sobreposta = ErroCivil::EntradaInvalida(Invalida::CurvaVerticalSobreposta);
        if pivs.first().is_some_and(|v| meia(v) > 0.0) || pivs.last().is_some_and(|v| meia(v) > 0.0)
        {
            return Err(sobreposta);
        }
        for par in pivs.windows(2) {
            if let [a, b] = par
                && a.estaca.0 + meia(a) > b.estaca.0 - meia(b) + tol::COMPRIMENTO
            {
                return Err(sobreposta);
            }
        }
        let mut curvas = Vec::new();
        for tri in pivs.windows(3) {
            if let [a, b, c] = tri {
                let l = comprimento_da_curva(b);
                if l > 0.0 {
                    let g1 = rampa(a, b);
                    let g2 = rampa(b, c);
                    // Rampas já são finitas; garante que a parábola também seja.
                    let finitos = [
                        g1 * l,
                        g2 * l,
                        (g2 - g1) * l,
                        b.estaca.0 - l / 2.0,
                        b.estaca.0 + l / 2.0,
                        b.cota - g1 * l / 2.0,
                    ]
                    .iter()
                    .all(|v| v.is_finite());
                    if !finitos {
                        return Err(fora_da_faixa_declividade());
                    }
                    curvas.push(CurvaVertical {
                        pcv: b.estaca.0 - l / 2.0,
                        ptv: b.estaca.0 + l / 2.0,
                        piv: b.estaca.0,
                        cota_pcv: b.cota - g1 * l / 2.0,
                        g1,
                        g2,
                    });
                }
            }
        }
        Ok(PerfilProjeto { pivs, curvas })
    }

    /// PIVs, como foram dados.
    pub fn pivs(&self) -> &[Piv] {
        &self.pivs
    }

    /// Curvas verticais (só as com comprimento não nulo), em ordem de estaca.
    pub fn curvas(&self) -> &[CurvaVertical] {
        &self.curvas
    }

    /// Estaca do primeiro PIV.
    pub fn estaca_inicial(&self) -> Estaca {
        self.pivs.first().map_or(Estaca(0.0), |v| v.estaca)
    }

    /// Estaca do último PIV.
    pub fn estaca_final(&self) -> Estaca {
        self.pivs.last().map_or(Estaca(0.0), |v| v.estaca)
    }

    /// Cota e declividade em `e`; `None` fora do perfil.
    fn avaliar(&self, e: Estaca) -> Option<(f64, f64)> {
        if !e.0.is_finite() {
            return None;
        }
        let (ini, fim) = (self.estaca_inicial().0, self.estaca_final().0);
        if e.0 < ini - tol::COMPRIMENTO || e.0 > fim + tol::COMPRIMENTO {
            return None;
        }
        let x = e.0.max(ini).min(fim);
        if let Some(c) = self.curvas.iter().find(|c| x >= c.pcv && x <= c.ptv) {
            return Some(c.avaliar(x));
        }
        // Rampa que contém `x`; num PIV sem curva vale a rampa seguinte e, no último PIV,
        // a anterior (`x < b` estrito; sobrando, cai na última rampa).
        let mut escolhida = None;
        for par in self.pivs.windows(2) {
            if let [a, b] = par {
                escolhida = Some((a, b));
                if x < b.estaca.0 {
                    break;
                }
            }
        }
        escolhida.map(|(a, b)| {
            let g = rampa(a, b);
            (a.cota + g * (x - a.estaca.0), g)
        })
    }
}

impl Perfil for PerfilProjeto {
    fn cota(&self, e: Estaca) -> Option<f64> {
        self.avaliar(e).map(|(c, _)| c)
    }

    fn declividade(&self, e: Estaca) -> Option<f64> {
        self.avaliar(e).map(|(_, d)| d)
    }
}

/// Comprimento efetivo da curva de um PIV (0 se `None` ou nula).
fn comprimento_da_curva(v: &Piv) -> f64 {
    match v.curva {
        Some(c) if !tol::nulo_comprimento(c) => c,
        _ => 0.0,
    }
}

fn fora_da_faixa_declividade() -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Declividade))
}

/// Declividade da rampa entre dois PIVs.
fn rampa(a: &Piv, b: &Piv) -> f64 {
    (b.cota - a.cota) / (b.estaca.0 - a.estaca.0)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn piv(e: f64, z: f64, c: Option<f64>) -> Piv {
        Piv {
            estaca: Estaca(e),
            cota: z,
            curva: c,
        }
    }

    fn perfil_com_curva() -> PerfilProjeto {
        // Rampas +10% e -5%, curva de 40 m no PIV de 100.
        PerfilProjeto::novo(vec![
            piv(0.0, 100.0, None),
            piv(100.0, 110.0, Some(40.0)),
            piv(200.0, 105.0, None),
        ])
        .unwrap()
    }

    fn cota(p: &PerfilProjeto, e: f64) -> f64 {
        p.cota(Estaca(e)).unwrap()
    }

    fn decl(p: &PerfilProjeto, e: f64) -> f64 {
        p.declividade(Estaca(e)).unwrap()
    }

    fn erro(r: Result<PerfilProjeto, ErroCivil>) -> Option<ErroCivil> {
        r.err()
    }

    #[test]
    fn rampa_unica() {
        let p =
            PerfilProjeto::novo(vec![piv(1000.0, 50.0, None), piv(1200.0, 48.0, None)]).unwrap();
        assert!(tol::igual_comprimento(cota(&p, 1000.0), 50.0));
        assert!(tol::igual_comprimento(cota(&p, 1100.0), 49.0));
        assert!(tol::igual_comprimento(cota(&p, 1200.0), 48.0));
        assert!(tol::igual_declividade(decl(&p, 1050.0), -0.01));
        assert!(p.curvas().is_empty());
        assert!(tol::igual_comprimento(p.estaca_inicial().0, 1000.0));
        assert!(tol::igual_comprimento(p.estaca_final().0, 1200.0));
        assert_eq!(p.pivs().len(), 2);
    }

    #[test]
    fn fora_do_perfil_e_none() {
        let p = perfil_com_curva();
        assert!(p.cota(Estaca(-1.0)).is_none());
        assert!(p.cota(Estaca(201.0)).is_none());
        assert!(p.declividade(Estaca(-1.0)).is_none());
        assert!(p.declividade(Estaca(201.0)).is_none());
        assert!(p.cota(Estaca(f64::NAN)).is_none());
        // Folga nas pontas.
        assert!(p.cota(Estaca(-tol::COMPRIMENTO / 2.0)).is_some());
        assert!(p.cota(Estaca(200.0 + tol::COMPRIMENTO / 2.0)).is_some());
    }

    #[test]
    fn parabola_cota_e_vertice_calculados_a_mao() {
        let p = perfil_com_curva();
        // Fora da curva: rampa de +10%.
        assert!(tol::igual_comprimento(cota(&p, 50.0), 105.0));
        // PCV (estaca 80): 110 - 0,1·20 = 108. PTV (estaca 120): 110 - 0,05·20 = 109.
        assert!(tol::igual_comprimento(cota(&p, 80.0), 108.0));
        assert!(tol::igual_comprimento(cota(&p, 120.0), 109.0));
        // No PIV: 110 + (g2 - g1)·L/8 = 110 - 0,15·40/8 = 109,25.
        assert!(tol::igual_comprimento(cota(&p, 100.0), 109.25));
        // Vértice (declividade nula) em x = g1·L/(g1 - g2) = 26,667 desde o PCV.
        let ev = 80.0 + 0.1 * 40.0 / 0.15;
        assert!(tol::igual_declividade(decl(&p, ev), 0.0));
        // Cota do vértice: 108 + 0,1·x - 0,15/(2·40)·x² = 109,3333.
        assert!(tol::igual_comprimento(cota(&p, ev), 109.0 + 1.0 / 3.0));
        // Depois da curva: -5%.
        assert!(tol::igual_comprimento(cota(&p, 160.0), 107.0));
        assert!(tol::igual_comprimento(cota(&p, 200.0), 105.0));
        // A curva foi registrada.
        assert_eq!(p.curvas().len(), 1);
        let c = p.curvas()[0];
        assert!(tol::igual_comprimento(c.pcv().0, 80.0));
        assert!(tol::igual_comprimento(c.ptv().0, 120.0));
        assert!(tol::igual_comprimento(c.piv().0, 100.0));
        assert!(tol::igual_comprimento(c.comprimento(), 40.0));
    }

    #[test]
    fn declividade_antes_dentro_e_depois_da_curva() {
        let p = perfil_com_curva();
        assert!(tol::igual_declividade(decl(&p, 30.0), 0.10));
        assert!(tol::igual_declividade(decl(&p, 79.9), 0.10));
        assert!(tol::igual_declividade(decl(&p, 80.0), 0.10));
        // No PIV: média das rampas.
        assert!(tol::igual_declividade(decl(&p, 100.0), 0.025));
        assert!(tol::igual_declividade(decl(&p, 90.0), 0.0625));
        assert!(tol::igual_declividade(decl(&p, 120.0), -0.05));
        assert!(tol::igual_declividade(decl(&p, 150.0), -0.05));
    }

    #[test]
    fn curva_nula_e_sem_curva() {
        let p = PerfilProjeto::novo(vec![
            piv(0.0, 100.0, Some(0.0)),
            piv(100.0, 110.0, Some(0.0)),
            piv(200.0, 105.0, None),
        ])
        .unwrap();
        assert!(p.curvas().is_empty());
        assert!(tol::igual_comprimento(cota(&p, 100.0), 110.0));
    }

    #[test]
    fn curvas_encostadas_sao_aceitas() {
        // PTV do PIV 100 (estaca 120) = PCV do PIV 140 (estaca 120).
        let p = PerfilProjeto::novo(vec![
            piv(0.0, 100.0, None),
            piv(100.0, 110.0, Some(40.0)),
            piv(140.0, 108.0, Some(40.0)),
            piv(300.0, 120.0, None),
        ]);
        assert!(p.is_ok());
    }

    #[test]
    fn erro_parabolas_sobrepostas() {
        let r = PerfilProjeto::novo(vec![
            piv(0.0, 100.0, None),
            piv(100.0, 110.0, Some(60.0)),
            piv(130.0, 108.0, Some(60.0)),
            piv(300.0, 120.0, None),
        ]);
        assert_eq!(
            erro(r),
            Some(ErroCivil::EntradaInvalida(
                Invalida::CurvaVerticalSobreposta
            ))
        );
    }

    #[test]
    fn erro_parabola_passa_do_piv_vizinho_ou_das_pontas() {
        let sobreposta = Some(ErroCivil::EntradaInvalida(
            Invalida::CurvaVerticalSobreposta,
        ));
        // Curva de 250 m no PIV 100: o PCV cai antes do primeiro PIV.
        let r = PerfilProjeto::novo(vec![
            piv(0.0, 100.0, None),
            piv(100.0, 110.0, Some(250.0)),
            piv(300.0, 120.0, None),
        ]);
        assert_eq!(erro(r), sobreposta);
        // Curva no primeiro e no último PIV.
        let r = PerfilProjeto::novo(vec![piv(0.0, 100.0, Some(10.0)), piv(100.0, 110.0, None)]);
        assert_eq!(erro(r), sobreposta);
        let r = PerfilProjeto::novo(vec![piv(0.0, 100.0, None), piv(100.0, 110.0, Some(10.0))]);
        assert_eq!(erro(r), sobreposta);
    }

    #[test]
    fn erro_estacas_nao_crescentes() {
        let nc = Some(ErroCivil::EntradaInvalida(Invalida::EstacasNaoCrescentes));
        let r = PerfilProjeto::novo(vec![piv(100.0, 1.0, None), piv(50.0, 2.0, None)]);
        assert_eq!(erro(r), nc);
        let r = PerfilProjeto::novo(vec![piv(100.0, 1.0, None), piv(100.0, 2.0, None)]);
        assert_eq!(erro(r), nc);
        let r = PerfilProjeto::novo(vec![
            piv(0.0, 1.0, None),
            piv(100.0, 2.0, None),
            piv(90.0, 3.0, None),
        ]);
        assert_eq!(erro(r), nc);
        let r = PerfilProjeto::novo(vec![
            piv(0.0, 1.0, None),
            piv(tol::COMPRIMENTO / 2.0, 2.0, None),
        ]);
        assert_eq!(erro(r), nc);
    }

    #[test]
    fn erro_poucos_pivs_e_nao_finito() {
        assert_eq!(
            erro(PerfilProjeto::novo(vec![])),
            Some(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes))
        );
        assert_eq!(
            erro(PerfilProjeto::novo(vec![piv(0.0, 1.0, None)])),
            Some(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes))
        );
        assert_eq!(
            erro(PerfilProjeto::novo(vec![
                piv(0.0, f64::NAN, None),
                piv(10.0, 1.0, None)
            ])),
            Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento
            )))
        );
        assert_eq!(
            erro(PerfilProjeto::novo(vec![
                piv(f64::INFINITY, 0.0, None),
                piv(10.0, 1.0, None)
            ])),
            Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Estaca
            )))
        );
        assert_eq!(
            erro(PerfilProjeto::novo(vec![
                piv(0.0, 0.0, None),
                piv(10.0, 1.0, Some(f64::NAN)),
                piv(20.0, 1.0, None)
            ])),
            Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento
            )))
        );
        assert_eq!(
            erro(PerfilProjeto::novo(vec![
                piv(0.0, 0.0, None),
                piv(10.0, 1.0, Some(-4.0)),
                piv(20.0, 1.0, None)
            ])),
            Some(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento
            )))
        );
    }

    #[test]
    fn declividade_no_piv_sem_curva_e_a_rampa_seguinte() {
        // Rampas +10% (0..100), -5% (100..200), +2% (200..300); PIVs 100 e 200 sem curva.
        let p = PerfilProjeto::novo(vec![
            piv(0.0, 100.0, None),
            piv(100.0, 110.0, None),
            piv(200.0, 105.0, None),
            piv(300.0, 107.0, None),
        ])
        .unwrap();
        // Primeiro PIV: primeira rampa.
        assert!(tol::igual_declividade(decl(&p, 0.0), 0.10));
        // PIV intermediário sem curva: rampa seguinte (como o azimute do eixo).
        assert!(tol::igual_declividade(decl(&p, 100.0), -0.05));
        assert!(tol::igual_declividade(decl(&p, 200.0), 0.02));
        // Imediatamente antes: rampa anterior.
        assert!(tol::igual_declividade(decl(&p, 99.9), 0.10));
        assert!(tol::igual_declividade(decl(&p, 199.9), -0.05));
        // Último PIV: rampa anterior.
        assert!(tol::igual_declividade(decl(&p, 300.0), 0.02));
        // A cota continua contínua nos PIVs.
        assert!(tol::igual_comprimento(cota(&p, 100.0), 110.0));
        assert!(tol::igual_comprimento(cota(&p, 200.0), 105.0));
        assert!(tol::igual_comprimento(cota(&p, 300.0), 107.0));
    }

    #[test]
    fn erro_rampa_ou_cota_que_estoura() {
        let faixa_decl = Some(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Declividade,
        )));
        // Cotas finitas cuja diferença estoura: rampa infinita.
        let r = PerfilProjeto::novo(vec![piv(0.0, -1e308, None), piv(1.0, 1e308, None)]);
        assert_eq!(erro(r), faixa_decl);
        // Rampa finita enorme, mas rampa × comprimento da curva estoura.
        let r = PerfilProjeto::novo(vec![
            piv(0.0, 0.0, None),
            piv(1e11, 1.7e308, Some(1.9e11)),
            piv(3e11, 1.7e308, None),
        ]);
        assert_eq!(erro(r), faixa_decl);
        // Diferença de estacas que estoura.
        let r = PerfilProjeto::novo(vec![piv(-1e308, 0.0, None), piv(1e308, 1.0, None)]);
        assert_eq!(
            erro(r),
            Some(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Estaca
            )))
        );
        // Perfil normal continua valendo e devolve valores finitos.
        let p = perfil_com_curva();
        assert!(p.cota(Estaca(100.0)).is_some_and(f64::is_finite));
    }
}

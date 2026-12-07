//! Arquivo LandXML mínimo, escrito à mão, usado por vários testes.
#![allow(dead_code)]

use civil_base::{Ponto2, tol};

/// Namespace do LandXML 1.2.
pub const NS_12: &str = r#"xmlns="http://www.landxml.org/schema/LandXML-1.2""#;
/// Namespace do LandXML 1.1.
pub const NS_11: &str = r#"xmlns="http://www.landxml.org/schema/LandXML-1.1""#;
/// Sem namespace.
pub const SEM_NS: &str = "";

/// Raio dos dois arcos, em metros.
pub const RAIO: f64 = 20.0;
/// Comprimento de cada eixo: reta de 50 m e quarto de circunferência de raio 20 m.
pub fn comprimento_eixo() -> f64 {
    50.0 + std::f64::consts::FRAC_PI_2 * RAIO
}

/// Arquivo mínimo com origem do desenho no ponto (norte `n0`, leste `e0`).
///
/// - Superfície "TOPO": quadrado de 10 m (x = leste, y = norte) com 2 triângulos visíveis
///   (`1 2 3` e `1 3 4`) e uma face invisível (`i="1"`). Triângulo 1: z = 100 + x + y;
///   triângulo 2: z = 100 - x + 3 y.
/// - Alinhamento "Eixo CW" (`staStart` 1000): reta de 50 m para leste e arco horário de
///   90 graus, raio 20 m, para o sul. Perfil "Greide": PVI 1000/100, ParaCurve de 20 m
///   em 1040/104, PVI 1080/98. `ProfSurf` "Terreno" para o sumário.
/// - Alinhamento "Eixo CCW" (sem `staStart`): reta e arco anti-horário, para o norte.
pub fn minimo(ns: &str, n0: f64, e0: f64) -> String {
    let p = |dn: f64, de: f64, z: f64| format!("{} {} {}", n0 + dn, e0 + de, z);
    let q = |dn: f64, de: f64| format!("{} {}", n0 + dn, e0 + de);
    format!(
        r#"<?xml version="1.0"?>
<LandXML {ns} version="1.2">
<Units><Metric areaUnit="squareMeter" linearUnit="meter" volumeUnit="cubicMeter"/></Units>
<Surfaces>
<Surface name="TOPO"><Definition surfType="TIN"><Pnts>
<P id="1">{p1}</P>
<P id="2">{p2}</P>
<P id="3">{p3}</P>
<P id="4">{p4}</P>
</Pnts><Faces>
<F>1 2 3</F>
<F>1 3 4</F>
<F i="1">1 2 4</F>
</Faces></Definition></Surface>
</Surfaces>
<Alignments>
<Alignment name="Eixo CW" length="81.4" staStart="1000"><CoordGeom>
<Line length="50"><Start>{a0}</Start><End>{a1}</End></Line>
<Curve rot="cw" radius="20" length="31.4"><Start>{a1}</Start><Center>{ac}</Center><End>{a2}</End></Curve>
</CoordGeom><Profile name="Perfis">
<ProfSurf name="Terreno"><PntList2D>1000 100 1080 101</PntList2D></ProfSurf>
<ProfAlign name="Greide"><PVI>1000 100</PVI><ParaCurve length="20">1040 104</ParaCurve><PVI>1080 98</PVI></ProfAlign>
</Profile></Alignment>
<Alignment name="Eixo CCW"><CoordGeom>
<Line><Start>{a0}</Start><End>{a1}</End></Line>
<Curve rot="ccw"><Start>{a1}</Start><Center>{bc}</Center><End>{b2}</End></Curve>
</CoordGeom></Alignment>
</Alignments>
</LandXML>
"#,
        p1 = p(0.0, 0.0, 100.0),
        p2 = p(0.0, 10.0, 110.0),
        p3 = p(10.0, 10.0, 120.0),
        p4 = p(10.0, 0.0, 130.0),
        a0 = q(0.0, 0.0),
        a1 = q(0.0, 50.0),
        ac = q(-20.0, 50.0),
        a2 = q(-20.0, 70.0),
        bc = q(20.0, 50.0),
        b2 = q(20.0, 70.0),
    )
}

/// Compara dois comprimentos com a tolerância de comprimento, com mensagem.
pub fn confere(a: f64, b: f64, o_que: &str) {
    assert!(tol::igual_comprimento(a, b), "{o_que}: {a} difere de {b}");
}

/// Compara dois pontos com a tolerância de comprimento.
pub fn confere_ponto(p: Ponto2, x: f64, y: f64, o_que: &str) {
    confere(p.x, x, &format!("{o_que} (x)"));
    confere(p.y, y, &format!("{o_que} (y)"));
}

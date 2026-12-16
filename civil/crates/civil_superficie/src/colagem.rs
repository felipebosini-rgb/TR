//! Colagem de uma superfície sobre outra (o Paste Surface do Civil 3D): a superfície de
//! escavação é colada sobre o terreno, e o resultado é a TIN do terreno final.
//!
//! # Regra
//!
//! Dentro da planta de `sobre` e na borda vale `sobre`; fora dela, `base`. Cada triângulo da
//! base que toca a planta de `sobre` é recortado em planta (os pedaços fora de `sobre` viram
//! leque de triângulos); os triângulos de `sobre` entram sem mudança. Todo vértice que sai da
//! colagem, em pedaço recortado ou em triângulo intacto da base, recebe a cota da superfície
//! colada se ela tem o ponto (dentro, na borda, ou a até `tol::COMPRIMENTO` dela); senão, a da
//! base naquele ponto. Assim, como no Paste Surface do Civil 3D, a borda da escavação fica com a
//! cota da escavação, e os pedaços da base em volta ligam o terreno a essa borda: perto da borda,
//! o terreno final não é mais o terreno original, só nos triângulos da base que foram recortados
//! ou que tocam a borda. Fora dessa faixa, o terreno não muda nem um ulp.
//!
//! # Borda
//!
//! Na borda da escavação, o terreno pode estar em cota diferente da escavação (onde ela não
//! acompanha o terreno, entre estacas e nas pontas do canal). Os vértices de recorte sobre a
//! borda recebem a cota da escavação; a colagem conta os que trocaram uma cota diferente por
//! mais de [`civil_base::tol::COMPRIMENTO`] (`AvisosColagem::pontos_ajustados_na_borda`).
//!
//! # Origem
//!
//! O cálculo é feito na origem de `sobre`: `base` é convertida para ela pela coordenada global
//! (`Tin::na_origem`, sem cópia se a origem for a mesma). O resultado fica na origem de `sobre`.
//!
//! # Custo
//!
//! Para cada triângulo da base, os candidatos vêm do índice em grade de `sobre`; o trabalho é
//! proporcional aos pares que se tocam em planta. A checagem de sobreposição de `sobre` antes
//! do recorte é par a par, pelo mesmo índice.
//!
//! # Limitações
//!
//! - (a) Pontos quase coincidentes: a sopa de recortes é soldada na malha refeita (ver
//!   `malha.rs`): pontos a até `tol::SOLDA_PLANTA` (1e-7 m) em planta viram um só, com a cota do de
//!   menor índice (o primeiro que chegou na sopa).
//! - (b) Pedaços de recorte com área em planta até `tol::AREA` ficam de fora (contados em
//!   `pedacos_descartados` quando positivos). O furo que um pedaço desses deixa é fechado e
//!   preenchido pela malha refeita, se a área dele ficar abaixo de `tol::AREA_FURO`.
//!
//! # Malha refeita
//!
//! Depois do recorte, a sopa é refeita como malha conforme ([`crate::malha`]): solda a
//! `tol::SOLDA_PLANTA`, quebra em toda aresta da sopa, parte as quebras pelos vértices a até
//! `tol::SOLDA_PLANTA` delas e faz a triangulação de Delaunay com restrições (spade). Junção em T
//! vira vértice na quebra; vértice de cruzamento vira vértice novo, com a cota da sopa. A CDT só
//! acrescenta arestas dentro dos triângulos da sopa, então regiões planas não são refeitas. A
//! `Tin` resultante passa na regra sem borda (pontos de mesma planta, forma, orientação, aresta
//! dirigida única). O preenchimento da borda, que a base também confere, não é garantido pelo
//! módulo: ver o risco residual em `malha.rs`. `juncoes_restantes` é zero.
//!
//! Sem degrau na colagem: a malha é refeita com `degrau = false`, e a junção em T fica com a cota
//! que a própria quebra tem. O degrau (a aresta que chegou antes na sopa manda) é só da envoltória
//! (`envoltoria_inferior`): na colagem a cota da borda da escavação já vem de `cotar`, e um degrau
//! aqui mudaria vértices do terreno fora da escavação (achado 1 da revisão Opus 1: C2, até 1,14 m).

use std::collections::HashSet;

use civil_base::{ErroCivil, Origem, Ponto2, Ponto3, tol};

use crate::Superficie;
use crate::integracao::{area_poligono, caixa, recortar, se_sobrepoe};
use crate::malha::{AvisosMalha, refazer_malha};
use crate::tin::{AvisosTin, Tin, cota_no_triangulo};

/// O que a colagem cortou, descartou e encontrou.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AvisosColagem {
    /// Triângulos da base que tocam a superfície colada e foram recortados.
    pub triangulos_cortados: usize,
    /// Pedaços de recorte com área em planta até `tol::AREA`, descartados.
    pub pedacos_descartados: usize,
    /// Vértices de recorte da base sobre a borda da superfície colada cuja cota foi trocada pela
    /// dela, com diferença acima de `tol::COMPRIMENTO`; aproximado.
    pub pontos_ajustados_na_borda: usize,
    /// Pontos inseridos nas quebras da malha (partição das junções em T) mais os vértices de
    /// cruzamento criados ao refazer a malha (`malha.rs`).
    pub juncoes_resolvidas: usize,
    /// Junções que ficam na malha colada: zero, porque a malha refeita é conforme por construção.
    /// Campo mantido para as exportações, que avisam quando é diferente de zero.
    pub juncoes_restantes: usize,
    /// Avisos da montagem da TIN final.
    pub tin: AvisosTin,
}

/// Cola `sobre` em `base` (o Paste Surface do Civil 3D): dentro da planta de `sobre` vale
/// `sobre`; fora, `base`. O resultado fica na origem de `sobre`.
///
/// Erros:
/// - [`ErroCivil::AreaInconsistente`] se `sobre` tiver triângulos que se sobrepõem em planta;
/// - `EntradaInvalida` (comprimento) se a conversão de origem ou o índice de face não couberem.
pub fn colar(base: &Tin, sobre: &Tin) -> Result<(Tin, AvisosColagem), ErroCivil> {
    let origem = sobre.origem();
    let base = base.na_origem(origem)?;
    if se_sobrepoe(sobre, None) {
        return Err(ErroCivil::AreaInconsistente);
    }
    let mut avisos = AvisosColagem::default();
    let mut ajustados: HashSet<(u64, u64)> = HashSet::new();
    let mut tri: Vec<[Ponto3; 3]> = sobre.lista_de_triangulos().to_vec();
    for t in base.lista_de_triangulos() {
        let [a, b, c] = *t;
        let vertices = [a.xy(), b.xy(), c.xy()];
        let candidatos = caixa(&vertices)
            .map(|cx| sobre.grade().candidatos_retangulo(&cx))
            .unwrap_or_default();
        if candidatos.is_empty() {
            tri.push(cotar_triangulo(t, sobre, &mut ajustados));
            continue;
        }
        let mut pecas: Vec<Vec<Ponto2>> = vec![vertices.to_vec()];
        for k in candidatos {
            let Some(s) = sobre.triangulo(k) else {
                continue;
            };
            let mut proximas = Vec::new();
            for peca in &pecas {
                proximas.extend(subtrair(peca, s, &mut avisos.pedacos_descartados));
            }
            pecas = proximas;
        }
        if intacto(&pecas, &vertices) {
            tri.push(cotar_triangulo(t, sobre, &mut ajustados));
            continue;
        }
        avisos.triangulos_cortados += 1;
        for peca in &pecas {
            let Some(&p0) = peca.first() else {
                continue;
            };
            let resto = peca.get(1..).unwrap_or(&[]);
            for par in resto.windows(2) {
                if let [pi, pj] = par {
                    tri.push([
                        cotar(t, sobre, p0, &mut ajustados),
                        cotar(t, sobre, *pi, &mut ajustados),
                        cotar(t, sobre, *pj, &mut ajustados),
                    ]);
                }
            }
        }
    }
    avisos.pontos_ajustados_na_borda = ajustados.len();
    let (tin, av_tin, av_malha) = soldar_e_conformar(origem, &tri, false)?;
    avisos.juncoes_resolvidas = av_malha.quebras_partidas + av_malha.vertices_de_cruzamento;
    avisos.juncoes_restantes = 0;
    avisos.tin = av_tin;
    Ok((tin, avisos))
}

/// Malha conforme de uma sopa de triângulos (o corredor de escavação): refaz a malha com
/// `soldar_e_conformar`, sem o degrau da envoltória, e devolve a [`Tin`] com os avisos de
/// descarte. A carga comum ([`Tin::de_triangulos`]) recusa dois pontos na mesma planta e a malha
/// não conforme (junção em T); as estacas extras do corredor deixam pontos a 1e-10 m, então a
/// sopa passa por aqui.
///
/// Os triângulos `tri` devem estar em coordenada local relativa a `origem`, que é a origem da TIN.
/// A malha pode ter faixas de 1 mm (gradiente até ~8e5) e triângulos abaixo de `tol::AREA`, que o
/// leitor de LandXML do civil descarta (`Tin::de_triangulos`, área < `tol::AREA`); a base aceita,
/// pela regra relativa. Quem reimporta a superfície pelo civil perde esses triângulos.
/// Erros: os de `soldar_e_conformar` (vértice não finito, sopa vazia ou degenerada).
pub fn tin_conforme(origem: Origem, tri: &[[Ponto3; 3]]) -> Result<(Tin, AvisosTin), ErroCivil> {
    let (tin, avisos, _malha) = soldar_e_conformar(origem, tri, false)?;
    Ok((tin, avisos))
}

/// Refaz a malha da sopa (`malha::refazer_malha`) e a devolve como [`Tin`], com os avisos da malha
/// para quem monta os contadores. Os contadores que a exportação lê são calculados por quem chama:
/// `juncoes_resolvidas` são as quebras partidas mais os vértices de cruzamento; `juncoes_restantes`
/// é zero (a malha é conforme por construção); `triangulos_degenerados` são as faces descartadas por
/// forma, incluindo as que a volta da âncora deixou horárias ou finas demais.
///
/// `degrau`: repassado a `refazer_malha` (só a envoltória o liga; ver o cabeçalho do módulo).
///
/// Os triângulos de entrada `tri` devem estar em coordenada local relativa a `origem`.
/// Devolve `(tin, avisos_tin, avisos_malha)`.
pub(crate) fn soldar_e_conformar(
    origem: Origem,
    tri: &[[Ponto3; 3]],
    degrau: bool,
) -> Result<(Tin, AvisosTin, AvisosMalha), ErroCivil> {
    let (tin, av) = refazer_malha(origem, tri, degrau)?;
    let avisos = AvisosTin {
        triangulos_degenerados: av.faces_degeneradas,
        ..AvisosTin::default()
    };
    Ok((tin, avisos, av))
}

/// Zero negativo vira zero (para a chave da solda e dos ajustes na borda).
fn sem_zero(v: f64) -> f64 {
    if v.abs() > 0.0 { v } else { 0.0 }
}

/// Indica se a lista de pedaços é o próprio triângulo da base, bit a bit, sem corte.
fn intacto(pecas: &[Vec<Ponto2>], vertices: &[Ponto2; 3]) -> bool {
    match pecas {
        [unica] => {
            unica.len() == 3
                && unica
                    .iter()
                    .zip(vertices)
                    .all(|(p, q)| p.x.to_bits() == q.x.to_bits() && p.y.to_bits() == q.y.to_bits())
        }
        _ => false,
    }
}

/// Todo vértice que sai da colagem (pedaço recortado ou triângulo intacto) passa por aqui: a
/// cota é a da superfície colada, se ela tem o ponto; senão, a da base.
fn cotar_triangulo(
    t: &[Ponto3; 3],
    sobre: &Tin,
    ajustados: &mut HashSet<(u64, u64)>,
) -> [Ponto3; 3] {
    let [a, b, c] = *t;
    [
        cotar(t, sobre, a.xy(), ajustados),
        cotar(t, sobre, b.xy(), ajustados),
        cotar(t, sobre, c.xy(), ajustados),
    ]
}

/// Cota de um vértice de pedaço: a da superfície colada, se ela tem o ponto (dentro, na borda
/// ou a até `tol::COMPRIMENTO` dela); senão, a da base no ponto. Conta o ajuste na borda se a
/// cota da colada difere da base além de `tol::COMPRIMENTO`.
fn cotar(t: &[Ponto3; 3], sobre: &Tin, q: Ponto2, ajustados: &mut HashSet<(u64, u64)>) -> Ponto3 {
    let zb = cota_da_base(t, q);
    let z = match sobre.cota(q) {
        Some(zs) => {
            if (zs - zb).abs() > tol::COMPRIMENTO {
                ajustados.insert((sem_zero(q.x).to_bits(), sem_zero(q.y).to_bits()));
            }
            zs
        }
        None => zb,
    };
    Ponto3::novo(q.x, q.y, z)
}

/// Cota da base em `q`: a própria cota do vértice de `t` quando `q` é um deles (bit a bit),
/// para que o mesmo ponto de planta tenha a mesma cota em todos os triângulos; senão, a do
/// plano de `t` (`cota_no_triangulo`).
fn cota_da_base(t: &[Ponto3; 3], q: Ponto2) -> f64 {
    t.iter()
        .find(|v| v.x.to_bits() == q.x.to_bits() && v.y.to_bits() == q.y.to_bits())
        .map_or_else(|| cota_no_triangulo(t, q), |v| v.z)
}

/// Diferença `poli` menos o triângulo anti-horário `s`, em pedaços convexos anti-horários.
/// Sem interseção de área positiva com `s`, devolve `poli` sem mudança. Pedaços com área
/// até `tol::AREA` são descartados e contados em `descartados`.
fn subtrair(poli: &[Ponto2], s: &[Ponto3; 3], descartados: &mut usize) -> Vec<Vec<Ponto2>> {
    let [a, b, c] = *s;
    let arestas = [(a.xy(), b.xy()), (b.xy(), c.xy()), (c.xy(), a.xy())];
    let mut dentro = poli.to_vec();
    for (u, v) in arestas {
        let e = v - u;
        dentro = recortar(&dentro, |p| e.vetorial(p - u));
    }
    if dentro.len() < 3 || area_poligono(&dentro) <= 0.0 {
        return vec![poli.to_vec()];
    }
    let mut resto = poli.to_vec();
    let mut saida = Vec::new();
    for (u, v) in arestas {
        let e = v - u;
        // lado de fora da aresta
        let fora = recortar(&resto, |p| -e.vetorial(p - u));
        if fora.len() >= 3 {
            let area = area_poligono(&fora);
            if area > tol::AREA {
                saida.push(fora);
            } else if area > 0.0 {
                *descartados += 1;
            }
        }
        // lado de dentro da aresta: o que sobra fica dentro de `s` e sai
        resto = recortar(&resto, |p| e.vetorial(p - u));
        if resto.len() < 3 || area_poligono(&resto) <= tol::AREA {
            break;
        }
    }
    saida
}

//! `TRS_BARRA` no contorno (Etapa 6B, Parte 3B2): a polilinha fechada que o usuário clicou vira o encosto da barra.
//!
//! Funções puras, sem `HostApi`. [`contorno_cm`] lê a entidade clicada (só `LwPolyline` fechada, lados retos);
//! [`lancar`] escolhe os lados pelo clique, encosta a barra com o cobrimento e devolve a receita, a pose no plano
//! (`+Z` = elevação da polilinha) e a folga, que só avisa. [`lancar_vertical`] faz a mesma conta, mas para um corte
//! vertical: o contorno é rebatido em XY, e a referência ([`Referencia`]) leva o plano para a posição real em 3D
//! (Parte 3C). A conta é da biblioteca (`aco_lista::encosto` e `aco_lista::conjunto`); o desenho e a janela ficam
//! em `barra.rs`.

use aco_lista::conjunto::referencial_do_encosto;
use aco_lista::encosto::{
    Encosto, ErroEncosto, FormatoClique, PedidoEncosto, Ponta, encostar, escolher_lados,
    folga_minima_cm,
};
use aco_lista::formato::{self, Receita, UsoDobra};
use civil_base::{Ponto2, tol};
use ocs_plugin_api::host::EntityType;

use crate::barra::{
    EIXO_X, EIXO_Y, Escolhas, Formato, cota_texto, gancho, ganchos_de, mensagem_erro,
};
use crate::conjunto_dwg::PASSO_GRAUS;
use crate::conjunto_janela::LadosEscolhidos;

/// Metros para centímetros: a biblioteca de encosto trabalha em cm.
const CM_POR_M: f64 = 100.0;

const LADOS_MUDOU: &str = "TRS_BARRA: o contorno mudou de número de lados desde o lançamento; apague o conjunto e lance de novo";
const NAO_POLILINHA: &str = "TRS_BARRA: o objeto clicado não é uma polilinha fechada";
const POLILINHA_2D: &str =
    "TRS_BARRA: polilinha 2D antiga não é aceita; converta para polilinha leve (LWPOLYLINE)";
const CONTORNO_ARCO: &str = "TRS_BARRA: contorno com arco ainda não é aceito (só lados retos)";
const CONTORNO_NORMAL: &str =
    "TRS_BARRA: o contorno tem de estar no plano XY do desenho (normal +Z)";
const PONTOS_COINCIDEM: &str = "TRS_BARRA: os pontos A e B da linha de corte coincidem";
const REFERENCIA_INVALIDA: &str = "TRS_BARRA: ponto de referência inválido";

/// O que sai do contorno e do clique: a receita e a pose (`origem_m`, eixos em 3D, em metros) e a folga.
#[derive(Debug, Clone)]
pub(crate) struct Lancamento {
    /// Receita do formato, com as cotas que a biblioteca calculou (em cm).
    pub receita: Receita,
    /// Uso da dobra: estribo só no formato Estribo.
    pub uso: UsoDobra,
    /// Ponto 3D (m) da origem do plano do formato: o `G` do contorno com z = elevação da polilinha.
    pub origem_m: [f64; 3],
    /// Direção 3D do 1º lado.
    pub eixo_x: [f64; 3],
    /// Direção 3D da esquerda do 1º lado.
    pub eixo_y: [f64; 3],
    /// Comprimento do eixo da barra, em cm (o mesmo cálculo do `TRS_BARRA` por cotas).
    pub comprimento_cm: f64,
    /// Menor folga do eixo à borda do contorno, em cm; `None` se a barra encosta ou sai do contorno.
    pub folga_cm: Option<f64>,
    /// Cotas externas da receita, em cm (as que a mensagem mostra).
    pub cotas: Vec<f64>,
    /// Lados usados: os que o clique escolheu, ou os guardados (a edição). É o que a janela grava.
    pub lados: LadosEscolhidos,
}

/// Contorno (em cm) e elevação (m) de um objeto clicado. Só `LwPolyline` fechada, com lados retos (todo bulge
/// de módulo até `tol::ANGULO`) e normal +Z: a barra é desenhada no plano XY do desenho, e uma polilinha com
/// outra normal (OCS de um DWG do AutoCAD, por exemplo) sairia no lugar errado. A polilinha 2D antiga fechada
/// tem mensagem própria.
pub(crate) fn contorno_cm(entidade: &EntityType) -> Result<(Vec<Ponto2>, f64), String> {
    let linha = match entidade {
        EntityType::LwPolyline(linha) => linha,
        EntityType::Polyline2D(antiga) if antiga.is_closed() => {
            return Err(POLILINHA_2D.to_owned());
        }
        _ => return Err(NAO_POLILINHA.to_owned()),
    };
    if !linha.is_closed {
        return Err(NAO_POLILINHA.to_owned());
    }
    let normal = linha.normal;
    if normal.x.abs() > tol::HV || normal.y.abs() > tol::HV || normal.z <= 0.0 {
        return Err(CONTORNO_NORMAL.to_owned());
    }
    if linha.vertices.iter().any(|v| v.bulge.abs() > tol::ANGULO) {
        return Err(CONTORNO_ARCO.to_owned());
    }
    let pontos = linha
        .vertices
        .iter()
        .map(|v| Ponto2::novo(v.location.x * CM_POR_M, v.location.y * CM_POR_M))
        .collect();
    Ok((pontos, linha.elevation))
}

/// Referência do corte vertical: liga o desenho do corte à posição real. `r` é o ponto R no desenho (m), `a` o lugar
/// real de R na planta (m), `u` a direção unitária real do +X do desenho (A→B, no plano XY) e `cota_m` a cota real
/// de R. Só o XY de R, A e B entra; o z dos pontos é ignorado.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Referencia {
    /// Ponto R do desenho do corte (m, x e y).
    pub r: [f64; 2],
    /// Lugar real de R na planta (m, x e y).
    pub a: [f64; 2],
    /// Direção real unitária do +X do desenho do corte, no plano XY.
    pub u: [f64; 2],
    /// Cota real de R (m): o campo «cota» da janela.
    pub cota_m: f64,
}

/// Referência a partir dos três pontos digitados (m) e da cota de R (m).
///
/// # Erros
/// Coordenada não finita: «ponto de referência inválido». A e B no mesmo lugar (em XY): «os pontos A e B da linha
/// de corte coincidem».
pub(crate) fn referencia_de(
    r: [f64; 3],
    a: [f64; 3],
    b: [f64; 3],
    cota_m: f64,
) -> Result<Referencia, String> {
    let finitos = r
        .iter()
        .chain(a.iter())
        .chain(b.iter())
        .all(|v| v.is_finite())
        && cota_m.is_finite();
    if !finitos {
        return Err(REFERENCIA_INVALIDA.to_owned());
    }
    let [ax, ay, _] = a;
    let [bx, by, _] = b;
    let (dx, dy) = (bx - ax, by - ay);
    let comprimento = dx.hypot(dy);
    if comprimento <= tol::COMPRIMENTO {
        return Err(PONTOS_COINCIDEM.to_owned());
    }
    let [rx, ry, _] = r;
    Ok(Referencia {
        r: [rx, ry],
        a: [ax, ay],
        u: [dx / comprimento, dy / comprimento],
        cota_m,
    })
}

/// Lançamento da barra no contorno: `clique_m` é o ponto clicado no lado (m, plano do desenho). Com `lados` `None`, os
/// lados saem do clique (lançamento novo). Com `Some`, usa esses lados e o clique não é lido (edição).
///
/// # Erros
/// Mensagens com prefixo «TRS_BARRA: » (contorno, lados, encaixe e formato).
pub(crate) fn lancar(
    contorno_cm: &[Ponto2],
    elevacao_m: f64,
    clique_m: [f64; 2],
    e: &Escolhas,
    lados: Option<LadosEscolhidos>,
) -> Result<Lancamento, String> {
    let [x, y] = clique_m;
    let medidas = medidas_do_encosto(
        contorno_cm,
        Ponto2::novo(x * CM_POR_M, y * CM_POR_M),
        e,
        lados,
    )?;
    let (origem_m, eixo_x, eixo_y) =
        referencial_do_encosto(&medidas.encosto, [0.0, 0.0, elevacao_m], EIXO_X, EIXO_Y);
    Ok(lancamento_de(medidas, e, origem_m, eixo_x, eixo_y))
}

/// Lançamento da barra num corte vertical (Parte 3C): o contorno é o desenho do corte, rebatido em XY, e a barra vai
/// para a posição real. `contorno_cm_abs` são os vértices em cm como `contorno_cm` os devolve; `clique_m` é o
/// clique no lado (m). A elevação da polilinha é ignorada aqui. `lados` como em [`lancar`].
///
/// O plano do formato parte de `A + L·esq` com cota `rf.cota_m` (`esq` é a esquerda de A→B, `L` a peça em m, 0 sem
/// peça), com `U = u` no XY e `V = +Z`. O conjunto repete em `U × V`, que é a direita de A→B: partindo da face de
/// trás (a `L` para a esquerda), as barras ocupam a peça entre a linha de corte e `L` à esquerda.
///
/// # Erros
/// As do `lancar` (contorno, lados, encaixe e formato), com o contorno e o clique já relativos a R.
pub(crate) fn lancar_vertical(
    contorno_cm_abs: &[Ponto2],
    clique_m: [f64; 2],
    e: &Escolhas,
    rf: &Referencia,
    lados: Option<LadosEscolhidos>,
) -> Result<Lancamento, String> {
    let [rx, ry] = rf.r;
    let (r_x_cm, r_y_cm) = (rx * CM_POR_M, ry * CM_POR_M);
    let relativo_a_r = |p: Ponto2| Ponto2::novo(p.x - r_x_cm, p.y - r_y_cm);
    let contorno: Vec<Ponto2> = contorno_cm_abs.iter().copied().map(relativo_a_r).collect();
    let [cx, cy] = clique_m;
    let clique = relativo_a_r(Ponto2::novo(cx * CM_POR_M, cy * CM_POR_M));
    let medidas = medidas_do_encosto(&contorno, clique, e, lados)?;
    let [ux, uy] = rf.u;
    let [ax, ay] = rf.a;
    let comprimento_peca_m = e.peca.map_or(0.0, |p| p.peca_m);
    // esq = (−u.y; u.x; 0): a origem fica `L` para a esquerda de A.
    let origem_plano_m = [
        ax - comprimento_peca_m * uy,
        ay + comprimento_peca_m * ux,
        rf.cota_m,
    ];
    let (origem_m, eixo_x, eixo_y) = referencial_do_encosto(
        &medidas.encosto,
        origem_plano_m,
        [ux, uy, 0.0],
        [0.0, 0.0, 1.0],
    );
    Ok(lancamento_de(medidas, e, origem_m, eixo_x, eixo_y))
}

/// O que a conta do encosto dá antes do referencial: o encosto, o comprimento do eixo, a folga (cm) e os lados usados.
struct Medidas {
    encosto: Encosto,
    comprimento_cm: f64,
    folga_cm: Option<f64>,
    lados: LadosEscolhidos,
}

/// Encosto, comprimento e folga, com o contorno e o clique já em cm e no mesmo referencial.
fn medidas_do_encosto(
    contorno_cm: &[Ponto2],
    clique: Ponto2,
    e: &Escolhas,
    lados: Option<LadosEscolhidos>,
) -> Result<Medidas, String> {
    let (encosto, raio, lados) = encosto_do_clique(contorno_cm, clique, e, lados)?;
    let diametro = e.bitola.diametro_cm();
    let eixo = encosto
        .eixo(raio, diametro)
        .map_err(|erro| mensagem_encosto(erro, e))?;
    let polilinha = encosto
        .polilinha_cm(raio, diametro, PASSO_GRAUS.to_radians())
        .map_err(|erro| mensagem_encosto(erro, e))?;
    let folga_cm =
        folga_minima_cm(contorno_cm, &polilinha).map_err(|erro| mensagem_encosto(erro, e))?;
    Ok(Medidas {
        encosto,
        comprimento_cm: eixo.comprimento_cm,
        folga_cm,
        lados,
    })
}

/// Junta as medidas com o referencial já escolhido (no lugar ou no corte vertical).
fn lancamento_de(
    medidas: Medidas,
    e: &Escolhas,
    origem_m: [f64; 3],
    eixo_x: [f64; 3],
    eixo_y: [f64; 3],
) -> Lancamento {
    Lancamento {
        receita: medidas.encosto.receita.clone(),
        uso: uso_de(e.formato),
        origem_m,
        eixo_x,
        eixo_y,
        comprimento_cm: medidas.comprimento_cm,
        folga_cm: medidas.folga_cm,
        cotas: medidas.encosto.receita.cotas_cm.clone(),
        lados: medidas.lados,
    }
}

/// Aviso da folga (linha própria da mensagem): `None` se a folga não pede aviso. Sem folga (a barra encosta ou
/// sai do contorno) avisa; com folga menor que o cobrimento, avisa com a medida.
pub(crate) fn aviso_folga(folga_cm: Option<f64>, cobrimento_cm: f64) -> Option<String> {
    match folga_cm {
        None => Some("TRS_BARRA: aviso: a barra encosta ou sai do contorno".to_owned()),
        Some(folga) if folga < cobrimento_cm - tol::COMPRIMENTO => Some(format!(
            "TRS_BARRA: aviso: a barra fica a {} cm da face, menos que o cobrimento de {} cm",
            cota_texto(folga),
            cota_texto(cobrimento_cm)
        )),
        Some(_) => None,
    }
}

/// Encosto da barra (em cm), o raio do eixo (cm) e os lados usados. Os lados vêm do clique (`lados` `None`) ou do
/// guardado (`Some`): nesse caso, se o guardado não cabe no contorno de hoje, o erro é o de «mudou de número de lados».
fn encosto_do_clique(
    contorno_cm: &[Ponto2],
    clique: Ponto2,
    e: &Escolhas,
    lados: Option<LadosEscolhidos>,
) -> Result<(Encosto, f64, LadosEscolhidos), String> {
    let (primeiro, n_lados, inverter) = match lados {
        None => escolher_lados(contorno_cm, clique, formato_clique(e.formato))
            .map_err(|erro| mensagem_encosto(erro, e))?,
        Some((primeiro, n_lados, inverter)) => {
            let cabe = primeiro < contorno_cm.len() && (1..=contorno_cm.len()).contains(&n_lados);
            if !cabe {
                return Err(LADOS_MUDOU.to_owned());
            }
            (primeiro, n_lados, inverter)
        }
    };
    let uso = uso_de(e.formato);
    let raio = formato::raio_eixo_cm(e.bitola, e.aco, uso)
        .map_err(|erro| mensagem_erro(erro, e.aco, e.bitola))?;
    let (gancho_inicio, gancho_fim) = ganchos_de(e)?;
    let pedido = PedidoEncosto {
        primeiro,
        n_lados,
        inverter,
        cobrimento_cm: e.cobrimento_contorno,
        diametro_cm: e.bitola.diametro_cm(),
        raio_eixo_cm: raio,
        ponta_inicio: ponta_de(e.pontas.0),
        // Na Reta a ponta do fim é sempre no cobrimento (o mapa das pontas já a deixa vazia).
        ponta_fim: if e.formato == Formato::Reta {
            Ponta::Cobrimento
        } else {
            ponta_de(e.pontas.1)
        },
        gancho_inicio: gancho_inicio.map(|g| gancho(g, e.bitola, uso)),
        gancho_fim: gancho_fim.map(|g| gancho(g, e.bitola, uso)),
    };
    // Lados guardados que a biblioteca recusa (o contorno perdeu lados na limpeza): mesma mensagem de «mudou».
    let encosto = encostar(contorno_cm, &pedido).map_err(|erro| match (lados, erro) {
        (Some(_), ErroEncosto::LadosInvalidos) => LADOS_MUDOU.to_owned(),
        (_, outro) => mensagem_encosto(outro, e),
    })?;
    Ok((encosto, raio, (primeiro, n_lados, inverter)))
}

/// Forma do clique que a janela escolheu, para `escolher_lados`.
fn formato_clique(formato: Formato) -> FormatoClique {
    match formato {
        Formato::Reta => FormatoClique::Reta,
        Formato::L => FormatoClique::L,
        Formato::U => FormatoClique::U,
        Formato::Estribo => FormatoClique::Estribo,
    }
}

/// Uso da dobra: estribo só no formato Estribo.
fn uso_de(formato: Formato) -> UsoDobra {
    if formato == Formato::Estribo {
        UsoDobra::Estribo
    } else {
        UsoDobra::Barra
    }
}

/// Cota de ponta digitada vira `Cota`; ponta sem cota (`None`) vai até o cobrimento.
fn ponta_de(cota: Option<f64>) -> Ponta {
    cota.map_or(Ponta::Cobrimento, Ponta::Cota)
}

/// Mensagem de um erro do encosto, com o prefixo «TRS_BARRA: ».
fn mensagem_encosto(erro: ErroEncosto, e: &Escolhas) -> String {
    match erro {
        ErroEncosto::ContornoInvalido => {
            "TRS_BARRA: o contorno não serve (menos de 3 lados ou área nula)".to_owned()
        }
        ErroEncosto::LadosInvalidos => {
            "TRS_BARRA: o contorno não tem lados suficientes para este formato".to_owned()
        }
        ErroEncosto::LadosParalelos => {
            "TRS_BARRA: dois lados seguidos do contorno estão alinhados; junte-os num lado só"
                .to_owned()
        }
        ErroEncosto::NaoCabe => format!(
            "TRS_BARRA: a barra não cabe no contorno com cobrimento de {} cm",
            cota_texto(e.cobrimento_contorno)
        ),
        ErroEncosto::ValorInvalido => "TRS_BARRA: valor fora da faixa".to_owned(),
        ErroEncosto::Formato(erro) => mensagem_erro(erro, e.aco, e.bitola),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::barra::{Peca, Plano};
    use aco_lista::conjunto::ConjuntoModelado;
    use aco_lista::encosto::{Distribuicao, RegraDistribuicao, distribuir};
    use aco_lista::formato::AnguloGancho;
    use aco_lista::{Aco, Bitola};
    use ocs_plugin_api::host::document::entities::{Line, LwPolyline, Polyline2D};
    use ocs_plugin_api::host::document::types::{Vector2, Vector3};

    /// Tolerância dos números do protótipo (a tabela traz 6 casas).
    const TOL_PROTOTIPO: f64 = 1e-6;

    /// Retângulo de 400 × 30 cm, anti-horário (como o protótipo).
    fn retangulo() -> Vec<Ponto2> {
        vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(400.0, 0.0),
            Ponto2::novo(400.0, 30.0),
            Ponto2::novo(0.0, 30.0),
        ]
    }

    /// Mesmo retângulo, no sentido horário.
    fn retangulo_horario() -> Vec<Ponto2> {
        vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(0.0, 30.0),
            Ponto2::novo(400.0, 30.0),
            Ponto2::novo(400.0, 0.0),
        ]
    }

    fn escolhas(formato: Formato, pontas: (Option<f64>, Option<f64>), cobrimento: f64) -> Escolhas {
        Escolhas {
            formato,
            modo: crate::barra::Modo::NoContorno,
            plano: crate::barra::Plano::NoLugar,
            cota_ref_m: 0.0,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            a: 0.0,
            b: 0.0,
            c: 0.0,
            erro_cota: None,
            gancho_inicio: None,
            gancho_fim: None,
            peca: None,
            pontas,
            cobrimento_contorno: cobrimento,
        }
    }

    fn u_56_56(cobrimento: f64) -> Escolhas {
        escolhas(Formato::U, (Some(56.0), Some(56.0)), cobrimento)
    }

    fn perto(p: Ponto2, x: f64, y: f64) -> bool {
        (p.x - x).abs() <= TOL_PROTOTIPO && (p.y - y).abs() <= TOL_PROTOTIPO
    }

    /// Primeiro e último ponto do eixo (cm), no plano do contorno.
    fn extremos(contorno: &[Ponto2], clique_m: [f64; 2], e: &Escolhas) -> (Ponto2, Ponto2) {
        let (encosto, raio, _) = encosto_do_clique(
            contorno,
            Ponto2::novo(clique_m[0] * CM_POR_M, clique_m[1] * CM_POR_M),
            e,
            None,
        )
        .expect("encosto");
        let pontos = encosto
            .polilinha_cm(raio, e.bitola.diametro_cm(), PASSO_GRAUS.to_radians())
            .expect("polilinha");
        (pontos[0], pontos[pontos.len() - 1])
    }

    fn poli_fechada(pontos: &[(f64, f64)], elevacao: f64) -> EntityType {
        let mut p =
            LwPolyline::from_points(pontos.iter().map(|&(x, y)| Vector2::new(x, y)).collect());
        p.is_closed = true;
        p.elevation = elevacao;
        EntityType::LwPolyline(p)
    }

    #[test]
    fn contorno_cm_converte_metros_em_cm_e_le_a_elevacao() {
        let entidade = poli_fechada(&[(0.0, 0.0), (4.0, 0.0), (4.0, 0.3), (0.0, 0.3)], 2.5);
        let (pontos, elevacao) = contorno_cm(&entidade).expect("contorno");
        assert_eq!(pontos.len(), 4);
        assert!(perto(pontos[2], 400.0, 30.0));
        assert!((elevacao - 2.5).abs() <= TOL_PROTOTIPO);
    }

    #[test]
    fn contorno_cm_recusa_aberta_linha_e_arco() {
        let mut aberta = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(4.0, 0.0),
            Vector2::new(4.0, 0.3),
        ]);
        aberta.is_closed = false;
        assert_eq!(
            contorno_cm(&EntityType::LwPolyline(aberta))
                .err()
                .as_deref(),
            Some(NAO_POLILINHA)
        );
        let linha = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
        assert_eq!(
            contorno_cm(&EntityType::Line(linha)).err().as_deref(),
            Some(NAO_POLILINHA)
        );
        let mut com_arco = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(4.0, 0.0),
            Vector2::new(4.0, 0.3),
        ]);
        com_arco.is_closed = true;
        if let Some(v) = com_arco.vertices.get_mut(0) {
            v.bulge = 0.5;
        }
        assert_eq!(
            contorno_cm(&EntityType::LwPolyline(com_arco))
                .err()
                .as_deref(),
            Some(CONTORNO_ARCO)
        );
    }

    #[test]
    fn u_no_contorno_bate_com_o_prototipo() {
        let e = u_56_56(5.0);
        let l = lancar(&retangulo(), 0.0, [4.02, 0.15], &e, None).expect("lançamento");
        assert!(
            (l.comprimento_cm - 126.280972).abs() <= TOL_PROTOTIPO,
            "{}",
            l.comprimento_cm
        );
        assert_eq!(l.cotas, vec![56.0, 20.0, 56.0]);
        let (primeiro, ultimo) = extremos(&retangulo(), [4.02, 0.15], &e);
        assert!(perto(primeiro, 339.0, 5.625), "{primeiro:?}");
        assert!(perto(ultimo, 339.0, 24.375), "{ultimo:?}");
        assert!(
            l.folga_cm
                .is_some_and(|f| (f - 5.625).abs() <= TOL_PROTOTIPO)
        );
    }

    #[test]
    fn l_e_reta_no_contorno_batem_com_o_prototipo() {
        let l = escolhas(Formato::L, (None, Some(20.0)), 5.0);
        let lancado = lancar(&retangulo(), 0.0, [3.90, -0.01], &l, None).expect("L");
        assert!(
            (lancado.comprimento_cm - 407.140486).abs() <= TOL_PROTOTIPO,
            "{}",
            lancado.comprimento_cm
        );
        assert_eq!(lancado.cotas, vec![390.0, 20.0]);
        let (primeiro, ultimo) = extremos(&retangulo(), [3.90, -0.01], &l);
        assert!(perto(primeiro, 5.0, 5.625), "{primeiro:?}");
        assert!(perto(ultimo, 394.375, 25.0), "{ultimo:?}");
        assert!(
            lancado
                .folga_cm
                .is_some_and(|f| (f - 5.0).abs() <= TOL_PROTOTIPO)
        );

        let reta = escolhas(Formato::Reta, (None, None), 5.0);
        let lancada = lancar(&retangulo(), 0.0, [1.00, -0.02], &reta, None).expect("reta");
        assert!((lancada.comprimento_cm - 390.0).abs() <= TOL_PROTOTIPO);
        let (primeiro, ultimo) = extremos(&retangulo(), [1.00, -0.02], &reta);
        assert!(perto(primeiro, 5.0, 5.625), "{primeiro:?}");
        assert!(perto(ultimo, 395.0, 5.625), "{ultimo:?}");
        assert!(
            lancada
                .folga_cm
                .is_some_and(|f| (f - 5.0).abs() <= TOL_PROTOTIPO)
        );

        let com_a = escolhas(Formato::Reta, (Some(150.0), None), 5.0);
        let parcial = lancar(&retangulo(), 0.0, [1.00, -0.02], &com_a, None).expect("reta com a");
        assert!((parcial.comprimento_cm - 150.0).abs() <= TOL_PROTOTIPO);
        let (primeiro, ultimo) = extremos(&retangulo(), [1.00, -0.02], &com_a);
        assert!(perto(primeiro, 5.0, 5.625), "{primeiro:?}");
        assert!(perto(ultimo, 155.0, 5.625), "{ultimo:?}");
    }

    #[test]
    fn contorno_horario_da_as_mesmas_cotas_e_os_mesmos_pontos() {
        let e = u_56_56(5.0);
        let anti = lancar(&retangulo(), 0.0, [4.02, 0.15], &e, None).expect("anti-horário");
        let horo = lancar(&retangulo_horario(), 0.0, [4.02, 0.15], &e, None).expect("horário");
        assert!((anti.comprimento_cm - horo.comprimento_cm).abs() <= TOL_PROTOTIPO);
        assert_eq!(anti.cotas, horo.cotas);
        let (p1, u1) = extremos(&retangulo(), [4.02, 0.15], &e);
        let (p2, u2) = extremos(&retangulo_horario(), [4.02, 0.15], &e);
        let mesmo = |a: Ponto2, b: Ponto2| perto(a, b.x, b.y);
        assert!(
            (mesmo(p1, p2) && mesmo(u1, u2)) || (mesmo(p1, u2) && mesmo(u1, p2)),
            "{p1:?} {u1:?} / {p2:?} {u2:?}"
        );
    }

    #[test]
    fn elevacao_2_m_leva_o_z_da_origem_e_o_eixo_no_plano_xy() {
        let l = lancar(&retangulo(), 2.0, [4.02, 0.15], &u_56_56(5.0), None).expect("lançamento");
        assert!((l.origem_m[2] - 2.0).abs() <= TOL_PROTOTIPO);
        let [ax, ay, az] = l.eixo_x;
        let [bx, by, bz] = l.eixo_y;
        let w = [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx];
        assert!(w[0].abs() <= TOL_PROTOTIPO && w[1].abs() <= TOL_PROTOTIPO);
        assert!((w[2] - 1.0).abs() <= TOL_PROTOTIPO);
    }

    #[test]
    fn u_com_pontas_56_e_cobrimento_16_nao_cabe() {
        let erro = lancar(&retangulo(), 0.0, [4.02, 0.15], &u_56_56(16.0), None).err();
        assert_eq!(
            erro.as_deref(),
            Some("TRS_BARRA: a barra não cabe no contorno com cobrimento de 16 cm")
        );
    }

    #[test]
    fn contorno_de_dois_lados_ou_alinhado_da_erro_claro() {
        let so_dois = vec![Ponto2::novo(0.0, 0.0), Ponto2::novo(400.0, 0.0)];
        let e = u_56_56(5.0);
        assert_eq!(
            lancar(&so_dois, 0.0, [4.0, 0.0], &e, None).err().as_deref(),
            Some("TRS_BARRA: o contorno não serve (menos de 3 lados ou área nula)")
        );
        let alinhado = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(200.0, 0.0),
            Ponto2::novo(400.0, 0.0),
            Ponto2::novo(400.0, 30.0),
            Ponto2::novo(0.0, 30.0),
        ];
        let reta = escolhas(Formato::Reta, (None, None), 5.0);
        assert_eq!(
            lancar(&alinhado, 0.0, [1.0, 0.0], &reta, None)
                .err()
                .as_deref(),
            Some(
                "TRS_BARRA: dois lados seguidos do contorno estão alinhados; junte-os num lado só"
            )
        );
    }

    #[test]
    fn gancho_do_fim_do_l_vai_so_para_a_ponta_do_fim() {
        let mut e = escolhas(Formato::L, (None, Some(20.0)), 5.0);
        e.gancho_fim = Some(AnguloGancho::G90);
        let l = lancar(&retangulo(), 0.0, [3.90, -0.01], &e, None).expect("L com gancho");
        assert!(l.receita.gancho_inicio.is_none());
        assert!(
            l.receita
                .gancho_fim
                .is_some_and(|g| g.desvio_rad.abs() > 0.0)
        );
        assert_eq!(l.receita.cotas_cm.len(), 2);
    }

    #[test]
    fn estribo_no_contorno_tem_o_gancho_do_inicio_nas_duas_pontas() {
        let mut e = escolhas(Formato::Estribo, (None, None), 5.0);
        e.gancho_inicio = Some(AnguloGancho::G90);
        let l = lancar(&retangulo(), 0.0, [4.02, 0.15], &e, None).expect("estribo");
        let inicio = l.receita.gancho_inicio.expect("gancho do início");
        let fim = l.receita.gancho_fim.expect("gancho do fim");
        assert!((inicio.desvio_rad.abs() - AnguloGancho::G90.radianos()).abs() <= TOL_PROTOTIPO);
        assert!((inicio.desvio_rad - fim.desvio_rad).abs() <= TOL_PROTOTIPO);
        assert!(matches!(l.uso, UsoDobra::Estribo));
        assert_eq!(l.cotas.len(), 4);
    }

    #[test]
    fn aviso_de_folga_so_aparece_quando_a_barra_encosta_ou_fica_perto_demais() {
        assert!(aviso_folga(None, 5.0).is_some_and(|m| m.contains("encosta ou sai do contorno")));
        let perto_demais = aviso_folga(Some(4.9), 5.0).expect("aviso");
        assert_eq!(
            perto_demais,
            "TRS_BARRA: aviso: a barra fica a 4,9 cm da face, menos que o cobrimento de 5 cm"
        );
        assert!(aviso_folga(Some(5.0), 5.0).is_none());
        assert!(aviso_folga(Some(5.625), 5.0).is_none());
    }

    /// Retângulo fechado de 4 × 0,3 m com a normal dada (elevação 0).
    fn fechada_com_normal(normal: Vector3) -> EntityType {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(4.0, 0.0),
            Vector2::new(4.0, 0.3),
            Vector2::new(0.0, 0.3),
        ]);
        p.is_closed = true;
        p.normal = normal;
        EntityType::LwPolyline(p)
    }

    #[test]
    fn normal_que_nao_e_mais_z_e_recusada_com_mensagem() {
        for normal in [
            Vector3::new(0.0, 0.0, -1.0),
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::new(0.0, 1.0, 0.0),
            Vector3::new(0.0, 0.0, 0.0),
        ] {
            assert_eq!(
                contorno_cm(&fechada_com_normal(normal)).err().as_deref(),
                Some(CONTORNO_NORMAL),
                "{normal:?}"
            );
        }
        // Inclinação só em y (ou só em x) com +Z: recusada. Mutante 33: a componente y era ignorada.
        for normal in [
            Vector3::new(0.0, 10.0 * tol::HV, 1.0),
            Vector3::new(10.0 * tol::HV, 0.0, 1.0),
        ] {
            assert_eq!(
                contorno_cm(&fechada_com_normal(normal)).err().as_deref(),
                Some(CONTORNO_NORMAL),
                "{normal:?}"
            );
        }
        // +Z, mesmo com um resíduo menor que a tolerância de inclinação, passa.
        assert!(contorno_cm(&fechada_com_normal(Vector3::new(0.0, 0.0, 1.0))).is_ok());
        assert!(contorno_cm(&fechada_com_normal(Vector3::new(0.5 * tol::HV, 0.0, 1.0))).is_ok());
    }

    #[test]
    fn polilinha_2d_fechada_tem_mensagem_propria_e_a_aberta_a_geral() {
        let mut fechada = Polyline2D::new();
        fechada.close();
        assert_eq!(
            contorno_cm(&EntityType::Polyline2D(fechada))
                .err()
                .as_deref(),
            Some(POLILINHA_2D)
        );
        let aberta = Polyline2D::new();
        assert_eq!(
            contorno_cm(&EntityType::Polyline2D(aberta))
                .err()
                .as_deref(),
            Some(NAO_POLILINHA)
        );
    }

    #[test]
    fn bulge_negativo_tambem_e_arco() {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(4.0, 0.0),
            Vector2::new(4.0, 0.3),
        ]);
        p.is_closed = true;
        if let Some(v) = p.vertices.get_mut(1) {
            v.bulge = -0.5;
        }
        assert_eq!(
            contorno_cm(&EntityType::LwPolyline(p)).err().as_deref(),
            Some(CONTORNO_ARCO)
        );
    }

    #[test]
    fn aviso_so_sai_com_folga_abaixo_do_cobrimento_mais_a_tolerancia() {
        // Meia tolerância abaixo do cobrimento ainda é o cobrimento (sem aviso); duas tolerâncias abaixo, aviso.
        assert!(aviso_folga(Some(5.0 - 0.5 * tol::COMPRIMENTO), 5.0).is_none());
        assert!(aviso_folga(Some(5.0 - 2.0 * tol::COMPRIMENTO), 5.0).is_some());
    }

    #[test]
    fn clique_no_lado_de_cima_nao_e_o_de_baixo() {
        // Reta no retângulo 400 × 30: o clique em y = 0,32 m está do lado de cima (y = 30 cm), e a barra vai
        // para y = 24,375 cm; o clique em y = -0,02 m vai para y = 5,625 cm. Se o y do clique não virar cm,
        // os dois caem no lado de baixo.
        let reta = escolhas(Formato::Reta, (None, None), 5.0);
        let (p1, u1) = extremos(&retangulo(), [1.00, 0.32], &reta);
        let (p2, u2) = extremos(&retangulo(), [1.00, -0.02], &reta);
        assert!((p1.y - 24.375).abs() <= TOL_PROTOTIPO, "{p1:?}");
        assert!((u1.y - 24.375).abs() <= TOL_PROTOTIPO, "{u1:?}");
        assert!((p2.y - 5.625).abs() <= TOL_PROTOTIPO, "{p2:?}");
        assert!((u2.y - 5.625).abs() <= TOL_PROTOTIPO, "{u2:?}");
    }

    #[test]
    fn mensagens_de_lados_e_de_valor_fora_da_faixa() {
        let e = escolhas(Formato::Reta, (None, None), 5.0);
        assert_eq!(
            mensagem_encosto(ErroEncosto::LadosInvalidos, &e),
            "TRS_BARRA: o contorno não tem lados suficientes para este formato"
        );
        assert_eq!(
            mensagem_encosto(ErroEncosto::ValorInvalido, &e),
            "TRS_BARRA: valor fora da faixa"
        );
    }

    #[test]
    fn cobrimento_negativo_e_clique_nao_finito_dao_valor_fora_da_faixa() {
        let negativo = escolhas(Formato::Reta, (None, None), -1.0);
        assert_eq!(
            lancar(&retangulo(), 0.0, [1.0, -0.02], &negativo, None)
                .err()
                .as_deref(),
            Some("TRS_BARRA: valor fora da faixa")
        );
        let normal = escolhas(Formato::Reta, (None, None), 5.0);
        assert_eq!(
            lancar(&retangulo(), 0.0, [f64::NAN, 0.0], &normal, None)
                .err()
                .as_deref(),
            Some("TRS_BARRA: valor fora da faixa")
        );
    }

    // ---- Parte 3C: corte vertical (referência de 3 pontos) ----

    /// Contorno do A12 em cm absolutos: 4 × 0,3 m em (100; 50) m, anti-horário.
    fn contorno_a12_cm() -> Vec<Ponto2> {
        vec![
            Ponto2::novo(10000.0, 5000.0),
            Ponto2::novo(10400.0, 5000.0),
            Ponto2::novo(10400.0, 5030.0),
            Ponto2::novo(10000.0, 5030.0),
        ]
    }

    /// Mesmo contorno, no sentido horário.
    fn contorno_a12_horario_cm() -> Vec<Ponto2> {
        vec![
            Ponto2::novo(10000.0, 5000.0),
            Ponto2::novo(10000.0, 5030.0),
            Ponto2::novo(10400.0, 5030.0),
            Ponto2::novo(10400.0, 5000.0),
        ]
    }

    /// Referência do A12 (R (100; 50) m, A (10; 20) m, B (13; 24) m), com a cota dada.
    fn referencia_a12(cota_m: f64) -> Referencia {
        referencia_de(
            [100.0, 50.0, 0.0],
            [10.0, 20.0, 0.0],
            [13.0, 24.0, 0.0],
            cota_m,
        )
        .expect("referência")
    }

    /// U 56 × 20 × 56 de Ø12,5 no corte vertical com nova referência, com a peça dada.
    fn vertical(peca: Option<Peca>) -> Escolhas {
        let mut e = escolhas(Formato::U, (Some(56.0), Some(56.0)), 5.0);
        e.peca = peca;
        e.plano = Plano::VerticalNova;
        e
    }

    fn peca_3m() -> Option<Peca> {
        Some(Peca {
            peca_m: 3.0,
            cobrimento_cm: 5.0,
            regra: RegraDistribuicao::Espacamento(15.0),
        })
    }

    /// Conjunto de teste com a pose do lançamento e a distribuição dada, para ler os eixos 3D.
    fn conjunto_do(l: &Lancamento, distribuicao: Distribuicao) -> ConjuntoModelado {
        ConjuntoModelado {
            id: 1,
            pos: 1,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            uso: l.uso,
            receita: l.receita.clone(),
            origem_m: l.origem_m,
            eixo_x: l.eixo_x,
            eixo_y: l.eixo_y,
            distribuicao,
            cobrimento_cm: 5.0,
        }
    }

    fn perto3(p: [f64; 3], q: [f64; 3]) -> bool {
        p.iter()
            .zip(q.iter())
            .all(|(a, b)| (a - b).abs() <= TOL_PROTOTIPO)
    }

    #[test]
    fn referencia_de_tira_a_direcao_do_xy_e_ignora_o_z() {
        let r = referencia_de(
            [100.0, 50.0, 3.0],
            [10.0, 20.0, 0.0],
            [13.0, 24.0, 7.0],
            2.5,
        )
        .expect("referência");
        assert!((r.u[0] - 0.6).abs() <= TOL_PROTOTIPO, "{:?}", r.u);
        assert!((r.u[1] - 0.8).abs() <= TOL_PROTOTIPO, "{:?}", r.u);
        assert!(perto3([r.r[0], r.r[1], 0.0], [100.0, 50.0, 0.0]));
        assert!(perto3([r.a[0], r.a[1], 0.0], [10.0, 20.0, 0.0]));
        assert!((r.cota_m - 2.5).abs() <= TOL_PROTOTIPO);
    }

    #[test]
    fn referencia_de_recusa_a_igual_b_e_coordenada_nao_finita() {
        assert_eq!(
            referencia_de([0.0; 3], [1.0, 1.0, 0.0], [1.0, 1.0, 5.0], 0.0)
                .err()
                .as_deref(),
            Some(PONTOS_COINCIDEM)
        );
        assert_eq!(
            referencia_de([f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], 0.0)
                .err()
                .as_deref(),
            Some(REFERENCIA_INVALIDA)
        );
        assert_eq!(
            referencia_de([0.0; 3], [f64::INFINITY, 0.0, 0.0], [2.0, 0.0, 0.0], 0.0)
                .err()
                .as_deref(),
            Some(REFERENCIA_INVALIDA)
        );
        assert_eq!(
            referencia_de([0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], f64::NAN)
                .err()
                .as_deref(),
            Some(REFERENCIA_INVALIDA)
        );
    }

    #[test]
    fn lancar_vertical_a12_sem_peca_tem_o_eixo_na_posicao_real() {
        let l = lancar_vertical(
            &contorno_a12_cm(),
            [104.02, 50.15],
            &vertical(None),
            &referencia_a12(0.0),
            None,
        )
        .expect("lançamento");
        // O conjunto repete em U × V = (0,8; −0,6; 0): a direita de A→B.
        assert!(perto3(l.eixo_x, [0.6, 0.8, 0.0]), "{:?}", l.eixo_x);
        assert!(perto3(l.eixo_y, [0.0, 0.0, 1.0]), "{:?}", l.eixo_y);
        let barras = conjunto_do(&l, Distribuicao::unica())
            .eixos_m(PASSO_GRAUS.to_radians())
            .expect("eixos");
        assert_eq!(barras.len(), 1);
        let pontos = barras.first().expect("barra");
        let (primeiro, ultimo) = (pontos[0], pontos[pontos.len() - 1]);
        // 3,39 m ao longo de A→B e 5,625 / 24,375 cm de altura (sobre a cota 0).
        let (p1, p2) = ([12.034, 22.712, 0.05625], [12.034, 22.712, 0.24375]);
        assert!(
            (perto3(primeiro, p1) && perto3(ultimo, p2))
                || (perto3(primeiro, p2) && perto3(ultimo, p1)),
            "{primeiro:?} {ultimo:?}"
        );
        assert!(
            l.folga_cm
                .is_some_and(|f| (f - 5.625).abs() <= TOL_PROTOTIPO)
        );
    }

    #[test]
    fn lancar_vertical_com_peca_de_3_m_deixa_o_conjunto_a_esquerda_de_a_b() {
        let l = lancar_vertical(
            &contorno_a12_cm(),
            [104.02, 50.15],
            &vertical(peca_3m()),
            &referencia_a12(0.0),
            None,
        )
        .expect("lançamento");
        // A posição da peça (L = 3 m à esquerda de A) sai na distância com sinal abaixo.
        let distribuicao = distribuir(300.0, 5.0, 1.25, RegraDistribuicao::Espacamento(15.0))
            .expect("distribuição");
        let barras = conjunto_do(&l, distribuicao)
            .eixos_m(PASSO_GRAUS.to_radians())
            .expect("eixos");
        assert_eq!(barras.len(), 21);
        // Distância com sinal (P − A)·esq: a mais distante à esquerda está a 2,94375 m; a mais perto, 0,05625 m.
        let (mut mais_longe, mut mais_perto) = (f64::MIN, f64::MAX);
        for p in barras.iter().flatten() {
            let d = (p[0] - 10.0) * -0.8 + (p[1] - 20.0) * 0.6;
            mais_longe = mais_longe.max(d);
            mais_perto = mais_perto.min(d);
        }
        assert!(
            (mais_longe - 2.94375).abs() <= TOL_PROTOTIPO,
            "{mais_longe}"
        );
        assert!(
            (mais_perto - 0.05625).abs() <= TOL_PROTOTIPO,
            "{mais_perto}"
        );
    }

    #[test]
    fn lancar_vertical_contorno_horario_da_as_mesmas_barras_e_a_mesma_folga() {
        let e = vertical(peca_3m());
        let rf = referencia_a12(0.0);
        let anti =
            lancar_vertical(&contorno_a12_cm(), [104.02, 50.15], &e, &rf, None).expect("anti");
        let horo = lancar_vertical(&contorno_a12_horario_cm(), [104.02, 50.15], &e, &rf, None)
            .expect("horário");
        assert!((anti.comprimento_cm - horo.comprimento_cm).abs() <= TOL_PROTOTIPO);
        assert!((anti.comprimento_cm - 126.280972).abs() <= TOL_PROTOTIPO);
        assert_eq!(anti.cotas, horo.cotas);
        assert!(
            anti.folga_cm
                .is_some_and(|f| (f - 5.625).abs() <= TOL_PROTOTIPO)
        );
        assert!(
            horo.folga_cm
                .is_some_and(|f| (f - 5.625).abs() <= TOL_PROTOTIPO)
        );
        let distribuicao =
            || distribuir(300.0, 5.0, 1.25, RegraDistribuicao::Espacamento(15.0)).expect("d");
        let pontas = |l: &Lancamento| -> Vec<[f64; 3]> {
            conjunto_do(l, distribuicao())
                .eixos_m(PASSO_GRAUS.to_radians())
                .expect("eixos")
                .iter()
                .flat_map(|b| [b[0], b[b.len() - 1]])
                .collect()
        };
        let (pa, ph) = (pontas(&anti), pontas(&horo));
        assert_eq!(pa.len(), ph.len());
        for p in &pa {
            assert!(
                ph.iter().any(|q| perto3(*p, *q)),
                "{p:?} não está no horário"
            );
        }
    }

    #[test]
    fn lancar_vertical_u_com_cobrimento_16_nao_cabe() {
        let mut e = vertical(None);
        e.cobrimento_contorno = 16.0;
        assert_eq!(
            lancar_vertical(
                &contorno_a12_cm(),
                [104.02, 50.15],
                &e,
                &referencia_a12(0.0),
                None
            )
            .err()
            .as_deref(),
            Some("TRS_BARRA: a barra não cabe no contorno com cobrimento de 16 cm")
        );
    }

    #[test]
    fn lados_guardados_seguem_o_clique_antigo_quando_o_contorno_mudou() {
        // U do A10 com os vértices 1 e 2 em x = 5 (perna de 500 cm). O clique antigo (4,02; 0,15) cairia no lado de baixo.
        let novo = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(500.0, 0.0),
            Ponto2::novo(500.0, 30.0),
            Ponto2::novo(0.0, 30.0),
        ];
        let e = u_56_56(5.0);
        let guardado = lancar(&novo, 0.0, [4.02, 0.15], &e, Some((0, 3, false))).expect("guardado");
        let pelo_clique = lancar(&novo, 0.0, [4.02, 0.15], &e, None).expect("clique");
        assert_eq!(guardado.lados, (0, 3, false));
        // Com os lados guardados, as pontas ficam em x = 439 cm (4,39 m): 500 − 5 − 56.
        let eixo = conjunto_do(&guardado, Distribuicao::unica())
            .eixos_m(PASSO_GRAUS.to_radians())
            .expect("eixos");
        let primeiro = eixo
            .first()
            .and_then(|b| b.first())
            .copied()
            .expect("1º ponto");
        let ultimo = eixo
            .first()
            .and_then(|b| b.last())
            .copied()
            .expect("último ponto");
        assert!(perto3(primeiro, [4.39, 0.05625, 0.0]), "{primeiro:?}");
        assert!(perto3(ultimo, [4.39, 0.24375, 0.0]), "{ultimo:?}");
        // Pelo clique, o lado escolhido é outro: a barra cai em outro lugar.
        assert_ne!(pelo_clique.lados, guardado.lados);
        let eixo_clique = conjunto_do(&pelo_clique, Distribuicao::unica())
            .eixos_m(PASSO_GRAUS.to_radians())
            .expect("eixos");
        assert_ne!(
            eixo_clique.first().and_then(|b| b.first()).copied(),
            Some(primeiro)
        );
    }

    #[test]
    fn lados_que_nao_cabem_vencem_o_erro_do_gancho() {
        let mudou = "TRS_BARRA: o contorno mudou de número de lados desde o lançamento; apague o conjunto e lance de novo";
        // Estribo sem gancho é erro, mas com lados fora da faixa o contorno mudou sai primeiro.
        let e = escolhas(Formato::Estribo, (None, None), 5.0);
        assert_eq!(
            lancar(&retangulo(), 0.0, [4.02, 0.15], &e, Some((4, 3, false)))
                .err()
                .as_deref(),
            Some(mudou)
        );
        let sem_lados = lancar(&retangulo(), 0.0, [4.02, 0.15], &e, None).err();
        assert!(
            sem_lados
                .as_deref()
                .is_some_and(|m| m.contains("estribo pede gancho")),
            "{sem_lados:?}"
        );
    }

    #[test]
    fn lados_com_todos_os_lados_do_contorno_nao_dao_mudou() {
        let e = u_56_56(5.0);
        // Os 4 lados do retângulo cabem na conta: o que sair sai do encosto, não de «mudou».
        let erro = lancar(&retangulo(), 0.0, [4.02, 0.15], &e, Some((0, 4, false))).err();
        assert_ne!(
            erro.as_deref(),
            Some(
                "TRS_BARRA: o contorno mudou de número de lados desde o lançamento; apague o conjunto e lance de novo"
            )
        );
    }

    #[test]
    fn contorno_no_lugar_com_plano_vertical_sem_referencia_da_o_erro_da_referencia() {
        let e = Escolhas {
            plano: crate::barra::Plano::VerticalMesma,
            ..escolhas(Formato::U, (Some(56.0), Some(56.0)), 5.0)
        };
        let erro = crate::barra::planejar_no_contorno(
            &e,
            &retangulo(),
            0.0,
            [4.02, 0.15, 0.0],
            None,
            None,
        )
        .err();
        assert!(
            erro.as_deref().is_some_and(
                |m| m.starts_with("TRS_BARRA: ainda não há referência de corte vertical")
            ),
            "{erro:?}"
        );
    }

    #[test]
    fn lados_guardados_que_nao_cabem_dao_o_erro_de_mudou() {
        let mudou = "TRS_BARRA: o contorno mudou de número de lados desde o lançamento; apague o conjunto e lance de novo";
        let e = u_56_56(5.0);
        // 1º lado fora do contorno (4 lados: índices 0 a 3).
        assert_eq!(
            lancar(&retangulo(), 0.0, [4.02, 0.15], &e, Some((4, 3, false)))
                .err()
                .as_deref(),
            Some(mudou)
        );
        // Mais lados do que o contorno tem.
        assert_eq!(
            lancar(&retangulo(), 0.0, [4.02, 0.15], &e, Some((0, 5, false)))
                .err()
                .as_deref(),
            Some(mudou)
        );
        // Zero lados não é lançamento.
        assert_eq!(
            lancar(&retangulo(), 0.0, [4.02, 0.15], &e, Some((0, 0, false)))
                .err()
                .as_deref(),
            Some(mudou)
        );
        // No corte vertical, a mesma regra.
        assert_eq!(
            lancar_vertical(
                &contorno_a12_cm(),
                [104.02, 50.15],
                &vertical(None),
                &referencia_a12(0.0),
                Some((9, 3, false))
            )
            .err()
            .as_deref(),
            Some(mudou)
        );
    }
}

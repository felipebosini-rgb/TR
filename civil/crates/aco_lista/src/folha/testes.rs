//! Conferência no IFC real do SFQ (Parte 7B, gabarito do protótipo): uma prancha com todos os conjuntos,
//! em A1. O arquivo do cliente só entra pela variável `TR_GABARITO_SFQ_IFC`; nunca é copiado para o
//! repositório nem impresso. Sem a variável, o teste é pulado.
//!
//! Números: 67 linhas no quadro, 66 desenhos na dobra (o 67º é a barra não plana, com o motivo na
//! célula), nenhuma cota faltando, nenhum aviso; total do resumo = `resumo(0,10)` da lista.

use std::f64::consts::{FRAC_PI_2, PI};
use std::path::Path;

use crate::ListaDeFerros;
use crate::corte::conjuntos_da_lista;
use crate::croqui::{Croqui, LadoCroqui, croqui_da_posicao, croqui_do_eixo};
use crate::formato::{Gancho, Receita, eixo_plano};
use crate::prancha::{PedidoPrancha, distribuir_aco};

use super::celula::{Lado, cotar, croqui_na_celula, escala_lados, escala_pts, lados_de};
use super::tabelas::{tabela_de_dobra_com_cortes, tabelas_da_prancha};
use super::texto::{cruza, invade, quebrar, quebrar_marcando};
use super::{CorteParaFolha, ItemDobra, OpcaoEscala, TextoFolha, bloco};

#[test]
fn invade_so_quando_a_folga_e_menor_que_g_no_eixo_y() {
    let a = [0.0, 0.0, 10.0, 10.0];
    // Entre as caixas há exatamente g = 2 mm: só se encostam com folga, não invadem.
    assert!(!invade(&a, &[0.0, -5.0, 10.0, -2.0], 2.0));
    // Com 1 mm de sobra no eixo y, invadem.
    assert!(invade(&a, &[0.0, -5.0, 10.0, -1.0], 2.0));
}

#[test]
fn quebrar_arredonda_o_numero_de_letras_para_baixo() {
    // Com h = 2,5 mm: (7,0 + 0,001) / (0,8 * 2,5) = 3,5 letras por linha, ou seja 3 (trunc), não 4.
    assert_eq!(quebrar("abc defg", 7.0, 2.5, 10), vec!["abc", "def", "g"]);
}

#[test]
fn bloco_cabe_no_limite_com_a_tolerancia_de_1_micrometro() {
    let corte = CorteParaFolha {
        titulo: String::new(),
        opcoes: Vec::new(),
        detalhes: Vec::new(),
    };
    // 1:1000 (f = 1) e sem detalhes: a largura do bloco é a do desenho + 2 mm de janela.
    let com_largura = |w: f64| OpcaoEscala {
        denominador: 1000.0,
        caixa_m: [0.0, 0.0, w, 10.0],
    };
    // 96,0005 + 4 = 100,0005 mm: cabe em 100 mm, dentro da tolerância de 0,001 mm.
    assert!(bloco(&corte, &com_largura(96.0005), Some([100.0, 1000.0])).is_some());
    // 100,002 mm: fora da tolerância.
    assert!(bloco(&corte, &com_largura(96.002), Some([100.0, 1000.0])).is_none());
}

#[test]
fn sfq_uma_prancha_com_todos_os_conjuntos() {
    let Ok(caminho) = std::env::var("TR_GABARITO_SFQ_IFC") else {
        return;
    };
    let lista = ListaDeFerros::ler_arquivo(Path::new(&caminho)).expect("leitura do SFQ");
    let m = conjuntos_da_lista(&lista).len();
    let pedidos = vec![PedidoPrancha {
        nome: "ARM-01".to_owned(),
        mostrados: (0..m).collect(),
        contam: None,
        sem_barra: Vec::new(),
    }];
    let aco = distribuir_aco(&lista, &pedidos).expect("distribuição do SFQ");
    let tb = tabelas_da_prancha(&lista, &aco, 0, 0.10).expect("tabelas da prancha do SFQ");

    assert!(tb.avisos.is_empty(), "avisos do SFQ: {:?}", tb.avisos);
    assert_eq!(tb.tabelas.len(), 3, "dobra, quadro e resumo");

    let dobra = &tb.tabelas[0];
    let quadro = &tb.tabelas[1];
    let resumo = &tb.tabelas[2];

    assert_eq!(quadro.corpo.len(), 67, "linhas do quadro");

    let desenhos: usize = dobra.corpo.iter().map(|l| l.polis.len()).sum();
    assert_eq!(desenhos, 66, "desenhos na dobra");

    // Nenhuma barra com croqui deixa cota de fora: cada Ok desenha sem `sem_cota`.
    let mut com_croqui = 0usize;
    for pos in aco.pranchas[0]
        .lista
        .posicoes
        .iter()
        .filter(|p| p.quantidade > 0)
    {
        if let Ok(c) = croqui_da_posicao(pos).croqui {
            let r = croqui_na_celula(&c, 54.0, 20.0).expect("croqui do SFQ cabe na célula");
            assert!(!r.sem_cota, "posição N{} sem cota na célula", pos.pos);
            com_croqui += 1;
        }
    }
    assert_eq!(com_croqui, 66, "croquis com desenho");

    let total_esperado = {
        let r = lista.resumo(0.10).expect("resumo do SFQ");
        format!("{:.2}", r.total_com_perda_kg).replace('.', ",")
    };
    let no_resumo = resumo
        .corpo
        .last()
        .map(|l| l.textos.iter().map(|t| t.texto.clone()).collect::<Vec<_>>())
        .unwrap_or_default();
    assert!(
        no_resumo.contains(&total_esperado),
        "total do resumo {total_esperado} em {no_resumo:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// Regras da revisão 2: cota que não atravessa, cruzamento, texto cortado com aviso.
// ---------------------------------------------------------------------------------------------

#[test]
fn cruza_conta_so_cruzamento_com_folga() {
    // Cruzam-se no meio.
    assert!(cruza([0.0, 0.0], [10.0, 0.0], [5.0, -5.0], [5.0, 5.0]));
    // Uma ponta encosta na outra reta: não é cruzamento.
    assert!(!cruza([0.0, 0.0], [10.0, 0.0], [5.0, 0.0], [5.0, 5.0]));
    // Uma ponta a 0,0005 mm da reta (menos que FOLHA_MM = 0,001 mm) só encosta: não conta.
    assert!(!cruza([0.0, 0.0], [10.0, 0.0], [5.0, -0.0005], [5.0, 5.0]));
    // Correm em cima, um sobre o outro: não é cruzamento.
    assert!(!cruza([0.0, 0.0], [10.0, 0.0], [2.0, 0.0], [8.0, 0.0]));
    // Passam longe um do outro.
    assert!(!cruza([0.0, 0.0], [10.0, 0.0], [12.0, -5.0], [12.0, 5.0]));
    // Segmento nulo não cruza nada.
    assert!(!cruza([5.0, 0.0], [5.0, 0.0], [5.0, -5.0], [5.0, 5.0]));
}

#[test]
fn quebra_com_exatamente_quatro_linhas_nao_e_cortada() {
    // Com h = 2,5 mm, cabem 29 letras por linha: quatro palavras de 29 letras são quatro linhas.
    let palavra = "a".repeat(29);
    let quatro = format!("{p} {p} {p} {p}", p = palavra);
    let (linhas, cortou) = quebrar_marcando(&quatro, 58.0, 2.5, 4);
    assert_eq!(linhas.len(), 4);
    assert!(!cortou, "quatro linhas cabem: não é corte");
    let cinco = format!("{quatro} {palavra}");
    let (linhas, cortou) = quebrar_marcando(&cinco, 58.0, 2.5, 4);
    assert_eq!(linhas.len(), 4);
    assert!(cortou, "a quinta linha foi cortada");
    assert!(linhas[3].ends_with('…'));
}

/// Cota de cada lado de uma polilinha em mm: o desenho vai com `cotar`, e o traço de cada cota é o
/// segmento do ponto do lado (o da posição da cota ao longo dele) até o centro do texto. Confere que
/// nenhum trecho da barra cruza esse traço, com uma conta própria (sem `cruza`).
fn traco_cruza_trecho(p0: [f64; 2], p1: [f64; 2], q0: [f64; 2], q1: [f64; 2]) -> bool {
    let orient = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let margem = civil_base::tol::DEGENERADO_FOLHA_MM;
    let s1 = orient(p0, p1, q0);
    let s2 = orient(p0, p1, q1);
    let s3 = orient(q0, q1, p0);
    let s4 = orient(q0, q1, p1);
    let fora = |x: f64| x.abs() > margem;
    fora(s1) && fora(s2) && fora(s3) && fora(s4) && (s1 * s2 < 0.0) && (s3 * s4 < 0.0)
}

/// Confere, para cada cota devolvida por `cotar` (diâmetro `diam`), que o traço até o texto não cruza a
/// barra. O traço nasce no lado (no ponto da projeção do centro da cota) e, se a cota está do lado de
/// dentro, na face de fora da barra (`diam` para lá), como em `cotar`. `lados` sem repetidos, na ordem
/// em que `cotar` devolve as cotas.
fn confere_sem_cruzamento(pts: &[[f64; 2]], lados: &[Lado], textos: &[TextoFolha], diam: f64) {
    let sem_rep: Vec<&Lado> = lados.iter().filter(|l| !l.rep).collect();
    assert_eq!(textos.len(), sem_rep.len(), "uma cota por lado");
    for (l, t) in sem_rep.iter().zip(textos.iter()) {
        let v = [l.b[0] - l.a[0], l.b[1] - l.a[1]];
        let n = l.n;
        let m2 = v[0] * v[0] + v[1] * v[1];
        let mid = [(l.a[0] + l.b[0]) / 2.0, (l.a[1] + l.b[1]) / 2.0];
        // Ponto ao longo do lado em que o traço nasce (projeção da cota sobre o lado) e lado de dentro
        // ou de fora da barra, pelo sinal da cota em relação à normal.
        let f = ((t.ponto[0] - mid[0]) * v[0] + (t.ponto[1] - mid[1]) * v[1]) / m2;
        let dentro = (t.ponto[0] - mid[0]) * n[0] + (t.ponto[1] - mid[1]) * n[1] < 0.0;
        let eps = civil_base::tol::FOLHA_MM;
        let recuo = if dentro { diam + 2.0 * eps } else { -2.0 * eps };
        let nasce = [
            mid[0] + v[0] * f - n[0] * recuo,
            mid[1] + v[1] * f - n[1] * recuo,
        ];
        for w in pts.windows(2) {
            if let [p, q] = w {
                assert!(
                    !traco_cruza_trecho(nasce, t.ponto, *p, *q),
                    "cota {} atravessa o trecho {:?}-{:?}",
                    l.cm,
                    p,
                    q
                );
            }
        }
    }
}

/// Croqui de um estribo `a × b` cm com ganchos (`desvio`, `ponta` cm) nas pontas dadas, em cm.
fn estribo_com_ganchos(
    a: f64,
    b: f64,
    inicio: Option<(f64, f64)>,
    fim: Option<(f64, f64)>,
) -> Croqui {
    let gancho = |g: (f64, f64)| Gancho {
        desvio_rad: g.0,
        ponta_cm: g.1,
    };
    let receita = Receita {
        cotas_cm: vec![a, b, a, b],
        desvios_rad: vec![FRAC_PI_2; 3],
        gancho_inicio: inicio.map(gancho),
        gancho_fim: fim.map(gancho),
    };
    let eixo: Vec<[f64; 3]> = eixo_plano(&receita, 1.6, 0.8)
        .expect("eixo")
        .polilinha(PI / 18.0)
        .expect("polilinha")
        .iter()
        .map(|p| [p.x / 100.0, p.y / 100.0, 0.0])
        .collect();
    croqui_do_eixo(&eixo, 0.8).expect("croqui")
}

#[test]
fn cota_nao_atravessa_outro_trecho_no_estribo_100_80_com_gancho_180_de_17_cm() {
    let a180 = (PI, 17.0);
    let a135 = (0.75 * PI, 17.0);
    let casos = [
        (Some(a180), None),
        (None, Some(a180)),
        (Some(a180), Some(a180)),
        (Some(a135), Some(a135)),
        (Some((PI, 5.0)), None),
        (Some((PI, 25.0)), None),
    ];
    for (inicio, fim) in casos {
        let croqui = estribo_com_ganchos(100.0, 80.0, inicio, fim);
        // Na célula (como em `na_celula`, sem espessura): o estribo cabe em 54 × 20 mm com escalas de
        // 0,15 a 0,3 mm por cm. É onde as cotas disputam espaço com a barra.
        for k in [0.15, 0.2, 0.25, 0.3] {
            let pts = escala_pts(&croqui.pontos, k);
            let lados = escala_lados(&lados_de(&croqui), k);
            if let Some(textos) = cotar(&pts, &lados, 0.0) {
                confere_sem_cruzamento(&pts, &lados, &textos, 0.0);
            }
        }
        // Em escala grande, com a espessura de 8 mm.
        let pts = escala_pts(&croqui.pontos, 10.0);
        let lados = escala_lados(&lados_de(&croqui), 10.0);
        let textos = cotar(&pts, &lados, 8.0).expect("as cotas cabem");
        confere_sem_cruzamento(&pts, &lados, &textos, 8.0);
    }
}

/// Polilinha sorteada: `n` trechos de 3 a 40 mm, com giros de até 180° (inclui voltas e ganchos).
fn polilinha_sorteada(semente: &mut u64, n: usize) -> (Vec<[f64; 2]>, Vec<Lado>) {
    let mut prox = |k: u64| {
        *semente ^= *semente << 13;
        *semente ^= *semente >> 7;
        *semente ^= *semente << 17;
        (*semente >> 11) % k
    };
    let mut pts: Vec<[f64; 2]> = vec![[0.0, 0.0]];
    let mut ang = 0.0f64;
    let mut dirs: Vec<[f64; 2]> = Vec::new();
    let mut comps: Vec<f64> = Vec::new();
    for _ in 0..n {
        let comp = 3.0 + prox(38) as f64;
        let [x, y] = pts[pts.len() - 1];
        let (dx, dy) = (ang.cos(), ang.sin());
        pts.push([x + dx * comp, y + dy * comp]);
        dirs.push([dx, dy]);
        comps.push(comp);
        let giro = match prox(4) {
            0 => 0.0,
            1 => FRAC_PI_2,
            2 => -FRAC_PI_2,
            _ => (prox(181) as f64 - 90.0).to_radians(),
        };
        ang += giro;
    }
    let lados: Vec<Lado> = dirs
        .iter()
        .zip(comps.iter())
        .enumerate()
        .map(|(i, (d, c))| Lado {
            a: pts[i],
            b: pts[i + 1],
            n: [-d[1], d[0]],
            cota: *c,
            cm: c.round() as u32,
            gancho: false,
            rep: false,
        })
        .collect();
    (pts, lados)
}

#[test]
fn cota_nao_atravessa_outro_trecho_em_300_croquis_sorteados() {
    let mut semente: u64 = 0x7b7b_0002;
    let (mut com_cotas, mut sem_cotas) = (0usize, 0usize);
    for _ in 0..300 {
        let n = 2 + (semente % 5) as usize;
        let (pts, lados) = polilinha_sorteada(&mut semente, n);
        let diam = 0.5 + (semente % 40) as f64 * 0.1;
        match cotar(&pts, &lados, diam) {
            Some(textos) => {
                com_cotas += 1;
                confere_sem_cruzamento(&pts, &lados, &textos, diam);
            }
            None => sem_cotas += 1,
        }
    }
    assert!(
        com_cotas >= 150,
        "cotas em {com_cotas} de 300 (sem: {sem_cotas})"
    );
}

#[test]
fn cotas_cortadas_na_celula_geram_aviso_com_o_texto_inteiro() {
    // Zigue-zague de 40 pontos: a barra não cabe com as cotas na célula, sai sem cota, e a lista
    // «cotas …» passa de duas linhas.
    let pontos: Vec<[f64; 2]> = (0..40)
        .map(|k| [3.0 * f64::from(k), if k % 2 == 0 { 0.0 } else { 200.0 }])
        .collect();
    let lados: Vec<LadoCroqui> = (0..pontos.len() - 1)
        .map(|k| {
            let (a, b) = (pontos[k], pontos[k + 1]);
            let m = (b[0] - a[0]).hypot(b[1] - a[1]);
            LadoCroqui {
                inicio: a,
                fim: b,
                normal: [-(b[1] - a[1]) / m, (b[0] - a[0]) / m],
                cota_cm: m,
                cota_inteira: m.round() as u32,
                gancho: false,
                repetida: false,
            }
        })
        .collect();
    let giros: Vec<f64> = (1..lados.len())
        .map(|k| {
            let ang =
                |j: usize| (pontos[j + 1][1] - pontos[j][1]).atan2(pontos[j + 1][0] - pontos[j][0]);
            (ang(k) - ang(k - 1) + PI).rem_euclid(2.0 * PI) - PI
        })
        .collect();
    let croqui = Croqui {
        pontos: pontos.clone(),
        raios_cm: vec![0.0; giros.len()],
        giros_rad: giros,
        lados,
        comprimento_cm: 0.0,
    };
    let item = ItemDobra {
        etiqueta: "N7".to_owned(),
        croqui: Ok(croqui),
    };
    let (tabela, cortados) = tabela_de_dobra_com_cortes(&[item]);
    assert_eq!(cortados.len(), 1, "um corte: {cortados:?}");
    assert_eq!(cortados[0].0, 0);
    assert!(
        cortados[0].1.starts_with("cotas 200, "),
        "{:?}",
        cortados[0].1
    );
    assert_eq!(tabela.corpo.len(), 1);
}

#[test]
fn formato_a2_e_594_por_420_com_area_util_propria() {
    use super::FormatoFolha;
    let [l, a] = FormatoFolha::A2.papel_mm();
    assert!(
        (l - 594.0).abs() < civil_base::tol::RELATIVA_TESTE
            && (a - 420.0).abs() < civil_base::tol::RELATIVA_TESTE,
        "{l} x {a}"
    );
    let [x0, y0, x1, y1] = FormatoFolha::A2.area_util_mm();
    assert!(
        (x0 - 25.0).abs() < civil_base::tol::RELATIVA_TESTE
            && (y0 - 45.0).abs() < civil_base::tol::RELATIVA_TESTE
    );
    assert!(
        (x1 - 584.0).abs() < civil_base::tol::RELATIVA_TESTE
            && (y1 - 410.0).abs() < civil_base::tol::RELATIVA_TESTE,
        "{x1} {y1}"
    );
}

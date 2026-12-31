//! Testes das regras da janela da prancha de fôrma (2C3): escala, letras, inversão, coincidência, corte por dois
//! pontos e por elevação, textos da lista, e a aplicação das respostas. Funções puras e mapas de resposta: nada aqui
//! toca o desenho.

use std::time::{Duration, Instant};

use super::*;
use crate::forma_prancha_comando::{Guardado, conferir};
use crate::forma_prancha_registro::{NotasGravadas, VistasGravadas};
use crate::prancha_registro::Revisao;

/// Tolerância dos testes de número decimal (não é tolerância de projeto).
const EPS: f64 = 1e-9;

/// Caixa unitária: os oito vértices do cubo de 1 m com canto na origem.
fn cubo() -> Vec<[f64; 3]> {
    let mut v = Vec::new();
    for x in [0.0, 1.0] {
        for y in [0.0, 1.0] {
            for z in [0.0, 1.0] {
                v.push([x, y, z]);
            }
        }
    }
    v
}

/// Eixos horizontais de um cubo alinhado aos eixos: `e0` = X, `e1` = Y.
const EIXOS_RETOS: [[f64; 3]; 2] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

fn geometria_do_cubo() -> Geometria {
    Geometria {
        vertices: cubo(),
        eixos: EIXOS_RETOS,
    }
}

fn corte(olhar: [f64; 3], plano: f64, origem: OrigemDoCorte, marcado: bool) -> OpcaoDeCorte {
    OpcaoDeCorte {
        letra: None,
        olhar,
        plano,
        origem,
        marcado,
    }
}

fn prancha_base(nome: &str) -> PranchaForma {
    PranchaForma {
        nome: nome.to_owned(),
        concreto: "B1".to_owned(),
        formato: None,
        escala: None,
        titulo: String::new(),
        desenho: String::new(),
        data: String::new(),
        observacoes: String::new(),
        revisoes: Vec::<Revisao>::new(),
        vistas: VistasGravadas::default(),
        notas: NotasGravadas::default(),
        cortes: Vec::new(),
        frente: [1.0, 0.0],
        marca: aco_lista::forma_vista::MarcaDaPeca {
            centro: [0.0; 3],
            inercia: [0.0; 6],
            frente: None,
            pontos: Vec::new(),
        },
        insercao: None,
    }
}

fn rascunho_de(
    prancha: PranchaForma,
    cortes: Vec<OpcaoDeCorte>,
    editando: Option<&str>,
) -> Rascunho {
    Rascunho {
        alvo: Handle::new(7),
        prancha,
        obra: SeloObra::default(),
        editando: editando.map(str::to_owned),
        cortes,
        pdf: false,
        avisos: Vec::new(),
    }
}

/// Campos da janela como a resposta traria: planta marcada, formato automático, sem corte marcado.
fn campos_base(nome: &str) -> CamposJanela {
    CamposJanela {
        nome: nome.to_owned(),
        formato: 0,
        escala: String::new(),
        planta: true,
        teto: false,
        ocultas: true,
        coordenadas: true,
        frontal: VistaCampos {
            mostrar: false,
            inverter: false,
            nome: String::new(),
        },
        lateral: VistaCampos {
            mostrar: false,
            inverter: false,
            nome: String::new(),
        },
        cortes: Vec::new(),
        inverter: Vec::new(),
        acao: ACAO_CONTINUAR,
        elevacao: String::new(),
        pdf: false,
    }
}

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() < EPS
}

// --- escala e números digitados ---

#[test]
fn escala_aceita_numero_com_ou_sem_um_para() {
    assert_eq!(escala_do_texto("50"), Ok(Some(50.0)));
    assert_eq!(escala_do_texto("1:50"), Ok(Some(50.0)));
    assert_eq!(escala_do_texto("  1: 100 "), Ok(Some(100.0)));
    let decimal = escala_do_texto("33,33").expect("escala decimal");
    assert!(decimal.is_some_and(|e| perto(e, 33.33)), "{decimal:?}");
}

#[test]
fn escala_vazia_e_automatica_e_texto_ou_limite_e_erro() {
    assert_eq!(escala_do_texto(""), Ok(None));
    assert_eq!(escala_do_texto("   "), Ok(None));
    let erro = escala_do_texto("abc").expect_err("texto não é escala");
    assert!(erro.contains("não é número"), "{erro}");
    assert!(escala_do_texto("0").is_err(), "escala zero passa");
    assert!(escala_do_texto("-5").is_err(), "escala negativa passa");
}

#[test]
fn texto_da_escala_volta_com_virgula_e_sem_zeros() {
    assert_eq!(texto_da_escala(None), "");
    assert_eq!(texto_da_escala(Some(50.0)), "50");
    assert_eq!(texto_da_escala(Some(62.5)), "62,5");
    assert_eq!(texto_da_escala(Some(33.333_333)), "33,33");
}

#[test]
fn numero_da_elevacao_aceita_virgula_e_recusa_nao_finito() {
    assert!(numero_do_texto("109,00").is_ok_and(|v| perto(v, 109.0)));
    assert!(numero_do_texto(" 2,5 ").is_ok_and(|v| perto(v, 2.5)));
    assert!(numero_do_texto("abc").is_err());
    assert!(numero_do_texto("inf").is_err(), "infinito passa");
}

// --- letras, inversão e coincidência ---

#[test]
fn letras_mantem_as_gravadas_e_dao_as_livres_aos_novos() {
    let gravado = |letra: &str| OpcaoDeCorte {
        letra: Some(letra.to_owned()),
        olhar: [0.0, 1.0, 0.0],
        plano: 0.5,
        origem: OrigemDoCorte::Gravado,
        marcado: true,
    };
    let mut cortes = vec![
        gravado("A"),
        gravado("C"),
        corte([1.0, 0.0, 0.0], 0.2, OrigemDoCorte::Sugerido, true),
        corte([1.0, 0.0, 0.0], 0.4, OrigemDoCorte::Acrescentado, true),
    ];
    atribuir_letras(&mut cortes);
    let letras: Vec<Option<String>> = cortes.iter().map(|c| c.letra.clone()).collect();
    assert_eq!(
        letras,
        [
            Some("A".to_owned()),
            Some("C".to_owned()),
            Some("B".to_owned()),
            Some("D".to_owned())
        ]
    );
}

#[test]
fn corte_desmarcado_nao_tem_letra() {
    let mut cortes = vec![
        corte([1.0, 0.0, 0.0], 0.2, OrigemDoCorte::Sugerido, false),
        corte([1.0, 0.0, 0.0], 0.4, OrigemDoCorte::Sugerido, true),
    ];
    atribuir_letras(&mut cortes);
    assert_eq!(cortes.first().and_then(|c| c.letra.clone()), None);
    assert_eq!(
        cortes.get(1).and_then(|c| c.letra.clone()).as_deref(),
        Some("A")
    );
}

#[test]
fn inverter_duas_vezes_volta_ao_mesmo_corte() {
    let mut c = corte([0.6, 0.8, 0.0], 0.7, OrigemDoCorte::Sugerido, true);
    let antes = c.clone();
    inverter(&mut c);
    assert_eq!(c.olhar, [-0.6, -0.8, 0.0]);
    assert!(perto(c.plano, -0.7));
    inverter(&mut c);
    assert_eq!(c, antes);
}

#[test]
fn coincidencia_aceita_o_mesmo_corte_com_olhar_oposto_e_recusa_o_resto() {
    // Mesmo plano, olhar oposto: é o mesmo corte.
    assert!(coincide([1.0, 0.0, 0.0], 0.5, [-1.0, 0.0, 0.0], -0.5));
    // Planos a menos de 1 mm: coincide. A 2 mm, não.
    assert!(coincide([0.0, 1.0, 0.0], 0.5, [0.0, 1.0, 0.0], 0.5004));
    assert!(!coincide([0.0, 1.0, 0.0], 0.5, [0.0, 1.0, 0.0], 0.502));
    // Paralelos com planos diferentes: não.
    assert!(!coincide([0.0, 1.0, 0.0], 0.5, [0.0, 1.0, 0.0], 0.6));
    // Olhares que não são paralelos: não.
    assert!(!coincide([1.0, 0.0, 0.0], 0.5, [0.0, 1.0, 0.0], 0.5));
    // Olhar nulo: não coincide com nada.
    assert!(!coincide([0.0, 0.0, 0.0], 0.5, [0.0, 1.0, 0.0], 0.5));
}

#[test]
fn lista_da_edicao_poe_os_gravados_e_so_as_sugestoes_novas_desmarcadas() {
    let gravados = vec![OpcaoDeCorte {
        letra: Some("A".to_owned()),
        olhar: [0.0, 1.0, 0.0],
        plano: 0.5,
        origem: OrigemDoCorte::Gravado,
        marcado: true,
    }];
    let sugeridos = vec![
        corte([0.0, -1.0, 0.0], -0.5, OrigemDoCorte::Sugerido, true),
        corte([1.0, 0.0, 0.0], 0.3, OrigemDoCorte::Sugerido, true),
    ];
    let lista = lista_da_edicao(gravados, sugeridos);
    assert_eq!(lista.len(), 2, "{lista:?}");
    assert!(lista.first().is_some_and(|c| c.marcado));
    let novo = lista.get(1).expect("sugestão nova");
    assert!(!novo.marcado && novo.letra.is_none(), "{novo:?}");
}

// --- cortes por dois pontos e por elevação ---

#[test]
fn corte_vertical_pela_direcao_do_eixo_alinha_e_olha_para_a_esquerda() {
    // Do ponto 1 ao 2 segue o eixo X: o olhar é +Y, o plano é y = 0,5.
    let c = corte_vertical([0.0, 0.5, 0.0], [1.0, 0.5, 0.0], EIXOS_RETOS, &cubo()).expect("corte");
    assert!(c.alinhado);
    assert_eq!(c.olhar, [0.0, 1.0, 0.0]);
    assert!(perto(c.plano, 0.5), "{}", c.plano);
}

#[test]
fn corte_vertical_de_cima_para_baixo_alinha_ao_eixo_y_com_olhar_para_x() {
    let c = corte_vertical([0.5, 1.0, 0.0], [0.5, 0.0, 0.0], EIXOS_RETOS, &cubo()).expect("corte");
    assert!(c.alinhado);
    assert_eq!(c.olhar, [1.0, 0.0, 0.0]);
    assert!(perto(c.plano, 0.5), "{}", c.plano);
}

#[test]
fn corte_vertical_quase_no_eixo_alinha_e_a_partir_de_1_grau_nao() {
    let tg = |graus: f64| graus.to_radians().tan();
    let quase = corte_vertical(
        [0.0, 0.5, 0.0],
        [1.0, 0.5 + tg(0.9), 0.0],
        EIXOS_RETOS,
        &cubo(),
    );
    assert!(quase.is_ok_and(|c| c.alinhado));
    let longe = corte_vertical(
        [0.0, 0.5, 0.0],
        [1.0, 0.5 + tg(1.1), 0.0],
        EIXOS_RETOS,
        &cubo(),
    );
    assert!(longe.is_ok_and(|c| !c.alinhado));
}

#[test]
fn corte_vertical_fora_da_peca_ou_curto_demais_e_erro() {
    let fora = corte_vertical([0.0, 2.0, 0.0], [1.0, 2.0, 0.0], EIXOS_RETOS, &cubo())
        .expect_err("plano longe da peça");
    assert_eq!(fora, "o corte não passa pela peça");
    let curto = corte_vertical([0.0, 0.0, 0.0], [0.005, 0.0, 0.0], EIXOS_RETOS, &cubo())
        .expect_err("dois pontos a menos de 1 cm");
    assert!(curto.contains("menos de 1 cm"), "{curto}");
}

#[test]
fn corte_vertical_com_coordenadas_de_utm_acha_o_plano_certo() {
    // Peça na UTM: X ~ 500 000 m, Y ~ 7 000 000 m. A precisão de 1 mm ainda vale.
    let (x0, y0) = (500_000.0, 7_000_000.0);
    let vertices: Vec<[f64; 3]> = cubo()
        .into_iter()
        .map(|v| [v[0] + x0, v[1] + y0, v[2]])
        .collect();
    let c = corte_vertical(
        [x0, y0 + 0.5, 0.0],
        [x0 + 1.0, y0 + 0.5, 0.0],
        EIXOS_RETOS,
        &vertices,
    )
    .expect("corte na UTM");
    assert!(c.alinhado);
    assert!(perto(c.plano, y0 + 0.5), "{}", c.plano);
}

#[test]
fn corte_horizontal_so_passa_estritamente_dentro_da_peca() {
    let vertices: Vec<[f64; 3]> = vec![[0.0, 0.0, 100.0], [1.0, 1.0, 109.0]];
    let fora = corte_horizontal(12.0, &vertices).expect_err("elevação fora");
    assert_eq!(
        fora,
        "a elevação 12,00 está fora da peça (de 100,00 a 109,00)"
    );
    assert!(
        corte_horizontal(100.0, &vertices).is_err(),
        "o fundo não conta"
    );
    let dentro = corte_horizontal(105.0, &vertices).expect("elevação dentro");
    assert_eq!(dentro.olhar, [0.0, 0.0, -1.0]);
    assert!(perto(dentro.plano, -105.0));
    assert!(!dentro.alinhado);
}

// --- textos da lista ---

/// Peça de 2 m por 1 m por 1 m (o lado maior é e0), na origem.
fn caixa_2_1_1() -> Geometria {
    let mut v = Vec::new();
    for x in [0.0, 2.0] {
        for y in [0.0, 1.0] {
            for z in [0.0, 1.0] {
                v.push([x, y, z]);
            }
        }
    }
    Geometria {
        vertices: v,
        eixos: EIXOS_RETOS,
    }
}

#[test]
fn texto_transversal_pelo_lado_maior_e_longitudinal_pelo_menor() {
    let geo = caixa_2_1_1();
    // Olhar paralelo ao lado de 2 m (e0): corte transversal. A-A sugerido olha para -e0.
    let a = OpcaoDeCorte {
        letra: Some("A".to_owned()),
        ..corte([-1.0, 0.0, 0.0], -0.5, OrigemDoCorte::Sugerido, true)
    };
    assert_eq!(
        texto_do_corte(&a, &geo),
        "A-A: transversal, a 0,50 m da borda, sugerido"
    );
    // Olhar paralelo ao lado de 1 m (e1): corte longitudinal. B-B sugerido olha para +e1.
    let b = OpcaoDeCorte {
        letra: Some("B".to_owned()),
        ..corte([0.0, 1.0, 0.0], 0.3, OrigemDoCorte::Sugerido, true)
    };
    assert_eq!(
        texto_do_corte(&b, &geo),
        "B-B: longitudinal, a 0,30 m da borda, sugerido"
    );
}

#[test]
fn texto_do_corte_em_peca_girada_longe_da_origem_e_mais_funda_que_larga() {
    // Conta à parte: a peça é a caixa [0, a] x [0, b] nos eixos dela, girada de `graus` e posta em coordenadas de obra.
    // O corte na cota `d` do eixo `k`, com o olhar no sentido `s` do eixo, é perpendicular ao lado `k`.
    for (a, b) in [(3.0, 2.0), (2.0, 3.0), (2.0, 2.0009), (2.0, 2.0011)] {
        for graus in [0.0_f64, 37.437, 90.0, 180.0, 251.0] {
            let (sen, cos) = graus.to_radians().sin_cos();
            let eixos = [[cos, sen, 0.0], [-sen, cos, 0.0]];
            let no_desenho = |x: f64, y: f64, z: f64| {
                [
                    650_000.0 + x * cos - y * sen,
                    7_000_000.0 + x * sen + y * cos,
                    z,
                ]
            };
            let mut vertices = Vec::new();
            for x in [0.0, a] {
                for y in [0.0, b] {
                    vertices.extend([no_desenho(x, y, 0.0), no_desenho(x, y, 1.0)]);
                }
            }
            let geo = Geometria { vertices, eixos };
            let iguais = (b - a).abs() <= 0.001;
            for (k, s, invertido) in [
                (0, -1.0, false),
                (0, 1.0, true),
                (1, 1.0, false),
                (1, -1.0, true),
            ] {
                let d = 0.4;
                let p = if k == 0 {
                    no_desenho(d, 0.0, 0.0)
                } else {
                    no_desenho(0.0, d, 0.0)
                };
                let olhar = eixos[k].map(|x| s * x);
                let plano = olhar[0] * p[0] + olhar[1] * p[1];
                let direcao = match (iguais, k == 0, a > b) {
                    (true, true, _) => "direção 1",
                    (true, false, _) => "direção 2",
                    (false, true, true) | (false, false, false) => "transversal",
                    _ => "longitudinal",
                };
                let fim = if invertido { ", invertido" } else { "" };
                assert_eq!(
                    texto_do_corte(&corte(olhar, plano, OrigemDoCorte::Gravado, true), &geo),
                    format!("{direcao}, a 0,40 m da borda, gravado{fim}"),
                    "{a} x {b}, {graus}°, eixo {k}, sentido {s}"
                );
            }
        }
    }
}

#[test]
fn texto_invertido_fica_depois_da_origem() {
    let geo = caixa_2_1_1();
    // B-B olhando para -e1 é o inverso do sugerido (+e1): «invertido» depois de «gravado».
    let b = OpcaoDeCorte {
        letra: Some("B".to_owned()),
        ..corte([0.0, -1.0, 0.0], -0.3, OrigemDoCorte::Gravado, true)
    };
    assert_eq!(
        texto_do_corte(&b, &geo),
        "B-B: longitudinal, a 0,30 m da borda, gravado, invertido"
    );
    // A-A olhando para +e0 é o inverso do sugerido (-e0): transversal invertido.
    let a = OpcaoDeCorte {
        letra: Some("A".to_owned()),
        ..corte([1.0, 0.0, 0.0], 1.5, OrigemDoCorte::Gravado, true)
    };
    assert_eq!(
        texto_do_corte(&a, &geo),
        "A-A: transversal, a 1,50 m da borda, gravado, invertido"
    );
}

#[test]
fn texto_lados_iguais_diz_direcao_um_ou_dois() {
    let geo = geometria_do_cubo();
    let um = corte([-1.0, 0.0, 0.0], -0.5, OrigemDoCorte::Sugerido, true);
    assert_eq!(
        texto_do_corte(&um, &geo),
        "direção 1, a 0,50 m da borda, sugerido"
    );
    let dois = corte([0.0, 1.0, 0.0], 0.5, OrigemDoCorte::Sugerido, true);
    assert_eq!(
        texto_do_corte(&dois, &geo),
        "direção 2, a 0,50 m da borda, sugerido"
    );
}

#[test]
fn texto_horizontal_so_diz_olhando_para_cima_quando_olha_para_cima() {
    let geo = geometria_do_cubo();
    let cima = corte([0.0, 0.0, 1.0], 3.0, OrigemDoCorte::Gravado, true);
    assert_eq!(
        texto_do_corte(&cima, &geo),
        "horizontal na EL. 3,00, olhando para cima, gravado"
    );
    let baixo = corte([0.0, 0.0, -1.0], -3.0, OrigemDoCorte::Gravado, true);
    assert_eq!(
        texto_do_corte(&baixo, &geo),
        "horizontal na EL. 3,00, gravado"
    );
}

#[test]
fn texto_do_corte_vertical_paralelo_diz_a_distancia_da_borda() {
    let c = OpcaoDeCorte {
        letra: Some("A".to_owned()),
        ..corte([0.0, 1.0, 0.0], 0.5, OrigemDoCorte::Sugerido, true)
    };
    assert_eq!(
        texto_do_corte(&c, &geometria_do_cubo()),
        "A-A: direção 2, a 0,50 m da borda, sugerido"
    );
}

#[test]
fn texto_do_corte_horizontal_e_inclinado() {
    let geo = geometria_do_cubo();
    let horizontal = corte([0.0, 0.0, -1.0], -1.09, OrigemDoCorte::Gravado, true);
    assert_eq!(
        texto_do_corte(&horizontal, &geo),
        "horizontal na EL. 1,09, gravado"
    );
    // Olhar (0,6; 0,8): não é paralelo a X nem a Y; o ângulo com X é 36,9°.
    let inclinado = corte([0.6, 0.8, 0.0], 0.2, OrigemDoCorte::Acrescentado, true);
    assert_eq!(
        texto_do_corte(&inclinado, &geo),
        "vertical inclinado 36,9°, acrescentado"
    );
}

#[test]
fn textos_iguais_da_lista_ganham_numero() {
    let geo = geometria_do_cubo();
    let cortes = vec![
        corte([0.0, 1.0, 0.0], 0.5, OrigemDoCorte::Sugerido, true),
        corte([0.0, 1.0, 0.0], 0.5, OrigemDoCorte::Sugerido, true),
        corte([0.0, 1.0, 0.0], 0.5, OrigemDoCorte::Sugerido, true),
    ];
    let textos = textos_da_lista(&cortes, &geo);
    assert_eq!(
        textos,
        [
            "direção 2, a 0,50 m da borda, sugerido",
            "direção 2, a 0,50 m da borda, sugerido (2)",
            "direção 2, a 0,50 m da borda, sugerido (3)",
        ]
    );
}

// --- campos da janela e aplicação da resposta ---

#[test]
fn campos_do_rascunho_marcam_a_lista_e_tiram_o_formato_automatico() {
    let mut prancha = prancha_base("P1");
    prancha.formato = Some(FormatoFolha::A2);
    prancha.escala = Some(50.0);
    let cortes = vec![
        corte([1.0, 0.0, 0.0], 0.2, OrigemDoCorte::Sugerido, true),
        corte([1.0, 0.0, 0.0], 0.4, OrigemDoCorte::Sugerido, false),
        corte([1.0, 0.0, 0.0], 0.6, OrigemDoCorte::Sugerido, true),
    ];
    let campos = campos_de_rascunho(&rascunho_de(prancha, cortes, None));
    assert_eq!(campos.formato, 2);
    assert_eq!(campos.escala, "50");
    assert_eq!(campos.cortes, vec![0, 2]);
    assert_eq!(campos.acao, ACAO_CONTINUAR);
}

#[test]
fn aplicar_janela_sem_vista_nem_corte_marcado_e_erro() {
    let r = rascunho_de(prancha_base("P1"), Vec::new(), None);
    let mut c = campos_base("P1");
    c.planta = false;
    let erro = aplicar_janela(&r, &c, &[]).expect_err("nada marcado");
    assert_eq!(erro, "marque pelo menos uma vista ou um corte");
}

#[test]
fn aplicar_janela_recusa_nome_repetido_sem_diferenca_de_maiuscula() {
    let r = rascunho_de(prancha_base("P1"), Vec::new(), None);
    let c = campos_base("p1");
    let nomes = vec!["P1".to_owned()];
    let erro = aplicar_janela(&r, &c, &nomes).expect_err("nome repetido");
    assert!(erro.contains("já existe a prancha"), "{erro}");
}

#[test]
fn aplicar_janela_com_escala_ruim_e_erro_e_com_escala_boa_grava() {
    let r = rascunho_de(prancha_base("P1"), Vec::new(), None);
    let mut c = campos_base("P1");
    c.escala = "abc".to_owned();
    assert!(aplicar_janela(&r, &c, &[]).is_err());
    c.escala = "1:50".to_owned();
    let nova = aplicar_janela(&r, &c, &[]).expect("escala boa");
    assert_eq!(nova.prancha.escala, Some(50.0));
}

#[test]
fn aplicar_janela_inverte_antes_de_marcar_e_da_letra_ao_marcado() {
    let cortes = vec![corte([0.0, 1.0, 0.0], 0.5, OrigemDoCorte::Sugerido, false)];
    let r = rascunho_de(prancha_base("P1"), cortes, None);
    let mut c = campos_base("P1");
    c.inverter = vec![0];
    c.cortes = vec![0];
    let nova = aplicar_janela(&r, &c, &[]).expect("resposta");
    let primeiro = nova.cortes.first().expect("um corte");
    assert_eq!(primeiro.olhar, [0.0, -1.0, 0.0]);
    assert!(perto(primeiro.plano, -0.5));
    assert_eq!(primeiro.letra.as_deref(), Some("A"));
    assert!(primeiro.marcado);
}

#[test]
fn aplicar_janela_na_edicao_nao_troca_o_nome() {
    let r = rascunho_de(prancha_base("P1"), Vec::new(), Some("P1"));
    let c = campos_base("OUTRO");
    let nova = aplicar_janela(&r, &c, &[]).expect("edição");
    assert_eq!(nova.prancha.nome, "P1");
}

#[test]
fn aplicar_selo_passa_das_tres_notas_livres_so_as_que_ja_estavam_la() {
    let mut prancha = prancha_base("P1");
    prancha.notas.livre = vec!["a".into(), "b".into(), "c".into(), "d".into()];
    let r = rascunho_de(prancha, Vec::new(), Some("P1"));
    let c = CamposSelo {
        livre: vec!["  x  ".into(), String::new(), String::new()],
        ..CamposSelo::default()
    };
    let nova = aplicar_selo(&r, &c).expect("selo");
    assert_eq!(nova.prancha.notas.livre, ["x", "d"]);
}

#[test]
fn campos_do_selo_na_criacao_trazem_o_titulo_da_peca() {
    let r = rascunho_de(prancha_base("P1"), Vec::new(), None);
    let c = campos_selo_de_rascunho(&r);
    assert_eq!(c.titulo, "FÔRMA: B1");
    let editando = rascunho_de(prancha_base("P1"), Vec::new(), Some("P1"));
    assert_eq!(campos_selo_de_rascunho(&editando).titulo, "");
}

#[test]
fn prancha_do_desenho_leva_so_os_cortes_marcados_com_letra() {
    let cortes = vec![
        OpcaoDeCorte {
            letra: Some("A".to_owned()),
            ..corte([0.0, 1.0, 0.0], 0.5, OrigemDoCorte::Sugerido, true)
        },
        corte([1.0, 0.0, 0.0], 0.2, OrigemDoCorte::Sugerido, false),
    ];
    let r = rascunho_de(prancha_base("P1"), cortes, None);
    let prancha = prancha_do_rascunho(&r).expect("prancha");
    assert_eq!(prancha.cortes.len(), 1);
    assert_eq!(prancha.cortes.first().map(|c| c.letra.as_str()), Some("A"));
    let marcado_sem_letra = rascunho_de(
        prancha_base("P1"),
        vec![corte([0.0, 1.0, 0.0], 0.5, OrigemDoCorte::Sugerido, true)],
        None,
    );
    assert!(prancha_do_rascunho(&marcado_sem_letra).is_err());
}

#[test]
fn texto_da_peca_tem_o_nome_virgula_e_duas_casas() {
    assert_eq!(
        texto_da_peca("BLOCO 2", 578.094, 482.15),
        "Peça BLOCO 2: 578,09 m³ de concreto, 482,15 m² de fôrma"
    );
}

#[test]
fn mapa_de_resposta_vira_campos_crus() {
    let mut mapa: HashMap<String, DialogValue> = HashMap::new();
    mapa.insert(ID_NOME.to_owned(), DialogValue::Text(" P2 ".to_owned()));
    mapa.insert(ID_ESCALA.to_owned(), DialogValue::Text("abc".to_owned()));
    mapa.insert(ID_PLANTA.to_owned(), DialogValue::Bool(true));
    mapa.insert(
        ID_CORTES.to_owned(),
        DialogValue::MultiChoice {
            indices: vec![1, 2],
            texts: vec!["b".into(), "c".into()],
        },
    );
    let atual = campos_base("P1");
    let campos = campos_da_mapa(&mapa, &atual, false);
    assert_eq!(campos.nome, " P2 ", "o nome é o que o usuário digitou");
    assert_eq!(campos.escala, "abc");
    assert!(campos.planta);
    assert_eq!(campos.cortes, vec![1, 2]);
    // Na edição o nome é o gravado, não o que veio no mapa.
    let editando = campos_da_mapa(&mapa, &atual, true);
    assert_eq!(editando.nome, "P1");
}

#[test]
fn selo_cru_le_o_obra_e_as_tres_notas() {
    let mut mapa: HashMap<String, DialogValue> = HashMap::new();
    mapa.insert(ID_OBRA.to_owned(), DialogValue::Text("USINA".to_owned()));
    mapa.insert("livre_2".to_owned(), DialogValue::Text("nota".to_owned()));
    let c = campos_selo_da_mapa(&mapa);
    assert_eq!(c.obra.obra, "USINA");
    assert_eq!(c.livre, ["", "nota", ""]);
}

// --- guarda de passos (conferir) ---

#[test]
fn passo_guardado_vale_ate_vencer_e_ausente_e_ausente() {
    let agora = Instant::now();
    assert_eq!(conferir::<u8>(None, agora), Guardado::Ausente);
    assert_eq!(conferir(Some((agora, 7u8)), agora), Guardado::Vale(7));
    let antigo = agora
        .checked_sub(Duration::from_secs(60))
        .expect("instante anterior");
    assert_eq!(conferir(Some((antigo, 7u8)), agora), Guardado::Venceu);
}

#[test]
fn norma_e_unitario_dao_o_modulo_e_a_direcao() {
    assert!((norma([3.0, 4.0, 0.0]) - 5.0).abs() < 1e-12);
    assert!((norma([-3.0, 4.0, 0.0]) - 5.0).abs() < 1e-12);
    let (u, m) = unitario([3.0, 12.0, 4.0]).expect("vetor não nulo");
    assert!((m - 13.0).abs() < 1e-12);
    assert!((u[0] - 3.0 / 13.0).abs() < 1e-12);
    assert!((u[1] - 12.0 / 13.0).abs() < 1e-12);
    assert!((u[2] - 4.0 / 13.0).abs() < 1e-12);
}

#[test]
fn unitario_recusa_nulo_no_limite_e_nao_finito() {
    assert!(unitario([0.0, 0.0, 0.0]).is_none());
    // No limite do nulo não há direção; logo acima, há.
    assert!(unitario([civil_base::tol::NULO_VISTA, 0.0, 0.0]).is_none());
    assert!(unitario([2.0 * civil_base::tol::NULO_VISTA, 0.0, 0.0]).is_some());
    assert!(unitario([f64::INFINITY, 0.0, 0.0]).is_none());
    assert!(unitario([f64::NAN, 0.0, 0.0]).is_none());
}

#[test]
fn coincide_reconhece_o_mesmo_corte_em_direcao_obliqua() {
    // Olhares paralelos e não alinhados aos eixos, de módulos diferentes, mesmo plano: coincidem.
    assert!(coincide([1.0, 2.0, 2.0], 3.0, [2.0, 4.0, 4.0], 6.0));
    // Mesmo olhar, plano deslocado de 1 cm: não coincide.
    assert!(!coincide([1.0, 2.0, 2.0], 3.0, [2.0, 4.0, 4.0], 6.1));
}

// --- testes que matam os mutantes sobreviventes da rodada de 2C3 (correção 1, item 4) ---

/// Host com o cubo de 1 m como a peça `B1` (mesmo preparo de `forma_prancha_comando/testes.rs`).
fn host_com_peca_b1() -> (crate::teste_host::FakeHost, Handle) {
    use crate::bim::APP_XDATA_BIM;
    use crate::concreto_solido::testes_forma::{caixa_em_ordem, host_com};
    use civil_bim::TipoElementoBim;
    use ocs_plugin_api::host::{ExtendedDataRecord, HostApi, XDataValue};
    let (mut host, h) = host_com(&caixa_em_ordem());
    let mut reg = ExtendedDataRecord::new(APP_XDATA_BIM);
    reg.add_value(XDataValue::String("B1".to_owned()));
    reg.add_value(XDataValue::String(
        TipoElementoBim::SolidoLivre.rotulo().to_owned(),
    ));
    assert!(host.write_record(h, reg));
    let preparado = crate::concreto_solido::extrair(&mut host, h, true).expect("extrai o cubo");
    let assinatura = crate::concreto_registro::assinatura_do_handle(&host, h).expect("assinatura");
    let registro = crate::concreto_registro::Registro::novo(
        "B1", "Térreo", 30.0, true, h, assinatura, &preparado,
    );
    crate::concreto_registro::gravar(&mut host, &registro).expect("grava o concreto");
    (host, h)
}

#[test]
fn coincide_compara_olhares_nao_alinhados_com_a_norma_do_olhar() {
    // a = (1,2,3) com plano 1 e b = 2a com plano 2: o mesmo corte (plano normalizado 1/√14).
    assert!(coincide([1.0, 2.0, 3.0], 1.0, [2.0, 4.0, 6.0], 2.0));
    // Sentido oposto: b = -2a com plano -2 é o mesmo corte; com plano +2 não é.
    assert!(coincide([1.0, 2.0, 3.0], 1.0, [-2.0, -4.0, -6.0], -2.0));
    assert!(!coincide([1.0, 2.0, 3.0], 1.0, [-2.0, -4.0, -6.0], 2.0));
    // Não paralelos, mesmo com planos parecidos: não.
    assert!(!coincide([1.0, 2.0, 3.0], 1.0, [1.0, 0.0, 0.0], 1.0));
}

#[test]
fn inverter_troca_o_sinal_das_tres_componentes_do_olhar() {
    let mut c = corte([0.6, 0.8, 0.3], 0.7, OrigemDoCorte::Sugerido, true);
    inverter(&mut c);
    assert_eq!(c.olhar, [-0.6, -0.8, -0.3]);
}

#[test]
fn gravado_desmarcado_perde_a_letra_e_libera_a_a_para_a_sugestao() {
    let mut cortes = vec![
        OpcaoDeCorte {
            letra: Some("A".to_owned()),
            olhar: [0.0, 1.0, 0.0],
            plano: 0.5,
            origem: OrigemDoCorte::Gravado,
            marcado: false,
        },
        corte([1.0, 0.0, 0.0], 0.2, OrigemDoCorte::Sugerido, true),
    ];
    atribuir_letras(&mut cortes);
    assert_eq!(cortes.first().and_then(|c| c.letra.clone()), None);
    assert_eq!(
        cortes.get(1).and_then(|c| c.letra.clone()).as_deref(),
        Some("A")
    );
}

#[test]
fn lista_da_edicao_esconde_a_sugestao_repetida_e_guarda_a_nova_com_letra_vazia() {
    let gravados = vec![OpcaoDeCorte {
        letra: Some("A".to_owned()),
        olhar: [0.0, 1.0, 0.0],
        plano: 0.5,
        origem: OrigemDoCorte::Gravado,
        marcado: true,
    }];
    let sugeridos = vec![
        OpcaoDeCorte {
            letra: Some("Z".to_owned()),
            ..corte([0.0, -1.0, 0.0], -0.5, OrigemDoCorte::Sugerido, true)
        },
        OpcaoDeCorte {
            letra: Some("Z".to_owned()),
            ..corte([1.0, 0.0, 0.0], 0.3, OrigemDoCorte::Sugerido, true)
        },
    ];
    let lista = lista_da_edicao(gravados, sugeridos);
    assert_eq!(lista.len(), 2, "{lista:?}");
    let nova = lista.get(1).expect("sugestão nova");
    assert_eq!(nova.olhar, [1.0, 0.0, 0.0]);
    assert!(nova.letra.is_none() && !nova.marcado, "{nova:?}");
}

#[test]
fn sugestoes_no_desenho_somam_a_origem_da_peca_a_cada_plano() {
    let (mut host, h) = host_com_peca_b1();
    let pronta = crate::forma_registro::garantir(&mut host, h).expect("forma pronta");
    // Peça longe da origem do arquivo (coordenadas de obra): a origem de trabalho sai dela. Desloca vértices e pontos
    // das faces planas, como o arquivo faria.
    let mut malha = pronta.forma.malha.clone();
    for v in malha.vertices.iter_mut() {
        v[0] += 500_000.0;
        v[1] += 7_000_000.0;
    }
    for s in malha.superficies.iter_mut() {
        if let aco_lista::forma_vista::SuperficieFace::Plano { ponto, .. } = s {
            ponto[0] += 500_000.0;
            ponto[1] += 7_000_000.0;
        }
    }
    let pc = PecaForma::nova(&malha).expect("peça deslocada");
    let origem = pc.origem();
    let no_desenho = opcoes_sugeridas(&pc, &pc.referencial());
    let crus = sugerir_cortes(&pc, &pc.referencial());
    assert!(!no_desenho.is_empty(), "a peça tem sugestões de corte");
    assert_eq!(no_desenho.len(), crus.len());
    for (o, c) in no_desenho.iter().zip(crus.iter()) {
        assert_eq!(o.olhar, c.olhar);
        assert!(
            perto(o.plano, c.plano + olhar_dot(c.olhar, origem)),
            "{o:?}"
        );
    }
    // A origem tem de pesar: senão a soma e a subtração dariam o mesmo.
    assert!(
        no_desenho
            .iter()
            .any(|o| olhar_dot(o.olhar, origem).abs() > EPS),
        "origem {origem:?}"
    );
}

#[test]
fn corte_vertical_no_comprimento_minimo_exato_ainda_vale() {
    let m = tol::COMPRIMENTO_MIN_DIRECAO_CORTE_PECA;
    let c = corte_vertical([0.0, 0.5, 0.0], [m, 0.5, 0.0], EIXOS_RETOS, &cubo())
        .expect("dois pontos a exatamente 1 cm valem");
    assert!(c.alinhado);
}

#[test]
fn corte_vertical_oblíquo_normaliza_a_direcao_do_segmento() {
    // Do (0,0) ao (2,2): o segmento tem 2√2; a direção (1/√2; 1/√2) está a 45° dos eixos, sem alinhar.
    let s = 1.0 / 2f64.sqrt();
    let c = corte_vertical([0.0, 0.0, 0.0], [2.0, 2.0, 0.0], EIXOS_RETOS, &cubo()).expect("corte");
    assert!(!c.alinhado);
    assert!(
        perto(c.olhar[0], -s) && perto(c.olhar[1], s),
        "{:?}",
        c.olhar
    );
    assert!(perto(c.olhar[2], 0.0));
}

#[test]
fn eixo_de_comprimento_qualquer_da_mesma_direcao_depois_de_normalizado() {
    // Eixo X com comprimento 2: a direção é a mesma do eixo unitário, então o olhar sai (0,1,0).
    let eixos = [[2.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let c = corte_vertical([0.0, 0.5, 0.0], [1.0, 0.5, 0.0], eixos, &cubo()).expect("corte");
    assert!(c.alinhado);
    assert_eq!(c.olhar, [0.0, 1.0, 0.0]);
    // Eixo Y com comprimento 2, segmento de baixo para cima.
    let eixos = [[0.0, 2.0, 0.0], [1.0, 0.0, 0.0]];
    let c = corte_vertical([0.5, 0.0, 0.0], [0.5, 1.0, 0.0], eixos, &cubo()).expect("corte Y");
    assert!(c.alinhado);
    assert_eq!(c.olhar, [-1.0, 0.0, 0.0]);
    assert!(perto(c.plano, -0.5), "{}", c.plano);
}

#[test]
fn corte_vertical_alinha_com_eixo_oblíquo_e_nao_com_o_seu_espelho() {
    // Eixo (0,6; 0,8) e segmento na mesma direção: alinha, e o olhar sai (-0,8; 0,6).
    let eixos = [[0.6, 0.8, 0.0], [0.0, 1.0, 0.0]];
    let c = corte_vertical([0.0, 0.0, 0.0], [0.6, 0.8, 0.0], eixos, &cubo()).expect("corte");
    assert!(c.alinhado);
    assert!(
        perto(c.olhar[0], -0.8) && perto(c.olhar[1], 0.6),
        "{:?}",
        c.olhar
    );
}

#[test]
fn corte_vertical_de_sentido_contrario_ao_eixo_olha_para_o_outro_lado() {
    // Do (1; 0,5) ao (0; 0,5): anda contra o eixo X, então o olhar é -Y.
    let c = corte_vertical([1.0, 0.5, 0.0], [0.0, 0.5, 0.0], EIXOS_RETOS, &cubo()).expect("corte");
    assert!(c.alinhado);
    assert_eq!(c.olhar, [0.0, -1.0, 0.0]);
    assert!(perto(c.plano, -0.5), "{}", c.plano);
}

#[test]
fn corte_vertical_na_margem_de_um_mm_ou_no_limite_exato_e_erro() {
    let f = tol::PLANO_CORTE_FORMA_M;
    // Plano a exatamente 1 mm da face, ou a menos, não passa: precisa estar estritamente dentro.
    for x in [f, 1.0 - f, f / 2.0, 1.0 - f / 2.0] {
        let r = corte_vertical([x, 1.0, 0.0], [x, 0.0, 0.0], EIXOS_RETOS, &cubo());
        assert!(r.is_err(), "plano {x} devia ser recusado");
    }
    let dentro = corte_vertical(
        [2.0 * f, 1.0, 0.0],
        [2.0 * f, 0.0, 0.0],
        EIXOS_RETOS,
        &cubo(),
    );
    assert!(dentro.is_ok(), "2 mm para dentro passa");
}

#[test]
fn corte_horizontal_nas_faces_exatas_da_peca_e_erro() {
    assert!(corte_horizontal(0.0, &cubo()).is_err());
    assert!(corte_horizontal(1.0, &cubo()).is_err());
}

#[test]
fn texto_vertical_so_com_olhar_acima_de_meio_no_eixo_z_e_horizontal() {
    // Componente z de exatamente 0,5 não é horizontal (o limite é estrito).
    let vertical = OpcaoDeCorte {
        letra: Some("A".to_owned()),
        ..corte([0.0, 0.0, 0.5], 0.2, OrigemDoCorte::Sugerido, true)
    };
    assert_eq!(
        texto_do_corte(&vertical, &geometria_do_cubo()),
        "A-A: direção 1, a 0,20 m da borda, sugerido"
    );
    let horizontal = corte([0.0, 0.0, 0.6], 0.6, OrigemDoCorte::Sugerido, true);
    assert!(
        texto_do_corte(&horizontal, &geometria_do_cubo()).starts_with("horizontal na EL."),
        "acima de 0,5 é horizontal"
    );
}

#[test]
fn texto_inclinado_mede_o_angulo_com_o_primeiro_eixo() {
    // Olhar (0,6; 0,8): a linha é (-0,8; 0,6). Com o eixo (0,6; 0,8) ela faz 90°; com o eixo X, 36,9°.
    let geo = Geometria {
        vertices: cubo(),
        eixos: [[0.6, 0.8, 0.0], [0.0, 1.0, 0.0]],
    };
    let c = corte([0.6, 0.8, 0.0], 0.2, OrigemDoCorte::Acrescentado, true);
    assert_eq!(
        texto_do_corte(&c, &geo),
        "vertical inclinado 90,0°, acrescentado"
    );
}

#[test]
fn texto_paralelo_a_eixo_obliquo_diz_a_distancia_da_borda() {
    let geo = Geometria {
        vertices: cubo(),
        eixos: [[0.6, 0.8, 0.0], [0.0, 1.0, 0.0]],
    };
    // Olhar (-0,8; 0,6): a linha é (-0,6; -0,8), paralela ao eixo (0,6; 0,8).
    let c = corte([-0.8, 0.6, 0.0], 0.0, OrigemDoCorte::Gravado, true);
    assert_eq!(
        texto_do_corte(&c, &geo),
        "longitudinal, a 0,80 m da borda, gravado"
    );
}

#[test]
fn texto_inclinado_com_eixo_oblíquo_usa_o_seno_com_o_sinal_certo() {
    // Olhar (-0,8; -0,6): a linha (0,6; -0,8) faz asin(0,96) = 73,7° com o eixo (0,6; 0,8).
    let geo = Geometria {
        vertices: cubo(),
        eixos: [[0.6, 0.8, 0.0], [0.0, 1.0, 0.0]],
    };
    let c = corte([-0.8, -0.6, 0.0], 0.0, OrigemDoCorte::Acrescentado, true);
    assert_eq!(
        texto_do_corte(&c, &geo),
        "vertical inclinado 73,7°, acrescentado"
    );
}

#[test]
fn aplicar_janela_traduz_o_indice_do_formato_e_o_resto_fica_automatico() {
    let r = rascunho_de(prancha_base("P1"), Vec::new(), None);
    let mut c = campos_base("P1");
    for (indice, esperado) in [
        (0_usize, None),
        (1, Some(FormatoFolha::A1)),
        (2, Some(FormatoFolha::A2)),
        (3, Some(FormatoFolha::A3)),
        (4, None),
    ] {
        c.formato = indice;
        let nova = aplicar_janela(&r, &c, &[]).expect("aplica");
        assert_eq!(nova.prancha.formato, esperado, "índice {indice}");
    }
}

#[test]
fn so_teto_frontal_ou_lateral_basta_para_o_desenho() {
    let r = rascunho_de(prancha_base("P1"), Vec::new(), None);
    for (teto, frontal, lateral) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let mut c = campos_base("P1");
        c.planta = false;
        c.teto = teto;
        c.frontal.mostrar = frontal;
        c.lateral.mostrar = lateral;
        assert!(
            aplicar_janela(&r, &c, &[]).is_ok(),
            "teto {teto}, frontal {frontal}, lateral {lateral}"
        );
    }
}

#[test]
fn marcado_so_vale_com_a_caixa_marcada() {
    let mut mapa: HashMap<String, DialogValue> = HashMap::new();
    assert!(!marcado_de(&mapa, "pdf"));
    mapa.insert("pdf".to_owned(), DialogValue::Bool(false));
    assert!(!marcado_de(&mapa, "pdf"));
    mapa.insert("pdf".to_owned(), DialogValue::Bool(true));
    assert!(marcado_de(&mapa, "pdf"));
}

#[test]
fn janelas_dizem_o_seu_comando_e_tem_janela_modal() {
    let r = rascunho_de(prancha_base("P1"), Vec::new(), None);
    let desenho = JanelaDesenho {
        rascunho: r.clone(),
        campos: campos_base("P1"),
        textos: Vec::new(),
        peca: "B1".to_owned(),
        nomes: Vec::new(),
        erro: None,
    };
    assert_eq!(desenho.prompt(), comando::COMANDO);
    assert!(desenho.modal_dialog().is_some());
    let selo = JanelaSelo {
        rascunho: r,
        campos: CamposSelo::default(),
        erro: None,
    };
    assert_eq!(selo.prompt(), comando::COMANDO);
    assert!(selo.modal_dialog().is_some());
    let refazer = JanelaRefazer {
        opcoes: vec!["P1".to_owned()],
        pdf: false,
    };
    assert_eq!(refazer.prompt(), comando::COMANDO_REFAZER);
    assert!(refazer.modal_dialog().is_some());
    let apagar = JanelaApagar {
        nomes: vec!["P1".to_owned()],
    };
    assert_eq!(apagar.prompt(), comando::COMANDO_APAGAR);
    assert!(apagar.modal_dialog().is_some());
}

#[test]
fn acao_horizontal_volta_a_janela_de_corte_e_as_outras_vao_ao_selo() {
    let _g = comando::testes::trava();
    let mut mapa: HashMap<String, DialogValue> = HashMap::new();
    mapa.insert(ID_NOME.to_owned(), DialogValue::Text("P1".to_owned()));
    mapa.insert(ID_ESCALA.to_owned(), DialogValue::Text(String::new()));
    mapa.insert(ID_PLANTA.to_owned(), DialogValue::Bool(true));
    mapa.insert(ID_ELEVACAO.to_owned(), DialogValue::Text("1,00".to_owned()));
    let mut janela = JanelaDesenho {
        rascunho: rascunho_de(prancha_base("P1"), Vec::new(), None),
        campos: campos_base("P1"),
        textos: Vec::new(),
        peca: "B1".to_owned(),
        nomes: Vec::new(),
        erro: None,
    };
    mapa.insert(
        ID_ACAO.to_owned(),
        DialogValue::Choice {
            index: ACAO_HORIZONTAL,
            text: "horizontal".to_owned(),
        },
    );
    let passo = janela.on_dialog_response(DialogResponse::Submitted(mapa.clone()));
    assert!(
        matches!(&passo, CommandStep::Dispatch(c) if c == comando::COMANDO_JANELA),
        "horizontal: {passo:?}"
    );
    mapa.insert(
        ID_ACAO.to_owned(),
        DialogValue::Choice {
            index: ACAO_CONTINUAR,
            text: "continuar".to_owned(),
        },
    );
    let passo = janela.on_dialog_response(DialogResponse::Submitted(mapa));
    assert!(
        matches!(&passo, CommandStep::Dispatch(c) if c == comando::COMANDO_SELO),
        "continuar: {passo:?}"
    );
}

#[test]
fn coincide_ve_cada_componente_do_produto_vetorial_quase_nulo() {
    // Ângulo de 1e-7 rad (abaixo de ANGULO_FORMA) em cada plano: a componente que sobra é pequena e não zero.
    let quase = 1e-7;
    assert!(coincide([1.0, 0.0, 0.0], 0.5, [1.0, quase, 0.0], 0.5), "cz");
    assert!(coincide([1.0, 0.0, 0.0], 0.5, [1.0, 0.0, quase], 0.5), "cy");
    assert!(coincide([0.0, 1.0, 0.0], 0.5, [0.0, 1.0, quase], 0.5), "cx");
    // Com ângulo de 1e-5 rad (acima do limite): não coincide.
    assert!(!coincide([1.0, 0.0, 0.0], 0.5, [1.0, 1e-5, 0.0], 0.5));
}

#[test]
fn coincide_com_sentido_oposto_no_eixo_y() {
    // a = -Y com plano 0,5 e b = +Y com plano -0,5 são o mesmo corte; com +0,5 não.
    assert!(coincide([0.0, -1.0, 0.0], 0.5, [0.0, 1.0, 0.0], -0.5));
    assert!(!coincide([0.0, -1.0, 0.0], 0.5, [0.0, 1.0, 0.0], 0.5));
}

#[test]
fn coincide_recusa_direcoes_nao_paralelas_com_planos_iguais_em_cada_componente() {
    // Planos iguais depois de normalizar (0,5 em cada um): só a direção decide. A norma de cada b é √5.
    assert!(
        !coincide([1.0, 0.0, 0.0], 0.5, [2.0, 0.0, 1.0], 0.5 * 5.0_f64.sqrt()),
        "cy"
    );
    assert!(
        !coincide([1.0, 0.0, 0.0], 0.5, [2.0, 1.0, 0.0], 0.5 * 5.0_f64.sqrt()),
        "cz"
    );
    assert!(
        !coincide([0.0, 1.0, 0.0], 0.5, [0.0, 2.0, 1.0], 0.5 * 5.0_f64.sqrt()),
        "cx"
    );
}

#[test]
fn coincide_no_mesmo_sentido_com_eixo_z_negativo_nao_troca_o_sinal() {
    // a = -Z e b = -2Z na mesma direção: o produto escalar é +1 e o plano de b (1,0 / 2) é 0,5.
    assert!(coincide([0.0, 0.0, -1.0], 0.5, [0.0, 0.0, -2.0], 1.0));
}

// --- revisão da 2C3 ---

#[test]
fn aplicar_janela_leva_a_caixa_do_pdf_para_o_rascunho() {
    let mut r = rascunho_de(prancha_base("P1"), Vec::new(), None);
    r.pdf = true;
    let mut c = campos_base("P1");
    c.pdf = false;
    assert!(!aplicar_janela(&r, &c, &[]).expect("sem PDF").pdf);
    r.pdf = false;
    c.pdf = true;
    assert!(aplicar_janela(&r, &c, &[]).expect("com PDF").pdf);
}

#[test]
fn gravado_desmarcado_e_marcado_de_novo_volta_com_letra() {
    // O usuário edita P1, desmarca o corte A, dá OK, a janela reabre, ele marca de novo e continua.
    let gravado = OpcaoDeCorte {
        letra: Some("A".to_owned()),
        ..corte([1.0, 0.0, 0.0], 0.2, OrigemDoCorte::Gravado, true)
    };
    let r = rascunho_de(prancha_base("P1"), vec![gravado], Some("P1"));
    let mut c = campos_base("P1");
    let sem = aplicar_janela(&r, &c, &[]).expect("desmarcado");
    assert_eq!(sem.cortes.first().and_then(|x| x.letra.clone()), None);
    c.cortes = vec![0];
    let com = aplicar_janela(&sem, &c, &[]).expect("marcado de novo");
    let prancha = prancha_do_rascunho(&com).expect("o corte tem letra");
    let letras: Vec<&str> = prancha.cortes.iter().map(|x| x.letra.as_str()).collect();
    assert_eq!(letras, ["A"]);
}

#[test]
fn texto_do_corte_invertido_mede_da_mesma_borda() {
    let geo = geometria_do_cubo();
    let mut c = corte([0.0, 1.0, 0.0], 0.2, OrigemDoCorte::Acrescentado, true);
    let antes = texto_do_corte(&c, &geo);
    assert_eq!(antes, "direção 2, a 0,20 m da borda, acrescentado");
    inverter(&mut c);
    assert_eq!(
        texto_do_corte(&c, &geo),
        "direção 2, a 0,20 m da borda, acrescentado, invertido"
    );
    // Peça girada: o eixo é (-0,6; -0,8) e o corte olha contra ele. No eixo, o cubo vai de -1,4 a 0.
    let girada = Geometria {
        vertices: cubo(),
        eixos: [[-0.6, -0.8, 0.0], [0.8, -0.6, 0.0]],
    };
    let mut d = corte([0.6, 0.8, 0.0], 0.5, OrigemDoCorte::Gravado, true);
    let lido = texto_do_corte(&d, &girada);
    assert_eq!(lido, "direção 1, a 0,90 m da borda, gravado");
    inverter(&mut d);
    assert_eq!(
        texto_do_corte(&d, &girada),
        "direção 1, a 0,90 m da borda, gravado, invertido"
    );
}

#[test]
fn corte_horizontal_a_menos_de_um_mm_da_face_e_erro_como_o_vertical() {
    assert!(corte_horizontal(0.0005, &cubo()).is_err());
    let folga = tol::PLANO_CORTE_FORMA_M;
    assert!(corte_horizontal(folga, &cubo()).is_err(), "1 mm exato");
    assert!(corte_horizontal(1.0 - folga, &cubo()).is_err());
    assert!(corte_horizontal(0.9995, &cubo()).is_err());
    assert!(corte_horizontal(0.002, &cubo()).is_ok());
    assert!(corte_horizontal(0.998, &cubo()).is_ok());
}

#[test]
fn escala_aceita_espaco_antes_dos_dois_pontos_e_o_limite_sai_em_portugues() {
    assert_eq!(escala_do_texto("1 : 50"), Ok(Some(50.0)));
    assert!(
        escala_do_texto("2:50").is_err(),
        "só 1:N é escala de prancha"
    );
    assert_eq!(
        escala_do_texto("0"),
        Err("escala 1:0 fora do limite (de 1:0,001 a 1:1000000)".to_owned())
    );
}

#[test]
fn escala_gravada_com_mais_casas_nao_muda_quando_ninguem_mexe_nela() {
    let mut p = prancha_base("P1");
    p.escala = Some(33.333);
    let r = rascunho_de(p, Vec::new(), Some("P1"));
    let c = CamposJanela {
        planta: true,
        ..campos_de_rascunho(&r)
    };
    assert_eq!(c.escala, "33,33");
    let nova = aplicar_janela(&r, &c, &[]).expect("sem mexer");
    assert_eq!(nova.prancha.escala, Some(33.333));
}

#[test]
fn aplicar_janela_recusa_nome_que_da_as_mesmas_folhas() {
    let r = rascunho_de(prancha_base("P1"), Vec::new(), None);
    let erro = aplicar_janela(&r, &campos_base("acao 2"), &["Ação 2".to_owned()])
        .expect_err("as duas dariam TRS-FOR-ACAO-2-01");
    assert_eq!(
        erro,
        "já existe a prancha Ação 2 (acento e maiúscula não fazem diferença); dê outro nome"
    );
}

use std::f64::consts::PI;

use aco_lista::corte::EstiloChamada;
use aco_lista::prancha::{AcoDaPrancha, AcoDasPranchas, LinhaPrancha, distribuir_aco};
use aco_lista::{Aco, Bitola, ListaDeFerros, PosicaoLista};
use ocs_plugin_api::host::EntityType;
use ocs_plugin_api::host::document::entities::{
    BoundaryEdge, BoundaryPath, Circle, CircularArcEdge, Hatch, Line, LwPolyline, Text,
};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};

use super::*;
use crate::armadura_corte::TipoCorte;
use crate::prancha_registro::{PranchaGravada, SeloObra};

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn corte_com(nome: &str, escala: f64) -> CorteGravado {
    CorteGravado {
        nome: nome.into(),
        tipo: TipoCorte::Vertical,
        a: [-0.5, 0.0, 0.0],
        b: [2.5, 0.0, 0.0],
        profundidade: 0.2,
        z_planta: None,
        cota_min: Some(-0.5),
        cota_max: Some(0.5),
        escala,
        estilo: EstiloChamada::Curta,
        insercao: [0.0, 0.0],
    }
}

fn corte(nome: &str) -> CorteGravado {
    corte_com(nome, 50.0)
}

fn no_desenho(corte: CorteGravado, caixa: [f64; 4]) -> CorteDaPrancha {
    CorteDaPrancha {
        corte,
        caixa_desenho: caixa,
        origem_caixa: [0.0, 0.0],
        janela_movida: None,
    }
}

/// Posição com uma barra horizontal de 2 m (eixo em metros), conjunto de uma barra.
fn posicao_com_barra(pos: u32) -> PosicaoLista {
    PosicaoLista {
        pos,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        quantidade: 1,
        c_unt_cm: 200,
        formato: "00".to_owned(),
        parametros_cm: vec![('A', 200)],
        avulsa: false,
        ajustada: false,
        quant_modelo: None,
        c_unt_modelo_cm: None,
        bitola_modelo: None,
        eixos: vec![vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]]],
        conjuntos: vec![1],
    }
}

fn lista_com_barra() -> ListaDeFerros {
    ListaDeFerros {
        posicoes: vec![posicao_com_barra(1)],
        avisos: Vec::new(),
    }
}

fn registro(cortes: &[&str], formato: FormatoFolha) -> RegistroPranchas {
    RegistroPranchas {
        obra: SeloObra::default(),
        pranchas: vec![PranchaGravada {
            nome: "ARM-01".into(),
            formato,
            cortes: cortes.iter().map(|c| (*c).to_owned()).collect(),
            avulsas: false,
            titulo: "Pilar P1".into(),
            desenho: "AAA.PB.DG-000_R00".into(),
            data: "24/12/2026".into(),
            observacoes: String::new(),
            revisoes: Vec::new(),
        }],
    }
}

fn aco_de(
    reg: &RegistroPranchas,
    gravados: &[CorteGravado],
    lista: &ListaDeFerros,
) -> AcoDasPranchas {
    let (pedido, avisos) = pedidos(reg, gravados, lista);
    assert!(avisos.is_empty(), "{avisos:?}");
    distribuir_aco(lista, &pedido).expect("aco")
}

fn janela_do<'a>(m: &'a PranchaMontada, nome: &str) -> &'a JanelaDaFolha {
    m.folhas
        .iter()
        .flat_map(|f| f.janelas.iter())
        .find(|j| j.corte == nome)
        .expect("janela do corte")
}

fn texto_com(m: &PranchaMontada, valor: &str) -> Option<[f64; 2]> {
    m.folhas
        .iter()
        .flat_map(|f| f.pecas.iter())
        .find_map(|p| match &p.forma {
            FormaPapel::Texto {
                ponto, valor: v, ..
            } if v == valor => Some(*ponto),
            _ => None,
        })
}

fn pecas_perto(a: &[PecaPapel], b: &[PecaPapel]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.camada == y.camada
                && match (&x.forma, &y.forma) {
                    (FormaPapel::Linha(p, q), FormaPapel::Linha(r, s)) => {
                        pontos_perto(&[*p, *q], &[*r, *s])
                    }
                    (
                        FormaPapel::Polilinha {
                            pontos: p,
                            fechada: f,
                        },
                        FormaPapel::Polilinha {
                            pontos: q,
                            fechada: g,
                        },
                    ) => f == g && pontos_perto(p, q),
                    (
                        FormaPapel::Texto {
                            ponto: p,
                            altura: h,
                            valor: v,
                            ..
                        },
                        FormaPapel::Texto {
                            ponto: q,
                            altura: k,
                            valor: w,
                            ..
                        },
                    ) => v == w && perto(*h, *k) && pontos_perto(&[*p], &[*q]),
                    _ => false,
                }
        })
}

fn pontos_perto(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| perto(p[0], q[0]) && perto(p[1], q[1]))
}

#[test]
fn viewport_na_escala_tem_40_mais_4_por_60_mais_4_e_altura_3_2() {
    let lista = ListaDeFerros::default();
    let gravados = vec![corte("A")];
    let reg = registro(&["A"], FormatoFolha::A3);
    let aco = aco_de(&reg, &gravados, &lista);
    let cortes = vec![no_desenho(corte("A"), [10.0, 20.0, 12.0, 23.0])];
    let m = montar_prancha(&reg, 0, &cortes, &lista, &aco, 0.1).expect("monta");
    let j = janela_do(&m, "A");
    assert!(
        perto(j.tamanho_mm[0], 44.0) && perto(j.tamanho_mm[1], 64.0),
        "{:?}",
        j.tamanho_mm
    );
    assert!(
        (j.altura_vista_m - 3.2).abs() < 1e-9,
        "{}",
        j.altura_vista_m
    );
    assert!(perto(j.alvo_modelo[0], 11.0) && perto(j.alvo_modelo[1], 21.5));
    assert!(texto_com(&m, "1 : 50").is_some());
}

#[test]
fn viewport_de_secao_pequena_usa_a_altura_da_caixa() {
    let lista = ListaDeFerros::default();
    let gravados = vec![corte_com("S", 20.0)];
    let reg = registro(&["S"], FormatoFolha::A3);
    let aco = aco_de(&reg, &gravados, &lista);
    let cortes = vec![no_desenho(corte_com("S", 20.0), [10.0, 20.0, 10.4, 20.3])];
    let m = montar_prancha(&reg, 0, &cortes, &lista, &aco, 0.1).expect("monta");
    let j = janela_do(&m, "S");
    assert!(
        (j.altura_vista_m - 0.38).abs() < 1e-9,
        "{}",
        j.altura_vista_m
    );
}

#[test]
fn coerencia_papel_modelo_e_utm_dao_as_mesmas_pecas() {
    let lista = lista_com_barra();
    let gravados = vec![corte("A")];
    let reg = registro(&["A"], FormatoFolha::A3);
    let aco = aco_de(&reg, &gravados, &lista);
    let base = no_desenho(corte("A"), [0.0, -0.5, 3.0, 0.5]);
    let m = montar_prancha(&reg, 0, std::slice::from_ref(&base), &lista, &aco, 0.1).expect("monta");
    let barra = m.folhas[0]
        .pecas
        .iter()
        .find_map(|p| match &p.forma {
            FormaPapel::Polilinha {
                pontos,
                fechada: false,
            } if p.camada == C_BARRA && pontos.len() == 2 => Some(pontos.clone()),
            _ => None,
        })
        .expect("barra no papel");
    let comprimento = (barra[1][0] - barra[0][0]).hypot(barra[1][1] - barra[0][1]);
    assert!(
        perto(comprimento, 40.0),
        "2 m a 1:50 são 40 mm: {comprimento}"
    );
    assert!(
        perto(barra[0][1], barra[1][1]),
        "barra horizontal, como no corte"
    );

    // UTM: a mesma caixa e o mesmo corte com a inserção deslocada não mudam nada no papel.
    let mut utm = base.clone();
    utm.corte.insercao = [650000.0, 7000000.0];
    utm.caixa_desenho = [650000.0, 6999999.5, 650003.0, 7000000.5];
    let m2 = montar_prancha(&reg, 0, &[utm], &lista, &aco, 0.1).expect("monta utm");
    assert!(pecas_perto(&m.folhas[0].pecas, &m2.folhas[0].pecas));
}

#[test]
fn janela_movida_leva_viewport_detalhes_e_legenda_juntos() {
    let lista = lista_com_barra();
    let gravados = vec![corte("A")];
    let reg = registro(&["A"], FormatoFolha::A3);
    let aco = aco_de(&reg, &gravados, &lista);
    let base_c = no_desenho(corte("A"), [0.0, -0.5, 3.0, 0.5]);
    let m =
        montar_prancha(&reg, 0, std::slice::from_ref(&base_c), &lista, &aco, 0.1).expect("base");
    let vp = janela_do(&m, "A").centro_mm;

    let mut movida = base_c.clone();
    movida.janela_movida = Some(JanelaMovida {
        folha: 0,
        centro_mm: [vp[0] + 100.0, vp[1] - 50.0],
    });
    let m2 = montar_prancha(&reg, 0, &[movida], &lista, &aco, 0.1).expect("movida");
    let vp2 = janela_do(&m2, "A").centro_mm;
    assert!(
        perto(vp2[0], vp[0] + 100.0) && perto(vp2[1], vp[1] - 50.0),
        "{vp2:?}"
    );

    let legenda = |mm: &PranchaMontada| texto_com(mm, "ESC. 1:50").expect("legenda");
    let (l1, l2) = (legenda(&m), legenda(&m2));
    let vp_base = janela_do(&m, "A").centro_mm;
    let vp_mov = janela_do(&m2, "A").centro_mm;
    assert!(perto(l1[0] - vp_base[0], l2[0] - vp_mov[0]));
    assert!(perto(l1[1] - vp_base[1], l2[1] - vp_mov[1]));
    // O detalhe anda com a janela: a barra tem o mesmo deslocamento que o viewport.
    let barra = |mm: &PranchaMontada| -> Vec<[f64; 2]> {
        mm.folhas[0]
            .pecas
            .iter()
            .find_map(|p| match &p.forma {
                // A barra do detalhe tem 2 pontos e 40 mm (2 m a 1:50); croquis de tabela não entram.
                FormaPapel::Polilinha { pontos, .. }
                    if p.camada == C_BARRA
                        && pontos.len() == 2
                        && perto(
                            (pontos[1][0] - pontos[0][0]).hypot(pontos[1][1] - pontos[0][1]),
                            40.0,
                        ) =>
                {
                    Some(pontos.clone())
                }
                _ => None,
            })
            .expect("barra")
    };
    let (b1, b2) = (barra(&m), barra(&m2));
    assert!(perto(b2[0][0] - b1[0][0], vp2[0] - vp[0]));
    assert!(perto(b2[0][1] - b1[0][1], vp2[1] - vp[1]));
}

#[test]
fn dono_do_conjunto_e_o_primeiro_e_as_outras_veem_ver() {
    let lista = lista_com_barra();
    let gravados = vec![corte("A")];
    let reg = RegistroPranchas {
        obra: SeloObra::default(),
        pranchas: vec![
            registro(&["A"], FormatoFolha::A3).pranchas[0].clone(),
            PranchaGravada {
                nome: "ARM-02".into(),
                ..registro(&["A"], FormatoFolha::A3).pranchas[0].clone()
            },
        ],
    };
    let (pedido, avisos) = pedidos(&reg, &gravados, &lista);
    assert!(avisos.is_empty());
    assert_eq!(pedido[0].mostrados, vec![0]);
    assert_eq!(pedido[1].mostrados, vec![0]);
    let aco = distribuir_aco(&lista, &pedido).expect("aco");
    assert!(
        aco.pranchas[1]
            .linhas
            .iter()
            .any(|l| l.pos == 1 && l.ver == vec![0])
    );
}

#[test]
fn outras_que_mudam_compara_pelos_nomes_das_pranchas() {
    let vazia = ListaDeFerros::default();
    let com_posicao = ListaDeFerros {
        posicoes: vec![posicao_com_barra(2)],
        avisos: Vec::new(),
    };
    let linha = |pos: u32, ver: Vec<usize>| LinhaPrancha {
        pos,
        quantidade: 0,
        ver,
        barras_sem_prancha: 0,
    };
    let aco = |pranchas: Vec<AcoDaPrancha>| AcoDasPranchas {
        pranchas,
        sobra: ListaDeFerros::default(),
        conjuntos_sem_prancha: 0,
        avisos: Vec::new(),
    };
    let antes = aco(vec![
        AcoDaPrancha {
            nome: "A".into(),
            lista: vazia.clone(),
            linhas: Vec::new(),
        },
        AcoDaPrancha {
            nome: "B".into(),
            lista: vazia.clone(),
            linhas: vec![linha(1, vec![0])],
        },
        AcoDaPrancha {
            nome: "C".into(),
            lista: vazia.clone(),
            linhas: Vec::new(),
        },
    ]);
    // Apaga A: B perde o «ver» (a prancha A sumiu) e C ganha aço.
    let depois = aco(vec![
        AcoDaPrancha {
            nome: "B".into(),
            lista: vazia.clone(),
            linhas: vec![linha(1, Vec::new())],
        },
        AcoDaPrancha {
            nome: "C".into(),
            lista: com_posicao,
            linhas: Vec::new(),
        },
    ]);
    assert_eq!(outras_que_mudam(&antes, &depois, &[]), vec!["B", "C"]);
    assert_eq!(
        outras_que_mudam(&antes, &depois, &["C".to_owned()]),
        vec!["B"]
    );
    assert!(outras_que_mudam(&antes, &antes, &[]).is_empty());
}

#[test]
fn prancha_so_com_avulsas_tem_uma_folha_com_tabelas_e_selo() {
    let sem_barra = PosicaoLista {
        pos: 1,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        quantidade: 2,
        c_unt_cm: 200,
        formato: "00".to_owned(),
        parametros_cm: vec![('A', 200)],
        avulsa: true,
        ajustada: false,
        quant_modelo: None,
        c_unt_modelo_cm: None,
        bitola_modelo: None,
        eixos: Vec::new(),
        conjuntos: Vec::new(),
    };
    let lista = ListaDeFerros {
        posicoes: vec![sem_barra],
        avisos: Vec::new(),
    };
    let mut reg = registro(&[], FormatoFolha::A3);
    reg.pranchas[0].avulsas = true;
    let aco = aco_de(&reg, &[], &lista);
    let m = montar_prancha(&reg, 0, &[], &lista, &aco, 0.1).expect("monta");
    assert_eq!(m.folhas.len(), 1);
    assert!(m.folhas[0].janelas.is_empty());
    assert!(m.folhas[0].pecas.iter().any(|p| p.camada == C_TABELA));
    assert!(texto_com(&m, "ARM-01").is_some());
}

#[test]
fn escala_indicada_quando_os_cortes_diferem() {
    let lista = ListaDeFerros::default();
    let gravados = vec![corte("A"), corte_com("B", 100.0)];
    let reg = registro(&["A", "B"], FormatoFolha::A3);
    let aco = aco_de(&reg, &gravados, &lista);
    let cortes = vec![
        no_desenho(corte("A"), [0.0, 0.0, 1.0, 1.0]),
        no_desenho(corte_com("B", 100.0), [5.0, 5.0, 6.0, 6.0]),
    ];
    let m = montar_prancha(&reg, 0, &cortes, &lista, &aco, 0.1).expect("monta");
    assert!(texto_com(&m, "INDICADA").is_some());
}

#[test]
fn corte_que_nao_cabe_diz_o_nome_a_escala_e_a_folha() {
    let lista = ListaDeFerros::default();
    let gravados = vec![corte("A")];
    let reg = registro(&["A"], FormatoFolha::A3);
    let aco = aco_de(&reg, &gravados, &lista);
    let cortes = vec![no_desenho(corte("A"), [0.0, 0.0, 100.0, 100.0])];
    let erro = montar_prancha(&reg, 0, &cortes, &lista, &aco, 0.1).expect_err("não cabe");
    assert!(
        erro.contains("o corte A não cabe na folha A3 em 1:50"),
        "{erro}"
    );
    assert!(erro.contains("use a folha A1"), "{erro}");
}

#[test]
fn corte_com_caixa_invalida_diz_o_nome() {
    let lista = ListaDeFerros::default();
    let gravados = vec![corte("A")];
    let reg = registro(&["A"], FormatoFolha::A1);
    let aco = aco_de(&reg, &gravados, &lista);
    let cortes = vec![no_desenho(corte("A"), [f64::NAN, 0.0, 1.0, 1.0])];
    let m = montar_prancha(&reg, 0, &cortes, &lista, &aco, 0.1).expect("monta sem o corte");
    assert!(
        m.avisos
            .iter()
            .any(|a| a.contains("o corte A: caixa do desenho inválida")),
        "{:?}",
        m.avisos
    );
    assert!(m.folhas.iter().all(|f| f.janelas.is_empty()));
}

#[test]
fn caixa_ou_origem_nao_finita_ou_caixa_sem_area_e_aviso_com_o_nome() {
    let lista = ListaDeFerros::default();
    let gravados = vec![corte("A")];
    let reg = registro(&["A"], FormatoFolha::A1);
    let aco = aco_de(&reg, &gravados, &lista);
    // Caixa com largura e altura ambas ≤ 0 (um ponto).
    let ponto = vec![no_desenho(corte("A"), [1.0, 1.0, 1.0, 1.0])];
    let m = montar_prancha(&reg, 0, &ponto, &lista, &aco, 0.1).expect("ponto");
    assert!(
        m.avisos
            .iter()
            .any(|a| a.contains("o corte A: caixa do desenho inválida"))
    );
    // Origem da caixa infinita.
    let mut infinita = no_desenho(corte("A"), [0.0, 0.0, 1.0, 1.0]);
    infinita.origem_caixa = [f64::INFINITY, 0.0];
    let m = montar_prancha(&reg, 0, &[infinita], &lista, &aco, 0.1).expect("origem");
    assert!(
        m.avisos
            .iter()
            .any(|a| a.contains("caixa do desenho inválida"))
    );
    // Caixa com só uma dimensão nula não é recusada aqui (a regra é largura e altura ambas ≤ 0).
    let linha = vec![no_desenho(corte("A"), [0.0, 0.0, 0.0, 1.0])];
    let sem_erro_de_caixa = match montar_prancha(&reg, 0, &linha, &lista, &aco, 0.1) {
        Ok(m) => !m
            .avisos
            .iter()
            .any(|a| a.contains("caixa do desenho inválida")),
        Err(e) => !e.contains("caixa do desenho inválida"),
    };
    assert!(sem_erro_de_caixa);
}

#[test]
fn caixa_de_cada_tipo_de_entidade() {
    let mut circulo = Circle::new();
    circulo.center = Vector3::new(1.0, 1.0, 0.0);
    circulo.radius = 2.0;
    let mut hachura = Hatch::solid();
    let mut caminho = BoundaryPath::external();
    caminho.add_edge(BoundaryEdge::CircularArc(CircularArcEdge {
        center: Vector2::new(1.0, 1.0),
        radius: 2.0,
        start_angle: 0.0,
        end_angle: PI,
        counter_clockwise: true,
    }));
    hachura.add_path(caminho);
    let mut poli = LwPolyline::new();
    poli.add_point(Vector2::new(-1.0, 0.0));
    poli.add_point(Vector2::new(4.0, 2.0));
    poli.add_point(Vector2::new(0.0, -3.0));
    let linha = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(3.0, 4.0, 0.0));

    let perto_caixa = |c: Option<[f64; 4]>, esperada: [f64; 4]| {
        let c = c.expect("caixa");
        c.iter().zip(esperada.iter()).all(|(x, y)| perto(*x, *y))
    };
    assert!(perto_caixa(
        caixa_da_entidade(&EntityType::Circle(circulo)),
        [-1.0, -1.0, 3.0, 3.0]
    ));
    assert!(perto_caixa(
        caixa_da_entidade(&EntityType::Hatch(Box::new(hachura))),
        [-1.0, -1.0, 3.0, 3.0]
    ));
    assert!(perto_caixa(
        caixa_da_entidade(&EntityType::LwPolyline(poli)),
        [-1.0, -3.0, 4.0, 2.0]
    ));
    assert!(perto_caixa(
        caixa_da_entidade(&EntityType::Line(linha)),
        [0.0, 0.0, 3.0, 4.0]
    ));

    let mut texto = Text::with_value("ABCD", Vector3::new(0.0, 0.0, 0.0));
    texto.height = 1.0;
    assert!(perto_caixa(
        caixa_da_entidade(&EntityType::Text(texto.clone())),
        [0.0, -0.3, 3.6, 1.0]
    ));
    texto.rotation = PI / 2.0;
    assert!(perto_caixa(
        caixa_da_entidade(&EntityType::Text(texto)),
        [-1.0, 0.0, 0.3, 3.6]
    ));
}

#[test]
fn detalhe_usa_a_bitola_do_modelo_e_marca_a_variacao() {
    let mut lista = lista_com_barra();
    lista.posicoes[0].bitola_modelo = Some(Bitola::D10);
    lista.posicoes[0].c_unt_modelo_cm = Some(999);
    let conjuntos = conjuntos_da_lista(&lista);
    let com_pos = detalhes_com_pos(&corte("A"), &lista, &conjuntos).expect("detalhes");
    let (_, d) = com_pos.first().expect("um detalhe");
    assert!(
        perto(d.diametro_cm, Bitola::D10.diametro_cm()),
        "{}",
        d.diametro_cm
    );
    assert!(d.etiqueta.contains("(VAR.)"), "{}", d.etiqueta);
}

#[test]
fn detalhe_que_nao_coube_gera_aviso_so_quando_ha_algum() {
    let lista = lista_com_barra();
    let conjuntos = conjuntos_da_lista(&lista);
    let p = preparar(
        &no_desenho(corte("A"), [0.0, -0.5, 3.0, 0.5]),
        &lista,
        &conjuntos,
    )
    .expect("preparado");
    let cn = |fora: Vec<usize>| CorteNaFolha {
        corte: 0,
        denominador: 50.0,
        bloco_mm: [0.0, 0.0, 10.0, 10.0],
        janela_mm: [0.0, 0.0, 10.0, 10.0],
        centro_uv_m: [0.0, 0.0],
        legenda: TextoFolha {
            texto: "ESC. 1:50".into(),
            ponto: [0.0, 0.0],
            altura_mm: 2.0,
            angulo_rad: 0.0,
            ancora: AncoraTexto::Centro,
        },
        detalhes: Vec::new(),
        detalhes_fora: fora,
    };
    let com = posto(&cn(vec![0]), &p, [0.0, 0.0]);
    assert!(com.aviso.is_some_and(|a| a.contains("não couberam")));
    let sem = posto(&cn(Vec::new()), &p, [0.0, 0.0]);
    assert!(sem.aviso.is_none());
}

#[test]
fn janela_movida_reserva_a_area_e_o_corte_fixo_sai_do_caminho() {
    let lista = lista_com_barra();
    let base_b = no_desenho(corte("B"), [0.0, -0.5, 3.0, 0.5]);
    // Só o B na prancha: onde ele fica sem nada por cima.
    let reg_b = registro(&["B"], FormatoFolha::A3);
    let aco_b = aco_de(&reg_b, &[corte("B")], &lista);
    let sozinho = montar_prancha(
        &reg_b,
        0,
        std::slice::from_ref(&base_b),
        &lista,
        &aco_b,
        0.1,
    )
    .expect("B sozinho");
    let vp_b = janela_do(&sozinho, "B").centro_mm;

    // Agora A (com B) e o A movido por cima do lugar em que o B ficaria.
    let reg = registro(&["A", "B"], FormatoFolha::A3);
    let gravados = vec![corte("A"), corte("B")];
    let aco = aco_de(&reg, &gravados, &lista);
    let mut movida = no_desenho(corte("A"), [0.0, -0.5, 3.0, 0.5]);
    movida.janela_movida = Some(JanelaMovida {
        folha: 0,
        centro_mm: vp_b,
    });
    let m = montar_prancha(&reg, 0, &[movida, base_b], &lista, &aco, 0.1).expect("movida");
    let b2 = janela_do(&m, "B").centro_mm;
    assert!(
        !(perto(b2[0], vp_b[0]) && perto(b2[1], vp_b[1])),
        "B ficou em cima da janela movida: {b2:?}"
    );
}

#[test]
fn texto_centralizado_no_papel_fica_com_ancora_no_centro() {
    let lista = lista_com_barra();
    let gravados = vec![corte("A")];
    let reg = registro(&["A"], FormatoFolha::A3);
    let aco = aco_de(&reg, &gravados, &lista);
    let m = montar_prancha(
        &reg,
        0,
        &[no_desenho(corte("A"), [0.0, -0.5, 3.0, 0.5])],
        &lista,
        &aco,
        0.1,
    )
    .expect("montagem");
    assert!(
        m.folhas[0].pecas.iter().any(|p| matches!(
            &p.forma,
            FormaPapel::Texto {
                ancora: Ancora::MeioCentro,
                ..
            }
        )),
        "nenhum texto com âncora no centro"
    );
}

#[test]
fn legenda_do_corte_ganha_2_mm_de_folga_em_x() {
    let lista = lista_com_barra();
    let conjuntos = conjuntos_da_lista(&lista);
    let p = preparar(
        &no_desenho(corte("A"), [0.0, -0.5, 3.0, 0.5]),
        &lista,
        &conjuntos,
    )
    .expect("preparado");
    let cn = CorteNaFolha {
        corte: 0,
        denominador: 50.0,
        bloco_mm: [0.0, 0.0, 10.0, 10.0],
        janela_mm: [0.0, 0.0, 10.0, 10.0],
        centro_uv_m: [0.0, 0.0],
        legenda: TextoFolha {
            texto: "ESC. 1:50".into(),
            ponto: [10.0, 5.0],
            altura_mm: 2.0,
            angulo_rad: 0.0,
            ancora: AncoraTexto::Esquerda,
        },
        detalhes: Vec::new(),
        detalhes_fora: Vec::new(),
    };
    let pst = posto(&cn, &p, [0.0, 0.0]);
    let ponto = pst
        .pecas
        .iter()
        .find_map(|pc| match &pc.forma {
            FormaPapel::Texto { ponto, valor, .. } if valor == "ESC. 1:50" => Some(*ponto),
            _ => None,
        })
        .expect("legenda");
    assert!(perto(ponto[0], 12.0) && perto(ponto[1], 5.0), "{ponto:?}");
}

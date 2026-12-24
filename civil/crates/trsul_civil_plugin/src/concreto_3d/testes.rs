//! Testes de `concreto_3d` (Parte 6D2a): arestas, desenho, refazer e clique.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp
)]

use aco_lista::concreto::{PecaConcreto, SolidoConcreto};
use ocs_plugin_api::host::document::entities::Line;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{EntityType, ExtendedDataRecord, HostApi, XDataValue};

use super::*;
use crate::armadura_concreto::gravar_concreto_dwg;
use crate::teste_host::FakeHost;

type V3 = [f64; 3];

/// Prisma reto de contorno `pol` (com furos) de `o` para cima, altura `h`. Faces: tampa de baixo, tampa de cima e
/// uma face por lado de cada laço.
fn prisma_em(o: V3, pol: &[[f64; 2]], furos: &[Vec<[f64; 2]>], h: f64) -> SolidoConcreto {
    let p3 = |q: [f64; 2], z: f64| [o[0] + q[0], o[1] + q[1], o[2] + z];
    let mut todos: Vec<Vec<[f64; 2]>> = vec![pol.to_vec()];
    todos.extend(furos.iter().cloned());
    let fundo: Vec<Vec<V3>> = todos
        .iter()
        .map(|c| c.iter().map(|q| p3(*q, 0.0)).collect())
        .collect();
    let topo: Vec<Vec<V3>> = todos
        .iter()
        .map(|c| c.iter().map(|q| p3(*q, h)).collect())
        .collect();
    let mut faces: Vec<Vec<Vec<V3>>> = vec![fundo, topo];
    for c in &todos {
        let n = c.len();
        for i in 0..n {
            let (a, b) = (c[i], c[(i + 1) % n]);
            faces.push(vec![vec![p3(a, 0.0), p3(b, 0.0), p3(b, h), p3(a, h)]]);
        }
    }
    faces
}

/// Caixa de canto `o` e medidas `m`.
fn caixa(o: V3, m: V3) -> SolidoConcreto {
    let quad = [[0.0, 0.0], [m[0], 0.0], [m[0], m[1]], [0.0, m[1]]];
    prisma_em(o, &quad, &[], m[2])
}

/// Caixa com as faces em sentido misto (metade invertida): o mesmo sólido, para o teste de sentido.
fn caixa_sentido_misto(o: V3, m: V3) -> SolidoConcreto {
    let mut s = caixa(o, m);
    for (i, face) in s.iter_mut().enumerate() {
        if i % 2 == 1 {
            for laco in face.iter_mut() {
                laco.reverse();
            }
        }
    }
    s
}

fn peca(id: &str, solidos: Vec<SolidoConcreto>, aberturas: Vec<SolidoConcreto>) -> PecaConcreto {
    PecaConcreto {
        id: id.to_owned(),
        tipo: "pilar".to_owned(),
        nome: "peça de teste".to_owned(),
        solidos,
        aberturas,
    }
}

/// Duas peças: a `#1` com dois sólidos e um vão (tudo caixa); a `#2` com um sólido.
fn pecas_de_teste() -> Vec<PecaConcreto> {
    vec![
        peca(
            "#1",
            vec![
                caixa([0.0, 0.0, 0.0], [2.0, 1.0, 3.0]),
                caixa([5.0, 0.0, 0.0], [1.0, 1.0, 3.0]),
            ],
            vec![caixa([0.5, 0.2, 1.0], [0.5, 0.5, 1.0])],
        ),
        peca("#2", vec![caixa([0.0, 10.0, 0.0], [3.0, 3.0, 0.5])], vec![]),
    ]
}

fn host_com_pecas(pecas: &[PecaConcreto]) -> FakeHost {
    let mut h = FakeHost::default();
    gravar_concreto_dwg(&mut h, pecas).expect("grava o concreto de teste");
    h
}

/// Handles das entidades com o carimbo deste comando, por ordem de criação.
fn arestas_do_desenho(h: &FakeHost) -> Vec<Handle> {
    h.doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|hd| carimbo_do_concreto(h, *hd).is_some())
        .collect()
}

/// Primeira aresta com a peça e a parte dadas.
fn aresta_de(h: &FakeHost, peca_id: &str, parte: &str) -> Handle {
    arestas_do_desenho(h)
        .into_iter()
        .find(|hd| {
            carimbo_do_concreto(h, *hd)
                .is_some_and(|c| c.peca == peca_id && c.parte.texto() == parte)
        })
        .expect("aresta de teste")
}

#[test]
fn arestas_da_caixa_sao_12() {
    let arestas = arestas_do_solido(&caixa([0.0, 0.0, 0.0], [2.0, 3.0, 4.0]));
    assert_eq!(arestas.len(), 12);
}

#[test]
fn arestas_com_faces_em_sentido_misto_sao_12() {
    let arestas = arestas_do_solido(&caixa_sentido_misto([0.0, 0.0, 0.0], [2.0, 3.0, 4.0]));
    assert_eq!(arestas.len(), 12);
}

#[test]
fn arestas_com_furo_sao_24() {
    let pol = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
    let furo = vec![[1.0, 1.0], [3.0, 1.0], [3.0, 3.0], [1.0, 3.0]];
    let s = prisma_em([0.0, 0.0, 0.0], &pol, &[furo], 3.0);
    assert_eq!(arestas_do_solido(&s).len(), 24);
}

#[test]
fn aresta_menor_que_a_folga_de_forma_sai() {
    // (4, 0) e (4, 1e-7) são o mesmo vértice para a folga de forma: as arestas de 1e-7 m não entram, e as
    // duas verticais que caem no mesmo ponto da grade saem uma só: 4 + 4 + 4
    let pol = [[0.0, 0.0], [4.0, 0.0], [4.0, 1e-7], [4.0, 4.0], [0.0, 4.0]];
    let arestas = arestas_do_solido(&prisma_em([0.0, 0.0, 0.0], &pol, &[], 3.0));
    assert!(
        arestas
            .iter()
            .all(|[p, q]| distancia(*p, *q) > tol::PLANO_FORMA)
    );
    assert_eq!(arestas.len(), 12);
}

#[test]
fn arestas_em_utm_sao_12_com_os_mesmos_extremos() {
    let o = [650_000.0, 7_000_000.0, 100.0];
    let s = caixa(o, [2.0, 3.0, 4.0]);
    let arestas = arestas_do_solido(&s);
    assert_eq!(arestas.len(), 12);
    let pontos: Vec<V3> = s.iter().flatten().flatten().copied().collect();
    for [a, b] in &arestas {
        assert!(pontos.contains(a), "extremo fora da entrada: {a:?}");
        assert!(pontos.contains(b), "extremo fora da entrada: {b:?}");
    }
}

#[test]
fn desenho_tem_48_linhas_com_carimbos_certos() {
    let mut h = host_com_pecas(&pecas_de_teste());
    despachar(&mut h);
    assert_eq!(h.erros, Vec::<String>::new());
    let arestas = arestas_do_desenho(&h);
    assert_eq!(arestas.len(), 48);
    let em_solidos = arestas
        .iter()
        .filter(|hd| {
            h.doc
                .get_entity(**hd)
                .is_some_and(|e| e.common().layer == CAMADA_SOLIDOS)
        })
        .count();
    let em_vaos = arestas
        .iter()
        .filter(|hd| {
            h.doc
                .get_entity(**hd)
                .is_some_and(|e| e.common().layer == CAMADA_VAOS)
        })
        .count();
    assert_eq!((em_solidos, em_vaos), (36, 12));
    assert!(h.infos.iter().any(|m| {
        m.contains("2 peça(s), 3 sólido(s), 1 vão(s), 48 aresta(s) desenhada(s) (0 apagada(s))")
    }));
    assert!(h.eventos.iter().any(|e| e == "begin:TRSul: concreto em 3D"));
}

#[test]
fn rodar_de_novo_refaz_sem_duplicar_e_poupa_linha_do_usuario() {
    let mut h = host_com_pecas(&pecas_de_teste());
    let do_usuario = h.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(9.0, 9.0, 0.0),
    )));
    let mut carimbo_barra = ExtendedDataRecord::new(APP_XDATA);
    carimbo_barra.add_value(XDataValue::String("ARMADURA_3D".into()));
    carimbo_barra.add_value(XDataValue::Integer16(1));
    assert!(h.write_record(do_usuario, carimbo_barra.clone()));
    despachar(&mut h);
    despachar(&mut h);
    assert_eq!(arestas_do_desenho(&h).len(), 48);
    assert!(h.doc.get_entity(do_usuario).is_some());
    assert!(
        h.infos
            .iter()
            .any(|m| m.contains("48 aresta(s) desenhada(s) (48 apagada(s))"))
    );
}

#[test]
fn sem_concreto_no_desenho_da_erro_com_a_mensagem() {
    let mut h = FakeHost::default();
    despachar(&mut h);
    assert_eq!(
        h.erros,
        vec![
            "TRS_CONCRETO3D: nenhum concreto de IFC no desenho; importe o IFC com TRS_ARMADURAIFC"
                .to_owned()
        ]
    );
    assert!(arestas_do_desenho(&h).is_empty());
}

#[test]
fn clique_em_cada_parte_devolve_peca_e_solido() {
    let pecas = pecas_de_teste();
    let h = {
        let mut h = host_com_pecas(&pecas);
        despachar(&mut h);
        h
    };
    let s0 = aresta_de(&h, "#1", "S0");
    let s1 = aresta_de(&h, "#1", "S1");
    let v0 = aresta_de(&h, "#1", "V0");
    let unica = aresta_de(&h, "#2", "S0");
    assert_eq!(solido_do_clique(&h, s0, &pecas), Ok(Some((0, 0))));
    assert_eq!(solido_do_clique(&h, s1, &pecas), Ok(Some((0, 1))));
    assert_eq!(solido_do_clique(&h, unica, &pecas), Ok(Some((1, 0))));
    // o vão da peça de 2 sólidos não tem sólido certo para armar
    let erro = solido_do_clique(&h, v0, &pecas).unwrap_err();
    assert_eq!(
        erro,
        "a aresta clicada é de um vão, e a peça tem 2 sólidos; clique numa aresta do sólido"
    );
}

#[test]
fn vao_de_peca_com_um_solido_vale_o_solido_zero() {
    let pecas = vec![peca(
        "#7",
        vec![caixa([0.0, 0.0, 0.0], [2.0, 1.0, 3.0])],
        vec![caixa([0.5, 0.2, 1.0], [0.5, 0.5, 1.0])],
    )];
    let mut h = host_com_pecas(&pecas);
    despachar(&mut h);
    let v0 = aresta_de(&h, "#7", "V0");
    assert_eq!(solido_do_clique(&h, v0, &pecas), Ok(Some((0, 0))));
}

#[test]
fn clique_com_linha_movida_da_erro_de_conferencia() {
    let pecas = pecas_de_teste();
    let mut h = host_com_pecas(&pecas);
    despachar(&mut h);
    let s0 = aresta_de(&h, "#1", "S0");
    if let Some(EntityType::Line(l)) = h.doc.get_entity_mut(s0) {
        l.start.x += 0.01;
    }
    assert_eq!(
        solido_do_clique(&h, s0, &pecas),
        Err(NAO_CONFERE.to_owned())
    );
}

#[test]
fn clique_com_peca_ausente_da_erro_de_conferencia() {
    let pecas = pecas_de_teste();
    let mut h = host_com_pecas(&pecas);
    despachar(&mut h);
    let s0 = aresta_de(&h, "#1", "S0");
    let so_outra = vec![pecas[1].clone()];
    assert_eq!(
        solido_do_clique(&h, s0, &so_outra),
        Err(NAO_CONFERE.to_owned())
    );
}

#[test]
fn clique_com_ifc_trocado_de_mesmo_id_da_erro_de_conferencia() {
    let pecas = pecas_de_teste();
    let mut h = host_com_pecas(&pecas);
    despachar(&mut h);
    let s0 = aresta_de(&h, "#1", "S0");
    let trocada = vec![
        peca(
            "#1",
            vec![
                caixa([0.0, 0.0, 0.5], [2.0, 1.0, 3.0]),
                pecas[0].solidos[1].clone(),
            ],
            vec![],
        ),
        pecas[1].clone(),
    ];
    assert_eq!(
        solido_do_clique(&h, s0, &trocada),
        Err(NAO_CONFERE.to_owned())
    );
}

#[test]
fn clique_em_linha_comum_e_none() {
    let pecas = pecas_de_teste();
    let mut h = host_com_pecas(&pecas);
    despachar(&mut h);
    let comum = h.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
    )));
    assert_eq!(solido_do_clique(&h, comum, &pecas), Ok(None));
}

#[test]
fn clique_com_sentido_invertido_vale() {
    let pecas = pecas_de_teste();
    let mut h = host_com_pecas(&pecas);
    despachar(&mut h);
    let s0 = aresta_de(&h, "#1", "S0");
    if let Some(EntityType::Line(l)) = h.doc.get_entity_mut(s0) {
        let (a, b) = (l.start, l.end);
        l.start = b;
        l.end = a;
    }
    assert_eq!(solido_do_clique(&h, s0, &pecas), Ok(Some((0, 0))));
}

#[test]
fn parte_le_so_s_e_v_com_numero() {
    assert_eq!(Parte::de_texto("S3"), Some(Parte::Solido(3)));
    assert_eq!(Parte::de_texto("V0"), Some(Parte::Abertura(0)));
    assert_eq!(Parte::de_texto("X1"), None);
    assert_eq!(Parte::de_texto("S"), None);
    assert_eq!(Parte::de_texto(""), None);
}

#[test]
fn utm_do_desenho_nao_muda_a_contagem() {
    let pecas = vec![peca(
        "#9",
        vec![caixa([650_000.0, 7_000_000.0, 300.0], [2.0, 1.0, 3.0])],
        vec![],
    )];
    let mut h = host_com_pecas(&pecas);
    despachar(&mut h);
    assert_eq!(arestas_do_desenho(&h).len(), 12);
    let s0 = aresta_de(&h, "#9", "S0");
    assert_eq!(solido_do_clique(&h, s0, &pecas), Ok(Some((0, 0))));
}

/// Testes da revisão da 6D2a: carimbo de outra coisa, recusas do desenho, contas da mensagem e tolerância do clique.
mod revisao {
    use super::*;

    fn com_registro(valores: Vec<XDataValue>) -> (FakeHost, Handle) {
        let mut h = FakeHost::default();
        let hd = h.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        )));
        let mut r = ExtendedDataRecord::new(APP_XDATA);
        for v in valores {
            r.add_value(v);
        }
        assert!(h.write_record(hd, r));
        (h, hd)
    }

    #[test]
    fn carimbo_so_vale_inteiro() {
        let s = |t: &str| XDataValue::String(t.into());
        let v = XDataValue::Integer16;
        let (h, hd) = com_registro(vec![s("CONCRETO_3D"), v(1), s("#8"), s("V2")]);
        assert_eq!(
            carimbo_do_concreto(&h, hd),
            Some(CarimboConcreto {
                peca: "#8".into(),
                parte: Parte::Abertura(2)
            })
        );
        for ruim in [
            vec![s("CONCRETO_2D"), v(1), s("#8"), s("S0")],
            vec![s("CONCRETO_3D"), v(2), s("#8"), s("S0")],
            vec![s("CONCRETO_3D"), v(1), s(""), s("S0")],
            vec![s("CONCRETO_3D"), v(1), s("#8"), s("T0")],
            vec![s("CONCRETO_3D"), v(1), s("#8")],
        ] {
            let (h, hd) = com_registro(ruim.clone());
            assert_eq!(carimbo_do_concreto(&h, hd), None, "{ruim:?}");
            assert_eq!(solido_do_clique(&h, hd, &pecas_de_teste()), Ok(None));
        }
    }

    #[test]
    fn desenho_marca_o_documento_e_o_refazer_recusado_nao_cria_nada() {
        let mut h = host_com_pecas(&pecas_de_teste());
        despachar(&mut h);
        assert!(h.sujo);
        h.falha_remocao = true;
        h.infos.clear();
        despachar(&mut h);
        assert_eq!(arestas_do_desenho(&h).len(), 48);
        assert!(h.infos.is_empty());
        assert_eq!(h.erros.len(), 1);
        assert!(h.erros[0].starts_with("TRS_CONCRETO3D: não foi possível apagar"));
        let abre = h.eventos.iter().filter(|e| e.starts_with("begin:")).count();
        assert_eq!(abre, h.eventos.iter().filter(|e| *e == "end").count());
    }

    #[test]
    fn criacao_recusada_sai_como_erro_com_a_contagem() {
        let mut h = host_com_pecas(&pecas_de_teste());
        h.recusa_a_partir_de = Some(41);
        despachar(&mut h);
        assert_eq!(
            h.erros,
            vec!["TRS_CONCRETO3D: o desenho recusou 8 de 48 arestas".to_owned()]
        );
        assert!(h.infos.is_empty());
    }

    /// A conferência é de `tol::COMPRIMENTO` (0,1 mm) por coordenada, nas duas pontas, nos dois sentidos, em UTM.
    #[test]
    fn clique_confere_as_duas_pontas_a_um_decimo_de_milimetro() {
        let pecas = vec![peca(
            "#9",
            vec![caixa([650_000.1, 7_000_000.2, 300.3], [2.0, 1.0, 3.0])],
            vec![],
        )];
        for (desvio, vale) in [(5e-5, true), (2e-4, false), (4e-3, false)] {
            for inverte in [false, true] {
                for ponta in [0, 1] {
                    for eixo in 0..3 {
                        let mut h = host_com_pecas(&pecas);
                        despachar(&mut h);
                        let hd = aresta_de(&h, "#9", "S0");
                        if let Some(EntityType::Line(l)) = h.doc.get_entity_mut(hd) {
                            if inverte {
                                std::mem::swap(&mut l.start, &mut l.end);
                            }
                            let p = if ponta == 0 { &mut l.start } else { &mut l.end };
                            match eixo {
                                0 => p.x += desvio,
                                1 => p.y += desvio,
                                _ => p.z += desvio,
                            }
                        }
                        let r = solido_do_clique(&h, hd, &pecas);
                        if vale {
                            assert_eq!(r, Ok(Some((0, 0))));
                        } else {
                            assert_eq!(r, Err(NAO_CONFERE.to_owned()), "{desvio} {inverte}");
                        }
                    }
                }
            }
        }
    }

    /// Duas peças no mesmo lugar: vale o carimbo da aresta clicada, não a posição.
    #[test]
    fn pecas_coincidentes_se_separam_pelo_carimbo() {
        let c = caixa([0.0; 3], [2.0, 1.0, 3.0]);
        let pecas = vec![
            peca("#1", vec![c.clone()], vec![]),
            peca("#2", vec![c.clone(), c], vec![]),
        ];
        let mut h = host_com_pecas(&pecas);
        despachar(&mut h);
        for (id, parte, esperado) in [
            ("#1", "S0", (0, 0)),
            ("#2", "S0", (1, 0)),
            ("#2", "S1", (1, 1)),
        ] {
            let hd = aresta_de(&h, id, parte);
            assert_eq!(solido_do_clique(&h, hd, &pecas), Ok(Some(esperado)));
        }
    }

    /// Uma das camadas travada: metade das arestas sai, nada é desenhado, e o documento fica marcado.
    #[test]
    fn refazer_recusado_no_meio_marca_o_documento_e_manda_desfazer() {
        let mut h = host_com_pecas(&pecas_de_teste());
        despachar(&mut h);
        h.sujo = false;
        h.recusa_remocao_a_partir_de = Some(36);
        despachar(&mut h);
        assert_eq!(arestas_do_desenho(&h).len(), 12);
        assert!(h.sujo);
        assert!(
            h.erros[0].contains("36 aresta(s) já saíram do desenho"),
            "{:?}",
            h.erros
        );
    }
}

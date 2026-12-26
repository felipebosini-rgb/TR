#![allow(missing_docs)]
#![allow(clippy::expect_used, clippy::indexing_slicing)]

//! Sólido livre (`civil_bim::livre`): malha do CAD, fechamento, volume, classes de face e fôrma.
//! Números de `forma.py` (protótipo do diretor) nos dados `tests/dados/*.txt`; os demais, à mão.

use std::collections::HashMap;

use civil_bim::{
    ElementoBim, ErroBim, MalhaBim, MaterialConcreto, PlanoFace, ProjetoBim, SolidoPreparado,
    TipoElementoBim, VersaoIfc, exportar_ifc, preparar_solido, resumir_projeto,
    volume_malha_fechada,
};

/// Dados lidos de `tests/dados`: `v x y z`, `p i j k …` e `n px py pz nx ny nz`.
struct Dados {
    vertices: Vec<[f64; 3]>,
    poligonos: Vec<Vec<usize>>,
    planos: Vec<PlanoFace>,
}

fn ler_dados(nome: &str) -> Dados {
    let caminho = format!("{}/tests/dados/{nome}", env!("CARGO_MANIFEST_DIR"));
    let texto = std::fs::read_to_string(&caminho).expect("arquivo de dados");
    let mut vertices = Vec::new();
    let mut poligonos = Vec::new();
    let mut planos = Vec::new();
    for linha in texto.lines() {
        let mut partes = linha.split_whitespace();
        match partes.next() {
            Some("v") => {
                let c: Vec<f64> = partes.map(|t| t.parse().expect("número")).collect();
                vertices.push([c[0], c[1], c[2]]);
            }
            Some("p") => {
                poligonos.push(partes.map(|t| t.parse().expect("índice")).collect());
            }
            Some("n") => {
                let c: Vec<f64> = partes.map(|t| t.parse().expect("número")).collect();
                planos.push(PlanoFace {
                    ponto: [c[0], c[1], c[2]],
                    normal: [c[3], c[4], c[5]],
                });
            }
            _ => {}
        }
    }
    Dados {
        vertices,
        poligonos,
        planos,
    }
}

fn preparar_dados(d: &Dados) -> Result<SolidoPreparado, ErroBim> {
    preparar_solido(&d.vertices, &d.poligonos, &d.planos, true)
}

fn afirma_perto(calculado: f64, esperado: f64, faixa: f64, contexto: &str) {
    assert!(
        (calculado - esperado).abs() <= faixa,
        "{contexto}: calculado={calculado}, esperado={esperado}, faixa={faixa}"
    );
}

/// Caixa `x × y × z` com canto mínimo na origem: 8 vértices e 6 faces com normal para fora, e os planos.
/// Ordem dos vértices: 0 (0,0,0), 1 (x,0,0), 2 (x,y,0), 3 (0,y,0), 4 (0,0,z), 5 (x,0,z), 6 (x,y,z), 7 (0,y,z).
fn caixa(x: f64, y: f64, z: f64) -> (Vec<[f64; 3]>, Vec<Vec<usize>>, Vec<PlanoFace>) {
    let vertices = vec![
        [0.0, 0.0, 0.0],
        [x, 0.0, 0.0],
        [x, y, 0.0],
        [0.0, y, 0.0],
        [0.0, 0.0, z],
        [x, 0.0, z],
        [x, y, z],
        [0.0, y, z],
    ];
    let poligonos = vec![
        vec![0, 3, 2, 1], // piso (-Z)
        vec![4, 5, 6, 7], // topo (+Z)
        vec![0, 1, 5, 4], // frente (-Y)
        vec![2, 3, 7, 6], // fundo da caixa, em Y (+Y)
        vec![0, 4, 7, 3], // esquerda (-X)
        vec![1, 2, 6, 5], // direita (+X)
    ];
    let planos = vec![
        PlanoFace {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
        PlanoFace {
            ponto: [0.0, 0.0, z],
            normal: [0.0, 0.0, 1.0],
        },
        PlanoFace {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, -1.0, 0.0],
        },
        PlanoFace {
            ponto: [0.0, y, 0.0],
            normal: [0.0, 1.0, 0.0],
        },
        PlanoFace {
            ponto: [0.0, 0.0, 0.0],
            normal: [-1.0, 0.0, 0.0],
        },
        PlanoFace {
            ponto: [x, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        },
    ];
    (vertices, poligonos, planos)
}

/// Cunha 4 × 3 com rampa de altura `h` em x = 4: o piso é `x 0..4, y 0..3, z 0`; a rampa vai de (0, ·, 0) a
/// (4, ·, h); a face em x = 4 tem altura `h`; as duas laterais são triângulos de cateto 4 e `h`.
fn cunha(h: f64) -> (Vec<[f64; 3]>, Vec<Vec<usize>>, Vec<PlanoFace>) {
    let vertices = vec![
        [0.0, 0.0, 0.0], // A
        [4.0, 0.0, 0.0], // B
        [4.0, 3.0, 0.0], // C
        [0.0, 3.0, 0.0], // D
        [4.0, 0.0, h],   // E
        [4.0, 3.0, h],   // F
    ];
    let poligonos = vec![
        vec![0, 3, 2, 1], // piso
        vec![1, 2, 5, 4], // face em x = 4
        vec![0, 4, 5, 3], // rampa
        vec![0, 1, 4],    // lateral y = 0
        vec![3, 5, 2],    // lateral y = 3
    ];
    let norma = (h * h + 16.0).sqrt();
    let planos = vec![
        PlanoFace {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
        PlanoFace {
            ponto: [4.0, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        },
        PlanoFace {
            ponto: [0.0, 0.0, 0.0],
            normal: [-h / norma, 0.0, 4.0 / norma],
        },
        PlanoFace {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, -1.0, 0.0],
        },
        PlanoFace {
            ponto: [0.0, 3.0, 0.0],
            normal: [0.0, 1.0, 0.0],
        },
    ];
    (vertices, poligonos, planos)
}

/// Bloco 10 × 6 × 5 com um dente no fundo: a seção XZ é um L (`x 0..3, z 0..1` retirado), extrudada em y 0..6.
fn bloco_com_dente() -> (Vec<[f64; 3]>, Vec<Vec<usize>>, Vec<PlanoFace>) {
    let perfil = [
        (0.0, 1.0),
        (3.0, 1.0),
        (3.0, 0.0),
        (10.0, 0.0),
        (10.0, 5.0),
        (0.0, 5.0),
    ];
    let mut vertices = Vec::new();
    for y in [0.0, 6.0] {
        for &(x, z) in &perfil {
            vertices.push([x, y, z]);
        }
    }
    let mut poligonos = vec![
        vec![0, 1, 2, 3, 4, 5],   // frente (-Y)
        vec![6, 11, 10, 9, 8, 7], // fundo (+Y)
    ];
    for i in 0..6usize {
        let j = (i + 1) % 6;
        poligonos.push(vec![i, i + 6, j + 6, j]);
    }
    let plano = |normal: [f64; 3], ponto: [f64; 3]| PlanoFace { ponto, normal };
    let planos = vec![
        plano([0.0, -1.0, 0.0], [0.0, 0.0, 0.0]),
        plano([0.0, 1.0, 0.0], [0.0, 6.0, 0.0]),
        plano([0.0, 0.0, -1.0], [0.0, 0.0, 1.0]), // teto do dente
        plano([-1.0, 0.0, 0.0], [3.0, 0.0, 0.0]), // parede do dente
        plano([0.0, 0.0, -1.0], [0.0, 0.0, 0.0]), // fundo
        plano([1.0, 0.0, 0.0], [10.0, 0.0, 0.0]), // lateral x = 10
        plano([0.0, 0.0, 1.0], [0.0, 0.0, 5.0]),  // topo
        plano([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]), // lateral x = 0
    ];
    (vertices, poligonos, planos)
}

fn deslocada(d: &Dados, o: [f64; 3]) -> Dados {
    let vertices = d
        .vertices
        .iter()
        .map(|p| [p[0] + o[0], p[1] + o[1], p[2] + o[2]])
        .collect();
    let planos = d
        .planos
        .iter()
        .map(|pl| PlanoFace {
            ponto: [pl.ponto[0] + o[0], pl.ponto[1] + o[1], pl.ponto[2] + o[2]],
            normal: pl.normal,
        })
        .collect();
    Dados {
        vertices,
        poligonos: d.poligonos.clone(),
        planos,
    }
}

fn fechamento_ok(malha: &MalhaBim) -> bool {
    let mut arestas: HashMap<(usize, usize), usize> = HashMap::new();
    for tri in &malha.faces_triangulares {
        for (&a, &b) in tri.iter().zip(tri.iter().cycle().skip(1)) {
            *arestas.entry((a, b)).or_insert(0) += 1;
        }
    }
    arestas
        .iter()
        .all(|(&(a, b), &n)| arestas.get(&(b, a)).copied().unwrap_or(0) == n)
}

fn material_c30() -> MaterialConcreto {
    MaterialConcreto::padrao()
}

// ---- caixa ----

#[test]
fn caixa_com_fundo_no_terreno() {
    let (v, p, pl) = caixa(4.0, 3.0, 2.0);
    let s = preparar_solido(&v, &p, &pl, true).expect("caixa válida");
    afirma_perto(s.volume_m3, 24.0, 1e-9, "volume");
    afirma_perto(s.areas.vertical, 28.0, 1e-9, "vertical");
    afirma_perto(s.areas.topo, 12.0, 1e-9, "topo");
    afirma_perto(s.areas.fundo, 12.0, 1e-9, "fundo");
    afirma_perto(s.areas.forma_m2(), 28.0, 1e-9, "forma");
    assert_eq!(s.malha.faces_triangulares.len(), 12);
}

#[test]
fn caixa_sem_fundo_no_terreno_o_piso_e_teto() {
    let (v, p, pl) = caixa(4.0, 3.0, 2.0);
    let s = preparar_solido(&v, &p, &pl, false).expect("caixa válida");
    afirma_perto(s.areas.teto, 12.0, 1e-9, "teto");
    afirma_perto(s.areas.fundo, 0.0, 1e-9, "fundo");
    afirma_perto(s.areas.forma_m2(), 40.0, 1e-9, "forma");
}

#[test]
fn caixa_com_faces_invertidas_sai_igual_e_com_volume_positivo() {
    let (v, p, pl) = caixa(4.0, 3.0, 2.0);
    let invertidas: Vec<Vec<usize>> = p
        .iter()
        .map(|f| f.iter().rev().copied().collect())
        .collect();
    let s = preparar_solido(&v, &invertidas, &pl, true).expect("caixa invertida");
    let ref_s = preparar_solido(&v, &p, &pl, true).expect("caixa válida");
    afirma_perto(s.volume_m3, 24.0, 1e-9, "volume");
    afirma_perto(s.areas.forma_m2(), ref_s.areas.forma_m2(), 1e-9, "forma");
    afirma_perto(s.areas.topo, ref_s.areas.topo, 1e-9, "topo");
    assert_eq!(s.malha.faces_triangulares.len(), 12);
    let vol_malha = volume_malha_fechada(&s.malha).expect("malha");
    assert!(
        vol_malha > 0.0,
        "volume da malha deve ser positivo: {vol_malha}"
    );
    afirma_perto(vol_malha, 24.0, 1e-9, "volume da malha");
}

#[test]
fn caixa_sem_uma_face_recusa_a_malha_aberta() {
    let (v, mut p, pl) = caixa(4.0, 3.0, 2.0);
    p.remove(1);
    let erro = preparar_solido(&v, &p, &pl, true).expect_err("malha aberta");
    assert_eq!(
        erro,
        ErroBim::GeometriaDegenerada {
            mensagem: "malha aberta: 4 arestas sem par".to_owned()
        }
    );
}

#[test]
fn caixa_sem_planos_tudo_e_curva() {
    let (v, p, _) = caixa(4.0, 3.0, 2.0);
    let s = preparar_solido(&v, &p, &[], true).expect("caixa sem planos");
    afirma_perto(s.areas.curva, 52.0, 1e-9, "curva");
    afirma_perto(s.areas.forma_m2(), 52.0, 1e-9, "forma");
}

// ---- cunhas: rampas de 44°, 45° e 46° ----

#[test]
fn cunha_rampa_44_graus_e_suave() {
    let h = 4.0 * 44.0_f64.to_radians().tan();
    let (v, p, pl) = cunha(h);
    let s = preparar_solido(&v, &p, &pl, true).expect("cunha 44°");
    afirma_perto(s.areas.inclinada_suave, 16.682, 1e-3, "suave");
    afirma_perto(s.areas.vertical, 27.0393, 1e-3, "vertical");
    afirma_perto(s.areas.forma_m2(), 27.0393, 1e-3, "forma");
}

#[test]
fn cunha_rampa_45_graus_e_suave() {
    let (v, p, pl) = cunha(4.0);
    let s = preparar_solido(&v, &p, &pl, true).expect("cunha 45°");
    afirma_perto(s.areas.inclinada_suave, 16.9706, 1e-3, "suave");
    afirma_perto(s.areas.forma_m2(), 28.0, 1e-3, "forma");
}

#[test]
fn cunha_rampa_46_graus_e_ingreme() {
    let h = 4.0 * 46.0_f64.to_radians().tan();
    let (v, p, pl) = cunha(h);
    let s = preparar_solido(&v, &p, &pl, true).expect("cunha 46°");
    afirma_perto(s.areas.inclinada_ingreme, 17.2747, 1e-3, "íngreme");
    afirma_perto(s.areas.vertical, 28.9948, 1e-3, "vertical");
    afirma_perto(s.areas.forma_m2(), 46.2695, 1e-3, "forma");
}

// ---- bloco com dente (polígono L não convexo) ----

#[test]
fn bloco_com_dente_no_fundo() {
    let (v, p, pl) = bloco_com_dente();
    let s = preparar_solido(&v, &p, &pl, true).expect("bloco com dente");
    afirma_perto(s.volume_m3, 282.0, 1e-9, "volume");
    afirma_perto(s.areas.fundo, 42.0, 1e-9, "fundo");
    afirma_perto(s.areas.teto, 18.0, 1e-9, "teto");
    afirma_perto(s.areas.topo, 60.0, 1e-9, "topo");
    afirma_perto(s.areas.vertical, 154.0, 1e-9, "vertical");
    afirma_perto(s.areas.forma_m2(), 172.0, 1e-9, "forma");
}

// ---- dados do protótipo (forma.py) ----

#[test]
fn furada_confere_com_o_prototipo() {
    let d = ler_dados("furada.txt");
    let s = preparar_dados(&d).expect("furada");
    afirma_perto(s.volume_m3, 158.57903, 1e-3, "volume");
    afirma_perto(s.areas.vertical, 120.0, 1e-3, "vertical");
    afirma_perto(s.areas.curva, 18.8476, 1e-3, "curva");
    afirma_perto(s.areas.topo, 52.8597, 1e-3, "topo");
    afirma_perto(s.areas.fundo, 52.8597, 1e-3, "fundo");
    afirma_perto(s.areas.forma_m2(), 138.8477, 1e-3, "forma");
    assert_eq!(s.malha.faces_triangulares.len(), 1882);
}

#[test]
fn tomada_confere_com_o_prototipo() {
    let d = ler_dados("tomada.txt");
    let s = preparar_dados(&d).expect("tomada");
    afirma_perto(s.volume_m3, 578.08653, 1e-3, "volume");
    afirma_perto(s.areas.vertical, 410.1801, 1e-3, "vertical");
    afirma_perto(s.areas.teto, 16.58, 1e-3, "teto");
    afirma_perto(s.areas.curva, 55.3863, 1e-3, "curva");
    afirma_perto(s.areas.inclinada_suave, 8.0623, 1e-3, "suave");
    afirma_perto(s.areas.inclinada_ingreme, 0.0, 1e-3, "íngreme");
    afirma_perto(s.areas.topo, 88.5177, 1e-3, "topo");
    afirma_perto(s.areas.fundo, 80.0, 1e-3, "fundo");
    afirma_perto(s.areas.forma_m2(), 482.1463, 1e-3, "forma");
    afirma_perto(s.areas.total_m2(), 658.7263, 1e-3, "total");
    assert_eq!(s.malha.faces_triangulares.len(), 4612);
}

#[test]
fn tomada_deslocada_para_utm_mesmas_areas_e_volume() {
    let d = ler_dados("tomada.txt");
    let base = preparar_dados(&d).expect("tomada");
    let u = deslocada(&d, [650000.37, 7100000.9, 412.5]);
    let s = preparar_dados(&u).expect("tomada em UTM");
    afirma_perto(s.volume_m3, base.volume_m3, 5e-3, "volume");
    afirma_perto(s.areas.vertical, base.areas.vertical, 5e-3, "vertical");
    afirma_perto(s.areas.teto, base.areas.teto, 5e-3, "teto");
    afirma_perto(s.areas.curva, base.areas.curva, 5e-3, "curva");
    afirma_perto(
        s.areas.inclinada_suave,
        base.areas.inclinada_suave,
        5e-3,
        "suave",
    );
    afirma_perto(s.areas.topo, base.areas.topo, 5e-3, "topo");
    afirma_perto(s.areas.fundo, base.areas.fundo, 5e-3, "fundo");
    afirma_perto(s.areas.forma_m2(), base.areas.forma_m2(), 5e-3, "forma");
}

#[test]
fn cone_aberto_recusa_a_malha_aberta() {
    let d = ler_dados("cone_aberto.txt");
    let erro = preparar_dados(&d).expect_err("cone aberto");
    assert_eq!(
        erro,
        ErroBim::GeometriaDegenerada {
            mensagem: "malha aberta: 233 arestas sem par".to_owned()
        }
    );
}

#[test]
fn malha_triangulada_fecha_nas_duas_pecas() {
    for nome in ["furada.txt", "tomada.txt"] {
        let d = ler_dados(nome);
        let s = preparar_dados(&d).expect("peça");
        assert!(
            fechamento_ok(&s.malha),
            "{nome}: aresta sem par na malha triangulada"
        );
    }
}

// ---- sólido livre no elemento BIM ----

#[test]
fn solido_livre_tomada_quantitativo_c30() {
    let d = ler_dados("tomada.txt");
    let s = preparar_dados(&d).expect("tomada");
    let el = ElementoBim::SolidoLivre {
        id: "TOMADA".to_owned(),
        pavimento: "Tomada".to_owned(),
        malha: s.malha.clone(),
        area_forma_m2: s.areas.forma_m2(),
        material: material_c30(),
    };
    let q = el.quantitativo().expect("quantitativo");
    afirma_perto(q.centroide[0], 4.0, 2e-3, "centroide x");
    afirma_perto(q.centroide[1], 5.3249, 2e-3, "centroide y");
    afirma_perto(q.centroide[2], 4.7433, 2e-3, "centroide z");
    afirma_perto(q.peso_kn, q.volume_m3 * 25.0, 1e-9, "peso kN");
    afirma_perto(q.volume_m3, 578.08653, 1e-3, "volume");
    afirma_perto(q.area_forma_m2, 482.1463, 1e-3, "área de fôrma");
    assert_eq!(el.tipo(), TipoElementoBim::SolidoLivre);
}

#[test]
fn solido_livre_recusa_area_negativa_e_volume_nulo() {
    let d = ler_dados("tomada.txt");
    let s = preparar_dados(&d).expect("tomada");
    let negativa = ElementoBim::SolidoLivre {
        id: "X".to_owned(),
        pavimento: "P".to_owned(),
        malha: s.malha.clone(),
        area_forma_m2: -1.0,
        material: material_c30(),
    };
    assert!(
        negativa.validar().is_err(),
        "área de fôrma negativa deve ser recusada"
    );

    // Dois quadriláteros iguais com sentidos opostos: fecham as arestas e não têm volume.
    let plana = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    let polig = vec![vec![0, 1, 2, 3], vec![0, 3, 2, 1]];
    let erro = preparar_solido(&plana, &polig, &[], true).expect_err("volume nulo");
    assert!(
        matches!(erro, ErroBim::GeometriaDegenerada { .. }),
        "{erro:?}"
    );
    let malha_sem_volume = MalhaBim {
        vertices: plana.clone(),
        faces_triangulares: vec![[0, 1, 2], [0, 2, 3], [0, 3, 2], [0, 2, 1]],
    };
    let sem_volume = ElementoBim::SolidoLivre {
        id: "Y".to_owned(),
        pavimento: "P".to_owned(),
        malha: malha_sem_volume,
        area_forma_m2: 1.0,
        material: material_c30(),
    };
    assert!(
        sem_volume.validar().is_err(),
        "volume nulo deve ser recusado"
    );
}

#[test]
fn recusas_de_entrada_do_solido() {
    let (v, p, pl) = caixa(4.0, 3.0, 2.0);

    let mut plano_nan = pl.clone();
    plano_nan[0].normal = [f64::NAN, 0.0, -1.0];
    assert!(matches!(
        preparar_solido(&v, &p, &plano_nan, true),
        Err(ErroBim::GeometriaDegenerada { .. })
    ));

    let mut indice_fora = p.clone();
    indice_fora[0] = vec![0, 3, 2, 99];
    assert!(matches!(
        preparar_solido(&v, &indice_fora, &pl, true),
        Err(ErroBim::GeometriaDegenerada { .. })
    ));

    let mut dois_lados = p.clone();
    dois_lados[0] = vec![0, 3];
    assert!(matches!(
        preparar_solido(&v, &dois_lados, &pl, true),
        Err(ErroBim::GeometriaDegenerada { .. })
    ));

    let mut normal_nula = pl.clone();
    normal_nula[1].normal = [0.0, 0.0, 0.0];
    assert!(matches!(
        preparar_solido(&v, &p, &normal_nula, true),
        Err(ErroBim::GeometriaDegenerada { .. })
    ));
}

// ---- resumo e IFC ----

fn pilar_teste() -> ElementoBim {
    ElementoBim::PilarRetangular {
        id: "P1".to_owned(),
        pavimento: "T".to_owned(),
        base: [0.0, 0.0, 0.0],
        largura: 0.3,
        profundidade: 0.4,
        altura: 3.0,
        rotacao_rad: 0.0,
        material: material_c30(),
    }
}

fn solido_teste() -> ElementoBim {
    let (v, p, pl) = caixa(4.0, 3.0, 2.0);
    let s = preparar_solido(&v, &p, &pl, true).expect("caixa");
    ElementoBim::SolidoLivre {
        id: "S1".to_owned(),
        pavimento: "T".to_owned(),
        malha: s.malha,
        area_forma_m2: s.areas.forma_m2(),
        material: material_c30(),
    }
}

/// Número de atributos de uma linha STEP `#n=ENTIDADE(...);` (vírgulas de nível 0 dentro dos parênteses).
fn contar_atributos(linha: &str) -> usize {
    let Some(ini) = linha.find('(') else {
        return 0;
    };
    let mut profundidade = 0i32;
    let mut em_texto = false;
    let mut virgulas = 0usize;
    let mut vazio = true;
    for c in linha[ini + 1..].chars() {
        match c {
            '\'' => {
                em_texto = !em_texto;
                vazio = false;
            }
            '(' if !em_texto => {
                profundidade += 1;
                vazio = false;
            }
            ')' if !em_texto => {
                if profundidade == 0 {
                    break;
                }
                profundidade -= 1;
            }
            ',' if !em_texto && profundidade == 0 => virgulas += 1,
            ' ' => {}
            _ => vazio = false,
        }
    }
    if vazio { 0 } else { virgulas + 1 }
}

#[test]
fn resumo_tem_concreto_e_ifc_com_proxy_nos_dois_esquemas() {
    let resumo = resumir_projeto(&[pilar_teste(), solido_teste()]).expect("resumo");
    let grupo = resumo
        .por_tipo
        .get(&TipoElementoBim::SolidoLivre)
        .expect("grupo do sólido livre");
    assert_eq!(grupo.quantidade, 1);
    assert_eq!(TipoElementoBim::SolidoLivre.rotulo(), "Concreto");

    let projeto = ProjetoBim {
        nome: "Teste".to_owned(),
        autor: "Teste".to_owned(),
        organizacao: "Teste".to_owned(),
        elementos: vec![pilar_teste(), solido_teste()],
    };
    for versao in [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3] {
        let texto = exportar_ifc(&projeto, versao).expect("ifc");
        let linhas: Vec<&str> = texto
            .lines()
            .filter(|l| l.contains("=IFCBUILDINGELEMENTPROXY("))
            .collect();
        assert_eq!(linhas.len(), 1, "{versao:?}: uma entidade proxy");
        let Some(linha) = linhas.first() else {
            panic!("sem IFCBUILDINGELEMENTPROXY em {versao:?}");
        };
        assert_eq!(
            contar_atributos(linha),
            9,
            "{versao:?}: atributos de {linha}"
        );
        let fim_esperado = match versao {
            VersaoIfc::Ifc4 => ",.NOTDEFINED.);",
            VersaoIfc::Ifc2x3 => ",$);",
        };
        assert!(
            linha.trim_end().ends_with(fim_esperado),
            "{versao:?}: último atributo deve ser {fim_esperado} em {linha}"
        );
    }

    // O pilar sai igual ao de antes: a linha IFCCOLUMN não muda quando se acrescenta o sólido.
    let so_pilar = ProjetoBim {
        nome: "Teste".to_owned(),
        autor: "Teste".to_owned(),
        organizacao: "Teste".to_owned(),
        elementos: vec![pilar_teste()],
    };
    for versao in [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3] {
        let antes = exportar_ifc(&so_pilar, versao).expect("ifc sem sólido");
        let depois = exportar_ifc(&projeto, versao).expect("ifc com sólido");
        let pilar_de = |t: &str| -> Option<String> {
            t.lines()
                .find(|l| l.contains("=IFCCOLUMN("))
                .map(str::to_owned)
        };
        assert_eq!(
            pilar_de(&antes),
            pilar_de(&depois),
            "{versao:?}: linha do pilar"
        );
    }
}

// ---- casos que as mutações pegam (orelha, faces pequenas, leque, limite, malha inválida) ----

#[test]
fn bloco_triangulacao_segue_o_prototipo() {
    let (v, p, pl) = bloco_com_dente();
    let s = preparar_solido(&v, &p, &pl, true).expect("bloco");
    let tris = &s.malha.faces_triangulares;
    // Orelhas de `orelhas` (forma.py), na mesma ordem: frente (4 triângulos) e fundo (4 triângulos).
    assert_eq!(
        tris[0..4].to_vec(),
        vec![[5, 0, 1], [2, 3, 4], [4, 5, 1], [1, 2, 4]]
    );
    assert_eq!(
        tris[4..8].to_vec(),
        vec![[7, 6, 11], [10, 9, 8], [7, 11, 10], [10, 8, 7]]
    );
}

#[test]
fn caixa_pequena_conta_as_faces_pequenas() {
    // Faces de 0,25 m² (abaixo de 1 m²): têm de entrar nas áreas, não só na malha.
    let (v, p, pl) = caixa(0.5, 0.5, 0.5);
    let s = preparar_solido(&v, &p, &pl, true).expect("caixa pequena");
    afirma_perto(s.volume_m3, 0.125, 1e-9, "volume");
    afirma_perto(s.areas.vertical, 1.0, 1e-9, "vertical");
    afirma_perto(s.areas.topo, 0.25, 1e-9, "topo");
    afirma_perto(s.areas.fundo, 0.25, 1e-9, "fundo");
    afirma_perto(s.areas.forma_m2(), 1.0, 1e-9, "forma");
}

#[test]
fn face_degenerada_entra_em_leque_e_a_malha_fecha() {
    // Dois triângulos de área nula sobre a aresta 0–1 (vértice 8 no meio): não mudam volume nem fôrma,
    // mas têm de entrar na malha para ela fechar.
    let (mut v, mut p, pl) = caixa(4.0, 3.0, 2.0);
    v.push([2.0, 0.0, 0.0]);
    p.push(vec![0, 8, 1]);
    p.push(vec![0, 1, 8]);
    let s = preparar_solido(&v, &p, &pl, true).expect("caixa com face degenerada");
    afirma_perto(s.volume_m3, 24.0, 1e-9, "volume");
    afirma_perto(s.areas.forma_m2(), 28.0, 1e-9, "forma");
    assert_eq!(s.malha.faces_triangulares.len(), 14);
    assert!(
        fechamento_ok(&s.malha),
        "malha com face degenerada não fechou"
    );
    for tri in &s.malha.faces_triangulares {
        assert!(
            tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2],
            "triângulo com vértice repetido: {tri:?}"
        );
    }
}

#[test]
fn triangulos_da_malha_nao_sao_degenerados() {
    for nome in ["furada.txt", "tomada.txt"] {
        let d = ler_dados(nome);
        let s = preparar_dados(&d).expect("peça");
        for tri in &s.malha.faces_triangulares {
            let a = s.malha.vertices[tri[0]];
            let b = s.malha.vertices[tri[1]];
            let c = s.malha.vertices[tri[2]];
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ];
            let area2 = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!(
                area2 > civil_base::tol::AREA_INTERSECAO,
                "{nome}: triângulo {tri:?} degenerado (área2={area2})"
            );
        }
    }
}

#[test]
fn malha_com_tres_faces_ou_vertice_nao_finito_nao_e_solido() {
    let vertices = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    let tres = MalhaBim {
        vertices: vertices.clone(),
        faces_triangulares: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3]],
    };
    let el = ElementoBim::SolidoLivre {
        id: "T".to_owned(),
        pavimento: "P".to_owned(),
        malha: tres,
        area_forma_m2: 1.0,
        material: material_c30(),
    };
    assert!(el.validar().is_err(), "três faces não é sólido");

    let mut nan = vertices.clone();
    nan[3] = [0.0, 0.0, f64::NAN];
    let malha = MalhaBim {
        vertices: nan,
        faces_triangulares: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
    };
    let el = ElementoBim::SolidoLivre {
        id: "N".to_owned(),
        pavimento: "P".to_owned(),
        malha,
        area_forma_m2: 1.0,
        material: material_c30(),
    };
    assert!(
        el.validar().is_err(),
        "vértice não finito deve ser recusado"
    );
}

/// Bipirâmide-prisma fechada com `n` lados: 4·n triângulos, 2·n + 2 vértices, todos com normal para fora.
fn prisma_de_triangulos(n: usize) -> (Vec<[f64; 3]>, Vec<Vec<usize>>) {
    let mut vertices = vec![[0.0, 0.0, 1.0], [0.0, 0.0, 0.0]];
    for i in 0..n {
        let t = 2.0 * std::f64::consts::PI * (i as f64) / (n as f64);
        vertices.push([t.cos(), t.sin(), 1.0]);
    }
    for i in 0..n {
        let t = 2.0 * std::f64::consts::PI * (i as f64) / (n as f64);
        vertices.push([t.cos(), t.sin(), 0.0]);
    }
    let topo = |i: usize| 2 + (i % n);
    let base = |i: usize| 2 + n + (i % n);
    let mut faces = Vec::with_capacity(4 * n);
    for i in 0..n {
        faces.push(vec![0, topo(i), topo(i + 1)]);
        faces.push(vec![1, base(i + 1), base(i)]);
        faces.push(vec![base(i), base(i + 1), topo(i + 1)]);
        faces.push(vec![base(i), topo(i + 1), topo(i)]);
    }
    (vertices, faces)
}

#[test]
fn limite_de_triangulos_do_solido() {
    let (v, p) = prisma_de_triangulos(25_000);
    let ok = preparar_solido(&v, &p, &[], true).expect("100 000 triângulos cabem no limite");
    assert_eq!(ok.malha.faces_triangulares.len(), 100_000);

    let (v, p) = prisma_de_triangulos(25_001);
    let erro = preparar_solido(&v, &p, &[], true).expect_err("100 004 triângulos passam do limite");
    assert_eq!(
        erro,
        ErroBim::GeometriaDegenerada {
            mensagem: "sólido com 100004 triângulos; o limite é 100000".to_owned()
        }
    );
}

#[test]
fn rampa_quase_vertical_e_ingreme_e_rampa_de_45_01_e_ingreme() {
    // nz = 4/800 = 0,005: bem acima da folga vertical (1e-6), então é íngreme, não parede.
    let h = (800.0_f64 * 800.0 - 16.0).sqrt();
    let (v, p, pl) = cunha(h);
    let s = preparar_solido(&v, &p, &pl, true).expect("cunha quase vertical");
    afirma_perto(
        s.areas.inclinada_ingreme,
        2400.0,
        1e-6,
        "íngreme quase vertical",
    );
    afirma_perto(s.areas.vertical, 7.0 * h, 1e-6, "vertical da cunha");

    // 45,01° é 0,01° acima do limite: íngreme. A folga de cosseno (1e-9) não pode engolir isto.
    let h = 4.0 * 45.01_f64.to_radians().tan();
    let (v, p, pl) = cunha(h);
    let s = preparar_solido(&v, &p, &pl, true).expect("cunha 45,01°");
    afirma_perto(
        s.areas.inclinada_ingreme,
        12.0 / 45.01_f64.to_radians().cos(),
        1e-6,
        "íngreme 45,01°",
    );
    afirma_perto(s.areas.inclinada_suave, 0.0, 1e-9, "suave 45,01°");
}

#[test]
fn plano_deslocado_1e_minus_4_nao_e_o_plano_da_face() {
    // Folga relativa 1e-6 · max(diagonal ≈ 5,39 m, 1 m) ≈ 5,4e-6 m: o topo deslocado 1e-4 m é curva.
    let (v, p, mut pl) = caixa(4.0, 3.0, 2.0);
    pl[1].ponto = [0.0, 0.0, 2.0 + 1e-4];
    let s = preparar_solido(&v, &p, &pl, true).expect("caixa com topo deslocado");
    afirma_perto(s.areas.topo, 0.0, 1e-9, "topo");
    afirma_perto(s.areas.curva, 12.0, 1e-9, "curva");
}

#[test]
fn face_duplicada_conta_cada_chave_sem_par() {
    // Topo repetido no mesmo sentido: cada uma das 4 arestas tem (a,b) 2 vezes e (b,a) 1 vez, e as duas
    // chaves contam (uma por chave existente): 8 arestas sem par.
    let (v, mut p, pl) = caixa(4.0, 3.0, 2.0);
    p.push(vec![4, 5, 6, 7]);
    let erro = preparar_solido(&v, &p, &pl, true).expect_err("face duplicada");
    assert_eq!(
        erro,
        ErroBim::GeometriaDegenerada {
            mensagem: "malha aberta: 8 arestas sem par".to_owned()
        }
    );
}

#[test]
fn seta_com_vertice_na_diagonal_segue_o_prototipo() {
    // Seta com o vértice (1, 1) sobre a diagonal de duas orelhas: a borda conta como dentro (não é orelha).
    // Triângulos de `orelhas` (forma.py), na ordem das faces: base (3) e topo (3).
    let xy = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (1.0, 1.0), (0.0, 2.0)];
    let mut vertices: Vec<[f64; 3]> = xy.iter().map(|&(x, y)| [x, y, 0.0]).collect();
    vertices.extend(xy.iter().map(|&(x, y)| [x, y, 1.0]));
    let mut poligonos = vec![vec![4, 3, 2, 1, 0], vec![5, 6, 7, 8, 9]];
    for i in 0..5usize {
        let j = (i + 1) % 5;
        poligonos.push(vec![i, j, j + 5, i + 5]);
    }
    let s = preparar_solido(&vertices, &poligonos, &[], true).expect("seta");
    afirma_perto(s.volume_m3, 3.0, 1e-9, "volume");
    let tris = &s.malha.faces_triangulares;
    assert_eq!(tris[0..3].to_vec(), vec![[0, 4, 3], [3, 2, 1], [3, 1, 0]]);
    assert_eq!(tris[3..6].to_vec(), vec![[6, 7, 8], [5, 6, 8], [5, 8, 9]]);
}

#[test]
fn face_quase_plana_em_objeto_de_1_cm_e_curva() {
    // Objeto de 1 cm: a folga de distância é 1e-6 m absoluta (max(diagonal, 1 m)). O vértice do topo sobe
    // 0,95e-6 m, dentro dessa folga; a inclinação é ≈ 6,7e-5 rad, e |n·w| − 1 ≈ −2,2e-9, fora de 1e-9.
    // Logo o topo é curva, não plano horizontal.
    let e = 0.01;
    let (mut v, p, pl) = caixa(e, e, e);
    v[6][2] += 0.95e-6;
    let s = preparar_solido(&v, &p, &pl, true).expect("objeto de 1 cm");
    afirma_perto(s.areas.topo, 0.0, 1e-12, "topo");
    afirma_perto(s.areas.curva, e * e, 1e-9, "curva");
}

#[test]
fn face_dentro_da_folga_de_1e_minus_6_e_plana_em_objeto_de_1_cm() {
    // Mesmo objeto de 1 cm: desvio de 1e-7 m fica dentro da folga absoluta de 1e-6 m e a inclinação (≈ 7e-6
    // rad) fica dentro do paralelo, então o topo é plano (horizontal).
    let e = 0.01;
    let (mut v, p, pl) = caixa(e, e, e);
    v[6][2] += 1e-7;
    let s = preparar_solido(&v, &p, &pl, true).expect("objeto de 1 cm");
    afirma_perto(s.areas.topo, e * e, 1e-9, "topo");
    afirma_perto(s.areas.curva, 0.0, 1e-12, "curva");
}

// ---- rodada 2: rotação e UTM, furo com ponte, rampas de 44°, 45° e 46°, ruído e os mutantes da revisão ----

fn dif3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cruz3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Gira `p` em torno de Z pela origem (graus) e translada por `o`.
fn girar_z(p: [f64; 3], graus: f64, o: [f64; 3]) -> [f64; 3] {
    let (seno, cosseno) = graus.to_radians().sin_cos();
    [
        cosseno * p[0] - seno * p[1] + o[0],
        seno * p[0] + cosseno * p[1] + o[1],
        p[2] + o[2],
    ]
}

/// Normal girada em torno de Z (graus), sem translação.
fn girar_normal_z(n: [f64; 3], graus: f64) -> [f64; 3] {
    let (seno, cosseno) = graus.to_radians().sin_cos();
    [
        cosseno * n[0] - seno * n[1],
        seno * n[0] + cosseno * n[1],
        n[2],
    ]
}

/// Peça girada em torno de Z pela origem e levada a `o`: vértices, pontos e normais dos planos.
fn girada_z(d: &Dados, graus: f64, o: [f64; 3]) -> Dados {
    Dados {
        vertices: d.vertices.iter().map(|&p| girar_z(p, graus, o)).collect(),
        poligonos: d.poligonos.clone(),
        planos: d
            .planos
            .iter()
            .map(|pl| PlanoFace {
                ponto: girar_z(pl.ponto, graus, o),
                normal: girar_normal_z(pl.normal, graus),
            })
            .collect(),
    }
}

/// Área total dos triângulos da malha (m²), por produto vetorial relativo ao 1º vértice de cada um.
fn area_dos_triangulos(malha: &MalhaBim) -> f64 {
    malha
        .faces_triangulares
        .iter()
        .map(|&[i, j, k]| {
            let a = malha.vertices[i];
            let c = cruz3(dif3(malha.vertices[j], a), dif3(malha.vertices[k], a));
            0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
        })
        .sum()
}

fn confere_tomada_girada(g: &Dados, contexto: &str) {
    let s = preparar_dados(g).expect(contexto);
    assert!(fechamento_ok(&s.malha), "{contexto}: malha não fecha");
    afirma_perto(s.volume_m3, 578.08653, 1e-3, contexto);
    afirma_perto(s.areas.forma_m2(), 482.1463, 1e-3, contexto);
    // Triângulos sem sobreposição e sem buraco: a soma das áreas é a das faces dos polígonos.
    afirma_perto(
        area_dos_triangulos(&s.malha),
        s.areas.total_m2(),
        1e-6,
        contexto,
    );
}

#[test]
fn tomada_girada_e_levada_a_5000_prepara_e_fecha() {
    let d = ler_dados("tomada.txt");
    for graus in [31.0, 121.0, 211.0, 301.0] {
        let g = girada_z(&d, graus, [5000.0, 5000.0, 100.0]);
        confere_tomada_girada(&g, &format!("{graus}°"));
    }
}

#[test]
fn tomada_a_140_graus_em_1234_567_prepara_e_fecha() {
    let d = ler_dados("tomada.txt");
    let g = girada_z(&d, 140.0, [1234.567, 8765.4321, 412.5]);
    confere_tomada_girada(&g, "140° em (1234,567; 8765,4321)");
}

/// Rampa de triângulo retângulo extrudada em y 0..`l`: catetos `c` (horizontal, em x) e `h` (vertical, em z).
/// A hipotenusa é a face inclinada, voltada para cima e para fora. Vértices 0..2 em y = 0, 3..5 em y = `l`.
fn rampa(c: f64, h: f64, l: f64) -> Dados {
    let vertices = vec![
        [0.0, 0.0, 0.0],
        [c, 0.0, 0.0],
        [0.0, 0.0, h],
        [0.0, l, 0.0],
        [c, l, 0.0],
        [0.0, l, h],
    ];
    let poligonos = vec![
        vec![0, 1, 2],    // frente (-Y)
        vec![3, 5, 4],    // fundo (+Y)
        vec![0, 3, 4, 1], // piso (-Z)
        vec![0, 2, 5, 3], // parede (-X)
        vec![1, 4, 5, 2], // rampa (para cima)
    ];
    let planos = vec![
        PlanoFace {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, -1.0, 0.0],
        },
        PlanoFace {
            ponto: [0.0, l, 0.0],
            normal: [0.0, 1.0, 0.0],
        },
        PlanoFace {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
        PlanoFace {
            ponto: [0.0, 0.0, 0.0],
            normal: [-1.0, 0.0, 0.0],
        },
        PlanoFace {
            ponto: [c, 0.0, 0.0],
            normal: [h, 0.0, c],
        },
    ];
    Dados {
        vertices,
        poligonos,
        planos,
    }
}

const ORIGEM_UTM: [f64; 3] = [650000.37, 7100000.9, 412.5];

#[test]
fn rampa_de_45_graus_com_catetos_5_10_15_cm_nunca_e_ingreme_em_utm() {
    // Chanfro de 45° exatos: suave em todos os ângulos da planta, com o desenho em UTM.
    for c in [0.05, 0.10, 0.15] {
        let base = rampa(c, c, 10.0);
        for graus in 0..360u32 {
            let g = girada_z(&base, f64::from(graus), ORIGEM_UTM);
            let s = preparar_dados(&g).expect("rampa de 45°");
            let contexto = format!("cateto {c} m, {graus}°");
            afirma_perto(s.areas.inclinada_ingreme, 0.0, 0.0, &contexto);
            afirma_perto(
                s.areas.inclinada_suave,
                10.0 * c * std::f64::consts::SQRT_2,
                1e-6,
                &contexto,
            );
        }
    }
}

#[test]
fn rampas_de_44_e_46_graus_ficam_suave_e_ingreme_em_todos_os_angulos() {
    let c = 0.10;
    for (inclinacao, suave) in [(44.0_f64, true), (46.0_f64, false)] {
        let h = c * inclinacao.to_radians().tan();
        let base = rampa(c, h, 10.0);
        let comprimento = 10.0 * c / inclinacao.to_radians().cos();
        for graus in 0..360u32 {
            let g = girada_z(&base, f64::from(graus), ORIGEM_UTM);
            let s = preparar_dados(&g).expect("rampa");
            let contexto = format!("{inclinacao}°, {graus}°");
            let (esperada, nula) = if suave {
                (s.areas.inclinada_suave, s.areas.inclinada_ingreme)
            } else {
                (s.areas.inclinada_ingreme, s.areas.inclinada_suave)
            };
            afirma_perto(nula, 0.0, 0.0, &contexto);
            afirma_perto(esperada, comprimento, 1e-6, &contexto);
        }
    }
}

/// Caixa 10 × 6 × 3 com furo vertical 2 × 2 em (4..6, 2..4). As tampas são polígonos de 10 lados com ponte:
/// contorno externo, ponte até um canto do furo, furo, ponte de volta (dois vértices repetidos na face).
fn caixa_com_furo() -> (Vec<[f64; 3]>, Vec<Vec<usize>>, Vec<PlanoFace>) {
    let (mut v, mut p, mut pl) = caixa(10.0, 6.0, 3.0);
    v.extend([
        [4.0, 2.0, 0.0],
        [6.0, 2.0, 0.0],
        [6.0, 4.0, 0.0],
        [4.0, 4.0, 0.0],
        [4.0, 2.0, 3.0],
        [6.0, 2.0, 3.0],
        [6.0, 4.0, 3.0],
        [4.0, 4.0, 3.0],
    ]);
    p[0] = vec![0, 3, 2, 1, 0, 8, 9, 10, 11, 8]; // piso (-Z)
    p[1] = vec![4, 5, 6, 7, 4, 12, 15, 14, 13, 12]; // topo (+Z)
    p.push(vec![8, 12, 13, 9]); // parede do furo em y = 2 (+Y)
    p.push(vec![10, 14, 15, 11]); // parede do furo em y = 4 (-Y)
    p.push(vec![11, 15, 12, 8]); // parede do furo em x = 4 (+X)
    p.push(vec![9, 13, 14, 10]); // parede do furo em x = 6 (-X)
    let plano = |ponto: [f64; 3], normal: [f64; 3]| PlanoFace { ponto, normal };
    pl.push(plano([4.0, 2.0, 0.0], [0.0, 1.0, 0.0]));
    pl.push(plano([4.0, 4.0, 0.0], [0.0, -1.0, 0.0]));
    pl.push(plano([4.0, 2.0, 0.0], [1.0, 0.0, 0.0]));
    pl.push(plano([6.0, 2.0, 0.0], [-1.0, 0.0, 0.0]));
    (v, p, pl)
}

#[test]
fn caixa_com_furo_e_tampas_com_ponte_fecha_e_confere() {
    let (v, p, pl) = caixa_com_furo();
    let s = preparar_solido(&v, &p, &pl, true).expect("caixa com furo");
    afirma_perto(s.volume_m3, 168.0, 1e-9, "volume");
    afirma_perto(s.areas.vertical, 120.0, 1e-9, "vertical");
    afirma_perto(s.areas.topo, 56.0, 1e-9, "topo");
    afirma_perto(s.areas.fundo, 56.0, 1e-9, "fundo");
    afirma_perto(s.areas.forma_m2(), 120.0, 1e-9, "forma");
    assert!(fechamento_ok(&s.malha), "malha com furo não fechou");
}

#[test]
fn vertice_solto_fora_das_faces_nao_muda_a_caixa() {
    let (mut v, p, pl) = caixa(4.0, 3.0, 2.0);
    let sem = preparar_solido(&v, &p, &pl, true).expect("caixa");
    v.push([0.5, 0.5, -5.0]);
    let com = preparar_solido(&v, &p, &pl, true).expect("caixa com vértice solto");
    afirma_perto(com.volume_m3, 24.0, 1e-9, "volume");
    afirma_perto(com.areas.forma_m2(), 28.0, 1e-9, "forma");
    assert_eq!(com.areas, sem.areas, "vértice solto mudou as áreas");
    assert_eq!(
        com.malha.vertices.len(),
        9,
        "a malha guarda todos os vértices"
    );
}

#[test]
fn malha_sem_tampa_no_solido_livre_recusa_no_validar() {
    let (v, p, pl) = caixa(4.0, 3.0, 2.0);
    let s = preparar_solido(&v, &p, &pl, true).expect("caixa");
    let mut malha = s.malha.clone();
    let alturas: Vec<f64> = malha.vertices.iter().map(|q| q[2]).collect();
    malha
        .faces_triangulares
        .retain(|t| t.iter().any(|&i| alturas[i] > 0.5));
    let el = ElementoBim::SolidoLivre {
        id: "T".to_owned(),
        pavimento: "P".to_owned(),
        malha,
        area_forma_m2: s.areas.forma_m2(),
        material: material_c30(),
    };
    let erro = el.validar().expect_err("malha sem a tampa");
    assert_eq!(
        erro,
        ErroBim::GeometriaDegenerada {
            mensagem: "malha aberta: 4 arestas sem par".to_owned()
        }
    );
}

#[test]
fn malha_invertida_no_solido_livre_recusa_no_validar() {
    let (v, p, pl) = caixa(4.0, 3.0, 2.0);
    let s = preparar_solido(&v, &p, &pl, true).expect("caixa");
    let mut malha = s.malha.clone();
    for t in &mut malha.faces_triangulares {
        t.swap(1, 2);
    }
    let el = ElementoBim::SolidoLivre {
        id: "V".to_owned(),
        pavimento: "P".to_owned(),
        malha,
        area_forma_m2: s.areas.forma_m2(),
        material: material_c30(),
    };
    let erro = el.validar().expect_err("malha virada para dentro");
    assert!(format!("{erro:?}").contains("não positivo"), "{erro:?}");
}

#[test]
fn area_de_forma_infinita_ou_nan_e_recusada() {
    for valor in [f64::INFINITY, f64::NAN] {
        let mut el = solido_teste();
        if let ElementoBim::SolidoLivre {
            area_forma_m2: area,
            ..
        } = &mut el
        {
            *area = valor;
        }
        assert!(el.validar().is_err(), "área {valor} deve ser recusada");
    }
}

#[test]
fn malha_devolvida_tem_os_vertices_do_cad_em_utm() {
    let d = ler_dados("tomada.txt");
    let u = deslocada(&d, ORIGEM_UTM);
    let s = preparar_dados(&u).expect("tomada em UTM");
    assert_eq!(s.malha.vertices.len(), u.vertices.len());
    for (a, b) in s.malha.vertices.iter().zip(&u.vertices) {
        for k in 0..3 {
            afirma_perto(a[k], b[k], 0.0, "vértice da malha");
        }
    }
}

#[test]
fn centroide_e_caixa_do_solido_em_utm_seguem_a_peca() {
    let d = ler_dados("tomada.txt");
    let base = preparar_dados(&d).expect("tomada");
    let u = preparar_dados(&deslocada(&d, ORIGEM_UTM)).expect("tomada em UTM");
    let elemento = |malha: MalhaBim| ElementoBim::SolidoLivre {
        id: "T".to_owned(),
        pavimento: "P".to_owned(),
        malha,
        area_forma_m2: base.areas.forma_m2(),
        material: material_c30(),
    };
    let q0 = elemento(base.malha.clone()).quantitativo().expect("origem");
    let q1 = elemento(u.malha.clone()).quantitativo().expect("UTM");
    for k in 0..3 {
        afirma_perto(
            q1.centroide[k],
            q0.centroide[k] + ORIGEM_UTM[k],
            2e-3,
            "centroide em UTM",
        );
        afirma_perto(
            q1.aabb_min[k],
            q0.aabb_min[k] + ORIGEM_UTM[k],
            2e-3,
            "caixa mínima em UTM",
        );
        afirma_perto(
            q1.aabb_max[k],
            q0.aabb_max[k] + ORIGEM_UTM[k],
            2e-3,
            "caixa máxima em UTM",
        );
        assert!(
            q1.aabb_min[k] <= q1.aabb_max[k],
            "caixa invertida no eixo {k}"
        );
    }
}

#[test]
fn normal_do_plano_e_normalizada_qualquer_que_seja_o_modulo() {
    // Módulo 2 (normalizada) e 1e-5 (acima da folga de normal nula): a fôrma e o volume não mudam.
    for fator in [2.0, 1e-5] {
        let (v, p, mut pl) = caixa(4.0, 3.0, 2.0);
        for plano in &mut pl {
            plano.normal = plano.normal.map(|c| c * fator);
        }
        let s = preparar_solido(&v, &p, &pl, true).expect("plano com normal fora da unidade");
        afirma_perto(s.volume_m3, 24.0, 1e-9, "volume");
        afirma_perto(s.areas.topo, 12.0, 1e-9, "topo");
        afirma_perto(s.areas.fundo, 12.0, 1e-9, "fundo");
        afirma_perto(s.areas.forma_m2(), 28.0, 1e-9, "forma");
    }
}

#[test]
fn ponto_de_plano_e_vertices_nao_finitos_sao_recusados() {
    let (v, p, pl) = caixa(4.0, 3.0, 2.0);
    let mut ponto_nan = pl.clone();
    ponto_nan[0].ponto = [f64::NAN, 0.0, 0.0];
    assert!(matches!(
        preparar_solido(&v, &p, &ponto_nan, true),
        Err(ErroBim::GeometriaDegenerada { .. })
    ));
    let mut v_nan = v.clone();
    v_nan[6][0] = f64::NAN;
    assert!(matches!(
        preparar_solido(&v_nan, &p, &pl, true),
        Err(ErroBim::GeometriaDegenerada { .. })
    ));
    let mut v_inf = v.clone();
    v_inf[2][1] = f64::INFINITY;
    assert!(matches!(
        preparar_solido(&v_inf, &p, &pl, true),
        Err(ErroBim::GeometriaDegenerada { .. })
    ));
}

#[test]
fn face_quase_paralela_ao_plano_com_so_alguns_vertices_nele_e_curva() {
    // Topo com os vértices de x = 1 erguidos 1e-5 m: a normal faz ~1e-5 rad com o plano (passa a folga de
    // paralelo) e os vértices de x = 0 ficam no plano. Só "todos no plano" torna a face plana; a face é curva.
    let (mut v, p, pl) = caixa(1.0, 1.0, 1.0);
    v[5][2] += 1e-5;
    v[6][2] += 1e-5;
    let s = preparar_solido(&v, &p, &pl, true).expect("topo inclinado");
    afirma_perto(s.areas.curva, 1.0, 1e-9, "curva");
    afirma_perto(s.areas.topo, 0.0, 1e-9, "topo");
}

#[test]
fn laje_inclinada_virada_para_baixo_e_teto_e_nao_ingreme() {
    // Cunha de 60° virada de cabeça para baixo: a rampa olha para baixo e fica com o sólido por cima.
    let h = 4.0 * 60.0_f64.to_radians().tan();
    let (mut v, p, mut pl) = cunha(h);
    for ponto in &mut v {
        ponto[2] = h - ponto[2];
    }
    let norma_rampa = (h * h + 16.0).sqrt();
    pl[0].ponto = [0.0, 0.0, h];
    pl[0].normal = [0.0, 0.0, 1.0];
    pl[2].ponto = [0.0, 0.0, h];
    pl[2].normal = [-h / norma_rampa, 0.0, -4.0 / norma_rampa];
    let s = preparar_solido(&v, &p, &pl, true).expect("laje inclinada virada para baixo");
    afirma_perto(s.areas.teto, 3.0 * norma_rampa, 1e-9, "teto");
    afirma_perto(s.areas.inclinada_ingreme, 0.0, 1e-9, "íngreme");
    afirma_perto(s.areas.topo, 12.0, 1e-9, "topo");
    afirma_perto(s.areas.vertical, 7.0 * h, 1e-9, "vertical");
    afirma_perto(
        s.areas.forma_m2(),
        7.0 * h + 3.0 * norma_rampa,
        1e-9,
        "forma",
    );
    assert!(fechamento_ok(&s.malha), "laje virada para baixo não fechou");
}

/// Bloco 10 × 6 × 5 com um dente de `alt` m no fundo (`x 0..3`, `z 0..alt`), extrudado em y 0..6.
fn bloco_com_dente_de(alt: f64) -> (Vec<[f64; 3]>, Vec<Vec<usize>>, Vec<PlanoFace>) {
    let perfil = [
        (0.0, alt),
        (3.0, alt),
        (3.0, 0.0),
        (10.0, 0.0),
        (10.0, 5.0),
        (0.0, 5.0),
    ];
    let mut vertices = Vec::new();
    for y in [0.0, 6.0] {
        for &(x, z) in &perfil {
            vertices.push([x, y, z]);
        }
    }
    let mut poligonos = vec![vec![0, 1, 2, 3, 4, 5], vec![6, 11, 10, 9, 8, 7]];
    for i in 0..6usize {
        let j = (i + 1) % 6;
        poligonos.push(vec![i, i + 6, j + 6, j]);
    }
    let plano = |normal: [f64; 3], ponto: [f64; 3]| PlanoFace { ponto, normal };
    let planos = vec![
        plano([0.0, -1.0, 0.0], [0.0, 0.0, 0.0]),
        plano([0.0, 1.0, 0.0], [0.0, 6.0, 0.0]),
        plano([0.0, 0.0, -1.0], [0.0, 0.0, alt]),
        plano([-1.0, 0.0, 0.0], [3.0, 0.0, 0.0]),
        plano([0.0, 0.0, -1.0], [0.0, 0.0, 0.0]),
        plano([1.0, 0.0, 0.0], [10.0, 0.0, 0.0]),
        plano([0.0, 0.0, 1.0], [0.0, 0.0, 5.0]),
        plano([-1.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
    ];
    (vertices, poligonos, planos)
}

#[test]
fn degrau_de_5_mm_no_fundo_nao_vira_fundo() {
    // Teto do dente a 5 mm do piso: é teto (a folga de cota é 1e-6 · diagonal, ≈ 1e-5 m), não fundo.
    let (v, p, pl) = bloco_com_dente_de(0.005);
    let s = preparar_solido(&v, &p, &pl, true).expect("bloco com degrau de 5 mm");
    afirma_perto(s.volume_m3, 299.91, 1e-9, "volume");
    afirma_perto(s.areas.fundo, 42.0, 1e-9, "fundo");
    afirma_perto(s.areas.teto, 18.0, 1e-9, "teto do degrau");
    assert!(fechamento_ok(&s.malha), "bloco com degrau não fechou");
}

#[test]
fn face_com_mais_de_mil_lados_e_triangulos_demais_sao_recusados_antes() {
    let circulo = |n: usize| -> Vec<[f64; 3]> {
        (0..n)
            .map(|i| {
                let t = 2.0 * std::f64::consts::PI * (i as f64) / (n as f64);
                [t.cos(), t.sin(), 0.0]
            })
            .collect()
    };
    let n = civil_bim::livre::MAX_LADOS_FACE + 1;
    let erro = preparar_solido(&circulo(n), &[(0..n).collect()], &[], true)
        .expect_err("face de 1001 lados");
    assert_eq!(
        erro,
        ErroBim::GeometriaDegenerada {
            mensagem: "polígono 0 tem 1001 lados; o limite é 1000".to_owned()
        }
    );

    // 101 faces de 1000 lados: Σ(lados − 2) = 100 798 passa do limite antes de qualquer triangulação.
    let m = civil_bim::livre::MAX_LADOS_FACE;
    let faces = vec![(0..m).collect::<Vec<usize>>(); 101];
    let erro = preparar_solido(&circulo(m), &faces, &[], true).expect_err("triângulos demais");
    assert_eq!(
        erro,
        ErroBim::GeometriaDegenerada {
            mensagem: "sólido com 100798 triângulos; o limite é 100000".to_owned()
        }
    );
}

/// Prisma de altura 1 sobre o contorno `base` (xy): tampas de baixo (sentido invertido) e de cima, e uma parede
/// por aresta. Serve para pôr uma face só (a tampa) à prova de triangulação, com a malha fechada.
fn prisma_sobre(base: &[(f64, f64)]) -> (Vec<[f64; 3]>, Vec<Vec<usize>>) {
    let n = base.len();
    let mut vertices: Vec<[f64; 3]> = base.iter().map(|&(x, y)| [x, y, 0.0]).collect();
    vertices.extend(base.iter().map(|&(x, y)| [x, y, 1.0]));
    let mut poligonos: Vec<Vec<usize>> = vec![(n..2 * n).collect(), (0..n).rev().collect()];
    for i in 0..n {
        let j = (i + 1) % n;
        poligonos.push(vec![i, j, j + n, i + n]);
    }
    (vertices, poligonos)
}

#[test]
fn face_sem_orelha_valida_e_recusada_com_o_numero_de_lados() {
    // Hexágono auto-cruzado (sem vértice colinear) como tampa de um prisma: nenhum vértice é orelha válida e
    // nenhum está quase na reta. A face não se triangula, e o erro diz quantos lados ela tem.
    let base = [
        (3.0, 4.0),
        (6.0, 2.0),
        (3.0, 5.0),
        (3.0, 3.0),
        (1.0, 5.0),
        (5.0, 9.0),
    ];
    let (vertices, poligonos) = prisma_sobre(&base);
    let erro = preparar_solido(&vertices, &poligonos, &[], true).expect_err("sem orelha");
    assert_eq!(
        erro,
        ErroBim::GeometriaDegenerada {
            mensagem: "face de 6 lados sem orelha válida: não dá para triangular".to_owned()
        }
    );
}

#[test]
fn vertice_quase_na_reta_acima_do_ruido_continua_sem_orelha() {
    // O vértice F está a 1e-13 m² da reta de E e A (área dupla do triângulo EFA): abaixo da folga fixa de
    // orelha (1e-12), mas acima do ruído da coordenada desta peça (≈ 1,6e-14 · lado ≈ 4,5e-14). Não é quase
    // reta, então a face continua recusada. Com o ruído ×10 ou ×1000 o vértice sairia e o sólido passaria.
    let base = [
        (7.0, 9.0),
        (5.0, 4.0),
        (2.0, 2.0),
        (0.0, 5.0),
        (8.0, 7.0),
        (7.5 - 4e-14, 8.0 - 2e-14),
    ];
    let (vertices, poligonos) = prisma_sobre(&base);
    let erro = preparar_solido(&vertices, &poligonos, &[], true).expect_err("sem orelha");
    assert_eq!(
        erro,
        ErroBim::GeometriaDegenerada {
            mensagem: "face de 6 lados sem orelha válida: não dá para triangular".to_owned()
        }
    );
}

#[test]
fn entre_dois_vertices_quase_na_reta_sai_o_de_menor_area() {
    // Dois vértices quase na reta (G com 1e-14 m², F com 3e-14 m², ambos no ruído): sai primeiro o de menor
    // |área dupla|, e o triângulo degenerado de G é o primeiro da tampa (vértices 8, 9, 10 da malha).
    let base = [
        (3.0, 4.0),
        (9.0, 8.0),
        (5.000_000_000_000_001, 5.999_999_999_999_999),
        (1.0, 4.0),
        (2.0, 6.0),
        (5.0, 6.0),
        (4.000_000_000_000_007, 4.999_999_999_999_993),
    ];
    let (vertices, poligonos) = prisma_sobre(&base);
    let s = preparar_solido(&vertices, &poligonos, &[], true).expect("dois quase na reta");
    let mut primeiro = s.malha.faces_triangulares[0];
    primeiro.sort_unstable();
    assert_eq!(primeiro, [8, 9, 10]);
    assert!(fechamento_ok(&s.malha), "malha não fechou");
}

#[test]
fn plano_que_casa_com_a_face_vale_o_de_maior_normal_nao_o_primeiro() {
    // Chanfro de 45° com dois planos que casam com a hipotenusa: o exato e um girado 2e-6 rad (|n·w| ≈ 1 nos
    // dois, então ambos passam a folga de paralelo, e os quatro vértices da face ficam a menos de 1e-6 m do
    // girado). Vale o de maior |n·w|, o exato: a face é suave. Pegar o girado, que vem primeiro, daria nz
    // 1,4e-6 abaixo do limite de 45° e a face sairia íngreme.
    let c = 0.1;
    let base = rampa(c, c, 0.1);
    let theta = 2e-6_f64;
    let (seno, cosseno) = theta.sin_cos();
    let n1 = base.planos[4].normal;
    let n2 = [
        cosseno * n1[0] + seno * n1[2],
        0.0,
        -seno * n1[0] + cosseno * n1[2],
    ];
    let mut planos = base.planos.clone();
    planos.insert(
        4,
        PlanoFace {
            ponto: [c, 0.0, 0.0],
            normal: n2,
        },
    );
    let s = preparar_solido(&base.vertices, &base.poligonos, &planos, true)
        .expect("chanfro com dois planos");
    afirma_perto(s.areas.inclinada_ingreme, 0.0, 1e-9, "íngreme");
    afirma_perto(
        s.areas.inclinada_suave,
        0.1 * c * std::f64::consts::SQRT_2,
        1e-9,
        "suave",
    );
}

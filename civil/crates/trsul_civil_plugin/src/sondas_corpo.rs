//! Sondas do sólido por zona da ensecadeira (Parte B0). Descartáveis: só existem com a feature
//! `sondas`, fora do produto. Toda mensagem começa por `TRS_SONDA ` para o roteiro achar no
//! `history`. O roteiro é `civil/scripts/sondas_corpo.py`.
//!
//! Comandos:
//! - `TRS_SONDA_CORPO_POLY <n>`: S1, tubo `PolyfaceMesh` de `n` vértices (múltiplo de 4).
//! - `TRS_SONDA_CORPO_MESH <n>`: S2, tubo `Mesh` (malha SubD) de `n` vértices.
//! - `TRS_SONDA_CORPO_RELER`: relê as malhas de tubo da camada `TRS-SONDA-3D` (depois de reabrir).
//! - `TRS_SONDA_CORPO_CONV <n> <a|b|c> [aneis=N] [aberta] [arco] [mesh] [mover] [ox=X] [oy=Y]
//!   [oz=Z] [c=C]`: cria o tubo com XDATA, converte com CONVTOSOLID (a: `Run` com a seleção
//!   pronta; b: `RunQuiet` e, se pedir, seleção e Enter; c: `Start`, seleção e Enter) e roda
//!   `MASSPROP` no sólido novo. `mover` cria na origem, converte e translada com `Transform`.
//! - `TRS_SONDA_CORPO_REAL`: S6, corpos reais de um projeto de teste, nas coordenadas do desenho.
//!
//! A seção do tubo é um trapézio: base 12, topo 4, altura 6 (área 48 m²). Vértices por anel: 4.

use std::time::Instant;

use civil_base::Ponto3;
use civil_cli::corredor_ensecadeira_do_projeto_com;
use civil_secao::{MalhaFechada, corpos_por_zona, malha_fechada, volume_malha};
use ocs_plugin_api::host::document::entities::{Mesh, PolyfaceFace, PolyfaceMesh, PolyfaceVertex};
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{
    CommandOutcome, CommandRequest, EntityType, ExtendedDataRecord, Handle, HostApi,
    SolidOperation, XDataValue,
};

use crate::projeto_calculo::{entrada_obra_da_ensecadeira, preparar_ensecadeira};

/// Aplicação do XDATA das sondas (a mesma do carimbo do TRSul).
const APP: &str = "TRSUL_CIVIL";
/// Classe gravada no XDATA das malhas e dos sólidos de teste.
const CLASSE: &str = "SONDA_CORPO";
/// Camada de todas as malhas de teste.
const CAMADA: &str = "TRS-SONDA-3D";
/// Raio do eixo do tubo em arco (S5), menor que a meia-base (6).
const RAIO_ARCO: f64 = 3.0;
/// Seção do tubo (Y, Z) em ordem anti-horária: base, lado direito, topo, lado esquerdo.
const SECAO: [(f64, f64); 4] = [(-6.0, 0.0), (6.0, 0.0), (2.0, 6.0), (-2.0, 6.0)];
/// Caminho do `plano.xml` de teste (o mesmo que o teste do plugin usa).
const PLANO_XML: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dados/plano.xml");
/// Projeto de teste de S6: uma ensecadeira «Montante» com o mesmo texto dos testes do plugin.
const PROJETO_S6: &str = "landxml = PLANO\nsuperficie.terreno = TERRENO\neixo = Eixo\n\
    perfil = Perfil\nestacas.intervalo = 50\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
    secao.talude_aterro = 2\nsecao.talude_rocha = 0,25\n\
    ensecadeira.montante.nome = Montante\nensecadeira.montante.cota_crista = 15\n\
    ensecadeira.montante.largura_crista = 6\nensecadeira.montante.talude_montante = 2\n\
    ensecadeira.montante.talude_jusante = 1.5\nensecadeira.montante.material_casca = enrocamento\n";

/// Ponto (x, y, z) em metros.
type Ponto = [f64; 3];

/// Malha de teste: vértices, triângulos e quantos triângulos são laterais (vêm primeiro).
struct Malha {
    vertices: Vec<Ponto>,
    triangulos: Vec<[usize; 3]>,
    laterais: usize,
}

/// Forma do eixo: reta ao longo de X com comprimento `c`, ou arco de raio [`RAIO_ARCO`] por 180°.
#[derive(Clone, Copy)]
enum Forma {
    Reta(f64),
    Arco,
}

/// Gera o tubo com `aneis` anéis de 4 vértices. `aberta` tira a tampa final.
fn gera(aneis: usize, forma: Forma, desl: Ponto, aberta: bool) -> Malha {
    let [dx, dy, dz] = desl;
    if aneis < 2 {
        return Malha {
            vertices: Vec::new(),
            triangulos: Vec::new(),
            laterais: 0,
        };
    }
    let passos = (aneis - 1) as f64;
    let mut vertices = Vec::with_capacity(4 * aneis);
    for r in 0..aneis {
        let t = r as f64 / passos;
        for (y, z) in SECAO {
            let ponto = match forma {
                Forma::Reta(c) => [c * t + dx, y + dy, z + dz],
                Forma::Arco => {
                    let (seno, cosseno) = (t * std::f64::consts::PI).sin_cos();
                    let raio = RAIO_ARCO - y;
                    [raio * cosseno + dx, raio * seno + dy, z + dz]
                }
            };
            vertices.push(ponto);
        }
    }
    let mut triangulos = Vec::with_capacity(8 * (aneis - 1) + 4);
    for r in 0..aneis - 1 {
        for k in 0..4 {
            let a = 4 * r + k;
            let a1 = 4 * r + (k + 1) % 4;
            let b = a + 4;
            let b1 = a1 + 4;
            triangulos.push([a, a1, b1]);
            triangulos.push([a, b1, b]);
        }
    }
    let laterais = triangulos.len();
    triangulos.push([0, 2, 1]);
    triangulos.push([0, 3, 2]);
    if !aberta {
        let l = 4 * (aneis - 1);
        triangulos.push([l, l + 1, l + 2]);
        triangulos.push([l, l + 2, l + 3]);
    }
    Malha {
        vertices,
        triangulos,
        laterais,
    }
}

/// Monta a `PolyfaceMesh` da malha, na camada `TRS-SONDA-3D`.
fn polyface(m: &Malha) -> PolyfaceMesh {
    let mut pf = PolyfaceMesh::new();
    pf.common.layer = CAMADA.to_owned();
    // `add_vertex` devolve o índice 1-based como i16 sem conferir: acima de 32 767 ele dá a volta.
    let ids: Vec<i16> = m
        .vertices
        .iter()
        .map(|&[x, y, z]| pf.add_vertex(PolyfaceVertex::from_xyz(x, y, z)))
        .collect();
    for &[a, b, c] in &m.triangulos {
        if let (Some(&ia), Some(&ib), Some(&ic)) = (ids.get(a), ids.get(b), ids.get(c)) {
            pf.add_face(PolyfaceFace::triangle(ia, ib, ic));
        }
    }
    pf
}

/// Monta a malha SubD (`Mesh`) com faces triangulares, na camada `TRS-SONDA-3D`.
fn malha_subd(m: &Malha) -> Mesh {
    let vs: Vec<Vector3> = m
        .vertices
        .iter()
        .map(|&[x, y, z]| Vector3::new(x, y, z))
        .collect();
    let tris: Vec<(usize, usize, usize)> =
        m.triangulos.iter().map(|&[a, b, c]| (a, b, c)).collect();
    let mut malha = Mesh::from_triangles(vs, &tris);
    malha.common.layer = CAMADA.to_owned();
    malha
}

/// Registro `TRSUL_CIVIL` de teste: [String classe, Integer16(1), String etiqueta].
fn registro(etiqueta: &str) -> ExtendedDataRecord {
    let mut r = ExtendedDataRecord::new(APP);
    r.add_value(XDataValue::String(CLASSE.into()));
    r.add_value(XDataValue::Integer16(1));
    r.add_value(XDataValue::String(etiqueta.into()));
    r
}

/// Linha de saída do roteiro: começa por `TRS_SONDA `.
fn info(host: &mut dyn HostApi, texto: &str) {
    host.push_info(&format!("TRS_SONDA {texto}"));
}

/// Índices (1-based, como a base grava) da última face lateral esperada.
fn ids_esperados(m: &Malha) -> Option<[i16; 3]> {
    let k = m.laterais.checked_sub(1)?;
    let [a, b, c] = *m.triangulos.get(k)?;
    Some([(a + 1) as i16, (b + 1) as i16, (c + 1) as i16])
}

/// Laterais de um tubo de `n` vértices (8 por segmento entre anéis).
fn laterais_de(n: usize) -> usize {
    (n / 4).saturating_sub(1) * 8
}

/// Caixa envolvente dos vértices, com `extra` somado (translação do modo `mover`).
fn caixa(vs: &[Ponto], extra: Ponto) -> (Ponto, Ponto) {
    let [ex, ey, ez] = extra;
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for &[x, y, z] in vs {
        let p = [x + ex, y + ey, z + ez];
        for (eixo, v) in p.into_iter().enumerate() {
            if let Some(menor) = lo.get_mut(eixo) {
                *menor = menor.min(v);
            }
            if let Some(maior) = hi.get_mut(eixo) {
                *maior = maior.max(v);
            }
        }
    }
    (lo, hi)
}

/// Lê os vértices pelo motor de volume: `(malha_fechada, volume_malha)`.
fn motor(m: &Malha) -> (bool, f64) {
    let mf = MalhaFechada {
        vertices: m
            .vertices
            .iter()
            .map(|&[x, y, z]| Ponto3::novo(x, y, z))
            .collect(),
        triangulos: m.triangulos.clone(),
    };
    (malha_fechada(&mf), volume_malha(&mf))
}

/// Relata uma `PolyfaceMesh` lida do documento: contagens, última face lateral e faixa dos índices.
fn relata_polyface(host: &mut dyn HostApi, pf: &PolyfaceMesh, laterais: usize, etiqueta: &str) {
    let n = pf.vertices.len();
    let na_faixa = |i: i16| i >= 1 && (i as usize) <= n;
    let fora = pf
        .faces
        .iter()
        .filter(|f| [f.index1, f.index2, f.index3].iter().any(|&i| !na_faixa(i)))
        .count();
    let ultima = laterais
        .checked_sub(1)
        .and_then(|k| pf.faces.get(k))
        .map(|f| [f.index1, f.index2, f.index3, f.index4]);
    let ultimo_vertice = pf.vertices.last().map(|v| v.location);
    info(
        host,
        &format!(
            "{etiqueta} polyface vertices={n} faces={} ultima_lateral={ultima:?} \
             faces_com_indice_fora={fora} ultimo_vertice={ultimo_vertice:?}",
            pf.faces.len()
        ),
    );
}

/// Relata uma `Mesh` lida do documento.
fn relata_mesh(host: &mut dyn HostApi, m: &Mesh, etiqueta: &str) {
    let triangulos = m.faces.iter().filter(|f| f.is_triangle()).count();
    let ultima = m.faces.last().map(|f| f.indices().to_vec());
    info(
        host,
        &format!(
            "{etiqueta} mesh vertices={} faces={} triangulos={triangulos} \
             subdivision_level={} ultima_face={ultima:?}",
            m.vertices.len(),
            m.faces.len(),
            m.subdivision_level
        ),
    );
}

/// Executa um comando de `run_command` e registra o `CommandOutcome` inteiro (ou o erro do host).
fn comando(host: &mut dyn HostApi, rotulo: &str, req: CommandRequest) -> Option<CommandOutcome> {
    match host.run_command(req) {
        Ok(saida) => {
            info(host, &format!("{rotulo} outcome={saida:?}"));
            Some(saida)
        }
        Err(erro) => {
            info(host, &format!("{rotulo} erro_host={erro}"));
            None
        }
    }
}

/// `true` se o comando parou esperando entrada.
fn espera(saida: &Option<CommandOutcome>) -> bool {
    saida.as_ref().is_some_and(|o| o.status == "waiting_input")
}

/// Handles dos sólidos (`Solid3D`) do documento.
fn solidos(host: &dyn HostApi) -> Vec<Handle> {
    host.document()
        .entities()
        .filter_map(|e| match e {
            EntityType::Solid3D(_) => Some(e.common().handle),
            _ => None,
        })
        .collect()
}

/// Camada e presença do XDATA `TRSUL_CIVIL` de uma entidade do documento.
fn camada_e_xdata(host: &dyn HostApi, h: Handle) -> (String, bool) {
    let camada = host
        .document()
        .entities()
        .find(|e| e.common().handle == h)
        .map(|e| e.common().layer.clone())
        .unwrap_or_else(|| "(não achada)".to_owned());
    (camada, host.read_record(h, APP).is_some())
}

/// Converte a entidade `src` com CONVTOSOLID pelo modo `modo` e devolve os sólidos novos.
fn converte(host: &mut dyn HostApi, src: Handle, modo: char, rotulo: &str) -> Vec<Handle> {
    let antes = solidos(&*host);
    if let Err(erro) = host.set_selection(&[src]) {
        info(host, &format!("{rotulo} set_selection_erro={erro}"));
    }
    let inicio = Instant::now();
    match modo {
        'a' => {
            comando(
                host,
                &format!("{rotulo} a Run"),
                CommandRequest::Run {
                    line: "CONVTOSOLID".into(),
                },
            );
        }
        'b' => {
            let saida = comando(
                host,
                &format!("{rotulo} b RunQuiet"),
                CommandRequest::RunQuiet {
                    line: "CONVTOSOLID".into(),
                },
            );
            if espera(&saida) {
                comando(
                    host,
                    &format!("{rotulo} b Selection"),
                    CommandRequest::Selection,
                );
                comando(host, &format!("{rotulo} b Enter"), CommandRequest::Enter);
            }
        }
        _ => {
            let saida = comando(
                host,
                &format!("{rotulo} c Start"),
                CommandRequest::Start {
                    name: "CONVTOSOLID".into(),
                },
            );
            if espera(&saida) {
                comando(
                    host,
                    &format!("{rotulo} c Selection"),
                    CommandRequest::Selection,
                );
                comando(host, &format!("{rotulo} c Enter"), CommandRequest::Enter);
            }
        }
    }
    let gasto = inicio.elapsed().as_secs_f64() * 1000.0;
    let novos: Vec<Handle> = solidos(&*host)
        .into_iter()
        .filter(|h| !antes.contains(h))
        .collect();
    let origem_ainda = host.document().entities().any(|e| e.common().handle == src);
    info(
        host,
        &format!(
            "{rotulo} converter_ms={gasto:.3} solidos_novos={} origem_ainda_no_desenho={origem_ainda}",
            novos.len(),
        ),
    );
    for h in &novos {
        let (camada, xdata) = camada_e_xdata(&*host, *h);
        info(
            host,
            &format!("{rotulo} solido handle={h:?} camada={camada} xdata_sobreviveu={xdata}"),
        );
    }
    novos
}

/// Roda `MASSPROP` nos sólidos dados (com a seleção pronta) e registra o tempo.
fn massprop(host: &mut dyn HostApi, hs: &[Handle], rotulo: &str) {
    if hs.is_empty() {
        info(host, &format!("{rotulo} massprop sem sólido"));
        return;
    }
    if let Err(erro) = host.set_selection(hs) {
        info(
            host,
            &format!("{rotulo} massprop set_selection_erro={erro}"),
        );
    }
    let inicio = Instant::now();
    comando(
        host,
        &format!("{rotulo} MASSPROP"),
        CommandRequest::Run {
            line: "MASSPROP".into(),
        },
    );
    info(
        host,
        &format!(
            "{rotulo} massprop_ms={:.3}",
            inicio.elapsed().as_secs_f64() * 1000.0
        ),
    );
}

/// S1: tubo `PolyfaceMesh` de `n` vértices. Relê no mesmo processo e registra.
fn poly(host: &mut dyn HostApi, n: usize) {
    let aneis = n / 4;
    let malha = gera(aneis, Forma::Reta(100.0), [0.0; 3], false);
    let mut pf = polyface(&malha);
    pf.common.extended_data.add_record(registro("s1"));
    let inicio = Instant::now();
    let h = host.add_entity(EntityType::PolyfaceMesh(pf));
    let gasto = inicio.elapsed().as_secs_f64() * 1000.0;
    info(
        host,
        &format!(
            "S1 n={n} aneis={aneis} vertices_criados={} faces_criadas={} handle_ok={} add_ms={gasto:.3}",
            malha.vertices.len(),
            malha.triangulos.len(),
            !h.is_null()
        ),
    );
    info(
        host,
        &format!("S1 esperado_ultima_lateral={:?}", ids_esperados(&malha)),
    );
    let lida = host.document().entities().find_map(|e| match e {
        EntityType::PolyfaceMesh(p) if e.common().handle == h => Some(p.clone()),
        _ => None,
    });
    match lida {
        Some(p) => relata_polyface(host, &p, malha.laterais, "S1 lida_mesmo_processo"),
        None => info(host, "S1 handle nao achado no documento"),
    }
}

/// S2: tubo `Mesh` (SubD) de `n` vértices, nível de suavização 0.
fn mesh_subd(host: &mut dyn HostApi, n: usize) {
    let aneis = n / 4;
    let malha = gera(aneis, Forma::Reta(100.0), [0.0; 3], false);
    let mut m = malha_subd(&malha);
    m.subdivision_level = 0;
    let h = host.add_entity(EntityType::Mesh(m));
    info(
        host,
        &format!("S2 n={n} aneis={aneis} handle_ok={}", !h.is_null()),
    );
    let lida = host.document().entities().find_map(|e| match e {
        EntityType::Mesh(m) if e.common().handle == h => Some(m.clone()),
        _ => None,
    });
    match lida {
        Some(m) => relata_mesh(host, &m, "S2 lida_mesmo_processo"),
        None => info(host, "S2 handle nao achado no documento"),
    }
}

/// `RELER`: relê as malhas da camada de teste (depois de reabrir o DWG).
fn reler(host: &mut dyn HostApi) {
    let achados: Vec<EntityType> = host
        .document()
        .entities()
        .filter(|e| match e {
            EntityType::PolyfaceMesh(p) => p.common.layer == CAMADA,
            EntityType::Mesh(m) => m.common.layer == CAMADA,
            _ => false,
        })
        .cloned()
        .collect();
    info(host, &format!("RELER malhas_na_camada={}", achados.len()));
    for e in &achados {
        match e {
            EntityType::PolyfaceMesh(p) => {
                let laterais = laterais_de(p.vertices.len());
                relata_polyface(host, p, laterais, "RELER");
            }
            EntityType::Mesh(m) => relata_mesh(host, m, "RELER"),
            _ => {}
        }
    }
}

/// Opções do `TRS_SONDA_CORPO_CONV`.
struct Opcoes {
    n: usize,
    modo: char,
    aneis: usize,
    aberta: bool,
    arco: bool,
    mesh: bool,
    mover: bool,
    ox: f64,
    oy: f64,
    oz: f64,
    c: f64,
}

/// Número de uma opção `chave=valor`.
fn numero(valor: &str) -> Result<f64, String> {
    valor
        .parse::<f64>()
        .map_err(|_| format!("número inválido: {valor}"))
}

impl Opcoes {
    /// Lê `<n> <modo> [opções]` de `partes` (a primeira é o nome do comando).
    fn ler(partes: &[&str]) -> Result<Opcoes, String> {
        let n = partes
            .get(1)
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(|| "falta o número de vértices".to_owned())?;
        let modo = partes.get(2).and_then(|s| s.chars().next()).unwrap_or('a');
        if !matches!(modo, 'a' | 'b' | 'c') {
            return Err(format!("modo «{modo}» desconhecido (a, b ou c)"));
        }
        let mut o = Opcoes {
            n,
            modo,
            aneis: 0,
            aberta: false,
            arco: false,
            mesh: false,
            mover: false,
            ox: 0.0,
            oy: 0.0,
            oz: 0.0,
            c: 100.0,
        };
        for t in partes.iter().skip(3).copied() {
            let (chave, valor) = t.split_once('=').unwrap_or((t, ""));
            match chave.to_ascii_lowercase().as_str() {
                "aberta" => o.aberta = true,
                "arco" => o.arco = true,
                "mesh" => o.mesh = true,
                "mover" => o.mover = true,
                "aneis" => {
                    o.aneis = valor
                        .parse::<usize>()
                        .map_err(|_| format!("aneis inválido: {valor}"))?
                }
                "ox" => o.ox = numero(valor)?,
                "oy" => o.oy = numero(valor)?,
                "oz" => o.oz = numero(valor)?,
                "c" => o.c = numero(valor)?,
                outro => return Err(format!("opção desconhecida: {outro}")),
            }
        }
        Ok(o)
    }

    fn desl(&self) -> Ponto {
        [self.ox, self.oy, self.oz]
    }
}

/// `TRS_SONDA_CORPO_CONV`: S3, S4 e S5 (ver o cabeçalho do módulo).
fn conv(host: &mut dyn HostApi, partes: &[&str]) {
    let o = match Opcoes::ler(partes) {
        Ok(o) => o,
        Err(erro) => {
            info(host, &format!("CONV erro_opcao: {erro}"));
            return;
        }
    };
    let aneis = if o.aneis >= 2 { o.aneis } else { o.n / 4 };
    let forma = if o.arco {
        Forma::Arco
    } else {
        Forma::Reta(o.c)
    };
    // Com `mover`, o tubo nasce na origem e é transladado depois da conversão.
    let origem: Ponto = if o.mover { [0.0; 3] } else { o.desl() };
    let malha = gera(aneis, forma, origem, o.aberta);
    let (fechada, volume) = motor(&malha);
    let (lo, hi) = caixa(&malha.vertices, [0.0; 3]);
    info(
        host,
        &format!(
            "CONV n={} aneis={aneis} modo={} vertices={} aberta={} arco={} mesh={} mover={} \
             motor_fechada={fechada} motor_volume={volume:.6} caixa_tubo={lo:?}..{hi:?}",
            o.n,
            o.modo,
            malha.vertices.len(),
            o.aberta,
            o.arco,
            o.mesh,
            o.mover
        ),
    );
    host.begin_undo_group("TRSul: sonda corpo");
    let inicio = Instant::now();
    let h = if o.mesh {
        let mut m = malha_subd(&malha);
        m.common.extended_data.add_record(registro("conv"));
        host.add_entity(EntityType::Mesh(m))
    } else {
        let mut p = polyface(&malha);
        p.common.extended_data.add_record(registro("conv"));
        host.add_entity(EntityType::PolyfaceMesh(p))
    };
    let xdata_origem = host.read_record(h, APP).is_some();
    info(
        host,
        &format!(
            "CONV criar_ms={:.3} handle_ok={} xdata_origem={xdata_origem}",
            inicio.elapsed().as_secs_f64() * 1000.0,
            !h.is_null(),
        ),
    );
    let novos = converte(host, h, o.modo, "CONV");
    let mut alvo: Vec<Handle> = novos.clone();
    if o.mover {
        if let Some(&s) = novos.first() {
            let [dx, dy, dz] = o.desl();
            let matriz = [
                1.0, 0.0, 0.0, 0.0, //
                0.0, 1.0, 0.0, 0.0, //
                0.0, 0.0, 1.0, 0.0, //
                dx, dy, dz, 1.0,
            ];
            match host.solid_operation(SolidOperation::Transform {
                handle: s,
                matrix: matriz,
            }) {
                Ok(novo) => {
                    info(host, &format!("CONV transform ok handle={novo:?}"));
                    alvo = vec![novo];
                }
                Err(erro) => info(host, &format!("CONV transform erro={erro}")),
            }
        }
        let (lo2, hi2) = caixa(&malha.vertices, o.desl());
        info(
            host,
            &format!("CONV caixa_esperada_apos_mover={lo2:?}..{hi2:?}"),
        );
    }
    massprop(host, &alvo, "CONV");
    host.end_undo_group();
}

/// S6: corpos reais do projeto de teste, nas coordenadas do desenho (`Origem::para_global`).
fn real(host: &mut dyn HostApi) {
    let texto = PROJETO_S6.replace("PLANO", PLANO_XML);
    let preparada = match preparar_ensecadeira(&*host, Some(&texto), Some("montante")) {
        Ok(p) => p,
        Err(erro) => {
            info(host, &format!("S6 preparar erro: {erro}"));
            return;
        }
    };
    let entrada = match entrada_obra_da_ensecadeira(
        &preparada.projeto,
        "montante",
        &preparada.fonte,
        preparada.nome_eixo.as_deref(),
        preparada.nome_perfil.as_deref(),
    ) {
        Ok(e) => e,
        Err(erro) => {
            info(host, &format!("S6 entrada erro: {}", erro.mensagem));
            return;
        }
    };
    let corredor =
        match corredor_ensecadeira_do_projeto_com(&preparada.projeto, Some("montante"), &entrada) {
            Ok(c) => c,
            Err(erro) => {
                info(host, &format!("S6 corredor erro: {}", erro.mensagem));
                return;
            }
        };
    let corpos = corpos_por_zona(&corredor.corredor);
    info(
        host,
        &format!(
            "S6 corpos={} avisos_corpos={:?}",
            corpos.corpos.len(),
            corpos.avisos
        ),
    );
    host.begin_undo_group("TRSul: sonda corpo real");
    for (i, c) in corpos.corpos.iter().enumerate() {
        let fechada = malha_fechada(&c.malha);
        let volume_local = volume_malha(&c.malha);
        info(
            host,
            &format!(
                "S6 corpo {i} material={} tipo={:?} estacas={:.3}..{:.3} vertices={} \
                 triangulos={} fechada={fechada} volume_motor_local={volume_local:.4}",
                c.material,
                c.tipo,
                c.estaca_inicial,
                c.estaca_final,
                c.malha.vertices.len(),
                c.malha.triangulos.len()
            ),
        );
        let reais: Vec<Ponto> = c
            .malha
            .vertices
            .iter()
            .map(|p| {
                let g = corredor.origem.para_global(*p);
                [g.x, g.y, g.z]
            })
            .collect();
        let (lo, hi) = caixa(&reais, [0.0; 3]);
        info(host, &format!("S6 corpo {i} caixa_global={lo:?}..{hi:?}"));
        let m = Malha {
            vertices: reais,
            triangulos: c.malha.triangulos.clone(),
            laterais: 0,
        };
        let mut pf = polyface(&m);
        pf.common
            .extended_data
            .add_record(registro(&format!("s6-{i}")));
        let h = host.add_entity(EntityType::PolyfaceMesh(pf));
        let novos = converte(host, h, 'a', &format!("S6 corpo {i}"));
        massprop(host, &novos, &format!("S6 corpo {i}"));
    }
    host.end_undo_group();
}

/// Despacha um comando de sonda do sólido por zona. Devolve `false` se o nome não for dele.
pub(crate) fn despachar(host: &mut dyn HostApi, cmd: &str) -> bool {
    let partes: Vec<&str> = cmd.split_whitespace().collect();
    let nome = partes
        .first()
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_default();
    match nome.as_str() {
        "TRS_SONDA_CORPO_POLY" => {
            match partes.get(1).and_then(|s| s.parse::<usize>().ok()) {
                Some(n) => poly(host, n),
                None => info(host, "S1 falta o número de vértices"),
            }
            true
        }
        "TRS_SONDA_CORPO_MESH" => {
            match partes.get(1).and_then(|s| s.parse::<usize>().ok()) {
                Some(n) => mesh_subd(host, n),
                None => info(host, "S2 falta o número de vértices"),
            }
            true
        }
        "TRS_SONDA_CORPO_RELER" => {
            reler(host);
            true
        }
        "TRS_SONDA_CORPO_CONV" => {
            conv(host, &partes);
            true
        }
        "TRS_SONDA_CORPO_REAL" => {
            real(host);
            true
        }
        _ => false,
    }
}

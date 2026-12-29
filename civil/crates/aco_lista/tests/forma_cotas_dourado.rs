//! Dourado das cotas da prancha de fôrma (Parte 2B): cada uma das 49 peças de
//! `tests/dados/forma_cotas/` contra o que o protótipo Python desenhou (`exporta2b.py`). Refaz o
//! referencial, `sugerir_cortes` (linhas `C`), `locacao` (`L`) e, para cada `F escala z0`, a folha na
//! ordem planta, teto, frente, lateral, A-A, B-B, C-C, com as marcas A e B nos dois primeiros.
//!
//! Folgas: plano, da borda, trecho, posições das cadeias, círculos e locação: 2 µm; vazio: 1e-6 m²;
//! mm de papel (N, T, X, W, g, h): 0,0005 mm; olhar: 1e-6. Textos, tipos, contagens e ordem: exatos.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr
)]

mod forma_cotas_comum;
mod forma_vista_comum;

// Cada teste usa só parte do auxiliar.
#[allow(dead_code)]
#[path = "forma_vista_comum/ajuda.rs"]
mod ajuda;

use std::path::Path;

use aco_lista::forma_cotas::{
    CorteMarcado, CorteSugerido, DesenhoCotado, DesenhoDaFolha, LugarDaCota, TipoDeLocacao,
    TipoDePosicao, TipoDeTraco, cadeia, circulos_da_vista, cotar, locacao, sugerir_cortes,
};
use aco_lista::forma_vista::{PecaForma, PedidoDeVista, Referencial, VistaDaPeca};
use forma_cotas_comum as gc;

/// Folga de plano, da borda, trecho, posições das cadeias, círculos e locação: 2 µm (metros).
const TOL_POS: f64 = 0.000002;
/// Folga do vazio: 1e-6 m².
const TOL_VAZIO: f64 = 0.000001;
/// Folga dos milímetros de papel: 0,0005 mm.
const TOL_MM: f64 = 0.0005;
/// Folga do olhar (vetor unitário).
const TOL_OLHAR: f64 = 0.000001;

/// Confere um número, anotando a diferença se passar da folga.
fn perto(a: f64, b: f64, tol: f64, onde: &str, erros: &mut Vec<String>) {
    let d = (a - b).abs();
    if d.is_nan() || d > tol {
        erros.push(format!("{onde}: {a} contra {b} (folga {tol})"));
    }
}

/// Nome do tipo de posição, como no arquivo.
fn nome_posicao(t: TipoDePosicao) -> &'static str {
    match t {
        TipoDePosicao::Extremo => "extremo",
        TipoDePosicao::Abertura => "abertura",
        TipoDePosicao::Saliencia => "saliencia",
        TipoDePosicao::Eixo => "eixo",
        TipoDePosicao::Ressalto => "ressalto",
    }
}

/// Nome do lugar da cota, como no arquivo.
fn nome_lugar(l: LugarDaCota) -> &'static str {
    match l {
        LugarDaCota::Linha => "linha",
        LugarDaCota::Prolongada => "prolongada",
        LugarDaCota::Chamada => "chamada",
    }
}

/// Maior diferença entre dois segmentos, na melhor das duas orientações (um eixo é o mesmo traço nos
/// dois sentidos).
fn dist_segmentos(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> f64 {
    let d = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).abs().max((p[1] - q[1]).abs());
    let direta = d(a[0], b[0]).max(d(a[1], b[1]));
    let cruzada = d(a[0], b[1]).max(d(a[1], b[0]));
    direta.min(cruzada)
}

/// Nome do tipo de traço, como no arquivo.
fn nome_traco(t: TipoDeTraco) -> &'static str {
    match t {
        TipoDeTraco::Extensao => "extensao",
        TipoDeTraco::Cota => "cota",
        TipoDeTraco::Tique => "tique",
        TipoDeTraco::Chamada => "chamada",
        TipoDeTraco::Referencia => "referencia",
        TipoDeTraco::Seta => "seta",
        TipoDeTraco::Eixo => "eixo",
    }
}

/// Compara a lista de círculos, cadeias, cotas, elevações, traços, letras, Ø e marcas de um desenho.
fn confere_desenho(p: &DesenhoCotado, v: &VistaDaPeca, g: &gc::DesG, erros: &mut Vec<String>) {
    let nome = &g.nome;
    // O: círculos, na ordem.
    let circ = circulos_da_vista(v);
    if circ.len() != g.circulos.len() {
        erros.push(format!(
            "{nome}: {} círculos contra {}",
            circ.len(),
            g.circulos.len()
        ));
    }
    // O: círculos, como conjunto (a ordem é a de travessia do grafo de linhas do Python: ver a doc do
    // módulo). Cada círculo do dourado acha o mais próximo ainda livre, a TOL_POS.
    let mut usados = vec![false; circ.len()];
    for (centro, raio) in &g.circulos {
        let melhor = circ
            .iter()
            .enumerate()
            .filter(|(i, _)| !usados[*i])
            .map(|(i, c)| {
                let d = (c.centro[0] - centro[0])
                    .abs()
                    .max((c.centro[1] - centro[1]).abs())
                    .max((c.raio - raio).abs());
                (i, d)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match melhor {
            Some((i, d)) if d <= TOL_POS => {
                usados[i] = true;
                perto(d, 0.0, TOL_POS, &format!("{nome} O"), erros);
            }
            _ => erros.push(format!("{nome} O: círculo ({centro:?}, {raio}) sem par")),
        }
    }
    // K: cadeias dos dois eixos, em ordem.
    let mut ks: Vec<(u8, f64, String)> = Vec::new();
    for k in 0..2 {
        for pc in cadeia(v, k).expect("vista com linhas tem cadeia") {
            ks.push((k as u8, pc.posicao_m, nome_posicao(pc.tipo).to_string()));
        }
    }
    if ks.len() != g.cadeias.len() {
        erros.push(format!(
            "{nome}: {} posições K contra {}",
            ks.len(),
            g.cadeias.len()
        ));
    }
    for (a, b) in ks.iter().zip(g.cadeias.iter()) {
        if a.0 != b.0 || a.2 != b.2 {
            erros.push(format!("{nome} K: {:?} contra {:?}", a, b));
        }
        perto(a.1, b.1, TOL_POS, &format!("{nome} K pos"), erros);
    }
    // Q: cotas, em mm, com lugar e texto exatos.
    if p.cotas.len() != g.cotas.len() {
        erros.push(format!(
            "{nome}: {} cotas contra {}",
            p.cotas.len(),
            g.cotas.len()
        ));
    }
    for (a, b) in p.cotas.iter().zip(g.cotas.iter()) {
        let ok = u32::from(a.eixo) == u32::from(b.eixo)
            && a.de == b.de
            && a.ate == b.ate
            && a.mm == b.mm
            && nome_lugar(a.lugar) == b.lugar
            && a.total == b.total
            && a.texto == b.texto;
        if !ok {
            erros.push(format!("{nome} Q: {:?} contra {:?}", a, b));
        }
    }
    // N: elevações.
    if p.niveis.len() != g.niveis.len() {
        erros.push(format!(
            "{nome}: {} elevações contra {}",
            p.niveis.len(),
            g.niveis.len()
        ));
    }
    for (a, b) in p.niveis.iter().zip(g.niveis.iter()) {
        perto(a.z_m, b.z, TOL_POS, &format!("{nome} N z"), erros);
        perto(a.y_mm, b.y, TOL_MM, &format!("{nome} N y"), erros);
        perto(a.y_marca_mm, b.ym, TOL_MM, &format!("{nome} N ym"), erros);
        if a.texto != b.texto {
            erros.push(format!("{nome} N texto: {} contra {}", a.texto, b.texto));
        }
    }
    // T: traços, na ordem.
    if p.tracos.len() != g.tracos.len() {
        erros.push(format!(
            "{nome}: {} traços contra {}",
            p.tracos.len(),
            g.tracos.len()
        ));
    }
    // Os eixos dos círculos (`eixo`) são conferidos como conjunto, pelo mesmo motivo que os círculos;
    // os demais traços, na ordem.
    let mut nossos_eixos: Vec<[[f64; 2]; 2]> = Vec::new();
    let mut dourados_eixos: Vec<[[f64; 2]; 2]> = Vec::new();
    for (a, b) in p.tracos.iter().zip(g.tracos.iter()) {
        if a.tipo == TipoDeTraco::Eixo {
            if b.0 != "eixo" {
                erros.push(format!("{nome} T: eixo contra {}", b.0));
            }
            nossos_eixos.push([a.a, a.b]);
            dourados_eixos.push([b.1, b.2]);
            continue;
        }
        if nome_traco(a.tipo) != b.0 {
            erros.push(format!(
                "{nome} T tipo: {} contra {}",
                nome_traco(a.tipo),
                b.0
            ));
        }
        for (x, y) in [(a.a, b.1), (a.b, b.2)] {
            perto(x[0], y[0], TOL_MM, &format!("{nome} T x"), erros);
            perto(x[1], y[1], TOL_MM, &format!("{nome} T y"), erros);
        }
    }
    if nossos_eixos.len() != dourados_eixos.len() {
        erros.push(format!("{nome}: eixos em número diferente"));
    }
    let mut usados = vec![false; nossos_eixos.len()];
    for d in &dourados_eixos {
        let melhor = nossos_eixos
            .iter()
            .enumerate()
            .filter(|(i, _)| !usados[*i])
            .map(|(i, a)| (i, dist_segmentos(*a, *d)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match melhor {
            Some((i, dist)) if dist <= TOL_MM => {
                usados[i] = true;
                perto(dist, 0.0, TOL_MM, &format!("{nome} T eixo"), erros);
            }
            _ => erros.push(format!("{nome} T eixo: {d:?} sem par")),
        }
    }
    // X: letras.
    if p.letras.len() != g.letras.len() {
        erros.push(format!(
            "{nome}: {} letras contra {}",
            p.letras.len(),
            g.letras.len()
        ));
    }
    for (a, b) in p.letras.iter().zip(g.letras.iter()) {
        if a.vertical != b.vertical || a.texto != b.texto {
            erros.push(format!("{nome} X: {:?} contra {:?}", a, b));
        }
        for i in 0..4 {
            perto(
                a.caixa[i],
                b.caixa[i],
                TOL_MM,
                &format!("{nome} X caixa"),
                erros,
            );
        }
    }
    // W: Ø.
    if p.diametros.len() != g.diametros.len() {
        erros.push(format!(
            "{nome}: {} Ø contra {}",
            p.diametros.len(),
            g.diametros.len()
        ));
    }
    for (a, b) in p.diametros.iter().zip(g.diametros.iter()) {
        if a.livre != b.livre || a.texto != b.texto {
            erros.push(format!("{nome} W: {:?} contra {:?}", a, b));
        }
        perto(
            a.contorno[0],
            b.contorno[0],
            TOL_MM,
            &format!("{nome} W x"),
            erros,
        );
        perto(
            a.contorno[1],
            b.contorno[1],
            TOL_MM,
            &format!("{nome} W y"),
            erros,
        );
    }
    // M: marcas, com os trechos grossos e finos.
    if p.marcas.len() != g.marcas.len() {
        erros.push(format!(
            "{nome}: {} marcas contra {}",
            p.marcas.len(),
            g.marcas.len()
        ));
    }
    for (a, b) in p.marcas.iter().zip(g.marcas.iter()) {
        if a.nome != b.nome {
            erros.push(format!("{nome} M nome: {} contra {}", a.nome, b.nome));
        }
        perto(
            a.olhar[0],
            b.olhar[0],
            TOL_OLHAR,
            &format!("{nome} M olhar"),
            erros,
        );
        perto(
            a.olhar[1],
            b.olhar[1],
            TOL_OLHAR,
            &format!("{nome} M olhar"),
            erros,
        );
        if a.grossos.len() != b.grossos.len() || a.finos.len() != b.finos.len() {
            erros.push(format!(
                "{nome} M: trechos {} e {} contra {} e {}",
                a.grossos.len(),
                a.finos.len(),
                b.grossos.len(),
                b.finos.len()
            ));
            continue;
        }
        for (s, t) in a
            .grossos
            .iter()
            .zip(b.grossos.iter())
            .chain(a.finos.iter().zip(b.finos.iter()))
        {
            for (x, y) in [(s[0], t[0]), (s[1], t[1])] {
                perto(x[0], y[0], TOL_MM, &format!("{nome} M trecho"), erros);
                perto(x[1], y[1], TOL_MM, &format!("{nome} M trecho"), erros);
            }
        }
    }
}

/// Monta os desenhos da folha, como `desenhos_da_folha` do protótipo (planta, teto, frente, lateral,
/// e os cortes sugeridos). Planta e teto levam as marcas dos cortes marcados.
fn monta(
    pc: &PecaForma,
    r: &Referencial,
    cortes: &[CorteSugerido; 3],
) -> Vec<(&'static str, VistaDaPeca, Vec<CorteMarcado>)> {
    let nomes = ["A-A", "B-B", "C-C"];
    let marcas: Vec<CorteMarcado> = cortes
        .iter()
        .zip(nomes.iter())
        .filter(|(c, _)| c.marcado)
        .map(|(c, n)| CorteMarcado {
            nome: n[..1].to_string(),
            olhar: c.olhar,
            plano: c.plano,
        })
        .collect();
    let pedido = |olhar: [f64; 3], plano: Option<f64>| PedidoDeVista {
        olhar,
        plano,
        ocultas: true,
    };
    let mut out = vec![
        (
            "planta",
            pc.vista(r, &pedido([0.0, 0.0, -1.0], None))
                .expect("planta"),
            marcas.clone(),
        ),
        (
            "teto",
            pc.planta_de_teto(r, true).expect("teto"),
            marcas.clone(),
        ),
        (
            "frente",
            pc.vista(r, &pedido(r.e1, None)).expect("frente"),
            Vec::new(),
        ),
        (
            "lateral",
            pc.vista(r, &pedido([-r.e0[0], -r.e0[1], -r.e0[2]], None))
                .expect("lateral"),
            Vec::new(),
        ),
    ];
    for (c, n) in cortes.iter().zip(nomes.iter()) {
        out.push((
            n,
            pc.vista(r, &pedido(c.olhar, Some(c.plano)))
                .expect("corte sugerido"),
            Vec::new(),
        ));
    }
    out
}

/// Confere uma peça inteira contra o dourado de cotas de mesmo nome.
/// Malha do dourado: a do arquivo de cotas (17 novos, com a malha dentro) ou a de
/// `tests/dados/forma_vista/` (os 26 antigos).
fn peca_de_vista(nome: &str) -> forma_vista_comum::Peca {
    match gc::texto_da_malha(nome) {
        Some(t) => forma_vista_comum::ler(&t).expect("malha do dourado de cotas"),
        None => forma_vista_comum::carregar(nome),
    }
}

fn confere(nome: &str) {
    let arq = peca_de_vista(nome);
    let malha = ajuda::malha_de(&arq);
    let pc = PecaForma::nova(&malha).expect("malha do dourado de vista é aceita");
    let r = pc.referencial();
    let g = gc::carregar(nome);
    let mut erros: Vec<String> = Vec::new();

    // C: cortes sugeridos.
    let cortes = sugerir_cortes(&pc, &r);
    if g.sugestoes.len() != 3 {
        erros.push(format!("{nome}: {} cortes no arquivo", g.sugestoes.len()));
    }
    for (a, b) in cortes.iter().zip(g.sugestoes.iter()) {
        if u32::from(a.eixo) != u32::from(b.eixo) || a.marcado != b.marcado {
            erros.push(format!("{nome} C eixo/marcado: {:?} contra {:?}", a, b));
        }
        perto(
            a.plano,
            b.plano,
            TOL_POS,
            &format!("{nome} C plano"),
            &mut erros,
        );
        perto(
            a.da_borda_m,
            b.da_borda,
            TOL_POS,
            &format!("{nome} C da_borda"),
            &mut erros,
        );
        perto(
            a.vazio_m2,
            b.vazio,
            TOL_VAZIO,
            &format!("{nome} C vazio"),
            &mut erros,
        );
        match (a.trecho_m, b.trecho) {
            (None, None) => {}
            (Some((x0, x1)), Some((y0, y1))) => {
                perto(x0, y0, TOL_POS, &format!("{nome} C de"), &mut erros);
                perto(x1, y1, TOL_POS, &format!("{nome} C ate"), &mut erros);
            }
            _ => erros.push(format!(
                "{nome} C trecho: {:?} contra {:?}",
                a.trecho_m, b.trecho
            )),
        }
    }

    // L: locação.
    let loc = locacao(&pc, &r);
    if loc.len() != g.locacoes.len() {
        erros.push(format!(
            "{nome}: {} pontos de locação contra {}",
            loc.len(),
            g.locacoes.len()
        ));
    }
    for (a, b) in loc.iter().zip(g.locacoes.iter()) {
        let tipo = match a.tipo {
            TipoDeLocacao::Canto => "canto",
            TipoDeLocacao::Centro => "centro",
            TipoDeLocacao::Ponta => "ponta",
        };
        if tipo != b.tipo {
            erros.push(format!("{nome} L tipo: {tipo} contra {}", b.tipo));
        }
        for i in 0..3 {
            perto(
                a.ponto[i],
                b.ponto[i],
                TOL_POS,
                &format!("{nome} L"),
                &mut erros,
            );
        }
    }

    // F: as folhas, desenho por desenho.
    let desenhos = monta(&pc, &r, &cortes);
    for folha in &g.folhas {
        let vistas: Vec<DesenhoDaFolha<'_>> = desenhos
            .iter()
            .map(|(_, v, m)| DesenhoDaFolha {
                vista: v,
                cortes: m,
            })
            .collect();
        let cotados = cotar(&vistas, folha.escala, folha.z0, &r)
            .expect("a folha de uma peça de dourado é cotada");
        if cotados.len() != folha.desenhos.len() {
            erros.push(format!(
                "{nome} F {}: {} desenhos contra {}",
                folha.escala,
                cotados.len(),
                folha.desenhos.len()
            ));
            continue;
        }
        for ((p, (nome_d, v, _)), dg) in cotados
            .iter()
            .zip(desenhos.iter())
            .zip(folha.desenhos.iter())
        {
            if *nome_d != dg.nome {
                erros.push(format!("{nome} F: desenho {nome_d} contra {}", dg.nome));
                continue;
            }
            confere_desenho(p, v, dg, &mut erros);
        }
    }

    assert!(
        erros.is_empty(),
        "{nome}: {} diferenças; as primeiras: {:#?}",
        erros.len(),
        erros.iter().take(8).collect::<Vec<_>>()
    );
}

/// Um teste por arquivo de `tests/dados/forma_cotas/`.
macro_rules! dourados {
    ($($nome:ident),* $(,)?) => {
        $(
            #[test]
            #[allow(non_snake_case)]
            fn $nome() {
                confere(stringify!($nome));
            }
        )*

        /// Nomes dos 49 arquivos que este teste cobre.
        const NOMES: &[&str] = &[$(stringify!($nome)),*];
    };
}

dourados!(
    ancora,
    ancora_sem_leitor,
    barragem,
    base80x30_h20,
    bloco_nicho_lado,
    bloco_vao,
    c101,
    c80,
    caixa_furo,
    caixa_furo_cego,
    chanfro_topo,
    chumb48,
    cilindro,
    cilindro_cone,
    consolo,
    cunha,
    decimos,
    degraus,
    dente_250,
    dois_furos,
    escada,
    friso3,
    furo_obliquo_cruz,
    g32,
    galeria,
    ilha_no_vazio,
    laje_aberturas,
    laje_L,
    laje_recorte_canto,
    laje_viga,
    nariz,
    nariz_torto,
    narizes_tubo,
    parede_furo,
    pente30,
    pilar40,
    pilar_dois_narizes,
    pilarete,
    placa_fina,
    poco_rebaixo,
    quebrada,
    ranhura6,
    rebaixo,
    retangulo_arredondado,
    sapata_divisa,
    terco_333,
    tomada,
    tubo60,
    u_canal_trap,
);

/// Os 49 arquivos existem, são todos os da pasta e todos são lidos (sem linha desconhecida).
#[test]
fn todos_os_arquivos_foram_lidos() {
    let pasta = format!("{}/tests/dados/forma_cotas", env!("CARGO_MANIFEST_DIR"));
    let mut achados: Vec<String> = std::fs::read_dir(Path::new(&pasta))
        .expect("pasta dos dourados das cotas")
        .filter_map(|e| e.ok())
        .map(|e| {
            e.file_name()
                .to_string_lossy()
                .trim_end_matches(".txt")
                .to_string()
        })
        .collect();
    achados.sort();
    let mut esperados: Vec<String> = NOMES.iter().map(|s| s.to_string()).collect();
    esperados.sort();
    assert_eq!(esperados.len(), 49, "são 49 peças");
    assert_eq!(
        achados, esperados,
        "a pasta tem exatamente os 49 nomes do teste"
    );
    for nome in NOMES {
        let g = gc::carregar(nome);
        assert_eq!(g.folhas.len(), 2, "{nome}: duas folhas (1:50 e 1:100)");
    }
}

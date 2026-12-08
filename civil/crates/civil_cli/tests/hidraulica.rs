//! Comando `hidraulica`: tabela do canal contra a conta à mão (lados diferentes, terreno
//! inclinado na transversal, topo da rocha cruzando o fundo, recorte por estacas), trecho em
//! aterro que falha sozinho, sentido do escoamento e circuito de adução (Manning, Darcy,
//! localizada e canal); e `volumes` sobre o projeto em aterro.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod comum;

use std::f64::consts::PI;

use civil_cli::executar;
use comum::*;

/// LandXML do projeto em aterro: terreno plano em x e descendo 0,1 m por metro para o norte
/// (z = 10 − 0,1·y), eixo reto de 100 m, fundo 4 em 0, 3 em 50 e 2 em 100 (PIV em 50), sem
/// rocha. O fundo cruza o terreno em s = 75: antes dali é corte, depois é aterro.
fn xml_aterro() -> String {
    let xs = [-50.0, 50.0];
    let ys = [-30.0, 130.0];
    let terreno = xml_superficie("TOPOGRAFIA", &xs, &ys, |_, y| 10.0 - 0.1 * y);
    let eixo = format!(
        "<Alignment name=\"Eixo\" length=\"100\" staStart=\"0\"><CoordGeom>\n\
         <Line><Start>{}</Start><End>{}</End></Line>\n\
         </CoordGeom><Profile name=\"Perfis\">\n\
         <ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>50 3</PVI><PVI>100 2</PVI></ProfAlign>\n\
         </Profile></Alignment>\n",
        ponto_xml(0.0, 0.0),
        ponto_xml(0.0, 100.0)
    );
    xml_arquivo(&[terreno], &[eixo])
}

const PROJETO_ATERRO: &str = "\
# Terreno descendo para o norte; o trecho de 50 a 100 m passa de corte a aterro.
landxml = aterro.xml
superficie.terreno = TOPOGRAFIA
secao.largura_fundo = 4
secao.talude_solo = 1
secao.talude_aterro = 2
hidraulica.vazao = 5
canal.n = 0,025
";

#[test]
fn arquivos_de_dados_conferem() {
    conferir_ou_gravar("aterro.xml", &xml_aterro());
    conferir_ou_gravar("aterro.txt", PROJETO_ATERRO);
}

/// Trecho em aterro. Estacas 0, 20, 40, 50, 60, 80, 100. Rampas de 0 a 50 e de 50 a 100,
/// ambas descendo 0,02 (1 m em 50 m): declividade 0,020000 no sentido crescente.
/// - trecho 1 (0 a 50): seções de 0 (corte de 6 m, talude 1) a 50 (corte de 2 m); a face
///   acaba no terreno, então a altura é 6 em 0 e 2 em 50 e fica a menor, 2 m, com aviso;
/// - trecho 2 (50 a 100): em 80 e 100 o fundo está acima do terreno (aterro), a face desce
///   a partir da borda: altura 0, margem sem contenção, o trecho falha sozinho.
#[test]
fn trecho_em_aterro_falha_sozinho_com_aviso() {
    conferir_ou_gravar("aterro.xml", &xml_aterro());
    conferir_ou_gravar("aterro.txt", PROJETO_ATERRO);
    let saida = executar(&["hidraulica".to_owned(), caminho_dados("aterro.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    assert_eq!(linhas.len(), 3, "{}", saida.stdout);
    let t1 = celulas(linhas[1]);
    let t2 = celulas(linhas[2]);
    // Trecho 1: bom.
    assert_eq!(t1[0], "E 0+0,000");
    assert_eq!(t1[1], "E 2+10,000");
    assert_eq!(t1[2], "50,000");
    assert_eq!(t1[3], "0,020000");
    assert_eq!(t1[6], "1,000");
    assert_eq!(t1[7], "1,000");
    assert_eq!(t1[8], "2,000");
    assert_eq!(t1[16], "", "erro do trecho 1: {}", t1[16]);
    // Profundidade normal conferida contra um solver independente (b = 4, m = 1, n = 0,025,
    // S = 0,02, Q = 5). À mão com y = 0,406 m: A = 4·0,406 + 0,406² = 1,789 m²;
    // P = 4 + 2·0,406·√2 = 5,149 m; R = 0,3475 m; R^(2/3) = 0,4942;
    // Q = (1/0,025)·1,789·0,4942·√0,02 = 5,0 m³/s.
    let yn = profundidade_normal(4.0, 1.0, 1.0, 5.0, 0.025, 0.02);
    assert!(
        (numero(t1[9]) - yn).abs() <= 5.1e-4,
        "{} contra {yn}",
        t1[9]
    );
    assert!((yn - 0.406).abs() < 1e-3, "{yn}");
    // Trecho 2: falha sozinho, sem número de resultado, com o erro na última coluna.
    assert_eq!(t2[0], "E 2+10,000");
    assert_eq!(t2[1], "E 5+0,000");
    assert_eq!(t2[3], "0,020000");
    assert_eq!(t2[8], "", "altura sem seção");
    assert_eq!(t2[9], "");
    assert!(t2[16].contains("primeira berma"), "{}", t2[16]);
    assert!(t2[16].contains("margem sem contenção"), "{}", t2[16]);
    // Avisos: margem sem contenção (trecho 2) e variação da altura (trecho 1).
    let avisos: Vec<&str> = saida.stderr.lines().collect();
    assert!(
        avisos.iter().any(|a| a.starts_with("aviso: ")
            && a.contains("E 2+10,000 a E 5+0,000")
            && a.contains("margem sem contenção")),
        "{}",
        saida.stderr
    );
    assert!(
        avisos
            .iter()
            .any(|a| a.contains("E 0+0,000 a E 2+10,000") && a.contains("altura")),
        "{}",
        saida.stderr
    );
    assert!(
        avisos.iter().all(|a| a.starts_with("aviso: ")),
        "{}",
        saida.stderr
    );
    assert!(!saida.stdout.contains("NaN"));
}

#[test]
fn sentido_decrescente_inverte_o_sinal_da_declividade() {
    // A água corre para as estacas decrescentes: o fundo que desce para o norte passa a ser
    // adverso (declividade −0,02) e os dois trechos falham, cada um com o seu erro.
    let texto = PROJETO_ATERRO.replace(
        "landxml = aterro.xml",
        &format!(
            "canal.sentido = decrescente\nlandxml = {}",
            caminho_dados("aterro.xml")
        ),
    );
    let projeto = projeto_temporario("decrescente", &texto);
    let saida = executar(&["hidraulica".to_owned(), projeto.caminho.clone()]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    let t1 = celulas(linhas[1]);
    assert_eq!(t1[3], "-0,020000");
    assert!(t1[16].contains("declividade"), "{}", t1[16]);
    assert_eq!(t1[9], "");
}

#[test]
fn faltas_e_nomes_inexistentes_dizem_o_que_fazer() {
    let base = |extra: &str| {
        projeto_temporario(
            &format!("falta-{}", extra.len()),
            &format!("landxml = {}\n{extra}", caminho_dados("aterro.xml")),
        )
    };
    let corpo = "superficie.terreno = TOPOGRAFIA\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
                 secao.talude_aterro = 2\n";
    // Sem vazão.
    let p = base(corpo);
    let s = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert_eq!(s.codigo, 1);
    assert!(
        s.stderr.starts_with("erro: ") && s.stderr.contains("hidraulica.vazao"),
        "{}",
        s.stderr
    );
    assert!(s.stdout.is_empty());
    // Sem n.
    let p = base(&format!("{corpo}hidraulica.vazao = 5\n"));
    let s = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert!(s.stderr.contains("canal.n"), "{}", s.stderr);
    // Superfície que não existe: lista as que existem.
    let p = base(&corpo.replace("TOPOGRAFIA", "Topo\nhidraulica.vazao = 5\ncanal.n = 0,02"));
    let s = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert_eq!(s.codigo, 1);
    assert!(
        s.stderr.contains("«Topo»") && s.stderr.contains("«TOPOGRAFIA»"),
        "{}",
        s.stderr
    );
    // Perfil que não existe: lista os que existem.
    let p = base(&format!(
        "{corpo}hidraulica.vazao = 5\ncanal.n = 0,02\nperfil = Outro\n"
    ));
    let s = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert!(
        s.stderr.contains("«Outro»") && s.stderr.contains("«Greide»"),
        "{}",
        s.stderr
    );
    // Alinhamento que não existe.
    let p = base(&format!(
        "{corpo}hidraulica.vazao = 5\ncanal.n = 0,02\neixo = Nenhum\n"
    ));
    let s = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert!(
        s.stderr.contains("«Nenhum»") && s.stderr.contains("«Eixo»"),
        "{}",
        s.stderr
    );
}

/// Adução sobre o prisma: o circuito usa `aducao.vazao` = 8 m³/s (o canal do prisma usa
/// `hidraulica.vazao` = 5), queda bruta 30 m. Conta à mão de cada elemento:
/// - conduto 1, Manning cheio, D = 2 m, L = 100 m, n = 0,012: A = π, V = 8/π = 2,5465 m/s,
///   R = D/4 = 0,5; hf = n²·V²·L/R^(4/3) = 0,000144·6,4846·100/0,39685 = 0,23530 m;
/// - grade: K = 0,3, A = 6 m²: V = 8/6, hf = 0,3·V²/(2·9,80665) = 0,027192 m;
/// - conduto 3, Darcy, D = 1,5 m, L = 200 m, ε = 0,0003 m: V = 8/(π·0,75²) = 4,5271 m/s,
///   Re = V·D/ν = 6,79e6 (ν = 1e-6), f de Swamee-Jain = 0,25/[log10(ε/(3,7·D) +
///   5,74/Re^0,9)]² ≈ 0,01394; hf = f·(L/D)·V²/(2g) ≈ 1,94 m (calculado no teste);
/// - canal de fuga: S·L = 0,001·150 = 0,15 m (a vazão cabe: y_n = 1,29 m < 3 m).
#[test]
fn aducao_com_manning_darcy_localizada_e_canal() {
    let saida = executar(&["hidraulica".to_owned(), caminho_dados("aducao.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let partes: Vec<&str> = saida.stdout.split("\n\n").collect();
    assert_eq!(partes.len(), 2, "{}", saida.stdout);
    // Tabela do canal (prisma, `hidraulica.vazao` = 5): uma rampa de 0 a 100 m, declividade 0,01.
    let canal: Vec<&str> = partes[0].lines().collect();
    assert_eq!(canal.len(), 2);
    let t = celulas(canal[1]);
    assert_eq!(t[3], "0,010000");
    assert_eq!(t[6], "0,500"); // talude de rocha
    assert_eq!(t[8], "3,000"); // altura até o topo da rocha, a menor (em 0 m)
    let yn = profundidade_normal(4.0, 0.5, 0.5, 5.0, 0.03, 0.01);
    assert!((numero(t[9]) - yn).abs() <= 5.1e-4);
    assert!(
        (numero(t[15]) - 1.0).abs() <= 5e-4,
        "perda = S·L = 1 m: {}",
        t[15]
    );

    let circuito: Vec<&str> = partes[1].lines().collect();
    assert_eq!(circuito[0], "rotulo;tipo;perda_m;aviso");
    assert_eq!(circuito.len(), 1 + 4 + 2, "{circuito:?}");
    let q = 8.0_f64;
    let g = 9.80665_f64;
    let a1 = PI;
    let v1 = q / a1;
    let hf1 = 0.012_f64.powi(2) * v1 * v1 * 100.0 / 0.5_f64.powf(4.0 / 3.0);
    let hf2 = 0.3 * (q / 6.0).powi(2) / (2.0 * g);
    let d3 = 1.5_f64;
    let v3 = q / (PI * d3 * d3 / 4.0);
    let re = v3 * d3 / 1.0e-6;
    let f = 0.25 / ((0.0003 / (3.7 * d3) + 5.74 / re.powf(0.9)).log10()).powi(2);
    let hf3 = f * (200.0 / d3) * v3 * v3 / (2.0 * g);
    let hf4 = 0.15;
    let total = hf1 + hf2 + hf3 + hf4;
    let esperados = [
        ("Tubulação forçada", "conduto", hf1),
        ("Grade", "localizada", hf2),
        ("Conduto Darcy", "conduto", hf3),
        ("Canal de fuga", "canal", hf4),
    ];
    for (linha, (rotulo, tipo, hf)) in circuito[1..5].iter().zip(esperados) {
        let c = celulas(linha);
        assert_eq!(c[0], rotulo);
        assert_eq!(c[1], tipo);
        assert!(
            (numero(c[2]) - hf).abs() <= 5.1e-4,
            "{rotulo}: {} contra {hf}",
            c[2]
        );
        assert_eq!(c[3], "");
    }
    // Valores fixos da conta à mão.
    assert!((hf1 - 0.23530).abs() < 5e-5, "{hf1}");
    assert!((hf2 - 0.027192).abs() < 5e-6, "{hf2}");
    assert!((hf3 - 1.94).abs() < 5e-3, "{hf3}");
    let c = celulas(circuito[5]);
    assert_eq!((c[0], c[1], c[3]), ("TOTAL", "", ""));
    assert!(
        (numero(c[2]) - total).abs() <= 5.1e-4,
        "{} contra {total}",
        c[2]
    );
    let c = celulas(circuito[6]);
    assert_eq!((c[0], c[1], c[3]), ("QUEDA_LIQUIDA", "", ""));
    assert!(
        (numero(c[2]) - (30.0 - total)).abs() <= 1.1e-3,
        "{} contra {}",
        c[2],
        30.0 - total
    );
}

#[test]
fn aducao_com_queda_liquida_negativa_avisa() {
    let texto = std::fs::read_to_string(caminho_dados("aducao.txt"))
        .unwrap()
        .replace("aducao.queda_bruta = 30", "aducao.queda_bruta = 0,5")
        .replace(
            "landxml = prisma.xml",
            &format!("landxml = {}", caminho_dados("prisma.xml")),
        );
    let projeto = projeto_temporario("queda-negativa", &texto);
    let saida = executar(&["hidraulica".to_owned(), projeto.caminho.clone()]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let ultima = saida.stdout.lines().last().unwrap();
    let c = celulas(ultima);
    assert_eq!(c[0], "QUEDA_LIQUIDA");
    assert!(numero(c[2]) < 0.0);
    assert_eq!(c[3], "queda líquida negativa");
    assert!(
        saida.stderr.contains("queda líquida negativa"),
        "{}",
        saida.stderr
    );
}

#[test]
fn elemento_da_aducao_invalido_devolve_a_tabela_do_canal_e_erro_1() {
    // Diâmetro minúsculo com rugosidade grande: ε/D acima de 0,05 é recusado por Darcy.
    let texto = std::fs::read_to_string(caminho_dados("aducao.txt"))
        .unwrap()
        .replace(
            "landxml = prisma.xml",
            &format!("landxml = {}", caminho_dados("prisma.xml")),
        )
        .replace("rugosidade=0,0003", "rugosidade=0,5");
    let projeto = projeto_temporario("darcy-ruim", &texto);
    let saida = executar(&["hidraulica".to_owned(), projeto.caminho.clone()]);
    assert_eq!(saida.codigo, 1);
    // Os avisos já conhecidos (aqui, o da altura variável do trecho) saem antes do erro, que é
    // a última linha.
    let linhas: Vec<&str> = saida.stderr.lines().collect();
    assert!(
        linhas
            .last()
            .is_some_and(|l| l.starts_with("erro: aducao.3 «Conduto Darcy» (linha ")),
        "{}",
        saida.stderr
    );
    assert!(
        linhas[..linhas.len() - 1]
            .iter()
            .all(|l| l.starts_with("aviso: "))
            && linhas.iter().any(|l| l.contains("altura")),
        "{}",
        saida.stderr
    );
    // A tabela do canal já calculada sai mesmo assim.
    assert!(
        saida.stdout.starts_with("estaca_inicial;"),
        "{}",
        saida.stdout
    );
    assert!(!saida.stdout.contains("TOTAL"));
}

#[test]
fn manning_do_trapezio_conferido_a_mao_no_sintetico() {
    // Primeira linha da tabela do projeto sintético: b = 6 m, taludes 0,25 H:1 V (rocha),
    // S = 0,002, n = 0,018, Q = 40 m³/s, y_n = 2,063 m. À mão: A = 6·2,063 + 0,25·2,063² =
    // 13,442 m²; P = 6 + 2·2,063·√(1 + 0,25²) = 10,253 m; R = 1,3110 m; R^(2/3) = 1,1978;
    // Q = (1/0,018)·13,442·1,1978·√0,002 = 40,0 m³/s.
    let saida = executar(&["hidraulica".to_owned(), caminho_dados("sintetico.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    assert_eq!(linhas.len(), 3);
    for linha in &linhas[1..] {
        let c = celulas(linha);
        let (b, me, md) = (numero(c[5]), numero(c[6]), numero(c[7]));
        let (s, n, y) = (numero(c[3]), numero(c[4]), numero(c[9]));
        let q = manning_trapezio(b, me, md, y, n, s);
        assert!((q - 40.0).abs() <= 0.02, "vazão de Manning {q} com y = {y}");
        let yn = profundidade_normal(b, me, md, 40.0, n, s);
        // O CSV traz declividade com 6 casas: o y independente usa o mesmo arredondamento.
        assert!((y - yn).abs() <= 1.1e-3, "{y} contra {yn}");
        // Velocidade e Froude coerentes com a lâmina impressa.
        let area = y * (b + 0.5 * (me + md) * y);
        let v = numero(c[11]);
        assert!(
            (v - 40.0 / area).abs() <= 2e-3,
            "velocidade {v} contra {}",
            40.0 / area
        );
        // folga = altura máxima − profundidade normal; perda = declividade × comprimento.
        assert!((numero(c[14]) - (numero(c[8]) - y)).abs() <= 1.1e-3);
        assert!((numero(c[15]) - s * numero(c[2])).abs() <= 1.1e-3);
    }
    // Primeira linha: números da conta à mão acima.
    let c = celulas(linhas[1]);
    assert_eq!(c[9], "2,063");
    assert_eq!(c[3], "0,002000");
}

// ---------------------------------------------------------------------------------------
// Seção hidráulica do trecho (face acabada): lados diferentes, terreno inclinado, rocha
// ---------------------------------------------------------------------------------------

/// `projeto.txt` sobre o prisma (`prisma.xml`) com as chaves extras, numa pasta temporária.
fn projeto_do_prisma(nome: &str, extra: &str) -> ProjetoTemporario {
    let base = std::fs::read_to_string(caminho_dados("prisma.txt"))
        .unwrap()
        .replace(
            "landxml = prisma.xml",
            &format!("landxml = {}", caminho_dados("prisma.xml")),
        );
    projeto_temporario(
        nome,
        &format!("{base}hidraulica.vazao = 5\ncanal.n = 0,03\n{extra}\n"),
    )
}

/// LandXML de eixo reto de (0, 0) a (0, 100) para o norte, com o terreno `terreno(x, y)`, a
/// rocha (se houver) e o perfil `Greide` dado (`<PVI>..</PVI>`).
fn xml_reto(
    terreno: impl Fn(f64, f64) -> f64,
    rocha: Option<&dyn Fn(f64, f64) -> f64>,
    pivs: &str,
) -> String {
    let xs = [-50.0, 50.0];
    let ys = [-30.0, 130.0];
    let mut superficies = vec![xml_superficie("TOPOGRAFIA", &xs, &ys, &terreno)];
    if let Some(r) = rocha {
        superficies.push(xml_superficie("Rocha", &xs, &ys, r));
    }
    let eixo = format!(
        "<Alignment name=\"Eixo\" length=\"100\" staStart=\"0\"><CoordGeom>\n\
         <Line><Start>{}</Start><End>{}</End></Line>\n\
         </CoordGeom><Profile name=\"Perfis\">\n\
         <ProfAlign name=\"Greide\">{pivs}</ProfAlign>\n\
         </Profile></Alignment>\n",
        ponto_xml(0.0, 0.0),
        ponto_xml(0.0, 100.0)
    );
    xml_arquivo(&superficies, &[eixo])
}

/// Roda `hidraulica` sobre um LandXML e um `projeto.txt` (relativo) numa pasta temporária.
fn hidraulica_sobre(nome: &str, xml: &str, projeto: &str) -> civil_cli::Saida {
    let pasta = PastaTemporaria::nova(nome);
    pasta.grava("terreno.xml", xml);
    let caminho = pasta.grava("projeto.txt", projeto);
    executar(&["hidraulica".to_owned(), caminho])
}

/// Lados com taludes de rocha diferentes: esquerdo 0,3 e direito 0,7 (H por V), sobre o prisma
/// (rocha plana em 7, fundo 4 − 0,01·s, n = 0,03, Q = 5 m³/s, b = 4 m). A face de cada lado
/// sobe em rocha até o topo da rocha: altura h = 7 − (4 − 0,01·s) = 3 + 0,01·s, a menor em
/// s = 0 (3 m). O CSV tem de trazer 0,300 à esquerda e 0,700 à direita (e não o contrário).
/// Profundidade normal por conta independente (bisseção do teste, e à mão): com y = 0,58 m,
/// A = 4y + 0,5·(0,3 + 0,7)·y² = 2,4882 m²; P = 4 + y·(√1,09 + √1,49) = 4 + 0,58·2,26469 =
/// 5,3135 m; R = 0,46828 m; R^(2/3) = 0,60303; Q = (1/0,03)·2,4882·0,60303·√0,01 = 5,001 m³/s,
/// ou seja, y_n = 0,5799 m.
#[test]
fn taludes_diferentes_nos_dois_lados_saem_cada_um_no_seu_lado() {
    let p = projeto_do_prisma(
        "lados-diferentes",
        "secao.esquerdo.talude_rocha = 0,3\nsecao.direito.talude_rocha = 0,7",
    );
    let saida = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    assert_eq!(linhas.len(), 2, "{}", saida.stdout);
    let t = celulas(linhas[1]);
    assert_eq!(t[6], "0,300", "talude esquerdo");
    assert_eq!(t[7], "0,700", "talude direito");
    assert_eq!(t[8], "3,000", "altura até o topo da rocha, a menor (s = 0)");
    assert_eq!(t[16], "", "erro: {}", t[16]);
    let yn = profundidade_normal(4.0, 0.3, 0.7, 5.0, 0.03, 0.01);
    assert!((yn - 0.5799).abs() < 5e-4, "{yn}");
    assert!((numero(t[9]) - yn).abs() <= 5.1e-4, "{} contra {yn}", t[9]);
    // Vazão de Manning com a lâmina impressa e os taludes impressos: fecha em Q = 5.
    let q = manning_trapezio(4.0, numero(t[6]), numero(t[7]), numero(t[9]), 0.03, 0.01);
    assert!((q - 5.0).abs() <= 0.01, "{q}");
    // A altura cresce com s (3 a 4 m): aviso de altura variável, e nenhum de talude.
    assert!(saida.stderr.contains("altura"), "{}", saida.stderr);
    assert!(!saida.stderr.contains("talude"), "{}", saida.stderr);
    // Invertendo os valores, as colunas se invertem.
    let p = projeto_do_prisma(
        "lados-diferentes-invertidos",
        "secao.esquerdo.talude_rocha = 0,7\nsecao.direito.talude_rocha = 0,3",
    );
    let saida = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    let t = celulas(saida.stdout.lines().nth(1).unwrap());
    assert_eq!((t[6], t[7]), ("0,700", "0,300"));
}

/// Terreno inclinado na transversal, z = 10 − 0,05·x (cai para a direita), fundo
/// z_f = 4 − 0,01·s, talude de solo 1:1, b = 4. A face de cada lado sobe até o terreno. Para o
/// eixo que segue para o norte, a esquerda é o lado de x < 0.
/// - direito: x = 2 + h, z = 4 + h − 0,01·s = 10 − 0,05·(2 + h) → h = (9,9 + 0,01·s − 4)/1,05;
///   em s = 0: h = 5,9/1,05 = 5,619048 m;
/// - esquerdo: x = −(2 + h), z = 10 + 0,05·(2 + h) → h = (6,1 + 0,01·s)/0,95; em s = 0:
///   6,421053 m, e em s = 100: 7,473684 m.
///
/// A altura adotada é a MENOR entre os lados e entre as seções: 5,619 (lado direito, s = 0).
/// Tomar só o lado esquerdo daria 6,421. Com o espelho (z = 10 + 0,05·x) vale 5,619 pelo lado
/// esquerdo.
#[test]
fn terreno_inclinado_na_transversal_adota_a_menor_altura() {
    let pivs = "<PVI>0 4</PVI><PVI>100 3</PVI>";
    let projeto = "landxml = terreno.xml\nsuperficie.terreno = TOPOGRAFIA\nsecao.largura_fundo = 4\n\
                   secao.talude_solo = 1\nsecao.talude_aterro = 2\nhidraulica.vazao = 5\n\
                   canal.n = 0,03\n";
    for (nome, inclinacao) in [("inclinado-direita", -0.05), ("inclinado-esquerda", 0.05)] {
        let xml = xml_reto(|x, _| 10.0 + inclinacao * x, None, pivs);
        let saida = hidraulica_sobre(nome, &xml, projeto);
        assert_eq!(saida.codigo, 0, "{nome}: {}", saida.stderr);
        let linhas: Vec<&str> = saida.stdout.lines().collect();
        assert_eq!(linhas.len(), 2, "{}", saida.stdout);
        let t = celulas(linhas[1]);
        assert_eq!(t[8], "5,619", "{nome}: altura adotada = a menor dos lados");
        assert_eq!((t[6], t[7]), ("1,000", "1,000"), "{nome}");
        assert_eq!(t[16], "", "{nome}: {}", t[16]);
        let yn = profundidade_normal(4.0, 1.0, 1.0, 5.0, 0.03, 0.01);
        assert!((yn - 0.5565).abs() < 5e-4, "{yn}");
        assert!(
            (numero(t[9]) - yn).abs() <= 5.1e-4,
            "{nome}: {} contra {yn}",
            t[9]
        );
        // folga = altura − profundidade normal.
        assert!(
            (numero(t[14]) - (5.619 - yn)).abs() <= 1.1e-3,
            "{nome}: {}",
            t[14]
        );
        // A altura varia entre as seções (5,619 a 7,474): aviso com os dois extremos.
        assert!(
            saida.stderr.contains("5,619 m a 7,474 m"),
            "{nome}: {}",
            saida.stderr
        );
    }
}

/// O topo da rocha cruza o fundo dentro do trecho. Terreno plano em 10, eixo de 100 m, fundo
/// z_f = 4 − 0,01·s (b = 4), rocha z_r = 3,5 + 0,3·(s − 50) (plano que sobe 0,3 por metro de
/// eixo), talude de rocha 0,5 e de solo 1. A espessura de rocha sobre o fundo é
/// t = z_r − z_f = 0,31·(s − 50): zero em s = 50 (entre as estacas 40 e 60).
/// - s = 0, 20, 40 (t < 0): só solo, talude 1, altura até o terreno 10 − z_f = 6,0; 6,2; 6,4;
/// - s = 60: rocha de 3,1 m (talude 0,5, altura 3,1 até o topo da rocha);
/// - s = 80, 100: o topo da rocha passa do terreno e é limitado a 10: talude 0,5, altura 6,8 e 7,0.
///
/// Talude adotado = o MENOR, 0,5 (o 1,0 do solo daria menos área ao canal); a altura adotada
/// é 3,1 (a menor). Avisos: talude varia de 0,500 a 1,000 (nos dois lados) e altura varia de
/// 3,100 m a 7,000 m. Profundidade normal de m = 0,5: 0,5791 m (à mão, com y = 0,58 m:
/// A = 4y + 0,5y² = 2,4882 m²; P = 4 + 2y·√1,25 = 5,2969 m; R = 0,46974; R^(2/3) = 0,60428;
/// Q = (1/0,03)·2,4882·0,60428·√0,01 = 5,012 m³/s, logo y_n um pouco abaixo de 0,58).
#[test]
fn rocha_cruzando_o_fundo_adota_o_talude_conservador_e_avisa_a_variacao() {
    let xml = xml_reto(
        |_, _| 10.0,
        Some(&|_, y| 3.5 + 0.3 * (y - 50.0)),
        "<PVI>0 4</PVI><PVI>100 3</PVI>",
    );
    let projeto = "landxml = terreno.xml\nsuperficie.terreno = TOPOGRAFIA\n\
                   superficie.rocha = Rocha\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
                   secao.talude_rocha = 0,5\nsecao.talude_aterro = 2\nhidraulica.vazao = 5\n\
                   canal.n = 0,03\n";
    let saida = hidraulica_sobre("rocha-cruza", &xml, projeto);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    assert_eq!(linhas.len(), 2, "{}", saida.stdout);
    let t = celulas(linhas[1]);
    assert_eq!((t[6], t[7]), ("0,500", "0,500"), "o menor talude");
    assert_eq!(t[8], "3,100", "a menor altura (s = 60)");
    assert_eq!(t[16], "", "erro: {}", t[16]);
    let yn = profundidade_normal(4.0, 0.5, 0.5, 5.0, 0.03, 0.01);
    assert!((yn - 0.5791).abs() < 5e-4, "{yn}");
    assert!((numero(t[9]) - yn).abs() <= 5.1e-4, "{} contra {yn}", t[9]);
    for lado in ["esquerdo", "direito"] {
        assert!(
            saida.stderr.lines().any(|a| a.starts_with("aviso: ")
                && a.contains(&format!("talude {lado} varia de 0,500 a 1,000"))
                && a.contains("adotado o menor")),
            "{lado}: {}",
            saida.stderr
        );
    }
    assert!(
        saida.stderr.contains("varia de 3,100 m a 7,000 m"),
        "{}",
        saida.stderr
    );
}

/// O topo da rocha paralelo ao fundo e só 0,4 mm acima dele: a primeira face (talude 0,5 de rocha)
/// sobe 0,0004 m e quebra para o solo (talude 1). Terreno em 10, fundo z_f = 4 − 0,01·s, rocha
/// z_r = z_f + 0,0004. A altura adotada é 0,0004 m, que o CSV (3 casas) escreve `0,000`: o
/// trecho falha com «nível acima da primeira berma» e o aviso explica que a primeira quebra está
/// logo acima do fundo. Com a rocha 2 mm acima (0,002 m, 2 mm mostrados como `0,002`) não há aviso.
#[test]
fn altura_quase_nula_por_quebra_logo_acima_do_fundo_tem_aviso() {
    let projeto = "landxml = terreno.xml\nsuperficie.terreno = TOPOGRAFIA\n\
                   superficie.rocha = Rocha\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
                   secao.talude_rocha = 0,5\nsecao.talude_aterro = 2\nhidraulica.vazao = 5\n\
                   canal.n = 0,03\n";
    let pivs = "<PVI>0 4</PVI><PVI>100 3</PVI>";
    let xml = xml_reto(|_, _| 10.0, Some(&|_, y| 4.0004 - 0.01 * y), pivs);
    let saida = hidraulica_sobre("quebra-logo-acima", &xml, projeto);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    assert_eq!(linhas.len(), 2, "{}", saida.stdout);
    let t = celulas(linhas[1]);
    assert_eq!((t[6], t[7]), ("0,500", "0,500"), "talude da rocha");
    assert_eq!(t[8], "0,000", "altura de 0,4 mm escrita com 3 casas");
    assert!(t[16].contains("primeira berma"), "{}", t[16]);
    let aviso = saida
        .stderr
        .lines()
        .find(|a| a.contains("de só 0,0004 m"))
        .unwrap_or_else(|| panic!("sem o aviso de altura quase nula: {}", saida.stderr));
    assert!(
        aviso.starts_with("aviso: trecho E 0+0,000 a E 5+0,000: ")
            && aviso.contains("logo acima do fundo")
            && aviso.contains("não tem altura útil"),
        "{aviso}"
    );
    assert!(
        !saida.stderr.contains("margem sem contenção"),
        "{}",
        saida.stderr
    );
    // Rocha 2 mm acima do fundo: 0,002 m não é "quase nulo" (o CSV escreve 0,002): sem o aviso.
    let xml = xml_reto(|_, _| 10.0, Some(&|_, y| 4.002 - 0.01 * y), pivs);
    let saida = hidraulica_sobre("quebra-2-mm-acima", &xml, projeto);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let t = celulas(saida.stdout.lines().nth(1).unwrap());
    assert_eq!(t[8], "0,002");
    assert!(!saida.stderr.contains("altura útil"), "{}", saida.stderr);
}

// ---------------------------------------------------------------------------------------
// Recorte por `estacas.inicio` e `estacas.fim`
// ---------------------------------------------------------------------------------------

/// `aterro.txt` com recorte de 30 a 90 m. Estacas calculadas: 30, 40, 50, 60, 80, 90. As rampas
/// do perfil (PIVs em 0, 50 e 100, descendo 1 m a cada 50 m) são recortadas:
/// - trecho 1 = 30 a 50: comprimento 20, declividade = 1/50 = 0,02 (a rampa é a do par de PIVs
///   inteiro, não 1/20), perda S·L = 0,02·20 = 0,4 m; seções em 30, 40 e 50 com corte
///   D = 6 − 0,08·s = 3,6; 2,8; 2,0 (talude 1): altura adotada 2,0 (a menor);
/// - trecho 2 = 50 a 90: comprimento 40, em aterro a partir de s = 75: falha sozinho.
///
/// Rótulos (estaca de 20 m): 30 m = `E 1+10,000`, 50 m = `E 2+10,000`, 90 m = `E 4+10,000`.
#[test]
fn recorte_por_estacas_recorta_o_comprimento_e_a_perda_sem_mudar_a_declividade() {
    let texto = std::fs::read_to_string(caminho_dados("aterro.txt"))
        .unwrap()
        .replace(
            "landxml = aterro.xml",
            &format!("landxml = {}", caminho_dados("aterro.xml")),
        );
    let p = projeto_temporario(
        "recorte-hidraulica",
        &format!("{texto}estacas.inicio = 30\nestacas.fim = 90\n"),
    );
    let saida = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    assert_eq!(linhas.len(), 3, "{}", saida.stdout);
    let t1 = celulas(linhas[1]);
    assert_eq!(
        (t1[0], t1[1], t1[2], t1[3]),
        ("E 1+10,000", "E 2+10,000", "20,000", "0,020000")
    );
    assert_eq!(t1[8], "2,000");
    assert_eq!(t1[15], "0,400", "perda = 0,02 · 20");
    assert_eq!(t1[16], "", "{}", t1[16]);
    let yn = profundidade_normal(4.0, 1.0, 1.0, 5.0, 0.025, 0.02);
    assert!(
        (numero(t1[9]) - yn).abs() <= 5.1e-4,
        "{} contra {yn}",
        t1[9]
    );
    let t2 = celulas(linhas[2]);
    assert_eq!(
        (t2[0], t2[1], t2[2], t2[3]),
        ("E 2+10,000", "E 4+10,000", "40,000", "0,020000")
    );
    assert!(t2[16].contains("margem sem contenção"), "{}", t2[16]);
}

/// `aterro.txt` com a estaca de 25 m (`estacas.comprimento`), cálculo a cada 10 m
/// (`estacas.intervalo`) e início em `E 1+5,000`, numa pasta temporária.
fn aterro_com_estaca_de_25(nome: &str, extra: &str) -> ProjetoTemporario {
    let texto = std::fs::read_to_string(caminho_dados("aterro.txt"))
        .unwrap()
        .replace(
            "landxml = aterro.xml",
            &format!("landxml = {}", caminho_dados("aterro.xml")),
        );
    projeto_temporario(
        nome,
        &format!("{texto}estacas.comprimento = 25\nestacas.intervalo = 10\n{extra}"),
    )
}

/// Os rótulos de estaca de TODA a saída usam `estacas.comprimento` (25 m), nunca o intervalo
/// de cálculo (10 m): CSV do canal, nome do trecho nos avisos e avisos por seção.
///
/// Início `E 1+5,000` = 1·25 + 5 = 30 m. Estacas calculadas: 30, 40, 50, 60, 70, 80, 90, 100.
/// Rótulos à mão: 30 m = `E 1+5,000`; 50 m = 2·25 = `E 2+0,000`; 80 m = 3·25 + 5 =
/// `E 3+5,000`; 100 m = 4·25 = `E 4+0,000`. Com o intervalo (10 m) no lugar do comprimento sairia
/// `E 3+0,000`, `E 5+0,000`, `E 8+0,000` e `E 10+0,000`.
/// Trechos (rampas do `aterro.txt`, PIV em 50): 30 a 50 (20 m, corte de 3,6 m a 2,0 m, bom) e
/// 50 a 100 (50 m): o fundo passa a ficar acima do terreno a partir de 75 m, e a primeira
/// seção em aterro é a de 80 m (`E 3+5,000`): margem sem contenção.
#[test]
fn rotulos_de_estaca_usam_o_comprimento_da_estaca_e_nao_o_intervalo() {
    let p = aterro_com_estaca_de_25("rotulos-comprimento", "estacas.inicio = E 1+5,000\n");
    let saida = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    assert_eq!(linhas.len(), 3, "{}", saida.stdout);
    let t1 = celulas(linhas[1]);
    let t2 = celulas(linhas[2]);
    assert_eq!(
        (t1[0], t1[1], t1[2]),
        ("E 1+5,000", "E 2+0,000", "20,000"),
        "{}",
        linhas[1]
    );
    assert_eq!(
        (t2[0], t2[1], t2[2]),
        ("E 2+0,000", "E 4+0,000", "50,000"),
        "{}",
        linhas[2]
    );
    let avisos: Vec<&str> = saida.stderr.lines().collect();
    // Aviso por seção (primeira seção em aterro, 80 m).
    assert!(
        avisos
            .iter()
            .any(|a| a.starts_with("aviso: estaca E 3+5,000: ")
                && a.contains("margem sem contenção")),
        "{}",
        saida.stderr
    );
    // Nome do trecho nos avisos do trecho.
    assert!(
        avisos
            .iter()
            .any(|a| a.contains("trecho E 2+0,000 a E 4+0,000")
                && a.contains("margem sem contenção na estaca E 3+5,000")),
        "{}",
        saida.stderr
    );
    assert!(
        avisos
            .iter()
            .any(|a| a.contains("trecho E 1+5,000 a E 2+0,000") && a.contains("altura")),
        "{}",
        saida.stderr
    );
    // Nenhum rótulo do intervalo (10 m) escapou.
    for ruim in ["E 3+0,000", "E 5+0,000", "E 8+0,000", "E 10+0,000"] {
        assert!(!saida.stderr.contains(ruim), "{ruim}: {}", saida.stderr);
        assert!(!saida.stdout.contains(ruim), "{ruim}: {}", saida.stdout);
    }
}

/// O erro "fora do trecho" também usa a estaca de 25 m. `estacas.inicio = E 9+0,000` = 9·25 =
/// 225 m passa do fim do eixo (100 m = `E 4+0,000`): o erro cita `(E 9+0,000)` e o trecho comum
/// `(E 0+0,000 a E 4+0,000)` (com o intervalo de 10 m seria `E 22+5,000` e `E 10+0,000`), e o
/// mesmo vale para `hidraulica`.
#[test]
fn erro_fora_do_trecho_usa_o_comprimento_da_estaca() {
    for comando in ["volumes", "hidraulica"] {
        let p =
            aterro_com_estaca_de_25("fora-do-trecho-comprimento", "estacas.inicio = E 9+0,000\n");
        let saida = executar(&[comando.to_owned(), p.caminho.clone()]);
        assert_eq!(saida.codigo, 1, "{comando}: {}", saida.stderr);
        assert!(
            saida
                .stderr
                .contains("`estacas.inicio` (E 9+0,000) fica fora do trecho comum")
                && saida.stderr.contains("(E 0+0,000 a E 4+0,000)"),
            "{comando}: {}",
            saida.stderr
        );
    }
}

// ---------------------------------------------------------------------------------------
// `volumes` sobre o projeto em aterro
// ---------------------------------------------------------------------------------------

/// `volumes` sobre `aterro.txt` (terreno z = 10 − 0,1·y, fundo 4 − 0,02·s, b = 4, talude de solo
/// 1 e de aterro 2, sem rocha nem revestimento). Estacas 0, 20, 40, 50, 60, 80, 100.
///
/// Corte com D = 6 − 0,08·s (terreno − fundo) e A = 4D + D²:
///   s    0      20     40     50   60    80  100
///   D    6      4,4    2,8    2    1,2   <0  <0
///   A    60     36,96  19,04  12   6,24  0   0
/// Semissoma: 0,5·(60 + 36,96)·20 = 969,6; 0,5·(36,96 + 19,04)·20 = 560;
/// 0,5·(19,04 + 12)·10 = 155,2; 0,5·(12 + 6,24)·10 = 91,2; 0,5·(6,24 + 0)·20 = 62,4;
/// total 969,6 + 560 + 155,2 + 91,2 + 62,4 = 1838,4 m³.
///
/// Aterro com H = 0,08·s − 6 (fundo acima do terreno) e A = 4H + 2H² (talude de aterro 2):
/// em 80, H = 0,4: A = 1,6 + 0,32 = 1,92 m²; em 100, H = 2: A = 8 + 8 = 16 m² (nas outras, 0).
/// Semissoma: 0,5·(0 + 1,92)·20 = 19,2 (60 a 80); 0,5·(1,92 + 16)·20 = 179,2 (80 a 100);
/// total 198,4 m³. Com o talude de solo (1) no lugar do de aterro (2) sairia outro número.
#[test]
fn volumes_do_aterro_conferem_com_a_conta_a_mao() {
    let saida = executar(&["volumes".to_owned(), caminho_dados("aterro.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    assert_eq!(linhas.len(), 1 + 7 + 1, "{}", saida.stdout);
    // Áreas por estaca: corte total (2), corte solo (3), aterro (5).
    let areas_corte = [60.0, 36.96, 19.04, 12.0, 6.24, 0.0, 0.0];
    let areas_aterro = [0.0, 0.0, 0.0, 0.0, 0.0, 1.92, 16.0];
    for (i, linha) in linhas[1..8].iter().enumerate() {
        let c = celulas(linha);
        assert!(
            (numero(c[2]) - areas_corte[i]).abs() <= 5e-4,
            "corte em {}: {}",
            c[1],
            c[2]
        );
        assert!(
            (numero(c[5]) - areas_aterro[i]).abs() <= 5e-4,
            "aterro em {}: {}",
            c[1],
            c[5]
        );
    }
    let total = celulas(linhas[8]);
    assert_eq!(total[0], "TOTAL");
    assert_eq!(total[7], "1838,400", "corte total");
    assert_eq!(total[8], "1838,400", "corte em solo");
    assert_eq!(total[9], "0,000", "corte em rocha");
    assert_eq!(total[10], "198,400", "aterro");
    assert_eq!(total[11], "0,000", "revestimento");
    // Os acumulados da última estaca são os totais.
    let ultima = celulas(linhas[7]);
    assert_eq!((ultima[12], ultima[15]), ("1838,400", "198,400"));
}

// ---------------------------------------------------------------------------------------
// Adução: vazão própria e canal com taludes diferentes
// ---------------------------------------------------------------------------------------

/// O circuito usa `aducao.vazao`, nunca `hidraulica.vazao`. Prisma com `hidraulica.vazao` = 5
/// (a tabela do canal) e `aducao.vazao` = 8 numa só grade: K = 0,3, A = 6 m². A perda é
/// K·V²/(2g) com V = 8/6 = 1,3333 m/s: 0,3·1,7778/19,6133 = 0,027192 m. Com a vazão do canal
/// (V = 5/6) daria 0,010622 m.
#[test]
fn aducao_usa_a_propria_vazao_e_nao_a_do_canal() {
    let p = projeto_do_prisma(
        "aducao-vazao-propria",
        "aducao.vazao = 8\naducao.queda_bruta = 30\naducao.1 = localizada; rotulo=Grade; k=0,3; area=6",
    );
    let saida = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let partes: Vec<&str> = saida.stdout.split("\n\n").collect();
    assert_eq!(partes.len(), 2, "{}", saida.stdout);
    // A tabela do canal usa 5 m³/s: y_n do prisma (m = 0,5, S = 0,01, n = 0,03).
    let canal = celulas(partes[0].lines().nth(1).unwrap());
    let yn = profundidade_normal(4.0, 0.5, 0.5, 5.0, 0.03, 0.01);
    assert!(
        (numero(canal[9]) - yn).abs() <= 5.1e-4,
        "{} contra {yn}",
        canal[9]
    );
    let grade = celulas(partes[1].lines().nth(1).unwrap());
    assert_eq!(grade[0], "Grade");
    assert_eq!(
        grade[2], "0,027",
        "0,027192 com a vazão da adução (0,011 com a do canal)"
    );
    let hf = 0.3 * (8.0_f64 / 6.0).powi(2) / (2.0 * 9.80665);
    assert!((hf - 0.027192).abs() < 5e-6, "{hf}");
    assert!((numero(grade[2]) - hf).abs() <= 5.1e-4);
}

/// Sem `aducao.vazao` (mesmo com `hidraulica.vazao`), o comando falha com código 1 dizendo a
/// chave, antes de calcular qualquer coisa.
#[test]
fn aducao_sem_vazao_propria_e_erro_com_a_chave() {
    let p = projeto_do_prisma(
        "aducao-sem-vazao",
        "aducao.queda_bruta = 30\naducao.1 = localizada; rotulo=Grade; k=0,3; area=6",
    );
    let saida = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert_eq!(saida.codigo, 1);
    assert!(
        saida.stderr.starts_with("erro: ") && saida.stderr.contains("`aducao.vazao`"),
        "{}",
        saida.stderr
    );
    assert!(saida.stdout.is_empty());
    // O mesmo vale para `volumes`, que lê o mesmo projeto.
    let saida = executar(&["volumes".to_owned(), p.caminho.clone()]);
    assert_eq!(saida.codigo, 1);
    assert!(saida.stderr.contains("`aducao.vazao`"), "{}", saida.stderr);
}

/// Canal da adução com taludes esquerdo e direito diferentes. Q = 8 m³/s (`aducao.vazao`),
/// b = 4 m, n = 0,025, S = 0,001, L = 150 m e altura máxima de 1,4 m. A perda de um canal é
/// S·L = 0,15 m, mas só se a vazão cabe na seção (y_n ≤ altura máxima):
/// - canal A, taludes (0; 4): y_n = 1,1947 m (à mão: A = 4y + 2y² = 7,6334 m²;
///   P = 4 + y + y·√17 = 10,1206 m; R = 0,75425 m; R^(2/3) = 0,82860;
///   Q = (1/0,025)·7,6334·0,82860·√0,001 = 8,0 m³/s): cabe em 1,4 m. Se o talude esquerdo
///   valesse nos dois lados (0; 0), y_n = 1,6800 m: não caberia;
/// - canal B, taludes (4; 0): o espelho de A, y_n = 1,1947 m: cabe. Com o esquerdo nos dois
///   lados (4; 4) caberia (1,0241 m), com o direito nos dois (0; 0), não.
///
/// Com a altura máxima de 1,1 m (abaixo de 1,1947) o circuito deixa de caber (erro 1).
#[test]
fn canal_da_aducao_com_taludes_diferentes_pesa_cada_lado() {
    let yn_a = profundidade_normal(4.0, 0.0, 4.0, 8.0, 0.025, 0.001);
    let yn_b = profundidade_normal(4.0, 4.0, 0.0, 8.0, 0.025, 0.001);
    let yn_retangulo = profundidade_normal(4.0, 0.0, 0.0, 8.0, 0.025, 0.001);
    assert!((yn_a - 1.1947).abs() < 5e-4, "{yn_a}");
    assert!((yn_a - yn_b).abs() < 1e-9, "o espelho tem a mesma y_n");
    assert!(
        yn_a < 1.4 && 1.4 < yn_retangulo,
        "{yn_a} < 1,4 < {yn_retangulo}"
    );
    let elementos = |altura: &str| {
        format!(
            "aducao.vazao = 8\naducao.queda_bruta = 30\n\
             aducao.1 = canal; rotulo=Canal A; comprimento=150; largura_fundo=4; \
             talude_esquerdo=0; talude_direito=4; altura_maxima={altura}; n=0,025; \
             declividade=0,001\n\
             aducao.2 = canal; rotulo=Canal B; comprimento=150; largura_fundo=4; \
             talude_esquerdo=4; talude_direito=0; altura_maxima={altura}; n=0,025; \
             declividade=0,001"
        )
    };
    let p = projeto_do_prisma("aducao-canal-taludes", &elementos("1,4"));
    let saida = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let circuito: Vec<&str> = saida.stdout.split("\n\n").nth(1).unwrap().lines().collect();
    assert_eq!(circuito.len(), 1 + 2 + 2, "{circuito:?}");
    for (linha, rotulo) in circuito[1..3].iter().zip(["Canal A", "Canal B"]) {
        let c = celulas(linha);
        assert_eq!((c[0], c[1], c[2], c[3]), (rotulo, "canal", "0,150", ""));
    }
    assert_eq!(celulas(circuito[3])[2], "0,300", "TOTAL = 2 · S · L");
    // Abaixo da profundidade normal verdadeira, não cabe mais.
    let p = projeto_do_prisma("aducao-canal-baixo", &elementos("1,1"));
    let saida = executar(&["hidraulica".to_owned(), p.caminho.clone()]);
    assert_eq!(saida.codigo, 1);
    assert!(saida.stderr.contains("adução"), "{}", saida.stderr);
}

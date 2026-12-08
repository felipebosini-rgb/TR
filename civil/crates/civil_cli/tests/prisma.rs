//! Prisma de ponta a ponta: terreno plano (cota 10), rocha plana (cota 7), eixo reto de
//! 100 m para o norte, perfil em rampa constante (fundo de 4 m em 0 a 3 m em 100), seção sem
//! bermas nem revestimento. `volumes` pela biblioteca e pelo binário, contra a conta à mão.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod comum;

use civil_base::tol;
use civil_cli::executar;
use comum::*;

/// LandXML do prisma: terreno `TOPOGRAFIA` plano em 10, `Rocha` plana em 7, eixo reto de
/// (0, 0) a (0, 100) e perfil `Greide` com PVIs 0/4 e 100/3.
fn xml_prisma() -> String {
    let xs = [-50.0, 50.0];
    let ys = [-30.0, 130.0];
    let terreno = xml_superficie("TOPOGRAFIA", &xs, &ys, |_, _| 10.0);
    let rocha = xml_superficie("Rocha", &xs, &ys, |_, _| 7.0);
    let eixo = format!(
        "<Alignment name=\"Eixo\" length=\"100\" staStart=\"0\"><CoordGeom>\n\
         <Line length=\"100\"><Start>{}</Start><End>{}</End></Line>\n\
         </CoordGeom><Profile name=\"Perfis\">\n\
         <ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>\n\
         </Profile></Alignment>\n",
        ponto_xml(0.0, 0.0),
        ponto_xml(0.0, 100.0)
    );
    xml_arquivo(&[terreno, rocha], &[eixo])
}

#[test]
fn arquivo_de_dados_confere() {
    conferir_ou_gravar("prisma.xml", &xml_prisma());
}

/// Conta à mão (b = 4, rocha 0,5 H:1 V, solo 1 H:1 V, terreno 10, topo de rocha 7, fundo
/// z_f = 4 − 0,01·s, altura em rocha h = 7 − z_f = 3 + 0,01·s):
/// - rocha: trapézio de largura 4 no fundo e 4 + h no topo da rocha, altura h:
///   A_rocha = 4h + h²/2;
/// - solo: de 7 a 10, largura 4 + h em 7 e 4 + h + 6 em 10, altura 3: A_solo = 21 + 3h;
/// - corte total = 21 + 7h + h²/2.
///
/// Estacas 0, 20, ..., 100 (h = 3; 3,2; 3,4; 3,6; 3,8; 4):
///   rocha 16,5; 17,92; 19,38; 20,88; 22,42; 24
///   solo  30; 30,6; 31,2; 31,8; 32,4; 33
///   total 46,5; 48,52; 50,58; 52,68; 54,82; 57
/// Semissoma (20 m entre estacas):
///   rocha = 20·[(16,5 + 24)/2 + 17,92 + 19,38 + 20,88 + 22,42] = 20·100,85 = 2017
///   solo  = 20·[(30 + 33)/2 + 30,6 + 31,2 + 31,8 + 32,4] = 20·157,5 = 3150
///   total = 2017 + 3150 = 5167; aterro e revestimento nulos.
/// Acumulado até 20 m: rocha 0,5·(16,5 + 17,92)·20 = 344,2; solo 0,5·(30 + 30,6)·20 = 606.
#[test]
fn volumes_pela_biblioteca_batem_com_a_conta_a_mao() {
    let saida = executar(&["volumes".to_owned(), caminho_dados("prisma.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    // cabeçalho + 6 estacas + TOTAL
    assert_eq!(linhas.len(), 8, "{}", saida.stdout);
    let total = celulas(linhas[7]);
    assert_eq!(total[0], "TOTAL");
    // colunas: estaca, estaca_m, 5 áreas, 5 parciais, 5 acumulados, material
    let col = |c: &[&str], i: usize| numero(c[i]);
    // parciais do TOTAL = totais (índices 7..12) e acumulados (12..17)
    for (i, esperado) in [5167.0, 3150.0, 2017.0, 0.0, 0.0].into_iter().enumerate() {
        assert!(
            (col(&total, 7 + i) - esperado).abs() <= 5e-4,
            "parcial total {i}: {}",
            total[7 + i]
        );
        assert!((col(&total, 12 + i) - esperado).abs() <= 5e-4);
    }
    // Linha da estaca 20 m: áreas (índices 2..7) e acumulado (12..17).
    let e20 = celulas(linhas[2]);
    assert_eq!(e20[0], "E 1+0,000");
    assert_eq!(e20[1], "20,000");
    for (i, esperado) in [48.52, 30.6, 17.92, 0.0, 0.0].into_iter().enumerate() {
        assert!(
            (col(&e20, 2 + i) - esperado).abs() <= 5e-4,
            "área {i}: {}",
            e20[2 + i]
        );
    }
    for (i, esperado) in [950.2, 606.0, 344.2, 0.0, 0.0].into_iter().enumerate() {
        assert!(
            (col(&e20, 12 + i) - esperado).abs() <= 5e-4,
            "acumulado {i}: {}",
            e20[12 + i]
        );
    }
}

#[test]
fn totais_do_csv_sao_exatamente_os_da_conta_a_mao() {
    // A conta à mão acima dá números redondos: o CSV (3 casas) tem de trazê-los exatos.
    let saida = executar(&["volumes".to_owned(), caminho_dados("prisma.txt")]);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    let total = celulas(linhas[7]);
    assert_eq!(total[7], "5167,000");
    assert_eq!(total[8], "3150,000");
    assert_eq!(total[9], "2017,000");
    assert!(tol::nulo_volume(numero(total[10])));
    assert!(tol::nulo_volume(numero(total[11])));
}

#[test]
fn binario_da_o_mesmo_csv_que_a_biblioteca() {
    let lib = executar(&["volumes".to_owned(), caminho_dados("prisma.txt")]);
    let bin = rodar_binario(&["volumes", &caminho_dados("prisma.txt")]);
    assert_eq!(bin.status.code(), Some(0), "{}", texto(&bin.stderr));
    assert_eq!(texto(&bin.stdout), lib.stdout);
    // Sem rocha reclamada: há rocha. Avisos só de revestimento nulo (do volume).
    let avisos = texto(&bin.stderr);
    assert!(avisos.lines().all(|l| l.starts_with("aviso: ")), "{avisos}");
    assert!(avisos.contains("sem revestimento"), "{avisos}");
}

#[test]
fn formato_do_csv_virgula_casas_fixas_e_sem_nan() {
    let saida = executar(&["volumes".to_owned(), caminho_dados("prisma.txt")]);
    let texto = &saida.stdout;
    assert!(!texto.contains("NaN") && !texto.to_lowercase().contains("inf"));
    assert!(!texto.contains('.'), "ponto decimal no CSV:\n{texto}");
    for linha in texto.lines().skip(1) {
        for c in celulas(linha).iter().skip(1) {
            if c.is_empty() {
                continue;
            }
            let (inteira, decimal) = c.split_once(',').unwrap_or_else(|| panic!("célula {c:?}"));
            assert_eq!(decimal.len(), 3, "casas de {c:?}");
            assert!(
                inteira
                    .trim_start_matches('-')
                    .chars()
                    .all(|d| d.is_ascii_digit())
            );
        }
    }
    // Todas as linhas têm o mesmo número de colunas que o cabeçalho.
    let n = celulas(texto.lines().next().unwrap()).len();
    assert!(texto.lines().all(|l| celulas(l).len() == n));
}

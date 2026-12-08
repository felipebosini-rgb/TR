//! O binário `trsul-civil`: códigos de saída 0, 1 e 2, ajuda, separação de saída padrão e de
//! erro, e o recorte do intervalo de estacas.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod comum;

use civil_cli::{AJUDA, executar};
use comum::*;

fn projeto_prisma_com(nome: &str, extra: &str) -> ProjetoTemporario {
    let base = std::fs::read_to_string(caminho_dados("prisma.txt"))
        .unwrap()
        .replace(
            "landxml = prisma.xml",
            &format!("landxml = {}", caminho_dados("prisma.xml")),
        );
    projeto_temporario(nome, &format!("{base}{extra}\n"))
}

#[test]
fn codigo_0_resultado_na_saida_padrao_e_avisos_na_de_erro() {
    let s = rodar_binario(&["volumes", &caminho_dados("prisma.txt")]);
    assert_eq!(s.status.code(), Some(0));
    let (out, err) = (texto(&s.stdout), texto(&s.stderr));
    assert!(out.starts_with("estaca;estaca_m;"), "{out}");
    assert!(out.lines().last().unwrap().starts_with("TOTAL;"));
    // Nada de CSV na saída de erro e nada de aviso na padrão.
    assert!(err.lines().all(|l| l.starts_with("aviso: ")), "{err}");
    assert!(!out.contains("aviso"));
    let s = rodar_binario(&["sumario", &caminho_dados("prisma.xml")]);
    assert_eq!(s.status.code(), Some(0));
    assert!(texto(&s.stdout).starts_with("superficie;pontos;faces;faces_invisiveis\n"));
    assert!(s.stderr.is_empty());
}

#[test]
fn codigo_1_erro_nos_dados_com_mensagem_em_portugues() {
    // Chave desconhecida: a mensagem traz o arquivo e a linha.
    let p = projeto_prisma_com("erro-chave", "secao.talude_xis = 1");
    let s = rodar_binario(&["volumes", &p.caminho]);
    assert_eq!(s.status.code(), Some(1));
    let err = texto(&s.stderr);
    assert!(err.starts_with("erro: "), "{err}");
    assert!(
        err.contains("linha 10") && err.contains("secao.talude_xis"),
        "{err}"
    );
    assert!(
        err.contains(&p.caminho),
        "o arquivo deve estar na mensagem: {err}"
    );
    assert!(s.stdout.is_empty());
    // Arquivo que não existe.
    let s = rodar_binario(&["volumes", "/nao/existe/projeto.txt"]);
    assert_eq!(s.status.code(), Some(1));
    assert!(texto(&s.stderr).contains("não foi possível ler"));
    let s = rodar_binario(&["sumario", "/nao/existe/arquivo.xml"]);
    assert_eq!(s.status.code(), Some(1));
    // LandXML que não é XML: erro de leitura com linha e coluna.
    let ruim = projeto_temporario("nao-e-xml", "<LandXML><abre>");
    let s = rodar_binario(&["sumario", &ruim.caminho]);
    assert_eq!(s.status.code(), Some(1));
    assert!(texto(&s.stderr).contains("linha"), "{}", texto(&s.stderr));
    // Erro do corredor com a estaca e o lado: talude de corte que não fecha na faixa de busca.
    let p = projeto_prisma_com("faixa-curta", "secao.faixa_busca = 3");
    let s = rodar_binario(&["volumes", &p.caminho]);
    assert_eq!(s.status.code(), Some(1));
    let err = texto(&s.stderr);
    assert!(
        err.contains("talude") && err.contains("estaca E 0+0,000"),
        "{err}"
    );
    assert!(err.contains("lado "), "{err}");
}

#[test]
fn codigo_2_uso_errado() {
    for args in [
        vec![],
        vec!["volumes"],
        vec!["volumes", "a", "b"],
        vec!["hidraulica"],
        vec!["sumario"],
        vec!["nada", "x"],
        vec!["nada"],
        vec!["ajuda", "volumes"],
    ] {
        let s = rodar_binario(&args);
        assert_eq!(s.status.code(), Some(2), "{args:?}");
        let err = texto(&s.stderr);
        assert!(err.starts_with("erro: "), "{args:?}: {err}");
        assert!(err.contains("uso: trsul-civil"), "{err}");
        assert!(s.stdout.is_empty());
    }
}

#[test]
fn ajuda_sai_na_saida_padrao_com_codigo_0() {
    for a in ["ajuda", "-h", "--help"] {
        let s = rodar_binario(&[a]);
        assert_eq!(s.status.code(), Some(0), "{a}");
        assert_eq!(texto(&s.stdout), AJUDA);
        assert!(s.stderr.is_empty());
    }
    assert!(AJUDA.contains("sumario") && AJUDA.contains("volumes") && AJUDA.contains("hidraulica"));
}

#[test]
fn executar_e_o_binario_dao_a_mesma_saida() {
    let args = ["hidraulica".to_owned(), caminho_dados("aterro.txt")];
    let lib = executar(&args);
    let bin = rodar_binario(&["hidraulica", &caminho_dados("aterro.txt")]);
    assert_eq!(texto(&bin.stdout), lib.stdout);
    assert_eq!(texto(&bin.stderr), lib.stderr);
    assert_eq!(bin.status.code(), Some(i32::from(lib.codigo)));
}

/// Recorte do intervalo (prisma, estacas de 20 m): início 30 m e fim `E 4+10,000` (90 m).
/// Estacas calculadas: 30, 40, 60, 80, 90 (o início e o fim entram, os múltiplos de 20 m entre
/// eles também). Conta à mão com h = 7 − z_f = 3 + 0,01·s (ver `prisma.rs`):
///   h = 3,3; 3,4; 3,6; 3,8; 3,9
///   rocha 4h + h²/2: 18,645; 19,38; 20,88; 22,42; 23,205
///   solo 21 + 3h:    30,9; 31,2; 31,8; 32,4; 32,7
///
/// Semissoma: rocha = 0,5·(18,645 + 19,38)·10 + 0,5·(19,38 + 20,88)·20 + 0,5·(20,88 + 22,42)·20
/// e 0,5·(22,42 + 23,205)·10: 190,125 + 402,6 + 433 + 228,125 = 1253,85;
/// solo (linear em s) = 60 m × (21 + 3·3,6) = 1908; corte total = 3161,85.
#[test]
fn intervalo_recortado_por_inicio_e_fim() {
    let p = projeto_prisma_com("recorte", "estacas.inicio = 30\nestacas.fim = E 4+10,000");
    let s = executar(&["volumes".to_owned(), p.caminho.clone()]);
    assert_eq!(s.codigo, 0, "{}", s.stderr);
    let linhas: Vec<&str> = s.stdout.lines().collect();
    assert_eq!(linhas.len(), 1 + 5 + 1, "{}", s.stdout);
    let metros: Vec<&str> = linhas[1..6].iter().map(|l| celulas(l)[1]).collect();
    assert_eq!(metros, ["30,000", "40,000", "60,000", "80,000", "90,000"]);
    let total = celulas(linhas[6]);
    assert_eq!(total[7], "3161,850");
    assert_eq!(total[8], "1908,000");
    assert_eq!(total[9], "1253,850");
    // Estaca formatada da ponta inicial: 30 m = E 1+10,000.
    assert_eq!(celulas(linhas[1])[0], "E 1+10,000");
}

#[test]
fn recorte_fora_do_trecho_ou_invertido_e_erro_1() {
    for (nome, extra, trecho) in [
        ("ini-fora", "estacas.inicio = 150", "estacas.inicio"),
        ("fim-fora", "estacas.fim = -5", "estacas.fim"),
        (
            "invertido",
            "estacas.inicio = 60\nestacas.fim = 40",
            "estacas.fim",
        ),
    ] {
        let p = projeto_prisma_com(nome, extra);
        let s = executar(&["volumes".to_owned(), p.caminho.clone()]);
        assert_eq!(s.codigo, 1, "{nome}");
        assert!(s.stderr.contains(trecho), "{nome}: {}", s.stderr);
        assert!(s.stdout.is_empty());
    }
}

#[test]
fn varias_estacas_iguais_nao_derrubam_nada() {
    // Início = fim: sem trecho, erro de dados (não pânico).
    let p = projeto_prisma_com("inicio-igual-fim", "estacas.inicio = 40\nestacas.fim = 40");
    let s = executar(&["volumes".to_owned(), p.caminho.clone()]);
    assert_eq!(s.codigo, 1);
}

#[test]
fn valores_absurdos_viram_erro_ou_resultado_nunca_panico() {
    // Cada linha extra troca ou acrescenta uma chave do projeto do prisma. O programa devolve
    // 0 ou 1 (nunca 101, que é o código de pânico do Rust) e nunca escreve NaN.
    let casos = [
        "secao.largura_fundo = 1e300",
        "secao.largura_fundo = 0",
        "secao.talude_solo = 1e300",
        "secao.talude_aterro = 1e-300",
        "secao.faixa_busca = 1e-300",
        "secao.faixa_busca = 1e300",
        "estacas.intervalo = 1e-300",
        "estacas.intervalo = 1e300",
        "estacas.intervalo = 0,00011",
        "estacas.inicio = 1e300",
        "estacas.fim = 1e-300",
        "hidraulica.vazao = 1e300\ncanal.n = 1e-300",
        "hidraulica.vazao = 1e-300\ncanal.n = 0,02",
        "hidraulica.vazao = 5\ncanal.n = 1e300",
        "revestimento.espessura_fundo = 1e300\nrevestimento.espessura_taludes = 1e300\nrevestimento.altura = 1e300",
        "revestimento.espessura_fundo = 0\nrevestimento.espessura_taludes = 0\nrevestimento.altura = 0",
        "secao.berma_solo_altura = 1e-300\nsecao.berma_solo_largura = 1e-300",
        "secao.berma_solo_altura = 1e300\nsecao.berma_solo_largura = 1e300",
        "secao.largura_transicao = 1e300",
        "hidraulica.vazao = 5\ncanal.n = 0,02\naducao.queda_bruta = 1e300\n\
         aducao.1 = conduto; comprimento=1e300; diametro=1e-300; formula=darcy; rugosidade=0",
        "hidraulica.vazao = 5\ncanal.n = 0,02\naducao.queda_bruta = 0\n\
         aducao.1 = canal; comprimento=1e-300; largura_fundo=0; talude_esquerdo=0; \
         talude_direito=0; altura_maxima=1e300; n=1e300; declividade=1e-300",
    ];
    for (i, extra) in casos.iter().enumerate() {
        // O prisma tem `secao.largura_fundo` e outras chaves: troca as repetidas.
        let mut base = std::fs::read_to_string(caminho_dados("prisma.txt"))
            .unwrap()
            .replace(
                "landxml = prisma.xml",
                &format!("landxml = {}", caminho_dados("prisma.xml")),
            );
        for linha in extra.lines() {
            if let Some((chave, _)) = linha.split_once('=') {
                let chave = chave.trim();
                base = base
                    .lines()
                    .filter(|l| !l.trim_start().starts_with(&format!("{chave} ")))
                    .collect::<Vec<_>>()
                    .join("\n");
                base.push('\n');
            }
        }
        let p = projeto_temporario(&format!("absurdo-{i}"), &format!("{base}\n{extra}\n"));
        for comando in ["volumes", "hidraulica"] {
            let s = executar(&[comando.to_owned(), p.caminho.clone()]);
            assert!(
                s.codigo <= 1,
                "{comando}, caso {i} ({extra}): código {}",
                s.codigo
            );
            assert!(
                !s.stdout.contains("NaN") && !s.stdout.contains("inf"),
                "{comando}, caso {i}"
            );
            if s.codigo == 1 {
                assert!(
                    s.stderr.starts_with("erro: "),
                    "{comando}, caso {i}: {}",
                    s.stderr
                );
            }
        }
    }
}

#[test]
fn estacas_demais_e_erro_com_o_pedido_de_aumentar_o_intervalo() {
    // 100 m a cada 0,0011 m daria mais de 90 000 estacas: ainda cabe no limite; a cada 0,00011
    // m são 900 000. O programa recusa em vez de ficar minutos calculando.
    let p = projeto_prisma_com("estacas-demais", "estacas.intervalo = 0,00011");
    let s = executar(&["volumes".to_owned(), p.caminho.clone()]);
    assert_eq!(s.codigo, 1);
    assert!(
        s.stderr.contains("estacas.intervalo") && s.stderr.contains("limite"),
        "{}",
        s.stderr
    );
    const { assert!(civil_cli::MAX_ESTACAS >= 100_000) };
}

/// O comprimento da estaca (`estacas.comprimento`, padrão 20) só serve para ler e escrever
/// `E n+d`; o intervalo de cálculo (`estacas.intervalo`) só diz de quanto em quanto se calcula.
/// Prisma com intervalo 10 e `estacas.inicio = E 2+0,000`: a estaca 2 é a de 40 m (2 · 20), o
/// cálculo vai de 40 a 100 de 10 em 10 e o CSV rotula 40 m como `E 2+0,000`, 50 m como
/// `E 2+10,000`, 60 m como `E 3+0,000` e 100 m como `E 5+0,000`.
#[test]
fn intervalo_de_calculo_nao_muda_o_comprimento_da_estaca() {
    let p = projeto_prisma_com(
        "comp-padrao",
        "estacas.intervalo = 10\nestacas.inicio = E 2+0,000",
    );
    let s = executar(&["volumes".to_owned(), p.caminho.clone()]);
    assert_eq!(s.codigo, 0, "{}", s.stderr);
    let linhas: Vec<&str> = s.stdout.lines().collect();
    // cabeçalho + estacas 40, 50, ..., 100 + TOTAL
    assert_eq!(linhas.len(), 1 + 7 + 1, "{}", s.stdout);
    let rotulos: Vec<(&str, &str)> = linhas[1..8]
        .iter()
        .map(|l| (celulas(l)[0], celulas(l)[1]))
        .collect();
    assert_eq!(
        rotulos,
        [
            ("E 2+0,000", "40,000"),
            ("E 2+10,000", "50,000"),
            ("E 3+0,000", "60,000"),
            ("E 3+10,000", "70,000"),
            ("E 4+0,000", "80,000"),
            ("E 4+10,000", "90,000"),
            ("E 5+0,000", "100,000"),
        ]
    );
    // `estacas.fim` no mesmo formato: `E 4+0,000` = 80 m.
    let p = projeto_prisma_com(
        "comp-padrao-fim",
        "estacas.intervalo = 10\nestacas.inicio = E 2+0,000\nestacas.fim = E 4+0,000",
    );
    let s = executar(&["volumes".to_owned(), p.caminho.clone()]);
    assert_eq!(s.codigo, 0, "{}", s.stderr);
    let metros: Vec<&str> = s
        .stdout
        .lines()
        .skip(1)
        .take(5)
        .map(|l| celulas(l)[1])
        .collect();
    assert_eq!(metros, ["40,000", "50,000", "60,000", "70,000", "80,000"]);
}

#[test]
fn comprimento_da_estaca_proprio_muda_a_leitura_e_os_rotulos() {
    // Estaca de 25 m: `E 2+0,000` = 50 m, e o CSV (intervalo 10) rotula 50 m como `E 2+0,000`,
    // 60 m como `E 2+10,000` e 100 m como `E 4+0,000`.
    let p = projeto_prisma_com(
        "comp-25",
        "estacas.comprimento = 25\nestacas.intervalo = 10\nestacas.inicio = E 2+0,000",
    );
    let s = executar(&["volumes".to_owned(), p.caminho.clone()]);
    assert_eq!(s.codigo, 0, "{}", s.stderr);
    let linhas: Vec<&str> = s.stdout.lines().collect();
    assert_eq!(linhas.len(), 1 + 6 + 1, "{}", s.stdout);
    assert_eq!(
        (celulas(linhas[1])[0], celulas(linhas[1])[1]),
        ("E 2+0,000", "50,000")
    );
    assert_eq!(
        (celulas(linhas[2])[0], celulas(linhas[2])[1]),
        ("E 2+10,000", "60,000")
    );
    assert_eq!(
        (celulas(linhas[6])[0], celulas(linhas[6])[1]),
        ("E 4+0,000", "100,000")
    );
    // Sem `estacas.inicio`, o rótulo de 20 m com estaca de 25 m é `E 0+20,000`.
    let p = projeto_prisma_com("comp-25-sem-inicio", "estacas.comprimento = 25");
    let s = executar(&["volumes".to_owned(), p.caminho.clone()]);
    assert_eq!(celulas(s.stdout.lines().nth(2).unwrap())[0], "E 0+20,000");
}

#[test]
fn ponto_de_milhar_provavel_em_chave_de_estaca_avisa_na_saida_de_erro() {
    // `estacas.fim = 1.000` vale 1 m (ponto é decimal): calcula só de 0 a 1 m, mas avisa.
    let p = projeto_prisma_com("milhar", "estacas.fim = 1.000");
    let s = rodar_binario(&["volumes", &p.caminho]);
    assert_eq!(s.status.code(), Some(0), "{}", texto(&s.stderr));
    let err = texto(&s.stderr);
    let aviso = err
        .lines()
        .find(|l| l.contains("«1.000»"))
        .unwrap_or_else(|| panic!("sem aviso de milhar: {err}"));
    assert!(
        aviso.starts_with("aviso: linha ") && aviso.contains("`estacas.fim`"),
        "{aviso}"
    );
    assert!(
        aviso.contains("decimal") && aviso.contains("escreva «1000»"),
        "{aviso}"
    );
    // O aviso sai uma vez só (não duplica ao juntar os avisos do projeto e do cálculo).
    assert_eq!(err.matches("«1.000»").count(), 1, "{err}");
    // O cálculo foi mesmo de 0 a 1 m: duas estacas.
    assert_eq!(texto(&s.stdout).lines().count(), 1 + 2 + 1);
    // Número normal não gera aviso de milhar.
    let p = projeto_prisma_com("sem-milhar", "estacas.fim = 100.5");
    let s = rodar_binario(&["volumes", &p.caminho]);
    assert!(!texto(&s.stderr).contains("milhar"), "{}", texto(&s.stderr));
}

/// O aviso de «1.000» também sai quando o comando falha depois da leitura, que é justamente
/// quando ele explica o erro. Cada caso: (comando, linhas extras do projeto, trecho do erro).
/// O projeto do prisma tem 9 linhas: as extras começam na linha 10.
#[test]
fn aviso_de_milhar_sai_tambem_quando_o_comando_falha() {
    let casos = [
        // 1,000 m de faixa de busca: o corredor recusa a seção.
        (
            "volumes",
            "secao.faixa_busca = 1.000",
            "parâmetros da seção inválidos",
        ),
        (
            "volumes",
            "estacas.inicio = 1.000\nestacas.fim = 1.000",
            "`estacas.fim` deve ser maior que `estacas.inicio`",
        ),
        // `hidraulica` sem `hidraulica.vazao`: falta de chave obrigatória depois da leitura.
        (
            "hidraulica",
            "estacas.fim = 1.000",
            "falta a chave `hidraulica.vazao`",
        ),
    ];
    for (i, (comando, extra, erro)) in casos.iter().enumerate() {
        let p = projeto_prisma_com(&format!("milhar-erro-{i}"), extra);
        let s = rodar_binario(&[comando, &p.caminho]);
        let err = texto(&s.stderr);
        assert_eq!(s.status.code(), Some(1), "{comando} {extra}: {err}");
        assert!(texto(&s.stdout).is_empty());
        let linhas: Vec<&str> = err.lines().collect();
        // Os avisos vêm primeiro e a última linha é o erro, uma só vez.
        assert!(
            linhas
                .last()
                .is_some_and(|l| l.starts_with("erro: ") && l.contains(erro)),
            "{comando} {extra}: {err}"
        );
        let avisos = &linhas[..linhas.len() - 1];
        let esperados = extra.matches("1.000").count();
        assert_eq!(avisos.len(), esperados, "{comando} {extra}: {err}");
        for a in avisos {
            assert!(
                a.starts_with("aviso: linha 1")
                    && a.contains("«1.000»")
                    && a.contains("escreva «1000»"),
                "{a}"
            );
        }
    }
    // Erro no circuito de adução (depois da tabela do canal): o aviso de leitura sai uma vez só.
    let extra = "hidraulica.vazao = 5\ncanal.n = 0,02\naducao.vazao = 1\naducao.queda_bruta = 1.000\n\
                 aducao.1 = conduto; comprimento=10; diametro=0,01; formula=darcy; rugosidade=0,5";
    let p = projeto_prisma_com("milhar-erro-circuito", extra);
    let s = rodar_binario(&["hidraulica", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(texto(&s.stdout).starts_with("estaca_inicial;"));
    assert_eq!(err.matches("«1.000»").count(), 1, "{err}");
    assert!(
        err.lines()
            .last()
            .is_some_and(|l| l.starts_with("erro: aducao.1")),
        "{err}"
    );
}

/// `estacas.comprimento` só vale se a notação `E n+d` o aceita (de 1 mm a 1e12 m, os limites de
/// `Estaca::formatar`): senão, erro com a linha e a chave, mesmo sem usar estaca no projeto.
#[test]
fn comprimento_da_estaca_recusado_pela_notacao_e_erro_com_a_linha() {
    for (i, ruim) in [
        "1e-5",
        "0,0004",
        "0.00099",
        "1e300",
        "1e-300",
        "1000000000001",
    ]
    .iter()
    .enumerate()
    {
        let p = projeto_prisma_com(
            &format!("comp-ruim-{i}"),
            &format!("estacas.comprimento = {ruim}"),
        );
        for comando in ["volumes", "hidraulica"] {
            let s = rodar_binario(&[comando, &p.caminho]);
            let err = texto(&s.stderr);
            assert_eq!(s.status.code(), Some(1), "{comando} {ruim}: {err}");
            assert!(texto(&s.stdout).is_empty(), "{comando} {ruim}");
            assert!(
                err.starts_with("erro: ")
                    && err.contains(&format!("linha 10: `estacas.comprimento`: «{ruim}»")),
                "{comando} {ruim}: {err}"
            );
        }
    }
    // Com `estacas.inicio` no formato de estaca o erro continua apontando o comprimento.
    let p = projeto_prisma_com(
        "comp-ruim-inicio",
        "estacas.comprimento = 1e-5\nestacas.inicio = E 1+0",
    );
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert!(err.contains("linha 10: `estacas.comprimento`"), "{err}");
    assert!(!err.contains("não é metro nem estaca"), "{err}");
}

/// Os limites da notação são aceitos: 1 mm (`0,001`) e 1e12 m. Nenhuma estaca cai na forma de
/// reserva em metros (`... m`).
#[test]
fn comprimento_da_estaca_nos_limites_da_notacao_e_aceito() {
    // 20 m com estaca de 1 mm: 20000 estacas e resto 0 = `E 20000+0,000`; com estaca de 1e12 m:
    // `E 0+20,000`.
    for (comprimento, rotulo) in [("0,001", "E 20000+0,000"), ("1e12", "E 0+20,000")] {
        let p = projeto_prisma_com(
            &format!("comp-limite-{comprimento}"),
            &format!("estacas.comprimento = {comprimento}"),
        );
        let s = rodar_binario(&["volumes", &p.caminho]);
        let saida = texto(&s.stdout);
        assert_eq!(
            s.status.code(),
            Some(0),
            "{comprimento}: {}",
            texto(&s.stderr)
        );
        let segunda = celulas(saida.lines().nth(2).unwrap())[0].to_owned();
        assert_eq!(segunda, rotulo, "{comprimento}");
        assert!(
            saida
                .lines()
                .skip(1)
                .all(|l| !celulas(l)[0].ends_with(" m")),
            "{comprimento}: {saida}"
        );
    }
}

/// Mensagens com número em metros usam vírgula decimal (nunca `0.000 m`): o erro do corredor com
/// a estaca e o erro "fora do trecho" com a estaca que a notação não escreve (acima de 1e12 m,
/// forma de reserva em metros).
#[test]
fn mensagens_com_metros_usam_virgula_decimal() {
    // Fundo de 150 m num terreno de 100 m de largura: o corredor erra já na primeira estaca.
    let base = std::fs::read_to_string(caminho_dados("prisma.txt"))
        .unwrap()
        .replace(
            "landxml = prisma.xml",
            &format!("landxml = {}", caminho_dados("prisma.xml")),
        )
        .replace("secao.largura_fundo = 4", "secao.largura_fundo = 150");
    let p = projeto_temporario("virgula-corredor", &base);
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("na estaca E 0+0,000 (0,000 m), lado esquerdo"),
        "{err}"
    );
    assert!(!err.contains("0.000"), "{err}");
    // Início em 1e13 m: a notação de estaca só vai até 1e12 m, o texto cai em metros.
    let p = projeto_prisma_com("virgula-reserva", "estacas.inicio = 1e13");
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("`estacas.inicio` (10000000000000,000 m) fica fora do trecho comum"),
        "{err}"
    );
    assert!(!err.contains("0000.000"), "{err}");
}

/// Eixo com duas retas que formam uma quebra de 30 graus em 50 m (a segunda reta sai de (0, 50)
/// na direção de azimute 30°: (50·sen 30°, 50·cos 30°) = (25, 43,30127) adiante). O aviso do eixo
/// traz o ângulo com vírgula decimal e a estaca de 20 m (50 m = `E 2+10,000`).
#[test]
fn aviso_de_quebra_do_eixo_usa_virgula_decimal() {
    let xs = [-100.0, 100.0];
    let ys = [-30.0, 200.0];
    let terreno = xml_superficie("TOPOGRAFIA", &xs, &ys, |_, _| 10.0);
    let eixo = format!(
        "<Alignment name=\"Eixo\" length=\"100\" staStart=\"0\"><CoordGeom>\n\
         <Line><Start>{}</Start><End>{}</End></Line>\n\
         <Line><Start>{}</Start><End>{}</End></Line>\n\
         </CoordGeom><Profile name=\"Perfis\">\n\
         <ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>\n\
         </Profile></Alignment>\n",
        ponto_xml(0.0, 0.0),
        ponto_xml(0.0, 50.0),
        ponto_xml(0.0, 50.0),
        ponto_xml(25.0, 50.0 + 50.0 * 30.0_f64.to_radians().cos()),
    );
    let p = projeto_temporario(
        "quebra-do-eixo",
        "landxml = eixo.xml\nsuperficie.terreno = TOPOGRAFIA\nsecao.largura_fundo = 4\n\
         secao.talude_solo = 1\nsecao.talude_aterro = 2\n",
    );
    p.grava("eixo.xml", &xml_arquivo(&[terreno], &[eixo]));
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(0), "{err}");
    assert!(
        err.lines()
            .any(|l| l == "aviso: eixo com quebra de direção de 30,000 graus na estaca E 2+10,000"),
        "{err}"
    );
}

/// Alinhamento de 100 m em reta sobre o eixo Norte, com os perfis já escritos em `perfis`.
fn alinhamento_reto(nome: &str, perfis: &str) -> String {
    format!(
        "<Alignment name=\"{nome}\" length=\"100\" staStart=\"0\"><CoordGeom>\n\
         <Line><Start>{}</Start><End>{}</End></Line>\n\
         </CoordGeom><Profile name=\"Perfis\">\n{perfis}\n\
         </Profile></Alignment>\n",
        ponto_xml(0.0, 0.0),
        ponto_xml(0.0, 100.0),
    )
}

/// Arquivo com um eixo bom ("Eixo") e um alinhamento "Outro" cujo `ProfAlign` está vazio.
fn arquivo_com_alinhamento_defeituoso() -> String {
    let xs = [-100.0, 100.0];
    let ys = [-30.0, 200.0];
    let terreno = xml_superficie("TOPOGRAFIA", &xs, &ys, |_, _| 10.0);
    let bom = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>",
    );
    let defeituoso = alinhamento_reto("Outro", "<ProfAlign name=\"Vazio\"></ProfAlign>");
    xml_arquivo(&[terreno], &[bom, defeituoso])
}

#[test]
fn defeitos_em_alinhamento_nao_usado_viram_aviso() {
    let p = projeto_temporario(
        "defeito-nao-usado",
        "landxml = eixo.xml\nsuperficie.terreno = TOPOGRAFIA\nsecao.largura_fundo = 4\n\
         secao.talude_solo = 1\nsecao.talude_aterro = 2\neixo = Eixo\n",
    );
    p.grava("eixo.xml", &arquivo_com_alinhamento_defeituoso());
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(0), "{err}");
    assert!(
        err.lines()
            .any(|l| l.starts_with("aviso: perfil «Vazio» do alinhamento «Outro» ignorado: ")),
        "{err}"
    );
}

#[test]
fn perfil_escolhido_com_defeito_e_erro() {
    let p = projeto_temporario(
        "defeito-escolhido",
        "landxml = eixo.xml\nsuperficie.terreno = TOPOGRAFIA\nsecao.largura_fundo = 4\n\
         secao.talude_solo = 1\nsecao.talude_aterro = 2\neixo = Outro\n",
    );
    p.grava("eixo.xml", &arquivo_com_alinhamento_defeituoso());
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("`perfil`: o perfil «Vazio» do alinhamento «Outro» foi ignorado na leitura: "),
        "{err}"
    );
    assert!(err.contains("elementos insuficientes"), "{err}");
}

#[test]
fn alinhamento_escolhido_ignorado_inteiro_da_erro_com_o_nome() {
    // Linha de comprimento zero (início e fim no mesmo ponto): o eixo não se monta.
    let terreno = xml_superficie("TOPOGRAFIA", &[-100.0, 100.0], &[-30.0, 200.0], |_, _| 10.0);
    let eixo = format!(
        "<Alignment name=\"Eixo\" length=\"100\" staStart=\"0\"><CoordGeom>\n\
         <Line><Start>{}</Start><End>{}</End></Line>\n\
         </CoordGeom><Profile name=\"Perfis\">\n\
         <ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>\n\
         </Profile></Alignment>\n",
        ponto_xml(0.0, 0.0),
        ponto_xml(0.0, 0.0),
    );
    let p = projeto_temporario(
        "eixo-ignorado",
        "landxml = eixo.xml\nsuperficie.terreno = TOPOGRAFIA\nsecao.largura_fundo = 4\n\
         secao.talude_solo = 1\nsecao.talude_aterro = 2\neixo = Eixo\n",
    );
    p.grava("eixo.xml", &xml_arquivo(&[terreno], &[eixo]));
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("`eixo`: o alinhamento «Eixo» foi ignorado na leitura: "),
        "{err}"
    );
}

#[test]
fn perfil_que_termina_antes_do_eixo_avisa_com_atencao() {
    let terreno = xml_superficie("TOPOGRAFIA", &[-100.0, 100.0], &[-30.0, 200.0], |_, _| 10.0);
    let perfil = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>60 3</PVI></ProfAlign>",
    );
    let p = projeto_temporario(
        "perfil-termina-antes",
        "landxml = eixo.xml\nsuperficie.terreno = TOPOGRAFIA\nsecao.largura_fundo = 4\n\
         secao.talude_solo = 1\nsecao.talude_aterro = 2\n",
    );
    p.grava("eixo.xml", &xml_arquivo(&[terreno], &[perfil]));
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(0), "{err}");
    assert!(
        err.lines().any(
            |l| l.starts_with("aviso: atenção: perfil «Greide» termina na estaca ")
                && l.contains("não há cálculo")
        ),
        "{err}"
    );
}

/// Projeto de `volumes` com o LandXML `alinhamentos` (superfície `TOPOGRAFIA` plana a 10 m),
/// mais as chaves `extra`.
fn caso_volumes(nome: &str, alinhamentos: &[String], extra: &str) -> ProjetoTemporario {
    let terreno = xml_superficie("TOPOGRAFIA", &[-100.0, 100.0], &[-30.0, 200.0], |_, _| 10.0);
    let p = projeto_temporario(
        nome,
        &format!(
            "landxml = eixo.xml\nsuperficie.terreno = TOPOGRAFIA\nsecao.largura_fundo = 4\n\
             secao.talude_solo = 1\nsecao.talude_aterro = 2\n{extra}"
        ),
    );
    p.grava("eixo.xml", &xml_arquivo(&[terreno], alinhamentos));
    p
}

/// Alinhamento com `Spiral` (elemento que a leitura não converte, `ElementoNaoSuportado`):
/// `ler_tolerante` o pula inteiro.
fn alinhamento_degenerado(nome: &str) -> String {
    format!(
        "<Alignment name=\"{nome}\" staStart=\"0\"><CoordGeom>\n<Spiral/>\n\
         </CoordGeom><Profile name=\"Perfis\">\n\
         <ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>\n\
         </Profile></Alignment>\n"
    )
}

#[test]
fn perfil_que_comeca_depois_do_eixo_avisa_com_atencao() {
    let perfil = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>20 4</PVI><PVI>100 3</PVI></ProfAlign>",
    );
    let p = caso_volumes("perfil-comeca-depois", &[perfil], "");
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(0), "{err}");
    assert!(
        err.lines().any(
            |l| l.starts_with("aviso: atenção: perfil «Greide» começa na estaca ")
                && l.contains("depois do início do eixo (estaca E 0+0,000)")
                && l.contains("de E 0+0,000 a E 1+0,000 não há cálculo")
        ),
        "{err}"
    );
}

#[test]
fn recorte_no_inicio_nao_avisa_comeca_depois() {
    let perfil = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>20 4</PVI><PVI>100 3</PVI></ProfAlign>",
    );
    let p = caso_volumes("recorte-inicio", &[perfil], "estacas.inicio = 30\n");
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(0), "{err}");
    assert!(!err.contains("atenção"), "{err}");
}

#[test]
fn recorte_no_fim_nao_avisa_termina_antes() {
    let perfil = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>60 3</PVI></ProfAlign>",
    );
    let p = caso_volumes("recorte-fim", &[perfil], "estacas.fim = 50\n");
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(0), "{err}");
    assert!(!err.contains("atenção"), "{err}");
}

#[test]
fn diferenca_abaixo_da_casa_do_texto_nao_avisa_estaca() {
    // Início do perfil em 0,0003 m: passa da tolerância, mas a estaca escrita é a mesma (E 0+0,000).
    let perfil = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>0.0003 4</PVI><PVI>100 3</PVI></ProfAlign>",
    );
    let p = caso_volumes("diferenca-minima", &[perfil], "");
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(0), "{err}");
    assert!(!err.contains("atenção"), "{err}");
}

#[test]
fn sobreposicao_so_num_ponto_da_erro() {
    // Perfil de -50 a 0 m e eixo de 0 a 100 m: só se encostam em E 0+0,000.
    let perfil = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>-50 4</PVI><PVI>0 3</PVI></ProfAlign>",
    );
    let p = caso_volumes("sobreposicao-ponto", &[perfil], "");
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("o eixo e o perfil se sobrepõem só num ponto (estaca E 0+0,000)"),
        "{err}"
    );
}

#[test]
fn sem_eixo_com_unico_alinhamento_ignorado_da_erro_com_o_nome() {
    let p = caso_volumes(
        "escolha-unico-ignorado",
        &[alinhamento_degenerado("Degenerado")],
        "",
    );
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("`eixo`: o alinhamento «Degenerado» foi ignorado na leitura: "),
        "{err}"
    );
}

#[test]
fn sem_eixo_com_um_lido_e_um_ignorado_lista_os_dois() {
    let bom = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>",
    );
    let p = caso_volumes(
        "escolha-mais-de-um",
        &[bom, alinhamento_degenerado("Degenerado")],
        "",
    );
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("mais de um alinhamento") && err.contains("«Eixo», «Degenerado»"),
        "{err}"
    );
}

#[test]
fn eixo_inexistente_lista_tambem_o_ignorado() {
    let bom = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>",
    );
    let p = caso_volumes(
        "eixo-inexistente",
        &[bom, alinhamento_degenerado("Degenerado")],
        "eixo = Inexistente\n",
    );
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("«Inexistente» não existe no LandXML; existentes: «Eixo», «Degenerado»"),
        "{err}"
    );
}

#[test]
fn perfil_escolhido_com_nome_ignorado_da_erro_com_o_nome() {
    let outro = alinhamento_reto("Outro", "<ProfAlign name=\"Vazio\"></ProfAlign>");
    let bom = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>",
    );
    let p = caso_volumes(
        "perfil-com-nome",
        &[bom, outro],
        "eixo = Outro\nperfil = Vazio\n",
    );
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("`perfil`: o perfil «Vazio» do alinhamento «Outro» foi ignorado na leitura: "),
        "{err}"
    );
}

#[test]
fn alinhamento_com_perfil_bom_e_ignorado_sem_perfil_lista_os_dois() {
    let perfis = "<ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>\n\
                  <ProfAlign name=\"Vazio\"></ProfAlign>";
    let p = caso_volumes("perfil-mais-de-um", &[alinhamento_reto("Eixo", perfis)], "");
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("mais de um perfil: informe `perfil`; existentes: «Greide», «Vazio»"),
        "{err}"
    );
}

#[test]
fn alinhamento_repetido_com_eixo_escolhido_da_erro() {
    let perfis = "<ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>";
    let p = caso_volumes(
        "alinhamento-repetido",
        &[
            alinhamento_reto("Eixo", perfis),
            alinhamento_reto("Eixo", perfis),
        ],
        "eixo = Eixo\n",
    );
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains("`eixo`: nome de alinhamento repetido no LandXML: «Eixo»"),
        "{err}"
    );
}

#[test]
fn perfil_que_comeca_antes_do_eixo_calcula_e_avisa() {
    let xs = [-100.0, 100.0];
    let ys = [-30.0, 200.0];
    let terreno = xml_superficie("TOPOGRAFIA", &xs, &ys, |_, _| 10.0);
    let perfil = alinhamento_reto(
        "Eixo",
        "<ProfAlign name=\"Greide\"><PVI>-13.5 4</PVI><PVI>50 3.5</PVI><PVI>100 3</PVI></ProfAlign>",
    );
    let p = projeto_temporario(
        "perfil-antes-do-eixo",
        "landxml = eixo.xml\nsuperficie.terreno = TOPOGRAFIA\nsecao.largura_fundo = 4\n\
         secao.talude_solo = 1\nsecao.talude_aterro = 2\n",
    );
    p.grava("eixo.xml", &xml_arquivo(&[terreno], &[perfil]));
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(0), "{err}");
    assert!(err.contains("antes do início do eixo"), "{err}");
    // O eixo vai de 0 a 100 m: o cálculo cobre só esse trecho (E 0+0,000 a E 5+0,000).
    assert!(
        err.contains("calculado só de E 0+0,000 a E 5+0,000"),
        "{err}"
    );
}

#[test]
fn arquivos_temporarios_dos_testes_somem_ao_fim() {
    let (projeto, pasta);
    {
        let p = projeto_temporario("some-ao-fim", "landxml = a.xml\n");
        let xml = p.grava("a.xml", "<LandXML/>");
        projeto = std::path::PathBuf::from(&p.caminho);
        pasta = projeto.parent().unwrap().to_path_buf();
        assert!(projeto.exists() && std::path::Path::new(&xml).exists());
    }
    assert!(!projeto.exists());
    assert!(!pasta.exists(), "a pasta {} ficou", pasta.display());
}

#[test]
fn perfil_repetido_no_alinhamento_da_erro() {
    // Dois perfis «Greide» no mesmo alinhamento: um bom (lido) e um vazio (ignorado).
    // Escolher «Greide» é ambíguo e dá o erro de nome repetido, não o do ignorado.
    let perfis = "<ProfAlign name=\"Greide\"><PVI>0 4</PVI><PVI>100 3</PVI></ProfAlign>\n\
                  <ProfAlign name=\"Greide\"></ProfAlign>";
    let p = caso_volumes(
        "perfil-repetido",
        &[alinhamento_reto("Eixo", perfis)],
        "perfil = Greide\n",
    );
    let s = rodar_binario(&["volumes", &p.caminho]);
    let err = texto(&s.stderr);
    assert_eq!(s.status.code(), Some(1), "{err}");
    assert!(
        err.contains(
            "`perfil`: nome de perfil repetido no alinhamento «Eixo» do LandXML: «Greide»"
        ),
        "{err}"
    );
}

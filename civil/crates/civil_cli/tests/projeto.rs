//! Leitor de `projeto.txt`: cada erro vem com a linha, e cada regra de formato tem um teste.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use civil_cli::projeto::{ElementoDaAducao, ErroProjeto, FormulaDoConduto, Projeto, Sentido};

const BASE: &str = "\
landxml = a.xml
superficie.terreno = TOPOGRAFIA
secao.largura_fundo = 4
secao.talude_solo = 1,5
secao.talude_aterro = 2
";

fn ler(texto: &str) -> Result<Projeto, ErroProjeto> {
    Projeto::ler(texto, Path::new("pasta"))
}

fn com(extra: &str) -> String {
    format!("{BASE}{extra}\n")
}

fn erro(texto: &str) -> ErroProjeto {
    ler(texto).unwrap_err()
}

#[test]
fn projeto_minimo_usa_os_padroes() {
    let p = ler(BASE).unwrap();
    assert_eq!(p.landxml, PathBuf::from("pasta").join("a.xml"));
    assert_eq!(p.superficie_terreno, "TOPOGRAFIA");
    assert!(p.superficie_rocha.is_none() && p.eixo.is_none() && p.perfil.is_none());
    assert_eq!(p.intervalo.to_bits(), 20.0_f64.to_bits());
    assert_eq!(p.faixa_busca.to_bits(), 200.0_f64.to_bits());
    assert!(p.estaca_inicio.is_none() && p.estaca_fim.is_none());
    assert_eq!(p.largura_fundo.to_bits(), 4.0_f64.to_bits());
    assert_eq!(p.esquerdo.talude_solo.to_bits(), 1.5_f64.to_bits());
    assert_eq!(p.direito.talude_aterro.to_bits(), 2.0_f64.to_bits());
    // Sem rocha o talude de rocha vale o de solo (não é usado) e as bermas ficam desligadas.
    assert_eq!(p.esquerdo.talude_rocha.to_bits(), 1.5_f64.to_bits());
    assert_eq!(p.esquerdo.berma_solo_altura.to_bits(), 0.0_f64.to_bits());
    assert_eq!(p.esquerdo.largura_transicao.to_bits(), 0.0_f64.to_bits());
    assert!(p.revestimento.is_none() && p.vazao.is_none() && p.aducao.is_empty());
    assert_eq!(p.sentido, Sentido::Crescente);
}

#[test]
fn chave_desconhecida_traz_a_linha() {
    let e = erro(&com("secao.talude_xis = 1"));
    assert_eq!(e.linha, Some(6));
    assert!(e.mensagem.contains("secao.talude_xis"), "{e}");
    assert!(e.to_string().starts_with("linha 6:"));
    // Erro de digitação em chave conhecida também.
    let e = erro(&com("secao.direito.talude_rochaa = 1"));
    assert_eq!(e.linha, Some(6));
    let e = erro(&com("secao.meio.talude_solo = 1"));
    assert_eq!(e.linha, Some(6));
}

#[test]
fn chave_repetida_traz_a_linha_da_repeticao_e_a_da_primeira() {
    let e = erro(&com("secao.largura_fundo = 5"));
    assert_eq!(e.linha, Some(6));
    assert!(
        e.mensagem.contains("repetida") && e.mensagem.contains("linha 3"),
        "{e}"
    );
    // Repetida também entre valor comum e por lado: são chaves diferentes e valem as duas.
    assert!(ler(&com("secao.esquerdo.talude_solo = 2")).is_ok());
    // aducao.N repetido: a repetição é apontada antes da ordem.
    let e = erro(&com(
        "aducao.queda_bruta = 10\naducao.1 = localizada; k=1; area=2\naducao.1 = localizada; k=1; area=2",
    ));
    assert_eq!(e.linha, Some(8));
    assert!(e.mensagem.contains("repetida"), "{e}");
}

#[test]
fn linha_sem_igual() {
    let e = erro(&com("isto nao e uma linha valida"));
    assert_eq!(e.linha, Some(6));
    assert!(e.mensagem.contains("chave = valor"), "{e}");
    let e = erro(&com("= 3"));
    assert_eq!(e.linha, Some(6));
    let e = erro(&com("secao.faixa_busca ="));
    assert_eq!(e.linha, Some(6));
    assert!(e.mensagem.contains("sem valor"), "{e}");
}

#[test]
fn numero_invalido_traz_a_linha_e_a_chave() {
    for ruim in ["abc", "1,2,3", "1.000,5", "NaN", "inf", "1;2"] {
        let e = erro(&com(&format!("estacas.intervalo = {ruim}")));
        assert_eq!(e.linha, Some(6), "{ruim}");
        assert!(e.mensagem.contains("estacas.intervalo"), "{e}");
    }
    // Domínio: intervalo nulo, largura de fundo negativa, vazão zero.
    assert_eq!(erro(&com("estacas.intervalo = 0")).linha, Some(6));
    let e = erro(&BASE.replace("secao.largura_fundo = 4", "secao.largura_fundo = -1"));
    assert_eq!(e.linha, Some(3));
    assert!(e.mensagem.contains("maior ou igual a zero"), "{e}");
    assert_eq!(erro(&com("hidraulica.vazao = 0")).linha, Some(6));
    assert_eq!(erro(&com("canal.n = -0,01")).linha, Some(6));
}

#[test]
fn virgula_e_ponto_decimal_dao_o_mesmo_valor() {
    let a = ler(&BASE.replace("1,5", "1.5")).unwrap();
    let b = ler(BASE).unwrap();
    assert_eq!(
        a.esquerdo.talude_solo.to_bits(),
        b.esquerdo.talude_solo.to_bits()
    );
    let p = ler(&com("estacas.intervalo = 12,5\nsecao.faixa_busca = 150.25")).unwrap();
    assert_eq!(p.intervalo.to_bits(), 12.5_f64.to_bits());
    assert_eq!(p.faixa_busca.to_bits(), 150.25_f64.to_bits());
}

#[test]
fn ponto_com_tres_digitos_avisa_que_ponto_e_decimal() {
    // `1.000` e `12.500` parecem milhar, mas valem 1 e 12,5: o leitor aceita e avisa, com a
    // linha, a chave e o que escrever para dizer mil.
    let p = ler(&com("estacas.fim = 1.000\nsecao.faixa_busca = 12.500")).unwrap();
    assert_eq!(p.estaca_fim.unwrap().metros().to_bits(), 1.0_f64.to_bits());
    assert_eq!(p.faixa_busca.to_bits(), 12.5_f64.to_bits());
    assert_eq!(p.avisos.len(), 2, "{:?}", p.avisos);
    assert!(
        p.avisos[0].starts_with("linha 6: `estacas.fim`: «1.000» é lido como 1,000"),
        "{}",
        p.avisos[0]
    );
    assert!(
        p.avisos[0].contains("separador decimal") && p.avisos[0].contains("escreva «1000»"),
        "{}",
        p.avisos[0]
    );
    assert!(
        p.avisos[1].starts_with("linha 7: `secao.faixa_busca`: «12.500» é lido como 12,500"),
        "{}",
        p.avisos[1]
    );
    // Também nos campos dos elementos da adução.
    let p = ler(&com(
        "aducao.vazao = 8\naducao.queda_bruta = 30\naducao.1 = localizada; rotulo=1.000; k=1.000; area=2",
    ))
    .unwrap();
    assert_eq!(p.avisos.len(), 1, "{:?}", p.avisos);
    assert!(
        p.avisos[0].starts_with("linha 8: `aducao.1: k`: «1.000»"),
        "{}",
        p.avisos[0]
    );
    // Não avisa: decimal comum, zero à esquerda, outras quantidades de dígitos, vírgula,
    // expoente, e valores que não são números.
    for ok in [
        "1.5", "0.500", "1.0000", "1,000", "1234.567", "12.50", "2", "0.025", "1.5e3", "100.5",
    ] {
        let p = ler(&com(&format!("secao.faixa_busca = {ok}"))).unwrap();
        assert!(p.avisos.is_empty(), "{ok}: {:?}", p.avisos);
    }
    let p = ler(&com(
        "revestimento.espessura_fundo = 0\nrevestimento.espessura_taludes = 0\n\
                      revestimento.altura = 0\nrevestimento.material = 1.000\neixo = 2.500",
    ))
    .unwrap();
    assert!(p.avisos.is_empty(), "{:?}", p.avisos);
}

#[test]
fn comentarios_linhas_vazias_espacos_bom_e_crlf() {
    let texto = "\u{feff}# comentário no começo\r\n\r\n   landxml   =   a.xml   \r\n\
                 superficie.terreno=TOPOGRAFIA\r\n\t\r\n  # só comentário\r\n\t# outro, com tab\r\n\
                 secao.largura_fundo = 4\r\nsecao.talude_solo = 1,5\r\nsecao.talude_aterro = 2\r\n";
    let p = ler(texto).unwrap();
    assert_eq!(p.landxml, PathBuf::from("pasta").join("a.xml"));
    assert_eq!(p.superficie_terreno, "TOPOGRAFIA");
    // A numeração de linha continua certa depois de comentários e linhas vazias.
    let e = erro(&format!("# a\n\n# b\n{BASE}tolice = 1"));
    assert_eq!(e.linha, Some(9));
}

#[test]
fn cerquilha_so_comenta_no_comeco_da_linha() {
    // No meio do valor o `#` faz parte do valor: o material passa inteiro.
    let p = ler(&com(
        "revestimento.espessura_fundo = 0,15\nrevestimento.espessura_taludes = 0,1\n\
         revestimento.altura = 3\nrevestimento.material = concreto #2 (fck 25)\n\
         superficie.rocha = Rocha #1\nsecao.talude_rocha = 0,5",
    ))
    .unwrap();
    assert_eq!(p.revestimento.unwrap().material, "concreto #2 (fck 25)");
    assert_eq!(p.superficie_rocha.as_deref(), Some("Rocha #1"));
    // Caminho com `#` também.
    let p = ler(&BASE.replace("a.xml", "obra#3/a.xml")).unwrap();
    assert_eq!(p.landxml, PathBuf::from("pasta").join("obra#3/a.xml"));
    // `#` como primeiro caractere não branco comenta a linha inteira, com ou sem espaços antes
    // e mesmo que o resto pareça uma chave.
    let p = ler(&com(
        "  # estacas.intervalo = 5\n\t#secao.largura_fundo = 9",
    ))
    .unwrap();
    assert_eq!(p.intervalo.to_bits(), 20.0_f64.to_bits());
    assert_eq!(p.largura_fundo.to_bits(), 4.0_f64.to_bits());
    // Comentário depois de um número deixa lixo no valor: erro de número, com a linha.
    let e = erro(&com("estacas.intervalo = 10 # a cada 10 m"));
    assert_eq!(e.linha, Some(6));
    assert!(
        e.mensagem.contains("estacas.intervalo") && e.mensagem.contains("não é um número"),
        "{e}"
    );
    // Comentário depois de um nome de superfície vira parte do nome (o nome não existe no
    // LandXML, e o erro do comando lista os que existem).
    let p = ler(&BASE.replace("TOPOGRAFIA", "TOPOGRAFIA # a do levantamento")).unwrap();
    assert_eq!(p.superficie_terreno, "TOPOGRAFIA # a do levantamento");
}

#[test]
fn caminho_relativo_e_absoluto() {
    let p = Projeto::ler(BASE, Path::new("/dados/obra")).unwrap();
    assert_eq!(p.landxml, PathBuf::from("/dados/obra").join("a.xml"));
    let p = Projeto::ler(
        &BASE.replace("a.xml", "/outro/lugar/b.xml"),
        Path::new("/dados/obra"),
    )
    .unwrap();
    assert_eq!(p.landxml, PathBuf::from("/outro/lugar/b.xml"));
    let p = Projeto::ler(&BASE.replace("a.xml", "sub/c.xml"), Path::new("p")).unwrap();
    assert_eq!(p.landxml, PathBuf::from("p").join("sub/c.xml"));
}

#[test]
fn chaves_obrigatorias_dizem_a_chave_que_falta() {
    for (chave, sem) in [
        ("landxml", BASE.replace("landxml = a.xml\n", "")),
        (
            "superficie.terreno",
            BASE.replace("superficie.terreno = TOPOGRAFIA\n", ""),
        ),
        (
            "secao.largura_fundo",
            BASE.replace("secao.largura_fundo = 4\n", ""),
        ),
        (
            "secao.talude_solo",
            BASE.replace("secao.talude_solo = 1,5\n", ""),
        ),
        (
            "secao.talude_aterro",
            BASE.replace("secao.talude_aterro = 2\n", ""),
        ),
    ] {
        let e = erro(&sem);
        assert!(e.linha.is_none());
        assert!(e.mensagem.contains(&format!("`{chave}`")), "{chave}: {e}");
    }
    // Com rocha, o talude de rocha passa a ser obrigatório.
    let e = erro(&com("superficie.rocha = Rocha"));
    assert!(e.mensagem.contains("secao.talude_rocha"), "{e}");
    assert!(ler(&com("superficie.rocha = Rocha\nsecao.talude_rocha = 0,5")).is_ok());
}

#[test]
fn valor_por_lado_sobrescreve_o_comum() {
    let p = ler(&com(
        "secao.esquerdo.talude_solo = 2\nsecao.direito.talude_aterro = 3\nsecao.largura_transicao = 1\n\
         secao.direito.largura_transicao = 2",
    ))
    .unwrap();
    assert_eq!(p.esquerdo.talude_solo.to_bits(), 2.0_f64.to_bits());
    assert_eq!(p.direito.talude_solo.to_bits(), 1.5_f64.to_bits());
    assert_eq!(p.esquerdo.talude_aterro.to_bits(), 2.0_f64.to_bits());
    assert_eq!(p.direito.talude_aterro.to_bits(), 3.0_f64.to_bits());
    assert_eq!(p.esquerdo.largura_transicao.to_bits(), 1.0_f64.to_bits());
    assert_eq!(p.direito.largura_transicao.to_bits(), 2.0_f64.to_bits());
    // Valor só de um lado, sem comum: o outro lado é que falta, para as chaves obrigatórias.
    let e = erro(&BASE.replace("secao.talude_solo = 1,5", "secao.esquerdo.talude_solo = 1"));
    assert!(e.mensagem.contains("secao.talude_solo"), "{e}");
    assert!(e.mensagem.contains("direito"), "{e}");
}

#[test]
fn berma_precisa_de_altura_e_largura() {
    let p = ler(&com(
        "secao.berma_solo_altura = 4\nsecao.berma_solo_largura = 2",
    ))
    .unwrap();
    assert_eq!(p.esquerdo.berma_solo_altura.to_bits(), 4.0_f64.to_bits());
    assert_eq!(p.direito.berma_solo_largura.to_bits(), 2.0_f64.to_bits());
    let e = erro(&com("secao.berma_solo_altura = 4"));
    assert!(e.mensagem.contains("berma_solo_largura"), "{e}");
    let e = erro(&com("secao.direito.berma_rocha_largura = 2"));
    assert!(e.mensagem.contains("berma_rocha_altura"), "{e}");
    // Zero numa delas sozinha desliga a berma: não é erro.
    assert!(ler(&com("secao.berma_solo_altura = 0")).is_ok());
}

#[test]
fn estacas_em_metros_ou_no_formato_de_estaca() {
    let p = ler(&com("estacas.inicio = 250\nestacas.fim = 1.000,5")).unwrap_err();
    assert_eq!(p.linha, Some(7)); // «1.000,5» é ambíguo: erro na linha do fim
    let p = ler(&com("estacas.inicio = 250\nestacas.fim = 1000,5")).unwrap();
    assert_eq!(
        p.estaca_inicio.unwrap().metros().to_bits(),
        250.0_f64.to_bits()
    );
    assert_eq!(
        p.estaca_fim.unwrap().metros().to_bits(),
        1000.5_f64.to_bits()
    );
    // Formato de estaca, com o comprimento da estaca (aqui 25 m): E 12+10,000 = 12·25 + 10.
    let p = ler(&com(
        "estacas.comprimento = 25\nestacas.inicio = E 12+10,000\nestacas.fim = 13+5",
    ))
    .unwrap();
    assert_eq!(p.comprimento_estaca.to_bits(), 25.0_f64.to_bits());
    assert_eq!(
        p.estaca_inicio.unwrap().metros().to_bits(),
        310.0_f64.to_bits()
    );
    assert_eq!(
        p.estaca_fim.unwrap().metros().to_bits(),
        330.0_f64.to_bits()
    );
    // O intervalo de cálculo NÃO muda o comprimento da estaca: intervalo 10 e `E 2+0,000`
    // é a estaca de 40 m (2·20), não a de 20 m.
    let p = ler(&com("estacas.intervalo = 10\nestacas.inicio = E 2+0,000")).unwrap();
    assert_eq!(p.intervalo.to_bits(), 10.0_f64.to_bits());
    assert_eq!(p.comprimento_estaca.to_bits(), 20.0_f64.to_bits());
    assert_eq!(
        p.estaca_inicio.unwrap().metros().to_bits(),
        40.0_f64.to_bits()
    );
    // Comprimento inválido é erro na linha.
    for ruim in ["0", "-20", "abc"] {
        let e = erro(&com(&format!("estacas.comprimento = {ruim}")));
        assert_eq!(e.linha, Some(6), "{ruim}");
        assert!(e.mensagem.contains("estacas.comprimento"), "{e}");
    }
    // Fora do que `Estaca::formatar` aceita (menos de 1 mm ou mais de 1e12 m): erro na linha,
    // com a chave e o texto. No limite (1 mm e 1e12 m) vale.
    for ruim in [
        "1e-5",
        "0,0004",
        "0.00099",
        "1e300",
        "1e-300",
        "1000000000001",
    ] {
        let e = erro(&com(&format!("estacas.comprimento = {ruim}")));
        assert_eq!(e.linha, Some(6), "{ruim}");
        assert!(
            e.mensagem
                .starts_with(&format!("`estacas.comprimento`: «{ruim}» não serve")),
            "{e}"
        );
    }
    for bom in ["0,001", "1e12"] {
        let p = ler(&com(&format!("estacas.comprimento = {bom}"))).unwrap();
        assert!(p.comprimento_estaca >= 0.001, "{bom}");
    }
    // Resto maior que o comprimento da estaca ou texto solto: erro na linha.
    let e = erro(&com("estacas.inicio = E 12+30,000"));
    assert_eq!(e.linha, Some(6));
    assert!(e.mensagem.contains("estacas.inicio"), "{e}");
    assert_eq!(erro(&com("estacas.fim = amanha")).linha, Some(6));
}

#[test]
fn revestimento_completo_ou_nada() {
    let p = ler(&com(
        "revestimento.espessura_fundo = 0,15\nrevestimento.espessura_taludes = 0,1\n\
         revestimento.altura = 3\nrevestimento.material = concreto projetado",
    ))
    .unwrap();
    let r = p.revestimento.unwrap();
    assert_eq!(r.espessura_fundo.to_bits(), 0.15_f64.to_bits());
    assert_eq!(r.material, "concreto projetado");
    let e = erro(&com("revestimento.material = concreto"));
    assert!(e.mensagem.contains("revestimento.espessura_fundo"), "{e}");
    let e = erro(&com(
        "revestimento.espessura_fundo = 0,15\nrevestimento.espessura_taludes = 0,1",
    ));
    assert!(e.mensagem.contains("revestimento.altura"), "{e}");
    // Material omitido tem um nome padrão.
    let p = ler(&com(
        "revestimento.espessura_fundo = 0\nrevestimento.espessura_taludes = 0\nrevestimento.altura = 0",
    ))
    .unwrap();
    assert_eq!(p.revestimento.unwrap().material, "revestimento");
}

#[test]
fn hidraulica_e_sentido() {
    let p = ler(&com(
        "hidraulica.vazao = 12,5\ncanal.n = 0,025\ncanal.sentido = decrescente",
    ))
    .unwrap();
    assert_eq!(p.vazao.unwrap().to_bits(), 12.5_f64.to_bits());
    assert_eq!(p.n_canal.unwrap().to_bits(), 0.025_f64.to_bits());
    assert_eq!(p.sentido, Sentido::Decrescente);
    let e = erro(&com("canal.sentido = para_cima"));
    assert_eq!(e.linha, Some(6));
    assert!(ler(&com("canal.sentido = crescente")).is_ok());
}

#[test]
fn aducao_le_os_tres_tipos() {
    let p = ler(&com(
        "aducao.vazao = 8\naducao.queda_bruta = 30\n\
         aducao.1 = conduto; rotulo=Forçado; comprimento=100; diametro=2; formula=manning; n=0,012\n\
         aducao.2 = localizada; rotulo=Grade; k=0,3; area=6\n\
         aducao.3 = conduto; comprimento=200; diametro=1,5; formula=darcy; rugosidade=0,0003\n\
         aducao.4 = canal; rotulo=Fuga; comprimento=150; largura_fundo=4; talude_esquerdo=1; \
         talude_direito=1,5; altura_maxima=3; n=0,025; declividade=0,001",
    ))
    .unwrap();
    assert_eq!(p.queda_bruta.unwrap().to_bits(), 30.0_f64.to_bits());
    assert_eq!(p.vazao_aducao.unwrap().to_bits(), 8.0_f64.to_bits());
    assert!(
        p.vazao.is_none(),
        "`aducao.vazao` não é a `hidraulica.vazao`"
    );
    assert_eq!(p.aducao.len(), 4);
    match &p.aducao[0] {
        ElementoDaAducao::Conduto {
            linha,
            rotulo,
            comprimento,
            diametro,
            formula: FormulaDoConduto::Manning { n },
        } => {
            assert_eq!(*linha, 8);
            assert_eq!(rotulo, "Forçado");
            assert_eq!(comprimento.to_bits(), 100.0_f64.to_bits());
            assert_eq!(diametro.to_bits(), 2.0_f64.to_bits());
            assert_eq!(n.to_bits(), 0.012_f64.to_bits());
        }
        outro => panic!("{outro:?}"),
    }
    assert!(
        matches!(&p.aducao[1], ElementoDaAducao::Localizada { k, area, .. }
        if k.to_bits() == 0.3_f64.to_bits() && area.to_bits() == 6.0_f64.to_bits())
    );
    // Sem rótulo, o rótulo é a chave.
    match &p.aducao[2] {
        ElementoDaAducao::Conduto {
            rotulo,
            formula: FormulaDoConduto::Darcy { rugosidade },
            ..
        } => {
            assert_eq!(rotulo, "aducao.3");
            assert_eq!(rugosidade.to_bits(), 0.0003_f64.to_bits());
        }
        outro => panic!("{outro:?}"),
    }
    assert!(
        matches!(&p.aducao[3], ElementoDaAducao::Canal { talude_direito, declividade, .. }
        if talude_direito.to_bits() == 1.5_f64.to_bits() && declividade.to_bits() == 0.001_f64.to_bits())
    );
}

#[test]
fn aducao_fora_de_ordem_traz_a_linha() {
    let el = "localizada; k=1; area=2";
    // As linhas 6 e 7 são `aducao.vazao` e `aducao.queda_bruta`.
    let cab = "aducao.vazao = 8\naducao.queda_bruta = 5\n";
    // Começa em 2.
    let e = erro(&com(&format!("{cab}aducao.2 = {el}")));
    assert_eq!(e.linha, Some(8));
    assert!(
        e.mensagem.contains("fora de ordem") && e.mensagem.contains("aducao.1"),
        "{e}"
    );
    // Pula o 2.
    let e = erro(&com(&format!("{cab}aducao.1 = {el}\naducao.3 = {el}")));
    assert_eq!(e.linha, Some(9));
    assert!(e.mensagem.contains("aducao.2"), "{e}");
    // Fora de ordem no arquivo: o 3 antes do 2.
    let e = erro(&com(&format!(
        "aducao.1 = {el}\naducao.3 = {el}\naducao.2 = {el}\n{cab}"
    )));
    assert_eq!(e.linha, Some(7));
    // aducao.0 e chaves não canônicas (zero à esquerda, sinal) não são elementos.
    assert_eq!(erro(&com(&format!("aducao.0 = {el}"))).linha, Some(6));
    assert_eq!(erro(&com(&format!("aducao.01 = {el}"))).linha, Some(6));
    // Em ordem, funciona.
    assert!(ler(&com(&format!("{cab}aducao.1 = {el}\naducao.2 = {el}"))).is_ok());
}

#[test]
fn aducao_exige_vazao_e_queda_bruta_com_a_chave_no_erro() {
    let el = "aducao.1 = localizada; k=1; area=2";
    // Elementos sem as duas chaves: o erro diz as duas.
    let e = erro(&com(el));
    assert!(e.linha.is_none());
    assert!(
        e.mensagem.contains("aducao.vazao") && e.mensagem.contains("aducao.queda_bruta"),
        "{e}"
    );
    // Só a queda bruta: falta a vazão da adução; o erro nomeia a chave e não confunde com a do canal.
    let e = erro(&com(&format!("aducao.queda_bruta = 30\n{el}")));
    assert!(e.linha.is_none());
    assert!(e.mensagem.contains("`aducao.vazao`"), "{e}");
    assert!(!e.mensagem.contains("`aducao.queda_bruta`"), "{e}");
    // `hidraulica.vazao` NÃO supre a `aducao.vazao`.
    let e = erro(&com(&format!(
        "hidraulica.vazao = 40\naducao.queda_bruta = 30\n{el}"
    )));
    assert!(e.mensagem.contains("`aducao.vazao`"), "{e}");
    // Só a vazão: falta a queda bruta.
    let e = erro(&com(&format!("aducao.vazao = 8\n{el}")));
    assert!(e.mensagem.contains("`aducao.queda_bruta`"), "{e}");
    assert!(!e.mensagem.contains("`aducao.vazao`"), "{e}");
    // Até uma chave `aducao.*` sozinha pede as outras.
    assert!(
        erro(&com("aducao.vazao = 8"))
            .mensagem
            .contains("aducao.queda_bruta")
    );
    assert!(
        erro(&com("aducao.queda_bruta = 8"))
            .mensagem
            .contains("aducao.vazao")
    );
    // Sem nenhuma chave `aducao.*`, nada é exigido.
    assert!(ler(&com("hidraulica.vazao = 40")).is_ok());
    // Com as duas (e sem elementos) o projeto é válido; vazão tem de ser positiva.
    let p = ler(&com("aducao.vazao = 8\naducao.queda_bruta = 30")).unwrap();
    assert_eq!(p.vazao_aducao.unwrap().to_bits(), 8.0_f64.to_bits());
    let e = erro(&com("aducao.vazao = 0\naducao.queda_bruta = 30"));
    assert_eq!(e.linha, Some(6));
    assert!(e.mensagem.contains("aducao.vazao"), "{e}");
}

#[test]
fn aducao_campos_com_erro_dizem_a_linha() {
    let base = com("aducao.vazao = 8\naducao.queda_bruta = 5");
    let el = |v: &str| erro(&format!("{base}aducao.1 = {v}\n"));
    // Tipo desconhecido.
    let e = el("bomba; k=1");
    assert_eq!(e.linha, Some(8));
    assert!(e.mensagem.contains("bomba"), "{e}");
    // Campo desconhecido, repetido, sem `=`, sem valor.
    assert!(
        el("localizada; k=1; area=2; cor=azul")
            .mensagem
            .contains("cor")
    );
    assert!(
        el("localizada; k=1; k=2; area=2")
            .mensagem
            .contains("repetido")
    );
    assert!(el("localizada; k=1; area").mensagem.contains("campo=valor"));
    assert!(el("localizada; k=; area=2").mensagem.contains("sem valor"));
    // Campo obrigatório faltando, número inválido, domínio.
    assert!(el("localizada; k=1").mensagem.contains("`area`"));
    assert!(
        el("localizada; k=abc; area=2")
            .mensagem
            .contains("aducao.1: k")
    );
    assert!(
        el("localizada; k=1; area=0")
            .mensagem
            .contains("maior que zero")
    );
    // Conduto: fórmula obrigatória, desconhecida, campo que não vale para a fórmula.
    let c = "conduto; comprimento=10; diametro=1";
    assert!(el(c).mensagem.contains("formula"));
    assert!(
        el(&format!("{c}; formula=hazen"))
            .mensagem
            .contains("hazen")
    );
    assert!(
        el(&format!("{c}; formula=manning"))
            .mensagem
            .contains("`n`")
    );
    assert!(
        el(&format!("{c}; formula=manning; n=0,012; rugosidade=0,1"))
            .mensagem
            .contains("não vale para a fórmula manning")
    );
    assert!(
        el(&format!("{c}; formula=darcy; rugosidade=0,001; n=0,012"))
            .mensagem
            .contains("não vale para a fórmula darcy")
    );
    assert!(
        el(&format!("{c}; formula=darcy"))
            .mensagem
            .contains("`rugosidade`")
    );
    // Canal: falta de campo.
    assert!(
        el("canal; comprimento=10")
            .mensagem
            .contains("`largura_fundo`")
    );
    for e in [el("bomba; k=1"), el("localizada; k=1")] {
        assert_eq!(e.linha, Some(8));
    }
}

/// Gerador congruencial simples, só para o teste de robustez.
fn sorteio(estado: &mut u64) -> usize {
    *estado = estado
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*estado >> 33) as usize
}

#[test]
fn texto_qualquer_nunca_derruba_o_leitor() {
    // Mistura de pedaços válidos, números absurdos e lixo, com semente fixa: o leitor devolve
    // `Ok` ou `Err`, nunca entra em pânico.
    let pedacos = [
        "landxml",
        "superficie.terreno",
        "secao.largura_fundo",
        "secao.talude_solo",
        "aducao.1",
        "aducao.queda_bruta",
        "estacas.inicio",
        "estacas.intervalo",
        "revestimento.altura",
        "canal.sentido",
        "=",
        "==",
        "#",
        ";",
        " ",
        "\t",
        "\n",
        "\r\n",
        "1e999",
        "-1e999",
        "NaN",
        "inf",
        "1,5",
        "2.5",
        "0",
        "-0",
        "E 12+7,350",
        "conduto",
        "localizada",
        "canal",
        "k=1",
        "area=0",
        "formula=darcy",
        "rugosidade=1e308",
        "ç",
        "😀",
        "\u{feff}",
        "\0",
        "x=y;z",
        "99999999999999999999999999999999",
    ];
    let mut estado = 20_261_208_u64;
    for _ in 0..3000 {
        let n = 1 + sorteio(&mut estado) % 25;
        let texto: String = (0..n)
            .map(|_| pedacos[sorteio(&mut estado) % pedacos.len()])
            .collect::<Vec<_>>()
            .join(if sorteio(&mut estado).is_multiple_of(2) {
                " "
            } else {
                "\n"
            });
        let _ = ler(&texto);
        let _ = ler(&format!("{BASE}{texto}"));
    }
    // Pedaços extremos num projeto válido.
    for valor in ["1e308", "-1e308", "1e-320", "0", "1e999"] {
        let _ = ler(&com(&format!(
            "estacas.intervalo = {valor}\nsecao.faixa_busca = {valor}"
        )));
    }
}

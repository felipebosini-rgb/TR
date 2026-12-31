//! Testes de `forma_prancha_registro`: ida e volta com todos os campos (acento, `|`, quebra de linha, barra), linha
//! longa que parte, corrupção linha a linha com o trecho, e as recusas (escala, corte, letra, olhar nulo).

use aco_lista::folha::FormatoFolha;
use aco_lista::forma_vista::MarcaDaPeca;
use ocs_plugin_api::host::{XRecordEntry, XRecordValue};

use super::*;
use crate::teste_host::FakeHost;

fn obra() -> SeloObra {
    SeloObra {
        cliente: "Cliente | com barra \\ e acento Ç".into(),
        obra: "Obra\ncom quebra".into(),
        projeto: "Projeto".into(),
        responsavel: "Responsável".into(),
        registro: "REG".into(),
        projetista: "Projetista".into(),
        visto: "Visto".into(),
        desenhista: "Desenhista".into(),
    }
}

fn prancha(nome: &str) -> PranchaForma {
    PranchaForma {
        nome: nome.into(),
        concreto: "CONCRETO-1".into(),
        formato: Some(FormatoFolha::A1),
        escala: Some(33.3),
        titulo: "Tomada | d'água\nseção Ç".into(),
        desenho: "DG-001".into(),
        data: "30/12/2026".into(),
        observacoes: "obs \\ com barra | e quebra\r\n".into(),
        revisoes: vec![Revisao {
            numero: "R1".into(),
            data: "01/01/2027".into(),
            descricao: "a|b".into(),
            autor: "Ç ã".into(),
        }],
        vistas: VistasGravadas {
            planta: true,
            teto: true,
            frontal: VistaGravada {
                mostrar: true,
                inverter: true,
                nome: "Vista | frontal".into(),
            },
            lateral: VistaGravada::default(),
            ocultas: false,
            coordenadas: true,
        },
        notas: NotasGravadas {
            referencia_de_nivel: "EL. 109,00".into(),
            agressividade: "III".into(),
            agua_cimento: "0,5".into(),
            modulo: "C30".into(),
            tolerancias: "NBR 14931".into(),
            livre: vec!["juntas | 2º estágio".into(), "embutido\nlinha".into()],
        },
        cortes: vec![
            CorteGravadoForma {
                letra: "A".into(),
                olhar: [0.1, -0.2, 0.0],
                plano: 4.0,
            },
            CorteGravadoForma {
                letra: "B".into(),
                olhar: [1.0 / 3.0, 0.0, 0.5],
                plano: 650_000.123_456,
            },
        ],
        frente: [0.6, -0.8],
        marca: MarcaDaPeca {
            centro: [650_002.0, 7_000_001.5, 1.0],
            inercia: [4.0 / 3.0, 0.75, 1.0 / 3.0, 0.0, -0.125, 1e-9],
            frente: Some(([0.0, -1.0], 8.0)),
            pontos: vec![[650_000.0, 7_000_000.0, 0.0], [650_004.0, 7_000_003.0, 2.0]],
        },
        insercao: Some([650_010.5, 7_000_020.25]),
    }
}

fn registro() -> RegistroForma {
    RegistroForma {
        obra: obra(),
        pranchas: vec![prancha("Tomada"), prancha("Bloco | 2")],
    }
}

#[test]
fn ida_e_volta_com_todos_os_campos_acento_barra_e_quebra() {
    let r = registro();
    let entradas = entradas_do_registro(&r).expect("grava");
    assert_eq!(entradas_para_registro(&entradas), Ok(r));
}

#[test]
fn registro_vazio_e_so_o_selo_e_volta_igual() {
    let r = RegistroForma::default();
    let entradas = entradas_do_registro(&r).expect("grava");
    assert_eq!(entradas_para_registro(&entradas), Ok(r));
}

#[test]
fn prancha_com_formato_e_escala_automaticos_volta_igual() {
    let mut p = prancha("Auto");
    p.formato = None;
    p.escala = None;
    p.insercao = None;
    p.marca.frente = None;
    p.marca.pontos.clear();
    p.cortes.clear();
    let r = RegistroForma {
        obra: obra(),
        pranchas: vec![p],
    };
    let entradas = entradas_do_registro(&r).expect("grava");
    assert_eq!(entradas_para_registro(&entradas), Ok(r));
}

#[test]
fn linha_longa_parte_em_mais_de_uma_entrada_e_volta_igual() {
    let mut r = registro();
    let grande = "x|y\\z ç ".repeat(20_000);
    let p = r.pranchas.get_mut(0).expect("prancha");
    p.observacoes = grande.clone();
    p.notas.livre = vec![grande.clone()];
    let entradas = entradas_do_registro(&r).expect("grava");
    assert!(entradas.len() > 2 + 10, "a linha grande não partiu");
    for e in &entradas {
        assert!(!texto_grande_demais(e), "entrada acima do limite do DWG");
    }
    assert_eq!(entradas_para_registro(&entradas), Ok(r));
}

#[test]
fn corrupcao_linha_a_linha_da_erro_com_o_numero_e_o_trecho() {
    let entradas = entradas_do_registro(&registro()).expect("grava");
    // Quantas linhas físicas há: esquema, S, e o resto. Cada linha trocada por lixo tem de dar erro, com o número.
    assert!(entradas.len() > 20);
    for k in 1..entradas.len() {
        let mut copia = entradas.clone();
        let velha = match copia.get(k).map(|e| &e.value) {
            Some(XRecordValue::String(s)) => s.clone(),
            _ => continue,
        };
        // Continuação (`+`) não é linha lógica: trocar só ela pode continuar válida; pula.
        if velha.starts_with('+') {
            continue;
        }
        let trocada = XRecordEntry::string(1, "Z|lixo|demais".to_owned());
        if let Some(slot) = copia.get_mut(k) {
            *slot = trocada;
        }
        let erro = entradas_para_registro(&copia).expect_err("linha corrompida tinha de dar erro");
        let numero = k + 1;
        assert!(
            erro.contains(&format!("linha {numero}")),
            "linha {numero}: {erro}"
        );
        assert!(erro.contains("Z|lixo|demais"), "sem o trecho: {erro}");
    }
}

#[test]
fn escala_fora_da_faixa_nao_grava_e_nao_le() {
    let mut r = registro();
    if let Some(p) = r.pranchas.get_mut(0) {
        p.escala = Some(tol::ESCALA_MAX_COTA * 2.0);
    }
    assert!(entradas_do_registro(&r).is_err());
    let mut r2 = registro();
    if let Some(p) = r2.pranchas.get_mut(0) {
        p.escala = Some(tol::ESCALA_MIN_COTA / 2.0);
    }
    assert!(entradas_do_registro(&r2).is_err());
}

#[test]
fn escala_nos_limites_da_faixa_grava_e_volta_igual() {
    for limite in [tol::ESCALA_MIN_COTA, tol::ESCALA_MAX_COTA] {
        let mut r = registro();
        if let Some(p) = r.pranchas.get_mut(0) {
            p.escala = Some(limite);
        }
        let entradas = entradas_do_registro(&r).expect("limite da faixa tem de gravar");
        assert_eq!(entradas_para_registro(&entradas), Ok(r));
    }
}

#[test]
fn corte_com_numero_nao_finito_da_erro_proprio() {
    let casos = [
        ([f64::NAN, 0.0, 1.0], 0.0),
        ([0.0, f64::INFINITY, 1.0], 0.0),
        ([0.0, 0.0, 1.0], f64::NAN),
    ];
    for (olhar, plano) in casos {
        let mut r = registro();
        if let Some(p) = r.pranchas.get_mut(0)
            && let Some(c) = p.cortes.get_mut(0)
        {
            c.olhar = olhar;
            c.plano = plano;
        }
        let erro = entradas_do_registro(&r).expect_err("número não finito tem de dar erro");
        assert!(erro.contains("não finito"), "{erro}");
    }
}

#[test]
fn olhar_com_modulo_abaixo_do_nulo_da_vista_nao_grava() {
    // Módulo 5e-13 (3e-13 e 4e-13 nos eixos X e Z), abaixo de NULO_VISTA (1e-12).
    let mut r = registro();
    if let Some(p) = r.pranchas.get_mut(0)
        && let Some(c) = p.cortes.get_mut(0)
    {
        c.olhar = [3e-13, 0.0, 4e-13];
    }
    assert!(entradas_do_registro(&r).is_err());
}

#[test]
fn olhar_pequeno_acima_do_nulo_da_vista_grava_e_volta_igual() {
    // Módulo 1e-11 (6e-12 e 8e-12 nos eixos Y e Z), acima de NULO_VISTA (1e-12): cada componente é pequeno, mas o olhar não é nulo.
    let mut r = registro();
    if let Some(p) = r.pranchas.get_mut(0)
        && let Some(c) = p.cortes.get_mut(0)
    {
        c.olhar = [0.0, 6e-12, 8e-12];
        c.plano = 0.0;
    }
    let entradas = entradas_do_registro(&r).expect("olhar acima do nulo tem de gravar");
    assert_eq!(entradas_para_registro(&entradas), Ok(r));
}

#[test]
fn escala_nao_finita_nao_grava() {
    for ruim in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut r = registro();
        if let Some(p) = r.pranchas.get_mut(0) {
            p.escala = Some(ruim);
        }
        let erro = entradas_do_registro(&r).expect_err("escala não finita tem de dar erro");
        assert!(erro.contains("escala"), "escala {ruim}: {erro}");
    }
}

#[test]
fn escala_fora_da_faixa_na_leitura_da_erro() {
    let mut entradas = entradas_do_registro(&registro()).expect("grava");
    let mut achou = false;
    for e in entradas.iter_mut() {
        if let XRecordValue::String(s) = &e.value
            && s.starts_with("P|")
        {
            let trocada = s.replacen("|33.3|", "|0.0000001|", 1);
            achou = trocada != *s;
            e.value = XRecordValue::String(trocada);
            break;
        }
    }
    assert!(achou, "linha P com escala não achada");
    let erro = entradas_para_registro(&entradas).expect_err("escala fora da faixa");
    assert!(erro.contains("escala"), "{erro}");
}

#[test]
fn olhar_de_componentes_iguais_pequenas_grava_pelo_modulo_e_nao_pelo_produto() {
    // Módulo 1,4e-7 (1e-7 em X e Y): acima de NULO_VISTA. Com a soma de quadrados é aceito; com o produto x²·y² daria
    // 1e-14 e seria recusado como nulo.
    let mut r = registro();
    if let Some(p) = r.pranchas.get_mut(0)
        && let Some(c) = p.cortes.get_mut(0)
    {
        c.olhar = [1e-7, 1e-7, 0.0];
        c.plano = 0.0;
    }
    let entradas = entradas_do_registro(&r).expect("olhar acima do nulo tem de gravar");
    assert_eq!(entradas_para_registro(&entradas), Ok(r));
}

#[test]
fn corte_com_olhar_nulo_ou_letra_repetida_nao_grava() {
    let mut nulo = registro();
    if let Some(p) = nulo.pranchas.get_mut(0)
        && let Some(c) = p.cortes.get_mut(0)
    {
        c.olhar = [0.0, 0.0, 0.0];
    }
    assert!(entradas_do_registro(&nulo).is_err());
    let mut repetida = registro();
    if let Some(p) = repetida.pranchas.get_mut(0)
        && let Some(c) = p.cortes.get_mut(1)
    {
        c.letra = "A".into();
    }
    assert!(entradas_do_registro(&repetida).is_err());
}

#[test]
fn corte_nulo_e_letra_repetida_na_leitura_dao_erro() {
    let entradas = entradas_do_registro(&registro()).expect("grava");
    let mut nula = entradas.clone();
    for e in nula.iter_mut() {
        if let XRecordValue::String(s) = &e.value
            && s.starts_with("G|A|")
        {
            e.value = XRecordValue::String("G|A|0|0|0|4".to_owned());
        }
    }
    assert!(entradas_para_registro(&nula).is_err());
    let mut repetida = entradas.clone();
    for e in repetida.iter_mut() {
        if let XRecordValue::String(s) = &e.value
            && s.starts_with("G|B|")
        {
            e.value = XRecordValue::String("G|A|1|0|0.5|650000".to_owned());
        }
    }
    let erro = entradas_para_registro(&repetida).expect_err("letra repetida");
    assert!(erro.contains("repetida"), "{erro}");
}

#[test]
fn sem_xrecord_o_registro_e_vazio_e_esquema_errado_e_erro() {
    let h = FakeHost::default();
    assert_eq!(ler_registro_forma(&h), Ok(RegistroForma::default()));
    let mut errado = entradas_do_registro(&registro()).expect("grava");
    if let Some(e) = errado.get_mut(0) {
        e.value = XRecordValue::Int16(2);
    }
    let erro = entradas_para_registro(&errado).expect_err("esquema 2 tem de dar erro");
    assert!(erro.contains("desconhecido"), "{erro}");
}

/// Entradas do registro de `registro()` sem as que começam com algum dos prefixos.
fn sem_linhas(prefixos: &[&str]) -> Vec<XRecordEntry> {
    let entradas = entradas_do_registro(&registro()).expect("grava");
    entradas
        .into_iter()
        .filter(|e| match &e.value {
            XRecordValue::String(s) => !prefixos.iter().any(|p| s.starts_with(p)),
            _ => true,
        })
        .collect()
}

#[test]
fn acrescentar_parte_so_depois_do_limite_da_linha() {
    let mut exato = Vec::new();
    acrescentar(&"a".repeat(LIMITE_LINHA), &mut exato).expect("cabe");
    assert_eq!(exato.len(), 1, "linha do tamanho do limite não parte");

    let mut passa = Vec::new();
    acrescentar(&"a".repeat(LIMITE_LINHA + 1), &mut passa).expect("parte");
    assert_eq!(passa.len(), 2);
    let primeiro_len = match passa.first().map(|e| &e.value) {
        Some(XRecordValue::String(s)) => s.chars().count(),
        _ => 0,
    };
    assert_eq!(
        primeiro_len, LIMITE_LINHA,
        "a 1ª física leva o limite inteiro"
    );
}

#[test]
fn acrescentar_conta_o_emoji_como_duas_unidades_utf16() {
    // 59 999 ASCII mais um emoji (2 unidades UTF-16): 60 001 passa do limite, então parte antes do emoji.
    let linha = format!("{}\u{1F600}", "a".repeat(LIMITE_LINHA - 1));
    let mut saida = Vec::new();
    acrescentar(&linha, &mut saida).expect("parte");
    assert_eq!(saida.len(), 2);
}

#[test]
fn prancha_sem_linha_obrigatoria_da_erro_com_o_nome_da_linha() {
    for tipo in ["V", "F", "L", "N", "Q", "J"] {
        let copia = sem_linhas(&[&format!("{tipo}|")]);
        let erro = entradas_para_registro(&copia).expect_err("linha obrigatória faltando");
        assert!(
            erro.contains(&format!("sem a linha {tipo}")),
            "{tipo}: {erro}"
        );
    }
    let sem_k = sem_linhas(&["K|", "Y|"]);
    let erro = entradas_para_registro(&sem_k).expect_err("sem K");
    assert!(erro.contains("sem a linha K"), "{erro}");
    let sem_s = sem_linhas(&["S|"]);
    let erro = entradas_para_registro(&sem_s).expect_err("sem obra");
    assert!(erro.contains("sem a linha da obra"), "{erro}");
}

#[test]
fn linha_com_campos_a_mais_da_erro_de_contagem_em_cada_tipo() {
    // Número de campos de cada tipo, pelo formato da tabela: uma linha com um campo a mais tem de dar erro de contagem.
    let esperados = [
        ("V", 4),
        ("F", 3),
        ("L", 3),
        ("N", 5),
        ("M", 1),
        ("G", 5),
        ("Q", 2),
        ("K", 3),
        ("J", 6),
        ("H", 3),
        ("Y", 3),
        ("I", 2),
        ("R", 4),
    ];
    let base = entradas_do_registro(&registro()).expect("grava");
    for (tipo, campos) in esperados {
        let prefixo = format!("{tipo}|");
        let mut copia = base.clone();
        let alvo = copia.iter_mut().find(|e| match &e.value {
            XRecordValue::String(s) => s.starts_with(&prefixo),
            _ => false,
        });
        let Some(alvo) = alvo else {
            panic!("{tipo} não achado no registro");
        };
        let a_mais = vec!["x"; campos + 1].join("|");
        alvo.value = XRecordValue::String(format!("{tipo}|{a_mais}"));
        let erro = entradas_para_registro(&copia).expect_err("contagem errada tem de dar erro");
        assert!(
            erro.contains(&format!(
                "{tipo} com {} campos (esperado {campos})",
                campos + 1
            )),
            "{tipo}: {erro}"
        );
    }
}

#[test]
fn obra_padrao_pega_a_da_forma_depois_a_da_armacao_e_senao_a_vazia() {
    // Sem nada: vazia.
    let h = FakeHost::default();
    assert_eq!(obra_padrao(&h), (SeloObra::default(), Vec::new()));
    // Só a da armação gravada: essa.
    let mut h2 = FakeHost::default();
    // A armação sanitiza `|` e quebra de linha; usa-se uma obra sem eles para a expectativa ser exata.
    let simples = SeloObra {
        cliente: "Cliente Ç".into(),
        obra: "Obra 1".into(),
        ..obra()
    };
    let so_armacao = crate::prancha_registro::RegistroPranchas {
        obra: simples.clone(),
        pranchas: Vec::new(),
    };
    crate::prancha_registro::gravar_registro(&mut h2, &so_armacao).expect("grava armação");
    assert_eq!(obra_padrao(&h2), (simples, Vec::new()));
    // A da forma, quando tem algum campo, ganha da armação.
    let mut outra = obra();
    outra.cliente = "Outro cliente".into();
    let mut h3 = FakeHost::default();
    gravar_registro_forma(
        &mut h3,
        &RegistroForma {
            obra: outra.clone(),
            pranchas: Vec::new(),
        },
    )
    .expect("grava forma");
    crate::prancha_registro::gravar_registro(&mut h3, &so_armacao).expect("grava armação");
    assert_eq!(obra_padrao(&h3), (outra, Vec::new()));
}

#[test]
fn notas_padrao_so_tem_a_tolerancia() {
    let n = NotasGravadas::default();
    assert_eq!(n.tolerancias, "NBR 14931");
    assert!(n.referencia_de_nivel.is_empty() && n.livre.is_empty() && n.modulo.is_empty());
}

#[test]
fn nome_valido_segue_as_regras_da_armacao() {
    assert!(nome_valido("Tomada").is_ok());
    assert!(nome_valido("Todas").is_err());
    assert!(nome_valido("a|b").is_err());
    assert!(nome_valido("   ").is_err());
}

/// Grava e lê pelo host; o registro volta igual.
fn volta_igual(r: &RegistroForma) {
    let mut h = FakeHost::default();
    gravar_registro_forma(&mut h, r).expect("grava");
    assert_eq!(ler_registro_forma(&h).as_ref(), Ok(r));
}

#[test]
fn texto_com_escape_continuacao_e_emoji_volta_igual_em_toda_posicao_do_corte_da_linha() {
    for texto in ["\\", "\\p", "|", "+", "+|", " x ", "\r\n\n\r", "\u{1F600}"] {
        let mut r = registro();
        let p = r.pranchas.get_mut(0).expect("prancha");
        p.titulo = texto.into();
        p.observacoes = texto.into();
        p.vistas.lateral.nome = texto.into();
        r.obra.desenhista = texto.into();
        volta_igual(&r);
        for folga in 0..6 {
            let mut r = registro();
            let p = r.pranchas.get_mut(0).expect("prancha");
            p.notas.livre = vec![format!(
                "{}{}",
                "a".repeat(LIMITE_LINHA - 6 + folga),
                texto.repeat(8)
            )];
            volta_igual(&r);
        }
    }
}

#[test]
fn numeros_voltam_bit_a_bit() {
    for x in [
        f64::MIN_POSITIVE,
        f64::MAX,
        -0.0,
        0.1 + 0.2,
        7_000_000.123_456_789,
    ] {
        let mut r = registro();
        r.pranchas.get_mut(0).expect("prancha").marca.centro = [x, -x, x];
        let entradas = entradas_do_registro(&r).expect("grava");
        let lido = entradas_para_registro(&entradas).expect("lê");
        let centro = lido.pranchas.first().expect("prancha").marca.centro;
        assert_eq!(centro.map(f64::to_bits), [x, -x, x].map(f64::to_bits));
    }
}

#[test]
fn frente_nula_nao_grava_e_nao_le() {
    let mut r = registro();
    r.pranchas.get_mut(0).expect("prancha").frente = [0.0, 0.0];
    assert!(entradas_do_registro(&r).is_err());
    let mut entradas = entradas_do_registro(&registro()).expect("grava");
    for e in entradas.iter_mut() {
        if matches!(&e.value, XRecordValue::String(s) if s.starts_with("Q|")) {
            e.value = XRecordValue::String("Q|0|0".to_owned());
        }
    }
    let erro = entradas_para_registro(&entradas).expect_err("frente nula");
    assert!(erro.contains("frente nula"), "{erro}");
}

#[test]
fn obra_padrao_com_o_registro_corrompido_avisa() {
    let mut h = FakeHost::default();
    let mut entradas = entradas_do_registro(&registro()).expect("grava");
    entradas.push(XRecordEntry::string(1, "Z|lixo".to_owned()));
    h.create_xrecord(DICIONARIO, NOME_FORMA_PRANCHAS, entradas)
        .expect("grava corrompido");
    let (obra, avisos) = obra_padrao(&h);
    assert_eq!(obra, SeloObra::default());
    assert_eq!(avisos.len(), 1);
    assert!(
        avisos
            .iter()
            .all(|a| a.contains("fôrma") && a.contains("Z|lixo")),
        "{avisos:?}"
    );
}

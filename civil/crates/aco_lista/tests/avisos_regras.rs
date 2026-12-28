//! Regras dos avisos de detalhamento (normas, Parte 1): textos, fronteiras de número, razão e
//! `piores`, entrada inválida, casos à mão e a ordem dos códigos. O dourado inteiro está em
//! `avisos_dourado.rs`.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::avisos::{
    Aviso, Barras, Camada, CodigoAviso, DadosArranque, DadosDaFace, DadosPilar, DadosSapata,
    DadosViga, DirecaoDaFace, avisos_da_face, avisos_da_sapata, avisos_da_viga, avisos_do_pilar,
    maior_vao_cm, piores,
};
use aco_lista::{Aco, Bitola, aviso_aco_bitola};
use civil_base::tol;

fn av(codigo: CodigoAviso, valor: f64, limite: f64) -> Aviso {
    Aviso {
        codigo,
        valor,
        limite,
    }
}

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-12
}

/// Os 26 códigos na ordem da tabela 4.4, com um valor e um limite de exemplo e o texto que o
/// guia manda sair.
fn casos_de_texto() -> Vec<(Aviso, &'static str)> {
    vec![
        (
            av(CodigoAviso::PilarParede, 120.0, 100.0),
            "lado maior de 120 cm; acima de 100 cm (5 vezes o menor) o pilar é pilar-parede e pede conferência própria (NBR 6118, 18.4.1 e 18.5)",
        ),
        (
            av(CodigoAviso::PilarBitolaMin, 0.8, 1.0),
            "barra longitudinal de Ø8 mm; o mínimo é Ø10 mm (NBR 6118, 18.4.2.1)",
        ),
        (
            av(CodigoAviso::PilarBitolaMax, 3.2, 2.625),
            "barra longitudinal de Ø32 mm; o máximo é Ø26,3 mm, 1/8 do lado menor (NBR 6118, 18.4.2.1)",
        ),
        (
            av(CodigoAviso::PilarEstriboMin, 0.63, 1.0),
            "estribo de Ø6,3 mm; o mínimo é Ø10 mm, 1/4 da barra longitudinal (NBR 6118, 18.4.3)",
        ),
        (
            av(CodigoAviso::PilarEstriboPasso, 15.0, 12.0),
            "estribos a cada 15 cm; o máximo é 12 cm (NBR 6118, 18.4.3)",
        ),
        (
            av(CodigoAviso::VaoMin, 1.94, 2.28),
            "vão livre de 1,9 cm entre barras; o mínimo é 2,3 cm (NBR 6118, 18.3.2.2 na viga e 18.4.2.2 no pilar)",
        ),
        (
            av(CodigoAviso::PilarEspacamentoMax, 90.4, 40.0),
            "barras longitudinais a cada 90,4 cm, de eixo a eixo; o máximo é 40 cm (NBR 6118, 18.4.2.2)",
        ),
        (
            av(CodigoAviso::PilarFlambagem, 2.0, 12.6),
            "2 barras longitudinais longe do canto do estribo, que segura até 2 barras a até 12,6 cm dele: ponha grampo suplementar (NBR 6118, 18.2.4)",
        ),
        (
            av(CodigoAviso::PilarTaxaMin, 0.3068, 0.4),
            "aço longitudinal de 0,3 % da seção; o mínimo é 0,4 % (NBR 6118, 17.3.5.3)",
        ),
        (
            av(CodigoAviso::PilarTaxaMax, 8.7266, 8.0),
            "aço longitudinal de 8,7 % da seção, em dobro onde há emenda; o máximo é 8 % (NBR 6118, 17.3.5.3)",
        ),
        (
            av(CodigoAviso::PilarCobrimentoSolo, 3.0, 4.5),
            "cobrimento de 3 cm no pilar junto da fundação; o mínimo é 4,5 cm (NBR 6118, Tabela 7.2, nota d)",
        ),
        (
            av(CodigoAviso::VigaEstriboMax, 1.25, 1.2),
            "estribo de Ø12,5 mm; o máximo é Ø12 mm, 1/10 da largura (NBR 6118, 18.3.3.2)",
        ),
        (
            av(CodigoAviso::VigaEstriboPasso, 18.0, 15.447),
            "estribos a cada 18 cm; o máximo é 15,4 cm (NBR 6118, 18.3.3.2)",
        ),
        (
            av(CodigoAviso::VigaPeleArea, 0.0, 2.4),
            "armadura de pele de 0 cm² por face; o mínimo é 2,4 cm² em viga com mais de 60 cm de altura (NBR 6118, 17.3.5.2.3)",
        ),
        (
            av(CodigoAviso::VigaPelePasso, 75.94, 20.0),
            "barras de pele a cada 75,9 cm; o máximo é 20 cm (NBR 6118, 17.3.5.2.3 e 18.3.5)",
        ),
        (
            av(CodigoAviso::LajeBitolaMax, 2.0, 1.875),
            "barra de Ø20 mm; o máximo é Ø18,8 mm, 1/8 da espessura (NBR 6118, 20.1)",
        ),
        (
            av(CodigoAviso::LajePassoPrincipal, 18.0, 16.0),
            "barras principais a cada 18 cm; o máximo é 16 cm (NBR 6118, 20.1)",
        ),
        (
            av(CodigoAviso::LajePassoSecundaria, 35.0, 33.0),
            "barras secundárias a cada 35 cm; o máximo é 33 cm (NBR 6118, 20.1)",
        ),
        (
            av(CodigoAviso::SapataSemGancho, 0.0, 0.0),
            "malha com pontas retas; use as pontas dobradas para cima (NBR 6118, 22.6.4.1.1)",
        ),
        (
            av(CodigoAviso::SapataGanchoCurto, 8.75, 14.375),
            "ponta dobrada da malha com 8,8 cm de altura; o mínimo é 14,4 cm (NBR 6118, 9.4.2.3 e 22.6.4.1.1)",
        ),
        (
            av(CodigoAviso::BritaCobrimento, 3.8, 3.6),
            "brita de 38 mm; o máximo é 36 mm, 1,2 vez o cobrimento (NBR 6118, 7.4.7.6)",
        ),
        (
            av(CodigoAviso::AcoFioGrosso, 12.5, 10.0),
            "CA-60 com Ø12,5 mm; o fio CA-60 vai até Ø10 mm (NBR 7480, 4.1)",
        ),
        (
            av(CodigoAviso::AcoBarraFina, 5.0, 6.3),
            "CA-50 com Ø5 mm; a barra CA-50 começa em Ø6,3 mm (NBR 7480, 4.1)",
        ),
        (
            av(CodigoAviso::CobrimentoBarra, 3.63, 4.0),
            "cobrimento de 3,6 cm até a face da barra; o mínimo é 4 cm, o diâmetro dela (NBR 6118, 7.4.7.5)",
        ),
        (
            av(CodigoAviso::TraspasseCurto, 60.0, 85.0),
            "traspasse de 60 cm; o calculado para a barra na tensão máxima é 85 cm (NBR 6118, 9.5.2.2)",
        ),
        (
            av(CodigoAviso::TraspasseBitola, 40.0, 32.0),
            "barra de Ø40 mm com mais de 12 m ficou inteira; acima de Ø32 mm não se emenda por traspasse: use luva ou solda (NBR 6118, 9.5.2)",
        ),
    ]
}

#[test]
fn texto_de_cada_codigo() {
    for (aviso, esperado) in casos_de_texto() {
        assert_eq!(aviso.texto(), esperado, "código {}", aviso.codigo.sigla());
    }
}

#[test]
fn numeros_na_fronteira() {
    let estribo =
        |valor: f64, limite: f64| av(CodigoAviso::PilarEstriboPasso, valor, limite).texto();
    assert!(estribo(15.03, 15.0).starts_with("estribos a cada 15,03 cm; o máximo é 15 cm"));
    assert!(estribo(15.004, 15.0).starts_with("estribos a cada 15,004 cm; o máximo é 15 cm"));
    assert!(estribo(15.00004, 15.0).starts_with("estribos a cada 15 cm; o máximo é 15 cm"));
    assert!(estribo(12.25, 12.0).starts_with("estribos a cada 12,3 cm; o máximo é 12 cm"));
    assert!(estribo(-0.01, 12.0).starts_with("estribos a cada 0 cm; o máximo é 12 cm"));
    let bitola = av(CodigoAviso::PilarBitolaMax, 1.253, 1.25).texto();
    assert!(bitola.starts_with("barra longitudinal de Ø12,53 mm; o máximo é Ø12,5 mm"));
    let taxa = av(CodigoAviso::PilarTaxaMin, 0.3996, 0.4).texto();
    assert!(taxa.starts_with("aço longitudinal de 0,3996 % da seção; o mínimo é 0,4 %"));
}

#[test]
fn razao_e_piores() {
    assert!(perto(
        av(CodigoAviso::PilarEstriboPasso, 15.0, 12.0).razao(),
        1.25
    ));
    assert!(perto(
        av(CodigoAviso::PilarBitolaMin, 0.8, 1.0).razao(),
        1.25
    ));
    assert!(
        av(CodigoAviso::VigaPeleArea, 0.0, 2.4)
            .razao()
            .is_infinite()
    );

    let sem_gancho = avisos_da_sapata(&DadosSapata {
        altura_bloco_cm: 30.0,
        cobrimento_cm: 5.0,
        aco: Aco::CA50,
        direcao_1: Bitola::D12_5,
        direcao_2: Bitola::D12_5,
        dobrada: false,
        arranque: None,
    });
    let reta = sem_gancho
        .iter()
        .find(|a| a.codigo == CodigoAviso::SapataSemGancho)
        .expect("malha reta");
    assert!(perto(reta.razao(), 1.0));

    let saida = piores([
        av(CodigoAviso::LajePassoPrincipal, 24.0, 20.0),
        av(CodigoAviso::LajePassoPrincipal, 30.0, 20.0),
        av(CodigoAviso::PilarParede, 120.0, 100.0),
    ]);
    assert_eq!(saida.len(), 2);
    assert_eq!(saida[0].codigo, CodigoAviso::PilarParede);
    assert_eq!(saida[1].codigo, CodigoAviso::LajePassoPrincipal);
    assert!(perto(saida[1].valor, 30.0));

    // Empate exato de razão (24/20 e 36/30 valem ambos 1,2): fica o primeiro que chegou.
    let empate = piores([
        av(CodigoAviso::LajePassoPrincipal, 24.0, 20.0),
        av(CodigoAviso::LajePassoPrincipal, 36.0, 30.0),
    ]);
    assert_eq!(empate.len(), 1);
    assert!(perto(empate[0].valor, 24.0));
}

#[test]
fn maior_vao_ordena() {
    assert!(tol::igual_relativa_teste(
        maior_vao_cm(&[50.0, 0.0, 20.0]),
        30.0
    ));
    assert!(tol::igual_relativa_teste(maior_vao_cm(&[5.0]), 0.0));
    assert!(tol::igual_relativa_teste(maior_vao_cm(&[]), 0.0));
}

fn pilar_base() -> DadosPilar {
    DadosPilar {
        largura_cm: 30.0,
        altura_cm: 40.0,
        cobrimento_cm: 3.0,
        aco: Aco::CA50,
        barra: Bitola::D12_5,
        n: 2,
        inter: 0,
        aco_estribo: Aco::CA50,
        estribo: Bitola::D6_3,
        posicoes_estribos_cm: vec![50.0, 0.0, 20.0],
        espera_cm: 0.0,
        emenda_no_pe: false,
        brita_mm: 38.0,
        sobre_sapata: false,
    }
}

fn viga_base() -> DadosViga {
    DadosViga {
        largura_cm: 20.0,
        altura_cm: 30.0,
        cobrimento_cm: 3.0,
        aco: Aco::CA50,
        inferior: Some(Barras {
            bitola: Bitola::D12_5,
            n: 3,
        }),
        superior: Some(Barras {
            bitola: Bitola::D8,
            n: 2,
        }),
        pele: None,
        aco_estribo: Aco::CA50,
        estribo: Bitola::D8,
        posicoes_estribos_cm: vec![0.0, 18.0],
        brita_mm: 19.0,
    }
}

fn direcao(bitola: Bitola, passo_cm: f64, linhas: u32) -> DirecaoDaFace {
    DirecaoDaFace {
        bitola,
        passo_cm,
        linhas_com_barra: linhas,
    }
}

fn face_base() -> DadosDaFace {
    DadosDaFace {
        espessura_cm: 15.0,
        cobrimento_cm: 3.0,
        aco: Aco::CA50,
        externa: Some(direcao(Bitola::D10, 25.0, 2)),
        interna: None,
        principal: None,
    }
}

fn sapata_base() -> DadosSapata {
    DadosSapata {
        altura_bloco_cm: 15.0,
        cobrimento_cm: 5.0,
        aco: Aco::CA50,
        direcao_1: Bitola::D12_5,
        direcao_2: Bitola::D12_5,
        dobrada: true,
        arranque: Some(DadosArranque {
            cobrimento_cm: 4.0,
            aco_estribo: Aco::CA50,
            estribo: Bitola::D6_3,
            barra: Bitola::D12_5,
        }),
    }
}

/// Que regra um campo precisa cumprir para a entrada valer.
#[derive(Clone, Copy)]
enum Regra {
    /// Medida: finita e maior que zero.
    Medida,
    /// Cobrimento: finito e não negativo.
    Cobrimento,
    /// Só precisa ser finito (espera, posições, passos).
    Finito,
}

/// Um campo a variar: nome, como gravar o valor e a regra que ele precisa cumprir.
type Campo<T> = (&'static str, fn(&mut T, f64), Regra);

/// Verdadeiro quando o valor quebra a regra do campo (então a entrada é ruim).
fn ruim(valor: f64, regra: Regra) -> bool {
    match regra {
        Regra::Medida => !(valor.is_finite() && valor > 0.0),
        Regra::Cobrimento => !(valor.is_finite() && valor >= 0.0),
        Regra::Finito => !valor.is_finite(),
    }
}

#[test]
fn entrada_ruim_nao_avisa_nem_quebra() {
    // As peças-base dão aviso: a lista vazia abaixo é do dado ruim, não de uma peça sem aviso.
    assert!(!avisos_do_pilar(&pilar_base()).is_empty());
    assert!(!avisos_da_viga(&viga_base()).is_empty());
    assert!(!avisos_da_face(&face_base()).is_empty());
    assert!(!avisos_da_sapata(&sapata_base()).is_empty());

    let valores = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -1.0];
    for valor in valores {
        let pilar: [Campo<DadosPilar>; 6] = [
            ("largura", |d, v| d.largura_cm = v, Regra::Medida),
            ("altura", |d, v| d.altura_cm = v, Regra::Medida),
            ("brita", |d, v| d.brita_mm = v, Regra::Medida),
            ("cobrimento", |d, v| d.cobrimento_cm = v, Regra::Cobrimento),
            ("espera", |d, v| d.espera_cm = v, Regra::Finito),
            (
                "posição",
                |d, v| d.posicoes_estribos_cm = vec![v, 20.0],
                Regra::Finito,
            ),
        ];
        for (nome, muda, regra) in pilar {
            let mut d = pilar_base();
            muda(&mut d, valor);
            if ruim(valor, regra) {
                let sai = avisos_do_pilar(&d);
                assert!(sai.is_empty(), "pilar, {nome} = {valor}: {sai:?}");
            }
        }

        let viga: [Campo<DadosViga>; 5] = [
            ("largura", |d, v| d.largura_cm = v, Regra::Medida),
            ("altura", |d, v| d.altura_cm = v, Regra::Medida),
            ("brita", |d, v| d.brita_mm = v, Regra::Medida),
            ("cobrimento", |d, v| d.cobrimento_cm = v, Regra::Cobrimento),
            (
                "posição",
                |d, v| d.posicoes_estribos_cm = vec![v, 18.0],
                Regra::Finito,
            ),
        ];
        for (nome, muda, regra) in viga {
            let mut d = viga_base();
            muda(&mut d, valor);
            if ruim(valor, regra) {
                let sai = avisos_da_viga(&d);
                assert!(sai.is_empty(), "viga, {nome} = {valor}: {sai:?}");
            }
        }

        let face: [Campo<DadosDaFace>; 3] = [
            ("espessura", |d, v| d.espessura_cm = v, Regra::Medida),
            ("cobrimento", |d, v| d.cobrimento_cm = v, Regra::Cobrimento),
            (
                "passo",
                |d, v| {
                    if let Some(ext) = d.externa.as_mut() {
                        ext.passo_cm = v;
                    }
                },
                Regra::Finito,
            ),
        ];
        for (nome, muda, regra) in face {
            let mut d = face_base();
            muda(&mut d, valor);
            if ruim(valor, regra) {
                let sai = avisos_da_face(&d);
                assert!(sai.is_empty(), "face, {nome} = {valor}: {sai:?}");
            }
        }

        let sapata: [Campo<DadosSapata>; 3] = [
            ("altura", |d, v| d.altura_bloco_cm = v, Regra::Medida),
            ("cobrimento", |d, v| d.cobrimento_cm = v, Regra::Cobrimento),
            (
                "arranque",
                |d, v| {
                    if let Some(arr) = d.arranque.as_mut() {
                        arr.cobrimento_cm = v;
                    }
                },
                Regra::Cobrimento,
            ),
        ];
        for (nome, muda, regra) in sapata {
            let mut d = sapata_base();
            muda(&mut d, valor);
            if ruim(valor, regra) {
                let sai = avisos_da_sapata(&d);
                assert!(sai.is_empty(), "sapata, {nome} = {valor}: {sai:?}");
            }
        }
    }
}

#[test]
fn pilar_30x40_brita_38_e_passo_30() {
    let avisos = avisos_do_pilar(&pilar_base());
    let codigos: Vec<CodigoAviso> = avisos.iter().map(|a| a.codigo).collect();
    assert_eq!(
        codigos,
        vec![CodigoAviso::PilarEstriboPasso, CodigoAviso::BritaCobrimento]
    );
    let (passo, brita) = (avisos[0], avisos[1]);
    assert!(tol::igual_relativa_teste(passo.valor, 30.0));
    assert!(tol::igual_relativa_teste(passo.limite, 15.0));
    assert!(tol::igual_relativa_teste(brita.valor, 3.8));
    assert!(tol::igual_relativa_teste(brita.limite, 3.6));
}

#[test]
fn texto_do_aco_igual_ao_do_catalogo() {
    for bitola in Bitola::TODAS {
        for aco in [Aco::CA50, Aco::CA60] {
            let face = DadosDaFace {
                espessura_cm: 30.0,
                cobrimento_cm: 2.0,
                aco,
                externa: Some(direcao(bitola, 10.0, 1)),
                interna: None,
                principal: None,
            };
            let do_aco: Vec<String> = avisos_da_face(&face)
                .iter()
                .filter(|a| {
                    matches!(
                        a.codigo,
                        CodigoAviso::AcoFioGrosso | CodigoAviso::AcoBarraFina
                    )
                })
                .map(Aviso::texto)
                .collect();
            match aviso_aco_bitola(aco, bitola) {
                Some(texto) => assert_eq!(do_aco, vec![texto], "{aco} Ø{bitola}"),
                None => assert!(do_aco.is_empty(), "{aco} Ø{bitola}: {do_aco:?}"),
            }
        }
    }
}

#[test]
fn nenhum_texto_traz_trecho_do_roteiro() {
    const PROIBIDOS: [&str; 14] = [
        "armado:",
        "armada:",
        "rearmado:",
        "rearmada:",
        "ainda não tem",
        "não se lê",
        "o objeto clicado",
        "nada mudou",
        "venceu",
        "é interno",
        "recusou",
        "não cabe",
        "não tem armação",
        "sem barras",
    ];
    for (aviso, _) in casos_de_texto() {
        let texto = aviso.texto();
        for proibido in PROIBIDOS {
            assert!(
                !texto.contains(proibido),
                "{}: «{texto}» traz «{proibido}»",
                aviso.codigo.sigla()
            );
        }
    }
}

#[test]
fn siglas_e_ordem() {
    let tabela = [
        CodigoAviso::PilarParede,
        CodigoAviso::PilarBitolaMin,
        CodigoAviso::PilarBitolaMax,
        CodigoAviso::PilarEstriboMin,
        CodigoAviso::PilarEstriboPasso,
        CodigoAviso::VaoMin,
        CodigoAviso::PilarEspacamentoMax,
        CodigoAviso::PilarFlambagem,
        CodigoAviso::PilarTaxaMin,
        CodigoAviso::PilarTaxaMax,
        CodigoAviso::PilarCobrimentoSolo,
        CodigoAviso::VigaEstriboMax,
        CodigoAviso::VigaEstriboPasso,
        CodigoAviso::VigaPeleArea,
        CodigoAviso::VigaPelePasso,
        CodigoAviso::LajeBitolaMax,
        CodigoAviso::LajePassoPrincipal,
        CodigoAviso::LajePassoSecundaria,
        CodigoAviso::SapataSemGancho,
        CodigoAviso::SapataGanchoCurto,
        CodigoAviso::BritaCobrimento,
        CodigoAviso::AcoFioGrosso,
        CodigoAviso::AcoBarraFina,
        CodigoAviso::CobrimentoBarra,
        CodigoAviso::TraspasseCurto,
        CodigoAviso::TraspasseBitola,
    ];
    let siglas: Vec<&str> = tabela.iter().map(|c| c.sigla()).collect();
    assert_eq!(
        siglas,
        vec![
            "PIL_PAREDE",
            "PIL_BITOLA_MIN",
            "PIL_BITOLA_MAX",
            "PIL_ESTRIBO_MIN",
            "PIL_ESTRIBO_PASSO",
            "VAO_MIN",
            "PIL_ESP_MAX",
            "PIL_FLAMBAGEM",
            "PIL_TAXA_MIN",
            "PIL_TAXA_MAX",
            "PIL_COB_SOLO",
            "VIG_ESTRIBO_MAX",
            "VIG_ESTRIBO_PASSO",
            "VIG_PELE_AREA",
            "VIG_PELE_PASSO",
            "LAJ_BITOLA_MAX",
            "LAJ_PASSO_PRINCIPAL",
            "LAJ_PASSO_SECUNDARIA",
            "SAP_SEM_GANCHO",
            "SAP_GANCHO_CURTO",
            "BRITA_COB",
            "ACO_FIO_GROSSO",
            "ACO_BARRA_FINA",
            "COB_BARRA",
            "TRASPASSE_CURTO",
            "TRASPASSE_BITOLA",
        ]
    );
    // Na ordem do enum (Ord deriva da ordem das variantes) e sem repetição.
    let mut ordenados = tabela;
    ordenados.sort();
    assert_eq!(ordenados, tabela);
    let mut unicos = siglas.clone();
    unicos.sort_unstable();
    unicos.dedup();
    assert_eq!(unicos.len(), 26);
}

#[test]
fn principal_explicita_e_sem_principal_na_face() {
    // Duas direções com mais de uma linha: a principal informada vale, e a outra só é olhada se
    // passa do limite da principal (aqui 20 cm, por 2h com h = 15 cm e Ø10); aí avisa se passa de 33.
    let com = |principal: Option<Camada>| DadosDaFace {
        espessura_cm: 15.0,
        cobrimento_cm: 2.0,
        aco: Aco::CA50,
        externa: Some(direcao(Bitola::D10, 18.0, 2)),
        interna: Some(direcao(Bitola::D10, 35.0, 2)),
        principal,
    };
    let com_externa = avisos_da_face(&com(Some(Camada::Externa)));
    let codigos: Vec<CodigoAviso> = com_externa.iter().map(|a| a.codigo).collect();
    assert_eq!(codigos, vec![CodigoAviso::LajePassoSecundaria]);
    assert!(tol::igual_relativa_teste(com_externa[0].valor, 35.0));

    // Sem principal, a de 18 cm cumpre melhor (18/20 < 35/20): ela vira a principal, e a de 35 cm
    // é a secundária que passa de 33 cm.
    let sem = avisos_da_face(&com(None));
    let codigos: Vec<CodigoAviso> = sem.iter().map(|a| a.codigo).collect();
    assert_eq!(codigos, vec![CodigoAviso::LajePassoSecundaria]);
    assert!(tol::igual_relativa_teste(sem[0].valor, 35.0));
}

#[test]
fn razao_de_cada_codigo_pelo_lado_certo() {
    // Mínimos: limite / valor; os outros: valor / limite. Todo exemplo passa do limite: razão > 1.
    // Fora: a malha reta (sem número) e a flambagem (contagem de barras sobre alcance em cm).
    let fora = [CodigoAviso::SapataSemGancho, CodigoAviso::PilarFlambagem];
    for (aviso, _) in casos_de_texto() {
        if !fora.contains(&aviso.codigo) {
            assert!(aviso.razao() > 1.0, "{}", aviso.codigo.sigla());
        }
    }
}

#[test]
fn contagens_enormes_e_n_menor_que_2() {
    let base = avisos_do_pilar(&pilar_base());
    for n in [0, 1] {
        let mut d = pilar_base();
        d.n = n;
        assert_eq!(avisos_do_pilar(&d), base);
    }
    let mut d = pilar_base();
    (d.n, d.inter) = (u32::MAX, u32::MAX);
    let soltas = avisos_do_pilar(&d)
        .into_iter()
        .find(|a| a.codigo == CodigoAviso::PilarFlambagem)
        .expect("flambagem");
    let esperado = 2.0 * (f64::from(u32::MAX) - 2.0) + 2.0 * f64::from(u32::MAX);
    assert!(tol::igual_relativa_teste(soltas.valor, esperado));
}

#[test]
fn face_so_com_a_camada_de_dentro() {
    let mut d = face_base();
    d.cobrimento_cm = 1.0;
    d.externa = None;
    d.interna = Some(direcao(Bitola::D12_5, 15.0, 5));
    let avisos = avisos_da_face(&d);
    assert_eq!(avisos.len(), 1);
    assert_eq!(avisos[0].codigo, CodigoAviso::CobrimentoBarra);
    assert!(tol::igual_relativa_teste(avisos[0].valor, 1.0));
    d.interna = Some(direcao(Bitola::D12_5, f64::NAN, 5));
    assert!(avisos_da_face(&d).is_empty());
}

#[test]
fn excecao_do_estribo_usa_o_fyk_e_a_folga() {
    let tem = |aco: Aco, passo: f64| {
        let mut d = pilar_base();
        (d.largura_cm, d.altura_cm) = (50.0, 50.0);
        (d.aco, d.aco_estribo, d.barra) = (aco, aco, Bitola::D32);
        d.posicoes_estribos_cm = vec![0.0, passo];
        avisos_do_pilar(&d)
            .iter()
            .any(|a| a.codigo == CodigoAviso::PilarEstriboMin)
    };
    // 90 000 x (6,3² / 32) / fyk: 22,326 cm no CA-50 e 18,605 cm no CA-60.
    assert!(!tem(Aco::CA50, 22.34) && tem(Aco::CA50, 22.35));
    assert!(!tem(Aco::CA60, 18.62) && tem(Aco::CA60, 18.63));
}

#[test]
fn folgas_da_pele_e_da_taxa() {
    let tem = |avisos: Vec<Aviso>, codigo| avisos.iter().any(|a| a.codigo == codigo);
    let mut v = viga_base();
    v.altura_cm = 60.02;
    assert!(!tem(avisos_da_viga(&v), CodigoAviso::VigaPeleArea));
    v.altura_cm = 60.03;
    assert!(tem(avisos_da_viga(&v), CodigoAviso::VigaPeleArea));
    // Altura que dá a taxa de 0,4 % a menos de 5e-10 (dentro da folga) e de 2e-9 (fora).
    let com_taxa = |fator: f64| {
        let mut d = pilar_base();
        let area = 4.0 * std::f64::consts::PI * 1.25 * 1.25 / 4.0;
        d.altura_cm = area * 100.0 / (0.4 * fator * d.largura_cm);
        avisos_do_pilar(&d)
    };
    assert!(!tem(com_taxa(1.0 - 5e-10), CodigoAviso::PilarTaxaMin));
    assert!(tem(com_taxa(1.0 - 2e-9), CodigoAviso::PilarTaxaMin));
}

#[test]
fn cobrimento_zero_vale() {
    let mut d = pilar_base();
    d.cobrimento_cm = 0.0;
    assert!(!avisos_do_pilar(&d).is_empty());
}

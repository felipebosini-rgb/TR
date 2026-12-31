use super::*;
use crate::armar_dwg::OrigemPeca;
use crate::prancha_familia::{ARMADURA, indice_da_folha, nome_da_folha};
use crate::teste_host::FakeHost;
use ocs_plugin_api::host::{XRecordEntry, XRecordValue};

fn obra() -> SeloObra {
    SeloObra {
        cliente: "Cliente de teste".into(),
        obra: "Obra de teste".into(),
        projeto: "Projeto de teste".into(),
        responsavel: "Responsável de teste".into(),
        registro: "REG-TESTE".into(),
        projetista: "Projetista de teste".into(),
        visto: "Visto de teste".into(),
        desenhista: "Desenhista de teste".into(),
    }
}

fn revisao(n: &str) -> Revisao {
    Revisao {
        numero: n.into(),
        data: "01/12/2026".into(),
        descricao: "Emissão".into(),
        autor: "Autor de teste".into(),
    }
}

fn registro_exemplo() -> RegistroPranchas {
    RegistroPranchas {
        obra: obra(),
        pranchas: vec![
            PranchaGravada {
                nome: "ARM-01".into(),
                formato: FormatoFolha::A1,
                cortes: vec!["A".into(), "B".into()],
                avulsas: true,
                titulo: "Pilar P1".into(),
                desenho: "AAA.PB.DG-000_R00".into(),
                data: "24/12/2026".into(),
                observacoes: "Sem observação".into(),
                revisoes: vec![revisao("R0"), revisao("R1")],
                peca: None,
            },
            PranchaGravada {
                nome: "Vigas".into(),
                formato: FormatoFolha::A3,
                cortes: vec!["C".into()],
                avulsas: false,
                titulo: "Vigas V1".into(),
                desenho: String::new(),
                data: String::new(),
                observacoes: String::new(),
                revisoes: Vec::new(),
                peca: None,
            },
        ],
    }
}

/// Entradas do XRecord: esquema 1 e as linhas dadas.
fn xrec(linhas: &[&str]) -> Vec<XRecordEntry> {
    let mut v = vec![XRecordEntry::int16(70, 1)];
    v.extend(linhas.iter().map(|l| XRecordEntry::string(1, *l)));
    v
}

const S_OK: &str = "S|c|o|p|r|reg|pj|v|d";

fn erro(entradas: &[XRecordEntry]) -> String {
    entradas_para_registro(entradas).expect_err("deveria recusar")
}

#[test]
fn ida_e_volta_igual_com_pipe_e_quebra_limpos() {
    let r = registro_exemplo();
    let lido = entradas_para_registro(&registro_para_entradas(&r)).expect("lê");
    assert_eq!(lido, r);
}

#[test]
fn ida_e_volta_troca_pipe_por_barra_e_quebra_por_espaco() {
    let mut r = registro_exemplo();
    r.pranchas[1].titulo = "Viga | laje\nnova".into();
    r.pranchas[0].observacoes = "linha um\r\nlinha dois | fim".into();
    let lido = entradas_para_registro(&registro_para_entradas(&r)).expect("lê");
    let mut esperado = r.clone();
    esperado.pranchas[1].titulo = "Viga / laje nova".into();
    esperado.pranchas[0].observacoes = "linha um  linha dois / fim".into();
    assert_eq!(lido, esperado);
}

#[test]
fn leitura_recusa_esquema_diferente_com_a_versao() {
    let mut entradas = xrec(&[S_OK]);
    entradas[0] = XRecordEntry::int16(70, 2);
    let motivo = erro(&entradas);
    assert!(motivo.contains("esquema de pranchas 2"), "{motivo}");
}

#[test]
fn leitura_recusa_linha_com_campo_a_menos_com_o_numero() {
    let motivo = erro(&xrec(&[S_OK, "P|A|A1|S|titulo|desenho|data"]));
    assert!(motivo.contains("linha 3"), "{motivo}");
    assert!(motivo.contains("P com 6 campos"), "{motivo}");
}

#[test]
fn leitura_recusa_campo_a_mais() {
    let motivo = erro(&xrec(&[S_OK, "P|A|A1|S|t|d|dt|obs|extra"]));
    assert!(motivo.contains("linha 3"), "{motivo}");
}

#[test]
fn leitura_recusa_c_antes_do_primeiro_p() {
    let motivo = erro(&xrec(&[S_OK, "C|A"]));
    assert!(motivo.contains("linha 3"), "{motivo}");
    assert!(motivo.contains("antes do primeiro P"), "{motivo}");
}

#[test]
fn leitura_recusa_formato_a4_e_tipo_desconhecido() {
    let motivo = erro(&xrec(&[S_OK, "P|A|A4|S|t|d|dt|obs"]));
    assert!(
        motivo.contains("linha 3") && motivo.contains("A4"),
        "{motivo}"
    );
    let motivo = erro(&xrec(&[S_OK, "X|algo"]));
    assert!(
        motivo.contains("linha 3") && motivo.contains("«X»"),
        "{motivo}"
    );
}

#[test]
fn leitura_recusa_sem_linha_da_obra() {
    let motivo = erro(&xrec(&["P|A|A1|S|t|d|dt|obs"]));
    assert!(motivo.contains("sem a linha da obra"), "{motivo}");
}

#[test]
fn leitura_recusa_sem_esquema_e_vazio() {
    assert!(entradas_para_registro(&[]).is_err());
    let sem_esquema = vec![XRecordEntry::string(1, S_OK)];
    assert!(entradas_para_registro(&sem_esquema).is_err());
}

#[test]
fn slug_e_nome_da_folha() {
    assert_eq!(slug("Pilar 1 / viga"), "PILAR-1-VIGA");
    assert_eq!(slug("Seção Ç"), "SECAO-C");
    assert_eq!(slug("A"), "A");
    assert_eq!(slug("A-01"), "A-01");
    assert_eq!(slug("  --  "), "");
    assert_eq!(nome_da_folha(&ARMADURA, "ARM-01", 0), "TRS-ARM-ARM-01-01");
    assert_eq!(nome_da_folha(&ARMADURA, "A", 99), "TRS-ARM-A-100");
}

#[test]
fn indice_da_folha_faz_a_volta_e_recusa_o_resto() {
    assert_eq!(
        indice_da_folha(&ARMADURA, "ARM-01", "TRS-ARM-ARM-01-01"),
        Some(0)
    );
    assert_eq!(indice_da_folha(&ARMADURA, "A", "TRS-ARM-A-01-01"), None);
    assert_eq!(
        indice_da_folha(&ARMADURA, "A-01", "TRS-ARM-A-01-01"),
        Some(0)
    );
    assert_eq!(indice_da_folha(&ARMADURA, "A", "TRS-ARM-A-+7"), None);
    assert_eq!(indice_da_folha(&ARMADURA, "A", "TRS-ARM-A-7"), None);
    assert_eq!(indice_da_folha(&ARMADURA, "A", "trs-arm-a-02"), Some(1));
    assert_eq!(indice_da_folha(&ARMADURA, "A", "TRS-ARM-A-00"), None);
    assert_eq!(indice_da_folha(&ARMADURA, "A", "TRS-ARM-A-"), None);
    assert_eq!(indice_da_folha(&ARMADURA, "A", "TRS-ARM-B-01"), None);
}

#[test]
fn indice_da_folha_so_aceita_o_nome_que_a_folha_recebe() {
    // Sem zero à esquerda, o nome não é o da folha: `nome_da_folha` gera `TRS-ARM-P1-01`, não `-1` nem `-001`.
    assert_eq!(indice_da_folha(&ARMADURA, "P1", "TRS-ARM-P1-01"), Some(0));
    assert_eq!(indice_da_folha(&ARMADURA, "P1", "tr-arm-p1-01"), None);
    assert_eq!(indice_da_folha(&ARMADURA, "P1", "trs-arm-p1-01"), Some(0));
    assert_eq!(indice_da_folha(&ARMADURA, "P1", "TRS-ARM-P1-1"), None);
    assert_eq!(indice_da_folha(&ARMADURA, "P1", "TRS-ARM-P1-001"), None);
    assert_eq!(indice_da_folha(&ARMADURA, "P1", "TRS-ARM-P1-100"), Some(99));
}

#[test]
fn nome_valido_aceita_e_recusa() {
    assert_eq!(nome_valido("  Pilar 1  "), Ok("Pilar 1".to_owned()));
    assert!(nome_valido("").is_err());
    assert!(nome_valido("   ").is_err());
    assert!(nome_valido("a|b").is_err());
    assert!(nome_valido("a\nb").is_err());
    assert!(nome_valido("Todas").is_err());
    assert!(nome_valido(" TODAS ").is_err());
    assert!(nome_valido("---").is_err());
}

#[test]
fn ler_e_gravar_no_host() {
    let mut host = FakeHost::default();
    assert_eq!(
        ler_registro(&host).expect("vazio"),
        RegistroPranchas::default()
    );
    gravar_registro(&mut host, &registro_exemplo()).expect("grava");
    assert_eq!(ler_registro(&host).expect("lê"), registro_exemplo());
    gravar_registro(&mut host, &RegistroPranchas::default()).expect("regrava");
    assert_eq!(
        ler_registro(&host).expect("lê"),
        RegistroPranchas::default()
    );
}

#[test]
fn ler_do_host_com_registro_ilegivel_recusa_em_vez_de_virar_vazio() {
    let mut host = FakeHost::default();
    host.create_xrecord(
        DICIONARIO,
        NOME_PRANCHAS,
        vec![XRecordEntry::string(1, "lixo")],
    )
    .expect("grava lixo");
    assert!(ler_registro(&host).is_err());
}

#[test]
fn nome_comprido_demais_e_recusado_a_partir_de_61_letras() {
    assert!(nome_valido(&"A".repeat(60)).is_ok());
    let e = nome_valido(&"A".repeat(61)).expect_err("61 letras");
    assert_eq!(e, "nome comprido demais (até 60 letras)");
}

fn peca_bim(id: &str, armacao: u32) -> PecaDaPrancha {
    PecaDaPrancha {
        armacao,
        origem: OrigemPeca::Bim(id.into()),
        nome: String::new(),
        forma: String::new(),
    }
}

#[test]
fn peca_com_b_e_id_com_dois_pontos_vai_e_volta() {
    let mut r = registro_exemplo();
    r.pranchas[0].peca = Some(peca_bim("ID:COM:DOIS", 7));
    let entradas = registro_para_entradas(&r);
    let texto: Vec<String> = entradas
        .iter()
        .filter_map(|e| match &e.value {
            XRecordValue::String(s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    let pos = texto
        .iter()
        .position(|l| l.starts_with("E|"))
        .expect("linha E");
    assert_eq!(texto[pos], "E|7|B:ID:COM:DOIS||");
    assert!(
        texto[pos - 1].starts_with("P|"),
        "a linha E vem logo depois do P"
    );
    assert!(texto[pos + 1].starts_with("C|"), "e antes do primeiro C");
    assert_eq!(entradas_para_registro(&entradas).expect("lê"), r);
}

#[test]
fn peca_ifc_vai_e_volta_pelo_numero_e_pelo_texto() {
    let mut r = registro_exemplo();
    r.pranchas[1].peca = Some(PecaDaPrancha {
        armacao: 3,
        origem: OrigemPeca::Ifc("#12.0".into()),
        nome: "Pilar 1:12".into(),
        forma: "1.0 2.0 3.0 4.0 5.0 6.0 7.0 8.0 9.0 10.0 11.0 12.0 13.0 14.0".into(),
    });
    let entradas = registro_para_entradas(&r);
    assert!(
        entradas
            .iter()
            .any(|e| matches!(&e.value, XRecordValue::String(s) if s == "E|3|I:#12.0|Pilar 1:12|1.0 2.0 3.0 4.0 5.0 6.0 7.0 8.0 9.0 10.0 11.0 12.0 13.0 14.0"))
    );
    assert_eq!(entradas_para_registro(&entradas).expect("lê"), r);
}

#[test]
fn prancha_sem_peca_grava_as_linhas_de_hoje() {
    let r = registro_exemplo();
    let texto: Vec<String> = registro_para_entradas(&r)
        .iter()
        .filter_map(|e| match &e.value {
            XRecordValue::String(s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    assert!(texto.iter().all(|l| !l.starts_with("E|")));
    assert_eq!(
        texto[0],
        "S|Cliente de teste|Obra de teste|Projeto de teste|Responsável de teste|REG-TESTE|Projetista de teste|Visto de teste|Desenhista de teste"
    );
    assert_eq!(
        texto[1],
        "P|ARM-01|A1|S|Pilar P1|AAA.PB.DG-000_R00|24/12/2026|Sem observação"
    );
    assert_eq!(texto[2], "C|A");
    assert_eq!(texto[3], "C|B");
    assert_eq!(texto[4], "R|R0|01/12/2026|Emissão|Autor de teste");
}

#[test]
fn formato_a2_vai_e_volta() {
    let mut r = registro_exemplo();
    r.pranchas[1].formato = FormatoFolha::A2;
    let entradas = registro_para_entradas(&r);
    assert!(
        entradas
            .iter()
            .any(|e| matches!(&e.value, XRecordValue::String(s) if s.starts_with("P|Vigas|A2|")))
    );
    assert_eq!(entradas_para_registro(&entradas).expect("lê"), r);
}

#[test]
fn leitura_recusa_cada_erro_da_linha_e() {
    let antes_do_p = erro(&xrec(&[S_OK, "E|1|B:x||"]));
    assert!(
        antes_do_p.contains("linha 3") && antes_do_p.contains("E antes do primeiro P"),
        "{antes_do_p}"
    );
    let duas = erro(&xrec(&[
        S_OK,
        "P|A|A1|N|t|d|dt|obs",
        "E|1|B:x||",
        "E|2|B:y||",
    ]));
    assert!(
        duas.contains("linha 5") && duas.contains("segunda linha E"),
        "{duas}"
    );
    let depois_de_c = erro(&xrec(&[S_OK, "P|A|A1|N|t|d|dt|obs", "C|A", "E|1|B:x||"]));
    assert!(
        depois_de_c.contains("linha 5") && depois_de_c.contains("depois de um C ou R"),
        "{depois_de_c}"
    );
    let depois_de_r = erro(&xrec(&[
        S_OK,
        "P|A|A1|N|t|d|dt|obs",
        "R|1|d|x|a",
        "E|1|B:x||",
    ]));
    assert!(depois_de_r.contains("depois de um C ou R"), "{depois_de_r}");
    let campos = erro(&xrec(&[S_OK, "P|A|A1|N|t|d|dt|obs", "E|1"]));
    assert!(
        campos.contains("linha 4") && campos.contains("E com 1 campos (esperado 4)"),
        "{campos}"
    );
    let id = erro(&xrec(&[S_OK, "P|A|A1|N|t|d|dt|obs", "E|x|B:a||"]));
    assert!(id.contains("armação «x» não é número"), "{id}");
    let origem = erro(&xrec(&[S_OK, "P|A|A1|N|t|d|dt|obs", "E|1|Z:a||"]));
    assert!(origem.contains("origem desconhecida «Z»"), "{origem}");
    let sem_dois = erro(&xrec(&[S_OK, "P|A|A1|N|t|d|dt|obs", "E|1|Bx||"]));
    assert!(sem_dois.contains("origem sem «:»"), "{sem_dois}");
    let vazia = erro(&xrec(&[S_OK, "P|A|A1|N|t|d|dt|obs", "E|1|B:||"]));
    assert!(vazia.contains("origem sem texto"), "{vazia}");
    let forma = erro(&xrec(&[S_OK, "P|A|A1|N|t|d|dt|obs", "E|1|I:x|Pilar|1 2"]));
    assert!(forma.contains("forma da peça não se lê"), "{forma}");
}

#[test]
fn leitura_com_e_e_formato_novo_so_as_mensagens_pedidas() {
    let motivo = erro(&xrec(&[S_OK, "P|A|A4|S|t|d|dt|obs"]));
    assert!(motivo.contains("(A1, A2 ou A3)"), "{motivo}");
    let ok =
        entradas_para_registro(&xrec(&[S_OK, "P|A|A2|N|t|d|dt|obs", "E|5|B:P1||"])).expect("lê");
    assert_eq!(ok.pranchas[0].formato, FormatoFolha::A2);
    assert_eq!(ok.pranchas[0].peca, Some(peca_bim("P1", 5)));
}

#[test]
fn maior_armacao_citada_sem_xrecord_e_zero() {
    assert_eq!(maior_armacao_citada(&FakeHost::default()), 0);
}

#[test]
fn maior_armacao_citada_pega_o_maior_e_ignora_a_linha_que_nao_se_le() {
    let mut host = FakeHost::default();
    host.xrecords.insert(
        NOME_PRANCHAS.to_owned(),
        vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, "S|a|b|c|d|e|f|g|h"),
            XRecordEntry::string(1, "P|P1|A1|N|t|d|data|obs"),
            XRecordEntry::string(1, "E|7|B:P1||"),
            XRecordEntry::string(1, "E|x|B:P2||"),
            XRecordEntry::string(1, "P|P2|A1|N|t|d|data|obs"),
            XRecordEntry::string(1, "E|12|I:#9.0|Pilar P1:9|"),
            XRecordEntry::string(1, "E|30|B:P3|"),
            XRecordEntry::string(2, "E|99|B:P4||"),
        ],
    );
    // 30 não conta (quatro campos, a linha não se lê); 99 não conta (código 2); x não é número.
    assert_eq!(maior_armacao_citada(&host), 12);
    assert!(
        ler_registro(&host).is_err(),
        "o registro tem linhas que não se leem"
    );
}

#[test]
fn maior_armacao_citada_vale_com_o_registro_que_nao_se_le_inteiro() {
    let mut host = FakeHost::default();
    host.xrecords.insert(
        NOME_PRANCHAS.to_owned(),
        vec![
            XRecordEntry::int16(70, 1),
            // Sem a linha S e com um C antes do primeiro P: o registro não se lê, mas a conta vale.
            XRecordEntry::string(1, "C|P1 seção"),
            XRecordEntry::string(1, "P|P1|A1|N|t|d|data|obs"),
            XRecordEntry::string(1, "E|41|B:P1||"),
            XRecordEntry::string(1, "Z|1|2"),
        ],
    );
    assert!(
        ler_registro(&host).is_err(),
        "o cenário pede um registro que não se lê"
    );
    assert_eq!(maior_armacao_citada(&host), 41);
}

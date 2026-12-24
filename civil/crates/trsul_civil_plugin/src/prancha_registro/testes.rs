use super::*;
use crate::teste_host::FakeHost;
use ocs_plugin_api::host::XRecordEntry;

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
fn leitura_recusa_formato_a2_e_tipo_desconhecido() {
    let motivo = erro(&xrec(&[S_OK, "P|A|A2|S|t|d|dt|obs"]));
    assert!(
        motivo.contains("linha 3") && motivo.contains("A2"),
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
    assert_eq!(nome_da_folha("ARM-01", 0), "TRS-ARM-ARM-01-01");
    assert_eq!(nome_da_folha("A", 99), "TRS-ARM-A-100");
}

#[test]
fn indice_da_folha_faz_a_volta_e_recusa_o_resto() {
    assert_eq!(indice_da_folha("ARM-01", "TRS-ARM-ARM-01-01"), Some(0));
    assert_eq!(indice_da_folha("A", "TRS-ARM-A-01-01"), None);
    assert_eq!(indice_da_folha("A-01", "TRS-ARM-A-01-01"), Some(0));
    assert_eq!(indice_da_folha("A", "TRS-ARM-A-+7"), None);
    assert_eq!(indice_da_folha("A", "TRS-ARM-A-7"), None);
    assert_eq!(indice_da_folha("A", "trs-arm-a-02"), Some(1));
    assert_eq!(indice_da_folha("A", "TRS-ARM-A-00"), None);
    assert_eq!(indice_da_folha("A", "TRS-ARM-A-"), None);
    assert_eq!(indice_da_folha("A", "TRS-ARM-B-01"), None);
}

#[test]
fn indice_da_folha_so_aceita_o_nome_que_a_folha_recebe() {
    // Sem zero à esquerda, o nome não é o da folha: `nome_da_folha` gera `TRS-ARM-P1-01`, não `-1` nem `-001`.
    assert_eq!(indice_da_folha("P1", "TRS-ARM-P1-01"), Some(0));
    assert_eq!(indice_da_folha("P1", "tr-arm-p1-01"), None);
    assert_eq!(indice_da_folha("P1", "trs-arm-p1-01"), Some(0));
    assert_eq!(indice_da_folha("P1", "TRS-ARM-P1-1"), None);
    assert_eq!(indice_da_folha("P1", "TRS-ARM-P1-001"), None);
    assert_eq!(indice_da_folha("P1", "TRS-ARM-P1-100"), Some(99));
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

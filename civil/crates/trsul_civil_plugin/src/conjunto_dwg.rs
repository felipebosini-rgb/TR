//! Registro dos conjuntos modelados do desenho (Etapa 6B, Parte 3B1): XRecord `ARMADURA_CONJUNTOS` no
//! dicionário `TRSUL_CIVIL` (esquema 1, uma linha `H|` e uma `J|` por conjunto) e o carimbo `CONJUNTO` de
//! cada barra de conjunto no desenho.
//!
//! A lista do Revit (`ARMADURAS`) não muda. Os conjuntos ficam à parte, e os comandos que leem a lista usam
//! [`ler_lista_completa`], que compõe as duas coisas com a biblioteca (`RegistroConjuntos::compor`).

use std::collections::HashMap;

use aco_lista::ListaDeFerros;
use aco_lista::conjunto::RegistroConjuntos;
use ocs_plugin_api::host::{
    EntityType, ExtendedDataRecord, Handle, HostApi, XDataValue, XRecordEntry, XRecordValue,
};

use crate::armaduras::{self, NOME_XRECORD};
use crate::canal_escrita::APP_XDATA;
use crate::projeto_dwg::DICIONARIO;

/// Nome do XRecord do registro de conjuntos.
pub(crate) const NOME_CONJUNTOS: &str = "ARMADURA_CONJUNTOS";
/// Linhas de aviso da contagem de barras (inclui a linha «e mais x», se houver).
pub(crate) const LINHAS_AVISO: usize = 10;
/// Esquema do XRecord (código 70 da primeira entrada).
const VERSAO_ESQUEMA: i16 = 1;
/// Classe do carimbo XDATA de cada barra de conjunto.
pub(crate) const CLASSE_CONJUNTO: &str = "CONJUNTO";
/// Versão do carimbo XDATA.
const VERSAO_CARIMBO: i16 = 1;
/// Passo do eixo de cada barra, em graus (o mesmo do `TRS_BARRA`).
pub(crate) const PASSO_GRAUS: f64 = 10.0;
/// Barras por lote ao criar ou apagar entidades.
const LOTE: usize = 5000;

/// Mensagem de registro ilegível, com o motivo entre parênteses.
fn ilegivel(motivo: &str) -> String {
    format!("registro de conjuntos ilegível ({motivo})")
}

/// Registro de conjuntos do desenho. Sem o XRecord, é o registro vazio.
pub(crate) fn ler_registro(host: &dyn HostApi) -> Result<RegistroConjuntos, String> {
    let entradas = match host.read_xrecord(DICIONARIO, NOME_CONJUNTOS) {
        Err(_) => return Ok(RegistroConjuntos::default()),
        Ok(entradas) => entradas,
    };
    let Some(primeira) = entradas.first() else {
        return Err(ilegivel("XRecord vazio"));
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(VERSAO_ESQUEMA)) => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!(
                "esquema de conjuntos {v} desconhecido (esperado {VERSAO_ESQUEMA})"
            ));
        }
        _ => return Err(ilegivel("sem esquema (código 70)")),
    }
    let mut linhas = Vec::with_capacity(entradas.len().saturating_sub(1));
    for entrada in entradas.iter().skip(1) {
        match &entrada.value {
            XRecordValue::String(linha) => linhas.push(linha.clone()),
            _ => return Err(ilegivel("entrada que não é texto")),
        }
    }
    RegistroConjuntos::de_linhas(&linhas).map_err(|erro| ilegivel(&erro.to_string()))
}

/// Grava o registro de conjuntos (cria o XRecord ou atualiza o que existe).
pub(crate) fn gravar_registro(host: &mut dyn HostApi, r: &RegistroConjuntos) -> Result<(), String> {
    let mut entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA)];
    entradas.extend(
        r.para_linhas()
            .into_iter()
            .map(|linha| XRecordEntry::string(1, linha)),
    );
    let gravado = if host.read_xrecord(DICIONARIO, NOME_CONJUNTOS).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_CONJUNTOS, entradas)
    } else {
        host.create_xrecord(DICIONARIO, NOME_CONJUNTOS, entradas)
    };
    gravado
        .map(|_| ())
        .map_err(|e| format!("não gravou o registro de conjuntos: {e}"))
}

/// Lista do XRecord `ARMADURAS`: `None` quando ele não existe; erro se existe e não se lê.
pub(crate) fn lista_do_desenho(host: &dyn HostApi) -> Result<Option<ListaDeFerros>, String> {
    match host.read_xrecord(DICIONARIO, NOME_XRECORD) {
        Err(_) => Ok(None),
        Ok(entradas) => armaduras::entradas_para_lista(&entradas).map(Some),
    }
}

/// Lista completa do desenho: a lista do Revit mais os conjuntos modelados, em ordem de N.
///
/// Sem `ARMADURAS` e sem conjunto, é o erro `sem_nada` (a mensagem que cada comando já dava).
pub(crate) fn ler_lista_completa(
    host: &dyn HostApi,
    sem_nada: &str,
) -> Result<ListaDeFerros, String> {
    let lista = lista_do_desenho(host)?;
    let registro = ler_registro(host)?;
    if lista.is_none() && registro.conjuntos.is_empty() {
        return Err(sem_nada.to_owned());
    }
    registro
        .compor(&lista.unwrap_or_default(), PASSO_GRAUS.to_radians())
        .map_err(|erro| format!("lista de armaduras inconsistente ({erro})"))
}

/// Carimbo XDATA de uma barra de conjunto: classe, versão e o id do conjunto como texto.
pub(crate) fn carimbo_conjunto(id: u32) -> ExtendedDataRecord {
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(CLASSE_CONJUNTO.into()));
    r.add_value(XDataValue::Integer16(VERSAO_CARIMBO));
    r.add_value(XDataValue::String(id.to_string()));
    r
}

/// Id do conjunto gravado no carimbo `CONJUNTO` da entidade, ou `None` para qualquer outra entidade.
pub(crate) fn id_do_carimbo(entidade: &EntityType) -> Option<u32> {
    entidade
        .common()
        .extended_data
        .records()
        .iter()
        .find(|r| r.application_name == APP_XDATA)
        .and_then(id_do_registro)
}

fn id_do_registro(r: &ExtendedDataRecord) -> Option<u32> {
    match (r.values.first(), r.values.get(2)) {
        (Some(XDataValue::String(classe)), Some(XDataValue::String(id)))
            if classe == CLASSE_CONJUNTO =>
        {
            id.parse::<u32>().ok()
        }
        _ => None,
    }
}

/// Handles das entidades do desenho cujo carimbo `CONJUNTO` tem um dos `ids`.
pub(crate) fn handles_dos_conjuntos(host: &dyn HostApi, ids: &[u32]) -> Vec<Handle> {
    host.document()
        .entities()
        .filter(|e| id_do_carimbo(e).is_some_and(|id| ids.contains(&id)))
        .map(|e| e.common().handle)
        .collect()
}

/// Quantas entidades saíram de uma remoção em lotes e quantas a base recusou (camada travada, por exemplo, ou
/// resposta que não veio para todas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Remocao {
    pub saiu: usize,
    pub recusou: usize,
}

/// Apaga as entidades dadas, em lotes, e conta as que saíram e as que ficaram. Não para na 1ª recusa: conta
/// todas, para a mensagem dizer quantas barras continuam no desenho.
pub(crate) fn apagar_entidades(host: &mut dyn HostApi, handles: &[Handle]) -> Remocao {
    let mut remocao = Remocao::default();
    for lote in handles.chunks(LOTE) {
        let resultado = host.remove_entities(lote.to_vec());
        let saiu = resultado.iter().filter(|ok| **ok).count().min(lote.len());
        remocao.saiu += saiu;
        remocao.recusou += lote.len() - saiu;
    }
    remocao
}

/// Barras de cada conjunto no desenho (id → quantidade), contadas numa só passada pelas entidades.
pub(crate) fn barras_por_conjunto(host: &dyn HostApi) -> HashMap<u32, u32> {
    let mut contagem: HashMap<u32, u32> = HashMap::new();
    for entidade in host.document().entities() {
        if let Some(id) = id_do_carimbo(entidade) {
            *contagem.entry(id).or_default() += 1;
        }
    }
    contagem
}

/// Linhas de aviso sobre a contagem de barras: um por conjunto do registro cujo `n` não bate com as barras
/// do desenho. No máximo [`LINHAS_AVISO`] linhas: se sobram conjuntos, a última diz quantos («e mais x»), e
/// as anteriores são as 9 primeiras.
pub(crate) fn avisos_de_contagem(host: &dyn HostApi, r: &RegistroConjuntos) -> Vec<String> {
    let contagem = barras_por_conjunto(host);
    let diferentes: Vec<String> = r
        .conjuntos
        .iter()
        .filter_map(|c| {
            let no_desenho = contagem.get(&c.id).copied().unwrap_or(0);
            (no_desenho != c.distribuicao.n).then(|| {
                format!(
                    "conjunto N{} (id {}): {} barra(s) no registro e {} no desenho",
                    c.pos, c.id, c.distribuicao.n, no_desenho
                )
            })
        })
        .collect();
    if diferentes.len() <= LINHAS_AVISO {
        return diferentes;
    }
    let mostradas = LINHAS_AVISO - 1;
    let mut linhas: Vec<String> = diferentes.iter().take(mostradas).cloned().collect();
    linhas.push(format!(
        "e mais {} conjunto(s)",
        diferentes.len() - mostradas
    ));
    linhas
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use aco_lista::conjunto::NovoConjunto;
    use aco_lista::encosto::Distribuicao;
    use aco_lista::formato::{Receita, UsoDobra};
    use aco_lista::{Aco, Bitola, ListaDeFerros, NovaAvulsa};
    use ocs_plugin_api::host::document::entities::Polyline3D;
    use ocs_plugin_api::host::document::types::Vector3;

    use super::*;
    use crate::armaduras::lista_para_entradas;
    use crate::teste_host::FakeHost;

    /// Conjunto de uma reta de `a_cm`, Ø10, CA-50, uma barra, na origem.
    fn novo(a_cm: f64) -> NovoConjunto {
        NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D10,
            uso: UsoDobra::Barra,
            receita: Receita::reta(a_cm),
            origem_m: [0.0, 0.0, 0.0],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao::unica(),
            cobrimento_cm: 0.0,
        }
    }

    /// Lista com `n` posições avulsas, N1 a Nn.
    fn lista_com(n: u32) -> ListaDeFerros {
        let mut lista = ListaDeFerros::default();
        for _ in 0..n {
            lista
                .adicionar_avulsa(NovaAvulsa {
                    aco: Aco::CA50,
                    bitola: Bitola::D10,
                    quantidade: 1,
                    c_unt_cm: 100,
                    formato: "Reta".to_owned(),
                    parametros_cm: vec![('A', 100)],
                })
                .unwrap();
        }
        lista
    }

    #[test]
    fn registro_vai_e_volta_pelo_xrecord_com_esquema_1() {
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), novo(100.0))
            .unwrap();
        registro
            .inserir(&ListaDeFerros::default(), novo(200.0))
            .unwrap();
        let mut host = FakeHost::default();
        gravar_registro(&mut host, &registro).unwrap();
        let entradas = &host.xrecords[NOME_CONJUNTOS];
        assert_eq!(entradas[0].code, 70);
        assert!(matches!(entradas[0].value, XRecordValue::Int16(1)));
        assert_eq!(ler_registro(&host).unwrap(), registro);
    }

    #[test]
    fn xrecord_vazio_da_erro() {
        let mut host = FakeHost::default();
        host.xrecords.insert(NOME_CONJUNTOS.to_owned(), Vec::new());
        let erro = ler_registro(&host).expect_err("vazio");
        assert!(erro.contains("XRecord vazio"), "{erro}");
    }

    #[test]
    fn primeira_entrada_sem_codigo_70_da_erro() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_CONJUNTOS.to_owned(),
            vec![XRecordEntry::string(1, "H|0|0".to_owned())],
        );
        let erro = ler_registro(&host).expect_err("sem esquema");
        assert!(erro.contains("sem esquema"), "{erro}");
    }

    #[test]
    fn entrada_que_nao_e_texto_da_erro() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_CONJUNTOS.to_owned(),
            vec![XRecordEntry::int16(70, 1), XRecordEntry::int16(1, 5)],
        );
        let erro = ler_registro(&host).expect_err("não é texto");
        assert!(erro.contains("entrada que não é texto"), "{erro}");
    }

    #[test]
    fn lista_com_n_repetido_da_erro_de_inconsistente() {
        // Conjunto em N1 e lista do Revit também em N1: a composição recusa.
        let lista = lista_com(1);
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), novo(100.0))
            .unwrap();
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&lista));
        gravar_registro(&mut host, &registro).unwrap();
        let erro = ler_lista_completa(&host, "sem nada").expect_err("N repetido");
        assert!(erro.contains("lista de armaduras inconsistente"), "{erro}");
    }

    #[test]
    fn registro_ausente_e_vazio() {
        let host = FakeHost::default();
        assert_eq!(ler_registro(&host).unwrap(), RegistroConjuntos::default());
    }

    #[test]
    fn esquema_2_da_erro_com_a_versao() {
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_CONJUNTOS.to_owned(), vec![XRecordEntry::int16(70, 2)]);
        let erro = ler_registro(&host).expect_err("esquema 2");
        assert!(erro.contains("esquema de conjuntos 2"), "{erro}");
        assert!(erro.contains("esperado 1"), "{erro}");
    }

    #[test]
    fn linha_ilegivel_do_registro_da_erro_de_ilegivel() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_CONJUNTOS.to_owned(),
            vec![
                XRecordEntry::int16(70, 1),
                XRecordEntry::string(1, "X|lixo".to_owned()),
            ],
        );
        let erro = ler_registro(&host).expect_err("linha ruim");
        assert!(erro.contains("registro de conjuntos ilegível"), "{erro}");
    }

    #[test]
    fn lista_completa_junta_posicoes_do_revit_e_conjuntos_em_ordem_de_n() {
        let lista = lista_com(2);
        let mut registro = RegistroConjuntos::default();
        registro.inserir(&lista, novo(100.0)).unwrap();
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&lista));
        gravar_registro(&mut host, &registro).unwrap();
        let completa = ler_lista_completa(&host, "sem nada").unwrap();
        let nums: Vec<u32> = completa.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(nums, vec![1, 2, 3]);
        assert_eq!(completa.posicoes[2].eixos.len(), 1);
        assert_eq!(completa.posicoes[2].quantidade, 1);
    }

    #[test]
    fn lista_completa_sem_lista_nem_conjunto_devolve_o_texto_pedido() {
        let host = FakeHost::default();
        assert_eq!(
            ler_lista_completa(&host, "sem nada").unwrap_err(),
            "sem nada"
        );
    }

    #[test]
    fn lista_completa_so_com_conjuntos_nao_precisa_de_armaduras() {
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), novo(100.0))
            .unwrap();
        let mut host = FakeHost::default();
        gravar_registro(&mut host, &registro).unwrap();
        let completa = ler_lista_completa(&host, "sem nada").unwrap();
        assert_eq!(completa.posicoes.len(), 1);
    }

    #[test]
    fn lista_do_revit_ilegivel_da_erro_e_nao_e_o_texto_de_sem_nada() {
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), vec![XRecordEntry::int16(70, 99)]);
        let erro = ler_lista_completa(&host, "sem nada").expect_err("ARMADURAS ruim");
        assert_ne!(erro, "sem nada");
    }

    #[test]
    fn carimbo_de_outra_aplicacao_nao_conta_como_conjunto() {
        let vertices = vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0)];
        let mut outro = ExtendedDataRecord::new("OUTRO_APP");
        outro.add_value(XDataValue::String(CLASSE_CONJUNTO.into()));
        outro.add_value(XDataValue::Integer16(VERSAO_CARIMBO));
        outro.add_value(XDataValue::String("5".into()));
        let mut entidade = EntityType::Polyline3D(Polyline3D::from_points(vertices));
        entidade.common_mut().extended_data.add_record(outro);
        assert_eq!(id_do_carimbo(&entidade), None);
    }

    #[test]
    fn id_do_carimbo_le_so_o_carimbo_de_conjunto() {
        let vertices = vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0)];
        let mut com = EntityType::Polyline3D(Polyline3D::from_points(vertices.clone()));
        com.common_mut()
            .extended_data
            .add_record(carimbo_conjunto(7));
        assert_eq!(id_do_carimbo(&com), Some(7));
        let sem = EntityType::Polyline3D(Polyline3D::from_points(vertices));
        assert_eq!(id_do_carimbo(&sem), None);
    }

    /// Carimbo `TRSUL_CIVIL` com a classe dada (e o id 4 como texto), como o `ARMADURA_3D` grava.
    fn carimbo_de_classe(classe: &str) -> ExtendedDataRecord {
        let mut r = ExtendedDataRecord::new(APP_XDATA);
        r.add_value(XDataValue::String(classe.into()));
        r.add_value(XDataValue::Integer16(VERSAO_CARIMBO));
        r.add_value(XDataValue::String("4".into()));
        r
    }

    #[test]
    fn carimbo_de_outra_classe_do_mesmo_app_nao_conta_como_conjunto() {
        let vertices = vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0)];
        let mut entidade = EntityType::Polyline3D(Polyline3D::from_points(vertices));
        entidade
            .common_mut()
            .extended_data
            .add_record(carimbo_de_classe("ARMADURA_3D"));
        assert_eq!(id_do_carimbo(&entidade), None);
    }

    #[test]
    fn gravar_duas_vezes_atualiza_o_xrecord_na_segunda() {
        let mut host = FakeHost::default();
        let registro = RegistroConjuntos::default();
        gravar_registro(&mut host, &registro).unwrap();
        gravar_registro(&mut host, &registro).unwrap();
        assert_eq!(
            host.eventos.first().map(String::as_str),
            Some("create_xrecord:ARMADURA_CONJUNTOS")
        );
        assert_eq!(
            host.eventos.last().map(String::as_str),
            Some("update_xrecord:ARMADURA_CONJUNTOS")
        );
    }

    #[test]
    fn remocao_conta_o_que_saiu_e_o_que_a_base_recusou() {
        let mut host = FakeHost::default();
        let handles = host.add_entities(vec![
            EntityType::Polyline3D(Polyline3D::from_points(vec![Vector3::new(0.0, 0.0, 0.0)])),
            EntityType::Polyline3D(Polyline3D::from_points(vec![Vector3::new(1.0, 0.0, 0.0)])),
            EntityType::Polyline3D(Polyline3D::from_points(vec![Vector3::new(2.0, 0.0, 0.0)])),
        ]);
        host.falha_remocao = true;
        assert_eq!(
            apagar_entidades(&mut host, &handles),
            Remocao {
                saiu: 0,
                recusou: 3
            }
        );
        // Recusadas, as três continuam no desenho: a remoção seguinte, sem a falha, tira as três.
        host.falha_remocao = false;
        assert_eq!(
            apagar_entidades(&mut host, &handles),
            Remocao {
                saiu: 3,
                recusou: 0
            }
        );
        assert_eq!(host.doc.entities().count(), 0);
    }

    #[test]
    fn remocao_com_resposta_curta_conta_as_que_faltam_como_recusadas() {
        let mut host = FakeHost::default();
        let handles = host.add_entities(vec![
            EntityType::Polyline3D(Polyline3D::from_points(vec![Vector3::new(0.0, 0.0, 0.0)])),
            EntityType::Polyline3D(Polyline3D::from_points(vec![Vector3::new(1.0, 0.0, 0.0)])),
        ]);
        host.remocao_vazia = true;
        assert_eq!(
            apagar_entidades(&mut host, &handles),
            Remocao {
                saiu: 0,
                recusou: 2
            }
        );
    }

    #[test]
    fn remocao_em_dois_lotes_nao_para_na_primeira_recusa() {
        // Mutante 04: parar na 1ª recusa. Com a base recusando tudo, o 2º lote também é tentado e conta.
        let mut host = FakeHost::default();
        let handles = host.add_entities(
            (0..LOTE + 10)
                .map(|_| {
                    EntityType::Polyline3D(Polyline3D::from_points(vec![Vector3::new(
                        0.0, 0.0, 0.0,
                    )]))
                })
                .collect(),
        );
        host.remocao_vazia = true;
        assert_eq!(
            apagar_entidades(&mut host, &handles),
            Remocao {
                saiu: 0,
                recusou: LOTE + 10
            }
        );
        assert_eq!(host.lotes_removidos, vec![LOTE, 10]);
    }

    #[test]
    fn barras_por_conjunto_conta_uma_vez_cada_barra() {
        let mut host = FakeHost::default();
        host.add_entities(vec![
            barra_com_id(Some(1)),
            barra_com_id(Some(1)),
            barra_com_id(Some(2)),
            barra_com_id(None),
        ]);
        let contagem = barras_por_conjunto(&host);
        assert_eq!(contagem.get(&1), Some(&2));
        assert_eq!(contagem.get(&2), Some(&1));
        assert_eq!(contagem.len(), 2);
    }

    fn barra_com_id(id: Option<u32>) -> EntityType {
        let mut e =
            EntityType::Polyline3D(Polyline3D::from_points(vec![Vector3::new(0.0, 0.0, 0.0)]));
        if let Some(id) = id {
            e.common_mut()
                .extended_data
                .add_record(carimbo_conjunto(id));
        }
        e
    }

    #[test]
    fn avisos_so_para_conjunto_com_contagem_diferente() {
        // N1 com 1 barra (bate), N2 com 1 barra no registro e nenhuma no desenho (não bate).
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), novo(100.0))
            .unwrap();
        registro
            .inserir(&ListaDeFerros::default(), novo(200.0))
            .unwrap();
        let mut host = FakeHost::default();
        host.add_entities(vec![barra_com_id(Some(1))]);
        assert_eq!(
            avisos_de_contagem(&host, &registro),
            vec!["conjunto N2 (id 2): 1 barra(s) no registro e 0 no desenho".to_owned()]
        );
        host.add_entities(vec![barra_com_id(Some(2))]);
        assert!(avisos_de_contagem(&host, &registro).is_empty());
    }

    #[test]
    fn copia_com_barras_a_mais_tambem_avisa() {
        // N1 com 1 barra no registro e 2 no desenho (uma cópia): tem de avisar. Um `<` no lugar de `!=` não avisa.
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), novo(100.0))
            .unwrap();
        let mut host = FakeHost::default();
        host.add_entities(vec![barra_com_id(Some(1)), barra_com_id(Some(1))]);
        assert_eq!(
            avisos_de_contagem(&host, &registro),
            vec!["conjunto N1 (id 1): 1 barra(s) no registro e 2 no desenho".to_owned()]
        );
    }

    #[test]
    fn avisos_passam_de_dez_viram_nove_linhas_e_a_ultima_diz_quantos_faltam() {
        // 11 conjuntos sem barra: 9 linhas e «e mais 2 conjunto(s)» (10 linhas no total).
        let mut registro = RegistroConjuntos::default();
        for _ in 0..11 {
            registro
                .inserir(&ListaDeFerros::default(), novo(100.0))
                .unwrap();
        }
        let host = FakeHost::default();
        let avisos = avisos_de_contagem(&host, &registro);
        assert_eq!(avisos.len(), LINHAS_AVISO);
        assert!(avisos[0].starts_with("conjunto N1 (id 1): 1 barra(s) no registro e 0 no desenho"));
        assert!(avisos[8].contains("(id 9)"), "{:?}", avisos);
        assert_eq!(avisos[9], "e mais 2 conjunto(s)");
    }

    #[test]
    fn dez_avisos_saem_todos_sem_linha_extra() {
        let mut registro = RegistroConjuntos::default();
        for _ in 0..10 {
            registro
                .inserir(&ListaDeFerros::default(), novo(100.0))
                .unwrap();
        }
        let avisos = avisos_de_contagem(&FakeHost::default(), &registro);
        assert_eq!(avisos.len(), 10);
        assert!(avisos.iter().all(|a| !a.starts_with("e mais")));
    }
}

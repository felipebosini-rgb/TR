//! Marcas da conversão do Revit (Parte C2): XRecord `ARMADURA_CONVERTIDOS` no dicionário `TRSUL_CIVIL`. Código 70 = 1
//! e uma linha `V|…` por conjunto do Revit convertido ([`MarcaConvertida::para_linha`]).
//!
//! Marca viva = algum id dela está no registro de conjuntos. Marca de conjunto inteiro apagado não vale: a barra do Revit
//! volta na reimportação. Marca com trechos apagados ainda vale: os que ficaram não voltam, e o aviso diz isso. A
//! reimportação de qualquer IFC (do Revit ou do TRSul) tira da lista os conjuntos que casam com as marcas vivas
//! ([`tirar_do_ifc`]), para não dobrar o aço.

use std::collections::BTreeSet;

use aco_lista::ListaDeFerros;
use aco_lista::conjunto::RegistroConjuntos;
use aco_lista::converter::{MarcaConvertida, marcas_da_posicao, tirar_convertidos};
use ocs_plugin_api::host::{HostApi, XRecordEntry, XRecordValue};

use crate::armaduras::{TOL_CAIXA_EIXOS_M, caixa_de_eixos, lista_de_ns};
use crate::conjunto_dwg;
use crate::projeto_dwg::DICIONARIO;

/// Nome do XRecord das marcas.
pub(crate) const NOME_CONVERTIDOS: &str = "ARMADURA_CONVERTIDOS";
/// Esquema do XRecord (código 70 da primeira entrada).
const VERSAO_ESQUEMA: i16 = 1;

fn ilegivel(motivo: &str) -> String {
    format!("marcas de conversão ilegíveis ({motivo})")
}

/// Marcas gravadas no desenho. Sem o XRecord, é a lista vazia; XRecord de outro esquema ou com linha ilegível é erro.
pub(crate) fn ler_marcas(host: &dyn HostApi) -> Result<Vec<MarcaConvertida>, String> {
    let entradas = match host.read_xrecord(DICIONARIO, NOME_CONVERTIDOS) {
        Err(_) => return Ok(Vec::new()),
        Ok(entradas) => entradas,
    };
    let Some(primeira) = entradas.first() else {
        return Err(ilegivel("XRecord vazio"));
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(VERSAO_ESQUEMA)) => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(ilegivel(&format!(
                "esquema {v} desconhecido (esperado {VERSAO_ESQUEMA})"
            )));
        }
        _ => return Err(ilegivel("sem esquema (código 70)")),
    }
    let mut marcas = Vec::with_capacity(entradas.len().saturating_sub(1));
    for entrada in entradas.iter().skip(1) {
        match &entrada.value {
            XRecordValue::String(linha) => {
                marcas
                    .push(MarcaConvertida::de_linha(linha).map_err(|e| ilegivel(&e.to_string()))?);
            }
            _ => return Err(ilegivel("entrada que não é texto")),
        }
    }
    Ok(marcas)
}

/// Grava as marcas (cria o XRecord ou atualiza o que existe). Quem grava passa só as vivas: as mortas saem aqui.
pub(crate) fn gravar_marcas(
    host: &mut dyn HostApi,
    marcas: &[MarcaConvertida],
) -> Result<(), String> {
    let mut entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA)];
    entradas.extend(
        marcas
            .iter()
            .map(|marca| XRecordEntry::string(1, marca.para_linha())),
    );
    let gravado = if host.read_xrecord(DICIONARIO, NOME_CONVERTIDOS).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_CONVERTIDOS, entradas)
    } else {
        host.create_xrecord(DICIONARIO, NOME_CONVERTIDOS, entradas)
    };
    gravado
        .map(|_| ())
        .map_err(|e| format!("não gravou as marcas de conversão: {e}"))
}

/// Marcas vivas: as que têm algum id no registro.
pub(crate) fn marcas_vivas(
    marcas: &[MarcaConvertida],
    registro: &RegistroConjuntos,
) -> Vec<MarcaConvertida> {
    marcas
        .iter()
        .filter(|marca| {
            marca
                .ids
                .iter()
                .any(|id| registro.conjuntos.iter().any(|c| c.id == *id))
        })
        .cloned()
        .collect()
}

/// O que a marca faz com a lista do IFC: a lista sem os conjuntos que casaram, quantos casaram, os N dos que não
/// casaram (marcas vivas, o Revit mudou ou tirou a barra) e os N das partes apagadas (um conjunto convertido que
/// perdeu trechos: as barras que ficaram estão marcadas, e a barra do Revit não volta).
#[derive(Debug, Default)]
pub(crate) struct TiradosDoIfc {
    /// Lista do IFC sem os conjuntos que casaram com marca viva.
    pub(crate) lista: ListaDeFerros,
    /// Conjuntos do IFC que casaram e não entram de novo.
    pub(crate) casaram: usize,
    /// Marcas vivas que não casaram.
    pub(crate) sem_casar: usize,
    /// N das posições das marcas vivas que não casaram (sem repetição, em ordem).
    pub(crate) ns_sem_casar: Vec<u32>,
    /// N das posições de conjuntos convertidos com trechos apagados (sem repetição, em ordem).
    pub(crate) ns_partes_apagadas: Vec<u32>,
    /// Ids dos conjuntos do registro que já tiraram o seu do IFC, pela conta de N ou por uma marca: não casam de novo
    /// com outro conjunto igual (dois iguais no desenho saem os dois; um só, sai um).
    pub(crate) consumidos: Vec<u32>,
}

impl TiradosDoIfc {
    /// Mensagens do comando, na ordem: a contagem dos que não entram de novo; o aviso das marcas que não casaram (só
    /// no IFC do Revit: com N gravado, o que não casou já tem a sua conferência de lançados); e o aviso de parte
    /// apagada, sempre que ela existe.
    pub(crate) fn mensagens(&self, n_gravado: bool) -> Vec<String> {
        let mut mensagens = Vec::new();
        if self.casaram > 0 {
            mensagens.push(format!(
                "{} conjunto(s) do IFC já convertido(s) para o TRSul: não importado(s) de novo",
                self.casaram
            ));
        }
        if !n_gravado && self.sem_casar > 0 {
            mensagens.push(format!(
                "aviso: {} conjunto(s) convertido(s) não está(ão) igual(is) no IFC ({}): mudaram ou saíram no Revit; a barra do TRSul ficou como estava. Confira se o aço não entrou em dobro",
                self.sem_casar,
                lista_de_ns(&self.ns_sem_casar)
            ));
        }
        if !self.ns_partes_apagadas.is_empty() {
            mensagens.push(format!(
                "aviso: parte de um conjunto convertido foi apagada ({}) e não volta; para a barra do Revit voltar, apague o conjunto inteiro",
                lista_de_ns(&self.ns_partes_apagadas)
            ));
        }
        mensagens
    }
}

/// Tira da lista do IFC (`nova`) os conjuntos já convertidos: os que casam com as marcas vivas, um para um
/// ([`tirar_convertidos`]). Vale para o IFC do Revit e para o do TRSul: com N gravado, a conta de
/// [`crate::armaduras`] já tirou os lançados (`lancados`, os ids deles, que não casam de novo), e as marcas evitam que
/// o aço do convertido entre de novo.
///
/// # Errors
/// As marcas ou o registro ilegíveis: nada é tirado.
pub(crate) fn tirar_do_ifc(
    host: &dyn HostApi,
    nova: ListaDeFerros,
    lancados: Vec<u32>,
) -> Result<TiradosDoIfc, String> {
    let marcas = ler_marcas(host)?;
    let mut tirados = TiradosDoIfc {
        lista: nova,
        consumidos: lancados,
        ..TiradosDoIfc::default()
    };
    if marcas.is_empty() {
        return Ok(tirados);
    }
    let registro = conjunto_dwg::ler_registro(host)?;
    let mut vivas = marcas_vivas(&marcas, &registro);
    vivas.retain(|m| !m.ids.iter().any(|id| tirados.consumidos.contains(id)));
    if vivas.is_empty() {
        return Ok(tirados);
    }
    let (lista, casou) = tirar_convertidos(tirados.lista, &vivas);
    tirados.lista = lista;
    tirados.casaram = casou.iter().filter(|c| **c).count();
    let mut ns_sem_casar: BTreeSet<u32> = BTreeSet::new();
    let mut ns_partidas: BTreeSet<u32> = BTreeSet::new();
    for (marca, ok) in vivas.iter().zip(casou.iter()) {
        let do_registro: Vec<u32> = registro
            .conjuntos
            .iter()
            .filter(|c| marca.ids.contains(&c.id))
            .map(|c| c.pos)
            .collect();
        if *ok {
            tirados.consumidos.extend(marca.ids.iter().copied());
            // Marca que casou mas perdeu trechos: os que ficaram não voltam a ser a barra do Revit.
            if do_registro.len() < marca.ids.len() {
                ns_partidas.extend(do_registro);
            }
        } else {
            tirados.sem_casar += 1;
            ns_sem_casar.extend(do_registro);
        }
    }
    tirados.ns_sem_casar = ns_sem_casar.into_iter().collect();
    tirados.ns_partes_apagadas = ns_partidas.into_iter().collect();
    Ok(tirados)
}

/// Tira da lista do IFC do TRSul os conjuntos iguais a um conjunto do registro (a mesma barra no mesmo lugar, um para
/// um), pela mesma conta das marcas. Serve ao N em que só um conjunto foi editado ou apagado: os outros não entram de
/// novo. Os `consumidos` ([`TiradosDoIfc::consumidos`]) não casam de novo. Devolve quantos
/// saíram. Registro que não se lê ou não compõe: nada é tirado.
pub(crate) fn sem_conjuntos_iguais(
    host: &dyn HostApi,
    nova: ListaDeFerros,
    consumidos: &[u32],
) -> (ListaDeFerros, usize) {
    let passo_rad = conjunto_dwg::PASSO_GRAUS.to_radians();
    let vazia = ListaDeFerros::default();
    let Ok(mut registro) = conjunto_dwg::ler_registro(host) else {
        return (nova, 0);
    };
    registro.conjuntos.retain(|c| !consumidos.contains(&c.id));
    let Ok(atual) = registro.compor(&vazia, passo_rad) else {
        return (nova, 0);
    };
    let marcas: Vec<MarcaConvertida> = atual
        .posicoes
        .iter()
        .flat_map(|p| marcas_da_posicao(p, &vec![vec![1]; p.conjuntos.len()]))
        .collect();
    let (lista, casou) = tirar_convertidos(nova, &marcas);
    (lista, casou.iter().filter(|c| **c).count())
}

/// N das posições do IFC do TRSul (já sem as lançadas e sem as convertidas) que ainda têm barra no lugar de um
/// conjunto convertido: um trecho do conjunto do Revit que a conversão dividiu (a marca guarda o conjunto inteiro, e o
/// trecho sozinho não casa), ou o convertido como estava antes de uma edição (mesmo N, caixas que se tocam). Entram, e
/// o comando avisa que o aço pode ter dobrado.
///
/// # Errors
/// As marcas ou o registro ilegíveis.
pub(crate) fn no_lugar_de_convertido(
    host: &dyn HostApi,
    nova: &ListaDeFerros,
) -> Result<Vec<u32>, String> {
    let registro = conjunto_dwg::ler_registro(host)?;
    let vivas = marcas_vivas(&ler_marcas(host)?, &registro);
    let passo_rad = conjunto_dwg::PASSO_GRAUS.to_radians();
    let convertidos: Vec<(u32, [f64; 6])> = registro
        .conjuntos
        .iter()
        .filter(|c| vivas.iter().any(|m| m.ids.contains(&c.id)))
        .filter_map(|c| {
            let eixos = c.eixos_m(passo_rad).ok()?;
            Some((c.pos, caixa_de_eixos(eixos.iter().flatten())?))
        })
        .collect();
    let t = TOL_CAIXA_EIXOS_M;
    let tocam = |a: &[f64; 6], b: &[f64; 6]| {
        let ([ax, ay, az, bx, by, bz], [cx, cy, cz, dx, dy, dz]) = (a, b);
        [(ax, bx, cx, dx), (ay, by, cy, dy), (az, bz, cz, dz)]
            .iter()
            .all(|(a0, a1, b0, b1)| **a0 <= **b1 + t && **b0 <= **a1 + t)
    };
    let dentro = |a: &[f64; 6], b: &[f64; 6]| {
        let ([ax, ay, az, bx, by, bz], [cx, cy, cz, dx, dy, dz]) = (a, b);
        [(ax, bx, cx, dx), (ay, by, cy, dy), (az, bz, cz, dz)]
            .iter()
            .all(|(a0, a1, b0, b1)| **a0 >= **b0 - t && **a1 <= **b1 + t)
    };
    let mut ns = Vec::new();
    for p in &nova.posicoes {
        let mut eixos = p.eixos.iter();
        let suspeita = p.conjuntos.iter().any(|n| {
            let parte = eixos.by_ref().take(usize::try_from(*n).unwrap_or(0));
            caixa_de_eixos(parte.flatten()).is_some_and(|caixa| {
                vivas.iter().any(|m| {
                    m.aco == p.aco
                        && m.bitola == p.bitola
                        && m.c_unt_cm.abs_diff(p.c_unt_cm) <= 1
                        && dentro(&caixa, &m.caixa_m)
                }) || convertidos
                    .iter()
                    .any(|(pos, c)| *pos == p.pos && tocam(&caixa, c))
            })
        });
        if suspeita {
            ns.push(p.pos);
        }
    }
    Ok(ns)
}

#[cfg(test)]
mod testes {
    use aco_lista::{Aco, Bitola};

    use super::*;
    use crate::teste_host::FakeHost;

    fn marca(ids: Vec<u32>) -> MarcaConvertida {
        MarcaConvertida {
            ids,
            pos: 5,
            aco: Aco::CA50,
            bitola: Bitola::D10,
            c_unt_cm: 300,
            n: 2,
            caixa_m: [0.0, 0.0, 0.0, 1.0, 1.0, 0.0],
            centro_m: [0.5, 0.5, 0.0],
            pontas_m: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
            espalha_m: [0.5, 0.5, 0.0],
        }
    }

    #[test]
    fn marcas_vao_e_voltam_pelo_xrecord() {
        let mut host = FakeHost::default();
        assert_eq!(
            ler_marcas(&host),
            Ok(Vec::new()),
            "sem XRecord, lista vazia"
        );
        let marcas = vec![marca(vec![7, 8]), marca(vec![9])];
        gravar_marcas(&mut host, &marcas).expect("gravar");
        assert_eq!(ler_marcas(&host), Ok(marcas));
    }

    #[test]
    fn esquema_outro_ou_linha_ruim_e_erro_de_marcas_ilegiveis() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_CONVERTIDOS.to_owned(),
            vec![
                XRecordEntry::int16(70, 2),
                XRecordEntry::string(1, "V|7|5".to_owned()),
            ],
        );
        let erro = ler_marcas(&host).expect_err("esquema 2");
        assert!(
            erro.starts_with("marcas de conversão ilegíveis (esquema 2"),
            "{erro}"
        );
        host.xrecords.insert(
            NOME_CONVERTIDOS.to_owned(),
            vec![
                XRecordEntry::int16(70, VERSAO_ESQUEMA),
                XRecordEntry::string(1, "V|7|5".to_owned()),
            ],
        );
        let erro = ler_marcas(&host).expect_err("linha curta");
        assert!(
            erro.starts_with("marcas de conversão ilegíveis ("),
            "{erro}"
        );
    }

    #[test]
    fn marca_de_conjunto_apagado_nao_e_viva() {
        // Registro vazio: nenhuma marca vale, e a barra do Revit volta na reimportação.
        let registro = RegistroConjuntos::default();
        assert!(marcas_vivas(&[marca(vec![7])], &registro).is_empty());
    }
}

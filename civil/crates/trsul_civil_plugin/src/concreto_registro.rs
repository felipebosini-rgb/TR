//! Registro do concreto de sólido livre no desenho (`TRS_CONCRETO`).
//!
//! Cada sólido de concreto livre tem um XRecord no dicionário `TRSUL_CIVIL`, com nome
//! `CONCRETO_<FNV-1a 64 do id, 16 hexadecimais minúsculos>`, e o carimbo `TRSBIM` no próprio sólido (tipo
//! «Concreto»). O sólido não muda de camada, cor nem handle.
//!
//! Formato (esquema 1). A 1ª entrada é o código 70, `Int16` = 1. Depois vêm só textos (código 1):
//!
//! - `N|<id>` e `E|<pavimento>`;
//! - `F|<fck_mpa>|<densidade>|<nome do material>`;
//! - `S|<handle hex>|<assinatura hex 16>|<0 ou 1: fundo no terreno>`;
//! - `A|<vertical>|<teto>|<curva>|<inclinada íngreme>|<inclinada suave>|<topo>|<fundo>` (m²);
//! - `U|<volume>` (m³);
//! - `V|x,y,z;…` (400 vértices por linha) e `T|i,j,k;…` (1000 triângulos por linha).
//!
//! Números com o `Display` do `f64` (texto mais curto que volta ao mesmo valor). Texto com `limpar_campo`.
//! Cada linha tem de caber no limite de 65 535 unidades UTF-16 do DWG.

use std::collections::BTreeSet;

use civil_bim::{
    AreasForma, ElementoBim, MalhaBim, MaterialConcreto, SolidoPreparado, TipoElementoBim,
};
use ocs_plugin_api::host::document::entities::Solid3D;
use ocs_plugin_api::host::{EntityType, Handle, HostApi, XDataValue, XRecordEntry, XRecordValue};

use crate::armadura_concreto::{limpar_campo, texto_grande_demais};
use crate::bim::APP_XDATA_BIM;
use crate::concreto_solido::{assinatura, fnv1a};
use crate::forma_registro;
use crate::projeto_dwg::DICIONARIO;

/// Versão do esquema do XRecord do concreto livre.
const VERSAO_ESQUEMA: i16 = 1;
/// Vértices por linha `V|`.
const VERTICES_POR_LINHA: usize = 400;
/// Triângulos por linha `T|`.
const TRIANGULOS_POR_LINHA: usize = 1000;
/// Caracteres do trecho ilegível na mensagem de erro.
const TRECHO_NA_MENSAGEM: usize = 60;

/// Densidade do concreto livre (kN/m³), a do material padrão.
const DENSIDADE_LIVRE: f64 = 25.0;

/// O que fica no desenho sobre um sólido de concreto livre.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Registro {
    /// Nome do concreto (o id do carimbo).
    pub id: String,
    /// Pavimento ou estrutura.
    pub pavimento: String,
    /// fck (MPa).
    pub fck_mpa: f64,
    /// Peso específico (kN/m³).
    pub densidade_kn_m3: f64,
    /// Nome do material, como `Concreto C30`.
    pub nome_material: String,
    /// Handle do sólido na hora da leitura.
    pub handle: Handle,
    /// Assinatura do sólido na hora da leitura.
    pub assinatura: u64,
    /// Fundo apoiado no terreno (não conta fôrma).
    pub fundo_no_terreno: bool,
    /// Áreas de fôrma por classe (m²).
    pub areas: AreasForma,
    /// Volume (m³).
    pub volume_m3: f64,
    /// Malha triangular fechada do sólido.
    pub malha: MalhaBim,
}

impl Registro {
    /// Registro de um sólido recém extraído.
    pub(crate) fn novo(
        id: &str,
        pavimento: &str,
        fck_mpa: f64,
        fundo_no_terreno: bool,
        handle: Handle,
        assinatura: u64,
        preparado: &SolidoPreparado,
    ) -> Self {
        Self {
            id: id.to_owned(),
            pavimento: pavimento.to_owned(),
            fck_mpa,
            densidade_kn_m3: DENSIDADE_LIVRE,
            nome_material: format!("Concreto C{fck_mpa}"),
            handle,
            assinatura,
            fundo_no_terreno,
            areas: preparado.areas,
            volume_m3: preparado.volume_m3,
            malha: preparado.malha.clone(),
        }
    }

    /// Elemento BIM do sólido livre, com a fôrma e o volume deste registro.
    pub(crate) fn elemento(&self) -> ElementoBim {
        ElementoBim::SolidoLivre {
            id: self.id.clone(),
            pavimento: self.pavimento.clone(),
            malha: self.malha.clone(),
            area_forma_m2: self.areas.forma_m2(),
            material: MaterialConcreto {
                fck_mpa: self.fck_mpa,
                densidade_kn_m3: self.densidade_kn_m3,
                nome: self.nome_material.clone(),
            },
        }
    }
}

/// Nome do XRecord do concreto com este id.
pub(crate) fn nome_do_registro(id: &str) -> String {
    format!("CONCRETO_{:016x}", fnv1a(id.bytes()))
}

/// Monta as entradas do XRecord. Erro se alguma linha passa do limite de texto do DWG.
pub(crate) fn entradas_do_registro(registro: &Registro) -> Result<Vec<XRecordEntry>, String> {
    let mut linhas: Vec<String> = vec![
        format!("N|{}", limpar_campo(&registro.id)),
        format!("E|{}", limpar_campo(&registro.pavimento)),
        format!(
            "F|{}|{}|{}",
            registro.fck_mpa,
            registro.densidade_kn_m3,
            limpar_campo(&registro.nome_material)
        ),
        format!(
            "S|{:x}|{:016x}|{}",
            u64::from(registro.handle),
            registro.assinatura,
            u8::from(registro.fundo_no_terreno)
        ),
    ];
    let a = &registro.areas;
    linhas.push(format!(
        "A|{}|{}|{}|{}|{}|{}|{}",
        a.vertical, a.teto, a.curva, a.inclinada_ingreme, a.inclinada_suave, a.topo, a.fundo
    ));
    linhas.push(format!("U|{}", registro.volume_m3));
    for bloco in registro.malha.vertices.chunks(VERTICES_POR_LINHA) {
        let pontos: Vec<String> = bloco
            .iter()
            .map(|&[x, y, z]| format!("{x},{y},{z}"))
            .collect();
        linhas.push(format!("V|{}", pontos.join(";")));
    }
    for bloco in registro
        .malha
        .faces_triangulares
        .chunks(TRIANGULOS_POR_LINHA)
    {
        let tris: Vec<String> = bloco
            .iter()
            .map(|&[i, j, k]| format!("{i},{j},{k}"))
            .collect();
        linhas.push(format!("T|{}", tris.join(";")));
    }
    let mut entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA)];
    for linha in linhas {
        entradas.push(XRecordEntry::string(1, linha));
    }
    if entradas.iter().any(texto_grande_demais) {
        return Err(format!(
            "concreto `{}` grande demais para uma linha do desenho; divida o sólido",
            registro.id
        ));
    }
    Ok(entradas)
}

/// Campos lidos linha a linha, antes de virar um `Registro`.
#[derive(Default)]
struct Campos {
    nome: Option<String>,
    pavimento: Option<String>,
    material: Option<(f64, f64, String)>,
    solido: Option<(Handle, u64, bool)>,
    areas: Option<AreasForma>,
    volume: Option<f64>,
    vertices: Vec<[f64; 3]>,
    triangulos: Vec<[usize; 3]>,
}

fn trecho(linha: &str) -> String {
    linha.chars().take(TRECHO_NA_MENSAGEM).collect()
}

fn numero(texto: &str, linha: &str) -> Result<f64, String> {
    texto
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("número inválido na linha «{}»", trecho(linha)))
}

fn inteiro(texto: &str, linha: &str) -> Result<usize, String> {
    texto
        .parse::<usize>()
        .map_err(|_| format!("índice inválido na linha «{}»", trecho(linha)))
}

fn repetida(linha: &str) -> String {
    format!("linha repetida «{}»", trecho(linha))
}

impl Campos {
    fn aplicar(&mut self, linha: &str) -> Result<(), String> {
        let Some((tag, resto)) = linha.split_once('|') else {
            return Err(format!("linha desconhecida «{}»", trecho(linha)));
        };
        match tag {
            "N" if self.nome.is_none() => self.nome = Some(resto.to_owned()),
            "E" if self.pavimento.is_none() => self.pavimento = Some(resto.to_owned()),
            "F" if self.material.is_none() => {
                let partes: Vec<&str> = resto.split('|').collect();
                let [fck, densidade, nome] = partes.as_slice() else {
                    return Err(format!(
                        "linha F com campos a mais ou a menos: «{}»",
                        trecho(linha)
                    ));
                };
                self.material = Some((
                    numero(fck, linha)?,
                    numero(densidade, linha)?,
                    (*nome).to_owned(),
                ));
            }
            "S" if self.solido.is_none() => {
                let partes: Vec<&str> = resto.split('|').collect();
                let [handle, assinatura, fundo] = partes.as_slice() else {
                    return Err(format!(
                        "linha S com campos a mais ou a menos: «{}»",
                        trecho(linha)
                    ));
                };
                let handle = u64::from_str_radix(handle, 16)
                    .map_err(|_| format!("handle inválido na linha «{}»", trecho(linha)))?;
                let assinatura = u64::from_str_radix(assinatura, 16)
                    .map_err(|_| format!("assinatura inválida na linha «{}»", trecho(linha)))?;
                let fundo = match *fundo {
                    "0" => false,
                    "1" => true,
                    _ => return Err(format!("fundo inválido na linha «{}»", trecho(linha))),
                };
                self.solido = Some((Handle::new(handle), assinatura, fundo));
            }
            "A" if self.areas.is_none() => {
                let partes: Vec<&str> = resto.split('|').collect();
                let [vertical, teto, curva, ingreme, suave, topo, fundo] = partes.as_slice() else {
                    return Err(format!(
                        "linha A com campos a mais ou a menos: «{}»",
                        trecho(linha)
                    ));
                };
                self.areas = Some(AreasForma {
                    vertical: numero(vertical, linha)?,
                    teto: numero(teto, linha)?,
                    curva: numero(curva, linha)?,
                    inclinada_ingreme: numero(ingreme, linha)?,
                    inclinada_suave: numero(suave, linha)?,
                    topo: numero(topo, linha)?,
                    fundo: numero(fundo, linha)?,
                });
            }
            "U" if self.volume.is_none() => self.volume = Some(numero(resto, linha)?),
            "V" => {
                for ponto in resto.split(';').filter(|p| !p.is_empty()) {
                    let partes: Vec<&str> = ponto.split(',').collect();
                    let [x, y, z] = partes.as_slice() else {
                        return Err(format!(
                            "vértice sem três coordenadas na linha «{}»",
                            trecho(linha)
                        ));
                    };
                    self.vertices
                        .push([numero(x, linha)?, numero(y, linha)?, numero(z, linha)?]);
                }
            }
            "T" => {
                for tri in resto.split(';').filter(|p| !p.is_empty()) {
                    let partes: Vec<&str> = tri.split(',').collect();
                    let [i, j, k] = partes.as_slice() else {
                        return Err(format!(
                            "triângulo sem três índices na linha «{}»",
                            trecho(linha)
                        ));
                    };
                    self.triangulos.push([
                        inteiro(i, linha)?,
                        inteiro(j, linha)?,
                        inteiro(k, linha)?,
                    ]);
                }
            }
            "N" | "E" | "F" | "S" | "A" | "U" => return Err(repetida(linha)),
            _ => return Err(format!("linha desconhecida «{}»", trecho(linha))),
        }
        Ok(())
    }

    fn montar(self, id: &str) -> Result<Registro, String> {
        let nome = self.nome.ok_or("falta a linha N")?;
        if nome != id {
            return Err(format!("o registro é do concreto `{nome}`, não de `{id}`"));
        }
        let pavimento = self.pavimento.ok_or("falta a linha E")?;
        let (fck_mpa, densidade_kn_m3, nome_material) = self.material.ok_or("falta a linha F")?;
        let (handle, assinatura, fundo_no_terreno) = self.solido.ok_or("falta a linha S")?;
        let areas = self.areas.ok_or("falta a linha A")?;
        let volume_m3 = self.volume.ok_or("falta a linha U")?;
        if self
            .triangulos
            .iter()
            .flatten()
            .any(|&i| i >= self.vertices.len())
        {
            return Err("índice de vértice fora da malha".to_owned());
        }
        Ok(Registro {
            id: nome,
            pavimento,
            fck_mpa,
            densidade_kn_m3,
            nome_material,
            handle,
            assinatura,
            fundo_no_terreno,
            areas,
            volume_m3,
            malha: MalhaBim {
                vertices: self.vertices,
                faces_triangulares: self.triangulos,
            },
        })
    }
}

/// Lê as entradas de um XRecord de concreto livre. Qualquer desvio do formato é erro.
pub(crate) fn registro_de_entradas(
    entradas: &[XRecordEntry],
    id: &str,
) -> Result<Registro, String> {
    let Some(primeira) = entradas.first() else {
        return Err("XRecord vazio".to_owned());
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(v)) if *v == VERSAO_ESQUEMA => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!("esquema {v} diferente do {VERSAO_ESQUEMA}"));
        }
        _ => return Err("sem a versão do esquema (código 70)".to_owned()),
    }
    let mut campos = Campos::default();
    for entrada in entradas.iter().skip(1) {
        let (1, XRecordValue::String(linha)) = (entrada.code, &entrada.value) else {
            return Err("entrada que não é texto".to_owned());
        };
        campos.aplicar(linha)?;
    }
    campos.montar(id)
}

/// Lê o registro do concreto `id`. Sem registro, `None`. Registro que não se lê é erro, com o motivo (sem o nome).
pub(crate) fn ler_com_motivo(host: &dyn HostApi, id: &str) -> Result<Option<Registro>, String> {
    let Ok(entradas) = host.read_xrecord(DICIONARIO, &nome_do_registro(id)) else {
        return Ok(None);
    };
    registro_de_entradas(&entradas, id).map(Some)
}

/// Lê o registro do concreto `id`. Sem registro, `None`. Registro que não se lê é erro, com o nome do concreto.
pub(crate) fn ler(host: &dyn HostApi, id: &str) -> Result<Option<Registro>, String> {
    ler_com_motivo(host, id).map_err(|motivo| {
        format!("o registro do concreto `{id}` não se lê ({motivo}); rode TRS_CONCRETO nele")
    })
}

/// Id do registro (linha `N|`) das entradas, se o registro traz uma.
fn id_nas_entradas(entradas: &[XRecordEntry]) -> Option<String> {
    entradas.iter().find_map(|e| match &e.value {
        XRecordValue::String(linha) => linha.strip_prefix("N|").map(str::to_owned),
        _ => None,
    })
}

/// Registros de concreto livre do dicionário (nomes `CONCRETO_*`), sem ordem garantida.
fn nomes_no_desenho(host: &dyn HostApi) -> Vec<String> {
    host.list_xrecords(DICIONARIO)
        .unwrap_or_default()
        .into_iter()
        .filter(|nome| nome.starts_with("CONCRETO_"))
        .collect()
}

/// Registros órfãos: o concreto que nenhum sólido carimbado usa (sólido apagado, ou refeito por UNION). Devolve
/// (nome do XRecord, rótulo). O rótulo é o id do registro; se o registro não se lê, é o próprio nome do XRecord.
/// Sólidos repetidos (cópia) e dentro de bloco contam como usados.
pub(crate) fn orfaos(host: &dyn HostApi) -> Vec<(String, String)> {
    let usados: BTreeSet<String> = handles_livres(host)
        .iter()
        .map(|(_, id)| nome_do_registro(id))
        .collect();
    nomes_no_desenho(host)
        .into_iter()
        .filter(|nome| !usados.contains(nome))
        .map(|nome| {
            let rotulo = host
                .read_xrecord(DICIONARIO, &nome)
                .ok()
                .and_then(|entradas| id_nas_entradas(&entradas))
                .unwrap_or_else(|| nome.clone());
            (nome, rotulo)
        })
        .collect()
}

/// Apaga o XRecord de nome `nome` (usado para tirar os órfãos), e a forma (`FORMA_`) do mesmo concreto, se existe.
pub(crate) fn apagar_nome(host: &mut dyn HostApi, nome: &str) -> Result<(), String> {
    host.delete_xrecord(DICIONARIO, nome)
        .map(|_| ())
        .map_err(|e| format!("não apagou o registro `{nome}`: {e}"))?;
    forma_registro::apagar_do_concreto(host, nome);
    Ok(())
}

/// Entradas atuais do registro `id`, para restaurar depois (`None` se não há).
pub(crate) fn guardar_entradas(host: &dyn HostApi, id: &str) -> Option<Vec<XRecordEntry>> {
    host.read_xrecord(DICIONARIO, &nome_do_registro(id)).ok()
}

/// Grava (cria ou troca) o registro do concreto.
pub(crate) fn gravar(host: &mut dyn HostApi, registro: &Registro) -> Result<(), String> {
    let entradas = entradas_do_registro(registro)?;
    restaurar_entradas(host, &registro.id, Some(entradas))
}

/// Põe de volta as entradas guardadas (`Some`) ou apaga o registro (`None`).
pub(crate) fn restaurar_entradas(
    host: &mut dyn HostApi,
    id: &str,
    entradas: Option<Vec<XRecordEntry>>,
) -> Result<(), String> {
    let nome = nome_do_registro(id);
    let existe = host.read_xrecord(DICIONARIO, &nome).is_ok();
    match entradas {
        Some(entradas) => {
            let resultado = if existe {
                host.update_xrecord(DICIONARIO, &nome, entradas)
            } else {
                host.create_xrecord(DICIONARIO, &nome, entradas)
            };
            resultado
                .map(|_| ())
                .map_err(|e| format!("não gravou o concreto `{id}`: {e}"))
        }
        None if existe => host
            .delete_xrecord(DICIONARIO, &nome)
            .map(|_| ())
            .map_err(|e| format!("não apagou o registro do concreto `{id}`: {e}")),
        None => Ok(()),
    }
}

/// Apaga o registro do concreto `id`, se existe, e a forma (`FORMA_`) dele, se existe.
pub(crate) fn apagar(host: &mut dyn HostApi, id: &str) -> Result<(), String> {
    restaurar_entradas(host, id, None)?;
    forma_registro::apagar(host, id);
    Ok(())
}

/// Sólidos de concreto livre do desenho (carimbo `TRSBIM` com o tipo «Concreto» num `Solid3D`), na ordem do id.
pub(crate) fn handles_livres(host: &dyn HostApi) -> Vec<(Handle, String)> {
    let rotulo = TipoElementoBim::SolidoLivre.rotulo();
    let mut achados: Vec<(Handle, String)> = host
        .document()
        .entities()
        .filter(|e| matches!(e, EntityType::Solid3D(_)))
        .filter_map(|e| {
            let h = e.common().handle;
            let registro = host.read_record(h, APP_XDATA_BIM)?;
            match (registro.values.first(), registro.values.get(1)) {
                (Some(XDataValue::String(id)), Some(XDataValue::String(tipo)))
                    if tipo == rotulo && !id.trim().is_empty() =>
                {
                    Some((h, id.clone()))
                }
                _ => None,
            }
        })
        .collect();
    achados.sort_by(|a, b| a.1.len().cmp(&b.1.len()).then_with(|| a.1.cmp(&b.1)));
    achados
}

/// Ids de concreto livre no desenho, sem repetição.
pub(crate) fn ids_livres(host: &dyn HostApi) -> BTreeSet<String> {
    handles_livres(host).into_iter().map(|(_, id)| id).collect()
}

/// Assinatura atual do sólido `h`, se ele é um `Solid3D`.
pub(crate) fn assinatura_do_handle(host: &dyn HostApi, h: Handle) -> Option<u64> {
    match host.document().get_entity(h) {
        Some(EntityType::Solid3D(s)) => Some(assinatura(s)),
        _ => None,
    }
}

/// O sólido `h` do desenho, se é um `Solid3D`.
pub(crate) fn solido_do_handle(host: &dyn HostApi, h: Handle) -> Option<Solid3D> {
    match host.document().get_entity(h) {
        Some(EntityType::Solid3D(s)) => Some(s.clone()),
        _ => None,
    }
}

/// Peças de concreto livre do desenho, na ordem do id. Sólido sem registro, registro que não se lê, ou sólido
/// com assinatura diferente da guardada: erro que nomeia a peça (quem chama roda `atualizar_mudados` antes).
pub(crate) fn elementos_livres(host: &dyn HostApi) -> Result<Vec<ElementoBim>, String> {
    let mut saida = Vec::new();
    for (h, id) in handles_livres(host) {
        let registro = ler(host, &id)?.ok_or_else(|| {
            format!("o concreto `{id}` não tem registro no desenho; rode TRS_CONCRETO nele")
        })?;
        let atual = assinatura_do_handle(host, h).unwrap_or_default();
        if registro.handle != h {
            return Err(format!(
                "o concreto `{id}` não tem registro no desenho; rode TRS_CONCRETO nele"
            ));
        }
        if atual != registro.assinatura {
            return Err(format!(
                "o concreto `{id}` mudou depois da última leitura; rode TRS_CONCRETO nele"
            ));
        }
        saida.push(registro.elemento());
    }
    Ok(saida)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::FakeHost;
    use civil_bim::PlanoFace;

    fn preparado_caixa() -> SolidoPreparado {
        let vertices = [
            [0.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
            [4.0, 3.0, 0.0],
            [0.0, 3.0, 0.0],
            [0.0, 0.0, 2.0],
            [4.0, 0.0, 2.0],
            [4.0, 3.0, 2.0],
            [0.0, 3.0, 2.0],
        ];
        let faces: Vec<Vec<usize>> = vec![
            vec![0, 2, 1],
            vec![0, 3, 2],
            vec![4, 5, 6],
            vec![4, 6, 7],
            vec![0, 1, 5],
            vec![0, 5, 4],
            vec![2, 3, 7],
            vec![2, 7, 6],
            vec![1, 2, 6],
            vec![1, 6, 5],
            vec![0, 4, 7],
            vec![0, 7, 3],
        ];
        let planos: Vec<PlanoFace> = Vec::new();
        civil_bim::preparar_solido(&vertices, &faces, &planos, true)
            .unwrap_or_else(|e| panic!("{e}"))
    }

    fn registro_caixa(id: &str) -> Registro {
        Registro::novo(
            id,
            "Térreo",
            30.0,
            true,
            Handle::new(0x2A),
            0xDEAD_BEEF_0000_0001,
            &preparado_caixa(),
        )
    }

    fn entradas_de(registro: &Registro) -> Vec<XRecordEntry> {
        entradas_do_registro(registro).unwrap_or_default()
    }

    fn com_linha(entradas: &[XRecordEntry], indice: usize, linha: &str) -> Vec<XRecordEntry> {
        let mut saida = entradas.to_vec();
        if let Some(e) = saida.get_mut(indice) {
            *e = XRecordEntry::string(1, linha.to_owned());
        }
        saida
    }

    #[test]
    fn ida_e_volta_da_caixa_e_exata() {
        let original = registro_caixa("C1");
        let entradas = entradas_de(&original);
        let lido = registro_de_entradas(&entradas, "C1").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(lido, original);
    }

    #[test]
    fn ida_e_volta_com_numeros_de_utm_e_bits_exatos() {
        let mut registro = registro_caixa("B7");
        registro.malha.vertices = vec![
            [650_000.123_456_789, 7_000_000.987_654_321, 401.000_000_1],
            [0.1, 0.2, 0.3],
            [-1e-7, 2.5e300, 0.0],
            [0.0, 0.0, 0.0],
        ];
        registro.malha.faces_triangulares = vec![[0, 1, 2], [1, 2, 3], [0, 2, 3], [0, 1, 3]];
        let lido =
            registro_de_entradas(&entradas_de(&registro), "B7").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            lido.malha.vertices[0][0].to_bits(),
            650_000.123_456_789_f64.to_bits()
        );
        assert_eq!(lido.malha.vertices[2][1].to_bits(), 2.5e300_f64.to_bits());
        assert_eq!(lido, registro);
    }

    #[test]
    fn cada_linha_ilegivel_da_erro() {
        // Índices da base: 0 = esquema, 1 = N, 2 = E, 3 = F, 4 = S, 5 = A, 6 = U, depois V e T.
        let base = entradas_de(&registro_caixa("C1"));
        let trocas: Vec<(usize, &str)> = vec![
            (1, "N|C2"),
            (2, "E"),
            (3, "F|trinta|25|Concreto C30"),
            (3, "F|30|25|Concreto|extra"),
            (4, "S|zz|0000000000000001|1"),
            (4, "S|2a|0000000000000001|2"),
            (5, "A|1|2|3"),
            (6, "U|nan"),
            (6, "U|"),
        ];
        for (indice, linha) in trocas {
            let trocado = com_linha(&base, indice, linha);
            assert!(
                registro_de_entradas(&trocado, "C1").is_err(),
                "a linha «{linha}» na posição {indice} devia dar erro"
            );
        }
        let acrescentadas = [
            "E|outro",
            "Z|algo",
            "semtracos",
            "V|1,2;3,4,5",
            "T|0,1,x",
            "T|0,1",
        ];
        for linha in acrescentadas {
            let mut com_extra = base.clone();
            com_extra.push(XRecordEntry::string(1, linha.to_owned()));
            assert!(
                registro_de_entradas(&com_extra, "C1").is_err(),
                "a linha «{linha}» no fim devia dar erro"
            );
        }
    }

    #[test]
    fn esquema_diferente_e_id_de_outro_sao_erro() {
        let mut entradas = entradas_de(&registro_caixa("C1"));
        if let Some(primeira) = entradas.first_mut() {
            *primeira = XRecordEntry::int16(70, 2);
        }
        assert!(registro_de_entradas(&entradas, "C1").is_err());
        assert!(registro_de_entradas(&entradas_de(&registro_caixa("C1")), "C9").is_err());
    }

    #[test]
    fn indice_fora_da_malha_e_erro() {
        let mut registro = registro_caixa("C1");
        registro.malha.faces_triangulares.push([0, 1, 99]);
        assert!(registro_de_entradas(&entradas_de(&registro), "C1").is_err());
    }

    #[test]
    fn nome_do_registro_tem_16_hexadecimais_minusculos() {
        let nome = nome_do_registro("C1");
        let sufixo = nome.strip_prefix("CONCRETO_").unwrap_or_default();
        assert_eq!(sufixo.len(), 16);
        assert!(
            sufixo
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_ne!(nome_do_registro("C1"), nome_do_registro("C2"));
    }

    #[test]
    fn gravar_ler_e_apagar_no_desenho() {
        let mut host = FakeHost::default();
        let registro = registro_caixa("C1");
        assert!(ler(&host, "C1").is_ok_and(|r| r.is_none()));
        gravar(&mut host, &registro).unwrap_or_else(|e| panic!("{e}"));
        assert!(ler(&host, "C1").is_ok_and(|r| r.as_ref() == Some(&registro)));
        apagar(&mut host, "C1").unwrap_or_else(|e| panic!("{e}"));
        assert!(ler(&host, "C1").is_ok_and(|r| r.is_none()));
    }

    #[test]
    fn registro_ilegivel_no_desenho_nomeia_o_concreto() {
        let mut host = FakeHost::default();
        let mut entradas = entradas_de(&registro_caixa("C1"));
        entradas.push(XRecordEntry::string(1, "Q|lixo".to_owned()));
        host.xrecords.insert(nome_do_registro("C1"), entradas);
        let erro = ler(&host, "C1").err().unwrap_or_default();
        assert!(
            erro.contains("`C1`") && erro.contains("TRS_CONCRETO"),
            "{erro}"
        );
    }

    #[test]
    fn restaurar_entradas_volta_o_que_estava() {
        let mut host = FakeHost::default();
        gravar(&mut host, &registro_caixa("C1")).unwrap_or_else(|e| panic!("{e}"));
        let antes = guardar_entradas(&host, "C1");
        let mudado = registro_caixa("C1");
        let mut novo = mudado.clone();
        novo.volume_m3 = 99.0;
        gravar(&mut host, &novo).unwrap_or_else(|e| panic!("{e}"));
        restaurar_entradas(&mut host, "C1", antes).unwrap_or_else(|e| panic!("{e}"));
        assert!(ler(&host, "C1").is_ok_and(|r| r.as_ref() == Some(&mudado)));
    }

    #[test]
    fn registro_existente_e_trocado_por_atualizacao_e_nao_por_criacao() {
        // Com a criação recusada, trocar um registro que já existe tem de passar pela atualização.
        let mut host = FakeHost::default();
        gravar(&mut host, &registro_caixa("C1")).unwrap_or_else(|e| panic!("{e}"));
        let antes = guardar_entradas(&host, "C1");
        host.falha_create = true;
        let mut novo = registro_caixa("C1");
        novo.volume_m3 = 99.0;
        gravar(&mut host, &novo).unwrap_or_else(|e| panic!("troca com criação recusada: {e}"));
        assert!(ler(&host, "C1").is_ok_and(|r| r.as_ref() == Some(&novo)));
        restaurar_entradas(&mut host, "C1", antes.clone())
            .unwrap_or_else(|e| panic!("restaurar com criação recusada: {e}"));
        assert!(
            ler(&host, "C1").is_ok_and(|r| r.is_some_and(|x| (x.volume_m3 - 99.0).abs() > 1e-9))
        );
        let criados = host
            .eventos
            .iter()
            .filter(|e| e.starts_with("create_xrecord:"))
            .count();
        assert_eq!(criados, 1, "só a 1ª gravação cria: {:?}", host.eventos);
    }

    #[test]
    fn linha_com_tamanho_grande_demais_e_recusada() {
        let mut registro = registro_caixa("C1");
        registro.pavimento = "x".repeat(70_000);
        assert!(entradas_do_registro(&registro).is_err());
    }

    #[test]
    fn nome_do_registro_e_o_fnv_dos_bytes_do_id_na_ordem() {
        assert_eq!(
            nome_do_registro("AB"),
            format!("CONCRETO_{:016x}", fnv1a("AB".bytes()))
        );
        assert_ne!(nome_do_registro("AB"), nome_do_registro("BA"));
    }

    #[test]
    fn fundo_desmarcado_sai_e_volta() {
        let mut registro = registro_caixa("C1");
        registro.fundo_no_terreno = false;
        let lido = registro_de_entradas(&entradas_de(&registro), "C1").expect("lê");
        assert!(!lido.fundo_no_terreno);
        assert_eq!(lido, registro);
    }

    #[test]
    fn indice_igual_ao_numero_de_vertices_e_erro() {
        let mut registro = registro_caixa("C1");
        let fora = registro.malha.vertices.len();
        registro.malha.faces_triangulares[0] = [fora, 0, 1];
        let entradas = entradas_de(&registro);
        assert!(registro_de_entradas(&entradas, "C1").is_err());
    }

    #[test]
    fn carimbo_com_id_vazio_nao_e_concreto_livre() {
        let mut host = FakeHost::default();
        let h = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        let mut registro = ocs_plugin_api::host::ExtendedDataRecord::new(APP_XDATA_BIM);
        registro.add_value(XDataValue::String(String::new()));
        registro.add_value(XDataValue::String("Concreto".to_owned()));
        assert!(host.write_record(h, registro));
        assert!(handles_livres(&host).is_empty());
    }

    #[test]
    fn mensagem_corta_a_linha_no_trecho() {
        let longa = "x".repeat(TRECHO_NA_MENSAGEM * 2);
        let entradas = vec![
            XRecordEntry::int16(70, VERSAO_ESQUEMA),
            XRecordEntry::string(1, longa),
        ];
        let erro = registro_de_entradas(&entradas, "B1")
            .err()
            .unwrap_or_default();
        assert!(
            erro.contains(&format!("«{}»", "x".repeat(TRECHO_NA_MENSAGEM))),
            "{erro}"
        );
    }

    #[test]
    fn indice_que_nao_le_e_indice_grande_sao_tratados_certo() {
        let ruim = vec![
            XRecordEntry::int16(70, VERSAO_ESQUEMA),
            XRecordEntry::string(1, "T|x,0,0".to_owned()),
        ];
        let erro = registro_de_entradas(&ruim, "B1").err().unwrap_or_default();
        assert!(erro.contains("índice inválido"), "{erro}");
        let grande = vec![
            XRecordEntry::int16(70, VERSAO_ESQUEMA),
            XRecordEntry::string(1, "T|300,0,0".to_owned()),
        ];
        let erro = registro_de_entradas(&grande, "B1")
            .err()
            .unwrap_or_default();
        assert!(!erro.contains("índice inválido"), "{erro}");
    }

    #[test]
    fn linha_repetida_nomeia_a_linha() {
        let dup = vec![
            XRecordEntry::int16(70, VERSAO_ESQUEMA),
            XRecordEntry::string(1, "N|B1".to_owned()),
            XRecordEntry::string(1, "N|B1".to_owned()),
        ];
        let erro = registro_de_entradas(&dup, "B1").err().unwrap_or_default();
        assert!(erro.contains("linha repetida «N|B1»"), "{erro}");
    }

    #[test]
    fn restaurar_grava_por_criacao_quando_o_registro_nao_existe() {
        let mut host = FakeHost {
            falha_update: Some(nome_do_registro("B9")),
            ..Default::default()
        };
        let entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA)];
        restaurar_entradas(&mut host, "B9", Some(entradas)).expect("cria");
        assert!(host.xrecords.contains_key(&nome_do_registro("B9")));
    }

    #[test]
    fn registro_novo_guarda_o_que_recebe_e_o_elemento_mostra_a_fôrma() {
        let preparado = preparado_caixa();
        let r = Registro::novo("B1", "Térreo", 30.0, true, Handle::new(7), 99, &preparado);
        assert_eq!(r.handle, Handle::new(7));
        assert_eq!(r.assinatura, 99);
        assert!(r.fundo_no_terreno);
        assert_eq!(r.volume_m3, preparado.volume_m3);
        assert_eq!(r.nome_material, "Concreto C30");
        match r.elemento() {
            ElementoBim::SolidoLivre {
                pavimento,
                area_forma_m2,
                material,
                ..
            } => {
                assert_eq!(pavimento, "Térreo");
                assert!((area_forma_m2 - r.areas.forma_m2()).abs() < 1e-9);
                assert_eq!(material.fck_mpa, 30.0);
            }
            outro => panic!("elemento inesperado: {outro:?}"),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_forma {
    use super::*;
    use crate::teste_host::FakeHost;

    /// Grava um `CONCRETO_` qualquer do id `id` (o conteúdo não importa para apagar).
    fn gravar_concreto(host: &mut FakeHost, id: &str) {
        let nome = nome_do_registro(id);
        host.create_xrecord(
            DICIONARIO,
            &nome,
            vec![XRecordEntry::string(1, format!("N|{id}"))],
        )
        .expect("cria o concreto de teste");
    }

    /// Grava um `FORMA_` qualquer do concreto `id`, como a leitura da forma faz.
    fn gravar_forma(host: &mut FakeHost, id: &str) {
        let nome = forma_registro::nome_da_forma(id);
        host.create_xrecord(
            DICIONARIO,
            &nome,
            vec![XRecordEntry::string(1, format!("N|{id}"))],
        )
        .expect("cria a forma de teste");
    }

    fn tem_forma(host: &FakeHost, id: &str) -> bool {
        host.read_xrecord(DICIONARIO, &forma_registro::nome_da_forma(id))
            .is_ok()
    }

    #[test]
    fn apagar_tira_a_forma_junto_com_o_concreto() {
        let mut host = FakeHost::default();
        gravar_concreto(&mut host, "B1");
        gravar_forma(&mut host, "B1");
        apagar(&mut host, "B1").expect("apaga");
        assert!(
            host.read_xrecord(DICIONARIO, &nome_do_registro("B1"))
                .is_err()
        );
        assert!(!tem_forma(&host, "B1"), "a forma não fica para trás");
    }

    #[test]
    fn orfao_apagado_pelo_nome_tira_a_forma_do_mesmo_hash() {
        let mut host = FakeHost::default();
        gravar_concreto(&mut host, "B1");
        gravar_forma(&mut host, "B1");
        apagar_nome(&mut host, &nome_do_registro("B1")).expect("apaga o órfão");
        assert!(!tem_forma(&host, "B1"), "a forma do órfão some");
    }

    #[test]
    fn apagar_sem_forma_nao_e_erro() {
        let mut host = FakeHost::default();
        gravar_concreto(&mut host, "B1");
        apagar(&mut host, "B1").expect("apaga sem forma");
        assert!(!tem_forma(&host, "B1"));
    }
}

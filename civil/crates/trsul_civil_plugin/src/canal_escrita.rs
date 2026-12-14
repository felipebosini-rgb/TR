//! Escrita das peças do canal e das seções no desenho (passo 4C, C5). É a única parte dos comandos
//! `TRS_CANALDESVIO` e `TRS_SECOES` que fala com o host: apaga as entidades anteriores da mesma
//! família (pelo carimbo), cria as camadas, adiciona as peças em lotes e fecha o grupo de desfazer.
//!
//! Cada entidade sai com o carimbo `TRSUL_CIVIL` já em `common.extended_data` (S1: o XDATA sobrevive
//! em todos os tipos). Gravar um a um com `write_record` custaria 14 s para 20 000 entidades.

use ocs_plugin_api::host::document::entities::{
    BoundaryEdge, BoundaryPath, Face3D, Hatch, Line, LwPolyline, Polyline3D, PolylineEdge, Text,
};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    EntityType, ExtendedDataRecord, Handle, HostApi, LayerConfig, XDataValue,
};

use civil_base::Estaca;
use civil_cli::estaca_texto;
use civil_cli::formato::fixo;

use crate::desenho_canal::{Forma, Peca};

/// Aplicação do XDATA que carimba as entidades deste plugin (igual à do LandXML e à do projeto).
pub(crate) const APP_XDATA: &str = "TRSUL_CIVIL";

/// Entidades por chamada de `add_entities`.
const LOTE: usize = 5000;

/// Camada com a flag de ligada/desligada: `(nome, desligada)`.
pub(crate) type Camada = (&'static str, bool);

/// O que se desenhou: camadas criadas nesta rodada, avisos (hachura recusada) e faces de escavação.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Desenhado {
    /// Camadas que este desenho criou (as que já existiam não entram).
    pub camadas_criadas: Vec<&'static str>,
    /// Avisos sem o prefixo `aviso:`.
    pub avisos: Vec<String>,
    /// Faces de escavação de fato desenhadas.
    pub faces: usize,
    /// Faces do terreno final (classe `CANAL_TERRENO_FINAL`) de fato desenhadas.
    pub faces_terreno_final: usize,
}

/// Entidade pronta para `add_entities`, com o que o aviso e a contagem precisam.
struct Entrada {
    entidade: EntityType,
    classe: &'static str,
    hachura: bool,
    estaca: Option<f64>,
}

/// Vértice 3D a partir de coordenadas.
fn v3(p: [f64; 3]) -> Vector3 {
    Vector3::new(p[0], p[1], p[2])
}

/// Carimbo `[String classe, Integer16(1)]`; com estaca, `String` `fixo(m, 3)`; com
/// registro (`ACESSO_NN`), `String` do registro no fim.
fn carimbo(classe: &str, estaca: Option<f64>, marca_registro: Option<&str>) -> ExtendedDataRecord {
    let mut registro = ExtendedDataRecord::new(APP_XDATA);
    registro.add_value(XDataValue::String(classe.into()));
    registro.add_value(XDataValue::Integer16(1));
    if let Some(m) = estaca {
        registro.add_value(XDataValue::String(fixo(m, 3)));
    }
    if let Some(reg) = marca_registro {
        registro.add_value(XDataValue::String(reg.into()));
    }
    registro
}

/// Monta a entidade da peça na camada certa, com o carimbo no `common`.
fn entidade(peca: &Peca, marca_registro: Option<&str>) -> EntityType {
    let mut entidade = match &peca.forma {
        Forma::Poli3d(pontos) => {
            let v: Vec<Vector3> = pontos.iter().map(|p| v3(*p)).collect();
            EntityType::Polyline3D(Polyline3D::from_points(v))
        }
        Forma::Poli2d { pontos, fechada } => {
            let mut linha = LwPolyline::new();
            for p in pontos {
                linha.add_point(Vector2::new(p[0], p[1]));
            }
            linha.is_closed = *fechada;
            EntityType::LwPolyline(linha)
        }
        Forma::Linha(a, b) => EntityType::Line(Line::from_points(v3(*a), v3(*b))),
        Forma::Texto {
            ponto,
            altura,
            rotacao,
            valor,
        } => {
            let mut texto = Text::with_value(valor.as_str(), v3(*ponto));
            texto.height = *altura;
            texto.rotation = *rotacao;
            EntityType::Text(texto)
        }
        Forma::Face([a, b, c]) => EntityType::Face3D(Face3D::new(v3(*a), v3(*b), v3(*c), v3(*c))),
        Forma::Hachura(pontos) => {
            let vertices: Vec<Vector2> = pontos.iter().map(|p| Vector2::new(p[0], p[1])).collect();
            let mut caminho = BoundaryPath::external();
            caminho.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(vertices, true)));
            let mut hachura = Hatch::solid();
            hachura.add_path(caminho);
            EntityType::Hatch(Box::new(hachura))
        }
    };
    entidade.common_mut().layer = peca.camada.into();
    entidade.common_mut().extended_data.add_record(carimbo(
        peca.classe,
        peca.estaca,
        marca_registro,
    ));
    entidade
}

/// `true` se a entidade tem carimbo `TRSUL_CIVIL` com uma das classes dadas (e, quando
/// `marca_registro` é `Some`, termina com o nome do registro).
fn tem_classe(
    host: &dyn HostApi,
    handle: Handle,
    classes: &[&str],
    marca_registro: Option<&str>,
) -> bool {
    let Some(record) = host.read_record(handle, APP_XDATA) else {
        return false;
    };
    let Some(XDataValue::String(classe)) = record.values.first() else {
        return false;
    };
    if !classes.contains(&classe.as_str()) {
        return false;
    }
    match marca_registro {
        None => true,
        Some(reg) => record.values.last() == Some(&XDataValue::String(reg.to_owned())),
    }
}

/// Desenha as peças: num grupo de desfazer, apaga as anteriores das `classes`, cria as camadas e
/// adiciona as entidades em lotes. Falha antes de desenhar (apagar) ou no meio (entidade recusada)
/// dá erro; no meio, as criadas nesta rodada saem. O grupo fecha sempre.
///
/// Só os testes usam esta forma (D3 tirou a última chamada de produção, do `cava.rs` antigo).
///
/// # Erros
/// Falha ao apagar as anteriores (camada travada), ou entidade recusada pelo desenho.
#[cfg(test)]
pub(crate) fn desenhar(
    host: &mut dyn HostApi,
    rotulo: &str,
    classes: &[&str],
    pecas: &[Peca],
    camadas: &[Camada],
    comprimento: f64,
) -> Result<Desenhado, String> {
    desenhar_em(
        host,
        rotulo,
        classes,
        None,
        None,
        pecas,
        camadas,
        comprimento,
        "CANAL_ESCAVACAO",
        "CANAL_TERRENO_FINAL",
    )
}

/// Versão parametrizada de [`desenhar`] com filtro de registro no XDATA e classes de faces.
///
/// `antes`: `(registro, texto)` gravado no XRecord dentro do mesmo grupo de desfazer, antes do
/// desenho (um UNDO desfaz a gravação e o desenho juntos). Se a gravação falhar, nada é desenhado.
#[allow(clippy::too_many_arguments)]
pub(crate) fn desenhar_em(
    host: &mut dyn HostApi,
    rotulo: &str,
    classes: &[&str],
    marca_registro: Option<&str>,
    antes: Option<(&str, &str)>,
    pecas: &[Peca],
    camadas: &[Camada],
    comprimento: f64,
    classe_escavacao: &str,
    classe_terreno_final: &str,
) -> Result<Desenhado, String> {
    host.begin_undo_group(rotulo);
    let mut mudou = false;
    if let Some((registro, texto)) = antes {
        if let Err(motivo) = crate::projeto::gravar_registro(host, registro, texto) {
            host.end_undo_group();
            return Err(motivo);
        }
        mudou = true;
    }
    let resultado = desenhar_no_grupo(
        host,
        classes,
        marca_registro,
        pecas,
        camadas,
        comprimento,
        classe_escavacao,
        classe_terreno_final,
        &mut mudou,
    );
    host.end_undo_group();
    // Se o comando já apagou ou criou entidades e depois falhou, o desenho mudou: fica sujo assim mesmo.
    if resultado.is_ok() || mudou {
        host.set_dirty();
    }
    resultado
}

/// `mudou` vira `true` assim que alguma entidade do desenho foi apagada ou criada, mesmo que depois dê
/// erro. Camadas criadas não contam.
#[allow(clippy::too_many_arguments)]
pub(crate) fn desenhar_no_grupo(
    host: &mut dyn HostApi,
    classes: &[&str],
    marca_registro: Option<&str>,
    pecas: &[Peca],
    camadas: &[Camada],
    comprimento: f64,
    classe_escavacao: &str,
    classe_terreno_final: &str,
    mudou: &mut bool,
) -> Result<Desenhado, String> {
    let velhos: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| tem_classe(host, *h, classes, marca_registro))
        .collect();
    // Em lotes de `LOTE`: apagar milhares de entidades numa chamada passa do tempo do plugin.
    for lote in velhos.chunks(LOTE) {
        // Uma resposta de tamanho diferente do lote (falha no caminho da base) conta como falha.
        let total = lote.len();
        let apagadas = host.remove_entities(lote.to_vec());
        // Uma resposta de tamanho errado conta como «pode ter apagado».
        *mudou |= apagadas.len() != total || apagadas.iter().any(|apagou| *apagou);
        if apagadas.len() != total || apagadas.iter().any(|apagou| !*apagou) {
            return Err("não foi possível apagar as anteriores (camada travada?)".to_owned());
        }
    }

    let mut desenhado = Desenhado::default();
    for &(nome, desligada) in camadas {
        let config = LayerConfig {
            name: nome.into(),
            off: desligada.then_some(true),
            ..Default::default()
        };
        if host.add_layer(config).is_some() {
            desenhado.camadas_criadas.push(nome);
        }
    }

    let mut restante: Vec<Entrada> = pecas
        .iter()
        .map(|p| Entrada {
            entidade: entidade(p, marca_registro),
            classe: p.classe,
            hachura: matches!(p.forma, Forma::Hachura(_)),
            estaca: p.estaca,
        })
        .collect();
    let mut criadas: Vec<Handle> = Vec::new();
    while !restante.is_empty() {
        let cauda = restante.split_off(restante.len().min(LOTE));
        let lote = std::mem::replace(&mut restante, cauda);
        let metas: Vec<(&'static str, bool, Option<f64>)> = lote
            .iter()
            .map(|e| (e.classe, e.hachura, e.estaca))
            .collect();
        let entidades: Vec<EntityType> = lote.into_iter().map(|e| e.entidade).collect();
        let handles = host.add_entities(entidades);
        // Sem um handle por entidade (resposta curta do host), as que faltam contam como recusadas:
        // o zip abaixo para na menor lista.
        let mut recusadas = metas.len().saturating_sub(handles.len());
        for (handle, (classe, hachura, estaca)) in handles.iter().zip(metas) {
            if !handle.is_null() {
                criadas.push(*handle);
                *mudou = true;
                if classe == classe_escavacao {
                    desenhado.faces += 1;
                } else if classe == classe_terreno_final {
                    desenhado.faces_terreno_final += 1;
                }
            } else if hachura {
                let onde =
                    estaca.map_or_else(String::new, |m| estaca_texto(Estaca(m), comprimento));
                desenhado
                    .avisos
                    .push(format!("estaca {onde}: hachura não desenhada"));
            } else {
                recusadas += 1;
            }
        }
        if recusadas > 0 {
            host.remove_entities(criadas);
            return Err(format!(
                "o desenho não aceitou {recusadas} entidades; as desta rodada foram apagadas e as \
                 anteriores já saíram: rode de novo ou desfaça"
            ));
        }
    }
    Ok(desenhado)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::desenho_canal::{Forma, Peca};
    use crate::teste_host::FakeHost;

    fn faces(n: usize) -> Vec<Peca> {
        (0..n)
            .map(|i| {
                let x = i as f64;
                Peca {
                    classe: "CANAL_TERRENO_FINAL",
                    camada: "TRS-DESVIO-TERRENO-FINAL",
                    estaca: None,
                    lado: None,
                    forma: Forma::Face([[x, 0.0, 0.0], [x + 1.0, 0.0, 0.0], [x, 1.0, 0.0]]),
                }
            })
            .collect()
    }

    #[test]
    fn apagar_as_anteriores_em_lotes_de_5000() {
        // 12 001 entidades da rodada anterior: três chamadas (5000, 5000, 2001), nunca uma só
        let mut h = FakeHost::default();
        let pecas = faces(12_001);
        let classes = ["CANAL_TERRENO_FINAL"];
        desenhar(&mut h, "t", &classes, &pecas, &[], 1.0).unwrap();
        assert!(h.lotes_removidos.is_empty(), "{:?}", h.lotes_removidos);
        desenhar(&mut h, "t", &classes, &pecas, &[], 1.0).unwrap();
        assert_eq!(h.lotes_removidos, vec![5000, 5000, 2001]);
        assert_eq!(h.doc.entities().count(), 12_001);
    }

    #[test]
    fn falha_no_segundo_lote_e_erro_e_deixa_o_desenho_sujo() {
        // o 1º lote apaga, o 2º volta vazio: erro de camada travada, `mudou` (sujo) mesmo assim
        let mut h = FakeHost::default();
        let pecas = faces(6000);
        let classes = ["CANAL_TERRENO_FINAL"];
        desenhar(&mut h, "t", &classes, &pecas, &[], 1.0).unwrap();
        h.sujo = false;
        h.lotes_removidos.clear();
        // só o 1º lote passa: depois dele, remoções voltam vazias
        h.remocao_vazia_depois_de = Some(1);
        let r = desenhar(&mut h, "t", &classes, &pecas, &[], 1.0);
        assert_eq!(
            r.unwrap_err(),
            "não foi possível apagar as anteriores (camada travada?)"
        );
        assert!(
            h.sujo,
            "apagou o 1º lote e não marcou o desenho como alterado"
        );
    }
}

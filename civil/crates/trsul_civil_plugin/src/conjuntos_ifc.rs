//! Conjuntos de armadura do desenho para o IFC de saída (Parte 5B).
//!
//! Um [`ConjuntoIfc`] por conjunto modelado (registro `ARMADURA_CONJUNTOS`, malhas inclusive) e, quando o usuário
//! pede «Todas» as barras, um por tamanho das posições da lista do Revit e das avulsas (XRecord `ARMADURAS`), achado
//! pela posição. A peça de cada conjunto modelado é o nome digitado no lançamento (guardado nos dados da janela, ou
//! na linha `M|` da malha); vazio, a biblioteca de IFC acha a peça pela posição geométrica.

use std::collections::{BTreeMap, BTreeSet};

use aco_lista::conjunto::ConjuntoModelado;
use aco_lista::{Aco, PosicaoLista};
use civil_bim::{AcoTipoBim, BarraBim, ConjuntoIfc};
use ocs_plugin_api::host::HostApi;

use crate::armar;
use crate::armar_dwg::{self, DadosPeca};
use crate::armar_ifc;
use crate::armar_revit::CHAVE_NOME;
use crate::conjunto_dwg;
use crate::conjunto_janela;
use crate::conjunto_janela::CampoJanela;
use crate::malha_dwg;

/// Nome da peça de cada conjunto modelado do desenho (id do conjunto → nome), só dos não vazios. Lê os dados da
/// janela das barras (`ARMADURA_CONJUNTOS_JANELA`), os das malhas (`ARMADURA_MALHAS`) e os das armações de peça
/// (`ARMADURA_PECAS`): o nome de uma malha ou de uma armação de peça vale para todos os conjuntos da faixa dela. Sem os
/// campos (desenho antigo), o mapa fica vazio e não há erro. Linha ilegível em qualquer dos três registros não é erro
/// (I5): o nome dela não entra no mapa, e os conjuntos dela saem pela posição (ou sem peça); quem conta essas linhas é
/// [`linhas_ilegiveis`]. Cabeçalho ilegível de um dos três registros vale como registro sem nome nenhum (m3): não para a
/// exportação, e os outros registros são lidos normalmente.
pub(crate) fn nomes_de_peca(host: &dyn HostApi) -> Result<BTreeMap<u32, String>, String> {
    let dados = conjunto_janela::ler_tolerante(host).map_or_else(|_| Vec::new(), |(d, _)| d);
    let malhas = malha_dwg::ler(host).unwrap_or_default();
    let mut nomes: BTreeMap<u32, String> = BTreeMap::new();
    for d in &dados {
        let nome = conjunto_janela::nome_dos_campos(&d.campos);
        if !nome.is_empty() {
            nomes.insert(d.id, nome);
        }
    }
    if malhas
        .legiveis
        .iter()
        .any(|m| !conjunto_janela::nome_dos_campos(&m.campos).is_empty())
    {
        let registro = conjunto_dwg::ler_registro(host)?;
        for m in &malhas.legiveis {
            let nome = conjunto_janela::nome_dos_campos(&m.campos);
            if nome.is_empty() {
                continue;
            }
            for c in registro.conjuntos.iter().filter(|c| m.contem(c.id)) {
                nomes.insert(c.id, nome.clone());
            }
        }
    }
    // Armação de peça (TRS_ARMAR): todo conjunto na faixa dela leva o nome da peça, que é o id BIM ou o texto do IFC
    // do Revit (o mesmo que o campo «Peça de concreto no IFC» daria). Cabeçalho ilegível não para a exportação.
    let armacoes = armar_dwg::ler(host).unwrap_or_default();
    if !armacoes.legiveis.is_empty() {
        let registro = conjunto_dwg::ler_registro(host)?;
        let do_revit: Vec<(&DadosPeca, &str)> = armacoes
            .legiveis
            .iter()
            .filter(|p| registro.conjuntos.iter().any(|c| p.contem(c.id)))
            .filter_map(|p| nome_do_revit_guardado(p).map(|nome| (p, nome)))
            .collect();
        let ids_bim: Vec<String> = if do_revit.is_empty() {
            Vec::new()
        } else {
            armar::elementos_do_projeto(host).map_or_else(
                |_| Vec::new(),
                |elementos| elementos.iter().map(|e| minusculo(e.id())).collect(),
            )
        };
        for p in &armacoes.legiveis {
            // Peça do Revit: o nome dela (`_nome`) se houver e não for vazio; senão, o texto da origem, como antes.
            let nome = match nome_do_revit_guardado(p) {
                Some(nome) if nome_ambiguo(p, nome, &do_revit, &ids_bim) => {
                    format!("{nome} ({})", p.origem.texto())
                }
                Some(nome) => nome.to_owned(),
                None => p.origem.texto().to_owned(),
            };
            for c in registro.conjuntos.iter().filter(|c| p.contem(c.id)) {
                nomes.insert(c.id, nome.clone());
            }
        }
    }
    Ok(nomes)
}

/// Nome do Revit guardado na armação de peça do IFC (`_nome`), se há e não é vazio.
fn nome_do_revit_guardado(p: &DadosPeca) -> Option<&str> {
    p.campos.iter().find_map(|(chave, campo)| match campo {
        CampoJanela::Texto(t) if chave == CHAVE_NOME && !t.is_empty() => Some(t.as_str()),
        _ => None,
    })
}

/// Nome aparado e em minúsculas, como a exportação compara o nome digitado com o id das peças BIM.
fn minusculo(nome: &str) -> String {
    nome.trim().to_lowercase()
}

/// `true` se o nome do Revit não diz sozinho qual é a peça: outra armação do Revit tem o mesmo nome (peça diferente: o
/// mesmo `k` com outro número do IFC), ou uma peça BIM do desenho tem esse id. Sem separar, as duas sairiam num grupo só,
/// ou as barras do Revit entrariam no peso de aço da peça BIM.
fn nome_ambiguo(
    p: &DadosPeca,
    nome: &str,
    do_revit: &[(&DadosPeca, &str)],
    ids_bim: &[String],
) -> bool {
    let nome = minusculo(nome);
    if ids_bim.contains(&nome) {
        return true;
    }
    let minha = armar_ifc::ler_origem_ifc(p.origem.texto());
    do_revit.iter().any(|(outra, o_nome)| {
        let dela = armar_ifc::ler_origem_ifc(outra.origem.texto());
        let mesma_parte =
            matches!((&minha, &dela), (Some((a, i)), Some((b, j))) if i == j && a != b);
        outra.id != p.id && minusculo(o_nome) == nome && mesma_parte
    })
}

/// Quantas linhas de dados de janela (`ARMADURA_CONJUNTOS_JANELA`), de malhas (`ARMADURA_MALHAS`) e de armações de peça
/// (`ARMADURA_PECAS`) não se leem. Cabeçalho ilegível conta como uma linha em cada registro (a mesma conta de
/// [`crate::barra::ilegiveis_do_desenho`]). A exportação segue com elas (I5) e a mensagem final conta esse número.
pub(crate) fn linhas_ilegiveis(host: &dyn HostApi) -> usize {
    crate::barra::ilegiveis_do_desenho(host) + crate::armar_dwg::ilegiveis(host)
}

/// Os conjuntos de armadura do desenho para o IFC, na ordem de N; no mesmo N, primeiro os modelados (por id) e depois
/// os da lista do Revit (por tamanho). Com `so_trsul`, só os modelados (a lista do Revit nem é lida). Erro de leitura
/// sai com o motivo, e nada é montado.
///
/// Os modelados de um mesmo N saem com o comprimento unitário, as cotas e o formato do primeiro deles (o de menor id,
/// como o quadro em `compor`); cada um leva a quantidade e os eixos dele. Motivo (B1): a chave do N arredonda as cotas
/// a 0,1 mm, mas o comprimento arredonda ao cm por conjunto; sem isto, o mesmo N sairia com 301 num conjunto e 302 no
/// outro, e o leitor devolveria `n_gravado = false`.
pub(crate) fn conjuntos_do_desenho(
    host: &dyn HostApi,
    so_trsul: bool,
) -> Result<Vec<ConjuntoIfc>, String> {
    let registro = conjunto_dwg::ler_registro(host)?;
    let nomes = nomes_de_peca(host)?;
    let passo_rad = conjunto_dwg::PASSO_GRAUS.to_radians();
    let mut modelados: Vec<&ConjuntoModelado> = registro.conjuntos.iter().collect();
    modelados.sort_by_key(|c| c.id);
    let mut primeiros: BTreeMap<u32, &ConjuntoModelado> = BTreeMap::new();
    let mut saida: Vec<(u32, u8, ConjuntoIfc)> = Vec::new();
    for c in modelados {
        let primeiro = *primeiros.entry(c.pos).or_insert(c);
        let peca = nomes.get(&c.id).cloned().unwrap_or_default();
        saida.push((c.pos, 0, do_modelado(c, primeiro, peca, passo_rad)?));
    }
    if !so_trsul && let Some(lista) = conjunto_dwg::lista_do_desenho(host)? {
        let modelados_n: BTreeSet<u32> = registro.conjuntos.iter().map(|c| c.pos).collect();
        for p in &lista.posicoes {
            if modelados_n.contains(&p.pos) {
                return Err(format!(
                    "lista de armaduras inconsistente (N{} no Revit e num conjunto modelado)",
                    p.pos
                ));
            }
            for conjunto in da_posicao(p) {
                saida.push((p.pos, 1, conjunto));
            }
        }
    }
    saida.sort_by_key(|(n, origem, _)| (*n, *origem));
    Ok(saida.into_iter().map(|(_, _, c)| c).collect())
}

/// Eixos de cada barra de um conjunto modelado, em metros, no desenho: a conta que vai para o IFC (`do_modelado`).
/// A conferência de «já lançada» (I7) compara estes mesmos pontos com os eixos do arquivo. Erro sai com o N e o id.
pub(crate) fn eixos_do_modelado(
    c: &ConjuntoModelado,
    passo_rad: f64,
) -> Result<Vec<Vec<[f64; 3]>>, String> {
    c.eixos_m(passo_rad)
        .map_err(|erro| format!("conjunto N{} (id {}): {erro}", c.pos, c.id))
}

/// Conjunto modelado `c`: quantidade `n` e eixos de cada barra são dele; comprimento unitário, cotas e formato vêm de
/// `primeiro` (o de menor id do mesmo N, como no quadro). O peso é `n` de `c` vezes o comprimento de `primeiro` vezes a
/// massa nominal. Motivo (B1): o IFC de todos os conjuntos de um N tem de sair com os valores do quadro, não com os do
/// próprio arredondamento.
fn do_modelado(
    c: &ConjuntoModelado,
    primeiro: &ConjuntoModelado,
    peca: String,
    passo_rad: f64,
) -> Result<ConjuntoIfc, String> {
    let rotulo = format!("conjunto N{} (id {})", c.pos, c.id);
    let eixos = eixos_do_modelado(c, passo_rad)?;
    let comprimento = primeiro
        .c_unt_cm()
        .map_err(|erro| format!("{rotulo}: {erro}"))?;
    let n = c.distribuicao.n;
    let passo = c.distribuicao.passo_cm;
    let barra = BarraBim {
        id_elemento_bim: peca,
        posicao: format!("N{}", c.pos),
        aco_tipo: aco_tipo(c.aco),
        bitola_mm: c.bitola.diametro_mm(),
        quantidade: n,
        comprimento_cm: f64::from(comprimento),
        peso_kg: peso_kg(n, comprimento, c.bitola.massa_nominal_kg_m()),
        espacamento_cm: (n > 1 && passo > 0.0).then_some(passo),
        eixos,
    };
    Ok(ConjuntoIfc {
        barra,
        chave: format!("J{}", c.id),
        formato: primeiro.formato().to_owned(),
        parametros_cm: primeiro.parametros_cm(),
    })
}

/// Um conjunto por tamanho da posição da lista do Revit (sem divisão = um só, com a quantidade da posição). Os
/// eixos são fatiados na ordem dos tamanhos. Posição sem eixo válido sai sem forma, com a quantidade da lista.
/// Quantidade ajustada (`VAR.`) cuja soma dos tamanhos não bate com ela sai num conjunto só, sem forma, com a
/// quantidade da lista (I2). Cota ilegível (letra repetida ou dígito) sai sem cotas (m4).
fn da_posicao(p: &PosicaoLista) -> Vec<ConjuntoIfc> {
    let soma: u64 = p.conjuntos.iter().map(|t| u64::from(*t)).sum();
    let divisao_bate = p.conjuntos.is_empty() || soma == u64::from(p.quantidade);
    let tamanhos: Vec<u32> = if divisao_bate && !p.conjuntos.is_empty() {
        p.conjuntos.clone()
    } else {
        vec![p.quantidade]
    };
    let eixos_validos = divisao_bate
        && usize::try_from(p.quantidade).is_ok_and(|q| q == p.eixos.len())
        && p.eixos.iter().all(|e| e.len() >= 2);
    let parametros_cm = if cotas_legiveis(p) {
        p.parametros_cm.clone()
    } else {
        Vec::new()
    };
    let mut inicio = 0usize;
    let mut saida = Vec::with_capacity(tamanhos.len());
    for (k, tamanho) in tamanhos.iter().enumerate() {
        let tam = usize::try_from(*tamanho).unwrap_or(0);
        let fim = inicio.saturating_add(tam);
        let eixos = if eixos_validos {
            p.eixos
                .get(inicio..fim)
                .map(<[Vec<[f64; 3]>]>::to_vec)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        inicio = fim;
        let barra = BarraBim {
            id_elemento_bim: String::new(),
            posicao: format!("N{}", p.pos),
            aco_tipo: aco_tipo(p.aco),
            bitola_mm: p.bitola.diametro_mm(),
            quantidade: *tamanho,
            comprimento_cm: f64::from(p.c_unt_cm),
            peso_kg: peso_kg(*tamanho, p.c_unt_cm, p.bitola.massa_nominal_kg_m()),
            espacamento_cm: None,
            eixos,
        };
        saida.push(ConjuntoIfc {
            barra,
            chave: format!("P{}-{}", p.pos, k + 1),
            formato: p.formato.clone(),
            parametros_cm: parametros_cm.clone(),
        });
    }
    saida
}

/// Cotas que o IFC aceita: uma letra ASCII por cota, sem repetir (sem diferença de maiúsculas), como a conferência
/// do escritor de conjuntos. Cota fora disso não vai ao IFC (sai sem `ShapeParameter`).
fn cotas_legiveis(p: &PosicaoLista) -> bool {
    let mut letras: BTreeSet<char> = BTreeSet::new();
    p.parametros_cm
        .iter()
        .all(|(letra, _)| letra.is_ascii_alphabetic() && letras.insert(letra.to_ascii_lowercase()))
}

/// Quantas posições da lista do Revit têm cota ilegível (a mensagem final do IFC as conta, m4).
pub(crate) fn posicoes_sem_cotas_legiveis(lista: &aco_lista::ListaDeFerros) -> usize {
    lista.posicoes.iter().filter(|p| !cotas_legiveis(p)).count()
}

/// Peso do conjunto: `n` barras de `comprimento` cm pela massa nominal (kg/m).
fn peso_kg(n: u32, comprimento_cm: u32, massa_kg_m: f64) -> f64 {
    f64::from(n) * (f64::from(comprimento_cm) / 100.0) * massa_kg_m
}

fn aco_tipo(aco: Aco) -> AcoTipoBim {
    match aco {
        Aco::CA50 => AcoTipoBim::Ca50,
        Aco::CA60 => AcoTipoBim::Ca60,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use aco_lista::{Aco, Bitola, ListaDeFerros, PosicaoLista};
    use civil_bim::{ElementoBim, MaterialConcreto, VersaoIfc};
    use ocs_plugin_api::dialog::DialogValue;
    use ocs_plugin_api::host::document::entities::LwPolyline;
    use ocs_plugin_api::host::document::types::Vector2;
    use ocs_plugin_api::host::{EntityType, XRecordEntry, XRecordValue};

    use super::*;
    use crate::armaduras::{NOME_XRECORD, executar_ifc_com_caminho, lista_para_entradas};
    use crate::barra;
    use crate::bim::{
        COMANDO_EXPORTAR_IFC, XRECORD_BIM_EXPORTAR, criar_elemento, exportar_ifc_para_arquivo,
    };
    use crate::comandos;
    use crate::conjunto_janela::CampoJanela;
    use crate::teste_host::FakeHost;

    /// Pasta temporária que some ao sair do teste.
    struct PastaTemp(PathBuf);
    impl PastaTemp {
        fn nova(prefixo: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = std::env::temp_dir().join(format!(
                "trsul-conjuntos-ifc-{prefixo}-{}-{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).expect("criar temp dir");
            Self(dir)
        }
    }
    impl Drop for PastaTemp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn texto(s: &str) -> DialogValue {
        DialogValue::Text(s.to_owned())
    }

    fn escolha(index: usize) -> DialogValue {
        DialogValue::Choice {
            index,
            text: String::new(),
        }
    }

    /// Mapa da janela do `TRS_BARRA` por cotas: U 56 × 394 × 56, Ø12,5 CA-50, peça 3 m, cobrimento 5, espaçamento
    /// 15 (21 barras). `nome` vai no campo «Peça de concreto no IFC».
    fn mapa_u(nome: &str) -> HashMap<String, DialogValue> {
        let mut mapa: HashMap<String, DialogValue> = HashMap::new();
        mapa.insert("modo".into(), escolha(1));
        mapa.insert("plano".into(), escolha(0));
        mapa.insert("cota_ref".into(), texto("0"));
        mapa.insert("formato".into(), escolha(2));
        mapa.insert("aco".into(), escolha(0));
        mapa.insert("bitola".into(), escolha(4));
        mapa.insert("a".into(), texto("56"));
        mapa.insert("b".into(), texto("394"));
        mapa.insert("c".into(), texto("56"));
        mapa.insert("gancho_inicio".into(), escolha(0));
        mapa.insert("gancho_fim".into(), escolha(0));
        mapa.insert("cobrimento".into(), texto("5"));
        mapa.insert("peca".into(), texto("3"));
        mapa.insert("espacamento".into(), texto("15"));
        mapa.insert("quantidade".into(), texto(""));
        mapa.insert(conjunto_janela::ID_NOME_PECA.into(), texto(nome));
        mapa
    }

    /// Lança um conjunto pelo mesmo caminho do `TRS_BARRA` (janela, depois desenho), com o nome dado.
    fn lancar(host: &mut FakeHost, nome: &str) {
        let mapa = mapa_u(nome);
        let e = barra::escolhas_de(&mapa);
        barra::desenhar(
            host,
            &e,
            [0.0, 0.0, 0.0],
            conjunto_janela::campos_do_mapa(&mapa),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
    }

    /// Pilar BIM P1 (para o caminho «com peça»).
    fn pilar(host: &mut FakeHost) {
        criar_elemento(
            host,
            ElementoBim::PilarRetangular {
                id: "P1".into(),
                pavimento: "Térreo".into(),
                base: [0.0, 0.0, 0.0],
                largura: 0.40,
                profundidade: 0.50,
                altura: 3.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
        )
        .expect("criar pilar");
    }

    /// Grava a lista do Revit (XRecord `ARMADURAS`) com as posições dadas (`(pos, quantidade, conjuntos)`); com divisão,
    /// um eixo reto por barra.
    fn lista_revit(host: &mut FakeHost, posicoes: &[(u32, u32, Vec<u32>)]) {
        let lista = ListaDeFerros {
            posicoes: posicoes
                .iter()
                .map(|(pos, quantidade, conjuntos)| PosicaoLista {
                    pos: *pos,
                    aco: Aco::CA50,
                    bitola: Bitola::D12_5,
                    quantidade: *quantidade,
                    c_unt_cm: 300,
                    formato: "00".to_owned(),
                    parametros_cm: vec![('A', 300)],
                    avulsa: false,
                    ajustada: false,
                    quant_modelo: None,
                    c_unt_modelo_cm: None,
                    bitola_modelo: None,
                    // Com divisão em conjuntos, cada barra leva o seu eixo (o XRecord exige um por barra).
                    eixos: if conjuntos.is_empty() {
                        Vec::new()
                    } else {
                        (0..*quantidade)
                            .map(|k| vec![[0.0, f64::from(k), 0.0], [3.0, f64::from(k), 0.0]])
                            .collect()
                    },
                    conjuntos: conjuntos.clone(),
                })
                .collect(),
            avisos: Vec::new(),
        };
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&lista));
    }

    fn config_exportar(host: &mut FakeHost, caminho: &std::path::Path, extra: Option<&str>) {
        let mut entradas = vec![
            XRecordEntry {
                code: 1,
                value: XRecordValue::String(caminho.display().to_string()),
            },
            XRecordEntry {
                code: 1,
                value: XRecordValue::String("IFC4".to_owned()),
            },
        ];
        if let Some(extra) = extra {
            entradas.push(XRecordEntry {
                code: 1,
                value: XRecordValue::String(extra.to_owned()),
            });
        }
        host.xrecords
            .insert(XRECORD_BIM_EXPORTAR.to_owned(), entradas);
    }

    /// Número de `IFCREINFORCINGBAR` no texto STEP (uma entidade por linha, `#n=IFCREINFORCINGBAR(`).
    fn barras_ifc(texto: &str) -> usize {
        texto.matches("=IFCREINFORCINGBAR(").count()
    }

    #[test]
    fn nome_guardado_e_relido_pelo_nomes_de_peca() {
        let mut host = FakeHost::default();
        lancar(&mut host, "BL-1");
        let nomes = nomes_de_peca(&host).expect("nomes");
        assert_eq!(nomes.len(), 1);
        assert_eq!(nomes.get(&1).map(String::as_str), Some("BL-1"));
        // Reler: a janela reaberta com os dados do lançamento mostra o nome.
        let (dados, _) = conjunto_janela::ler_tolerante(&host).expect("ler");
        assert_eq!(conjunto_janela::nome_dos_campos(&dados[0].campos), "BL-1");
        let janela = barra::janela_barra("t", &dados[0].campos);
        let mostrado = janela
            .rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                ocs_plugin_api::dialog::DialogControl::Text { id, default, .. }
                    if id == conjunto_janela::ID_NOME_PECA =>
                {
                    Some(default.clone())
                }
                _ => None,
            });
        assert_eq!(mostrado.as_deref(), Some("BL-1"));
    }

    #[test]
    fn nome_com_separador_ou_longo_demais_e_recusado_com_o_prefixo() {
        let com_barra = vec![(
            conjunto_janela::ID_NOME_PECA.to_owned(),
            CampoJanela::Texto("a|b".into()),
        )];
        let erro = conjunto_janela::validar_nome_nos_campos(&com_barra, "TRS_BARRA")
            .expect_err("separador");
        assert!(erro.starts_with("TRS_BARRA: "), "{erro}");
        let longo = vec![(
            conjunto_janela::ID_NOME_PECA.to_owned(),
            CampoJanela::Texto("x".repeat(61)),
        )];
        assert!(conjunto_janela::validar_nome_nos_campos(&longo, "TRS_BARRA").is_err());
        let limite = vec![(
            conjunto_janela::ID_NOME_PECA.to_owned(),
            CampoJanela::Texto(format!("  {}  ", "x".repeat(60))),
        )];
        assert!(conjunto_janela::validar_nome_nos_campos(&limite, "TRS_BARRA").is_ok());
        for proibido in [";", "="] {
            let nome = vec![(
                conjunto_janela::ID_NOME_PECA.to_owned(),
                CampoJanela::Texto(format!("a{proibido}b")),
            )];
            assert!(
                conjunto_janela::validar_nome_nos_campos(&nome, "TRS_BARRA").is_err(),
                "«{proibido}» tem de ser recusado"
            );
        }
    }

    #[test]
    fn nome_gravado_vai_aparado_na_linha_do_desenho() {
        // m8: o espaço em volta do nome não vai para o desenho; a linha gravada sai igual à do nome sem espaços.
        let linhas = |h: &FakeHost| -> Vec<String> {
            h.xrecords
                .get(conjunto_janela::NOME_JANELA)
                .map(|es| {
                    es.iter()
                        .filter_map(|e| match &e.value {
                            XRecordValue::String(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut limpo = FakeHost::default();
        let mut sujo = FakeHost::default();
        lancar(&mut limpo, "BL-1");
        lancar(&mut sujo, "  BL-1  ");
        assert_eq!(linhas(&limpo), linhas(&sujo));
        assert!(
            linhas(&sujo).iter().any(|l| l.contains("nome_peca=t:BL-1")),
            "{:?}",
            linhas(&sujo)
        );
        assert!(!linhas(&sujo).iter().any(|l| l.contains("nome_peca=t:  ")));
    }

    #[test]
    fn desenho_antigo_sem_o_campo_le_nome_vazio_sem_erro() {
        let mut host = FakeHost::default();
        lancar(&mut host, "");
        // Linhas do desenho sem a chave do nome (desenho de antes da 5B): tira o campo das linhas gravadas.
        for x in host
            .xrecords
            .get_mut(conjunto_janela::NOME_JANELA)
            .expect("janela")
            .iter_mut()
        {
            if let XRecordValue::String(s) = &mut x.value {
                *s = s
                    .split(';')
                    .filter(|campo| !campo.starts_with("nome_peca="))
                    .collect::<Vec<_>>()
                    .join(";");
            }
        }
        let (dados, _) = conjunto_janela::ler_tolerante(&host).expect("ler");
        assert!(
            dados
                .iter()
                .all(|d| conjunto_janela::nome_dos_campos(&d.campos).is_empty())
        );
        assert!(
            host.xrecords
                .get(conjunto_janela::NOME_JANELA)
                .is_some_and(|es| es.iter().all(
                    |e| !matches!(&e.value, XRecordValue::String(s) if s.contains("nome_peca"))
                )),
            "o campo tem de sair das linhas do host"
        );
        assert!(nomes_de_peca(&host).expect("nomes").is_empty());
        let conjuntos = conjuntos_do_desenho(&host, true).expect("conjuntos");
        assert_eq!(conjuntos.len(), 1);
        assert_eq!(conjuntos[0].barra.id_elemento_bim, "");
    }

    #[test]
    fn conjuntos_do_desenho_juntam_revit_avulsa_e_modelados_em_ordem_de_n() {
        let mut host = FakeHost::default();
        // N1 do Revit com dois tamanhos; depois, dois conjuntos modelados (ganham N2, o maior N da lista + 1).
        lista_revit(&mut host, &[(1, 5, vec![2, 3])]);
        lancar(&mut host, "");
        lancar(&mut host, "");
        // Avulsa N9 entra depois, sem mudar a numeração dos modelados.
        lista_revit(&mut host, &[(1, 5, vec![2, 3]), (9, 4, Vec::new())]);
        let registro = conjunto_dwg::ler_registro(&host).expect("registro");
        let n = registro.conjuntos[0].distribuicao.n;
        let todos = conjuntos_do_desenho(&host, false).expect("todos");
        let chaves: Vec<&str> = todos.iter().map(|c| c.chave.as_str()).collect();
        assert_eq!(chaves, vec!["P1-1", "P1-2", "J1", "J2", "P9-1"]);
        let quantidades: Vec<u32> = todos.iter().map(|c| c.barra.quantidade).collect();
        assert_eq!(quantidades, vec![2, 3, n, n, 4]);
        let so_trsul = conjuntos_do_desenho(&host, true).expect("so trsul");
        let chaves: Vec<&str> = so_trsul.iter().map(|c| c.chave.as_str()).collect();
        assert_eq!(chaves, vec!["J1", "J2"]);
    }

    #[test]
    fn conjunto_com_peca_pelo_nome_leva_o_nome_no_barra() {
        let mut host = FakeHost::default();
        lancar(&mut host, "BL-1");
        lancar(&mut host, "");
        let conjuntos = conjuntos_do_desenho(&host, true).expect("conjuntos");
        assert_eq!(conjuntos[0].barra.id_elemento_bim, "BL-1");
        assert_eq!(conjuntos[1].barra.id_elemento_bim, "");
        assert_eq!(conjuntos[0].barra.espacamento_cm, Some(14.4375));
        assert_eq!(conjuntos[0].barra.quantidade, conjuntos[1].barra.quantidade);
    }

    #[test]
    fn exportar_sem_peca_bim_grava_um_ifc_com_um_conjunto() {
        let pasta = PastaTemp::nova("sem-peca");
        let caminho = pasta.0.join("sem-peca.ifc");
        let mut host = FakeHost::default();
        lancar(&mut host, "");
        exportar_ifc_para_arquivo(&mut host, &caminho, VersaoIfc::Ifc4, "", false)
            .expect("exportar");
        let texto = std::fs::read_to_string(&caminho).expect("ler IFC");
        assert_eq!(barras_ifc(&texto), 1);
        assert!(!texto.contains("=IFCELEMENTASSEMBLY("), "{texto}");
        let info = host.infos.last().cloned().unwrap_or_default();
        assert!(info.contains("1 conjunto(s) de armadura"), "{info}");
        assert!(info.contains("1 sem peça"), "{info}");
    }

    #[test]
    fn lista_do_revit_com_n_de_conjunto_modelado_da_erro_e_nao_monta() {
        let mut host = FakeHost::default();
        lancar(&mut host, "");
        let pos = conjunto_dwg::ler_registro(&host)
            .expect("registro")
            .conjuntos[0]
            .pos;
        lista_revit(&mut host, &[(pos, 2, Vec::new())]);
        let erro = conjuntos_do_desenho(&host, false).expect_err("N repetido");
        assert!(erro.contains(&format!("N{pos}")), "{erro}");
    }

    #[test]
    fn so_peca_bim_sem_armadura_exporta_com_zero_conjuntos() {
        let pasta = PastaTemp::nova("so-peca");
        let caminho = pasta.0.join("so-peca.ifc");
        let mut host = FakeHost::default();
        pilar(&mut host);
        config_exportar(&mut host, &caminho, None);
        assert!(comandos::despachar(&mut host, COMANDO_EXPORTAR_IFC));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let texto = std::fs::read_to_string(&caminho).expect("ler IFC");
        assert_eq!(barras_ifc(&texto), 0);
    }

    #[test]
    fn nada_para_exportar_da_erro_e_nao_grava_arquivo() {
        let pasta = PastaTemp::nova("nada");
        let caminho = pasta.0.join("nada.ifc");
        let mut host = FakeHost::default();
        config_exportar(&mut host, &caminho, None);
        assert!(comandos::despachar(&mut host, COMANDO_EXPORTAR_IFC));
        assert!(
            host.erros
                .iter()
                .any(|e| e.starts_with("TRS_EXPORTARIFC: desenho sem elementos BIM nem armaduras")),
            "{:?}",
            host.erros
        );
        assert!(!caminho.exists());
    }

    #[test]
    fn registro_ilegivel_nao_grava_arquivo() {
        let pasta = PastaTemp::nova("ilegivel");
        let caminho = pasta.0.join("ilegivel.ifc");
        let mut host = FakeHost::default();
        pilar(&mut host);
        host.xrecords.insert(
            conjunto_dwg::NOME_CONJUNTOS.to_owned(),
            vec![XRecordEntry::int16(70, 2)],
        );
        config_exportar(&mut host, &caminho, None);
        assert!(comandos::despachar(&mut host, COMANDO_EXPORTAR_IFC));
        assert!(
            host.erros
                .iter()
                .any(|e| e == "TRS_EXPORTARIFC: esquema de conjuntos 2 desconhecido (esperado 1)"),
            "{:?}",
            host.erros
        );
        assert!(!caminho.exists());
    }

    #[test]
    fn opcao_barras_trsul_por_xrecord_so_exporta_os_modelados() {
        let pasta = PastaTemp::nova("so-trsul");
        let caminho = pasta.0.join("so-trsul.ifc");
        let mut host = FakeHost::default();
        lancar(&mut host, "");
        lista_revit(&mut host, &[(9, 4, Vec::new())]);
        config_exportar(&mut host, &caminho, Some("BARRAS:TRSUL"));
        assert!(comandos::despachar(&mut host, COMANDO_EXPORTAR_IFC));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let texto = std::fs::read_to_string(&caminho).expect("ler IFC");
        assert_eq!(barras_ifc(&texto), 1);
    }

    #[test]
    fn nome_da_peca_le_o_texto_digitado_e_vazio_sem_o_campo() {
        let mut mapa: HashMap<String, DialogValue> = HashMap::new();
        mapa.insert(
            conjunto_janela::ID_NOME_PECA.to_owned(),
            DialogValue::Text(" L1 ".to_owned()),
        );
        assert_eq!(
            conjunto_janela::nome_da_peca(&mapa, "TRS_BARRA").as_deref(),
            Ok("L1")
        );
        let sem = HashMap::new();
        assert_eq!(
            conjunto_janela::nome_da_peca(&sem, "TRS_BARRA").as_deref(),
            Ok("")
        );
        mapa.insert(
            conjunto_janela::ID_NOME_PECA.to_owned(),
            DialogValue::Text("a|b".to_owned()),
        );
        assert!(conjunto_janela::nome_da_peca(&mapa, "TRS_BARRA").is_err());
    }

    #[test]
    fn nome_dos_campos_apara_o_nome_e_vazio_sem_o_campo() {
        let com_espacos = vec![(
            conjunto_janela::ID_NOME_PECA.to_owned(),
            CampoJanela::Texto("  L1  ".to_owned()),
        )];
        assert_eq!(conjunto_janela::nome_dos_campos(&com_espacos), "L1");
        assert_eq!(conjunto_janela::nome_dos_campos(&[]), "");
    }

    #[test]
    fn peso_kg_e_n_vezes_comprimento_vezes_massa_por_metro() {
        assert!((peso_kg(2, 200, 1.5) - 6.0).abs() < 1e-9);
        assert!((peso_kg(1, 50, 0.617) - 0.3085).abs() < 1e-9);
        assert!(peso_kg(0, 300, 1.5).abs() < 1e-9);
    }

    #[test]
    fn aco_tipo_segue_a_categoria_do_aco() {
        assert_eq!(aco_tipo(Aco::CA50), AcoTipoBim::Ca50);
        assert_eq!(aco_tipo(Aco::CA60), AcoTipoBim::Ca60);
    }

    #[test]
    fn da_posicao_fatia_os_eixos_por_conjunto_e_sem_eixo_valido_nao_leva_forma() {
        let mut p = PosicaoLista {
            pos: 3,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            quantidade: 5,
            c_unt_cm: 300,
            formato: "00".to_owned(),
            parametros_cm: vec![('A', 300)],
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: (0..5)
                .map(|k| vec![[0.0, f64::from(k), 0.0], [3.0, f64::from(k), 0.0]])
                .collect(),
            conjuntos: vec![2, 3],
        };
        let saida = da_posicao(&p);
        assert_eq!(saida.len(), 2);
        assert_eq!(saida[0].barra.quantidade, 2);
        assert_eq!(saida[0].barra.eixos.len(), 2);
        assert_eq!(saida[1].barra.quantidade, 3);
        assert_eq!(saida[1].barra.eixos.len(), 3);
        // o 2º conjunto começa na barra de índice 2 (y = 2)
        assert!((saida[1].barra.eixos[0][0][1] - 2.0).abs() < 1e-9);
        // um eixo com um ponto só invalida a posição: nenhum conjunto leva forma, a quantidade fica
        p.eixos[3] = vec![[0.0, 0.0, 0.0]];
        let sem_forma = da_posicao(&p);
        assert!(sem_forma.iter().all(|c| c.barra.eixos.is_empty()));
        assert_eq!(sem_forma[0].barra.quantidade, 2);
        assert_eq!(sem_forma[1].barra.quantidade, 3);
    }

    #[test]
    fn da_posicao_com_soma_dos_conjuntos_diferente_da_quantidade_sai_um_conjunto_com_a_da_lista() {
        // Sonda s01 da revisão: lista 7 (VAR., modelo 5) com divisão [2, 3]. Sai um conjunto só, de 7, sem forma.
        let p = PosicaoLista {
            pos: 4,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            quantidade: 7,
            c_unt_cm: 300,
            formato: "00".to_owned(),
            parametros_cm: vec![('A', 300)],
            avulsa: false,
            ajustada: true,
            quant_modelo: Some(5),
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: (0..5)
                .map(|k| vec![[0.0, f64::from(k), 0.0], [3.0, f64::from(k), 0.0]])
                .collect(),
            conjuntos: vec![2, 3],
        };
        let saida = da_posicao(&p);
        assert_eq!(saida.len(), 1);
        assert_eq!(saida[0].barra.quantidade, 7);
        assert!(saida[0].barra.eixos.is_empty());
        assert_eq!(saida[0].chave, "P4-1");
        assert_eq!(saida[0].barra.posicao, "N4");
    }

    #[test]
    fn da_posicao_com_cota_ilegivel_sai_sem_cotas_e_com_a_forma() {
        for params in [vec![('A', 10), ('1', 5)], vec![('A', 10), ('a', 10)]] {
            let p = PosicaoLista {
                pos: 1,
                aco: Aco::CA50,
                bitola: Bitola::D10,
                quantidade: 2,
                c_unt_cm: 300,
                formato: "00".to_owned(),
                parametros_cm: params.clone(),
                avulsa: false,
                ajustada: false,
                quant_modelo: None,
                c_unt_modelo_cm: None,
                bitola_modelo: None,
                eixos: Vec::new(),
                conjuntos: Vec::new(),
            };
            let saida = da_posicao(&p);
            assert_eq!(saida.len(), 1, "{params:?}");
            assert!(saida[0].parametros_cm.is_empty(), "{params:?}");
            assert_eq!(saida[0].formato, "00", "{params:?}");
            assert_eq!(
                posicoes_sem_cotas_legiveis(&aco_lista::ListaDeFerros {
                    posicoes: vec![p],
                    avisos: Vec::new(),
                }),
                1
            );
        }
    }

    #[test]
    fn da_posicao_com_cotas_legiveis_mantem_as_cotas() {
        let p = PosicaoLista {
            pos: 1,
            aco: Aco::CA50,
            bitola: Bitola::D10,
            quantidade: 2,
            c_unt_cm: 300,
            formato: "00".to_owned(),
            parametros_cm: vec![('A', 300), ('B', 20)],
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: Vec::new(),
            conjuntos: Vec::new(),
        };
        assert_eq!(da_posicao(&p)[0].parametros_cm, vec![('A', 300), ('B', 20)]);
    }

    /// Aviso de I5 para uma linha ilegível de dados de janela.
    const AVISO_ILEGIVEIS_1: &str = "TRSul BIM: aviso: 1 linha(s) de dados de janela ilegíveis: o nome da peça desses conjuntos não foi lido.";

    /// Estraga a linha `W|` do registro da janela (o `|P,` do nome vira `|Q,`): fica ilegível.
    fn estraga_linha_w(host: &mut FakeHost) {
        let e = host
            .xrecords
            .get_mut(conjunto_janela::NOME_JANELA)
            .expect("janela");
        for x in e.iter_mut() {
            if let XRecordValue::String(s) = &mut x.value {
                *s = s.replace("|P,", "|Q,");
            }
        }
    }

    #[test]
    fn linha_w_ilegivel_nao_para_a_exportacao_e_avisa_a_contagem() {
        // Sonda s04 (I5): a barra com a linha W estragada não para a conta; o arquivo grava, o nome não lido sai
        // sem peça e a mensagem final ganha a linha de aviso com a contagem 1.
        let pasta = PastaTemp::nova("w-ilegivel");
        let caminho = pasta.0.join("w.ifc");
        let mut h = FakeHost::default();
        lancar(&mut h, "BL-1");
        estraga_linha_w(&mut h);
        assert!(nomes_de_peca(&h).expect("nomes").is_empty());
        exportar_ifc_para_arquivo(&mut h, &caminho, VersaoIfc::Ifc4, "", false).expect("exportar");
        assert!(caminho.exists());
        let texto = std::fs::read_to_string(&caminho).expect("ler IFC");
        assert_eq!(barras_ifc(&texto), 1);
        assert!(
            h.infos.iter().any(|i| i.contains("1 sem peça")),
            "{:?}",
            h.infos
        );
        assert!(
            h.infos.iter().any(|i| i == AVISO_ILEGIVEIS_1),
            "{:?}",
            h.infos
        );
        assert!(h.erros.is_empty(), "{:?}", h.erros);
    }

    #[test]
    fn linha_m_ilegivel_nao_para_a_exportacao_e_avisa_a_contagem() {
        // Sonda s05 (I5): a malha com a linha `M|1|` estragada grava; os conjuntos dela saem pela posição.
        let pasta = PastaTemp::nova("m-ilegivel");
        let caminho = pasta.0.join("m.ifc");
        let mut mh = FakeHost::default();
        let (c, a) = crate::malha::testes::laje_a1(&mut mh);
        let mut pares = crate::malha::testes::pares_a1();
        pares.push((conjunto_janela::ID_NOME_PECA, texto("LAJE-1")));
        let mut p = crate::malha::testes::pedido(&pares, c, vec![a]);
        p.campos = conjunto_janela::campos_do_mapa(&crate::malha_plano::testes::mapa(&pares));
        crate::malha::lancar(&mut mh, &p).expect("lança");
        let linhas = mh
            .xrecords
            .get_mut(crate::malha_dwg::NOME_MALHAS)
            .expect("malhas");
        for x in linhas.iter_mut() {
            if let XRecordValue::String(s) = &mut x.value {
                *s = s.replacen("M|1|", "M|x|", 1);
            }
        }
        assert!(nomes_de_peca(&mh).expect("nomes").is_empty());
        exportar_ifc_para_arquivo(&mut mh, &caminho, VersaoIfc::Ifc4, "", false).expect("exportar");
        assert!(caminho.exists());
        assert!(
            mh.infos.iter().any(|i| i == AVISO_ILEGIVEIS_1),
            "{:?}",
            mh.infos
        );
        assert!(mh.erros.is_empty(), "{:?}", mh.erros);
    }

    #[test]
    fn linha_ilegivel_sem_nome_de_peca_nao_para_a_exportacao() {
        // Sonda v16 (I5): barra com a linha W estragada e sem nome de peça, e malha com nome vazio e a linha `M|1|`
        // estragada. Nenhuma das duas tem nome para perder: a exportação grava e avisa a contagem, sem erro.
        let pasta = PastaTemp::nova("v16");
        let caminho = pasta.0.join("v16-barra.ifc");
        let mut h = FakeHost::default();
        lancar(&mut h, "");
        estraga_linha_w(&mut h);
        exportar_ifc_para_arquivo(&mut h, &caminho, VersaoIfc::Ifc4, "", false)
            .expect("exportar barra");
        assert!(caminho.exists());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos.iter().any(|i| i == AVISO_ILEGIVEIS_1),
            "{:?}",
            h.infos
        );

        let caminho_m = pasta.0.join("v16-malha.ifc");
        let mut mh = FakeHost::default();
        let (c, a) = crate::malha::testes::laje_a1(&mut mh);
        let pares = crate::malha::testes::pares_a1();
        let mut p = crate::malha::testes::pedido(&pares, c, vec![a]);
        p.campos = conjunto_janela::campos_do_mapa(&crate::malha_plano::testes::mapa(&pares));
        crate::malha::lancar(&mut mh, &p).expect("lança");
        let linhas = mh
            .xrecords
            .get_mut(crate::malha_dwg::NOME_MALHAS)
            .expect("malhas");
        for x in linhas.iter_mut() {
            if let XRecordValue::String(s) = &mut x.value {
                *s = s.replacen("M|1|", "M|x|", 1);
            }
        }
        exportar_ifc_para_arquivo(&mut mh, &caminho_m, VersaoIfc::Ifc4, "", false)
            .expect("exportar malha");
        assert!(caminho_m.exists());
        assert!(mh.erros.is_empty(), "{:?}", mh.erros);
        assert!(
            mh.infos.iter().any(|i| i == AVISO_ILEGIVEIS_1),
            "{:?}",
            mh.infos
        );
    }

    #[test]
    fn linha_orfa_sem_conjunto_com_so_peca_bim_exporta_e_avisa() {
        // Sonda v08 (I5), última linha: desenho só com peça BIM e uma linha W ilegível de id sem conjunto. Grava.
        let pasta = PastaTemp::nova("orfa");
        let caminho = pasta.0.join("orfa.ifc");
        let mut h = FakeHost::default();
        pilar(&mut h);
        h.xrecords.insert(
            conjunto_janela::NOME_JANELA.to_owned(),
            vec![
                XRecordEntry::int16(70, 1),
                XRecordEntry::string(1, "W|9|lixo".to_owned()),
            ],
        );
        config_exportar(&mut h, &caminho, None);
        assert!(comandos::despachar(&mut h, COMANDO_EXPORTAR_IFC));
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(caminho.exists());
        assert!(
            h.infos.iter().any(|i| i == AVISO_ILEGIVEIS_1),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn so_lancadas_com_linha_ilegivel_exporta_e_avisa() {
        // Sonda do «Só as lançadas» (I5): com a opção, a linha W ilegível também não para a exportação.
        let pasta = PastaTemp::nova("so-ilegivel");
        let caminho = pasta.0.join("so.ifc");
        let mut h = FakeHost::default();
        lancar(&mut h, "BL-1");
        estraga_linha_w(&mut h);
        config_exportar(&mut h, &caminho, Some("BARRAS:TRSUL"));
        assert!(comandos::despachar(&mut h, COMANDO_EXPORTAR_IFC));
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let texto = std::fs::read_to_string(&caminho).expect("ler IFC");
        assert_eq!(barras_ifc(&texto), 1);
        assert!(
            h.infos.iter().any(|i| i == AVISO_ILEGIVEIS_1),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn sem_linha_ilegivel_nao_ha_aviso_de_janela() {
        // I5: sem linha ilegível, a mensagem final não ganha nenhuma linha a mais.
        let pasta = PastaTemp::nova("sem-ilegivel");
        let caminho = pasta.0.join("sem.ifc");
        let mut h = FakeHost::default();
        lancar(&mut h, "BL-1");
        assert_eq!(linhas_ilegiveis(&h), 0);
        exportar_ifc_para_arquivo(&mut h, &caminho, VersaoIfc::Ifc4, "", false).expect("exportar");
        assert!(
            !h.infos.iter().any(|i| i.contains("ilegíveis")),
            "{:?}",
            h.infos
        );
    }

    /// Mapa de uma reta lançada no contorno (modo 0, formato Reta, Ø12,5 CA-50, cobrimento 5, peça 3), sem nome de peça.
    fn mapa_reta(espacamento: &str) -> HashMap<String, DialogValue> {
        let mut mapa: HashMap<String, DialogValue> = HashMap::new();
        mapa.insert("modo".into(), escolha(0));
        mapa.insert("plano".into(), escolha(0));
        mapa.insert("cota_ref".into(), texto("0"));
        mapa.insert("formato".into(), escolha(0));
        mapa.insert("aco".into(), escolha(0));
        mapa.insert("bitola".into(), escolha(4));
        mapa.insert("a".into(), texto(""));
        mapa.insert("b".into(), texto(""));
        mapa.insert("c".into(), texto(""));
        mapa.insert("gancho_inicio".into(), escolha(0));
        mapa.insert("gancho_fim".into(), escolha(0));
        mapa.insert("cobrimento".into(), texto("5"));
        mapa.insert("peca".into(), texto("3"));
        mapa.insert("espacamento".into(), texto(espacamento));
        mapa.insert("quantidade".into(), texto(""));
        mapa.insert(conjunto_janela::ID_NOME_PECA.into(), texto(""));
        mapa
    }

    /// Reta lançada no contorno retangular `[(x, y), (x + vao, y), (x + vao, y + 0,6), (x, y + 0,6)]` (B1: o caminho do
    /// `TRS_BARRA` no contorno, sem peça). A elevação do contorno é 0.
    fn reta_no_contorno(host: &mut FakeHost, x: f64, y: f64, vao: f64, espacamento: &str) {
        let contorno = crate::malha::testes::poligono(
            host,
            &[(x, y), (x + vao, y), (x + vao, y + 0.6), (x, y + 0.6)],
            0.0,
        );
        let mapa = mapa_reta(espacamento);
        let e = barra::escolhas_de(&mapa);
        let ultima = barra::ultima_do_desenho(host);
        barra::desenhar_no_contorno_com(
            host,
            &e,
            contorno,
            [x + 1.0, y + 0.01, 0.0],
            None,
            ultima,
            conjunto_janela::campos_do_mapa(&mapa),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
    }

    /// Ordem A do B1: a reta de x = 650000,0 (cota 301,5, `c_unt_cm` 302) lançada antes da de x = 650012,3 (cota
    /// 301,4999999925494, `c_unt_cm` 301). A ordem B é a inversa. y = 7000000,0, vão 3,115 m.
    const ORDEM_A: [f64; 2] = [650_000.0, 650_012.3];
    const ORDEM_B: [f64; 2] = [650_012.3, 650_000.0];

    fn retas_b1(host: &mut FakeHost, ordem: [f64; 2], espacamento: &str) {
        for x in ordem {
            reta_no_contorno(host, x, 7_000_000.0, 3.115, espacamento);
        }
    }

    /// Comprimentos unitários dos conjuntos lançados, por id. O B1 precisa de 302 e 301 no mesmo N para ser exercido.
    fn unts_por_id(host: &FakeHost) -> Vec<(u32, u32)> {
        let registro = conjunto_dwg::ler_registro(host).expect("registro");
        let mut pares: Vec<(u32, u32)> = registro
            .conjuntos
            .iter()
            .map(|c| (c.id, c.c_unt_cm().expect("comprimento")))
            .collect();
        pares.sort();
        pares
    }

    /// Cota (primeira) de cada conjunto lançado, por id, sem arredondar.
    fn cotas_por_id(host: &FakeHost) -> Vec<(u32, f64)> {
        let registro = conjunto_dwg::ler_registro(host).expect("registro");
        let mut pares: Vec<(u32, f64)> = registro
            .conjuntos
            .iter()
            .map(|c| (c.id, c.receita.cotas_cm[0]))
            .collect();
        pares.sort_by_key(|(id, _)| *id);
        pares
    }

    #[test]
    fn b1_conjuntos_do_mesmo_n_saem_com_os_valores_do_primeiro() {
        for (ordem, comprimento, peso, unts, cotas) in [
            (
                ORDEM_A,
                302.0,
                61.07346,
                vec![(1, 302), (2, 301)],
                vec![(1, 301.5), (2, 301.499_999_992_549_4)],
            ),
            (
                ORDEM_B,
                301.0,
                60.87123,
                vec![(1, 301), (2, 302)],
                vec![(1, 301.499_999_992_549_4), (2, 301.5)],
            ),
        ] {
            let mut h = FakeHost::default();
            retas_b1(&mut h, ordem, "15");
            assert_eq!(unts_por_id(&h), unts, "o cenário do B1 não se reproduziu");
            for ((id, medida), (id_esperado, esperada)) in cotas_por_id(&h).iter().zip(cotas.iter())
            {
                assert_eq!(id, id_esperado);
                assert!(
                    (medida - esperada).abs() < 1e-9,
                    "cota do id {id}: {medida}"
                );
            }
            let conjuntos = conjuntos_do_desenho(&h, true).expect("conjuntos");
            assert_eq!(conjuntos.len(), 2);
            for (k, c) in conjuntos.iter().enumerate() {
                assert_eq!(c.chave, format!("J{}", k + 1));
                assert_eq!(c.barra.posicao, "N1");
                assert_eq!(c.barra.quantidade, 21);
                assert!(
                    (c.barra.comprimento_cm - comprimento).abs() < 1e-9,
                    "{}",
                    c.barra.comprimento_cm
                );
                assert!((c.barra.peso_kg - peso).abs() < 1e-6, "{}", c.barra.peso_kg);
                assert_eq!(c.parametros_cm, vec![('A', comprimento as i32)]);
                assert_eq!(c.formato, "Reta");
            }
        }
    }

    #[test]
    fn b1_ja_lancada_compara_com_o_primeiro_por_id() {
        let mut h = FakeHost::default();
        retas_b1(&mut h, ORDEM_A, "15");
        let mut lancados = conjunto_dwg::ler_registro(&h).expect("registro").conjuntos;
        // Ordem decrescente de id: o de id 2 (301) vem antes do de id 1 (302) na fatia; `first()` pegaria o errado.
        lancados.sort_by_key(|c| std::cmp::Reverse(c.id));
        assert_eq!(lancados[0].id, 2);
        let lista = conjunto_dwg::ler_lista_completa(&h, "sem lista").expect("lista");
        assert_eq!(lista.posicoes[0].c_unt_cm, 302);
        let (saida, conf) = crate::armaduras::sem_ja_lancadas(lista.clone(), &lancados);
        assert!(saida.posicoes.is_empty());
        assert_eq!(conf.pos_ja_lancadas, vec![1]);
        assert!(conf.suspeitas.is_empty());
        // Com o comprimento 301 (o do conjunto de id 2, não o de menor id), a diferença para o de id 1 (302) é de 1 cm:
        // entra e vai para as suspeitas (m1), e não é pulada.
        let mut outra = lista;
        outra.posicoes[0].c_unt_cm = 301;
        let (saida, conf) = crate::armaduras::sem_ja_lancadas(outra, &lancados);
        assert_eq!(saida.posicoes.len(), 1);
        assert!(conf.pos_ja_lancadas.is_empty());
        assert_eq!(conf.suspeitas, vec![1]);
    }

    #[test]
    fn m1_comprimento_a_1_cm_do_lancado_entra_e_vai_para_as_suspeitas() {
        // (ordem dos lançamentos, comprimento do arquivo, bitola do arquivo, vai para as suspeitas?). Com ORDEM_A o
        // conjunto de menor id mede 302; com ORDEM_B, 301.
        let casos = [
            (ORDEM_A, 301, Bitola::D12_5, true),
            (ORDEM_B, 302, Bitola::D12_5, true),
            (ORDEM_A, 300, Bitola::D12_5, false),
            (ORDEM_A, 301, Bitola::D10, false),
        ];
        for (ordem, c_arquivo, bitola, suspeita) in casos {
            let mut h = FakeHost::default();
            retas_b1(&mut h, ordem, "15");
            let lancados = conjunto_dwg::ler_registro(&h).expect("registro").conjuntos;
            let mut lista = conjunto_dwg::ler_lista_completa(&h, "sem lista").expect("lista");
            lista.posicoes[0].c_unt_cm = c_arquivo;
            lista.posicoes[0].bitola = bitola;
            let (saida, conf) = crate::armaduras::sem_ja_lancadas(lista, &lancados);
            let caso = format!("arquivo {c_arquivo} cm, {bitola:?}");
            assert_eq!(saida.posicoes.len(), 1, "{caso}");
            assert!(conf.pos_ja_lancadas.is_empty(), "{caso}");
            assert_eq!(conf.suspeitas.len(), usize::from(suspeita), "{caso}");
        }
    }

    #[test]
    fn b1_peso_usa_a_quantidade_do_proprio_conjunto() {
        let mut h = FakeHost::default();
        reta_no_contorno(&mut h, 650_000.0, 7_000_000.0, 3.115, "15");
        reta_no_contorno(&mut h, 650_012.3, 7_000_000.0, 3.115, "20");
        let conjuntos = conjuntos_do_desenho(&h, true).expect("conjuntos");
        assert_eq!(conjuntos.len(), 2);
        assert_eq!(conjuntos[0].barra.quantidade, 21);
        assert_eq!(conjuntos[1].barra.quantidade, 16);
        for c in &conjuntos {
            assert_eq!(c.barra.posicao, "N1");
            assert!(
                (c.barra.comprimento_cm - 302.0).abs() < 1e-9,
                "{}",
                c.barra.comprimento_cm
            );
        }
        assert!(
            (conjuntos[0].barra.peso_kg - 61.07346).abs() < 1e-6,
            "{}",
            conjuntos[0].barra.peso_kg
        );
        assert!(
            (conjuntos[1].barra.peso_kg - 46.53216).abs() < 1e-6,
            "{}",
            conjuntos[1].barra.peso_kg
        );
    }

    #[test]
    fn b1_cada_n_usa_o_seu_primeiro() {
        let mut h = FakeHost::default();
        lancar(&mut h, "");
        retas_b1(&mut h, ORDEM_A, "15");
        let conjuntos = conjuntos_do_desenho(&h, true).expect("conjuntos");
        assert_eq!(conjuntos.len(), 3);
        let u = &conjuntos[0];
        assert_eq!(u.barra.posicao, "N1");
        assert!(
            (u.barra.comprimento_cm - 500.0).abs() < 1e-9,
            "{}",
            u.barra.comprimento_cm
        );
        assert_eq!(u.formato, "U");
        assert_eq!(u.parametros_cm, vec![('A', 56), ('B', 394), ('C', 56)]);
        for c in &conjuntos[1..] {
            assert_eq!(c.barra.posicao, "N2");
            assert!(
                (c.barra.comprimento_cm - 302.0).abs() < 1e-9,
                "{}",
                c.barra.comprimento_cm
            );
            assert_eq!(c.formato, "Reta");
            assert_eq!(c.parametros_cm, vec![('A', 302)]);
        }
    }

    #[test]
    fn b1_reimportar_o_proprio_ifc_nao_muda_nada() {
        for (ordem, comprimento) in [(ORDEM_A, 302u32), (ORDEM_B, 301)] {
            for versao in [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3] {
                let pasta = PastaTemp::nova("b1-ida-volta");
                let caminho = pasta.0.join("b1.ifc");
                let mut h = FakeHost::default();
                retas_b1(&mut h, ordem, "15");
                let quadro_antes =
                    conjunto_dwg::ler_lista_completa(&h, "sem lista").expect("lista");
                let xrecords_antes = h.xrecords.clone();
                exportar_ifc_para_arquivo(&mut h, &caminho, versao, "", false).expect("exportar");
                let (lido, n_gravado) =
                    ListaDeFerros::ler_arquivo_com_origem(&caminho).expect("ler IFC");
                assert!(n_gravado);
                assert!(lido.avisos.is_empty(), "{:?}", lido.avisos);
                assert_eq!(lido.posicoes.len(), 1);
                let p = &lido.posicoes[0];
                assert_eq!(p.pos, 1);
                assert_eq!(p.quantidade, 42);
                assert_eq!(p.c_unt_cm, comprimento);
                assert_eq!(p.conjuntos, vec![21, 21]);
                h.infos.clear();
                executar_ifc_com_caminho(&mut h, &caminho);
                assert!(h.erros.is_empty(), "{:?}", h.erros);
                assert_eq!(
                    conjunto_dwg::ler_lista_completa(&h, "sem lista").expect("lista"),
                    quadro_antes
                );
                assert_eq!(h.xrecords, xrecords_antes);
                assert!(
                    h.infos.iter().any(|i| i.contains("Nada novo a importar")),
                    "{:?}",
                    h.infos
                );
                assert!(
                    !h.infos
                        .iter()
                        .any(|i| i.contains("renumeradas") || i.contains("cotas diferentes")),
                    "{:?}",
                    h.infos
                );
            }
        }
    }

    #[test]
    fn livre_de_cinco_lados_vai_ao_ifc_e_nao_volta_em_dobro() {
        // Livre pela janela do TRS_BARRA, em UTM; o IFC sai com as cinco cotas e a reimportação não muda nada.
        let mut h = FakeHost::default();
        let pontos = [
            (0.0, 0.0),
            (0.0, -0.32),
            (1.77, -0.32),
            (1.77, 0.36),
            (1.03, 0.36),
            (1.03, -2.28),
        ]
        .map(|(x, y)| Vector2::new(650_012.3 + x, 7_000_000.7 + y));
        let linha = h.add_entity(EntityType::LwPolyline(LwPolyline::from_points(
            pontos.to_vec(),
        )));
        let mut mapa = mapa_reta("15");
        mapa.insert("formato".into(), escolha(4));
        mapa.insert("bitola".into(), escolha(6));
        let e = barra::escolhas_de(&mapa);
        barra::desenhar_no_contorno_com(
            &mut h,
            &e,
            linha,
            [0.0; 3],
            None,
            None,
            conjunto_janela::campos_do_mapa(&mapa),
        );
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let antes = conjunto_dwg::ler_lista_completa(&h, "sem lista").expect("lista");
        let xrecords = h.xrecords.clone();
        for versao in [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3] {
            let pasta = PastaTemp::nova("livre-ida-volta");
            let caminho = pasta.0.join("livre.ifc");
            exportar_ifc_para_arquivo(&mut h, &caminho, versao, "", false).expect("exportar");
            let (lido, _) = ListaDeFerros::ler_arquivo_com_origem(&caminho).expect("ler IFC");
            assert!(lido.avisos.is_empty(), "{:?}", lido.avisos);
            assert_eq!(lido.posicoes.len(), 1);
            let p = &lido.posicoes[0];
            assert_eq!(p.formato, "Livre");
            assert_eq!(
                p.parametros_cm,
                vec![('A', 33), ('B', 179), ('C', 70), ('D', 76), ('E', 265)]
            );
            assert_eq!(
                (p.c_unt_cm, p.quantidade),
                (600, antes.posicoes[0].quantidade)
            );
            h.infos.clear();
            executar_ifc_com_caminho(&mut h, &caminho);
            assert!(h.erros.is_empty(), "{:?}", h.erros);
            assert!(
                h.infos.iter().any(|i| i.contains("Nada novo a importar")),
                "{:?}",
                h.infos
            );
            assert_eq!(h.xrecords, xrecords);
        }
    }

    #[test]
    fn b1_ifc_em_desenho_novo_tem_um_n_so() {
        let pasta = PastaTemp::nova("b1-novo");
        let caminho = pasta.0.join("b1-novo.ifc");
        let mut origem = FakeHost::default();
        retas_b1(&mut origem, ORDEM_A, "15");
        exportar_ifc_para_arquivo(&mut origem, &caminho, VersaoIfc::Ifc4, "", false)
            .expect("exportar");
        let mut novo = FakeHost::default();
        executar_ifc_com_caminho(&mut novo, &caminho);
        assert!(novo.erros.is_empty(), "{:?}", novo.erros);
        let lista = conjunto_dwg::ler_lista_completa(&novo, "sem lista").expect("lista");
        assert_eq!(lista.posicoes.len(), 1);
        let p = &lista.posicoes[0];
        assert_eq!(p.pos, 1);
        assert_eq!(p.quantidade, 42);
        assert_eq!(p.c_unt_cm, 302);
        assert_eq!(p.formato, "Reta");
        assert_eq!(p.parametros_cm, vec![('A', 302)]);
        assert!(
            !novo
                .infos
                .iter()
                .any(|i| i.contains("renumeradas") || i.contains("cotas diferentes")),
            "{:?}",
            novo.infos
        );
        assert!(
            novo.infos
                .iter()
                .any(|i| i.contains("42 barras, 122.15 kg")),
            "{:?}",
            novo.infos
        );
    }

    /// Estraga o cabeçalho de um dos dois registros: 0 = primeira entrada vira texto `lixo`; 1 = vira `Int16(2)` (esquema
    /// desconhecido); 2 = XRecord esvaziado.
    fn estraga_cabecalho(host: &mut FakeHost, nome: &str, modo: u8) {
        let entradas = host.xrecords.get_mut(nome).expect("registro");
        match modo {
            0 => {
                if let Some(x) = entradas.first_mut() {
                    x.value = XRecordValue::String("lixo".into());
                }
            }
            1 => {
                if let Some(x) = entradas.first_mut() {
                    x.value = XRecordValue::Int16(2);
                }
            }
            _ => entradas.clear(),
        }
    }

    #[test]
    fn m3_cabecalho_ilegivel_nao_para_a_exportacao() {
        for nome in [conjunto_janela::NOME_JANELA, crate::malha_dwg::NOME_MALHAS] {
            for modo in 0..3u8 {
                let pasta = PastaTemp::nova("m3");
                let caminho = pasta.0.join("m3.ifc");
                let mut h = FakeHost::default();
                let (c, a) = crate::malha::testes::laje_a1(&mut h);
                let mut pares = crate::malha::testes::pares_a1();
                pares.push((conjunto_janela::ID_NOME_PECA, texto("LAJE-1")));
                let mut p = crate::malha::testes::pedido(&pares, c, vec![a]);
                p.campos =
                    conjunto_janela::campos_do_mapa(&crate::malha_plano::testes::mapa(&pares));
                crate::malha::lancar(&mut h, &p).expect("lança");
                reta_no_contorno(&mut h, 100.0, 0.0, 3.0, "15");
                estraga_cabecalho(&mut h, nome, modo);
                let grupo = if nome == conjunto_janela::NOME_JANELA {
                    "16 em grupo, 1 sem peça"
                } else {
                    "0 em grupo, 17 sem peça"
                };
                exportar_ifc_para_arquivo(&mut h, &caminho, VersaoIfc::Ifc4, "", false)
                    .expect("exportar");
                let texto_ifc = std::fs::read_to_string(&caminho).expect("ler IFC");
                assert_eq!(barras_ifc(&texto_ifc), 17, "{nome} modo {modo}");
                assert!(
                    h.infos.iter().any(|i| i == AVISO_ILEGIVEIS_1),
                    "{nome} modo {modo}: {:?}",
                    h.infos
                );
                assert!(
                    h.infos.iter().any(|i| i.contains(grupo)),
                    "{nome} modo {modo}: {:?}",
                    h.infos
                );
                assert!(h.erros.is_empty(), "{nome} modo {modo}: {:?}", h.erros);
            }
        }
    }

    #[test]
    fn m2_cada_conjunto_do_mesmo_n_sai_com_o_seu_espacamento() {
        // Dois conjuntos do N1 com espaçamentos diferentes (15 e 20 cm): cada um leva o dele, não o do de menor id.
        let mut h = FakeHost::default();
        reta_no_contorno(&mut h, 650_000.0, 7_000_000.0, 3.115, "15");
        reta_no_contorno(&mut h, 650_012.3, 7_000_000.0, 3.115, "20");
        let mut lancados = conjunto_dwg::ler_registro(&h).expect("registro").conjuntos;
        lancados.sort_by_key(|c| c.id);
        let passos: Vec<f64> = lancados.iter().map(|c| c.distribuicao.passo_cm).collect();
        assert_eq!(passos.len(), 2);
        assert!(
            (passos[0] - passos[1]).abs() > 1e-6,
            "os dois espaçamentos têm de ser diferentes: {passos:?}"
        );
        let conjuntos = conjuntos_do_desenho(&h, true).expect("conjuntos");
        assert_eq!(conjuntos.len(), 2);
        for (c, esperado) in conjuntos.iter().zip(passos.iter()) {
            let medido = c.barra.espacamento_cm.expect("espaçamento");
            assert!(
                (medido - esperado).abs() < 1e-9,
                "{medido} em vez de {esperado}"
            );
        }
    }

    #[test]
    fn m2_cabecalho_ilegivel_das_malhas_nao_derruba_os_nomes_da_janela() {
        // Um conjunto de janela com peça «BL-1» e uma malha com peça «LAJE-1|» cujo cabeçalho está ilegível: a
        // malha perde o nome (m3), mas o nome da janela continua.
        let mut h = FakeHost::default();
        lancar(&mut h, "BL-1");
        let (c, a) = crate::malha::testes::laje_a1(&mut h);
        let mut pares = crate::malha::testes::pares_a1();
        pares.push((conjunto_janela::ID_NOME_PECA, texto("LAJE-1")));
        let mut p = crate::malha::testes::pedido(&pares, c, vec![a]);
        p.campos = conjunto_janela::campos_do_mapa(&crate::malha_plano::testes::mapa(&pares));
        crate::malha::lancar(&mut h, &p).expect("lança");
        estraga_cabecalho(&mut h, crate::malha_dwg::NOME_MALHAS, 0);
        let nomes = nomes_de_peca(&h).expect("nomes");
        assert!(nomes.values().any(|n| n == "BL-1"), "{nomes:?}");
        assert!(!nomes.values().any(|n| n == "LAJE-1"), "{nomes:?}");
        let conjuntos = conjuntos_do_desenho(&h, true).expect("conjuntos");
        assert!(
            conjuntos.iter().any(|c| c.barra.id_elemento_bim == "BL-1"),
            "o nome da janela sumiu"
        );
    }

    #[test]
    fn exportado_importa_de_volta_com_a_mesma_lista() {
        let pasta = PastaTemp::nova("ida-volta");
        let caminho = pasta.0.join("ida-volta.ifc");
        let mut origem = FakeHost::default();
        lancar(&mut origem, "BL-1");
        lancar(&mut origem, "");
        // Revit em N5, depois dos modelados (que levam N1): a lista do desenho tem as duas origens.
        lista_revit(&mut origem, &[(5, 5, vec![2, 3])]);
        exportar_ifc_para_arquivo(&mut origem, &caminho, VersaoIfc::Ifc4, "", false)
            .expect("exportar");
        let esperada = conjunto_dwg::ler_lista_completa(&origem, "sem lista").expect("lista");

        let mut destino = FakeHost::default();
        executar_ifc_com_caminho(&mut destino, &caminho);
        assert!(destino.erros.is_empty(), "{:?}", destino.erros);
        let lida = conjunto_dwg::ler_lista_completa(&destino, "sem lista").expect("lida");
        assert_eq!(lida.posicoes.len(), esperada.posicoes.len());
        for (a, b) in lida.posicoes.iter().zip(esperada.posicoes.iter()) {
            assert_eq!(a.pos, b.pos, "N");
            assert_eq!(a.aco, b.aco, "aço do N{}", a.pos);
            assert_eq!(a.bitola, b.bitola, "bitola do N{}", a.pos);
            assert_eq!(a.quantidade, b.quantidade, "quantidade do N{}", a.pos);
            assert_eq!(a.c_unt_cm, b.c_unt_cm, "C do N{}", a.pos);
            assert_eq!(a.formato, b.formato, "formato do N{}", a.pos);
            assert_eq!(a.parametros_cm, b.parametros_cm, "cotas do N{}", a.pos);
            assert_eq!(a.conjuntos, b.conjuntos, "divisão do N{}", a.pos);
            assert_eq!(a.eixos.len(), b.eixos.len(), "nº de eixos do N{}", a.pos);
            for (ea, eb) in a.eixos.iter().zip(b.eixos.iter()) {
                assert_eq!(ea.len(), eb.len(), "pontos de eixo do N{}", a.pos);
                for (pa, pb) in ea.iter().zip(eb.iter()) {
                    for k in 0..3 {
                        // A lista da origem tem os eixos dos conjuntos com precisão cheia (calculados). A do destino
                        // passa pelo XRecord ARMADURAS, que grava cada coordenada com 4 casas (`{:.4}`, 0,1 mm), e
                        // arredonda até 0,05 mm. O IFC, com 9 casas (`real`, civil_bim/src/step.rs), não soma quase
                        // nada. A tolerância de 1e-4 m cobre esse arredondamento do XRecord.
                        assert!((pa[k] - pb[k]).abs() < 1e-4, "eixo do N{}", a.pos);
                    }
                }
            }
        }
    }
}

//! Testes do `TRS_CANALCOMPLETO`: função pura do texto novo, janelas e o caminho do `executar`
//! com o `FakeHost`. Os testes que usam os `static` pendentes travam em `TRAVA`.

use std::sync::Mutex;

use super::*;
use crate::importar_landxml::Opcoes;
use crate::projeto_texto::definir as definir_texto;
use crate::secao_tipo::Campos;
use crate::teste_host::{FakeHost, host_com_texto};
use ocs_plugin_api::dialog::DialogRow;
use ocs_plugin_api::host::document::classes::civil::create::{
    add_alignment, add_profile, add_tin_surface_from_triangles,
};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    CommandRequest, EntityType, ExtendedDataRecord, Handle, XDataValue, XRecordEntry, XRecordValue,
};

const EXEMPLO: &str = include_str!("../../../civil_cli/exemplos/projeto-exemplo.txt");
const SINT_ARQUIVO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../civil_cli/tests/dados/sintetico.xml"
);
const SINT: &str = include_str!("../../../civil_cli/tests/dados/sintetico.xml");

/// Trava dos `static` pendentes: os testes que os usam rodam um por vez.
static TRAVA: Mutex<()> = Mutex::new(());

/// Campos da seção da janela, todos preenchidos (valores do roteiro, na ordem dos campos).
fn secao_cheia() -> Campos {
    let valores = [
        ("largura_fundo", "6"),
        ("talude_solo", "1,5"),
        ("talude_rocha", "0,25"),
        ("talude_aterro", "2"),
        ("berma_solo_altura", "4"),
        ("berma_solo_largura", "2"),
        ("berma_rocha_altura", "5"),
        ("berma_rocha_largura", "3"),
        ("largura_transicao", "1,5"),
    ];
    valores
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// Todos os campos que a janela mostra quando os dois lados são iguais.
fn todos_mostrados() -> Vec<&'static str> {
    let mut v = vec!["largura_fundo"];
    v.extend(CAMPOS_DOS_LADOS.iter().map(|(c, _)| *c));
    v
}

/// Par de fonte LandXML do sintético, como o `executar` monta.
fn fonte_landxml() -> Vec<(&'static str, Option<&'static str>)> {
    vec![
        ("fonte", Some("landxml")),
        ("landxml", Some(SINT_ARQUIVO)),
        ("superficie.terreno", Some("TOPOGRAFIA")),
        ("superficie.rocha", Some("Rocha")),
        ("eixo", Some("Eixo Desvio")),
        ("perfil", Some("Greide")),
    ]
}

/// Lista de linhas `chave = valor` de um texto, só as que começam com `prefixo`.
fn linhas_com(texto: &str, prefixo: &str) -> Vec<String> {
    texto
        .lines()
        .filter(|l| l.trim_start().starts_with(prefixo))
        .map(str::to_owned)
        .collect()
}

fn texto_novo_de(
    base: &str,
    secao: &Campos,
    mostrados: &[&str],
    rocha: bool,
) -> Result<String, String> {
    texto_novo(base, &fonte_landxml(), rocha, secao, mostrados)
}

#[test]
fn texto_novo_sem_projeto_grava_chaves_da_fonte_e_secao_unica() {
    let texto = texto_novo_de(CABECALHO, &secao_cheia(), &todos_mostrados(), true).unwrap();
    assert_eq!(valor(&texto, "fonte").as_deref(), Some("landxml"));
    assert_eq!(valor(&texto, "superficie.rocha").as_deref(), Some("Rocha"));
    assert_eq!(valor(&texto, "secao.largura_fundo").as_deref(), Some("6"));
    assert_eq!(valor(&texto, "secao.talude_solo").as_deref(), Some("1,5"));
    assert!(linhas_com(&texto, "secao.esquerdo.").is_empty(), "{texto}");
    assert!(linhas_com(&texto, "secao.direito.").is_empty(), "{texto}");
}

#[test]
fn texto_novo_desenho_grava_cinco_chaves_da_fonte() {
    let fonte: Vec<(&str, Option<&str>)> = vec![
        ("fonte", Some("desenho")),
        ("superficie.terreno", Some("TOPOGRAFIA")),
        ("superficie.rocha", None),
        ("eixo", Some("Eixo1")),
        ("perfil", Some("Prof1")),
    ];
    let texto = texto_novo(CABECALHO, &fonte, false, &secao_cheia(), &todos_mostrados()).unwrap();
    assert_eq!(valor(&texto, "fonte").as_deref(), Some("desenho"));
    assert_eq!(valor(&texto, "landxml"), None);
    assert_eq!(valor(&texto, "superficie.rocha"), None);
    assert_eq!(valor(&texto, "perfil").as_deref(), Some("Prof1"));
    assert_eq!(valor(&texto, "secao.talude_aterro").as_deref(), Some("2"));
}

#[test]
fn lados_diferentes_ficam_como_estao_e_saem_da_janela() {
    let base = definir_texto(
        EXEMPLO,
        &[
            ("secao.talude_solo", None),
            ("secao.esquerdo.talude_solo", Some("1,5")),
            ("secao.direito.talude_solo", Some("2")),
        ],
    );
    let (mostrados, mantidos) = lados_do_texto(&base);
    assert!(!mostrados.contains(&"talude_solo"));
    assert_eq!(mantidos, vec!["Talude em solo (H por V)"]);

    let mut secao = secao_do_texto(&base);
    secao.insert("talude_solo".to_owned(), "9".to_owned());
    let texto = texto_novo_de(&base, &secao, &mostrados, false).unwrap();
    assert_eq!(
        valor(&texto, "secao.esquerdo.talude_solo").as_deref(),
        Some("1,5")
    );
    assert_eq!(
        valor(&texto, "secao.direito.talude_solo").as_deref(),
        Some("2")
    );
    assert_eq!(valor(&texto, "secao.talude_solo"), None);
}

#[test]
fn revestimento_faixa_hidraulica_e_estacas_ficam_intactos() {
    let base = format!("{EXEMPLO}\nhidraulica.cota = 12\nestacas.comprimento = 20\n");
    let antes = (
        linhas_com(&base, "revestimento."),
        linhas_com(&base, "secao.faixa_busca"),
        linhas_com(&base, "hidraulica."),
        linhas_com(&base, "estacas."),
    );
    let secao = secao_do_texto(&base);
    let texto = texto_novo_de(&base, &secao, &todos_mostrados(), true).unwrap();
    let depois = (
        linhas_com(&texto, "revestimento."),
        linhas_com(&texto, "secao.faixa_busca"),
        linhas_com(&texto, "hidraulica."),
        linhas_com(&texto, "estacas."),
    );
    assert_eq!(antes, depois);
    assert!(!antes.0.is_empty() && !antes.1.is_empty());
}

#[test]
fn obrigatorio_vazio_e_erro_com_rotulo_sem_lado() {
    let mut vazio = secao_cheia();
    vazio.insert("talude_solo".to_owned(), String::new());
    let erro = texto_novo_de(CABECALHO, &vazio, &todos_mostrados(), true).unwrap_err();
    assert_eq!(erro, "preencha «Talude em solo (H por V)»");
    assert!(!erro.contains("lado"));
}

#[test]
fn rocha_escolhida_sem_talude_de_rocha_e_erro_e_sem_rocha_e_ok() {
    let mut sem_talude = secao_cheia();
    sem_talude.insert("talude_rocha".to_owned(), String::new());
    assert_eq!(
        texto_novo_de(CABECALHO, &sem_talude, &todos_mostrados(), true).unwrap_err(),
        "preencha «Talude em rocha (H por V)»"
    );
    assert!(texto_novo_de(CABECALHO, &sem_talude, &todos_mostrados(), false).is_ok());
}

#[test]
fn largura_vazia_e_erro_mesmo_sem_lista_de_mostrados() {
    let mut secao = secao_cheia();
    secao.insert("largura_fundo".to_owned(), "  ".to_owned());
    assert_eq!(
        texto_novo_de(CABECALHO, &secao, &[], false).unwrap_err(),
        "preencha «Largura do fundo (m)»"
    );
}

#[test]
fn controle_na_seção_e_erro_da_regra_da_seção_tipo() {
    let mut secao = secao_cheia();
    secao.insert("largura_fundo".to_owned(), "6\u{7}".to_owned());
    assert!(texto_novo_de(CABECALHO, &secao, &todos_mostrados(), false).is_err());
}

#[test]
fn nomes_recusam_rocha_igual_ao_terreno_e_indice_fora() {
    let opcoes = Opcoes {
        superficies: vec!["T".to_owned(), "R".to_owned()],
        pares: vec![("E".to_owned(), "P".to_owned())],
        ignorados: Vec::new(),
    };
    let igual = Resposta {
        terreno: 0,
        rocha: 1,
        par: 0,
        secao: Campos::new(),
    };
    assert!(nomes_da_escolha(&opcoes, &igual).is_err());
    let fora = Resposta {
        terreno: 9,
        rocha: 0,
        par: 0,
        secao: Campos::new(),
    };
    assert_eq!(
        nomes_da_escolha(&opcoes, &fora).unwrap_err(),
        "escolha inválida"
    );
    let certo = Resposta {
        terreno: 0,
        rocha: 2,
        par: 0,
        secao: Campos::new(),
    };
    let n = nomes_da_escolha(&opcoes, &certo).unwrap();
    assert_eq!(n.rocha.as_deref(), Some("R"));
    assert_eq!(n.perfil, "P");
}

#[test]
fn resposta_com_fields_aninhado_e_lida_e_campo_plano_nao_conta() {
    let interno: HashMap<String, DialogValue> = HashMap::from([(
        "talude_solo".to_owned(),
        DialogValue::Text("1,5".to_owned()),
    )]);
    let aninhado = HashMap::from([(GRUPO_SECAO.to_owned(), DialogValue::Fields(interno))]);
    assert_eq!(
        secao_da_resposta(&aninhado)
            .get("talude_solo")
            .map(String::as_str),
        Some("1,5")
    );
    let plano = HashMap::from([(
        "talude_solo".to_owned(),
        DialogValue::Text("1,5".to_owned()),
    )]);
    assert!(secao_da_resposta(&plano).is_empty());
}

#[test]
fn primeira_janela_escolhe_origem_pelo_radio() {
    let com_desenho = HashMap::from([(
        CAMPO_FONTE.to_owned(),
        DialogValue::Choice {
            index: 1,
            text: OPCAO_DESENHO.to_owned(),
        },
    )]);
    assert_eq!(
        pedido1_da_resposta(&com_desenho, true),
        Ok(Pedido1::Desenho)
    );
    // Sem o grupo de origem, o arquivo vale mesmo com o índice 1 no mapa.
    assert!(pedido1_da_resposta(&com_desenho, false).is_err());
    let arquivo = HashMap::from([(
        "arquivo".to_owned(),
        DialogValue::FilePath(SINT_ARQUIVO.to_owned()),
    )]);
    assert_eq!(
        pedido1_da_resposta(&arquivo, false),
        Ok(Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)))
    );
}

#[test]
fn janela_um_com_e_sem_objetos_nativos_tem_ou_nao_o_radio() {
    let com = JanelaOrigem {
        padrao: String::new(),
        radio: Some(1),
    };
    let sem = JanelaOrigem {
        padrao: String::new(),
        radio: None,
    };
    let texto_com = format!("{:?}", com.modal_dialog());
    let texto_sem = format!("{:?}", sem.modal_dialog());
    assert!(texto_com.contains("RadioGroup"), "{texto_com}");
    assert!(!texto_sem.contains("RadioGroup"), "{texto_sem}");
}

#[test]
fn texto_da_primeira_janela_cabe_em_duas_linhas() {
    // Cabe em duas linhas (até 95 caracteres): acima disso a base corta o texto
    // e esconde o campo do arquivo.
    for radio in [None, Some(1)] {
        let janela = JanelaOrigem {
            padrao: String::new(),
            radio,
        };
        let def = janela
            .modal_dialog()
            .expect("a janela 1 tem de ter diálogo");
        let textos = textos_da_janela(&def);
        let intro = textos
            .first()
            .expect("a janela 1 começa com o texto de introdução");
        assert!(
            intro.chars().count() <= 95,
            "{} caracteres: {intro}",
            intro.chars().count()
        );
    }
}

#[test]
fn janela_dois_mostra_nota_de_mantidos_e_revestimento() {
    let base = format!(
        "{}\nsecao.esquerdo.talude_solo = 1,5\nsecao.direito.talude_solo = 2\n",
        EXEMPLO
    );
    let opcoes = Opcoes {
        superficies: vec!["T".to_owned()],
        pares: vec![("E".to_owned(), "P".to_owned())],
        ignorados: Vec::new(),
    };
    let tela = Tela {
        origem: OrigemDados::Desenho,
        opcoes,
        texto: Some(base),
        preenchido: None,
        erro: Some("preencha «Largura do fundo (m)»".to_owned()),
    };
    let texto = format!("{:?}", tela.modal_dialog());
    assert!(texto.contains("StyledText"), "{texto}");
    assert!(texto.contains("Mantidos como estão"), "{texto}");
    assert!(
        texto.contains("O revestimento gravado é mantido"),
        "{texto}"
    );
}

/// Host com o desenho de um LandXML e o pedido pendente de uma execução. O `Dados` usa o sintético.
fn dados_sinteticos(secao: Campos) -> Dados {
    let opcoes = importar_landxml::opcoes(&civil_landxml::sumario(SINT).unwrap()).unwrap();
    Dados {
        origem: OrigemDados::Arquivo {
            caminho: PathBuf::from(SINT_ARQUIVO),
            superficies_do_arquivo: vec!["TOPOGRAFIA".to_owned(), "Rocha".to_owned()],
        },
        opcoes,
        resposta: Resposta {
            terreno: 0,
            rocha: 2,
            par: 0,
            secao,
        },
    }
}

fn contar_classe(host: &FakeHost, classe: &str) -> usize {
    host.doc
        .entities()
        .filter(|e| {
            host.read_record(e.common().handle, "TRSUL_CIVIL")
                .and_then(|r| r.values.first())
                .is_some_and(|v| matches!(v, XDataValue::String(s) if s == classe))
        })
        .count()
}

#[test]
fn rocha_igual_ao_terreno_reabre_a_janela_com_a_mensagem_e_nada_gravado() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost::default();
    let mut dados = dados_sinteticos(secao_cheia());
    dados.resposta.rocha = 1; // «TOPOGRAFIA» como rocha
    guardar(&PENDENTE_DADOS, Ok(dados));
    executar(&mut h);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("a rocha não pode ser a mesma")),
        "{:?}",
        h.erros
    );
    assert!(h.sequencia.is_empty(), "{:?}", h.sequencia);
    let janela = h.janela_aberta.as_ref().and_then(|j| j.modal_dialog());
    let texto = format!("{janela:?}");
    assert!(texto.contains("StyledText"), "{texto}");
}

#[test]
fn numero_invalido_reabre_a_janela_com_os_valores_digitados() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost::default();
    let mut secao = secao_cheia();
    secao.insert("talude_aterro".to_owned(), "abc".to_owned());
    guardar(&PENDENTE_DADOS, Ok(dados_sinteticos(secao)));
    executar(&mut h);
    assert!(!h.erros.is_empty(), "{:?}", h.erros);
    assert!(h.sequencia.is_empty(), "{:?}", h.sequencia);
    let janela = h.janela_aberta.as_ref().and_then(|j| j.modal_dialog());
    let texto = format!("{janela:?}");
    assert!(texto.contains("\"abc\""), "{texto}");
}

#[test]
fn caminho_feliz_landxml_um_grupo_com_o_landxmlimport_dentro_e_painel_de_volumes() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    guardar(&PENDENTE_DADOS, Ok(dados_sinteticos(secao_cheia())));
    executar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(h.sujo, "o desenho precisa ficar sujo para salvar");
    let begins = h.eventos.iter().filter(|e| e.starts_with("begin:")).count();
    let ends = h.eventos.iter().filter(|e| *e == "end").count();
    assert_eq!((begins, ends), (1, 1), "{:?}", h.eventos);
    let inicio = h
        .sequencia
        .iter()
        .position(|s| s.starts_with("begin:"))
        .unwrap_or(0);
    let fim = h.sequencia.iter().position(|s| s == "end").unwrap_or(0);
    assert!(
        h.sequencia
            .get(inicio..fim)
            .is_some_and(|m| m.iter().any(|s| s == "run_command")),
        "{:?}",
        h.sequencia
    );
    assert!(contar_classe(&h, "CANAL_PE") == 2, "pé do canal desenhado");
    assert!(
        h.paineis.iter().any(|p| p.id == PAINEL_VOLUMES),
        "painel de volumes"
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.ends_with("Salve o desenho para guardar.")),
        "{:?}",
        h.infos
    );
}

#[test]
fn calculo_que_falha_grava_o_projeto_sem_canal_e_sem_painel() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    // Faixa de busca 1 (gravada antes, fora da janela) faz o cálculo falhar.
    let base = definir_texto(
        EXEMPLO,
        &[
            ("secao.faixa_busca", Some("1")),
            ("landxml", Some(SINT_ARQUIVO)),
        ],
    );
    let mut h = host_com_texto(&base);
    h.importa_superficie = true;
    guardar(&PENDENTE_DADOS, Ok(dados_sinteticos(secao_cheia())));
    executar(&mut h);
    let begins = h.eventos.iter().filter(|e| e.starts_with("begin:")).count();
    let ends = h.eventos.iter().filter(|e| *e == "end").count();
    assert_eq!((begins, ends), (1, 1), "{:?}", h.eventos);
    assert_eq!(contar_classe(&h, "CANAL_PE"), 0);
    assert!(h.paineis.is_empty());
    assert!(
        h.erros
            .iter()
            .any(|e| e
                .contains("os dados ficaram gravados; corrija e rode TRS_CANALCOMPLETO de novo")),
        "{:?}",
        h.erros
    );
}

#[test]
fn falha_ao_gravar_fecha_o_grupo_e_nao_mostra_volumes() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        falha_create: true,
        importa_superficie: true,
        ..FakeHost::default()
    };
    guardar(&PENDENTE_DADOS, Ok(dados_sinteticos(secao_cheia())));
    executar(&mut h);
    let ends = h.eventos.iter().filter(|e| *e == "end").count();
    assert_eq!(
        ends,
        h.eventos.iter().filter(|e| e.starts_with("begin:")).count(),
        "{:?}",
        h.eventos
    );
    assert!(h.paineis.is_empty());
    assert!(!h.erros.is_empty());
}

#[test]
fn chaves_da_fonte_leva_a_rocha_ou_vazia() {
    let nomes = Nomes {
        terreno: "T".to_owned(),
        rocha: Some("R".to_owned()),
        eixo: "E".to_owned(),
        perfil: "P".to_owned(),
    };
    let pares = chaves_da_fonte(&OrigemDados::Desenho, &nomes, "");
    assert!(
        pares.contains(&("superficie.rocha", Some("R"))),
        "{pares:?}"
    );
    let sem = Nomes {
        rocha: None,
        ..nomes
    };
    let pares = chaves_da_fonte(&OrigemDados::Desenho, &sem, "");
    assert!(pares.contains(&("superficie.rocha", None)), "{pares:?}");
}

#[test]
fn aviso_do_landxml_mudou_nao_vai_para_a_janela() {
    let avisos = vec![AVISO_LANDXML_MUDOU.to_owned(), "outro aviso".to_owned()];
    assert_eq!(sem_aviso_do_landxml(avisos), vec!["outro aviso".to_owned()]);
}

#[test]
fn lados_iguais_viram_chave_geral_e_tiram_os_lados_antigos() {
    let base = definir_texto(
        EXEMPLO,
        &[
            ("secao.talude_solo", None),
            ("secao.esquerdo.talude_solo", Some("1,5")),
            ("secao.direito.talude_solo", Some("1,5")),
        ],
    );
    let mut secao = secao_cheia();
    secao.insert("talude_solo".to_owned(), "9".to_owned());
    let texto = texto_novo_de(&base, &secao, &["talude_solo"], false).unwrap();
    assert_eq!(valor(&texto, "secao.talude_solo").as_deref(), Some("9"));
    assert_eq!(valor(&texto, "secao.esquerdo.talude_solo"), None, "{texto}");
    assert_eq!(valor(&texto, "secao.direito.talude_solo"), None, "{texto}");
}

#[test]
fn sem_rocha_nao_mexe_no_talude_de_rocha_que_nao_aparece() {
    let base = definir_texto(EXEMPLO, &[("secao.talude_rocha", Some("0,25"))]);
    let texto = texto_novo_de(
        &base,
        &secao_cheia(),
        &["largura_fundo", "talude_solo", "talude_aterro"],
        false,
    )
    .unwrap();
    assert_eq!(
        valor(&texto, "secao.talude_rocha").as_deref(),
        Some("0,25"),
        "{texto}"
    );
}

#[test]
fn lados_diferentes_nao_apagam_a_chave_geral_que_nao_aparece() {
    let base = definir_texto(
        EXEMPLO,
        &[
            ("secao.talude_solo", Some("3")),
            ("secao.esquerdo.talude_solo", Some("1,5")),
            ("secao.direito.talude_solo", Some("2")),
        ],
    );
    let texto = texto_novo_de(&base, &secao_cheia(), &["largura_fundo"], false).unwrap();
    assert_eq!(
        valor(&texto, "secao.talude_solo").as_deref(),
        Some("3"),
        "{texto}"
    );
    assert_eq!(
        valor(&texto, "secao.esquerdo.talude_solo").as_deref(),
        Some("1,5")
    );
    assert_eq!(
        valor(&texto, "secao.direito.talude_solo").as_deref(),
        Some("2")
    );
}

#[test]
fn largura_vazia_vem_antes_do_talude_vazio_na_mensagem() {
    let mut secao = secao_cheia();
    secao.insert("largura_fundo".to_owned(), String::new());
    secao.insert("talude_solo".to_owned(), String::new());
    assert_eq!(
        texto_novo_de(CABECALHO, &secao, &["talude_solo", "talude_aterro"], false).unwrap_err(),
        "preencha «Largura do fundo (m)»"
    );
}

// ---------------------------------------------------------------------------------------------
// Fluxo inteiro no FakeHost (rodada 2): janela 1, janela 2 e executar, com o que a janela mostra.
// ---------------------------------------------------------------------------------------------

/// Índice padrão de um `Choice` ou `RadioGroup` da janela, pelo id.
fn indice_padrao(def: &DialogDef, id: &str) -> Option<usize> {
    def.rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::Choice {
                id: i,
                default_index,
                ..
            }
            | DialogControl::RadioGroup {
                id: i,
                default_index,
                ..
            } if i == id => Some(*default_index),
            _ => None,
        })
}

/// Todos os textos de `InfoText` e `StyledText` da janela, na ordem.
fn textos_da_janela(def: &DialogDef) -> Vec<String> {
    def.rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .filter_map(|c| match c {
            DialogControl::InfoText { text, .. } | DialogControl::StyledText { text, .. } => {
                Some(text.clone())
            }
            _ => None,
        })
        .collect()
}

/// Valor padrão de um campo de texto dentro do grupo `Fields` de id `grupo`.
fn campo_da_secao(def: &DialogDef, grupo: &str, id: &str) -> Option<String> {
    def.rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::Fields {
                id: g, controls, ..
            } if g == grupo => controls.iter().find_map(|f| match f {
                DialogControl::Text { id: i, default, .. } if i == id => Some(default.clone()),
                _ => None,
            }),
            _ => None,
        })
}

/// Ids de todos os campos de texto do grupo `Fields` de id `grupo` (o que a janela mostra da seção).
fn ids_da_secao(def: &DialogDef, grupo: &str) -> Vec<String> {
    def.rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::Fields {
                id: g, controls, ..
            } if g == grupo => Some(
                controls
                    .iter()
                    .filter_map(|f| match f {
                        DialogControl::Text { id, .. } => Some(id.clone()),
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default()
}

/// Resposta da janela 2: índices das listas e os campos da seção que vieram (só esses).
fn resposta_da_janela(
    terreno: usize,
    rocha: usize,
    par: usize,
    secao: &Campos,
) -> HashMap<String, DialogValue> {
    let choice = |index: usize| DialogValue::Choice {
        index,
        text: String::new(),
    };
    let interno: HashMap<String, DialogValue> = secao
        .iter()
        .map(|(k, v)| (k.clone(), DialogValue::Text(v.clone())))
        .collect();
    HashMap::from([
        ("terreno".to_owned(), choice(terreno)),
        ("rocha".to_owned(), choice(rocha)),
        ("eixo_perfil".to_owned(), choice(par)),
        (GRUPO_SECAO.to_owned(), DialogValue::Fields(interno)),
    ])
}

/// Primeira janela com a origem pedida, como a janela 1 deixaria (o `ler` lê o arquivo ou os objetos).
/// Devolve a janela 2 que abriu.
fn abrir_janela2(h: &mut FakeHost, origem: Pedido1) -> Box<dyn InteractiveCommand> {
    guardar(&PENDENTE_ORIGEM, Ok(origem));
    ler(h);
    h.janela_aberta
        .take()
        .expect("TRS_CANALCOMPLETO_LER deveria abrir a janela 2")
}

/// Envia a resposta da janela 2 (o `Submitted` vira o pedido pendente) e roda `executar`.
fn enviar(
    h: &mut FakeHost,
    mut janela: Box<dyn InteractiveCommand>,
    resposta: HashMap<String, DialogValue>,
) {
    let passo = janela.on_dialog_response(DialogResponse::Submitted(resposta));
    assert!(
        matches!(&passo, CommandStep::Dispatch(c) if c == COMANDO_EXECUTAR),
        "a janela 2 deveria mandar executar"
    );
    executar(h);
}

/// Fluxo completo: janela 1 (origem), janela 2 com a resposta, `executar`.
fn fluxo(h: &mut FakeHost, origem: Pedido1, resposta: HashMap<String, DialogValue>) {
    let janela = abrir_janela2(h, origem);
    enviar(h, janela, resposta);
}

/// Desenho com superfície «TERRENO», eixo «Eixo Canal» e perfil «Greide» nativos (a geometria do teste
/// do `TRS_USARDESENHO`).
fn desenho_com_objetos(h: &mut FakeHost) {
    let vertices = [
        Vector3::new(0.0, -50.0, 100.0),
        Vector3::new(100.0, -50.0, 100.0),
        Vector3::new(100.0, 50.0, 100.0),
        Vector3::new(0.0, 50.0, 100.0),
    ];
    add_tin_surface_from_triangles(
        &mut h.doc,
        "TERRENO",
        &vertices,
        &[[0, 1, 2], [0, 2, 3]],
        &[false, false],
        None,
    )
    .unwrap();
    let eixo = add_alignment(
        &mut h.doc,
        "Eixo Canal",
        &[Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)],
        None,
    )
    .unwrap();
    add_profile(
        &mut h.doc,
        eixo,
        "Greide",
        &[Vector2::new(0.0, 95.0), Vector2::new(100.0, 95.0)],
        &[],
        None,
    )
    .unwrap();
}

/// Cópia do sintético numa pasta temporária, com `extra` no fim (muda o tamanho e, quase sempre, a data).
fn copia_sintetica(nome: &str, extra: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "trsul-canal-completo-{}-{nome}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let caminho = dir.join("sintetico.xml");
    std::fs::write(&caminho, format!("{SINT}{extra}")).unwrap();
    caminho
}

/// Grupos de desfazer abertos e fechados.
fn grupos(h: &FakeHost) -> (usize, usize) {
    let begins = h.eventos.iter().filter(|e| e.starts_with("begin:")).count();
    let ends = h.eventos.iter().filter(|e| *e == "end").count();
    (begins, ends)
}

/// Tamanho gravado no registro LANDXML do desenho (o que a comparação de superfícies usa).
fn tamanho_registrado(h: &FakeHost) -> u64 {
    let entradas = h
        .xrecords
        .get(landxml_dwg::NOME)
        .expect("o registro LANDXML deveria existir");
    landxml_dwg::de_entradas(entradas).unwrap().tamanho
}

/// Resposta padrão da janela 2 para o sintético: terreno TOPOGRAFIA, rocha «Rocha», eixo e perfil do par 0.
fn resposta_sintetica(secao: &Campos) -> HashMap<String, DialogValue> {
    resposta_da_janela(0, 2, 0, secao)
}

// ---------------------------------------------------------------------------------------------
// Janela 1 e janela 2 (rodada 2): radio, envio, reabertura, lados e bermas.
// ---------------------------------------------------------------------------------------------

#[test]
fn radio_sem_projeto_abre_em_desenho() {
    let mut h = FakeHost::default();
    desenho_com_objetos(&mut h);
    despachar(&mut h);
    let def = h
        .janela_aberta
        .as_ref()
        .and_then(|j| j.modal_dialog())
        .expect("a janela 1 deveria abrir");
    assert_eq!(indice_padrao(&def, CAMPO_FONTE), Some(1));
}

#[test]
fn radio_segue_a_fonte_do_projeto() {
    let base = definir_texto(EXEMPLO, &[("fonte", Some("desenho"))]);
    let mut h = host_com_texto(&base);
    desenho_com_objetos(&mut h);
    despachar(&mut h);
    let def = h
        .janela_aberta
        .as_ref()
        .and_then(|j| j.modal_dialog())
        .unwrap();
    assert_eq!(indice_padrao(&def, CAMPO_FONTE), Some(1));

    let base = definir_texto(EXEMPLO, &[("fonte", Some("landxml"))]);
    let mut h = host_com_texto(&base);
    desenho_com_objetos(&mut h);
    despachar(&mut h);
    let def = h
        .janela_aberta
        .as_ref()
        .and_then(|j| j.modal_dialog())
        .unwrap();
    assert_eq!(indice_padrao(&def, CAMPO_FONTE), Some(0));
}

#[test]
fn radio_da_primeira_janela_chega_ao_pedido() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut janela = JanelaOrigem {
        padrao: String::new(),
        radio: Some(1),
    };
    let resposta = HashMap::from([(
        CAMPO_FONTE.to_owned(),
        DialogValue::Choice {
            index: 1,
            text: OPCAO_DESENHO.to_owned(),
        },
    )]);
    let passo = janela.on_dialog_response(DialogResponse::Submitted(resposta));
    assert!(matches!(&passo, CommandStep::Dispatch(c) if c == COMANDO_LER));
    let guardado = tirar(&PENDENTE_ORIGEM).unwrap();
    assert!(
        matches!(guardado, Some((_, Ok(Pedido1::Desenho)))),
        "o radio em «Objetos deste desenho» tem de chegar como Desenho"
    );
}

#[test]
fn reabertura_guarda_terreno_rocha_e_eixo_escolhidos() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    let janela = abrir_janela2(&mut h, Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)));
    let mut secao = secao_cheia();
    secao.insert("talude_aterro".to_owned(), "abc".to_owned());
    enviar(&mut h, janela, resposta_da_janela(1, 1, 0, &secao));
    let reaberta = h
        .janela_aberta
        .as_ref()
        .and_then(|j| j.modal_dialog())
        .expect("a janela 2 deveria reabrir");
    assert_eq!(indice_padrao(&reaberta, "terreno"), Some(1));
    assert_eq!(indice_padrao(&reaberta, "rocha"), Some(1));
    assert_eq!(indice_padrao(&reaberta, "eixo_perfil"), Some(0));
    let textos = textos_da_janela(&reaberta);
    assert!(
        textos.iter().any(|t| t.contains("não é um número")),
        "{textos:?}"
    );
    assert_eq!(h.xrecords.len(), 0, "nada gravado com a janela reaberta");
}

#[test]
fn erro_de_numero_sai_com_rotulo_da_janela_e_sem_linha() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    let mut secao = secao_cheia();
    secao.insert("talude_aterro".to_owned(), "abc".to_owned());
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_da_janela(0, 2, 0, &secao),
    );
    let reaberta = h
        .janela_aberta
        .as_ref()
        .and_then(|j| j.modal_dialog())
        .unwrap();
    let textos = textos_da_janela(&reaberta);
    assert!(
        textos.iter().any(|t| t
            == "o projeto ficaria inválido: «Talude de aterro (H por V)»: «abc» não é um número"),
        "{textos:?}"
    );
    assert!(
        textos
            .iter()
            .all(|t| !t.contains("linha ") && !t.contains("secao.")),
        "{textos:?}"
    );
}

#[test]
fn mensagem_para_a_janela_troca_chave_por_rotulo() {
    assert_eq!(
        mensagem_para_a_janela("linha 10: `secao.talude_solo`: «abc» não é um número"),
        "«Talude em solo (H por V)»: «abc» não é um número"
    );
    assert_eq!(
        mensagem_para_a_janela("linha 3: `secao.esquerdo.talude_aterro`: «x» não é um número"),
        "«Talude de aterro (H por V)»: «x» não é um número"
    );
    assert_eq!(
        mensagem_para_a_janela(
            "falta a chave `secao.berma_solo_largura` (ou `secao.esquerdo.berma_solo_largura`): a berma precisa de altura e largura"
        ),
        "falta a chave «Bermas em solo: largura (m)»: a berma precisa de altura e largura"
    );
    assert_eq!(
        mensagem_para_a_janela("falta a chave `secao.largura_fundo`"),
        "falta a chave «Largura do fundo (m)»"
    );
    assert_eq!(
        mensagem_para_a_janela("linha 3: `hidraulica.vazao` inválido"),
        "`hidraulica.vazao` inválido"
    );
    assert_eq!(mensagem_para_a_janela("linha x: nada"), "linha x: nada");
}

#[test]
fn bermas_com_um_lado_preenchido_pedem_o_vazio() {
    let mut so_altura = secao_cheia();
    so_altura.insert("berma_solo_largura".to_owned(), String::new());
    assert_eq!(
        texto_novo_de(CABECALHO, &so_altura, &todos_mostrados(), true).unwrap_err(),
        "preencha «Bermas em solo: largura (m)»"
    );
    let mut so_largura = secao_cheia();
    so_largura.insert("berma_rocha_altura".to_owned(), String::new());
    assert_eq!(
        texto_novo_de(CABECALHO, &so_largura, &todos_mostrados(), true).unwrap_err(),
        "preencha «Bermas em rocha: altura entre bermas (m)»"
    );
    let mut vazias = secao_cheia();
    vazias.insert("berma_solo_altura".to_owned(), String::new());
    vazias.insert("berma_solo_largura".to_owned(), String::new());
    assert!(texto_novo_de(CABECALHO, &vazias, &todos_mostrados(), true).is_ok());
}

#[test]
fn lado_vazio_em_campo_de_lados_diferentes_pede_a_secao_tipo() {
    let base = definir_texto(CABECALHO, &[("secao.esquerdo.talude_rocha", Some("0,25"))]);
    let (mostrados, mantidos) = lados_do_texto(&base);
    assert_eq!(mantidos, vec!["Talude em rocha (H por V)"]);
    assert!(!mostrados.contains(&"talude_rocha"));
    let erro = texto_novo(&base, &fonte_landxml(), true, &secao_cheia(), &mostrados).unwrap_err();
    assert_eq!(
        erro,
        "falta «Talude em rocha (H por V)» no lado direito. Os lados são diferentes neste desenho: preencha no botão Seção-tipo"
    );
    // Espelhado: só o lado direito preenchido, o esquerdo vazio.
    let base = definir_texto(CABECALHO, &[("secao.direito.talude_rocha", Some("0,25"))]);
    let (mostrados, _) = lados_do_texto(&base);
    let erro = texto_novo(&base, &fonte_landxml(), true, &secao_cheia(), &mostrados).unwrap_err();
    assert!(
        erro.starts_with("falta «Talude em rocha (H por V)» no lado esquerdo."),
        "{erro}"
    );
    // Com os dois lados preenchidos (diferentes), o campo fica como está e não erra.
    let base = definir_texto(
        CABECALHO,
        &[
            ("secao.esquerdo.talude_rocha", Some("0,25")),
            ("secao.direito.talude_rocha", Some("0,3")),
        ],
    );
    let (mostrados, _) = lados_do_texto(&base);
    let texto = texto_novo(&base, &fonte_landxml(), true, &secao_cheia(), &mostrados).unwrap();
    assert_eq!(
        valor(&texto, "secao.esquerdo.talude_rocha").as_deref(),
        Some("0,25")
    );
    assert_eq!(
        valor(&texto, "secao.direito.talude_rocha").as_deref(),
        Some("0,3")
    );
}

#[test]
fn lado_so_de_um_lado_conta_como_diferente() {
    let base = definir_texto(CABECALHO, &[("secao.esquerdo.talude_solo", Some("1,5"))]);
    let (mostrados, mantidos) = lados_do_texto(&base);
    assert!(!mostrados.contains(&"talude_solo"), "{mostrados:?}");
    assert!(
        mantidos.contains(&"Talude em solo (H por V)"),
        "{mantidos:?}"
    );
}

#[test]
fn campo_ausente_da_resposta_nao_apaga_a_chave() {
    let base = definir_texto(
        CABECALHO,
        &[
            ("secao.largura_fundo", Some("6")),
            ("secao.talude_solo", Some("1,5")),
            ("secao.talude_aterro", Some("2")),
            ("secao.talude_rocha", Some("0,25")),
            ("secao.berma_solo_altura", Some("4")),
            ("secao.berma_solo_largura", Some("2")),
        ],
    );
    let mut secao = secao_cheia();
    secao.remove("berma_solo_altura");
    secao.remove("berma_solo_largura");
    let (mostrados, _) = lados_do_texto(&base);
    let texto = texto_novo(&base, &fonte_landxml(), true, &secao, &mostrados).unwrap();
    assert_eq!(
        valor(&texto, "secao.berma_solo_altura").as_deref(),
        Some("4"),
        "{texto}"
    );
    assert_eq!(
        valor(&texto, "secao.berma_solo_largura").as_deref(),
        Some("2"),
        "{texto}"
    );
}

#[test]
fn janela_dois_tem_a_ajuda_da_talude() {
    let tela = Tela {
        origem: OrigemDados::Desenho,
        opcoes: Opcoes {
            superficies: vec!["T".to_owned()],
            pares: vec![("E".to_owned(), "P".to_owned())],
            ignorados: Vec::new(),
        },
        texto: None,
        preenchido: None,
        erro: None,
    };
    let def = tela.def();
    assert!(
        textos_da_janela(&def).iter().any(
            |t| t == "Talude = H por V (1,5 = 1,5H:1V; 0 = vertical). Berma vazia = sem berma."
        ),
        "{:?}",
        textos_da_janela(&def)
    );
    // A nota fica acima do grupo da seção.
    let linhas: Vec<&DialogRow> = def.rows.iter().collect();
    let nota = linhas
        .iter()
        .position(|r| {
            r.controls.iter().any(|c| {
                matches!(c, DialogControl::InfoText { text, .. } if text.starts_with("Talude = H por V"))
            })
        })
        .unwrap();
    let grupo = linhas
        .iter()
        .position(|r| {
            r.controls
                .iter()
                .any(|c| matches!(c, DialogControl::Fields { .. }))
        })
        .unwrap();
    assert!(nota < grupo, "nota em {nota}, grupo em {grupo}");
    assert_eq!(
        ids_da_secao(&def, GRUPO_SECAO).first().map(String::as_str),
        Some(LARGURA)
    );
    assert_eq!(
        campo_da_secao(&def, GRUPO_SECAO, LARGURA).as_deref(),
        Some("")
    );
}

// ---------------------------------------------------------------------------------------------
// Executar (rodada 2): grupo de desfazer, falhas, registro do LandXML, avisos e troca de fonte.
// ---------------------------------------------------------------------------------------------

#[test]
fn desenho_com_nomes_repetidos_recusa_antes_de_gravar() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost::default();
    desenho_com_objetos(&mut h);
    let vertices = [
        Vector3::new(0.0, -50.0, 100.0),
        Vector3::new(100.0, -50.0, 100.0),
        Vector3::new(100.0, 50.0, 100.0),
    ];
    add_tin_surface_from_triangles(
        &mut h.doc,
        "TERRENO",
        &vertices,
        &[[0, 1, 2]],
        &[false],
        None,
    )
    .unwrap();
    let janela = abrir_janela2(&mut h, Pedido1::Desenho);
    enviar(&mut h, janela, resposta_da_janela(0, 0, 0, &secao_cheia()));
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("dois objetos com o nome «TERRENO»")),
        "{:?}",
        h.erros
    );
    assert!(h.xrecords.is_empty(), "nada gravado");
    assert!(h.sequencia.is_empty(), "{:?}", h.sequencia);
}

#[test]
fn rocha_escolhida_sem_talude_de_rocha_recusa_antes_de_gravar() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    let mut secao = secao_cheia();
    secao.remove("talude_rocha");
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_da_janela(0, 2, 0, &secao),
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e == "TRS_CANALCOMPLETO: preencha «Talude em rocha (H por V)»"),
        "{:?}",
        h.erros
    );
    assert!(h.xrecords.is_empty(), "nada gravado");
    assert!(h.sequencia.is_empty(), "{:?}", h.sequencia);
}

#[test]
fn calculo_que_falha_sem_importacao_previa_grava_o_registro_eixo_e_superficies() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let base = definir_texto(EXEMPLO, &[("secao.faixa_busca", Some("1"))]);
    let mut h = host_com_texto(&base);
    h.importa_superficie = true;
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("os dados ficaram gravados")),
        "{:?}",
        h.erros
    );
    assert!(
        h.xrecords.contains_key(landxml_dwg::NOME),
        "registro do LandXML gravado"
    );
    assert_eq!(contar_classe(&h, "EIXO"), 1, "eixo desenhado");
    assert_eq!(contar_classe(&h, "PERFIL"), 1, "perfil desenhado");
    assert!(
        h.comandos.iter().any(
            |c| matches!(c, CommandRequest::Run { line } if line.starts_with("LANDXMLIMPORT"))
        ),
        "as superfícies são importadas mesmo sem canal"
    );
    assert_eq!(contar_classe(&h, "CANAL_PE"), 0, "sem canal");
    assert!(h.paineis.is_empty(), "sem volumes");
    assert_eq!(grupos(&h), (1, 1));
}

#[test]
fn calculo_que_falha_mostra_os_avisos_da_leitura_do_projeto() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let base = definir_texto(
        EXEMPLO,
        &[
            ("secao.faixa_busca", Some("1")),
            ("landxml", Some("C:/inexistente/antigo.xml")),
        ],
    );
    let mut h = host_com_texto(&base);
    desenho_com_objetos(&mut h);
    fluxo(
        &mut h,
        Pedido1::Desenho,
        resposta_da_janela(0, 0, 0, &secao_cheia()),
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("os dados ficaram gravados")),
        "{:?}",
        h.erros
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i == "aviso: landxml ignorado porque fonte = desenho"),
        "o aviso da leitura tem de sair mesmo com o cálculo que falhou: {:?}",
        h.infos
    );
}

#[test]
fn falha_ao_gravar_o_projeto_nao_pede_desfazer_e_nao_suja() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        falha_create: true,
        importa_superficie: true,
        ..FakeHost::default()
    };
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(!h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.erros.iter().all(|e| !e.contains("desfaça")),
        "nada mudou no desenho, então não manda desfazer: {:?}",
        h.erros
    );
    assert!(!h.sujo, "nada mudou, o desenho não fica sujo");
    assert_eq!(grupos(&h), (1, 1));
}

#[test]
fn falha_ao_desenhar_pede_desfazer_e_nao_mostra_volumes() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        importa_superficie: true,
        recusa_a_partir_de: Some(1),
        ..FakeHost::default()
    };
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("O desenho ficou incompleto: desfaça uma vez (UNDO)")),
        "{:?}",
        h.erros
    );
    assert!(h.paineis.is_empty(), "sem volumes depois de falha no grupo");
    assert!(
        h.infos.iter().all(|i| !i.ends_with("para guardar.")),
        "{:?}",
        h.infos
    );
    assert_eq!(grupos(&h), (1, 1));
    assert!(h.sujo, "o projeto já tinha sido gravado");
}

#[test]
fn canal_que_nao_cabe_no_desenho_pede_desfazer() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        importa_superficie: true,
        recusa_a_partir_de: Some(8),
        ..FakeHost::default()
    };
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e.starts_with("TRS_CANALCOMPLETO: ")
                && e.contains("O desenho ficou incompleto")),
        "{:?}",
        h.erros
    );
    assert!(h.paineis.is_empty());
    assert_eq!(grupos(&h), (1, 1));
}

#[test]
fn erro_do_landxmlimport_cita_o_comando_novo() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        resposta_comando: Some(Err("boom".to_owned())),
        ..FakeHost::default()
    };
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e
                == "TRS_CANALCOMPLETO: o projeto foi gravado, mas o LANDXMLIMPORT falhou: boom"),
        "{:?}",
        h.erros
    );
}

#[test]
fn avisos_do_canal_saem_uma_vez_e_nao_se_repetem_nos_volumes() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_sintetica(&secao_cheia()),
    );
    let aviso = "aviso: estaca E 4+0,000: rocha acima do talude em solo (lado direito)";
    assert!(h.infos.iter().any(|i| i == aviso), "{:?}", h.infos);
    assert_eq!(
        h.infos.iter().filter(|i| *i == aviso).count(),
        1,
        "{:?}",
        h.infos
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.starts_with("aviso: terreno final: ")),
        "os avisos das peças do terreno final chegam ao usuário: {:?}",
        h.infos
    );
}

#[test]
fn volumes_que_falham_nao_dizem_pronto() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        importa_superficie: true,
        recusa_painel: true,
        ..FakeHost::default()
    };
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("a base recusou o painel")),
        "{:?}",
        h.erros
    );
    assert_eq!(
        h.infos.last().map(String::as_str),
        Some("TRS_CANALCOMPLETO: canal desenhado; os volumes não saíram (veja o erro acima)"),
        "{:?}",
        h.infos
    );
    assert_eq!(contar_classe(&h, "CANAL_PE"), 2, "o canal ficou desenhado");
}

#[test]
fn esquema_mais_novo_avisa_e_nao_regrava() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    h.xrecords.insert(
        landxml_dwg::NOME.to_owned(),
        vec![
            XRecordEntry::new(70, XRecordValue::Int16(9)),
            XRecordEntry::new(1, XRecordValue::String("futuro.xml".to_owned())),
            XRecordEntry::new(1, XRecordValue::String("1".to_owned())),
            XRecordEntry::new(1, XRecordValue::String(String::new())),
        ],
    );
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("versão mais nova do TRSul")),
        "{:?}",
        h.infos
    );
    let entradas = h.xrecords.get(landxml_dwg::NOME).unwrap();
    assert_eq!(
        landxml_dwg::esquema_mais_novo(entradas),
        Some(9),
        "não foi regravado"
    );
}

#[test]
fn fonte_trocada_avisa_nos_dois_sentidos() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    // desenho -> LandXML
    let base = definir_texto(EXEMPLO, &[("fonte", Some("desenho"))]);
    let mut h = host_com_texto(&base);
    h.importa_superficie = true;
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i == "aviso: TRS_CANALCOMPLETO: fonte mudou de desenho para landxml"),
        "{:?}",
        h.infos
    );
    // LandXML -> LandXML: sem aviso de troca.
    let mut h = host_com_texto(EXEMPLO);
    h.importa_superficie = true;
    fluxo(
        &mut h,
        Pedido1::Arquivo(PathBuf::from(SINT_ARQUIVO)),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(
        h.infos
            .iter()
            .all(|i| !i.contains("fonte mudou de desenho para landxml")),
        "{:?}",
        h.infos
    );
    // LandXML -> desenho, sem eixo do LandXML para apagar: o aviso sai sem a segunda parte.
    let mut h = host_com_texto(EXEMPLO);
    desenho_com_objetos(&mut h);
    fluxo(
        &mut h,
        Pedido1::Desenho,
        resposta_da_janela(0, 0, 0, &secao_cheia()),
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i == "aviso: TRS_CANALCOMPLETO: fonte mudou de landxml para desenho"),
        "{:?}",
        h.infos
    );
}

#[test]
fn trocar_landxml_por_objetos_apaga_o_eixo_e_o_perfil_antigos() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = host_com_texto(EXEMPLO);
    desenho_com_objetos(&mut h);
    marcar_na_camada(&mut h, "EIXO", "TRS-DESVIO-EIXO");
    marcar_na_camada(&mut h, "PERFIL", "TRS-DESVIO-PERFIL");
    assert_eq!(contar_classe(&h, "EIXO"), 1);
    fluxo(
        &mut h,
        Pedido1::Desenho,
        resposta_da_janela(0, 0, 0, &secao_cheia()),
    );
    assert_eq!(
        contar_classe(&h, "EIXO"),
        0,
        "o eixo do LandXML sai no mesmo grupo"
    );
    assert_eq!(
        contar_classe(&h, "PERFIL"),
        0,
        "o perfil do LandXML sai no mesmo grupo"
    );
    assert!(
        h.infos.iter().any(|i| i == "aviso: TRS_CANALCOMPLETO: fonte mudou de landxml para desenho; o eixo e o perfil do LandXML saíram do desenho"),
        "{:?}",
        h.infos
    );
    assert_eq!(grupos(&h), (1, 1));
}

#[test]
fn superficies_velhas_avisam_em_toda_rodada_ate_apagar() {
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    const AVISO_VELHAS: &str = "aviso: as superfícies do desenho vieram do arquivo antigo";
    const AVISO_CANAL: &str = "aviso: o canal e os volumes usam o arquivo novo, mas as superfícies do desenho podem ser do arquivo antigo; se forem, apague-as e rode TRS_CANALCOMPLETO de novo";
    let caminho = copia_sintetica("velhas", "");
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    let rodada = |h: &mut FakeHost, caminho: &PathBuf| {
        h.infos.clear();
        fluxo(
            h,
            Pedido1::Arquivo(caminho.clone()),
            resposta_sintetica(&secao_cheia()),
        );
    };

    // Rodada 1: superfícies novas, registro com o tamanho do arquivo de agora.
    rodada(&mut h, &caminho);
    let tamanho_1 = std::fs::metadata(&caminho).unwrap().len();
    assert_eq!(tamanho_registrado(&h), tamanho_1);
    assert!(
        h.infos.iter().all(|i| !i.starts_with(AVISO_VELHAS)),
        "{:?}",
        h.infos
    );

    // Terreno revisado: o arquivo muda de tamanho. Rodadas 2 e 3 avisam e o registro fica com o tamanho antigo.
    std::fs::write(&caminho, format!("{SINT}<!-- revisao 1 -->\n")).unwrap();
    rodada(&mut h, &caminho);
    assert_eq!(
        tamanho_registrado(&h),
        tamanho_1,
        "o tamanho antigo fica enquanto as superfícies forem as antigas"
    );
    assert!(
        h.infos.iter().any(|i| i.starts_with(AVISO_VELHAS)),
        "{:?}",
        h.infos
    );
    assert!(h.infos.iter().any(|i| i == AVISO_CANAL), "{:?}", h.infos);
    assert_eq!(
        contar_classe(&h, "CANAL_PE"),
        2,
        "o canal sai com o arquivo novo"
    );
    rodada(&mut h, &caminho);
    assert!(
        h.infos.iter().any(|i| i.starts_with(AVISO_VELHAS)),
        "rodada 3: {:?}",
        h.infos
    );
    assert!(
        h.infos.iter().any(|i| i == AVISO_CANAL),
        "rodada 3: {:?}",
        h.infos
    );

    // Superfícies apagadas (um desenho sem elas, com o mesmo registro): importa as novas e grava o registro real.
    let tamanho_novo = std::fs::metadata(&caminho).unwrap().len();
    let mut sem_superficies = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    sem_superficies.xrecords = h.xrecords.clone();
    rodada(&mut sem_superficies, &caminho);
    assert!(
        sem_superficies
            .infos
            .iter()
            .all(|i| !i.starts_with(AVISO_VELHAS)),
        "{:?}",
        sem_superficies.infos
    );
    assert!(
        sem_superficies.comandos.iter().any(
            |c| matches!(c, CommandRequest::Run { line } if line.starts_with("LANDXMLIMPORT"))
        )
    );
    assert_eq!(
        tamanho_registrado(&sem_superficies),
        tamanho_novo,
        "registro real depois de importar"
    );
}

#[test]
fn superficie_velha_usa_o_nome_do_comando_que_chama() {
    // O aviso de superfície velha cita o comando que o chamou: o antigo continua com o texto de hoje.
    let caminho = copia_sintetica("antigo", "");
    let atual = landxml_dwg::do_arquivo(&caminho).unwrap();
    let antigo = RegistroLandXml {
        caminho: atual.caminho.clone(),
        tamanho: atual.tamanho + 1,
        modificado: atual.modificado,
    };
    let vertices = [
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
        Vector3::new(10.0, 10.0, 0.0),
    ];
    let mut h = FakeHost::default();
    add_tin_surface_from_triangles(
        &mut h.doc,
        "TOPOGRAFIA",
        &vertices,
        &[[0, 1, 2]],
        &[false],
        None,
    )
    .unwrap();
    let escolha = Escolha {
        caminho: caminho.clone(),
        terreno: "TOPOGRAFIA".to_owned(),
        rocha: None,
        eixo: "Eixo Desvio".to_owned(),
        perfil: "Greide".to_owned(),
        superficies_do_arquivo: vec!["TOPOGRAFIA".to_owned()],
    };
    let velha = crate::importar_landxml::superficies(
        &mut h,
        &escolha,
        true,
        Some(&antigo),
        &atual,
        "TRS_IMPORTARLANDXML",
    );
    assert!(velha, "{:?}", h.infos);
    assert!(
        h.infos.iter().any(|i| i == "aviso: as superfícies do desenho vieram do arquivo antigo (tamanho ou data diferentes); apague-as e rode TRS_IMPORTARLANDXML para trazer as novas."),
        "{:?}",
        h.infos
    );
    let mut h2 = FakeHost::default();
    add_tin_surface_from_triangles(
        &mut h2.doc,
        "TOPOGRAFIA",
        &vertices,
        &[[0, 1, 2]],
        &[false],
        None,
    )
    .unwrap();
    crate::importar_landxml::superficies(&mut h2, &escolha, true, Some(&antigo), &atual, COMANDO);
    assert!(
        h2.infos
            .iter()
            .any(|i| i.ends_with("apague-as e rode TRS_CANALCOMPLETO para trazer as novas.")),
        "{:?}",
        h2.infos
    );
}

/// Entidade com o carimbo de `marcar`, numa camada dada (M6: o carimbo só apaga na camada do eixo ou
/// do perfil).
fn marcar_na_camada(host: &mut FakeHost, classe: &str, camada: &str) -> Handle {
    use ocs_plugin_api::host::document::entities::Line;
    let mut linha = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
    linha.common.layer = camada.into();
    let handle = host.add_entity(EntityType::Line(linha));
    let mut registro = ExtendedDataRecord::new("TRSUL_CIVIL");
    registro.add_value(XDataValue::String(classe.into()));
    registro.add_value(XDataValue::Integer16(1));
    assert!(host.write_record(handle, registro));
    handle
}

/// Caminho gravado no registro LANDXML do desenho.
fn caminho_registrado(h: &FakeHost) -> String {
    let entradas = h
        .xrecords
        .get(landxml_dwg::NOME)
        .expect("o registro LANDXML deveria existir");
    landxml_dwg::de_entradas(entradas).unwrap().caminho
}

/// Data de modificação (segundos) gravada no registro LANDXML do desenho.
fn modificado_registrado(h: &FakeHost) -> Option<u64> {
    let entradas = h
        .xrecords
        .get(landxml_dwg::NOME)
        .expect("o registro LANDXML deveria existir");
    landxml_dwg::de_entradas(entradas).unwrap().modificado
}

#[test]
fn trocar_landxml_por_objetos_nao_apaga_carimbo_fora_das_camadas_do_desenho() {
    // M6: o carimbo sozinho não basta. Uma linha carimbada em outra camada (cópia do usuário) fica.
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = host_com_texto(EXEMPLO);
    desenho_com_objetos(&mut h);
    marcar_na_camada(&mut h, "EIXO", "TRS-DESVIO-EIXO");
    marcar_na_camada(&mut h, "EIXO", "MINHA-COPIA");
    fluxo(
        &mut h,
        Pedido1::Desenho,
        resposta_da_janela(0, 0, 0, &secao_cheia()),
    );
    assert_eq!(
        contar_classe(&h, "EIXO"),
        1,
        "só o eixo do LandXML sai; a cópia na outra camada fica"
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(grupos(&h), (1, 1));
}

#[test]
fn aviso_do_landxml_mudou_nao_sai_com_superficie_velha() {
    // M7: o registro antigo faz os volumes acusarem o LandXML mudado; o comando não repete essa frase.
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let caminho = copia_sintetica("mudou-na-saida", "");
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    fluxo(
        &mut h,
        Pedido1::Arquivo(caminho.clone()),
        resposta_sintetica(&secao_cheia()),
    );
    std::fs::write(&caminho, format!("{SINT}<!-- revisao 1 -->\n")).unwrap();
    h.infos.clear();
    fluxo(
        &mut h,
        Pedido1::Arquivo(caminho.clone()),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(
        h.infos
            .iter()
            .all(|i| !i.contains("o LandXML mudou desde a importação")),
        "{:?}",
        h.infos
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.starts_with("aviso: as superfícies do desenho vieram do arquivo antigo")),
        "o aviso de superfície velha é quem avisa: {:?}",
        h.infos
    );
}

#[test]
fn projeto_sem_caminho_do_landxml_nao_avisa_troca_para_desenho() {
    // B8: sem a chave `landxml` com valor não houve LandXML para trocar: nenhum aviso de troca.
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let base = definir_texto(EXEMPLO, &[("landxml", None)]);
    let mut h = host_com_texto(&base);
    desenho_com_objetos(&mut h);
    fluxo(
        &mut h,
        Pedido1::Desenho,
        resposta_da_janela(0, 0, 0, &secao_cheia()),
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .all(|i| !i.contains("fonte mudou de landxml para desenho")),
        "{:?}",
        h.infos
    );
}

#[test]
fn calculo_que_falha_na_troca_para_objetos_avisa_a_troca_e_a_saida() {
    // B9: o cálculo falha depois de gravar. O aviso da troca e a saída do eixo e do perfil saem também.
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let base = definir_texto(EXEMPLO, &[("secao.faixa_busca", Some("1"))]);
    let mut h = host_com_texto(&base);
    desenho_com_objetos(&mut h);
    marcar_na_camada(&mut h, "EIXO", "TRS-DESVIO-EIXO");
    fluxo(
        &mut h,
        Pedido1::Desenho,
        resposta_da_janela(0, 0, 0, &secao_cheia()),
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("os dados ficaram gravados")),
        "{:?}",
        h.erros
    );
    assert!(
        h.infos.iter().any(|i| i == "aviso: TRS_CANALCOMPLETO: fonte mudou de landxml para desenho; o eixo e o perfil do LandXML saíram do desenho"),
        "{:?}",
        h.infos
    );
    assert_eq!(
        contar_classe(&h, "EIXO"),
        0,
        "o eixo do LandXML saiu mesmo com o cálculo que falhou"
    );
    assert_eq!(contar_classe(&h, "CANAL_PE"), 0, "sem canal");
    assert_eq!(grupos(&h), (1, 1));
}

#[test]
fn landxml_ignorado_sai_uma_vez_so() {
    // B11: o aviso vem da leitura do projeto e da conferência. Sai uma vez, e os volumes não o repetem.
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let base = definir_texto(
        EXEMPLO,
        &[("fonte", Some("desenho")), ("landxml", Some(SINT_ARQUIVO))],
    );
    let mut h = host_com_texto(&base);
    desenho_com_objetos(&mut h);
    fluxo(
        &mut h,
        Pedido1::Desenho,
        resposta_da_janela(0, 0, 0, &secao_cheia()),
    );
    let aviso = "aviso: landxml ignorado porque fonte = desenho";
    assert_eq!(
        h.infos.iter().filter(|i| *i == aviso).count(),
        1,
        "{:?}",
        h.infos
    );
}

#[test]
fn lado_vazio_de_talude_solo_e_aterro_tambem_pede_a_secao_tipo() {
    // R2: solo e aterro têm a mesma regra da rocha (campo de lados diferentes com um lado vazio).
    for (x, rotulo) in [
        ("talude_solo", "Talude em solo (H por V)"),
        ("talude_aterro", "Talude de aterro (H por V)"),
    ] {
        let chave = format!("secao.esquerdo.{x}");
        let base = definir_texto(CABECALHO, &[(chave.as_str(), Some("1,5"))]);
        let (mostrados, mantidos) = lados_do_texto(&base);
        assert!(!mostrados.contains(&x), "{x}: {mostrados:?}");
        assert!(mantidos.contains(&rotulo), "{mantidos:?}");
        let erro =
            texto_novo(&base, &fonte_landxml(), true, &secao_cheia(), &mostrados).unwrap_err();
        assert_eq!(
            erro,
            format!(
                "falta «{rotulo}» no lado direito. Os lados são diferentes neste desenho: preencha no botão Seção-tipo"
            )
        );
    }
}

#[test]
fn mesma_copia_com_outra_data_mantem_a_data_antiga() {
    // R3: mesmo tamanho e outra data também é arquivo diferente. O registro guarda a data antiga.
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let caminho = copia_sintetica("outra-data", "");
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    fluxo(
        &mut h,
        Pedido1::Arquivo(caminho.clone()),
        resposta_sintetica(&secao_cheia()),
    );
    let data_1 = modificado_registrado(&h).expect("a data da primeira rodada");
    let outra = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&caminho)
        .unwrap()
        .set_modified(outra)
        .unwrap();
    h.infos.clear();
    fluxo(
        &mut h,
        Pedido1::Arquivo(caminho.clone()),
        resposta_sintetica(&secao_cheia()),
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.starts_with("aviso: as superfícies do desenho vieram do arquivo antigo")),
        "a data diferente conta como arquivo diferente: {:?}",
        h.infos
    );
    assert_eq!(
        modificado_registrado(&h),
        Some(data_1),
        "a data antiga fica enquanto as superfícies forem as antigas"
    );
}

#[test]
fn registro_guarda_o_caminho_novo_mesmo_com_superficie_velha() {
    // R4: o caminho gravado é o do arquivo escolhido agora. Só tamanho e data ficam os antigos.
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let antigo = copia_sintetica("caminho-antigo", "");
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    fluxo(
        &mut h,
        Pedido1::Arquivo(antigo),
        resposta_sintetica(&secao_cheia()),
    );
    let novo = copia_sintetica("caminho-novo", "<!-- revisao 1 -->\n");
    fluxo(
        &mut h,
        Pedido1::Arquivo(novo.clone()),
        resposta_sintetica(&secao_cheia()),
    );
    assert_eq!(caminho_registrado(&h), novo.display().to_string());
}

#[test]
fn falha_ao_apagar_o_eixo_velho_pede_desfazer_e_nao_diz_pronto() {
    // R5 e R7: camada travada (remoção recusada) não é ignorada. O grupo fecha, pede desfazer e não diz
    // «pronto», porque o projeto já foi gravado.
    let _g = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = host_com_texto(EXEMPLO);
    desenho_com_objetos(&mut h);
    marcar_na_camada(&mut h, "EIXO", "TRS-DESVIO-EIXO");
    h.falha_remocao = true;
    fluxo(
        &mut h,
        Pedido1::Desenho,
        resposta_da_janela(0, 0, 0, &secao_cheia()),
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("não foi possível apagar o eixo e o perfil anteriores")),
        "{:?}",
        h.erros
    );
    assert!(
        h.erros.iter().any(|e| e.contains("desfaça uma vez (UNDO)")),
        "o projeto já foi gravado, então tem de desfazer: {:?}",
        h.erros
    );
    assert!(
        h.infos.iter().all(|i| !i.contains("pronto")),
        "{:?}",
        h.infos
    );
    assert!(h.paineis.is_empty(), "sem volumes");
    assert!(h.sujo, "o projeto mudou");
    assert_eq!(grupos(&h), (1, 1));
}

#[test]
fn volumes_que_falham_no_calculo_devolvem_falso() {
    // R6: volume que não calcula não é sucesso (quem chama não diz «pronto»). O LandXML existe, então a
    // leitura do projeto passa; o conteúdo não é XML, e a falha é do cálculo do volume (o fio com pulso).
    let dir = std::env::temp_dir().join(format!(
        "trsul-canal-completo-{}-volume-ruim",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let ruim = dir.join("ruim.xml");
    std::fs::write(&ruim, "isto não é um LandXML\n").unwrap();
    let caminho = ruim.display().to_string();
    let base = definir_texto(EXEMPLO, &[("landxml", Some(caminho.as_str()))]);
    let mut h = host_com_texto(&base);
    let ok = volumes::executar_em(
        &mut h,
        COMANDO,
        projeto_dwg::NOME,
        PAINEL_VOLUMES,
        "TRSul: volumes",
        "volumes",
        &[],
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!ok, "{:?}", h.erros);
    assert!(
        h.erros.iter().any(|e| e.starts_with("TRS_CANALCOMPLETO: ")),
        "{:?}",
        h.erros
    );
}

#[test]
fn mensagem_para_a_janela_troca_a_chave_do_lado_direito() {
    // R8: o lado direito vira o rótulo, como o esquerdo e a chave sem lado.
    assert_eq!(
        mensagem_para_a_janela(
            "linha 9: `secao.direito.talude_solo` (ou `secao.talude_solo`) não é número"
        ),
        "«Talude em solo (H por V)» não é número"
    );
}

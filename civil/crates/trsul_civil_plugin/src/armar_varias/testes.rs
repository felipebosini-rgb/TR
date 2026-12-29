//! Testes do `TRS_ARMAR` em várias peças (Parte 6C3): V1 a V15 do briefing e os ramos que cada um deles toca.
//! A trava é a de `armar_testes` (os estados `PENDENTE`, `RESPOSTA`, `APAGAR` e os desta parte são compartilhados).

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use aco_lista::Bitola;
use aco_lista::conjunto::{ConjuntoModelado, NovoConjunto, RegistroConjuntos};
use civil_bim::{ElementoBim, MaterialConcreto, gerar_malha};
use ocs_plugin_api::dialog::{DialogControl, DialogResponse, DialogValue};
use ocs_plugin_api::host::{CommandStep, Handle, XRecordEntry};

use super::*;
use crate::armar::testes::trava;
use crate::armar_dwg::NOME_PECAS;
use crate::barra::cota_texto;
use crate::bim::criar_elemento;
use crate::conjunto_dwg::{self, ler_registro};
use crate::teste_host::FakeHost;

/// Pilar retangular de base `base` (m), seção `largura × profundidade` (m), rotação 0.
fn pilar_em(id: &str, base: [f64; 3], largura: f64, profundidade: f64) -> ElementoBim {
    ElementoBim::PilarRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        base,
        largura,
        profundidade,
        altura: 3.0,
        rotacao_rad: 0.0,
        material: MaterialConcreto::padrao(),
    }
}

/// Pilar 0,30 × 0,40 em `x` (y = 20, z = 100): cada um fica longe dos outros, em x.
fn pilar(id: &str, x: f64) -> ElementoBim {
    pilar_em(id, [x, 20.0, 100.0], 0.30, 0.40)
}

/// Sapata 2,00 × 2,00 × 0,50, pescoço 0,30, topo `topo × topo`, com centro da base em `x`.
fn sapata_com_topo(id: &str, x: f64, topo: f64) -> ElementoBim {
    ElementoBim::SapataIsolada {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        centro_base: [x, 0.0, 0.0],
        largura_x: 2.0,
        largura_y: 2.0,
        altura_base: 0.5,
        altura_pescoco: 0.3,
        topo_x: topo,
        topo_y: topo,
        material: MaterialConcreto::padrao(),
    }
}

/// Sapata com topo 0,60 × 0,60 (o do briefing).
fn sapata_em(id: &str, x: f64) -> ElementoBim {
    sapata_com_topo(id, x, 0.6)
}

/// Laje retangular 5 × 4 m a partir de `x0`, topo em z = 10, espessura 0,20.
fn laje_em(id: &str, x0: f64) -> ElementoBim {
    ElementoBim::LajeMacica {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[x0, 0.0], [x0 + 5.0, 0.0], [x0 + 5.0, 4.0], [x0, 4.0]],
        cota_topo: 10.0,
        espessura: 0.20,
        material: MaterialConcreto::padrao(),
    }
}

/// Viga 0,20 × 0,50 de `inicio` a `fim`.
fn viga(id: &str, inicio: [f64; 3], fim: [f64; 3]) -> ElementoBim {
    ElementoBim::VigaRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio,
        fim,
        largura: 0.20,
        altura: 0.50,
        material: MaterialConcreto::padrao(),
    }
}

/// Muro de arrimo de `inicio` a `fim` (base 0,40, topo 0,25, altura 3, sapata 2,00 × 0,40).
fn muro(id: &str, inicio: [f64; 3], fim: [f64; 3]) -> ElementoBim {
    ElementoBim::MuroArrimo {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio,
        fim,
        espessura_base: 0.40,
        espessura_topo: 0.25,
        altura: 3.0,
        largura_sapata: 2.00,
        espessura_sapata: 0.40,
        material: MaterialConcreto::padrao(),
    }
}

/// Põe a peça no desenho e devolve o handle.
fn criar(host: &mut FakeHost, elemento: ElementoBim) -> Handle {
    criar_elemento(host, elemento).expect("peça de teste")
}

/// Passo de discretização dos arcos (o do desenho).
fn passo() -> f64 {
    conjunto_dwg::PASSO_GRAUS.to_radians()
}

/// Valor de escolha (Choice) para um par da janela.
fn opcao(indice: usize) -> DialogValue {
    DialogValue::Choice {
        index: indice,
        text: String::new(),
    }
}

/// Valor de texto para um par da janela.
fn txt(t: &str) -> DialogValue {
    DialogValue::Text(t.to_owned())
}

/// Índice de uma bitola na lista da janela.
fn indice_da_bitola(bitola: Bitola) -> usize {
    Bitola::TODAS
        .iter()
        .position(|b| *b == bitola)
        .expect("bitola da lista")
}

/// Mapa da janela aberta: os padrões de cada campo, com os `pares` por cima (como a resposta do usuário).
fn mapa_da_janela(
    janela: &dyn InteractiveCommand,
    pares: &[(&str, DialogValue)],
) -> HashMap<String, DialogValue> {
    let mut mapa = HashMap::new();
    if let Some(def) = janela.modal_dialog() {
        for linha in &def.rows {
            for controle in &linha.controls {
                match controle {
                    DialogControl::Choice {
                        id,
                        options,
                        default_index,
                        ..
                    } => {
                        let texto = options.get(*default_index).cloned().unwrap_or_default();
                        mapa.insert(
                            id.clone(),
                            DialogValue::Choice {
                                index: *default_index,
                                text: texto,
                            },
                        );
                    }
                    DialogControl::Text { id, default, .. } => {
                        mapa.insert(id.clone(), DialogValue::Text(default.clone()));
                    }
                    _ => {}
                }
            }
        }
    }
    for (chave, valor) in pares {
        mapa.insert((*chave).to_owned(), valor.clone());
    }
    mapa
}

/// Confirma a janela aberta com os `pares` e roda o passo que ela despacha (a gravação).
fn confirmar(host: &mut FakeHost, pares: &[(&str, DialogValue)]) {
    let mut janela = host.janela_aberta.take().expect("janela aberta");
    let mapa = mapa_da_janela(janela.as_ref(), pares);
    let passo = match janela.on_dialog_response(DialogResponse::Submitted(mapa)) {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("a janela não despachou a gravação: {outro:?}"),
    };
    assert!(crate::comandos::despachar(host, &passo), "{passo}");
}

/// Seleção do desenho e `TRS_ARMAR` (a pré-seleção). Deixa a janela aberta.
fn abrir_pela_selecao(host: &mut FakeHost, handles: &[Handle]) {
    host.set_selection(handles).expect("seleção");
    assert!(crate::comandos::despachar(host, "TRS_ARMAR"));
}

/// Uma peça só, pelo caminho de sempre: `TRS_ARMAR`, clique, janela e gravação.
fn armar_um(host: &mut FakeHost, handle: Handle, pares: &[(&str, DialogValue)]) {
    host.set_selection(&[]).expect("limpa a seleção");
    assert!(crate::comandos::despachar(host, "TRS_ARMAR"));
    let mut clique = host.janela_aberta.take().expect("clique");
    let CommandStep::Dispatch(passo) = clique.on_object_pick(handle, [0.0; 3]) else {
        panic!("o clique despacha a janela");
    };
    assert!(crate::comandos::despachar(host, &passo));
    confirmar(host, pares);
}

/// Registro de conjuntos do desenho.
fn registro(host: &FakeHost) -> RegistroConjuntos {
    ler_registro(host).expect("registro")
}

/// Linhas `A|…` do XRecord de armações, como texto.
fn linhas(host: &FakeHost) -> Vec<String> {
    host.xrecords
        .get(NOME_PECAS)
        .map(|entradas| {
            entradas
                .iter()
                .filter_map(|e| match &e.value {
                    ocs_plugin_api::host::XRecordValue::String(t) => Some(t.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Armações legíveis do XRecord.
fn pecas(host: &FakeHost) -> Vec<DadosPeca> {
    armar_dwg::ler(host).expect("lê as armações").legiveis
}

/// Barras (entidades com carimbo de conjunto) no desenho.
fn barras_no_desenho(host: &FakeHost) -> usize {
    host.doc
        .entities()
        .filter(|e| conjunto_dwg::id_do_carimbo(e).is_some())
        .count()
}

/// Soma das barras que o registro prevê.
fn barras_do_registro(host: &FakeHost) -> u32 {
    registro(host)
        .conjuntos
        .iter()
        .map(|c| c.distribuicao.n)
        .sum()
}

/// Pontos de eixo de um conjunto (m).
fn pontos_do_conjunto(c: &ConjuntoModelado) -> Vec<[f64; 3]> {
    c.eixos_m(passo())
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .collect()
}

/// Caixa envolvente de um sólido, pelos vértices da malha de `gerar_malha` (m).
fn caixa(elemento: &ElementoBim) -> ([f64; 3], [f64; 3]) {
    let malha = gerar_malha(elemento).expect("malha do elemento");
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in &malha.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    (lo, hi)
}

/// Conjuntos do registro cujos ids caem na faixa `primeiro..=ultimo`.
fn conjuntos_da_faixa(
    reg: &RegistroConjuntos,
    primeiro: u32,
    ultimo: u32,
) -> Vec<ConjuntoModelado> {
    reg.conjuntos
        .iter()
        .filter(|c| (primeiro..=ultimo).contains(&c.id))
        .cloned()
        .collect()
}

/// Os eixos de cada peça ficam dentro do seu sólido, a `cobrimento` ou mais de cada face em x e y (o pilar do teste é
/// reto, com rotação 0). Confere a faixa de cada armação.
fn barras_dentro_do_solido(
    host: &FakeHost,
    elementos: &[(String, ElementoBim)],
    cobrimento_m: f64,
) {
    let reg = registro(host);
    for peca in pecas(host) {
        let Some((_, elemento)) = elementos
            .iter()
            .find(|(id, _)| id.as_str() == peca.origem.texto())
        else {
            panic!("peça {} sem sólido de teste", peca.origem.texto());
        };
        let (lo, hi) = caixa(elemento);
        for c in conjuntos_da_faixa(&reg, peca.primeiro, peca.ultimo) {
            for p in pontos_do_conjunto(&c) {
                for k in 0..2 {
                    let folga = (p[k] - lo[k]).min(hi[k] - p[k]);
                    assert!(
                        folga >= cobrimento_m - 1e-6,
                        "{}: ponto {p:?} a {folga} m da face (eixo {k})",
                        peca.origem.texto()
                    );
                }
                assert!(
                    p[2] >= lo[2] - 1e-6 && p[2] <= hi[2] + 1e-6,
                    "{}: ponto {p:?} fora da altura do sólido",
                    peca.origem.texto()
                );
            }
        }
    }
}

/// Posições (N) dos conjuntos de uma armação de um sólido, sem repetir, em ordem.
fn posicoes(reg: &RegistroConjuntos) -> Vec<u32> {
    let mut v: Vec<u32> = reg.conjuntos.iter().map(|c| c.pos).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Linhas que tenham esse texto (o texto da mensagem).
fn tem_info(host: &FakeHost, texto: &str) -> bool {
    host.infos.iter().any(|m| m.contains(texto))
}

/// Quantas vezes um passo do desenho aparece na sequência.
fn conta_seq(host: &FakeHost, prefixo: &str) -> usize {
    host.sequencia
        .iter()
        .filter(|s| s.starts_with(prefixo))
        .count()
}

/// Mensagem de que o texto de uma janela (a primeira linha de informação) é esse.
fn texto_info_da_janela(janela: &dyn InteractiveCommand) -> String {
    let def = janela.modal_dialog().expect("janela de diálogo");
    def.rows
        .iter()
        .flat_map(|linha| linha.controls.iter())
        .find_map(|controle| match controle {
            DialogControl::InfoText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Como `abrir_pela_selecao` e a janela já lida: o texto de informação da janela aberta.
fn texto_da_janela_aberta(host: &mut FakeHost) -> String {
    let janela = host.janela_aberta.take().expect("janela aberta");
    let texto = texto_info_da_janela(janela.as_ref());
    host.janela_aberta = Some(janela);
    texto
}

/// Um pilar qualquer armado sozinho, num desenho novo, para comparar posições e linhas.
fn pilar_sozinho_armado() -> FakeHost {
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    armar_um(&mut host, p1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host
}

/// Mensagens e erros limpos, e o desenho sem sujeira, para o próximo passo de um teste.
fn limpar(host: &mut FakeHost) {
    host.infos.clear();
    host.erros.clear();
    host.sujo = false;
    host.eventos.clear();
    host.sequencia.clear();
}

// ---------------------------------------------------------------------------------------------------------------------
// V1 a V4: pré-seleção, a janela única, a mesma receita, o que não cabe, o campo inválido.
// ---------------------------------------------------------------------------------------------------------------------

/// V1: três pilares iguais, pré-seleção e padrões da tabela: uma janela, 3 linhas, 9 conjuntos, faixas contíguas e
/// disjuntas, as mesmas posições N de um pilar sozinho, um grupo de desfazer, e as barras dentro do SEU sólido.
#[test]
fn v1_tres_pilares_pre_selecao_uma_janela_um_grupo() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    let p3 = criar(&mut host, pilar("P3", 30.0));
    host.sequencia.clear();
    abrir_pela_selecao(&mut host, &[p1, p2, p3]);
    assert_eq!(host.janelas, 1, "uma janela só");
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: armar 3 pilares")
    );
    confirmar(&mut host, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);

    let reg = registro(&host);
    assert_eq!(reg.conjuntos.len(), 9, "três conjuntos por pilar");
    let faixas: Vec<(u32, u32)> = pecas(&host)
        .iter()
        .map(|p| (p.primeiro, p.ultimo))
        .collect();
    assert_eq!(
        faixas,
        vec![(1, 3), (4, 6), (7, 9)],
        "faixas contíguas e disjuntas"
    );
    assert_eq!(linhas(&host).len(), 3);
    let base = posicoes(&registro(&pilar_sozinho_armado()));
    assert_eq!(
        posicoes(&reg),
        base,
        "as mesmas posições N de um pilar sozinho"
    );
    assert_eq!(conta_seq(&host, "begin:TRSul: armar várias peças"), 1);
    assert_eq!(conta_seq(&host, "end"), 1);
    assert_eq!(
        host.sequencia
            .iter()
            .filter(|s| s.starts_with("begin:"))
            .count(),
        1
    );

    let total = barras_do_registro(&host);
    let mensagem = format!(
        "TRS_ARMAR: 3 pilares armados: 9 conjunto(s), {total} barra(s), {}",
        malha_plano::faixas(&base)
    );
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some(mensagem.as_str())
    );
    let solidos = [
        ("P1".to_owned(), pilar("P1", 10.0)),
        ("P2".to_owned(), pilar("P2", 20.0)),
        ("P3".to_owned(), pilar("P3", 30.0)),
    ];
    barras_dentro_do_solido(&host, &solidos, 0.03);
    assert_eq!(barras_no_desenho(&host), total as usize);
}

/// V2: armar P1, P2 e P3 um a um, pelo clique, e as três de uma vez dão as mesmas linhas e os mesmos conjuntos (receita,
/// pose, N).
#[test]
fn v2_igual_ao_clique() {
    let _t = trava();
    let mut um_a_um = FakeHost::default();
    let handles: Vec<Handle> = ["P1", "P2", "P3"]
        .iter()
        .enumerate()
        .map(|(i, id)| criar(&mut um_a_um, pilar(id, 10.0 + 10.0 * i as f64)))
        .collect();
    for h in &handles {
        armar_um(&mut um_a_um, *h, &[]);
    }
    let mut de_uma_vez = FakeHost::default();
    let handles2: Vec<Handle> = ["P1", "P2", "P3"]
        .iter()
        .enumerate()
        .map(|(i, id)| criar(&mut de_uma_vez, pilar(id, 10.0 + 10.0 * i as f64)))
        .collect();
    abrir_pela_selecao(&mut de_uma_vez, &handles2);
    confirmar(&mut de_uma_vez, &[]);
    assert_eq!(linhas(&um_a_um), linhas(&de_uma_vez));
    assert_eq!(
        registro(&um_a_um).conjuntos,
        registro(&de_uma_vez).conjuntos
    );
}

/// V3: um pilar de 12 × 12 cm não cabe com Ø25: os outros armam, a linha dele sai com o nome e o motivo, nada dele entra
/// no desenho, e ele fica selecionado.
#[test]
fn v3_um_que_nao_cabe_fica_de_fora_e_selecionado() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    let p3 = criar(&mut host, pilar_em("P3", [30.0, 20.0, 100.0], 0.12, 0.12));
    abrir_pela_selecao(&mut host, &[p1, p2, p3]);
    let bitola25 = indice_da_bitola(Bitola::D25);
    confirmar(&mut host, &[("long_bitola", opcao(bitola25))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let nomes: Vec<String> = pecas(&host)
        .iter()
        .map(|p| p.origem.texto().to_owned())
        .collect();
    assert_eq!(nomes, vec!["P1".to_owned(), "P2".to_owned()]);
    assert!(
        host.infos
            .iter()
            .any(|m| m.starts_with("TRS_ARMAR: 1 não armada (P3): ")),
        "{:?}",
        host.infos
    );
    assert!(tem_info(
        &host,
        "TRS_ARMAR: as não armadas ficaram selecionadas; rode TRS_ARMAR para armá-las com outros valores"
    ));
    assert_eq!(
        host.selection(),
        vec![p3],
        "o que não coube fica selecionado"
    );
    assert!(
        linhas(&host).iter().all(|l| !l.contains("B:P3")),
        "nenhuma linha de P3"
    );
}

/// V4: nenhuma peça cabe (campo inválido «abc»): um só `push_error`, com o motivo uma vez e todos os nomes; o host igual
/// ao de antes (entidades, XRecords, undo e sujo).
#[test]
fn v4_nenhuma_cabe_campo_invalido_um_erro_so() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    let p3 = criar(&mut host, pilar("P3", 30.0));
    abrir_pela_selecao(&mut host, &[p1, p2, p3]);
    limpar(&mut host);
    let entidades_antes = host.doc.entities().count();
    let xrecords_antes = host.xrecords.clone();
    confirmar(&mut host, &[("cobrimento", txt("abc"))]);
    assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
    let erro = host.erros.first().cloned().unwrap_or_default();
    assert!(
        erro.starts_with("TRS_ARMAR: 3 não armadas (P1, P2, P3): "),
        "{erro}"
    );
    assert!(erro.ends_with("; nada mudou"), "{erro}");
    assert_eq!(host.doc.entities().count(), entidades_antes);
    assert_eq!(host.xrecords, xrecords_antes);
    assert_eq!(
        conta_seq(&host, "begin:"),
        0,
        "nenhum grupo de desfazer aberto"
    );
    assert!(!host.sujo);
}

// ---------------------------------------------------------------------------------------------------------------------
// V5 a V6 e V15: rearmar.
// ---------------------------------------------------------------------------------------------------------------------

/// V5: três armados, e a receita muda em todos. Nenhuma barra antiga, os mesmos ids de linha, as mesmas posições N de uma
/// armação nova (reaproveitadas, não N4+), e a frase «já tinham armação».
#[test]
fn v5_rearmar_tres_com_receita_nova_reaproveita_n() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    let p3 = criar(&mut host, pilar("P3", 30.0));
    abrir_pela_selecao(&mut host, &[p1, p2, p3]);
    confirmar(&mut host, &[]);
    let ids_antes: Vec<u32> = pecas(&host).iter().map(|p| p.id).collect();
    limpar(&mut host);
    let antigas: BTreeSet<Handle> = (1..=9)
        .flat_map(|id| conjunto_dwg::handles_dos_conjuntos(&host, &[id]))
        .collect();

    abrir_pela_selecao(&mut host, &[p1, p2, p3]);
    let receita = [
        ("long_bitola", opcao(indice_da_bitola(Bitola::D16))),
        ("long_n", txt("3")),
    ];
    confirmar(&mut host, &receita);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        tem_info(&host, "(3 já tinham armação, que foi trocada)"),
        "{:?}",
        host.infos
    );
    let ids_depois: Vec<u32> = pecas(&host).iter().map(|p| p.id).collect();
    assert_eq!(ids_depois, ids_antes, "mesmos ids de linha");
    assert!(
        antigas
            .iter()
            .all(|h| !host.doc.entities().any(|e| e.common().handle == *h)),
        "nenhuma barra antiga no desenho"
    );
    assert_eq!(barras_no_desenho(&host) as u32, barras_do_registro(&host));

    let mut novo = FakeHost::default();
    let q1 = criar(&mut novo, pilar("P1", 10.0));
    let q2 = criar(&mut novo, pilar("P2", 20.0));
    let q3 = criar(&mut novo, pilar("P3", 30.0));
    abrir_pela_selecao(&mut novo, &[q1, q2, q3]);
    confirmar(&mut novo, &receita);
    assert_eq!(
        posicoes(&registro(&host)),
        posicoes(&registro(&novo)),
        "N reaproveitados (não N4+)"
    );
}

/// V6: uma peça não cabe na receita nova: a armação antiga dela fica intacta (conjuntos, barras e linha), e a
/// mensagem diz isso.
#[test]
fn v6_rearmar_um_que_nao_cabe_fica_com_a_armacao_antiga() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    let p3 = criar(&mut host, pilar_em("P3", [30.0, 20.0, 100.0], 0.14, 0.14));
    abrir_pela_selecao(&mut host, &[p1, p2, p3]);
    confirmar(&mut host, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let linha_p3 = linhas(&host)
        .into_iter()
        .find(|l| l.contains("B:P3"))
        .expect("linha de P3");
    let conjuntos_p3 = {
        let antiga = pecas(&host)
            .into_iter()
            .find(|p| p.origem.texto() == "P3")
            .expect("P3");
        conjuntos_da_faixa(&registro(&host), antiga.primeiro, antiga.ultimo)
    };
    let barras_p3: Vec<Handle> = conjuntos_p3
        .iter()
        .flat_map(|c| conjunto_dwg::handles_dos_conjuntos(&host, &[c.id]))
        .collect();
    limpar(&mut host);

    abrir_pela_selecao(&mut host, &[p1, p2, p3]);
    confirmar(
        &mut host,
        &[
            ("long_bitola", opcao(indice_da_bitola(Bitola::D25))),
            ("long_n", txt("3")),
        ],
    );
    assert!(
        host.infos
            .iter()
            .any(|m| m.contains("continua com a armação anterior") && m.contains("P3")),
        "{:?}",
        host.infos
    );
    assert!(linhas(&host).contains(&linha_p3), "linha de P3 intacta");
    let reg = registro(&host);
    let depois = {
        let antiga = pecas(&host)
            .into_iter()
            .find(|p| p.origem.texto() == "P3")
            .expect("P3");
        conjuntos_da_faixa(&reg, antiga.primeiro, antiga.ultimo)
    };
    assert_eq!(depois, conjuntos_p3, "conjuntos de P3 intactos");
    assert!(
        barras_p3
            .iter()
            .all(|h| host.doc.entities().any(|e| e.common().handle == *h)),
        "barras de P3 no desenho"
    );
}

/// V15: rearmar só P1 e P2: a linha de P3 (não selecionada) fica igual, byte a byte, e os conjuntos dela também.
#[test]
fn v15_rearme_linha_de_outra_peca_igual_byte_a_byte() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    let p3 = criar(&mut host, pilar("P3", 30.0));
    abrir_pela_selecao(&mut host, &[p1, p2, p3]);
    confirmar(&mut host, &[]);
    let linha_p3 = linhas(&host)
        .into_iter()
        .find(|l| l.contains("B:P3"))
        .expect("linha");
    let peca_p3 = pecas(&host)
        .into_iter()
        .find(|p| p.origem.texto() == "P3")
        .expect("P3");
    let conj_p3 = conjuntos_da_faixa(&registro(&host), peca_p3.primeiro, peca_p3.ultimo);
    limpar(&mut host);

    abrir_pela_selecao(&mut host, &[p1, p2]);
    confirmar(
        &mut host,
        &[("long_bitola", opcao(indice_da_bitola(Bitola::D16)))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        linhas(&host).iter().find(|l| l.contains("B:P3")),
        Some(&linha_p3)
    );
    let peca_depois = pecas(&host)
        .into_iter()
        .find(|p| p.origem.texto() == "P3")
        .expect("P3");
    assert_eq!(
        conjuntos_da_faixa(&registro(&host), peca_depois.primeiro, peca_depois.ultimo),
        conj_p3
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// V7: tipos misturados, pilar circular, id fora do projeto, linha ilegível.
// ---------------------------------------------------------------------------------------------------------------------

/// V7a: pilar e viga na mesma seleção: uma mensagem de erro, nada muda, sem janela.
#[test]
fn v7a_tipos_misturados_recusa_sem_janela() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let v1 = criar(&mut host, viga("V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]));
    let janelas = host.janelas;
    host.set_selection(&[p1, v1]).expect("seleção");
    assert!(crate::comandos::despachar(&mut host, "TRS_ARMAR"));
    assert_eq!(host.janelas, janelas, "sem janela");
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMAR: a seleção mistura tipos (1 pilar, 1 viga); selecione peças de um tipo só")
    );
    assert!(linhas(&host).is_empty());
}

/// V7b: pilar circular vai para a lista de fora com o motivo, e o resto arma; um pilar a mais, com id fora do projeto
/// (a peça saiu do desenho depois de selecionada), também sai com o motivo do projeto.
#[test]
fn v7b_circular_e_id_fora_do_projeto_ficam_de_fora() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    let circular = criar(
        &mut host,
        ElementoBim::PilarCircular {
            id: "PC".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [40.0, 20.0, 100.0],
            diametro: 0.40,
            altura: 3.0,
            material: MaterialConcreto::padrao(),
        },
    );
    let p9 = criar(&mut host, pilar("P9", 50.0));
    host.set_selection(&[p1, p2, circular, p9])
        .expect("seleção");
    host.doc.remove_entity(p9);
    assert!(crate::comandos::despachar(&mut host, "TRS_ARMAR"));
    let texto = texto_da_janela_aberta(&mut host);
    assert!(texto.starts_with("Peças: P1, P2."), "{texto}");
    assert!(texto.contains("Ficam de fora: PC, P9."), "{texto}");
    confirmar(&mut host, &[]);
    assert!(
        host.infos
            .iter()
            .any(|m| m.starts_with("TRS_ARMAR: 1 não armada (PC): ")
                && m.contains("ainda não tem armação padrão")),
        "{:?}",
        host.infos
    );
    assert!(
        host.infos
            .iter()
            .any(|m| m.starts_with("TRS_ARMAR: 1 não armada (P9): não está no projeto BIM")),
        "{:?}",
        host.infos
    );
    assert_eq!(pecas(&host).len(), 2);
}

/// V7c: a linha de uma armação de peça se torna ilegível: a peça fica de fora com o motivo `MOTIVO_ILEGIVEL`, e o
/// resto arma (a linha dela continua como está).
#[test]
fn v7c_linha_ilegivel_fica_de_fora_e_o_resto_arma() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    let p3 = criar(&mut host, pilar("P3", 30.0));
    abrir_pela_selecao(&mut host, &[p1, p2, p3]);
    confirmar(&mut host, &[]);
    if let Some(entradas) = host.xrecords.get_mut(NOME_PECAS) {
        for e in entradas.iter_mut() {
            match &mut e.value {
                ocs_plugin_api::host::XRecordValue::String(t) if t.contains("B:P3") => {
                    *t = t.replacen("|pilar|", "|circular|", 1);
                }
                _ => {}
            }
        }
    }
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[p1, p2, p3]);
    confirmar(&mut host, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        host.infos.iter().any(|m| m
            .starts_with("TRS_ARMAR: 1 não armada (P3): a armação guardada não se lê; apague as barras com TRS_CONJUNTOAPAGAR")),
        "{:?}",
        host.infos
    );
    assert!(
        linhas(&host).iter().any(|l| l.contains("|circular|")),
        "linha ilegível intacta"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// V8: sólidos mandam sobre barras.
// ---------------------------------------------------------------------------------------------------------------------

/// V8: com sólido de sapata e barra de um pilar armado na mesma seleção, só as sapatas contam. Só barras de duas peças:
/// as duas peças.
#[test]
fn v8_solidos_mandam_sobre_barras() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    let p1 = criar(&mut host, pilar("P1", 20.0));
    let p2 = criar(&mut host, pilar("P2", 30.0));
    armar_um(&mut host, p1, &[]);
    armar_um(&mut host, p2, &[]);
    limpar(&mut host);
    let barra_p1 = conjunto_dwg::handles_dos_conjuntos(&host, &[1])[0];

    abrir_pela_selecao(&mut host, &[s1, s2, barra_p1]);
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: armar 2 sapatas")
    );
    assert!(texto_da_janela_aberta(&mut host).starts_with("Peças: S1, S2."));
    host.janela_aberta = None;

    let mut outro = FakeHost::default();
    let q1 = criar(&mut outro, pilar("P1", 20.0));
    let q2 = criar(&mut outro, pilar("P2", 30.0));
    armar_um(&mut outro, q1, &[]);
    armar_um(&mut outro, q2, &[]);
    let barras: Vec<Handle> = [1u32, 4]
        .iter()
        .filter_map(|id| {
            conjunto_dwg::handles_dos_conjuntos(&outro, &[*id])
                .first()
                .copied()
        })
        .collect();
    abrir_pela_selecao(&mut outro, &barras);
    assert_eq!(
        outro.titulos.last().map(String::as_str),
        Some("TRSul: armar 2 pilares")
    );
    assert!(texto_da_janela_aberta(&mut outro).starts_with("Peças: P1, P2."));
}

// ---------------------------------------------------------------------------------------------------------------------
// V9: sapatas com arranque (pilar armado, pilar sem armação, sem pilar).
// ---------------------------------------------------------------------------------------------------------------------

/// Pilar P sobre a sapata de centro `x`: seção 0,40 × 0,40, base na cota do topo (0,80).
fn pilar_sobre(id: &str, x: f64) -> ElementoBim {
    pilar_em(id, [x, 0.0, 0.8], 0.40, 0.40)
}

/// V9: três sapatas com arranque «Sim»: a 1ª com pilar armado (barras próprias, diferentes das digitadas), a 2ª com
/// pilar sem armação, a 3ª sem pilar. Campos guardados de cada uma, avisos A e B com os nomes certos, e a janela
/// individual da 1ª reabre com os valores do pilar dela.
#[test]
fn v9_sapatas_com_arranque_campos_e_avisos() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    let s3 = criar(&mut host, sapata_com_topo("S3", 20.0, 0.8));
    let pilar1 = criar(&mut host, pilar_sobre("PA", 0.0));
    criar(&mut host, pilar_sobre("PB", 10.0));
    armar_um(
        &mut host,
        pilar1,
        &[
            ("long_bitola", opcao(indice_da_bitola(Bitola::D16))),
            ("long_n", txt("3")),
            ("inter_n", txt("1")),
            ("cobrimento", txt("2,5")),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    limpar(&mut host);

    abrir_pela_selecao(&mut host, &[s1, s2, s3]);
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: armar 3 sapatas")
    );
    let mut janela = host.janela_aberta.take().expect("janela");
    let mapa = mapa_da_janela(janela.as_ref(), &[]);
    assert!(
        matches!(
            mapa.get("arranque"),
            Some(DialogValue::Choice { index: 1, .. })
        ),
        "arranque «Sim» porque uma sapata tem pilar"
    );
    assert_eq!(
        mapa.get("p_largura"),
        Some(&txt(&cota_texto(60.0))),
        "menor topo"
    );
    let passo = match janela.on_dialog_response(DialogResponse::Submitted(mapa)) {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("{outro:?}"),
    };
    assert!(crate::comandos::despachar(&mut host, &passo));
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(tem_info(
        &host,
        "TRS_ARMAR: sem pilar retangular com a base no topo, o arranque ficou no centro, sem giro: S3"
    ));
    assert!(tem_info(
        &host,
        "TRS_ARMAR: pilar em cima ainda sem armação, arranque com as barras digitadas (confira): S2"
    ));
    let pecas_sapata = pecas(&host);
    let campo = |id: &str, chave: &str| -> Option<CampoJanela> {
        pecas_sapata
            .iter()
            .find(|p| p.origem.texto() == id)
            .and_then(|p| {
                p.campos
                    .iter()
                    .find(|(k, _)| k == chave)
                    .map(|(_, v)| v.clone())
            })
    };
    let texto_c = |t: &str| Some(CampoJanela::Texto(t.to_owned()));
    assert_eq!(
        campo("S1", "p_n"),
        texto_c("3"),
        "S1: barras do pilar armado"
    );
    assert_eq!(
        campo("S1", "p_bitola"),
        Some(CampoJanela::Indice(indice_da_bitola(Bitola::D16)))
    );
    assert_eq!(campo("S1", "p_largura"), texto_c(&cota_texto(40.0)));
    assert_ne!(
        campo("S2", "p_n"),
        texto_c("3"),
        "S2: barras digitadas, não as do pilar"
    );
    assert_eq!(
        campo("S2", "p_largura"),
        texto_c(&cota_texto(40.0)),
        "S2: seção do pilar dela"
    );
    assert_eq!(
        campo("S3", "p_largura"),
        texto_c(&cota_texto(60.0)),
        "S3: seção digitada (topo)"
    );
    assert_eq!(campo("S3", "arranque"), Some(CampoJanela::Indice(1)));

    // A janela individual da 1ª (S1) reabre com as barras e a seção do pilar dela.
    host.set_selection(&[]).expect("limpa");
    armar::guardar_alvo(Instant::now(), s1);
    armar::despachar_janela(&mut host);
    let janela1 = host.janela_aberta.take().expect("janela individual");
    let mapa1 = mapa_da_janela(janela1.as_ref(), &[]);
    assert_eq!(
        mapa1.get("p_n"),
        Some(&txt("3")),
        "reabre com as barras do pilar dela"
    );
    assert_eq!(mapa1.get("p_largura"), Some(&txt(&cota_texto(40.0))));
}

// ---------------------------------------------------------------------------------------------------------------------
// V10: laje, viga e muro, duas de cada.
// ---------------------------------------------------------------------------------------------------------------------

/// V10: duas lajes, duas vigas e dois muros armam, cada tipo numa janela, com a concordância da mensagem.
#[test]
fn v10_laje_viga_e_muro_duas_de_cada() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar(&mut host, laje_em("L1", 0.0));
    let l2 = criar(&mut host, laje_em("L2", 10.0));
    abrir_pela_selecao(&mut host, &[l1, l2]);
    confirmar(&mut host, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.starts_with("TRS_ARMAR: 2 lajes armadas: ")),
        "{:?}",
        host.infos
    );

    limpar(&mut host);
    let v1 = criar(&mut host, viga("V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]));
    let v2 = criar(&mut host, viga("V2", [0.0, 10.0, 3.0], [5.0, 10.0, 3.0]));
    abrir_pela_selecao(&mut host, &[v1, v2]);
    confirmar(&mut host, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.starts_with("TRS_ARMAR: 2 vigas armadas: ")),
        "{:?}",
        host.infos
    );

    limpar(&mut host);
    let m1 = criar(&mut host, muro("M1", [0.0, 30.0, 0.0], [5.0, 30.0, 0.0]));
    let m2 = criar(&mut host, muro("M2", [0.0, 40.0, 0.0], [5.0, 40.0, 0.0]));
    abrir_pela_selecao(&mut host, &[m1, m2]);
    confirmar(&mut host, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.starts_with("TRS_ARMAR: 2 muros armados: ")),
        "{:?}",
        host.infos
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// V11: fluxo sem pré-seleção, os passos internos, o Enter vazio, o cancelar.
// ---------------------------------------------------------------------------------------------------------------------

/// V11: `TRS_ARMAR`, Enter, duas levas de seleção e Enter dão o mesmo que V1; uma peça só cai na janela de hoje; Enter
/// sem nada dá erro; a pré-seleção sem peça segue para o clique; pedidos internos e vencidos; cancelar não faz nada.
#[test]
fn v11_fluxo_sem_pre_selecao_e_passos_internos() {
    let _t = trava();
    // Enter no clique, duas levas e Enter.
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    let p3 = criar(&mut host, pilar("P3", 30.0));
    host.set_selection(&[]).expect("limpa");
    assert!(crate::comandos::despachar(&mut host, "TRS_ARMAR"));
    let mut clique = host.janela_aberta.take().expect("clique");
    let CommandStep::Dispatch(passo) = clique.on_enter() else {
        panic!("Enter no clique abre a seleção");
    };
    assert_eq!(passo, COMANDO_SELECIONAR);
    assert!(crate::comandos::despachar(&mut host, &passo));
    let mut selecao = host.janela_aberta.take().expect("seleção");
    assert!(selecao.is_selection_gathering());
    assert!(matches!(
        selecao.on_selection_complete(vec![p1]),
        CommandStep::NeedPoint
    ));
    assert!(matches!(
        selecao.on_selection_complete(vec![p2, p3]),
        CommandStep::NeedPoint
    ));
    let CommandStep::Dispatch(passo) = selecao.on_enter() else {
        panic!("Enter despacha a janela");
    };
    assert_eq!(passo, COMANDO_VARIAS);
    assert!(crate::comandos::despachar(&mut host, &passo));
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: armar 3 pilares")
    );
    confirmar(&mut host, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(pecas(&host).len(), 3);

    // Uma peça só: a janela de hoje, com o título dela.
    let mut solo = FakeHost::default();
    let q1 = criar(&mut solo, pilar("P1", 10.0));
    solo.set_selection(&[q1]).expect("seleção");
    assert!(crate::comandos::despachar(&mut solo, "TRS_ARMAR"));
    assert_eq!(
        solo.titulos.last().map(String::as_str),
        Some("TRSul: armar pilar P1")
    );
    solo.janela_aberta = None;

    // Enter sem nada selecionado.
    let mut vazio = FakeHost::default();
    let mut seleciona = SelecionarVarias {
        handles: BTreeSet::new(),
    };
    let _ = seleciona.on_enter();
    assert!(crate::comandos::despachar(&mut vazio, COMANDO_VARIAS));
    assert_eq!(
        vazio.erros.last().map(String::as_str),
        Some("TRS_ARMAR: nada selecionado")
    );

    // Pré-seleção sem peça de concreto: aviso e segue para o clique.
    let mut sem_peca = FakeHost::default();
    let linha = crate::teste_host::marcar(&mut sem_peca, "OUTRA");
    sem_peca.set_selection(&[linha]).expect("seleção");
    assert!(crate::comandos::despachar(&mut sem_peca, "TRS_ARMAR"));
    assert!(
        sem_peca
            .infos
            .iter()
            .any(|m| m.contains("a seleção não tem peça de concreto do TRSul; clique na peça"))
    );
    assert_eq!(
        sem_peca.titulos.last().map(String::as_str),
        Some(""),
        "o clique não tem janela"
    );

    // Pedidos internos e vencidos.
    let mut interno = FakeHost::default();
    assert!(crate::comandos::despachar(&mut interno, COMANDO_VARIAS));
    assert_eq!(
        interno.erros.last().map(String::as_str),
        Some("TRS_ARMAR_VARIAS é interno; use TRS_ARMAR")
    );
    assert!(crate::comandos::despachar(
        &mut interno,
        COMANDO_VARIAS_EXECUTAR
    ));
    assert_eq!(
        interno.erros.last().map(String::as_str),
        Some("TRS_ARMAR_VARIAS_EXECUTAR é interno; use TRS_ARMAR")
    );
    let velho = Instant::now()
        .checked_sub(Duration::from_secs(11))
        .expect("instante antigo");
    if let Ok(mut guarda) = SELECAO.lock() {
        *guarda = Some((velho, vec![p1]));
    }
    assert!(crate::comandos::despachar(&mut interno, COMANDO_VARIAS));
    assert_eq!(
        interno.erros.last().map(String::as_str),
        Some(crate::armar::TEXTO_VENCIDO)
    );
    if let Ok(mut guarda) = PEDIDO.lock() {
        *guarda = Some((
            velho,
            Pedido {
                tipo: TipoArmacao::Pilar,
                ids: vec!["P1".to_owned()],
                fora: Vec::new(),
                campos: Vec::new(),
            },
        ));
    }
    assert!(crate::comandos::despachar(
        &mut interno,
        COMANDO_VARIAS_EXECUTAR
    ));
    assert_eq!(
        interno.erros.last().map(String::as_str),
        Some(crate::armar::TEXTO_VENCIDO)
    );

    // Cancelar a janela não faz nada.
    let mut cancela = FakeHost::default();
    let c1 = criar(&mut cancela, pilar("P1", 10.0));
    let c2 = criar(&mut cancela, pilar("P2", 20.0));
    let antes = cancela.doc.entities().count();
    cancela.sequencia.clear();
    abrir_pela_selecao(&mut cancela, &[c1, c2]);
    let mut janela = cancela.janela_aberta.take().expect("janela");
    assert!(matches!(
        janela.on_dialog_response(DialogResponse::Cancelled),
        CommandStep::Cancel
    ));
    assert_eq!(cancela.doc.entities().count(), antes);
    assert!(linhas(&cancela).is_empty());
    assert_eq!(conta_seq(&cancela, "begin:"), 0);
}

// ---------------------------------------------------------------------------------------------------------------------
// V12: falhas da base: tudo ou nada, mensagens como em `gravar`, sujo só se mudou.
// ---------------------------------------------------------------------------------------------------------------------

/// V12: a base recusa apagar, recusa criar barras, ou o XRecord falha: nada muda no registro, nas linhas e no desenho
/// (ou só o que o undo traz de volta), com a mensagem de `gravar`, e `sujo` só se mudou.
#[test]
fn v12_falhas_da_base_tudo_ou_nada() {
    let _t = trava();
    // Recusa apagar (rearmar): nada muda e o desenho não fica sujo.
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    abrir_pela_selecao(&mut host, &[p1, p2]);
    confirmar(&mut host, &[]);
    limpar(&mut host);
    let xrecords_antes = host.xrecords.clone();
    host.recusa_remocao_a_partir_de = Some(0);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    confirmar(
        &mut host,
        &[("long_bitola", opcao(indice_da_bitola(Bitola::D16)))],
    );
    let erro = host.erros.last().cloned().unwrap_or_default();
    assert!(
        erro.starts_with("TRS_ARMAR: o desenho recusou apagar"),
        "{erro}"
    );
    assert_eq!(host.xrecords, xrecords_antes);
    assert!(!host.sujo, "nada saiu do desenho: não suja");
    assert_eq!(conta_seq(&host, "begin:TRSul: armar várias peças"), 1);
    assert_eq!(conta_seq(&host, "end"), 1);

    // Recusa criar barras: as criadas saem, nada é gravado, sujo porque algo saiu e entrou.
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    host.pedidas = 0;
    host.recusa_a_partir_de = Some(4);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    confirmar(&mut host, &[]);
    let erro = host.erros.last().cloned().unwrap_or_default();
    assert!(erro.contains("recusou"), "{erro}");
    assert_eq!(barras_no_desenho(&host), 0);
    assert!(registro(&host).conjuntos.is_empty());
    assert!(linhas(&host).is_empty());
    assert!(host.sujo);

    // XRecord que falha: o registro volta, as barras novas saem, e a dica de desfazer.
    for nome in [NOME_PECAS, conjunto_dwg::NOME_CONJUNTOS] {
        let mut host = FakeHost::default();
        let p1 = criar(&mut host, pilar("P1", 10.0));
        let p2 = criar(&mut host, pilar("P2", 20.0));
        abrir_pela_selecao(&mut host, &[p1, p2]);
        confirmar(&mut host, &[]);
        limpar(&mut host);
        let antes = host.xrecords.clone();
        host.falha_update = Some(nome.to_owned());
        abrir_pela_selecao(&mut host, &[p1, p2]);
        confirmar(&mut host, &[("long_n", txt("3"))]);
        let erro = host.erros.last().cloned().unwrap_or_default();
        assert!(
            erro.contains("falha simulada") && erro.ends_with(crate::malha::HINT_UNDO),
            "{nome}: {erro}"
        );
        assert_eq!(host.xrecords, antes, "{nome}");
        assert!(host.sujo, "{nome}: as barras antigas saíram");
        assert_eq!(
            host.sequencia.last().map(String::as_str),
            Some("end"),
            "{nome}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// V13: textos da janela.
// ---------------------------------------------------------------------------------------------------------------------

/// V13: 12 e 13 nomes, já armadas, ficam de fora, singular, e os padrões (a), (b) e (c).
#[test]
fn v13_textos_da_janela_e_padroes() {
    let _t = trava();
    // 12 nomes: todos; 13: doze e «e mais 1».
    let mut doze = FakeHost::default();
    let hs: Vec<Handle> = (0..12)
        .map(|i| {
            criar(
                &mut doze,
                pilar(&format!("P{}", i + 1), 10.0 * f64::from(i)),
            )
        })
        .collect();
    abrir_pela_selecao(&mut doze, &hs);
    assert_eq!(
        texto_da_janela_aberta(&mut doze),
        "Peças: P1, P2, P3, P4, P5, P6, P7, P8, P9, P10, P11, P12."
    );
    let mut treze = FakeHost::default();
    let hs: Vec<Handle> = (0..13)
        .map(|i| {
            criar(
                &mut treze,
                pilar(&format!("P{}", i + 1), 10.0 * f64::from(i)),
            )
        })
        .collect();
    abrir_pela_selecao(&mut treze, &hs);
    assert_eq!(
        texto_da_janela_aberta(&mut treze),
        "Peças: P1, P2, P3, P4, P5, P6, P7, P8, P9, P10, P11, P12 e mais 1."
    );
    assert_eq!(
        treze.titulos.last().map(String::as_str),
        Some("TRSul: armar 13 pilares")
    );

    // Singular: uma peça servível e uma de fora (a peça saiu do desenho depois de selecionada).
    let mut um = FakeHost::default();
    let p1 = criar(&mut um, pilar("P1", 10.0));
    let p9 = criar(&mut um, pilar("P9", 50.0));
    um.set_selection(&[p1, p9]).expect("seleção");
    um.doc.remove_entity(p9);
    assert!(crate::comandos::despachar(&mut um, "TRS_ARMAR"));
    assert_eq!(
        texto_da_janela_aberta(&mut um),
        "Peça: P1. Ficam de fora: P9."
    );
    assert_eq!(
        um.titulos.last().map(String::as_str),
        Some("TRSul: armar 1 pilar")
    );
    confirmar(&mut um, &[]);
    assert!(
        um.infos
            .iter()
            .any(|m| m.starts_with("TRS_ARMAR: 1 pilar armado: 3 conjunto(s), ")),
        "{:?}",
        um.infos
    );

    // Já armadas: a linha de quem já tem armação, e a contagem.
    let mut ja = FakeHost::default();
    let a1 = criar(&mut ja, pilar("P1", 10.0));
    let a2 = criar(&mut ja, pilar("P2", 20.0));
    armar_um(&mut ja, a1, &[]);
    limpar(&mut ja);
    abrir_pela_selecao(&mut ja, &[a1, a2]);
    assert_eq!(
        texto_da_janela_aberta(&mut ja),
        "Peças: P1, P2. 1 já tem armação, que será trocada: P1."
    );
    ja.janela_aberta = None;

    // Padrões: (a) a armada da seleção com maior `ultimo`; (b) a mais recente do desenho; (c) a tabela.
    let mut padroes = FakeHost::default();
    let u1 = criar(&mut padroes, pilar("P1", 10.0));
    let u2 = criar(&mut padroes, pilar("P2", 20.0));
    let u5 = criar(&mut padroes, pilar("P5", 50.0));
    let u6 = criar(&mut padroes, pilar("P6", 60.0));
    armar_um(&mut padroes, u1, &[("cobrimento", txt("4"))]);
    armar_um(&mut padroes, u2, &[("cobrimento", txt("5"))]);
    abrir_pela_selecao(&mut padroes, &[u1, u5]);
    let janela = padroes.janela_aberta.take().expect("janela");
    assert_eq!(
        mapa_da_janela(janela.as_ref(), &[]).get("cobrimento"),
        Some(&txt("4")),
        "(a) a armada da seleção"
    );
    padroes.janela_aberta = None;
    abrir_pela_selecao(&mut padroes, &[u5, u6]);
    let janela = padroes.janela_aberta.take().expect("janela");
    assert_eq!(
        mapa_da_janela(janela.as_ref(), &[]).get("cobrimento"),
        Some(&txt("5")),
        "(b) a mais recente do desenho"
    );
    let mut tabela = FakeHost::default();
    let t5 = criar(&mut tabela, pilar("P5", 50.0));
    let t6 = criar(&mut tabela, pilar("P6", 60.0));
    abrir_pela_selecao(&mut tabela, &[t5, t6]);
    let janela = tabela.janela_aberta.take().expect("janela");
    assert_eq!(
        mapa_da_janela(janela.as_ref(), &[]).get("cobrimento"),
        Some(&txt("3")),
        "(c) a tabela"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// V14: `atualizar_varias`.
// ---------------------------------------------------------------------------------------------------------------------

/// Peça de teste para o XRecord: id, origem BIM e faixa.
fn peca_de_linha(id: u32, origem: &str, primeiro: u32, ultimo: u32) -> armar_dwg::DadosPeca {
    armar_dwg::DadosPeca {
        id,
        origem: armar_dwg::OrigemPeca::Bim(origem.to_owned()),
        tipo: armar_dwg::TipoArmacao::Pilar,
        campos: vec![("cobrimento".to_owned(), CampoJanela::Texto("3".to_owned()))],
        primeiro,
        ultimo,
    }
}

/// Registro com `n` conjuntos de ids 1 a `n` (origens distintas).
fn registro_com(n: u32) -> RegistroConjuntos {
    let mut r = RegistroConjuntos::default();
    for i in 0..n {
        let novo = NovoConjunto {
            aco: aco_lista::Aco::CA50,
            bitola: aco_lista::Bitola::D10,
            uso: aco_lista::formato::UsoDobra::Barra,
            receita: aco_lista::formato::Receita::reta(100.0),
            origem_m: [f64::from(i) * 0.5, 0.0, 0.0],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: aco_lista::encosto::Distribuicao::unica(),
            cobrimento_cm: 0.0,
        };
        r.inserir(&aco_lista::ListaDeFerros::default(), novo)
            .expect("conjunto de teste");
    }
    r
}

/// V14: duas novas, uma com id de linha existente (a antiga sai); as ilegíveis e as que não são texto ficam como estavam.
#[test]
fn v14_atualizar_varias_troca_o_id_e_preserva_o_resto() {
    let _t = trava();
    let mut host = FakeHost::default();
    let reg = registro_com(6);
    let lixo = "A|9|X:lixo|pilar||1-2".to_owned();
    let cru = XRecordEntry::int16(71, 42);
    let antiga_p2 = peca_de_linha(2, "P2", 3, 4).para_linha().expect("linha");
    let p1 = peca_de_linha(1, "P1", 1, 2).para_linha().expect("linha");
    host.xrecords.insert(
        NOME_PECAS.to_owned(),
        vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, p1.clone()),
            XRecordEntry::string(1, antiga_p2),
            XRecordEntry::string(1, lixo.clone()),
            cru.clone(),
        ],
    );
    let nova_p2 = peca_de_linha(2, "P2", 5, 6);
    let nova_p5 = peca_de_linha(5, "P5", 5, 5);
    armar_dwg::atualizar_varias(&mut host, &reg, vec![nova_p2.clone(), nova_p5.clone()])
        .expect("grava");
    let gravadas = host
        .read_xrecord(crate::projeto_dwg::DICIONARIO, NOME_PECAS)
        .expect("lê");
    let textos: Vec<String> = gravadas
        .iter()
        .filter_map(|e| match &e.value {
            ocs_plugin_api::host::XRecordValue::String(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        textos,
        vec![
            p1,
            nova_p2.para_linha().expect("linha"),
            nova_p5.para_linha().expect("linha"),
            lixo,
        ]
    );
    assert_eq!(gravadas.last(), Some(&cru));
    assert_eq!(gravadas.first().map(|e| e.code), Some(70));
}

// ---------------------------------------------------------------------------------------------------------------------
// Ramos novos sem teste de briefing: a seleção do Enter guarda o pedido, a janela das sapatas e a não cabe na lista.
// ---------------------------------------------------------------------------------------------------------------------

/// Barras de duas armações da mesma peça (P1, conjuntos 1 e 2) são uma peça só: a janela de uma peça, pelo caminho de hoje.
#[test]
fn barras_da_mesma_peca_contam_uma_vez() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    armar_um(&mut host, p1, &[]);
    armar_um(&mut host, p2, &[]);
    limpar(&mut host);
    let barras_p1: Vec<Handle> = [1u32, 2]
        .iter()
        .flat_map(|id| conjunto_dwg::handles_dos_conjuntos(&host, &[*id]))
        .collect();
    assert!(barras_p1.len() >= 2, "P1 tem barras em mais de um conjunto");
    abrir_pela_selecao(&mut host, &barras_p1);
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: rearmar pilar P1"),
        "uma peça só: a janela de hoje, de rearmar"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Rodada 2 (revisão Opus): casos que os testes V1 a V15 não prendiam. Colar no fim de `armar_varias_testes.rs`.
// ---------------------------------------------------------------------------------------------------------------------

/// Troca um trecho da linha da peça `id` no XRecord das armações.
fn muda_linha(host: &mut FakeHost, id: &str, de: &str, para: &str) {
    let marca = format!("|B:{id}|");
    for e in host.xrecords.get_mut(NOME_PECAS).expect("armações") {
        match &mut e.value {
            ocs_plugin_api::host::XRecordValue::String(t) if t.contains(&marca) => {
                *t = t.replacen(de, para, 1);
            }
            _ => {}
        }
    }
}

/// Barras do desenho do conjunto `id`.
fn barras_de(host: &FakeHost, id: u32) -> Vec<Handle> {
    conjunto_dwg::handles_dos_conjuntos(host, &[id])
}

/// Valor de um campo na janela aberta (a janela continua aberta).
fn padrao_da_janela(host: &FakeHost, campo: &str) -> DialogValue {
    let janela = host.janela_aberta.as_ref().expect("janela");
    mapa_da_janela(janela.as_ref(), &[])[campo].clone()
}

/// Índice de um Choice da janela aberta.
fn indice_da_janela(host: &FakeHost, campo: &str) -> usize {
    match padrao_da_janela(host, campo) {
        DialogValue::Choice { index, .. } => index,
        outro => panic!("{campo}: {outro:?}"),
    }
}

/// Sapata de topo retangular `tx × ty`.
fn sapata_ret(id: &str, x: f64, tx: f64, ty: f64) -> ElementoBim {
    let mut s = sapata_em(id, x);
    if let ElementoBim::SapataIsolada { topo_x, topo_y, .. } = &mut s {
        *topo_x = tx;
        *topo_y = ty;
    }
    s
}

/// Pilar circular (tipo sem armação padrão).
fn circular(id: &str, x: f64) -> ElementoBim {
    ElementoBim::PilarCircular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        base: [x, 20.0, 100.0],
        diametro: 0.40,
        altura: 3.0,
        material: MaterialConcreto::padrao(),
    }
}

/// R1: barras de peça do IFC: sozinhas dão o erro do IFC; junto da barra de uma peça BIM, a peça abre na janela de
/// várias e a do IFC fica de fora, uma vez só, com o motivo. O mesmo sólido duas vezes conta uma.
#[test]
fn r1_pecas_do_ifc_na_selecao() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let px = criar(&mut host, pilar("PX", 20.0));
    armar_um(&mut host, p1, &[]);
    armar_um(&mut host, px, &[]);
    muda_linha(&mut host, "PX", "|B:PX|", "|I:Rev:1|");
    let do_ifc: Vec<Handle> = [barras_de(&host, 4), barras_de(&host, 5)].concat();
    limpar(&mut host);
    host.janela_aberta = None;
    abrir_pela_selecao(&mut host, &do_ifc);
    // Só barras de um sólido do Revit (sem o concreto no desenho): erro (d), com o prefixo do comando.
    assert_eq!(
        host.erros,
        vec!["TRS_ARMAR: a peça desta armação não está no concreto do desenho (IFC reimportado?); apague a armação com TRS_ARMARAPAGAR e arme a peça de novo".to_owned()]
    );
    assert!(host.janela_aberta.is_none());

    limpar(&mut host);
    let mut mais_p1 = do_ifc;
    mais_p1.extend(barras_de(&host, 1));
    abrir_pela_selecao(&mut host, &mais_p1);
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: armar 1 pilar")
    );
    assert_eq!(
        texto_da_janela_aberta(&mut host),
        "Peça: P1. 1 já tem armação, que será trocada: P1. Ficam de fora: Rev:1."
    );
    confirmar(&mut host, &[]);
    assert_eq!(
        host.infos.get(1).map(String::as_str),
        Some(
            "TRS_ARMAR: 1 não armada (Rev:1): é peça do Revit; arme uma por vez (Rev:1 continua com a armação anterior)"
        ),
        "{:?}",
        host.infos
    );
    assert_eq!(
        host.infos.len(),
        2,
        "sem sólido para selecionar: sem a frase"
    );

    host.selecao = vec![p1, p1];
    assert!(crate::comandos::despachar(&mut host, "TRS_ARMAR"));
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: rearmar pilar P1")
    );
}

/// R2: barra cujo conjunto não está mais no registro não vale como peça; pelo Enter, seleção sem peça é erro, sem janela;
/// os passos internos valem sem distinguir maiúsculas, e a seleção aceita o arraste.
#[test]
fn r2_selecao_sem_peca() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    armar_um(&mut host, p1, &[]);
    let orfa = barras_de(&host, 2);
    let mut reg = registro(&host);
    assert!(reg.remover(2));
    conjunto_dwg::gravar_registro(&mut host, &reg).expect("registro");
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &orfa);
    assert!(tem_info(&host, "clique na peça"), "{:?}", host.infos);

    limpar(&mut host);
    host.janela_aberta = None;
    let mut selecao = SelecionarVarias {
        handles: BTreeSet::new(),
    };
    assert!(selecao.accepts_drag_selection());
    let _ = selecao.on_selection_complete(orfa);
    let _ = selecao.on_enter();
    assert!(crate::comandos::despachar(&mut host, "trs_armar_varias"));
    assert_eq!(host.erros, vec![TEXTO_SEM_PECA_BIM.to_owned()]);
    assert!(host.janela_aberta.is_none() && host.infos.is_empty());
    assert!(crate::comandos::despachar(
        &mut host,
        "trs_armar_varias_executar"
    ));
    assert!(crate::comandos::despachar(
        &mut host,
        "trs_armar_selecionar"
    ));
}

/// R3: a ordem é a do projeto, não a da seleção; no fim, com todas armadas, a seleção fica vazia; armação nova não
/// repete o id de linha das que já existem.
#[test]
fn r3_ordem_do_projeto_selecao_e_ids_de_linha() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p9 = criar(&mut host, pilar("P9", 90.0));
    let v: Vec<Handle> = ["P1", "P2", "P3"]
        .iter()
        .zip([10.0, 20.0, 30.0])
        .map(|(id, x)| criar(&mut host, pilar(id, x)))
        .collect();
    armar_um(&mut host, p9, &[]);
    abrir_pela_selecao(&mut host, &[v[2], v[0], v[1]]);
    assert_eq!(texto_da_janela_aberta(&mut host), "Peças: P1, P2, P3.");
    confirmar(&mut host, &[]);
    assert!(host.selection().is_empty(), "todas armadas: seleção vazia");
    let ids: Vec<(u32, String)> = pecas(&host)
        .iter()
        .map(|p| (p.id, p.origem.texto().to_owned()))
        .collect();
    let esperado = [(1, "P9"), (2, "P1"), (3, "P2"), (4, "P3")];
    assert_eq!(ids, esperado.map(|(i, t)| (i, t.to_owned())));
}

/// R4: nenhuma serve (circulares e id inválido): um erro com os motivos sem o prefixo repetido e «; nada mudou» no fim,
/// sem janela. Tipos misturados: conta todos, na ordem fixa.
#[test]
fn r4_nenhuma_serve_e_mistura_de_todos_os_tipos() {
    let _t = trava();
    let mut host = FakeHost::default();
    let c1 = criar(&mut host, circular("C1", 10.0));
    let c2 = criar(&mut host, circular("C2", 20.0));
    let longo = "Q".repeat(61);
    let q = criar(&mut host, pilar(&longo, 30.0));
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[c1, c2, q]);
    assert!(host.janela_aberta.is_none());
    let erro = host.erros.first().cloned().unwrap_or_default();
    let linhas: Vec<&str> = erro.lines().collect();
    assert_eq!(linhas.len(), 2, "{erro}");
    assert_eq!(
        linhas[0],
        "TRS_ARMAR: 2 não armadas (C1, C2): Pilar Circular ainda não tem armação padrão"
    );
    assert!(linhas[1].contains("não pode ter |, ; ou ="), "{erro}");
    assert!(linhas[1].ends_with("; nada mudou"), "{erro}");
    assert_eq!(erro.matches("TRS_ARMAR: ").count(), 2, "{erro}");

    limpar(&mut host);
    let v = [
        criar(&mut host, muro("M1", [0.0, 30.0, 0.0], [5.0, 30.0, 0.0])),
        criar(&mut host, pilar("P1", 40.0)),
        criar(&mut host, pilar("P2", 50.0)),
        criar(&mut host, sapata_em("S1", 0.0)),
        criar(&mut host, laje_em("L1", 0.0)),
        criar(&mut host, viga("V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0])),
    ];
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &v);
    assert_eq!(
        host.erros,
        vec!["TRS_ARMAR: a seleção mistura tipos (2 pilares, 1 viga, 1 laje, 1 sapata, 1 muro); selecione peças de um tipo só".to_owned()]
    );
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[v[1], v[2], v[5]]);
    assert_eq!(host.erros.len(), 1, "a 3ª peça é de outro tipo");
    assert!(host.janela_aberta.is_none());
}

/// R5: armação guardada de outro tipo sai no rearme (conjuntos e barras), conta como «já tem armação» na janela e na
/// mensagem, e não serve de padrão; entre as do tipo, vale a de maior `ultimo`.
#[test]
fn r5_armacao_de_outro_tipo_sai_e_nao_e_padrao() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v: Vec<Handle> = ["P1", "P2", "P3"]
        .iter()
        .zip([10.0, 20.0, 30.0])
        .map(|(id, x)| criar(&mut host, pilar(id, x)))
        .collect();
    armar_um(&mut host, v[0], &[("cobrimento", txt("4"))]);
    armar_um(&mut host, v[1], &[("cobrimento", txt("4,5"))]);
    armar_um(&mut host, v[2], &[("cobrimento", txt("5"))]);
    muda_linha(&mut host, "P3", "|pilar|", "|viga|");
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &v);
    assert_eq!(
        texto_da_janela_aberta(&mut host),
        "Peças: P1, P2, P3. 3 já têm armação, que será trocada: P1, P2, P3."
    );
    assert_eq!(padrao_da_janela(&host, "cobrimento"), txt("4,5"));
    confirmar(&mut host, &[]);
    assert!(
        host.infos[0].starts_with(
            "TRS_ARMAR: 3 pilares armados (3 já tinham armação, que foi trocada): 9 conjunto(s), "
        ),
        "{:?}",
        host.infos
    );
    assert_eq!(host.infos.len(), 1, "sem aviso de cópias: {:?}", host.infos);
    assert_eq!(registro(&host).conjuntos.len(), 9);
    assert_eq!(barras_no_desenho(&host) as u32, barras_do_registro(&host));
}

/// R6: padrões da janela de sapatas: o menor topo de cada lado, a nota no fim; vários pilares ou nenhum = arranque «Não»,
/// mesmo com a última armação do desenho em «Sim»; arranque «Não» grava os campos como digitados, sem aviso; a
/// profundidade do arranque é a do pilar.
#[test]
fn r6_sapatas_topos_diferentes_e_arranque() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_ret("S1", 0.0, 0.6, 0.9));
    let s2 = criar(&mut host, sapata_ret("S2", 10.0, 0.8, 0.7));
    criar(&mut host, pilar_em("PA", [0.0, 0.0, 0.8], 0.30, 0.50));
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s1, s2]);
    assert_eq!(indice_da_janela(&host, "arranque"), 1);
    assert_eq!(padrao_da_janela(&host, "p_largura"), txt("60"));
    assert_eq!(padrao_da_janela(&host, "p_profundidade"), txt("70"));
    let def = host
        .janela_aberta
        .as_ref()
        .and_then(|j| j.modal_dialog())
        .expect("janela");
    assert!(def.rows.last().is_some_and(|l| {
        l.controls
            .iter()
            .any(|c| matches!(c, DialogControl::InfoText { text, .. } if text == TEXTO_SAPATAS))
    }));
    confirmar(&mut host, &[]);
    let campo = |host: &FakeHost, id: &str, chave: &str| {
        pecas(host)
            .iter()
            .find(|p| p.origem.texto() == id)
            .and_then(|p| {
                p.campos
                    .iter()
                    .find(|(k, _)| k == chave)
                    .map(|(_, v)| v.clone())
            })
    };
    let texto_c = |t: &str| Some(CampoJanela::Texto(t.to_owned()));
    assert_eq!(campo(&host, "S1", "p_largura"), texto_c("30"));
    assert_eq!(campo(&host, "S1", "p_profundidade"), texto_c("50"));
    assert_eq!(campo(&host, "S2", "p_profundidade"), texto_c("70"));

    // Arranque «Não»: nada é trocado; só o aviso C (a S1 já estava armada e tem o PA em cima; a S2 não tem pilar).
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s1, s2]);
    confirmar(
        &mut host,
        &[("arranque", opcao(0)), ("p_largura", txt("55"))],
    );
    assert_eq!(campo(&host, "S1", "p_largura"), texto_c("55"));
    let avisos: Vec<&String> = host
        .infos
        .iter()
        .filter(|m| m.contains("arranque"))
        .collect();
    assert_eq!(
        avisos,
        ["TRS_ARMAR: há pilar em cima e a sapata está sem arranque: S1"]
    );

    // Última armada com arranque «Sim»; as novas: uma com dois pilares, outra sem nenhum.
    abrir_pela_selecao(&mut host, &[s1, s2]);
    confirmar(&mut host, &[("arranque", opcao(1))]);
    let s3 = criar(&mut host, sapata_ret("S3", 20.0, 0.9, 0.9));
    let s4 = criar(&mut host, sapata_ret("S4", 30.0, 0.9, 0.9));
    criar(&mut host, pilar_em("PB", [19.8, 0.0, 0.8], 0.2, 0.2));
    criar(&mut host, pilar_em("PC", [20.2, 0.0, 0.8], 0.2, 0.2));
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s3, s4]);
    assert_eq!(indice_da_janela(&host, "arranque"), 0);
}

/// R7: entre a janela e a gravação uma peça some, uma muda de tipo e uma linha fica ilegível: as três ficam de fora com o
/// motivo, depois das que a janela já tinha deixado; as que existem no desenho ficam selecionadas.
#[test]
fn r7_mudancas_entre_a_janela_e_a_gravacao() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v: Vec<Handle> = ["P1", "P2", "P3", "P4"]
        .iter()
        .zip([10.0, 20.0, 30.0, 40.0])
        .map(|(id, x)| criar(&mut host, pilar(id, x)))
        .collect();
    let c = criar(&mut host, circular("PC", 50.0));
    armar_um(&mut host, v[2], &[]);
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[v[0], v[1], v[2], v[3], c]);
    host.doc.remove_entity(v[1]);
    muda_linha(&mut host, "P3", "|pilar|", "|prisma|");
    host.doc.remove_entity(v[3]);
    let viga4 = criar(&mut host, viga("P4", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]));
    limpar(&mut host);
    confirmar(&mut host, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let inicio = [
        "TRS_ARMAR: 1 pilar armado: 3 conjunto(s), ",
        "TRS_ARMAR: 1 não armada (PC): Pilar Circular",
        "TRS_ARMAR: 1 não armada (P2): não está no projeto BIM",
        "TRS_ARMAR: 1 não armada (P3): a armação guardada não se lê; apague as barras com TRS_CONJUNTOAPAGAR",
        "TRS_ARMAR: 1 não armada (P4): mudou de tipo desde a janela",
        "TRS_ARMAR: as não armadas ficaram selecionadas",
    ];
    assert_eq!(host.infos.len(), inicio.len(), "{:?}", host.infos);
    for (m, i) in host.infos.iter().zip(inicio) {
        assert!(m.starts_with(i), "{m} x {i}");
    }
    // Só motivos fixos: a frase curta, sem mandar rodar de novo «com outros valores».
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some(FRASE_SELECAO_SO)
    );
    let escolhidas: BTreeSet<Handle> = host.selection().into_iter().collect();
    assert_eq!(escolhidas, BTreeSet::from([v[2], c, viga4]));
}

/// R8: 13 já armadas e nenhuma cabe: a linha de fora tem os 13 nomes (sem «e mais»), o motivo sem prefixo, «continuam» e
/// «; nada mudou».
#[test]
fn r8_treze_de_fora_com_todos_os_nomes() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v: Vec<Handle> = (1..=13)
        .map(|i| criar(&mut host, pilar(&format!("P{i}"), 10.0 * f64::from(i))))
        .collect();
    abrir_pela_selecao(&mut host, &v);
    confirmar(&mut host, &[]);
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &v);
    confirmar(&mut host, &[("cobrimento", txt("abc"))]);
    let nomes: Vec<String> = (1..=13).map(|i| format!("P{i}")).collect();
    let nomes = nomes.join(", ");
    assert_eq!(
        host.erros,
        vec![format!(
            "TRS_ARMAR: 13 não armadas ({nomes}): Cobrimento (cm): número inválido ({nomes} continuam com a armação anterior); nada mudou"
        )]
    );
    assert_eq!(host.selection(), v, "nada mudou: nem a seleção");
}

/// R9: barras copiadas de uma das peças saem no rearme, com o aviso da quantidade a mais.
#[test]
fn r9_barras_de_copia_saem_com_aviso() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    abrir_pela_selecao(&mut host, &[p1, p2]);
    confirmar(&mut host, &[]);
    let copias: Vec<_> = host
        .doc
        .entities()
        .filter(|e| conjunto_dwg::id_do_carimbo(e) == Some(5))
        .cloned()
        .collect();
    for mut e in copias.clone() {
        e.common_mut().handle = Handle::NULL;
        host.add_entity(e);
    }
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    confirmar(&mut host, &[]);
    assert_eq!(
        host.infos.get(1),
        Some(&armar::aviso_de_copias(
            u32::try_from(copias.len()).expect("poucas")
        ))
    );
    assert_eq!(barras_no_desenho(&host) as u32, barras_do_registro(&host));
}

/// R10: linha comprida demais é recusada antes do grupo de desfazer; registro que fica ilegível depois da janela diz
/// «nada mudou».
#[test]
fn r10_recusas_antes_de_gravar() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    let entidades = host.doc.entities().count();
    confirmar(&mut host, &[("extra", txt(&"9".repeat(60_001)))]);
    assert_eq!(host.erros.len(), 1);
    assert!(
        host.erros[0].contains("longos demais") && host.erros[0].ends_with("; nada mudou"),
        "{:?}",
        host.erros
    );
    assert_eq!(conta_seq(&host, "begin:"), 0);
    assert_eq!(host.doc.entities().count(), entidades);
    assert!(!host.sujo);

    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    host.xrecords
        .insert(conjunto_dwg::NOME_CONJUNTOS.to_owned(), Vec::new());
    confirmar(&mut host, &[]);
    assert!(
        host.erros[0].starts_with("TRS_ARMAR: registro de conjuntos ilegível")
            && host.erros[0].ends_with("; nada mudou"),
        "{:?}",
        host.erros
    );
}

/// R11: `atualizar_varias` tira a linha antiga de TODA nova, e não só da primeira, com os conjuntos antigos ainda no registro.
#[test]
fn r11_atualizar_varias_troca_todas_as_linhas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let reg = registro_com(6);
    armar_dwg::atualizar_varias(
        &mut host,
        &reg,
        vec![peca_de_linha(1, "P1", 1, 1), peca_de_linha(2, "P2", 2, 2)],
    )
    .expect("grava");
    let novas = vec![peca_de_linha(2, "P2", 3, 3), peca_de_linha(1, "P1", 4, 4)];
    armar_dwg::atualizar_varias(&mut host, &reg, novas.clone()).expect("grava");
    assert_eq!(pecas(&host), novas);
}

// ---------------------------------------------------------------------------------------------------------------------
// Achados da 1ª revisão da Parte 6C3 (I1, m1, m2, m3).
// ---------------------------------------------------------------------------------------------------------------------

/// Achado I1: sapatas todas já armadas reabrem com o arranque e a seção guardados, nos dois sentidos, como no clique.
#[test]
fn i1_sapatas_armadas_reabrem_com_o_arranque_guardado() {
    let _t = trava();
    // «Sim» guardado, sem pilar em cima: hoje abre «Não» com a seção do topo, e confirmar tira os arranques.
    let mut host = FakeHost::default();
    let v = [
        criar(&mut host, sapata_em("S1", 0.0)),
        criar(&mut host, sapata_em("S2", 10.0)),
    ];
    abrir_pela_selecao(&mut host, &v);
    confirmar(
        &mut host,
        &[("arranque", opcao(1)), ("p_largura", txt("30"))],
    );
    let antes = registro(&host).conjuntos.len();
    abrir_pela_selecao(&mut host, &v);
    assert_eq!(indice_da_janela(&host, "arranque"), 1);
    assert_eq!(padrao_da_janela(&host, "p_largura"), txt("30"));
    confirmar(&mut host, &[]);
    assert_eq!(
        registro(&host).conjuntos.len(),
        antes,
        "os arranques continuam"
    );
    // «Não» guardado, com pilar em cima: hoje abre «Sim».
    let mut host = FakeHost::default();
    let v = [
        criar(&mut host, sapata_em("S1", 0.0)),
        criar(&mut host, sapata_em("S2", 10.0)),
    ];
    criar(&mut host, pilar_sobre("PA", 0.0));
    abrir_pela_selecao(&mut host, &v);
    confirmar(&mut host, &[("arranque", opcao(0))]);
    abrir_pela_selecao(&mut host, &v);
    assert_eq!(indice_da_janela(&host, "arranque"), 0);
}

/// Achado m1: armação do IFC com o mesmo texto do id de uma peça BIM não faz a peça BIM «já armada».
#[test]
fn m1_armacao_do_ifc_com_o_mesmo_nome_nao_conta() {
    let _t = trava();
    let mut host = FakeHost::default();
    let px = criar(&mut host, pilar("PX", 0.0));
    let v = [
        criar(&mut host, pilar("P1", 10.0)),
        criar(&mut host, pilar("P2", 20.0)),
    ];
    armar_um(&mut host, px, &[]);
    muda_linha(&mut host, "PX", "|B:PX|", "|I:P1|");
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &v);
    assert_eq!(texto_da_janela_aberta(&mut host), "Peças: P1, P2.");
    confirmar(&mut host, &[("cobrimento", txt("abc"))]);
    assert!(!host.erros[0].contains("continua"), "{:?}", host.erros);
}

/// Achado m2: sapatas com mais de um pilar em cima avisam ao abrir, como no clique.
#[test]
fn m2_mais_de_um_pilar_avisa_ao_abrir() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v = [
        criar(&mut host, sapata_com_topo("S1", 0.0, 1.0)),
        criar(&mut host, sapata_com_topo("S2", 10.0, 1.0)),
    ];
    for (id, x) in [("PA", -0.2), ("PB", 0.2)] {
        criar(&mut host, pilar_em(id, [x, 0.0, 0.8], 0.2, 0.2));
    }
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &v);
    assert!(
        tem_info(&host, "mais de um pilar") && tem_info(&host, ": S1"),
        "{:?}",
        host.infos
    );
}

/// Achado m3: se só ficou de fora quem não tem armação padrão, a mensagem não manda rodar de novo «com outros valores».
#[test]
fn m3_so_circulares_de_fora_nao_manda_rodar_de_novo() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v = [
        criar(&mut host, pilar("P1", 10.0)),
        criar(&mut host, circular("C1", 20.0)),
    ];
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &v);
    confirmar(&mut host, &[]);
    assert!(tem_info(&host, "as não armadas ficaram selecionadas"));
    assert!(!tem_info(&host, "outros valores"), "{:?}", host.infos);
}

// ---------------------------------------------------------------------------------------------------------------------
// Rodada 2 (rodada do diretor, itens 2 e 3): m5 (ilegíveis numa linha só), limpeza da pré-seleção, falha da seleção.
// ---------------------------------------------------------------------------------------------------------------------

/// m5: peças com a linha ilegível juntam-se numa linha só, sem o id no motivo.
#[test]
fn m5_ilegiveis_numa_linha_so() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v: Vec<Handle> = ["P1", "P2", "P3"]
        .iter()
        .zip([10.0, 20.0, 30.0])
        .map(|(id, x)| criar(&mut host, pilar(id, x)))
        .collect();
    abrir_pela_selecao(&mut host, &v);
    confirmar(&mut host, &[]);
    for id in ["P1", "P2", "P3"] {
        muda_linha(&mut host, id, "|pilar|", "|circular|");
    }
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &v);
    assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
    let erro = host.erros[0].clone();
    assert_eq!(erro.lines().count(), 1, "{erro}");
    assert!(
        erro.starts_with(
            "TRS_ARMAR: 3 não armadas (P1, P2, P3): a armação guardada não se lê; apague as barras com TRS_CONJUNTOAPAGAR e arme de novo"
        ),
        "{erro}"
    );
    assert!(erro.ends_with("; nada mudou"), "{erro}");
}

/// Item 3: uma peça pré-selecionada e armada sai da seleção. O `TRS_ARMAR` seguinte pede o clique (não reabre a mesma).
#[test]
fn r12_pre_selecao_de_uma_peca_sai_da_selecao() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    abrir_pela_selecao(&mut host, &[p1]);
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: armar pilar P1")
    );
    confirmar(&mut host, &[]);
    assert!(host.selection().is_empty(), "a pré-seleção sai");

    limpar(&mut host);
    assert!(crate::comandos::despachar(&mut host, "TRS_ARMAR"));
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let mut clique = host.janela_aberta.take().expect("pede o clique");
    let CommandStep::Dispatch(passo) = clique.on_object_pick(p1, [0.0; 3]) else {
        panic!("o clique despacha a janela");
    };
    assert!(crate::comandos::despachar(&mut host, &passo));
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: rearmar pilar P1")
    );
    let _ = p2;
}

/// Item 3, pela Vinda::Selecionar (o Enter): a seleção não é tocada.
#[test]
fn r13_enter_com_uma_peca_nao_toca_a_selecao() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    host.set_selection(&[p1, p2]).expect("seleção");
    let mut selecao = SelecionarVarias {
        handles: BTreeSet::new(),
    };
    let _ = selecao.on_selection_complete(vec![p1]);
    let _ = selecao.on_enter();
    assert!(crate::comandos::despachar(&mut host, "trs_armar_varias"));
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: armar pilar P1")
    );
    confirmar(&mut host, &[]);
    assert_eq!(
        host.selection(),
        vec![p1, p2],
        "o Enter não mexe na seleção"
    );
}

/// w36: se a base recusa a seleção, a armação fica gravada e a frase «ficaram selecionadas» não sai.
#[test]
fn r15_selecao_recusada_nao_diz_que_ficaram_selecionadas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let c1 = criar(&mut host, circular("C1", 20.0));
    abrir_pela_selecao(&mut host, &[p1, c1]);
    limpar(&mut host);
    host.falha_selecao = true;
    confirmar(&mut host, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        host.infos
            .iter()
            .any(|m| m.starts_with("TRS_ARMAR: 1 pilar armado")),
        "{:?}",
        host.infos
    );
    assert!(!tem_info(&host, "ficaram selecionadas"), "{:?}", host.infos);
    assert_eq!(
        registro(&host).conjuntos.len(),
        3,
        "a armação ficou gravada"
    );
}

/// Mutante M4 (todas já armadas com `any`): uma sapata armada e uma nova, com pilar em cima da nova. A janela recalcula
/// (arranque «Sim» pelo pilar, seção do menor topo) e não traz os campos guardados da armada.
#[test]
fn r16_uma_armada_e_uma_nova_recalculam_a_janela() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    criar(&mut host, pilar_sobre("PB", 10.0));
    armar_um(
        &mut host,
        s1,
        &[("arranque", opcao(0)), ("p_largura", txt("55"))],
    );
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s1, s2]);
    assert_eq!(indice_da_janela(&host, "arranque"), 1);
    assert_eq!(padrao_da_janela(&host, "p_largura"), txt("60"));
}

/// Mutante M5 (todas já armadas sem o filtro de tipo): uma sapata cuja armação guardada é de outro tipo não conta como
/// sapata armada, e a janela recalcula pelo pilar em cima da nova.
#[test]
fn r17_armacao_de_outro_tipo_nao_faz_todas_armadas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    criar(&mut host, pilar_sobre("PB", 10.0));
    armar_um(&mut host, s1, &[("arranque", opcao(0))]);
    armar_um(&mut host, s2, &[("arranque", opcao(0))]);
    muda_linha(&mut host, "S2", "|sapata|", "|viga|");
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s1, s2]);
    assert_eq!(indice_da_janela(&host, "arranque"), 1);
}

/// Aviso C (6E, Parte 6C3 r3): sapata já armada como sapata, com arranque «Não» e um pilar em cima, sai depois do B,
/// só para ela (S1). S3, armada sem pilar em cima, e S2, nova, não entram.
#[test]
fn c1_sapata_armada_sem_arranque_com_pilar_avisa() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    let s3 = criar(&mut host, sapata_em("S3", 20.0));
    criar(&mut host, pilar_sobre("PA", 0.0));
    abrir_pela_selecao(&mut host, &[s1, s3]);
    confirmar(&mut host, &[("arranque", opcao(0))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        !host.infos.iter().any(|m| m.contains("sem arranque")),
        "primeira armação: nenhuma sapata estava armada: {:?}",
        host.infos
    );
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s1, s2, s3]);
    confirmar(&mut host, &[("arranque", opcao(0))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        tem_info(
            &host,
            "TRS_ARMAR: há pilar em cima e a sapata está sem arranque: S1"
        ),
        "{:?}",
        host.infos
    );
    assert!(!tem_info(&host, "sem arranque: S1, "), "{:?}", host.infos);
    assert!(!tem_info(&host, "sem arranque: S3"), "{:?}", host.infos);
    assert!(!tem_info(&host, "sem arranque: S2"), "{:?}", host.infos);
}

/// Aviso C: sem pilar em cima, a sapata armada com arranque «Não» não ganha o aviso.
#[test]
fn c2_sapata_armada_sem_pilar_em_cima_nao_avisa() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    abrir_pela_selecao(&mut host, &[s1, s2]);
    confirmar(&mut host, &[("arranque", opcao(0))]);
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s1, s2]);
    confirmar(&mut host, &[("arranque", opcao(0))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        !host.infos.iter().any(|m| m.contains("sem arranque")),
        "{:?}",
        host.infos
    );
}

/// Aviso C: sapata cuja armação guardada é de outro tipo não conta como sapata armada, e o aviso não sai para ela.
#[test]
fn c3_armacao_de_outro_tipo_nao_avisa_sem_arranque() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    criar(&mut host, pilar_sobre("PA", 0.0));
    abrir_pela_selecao(&mut host, &[s1, s2]);
    confirmar(&mut host, &[("arranque", opcao(1))]);
    muda_linha(&mut host, "S1", "|sapata|", "|viga|");
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s1, s2]);
    confirmar(&mut host, &[("arranque", opcao(0))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        !host.infos.iter().any(|m| m.contains("sem arranque")),
        "{:?}",
        host.infos
    );
}

/// Aviso C: sapatas já armadas com arranque «Sim» (uma com pilar em cima), rearmadas também com «Sim», não ganham o aviso.
#[test]
fn c4_arranque_sim_com_pilar_nao_avisa_sem_arranque() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    let pa = criar(&mut host, pilar_sobre("PA", 0.0));
    armar_um(&mut host, pa, &[]);
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s1, s2]);
    confirmar(&mut host, &[("arranque", opcao(1))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s1, s2]);
    confirmar(&mut host, &[("arranque", opcao(1))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        !host.infos.iter().any(|m| m.contains("sem arranque")),
        "{:?}",
        host.infos
    );
}

/// Aviso C com duas sapatas: os dois nomes na mesma linha, na ordem do projeto.
#[test]
fn c5_aviso_sem_arranque_junta_as_sapatas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    criar(&mut host, pilar_sobre("PA", 0.0));
    criar(&mut host, pilar_sobre("PB", 10.0));
    for _ in 0..2 {
        limpar(&mut host);
        abrir_pela_selecao(&mut host, &[s2, s1]);
        confirmar(&mut host, &[("arranque", opcao(0))]);
    }
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some("TRS_ARMAR: há pilar em cima e a sapata está sem arranque: S1, S2")
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Parte 1B: avisos do lote, cobrimento sugerido e a dica da sapata (casos pelo caminho da seleção).
// ---------------------------------------------------------------------------------------------------------------------

/// Texto que a janela do lote mostra quando há pilar novo sobre sapata.
const SOLO_NO_LOTE: &str =
    "Há pilar novo sobre sapata: o cobrimento sugerido é o de junto da fundação e vale para todos.";

/// Textos de todas as linhas de informação da janela aberta.
fn textos_de_info(host: &FakeHost) -> Vec<String> {
    let janela = host.janela_aberta.as_ref().expect("janela aberta");
    let def = janela.modal_dialog().expect("janela de diálogo");
    def.rows
        .iter()
        .flat_map(|linha| linha.controls.iter())
        .filter_map(|controle| match controle {
            DialogControl::InfoText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// Texto de um campo `Text` da janela aberta.
fn texto_da_janela(host: &FakeHost, campo: &str) -> String {
    match padrao_da_janela(host, campo) {
        DialogValue::Text(t) => t,
        outro => panic!("{campo}: {outro:?}"),
    }
}

/// Linhas `TRS_ARMAR` da última gravação.
fn saida_de_armar(host: &FakeHost) -> Vec<String> {
    host.infos
        .iter()
        .filter(|m| m.starts_with("TRS_ARMAR"))
        .cloned()
        .collect()
}

#[test]
fn n01_catorze_pilares_com_avisos_de_lote_na_ordem() {
    let _t = trava();
    let mut host = FakeHost::default();
    let mut handles = Vec::new();
    for i in 0..14_u32 {
        let largura = if i == 1 { 0.12 } else { 0.30 };
        let profundidade = 0.40 + 0.1 * f64::from(i % 3);
        let base = [10.0 * f64::from(i + 1), 20.0, 100.0];
        handles.push(criar(
            &mut host,
            pilar_em(&format!("P{}", i + 1), base, largura, profundidade),
        ));
    }
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &handles);
    confirmar(
        &mut host,
        &[("long_bitola", opcao(indice_da_bitola(Bitola::D10)))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let saida = saida_de_armar(&host);
    let ache = |trecho: &str| {
        saida
            .iter()
            .position(|m| m.contains(trecho))
            .unwrap_or_else(|| panic!("falta «{trecho}» em {saida:?}"))
    };
    let a = ache("TRS_ARMAR: 13 pilares armados: 39 conjunto(s), 325 barra(s), ");
    let b = ache("TRS_ARMAR: 1 não armada (P2): a seção é pequena demais");
    assert!(
        saida[b].ends_with("; se o pilar é estreito, diminua o cobrimento"),
        "{saida:?}"
    );
    let c = ache(
        "TRS_ARMAR: aviso em 13 pilares (P1, P3, P4, P5, P6, P7, P8, P9, P10, P11, P12, P13 e mais 1): estribos a cada 14,7 cm; o máximo é 12 cm (NBR 6118, 18.4.3)",
    );
    let d = ache(
        "TRS_ARMAR: aviso em 8 pilares (P3, P5, P6, P8, P9, P11, P12, P14), no pior caso: barras longitudinais a cada 51,7 cm, de eixo a eixo; o máximo é 40 cm (NBR 6118, 18.4.2.2)",
    );
    let e = ache(
        "TRS_ARMAR: aviso em 13 pilares (P1, P3, P4, P5, P6, P7, P8, P9, P10, P11, P12, P13 e mais 1), no pior caso: aço longitudinal de 0,2 % da seção; o mínimo é 0,4 % (NBR 6118, 17.3.5.3)",
    );
    assert!(a < b && b < c && c < d && d < e, "{saida:?}");
    // Entre os avisos e a frase final só fica a da seleção.
    assert_eq!(saida.len(), e + 3, "{saida:?}");
    assert_eq!(saida[e + 1], FRASE_SELECAO, "{saida:?}");
    assert!(
        saida.iter().all(|m| m.starts_with("TRS_ARMAR: ")),
        "{saida:?}"
    );
    assert_eq!(
        saida.last().map(String::as_str),
        Some("TRS_ARMAR: os avisos não substituem o dimensionamento"),
        "{saida:?}"
    );
}

#[test]
fn n02_lote_novo_sobre_sapata_sugere_4_5_e_avisa_so_o_pilar_sobre_ela() {
    let _t = trava();
    let mut host = FakeHost::default();
    criar(&mut host, sapata_em("S1", 0.0));
    let p1 = criar(&mut host, pilar_sobre("P1", 0.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    assert_eq!(texto_da_janela(&host, "cobrimento"), "4,5");
    let textos = textos_de_info(&host);
    assert_eq!(
        textos.last().map(String::as_str),
        Some(SOLO_NO_LOTE),
        "{textos:?}"
    );
    confirmar(&mut host, &[("cobrimento", txt("3"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let saida = saida_de_armar(&host);
    let do_solo: Vec<&String> = saida
        .iter()
        .filter(|m| m.contains("cobrimento de 3 cm no pilar junto da fundação"))
        .collect();
    assert_eq!(do_solo.len(), 1, "{saida:?}");
    assert!(do_solo[0].contains("P1"), "{saida:?}");
    // Rearmar os dois: os dois armados, o cobrimento deles (3) e sem o texto do solo.
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    assert_eq!(texto_da_janela(&host, "cobrimento"), "3");
    assert!(!textos_de_info(&host).iter().any(|t| t == SOLO_NO_LOTE));
}

#[test]
fn n03_lote_novo_sobre_sapata_com_pilar_armado_a_6_sugere_6() {
    let _t = trava();
    let mut host = FakeHost::default();
    criar(&mut host, sapata_em("S1", 0.0));
    let p1 = criar(&mut host, pilar_sobre("P1", 0.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    let p3 = criar(&mut host, pilar("P3", 40.0));
    armar_um(&mut host, p3, &[("cobrimento", txt("6"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    assert_eq!(texto_da_janela(&host, "cobrimento"), "6");
    assert!(textos_de_info(&host).iter().any(|t| t == SOLO_NO_LOTE));
}

#[test]
fn n04_lote_com_sapata_armada_sugere_o_cobrimento_dela() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    armar_um(
        &mut host,
        s1,
        &[("arranque", opcao(1)), ("p_cobrimento", txt("3,5"))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let p1 = criar(&mut host, pilar_sobre("P1", 0.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    assert_eq!(texto_da_janela(&host, "cobrimento"), "3,5");
}

#[test]
fn n05_lote_sem_sapata_fica_com_3_e_sem_texto_do_solo() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar(&mut host, pilar("P1", 10.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    assert_eq!(texto_da_janela(&host, "cobrimento"), "3");
    assert!(!textos_de_info(&host).iter().any(|t| t == SOLO_NO_LOTE));
}

#[test]
fn n06_duas_sapatas_com_malha_retas_avisam_as_duas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    armar_um(
        &mut host,
        s1,
        &[("p_cobrimento", txt("3")), ("m_dobra", opcao(0))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s1, s2]);
    assert_eq!(texto_da_janela(&host, "p_cobrimento"), "4,5");
    confirmar(&mut host, &[("m_dobra", opcao(0))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(barras_no_desenho(&host), 56);
    let saida = saida_de_armar(&host);
    assert!(
        saida.iter().any(|m| m.contains("aviso em 2 sapatas (S1, S2): malha com pontas retas; use as pontas dobradas para cima (NBR 6118, 22.6.4.1.1)")),
        "{saida:?}"
    );
    assert_eq!(
        saida.last().map(String::as_str),
        Some("TRS_ARMAR: os avisos não substituem o dimensionamento"),
        "{saida:?}"
    );
}

#[test]
fn n07_lote_com_pilar_armado_a_6_vence_o_do_solo_da_sapata() {
    // P1 novo sobre a sapata armada com arranque e 3,5 sugere 3,5; P2 já armado a 6 entra no máximo: a janela mostra 6.
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    armar_um(
        &mut host,
        s1,
        &[("arranque", opcao(1)), ("p_cobrimento", txt("3,5"))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let p1 = criar(&mut host, pilar_sobre("P1", 0.0));
    let p2 = criar(&mut host, pilar("P2", 20.0));
    armar_um(&mut host, p2, &[("cobrimento", txt("6"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[p1, p2]);
    assert_eq!(texto_da_janela(&host, "cobrimento"), "6");
}

#[test]
fn n08_sem_pele_no_pior_caso_vale_a_viga_que_pede_mais() {
    // Pele 0 nas duas vigas: a razão é infinita nas duas, e o pior caso é o da que pede mais aço, em qualquer ordem.
    let _t = trava();
    let v = |id: &str, y: f64, largura: f64, altura: f64| ElementoBim::VigaRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio: [0.0, y, 3.0],
        fim: [5.0, y, 3.0],
        largura,
        altura,
        material: MaterialConcreto::padrao(),
    };
    for medidas in [[(0.20, 0.70), (0.30, 0.80)], [(0.30, 0.80), (0.20, 0.70)]] {
        let mut host = FakeHost::default();
        let hs: Vec<Handle> = medidas
            .iter()
            .enumerate()
            .map(|(i, (l, a))| {
                let y = if i == 0 { 0.0 } else { 5.0 };
                criar(&mut host, v(&format!("V{}", i + 1), y, *l, *a))
            })
            .collect();
        limpar(&mut host);
        abrir_pela_selecao(&mut host, &hs);
        confirmar(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let saida = saida_de_armar(&host);
        assert!(
            saida.iter().any(|m| m.starts_with(
                "TRS_ARMAR: aviso em 2 vigas (V1, V2), no pior caso: armadura de pele de 0 cm² por face; o mínimo é 2,4 cm²"
            )),
            "{medidas:?}: {saida:?}"
        );
    }
}

#[test]
fn n09_lote_de_sapatas_novas_sugere_o_maior_lembrado() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar(&mut host, sapata_em("S1", 0.0));
    armar_um(&mut host, s1, &[("p_cobrimento", txt("6"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let s2 = criar(&mut host, sapata_em("S2", 10.0));
    let s3 = criar(&mut host, sapata_em("S3", 20.0));
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[s2, s3]);
    assert_eq!(texto_da_janela(&host, "p_cobrimento"), "6");
}

/// Laje retangular `l` × `c` × `e` no canto (`x0`, 0), com o fck do material.
fn laje_fck(id: &str, x0: f64, l: f64, c: f64, e: f64, fck: f64) -> ElementoBim {
    let mut material = MaterialConcreto::padrao();
    material.fck_mpa = fck;
    ElementoBim::LajeMacica {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[x0, 0.0], [x0 + l, 0.0], [x0 + l, c], [x0, c]],
        cota_topo: 10.0,
        espessura: e,
        material,
    }
}

/// Mapa dos padrões da janela que está aberta (sem a deixar).
fn padroes_abertos(host: &mut FakeHost) -> HashMap<String, DialogValue> {
    let janela = host.janela_aberta.take().expect("janela aberta");
    let mapa = mapa_da_janela(janela.as_ref(), &[]);
    host.janela_aberta = Some(janela);
    mapa
}

/// Todos os textos de informação da janela que está aberta (uma linha por `InfoText`).
fn textos_info_abertos(host: &mut FakeHost) -> Vec<String> {
    let janela = host.janela_aberta.take().expect("janela aberta");
    let textos = janela
        .modal_dialog()
        .expect("janela de diálogo")
        .rows
        .iter()
        .flat_map(|linha| linha.controls.iter())
        .filter_map(|controle| match controle {
            DialogControl::InfoText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    host.janela_aberta = Some(janela);
    textos
}

/// Texto de um campo do mapa, se ele é texto.
fn texto_de(mapa: &HashMap<String, DialogValue>, id: &str) -> Option<String> {
    match mapa.get(id) {
        Some(DialogValue::Text(t)) => Some(t.clone()),
        _ => None,
    }
}

/// Nomes das peças armadas e a soma de conjuntos e barras do registro.
fn conjuntos_e_barras_do_registro(host: &FakeHost) -> (usize, u32) {
    let reg = registro(host);
    (
        reg.conjuntos.len(),
        reg.conjuntos.iter().map(|c| c.distribuicao.n).sum(),
    )
}

#[test]
fn lote_de_lajes() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar(&mut host, laje_fck("L1", 0.0, 15.0, 4.0, 0.40, 30.0));
    let l2 = criar(&mut host, laje_fck("L2", 20.0, 15.0, 1.0, 0.40, 25.0));
    let l3 = criar(&mut host, laje_fck("L3", 40.0, 15.0, 4.0, 0.20, 25.0));
    abrir_pela_selecao(&mut host, &[l1, l2, l3]);
    // Janela do lote: o fck sugerido é o menor (25), e o traspasse vazio; a linha diz a faixa.
    let mapa = padroes_abertos(&mut host);
    assert_eq!(texto_de(&mapa, "fck").as_deref(), Some("25"));
    assert_eq!(texto_de(&mapa, "traspasse").as_deref(), Some(""));
    assert!(
        textos_info_abertos(&mut host).contains(
            &"As peças têm fck de 25 a 30 MPa: o sugerido é o menor e vale para todas.".to_owned()
        ),
        "{:?}",
        textos_info_abertos(&mut host)
    );
    confirmar(&mut host, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(conjuntos_e_barras_do_registro(&host), (30, 862));
    assert!(
        tem_info(&host, "traspasse calculado com fck 25 MPa: Ø10 68 a 97 cm"),
        "{:?}",
        host.infos
    );
    // As três com traspasse 60 e fck 28: um aviso só, no pior caso, com a lista das lajes.
    host.infos.clear();
    abrir_pela_selecao(&mut host, &[l1, l2, l3]);
    assert_eq!(
        texto_de(&padroes_abertos(&mut host), "traspasse").as_deref(),
        Some("")
    );
    confirmar(&mut host, &[("fck", txt("28")), ("traspasse", txt("60"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        tem_info(
            &host,
            "TRS_ARMAR: aviso em 3 lajes (L1, L2, L3), no pior caso: traspasse de 60 cm; o calculado para a barra na tensão máxima é 90 cm"
        ),
        "{:?}",
        host.infos
    );
    // Com 0, as três não emendam: nenhum aviso de traspasse.
    host.infos.clear();
    abrir_pela_selecao(&mut host, &[l1, l2, l3]);
    confirmar(&mut host, &[("traspasse", txt("0"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        !host.infos.iter().any(|m| m.contains("aviso em 3 lajes")),
        "{:?}",
        host.infos
    );
}

#[test]
fn lote_com_uma_que_nao_cabe() {
    let _t = trava();
    // Espessura 0,50, cobrimento 4, Ø32 na face de cima (direção 1), fck 25: L1 (15 m) não cabe, L2 (6 m) arma.
    let mut host = FakeHost::default();
    let l1 = criar(&mut host, laje_fck("L1", 0.0, 15.0, 4.0, 0.50, 25.0));
    let l2 = criar(&mut host, laje_fck("L2", 20.0, 6.0, 4.0, 0.50, 25.0));
    abrir_pela_selecao(&mut host, &[l1, l2]);
    confirmar(
        &mut host,
        &[
            ("cobrimento", txt("4")),
            ("sup_bitola1", opcao(indice_da_bitola(Bitola::D32))),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        tem_info(&host, "1 laje armada: 4 conjunto(s), 137 barra(s)"),
        "{:?}",
        host.infos
    );
    assert!(
        tem_info(
            &host,
            "1 não armada (L1): o traspasse calculado da barra de Ø32 mm é 310 cm e não cabe em barras de 12 m"
        ),
        "{:?}",
        host.infos
    );
}

#[test]
fn lote_com_peca_nova_nao_herda_o_traspasse_guardado() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar(&mut host, laje_fck("L1", 0.0, 15.0, 4.0, 0.20, 25.0));
    let l2 = criar(&mut host, laje_fck("L2", 20.0, 15.0, 4.0, 0.20, 25.0));
    let l3 = criar(&mut host, laje_fck("L3", 40.0, 15.0, 4.0, 0.20, 25.0));
    abrir_pela_selecao(&mut host, &[l1, l2]);
    confirmar(&mut host, &[("traspasse", txt("60"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    // As duas já armadas: o lote abre com o 60 guardado.
    abrir_pela_selecao(&mut host, &[l1, l2]);
    assert_eq!(
        texto_de(&padroes_abertos(&mut host), "traspasse").as_deref(),
        Some("60")
    );
    confirmar(&mut host, &[]);
    // Com a L3 nova no lote, a janela não herda o 60: abre vazia.
    abrir_pela_selecao(&mut host, &[l1, l2, l3]);
    assert_eq!(
        texto_de(&padroes_abertos(&mut host), "traspasse").as_deref(),
        Some("")
    );
}

#[test]
fn lote_fck_digitado_maior_avisa_as_lajes_de_fck_menor() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar(&mut host, laje_fck("L1", 0.0, 15.0, 4.0, 0.40, 30.0));
    let l2 = criar(&mut host, laje_fck("L2", 20.0, 15.0, 1.0, 0.40, 25.0));
    let l3 = criar(&mut host, laje_fck("L3", 40.0, 15.0, 4.0, 0.20, 25.0));
    abrir_pela_selecao(&mut host, &[l1, l2, l3]);
    // Digitado 28: maior que o de L2 e L3 (25), e não que o de L1 (30). Um aviso, com as duas.
    confirmar(&mut host, &[("fck", txt("28")), ("traspasse", txt("60"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        tem_info(
            &host,
            "TRS_ARMAR: aviso: o fck digitado (28 MPa) é maior que o de 2 lajes (L2, L3); confira"
        ),
        "{:?}",
        host.infos
    );
    // Digitado 25: nenhuma das três tem fck menor, e não há aviso de fck.
    host.infos.clear();
    abrir_pela_selecao(&mut host, &[l1, l2, l3]);
    confirmar(&mut host, &[("fck", txt("25")), ("traspasse", txt("60"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        !host.infos.iter().any(|m| m.contains("o fck digitado")),
        "{:?}",
        host.infos
    );
}

#[test]
fn lote_ordem_das_linhas_do_traspasse_e_do_fck() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar(&mut host, laje_fck("L1", 0.0, 15.0, 4.0, 0.40, 30.0));
    let l2 = criar(&mut host, laje_fck("L2", 20.0, 15.0, 1.0, 0.40, 25.0));
    let l3 = criar(&mut host, laje_fck("L3", 40.0, 15.0, 4.0, 0.20, 25.0));
    // L2 e L3 têm o mesmo fck: a janela não traz a linha dos fck diferentes.
    abrir_pela_selecao(&mut host, &[l2, l3]);
    assert!(
        !textos_info_abertos(&mut host)
            .iter()
            .any(|t| t.contains("As peças têm fck")),
        "{:?}",
        textos_info_abertos(&mut host)
    );
    // 60 e fck 35: resumo, aviso do fck, aviso só da L2 (a L3 pede menos de 60) e a frase final.
    confirmar(&mut host, &[("fck", txt("35")), ("traspasse", txt("60"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let l = saida_de_armar(&host);
    assert!(l[0].starts_with("TRS_ARMAR: 2 lajes armadas"), "{l:?}");
    assert_eq!(
        l[1..],
        [
            "TRS_ARMAR: aviso: o fck digitado (35 MPa) é maior que o de 2 lajes (L2, L3); confira",
            "TRS_ARMAR: aviso na laje L2: traspasse de 60 cm; o calculado para a barra na tensão máxima é 78 cm (NBR 6118, 9.5.2.2)",
            "TRS_ARMAR: os avisos não substituem o dimensionamento",
        ]
    );
    // L1 (30) e L2 (25): a linha dos fck é a última da janela. Com 28 e vazio: resumo, calculado e o fck de uma peça só.
    limpar(&mut host);
    abrir_pela_selecao(&mut host, &[l1, l2]);
    assert_eq!(
        textos_info_abertos(&mut host).last().map(String::as_str),
        Some("As peças têm fck de 25 a 30 MPa: o sugerido é o menor e vale para todas.")
    );
    confirmar(&mut host, &[("fck", txt("28")), ("traspasse", txt(""))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let l = saida_de_armar(&host);
    assert!(
        l[1].starts_with("TRS_ARMAR: traspasse calculado com fck 28 MPa: Ø10 "),
        "{l:?}"
    );
    assert_eq!(
        l[2..],
        ["TRS_ARMAR: aviso: o fck digitado (28 MPa) é maior que o da peça L2 (25 MPa); confira"]
    );
}

#[test]
fn lote_com_peca_nova_herda_o_zero() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l4 = criar(&mut host, laje_fck("L4", 0.0, 15.0, 4.0, 0.20, 25.0));
    let l5 = criar(&mut host, laje_fck("L5", 20.0, 15.0, 4.0, 0.20, 25.0));
    armar_um(&mut host, l4, &[("traspasse", txt("0"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    abrir_pela_selecao(&mut host, &[l4, l5]);
    assert_eq!(
        texto_de(&padroes_abertos(&mut host), "traspasse").as_deref(),
        Some("0")
    );
}

#[test]
fn lote_o_traspasse_vem_antes_das_nao_armadas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar(&mut host, laje_fck("L1", 0.0, 15.0, 4.0, 0.50, 25.0));
    let l2 = criar(&mut host, laje_fck("L2", 20.0, 4.0, 15.0, 0.50, 25.0));
    abrir_pela_selecao(&mut host, &[l1, l2]);
    confirmar(
        &mut host,
        &[
            ("cobrimento", txt("4")),
            ("sup_bitola1", opcao(indice_da_bitola(Bitola::D32))),
        ],
    );
    let l = saida_de_armar(&host);
    let onde = |t: &str| l.iter().position(|m| m.contains(t));
    let (calculado, fora) = (
        onde("traspasse calculado com fck"),
        onde("1 não armada (L1)"),
    );
    assert!(
        calculado.is_some() && fora.is_some() && calculado < fora,
        "{l:?}"
    );
}

#[test]
fn lote_a_linha_do_calculado_junta_todas_as_pecas() {
    let _t = trava();
    let mut host = FakeHost::default();
    // A 1ª só pede 68; a 2ª, mais grossa, pede 97 na face de cima.
    let l1 = criar(&mut host, laje_fck("L1", 0.0, 15.0, 4.0, 0.20, 25.0));
    let l2 = criar(&mut host, laje_fck("L2", 20.0, 15.0, 4.0, 0.40, 25.0));
    abrir_pela_selecao(&mut host, &[l1, l2]);
    confirmar(&mut host, &[]);
    assert!(
        tem_info(&host, "traspasse calculado com fck 25 MPa: Ø10 68 a 97 cm"),
        "{:?}",
        host.infos
    );
}

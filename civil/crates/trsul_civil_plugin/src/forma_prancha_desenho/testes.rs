//! Testes da prancha de fôrma no desenho (a B2): funções puras e os caminhos de erro que não mexem no desenho. A
//! prova do desenho (movimento, refazer, apagar, U) está no CAD, em `2c2/prova-cad`; sem solido, `sugestao` e `executar`
//! não entram aqui.

use aco_lista::forma_vista::MarcaDaPeca;

use super::*;
use crate::bim::APP_XDATA_BIM;
use crate::concreto_solido::testes_forma::{caixa_em_ordem, host_com};
use crate::forma_prancha_registro::RegistroForma;
use crate::prancha_montar::JanelaMovida;
use crate::prancha_registro::SeloObra;
use crate::teste_host::FakeHost;
use civil_bim::TipoElementoBim;
use ocs_plugin_api::host::{CommandRequest, EntityType, ExtendedDataRecord, Handle, XDataValue};

#[test]
fn rotulo_do_grupo_de_desfazer() {
    assert_eq!(ROTULO_DESFAZER_FORMA, "TRSul: prancha de fôrma");
}

#[test]
fn nome_padrao_e_o_primeiro_livre_sem_diferenca_de_maiuscula() {
    let vazio = RegistroForma::default();
    assert_eq!(nome_padrao_forma(&vazio), "P1");
    let mut com_p1 = RegistroForma::default();
    com_p1.pranchas.push(PranchaForma {
        nome: "p1".into(),
        concreto: "X".into(),
        formato: None,
        escala: None,
        titulo: String::new(),
        desenho: String::new(),
        data: String::new(),
        observacoes: String::new(),
        revisoes: Vec::new(),
        vistas: VistasGravadas::default(),
        notas: NotasGravadas::default(),
        cortes: Vec::new(),
        frente: [1.0, 0.0],
        marca: MarcaDaPeca {
            centro: [0.0; 3],
            inercia: [0.0; 6],
            frente: None,
            pontos: Vec::new(),
        },
        insercao: None,
    });
    assert_eq!(nome_padrao_forma(&com_p1), "P2");
}

#[test]
fn produto_do_olhar_com_a_origem_e_a_distancia_entre_centros() {
    // Plano local 0,5 com olhar (1,0,0) e origem (0,4; 0,2; 0): plano do desenho = 0,5 + 0,4 = 0,9.
    assert!((olhar_dot([1.0, 0.0, 0.0], [0.4, 0.2, 0.0]) - 0.4).abs() < 1e-12);
    // Olhar (0,6; 0,8; 0,5) e origem (0,4; 0,2; 0,1): 0,24 + 0,16 + 0,05 = 0,45 (todas as parcelas não nulas).
    assert!((olhar_dot([0.6, 0.8, 0.5], [0.4, 0.2, 0.1]) - 0.45).abs() < 1e-12);
    // Centros (0,0,0) e (3,4,0): distância 5.
    assert!((distancia([0.0, 0.0, 0.0], [3.0, 4.0, 0.0]) - 5.0).abs() < 1e-12);
    // Centros (1,1,0) e (4,5,0), nenhum na origem: diferença (3,4,0), distância 5.
    assert!((distancia([1.0, 1.0, 0.0], [4.0, 5.0, 0.0]) - 5.0).abs() < 1e-12);
}

#[test]
fn formato_da_folha_sai_como_no_desenho_da_armacao() {
    assert_eq!(texto_formato(FormatoFolha::A1), "A1");
    assert_eq!(texto_formato(FormatoFolha::A3), "A3");
}

#[test]
fn refazer_e_apagar_de_prancha_que_nao_existe_so_dao_erro() {
    let mut h = FakeHost::default();
    refazer(&mut h, "TRS_FORMAPRANCHA", "P9", false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("a prancha P9 não existe")),
        "{:?}",
        h.erros
    );
    let mut h2 = FakeHost::default();
    apagar(&mut h2, "TRS_FORMAPRANCHA", "P9");
    assert!(
        h2.erros
            .iter()
            .any(|e| e.contains("a prancha P9 não existe")),
        "{:?}",
        h2.erros
    );
    assert!(!h2.sujo, "nada mudou e o desenho não ficou sujo");
}

#[test]
fn a_frente_levada_pelo_giro_ou_pela_identidade() {
    // A frente é o olhar da frontal (X, Y). Sem giro, a frente fica; `NoLugar` devolve o próprio vetor.
    let parada = Movimento {
        cos: 1.0,
        sen: 0.0,
        centro_antes: [0.0; 3],
        centro_depois: [0.0; 3],
        certeza: aco_lista::forma_vista::Certeza::NoLugar,
    };
    assert_eq!(mover_frente([0.6, 0.8], &parada), [0.6, 0.8]);
}

/// Host com o cubo de 1 m carimbado como a peça `B1` (o que TRS_CONCRETO deixa): o sólido e o handle.
fn host_com_peca() -> (FakeHost, Handle) {
    let (mut host, h) = host_com(&caixa_em_ordem());
    let mut reg = ExtendedDataRecord::new(APP_XDATA_BIM);
    reg.add_value(XDataValue::String("B1".to_owned()));
    reg.add_value(XDataValue::String(
        TipoElementoBim::SolidoLivre.rotulo().to_owned(),
    ));
    assert!(host.write_record(h, reg));
    // O registro `CONCRETO_` que o comando TRS_CONCRETO deixaria: volume, fôrma e malha da extração.
    let preparado = crate::concreto_solido::extrair(&mut host, h, true).expect("extrai o cubo");
    let assinatura = crate::concreto_registro::assinatura_do_handle(&host, h).expect("assinatura");
    let registro = crate::concreto_registro::Registro::novo(
        "B1", "Térreo", 30.0, true, h, assinatura, &preparado,
    );
    crate::concreto_registro::gravar(&mut host, &registro).expect("grava o concreto");
    (host, h)
}

/// Obra do selo de teste.
fn obra_de_teste() -> SeloObra {
    SeloObra {
        obra: "USINA TESTE".into(),
        ..SeloObra::default()
    }
}

/// Pedido de prancha nova `nome` com a sugestão do cubo (a sugestão roda `garantir`, como na prova).
fn pedido_novo(host: &mut FakeHost, h: Handle, nome: &str) -> PedidoForma {
    let mut prancha = sugestao(host, h).expect("sugestão");
    prancha.nome = nome.to_owned();
    PedidoForma {
        obra: obra_de_teste(),
        prancha,
        nova: true,
        pdf: false,
    }
}

/// Textos do desenho que contêm `trecho`.
fn textos_com(host: &FakeHost, trecho: &str) -> usize {
    host.doc
        .entities()
        .filter(|e| matches!(e, EntityType::Text(t) if t.value.contains(trecho)))
        .count()
}

#[test]
fn executar_conta_desenhos_e_nao_cortes() {
    // A9: a mensagem conta desenhos (janelas), não cortes.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    assert!(
        host.infos.iter().any(|m| m.contains("desenho(s)")),
        "{:?}",
        host.infos
    );
    assert!(
        !host.infos.iter().any(|m| m.contains("corte(s)")),
        "{:?}",
        host.infos
    );
}

#[test]
fn apagar_diz_so_que_a_prancha_foi_apagada() {
    // A9: a mensagem de apagar é só «prancha P1 apagada».
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    apagar(&mut host, "TESTE", "P1");
    assert!(
        host.infos.iter().any(|m| m.ends_with("prancha P1 apagada")),
        "{:?}",
        host.infos
    );
}

#[test]
fn a_obra_do_selo_vai_para_o_registro_e_o_refazer_a_mantem() {
    // A2: o registro novo leva a obra do pedido; o refazer põe os mesmos textos do selo.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let gravado = ler_registro_forma(&host).expect("registro");
    assert_eq!(gravado.obra.obra, "USINA TESTE");
    let antes = textos_com(&host, "USINA TESTE");
    assert!(antes > 0, "o selo sai com a obra");
    refazer(&mut host, "TESTE", "P1", false);
    assert_eq!(textos_com(&host, "USINA TESTE"), antes);
}

#[test]
fn avisos_da_folha_chegam_ao_usuario() {
    // A3: o aviso de escala 1:100 vem da folha (`avisos_da_escala`) e tem de sair no histórico.
    let (mut host, h) = host_com_peca();
    let mut pedido = pedido_novo(&mut host, h, "P1");
    pedido.prancha.escala = Some(100.0);
    executar(&mut host, "TESTE", &pedido);
    assert!(
        host.infos.iter().any(|m| m.contains("aviso: escala 1:100")),
        "{:?}",
        host.infos
    );
}

#[test]
fn corte_fora_da_peca_sai_com_aviso_no_historico() {
    // A3: o corte com o plano longe da peça (1000 m; o cubo tem 1 m) não passa por ela: a folha
    // avisa «não passa pela peça» e o aviso tem de chegar ao usuário.
    let (mut host, h) = host_com_peca();
    let mut pedido = pedido_novo(&mut host, h, "P1");
    let primeiro = pedido
        .prancha
        .cortes
        .first_mut()
        .expect("um corte sugerido");
    primeiro.plano = 1000.0;
    executar(&mut host, "TESTE", &pedido);
    assert!(
        host.infos.iter().any(|m| m.contains("não passa pela peça")),
        "{:?}",
        host.infos
    );
}

#[test]
fn escala_a_mao_cria_o_estilo_de_cota_dela() {
    // A4: escala 75 (fora de 50 e 100) precisa do estilo `TRS-FOR-75` criado pelo desenho.
    let (mut host, h) = host_com_peca();
    let mut pedido = pedido_novo(&mut host, h, "P1");
    pedido.prancha.escala = Some(75.0);
    executar(&mut host, "TESTE", &pedido);
    assert!(
        host.estilos_de_cota.iter().any(|(n, _)| n == "TRS-FOR-75"),
        "{:?}",
        host.estilos_de_cota
    );
}

#[test]
fn falha_antes_de_mudar_o_desenho_nao_pede_u() {
    // A10: a falha ao gravar o registro (primeira chamada que muda) não deixa o desenho sujo nem pede U.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    host.falha_create = true;
    let feito = executar(&mut host, "TESTE", &pedido);
    assert!(
        matches!(&feito, Feito::Recusada(m) if m.contains("não gravou")),
        "{feito:?}"
    );
    assert!(
        host.erros.iter().any(|e| e.contains("não gravou")),
        "{:?}",
        host.erros
    );
    assert!(
        !host.erros.iter().any(|e| e.contains("desfaça com U")),
        "{:?}",
        host.erros
    );
    assert!(!host.sujo, "nada mudou e o desenho não ficou sujo");
}

#[test]
fn letras_dos_cortes_pulam_i_o_q_e_passam_de_z_para_aa() {
    // Como a folha (D3): A…H, J…N, P…Z (23 letras, sem I, O e Q); depois AA, AB…, BA…, sempre na mesma base 23.
    assert_eq!(letra_do_indice(0), "A");
    assert_eq!(letra_do_indice(2), "C");
    assert_eq!(letra_do_indice(7), "H");
    assert_eq!(letra_do_indice(8), "J");
    assert_eq!(letra_do_indice(12), "N");
    assert_eq!(letra_do_indice(13), "P");
    assert_eq!(letra_do_indice(22), "Z");
    assert_eq!(letra_do_indice(23), "AA");
    assert_eq!(letra_do_indice(24), "AB");
    assert_eq!(letra_do_indice(45), "AZ");
    assert_eq!(letra_do_indice(46), "BA");
    assert_eq!(letra_do_indice(551), "ZZ");
    assert_eq!(letra_do_indice(552), "AAA");
}

#[test]
fn nenhuma_letra_de_corte_tem_i_o_ou_q() {
    for k in 0..=2_000 {
        let letra = letra_do_indice(k);
        assert!(!letra.contains(['I', 'O', 'Q']), "índice {k} deu «{letra}»");
    }
}

#[test]
fn escala_do_selo_sai_com_virgula_como_na_folha() {
    // A5: a escala do selo tem a mesma grafia da folha (`ESC. 1:33,33`).
    assert_eq!(texto_escala_do_selo(50.0), "50");
    assert_eq!(texto_escala_do_selo(100.0), "100");
    assert_eq!(texto_escala_do_selo(62.5), "62,5");
    assert_eq!(texto_escala_do_selo(33.333_333_333), "33,33");
}

#[test]
fn janela_tem_a_caixa_mais_a_folga_e_so_fica_onde_o_usuario_pos_na_mesma_folha() {
    // A7: tamanho novo da caixa (40 × 30 mm mais 1 mm de cada lado) e centro do usuário só na folha em que ele pôs.
    // Caixa com origem não nula (10, 20): 40 × 30 mm; os sinais de canto aparecem no resultado.
    assert_eq!(tamanho_da_janela([10.0, 20.0, 50.0, 50.0]), [42.0, 32.0]);
    let canto = [10.0, 20.0];
    let caixa = [10.0, 20.0, 50.0, 50.0];
    // Centro automático: canto + meio da caixa (20; 15) = (30; 35).
    let automatico = [30.0, 35.0];
    let mut movidas = BTreeMap::new();
    movidas.insert(
        "planta".to_owned(),
        JanelaMovida {
            folha: 0,
            centro_mm: [100.0, 50.0],
        },
    );
    // Mesma folha: vale o centro do usuário, sem aviso.
    let mut avisos = Vec::new();
    let (c, movida) = centro_da_janela("planta", 0, canto, caixa, &movidas, &mut avisos);
    assert_eq!(c, [100.0, 50.0]);
    assert!(movida && avisos.is_empty(), "{avisos:?}");
    // O desenho caiu na folha 1: volta ao automático e avisa.
    let mut avisos = Vec::new();
    let (c, movida) = centro_da_janela("planta", 1, canto, caixa, &movidas, &mut avisos);
    assert_eq!(c, automatico);
    assert!(!movida);
    assert_eq!(
        avisos,
        ["a janela do desenho planta mudou de folha e voltou ao lugar automático"]
    );
}

/// Entidades do desenho cuja camada é `FOR_*`.
fn entidades_for(host: &FakeHost) -> usize {
    host.doc
        .entities()
        .filter(|e| e.common().layer.starts_with("FOR_"))
        .count()
}

#[test]
fn nova_prancha_so_com_janelas_e_entidades_da_familia() {
    // Tomada de teste: 5 janelas (uma por desenho), todas as entidades FOR_ com o carimbo FORMA, e a altura da vista
    // igual ao tamanho da janela em mm vezes a escala, exata.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let janelas: Vec<f64> = host
        .doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Viewport(v) if v.common.layer == "FOR_JANELA" => {
                Some(v.view_height / (v.height * 50.0 / 1000.0))
            }
            _ => None,
        })
        .collect();
    assert_eq!(janelas.len(), 5, "{janelas:?}");
    for razao in &janelas {
        assert!(
            (razao - 1.0).abs() < 1e-9,
            "altura da vista fora da escala: {razao}"
        );
    }
    let sem_carimbo = host
        .doc
        .entities()
        .filter(|e| e.common().layer.starts_with("FOR_"))
        .filter(|e| {
            !e.common()
                .extended_data
                .records()
                .iter()
                .any(|r| r.application_name == "TRSUL_CIVIL")
        })
        .count();
    assert_eq!(sem_carimbo, 0, "entidade FOR_ sem carimbo");
}

#[test]
fn refazer_mantem_a_linha_do_usuario_e_troca_as_nossas() {
    // Linha do usuário (sem carimbo) no modelo: sobrevive ao refazer; as entidades da prancha são trocadas.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let usuario = host.add_entity(EntityType::Line(
        ocs_plugin_api::host::document::entities::Line::from_points(
            ocs_plugin_api::host::document::types::Vector3::new(100.0, 100.0, 0.0),
            ocs_plugin_api::host::document::types::Vector3::new(120.0, 100.0, 0.0),
        ),
    ));
    let antes = entidades_for(&host);
    refazer(&mut host, "TESTE", "P1", false);
    assert!(
        host.doc.get_entity(usuario).is_some(),
        "a linha do usuário sumiu"
    );
    assert_eq!(
        entidades_for(&host),
        antes,
        "o refazer mudou a contagem da família"
    );
}

#[test]
fn apagar_nao_toca_no_solido_nem_no_concreto() {
    // Apagar tira a prancha e a família, mas o sólido e o registro do concreto ficam.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    apagar(&mut host, "TESTE", "P1");
    assert_eq!(entidades_for(&host), 0, "sobrou entidade da família");
    assert!(host.doc.get_entity(h).is_some(), "o sólido sumiu");
    let concreto = crate::concreto_registro::ler(&host, "B1");
    assert!(
        matches!(concreto, Ok(Some(_))),
        "o registro do concreto sumiu: {concreto:?}"
    );
    assert!(ler_registro_forma(&host).is_ok_and(|r| r.pranchas.is_empty()));
}

#[test]
fn nome_repetido_so_da_erro_e_nao_muda_o_desenho() {
    // Nova com nome já usado: erro antes do grupo, nenhuma entidade a mais.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let antes = entidades_for(&host);
    let mut repetido = pedido_novo(&mut host, h, "p1");
    repetido.nova = true;
    executar(&mut host, "TESTE", &repetido);
    assert!(
        host.erros.iter().any(|e| e.contains("já existe a prancha")),
        "{:?}",
        host.erros
    );
    assert_eq!(entidades_for(&host), antes);
}

#[test]
fn camada_travada_recusa_antes_de_mudar() {
    // Camada FOR_ travada: a prancha nova recusa antes do grupo de desfazer.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let mut travada = ocs_plugin_api::host::document::Layer::new("FOR_CORTE");
    travada.flags.locked = true;
    host.doc.layers.add_or_replace(travada);
    let antes = entidades_for(&host);
    let outra = pedido_novo(&mut host, h, "P2");
    executar(&mut host, "TESTE", &outra);
    assert!(
        host.erros.iter().any(|e| e.contains("travada")),
        "{:?}",
        host.erros
    );
    assert_eq!(entidades_for(&host), antes);
}

#[test]
fn refazer_sem_movimento_nao_regrava_a_marca() {
    // NoLugar: a marca gravada fica como está (movimentos de 0,9 mm repetidos não somam).
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let marca_antes = ler_registro_forma(&host)
        .ok()
        .and_then(|r| r.pranchas.first().map(|p| p.marca.clone()));
    refazer(&mut host, "TESTE", "P1", false);
    let marca_depois = ler_registro_forma(&host)
        .ok()
        .and_then(|r| r.pranchas.first().map(|p| p.marca.clone()));
    assert!(marca_antes.is_some());
    assert_eq!(marca_antes, marca_depois);
}

// Testes que matam os mutantes vivos da B2 neste arquivo (sugestao, apagar, forma da peça, planejar, distancia,
// movimento dos cortes, desenhar, camadas e estilos do selo, PDF).

use crate::prancha_familia::{ARMADURA, caminho_pdf_prancha, carimbo};
use ocs_plugin_api::host::TableOperation;
use ocs_plugin_api::host::document::entities::Line;
use ocs_plugin_api::host::document::objects::ObjectType;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::document::{Layer, TextStyle};

#[test]
fn distancia_e_o_modulo_do_vetor_entre_dois_pontos() {
    // (1, 2, 3) a (4, 6, 8): diferença (3, 4, 5), módulo √50.
    let d = distancia([1.0, 2.0, 3.0], [4.0, 6.0, 8.0]);
    assert!((d - 50f64.sqrt()).abs() < 1e-12, "{d}");
    assert!(distancia([1.0, 1.0, 1.0], [1.0, 1.0, 1.0]).abs() < 1e-12);
}

#[test]
fn mover_cortes_leva_o_olhar_pelo_giro_e_o_plano_pelo_movimento() {
    // Giro de 90° e centro que anda de (0,0,0) a (10,5,0). Olhar (1,0,0) vira (0,1,0).
    // Plano: 2 − (0,1,0)·... não: 2 − produto(olhar, antes) + produto(olhar girado, depois) = 2 − 0 + 5 = 7.
    let mov = Movimento {
        cos: 0.0,
        sen: 1.0,
        centro_antes: [0.0, 0.0, 0.0],
        centro_depois: [10.0, 5.0, 0.0],
        certeza: Certeza::Movida,
    };
    let cortes = vec![CorteGravadoForma {
        letra: "A".to_owned(),
        olhar: [1.0, 0.0, 0.0],
        plano: 2.0,
    }];
    let saida = mover_cortes(&cortes, &mov);
    assert_eq!(saida.len(), 1);
    let Some(c) = saida.first() else {
        panic!("sem corte de saída");
    };
    assert_eq!(c.letra, "A");
    assert!(
        c.olhar[0].abs() < 1e-12 && (c.olhar[1] - 1.0).abs() < 1e-12,
        "{:?}",
        c.olhar
    );
    assert!((c.plano - 7.0).abs() < 1e-12, "plano {}", c.plano);
}

#[test]
fn sugestao_grava_ocultas_e_coordenadas_ligadas_como_o_padrao() {
    // Correção 2, item 1: D2 e M4 mandam as linhas ocultas e as coordenadas ligadas; teto desligado.
    let (mut host, h) = host_com_peca();
    let prancha = sugestao(&mut host, h).expect("sugestão");
    let padrao = crate::forma_prancha_registro::VistasGravadas::default();
    assert!(prancha.vistas.ocultas, "ocultas desligadas na sugestão");
    assert!(
        prancha.vistas.coordenadas,
        "coordenadas desligadas na sugestão"
    );
    assert_eq!(prancha.vistas.teto, padrao.teto);
    assert_eq!(prancha.vistas.planta, padrao.planta);
}

#[test]
fn sugestao_leva_o_plano_do_corte_pela_origem_da_peca() {
    let (mut host, h) = host_com_peca();
    let prancha = sugestao(&mut host, h).expect("sugestão");
    let pronta = forma_da_alvo(&mut host, h).expect("forma da peça");
    let pc = &pronta.peca;
    let r = pc.referencial();
    let origem = pc.origem();
    let sugeridos = sugerir_cortes(pc, &r);
    let marcados: Vec<_> = sugeridos.iter().filter(|c| c.marcado).collect();
    assert_eq!(marcados.len(), prancha.cortes.len());
    // A malha do cubo de teste tem a origem em (0, 0, 0), então `olhar · origem` é 0 aqui: o sinal de `+` com a
    // origem só se prova com outra peça (fica como mutante equivalente neste cubo). `*` no lugar de `+` zera o plano
    // e cai na comparação abaixo.
    for (c, corte) in marcados.iter().zip(prancha.cortes.iter()) {
        let esperado = c.plano + olhar_dot(c.olhar, origem);
        assert!(
            (corte.plano - esperado).abs() < 1e-9,
            "plano {} esperado {esperado}",
            corte.plano
        );
    }
}

/// Peça `B1` como `host_com_peca`, mas com o cubo em `t` (coordenadas de obra): corpo com a transformação ligada, e a
/// malha do CAD deslocada do mesmo tanto. A origem de trabalho da peça sai de `t`.
fn host_com_peca_em(t: [f64; 3]) -> (FakeHost, Handle) {
    use ocs_plugin_api::host::document::entities::acis::{SatPointer, SatToken};
    const IDENTIDADE: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut doc = caixa_em_ordem();
    let transformacao = doc.add_transform(IDENTIDADE, t, 1.0);
    doc.records[0].tokens[3] = SatToken::Pointer(SatPointer::new(transformacao));
    let (mut host, h) = host_com(&doc);
    let mut malha = crate::concreto_solido::testes_forma::cubo_suavizado_forma();
    for v in malha.vertices.iter_mut() {
        v.x += t[0];
        v.y += t[1];
        v.z += t[2];
    }
    host.malha_suavizada = Some(malha);
    let mut reg = ExtendedDataRecord::new(APP_XDATA_BIM);
    reg.add_value(XDataValue::String("B1".to_owned()));
    reg.add_value(XDataValue::String(
        TipoElementoBim::SolidoLivre.rotulo().to_owned(),
    ));
    assert!(host.write_record(h, reg));
    let preparado = crate::concreto_solido::extrair(&mut host, h, true).expect("extrai o cubo");
    let assinatura = crate::concreto_registro::assinatura_do_handle(&host, h).expect("assinatura");
    let registro = crate::concreto_registro::Registro::novo(
        "B1", "Térreo", 30.0, true, h, assinatura, &preparado,
    );
    crate::concreto_registro::gravar(&mut host, &registro).expect("grava o concreto");
    (host, h)
}

#[test]
fn sugestao_longe_da_origem_soma_olhar_vezes_origem_no_plano() {
    // Com o cubo na origem, `+` e `-` dão o mesmo plano (olhar·origem = 0). Aqui a peça está em coordenadas de obra:
    // o sinal de `olhar·origem` aparece no plano gravado.
    let t = [650_000.0, 7_000_000.0, 0.0];
    let (mut host, h) = host_com_peca_em(t);
    let prancha = sugestao(&mut host, h).expect("sugestão");
    let pronta = forma_da_alvo(&mut host, h).expect("forma da peça");
    let pc = &pronta.peca;
    let r = pc.referencial();
    let origem = pc.origem();
    assert!(
        origem.iter().any(|v| v.abs() > 1.0),
        "a origem de trabalho saiu de zero: {origem:?}"
    );
    let marcados: Vec<_> = sugerir_cortes(pc, &r)
        .into_iter()
        .filter(|c| c.marcado)
        .collect();
    assert_eq!(marcados.len(), prancha.cortes.len());
    assert!(
        marcados
            .iter()
            .any(|c| olhar_dot(c.olhar, origem).abs() > 1.0),
        "nenhum corte pega a origem de trabalho"
    );
    for (c, corte) in marcados.iter().zip(prancha.cortes.iter()) {
        let esperado = c.plano + olhar_dot(c.olhar, origem);
        assert!(
            (corte.plano - esperado).abs() < 1e-6,
            "plano {} esperado {esperado}",
            corte.plano
        );
    }
}

#[test]
fn forma_da_peca_sem_solido_diz_que_sumiu() {
    let mut host = FakeHost::default();
    let r = forma_da_peca(&mut host, "B1");
    assert_eq!(
        r.as_ref().err().map(String::as_str),
        Some(
            "o sólido da peça `B1` sumiu; rode TRS_CONCRETO num sólido com esse nome, ou apague a prancha com TRS_FORMAPRANCHAAPAGAR"
        ),
    );
}

#[test]
fn apagar_da_prancha_nao_apaga_o_carimbo_de_layout_de_papel_alheio() {
    let (mut host, _h) = host_com_peca();
    host.table_operation(TableOperation::LayoutCreate {
        name: "OUTRO".into(),
    })
    .expect("layout alheio");
    let bloco = host
        .document()
        .objects
        .values()
        .find_map(|o| match o {
            ObjectType::Layout(l) if l.name == "OUTRO" => Some(l.block_record),
            _ => None,
        })
        .expect("bloco do layout OUTRO");
    let mut linha = EntityType::Line(Line::from_points(
        ocs_plugin_api::host::document::types::Vector3::new(0.0, 0.0, 0.0),
        ocs_plugin_api::host::document::types::Vector3::new(1.0, 0.0, 0.0),
    ));
    linha.common_mut().layer = "FOR_VISIVEL".into();
    linha.common_mut().owner_handle = bloco;
    let handle = host.add_entity(linha);
    assert!(host.write_record(handle, carimbo(&FORMA, false, "P1", &["planta".to_owned()])));
    let mut mudou = false;
    let r = apagar_da_prancha(&mut host, "P1", &mut mudou);
    assert!(r.is_ok(), "{r:?}");
    assert!(
        host.doc.get_entity(handle).is_some(),
        "apagou a entidade de um layout de papel alheio"
    );
}

#[test]
fn apagar_da_prancha_com_remocao_recusada_da_erro() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    host.falha_remocao = true;
    let mut mudou = false;
    let r = apagar_da_prancha(&mut host, "P1", &mut mudou);
    assert!(r.is_err(), "{r:?}");
}

#[test]
fn planejar_nova_prancha_ignora_a_marca_pedida_e_pega_a_posicao_livre() {
    // Prancha nova: a marca é a de agora e a posição é a livre, mesmo que o pedido traga outra.
    let (mut host, h) = host_com_peca();
    let mut pedido = pedido_novo(&mut host, h, "P1");
    pedido.prancha.marca.centro[0] += 5.0;
    pedido.prancha.insercao = Some([-9999.0, -9999.0]);
    let (_, pronta) = forma_da_peca(&mut host, "B1").expect("peça");
    let plano = planejar(&mut host, &pedido, &pronta).expect("plano");
    assert!(plano.avisos.is_empty(), "{:?}", plano.avisos);
    assert!(plano.informes.is_empty(), "{:?}", plano.informes);
    assert_ne!(plano.prancha.insercao, Some([-9999.0, -9999.0]));
}

#[test]
fn papel_da_prancha_com_uma_folha_sai_na_folha_zero() {
    // A coluna da direita (QUANTITATIVOS) é papel: sai quando a prancha tem a folha 0.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    assert!(
        textos_com(&host, "QUANTITATIVOS") > 0,
        "a coluna da direita não saiu"
    );
}

#[test]
fn garantir_camadas_selo_cria_as_da_armacao_com_cor_espessura_e_plota() {
    let mut h = FakeHost {
        cria_camadas: true,
        ..Default::default()
    };
    garantir_camadas_selo(&mut h);
    assert_eq!(h.configs_de_camada.len(), CAMADAS.len());
    for (cfg, c) in h.configs_de_camada.iter().zip(CAMADAS.iter()) {
        assert_eq!(cfg.name, c.nome);
        assert!(cfg.color.is_some(), "cor de {}", c.nome);
        assert!(cfg.lineweight.is_some(), "espessura de {}", c.nome);
        assert_eq!(cfg.plottable, Some(c.plota), "plota de {}", c.nome);
    }
}

#[test]
fn garantir_camadas_selo_nao_recria_a_que_ja_existe() {
    let mut h = FakeHost {
        cria_camadas: true,
        ..Default::default()
    };
    let primeira = CAMADAS.first().map(|c| c.nome).unwrap_or_default();
    h.doc
        .layers
        .add_or_replace(Layer::new(primeira.to_ascii_lowercase()));
    garantir_camadas_selo(&mut h);
    assert!(
        !h.configs_de_camada
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(primeira)),
        "{:?}",
        h.configs_de_camada
    );
}

#[test]
fn garantir_estilos_selo_cria_os_dois_com_altura_e_fonte() {
    let mut h = FakeHost::default();
    garantir_estilos_selo(&mut h).expect("estilos do selo");
    assert_eq!(h.configs_de_estilo_texto.len(), 2);
    let (a, b) = (
        h.configs_de_estilo_texto.first(),
        h.configs_de_estilo_texto.get(1),
    );
    let (Some(a), Some(b)) = (a, b) else {
        panic!("faltam estilos: {:?}", h.configs_de_estilo_texto);
    };
    assert_eq!(a.name, "SELO-01");
    assert_eq!(a.height, Some(0.0));
    assert_eq!(a.font_file.as_deref(), Some("GOTHIC.TTF"));
    assert_eq!(b.name, "SELO-02");
    assert_eq!(b.height, Some(0.0));
    assert_eq!(b.font_file.as_deref(), Some("GOTHICB.TTF"));
}

#[test]
fn garantir_estilos_selo_nao_repete_o_que_existe() {
    let mut h = FakeHost::default();
    h.doc.text_styles.add_or_replace(TextStyle::new("selo-01"));
    garantir_estilos_selo(&mut h).expect("estilos do selo");
    assert_eq!(h.estilos_criados, vec!["SELO-02".to_owned()]);
}

#[test]
fn pdf_da_prancha_gerado_nao_da_erro() {
    let dir = std::env::temp_dir().join(format!("trsul-b2-forma-{}-pdf-ok", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("pasta temporária");
    let (mut host, h) = host_com_peca();
    let mut pedido = pedido_novo(&mut host, h, "P1");
    pedido.pdf = true;
    let dwg = dir.join("obra.dwg");
    host.caminho = Some(dwg.clone());
    let destino = caminho_pdf_prancha(&FORMA, &dwg, "P1").expect("caminho do pdf");
    host.arquivo_do_comando = Some(destino.clone());
    executar(&mut host, "TESTE", &pedido);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(destino.is_file(), "{}", destino.display());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pdf_sem_o_desenho_salvo_so_avisa_e_a_prancha_sai() {
    let (mut host, h) = host_com_peca();
    let mut pedido = pedido_novo(&mut host, h, "P1");
    pedido.pdf = true;
    assert!(host.caminho.is_none(), "o desenho do teste não está salvo");
    assert_eq!(executar(&mut host, "TESTE", &pedido), Feito::Desenhada);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        host.infos
            .iter()
            .filter(|i| i.contains("PDF"))
            .collect::<Vec<_>>(),
        [
            "aviso: TESTE: o desenho ainda não foi salvo; as folhas foram criadas, mas o PDF não foi gerado (salve o desenho e rode de novo)"
        ]
    );
    assert!(
        host.infos
            .iter()
            .any(|i| i.contains("prancha P1 desenhada")),
        "{:?}",
        host.infos
    );
    assert!(
        !host
            .comandos
            .iter()
            .any(|c| matches!(c, CommandRequest::Run { line } if line.starts_with("-PUBLISH"))),
        "nada a publicar"
    );
}

#[test]
fn pdf_de_forma_e_de_armacao_de_mesmo_nome_saem_em_arquivos_diferentes() {
    // A prancha de fôrma põe `.forma` no nome do PDF; a de armação não. Com o mesmo nome, um não cobre o outro.
    let dwg = std::path::Path::new("/tmp/obra/tomada.dwg");
    let forma = caminho_pdf_prancha(&FORMA, dwg, "P1").expect("pdf da fôrma");
    let armacao =
        caminho_pdf_prancha(&crate::prancha_familia::ARMADURA, dwg, "P1").expect("pdf da armação");
    assert_ne!(forma, armacao);
    assert!(
        forma.to_string_lossy().ends_with(".forma.pdf"),
        "{}",
        forma.display()
    );
    assert!(
        !armacao.to_string_lossy().contains(".forma"),
        "{}",
        armacao.display()
    );
}

#[test]
fn pdf_com_cor_de_camada_que_nao_muda_da_erro() {
    let dir = std::env::temp_dir().join(format!("trsul-b2-forma-{}-pdf-cor", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("pasta temporária");
    let (mut host, h) = host_com_peca();
    let mut pedido = pedido_novo(&mut host, h, "P1");
    pedido.pdf = true;
    host.caminho = Some(dir.join("obra.dwg"));
    // Camada de corte com cor que não é a de plotagem (7): entra na lista de cores a pôr em preto.
    let mut corte = Layer::new("FOR_CORTE");
    corte.color = ocs_plugin_api::host::document::types::Color::Index(1);
    host.doc.layers.add_or_replace(corte);
    host.falha_cor_camada = Some("FOR_CORTE".to_owned());
    executar(&mut host, "TESTE", &pedido);
    assert!(
        host.erros.iter().any(|e| e.contains("FOR_CORTE")),
        "{:?}",
        host.erros
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Marca de antes: a de agora levada pelo inverso do movimento (giro `graus` em torno do Z e translação `t`).
fn marca_de_antes(marca: &MarcaDaPeca, graus: f64, t: [f64; 3]) -> MarcaDaPeca {
    let (sen, cos) = graus.to_radians().sin_cos();
    // Agora = R(θ)·antes + t, logo antes = R(−θ)·(agora − t).
    let inverso = |p: [f64; 3]| -> [f64; 3] {
        let (x, y) = (p[0] - t[0], p[1] - t[1]);
        [cos * x + sen * y, -sen * x + cos * y, p[2] - t[2]]
    };
    let mut antes = marca.clone();
    antes.centro = inverso(marca.centro);
    antes.pontos = marca.pontos.iter().map(|p| inverso(*p)).collect();
    antes.frente = marca
        .frente
        .map(|(n, area)| ([cos * n[0] + sen * n[1], -sen * n[0] + cos * n[1]], area));
    antes
}

/// Pedido de refazer com `prancha` (sem ser nova).
fn pedido_refazer(prancha: PranchaForma) -> PedidoForma {
    PedidoForma {
        obra: obra_de_teste(),
        prancha,
        nova: false,
        pdf: false,
    }
}

/// Pontos (x, y) do modelo de uma entidade da prancha, para a caixa de cada desenho.
fn pontos_no_modelo(e: &EntityType) -> Vec<[f64; 2]> {
    let p3 = |v: &Vector3| [v.x, v.y];
    match e {
        EntityType::Line(l) => vec![p3(&l.start), p3(&l.end)],
        EntityType::LwPolyline(p) => p
            .vertices
            .iter()
            .map(|v| [v.location.x, v.location.y])
            .collect(),
        EntityType::Text(t) => vec![p3(&t.insertion_point)],
        EntityType::Solid(s) => vec![
            p3(&s.first_corner),
            p3(&s.second_corner),
            p3(&s.third_corner),
            p3(&s.fourth_corner),
        ],
        EntityType::Dimension(d) => {
            let mut v = vec![p3(&d.base().text_middle_point)];
            if let ocs_plugin_api::host::document::entities::Dimension::Linear(l) = d.as_ref() {
                v.extend([
                    p3(&l.first_point),
                    p3(&l.second_point),
                    p3(&l.definition_point),
                ]);
            }
            v
        }
        _ => Vec::new(),
    }
}

#[test]
fn planejar_sem_movimento_nao_mexe_nos_cortes_nem_avisa() {
    // NoLugar: nada a avisar, cortes iguais aos gravados.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let (_, pronta) = forma_da_peca(&mut host, "B1").expect("peça");
    let plano =
        planejar(&mut host, &pedido_refazer(pedido.prancha.clone()), &pronta).expect("plano");
    assert!(
        plano.informes.is_empty() && plano.avisos.is_empty(),
        "{:?} {:?}",
        plano.informes,
        plano.avisos
    );
    assert_eq!(plano.prancha.cortes.len(), pedido.prancha.cortes.len());
    for (a, b) in plano
        .prancha
        .cortes
        .iter()
        .zip(pedido.prancha.cortes.iter())
    {
        assert!((a.plano - b.plano).abs() < 1e-12, "{} {}", a.plano, b.plano);
    }
}

#[test]
fn informe_do_movimento_so_diz_o_que_aparece_com_a_casa_mostrada() {
    // Correção 2, item 3: vírgula decimal; o que arredonda para 0,0° ou 0,00 m não sai.
    assert_eq!(
        informe_do_movimento(30.0, 2.214),
        Some("a peça foi girada 30,0° e andou 2,21 m".to_owned())
    );
    assert_eq!(
        informe_do_movimento(0.0, 5.0),
        Some("a peça andou 5,00 m".to_owned())
    );
    assert_eq!(
        informe_do_movimento(30.0, 0.004),
        Some("a peça foi girada 30,0°".to_owned())
    );
    assert_eq!(
        informe_do_movimento(-0.04, 0.004),
        None,
        "nada aparece com as duas casas"
    );
    assert_eq!(
        informe_do_movimento(-30.0, 0.0),
        Some("a peça foi girada -30,0°".to_owned())
    );
}

/// Informes do plano para uma peça girada `graus` em torno do próprio centro e depois deslocada por `t`.
fn informes_de_um_movimento(graus: f64, t: [f64; 3]) -> Vec<String> {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let (_, pronta) = forma_da_peca(&mut host, "B1").expect("peça");
    let c = pronta.peca.marca().centro;
    let (sen, cos) = graus.to_radians().sin_cos();
    // Gira em torno do centro: o centro fica onde está; depois soma `t`.
    let fixo = [
        c[0] - (cos * c[0] - sen * c[1]) + t[0],
        c[1] - (sen * c[0] + cos * c[1]) + t[1],
        t[2],
    ];
    let mut prancha = pedido.prancha.clone();
    prancha.marca = marca_de_antes(&pronta.peca.marca(), graus, fixo);
    let refazer = pedido_refazer(prancha);
    planejar(&mut host, &refazer, &pronta)
        .expect("plano")
        .informes
}

#[test]
fn movimento_girado_e_andado_diz_os_dois_com_virgula() {
    let informes = informes_de_um_movimento(30.0, [5.0, 0.0, 0.0]);
    assert!(
        informes
            .iter()
            .any(|m| m.starts_with("a peça foi girada 30,0° e andou ")
                && m.ends_with(" m; os cortes foram junto")),
        "{informes:?}"
    );
}

#[test]
fn movimento_so_girado_nao_diz_andou() {
    let informes = informes_de_um_movimento(30.0, [0.0, 0.0, 0.0]);
    assert!(
        informes
            .iter()
            .any(|m| m == "a peça foi girada 30,0°; os cortes foram junto"),
        "{informes:?}"
    );
}

#[test]
fn movimento_so_andado_nao_diz_girada() {
    let informes = informes_de_um_movimento(0.0, [5.0, 0.0, 0.0]);
    assert!(
        informes
            .iter()
            .any(|m| m == "a peça andou 5,00 m; os cortes foram junto"),
        "{informes:?}"
    );
}

#[test]
fn planejar_peca_girada_e_movida_leva_os_cortes_junto() {
    // Movida: a peça girou 30° e andou 5 m. Um ponto do corte gravado (o · p, com |o| = 1) vai, pelo movimento, a um
    // ponto do corte novo: o corte novo passa por ele. Conta à parte, pelas funções de Movimento.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let (_, pronta) = forma_da_peca(&mut host, "B1").expect("peça");
    let mut prancha = pedido.prancha.clone();
    prancha.marca = marca_de_antes(&pronta.peca.marca(), 30.0, [5.0, 0.0, 0.0]);
    let refazer = pedido_refazer(prancha);
    let plano = planejar(&mut host, &refazer, &pronta).expect("plano");
    assert!(
        plano.informes.iter().any(|m| m.contains("girada 30,0°")),
        "{:?}",
        plano.informes
    );
    let mov = pronta.peca.movimento_desde(&refazer.prancha.marca);
    // A frente (o olhar da frontal) anda com a peça: a de antes levada pelo mesmo movimento.
    let frente_esperada = mover_frente(pedido.prancha.frente, &mov);
    for k in 0..2 {
        assert!(
            (plano.prancha.frente[k] - frente_esperada[k]).abs() < 1e-9,
            "frente {k}: {:?} e {:?}",
            plano.prancha.frente,
            frente_esperada
        );
    }
    let (Some(antes), Some(depois)) = (pedido.prancha.cortes.first(), plano.prancha.cortes.first())
    else {
        panic!("sem cortes");
    };
    let o = antes.olhar;
    let q = [o[0] * antes.plano, o[1] * antes.plano, o[2] * antes.plano];
    let q2 = mov.ponto(q);
    let o2 = mov.direcao(o);
    let no_plano_novo = o2[0] * q2[0] + o2[1] * q2[1] + o2[2] * q2[2];
    assert!(
        (no_plano_novo - depois.plano).abs() < 1e-9,
        "o corte novo não passa pelo ponto da peça: {no_plano_novo} e {}",
        depois.plano
    );
    for k in 0..3 {
        assert!(
            (depois.olhar[k] - o2[k]).abs() < 1e-9,
            "olhar {k}: {:?}",
            depois.olhar
        );
    }
}

#[test]
fn planejar_peca_mudada_de_forma_no_lugar_avisa_e_mantem_os_cortes() {
    // MudouNoLugar: uma quina saiu do lugar (7 de 8 batem, centro no lugar): cortes ficam e há aviso.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let (_, pronta) = forma_da_peca(&mut host, "B1").expect("peça");
    let mut marca = pronta.peca.marca();
    marca.frente = None;
    if let Some(p) = marca.pontos.first_mut() {
        p[0] += 0.5;
        p[1] += 0.5;
    }
    let mut prancha = pedido.prancha.clone();
    prancha.marca = marca;
    let plano = planejar(&mut host, &pedido_refazer(prancha), &pronta).expect("plano");
    assert!(
        plano
            .avisos
            .iter()
            .any(|a| a.contains("mudou de forma; os cortes ficaram")),
        "{:?}",
        plano.avisos
    );
    for (a, b) in plano
        .prancha
        .cortes
        .iter()
        .zip(pedido.prancha.cortes.iter())
    {
        assert!((a.plano - b.plano).abs() < 1e-12);
    }
}

#[test]
fn planejar_peca_sem_pontos_parecidos_avisa_que_e_incerta() {
    // Incerta: as quinas saíram todas do lugar, sem giro que as case: aviso para conferir.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let (_, pronta) = forma_da_peca(&mut host, "B1").expect("peça");
    let mut marca = pronta.peca.marca();
    marca.frente = None;
    for (i, p) in marca.pontos.iter_mut().enumerate() {
        let k = i as f64 + 1.0;
        p[0] += 0.3 * k;
        p[1] -= 0.2 * k;
    }
    let mut prancha = pedido.prancha.clone();
    prancha.marca = marca;
    let plano = planejar(&mut host, &pedido_refazer(prancha), &pronta).expect("plano");
    assert!(
        plano
            .avisos
            .iter()
            .any(|a| a.contains("mudou de forma e de lugar")),
        "{:?}",
        plano.avisos
    );
    assert_eq!(
        plano.prancha.marca.pontos,
        pronta.peca.marca().pontos,
        "a marca da prancha tem de ser a da peça de agora"
    );
}

#[test]
fn layout_alheio_com_o_nome_da_folha_recusa_antes_de_mudar() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    host.table_operation(TableOperation::LayoutCreate {
        name: "TRS-FOR-P1-01".into(),
    })
    .expect("layout alheio");
    let sequencia_antes = host.sequencia.clone();
    let entidades_antes = host.doc.entities().count();
    executar(&mut host, "TESTE", &pedido);
    assert_eq!(
        host.sequencia, sequencia_antes,
        "mudou o desenho antes de recusar"
    );
    assert_eq!(host.doc.entities().count(), entidades_antes);
    assert!(!host.erros.is_empty(), "não deu erro");
}

#[test]
fn solido_sumido_recusa_antes_de_mudar() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    host.remove_entity(h);
    let sequencia_antes = host.sequencia.clone();
    let entidades_antes = host.doc.entities().count();
    executar(&mut host, "TESTE", &pedido);
    // O que roda antes do grupo é só a conferência do concreto (`atualizar_mudados` anota que o sólido saiu); nenhuma
    // entidade entra ou sai do desenho.
    let depois = &host.sequencia[sequencia_antes.len()..];
    assert!(
        !depois.iter().any(|s| s == "add" || s == "remove"),
        "mudou entidades antes de recusar: {depois:?}"
    );
    assert_eq!(host.doc.entities().count(), entidades_antes);
    assert!(
        host.erros.iter().any(|e| e.contains("saiu do desenho")),
        "{:?}",
        host.erros
    );
}

#[test]
fn falha_no_meio_manda_desfazer_com_u() {
    // Depois de algumas entidades criadas, o desenho recusa: a mensagem diz como voltar.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    host.recusa_a_partir_de = Some(2);
    let feito = executar(&mut host, "TESTE", &pedido);
    assert_eq!(feito, Feito::PelaMetade);
    assert!(
        host.erros
            .iter()
            .any(|e| e.contains("desfaça com U para voltar")),
        "{:?}",
        host.erros
    );
}

#[test]
fn apagar_nao_toca_na_prancha_de_armacao_de_mesmo_nome() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    host.table_operation(TableOperation::LayoutCreate {
        name: "TRS-ARM-P1-01".into(),
    })
    .expect("layout de armação");
    let bloco = host
        .document()
        .objects
        .values()
        .find_map(|o| match o {
            ObjectType::Layout(l) if l.name == "TRS-ARM-P1-01" => Some(l.block_record),
            _ => None,
        })
        .expect("bloco da armação");
    let mut linha = EntityType::Line(Line::from_points(
        ocs_plugin_api::host::document::types::Vector3::new(0.0, 0.0, 0.0),
        ocs_plugin_api::host::document::types::Vector3::new(1.0, 0.0, 0.0),
    ));
    linha.common_mut().layer = "ARM_CORTE_BARRAS".into();
    linha.common_mut().owner_handle = bloco;
    let handle = host.add_entity(linha);
    assert!(host.write_record(handle, carimbo(&ARMADURA, false, "P1", &["x".to_owned()])));
    apagar(&mut host, "TESTE", "P1");
    assert!(
        host.document()
            .objects
            .values()
            .any(|o| matches!(o, ObjectType::Layout(l) if l.name == "TRS-ARM-P1-01")),
        "o layout da armação sumiu"
    );
    assert!(
        host.doc.get_entity(handle).is_some(),
        "a entidade da armação sumiu"
    );
}

#[test]
fn nova_prancha_tem_um_layout_com_cotas_com_estilo_texto_e_posicao() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let layouts = host
        .document()
        .objects
        .values()
        .filter(|o| matches!(o, ObjectType::Layout(l) if l.name.starts_with("TRS-FOR-P1-")))
        .count();
    assert_eq!(layouts, 1);
    // O cubo de 1 m a 1:50 cabe em A3 (a tomada, em A1, é provada no CAD).
    assert!(
        host.infos.iter().any(|m| m.contains("A3")),
        "{:?}",
        host.infos
    );
    let mut cotas = 0;
    for e in host.doc.entities() {
        if let EntityType::Dimension(d) = e {
            let base = d.base();
            assert!(
                base.style_name.starts_with("TRS-FOR-"),
                "{}",
                base.style_name
            );
            assert!(
                base.user_text.as_deref().is_some_and(|t| !t.is_empty()),
                "sem texto"
            );
            assert!(base.text_user_positioned, "posição do texto não imposta");
            cotas += 1;
        }
    }
    assert!(cotas > 0, "nenhuma cota");
}

#[test]
fn dois_desenhos_nunca_se_tocam_no_modelo() {
    // Verificador: a caixa no modelo de cada desenho (pelo id do carimbo) não encosta na de outro.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let mut caixas: BTreeMap<String, [f64; 4]> = BTreeMap::new();
    for e in host.doc.entities() {
        let camada = e.common().layer.clone();
        if !camada.starts_with("FOR_") || camada == "FOR_JANELA" {
            continue;
        }
        let id = e
            .common()
            .extended_data
            .records()
            .iter()
            .filter(|r| r.application_name == "TRSUL_CIVIL")
            .find_map(|r| match r.values.get(3) {
                Some(XDataValue::String(s)) => Some(s.clone()),
                _ => None,
            });
        let Some(id) = id else { continue };
        if id == "papel" {
            continue;
        }
        for p in pontos_no_modelo(e) {
            let c = caixas.entry(id.clone()).or_insert([p[0], p[1], p[0], p[1]]);
            c[0] = c[0].min(p[0]);
            c[1] = c[1].min(p[1]);
            c[2] = c[2].max(p[0]);
            c[3] = c[3].max(p[1]);
        }
    }
    assert_eq!(caixas.len(), 5, "{:?}", caixas.keys().collect::<Vec<_>>());
    let nomes: Vec<&String> = caixas.keys().collect();
    for (i, a) in nomes.iter().enumerate() {
        for b in nomes.iter().skip(i + 1) {
            let (ca, cb) = (caixas[*a], caixas[*b]);
            let separados = ca[2] < cb[0] || cb[2] < ca[0] || ca[3] < cb[1] || cb[3] < ca[1];
            assert!(separados, "{a} e {b} se tocam: {ca:?} e {cb:?}");
        }
    }
}

#[test]
fn corte_novo_clicado_na_posicao_de_agora_nao_e_movido_de_novo() {
    // A armadilha da peça movida: a prancha gravada tem a marca de antes (girada 30° e andada 5 m). A edição leva os
    // cortes para a posição de agora (`trazer_para_agora`). Um corte novo, clicado já na posição de agora, não pode
    // ser levado de novo: `planejar` vê `NoLugar`, não mexe em nada e não dá informe.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let (_, pronta) = forma_da_peca(&mut host, "B1").expect("peça");
    let mut prancha = pedido.prancha.clone();
    prancha.marca = marca_de_antes(&pronta.peca.marca(), 30.0, [5.0, 0.0, 0.0]);
    let movimentada = trazer_para_agora(&pronta.peca, &mut prancha);
    assert!(movimentada.marca_nova, "{:?}", movimentada.avisos);
    // Corte novo, clicado em (0,5; 0) → (0,5; 1): a linha x = 0,5 na posição de agora.
    let r = pronta.peca.referencial();
    let novo = crate::forma_prancha_janela::corte_vertical(
        [0.5, 0.0, 0.0],
        [0.5, 1.0, 0.0],
        [r.e0, r.e1],
        &pronta.forma.malha.vertices,
    )
    .expect("corte novo passa pela peça");
    prancha.cortes.push(CorteGravadoForma {
        letra: letra_do_indice(prancha.cortes.len()),
        olhar: novo.olhar,
        plano: novo.plano,
    });
    let total = prancha.cortes.len();
    let refazer = pedido_refazer(prancha);
    let plano = planejar(&mut host, &refazer, &pronta).expect("plano");
    assert!(
        plano.informes.is_empty(),
        "o corte de agora não pode ser movido de novo: {:?}",
        plano.informes
    );
    assert_eq!(plano.prancha.cortes.len(), total);
    let no_plano = plano.prancha.cortes.last().expect("corte novo");
    assert!(
        (no_plano.plano - novo.plano).abs() < 1e-9,
        "{}",
        no_plano.plano
    );
    for k in 0..3 {
        assert!((no_plano.olhar[k] - novo.olhar[k]).abs() < 1e-9);
    }
}

// ---- Revisão da B2 ----

/// Centro no Model do que a janela `id` da prancha `nome` mostra.
fn alvo_da_janela(host: &FakeHost, nome: &str, id: &str) -> [f64; 2] {
    host.doc
        .entities()
        .find_map(|e| match e {
            EntityType::Viewport(vp) => {
                let r = host.read_record(e.common().handle, "TRSUL_CIVIL")?;
                let texto = |k: usize| match r.values.get(k) {
                    Some(XDataValue::String(s)) => s.as_str(),
                    _ => "",
                };
                (texto(2) == nome && texto(3) == id).then_some([vp.view_target.x, vp.view_target.y])
            }
            _ => None,
        })
        .expect("janela")
}

/// Inserção gravada da prancha `nome`.
fn insercao_gravada(host: &FakeHost, nome: &str) -> [f64; 2] {
    ler_registro_forma(host)
        .expect("registro")
        .pranchas
        .iter()
        .find(|p| p.nome == nome)
        .and_then(|p| p.insercao)
        .expect("inserção")
}

/// Regrava a inserção da prancha `nome`.
fn grava_insercao(host: &mut FakeHost, nome: &str, insercao: [f64; 2]) {
    let mut registro = ler_registro_forma(host).expect("registro");
    for p in registro.pranchas.iter_mut().filter(|p| p.nome == nome) {
        p.insercao = Some(insercao);
    }
    gravar_registro_forma(host, &registro).expect("grava");
}

/// Linha do usuário, sem carimbo, no Model.
fn linha_do_usuario(host: &mut FakeHost, a: [f64; 2], b: [f64; 2]) -> Handle {
    host.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(a[0], a[1], 0.0),
        Vector3::new(b[0], b[1], 0.0),
    )))
}

const AVISO_LUGAR: &str = "não cabia mais no lugar dela no Model";

#[test]
fn refazer_sem_nada_no_lugar_nao_anda() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let outra = pedido_novo(&mut host, h, "P2");
    executar(&mut host, "TESTE", &outra);
    let antes = insercao_gravada(&host, "P1");
    refazer(&mut host, "TESTE", "P1", false);
    assert_eq!(insercao_gravada(&host, "P1"), antes);
    assert!(!host.infos.iter().any(|m| m.contains(AVISO_LUGAR)));
}

#[test]
fn refazer_com_o_solido_no_lugar_vai_para_o_canto_livre_e_avisa() {
    // A peça foi parar embaixo da planta: a janela mostraria o sólido 3D no PDF.
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let (ins, alvo) = (
        insercao_gravada(&host, "P1"),
        alvo_da_janela(&host, "P1", "planta"),
    );
    // O cubo vai de (0; 0) a (1; 1): o centro da planta cai no meio dele.
    let ruim = [ins[0] - alvo[0] + 0.5, ins[1] - alvo[1] + 0.5];
    grava_insercao(&mut host, "P1", ruim);
    refazer(&mut host, "TESTE", "P1", false);
    let nova = insercao_gravada(&host, "P1");
    assert!(nova[0] >= 3.0, "à direita do cubo, com 2 m: {nova:?}");
    assert!(
        host.infos.iter().any(|m| m.contains(AVISO_LUGAR)),
        "{:?}",
        host.infos
    );
}

#[test]
fn refazer_em_cima_de_outra_prancha_vai_para_o_canto_livre() {
    let (mut host, h) = host_com_peca();
    for nome in ["P1", "P2"] {
        let pedido = pedido_novo(&mut host, h, nome);
        executar(&mut host, "TESTE", &pedido);
    }
    let da_p2 = insercao_gravada(&host, "P2");
    grava_insercao(&mut host, "P1", da_p2);
    refazer(&mut host, "TESTE", "P1", false);
    let nova = insercao_gravada(&host, "P1");
    assert!(nova[0] > da_p2[0] + 2.0, "{nova:?} contra {da_p2:?}");
    assert_eq!(insercao_gravada(&host, "P2"), da_p2, "a P2 não anda");
    assert!(host.infos.iter().any(|m| m.contains(AVISO_LUGAR)));
}

#[test]
fn anotacao_do_usuario_no_desenho_nao_tira_a_prancha_do_lugar() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let ins = insercao_gravada(&host, "P1");
    let [x, y] = alvo_da_janela(&host, "P1", "planta");
    let linha = linha_do_usuario(&mut host, [x, y], [x + 0.2, y + 0.1]);
    refazer(&mut host, "TESTE", "P1", false);
    assert_eq!(insercao_gravada(&host, "P1"), ins);
    assert!(host.doc.get_entity(linha).is_some());
    assert!(!host.infos.iter().any(|m| m.contains(AVISO_LUGAR)));
}

#[test]
fn prancha_que_cresce_sobre_desenho_do_usuario_vai_para_o_canto_livre() {
    // A linha está fora da área da prancha a 1:50 e cai na janela da frontal a 1:100.
    let (mut host, h) = host_com_peca();
    let mut pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let ins = insercao_gravada(&host, "P1");
    let (mut espelho, h2) = host_com_peca();
    let mut grande = pedido_novo(&mut espelho, h2, "P1");
    grande.prancha.escala = Some(100.0);
    executar(&mut espelho, "TESTE", &grande);
    assert_eq!(insercao_gravada(&espelho, "P1"), ins);
    // A janela mais alta da folha a 1:100.
    let [x, y] = ["planta", "frontal", "lateral", "corte:A", "corte:B"]
        .iter()
        .filter_map(|id| {
            espelho.doc.entities().find_map(|e| match e {
                EntityType::Viewport(vp)
                    if espelho
                        .read_record(e.common().handle, "TRSUL_CIVIL")
                        .is_some_and(
                            |r| matches!(r.values.get(3), Some(XDataValue::String(s)) if s == id),
                        ) =>
                {
                    Some([vp.view_target.x, vp.view_target.y])
                }
                _ => None,
            })
        })
        .max_by(|a, b| a[1].total_cmp(&b[1]))
        .expect("janela");
    let topo = host
        .doc
        .entities()
        .filter(|e| e.common().layer.starts_with("FOR_"))
        .filter(|e| !matches!(e, EntityType::Viewport(_)))
        .filter(|e| {
            host.read_record(e.common().handle, "TRSUL_CIVIL")
                .is_some_and(
                    |r| !matches!(r.values.get(3), Some(XDataValue::String(s)) if s == "papel"),
                )
        })
        .flat_map(pontos_no_modelo)
        .fold(f64::MIN, |m, p| m.max(p[1]));
    assert!(y > topo + 0.5, "a linha tem de cair fora da área antiga");
    linha_do_usuario(&mut host, [x, y], [x + 0.2, y + 0.1]);
    pedido.prancha = ler_registro_forma(&host).expect("registro").pranchas[0].clone();
    pedido.prancha.escala = Some(100.0);
    pedido.nova = false;
    executar(&mut host, "TESTE", &pedido);
    assert!(insercao_gravada(&host, "P1")[0] > ins[0]);
    assert!(host.infos.iter().any(|m| m.contains(AVISO_LUGAR)));
}

#[test]
fn caixas_que_so_encostam_nao_se_cobrem() {
    let a = [0.0, 0.0, 2.0, 1.0];
    assert!(caixas_se_cobrem(a, [1.0, 0.5, 3.0, 3.0]));
    for fora in [
        [2.0, 0.0, 3.0, 1.0],
        [-1.0, 0.0, 0.0, 1.0],
        [0.0, 1.0, 2.0, 2.0],
        [0.0, -1.0, 2.0, 0.0],
    ] {
        assert!(!caixas_se_cobrem(a, fora), "{fora:?}");
        assert!(!caixas_se_cobrem(fora, a), "{fora:?}");
    }
}

#[test]
fn janelas_no_modelo_sao_as_dos_viewports() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    let (_, pronta) = forma_da_peca(&mut host, "B1").expect("peça");
    let plano = planejar(&mut host, &pedido, &pronta).expect("plano");
    let caixas = janelas_no_modelo(&plano.folha, plano.prancha.insercao.expect("inserção"));
    executar(&mut host, "TESTE", &pedido);
    let janelas: Vec<[f64; 4]> = host
        .doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Viewport(vp) if e.common().layer == "FOR_JANELA" => {
                let (mx, my) = (
                    vp.view_height * vp.width / vp.height / 2.0,
                    vp.view_height / 2.0,
                );
                let c = [vp.view_target.x, vp.view_target.y];
                Some([c[0] - mx, c[1] - my, c[0] + mx, c[1] + my])
            }
            _ => None,
        })
        .collect();
    assert_eq!(caixas.len(), janelas.len());
    for (a, b) in caixas.iter().zip(&janelas) {
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() < 1e-9, "{a:?} contra {b:?}");
        }
    }
}

#[test]
fn copia_dentro_de_bloco_do_usuario_fica_ao_refazer_e_ao_apagar() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let mut bloco = ocs_plugin_api::host::document::BlockRecord::new("MEUBLOCO");
    let dono = host.doc.allocate_handle();
    bloco.handle = dono;
    host.doc.block_records.add(bloco).expect("bloco");
    let mut linha = EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
    ));
    linha.common_mut().layer = "FOR_VISIVEL".into();
    linha.common_mut().owner_handle = dono;
    let copia = host.add_entity(linha);
    assert!(host.write_record(copia, carimbo(&FORMA, false, "P1", &["planta".to_owned()])));
    refazer(&mut host, "TESTE", "P1", false);
    assert!(
        host.doc.get_entity(copia).is_some(),
        "refazer esvaziou o bloco"
    );
    apagar(&mut host, "TESTE", "P1");
    assert!(
        host.doc.get_entity(copia).is_some(),
        "apagar esvaziou o bloco"
    );
}

#[test]
fn camada_do_selo_travada_recusa_antes_de_mudar_ao_refazer_e_ao_apagar() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let mut travada = ocs_plugin_api::host::document::Layer::new("Selo Amarelo");
    travada.flags.locked = true;
    host.doc.layers.add_or_replace(travada);
    let antes = host.doc.entities().count();
    let grupos = host.sequencia.iter().filter(|s| *s == "remove").count();
    refazer(&mut host, "TESTE", "P1", false);
    apagar(&mut host, "TESTE", "P1");
    let recusas = host
        .erros
        .iter()
        .filter(|e| e.contains("camada SELO AMARELO travada"))
        .count();
    assert_eq!(recusas, 2, "{:?}", host.erros);
    assert_eq!(host.doc.entities().count(), antes);
    assert_eq!(
        host.sequencia.iter().filter(|s| *s == "remove").count(),
        grupos
    );
}

#[test]
fn editar_com_o_nome_em_outra_caixa_nao_duplica_a_prancha() {
    let (mut host, h) = host_com_peca();
    let mut pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    let antes = entidades_for(&host);
    pedido.nova = false;
    pedido.prancha = ler_registro_forma(&host).expect("registro").pranchas[0].clone();
    pedido.prancha.nome = "p1".into();
    executar(&mut host, "TESTE", &pedido);
    assert_eq!(entidades_for(&host), antes);
    let registro = ler_registro_forma(&host).expect("registro");
    assert_eq!(registro.pranchas.len(), 1);
    assert_eq!(registro.pranchas[0].nome, "P1");
}

#[test]
fn nome_que_da_as_mesmas_folhas_diz_qual_prancha_existe() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "Fôrma Ação 1");
    executar(&mut host, "TESTE", &pedido);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let outra = pedido_novo(&mut host, h, "FORMA ACAO 1");
    executar(&mut host, "TESTE", &outra);
    assert!(
        host.erros
            .iter()
            .any(|e| e.contains("já existe a prancha Fôrma Ação 1")),
        "{:?}",
        host.erros
    );
}

#[test]
fn desenho_em_milimetros_avisa_e_o_erro_da_folha_diz_a_unidade() {
    let (mut host, h) = host_com_peca();
    host.insunits = Some(4.0);
    let mut pedido = pedido_novo(&mut host, h, "P1");
    pedido.prancha.formato = Some(FormatoFolha::A3);
    pedido.prancha.escala = Some(0.5);
    executar(&mut host, "TESTE", &pedido);
    assert!(
        host.erros
            .iter()
            .any(|e| e.contains("a folha não sai") && e.contains("milímetros")),
        "{:?}",
        host.erros
    );
    pedido.prancha.formato = None;
    pedido.prancha.escala = None;
    executar(&mut host, "TESTE", &pedido);
    assert!(
        host.infos
            .iter()
            .any(|m| m.starts_with("aviso: o desenho está em milímetros")),
        "{:?}",
        host.infos
    );
}

#[test]
fn solido_dentro_de_bloco_e_recusado() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    let mut bloco = ocs_plugin_api::host::document::BlockRecord::new("CAIXA");
    let dono = host.doc.allocate_handle();
    bloco.handle = dono;
    host.doc.block_records.add(bloco).expect("bloco");
    host.doc
        .get_entity_mut(h)
        .expect("sólido")
        .common_mut()
        .owner_handle = dono;
    executar(&mut host, "TESTE", &pedido);
    assert!(
        host.erros.iter().any(|e| e.contains("dentro de bloco")),
        "{:?}",
        host.erros
    );
    assert_eq!(entidades_for(&host), 0);
    let r = sugestao(&mut host, h);
    assert!(
        r.as_ref()
            .err()
            .is_some_and(|m| m.contains("dentro de bloco")),
        "{:?}",
        r.err()
    );
}

#[test]
fn camada_congelada_ou_desligada_sai_com_aviso() {
    let (mut host, h) = host_com_peca();
    let pedido = pedido_novo(&mut host, h, "P1");
    executar(&mut host, "TESTE", &pedido);
    assert!(!host.infos.iter().any(|m| m.contains("congelada")));
    let mut congelada = ocs_plugin_api::host::document::Layer::new("FOR_CORTE");
    congelada.flags.frozen = true;
    host.doc.layers.add_or_replace(congelada);
    let mut desligada = ocs_plugin_api::host::document::Layer::new("Margem Verde");
    desligada.flags.off = true;
    host.doc.layers.add_or_replace(desligada);
    // A camada das janelas não plota: desligada, nada muda no papel.
    let mut janela = ocs_plugin_api::host::document::Layer::new("FOR_JANELA");
    janela.flags.off = true;
    host.doc.layers.add_or_replace(janela);
    refazer(&mut host, "TESTE", "P1", false);
    assert!(
        host.infos
            .iter()
            .any(|m| m.ends_with("não aparece na folha nem no PDF: FOR_CORTE, MARGEM VERDE")),
        "{:?}",
        host.infos
    );
}

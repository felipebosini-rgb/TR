//! Testes dos avisos de detalhamento do `TRS_ARMAR` (Parte 1B): posições dos estribos, geometria em UTM e as linhas de
//! mensagem. Os números dos casos de peça (zonas, limites, avisos por tipo) estão nos testes de `armar/testes.rs` e
//! `armar_varias/testes.rs`, que passam pelo comando de verdade.

use aco_lista::avisos::{Aviso, CodigoAviso, maior_vao_cm};
use aco_lista::peca::{ConjuntoDaPeca, PedidoPrisma, PoseDoPrisma, Prisma};
use aco_lista::peca_malha::armar_laje;
use civil_bim::{ElementoBim, MaterialConcreto};

use super::*;
use crate::armar_peca;
use crate::conjunto_janela::CampoJanela;

/// Pilar P1 de 0,30 × 0,40 × 3,00 m, na base dada e com a rotação dada.
fn pilar(base: [f64; 3], rotacao_rad: f64) -> ElementoBim {
    ElementoBim::PilarRetangular {
        id: "P1".to_owned(),
        pavimento: "Térreo".to_owned(),
        base,
        largura: 0.30,
        profundidade: 0.40,
        altura: 3.00,
        rotacao_rad,
        material: MaterialConcreto::padrao(),
    }
}

/// Viga de 0,20 × 0,50 m ao longo de `inicio → fim`.
fn viga(inicio: [f64; 3], fim: [f64; 3]) -> ElementoBim {
    ElementoBim::VigaRetangular {
        id: "V1".to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio,
        fim,
        largura: 0.20,
        altura: 0.50,
        material: MaterialConcreto::padrao(),
    }
}

/// Laje de 5 × 4 m com 20 cm de espessura.
fn laje_da_peca_5_por_4() -> ElementoBim {
    ElementoBim::LajeMacica {
        id: "L1".to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]],
        cota_topo: 10.0,
        espessura: 0.20,
        material: MaterialConcreto::padrao(),
    }
}

/// Índice de uma bitola na lista da janela.
fn indice(bitola: Bitola) -> usize {
    Bitola::TODAS
        .iter()
        .position(|b| *b == bitola)
        .expect("bitola")
}

/// Texto de um campo da janela.
fn t(texto: &str) -> CampoJanela {
    CampoJanela::Texto(texto.to_owned())
}

/// Campos padrão de um tipo, com os pares dados por cima (os ids que não existem não entram).
fn campos_com(
    padrao: Vec<(String, CampoJanela)>,
    pares: &[(&str, CampoJanela)],
) -> Vec<(String, CampoJanela)> {
    let mut campos = padrao;
    for (id, valor) in pares {
        if let Some(campo) = campos.iter_mut().find(|(chave, _)| chave == id) {
            campo.1 = valor.clone();
        }
    }
    campos
}

/// Conjuntos do pilar P1 (pose e prisma do elemento) com os campos da janela dados.
fn conjuntos_do_pilar(
    elemento: &ElementoBim,
    campos: &[(String, CampoJanela)],
) -> (Prisma, PoseDoPrisma, Vec<ConjuntoDaPeca>) {
    let (prisma, pose) = armar_peca::prisma_do_pilar(elemento).expect("pilar");
    let pedido = armar_peca::pedido_pilar(&armar_peca::mapa_de_campos(campos)).expect("pedido");
    let conjuntos =
        armar_peca::conta_do_prisma(TipoArmacao::Pilar, &prisma, &pose, &pedido).expect("conta");
    (prisma, pose, conjuntos)
}

/// Os campos padrão do pilar com a zona de estribo dada nos dois lados (30 cm fora das zonas).
fn campos_zonas(comprimento: &str) -> Vec<(String, CampoJanela)> {
    campos_com(
        armar_peca::padroes_da_tabela(&armar_peca::campos_do_pilar()),
        &[
            ("estribo_esp", t("30")),
            ("zona_ini_comp", t(comprimento)),
            ("zona_fim_comp", t(comprimento)),
        ],
    )
}

#[test]
fn vao_entre_zonas_e_o_real() {
    // Vão medido entre estribos vizinhos, e não o passo digitado: 135 cm de zona dão 23,37; 120 cm dão 26,685.
    for (comprimento, esperado) in [("135", 23.37), ("120", 26.685)] {
        let (_, pose, conjuntos) =
            conjuntos_do_pilar(&pilar([0.0; 3], 0.0), &campos_zonas(comprimento));
        let vao = maior_vao_cm(&posicoes_dos_estribos(&pose, &conjuntos));
        assert!(
            (vao - esperado).abs() <= 0.001,
            "zona {comprimento}: vão {vao}, esperado {esperado}"
        );
    }
}

#[test]
fn posicoes_so_dos_estribos_e_nao_de_outros_papeis() {
    // A lista é só de estribos: um pilar com barras e estribos tem mais conjuntos que posições de estribo.
    let (_, pose, conjuntos) = conjuntos_do_pilar(&pilar([0.0; 3], 0.0), &campos_zonas("135"));
    let posicoes = posicoes_dos_estribos(&pose, &conjuntos);
    let barras: u32 = conjuntos.iter().map(|c| c.novo.distribuicao.n).sum();
    assert!(conjuntos.len() > 1, "o pilar tem mais de um conjunto");
    assert!(!posicoes.is_empty());
    assert!(
        posicoes.len() < barras as usize,
        "{} posições de {barras} barras",
        posicoes.len()
    );
}

#[test]
fn posicoes_giradas_em_utm() {
    // O pilar sem giro na origem e o girado 0,5 rad em coordenadas UTM dão a mesma lista de posições.
    let campos = campos_zonas("135");
    let (_, pose0, c0) = conjuntos_do_pilar(&pilar([0.0; 3], 0.0), &campos);
    let (_, pose1, c1) =
        conjuntos_do_pilar(&pilar([687123.456, 8154321.987, 812.345], 0.5), &campos);
    let p0 = posicoes_dos_estribos(&pose0, &c0);
    let p1 = posicoes_dos_estribos(&pose1, &c1);
    assert!(!p0.is_empty());
    assert_eq!(p0.len(), p1.len());
    for (a, b) in p0.iter().zip(&p1) {
        assert!((a - b).abs() <= 0.001, "{a} e {b}");
    }
}

#[test]
fn posicoes_da_viga_inclinada_em_utm_iguais_as_de_mais_x() {
    // Viga de 5 m em +X, e em UTM na horizontal girada e com 3 m de desnível: o maior vão entre estribos é o mesmo.
    let padrao = armar_peca::padroes_da_tabela(&armar_peca::campos_da_viga());
    let campos = campos_com(padrao, &[("estribo_esp", t("30"))]);
    let vao = |elemento: &ElementoBim| {
        let (prisma, pose) = armar_peca::prisma_da_viga(elemento)
            .expect("viga")
            .expect("eixo");
        let pedido = armar_peca::pedido_viga(&armar_peca::mapa_de_campos(&campos)).expect("pedido");
        let conjuntos =
            armar_peca::conta_do_prisma(TipoArmacao::Viga, &prisma, &pose, &pedido).expect("conta");
        maior_vao_cm(&posicoes_dos_estribos(&pose, &conjuntos))
    };
    let em_x = viga([0.0; 3], [5.0, 0.0, 0.0]);
    let a = vao(&em_x);
    assert!(a > 0.0, "a viga tem estribos");
    let inicio = [687123.456, 8154321.987, 812.345];
    for desloca in [[3.0, 4.0, 0.0], [4.0, 0.0, 3.0], [2.4, 3.2, -3.0]] {
        let fim = [
            inicio[0] + desloca[0],
            inicio[1] + desloca[1],
            inicio[2] + desloca[2],
        ];
        let b = vao(&viga(inicio, fim));
        assert!((a - b).abs() <= 0.001, "{desloca:?}: {a} e {b}");
    }
}

#[test]
fn vaos_do_limite_exato_em_utm() {
    // As três alturas do teste `n08` de `armar`: 15,00 e 15,01 cm ficam dentro da folga do aviso; 15,1 cm, fora.
    for (altura, esp, esperado) in [
        (3.0663, "15", 15.00),
        (3.0683, "15,2", 15.01),
        (3.0863, "15,2", 15.10),
    ] {
        let mut elemento = pilar([687123.456, 8154321.987, 812.345], 0.5);
        if let ElementoBim::PilarRetangular { altura: h, .. } = &mut elemento {
            *h = altura;
        }
        let campos = campos_com(
            armar_peca::padroes_da_tabela(&armar_peca::campos_do_pilar()),
            &[("estribo_esp", t(esp))],
        );
        let (_, pose, conjuntos) = conjuntos_do_pilar(&elemento, &campos);
        let vao = maior_vao_cm(&posicoes_dos_estribos(&pose, &conjuntos));
        assert!((vao - esperado).abs() <= 0.001, "{altura}: {vao}");
    }
}

#[test]
fn camada_de_fora_da_laje_pode_ser_a_direcao_2() {
    // Cobrimento 1 cm, Ø8 na direção 1 e Ø16 na 2. Por fora, a Ø16 só tem 1 cm de concreto (menos que 1,6); por dentro,
    // tem 1 + 0,8 cm. A janela põe sempre a direção 1 por fora; o pedido da biblioteca pode trocar.
    let laje = laje_da_peca_5_por_4();
    let (laje, plano) = armar_peca::laje_da_peca(&laje).expect("laje");
    let campos = campos_com(
        armar_peca::padroes_da_tabela(&armar_peca::campos_da_laje()),
        &[
            ("cobrimento", t("1")),
            ("inf_bitola1", CampoJanela::Indice(indice(Bitola::D8))),
            ("inf_bitola2", CampoJanela::Indice(indice(Bitola::D16))),
            ("sup", CampoJanela::Indice(1)),
        ],
    );
    let mut pedido = armar_peca::pedido_laje(&armar_peca::mapa_de_campos(&campos)).expect("pedido");
    let codigos = |pedido: &PedidoLaje| -> Vec<CodigoAviso> {
        let peca = armar_laje(&laje, pedido, &plano).expect("laje armada");
        da_laje(laje.espessura_cm, pedido, &peca)
            .iter()
            .map(|a| a.codigo)
            .collect()
    };
    assert_eq!(codigos(&pedido), Vec::<CodigoAviso>::new());
    pedido
        .face_do_contorno
        .as_mut()
        .expect("face de baixo")
        .externa_e_a_2 = true;
    assert_eq!(codigos(&pedido), [CodigoAviso::CobrimentoBarra]);
}

#[test]
fn sem_estribo_nao_ha_posicao() {
    // Degenerado: sem conjunto algum, não há posição nenhuma e o vão é zero.
    let (_, pose, _) = conjuntos_do_pilar(&pilar([0.0; 3], 0.0), &campos_zonas("135"));
    assert!(posicoes_dos_estribos(&pose, &[]).is_empty());
    assert_eq!(maior_vao_cm(&posicoes_dos_estribos(&pose, &[])), 0.0);
}

#[test]
fn pilar_sem_fileira_inferior_nao_tem_aviso() {
    // Degenerado: sem barra longitudinal na fileira inferior, `do_pilar` não tem o que conferir.
    let (prisma, pose) = armar_peca::prisma_do_pilar(&pilar([0.0; 3], 0.0)).expect("pilar");
    let mut pedido: PedidoPrisma =
        armar_peca::pedido_pilar(&armar_peca::mapa_de_campos(&campos_zonas("135")))
            .expect("pedido");
    pedido.inferior = None;
    let avisos = do_pilar(&prisma, &pose, &pedido, &[], 19.0, Apoio::default());
    assert!(avisos.is_empty());
}

#[test]
fn linhas_de_uma_no_e_na() {
    // «no» para pilar e muro, «na» para os outros; uma linha por aviso, e a frase final no fim.
    let aviso = Aviso {
        codigo: CodigoAviso::PilarEstriboPasso,
        valor: 20.0,
        limite: 15.0,
    };
    for (tipo, artigo) in [
        (TipoArmacao::Pilar, "no"),
        (TipoArmacao::Muro, "no"),
        (TipoArmacao::Viga, "na"),
        (TipoArmacao::Laje, "na"),
        (TipoArmacao::Sapata, "na"),
        (TipoArmacao::Parede, "na"),
    ] {
        let linhas = linhas_de_uma(tipo, tipo.texto(), "X1", &[aviso]);
        assert_eq!(linhas.len(), 2, "{tipo:?}: {linhas:?}");
        let prefixo = format!("TRS_ARMAR: aviso {artigo} {} X1: ", tipo.texto());
        assert!(linhas[0].starts_with(&prefixo), "{tipo:?}: {}", linhas[0]);
        assert_eq!(linhas[1], FRASE_FINAL);
    }
}

#[test]
fn linhas_sem_aviso_sao_vazias() {
    // Degenerado: sem aviso, nenhuma linha (nem a frase final).
    assert!(linhas_de_uma(TipoArmacao::Pilar, "pilar", "P1", &[]).is_empty());
}

#[test]
fn frase_final_e_a_do_contrato() {
    assert_eq!(
        FRASE_FINAL,
        "TRS_ARMAR: os avisos não substituem o dimensionamento"
    );
}

#[test]
fn posicoes_do_estribo_somam_o_inicio_da_primeira_barra() {
    // Pilar de 0,30 × 0,40 na origem, cobrimento 3 cm e estribo Ø6,3: o 1º estribo fica a 3 cm + metade de Ø6,3 da face.
    let (_, pose, conjuntos) = conjuntos_do_pilar(&pilar([0.0; 3], 0.0), &campos_zonas("135"));
    let estribo = conjuntos
        .iter()
        .find(|c| {
            matches!(
                c.papel,
                PapelNaPeca::EstriboInicio | PapelNaPeca::EstriboMeio | PapelNaPeca::EstriboFim
            )
        })
        .expect("estribo")
        .clone();
    let antes = posicoes_dos_estribos(&pose, std::slice::from_ref(&estribo));
    assert!((antes[0] - 3.315).abs() <= 0.001, "{antes:?}");
    let mut deslocado = estribo.clone();
    deslocado.novo.distribuicao.inicio_cm += 5.0;
    let depois = posicoes_dos_estribos(&pose, std::slice::from_ref(&deslocado));
    assert_eq!(antes.len(), depois.len());
    for (a, b) in antes.iter().zip(&depois) {
        assert!((b - a - 5.0).abs() <= 1e-9, "{a} e {b}");
    }
}

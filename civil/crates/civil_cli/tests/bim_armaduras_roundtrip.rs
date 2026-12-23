//! Teste de roundtrip IFC4/IFC2X3 entre `civil_bim` e `aco_lista`.

use aco_catalogo::{Aco, Bitola};
use aco_lista::ler_ifc_armaduras;
use civil_bim::{
    AcoTipoBim, BarraBim, ElementoBim, MaterialConcreto, ProjetoBim, VersaoIfc,
    exportar_ifc_com_armaduras, resumir_projeto_com_armaduras,
};

fn projeto_exemplo() -> ProjetoBim {
    ProjetoBim {
        nome: "PCH Teste Armaduras".to_owned(),
        autor: "TRSul".to_owned(),
        organizacao: "TRSul Engenharia".to_owned(),
        elementos: vec![
            ElementoBim::PilarRetangular {
                id: "P1".to_owned(),
                pavimento: "Casa de Força".to_owned(),
                base: [0.0, 0.0, 0.0],
                largura: 0.40,
                profundidade: 0.50,
                altura: 4.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
            ElementoBim::VigaRetangular {
                id: "V1".to_owned(),
                pavimento: "Casa de Força".to_owned(),
                inicio: [0.0, 0.0, 4.0],
                fim: [5.0, 0.0, 4.0],
                largura: 0.30,
                altura: 0.60,
                material: MaterialConcreto::padrao(),
            },
        ],
    }
}

fn barras_exemplo() -> Vec<BarraBim> {
    let b1_peso = Bitola::D12_5.massa_nominal_kg_m() * (420.0 / 100.0) * 8.0;
    let b2_peso = Bitola::D10.massa_nominal_kg_m() * (520.0 / 100.0) * 6.0;
    let b3_peso = Bitola::D5.massa_nominal_kg_m() * (140.0 / 100.0) * 25.0;
    vec![
        BarraBim {
            id_elemento_bim: "P1".to_owned(),
            posicao: "N1".to_owned(),
            aco_tipo: AcoTipoBim::Ca50,
            bitola_mm: 12.5,
            quantidade: 8,
            comprimento_cm: 420.0,
            peso_kg: b1_peso,
            espacamento_cm: None,
            eixos: Vec::new(),
        },
        BarraBim {
            id_elemento_bim: "V1".to_owned(),
            posicao: "N2".to_owned(),
            aco_tipo: AcoTipoBim::Ca50,
            bitola_mm: 10.0,
            quantidade: 6,
            comprimento_cm: 520.0,
            peso_kg: b2_peso,
            espacamento_cm: None,
            eixos: Vec::new(),
        },
        BarraBim {
            id_elemento_bim: String::new(), // não vinculada -> vai para IFCBUILDINGSTOREY
            posicao: "N3".to_owned(),
            aco_tipo: AcoTipoBim::Ca60,
            bitola_mm: 5.0,
            quantidade: 25,
            comprimento_cm: 140.0,
            peso_kg: b3_peso,
            espacamento_cm: Some(15.0),
            eixos: Vec::new(),
        },
    ]
}

#[test]
fn roundtrip_ifc_com_armaduras_ifc4_e_ifc2x3() {
    let projeto = projeto_exemplo();
    let barras = barras_exemplo();
    let resumo_bim = resumir_projeto_com_armaduras(&projeto, &barras).expect("resumo BIM válido");

    for versao in [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3] {
        let ifc = exportar_ifc_com_armaduras(&projeto, &barras, versao).expect("exportação IFC");

        assert!(ifc.contains("IFCREINFORCINGBAR"));
        assert!(ifc.matches("IFCRELAGGREGATES(").count() >= 4);
        assert!(ifc.contains("Pset_TRSulArmadura"));
        assert!(ifc.contains("TaxaAco_kg_m3"));

        let lista = ler_ifc_armaduras(&ifc).expect("leitura aco_lista do IFC gerado");
        assert_eq!(lista.posicoes.len(), 3);

        // As posições saem pelo N gravado (Pset_TRSulArmadura.Posicao), em ordem crescente de N.
        let p0 = &lista.posicoes[0];
        assert_eq!(p0.pos, 1);
        assert_eq!(p0.aco, Aco::CA50);
        assert_eq!(p0.bitola, Bitola::D12_5);
        assert_eq!(p0.quantidade, 8);
        assert_eq!(p0.c_unt_cm, 420);

        let p1 = &lista.posicoes[1];
        assert_eq!(p1.pos, 2);
        assert_eq!(p1.aco, Aco::CA50);
        assert_eq!(p1.bitola, Bitola::D10);
        assert_eq!(p1.quantidade, 6);
        assert_eq!(p1.c_unt_cm, 520);

        let p2 = &lista.posicoes[2];
        assert_eq!(p2.pos, 3);
        assert_eq!(p2.aco, Aco::CA60);
        assert_eq!(p2.bitola, Bitola::D5);
        assert_eq!(p2.quantidade, 25);
        assert_eq!(p2.c_unt_cm, 140);

        let resumo_aco = lista.resumo(0.0).expect("resumo sem perda");
        assert_eq!(resumo_aco.total_barras, 39);
        assert!(
            (resumo_aco.total_sem_perda_kg - resumo_bim.peso_aco_total_kg).abs() <= 1e-4,
            "peso IFC ({}) != peso BIM ({})",
            resumo_aco.total_sem_perda_kg,
            resumo_bim.peso_aco_total_kg
        );
    }
}

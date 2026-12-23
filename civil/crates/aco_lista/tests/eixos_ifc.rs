//! Eixo 3D das barras do IFC (Parte 2 do IFC confiável).
//!
//! Números do gabarito do protótipo do diretor (`prototipo/p2/gabarito.json`), no arquivo
//! sintético `tests/dados/eixos_sintetico.ifc`. O IFC real do SFQ (cliente) só entra pela
//! variável `TR_GABARITO_SFQ_IFC`; nunca é copiado para o repositório.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções (as opções
//! `allow-*-in-tests` do clippy só cobrem `#[cfg(test)]`, não a pasta `tests/`).
#![allow(clippy::expect_used, clippy::indexing_slicing)]

use std::path::Path;
use std::time::Instant;

use aco_lista::{Bitola, ListaDeFerros, PosicaoLista, ler_ifc_armaduras};
use civil_base::tol;

const SINTETICO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/dados/eixos_sintetico.ifc"
);

fn texto_sintetico() -> String {
    std::fs::read_to_string(SINTETICO).expect("arquivo sintético de eixo")
}

/// Sintético com um trecho trocado (o trecho tem de existir no arquivo).
fn sintetico_com(de: &str, para: &str) -> String {
    let texto = texto_sintetico();
    assert!(texto.contains(de), "trecho do sintético não achado: {de}");
    texto.replacen(de, para, 1)
}

fn lista_sintetica() -> ListaDeFerros {
    ler_ifc_armaduras(&texto_sintetico()).expect("leitura do sintético")
}

/// Posição única com esse diâmetro e comprimento (cm).
fn posicao(lista: &ListaDeFerros, bitola: Bitola, c_unt_cm: u32) -> &PosicaoLista {
    let achadas: Vec<&PosicaoLista> = lista
        .posicoes
        .iter()
        .filter(|p| p.bitola == bitola && p.c_unt_cm == c_unt_cm)
        .collect();
    assert_eq!(achadas.len(), 1, "posição {bitola:?} C={c_unt_cm}");
    achadas[0]
}

fn perto(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter()
        .zip(b.iter())
        .all(|(x, y)| (x - y).abs() <= tol::ANGULO)
}

fn assert_ponto(eixo: &[[f64; 3]], indice: usize, esperado: [f64; 3]) {
    let achado = eixo[indice];
    assert!(
        perto(achado, esperado),
        "ponto {indice}: {achado:?} != {esperado:?}"
    );
}

fn comprimento(eixo: &[[f64; 3]]) -> f64 {
    eixo.windows(2)
        .map(|par| {
            let (a, b) = (par[0], par[1]);
            ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
        })
        .sum()
}

fn tem_aviso_exato(lista: &ListaDeFerros, aviso: &str) -> bool {
    lista.avisos.iter().any(|a| a == aviso)
}

fn tem_aviso_sem_eixo(lista: &ListaDeFerros, motivo: &str) -> bool {
    lista
        .avisos
        .iter()
        .any(|a| a.starts_with("eixo 3D: ") && a.contains(motivo))
}

#[test]
fn b1_placement_girado_da_dois_eixos_de_dois_pontos() {
    let lista = lista_sintetica();
    let p = posicao(&lista, Bitola::D12_5, 300);
    assert_eq!(p.quantidade, 2);
    assert_eq!(p.eixos.len(), 2);
    let primeiro = &p.eixos[0];
    let segundo = &p.eixos[1];
    assert_eq!(primeiro.len(), 2);
    assert_eq!(segundo.len(), 2);
    assert_ponto(primeiro, 0, [10.1, 20.0, 0.5]);
    assert_ponto(primeiro, 1, [10.1, 23.0, 0.5]);
    assert_ponto(segundo, 0, [9.9, 20.0, 0.5]);
    assert_ponto(segundo, 1, [9.9, 23.0, 0.5]);
}

#[test]
fn b2_l_com_arco_270_360_tem_12_pontos_e_comprimento_do_gabarito() {
    let lista = lista_sintetica();
    let p = posicao(&lista, Bitola::D10, 150);
    assert_eq!(p.eixos.len(), 1);
    let eixo = &p.eixos[0];
    assert_eq!(eixo.len(), 12);
    assert_ponto(eixo, 0, [10.0, 20.0, 0.5]);
    assert_ponto(
        eixo,
        6,
        [10.988_302_222_155_95, 20.017_860_619_515_673, 0.5],
    );
    assert_ponto(eixo, 11, [11.0, 20.55, 0.5]);
    assert!((comprimento(eixo) - 1.528_440_168_472_893).abs() <= tol::ANGULO);
}

#[test]
fn b3_u_no_plano_xz_com_same_sense_falso_tem_22_pontos() {
    let lista = lista_sintetica();
    let p = posicao(&lista, Bitola::D16, 170);
    assert_eq!(p.eixos.len(), 1);
    let eixo = &p.eixos[0];
    assert_eq!(eixo.len(), 22);
    assert_ponto(eixo, 0, [10.0, 20.0, 0.9]);
    assert_ponto(eixo, 11, [10.95, 20.0, 0.5]);
    assert_ponto(eixo, 21, [11.0, 20.0, 0.9]);
    assert!((comprimento(eixo) - 1.756_880_336_945_785_3).abs() <= tol::ANGULO);
}

#[test]
fn b4_arco_com_sense_agreement_falso_tem_12_pontos() {
    let lista = lista_sintetica();
    let p = posicao(&lista, Bitola::D8, 60);
    assert_eq!(p.eixos.len(), 1);
    let eixo = &p.eixos[0];
    assert_eq!(eixo.len(), 12);
    assert_ponto(eixo, 0, [10.0, 19.9, 0.5]);
    assert_ponto(
        eixo,
        6,
        [10.035_721_239_031_346, 20.076_604_444_311_897, 0.5],
    );
    assert_ponto(eixo, 11, [10.3, 20.1, 0.5]);
    assert!((comprimento(eixo) - 0.456_880_336_945_783_6).abs() <= tol::ANGULO);
}

#[test]
fn b5_trim_cartesiano_fica_sem_eixo_com_um_aviso() {
    let lista = lista_sintetica();
    let p = posicao(&lista, Bitola::D10, 16);
    assert!(p.eixos.is_empty());
    assert!(
        tem_aviso_sem_eixo(&lista, "1 conjunto(s)"),
        "avisos: {:?}",
        lista.avisos
    );
}

#[test]
fn placement_que_aponta_para_si_fica_sem_eixo_sem_panico() {
    let texto = sintetico_com(
        "#18=IFCLOCALPLACEMENT(#13,#17);",
        "#18=IFCLOCALPLACEMENT(#18,#17);",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com ciclo");
    assert!(posicao(&lista, Bitola::D12_5, 300).eixos.is_empty());
    assert!(
        tem_aviso_sem_eixo(&lista, "ciclo"),
        "avisos: {:?}",
        lista.avisos
    );
    // Os outros conjuntos seguem com eixo.
    assert_eq!(posicao(&lista, Bitola::D10, 150).eixos.len(), 1);
}

#[test]
fn curva_descontinua_de_2_mm_fica_sem_eixo_com_aviso() {
    // Início do segmento de reta depois do arco do B2 deslocado 2 mm (0,2 cm no arquivo).
    let texto = sintetico_com(
        "#39=IFCCARTESIANPOINT((100.,5.,0.));",
        "#39=IFCCARTESIANPOINT((100.2,5.,0.));",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com curva descontínua");
    assert!(posicao(&lista, Bitola::D10, 150).eixos.is_empty());
    assert!(
        tem_aviso_sem_eixo(&lista, "curva descontínua"),
        "avisos: {:?}",
        lista.avisos
    );
}

#[test]
fn sfq_eixo_do_revit_real_com_os_numeros_do_gabarito() {
    let Ok(caminho_str) = std::env::var("TR_GABARITO_SFQ_IFC") else {
        eprintln!("SFQ: pulado (TR_GABARITO_SFQ_IFC não definida)");
        return;
    };
    let caminho = Path::new(&caminho_str);
    if !caminho.exists() {
        eprintln!("SFQ: pulado (arquivo não existe)");
        return;
    }
    let inicio = Instant::now();
    let lista = ListaDeFerros::ler_arquivo(caminho).expect("leitura do SFQ");
    eprintln!("SFQ: leitor em {:.2} s", inicio.elapsed().as_secs_f64());

    let barras: usize = lista.posicoes.iter().map(|p| p.eixos.len()).sum();
    let pontos: usize = lista
        .posicoes
        .iter()
        .flat_map(|p| p.eixos.iter())
        .map(Vec::len)
        .sum();
    assert_eq!(barras, 7694, "eixos no total");
    assert_eq!(pontos, 94141, "pontos no total");
    assert!(
        lista
            .posicoes
            .iter()
            .all(|p| usize::try_from(p.quantidade).ok() == Some(p.eixos.len())),
        "toda posição do SFQ tem um eixo por barra"
    );
    assert!(!lista.avisos.iter().any(|a| a.starts_with("eixo 3D")));
}

/// Sintético com `n` placements identidade encadeados entre o mundo (#13) e a barra B1 (#18).
/// Com `n = 62` a cadeia tem 64 níveis (no limite); com `n = 63`, 65 (acima).
fn sintetico_com_cadeia(n: u64) -> String {
    let mut extra = String::new();
    let mut anterior = 13u64;
    for k in 1..=n {
        let id = 9000 + k;
        extra.push_str(&format!("#{id}=IFCLOCALPLACEMENT(#{anterior},#9);\n"));
        anterior = id;
    }
    sintetico_com(
        "#18=IFCLOCALPLACEMENT(#13,#17);",
        &format!("#18=IFCLOCALPLACEMENT(#{anterior},#17);\n{extra}"),
    )
}

/// Dois conjuntos com a mesma bitola, comprimento e formato caem na mesma posição; os tamanhos
/// saem na ordem do id STEP (o `#29` do B1 vem antes do duplicado `#200`).
#[test]
fn dois_conjuntos_na_mesma_posicao_guardam_os_tamanhos_na_ordem() {
    let texto = sintetico_com(
        "#29=IFCREINFORCINGBAR(",
        "#200=IFCREINFORCINGBAR('2_DUP',$,'B1',$,'CA-50',#18,#28,$,'CA-50',1.25,0.0001227184630308513,300.,.MAIN.,.TEXTURED.);\n#29=IFCREINFORCINGBAR(",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura do sintético com dois conjuntos");
    let p = posicao(&lista, Bitola::D12_5, 300);
    assert_eq!(p.eixos.len(), 4, "dois conjuntos de duas barras");
    assert_eq!(p.conjuntos, vec![2, 2], "tamanhos na ordem do arquivo");
}

fn assert_b1_coordenadas(lista: &ListaDeFerros) {
    let eixos = &posicao(lista, Bitola::D12_5, 300).eixos;
    assert_eq!(eixos.len(), 2);
    assert_ponto(&eixos[0], 0, [10.1, 20.0, 0.5]);
    assert_ponto(&eixos[0], 1, [10.1, 23.0, 0.5]);
    assert_ponto(&eixos[1], 0, [9.9, 20.0, 0.5]);
    assert_ponto(&eixos[1], 1, [9.9, 23.0, 0.5]);
}

#[test]
fn cadeia_de_placement_no_limite_de_64_niveis_ainda_le() {
    let lista = ler_ifc_armaduras(&sintetico_com_cadeia(62)).expect("leitura com cadeia de 64");
    assert_b1_coordenadas(&lista);
}

#[test]
fn cadeia_de_placement_acima_do_limite_fica_sem_eixo() {
    let lista = ler_ifc_armaduras(&sintetico_com_cadeia(63)).expect("leitura com cadeia de 65");
    assert!(posicao(&lista, Bitola::D12_5, 300).eixos.is_empty());
    assert!(
        tem_aviso_sem_eixo(&lista, "cadeia longa"),
        "avisos: {:?}",
        lista.avisos
    );
}

#[test]
fn ref_com_componente_em_z_e_projetada_no_plano() {
    // Ref (0,1,1) com eixo Z (0,0,1): X = (0,1,0), o mesmo de B1 com ref (0,1,0).
    let texto = sintetico_com(
        "#16=IFCDIRECTION((0.,1.,0.));",
        "#16=IFCDIRECTION((0.,1.,1.));",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com ref inclinada");
    assert_b1_coordenadas(&lista);
}

#[test]
fn eixo_nulo_fica_sem_eixo_com_aviso_de_degenerado() {
    let texto = sintetico_com(
        "#15=IFCDIRECTION((0.,0.,1.));",
        "#15=IFCDIRECTION((0.,0.,0.));",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com eixo nulo");
    assert!(posicao(&lista, Bitola::D12_5, 300).eixos.is_empty());
    assert!(
        tem_aviso_sem_eixo(&lista, "degenerado"),
        "avisos: {:?}",
        lista.avisos
    );
}

#[test]
fn ref_paralela_ao_eixo_fica_sem_eixo_com_aviso_de_degenerado() {
    let texto = sintetico_com(
        "#16=IFCDIRECTION((0.,1.,0.));",
        "#16=IFCDIRECTION((0.,0.,2.));",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com ref paralela");
    assert!(posicao(&lista, Bitola::D12_5, 300).eixos.is_empty());
    assert!(
        tem_aviso_sem_eixo(&lista, "degenerado"),
        "avisos: {:?}",
        lista.avisos
    );
}

#[test]
fn grupo_com_um_conjunto_sem_eixo_fica_sem_eixo() {
    // B6 usa a forma do B5 (trim cartesiano) e cai no mesmo grupo do B2 (Ø10, C=150).
    let texto = sintetico_com(
        "#108=IFCREINFORCINGBAR",
        "#200=IFCREINFORCINGBAR('6Bx',$,'B6',$,'CA-50',#13,#107,$,'CA-50',1.,7.853981633974483E-05,150.,.MAIN.,.TEXTURED.);\n#108=IFCREINFORCINGBAR",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com grupo misto");
    let grupo = posicao(&lista, Bitola::D10, 150);
    assert_eq!(grupo.quantidade, 2, "B2 e B6 somam");
    assert!(
        grupo.eixos.is_empty(),
        "um conjunto sem eixo tira o eixo do grupo"
    );
    assert!(
        tem_aviso_sem_eixo(&lista, "trecho de curva"),
        "avisos: {:?}",
        lista.avisos
    );
    assert!(
        !tem_aviso_sem_eixo(&lista, "eixos não batem"),
        "um conjunto sem eixo não vira aviso de quantidade: {:?}",
        lista.avisos
    );
}

#[test]
fn arco_com_varredura_acima_de_4_voltas_fica_sem_eixo() {
    let texto = sintetico_com(
        "#37=IFCTRIMMEDCURVE(#36,(IFCPARAMETERVALUE(270.)),(IFCPARAMETERVALUE(360.)),.T.,.PARAMETER.);",
        "#37=IFCTRIMMEDCURVE(#36,(IFCPARAMETERVALUE(270.)),(IFCPARAMETERVALUE(2160.)),.T.,.PARAMETER.);",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com arco longo");
    assert!(posicao(&lista, Bitola::D10, 150).eixos.is_empty());
    assert!(
        tem_aviso_sem_eixo(&lista, "varredura excessiva"),
        "avisos: {:?}",
        lista.avisos
    );
}

#[test]
fn quantidade_do_pset_diferente_dos_eixos_tira_o_eixo_com_aviso() {
    // Pset_TRSulArmadura de B2 com Quantidade 3 (a forma tem 1 barra): o grupo D10/C=150 não tem eixo.
    let extra = "#300=IFCPROPERTYSINGLEVALUE('Quantidade',$,IFCINTEGER(3),$);\n\
        #301=IFCPROPERTYSET('ps',$,'Pset_TRSulArmadura',$,(#300));\n\
        #302=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#47),#301);\n";
    let texto = sintetico_com(
        "#108=IFCREINFORCINGBAR",
        &format!("{extra}#108=IFCREINFORCINGBAR"),
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com Pset de quantidade");
    let grupo = posicao(&lista, Bitola::D10, 150);
    assert_eq!(grupo.quantidade, 3);
    assert!(grupo.eixos.is_empty());
    assert!(
        tem_aviso_exato(
            &lista,
            "eixo 3D: 1 conjunto(s) de barras sem eixo legível (eixos não batem com a quantidade de barras)",
        ),
        "avisos: {:?}",
        lista.avisos
    );
}

/// Troca um trecho (que tem de existir) no texto.
fn trocar(texto: &str, de: &str, para: &str) -> String {
    assert!(texto.contains(de), "trecho não achado: {de}");
    texto.replacen(de, para, 1)
}

/// IFC mínimo com uma barra Ø12,5 C=200 cm, placement identidade e unidade em cm. `corpo` traz as
/// entidades da diretriz; a barra usa `diretriz` (id STEP) como diretriz da varredura `#15`.
fn ifc_de_uma_barra(corpo: &str, diretriz: &str) -> String {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC2X3'));\nENDSEC;\nDATA;\n\
        #1=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);\n\
        #2=IFCUNITASSIGNMENT((#1));\n\
        #3=IFCCARTESIANPOINT((0.,0.,0.));\n\
        #4=IFCAXIS2PLACEMENT3D(#3,$,$);\n\
        #5=IFCLOCALPLACEMENT($,#4);\n\
        {corpo}\
        #15=IFCSWEPTDISKSOLID({diretriz},0.5,$,0.,100.);\n\
        #16=IFCSHAPEREPRESENTATION($,'Body','AdvancedSweptSolid',(#15));\n\
        #17=IFCPRODUCTDEFINITIONSHAPE($,$,(#16));\n\
        #18=IFCREINFORCINGBAR('1mmxxxxxxxxxxxxxxxxxxxx',$,'J1',$,'CA-50',#5,#17,$,'CA-50',1.25,0.0001227184630308513,200.,.MAIN.,.TEXTURED.);\n\
        ENDSEC;\nEND-ISO-10303-21;\n"
    )
}

/// Diretriz de duas retas (cm): a 1ª termina em (0,0,0) e a 2ª começa em `x_inicio_cm`.
fn corpo_duas_retas(x_inicio_cm: &str) -> String {
    format!(
        "#6=IFCCARTESIANPOINT((-100.,0.,0.));\n\
        #7=IFCCARTESIANPOINT((0.,0.,0.));\n\
        #8=IFCPOLYLINE((#6,#7));\n\
        #9=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#8);\n\
        #10=IFCCARTESIANPOINT(({x_inicio_cm},0.,0.));\n\
        #11=IFCCARTESIANPOINT((100.,0.,0.));\n\
        #12=IFCPOLYLINE((#10,#11));\n\
        #13=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#12);\n\
        #14=IFCCOMPOSITECURVE((#9,#13),.T.);\n"
    )
}

/// Diretriz de uma polilinha de `n` pontos, espaçados de 0,1 cm no eixo x.
fn corpo_polilinha(n: usize) -> String {
    let mut corpo = String::new();
    let mut ids: Vec<String> = Vec::new();
    for i in 0..n {
        let id = 100 + i;
        corpo.push_str(&format!(
            "#{id}=IFCCARTESIANPOINT(({:.1},0.,0.));\n",
            i as f64 * 0.1
        ));
        ids.push(format!("#{id}"));
    }
    corpo.push_str(&format!("#14=IFCPOLYLINE(({}));\n", ids.join(",")));
    corpo
}

#[test]
fn same_sense_falso_num_arco_inverte_o_arco() {
    // O L do B2 ao contrário: segmentos 42, 38 e 33 com SameSense .F., na ordem invertida.
    let texto = sintetico_com(
        "#43=IFCCOMPOSITECURVE((#33,#38,#42),.F.);",
        "#43=IFCCOMPOSITECURVE((#42,#38,#33),.F.);",
    );
    let texto = trocar(
        &texto,
        "#33=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#32);",
        "#33=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.F.,#32);",
    );
    let texto = trocar(
        &texto,
        "#38=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#37);",
        "#38=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.F.,#37);",
    );
    let texto = trocar(
        &texto,
        "#42=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#41);",
        "#42=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.F.,#41);",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com SameSense .F. no arco");
    let p = posicao(&lista, Bitola::D10, 150);
    assert_eq!(p.eixos.len(), 1);
    let eixo = &p.eixos[0];
    assert_eq!(eixo.len(), 12);
    assert_ponto(eixo, 0, [11.0, 20.55, 0.5]);
    assert_ponto(eixo, 11, [10.0, 20.0, 0.5]);
    assert!((comprimento(eixo) - 1.528_440_168_472_893).abs() <= tol::ANGULO);
    let avisos_eixo = lista
        .avisos
        .iter()
        .filter(|a| a.starts_with("eixo 3D"))
        .count();
    assert_eq!(avisos_eixo, 1, "só o aviso do B5: {:?}", lista.avisos);
}

#[test]
fn junta_de_0_9_mm_e_aceita() {
    let texto = sintetico_com(
        "#39=IFCCARTESIANPOINT((100.,5.,0.));",
        "#39=IFCCARTESIANPOINT((100.09,5.,0.));",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com junta de 0,9 mm");
    assert_eq!(posicao(&lista, Bitola::D10, 150).eixos.len(), 1);
    assert!(!tem_aviso_sem_eixo(&lista, "curva descontínua"));
}

#[test]
fn junta_de_1_1_mm_e_recusada() {
    let texto = sintetico_com(
        "#39=IFCCARTESIANPOINT((100.,5.,0.));",
        "#39=IFCCARTESIANPOINT((100.11,5.,0.));",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com junta de 1,1 mm");
    assert!(posicao(&lista, Bitola::D10, 150).eixos.is_empty());
    assert!(tem_aviso_sem_eixo(&lista, "curva descontínua"));
}

#[test]
fn junta_de_exatamente_1_mm_e_aceita() {
    // A folga é exatamente tol::JUNTA_EIXO em f64: 0,1 cm x 0,01 = 0,001 m (a mesma constante).
    let aceita = ler_ifc_armaduras(&ifc_de_uma_barra(&corpo_duas_retas("0.1"), "#14"))
        .expect("leitura com junta de 1 mm");
    let p = posicao(&aceita, Bitola::D12_5, 200);
    assert_eq!(p.eixos.len(), 1, "a junta de 1 mm exata é aceita");
    assert_eq!(p.eixos[0].len(), 3, "o 1º ponto do 2º trecho sai");
    assert!(!tem_aviso_sem_eixo(&aceita, "curva descontínua"));
}

#[test]
fn dois_conjuntos_no_mesmo_grupo_concatenam_na_ordem_do_id() {
    // B1b (id 200) cai no grupo do B1 (Ø12,5, C=300) e tem uma barra: quantidade 3, 3 eixos.
    // Ordem por id STEP: B1 (id 29, dois eixos) e, por último, B1b (id 200).
    let texto = sintetico_com(
        "#8=IFCCARTESIANPOINT((0.,0.,0.));",
        "#200=IFCREINFORCINGBAR('B1bxxxxxxxxxxxxxxxxxxx',$,'B1b',$,'CA-50',#18,#204,$,'CA-50',1.25,0.0001227184630308513,300.,.MAIN.,.TEXTURED.);\n\
        #201=IFCPOLYLINE((#19,#202));\n\
        #202=IFCCARTESIANPOINT((300.,-20.,0.));\n\
        #203=IFCSWEPTDISKSOLID(#201,0.625,$,0.,100.);\n\
        #204=IFCPRODUCTDEFINITIONSHAPE($,$,(#205));\n\
        #205=IFCSHAPEREPRESENTATION(#10,'Body','AdvancedSweptSolid',(#203));\n\
        #8=IFCCARTESIANPOINT((0.,0.,0.));",
    );
    let lista = lista_sintetica_de(&texto);
    let p = posicao(&lista, Bitola::D12_5, 300);
    assert_eq!(p.quantidade, 3);
    assert_eq!(p.eixos.len(), 3);
    assert_ponto(&p.eixos[0], 0, [10.1, 20.0, 0.5]);
    assert_ponto(&p.eixos[0], 1, [10.1, 23.0, 0.5]);
    assert_ponto(&p.eixos[1], 0, [9.9, 20.0, 0.5]);
    assert_ponto(&p.eixos[1], 1, [9.9, 23.0, 0.5]);
    let ultimo = &p.eixos[2];
    assert_eq!(ultimo.len(), 2);
    assert_ponto(ultimo, 0, [10.1, 20.0, 0.5]);
    assert_ponto(ultimo, 1, [10.3, 23.0, 0.5]);
}

/// Mesmo texto de `dois_conjuntos_no_mesmo_grupo_concatenam_na_ordem_do_id`: B1 (2 barras, id 29)
/// e B1b (1 barra, id 200). Com tamanhos iguais, [2, 2], a ordem não se distinguia; aqui é [2, 1].
#[test]
fn conjuntos_com_tamanhos_diferentes_seguem_a_ordem_do_id() {
    let texto = sintetico_com(
        "#8=IFCCARTESIANPOINT((0.,0.,0.));",
        "#200=IFCREINFORCINGBAR('B1bxxxxxxxxxxxxxxxxxxx',$,'B1b',$,'CA-50',#18,#204,$,'CA-50',1.25,0.0001227184630308513,300.,.MAIN.,.TEXTURED.);\n\
        #201=IFCPOLYLINE((#19,#202));\n\
        #202=IFCCARTESIANPOINT((300.,-20.,0.));\n\
        #203=IFCSWEPTDISKSOLID(#201,0.625,$,0.,100.);\n\
        #204=IFCPRODUCTDEFINITIONSHAPE($,$,(#205));\n\
        #205=IFCSHAPEREPRESENTATION(#10,'Body','AdvancedSweptSolid',(#203));\n\
        #8=IFCCARTESIANPOINT((0.,0.,0.));",
    );
    let lista = lista_sintetica_de(&texto);
    let p = posicao(&lista, Bitola::D12_5, 300);
    assert_eq!(p.conjuntos, vec![2, 1], "tamanhos na ordem do id STEP");
}

/// Grupo com um conjunto sem eixo legível (o mesmo texto de
/// `grupo_com_um_conjunto_sem_eixo_fica_sem_eixo`): o outro conjunto tem eixo, mas a divisão some.
#[test]
fn conjunto_sem_eixo_legivel_zera_a_divisao_do_grupo() {
    let texto = sintetico_com(
        "#108=IFCREINFORCINGBAR",
        "#200=IFCREINFORCINGBAR('6Bx',$,'B6',$,'CA-50',#13,#107,$,'CA-50',1.,7.853981633974483E-05,150.,.MAIN.,.TEXTURED.);\n#108=IFCREINFORCINGBAR",
    );
    let lista = ler_ifc_armaduras(&texto).expect("leitura com grupo misto");
    let grupo = posicao(&lista, Bitola::D10, 150);
    assert!(grupo.eixos.is_empty());
    assert!(
        grupo.conjuntos.is_empty(),
        "sem eixo_ok a divisão não vale: {:?}",
        grupo.conjuntos
    );
}

#[test]
fn polilinha_de_1000_pontos_ainda_le() {
    let lista = lista_sintetica_de(&ifc_de_uma_barra(&corpo_polilinha(1000), "#14"));
    let p = posicao(&lista, Bitola::D12_5, 200);
    assert_eq!(p.eixos.len(), 1);
    assert_eq!(p.eixos[0].len(), 1000);
}

#[test]
fn polilinha_de_1001_pontos_fica_sem_eixo_com_aviso() {
    let lista = lista_sintetica_de(&ifc_de_uma_barra(&corpo_polilinha(1001), "#14"));
    assert!(posicao(&lista, Bitola::D12_5, 200).eixos.is_empty());
    assert!(
        tem_aviso_sem_eixo(&lista, "pontos demais"),
        "avisos: {:?}",
        lista.avisos
    );
}

/// Leitura de um IFC montado no teste (o erro vira falha com mensagem).
fn lista_sintetica_de(texto: &str) -> ListaDeFerros {
    ler_ifc_armaduras(texto).expect("leitura do IFC montado no teste")
}

#[test]
fn grupo_com_conjunto_sem_eixo_avisa_tambem_os_outros_do_grupo() {
    // Mesmo cenário do B6 (sem eixo) no grupo do B2 (Ø10, C=150): o B2 tinha eixo e também sai
    // sem forma, então o aviso conta os dois, cada um pelo seu motivo (m7). O B5 (trim
    // cartesiano, outro grupo) também tem o motivo de trecho: são 2 conjuntos com esse motivo.
    let texto = sintetico_com(
        "#108=IFCREINFORCINGBAR",
        "#200=IFCREINFORCINGBAR('6Bx',$,'B6',$,'CA-50',#13,#107,$,'CA-50',1.,7.853981633974483E-05,150.,.MAIN.,.TEXTURED.);\n#108=IFCREINFORCINGBAR",
    );
    let lista = lista_sintetica_de(&texto);
    assert!(posicao(&lista, Bitola::D10, 150).eixos.is_empty());
    assert!(
        tem_aviso_exato(
            &lista,
            "eixo 3D: 2 conjunto(s) de barras sem eixo legível (trecho de curva não suportado (ex.: trim cartesiano))",
        ),
        "avisos: {:?}",
        lista.avisos
    );
    assert!(
        tem_aviso_exato(
            &lista,
            "eixo 3D: 1 conjunto(s) de barras sem eixo legível (grupo com outro conjunto sem eixo)",
        ),
        "avisos: {:?}",
        lista.avisos
    );
}

#[test]
fn grupo_com_dois_legiveis_e_um_sem_eixo_avisa_os_dois_legiveis() {
    // m7 com 2 conjuntos legíveis no grupo do B2 (Ø10, C=150): uma cópia do B2 (#201, mesma forma
    // #46) e o B6 sem eixo (trim cartesiano, forma #107). São 3 conjuntos e 1 falha: o aviso conta
    // conjuntos − falhas = 2. Somar 1 por grupo (M01) daria 1.
    let texto = sintetico_com(
        "#108=IFCREINFORCINGBAR",
        "#200=IFCREINFORCINGBAR('6Bx',$,'B6',$,'CA-50',#13,#107,$,'CA-50',1.,7.853981633974483E-05,150.,.MAIN.,.TEXTURED.);\n#201=IFCREINFORCINGBAR('2Bx',$,'B2c',$,'CA-50',#13,#46,$,'CA-50',1.,7.853981633974483E-05,150.,.MAIN.,.TEXTURED.);\n#108=IFCREINFORCINGBAR",
    );
    let lista = lista_sintetica_de(&texto);
    assert!(posicao(&lista, Bitola::D10, 150).eixos.is_empty());
    assert!(
        tem_aviso_exato(
            &lista,
            "eixo 3D: 2 conjunto(s) de barras sem eixo legível (grupo com outro conjunto sem eixo)",
        ),
        "avisos: {:?}",
        lista.avisos
    );
}

#[test]
fn ler_arquivo_com_origem_devolve_a_mesma_lista_e_a_mesma_origem() {
    let caminho = std::path::Path::new(SINTETICO);
    let (lista, n_gravado) =
        aco_lista::ListaDeFerros::ler_arquivo_com_origem(caminho).expect("leitura do sintético");
    let esperada = aco_lista::ListaDeFerros::ler_arquivo(caminho).expect("leitura do sintético");
    assert_eq!(lista, esperada);
    let (lista_texto, n_texto) =
        aco_lista::ler_ifc_armaduras_com_origem(&texto_sintetico()).expect("texto do sintético");
    assert_eq!(lista, lista_texto);
    assert_eq!(n_gravado, n_texto);
}

#[test]
fn ler_arquivo_com_origem_de_arquivo_inexistente_da_erro_de_leitura() {
    let caminho = std::path::Path::new("/nao/existe/armadura.ifc");
    assert!(matches!(
        aco_lista::ListaDeFerros::ler_arquivo_com_origem(caminho),
        Err(aco_lista::ErroLista::LeituraArquivo(_))
    ));
}

#[test]
fn ler_arquivo_com_origem_de_ifc_com_n_gravado_diz_que_o_n_veio_do_arquivo() {
    let mut corpo = String::new();
    let mut rels = String::new();
    for (k, posicao) in ["IFCLABEL('N1')", "IFCLABEL('N2')"].iter().enumerate() {
        let id = 100 + 10 * u32::try_from(k).expect("pouca barra");
        corpo.push_str(&format!(
            "#{id}=IFCREINFORCINGBAR('g',$,'x',$,'CA-50',$,$,'x','CA-50',0.0125,$,4.2,.NOTDEFINED.,$);\n\
             #{p}=IFCPROPERTYSINGLEVALUE('Posicao',$,{posicao},$);\n\
             #{q}=IFCPROPERTYSET('g',$,'Pset_TRSulArmadura',$,(#{p}));\n",
            p = id + 1,
            q = id + 2
        ));
        rels.push_str(&format!(
            "#{r}=IFCRELDEFINESBYPROPERTIES('g',$,$,$,(#{id}),#{q});\n",
            r = id + 3,
            q = id + 2
        ));
    }
    let texto = format!("ISO-10303-21;\nDATA;\n{corpo}{rels}ENDSEC;\n");
    let caminho = std::env::temp_dir().join(format!("aco_lista_origem_{}.ifc", std::process::id()));
    std::fs::write(&caminho, &texto).expect("gravar IFC temporário");
    let resultado = aco_lista::ListaDeFerros::ler_arquivo_com_origem(&caminho);
    let _ = std::fs::remove_file(&caminho);
    let (_, por_n) = resultado.expect("leitura");
    assert!(
        por_n,
        "com N legível em todas as barras, a origem é o N gravado"
    );
}

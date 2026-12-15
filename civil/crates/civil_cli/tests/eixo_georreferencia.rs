//! Eixo 3D com georreferência do IFC (Parte 2, rodada 2, passo 1): o IFC gerado pelo civil traz
//! as coordenadas locais com o `IfcMapConversion` (IFC4) ou o Pset `ePSet_MapConversion` (IFC2X3),
//! e a leitura do eixo tem de devolver as coordenadas de mapa.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções (as opções
//! `allow-*-in-tests` do clippy só cobrem `#[cfg(test)]`, não a pasta `tests/`).
#![allow(clippy::expect_used, clippy::indexing_slicing)]

use aco_catalogo::Bitola;
use aco_lista::ler_ifc_armaduras;
use civil_bim::{
    AcoTipoBim, BarraBim, ElementoBim, MaterialConcreto, ProjetoBim, VersaoIfc,
    exportar_ifc_com_armaduras,
};

/// Tolerância de mapa pedida pelo adendo (1e-6 m), para coordenadas de milhões de metros.
const TOL_MAPA: f64 = 1e-6;

const VERSOES: [VersaoIfc; 2] = [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3];

fn projeto_com_pilar() -> ProjetoBim {
    ProjetoBim {
        nome: "Eixo georreferenciado".to_owned(),
        autor: "TRSul".to_owned(),
        organizacao: "TRSul Engenharia".to_owned(),
        elementos: vec![ElementoBim::PilarRetangular {
            id: "P1".to_owned(),
            pavimento: "Casa de Força".to_owned(),
            base: [650_000.0, 7_000_000.0, 0.0],
            largura: 0.40,
            profundidade: 0.50,
            altura: 4.00,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        }],
    }
}

/// Barra vertical de um eixo só, de (650000.1; 7000000.1; 0.05) a (650000.1; 7000000.1; 3.95).
fn barra_vertical() -> BarraBim {
    BarraBim {
        id_elemento_bim: "P1".to_owned(),
        posicao: "N1".to_owned(),
        aco_tipo: AcoTipoBim::Ca50,
        bitola_mm: 12.5,
        quantidade: 1,
        comprimento_cm: 390.0,
        peso_kg: Bitola::D12_5.massa_nominal_kg_m() * 3.9,
        espacamento_cm: None,
        eixos: vec![vec![
            [650_000.1, 7_000_000.1, 0.05],
            [650_000.1, 7_000_000.1, 3.95],
        ]],
    }
}

fn exportar(versao: VersaoIfc) -> String {
    exportar_ifc_com_armaduras(&projeto_com_pilar(), &[barra_vertical()], versao)
        .expect("exportação IFC com eixo")
}

/// Eixo lido da única posição do IFC, com os avisos da leitura.
fn eixo_lido(texto: &str) -> (Vec<Vec<[f64; 3]>>, Vec<String>) {
    let lista = ler_ifc_armaduras(texto).expect("leitura do IFC gerado");
    assert_eq!(lista.posicoes.len(), 1, "uma posição");
    let posicao = lista.posicoes.first().expect("posição");
    (posicao.eixos.clone(), lista.avisos.clone())
}

fn assert_ponto_de_mapa(achado: [f64; 3], esperado: [f64; 3]) {
    for (a, e) in achado.iter().zip(esperado.iter()) {
        assert!(
            (a - e).abs() <= TOL_MAPA,
            "ponto de mapa {achado:?} != {esperado:?}"
        );
    }
}

/// Troca um trecho que tem de existir no texto (a 1ª ocorrência).
fn trocar(texto: &str, de: &str, para: &str) -> String {
    assert!(texto.contains(de), "trecho não achado no IFC gerado: {de}");
    texto.replacen(de, para, 1)
}

/// Troca atributos do `IFCMAPCONVERSION` (IFC4). `trocas` são pares (índice, valor) sobre os 8
/// atributos: origem, destino, E, N, H, a, b, escala. Os demais ficam como o exportador gravou.
fn trocar_mapa_ifc4(texto: &str, trocas: &[(usize, &str)]) -> String {
    let mut saida = String::new();
    let mut trocou = false;
    for linha in texto.lines() {
        if !trocou && linha.contains("=IFCMAPCONVERSION(") {
            let (antes, depois) = linha
                .split_once("IFCMAPCONVERSION(")
                .expect("linha do mapa");
            let corpo = depois.trim_end_matches(';').trim_end_matches(')');
            let mut campos: Vec<String> = corpo.split(',').map(str::to_owned).collect();
            assert_eq!(campos.len(), 8, "IFCMAPCONVERSION com 8 atributos");
            for (indice, valor) in trocas {
                campos[*indice] = (*valor).to_owned();
            }
            saida.push_str(&format!("{antes}IFCMAPCONVERSION({});\n", campos.join(",")));
            trocou = true;
        } else {
            saida.push_str(linha);
            saida.push('\n');
        }
    }
    assert!(trocou, "IFCMAPCONVERSION no IFC gerado");
    saida
}

/// Giro de 90 graus: `XAxisAbscissa = 0`, `XAxisOrdinate = 1`.
fn com_giro_de_90(texto: &str, versao: VersaoIfc) -> String {
    match versao {
        VersaoIfc::Ifc4 => trocar_mapa_ifc4(texto, &[(5, "0."), (6, "1.")]),
        VersaoIfc::Ifc2x3 => {
            let texto = trocar(
                texto,
                "'XAxisAbscissa',$,IFCREAL(1.),$)",
                "'XAxisAbscissa',$,IFCREAL(0.),$)",
            );
            trocar(
                &texto,
                "'XAxisOrdinate',$,IFCREAL(0.),$)",
                "'XAxisOrdinate',$,IFCREAL(1.),$)",
            )
        }
    }
}

#[test]
fn eixo_com_georreferencia_volta_ao_lugar_em_ifc4_e_ifc2x3() {
    for versao in VERSOES {
        let texto = exportar(versao);
        let (eixos, avisos) = eixo_lido(&texto);
        assert!(
            !avisos.iter().any(|a| a.starts_with("eixo 3D")),
            "{versao:?}: {avisos:?}"
        );
        assert_eq!(eixos.len(), 1, "{versao:?}: uma barra com eixo");
        let linha = &eixos[0];
        assert_eq!(linha.len(), 2, "{versao:?}: dois pontos");
        assert_ponto_de_mapa(linha[0], [650_000.1, 7_000_000.1, 0.05]);
        assert_ponto_de_mapa(linha[1], [650_000.1, 7_000_000.1, 3.95]);
    }
}

#[test]
fn georreferencia_com_giro_de_90_graus_gira_o_eixo_em_ifc4_e_ifc2x3() {
    // Com a' = 0 e b' = 1: E' = E - y e N' = N + x. O exportador grava a origem O = (649999;
    // 6999999) e o ponto local é (1,1; 1,1), pois O é o piso do menor XY do pilar (0,4 m de
    // largura). Logo (649997,9; 7000000,1).
    for versao in VERSOES {
        let texto = com_giro_de_90(&exportar(versao), versao);
        let (eixos, avisos) = eixo_lido(&texto);
        assert!(
            !avisos.iter().any(|a| a.starts_with("eixo 3D")),
            "{versao:?}: {avisos:?}"
        );
        let linha = &eixos[0];
        assert_ponto_de_mapa(linha[0], [649_997.9, 7_000_000.1, 0.05]);
        assert_ponto_de_mapa(linha[1], [649_997.9, 7_000_000.1, 3.95]);
    }
}

#[test]
fn altura_do_mapa_entra_no_z_em_ifc4_e_ifc2x3() {
    // OrthogonalHeight = 10 m: z vira H + z (10,05 e 13,95). O exportador grava H = 0.
    for versao in VERSOES {
        let texto = match versao {
            VersaoIfc::Ifc4 => trocar_mapa_ifc4(&exportar(versao), &[(4, "10.")]),
            VersaoIfc::Ifc2x3 => trocar(
                &exportar(versao),
                "'OrthogonalHeight',$,IFCLENGTHMEASURE(0.),$)",
                "'OrthogonalHeight',$,IFCLENGTHMEASURE(10.),$)",
            ),
        };
        let (eixos, _) = eixo_lido(&texto);
        let linha = &eixos[0];
        assert_ponto_de_mapa(linha[0], [650_000.1, 7_000_000.1, 10.05]);
        assert_ponto_de_mapa(linha[1], [650_000.1, 7_000_000.1, 13.95]);
    }
}

#[test]
fn escala_diferente_de_1_fica_sem_eixo_com_aviso() {
    for versao in VERSOES {
        let texto = match versao {
            VersaoIfc::Ifc4 => trocar_mapa_ifc4(&exportar(versao), &[(7, "2.")]),
            VersaoIfc::Ifc2x3 => trocar(
                &exportar(versao),
                "'Scale',$,IFCREAL(1.),$)",
                "'Scale',$,IFCREAL(2.),$)",
            ),
        };
        let (eixos, avisos) = eixo_lido(&texto);
        assert!(eixos.is_empty(), "{versao:?}: sem eixo");
        assert!(
            avisos.iter().any(|a| a
                == "eixo 3D: 1 conjunto(s) de barras sem eixo legível (georreferência não suportada)"),
            "{versao:?}: {avisos:?}"
        );
    }
}

#[test]
fn mais_de_uma_georreferencia_fica_sem_eixo_com_aviso() {
    // IFC4: uma segunda IFCMAPCONVERSION com outro id. IFC2X3: o Pset ePSet_ProjectedCRS vira
    // um segundo ePSet_MapConversion ligado ao IfcSite.
    let ifc4 = exportar(VersaoIfc::Ifc4);
    let linha_mapa = ifc4
        .lines()
        .find(|l| l.contains("=IFCMAPCONVERSION("))
        .expect("linha do mapa");
    let copia = format!(
        "#9999{}",
        &linha_mapa[linha_mapa.find('=').expect("igual na linha")..]
    );
    let dois_mapas = ifc4.replacen(linha_mapa, &format!("{linha_mapa}\n{copia}"), 1);
    let dois_psets = trocar(
        &exportar(VersaoIfc::Ifc2x3),
        "'ePSet_ProjectedCRS'",
        "'ePSet_MapConversion'",
    );
    for texto in [dois_mapas, dois_psets] {
        let (eixos, avisos) = eixo_lido(&texto);
        assert!(eixos.is_empty(), "sem eixo: {avisos:?}");
        assert!(
            avisos
                .iter()
                .any(|a| a.contains("georreferência não suportada")),
            "{avisos:?}"
        );
    }
}

/// Troca o valor (em metros, sem a unidade) de um atributo `IFCLENGTHMEASURE` do pset (IFC2X3).
fn com_valor_de_pset(texto: &str, nome: &str, valor: &str) -> String {
    let inicio = format!("'{nome}',$,IFCLENGTHMEASURE(");
    let ini = texto
        .find(&inicio)
        .expect("atributo de comprimento do pset no IFC gerado")
        + inicio.len();
    let fim = ini + texto[ini..].find(')').expect("fim do valor do pset");
    format!("{}{valor}{}", &texto[..ini], &texto[fim..])
}

/// Reescreve o IFC em cm: cada `IFCCARTESIANPOINT` (placements e diretriz) ×100, e cada
/// `IFCREINFORCINGBAR` com diâmetro (atributo 9) e comprimento (11) ×100 e área (10) ×10000.
fn em_centimetros(texto: &str) -> String {
    let mut saida = String::new();
    for linha in texto.lines() {
        let nova = if let Some((antes, depois)) = linha.split_once("=IFCCARTESIANPOINT((") {
            let (coords, resto) = depois.split_once("))").expect("fim do ponto no IFC gerado");
            let novas: Vec<String> = coords
                .split(',')
                .map(|c| {
                    let v: f64 = c.trim().parse().expect("coordenada numérica");
                    format!("{:.9}", v * 100.0)
                })
                .collect();
            format!("{antes}=IFCCARTESIANPOINT(({})){resto}", novas.join(","))
        } else if let Some((antes, depois)) = linha.split_once("=IFCREINFORCINGBAR(") {
            let corpo = depois
                .strip_suffix(");")
                .expect("fim da barra no IFC gerado");
            let mut campos: Vec<String> = corpo.split(',').map(str::to_owned).collect();
            for (indice, fator) in [(9, 100.0), (10, 10_000.0), (11, 100.0)] {
                let v: f64 = campos[indice].trim().parse().expect("número da barra");
                campos[indice] = format!("{:.9}", v * fator);
            }
            format!("{antes}=IFCREINFORCINGBAR({});", campos.join(","))
        } else {
            linha.to_owned()
        };
        saida.push_str(&nova);
        saida.push('\n');
    }
    saida
}

/// Id (`#n`) da 1ª linha do IFC que contém `marca`.
fn id_da_linha(texto: &str, marca: &str) -> String {
    let linha = texto
        .lines()
        .find(|l| l.contains(marca))
        .expect("linha no IFC gerado");
    linha
        .split('=')
        .next()
        .expect("id da linha")
        .trim()
        .to_owned()
}

#[test]
fn georreferencia_em_centimetro_multiplica_e_n_h_pelo_fator() {
    // Arquivo em cm (fc = 0,01): pontos, placements, barra e pset (E, N, H) gravados em cm. Sem o
    // fator de E, N e H (G01), o mapa sairia 100 vezes maior e o eixo ficaria longe do lugar.
    let base = trocar(
        &exportar(VersaoIfc::Ifc2x3),
        "IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)",
        "IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.)",
    );
    let cm = em_centimetros(&base);
    let cm = com_valor_de_pset(&cm, "Eastings", "64999900.");
    let cm = com_valor_de_pset(&cm, "Northings", "699999900.");
    let cm = com_valor_de_pset(&cm, "OrthogonalHeight", "1000.");
    // Sem a georreferência (pset renomeado), o local em m é (1,1; 1,1), com z de 0,05 a 3,95.
    let sem_mapa = trocar(&cm, "'ePSet_MapConversion'", "'ePSet_Outro'");
    let (local, avisos_local) = eixo_lido(&sem_mapa);
    assert!(
        !avisos_local.iter().any(|a| a.starts_with("eixo 3D")),
        "{avisos_local:?}"
    );
    assert_ponto_de_mapa(local[0][0], [1.1, 1.1, 0.05]);
    assert_ponto_de_mapa(local[0][1], [1.1, 1.1, 3.95]);
    // Com o mapa: E, N e H (1000 cm = 10 m) entram × 0,01.
    let (eixos, avisos) = eixo_lido(&cm);
    assert!(
        !avisos.iter().any(|a| a.starts_with("eixo 3D")),
        "{avisos:?}"
    );
    assert_ponto_de_mapa(eixos[0][0], [650_000.1, 7_000_000.1, 10.05]);
    assert_ponto_de_mapa(eixos[0][1], [650_000.1, 7_000_000.1, 13.95]);
}

#[test]
fn pset_ligado_ao_projeto_vale_em_ifc2x3() {
    // O pset do mapa ligado ao IfcProject (e não ao IfcSite) também vale. Sem isso (G03), o eixo
    // sai em coordenadas locais.
    let texto = exportar(VersaoIfc::Ifc2x3);
    let pset = id_da_linha(&texto, "'ePSet_MapConversion'");
    let site = id_da_linha(&texto, "=IFCSITE(");
    let projeto = id_da_linha(&texto, "=IFCPROJECT(");
    let relacao = texto
        .lines()
        .find(|l| l.contains("=IFCRELDEFINESBYPROPERTIES(") && l.contains(&format!("{pset})")))
        .expect("relação do pset de mapa no IFC gerado");
    let nova = trocar(relacao, &format!("({site})"), &format!("({projeto})"));
    let texto = texto.replacen(relacao, &nova, 1);
    let (eixos, avisos) = eixo_lido(&texto);
    assert!(
        !avisos.iter().any(|a| a.starts_with("eixo 3D")),
        "{avisos:?}"
    );
    assert_ponto_de_mapa(eixos[0][0], [650_000.1, 7_000_000.1, 0.05]);
    assert_ponto_de_mapa(eixos[0][1], [650_000.1, 7_000_000.1, 3.95]);
}

#[test]
fn ifc4x3_com_operacao_de_coordenadas_nao_lida_fica_sem_eixo_com_aviso() {
    // IFC4X3: IfcMapConversionScaled e IfcRigidOperation não são lidos. Sem a recusa (passo 3),
    // o eixo sairia em coordenadas locais, sem aviso. Os 3 valores extras são amostra: o leitor
    // recusa pelo nome da entidade.
    for tipo in ["IFCMAPCONVERSIONSCALED", "IFCRIGIDOPERATION"] {
        let texto = exportar(VersaoIfc::Ifc4);
        let linha = texto
            .lines()
            .find(|l| l.contains("=IFCMAPCONVERSION("))
            .expect("linha do mapa")
            .to_owned();
        let trocada = linha.replacen("=IFCMAPCONVERSION(", &format!("={tipo}("), 1);
        let sem_fim = trocada.strip_suffix(");").expect("fim da linha do mapa");
        let nova = format!("{sem_fim},1.,1.,1.);");
        let texto = texto.replacen(&linha, &nova, 1);
        let (eixos, avisos) = eixo_lido(&texto);
        assert!(eixos.is_empty(), "{tipo}: sem eixo: {avisos:?}");
        assert!(
            avisos.iter().any(|a| a
                == "eixo 3D: 1 conjunto(s) de barras sem eixo legível (georreferência não suportada)"),
            "{tipo}: {avisos:?}"
        );
    }
}

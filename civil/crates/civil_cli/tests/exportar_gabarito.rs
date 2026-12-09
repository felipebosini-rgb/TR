//! Gabarito real do Civil 3D (C2, fora do git): `exportar_do_projeto` sobre o XML real, com as
//! conferências do C5 (cota do terreno final na escavação, sem dois pontos na mesma planta, e a
//! rampa da borda informada) e o tempo medido (10 s).
//!
//! Roda só com `TRSUL_GABARITO_C2` (caminho do LandXML real) e `TRSUL_GABARITO_C2_PROJETO`
//! (caminho de um projeto.txt que aponta para esse XML). Sem as variáveis, imprime `pulado` e
//! passa.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::fs;
use std::path::Path;
use std::time::Instant;

use civil_base::Ponto2;
use civil_cli::projeto::Projeto;
use civil_cli::{Carimbo, corredor_do_projeto, exportar_do_projeto};
use civil_superficie::{Superficie, integrar};

mod comum;
use comum::{
    juncoes_em_t_por_superficie, pares_de_mesma_planta_com_cota_diferente, pontos_p_do_xml,
};

#[test]
fn c5_volumes_iguais_no_gabarito_c2() {
    let (Ok(xml), Ok(caminho_projeto)) = (
        std::env::var("TRSUL_GABARITO_C2"),
        std::env::var("TRSUL_GABARITO_C2_PROJETO"),
    ) else {
        eprintln!("pulado: TRSUL_GABARITO_C2 ou TRSUL_GABARITO_C2_PROJETO ausente");
        return;
    };
    let caminho = Path::new(&caminho_projeto);
    let pasta = caminho.parent().unwrap().to_path_buf();
    let p = Projeto::ler(&fs::read_to_string(caminho).unwrap(), &pasta).unwrap();
    assert_eq!(
        fs::canonicalize(&p.landxml).unwrap(),
        fs::canonicalize(&xml).unwrap(),
        "o projeto tem de apontar para TRSUL_GABARITO_C2"
    );
    let cdp = corredor_do_projeto(&p).unwrap();

    let inicio = Instant::now();
    let s = exportar_do_projeto(&p, "C2", Carimbo::de_segundos_unix(0)).unwrap();
    let decorrido = inicio.elapsed();
    eprintln!("gabarito C2: exportar_do_projeto em {decorrido:?}");
    eprintln!(
        "gabarito C2: triângulos do terreno final: {}",
        s.terreno_final.numero_de_triangulos()
    );
    eprintln!("gabarito C2: AvisosColagem {:?}", s.avisos_colagem);
    assert!(
        decorrido.as_secs_f64() <= 10.0,
        "exportar_do_projeto levou {decorrido:?}"
    );

    let arq =
        civil_landxml::ler_tolerante(&fs::read_to_string(&p.landxml).unwrap(), Some(cdp.origem))
            .unwrap();
    let terreno = arq
        .superficies
        .iter()
        .find(|x| x.nome == p.superficie_terreno)
        .unwrap()
        .tin
        .clone();
    let rocha = p.superficie_rocha.as_ref().map(|nome| {
        arq.superficies
            .iter()
            .find(|x| &x.nome == nome)
            .unwrap()
            .tin
            .clone()
    });
    let do_terreno_final = integrar(&terreno, rocha.as_ref(), &s.terreno_final).unwrap();
    let do_corredor = integrar(&terreno, rocha.as_ref(), cdp.corredor.escavacao()).unwrap();
    eprintln!("gabarito C2: terreno final colado {do_terreno_final:?}");
    eprintln!("gabarito C2: escavação do corredor {do_corredor:?}");
    // (d) a rampa da borda é a diferença; não há valor esperado
    eprintln!(
        "gabarito C2: diferença corte_total {} / aterro {}",
        do_terreno_final.corte_total - do_corredor.corte_total,
        do_terreno_final.aterro - do_corredor.aterro
    );
    // (a) em cada triângulo da escavação, a cota do terreno final no baricentro é a da escavação.
    // Tolerância 1e-5 (0,01 mm): a solda de planta (tol::SOLDA_PLANTA = 1e-7) move pontos até 1e-7;
    // na parede de 1 mm (tol::DEGRAU_TIN) a inclinação chega a milhares, então a cota pode mudar
    // até ~1e-5.
    let origem_e = cdp.corredor.escavacao().origem();
    for [a, b, c] in cdp.corredor.escavacao().triangulos() {
        let bx = (a.x + b.x + c.x) / 3.0;
        let by = (a.y + b.y + c.y) / 3.0;
        let bz = (a.z + b.z + c.z) / 3.0;
        let global = origem_e.para_global2(Ponto2::novo(bx, by));
        let local = s.terreno_final.origem().para_local2(global);
        let z = s
            .terreno_final
            .cota(local)
            .expect("baricentro dentro do terreno final");
        assert!(
            (z - bz).abs() <= 1e-5,
            "terreno final {z} x escavação {bz} em {local:?}"
        );
    }
    // (c) nenhum par de pontos de mesma planta com cota diferente no LandXML exportado
    let pontos = pontos_p_do_xml(&s.landxml);
    assert_eq!(pares_de_mesma_planta_com_cota_diferente(&pontos), 0);
}

#[test]
fn c11_gabarito_c2_sem_juncao_em_t_no_landxml() {
    // Mesmo critério do C11 do exemplo: a escavação e o terreno final não têm junção em T (critério
    // de /tmp/diag/tj.py); o aviso de junções restantes não sai.
    let (Ok(xml), Ok(caminho_projeto)) = (
        std::env::var("TRSUL_GABARITO_C2"),
        std::env::var("TRSUL_GABARITO_C2_PROJETO"),
    ) else {
        eprintln!("pulado: TRSUL_GABARITO_C2 ou TRSUL_GABARITO_C2_PROJETO ausente");
        return;
    };
    let caminho = Path::new(&caminho_projeto);
    let pasta = caminho.parent().unwrap().to_path_buf();
    let p = Projeto::ler(&fs::read_to_string(caminho).unwrap(), &pasta).unwrap();
    assert_eq!(
        fs::canonicalize(&p.landxml).unwrap(),
        fs::canonicalize(&xml).unwrap(),
        "o projeto tem de apontar para TRSUL_GABARITO_C2"
    );
    let s = exportar_do_projeto(&p, "C2", Carimbo::de_segundos_unix(0)).unwrap();
    let juncoes = juncoes_em_t_por_superficie(&s.landxml);
    let n = s.avisos_colagem.juncoes_restantes;
    eprintln!("gabarito C2: junções em T por superfície {juncoes:?}; restantes {n}");
    assert_eq!(juncoes.len(), 2);
    assert_eq!(juncoes[1], 0, "junções na escavação");
    assert_eq!(n, 0);
    assert_eq!(juncoes, vec![0, 0], "junções em T no LandXML");
    assert!(
        !s.avisos
            .iter()
            .any(|a| a.contains("junções em T não resolvidas")),
        "{:?}",
        s.avisos
    );
}

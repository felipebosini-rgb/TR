//! A semissoma sobre seções de um `Corredor` real (a crate `civil_volume` não depende de
//! `civil_alinhamento`, então estes testes de composição ficam aqui): prisma em eixo reto e
//! eixo em arco com terreno horizontal. Resultado esperado escrito à mão.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::f64::consts::FRAC_PI_2;

use civil_alinhamento::{EixoPlanta, ElementoPlanta, PerfilProjeto, Piv, estacas_de_calculo};
use civil_base::{Estaca, Material, Origem, Ponto2, Ponto3, Talude, TipoTalude, tol};
use civil_secao::{Bermas, Corredor, ParametrosLado, Revestimento, SecaoTipoCanal};
use civil_superficie::Tin;
use civil_volume::{AvisoVolume, EntradaVolume, MetodoDeVolume, SemissomaPorEstaca};

fn origem() -> Origem {
    Origem::nova(Ponto2::novo(500_000.0, 7_000_000.0)).unwrap()
}

/// TIN horizontal na cota `z`, quadrado de lado `2·meio` centrado na origem local.
fn terreno_plano(meio: f64, z: f64) -> Tin {
    let o = origem().ponto();
    let pts = [
        Ponto3::novo(o.x - meio, o.y - meio, z),
        Ponto3::novo(o.x + meio, o.y - meio, z),
        Ponto3::novo(o.x + meio, o.y + meio, z),
        Ponto3::novo(o.x - meio, o.y + meio, z),
    ];
    Tin::de_triangulos(origem(), &pts, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
}

fn lado() -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(0.5, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(2.0, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn perfil_horizontal(fim: f64, cota: f64) -> PerfilProjeto {
    PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota,
            curva: None,
        },
        Piv {
            estaca: Estaca(fim),
            cota,
            curva: None,
        },
    ])
    .unwrap()
}

fn confere(obtido: f64, esperado: f64, nome: &str) {
    assert!(
        tol::igual_relativa_teste(obtido, esperado),
        "{nome}: obtido {obtido}, esperado {esperado}"
    );
}

#[test]
fn prisma_pelo_corredor_volume_e_area_vezes_comprimento() {
    // Terreno em 10, fundo em 4, b = 4, talude 1:1: seção de 6·4 + 6² = 60 m² em todas as
    // estacas. Eixo reto de 100 m: volume = 60 · 100 = 6000 m³ (sem rocha: tudo solo).
    let eixo = EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Reta {
            a: Ponto2::novo(0.0, 0.0),
            b: Ponto2::novo(0.0, 100.0),
        }],
    )
    .unwrap()
    .0;
    let perfil = perfil_horizontal(100.0, 4.0);
    let secao = SecaoTipoCanal::nova(4.0, lado(), lado(), None, 100.0).unwrap();
    let estacas = estacas_de_calculo(&eixo, &perfil, 20.0).unwrap();
    assert_eq!(estacas.len(), 6);
    let corredor = Corredor::calcular(
        &eixo,
        &perfil,
        &terreno_plano(300.0, 10.0),
        None,
        &secao,
        &estacas,
    )
    .unwrap();
    let entrada = EntradaVolume::do_corredor(&corredor).unwrap();
    assert_eq!(entrada.secoes().len(), 6);
    let r = SemissomaPorEstaca.calcular(&entrada).unwrap();
    confere(r.totais.corte_total, 6000.0, "corte total");
    confere(r.totais.corte_solo, 6000.0, "solo");
    assert!(tol::nulo_volume(r.totais.corte_rocha));
    assert!(tol::nulo_volume(r.totais.aterro));
    assert!(tol::nulo_volume(r.totais.revestimento));
    for l in &r.linhas {
        confere(l.areas.corte_total, 60.0, "área da seção");
    }
}

#[test]
fn eixo_em_arco_com_terreno_horizontal_semissoma_e_area_vezes_comprimento_do_eixo() {
    // Quarto de circunferência de raio 100 m (centro em (100, 0), do ponto (0, 0) para o norte
    // até (100, 100), horário). Comprimento do eixo = 100 · π/2 = 157,0796 m. Terreno em 10,
    // fundo em 4, seção de 60 m² (como acima). Semissoma = área × comprimento do EIXO (sem
    // correção de curvatura) = 60 · 157,07963267948966 = 9424,777960769380 m³.
    let eixo = EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Arco {
            inicio: Ponto2::novo(0.0, 0.0),
            centro: Ponto2::novo(100.0, 0.0),
            fim: Ponto2::novo(100.0, 100.0),
            horario: true,
        }],
    )
    .unwrap()
    .0;
    let comprimento = 100.0 * FRAC_PI_2;
    let perfil = perfil_horizontal(comprimento, 4.0);
    let secao = SecaoTipoCanal::nova(4.0, lado(), lado(), None, 100.0).unwrap();
    let estacas = estacas_de_calculo(&eixo, &perfil, 10.0).unwrap();
    let corredor = Corredor::calcular(
        &eixo,
        &perfil,
        &terreno_plano(400.0, 10.0),
        None,
        &secao,
        &estacas,
    )
    .unwrap();
    let r = SemissomaPorEstaca
        .calcular(&EntradaVolume::do_corredor(&corredor).unwrap())
        .unwrap();
    confere(r.totais.corte_total, 60.0 * comprimento, "corte total");
    assert!((r.totais.corte_total - 9_424.777_960_769_38).abs() < 1e-6);
    // O último vão (da última estaca múltipla de 10 m ao fim do arco) é mais curto: sem aviso
    // de distância grande.
    assert!(
        !r.avisos
            .iter()
            .any(|a| matches!(a, AvisoVolume::DistanciaGrande { .. }))
    );
}

/// Corredor de 60 m com o terreno em 10 e o fundo em 12 (2 m acima do terreno): aterro nos dois
/// lados, `b = 4`, talude de aterro 2 H:1 V, estacas de 20 em 20 m.
fn corredor_em_aterro(revestimento: Option<Revestimento>) -> Corredor {
    let eixo = EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Reta {
            a: Ponto2::novo(0.0, 0.0),
            b: Ponto2::novo(0.0, 60.0),
        }],
    )
    .unwrap()
    .0;
    let perfil = perfil_horizontal(60.0, 12.0);
    let secao = SecaoTipoCanal::nova(4.0, lado(), lado(), revestimento, 100.0).unwrap();
    let estacas = estacas_de_calculo(&eixo, &perfil, 20.0).unwrap();
    Corredor::calcular(
        &eixo,
        &perfil,
        &terreno_plano(300.0, 10.0),
        None,
        &secao,
        &estacas,
    )
    .unwrap()
}

#[test]
fn aterro_sem_revestimento_confere_com_a_conta_a_mao() {
    // Fundo 2 m acima do terreno (H = 2), b = 4, talude de aterro 2 H:1 V: a seção é o trapézio
    // entre o terreno (z = 10) e a face (z = 12). No terreno a largura é 4 + 2·(2·2) = 12 m,
    // no fundo é 4 m: A = (12 + 4)/2 · 2 = 16 m² (igual a b·H + m·H² = 8 + 8) em todas as
    // estacas. Eixo reto de 60 m: aterro = 16 · 60 = 960 m³. Sem corte e sem revestimento.
    let corredor = corredor_em_aterro(None);
    for s in corredor.secoes() {
        confere(s.secao.areas().aterro, 16.0, "área de aterro");
    }
    let r = SemissomaPorEstaca
        .calcular(&EntradaVolume::do_corredor(&corredor).unwrap())
        .unwrap();
    confere(r.totais.aterro, 960.0, "aterro");
    assert!(tol::nulo_volume(r.totais.corte_total));
    assert!(tol::nulo_volume(r.totais.revestimento));
    // Sem revestimento: aviso (e só ele).
    assert!(
        r.avisos
            .iter()
            .any(|a| matches!(a, AvisoVolume::SemRevestimento))
    );
}

#[test]
fn revestimento_e_aterro_pelo_corredor_ficam_nas_colunas_certas() {
    // Mesma geometria, com revestimento de 0,2 m no fundo e 0,1 m nos taludes até 1 m de
    // altura. O revestimento ocupa parte do volume sob a face acabada: o que é aterro e o que
    // é revestimento somam os 16 m² da face (conta à mão acima), ou 960 m³ em 60 m. A divisão
    // entre as duas colunas vem das áreas da seção e a semissoma só multiplica.
    let revestimento = Revestimento {
        espessura_fundo: 0.2,
        espessura_taludes: 0.1,
        altura: 1.0,
        material: "concreto".to_owned(),
    };
    let corredor = corredor_em_aterro(Some(revestimento));
    let entrada = EntradaVolume::do_corredor(&corredor)
        .unwrap()
        .com_material_revestimento(Some("concreto".to_owned()));
    let r = SemissomaPorEstaca.calcular(&entrada).unwrap();
    assert_eq!(r.material_revestimento.as_deref(), Some("concreto"));
    // Seções iguais: volume = área da primeira seção × 60 m, em todas as colunas.
    let a = corredor.secoes()[0].secao.areas();
    assert!(a.aterro > 0.0 && a.revestimento > 0.0);
    confere(
        a.aterro + a.revestimento,
        16.0,
        "aterro + revestimento (área)",
    );
    confere(
        r.totais.aterro + r.totais.revestimento,
        960.0,
        "aterro + revestimento (volume, à mão)",
    );
    confere(r.totais.aterro, a.aterro * 60.0, "aterro");
    confere(r.totais.revestimento, a.revestimento * 60.0, "revestimento");
    assert!(tol::nulo_volume(r.totais.corte_total));
    // Com revestimento, nada de aviso de revestimento nulo.
    assert!(
        !r.avisos
            .iter()
            .any(|a| matches!(a, AvisoVolume::SemRevestimento))
    );
}

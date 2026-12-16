//! Comandos `exportar` e `ficha`: o LandXML do exemplo volta a ser a mesma TIN do corredor (C1),
//! a ficha da seção-tipo tem o texto exato (C2) e o binário devolve os códigos e as primeiras
//! linhas esperados (C3).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod comum;

use std::fs;
use std::path::{Path, PathBuf};

use civil_base::Ponto2;
use civil_cli::projeto::Projeto;
use civil_cli::{
    Carimbo, avisos_da_colagem, corredor_do_projeto, exportar_do_projeto, ficha_secao_tipo,
    landxml_do_projeto, terreno_final_do_projeto,
};
use civil_superficie::{AvisosColagem, Superficie};
use comum::{
    juncoes_em_t_por_superficie, pares_de_mesma_planta_com_cota_diferente, pontos_p_do_xml,
    rodar_binario, texto,
};

/// `exemplos/projeto-exemplo.txt`, a partir da raiz da crate.
fn exemplo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("exemplos/projeto-exemplo.txt")
}

fn texto_do_exemplo() -> String {
    fs::read_to_string(exemplo()).unwrap()
}

fn projeto_do_exemplo() -> Projeto {
    let pasta = exemplo().parent().unwrap().to_path_buf();
    Projeto::ler(&texto_do_exemplo(), &pasta).unwrap()
}

/// Ficha esperada para o exemplo (cada linha termina em `\n`).
const FICHA_DO_EXEMPLO: &str = "\
parametro;lado;valor;unidade
largura_fundo;;6,000;m
faixa_busca;;100,000;m
talude_rocha;esquerdo;0,250;H:V
berma_rocha_altura;esquerdo;5,000;m
berma_rocha_largura;esquerdo;3,000;m
largura_transicao;esquerdo;1,500;m
talude_solo;esquerdo;1,500;H:V
berma_solo_altura;esquerdo;4,000;m
berma_solo_largura;esquerdo;2,000;m
talude_aterro;esquerdo;2,000;H:V
talude_rocha;direito;0,250;H:V
berma_rocha_altura;direito;5,000;m
berma_rocha_largura;direito;3,000;m
largura_transicao;direito;1,500;m
talude_solo;direito;2,000;H:V
berma_solo_altura;direito;4,000;m
berma_solo_largura;direito;2,000;m
talude_aterro;direito;2,000;H:V
revestimento.espessura_fundo;;0,150;m
revestimento.espessura_taludes;;0,100;m
revestimento.altura;;3,000;m
revestimento.material;;concreto projetado;
";

/// Triângulo que o leitor de LandXML mantém: área em planta de pelo menos `tol::AREA`. A conta é
/// a de `civil_superficie::Tin::de_triangulos` (tin.rs:167, chamado por civil_landxml/src/lib.rs:241),
/// que descarta `dobro.abs() * 0.5 < tol::AREA`.
fn mantido_pelo_leitor(t: &[civil_base::Ponto3; 3]) -> bool {
    let [a, b, c] = *t;
    ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs() * 0.5 >= civil_base::tol::AREA
}

#[test]
fn c1_landxml_do_exemplo_volta_a_tin_do_corredor() {
    let p = projeto_do_exemplo();
    let cdp = corredor_do_projeto(&p).unwrap();
    let corpo = landxml_do_projeto(&p, "exemplo", Carimbo::de_segundos_unix(0)).unwrap();
    let xml = corpo.csv;

    // duas superfícies: a 1ª é o terreno final; a 2ª, a escavação (222 P e uma `<F>` por face
    // que a TIN do corredor mantém). Antes da Parte D eram 336 faces; agora são 384: as paredes
    // de 1 mm dos trechos verticais (uma por lado em cada uma das 13 estacas, então 2 lados ×
    // 12 intervalos entre estacas × 2 triângulos = 48) deixaram de ser descartadas como nulas.
    // Rodada 2: a ligação lance a lance põe estacas extras entre as seções (onde a berma aflora ou
    // a rocha surge) e a malha conforme (`tin_conforme`) triangula cada faixa entre elas. Medido na
    // rodada 2: 3744 faces (antes 384). Rodada 3: 3744 de novo (valor exato).
    let faces_escavacao = cdp.corredor.escavacao().triangulos().count();
    assert_eq!(faces_escavacao, 3744, "faces da escavação");
    assert_eq!(xml.matches("<Surface ").count(), 2);
    let s2 = xml
        .split("<Surface ")
        .nth(2)
        .unwrap()
        .split("</Surface>")
        .next()
        .unwrap();
    // Pontos da escavação: mesma superfície (volume do exemplo 18400,037 → 17987,623 m³, aprovado
    // no item 3 da rodada 2), com as estacas extras da ligação. Medido na rodada 2: 2018 P (antes
    // 222). Rodada 3: 2018 de novo (valor exato).
    let pontos_escavacao = s2.matches("<P ").count();
    assert_eq!(pontos_escavacao, 2018, "pontos da escavação");
    assert_eq!(s2.matches("<F>").count(), faces_escavacao);
    assert_eq!(xml.matches("<PVI>").count(), 3);
    assert!(!xml.contains("<ParaCurve"));
    assert!(xml.contains("date=\"1970-01-01\" time=\"00:00:00\""));

    // a superfície relida é a de escavação, triângulo a triângulo
    let arq = civil_landxml::ler(&xml, Some(cdp.origem)).unwrap();
    assert_eq!(arq.superficies.len(), 2);
    let lidos: Vec<_> = arq.superficies[1].tin.triangulos().collect();
    // O leitor tira os triângulos finos (área < tol::AREA); a escavação tem alguns (a malha
    // conforme deixa até 2,7e-10 m² na cava). Medido na rodada 2: 3744 faces, 3471 lidas.
    let originais: Vec<_> = cdp
        .corredor
        .escavacao()
        .triangulos()
        .filter(mantido_pelo_leitor)
        .collect();
    assert_eq!(lidos.len(), originais.len());
    for (a, b) in lidos.iter().zip(&originais) {
        for (p, q) in a.iter().zip(b) {
            assert!((p.x - q.x).abs() <= 1e-8, "x: {p:?} e {q:?}");
            assert!((p.y - q.y).abs() <= 1e-8, "y: {p:?} e {q:?}");
            assert!((p.z - q.z).abs() <= 1e-8, "z: {p:?} e {q:?}");
        }
    }

    // um alinhamento com reta, arco e reta; o perfil tem os mesmos PIVs (por bits)
    assert_eq!(arq.alinhamentos.len(), 1);
    let al = &arq.alinhamentos[0];
    assert_eq!(al.eixo.elementos().len(), 3);
    let tipos: Vec<bool> = al.eixo.elementos().iter().map(|e| e.e_arco()).collect();
    assert_eq!(tipos, [false, true, false]);
    assert_eq!(al.perfis.len(), 1);
    let pivs_lidos = al.perfis[0].perfil.pivs();
    let pivs_orig = cdp.perfil.pivs();
    assert_eq!(pivs_lidos.len(), pivs_orig.len());
    for (a, b) in pivs_lidos.iter().zip(pivs_orig) {
        assert_eq!(a.estaca.0.to_bits(), b.estaca.0.to_bits());
        assert_eq!(a.cota.to_bits(), b.cota.to_bits());
        assert_eq!(a.curva.map(f64::to_bits), b.curva.map(f64::to_bits));
    }
}

#[test]
fn c2_ficha_do_exemplo_exata() {
    let p = projeto_do_exemplo();
    assert_eq!(ficha_secao_tipo(&p), FICHA_DO_EXEMPLO);
}

#[test]
fn c2_ficha_com_lado_direito_diferente_e_com_o_esquerdo_sobrescrito() {
    // o exemplo tem talude_aterro igual nos dois lados; sobrescreve só o esquerdo
    let texto = format!("{}\nsecao.esquerdo.talude_aterro = 3\n", texto_do_exemplo());
    let pasta = exemplo().parent().unwrap().to_path_buf();
    let p = Projeto::ler(&texto, &pasta).unwrap();
    let esperado = FICHA_DO_EXEMPLO.replace(
        "talude_aterro;esquerdo;2,000;H:V",
        "talude_aterro;esquerdo;3,000;H:V",
    );
    assert_eq!(ficha_secao_tipo(&p), esperado);
}

#[test]
fn c2_ficha_sem_revestimento_termina_no_talude_aterro_direito() {
    let texto: String = texto_do_exemplo()
        .lines()
        .filter(|l| !l.starts_with("revestimento."))
        .map(|l| format!("{l}\n"))
        .collect();
    let pasta = exemplo().parent().unwrap().to_path_buf();
    let p = Projeto::ler(&texto, &pasta).unwrap();
    let ficha = ficha_secao_tipo(&p);
    assert!(
        ficha.ends_with("talude_aterro;direito;2,000;H:V\n"),
        "{ficha}"
    );
    assert!(!ficha.contains("revestimento"));
}

#[test]
fn c3_binario_exportar_e_ficha() {
    let caminho = exemplo().to_string_lossy().into_owned();

    // uso errado: sem argumento e com dois, código 2
    let s = rodar_binario(&["exportar"]);
    assert_eq!(s.status.code(), Some(2));
    let s = rodar_binario(&["exportar", &caminho, &caminho]);
    assert_eq!(s.status.code(), Some(2));
    let s = rodar_binario(&["ficha"]);
    assert_eq!(s.status.code(), Some(2));

    // o XML vai para a saída padrão
    let s = rodar_binario(&["exportar", &caminho]);
    assert_eq!(s.status.code(), Some(0), "{}", texto(&s.stderr));
    assert!(
        texto(&s.stdout).starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"),
        "{}",
        texto(&s.stdout)
    );

    // a ficha vai para a saída padrão
    let s = rodar_binario(&["ficha", &caminho]);
    assert_eq!(s.status.code(), Some(0), "{}", texto(&s.stderr));
    assert!(texto(&s.stdout).starts_with("parametro;lado;valor;unidade\n"));
}
// Matam os mutantes vivos M38, C01-C08, C10, C12 e C14 (ver revisao1.md).

/// Elementos de planta iguais a até 1e-8 m (mesmo tipo e mesmo sentido).
fn mesmo_elemento(
    a: civil_alinhamento::ElementoPlanta,
    b: civil_alinhamento::ElementoPlanta,
) -> bool {
    use civil_alinhamento::ElementoPlanta::{Arco, Reta};
    let perto = |p: civil_base::Ponto2, q: civil_base::Ponto2| {
        (p.x - q.x).abs() <= 1e-8 && (p.y - q.y).abs() <= 1e-8
    };
    match (a, b) {
        (Reta { a: a1, b: b1 }, Reta { a: a2, b: b2 }) => perto(a1, a2) && perto(b1, b2),
        (
            Arco {
                inicio: i1,
                centro: c1,
                fim: f1,
                horario: h1,
            },
            Arco {
                inicio: i2,
                centro: c2,
                fim: f2,
                horario: h2,
            },
        ) => perto(i1, i2) && perto(c1, c2) && perto(f1, f2) && h1 == h2,
        _ => false,
    }
}

#[test]
fn c1_nomes_eixo_elevacoes_e_avisos_do_exemplo() {
    // uma linha a mais que só gera aviso de leitura («2.000» parece milhar; vale 2, o padrão)
    let texto = format!(
        "{}\nsecao.esquerdo.talude_aterro = 2.000\n",
        texto_do_exemplo()
    );
    let pasta = exemplo().parent().unwrap().to_path_buf();
    let p = Projeto::ler(&texto, &pasta).unwrap();
    assert!(!p.avisos.is_empty(), "o caso precisa de aviso de leitura");
    let cdp = corredor_do_projeto(&p).unwrap();
    let corpo = landxml_do_projeto(&p, "exemplo", Carimbo::de_segundos_unix(0)).unwrap();
    let xml = &corpo.csv;

    // avisos: os do projeto e depois os do cálculo, como corredor_do_projeto
    assert_eq!(corpo.avisos[..cdp.avisos.len()], cdp.avisos[..]);
    assert!(
        corpo.avisos[cdp.avisos.len()..]
            .iter()
            .all(|a| a.starts_with("terreno final: "))
    );
    assert_eq!(corpo.avisos.first(), p.avisos.first());

    let arq = civil_landxml::ler(xml, Some(cdp.origem)).unwrap();
    // nomes (plano §3.7)
    assert_eq!(arq.superficies[0].nome, "Eixo Desvio - TRSul terreno final");
    assert_eq!(arq.superficies[1].nome, "Eixo Desvio - TRSul escavação");
    let al = &arq.alinhamentos[0];
    assert_eq!(al.nome, "Eixo Desvio - TRSul");
    assert_eq!(al.perfis[0].nome, "Greide - TRSul");
    assert!(xml.contains("<Project name=\"exemplo\"/>"));

    // eixo: mesmos elementos, nas mesmas coordenadas, e mesmas estacas
    assert_eq!(al.eixo.elementos().len(), cdp.eixo.elementos().len());
    for (a, b) in al.eixo.elementos().iter().zip(cdp.eixo.elementos()) {
        assert!(mesmo_elemento(a.elemento(), b.elemento()), "{a:?} x {b:?}");
    }
    assert!((al.eixo.estaca_inicial().0 - cdp.eixo.estaca_inicial().0).abs() <= 1e-9);
    assert!((al.eixo.estaca_final().0 - cdp.eixo.estaca_final().0).abs() <= 1e-9);

    // elevMin e elevMax: menor e maior cota da TIN de escavação
    let zs: Vec<f64> = cdp
        .corredor
        .escavacao()
        .triangulos()
        .flatten()
        .map(|q| q.z)
        .collect();
    let zmin = zs.iter().copied().fold(f64::INFINITY, f64::min);
    let zmax = zs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!(
        xml.contains(&format!("elevMin=\"{zmin}\" elevMax=\"{zmax}\"")),
        "{zmin} {zmax}"
    );
}

#[test]
fn c1_erro_do_calculo_leva_os_avisos_da_leitura() {
    let texto = texto_do_exemplo().replace("eixo = Eixo Desvio", "eixo = Nao Existe")
        + "\nsecao.esquerdo.talude_aterro = 2.000\n";
    let pasta = exemplo().parent().unwrap().to_path_buf();
    let p = Projeto::ler(&texto, &pasta).unwrap();
    let e = landxml_do_projeto(&p, "x", Carimbo::de_segundos_unix(0)).unwrap_err();
    assert_eq!(e.codigo, 1);
    assert_eq!(e.avisos, p.avisos);
}

#[test]
fn c2_ficha_limpa_o_material() {
    let texto = texto_do_exemplo().replace(
        "revestimento.material = concreto projetado",
        "revestimento.material = concreto; projetado",
    );
    let pasta = exemplo().parent().unwrap().to_path_buf();
    let p = Projeto::ler(&texto, &pasta).unwrap();
    assert!(ficha_secao_tipo(&p).ends_with("revestimento.material;;concreto, projetado;\n"));
}

#[test]
fn c3_binario_exportar_nome_data_e_mensagem() {
    let caminho = exemplo().to_string_lossy().into_owned();
    let s = rodar_binario(&["exportar", &caminho]);
    let out = texto(&s.stdout);
    assert!(
        out.contains("<Project name=\"projeto-exemplo.txt\"/>"),
        "{out}"
    );
    // a data vem do relógio: não é o instante zero
    assert!(out.contains(" date=\"2") && !out.contains("date=\"1970-01-01\""));
    let s = rodar_binario(&["exportar", &caminho, &caminho]);
    assert!(texto(&s.stderr).contains("`exportar` leva exatamente um argumento"));
    let s = rodar_binario(&["ficha", &caminho, &caminho]);
    assert!(texto(&s.stderr).contains("`ficha` leva exatamente um argumento"));
}

#[test]
fn c5_volumes_iguais_entre_a_superficie_exportada_e_o_corredor() {
    use civil_superficie::integrar;
    let p = projeto_do_exemplo();
    let cdp = corredor_do_projeto(&p).unwrap();
    let s = exportar_do_projeto(&p, "exemplo", Carimbo::de_segundos_unix(0)).unwrap();
    let texto = fs::read_to_string(&p.landxml).unwrap();
    let arq = civil_landxml::ler_tolerante(&texto, Some(cdp.origem)).unwrap();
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
    // (b) o terreno final contra o terreno roda sem erro (sem sobreposição)
    let do_terreno_final = integrar(&terreno, rocha.as_ref(), &s.terreno_final).unwrap();
    let do_corredor = integrar(&terreno, rocha.as_ref(), cdp.corredor.escavacao()).unwrap();
    eprintln!("C5 terreno final colado: {do_terreno_final:?}");
    eprintln!("C5 escavação do corredor: {do_corredor:?}");
    eprintln!("C5 AvisosColagem: {:?}", s.avisos_colagem);
    // (d) a rampa da borda é a diferença; não há valor esperado
    eprintln!(
        "C5 diferença corte_total {} / aterro {}",
        do_terreno_final.corte_total - do_corredor.corte_total,
        do_terreno_final.aterro - do_corredor.aterro
    );
    // (a) em cada triângulo da escavação, a cota do terreno final no baricentro é a da escavação,
    // consultada na coordenada local. As origens são iguais por construção (`colar` devolve na
    // origem de `sobre`), então não há ida e volta pela global: a ida e volta movia o baricentro
    // até 4,7e-10 m, e com a inclinação de 8,3e5 de uma face de 1 mm isso dava 3,8e-4 m de falso
    // desvio. Sem ida e volta, o pior desvio medido é 1,41e-6 m (rodada 3); tolerância 1e-5.
    let origem_e = cdp.corredor.escavacao().origem().ponto();
    let origem_f = s.terreno_final.origem().ponto();
    assert!(
        origem_e.x.to_bits() == origem_f.x.to_bits()
            && origem_e.y.to_bits() == origem_f.y.to_bits(),
        "origens diferentes: {origem_e:?} e {origem_f:?}"
    );
    for [a, b, c] in cdp.corredor.escavacao().triangulos() {
        let bx = (a.x + b.x + c.x) / 3.0;
        let by = (a.y + b.y + c.y) / 3.0;
        let bz = (a.z + b.z + c.z) / 3.0;
        let z = s
            .terreno_final
            .cota(Ponto2::novo(bx, by))
            .expect("baricentro dentro do terreno final");
        assert!(
            (z - bz).abs() <= 1e-5,
            "terreno final {z} x escavação {bz} em ({bx:?}, {by:?})"
        );
    }
    // (c) nenhum par de pontos de mesma planta com cota diferente no LandXML exportado
    let pontos = pontos_p_do_xml(&s.landxml);
    assert_eq!(pares_de_mesma_planta_com_cota_diferente(&pontos), 0);
}

#[test]
fn c6_aviso_de_borda_ajustada_do_exemplo_com_o_numero() {
    let p = projeto_do_exemplo();
    let s = exportar_do_projeto(&p, "exemplo", Carimbo::de_segundos_unix(0)).unwrap();
    let n = s.avisos_colagem.pontos_ajustados_na_borda;
    assert!(n > 0, "{n}");
    let aviso = format!(
        "terreno final: {n} pontos de borda ajustados à cota da escavação (rampa curta entre o terreno e o canal, como o Paste Surface do Civil 3D)"
    );
    assert!(s.avisos.contains(&aviso), "{:?}", s.avisos);
}

#[test]
fn c8_terreno_final_sem_pontos_quase_coincidentes() {
    // pontos que só diferem por arredondamento (até 1e-8 m em planta e 1e-9 m em cota) têm de
    // sair soldados (nas 25 superfícies do XML real, o Civil 3D nunca grava dois pontos assim).
    // A solda de `tol::SOLDA_PLANTA` é 1e-7 m, acima deste limite: o teste confere com folga.
    let p = projeto_do_exemplo();
    let s = exportar_do_projeto(&p, "exemplo", Carimbo::de_segundos_unix(0)).unwrap();
    let mut pts: Vec<(f64, f64, f64)> = s
        .terreno_final
        .triangulos()
        .flatten()
        .map(|q| (q.x, q.y, q.z))
        .collect();
    pts.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.total_cmp(&b.2))
    });
    pts.dedup_by(|a, b| {
        a.0.to_bits() == b.0.to_bits()
            && a.1.to_bits() == b.1.to_bits()
            && a.2.to_bits() == b.2.to_bits()
    });
    let mut pares = 0;
    for (i, a) in pts.iter().enumerate() {
        for b in &pts[i + 1..] {
            if b.0 - a.0 > 1e-8 {
                break;
            }
            let d = (b.0 - a.0).hypot(b.1 - a.1);
            if d <= 1e-8 && (b.2 - a.2).abs() <= 1e-9 {
                pares += 1;
            }
        }
    }
    assert_eq!(pares, 0);
}

#[test]
fn c10_landxml_do_exemplo_sem_dois_p_na_mesma_planta() {
    // Dentro de cada superfície do XML, nenhum par de `P` tem o mesmo norte e leste: o LandXML
    // recusa a superfície inteira com "two of a surface's points share a plan position".
    let p = projeto_do_exemplo();
    let s = exportar_do_projeto(&p, "exemplo", Carimbo::de_segundos_unix(0)).unwrap();
    let superficies: Vec<&str> = s.landxml.split("<Surface ").skip(1).collect();
    assert_eq!(superficies.len(), 2);
    for sup in superficies {
        let mut plantas: Vec<(u64, u64)> = pontos_p_do_xml(sup)
            .iter()
            .map(|q| (q.0.to_bits(), q.1.to_bits()))
            .collect();
        let total = plantas.len();
        plantas.sort();
        plantas.dedup();
        assert_eq!(plantas.len(), total, "dois P na mesma planta");
    }
}

#[test]
fn c11_exemplo_sem_juncao_em_t_e_sem_aviso_de_juncao() {
    // Critério de /tmp/diag/tj.py (em Rust, `juncoes_em_t_por_superficie`). A escavação e o
    // terreno final do exemplo não têm junção em T: a colagem resolve todas, e o aviso não sai.
    let p = projeto_do_exemplo();
    let s = exportar_do_projeto(&p, "exemplo", Carimbo::de_segundos_unix(0)).unwrap();
    let juncoes = juncoes_em_t_por_superficie(&s.landxml);
    assert_eq!(juncoes.len(), 2);
    assert_eq!(juncoes, vec![0, 0], "junções em T no LandXML");
    let n = s.avisos_colagem.juncoes_restantes;
    assert_eq!(n, 0);
    assert!(
        !s.avisos
            .iter()
            .any(|a| a.contains("junções em T não resolvidas"))
    );
}

#[test]
fn c9_terreno_final_do_projeto_bate_com_o_exportar() {
    // O plugin desenha o mesmo terreno final que o `exportar`: mesma escavação que o corredor,
    // os avisos do corredor seguidos dos da colagem, e o mesmo terreno com a escavação colada.
    let p = projeto_do_exemplo();
    let cdp = corredor_do_projeto(&p).unwrap();
    let t = terreno_final_do_projeto(&p).unwrap();
    let s = exportar_do_projeto(&p, "exemplo", Carimbo::de_segundos_unix(0)).unwrap();
    assert_eq!(
        t.corredor.corredor.escavacao().numero_de_triangulos(),
        cdp.corredor.escavacao().numero_de_triangulos()
    );
    let colagem = t.avisos_colagem.as_ref().unwrap();
    let esperados: Vec<String> = cdp
        .avisos
        .iter()
        .cloned()
        .chain(avisos_da_colagem(colagem))
        .collect();
    assert_eq!(t.corredor.avisos, esperados);
    assert_eq!(s.avisos, esperados);
    assert_eq!(
        t.terreno_final.as_ref().unwrap().numero_de_triangulos(),
        s.terreno_final.numero_de_triangulos()
    );
    // caso fixo: a ordem e o prefixo de cada aviso (borda, resolvidas, restantes)
    let fixo = avisos_da_colagem(&AvisosColagem {
        pontos_ajustados_na_borda: 1,
        juncoes_resolvidas: 2,
        juncoes_restantes: 3,
        ..Default::default()
    });
    assert_eq!(fixo.len(), 3);
    assert!(fixo[0].starts_with("terreno final: 1 ponto de borda ajustado à cota"));
    assert!(fixo[1].starts_with("terreno final: 2 junções em T resolvidas"));
    assert!(fixo[2].starts_with("terreno final: 3 junções em T não resolvidas (o LANDXMLIMPORT"));
}

#[test]
fn c7_primeira_superficie_do_xml_e_o_terreno_final() {
    let p = projeto_do_exemplo();
    let cdp = corredor_do_projeto(&p).unwrap();
    let s = exportar_do_projeto(&p, "exemplo", Carimbo::de_segundos_unix(0)).unwrap();
    let arq = civil_landxml::ler(&s.landxml, Some(cdp.origem)).unwrap();
    // a 1ª superfície é o terreno_final devolvido, triângulo a triângulo, menos os que o leitor
    // descarta. `civil_superficie::Tin::de_triangulos` (tin.rs:167, chamado por
    // civil_landxml/src/lib.rs:241) tira os de área em planta com `dobro.abs() * 0.5 < tol::AREA`
    // (contados em `triangulos_degenerados`). O filtro abaixo usa a mesma conta, na mesma ordem.
    // Medido na rodada 2: 5778 triângulos em memória e 5446 lidos; depois do filtro a contagem
    // bate (1ª parte verde). A 2ª parte (cota no XML lido) falha em 221 baricentros da
    // escavação que caem nos buracos deixados pelo descarte; a terra final em memória tem cota
    // em todos eles. Relatório, item c7.
    let lidos: Vec<_> = arq.superficies[0].tin.triangulos().collect();
    let finais: Vec<_> = s
        .terreno_final
        .triangulos()
        .filter(mantido_pelo_leitor)
        .collect();
    assert_eq!(lidos.len(), finais.len());
    for (a, b) in lidos.iter().zip(&finais) {
        for (p, q) in a.iter().zip(b) {
            assert!((p.x - q.x).abs() <= 1e-8, "x: {p:?} e {q:?}");
            assert!((p.y - q.y).abs() <= 1e-8, "y: {p:?} e {q:?}");
            assert!((p.z - q.z).abs() <= 1e-8, "z: {p:?} e {q:?}");
        }
    }
    // no centro de cada triângulo da escavação que o leitor mantém (área ≥ tol::AREA), o terreno
    // final lido tem a cota da escavação. Os que o leitor descarta não têm cota no XML lido (são os
    // 221 buracos da rodada 2), e ficam de fora desta parte. Tolerância 1e-5: nos triângulos
    // mantidos, o pior |zf − ze| medido é 1,41e-6 m (colagem), rodada 3.
    let tf = &arq.superficies[0].tin;
    let esc = cdp.corredor.escavacao();
    for [a, b, c] in esc.triangulos().filter(mantido_pelo_leitor) {
        let m = Ponto2::novo((a.x + b.x + c.x) / 3.0, (a.y + b.y + c.y) / 3.0);
        let (zf, ze) = (tf.cota(m).unwrap(), esc.cota(m).unwrap());
        assert!((zf - ze).abs() <= 1e-5, "{m:?}: {zf} x {ze}");
    }
}

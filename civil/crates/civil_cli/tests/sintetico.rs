//! Projeto sintético completo: terreno ondulado, rocha, eixo com uma curva e perfil com um PIV,
//! gerado com semente fixa e gravado como LandXML em `tests/dados/`. O CSV de `volumes` e o de
//! `hidraulica` são comparados com os arquivos esperados da mesma pasta.
//!
//! Para regerar tudo (só se a mudança for intencional): `CIVIL_CLI_REGERAR=1 cargo test -p
//! civil_cli`, e conferir o resultado.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod comum;

use std::f64::consts::PI;

use civil_cli::executar;
use comum::*;

/// Semente do terreno e da rocha.
const SEMENTE: u64 = 20_261_208;
/// Raio do arco do eixo, em m.
const RAIO: f64 = 60.0;

/// Terreno: plano inclinado, ondas suaves e um ruído de até ±0,15 m por vértice.
fn terreno(x: f64, y: f64, ruido: f64) -> f64 {
    20.0 + 0.02 * x
        + 0.01 * y
        + 1.2 * (x / 17.0).sin()
        + 0.8 * (y / 23.0).cos()
        + 0.3 * (ruido - 0.5)
}

/// Topo de rocha: cerca de 3 m abaixo do terreno, com ondas que às vezes o levam acima do
/// terreno (a seção limita a rocha ao terreno).
fn rocha(x: f64, y: f64, ruido: f64) -> f64 {
    17.0 + 0.02 * x
        + 0.01 * y
        + 1.5 * (y / 31.0).sin()
        + 0.6 * (x / 13.0).cos()
        + 0.4 * (ruido - 0.5)
}

/// Eixo: reta de 80 m para o norte, arco horário de 60° de raio 60 m, reta de 60 m.
/// Devolve (fim da reta 1, centro, fim do arco, fim da reta 2), em coordenadas relativas.
fn pontos_do_eixo() -> [(f64, f64); 4] {
    let fim1 = (0.0, 80.0);
    let centro = (RAIO, 80.0);
    let fim_arco = (
        centro.0 + RAIO * (2.0 * PI / 3.0).cos(),
        centro.1 + RAIO * (2.0 * PI / 3.0).sin(),
    );
    // Azimute final 60° (tangente (sen 60°, cos 60°)).
    let fim2 = (
        fim_arco.0 + 60.0 * (PI / 3.0).sin(),
        fim_arco.1 + 60.0 * (PI / 3.0).cos(),
    );
    [fim1, centro, fim_arco, fim2]
}

fn xml_sintetico() -> String {
    let xs = passos(-60.0, 170.0, 10.0);
    let ys = passos(-40.0, 220.0, 10.0);
    let mut sorteio = Lcg::novo(SEMENTE);
    let topo = xml_superficie("TOPOGRAFIA", &xs, &ys, |x, y| {
        terreno(x, y, sorteio.proximo())
    });
    let mut sorteio = Lcg::novo(SEMENTE + 1);
    let base = xml_superficie("Rocha", &xs, &ys, |x, y| rocha(x, y, sorteio.proximo()));
    let [fim1, centro, fim_arco, fim2] = pontos_do_eixo();
    let comprimento = 80.0 + RAIO * PI / 3.0 + 60.0;
    let eixo = format!(
        "<Alignment name=\"Eixo Desvio\" length=\"{comprimento:.4}\" staStart=\"0\"><CoordGeom>\n\
         <Line><Start>{}</Start><End>{}</End></Line>\n\
         <Curve rot=\"cw\"><Start>{}</Start><Center>{}</Center><End>{}</End></Curve>\n\
         <Line><Start>{}</Start><End>{}</End></Line>\n\
         </CoordGeom><Profile name=\"Perfis\">\n\
         <ProfAlign name=\"Greide\"><PVI>0 15</PVI><PVI>100 14.8</PVI><PVI>{comprimento:.4} 14.4</PVI></ProfAlign>\n\
         </Profile></Alignment>\n",
        ponto_xml(0.0, 0.0),
        ponto_xml(fim1.0, fim1.1),
        ponto_xml(fim1.0, fim1.1),
        ponto_xml(centro.0, centro.1),
        ponto_xml(fim_arco.0, fim_arco.1),
        ponto_xml(fim_arco.0, fim_arco.1),
        ponto_xml(fim2.0, fim2.1),
    );
    xml_arquivo(&[topo, base], &[eixo])
}

const PROJETO: &str = "\
# Projeto sintético completo (terreno ondulado, rocha, eixo com uma curva, um PIV).
landxml = sintetico.xml
superficie.terreno = TOPOGRAFIA
superficie.rocha = Rocha
eixo = Eixo Desvio
perfil = Greide

estacas.intervalo = 20

secao.largura_fundo = 6
secao.faixa_busca = 100
secao.talude_rocha = 0,25
secao.talude_solo = 1,5
secao.direito.talude_solo = 2
secao.talude_aterro = 2
secao.berma_rocha_altura = 5
secao.berma_rocha_largura = 3
secao.berma_solo_altura = 4
secao.berma_solo_largura = 2
secao.largura_transicao = 1,5

revestimento.espessura_fundo = 0,15
revestimento.espessura_taludes = 0,10
revestimento.altura = 3
revestimento.material = concreto projetado

hidraulica.vazao = 40
canal.n = 0,018
";

#[test]
fn arquivos_de_dados_conferem() {
    conferir_ou_gravar("sintetico.xml", &xml_sintetico());
    conferir_ou_gravar("sintetico.txt", PROJETO);
}

#[test]
fn volumes_conferem_com_o_arquivo_esperado() {
    conferir_ou_gravar("sintetico.xml", &xml_sintetico());
    conferir_ou_gravar("sintetico.txt", PROJETO);
    let saida = executar(&["volumes".to_owned(), caminho_dados("sintetico.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    conferir_ou_gravar("esperado_volumes.csv", &saida.stdout);
    println!("{}", saida.stderr);
    // O revestimento deixa uma cunha pequena em cada lado: o aviso escreve a área com vírgula
    // decimal e 4 casas (por exemplo `0,0125 m²`), nunca com ponto.
    let cunhas: Vec<&str> = saida
        .stderr
        .lines()
        .filter(|l| l.contains("com cunha de "))
        .collect();
    assert!(!cunhas.is_empty(), "{}", saida.stderr);
    for l in cunhas {
        let area = l
            .split("com cunha de ")
            .nth(1)
            .and_then(|r| r.split(" m²").next())
            .unwrap();
        let (inteira, fracao) = area.split_once(',').unwrap_or_else(|| panic!("{l}"));
        assert!(
            inteira.bytes().all(|b| b.is_ascii_digit())
                && fracao.len() == 4
                && fracao.bytes().all(|b| b.is_ascii_digit()),
            "{l}"
        );
    }
}

/// O stderr do `volumes` no sintético, pelo binário, é igual ao arquivo gravado: pega mensagem
/// com espaço sobrando ou texto trocado, que o teste de CSV não vê.
#[test]
fn stderr_volumes_sintetico_igual_ao_gravado() {
    conferir_ou_gravar("sintetico.xml", &xml_sintetico());
    conferir_ou_gravar("sintetico.txt", PROJETO);
    let saida = rodar_binario(&["volumes", &caminho_dados("sintetico.txt")]);
    assert_eq!(saida.status.code(), Some(0), "{}", texto(&saida.stderr));
    let err = texto(&saida.stderr);
    conferir_ou_gravar("esperado_volumes_sintetico.stderr", &err);
    // Nenhuma linha do aviso pode ter dois espaços seguidos (sobra de indentação numa quebra).
    for l in err.lines() {
        assert!(!l.contains("  "), "{l}");
    }
    let cunhas: Vec<&str> = err.lines().filter(|l| l.contains("cunha de ")).collect();
    assert!(!cunhas.is_empty(), "{err}");
    for l in &cunhas {
        assert!(l.contains("sobre o topo do revestimento ("), "{l}");
    }
}

#[test]
fn hidraulica_confere_com_o_arquivo_esperado() {
    conferir_ou_gravar("sintetico.xml", &xml_sintetico());
    conferir_ou_gravar("sintetico.txt", PROJETO);
    let saida = executar(&["hidraulica".to_owned(), caminho_dados("sintetico.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    conferir_ou_gravar("esperado_hidraulica.csv", &saida.stdout);
    println!("{}", saida.stderr);
}

/// O exemplo comentado (`exemplos/projeto-exemplo.txt`) roda sobre o mesmo LandXML sintético e
/// tem os mesmos parâmetros do projeto de teste: o CSV de volumes é idêntico ao esperado, e o da
/// hidráulica começa com a tabela do canal esperada, seguida do circuito de adução.
#[test]
fn exemplo_comentado_roda_sobre_o_sintetico() {
    let exemplo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("exemplos/projeto-exemplo.txt")
        .to_string_lossy()
        .into_owned();
    let esperado_volumes = std::fs::read_to_string(caminho_dados("esperado_volumes.csv")).unwrap();
    let v = executar(&["volumes".to_owned(), exemplo.clone()]);
    assert_eq!(v.codigo, 0, "{}", v.stderr);
    assert_eq!(v.stdout, esperado_volumes);
    let esperado_canal = std::fs::read_to_string(caminho_dados("esperado_hidraulica.csv")).unwrap();
    let h = executar(&["hidraulica".to_owned(), exemplo]);
    assert_eq!(h.codigo, 0, "{}", h.stderr);
    assert!(
        h.stdout
            .starts_with(&format!("{esperado_canal}\nrotulo;tipo;perda_m;aviso\n")),
        "{}",
        h.stdout
    );
    assert!(h.stdout.contains("\nTOTAL;;") && h.stdout.contains("\nQUEDA_LIQUIDA;;"));
}

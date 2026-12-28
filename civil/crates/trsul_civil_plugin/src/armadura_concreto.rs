//! Concreto guardado no desenho (Parte C2a).
//!
//! As peças de concreto lidas do IFC ficam no XRecord `ARMADURA_CONCRETO`, no dicionário
//! `TRSUL_CIVIL` (o mesmo das armaduras). A Parte C2b corta essas peças com o plano de corte.
//!
//! Formato (esquema 1). A 1ª entrada é o código 70, `Int16` = 1. Depois vêm só entradas de texto
//! (código 1), uma linha cada:
//!
//! - `P|<id>|<tipo>|<nome>`: começa uma peça;
//! - `S`: começa um sólido da peça atual;
//! - `V`: começa uma abertura da peça atual;
//! - `F|x,y,z;x,y,z;…`: começa uma face do sólido ou da abertura atual; os pontos são o laço de fora;
//! - `H|x,y,z;…`: começa um furo (laço seguinte) da face atual;
//! - `+|x,y,z;…`: continua o laço atual, quando ele tem mais de 400 pontos.
//!
//! Cada número sai com o `Display` do `f64` (o texto mais curto que volta ao mesmo valor), sem
//! arredondar. Cada linha leva no máximo 400 pontos, porque o DWG corta em silêncio uma string de
//! XRecord acima de 65 535 caracteres. Em `id`, `tipo` e `nome`, `|` vira `/` e quebra de linha
//! vira espaço.
//!
//! As peças BIM (TRS_PILAR etc.) entram como concreto pela malha, sem ser gravadas aqui.

use std::path::Path;

use aco_lista::LeituraConcreto;
use aco_lista::concreto::{FaceConcreto, Laco, PecaConcreto, SolidoConcreto};
use civil_bim::{MalhaBim, gerar_malha};
use ocs_plugin_api::host::{HostApi, XRecordEntry, XRecordValue};

use crate::bim;
use crate::concreto_registro;
use crate::projeto_dwg::DICIONARIO;

/// Nome do XRecord do concreto no dicionário `TRSUL_CIVIL`.
pub(crate) const NOME_CONCRETO: &str = "ARMADURA_CONCRETO";
/// Versão do esquema do XRecord `ARMADURA_CONCRETO`.
pub(crate) const VERSAO_ESQUEMA_CONCRETO: i16 = 1;
/// Pontos por linha de `F|`, `H|` ou `+|`.
const PONTOS_POR_LINHA: usize = 400;
/// Avisos do leitor do IFC que saem no histórico; o resto vira uma linha de contagem.
const MAX_AVISOS_CONCRETO: usize = 20;
/// Caracteres da linha que entram na mensagem de erro de leitura.
const TRECHO_NA_MENSAGEM: usize = 60;

/// Onde a próxima linha `F|`, `H|` ou `+|` aponta: no sólido ou na abertura atual da peça.
#[derive(Clone, Copy)]
enum Alvo {
    Solido,
    Abertura,
}

/// Monta as entradas do XRecord `ARMADURA_CONCRETO`. Erro, sem entradas, se alguma coordenada
/// não é finita, se uma peça não tem id ou se uma linha passa do limite de texto do DWG.
pub(crate) fn pecas_para_entradas(pecas: &[PecaConcreto]) -> Result<Vec<XRecordEntry>, String> {
    let mut entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA_CONCRETO)];
    for peca in pecas {
        let inicio = entradas.len();
        let cabeca = format!(
            "P|{}|{}|{}",
            limpar_campo(&peca.id),
            limpar_campo(&peca.tipo),
            limpar_campo(&peca.nome)
        );
        entradas.push(XRecordEntry::string(1, cabeca));
        for solido in &peca.solidos {
            entradas.push(XRecordEntry::string(1, "S".to_owned()));
            for face in solido {
                entradas.extend(linhas_da_face(face, &peca.id)?);
            }
        }
        for abertura in &peca.aberturas {
            entradas.push(XRecordEntry::string(1, "V".to_owned()));
            for face in abertura {
                entradas.extend(linhas_da_face(face, &peca.id)?);
            }
        }
        if peca.id.is_empty() {
            return Err("peça de concreto sem identificador".to_owned());
        }
        if entradas.iter().skip(inicio).any(texto_grande_demais) {
            return Err(format!(
                "texto grande demais para o desenho na peça {}",
                peca.id
            ));
        }
    }
    Ok(entradas)
}

/// Lê as entradas do XRecord `ARMADURA_CONCRETO` de forma estrita: qualquer desvio do formato é
/// erro, com a linha que causou (até 60 caracteres).
pub(crate) fn entradas_para_pecas(entradas: &[XRecordEntry]) -> Result<Vec<PecaConcreto>, String> {
    let Some(primeira) = entradas.first() else {
        return Err("XRecord de concreto vazio".to_owned());
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(v)) if *v == VERSAO_ESQUEMA_CONCRETO => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!(
                "esquema de concreto {v} desconhecido (esperado {VERSAO_ESQUEMA_CONCRETO})"
            ));
        }
        _ => return Err("XRecord de concreto sem versão (código 70)".to_owned()),
    }

    let mut pecas: Vec<PecaConcreto> = Vec::new();
    let mut ativo: Option<Alvo> = None;
    for entrada in entradas.iter().skip(1) {
        let (1, XRecordValue::String(linha)) = (entrada.code, &entrada.value) else {
            return Err("entrada que não é texto no XRecord de concreto".to_owned());
        };
        aplicar_linha(linha, &mut pecas, &mut ativo)?;
    }
    Ok(pecas)
}

/// Grava (cria ou substitui) o XRecord `ARMADURA_CONCRETO` com as peças dadas.
pub(crate) fn gravar_concreto_dwg(
    host: &mut dyn HostApi,
    pecas: &[PecaConcreto],
) -> Result<(), String> {
    let entradas = pecas_para_entradas(pecas).map_err(|e| format!("não gravou o concreto: {e}"))?;
    let resultado = if host.read_xrecord(DICIONARIO, NOME_CONCRETO).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_CONCRETO, entradas)
    } else {
        host.create_xrecord(DICIONARIO, NOME_CONCRETO, entradas)
    };
    resultado
        .map(|_| ())
        .map_err(|e| format!("não gravou o concreto: {e}"))
}

/// Lê o concreto do XRecord do desenho. Sem o XRecord, devolve vazio.
pub(crate) fn ler_concreto_dwg(host: &dyn HostApi) -> Result<Vec<PecaConcreto>, String> {
    let Ok(entradas) = host.read_xrecord(DICIONARIO, NOME_CONCRETO) else {
        return Ok(Vec::new());
    };
    entradas_para_pecas(&entradas)
        .map_err(|motivo| format!("concreto do desenho ilegível ({motivo})"))
}

/// Peça de concreto de uma malha BIM: um sólido só, uma face por triângulo, sem aberturas.
/// Triângulo com índice fora da lista de vértices é pulado.
pub(crate) fn malha_para_peca(id: &str, tipo: &str, malha: &MalhaBim) -> PecaConcreto {
    let mut solido: SolidoConcreto = Vec::new();
    for triangulo in &malha.faces_triangulares {
        let [i, j, k] = *triangulo;
        let (Some(a), Some(b), Some(c)) = (
            malha.vertices.get(i),
            malha.vertices.get(j),
            malha.vertices.get(k),
        ) else {
            continue;
        };
        let laco: Laco = vec![*a, *b, *c];
        let face: FaceConcreto = vec![laco];
        solido.push(face);
    }
    PecaConcreto {
        id: id.to_owned(),
        tipo: tipo.to_owned(),
        nome: id.to_owned(),
        solidos: vec![solido],
        aberturas: Vec::new(),
    }
}

/// Peças BIM do projeto ativo como concreto, e os avisos das que não saem. Sem projeto BIM, vazio.
pub(crate) fn pecas_bim(host: &dyn HostApi) -> (Vec<PecaConcreto>, Vec<String>) {
    // Sem XRecord do projeto, só o concreto de sólido livre (TRS_CONCRETO) traz peça.
    let sem_livres = concreto_registro::ids_livres(host).is_empty();
    match bim::ler_projeto_xrecord(host) {
        Ok(None) if sem_livres => (Vec::new(), Vec::new()),
        Err(motivo) => (
            Vec::new(),
            vec![format!("peças BIM fora do corte: {motivo}")],
        ),
        Ok(_) => {
            let projeto = match bim::carregar_projeto_ativo(host) {
                Ok(projeto) => projeto,
                Err(motivo) => {
                    return (
                        Vec::new(),
                        vec![format!("peças BIM fora do corte: {motivo}")],
                    );
                }
            };
            let mut pecas = Vec::new();
            let mut avisos = Vec::new();
            for elemento in &projeto.elementos {
                match gerar_malha(elemento) {
                    Ok(malha) => pecas.push(malha_para_peca(
                        elemento.id(),
                        elemento.tipo().rotulo(),
                        &malha,
                    )),
                    Err(e) => {
                        avisos.push(format!("peça BIM `{}` fora do corte: {e}", elemento.id()))
                    }
                }
            }
            (pecas, avisos)
        }
    }
}

/// Peças do XRecord (erro sobe) seguidas das peças BIM; os avisos são os do BIM.
pub(crate) fn pecas_do_desenho(
    host: &dyn HostApi,
) -> Result<(Vec<PecaConcreto>, Vec<String>), String> {
    let mut pecas = ler_concreto_dwg(host)?;
    let (bim_pecas, avisos) = pecas_bim(host);
    pecas.extend(bim_pecas);
    Ok((pecas, avisos))
}

/// Lê o concreto de um arquivo IFC.
pub(crate) fn ler_concreto_do_arquivo(caminho: &Path) -> Result<LeituraConcreto, String> {
    let conteudo =
        std::fs::read_to_string(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    aco_lista::ler_ifc_concreto(&conteudo).map_err(|e| e.to_string())
}

/// Conta (peças, sólidos, aberturas).
pub(crate) fn contar(pecas: &[PecaConcreto]) -> (usize, usize, usize) {
    let solidos = pecas.iter().map(|p| p.solidos.len()).sum();
    let aberturas = pecas.iter().map(|p| p.aberturas.len()).sum();
    (pecas.len(), solidos, aberturas)
}

/// Linhas `aviso: concreto: …` do histórico: no máximo 20 avisos, e depois uma linha com quantos
/// ficaram de fora.
pub(crate) fn linhas_avisos_concreto(avisos: &[String]) -> Vec<String> {
    let mut linhas: Vec<String> = avisos
        .iter()
        .take(MAX_AVISOS_CONCRETO)
        .map(|aviso| format!("aviso: concreto: {aviso}"))
        .collect();
    let de_fora = avisos.len().saturating_sub(MAX_AVISOS_CONCRETO);
    if de_fora > 0 {
        linhas.push(format!("aviso: concreto: e mais {de_fora} avisos"));
    }
    linhas
}

/// `true` se o DWG cortaria a string em silêncio (acima de 65 535 unidades UTF-16, acadrust `cc68c44`).
/// Número muito pequeno ou muito grande sai por extenso no `Display`, por isso conta o texto final.
pub(crate) fn texto_grande_demais(entrada: &XRecordEntry) -> bool {
    matches!(&entrada.value, XRecordValue::String(texto) if texto.encode_utf16().count() > usize::from(u16::MAX))
}

/// Tira o que o formato usa como separador: `|` vira `/`, quebra de linha vira espaço.
pub(crate) fn limpar_campo(texto: &str) -> String {
    texto
        .chars()
        .map(|c| match c {
            '|' => '/',
            '\r' | '\n' => ' ',
            outro => outro,
        })
        .collect()
}

/// Linhas de uma face: o laço de fora (`F|`) e os furos (`H|`). Laço de fora vazio: a face inteira
/// não sai. Furo vazio não sai.
fn linhas_da_face(face: &FaceConcreto, id: &str) -> Result<Vec<XRecordEntry>, String> {
    let Some((fora, furos)) = face.split_first() else {
        return Ok(Vec::new());
    };
    if fora.is_empty() {
        return Ok(Vec::new());
    }
    let mut entradas = Vec::new();
    for linha in linhas_do_laco("F", fora, id)? {
        entradas.push(XRecordEntry::string(1, linha));
    }
    for furo in furos.iter().filter(|furo| !furo.is_empty()) {
        for linha in linhas_do_laco("H", furo, id)? {
            entradas.push(XRecordEntry::string(1, linha));
        }
    }
    Ok(entradas)
}

/// Linhas de um laço: a 1ª com `inicio` (`F` ou `H`), as seguintes com `+`, de até 400 pontos.
fn linhas_do_laco(inicio: &str, laco: &Laco, id: &str) -> Result<Vec<String>, String> {
    let mut linhas = Vec::new();
    for (n, trecho) in laco.chunks(PONTOS_POR_LINHA).enumerate() {
        let prefixo = if n == 0 { inicio } else { "+" };
        let mut pontos = Vec::with_capacity(trecho.len());
        for ponto in trecho {
            let [x, y, z] = *ponto;
            if ![x, y, z].iter().all(|c| c.is_finite()) {
                return Err(format!("concreto com coordenada não finita na peça {id}"));
            }
            pontos.push(format!("{x},{y},{z}"));
        }
        linhas.push(format!("{prefixo}|{}", pontos.join(";")));
    }
    Ok(linhas)
}

/// Aplica uma linha de texto ao que já foi lido. Mantém a peça atual e o alvo (sólido ou
/// abertura) para as linhas que vêm depois.
fn aplicar_linha(
    linha: &str,
    pecas: &mut Vec<PecaConcreto>,
    ativo: &mut Option<Alvo>,
) -> Result<(), String> {
    if linha == "S" || linha == "V" {
        let peca = pecas
            .last_mut()
            .ok_or_else(|| erro_de_linha("S ou V antes de uma peça (P|)", linha))?;
        let alvo = if linha == "S" {
            peca.solidos.push(Vec::new());
            Alvo::Solido
        } else {
            peca.aberturas.push(Vec::new());
            Alvo::Abertura
        };
        *ativo = Some(alvo);
        return Ok(());
    }
    if let Some(resto) = linha.strip_prefix("P|") {
        let campos: Vec<&str> = resto.split('|').collect();
        let [id, tipo, nome] = campos.as_slice() else {
            return Err(erro_de_linha("P| sem exatamente 3 campos", linha));
        };
        if id.is_empty() {
            return Err(erro_de_linha("P| com id vazio", linha));
        }
        pecas.push(PecaConcreto {
            id: (*id).to_owned(),
            tipo: (*tipo).to_owned(),
            nome: (*nome).to_owned(),
            solidos: Vec::new(),
            aberturas: Vec::new(),
        });
        *ativo = None;
        return Ok(());
    }

    let Some((prefixo, texto_pontos)) = linha.split_once('|') else {
        return Err(erro_de_linha("linha com prefixo desconhecido", linha));
    };
    if !matches!(prefixo, "F" | "H" | "+") {
        return Err(erro_de_linha("linha com prefixo desconhecido", linha));
    }
    let pontos = ler_pontos(texto_pontos).map_err(|motivo| erro_de_linha(motivo, linha))?;
    if pontos.is_empty() {
        return Err(erro_de_linha("linha F|, H| ou +| sem nenhum ponto", linha));
    }
    let alvo = ativo.ok_or_else(|| erro_de_linha("F, H ou + antes de um S ou V", linha))?;
    let peca = pecas
        .last_mut()
        .ok_or_else(|| erro_de_linha("F, H ou + antes de uma peça (P|)", linha))?;
    let solido = match alvo {
        Alvo::Solido => peca.solidos.last_mut(),
        Alvo::Abertura => peca.aberturas.last_mut(),
    }
    .ok_or_else(|| erro_de_linha("F, H ou + antes de um S ou V", linha))?;

    match prefixo {
        "F" => solido.push(vec![pontos]),
        "H" => {
            let face = solido
                .last_mut()
                .ok_or_else(|| erro_de_linha("H antes de um F", linha))?;
            face.push(pontos);
        }
        _ => {
            let laco = solido
                .last_mut()
                .and_then(|face| face.last_mut())
                .ok_or_else(|| erro_de_linha("+ sem laço aberto", linha))?;
            laco.extend(pontos);
        }
    }
    Ok(())
}

/// Lê `x,y,z;x,y,z;…`. Erro com o motivo (curto) se algum ponto não tem 3 números finitos.
fn ler_pontos(texto: &str) -> Result<Laco, &'static str> {
    if texto.is_empty() {
        return Ok(Vec::new());
    }
    let mut pontos = Vec::new();
    for ponto in texto.split(';') {
        let partes: Vec<&str> = ponto.split(',').collect();
        let [x, y, z] = partes.as_slice() else {
            return Err("ponto que não tem exatamente 3 números");
        };
        pontos.push([numero(x)?, numero(y)?, numero(z)?]);
    }
    Ok(pontos)
}

/// Lê um número finito. Texto que não lê ou `NaN`/`inf` é erro.
fn numero(texto: &str) -> Result<f64, &'static str> {
    let valor: f64 = texto.parse().map_err(|_| "número que não lê")?;
    if valor.is_finite() {
        Ok(valor)
    } else {
        Err("número que não é finito")
    }
}

/// Mensagem de erro de leitura, com os primeiros 60 caracteres da linha.
fn erro_de_linha(motivo: &str, linha: &str) -> String {
    let trecho: String = linha.chars().take(TRECHO_NA_MENSAGEM).collect();
    format!("{motivo}: «{trecho}»")
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::armaduras::{COMANDO_IFC, NOME_XRECORD, executar_ifc_com_caminho};
    use crate::teste_host::FakeHost;
    use aco_lista::concreto::cortar_concreto;
    use aco_lista::corte::PlanoDeCorte;
    use civil_bim::{ElementoBim, MaterialConcreto};
    use ocs_plugin_api::host::Handle;

    /// IFC só de concreto (6 peças, 3 avisos), do `aco_lista`.
    const IFC_CONCRETO: &str = include_str!("../../aco_lista/tests/dados/concreto_sintetico.ifc");
    /// IFC só de barras (5 barras, nenhuma peça de concreto).
    const IFC_BARRAS: &str = include_str!("../../aco_lista/tests/dados/eixos_sintetico.ifc");

    fn peca(
        id: &str,
        solidos: Vec<SolidoConcreto>,
        aberturas: Vec<SolidoConcreto>,
    ) -> PecaConcreto {
        PecaConcreto {
            id: id.to_owned(),
            tipo: "Viga".to_owned(),
            nome: id.to_owned(),
            solidos,
            aberturas,
        }
    }

    /// Um sólido de uma face com o laço de `n` pontos (x = i, y e z fixos).
    fn solido_com_laco(n: usize) -> SolidoConcreto {
        let laco: Laco = (0..n).map(|i| [i as f64, 2.0, 0.5]).collect();
        vec![vec![laco]]
    }

    /// Sequência de bits de todas as coordenadas, na ordem de leitura.
    fn bits(pecas: &[PecaConcreto]) -> Vec<u64> {
        let mut saida = Vec::new();
        for peca in pecas {
            for solido in peca.solidos.iter().chain(peca.aberturas.iter()) {
                for face in solido {
                    for laco in face {
                        for ponto in laco {
                            saida.extend(ponto.iter().map(|c| c.to_bits()));
                        }
                    }
                }
            }
        }
        saida
    }

    fn ida_e_volta(pecas: &[PecaConcreto]) -> Vec<PecaConcreto> {
        let entradas = pecas_para_entradas(pecas).unwrap();
        entradas_para_pecas(&entradas).unwrap()
    }

    fn linhas_texto(entradas: &[XRecordEntry]) -> Vec<String> {
        entradas
            .iter()
            .filter_map(|e| match &e.value {
                XRecordValue::String(t) => Some(t.clone()),
                _ => None,
            })
            .collect()
    }

    fn erro_de<T>(resultado: Result<T, String>) -> String {
        match resultado {
            Ok(_) => panic!("devia dar erro"),
            Err(motivo) => motivo,
        }
    }

    /// XRecord de concreto montado à mão: esquema 1 e as linhas dadas.
    fn com_esquema(linhas: &[&str]) -> Vec<XRecordEntry> {
        let mut entradas = vec![XRecordEntry::int16(70, 1)];
        entradas.extend(
            linhas
                .iter()
                .map(|l| XRecordEntry::string(1, (*l).to_owned())),
        );
        entradas
    }

    fn pilar(id: &str, x: f64) -> ElementoBim {
        ElementoBim::PilarRetangular {
            id: id.to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [x, 2.0, 0.0],
            largura: 0.3,
            profundidade: 0.4,
            altura: 3.0,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        }
    }

    fn area(pontos: &[[f64; 2]]) -> f64 {
        let n = pontos.len();
        let soma: f64 = (0..n)
            .map(|i| {
                let a = pontos[i];
                let b = pontos[(i + 1) % n];
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        soma.abs() / 2.0
    }

    fn pasta_teste(nome: &str) -> std::path::PathBuf {
        let pasta =
            std::env::temp_dir().join(format!("trsul-concreto-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        pasta
    }

    fn gravar_ifc(nome: &str, texto: &str) -> std::path::PathBuf {
        let caminho = pasta_teste(nome).join(format!("{nome}.ifc"));
        std::fs::write(&caminho, texto).unwrap();
        caminho
    }

    fn host_novo() -> FakeHost {
        FakeHost {
            cria_camadas: true,
            ..FakeHost::default()
        }
    }

    #[test]
    fn ida_e_volta_exata() {
        let tricky = [
            650_000.123_456_789_1,
            7_000_000.987_654_321,
            -0.1,
            1e-7,
            0.1 + 0.2,
        ];
        let laco_fora: Laco = vec![
            [tricky[0], tricky[1], tricky[2]],
            [tricky[3], tricky[4], tricky[0]],
            [tricky[1], tricky[2], tricky[3]],
        ];
        let furo: Laco = vec![
            [tricky[4], tricky[4], tricky[3]],
            [tricky[2], tricky[0], tricky[1]],
            [tricky[3], tricky[1], tricky[4]],
        ];
        let face_com_furo: FaceConcreto = vec![laco_fora, furo];
        let face_simples: FaceConcreto =
            vec![vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]]];
        let solido_a: SolidoConcreto = vec![face_com_furo];
        let solido_b: SolidoConcreto = vec![face_simples.clone(), face_simples];
        let abertura: SolidoConcreto = vec![vec![vec![
            [2.0, 2.0, 2.0],
            [3.0, 2.0, 2.0],
            [3.0, 3.0, 2.0],
        ]]];
        let mut p1 = peca("V1", vec![solido_a, solido_b], vec![abertura]);
        p1.nome = "Viga | V1".to_owned();
        let p2 = peca("P2", Vec::new(), Vec::new());
        let entrada = vec![p1.clone(), p2.clone()];

        let volta = ida_e_volta(&entrada);

        assert_eq!(volta.len(), 2);
        assert_eq!(bits(&volta), bits(&entrada));
        assert_eq!(volta[0].nome, "Viga / V1");
        assert_eq!(volta[0].id, p1.id);
        assert_eq!(volta[0].tipo, p1.tipo);
        assert_eq!(volta[1], p2);
    }

    #[test]
    fn esquema_na_1a_entrada() {
        let entradas =
            pecas_para_entradas(&[peca("A", vec![solido_com_laco(3)], Vec::new())]).unwrap();
        assert_eq!(entradas[0].code, 70);
        assert!(matches!(entradas[0].value, XRecordValue::Int16(1)));
        assert!(
            entradas[1..]
                .iter()
                .all(|e| e.code == 1 && matches!(e.value, XRecordValue::String(_)))
        );
    }

    #[test]
    fn laco_longo_em_linhas() {
        let laco: Laco = (0..1000)
            .map(|i| [i as f64 + 0.123_456_789_012_345, 7_000_000.5, 3.0])
            .collect();
        let entrada = vec![peca("L", vec![vec![vec![laco]]], Vec::new())];

        let entradas = pecas_para_entradas(&entrada).unwrap();
        let linhas = linhas_texto(&entradas);
        let fs: Vec<&String> = linhas.iter().filter(|l| l.starts_with("F|")).collect();
        let mais: Vec<&String> = linhas.iter().filter(|l| l.starts_with("+|")).collect();
        assert_eq!(fs.len(), 1);
        assert_eq!(fs[0].matches(';').count() + 1, 400);
        assert_eq!(mais.len(), 2);
        assert_eq!(mais[0].matches(';').count() + 1, 400);
        assert_eq!(mais[1].matches(';').count() + 1, 200);
        assert!(linhas.iter().all(|l| l.chars().count() <= 60_000));
        assert_eq!(bits(&ida_e_volta(&entrada)), bits(&entrada));
    }

    #[test]
    fn laco_de_400_e_401() {
        let quatrocentos = linhas_texto(
            &pecas_para_entradas(&[peca("A", vec![solido_com_laco(400)], Vec::new())]).unwrap(),
        );
        assert_eq!(
            quatrocentos.iter().filter(|l| l.starts_with("F|")).count(),
            1
        );
        assert_eq!(
            quatrocentos.iter().filter(|l| l.starts_with("+|")).count(),
            0
        );

        let quatrocentos_e_um = linhas_texto(
            &pecas_para_entradas(&[peca("A", vec![solido_com_laco(401)], Vec::new())]).unwrap(),
        );
        let fs: Vec<&String> = quatrocentos_e_um
            .iter()
            .filter(|l| l.starts_with("F|"))
            .collect();
        let mais: Vec<&String> = quatrocentos_e_um
            .iter()
            .filter(|l| l.starts_with("+|"))
            .collect();
        assert_eq!(fs[0].matches(';').count() + 1, 400);
        assert_eq!(mais.len(), 1);
        assert_eq!(mais[0].matches(';').count() + 1, 1);
    }

    #[test]
    fn furo_longo() {
        let fora: Laco = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]];
        let furo: Laco = (0..450)
            .map(|i| [1.0 + i as f64 * 0.001, 2.0, 0.0])
            .collect();
        let entrada = vec![peca("F", vec![vec![vec![fora, furo]]], Vec::new())];

        let linhas = linhas_texto(&pecas_para_entradas(&entrada).unwrap());
        let hs: Vec<&String> = linhas.iter().filter(|l| l.starts_with("H|")).collect();
        let mais: Vec<&String> = linhas.iter().filter(|l| l.starts_with("+|")).collect();
        assert_eq!(hs.len(), 1);
        assert_eq!(hs[0].matches(';').count() + 1, 400);
        assert_eq!(mais.len(), 1);
        assert_eq!(mais[0].matches(';').count() + 1, 50);

        let volta = ida_e_volta(&entrada);
        assert_eq!(volta[0].solidos[0][0].len(), 2);
        assert_eq!(volta[0].solidos[0][0][1].len(), 450);
        assert_eq!(bits(&volta), bits(&entrada));
    }

    #[test]
    fn texto_acima_do_limite_do_dwg_recusa() {
        // m1: o DWG corta string acima de 65 535 unidades UTF-16; a gravação recusa em vez de cortar.
        let mut grande = peca("F", Vec::new(), Vec::new());
        grande.nome = "a".repeat(65_600);
        assert!(erro_de(pecas_para_entradas(&[grande])).contains("texto grande demais"));
    }

    #[test]
    fn texto_no_limite_do_dwg_passa() {
        // A linha `P|F|Viga|` tem 9 unidades: 65 526 letras dão 65 535 (passa); uma a mais, não.
        let mut no_limite = peca("F", Vec::new(), Vec::new());
        no_limite.nome = "a".repeat(65_526);
        assert!(pecas_para_entradas(std::slice::from_ref(&no_limite)).is_ok());
        no_limite.nome = "a".repeat(65_527);
        assert!(pecas_para_entradas(&[no_limite]).is_err());
    }

    #[test]
    fn id_vazio_recusa() {
        let p = peca("", Vec::new(), Vec::new());
        assert!(erro_de(pecas_para_entradas(&[p])).contains("sem identificador"));
    }

    #[test]
    fn limite_conta_unidades_utf16_nao_bytes() {
        // 40 000 letras de 2 bytes em UTF-8 têm 40 000 unidades UTF-16: passam (80 000 bytes não contam).
        let mut acentuado = peca("F", Vec::new(), Vec::new());
        acentuado.nome = "ç".repeat(40_000);
        assert!(pecas_para_entradas(&[acentuado]).is_ok());
    }

    #[test]
    fn nao_finito_recusa() {
        let com_nan = vec![peca(
            "NAN1",
            vec![vec![vec![vec![[f64::NAN, 0.0, 0.0]]]]],
            Vec::new(),
        )];
        let com_inf = vec![peca(
            "INF1",
            vec![vec![vec![vec![[0.0, f64::INFINITY, 0.0]]]]],
            Vec::new(),
        )];
        let motivo_nan = erro_de(pecas_para_entradas(&com_nan));
        let motivo_inf = erro_de(pecas_para_entradas(&com_inf));
        assert!(motivo_nan.contains("NAN1"), "{motivo_nan}");
        assert!(motivo_inf.contains("INF1"), "{motivo_inf}");
        let motivo_gravar = erro_de(gravar_concreto_dwg(&mut FakeHost::default(), &com_nan));
        assert!(
            motivo_gravar.starts_with("não gravou o concreto: "),
            "{motivo_gravar}"
        );
    }

    #[test]
    fn leitura_estrita() {
        let casos: Vec<(&str, Vec<XRecordEntry>)> = vec![
            ("lista vazia", Vec::new()),
            (
                "1ª entrada texto",
                vec![XRecordEntry::string(1, "P|a|b|c".to_owned())],
            ),
            ("esquema 2", vec![XRecordEntry::int16(70, 2)]),
            (
                "entrada não texto",
                vec![XRecordEntry::int16(70, 1), XRecordEntry::int16(1, 5)],
            ),
            ("prefixo X", com_esquema(&["X|1,2,3"])),
            ("código 71 na 1ª", vec![XRecordEntry::int16(71, 1)]),
            (
                "linha com código 2",
                vec![
                    XRecordEntry::int16(70, 1),
                    XRecordEntry::string(1, "P|a|b|c".to_owned()),
                    XRecordEntry::string(2, "S".to_owned()),
                ],
            ),
            ("P com 2 campos", com_esquema(&["P|a|b"])),
            ("P com 4 campos", com_esquema(&["P|a|b|c|d"])),
            ("P com id vazio", com_esquema(&["P||b|c"])),
            ("S antes de P", com_esquema(&["S"])),
            ("V antes de P", com_esquema(&["V"])),
            ("F antes de S", com_esquema(&["P|a|b|c", "F|0,0,0"])),
            (
                "H antes de F",
                com_esquema(&["P|a|b|c", "S", "H|0,0,0;1,0,0"]),
            ),
            ("+ sem laço", com_esquema(&["P|a|b|c", "S", "+|0,0,0"])),
            (
                "ponto com 2 números",
                com_esquema(&["P|a|b|c", "S", "F|0,0"]),
            ),
            (
                "número que não lê",
                com_esquema(&["P|a|b|c", "S", "F|a,0,0"]),
            ),
            ("NaN", com_esquema(&["P|a|b|c", "S", "F|NaN,0,0"])),
            ("inf", com_esquema(&["P|a|b|c", "S", "F|inf,0,0"])),
            ("F| sem ponto", com_esquema(&["P|a|b|c", "S", "F|"])),
            (
                "+| sem ponto",
                com_esquema(&["P|a|b|c", "S", "F|0,0,0", "+|"]),
            ),
            (
                "H| sem ponto",
                com_esquema(&["P|a|b|c", "S", "F|0,0,0", "H|"]),
            ),
        ];
        for (nome, entradas) in casos {
            let resultado = entradas_para_pecas(&entradas);
            assert!(resultado.is_err(), "caso {nome} devia ser erro");
        }
        let motivo_esquema = erro_de(entradas_para_pecas(&[XRecordEntry::int16(70, 2)]));
        assert!(motivo_esquema.contains('2'), "{motivo_esquema}");
    }

    #[test]
    fn peca_sem_solidos() {
        let lidas = entradas_para_pecas(&com_esquema(&["P|a|b|c"])).unwrap();
        assert_eq!(lidas.len(), 1);
        assert_eq!(lidas[0].id, "a");
        assert!(lidas[0].solidos.is_empty());
        assert!(lidas[0].aberturas.is_empty());
    }

    #[test]
    fn sem_xrecord_lista_vazia() {
        let host = FakeHost::default();
        assert_eq!(ler_concreto_dwg(&host).unwrap(), Vec::new());
    }

    #[test]
    fn gravar_e_ler_no_host() {
        let mut host = FakeHost::default();
        let duas = vec![
            peca("A", vec![solido_com_laco(3)], Vec::new()),
            peca("B", Vec::new(), Vec::new()),
        ];
        gravar_concreto_dwg(&mut host, &duas).unwrap();
        assert_eq!(ler_concreto_dwg(&host).unwrap(), duas);

        let uma = vec![peca("C", Vec::new(), Vec::new())];
        gravar_concreto_dwg(&mut host, &uma).unwrap();
        let lidas = ler_concreto_dwg(&host).unwrap();
        assert_eq!(lidas.len(), 1);
        assert_eq!(lidas[0].id, "C");
        let gravacoes: Vec<String> = host
            .eventos
            .iter()
            .filter(|e| e.contains("ARMADURA_CONCRETO"))
            .cloned()
            .collect();
        assert_eq!(
            gravacoes,
            vec![
                "create_xrecord:ARMADURA_CONCRETO".to_owned(),
                "update_xrecord:ARMADURA_CONCRETO".to_owned()
            ]
        );
    }

    #[test]
    fn malha_pilar_retangular() {
        let elemento = ElementoBim::PilarRetangular {
            id: "P1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [10.2, 20.3, 0.0],
            largura: 0.4,
            profundidade: 0.6,
            altura: 3.0,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        };
        let malha = gerar_malha(&elemento).unwrap();
        let peca = malha_para_peca("P1", "Pilar Retangular", &malha);
        assert_eq!(peca.id, "P1");
        assert_eq!(peca.nome, "P1");
        assert_eq!(peca.solidos.len(), 1);

        let plano = PlanoDeCorte::horizontal(1.5, 1.0, None).unwrap();
        let contornos = cortar_concreto(&[peca], &plano);
        assert_eq!(contornos.len(), 1);
        let contorno = &contornos[0];
        assert_eq!(contorno.pontas_soltas, 0);
        assert_eq!(contorno.polilinhas.len(), 1);
        let poli = &contorno.polilinhas[0];
        assert!(poli.fechada);
        assert_eq!(poli.pontos.len(), 4);
        let xs: Vec<f64> = poli.pontos.iter().map(|p| p[0]).collect();
        let ys: Vec<f64> = poli.pontos.iter().map(|p| p[1]).collect();
        let (x0, x1) = (
            xs.iter().cloned().fold(f64::INFINITY, f64::min),
            xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
        );
        let (y0, y1) = (
            ys.iter().cloned().fold(f64::INFINITY, f64::min),
            ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
        );
        assert!(
            (x0 - 10.0).abs() < 1e-9 && (x1 - 10.4).abs() < 1e-9,
            "x {x0} {x1}"
        );
        assert!(
            (y0 - 20.0).abs() < 1e-9 && (y1 - 20.6).abs() < 1e-9,
            "y {y0} {y1}"
        );
        let a = area(&poli.pontos);
        assert!((a - 0.24).abs() < 1e-9, "área {a}");
    }

    #[test]
    fn malha_pilar_circular() {
        let elemento = ElementoBim::PilarCircular {
            id: "C1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [0.0, 0.0, 0.0],
            diametro: 0.5,
            altura: 3.0,
            material: MaterialConcreto::padrao(),
        };
        let malha = gerar_malha(&elemento).unwrap();
        let peca = malha_para_peca("C1", "Pilar Circular", &malha);
        let plano = PlanoDeCorte::horizontal(1.5, 1.0, None).unwrap();
        let contornos = cortar_concreto(&[peca], &plano);
        assert_eq!(contornos.len(), 1);
        assert_eq!(contornos[0].polilinhas.len(), 1);
        let poli = &contornos[0].polilinhas[0];
        assert!(poli.fechada);
        assert_eq!(poli.pontos.len(), 64);
        let a = area(&poli.pontos);
        assert!((a - 0.196_034).abs() < 1e-5, "área {a}");
    }

    #[test]
    fn malha_indice_fora() {
        let malha = MalhaBim {
            vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            faces_triangulares: vec![[0, 1, 99], [0, 1, 2]],
        };
        let peca = malha_para_peca("X", "Tipo", &malha);
        let solido = peca.solidos.first().unwrap();
        // O triângulo com índice 99 é pulado, e o próximo (válido) continua.
        assert_eq!(solido.len(), 1);
    }

    #[test]
    fn bim_sem_projeto() {
        let host = FakeHost::default();
        let (pecas, avisos) = pecas_bim(&host);
        assert!(pecas.is_empty());
        assert!(avisos.is_empty());
    }

    #[test]
    fn bim_com_pilar() {
        let mut host = host_novo();
        criar_elemento_teste(&mut host, pilar("P9", 5.0));
        let (pecas, avisos) = pecas_bim(&host);
        assert_eq!(pecas.len(), 1);
        assert_eq!(pecas[0].id, "P9");
        assert_eq!(pecas[0].tipo, "Pilar Retangular");
        assert_eq!(pecas[0].solidos.len(), 1);
        assert!(avisos.is_empty());
    }

    #[test]
    fn pecas_do_desenho_junta_xrecord_e_bim() {
        let mut host = host_novo();
        gravar_concreto_dwg(
            &mut host,
            &[
                peca("X1", Vec::new(), Vec::new()),
                peca("X2", Vec::new(), Vec::new()),
            ],
        )
        .unwrap();
        criar_elemento_teste(&mut host, pilar("P9", 5.0));
        let (pecas, avisos) = pecas_do_desenho(&host).unwrap();
        let ids: Vec<&str> = pecas.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["X1", "X2", "P9"]);
        assert!(avisos.is_empty());
    }

    #[test]
    fn bim_com_copia() {
        let mut host = host_novo();
        let h1: Handle = criar_elemento_teste(&mut host, pilar("P1", 0.0));
        let mut copia = host.doc.get_entity(h1).unwrap().clone();
        let reg = host.read_record(h1, "TRSBIM").unwrap().clone();
        copia.common_mut().extended_data.add_record(reg);
        let hc = host.add_entity(copia);
        assert!(!hc.is_null());

        let (pecas, avisos) = pecas_bim(&host);
        assert!(pecas.is_empty());
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        assert!(
            avisos[0].starts_with("peças BIM fora do corte: "),
            "{}",
            avisos[0]
        );
    }

    /// Cria o elemento pelo caminho do plugin e devolve o handle da entidade criada.
    fn criar_elemento_teste(host: &mut FakeHost, elemento: ElementoBim) -> Handle {
        crate::bim::criar_elemento(host, elemento).unwrap()
    }

    #[test]
    fn ifc_so_concreto_sem_lista() {
        let mut host = FakeHost::default();
        let caminho = gravar_ifc("so-concreto", IFC_CONCRETO);
        executar_ifc_com_caminho(&mut host, &caminho);
        assert!(host.erros.is_empty(), "{:?}", host.erros);

        let pecas = ler_concreto_dwg(&host).unwrap();
        assert_eq!(pecas.len(), 6);
        // Medido: sólidos por peça 1, 2, 1, 1, 1, 1 (S = 7); aberturas só na peça #117 (A = 1).
        let (pecas_n, s, a) = contar(&pecas);
        assert_eq!((pecas_n, s, a), (6, 7, 1));
        assert!(host.read_xrecord(DICIONARIO, NOME_XRECORD).is_err());

        let avisos: Vec<&String> = host
            .infos
            .iter()
            .filter(|m| m.starts_with("aviso: concreto: "))
            .collect();
        assert_eq!(avisos.len(), 3, "{:?}", host.infos);
        let resumo = format!(
            "{COMANDO_IFC}: concreto: 6 peças, {s} sólidos, {a} aberturas guardados no desenho"
        );
        assert!(host.infos.contains(&resumo), "{:?}", host.infos);
        assert!(host.infos.iter().any(|m| m.contains(
            "o IFC não tem armaduras; a lista de armaduras do desenho ficou como estava"
        )));
    }

    #[test]
    fn ifc_so_barras_igual_a_hoje() {
        let mut host = FakeHost::default();
        let caminho = gravar_ifc("so-barras", IFC_BARRAS);
        executar_ifc_com_caminho(&mut host, &caminho);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(host.read_xrecord(DICIONARIO, NOME_XRECORD).is_ok());
        assert!(host.read_xrecord(DICIONARIO, NOME_CONCRETO).is_err());
        assert!(
            !host.infos.iter().any(|m| m.contains("concreto")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn barras_depois_concreto() {
        let mut host = FakeHost::default();
        executar_ifc_com_caminho(&mut host, &gravar_ifc("bd-barras", IFC_BARRAS));
        let lista_antes = host.read_xrecord(DICIONARIO, NOME_XRECORD).unwrap();
        executar_ifc_com_caminho(&mut host, &gravar_ifc("bd-concreto", IFC_CONCRETO));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let lista_depois = host.read_xrecord(DICIONARIO, NOME_XRECORD).unwrap();
        assert_eq!(lista_antes, lista_depois);
        assert_eq!(ler_concreto_dwg(&host).unwrap().len(), 6);
    }

    #[test]
    fn concreto_depois_barras() {
        let mut host = FakeHost::default();
        executar_ifc_com_caminho(&mut host, &gravar_ifc("cb-concreto", IFC_CONCRETO));
        let concreto_antes = ler_concreto_dwg(&host).unwrap();
        executar_ifc_com_caminho(&mut host, &gravar_ifc("cb-barras", IFC_BARRAS));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(ler_concreto_dwg(&host).unwrap(), concreto_antes);
        assert!(
            host.infos
                .iter()
                .any(|m| m.contains("o concreto guardado no desenho ficou como estava"))
        );
        assert!(host.read_xrecord(DICIONARIO, NOME_XRECORD).is_ok());
    }

    #[test]
    fn reimportar_substitui() {
        let mut host = FakeHost::default();
        gravar_concreto_dwg(&mut host, &[peca("ANTIGA", Vec::new(), Vec::new())]).unwrap();
        executar_ifc_com_caminho(&mut host, &gravar_ifc("reimp", IFC_CONCRETO));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let pecas = ler_concreto_dwg(&host).unwrap();
        assert_eq!(pecas.len(), 6);
        assert!(pecas.iter().all(|p| p.id != "ANTIGA"));
    }

    #[test]
    fn um_grupo_de_desfazer() {
        let mut host = FakeHost::default();
        executar_ifc_com_caminho(&mut host, &gravar_ifc("grupo", IFC_CONCRETO));
        let inicios = host
            .eventos
            .iter()
            .filter(|e| e.starts_with("begin:TRSul: importar armaduras IFC"))
            .count();
        let fins = host.eventos.iter().filter(|e| e.as_str() == "end").count();
        assert_eq!(inicios, 1);
        assert_eq!(fins, 1);
    }

    #[test]
    fn falha_do_concreto_nao_grava_a_lista() {
        let mut host = FakeHost {
            falha_create: true,
            ..FakeHost::default()
        };
        executar_ifc_com_caminho(&mut host, &gravar_ifc("falha", IFC_CONCRETO));
        assert!(
            host.erros
                .iter()
                .any(|m| m.contains("não gravou o concreto: ")),
            "{:?}",
            host.erros
        );
        assert!(host.read_xrecord(DICIONARIO, NOME_XRECORD).is_err());
    }

    #[test]
    fn furo_vazio_nao_sai() {
        let fora: Laco = vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0]];
        let entrada = vec![peca("F", vec![vec![vec![fora, Vec::new()]]], Vec::new())];
        let linhas = linhas_texto(&pecas_para_entradas(&entrada).unwrap());
        assert!(linhas.iter().all(|l| !l.starts_with("H|")), "{linhas:?}");
        let volta = ida_e_volta(&entrada);
        assert_eq!(volta[0].solidos[0][0].len(), 1);
    }

    #[test]
    fn laco_de_fora_vazio_nao_sai() {
        let furo: Laco = vec![[1.0, 1.0, 0.0], [2.0, 1.0, 0.0], [2.0, 2.0, 0.0]];
        let tri: Laco = vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0]];
        // A 1ª face tem o laço de fora vazio: a face inteira (com o furo) não sai.
        let solido: SolidoConcreto = vec![vec![Vec::new(), furo], vec![tri.clone()]];
        let entrada = vec![peca("E", vec![solido], Vec::new())];
        let linhas = linhas_texto(&pecas_para_entradas(&entrada).unwrap());
        assert_eq!(linhas.iter().filter(|l| l.starts_with("F|")).count(), 1);
        assert_eq!(linhas.iter().filter(|l| l.starts_with("H|")).count(), 0);
        let volta = ida_e_volta(&entrada);
        assert_eq!(volta[0].solidos[0].len(), 1);
        assert_eq!(volta[0].solidos[0][0], vec![tri]);
    }

    #[test]
    fn campo_com_quebra_de_linha() {
        let mut p = peca("A\nB|C", Vec::new(), Vec::new());
        p.tipo = "T\rU".to_owned();
        p.nome = "N\r\nM".to_owned();
        let volta = ida_e_volta(&[p]);
        assert_eq!(volta[0].id, "A B/C");
        assert_eq!(volta[0].tipo, "T U");
        assert_eq!(volta[0].nome, "N  M");
    }

    #[test]
    fn mensagem_corta_a_linha_em_60() {
        let longa = format!("Z{}", "a".repeat(100));
        let motivo = erro_de(entradas_para_pecas(&com_esquema(&[longa.as_str()])));
        assert!(motivo.contains(&longa[..60]), "{motivo}");
        assert!(!motivo.contains(&longa[..61]), "{motivo}");
    }

    #[test]
    fn avisos_21_gera_linha_de_mais() {
        let avisos: Vec<String> = (1..=21).map(|n| format!("aviso {n}")).collect();
        let linhas = linhas_avisos_concreto(&avisos);
        assert_eq!(linhas.len(), 21);
        assert_eq!(linhas[20], "aviso: concreto: e mais 1 avisos");
        let vinte: Vec<String> = (1..=20).map(|n| format!("aviso {n}")).collect();
        assert_eq!(linhas_avisos_concreto(&vinte).len(), 20);
    }

    #[test]
    fn xrecord_ilegivel_da_erro_claro() {
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_CONCRETO.to_owned(), com_esquema(&["X|1"]));
        let motivo = erro_de(ler_concreto_dwg(&host));
        assert!(
            motivo.starts_with("concreto do desenho ilegível ("),
            "{motivo}"
        );
        assert!(erro_de(pecas_do_desenho(&host)).contains("ilegível"));
    }

    #[test]
    fn arquivo_inexistente() {
        let caminho = pasta_teste("inexistente").join("nao-existe.ifc");
        let motivo = erro_de(ler_concreto_do_arquivo(&caminho).map(|_| ()));
        assert!(
            motivo.starts_with(&caminho.display().to_string()),
            "{motivo}"
        );
    }

    /// Corpo da seção DATA de um IFC (sem o cabeçalho), com os ids `#n` deslocados.
    fn corpo_de_dados(texto: &str, desloca: usize) -> Vec<String> {
        texto
            .lines()
            .skip_while(|l| !l.starts_with("DATA;"))
            .skip(1)
            .take_while(|l| !l.starts_with("ENDSEC;"))
            .map(|l| deslocar_ids(l, desloca))
            .collect()
    }

    fn deslocar_ids(linha: &str, desloca: usize) -> String {
        let mut saida = String::new();
        let mut resto = linha;
        while let Some(pos) = resto.find('#') {
            saida.push_str(&resto[..=pos]);
            resto = &resto[pos + 1..];
            let digitos = resto.chars().take_while(|c| c.is_ascii_digit()).count();
            let (numero, depois) = resto.split_at(digitos);
            if let Ok(n) = numero.parse::<usize>() {
                saida.push_str(&(n + desloca).to_string());
            }
            resto = depois;
        }
        saida.push_str(resto);
        saida
    }

    #[test]
    fn ifc_misto_concreto_antes_da_lista() {
        // IFC de barras com as peças de concreto metidas na seção DATA (ids deslocados em 100 000).
        let mut misto: Vec<String> = Vec::new();
        let mut em_dados = false;
        let mut inserido = false;
        for linha in IFC_BARRAS.lines() {
            if linha.starts_with("DATA;") {
                em_dados = true;
            }
            if em_dados && !inserido && linha.starts_with("ENDSEC;") {
                misto.extend(corpo_de_dados(IFC_CONCRETO, 100_000));
                inserido = true;
            }
            misto.push(linha.to_owned());
        }
        assert!(inserido);
        let caminho = gravar_ifc("misto", &misto.join("\n"));

        let mut host = FakeHost::default();
        executar_ifc_com_caminho(&mut host, &caminho);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(ler_concreto_dwg(&host).unwrap().len(), 6);
        assert!(host.read_xrecord(DICIONARIO, NOME_XRECORD).is_ok());
        // R1: o concreto é gravado antes da lista, no mesmo grupo de desfazer.
        let gravacoes: Vec<String> = host
            .eventos
            .iter()
            .filter(|e| e.starts_with("create_xrecord:") || e.starts_with("update_xrecord:"))
            .cloned()
            .collect();
        assert_eq!(
            gravacoes,
            vec![
                "create_xrecord:ARMADURA_CONCRETO".to_owned(),
                "create_xrecord:ARMADURAS".to_owned()
            ]
        );
        let inicios = host
            .eventos
            .iter()
            .filter(|e| e.starts_with("begin:"))
            .count();
        assert_eq!(inicios, 1);
        assert!(host.infos.iter().any(|m| m.contains("concreto: 6 peças")));
    }

    #[test]
    fn bim_elemento_recusado_vira_aviso() {
        let mut host = host_novo();
        criar_elemento_teste(&mut host, pilar("P5", 5.0));
        let mut projeto = bim::ler_projeto_xrecord(&host).unwrap().unwrap();
        for elemento in projeto.elementos.iter_mut() {
            if let ElementoBim::PilarRetangular { altura, .. } = elemento {
                *altura = 0.0;
            }
        }
        bim::gravar_projeto_xrecord(&mut host, &projeto).unwrap();
        let (pecas, avisos) = pecas_bim(&host);
        assert!(pecas.is_empty(), "{avisos:?}");
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        assert!(
            avisos[0].starts_with("peça BIM `P5` fora do corte: "),
            "{}",
            avisos[0]
        );
    }

    #[test]
    fn avisos_no_maximo_20() {
        let avisos: Vec<String> = (1..=25).map(|n| format!("aviso {n}")).collect();
        let linhas = linhas_avisos_concreto(&avisos);
        assert_eq!(linhas.len(), 21);
        assert_eq!(linhas[0], "aviso: concreto: aviso 1");
        assert_eq!(linhas[19], "aviso: concreto: aviso 20");
        assert_eq!(linhas[20], "aviso: concreto: e mais 5 avisos");
    }
}

//! Edição de chaves no texto do `projeto.txt` que está no desenho (passo 4B, B1).
//!
//! Regra léxica igual à do `civil_cli` (`Mapa::ler`): uma linha é chave quando, depois de aparada,
//! não é vazia nem começa por `#`; a chave é o que vem antes do primeiro `=`, aparada. Só as linhas
//! das chaves mexidas mudam; o resto (comentários e espaços inclusive) fica byte a byte.
//!
//! Sem `HostApi`: é texto puro.

/// Texto inicial do projeto quando o desenho ainda não tem projeto.
pub(crate) const CABECALHO: &str = "# Projeto TRSul do canal de desvio, gravado no desenho.\n# Formato do projeto.txt: uma linha `chave = valor` (ver docs/civil_cli.md).\n";

/// Chave e valor de uma linha de chave (aparados); `None` para linha vazia, comentário ou sem `=`.
fn chave_e_valor(linha: &str) -> Option<(&str, &str)> {
    let t = linha.trim();
    if t.is_empty() || t.starts_with('#') {
        return None;
    }
    let (chave, valor) = t.split_once('=')?;
    Some((chave.trim(), valor.trim()))
}

/// Valor (aparado) da primeira linha com a chave `chave`, ou `None` se a chave não existe.
pub(crate) fn valor(texto: &str, chave: &str) -> Option<String> {
    texto
        .split('\n')
        .filter_map(chave_e_valor)
        .find(|(k, _)| *k == chave)
        .map(|(_, v)| v.to_owned())
}

/// `true` se a linha é uma linha da chave `chave`.
fn e_da_chave(linha: &str, chave: &str) -> bool {
    chave_e_valor(linha).is_some_and(|(k, _)| k == chave)
}

/// Aplica as mudanças em ordem (a mesma chave duas vezes vale a última).
///
/// `Some(v)`: se a chave existe, a primeira linha dela vira `chave = v` e as outras linhas da mesma
/// chave ficam; se não existe, a linha é acrescentada no fim. `None`: apaga todas as linhas da chave.
/// Texto não vazio que não termina em `\n` ganha o `\n` antes do acréscimo, e a linha acrescentada
/// termina com `\n`. Nenhuma outra linha muda.
pub(crate) fn definir(texto: &str, mudancas: &[(&str, Option<&str>)]) -> String {
    // Segmentos separados por `\n`: o último é "" quando o texto termina em `\n` (ou é vazio).
    let mut segmentos: Vec<String> = texto.split('\n').map(str::to_owned).collect();
    for (chave, mudanca) in mudancas {
        match mudanca {
            None => segmentos.retain(|l| !e_da_chave(l, chave)),
            Some(v) => {
                let nova = format!("{chave} = {v}");
                if let Some(pos) = segmentos.iter().position(|l| e_da_chave(l, chave)) {
                    if let Some(linha) = segmentos.get_mut(pos) {
                        *linha = nova;
                    }
                } else {
                    if segmentos.is_empty() {
                        segmentos.push(String::new());
                    }
                    if segmentos.last().is_some_and(|l| !l.is_empty()) {
                        segmentos.push(String::new());
                    }
                    let fim = segmentos.len() - 1;
                    segmentos.insert(fim, nova);
                }
            }
        }
    }
    segmentos.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;

    const EXEMPLO: &str = include_str!("../../civil_cli/exemplos/projeto-exemplo.txt");

    #[test]
    fn valor_acha_a_chave_e_ignora_comentario() {
        assert_eq!(
            valor(EXEMPLO, "landxml").as_deref(),
            Some("../tests/dados/sintetico.xml")
        );
        assert_eq!(valor(EXEMPLO, "estacas.comprimento"), None);
    }

    #[test]
    fn valor_com_igual_dentro_fica_inteiro() {
        assert_eq!(valor("a = b = c\n", "a").as_deref(), Some("b = c"));
    }

    #[test]
    fn definir_com_o_mesmo_valor_nao_muda_o_texto() {
        for chave in ["landxml", "superficie.terreno", "secao.largura_fundo"] {
            let v = valor(EXEMPLO, chave).unwrap();
            assert_eq!(
                definir(EXEMPLO, &[(chave, Some(v.as_str()))]),
                EXEMPLO,
                "{chave}"
            );
        }
    }

    #[test]
    fn troca_no_lugar_preserva_vizinhas_e_comentarios() {
        let novo = definir(EXEMPLO, &[("secao.faixa_busca", Some("120"))]);
        let antes: Vec<&str> = EXEMPLO.split('\n').collect();
        let depois: Vec<&str> = novo.split('\n').collect();
        assert_eq!(antes.len(), depois.len());
        for (a, d) in antes.iter().zip(depois.iter()) {
            if a.starts_with("secao.faixa_busca") {
                assert_eq!(*d, "secao.faixa_busca = 120");
            } else {
                assert_eq!(a, d);
            }
        }
    }

    #[test]
    fn none_apaga_a_linha_sem_deixar_vazia_a_mais() {
        let t = "a = 1\nk = v\nb = 2\n";
        assert_eq!(definir(t, &[("k", None)]), "a = 1\nb = 2\n");
        assert_eq!(definir("k = v\n", &[("k", None)]), "");
        assert_eq!(definir("a = 1\nk = v", &[("k", None)]), "a = 1");
    }

    #[test]
    fn none_apaga_todas_as_linhas_da_chave() {
        assert_eq!(definir("k = 1\na = 2\nk = 3\n", &[("k", None)]), "a = 2\n");
    }

    #[test]
    fn valor_da_chave_repetida_e_o_da_primeira_linha() {
        assert_eq!(valor("k = 1\nk = 2\n", "k").as_deref(), Some("1"));
    }

    #[test]
    fn acrescentar_respeita_a_quebra_final() {
        assert_eq!(definir("", &[("k", Some("v"))]), "k = v\n");
        assert_eq!(definir("a = 1", &[("k", Some("v"))]), "a = 1\nk = v\n");
        assert_eq!(definir("a = 1\n", &[("k", Some("v"))]), "a = 1\nk = v\n");
    }

    #[test]
    fn chave_com_espacos_e_achada_e_trocada() {
        assert_eq!(
            definir("  eixo   =  X  \n", &[("eixo", Some("Y"))]),
            "eixo = Y\n"
        );
    }

    #[test]
    fn mudancas_em_ordem_vale_a_ultima() {
        assert_eq!(
            definir("", &[("k", Some("1")), ("k", Some("2"))]),
            "k = 2\n"
        );
        assert_eq!(
            definir("k = 0\n", &[("k", None), ("k", Some("3"))]),
            "k = 3\n"
        );
    }

    #[test]
    fn cabecalho_e_um_projeto_valido_para_definir() {
        assert_eq!(valor(CABECALHO, "landxml"), None);
        assert_eq!(
            definir(CABECALHO, &[("landxml", Some("a.xml"))]),
            format!("{CABECALHO}landxml = a.xml\n")
        );
    }
}

//! Registros das cavas no desenho: `CAVA_01`..`CAVA_99` no dicionário `TRSUL_CIVIL`, com o texto do
//! esquema 2. Lista, próximo livre, leitura e o vínculo com as polilinhas dos patamares.
//!
//! O registro antigo `CAVA` (esquema 1) entra na lista como cava «CAVA» até ser regravado pela janela.

use civil_base::{Ponto2, tol};
use civil_cli::CavaDefinicao;
use ocs_plugin_api::host::{Document, HostApi};

use crate::cava::pasta_do_desenho;
use crate::cava_contorno::{contorno_da_polilinha, e_polilinha_fechada, handle_do_texto};
use crate::projeto::{tem_registro, texto_do_registro};
use crate::projeto_texto::valor;

/// Registro da cava antiga (esquema 1), lida como cava «CAVA» até ser regravada.
pub(crate) const REGISTRO_ANTIGO: &str = "CAVA";
/// Quantos registros `CAVA_NN` o desenho aceita.
pub(crate) const LIMITE_CAVAS: u8 = 99;

/// Registro `CAVA_NN` de número `n`.
pub(crate) fn registro_de(n: u8) -> String {
    format!("CAVA_{n:02}")
}

/// Aviso de polilinha que sumiu: o patamar segue com a cópia gravada.
pub(crate) fn aviso_polilinha_sumiu(patamar: &str) -> String {
    format!("polilinha do patamar «{patamar}» não existe mais; usando o último contorno gravado")
}

/// Aviso de polilinha que ficou aberta: o patamar segue com a cópia gravada.
pub(crate) fn aviso_polilinha_aberta(patamar: &str) -> String {
    format!(
        "a polilinha do patamar «{patamar}» não é mais uma polilinha fechada; usando o último contorno gravado"
    )
}

/// Lista `(registro, nome)` das cavas do desenho, em ordem. Nome = chave `nome` do texto, ou o
/// registro se faltar. O registro antigo `CAVA`, se existir, entra no fim como «CAVA».
pub(crate) fn listar_cavas(host: &dyn HostApi) -> Vec<(String, String)> {
    let mut saida = Vec::new();
    for i in 1..=LIMITE_CAVAS {
        let registro = registro_de(i);
        if !tem_registro(host, &registro) {
            continue;
        }
        let nome = texto_do_registro(host, &registro)
            .ok()
            .flatten()
            .and_then(|t| valor(&t, "nome"))
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| registro.clone());
        saida.push((registro, nome));
    }
    if tem_registro(host, REGISTRO_ANTIGO) {
        saida.push((REGISTRO_ANTIGO.to_owned(), REGISTRO_ANTIGO.to_owned()));
    }
    saida
}

/// Primeiro registro `CAVA_NN` livre.
///
/// # Erros
/// «limite de 99 cavas atingido neste desenho» quando todos estão usados.
pub(crate) fn proximo_registro(host: &dyn HostApi) -> Result<String, String> {
    (1..=LIMITE_CAVAS)
        .map(registro_de)
        .find(|r| !tem_registro(host, r))
        .ok_or_else(|| "limite de 99 cavas atingido neste desenho".to_owned())
}

/// Lê a cava do registro (texto do esquema 1 ou 2), com a pasta do desenho.
///
/// # Erros
/// «registro <reg> inválido: <motivo>» quando o texto não lê, ou o motivo de não haver registro.
pub(crate) fn ler_cava(host: &dyn HostApi, registro: &str) -> Result<CavaDefinicao, String> {
    let texto = texto_do_registro(host, registro)?
        .ok_or_else(|| format!("o registro {registro} não existe"))?;
    CavaDefinicao::ler(&texto, &pasta_do_desenho(host))
        .map_err(|e| format!("registro {registro} inválido: {}", e.mensagem))
}

/// Nomes das superfícies que as cavas do desenho geram: «<nome> - escavação» e «<nome> - terreno final».
pub(crate) fn nomes_de_superficies_geradas(host: &dyn HostApi) -> Vec<String> {
    listar_cavas(host)
        .into_iter()
        .flat_map(|(_, nome)| {
            [
                format!("{nome} - escavação"),
                format!("{nome} - terreno final"),
            ]
        })
        .collect()
}

/// `true` se os dois contornos têm os mesmos pontos (distância até `tol::COMPRIMENTO`).
fn contornos_iguais(a: &[Ponto2], b: &[Ponto2]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(p, q)| {
            (p.x - q.x).abs() <= tol::COMPRIMENTO && (p.y - q.y).abs() <= tol::COMPRIMENTO
        })
}

/// Aplica o vínculo com as polilinhas: para cada patamar com handle, se a polilinha ainda é fechada
/// relê o contorno com a `flecha` dada e troca a cópia se mudou. Se sumiu, mantém a cópia e avisa
/// «não existe mais»; se ficou aberta, mantém a cópia e avisa «não é mais uma polilinha fechada».
/// Não grava nada.
///
/// A `flecha` é a da janela que pede a gravação (`pedido.flecha`); quem só mostra o estado (`abrir`)
/// pode passar a gravada. Assim a mesma janela, repetida, dá o mesmo contorno.
///
/// Devolve `(mudou, avisos)`.
///
/// # Erros
/// Polilinha que existe mas não converte em cordas (citando o patamar).
pub(crate) fn atualizar_vinculos(
    doc: &Document,
    def: &mut CavaDefinicao,
    flecha: f64,
) -> Result<(bool, Vec<String>), String> {
    let CavaDefinicao {
        patamares,
        polilinhas,
        ..
    } = def;
    let mut mudou = false;
    let mut avisos = Vec::new();
    for (pat, pol) in patamares.iter_mut().zip(polilinhas.iter()) {
        let Some(handle) = pol.as_deref().and_then(handle_do_texto) else {
            continue;
        };
        if doc.get_entity(handle).is_none() {
            avisos.push(aviso_polilinha_sumiu(&pat.nome));
            continue;
        }
        if !e_polilinha_fechada(doc, handle) {
            avisos.push(aviso_polilinha_aberta(&pat.nome));
            continue;
        }
        let (pontos, _) = contorno_da_polilinha(doc, handle, flecha, &pat.nome)?;
        if !contornos_iguais(&pat.contorno, &pontos) {
            pat.contorno = pontos;
            mudou = true;
        }
    }
    Ok((mudou, avisos))
}

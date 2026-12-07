//! Leitura de `Surfaces/Surface`: pontos e faces para a [`Tin`](civil_superficie::Tin).

use std::collections::HashMap;

use civil_base::Ponto3;
use roxmltree::Node;

use crate::erro::{ErroLandXml, MotivoErro};
use crate::xml::{
    Doc, abreviar, erro_em, faltando, filho, filhos, nome_atributo, numeros_exatos,
    ponto_de_norte_leste, texto_de,
};

/// Índice entregue à TIN para uma face que cita um `id` inexistente: a TIN descarta a
/// face e a conta em `AvisosTin::faces_com_indice_inexistente`.
/// Nenhuma superfície lida chega a `u32::MAX` pontos (o limite de tamanho do arquivo
/// impede).
const INDICE_INEXISTENTE: u32 = u32::MAX;

/// Pontos (globais) e faces (índices) de uma `Surface`, antes de montar a TIN.
pub(crate) struct SuperficieBruta {
    pub(crate) nome: String,
    pub(crate) pontos: Vec<Ponto3>,
    pub(crate) faces: Vec<[u32; 3]>,
}

/// As `Surface` de todos os `Surfaces` filhos da raiz, em ordem.
pub(crate) fn superficies<'a, 'i>(doc: &'a Doc<'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    filhos(doc.root_element(), "Surfaces").flat_map(|s| filhos(s, "Surface"))
}

/// Face invisível: atributo `i="1"` (ou `true`).
pub(crate) fn face_invisivel(f: Node<'_, '_>) -> bool {
    matches!(f.attribute("i").map(str::trim), Some("1" | "true"))
}

/// `Definition` da superfície, com pelo menos um `Pnts` e um `Faces`.
pub(crate) fn definicao<'a, 'i>(
    doc: &Doc<'_>,
    sup: Node<'a, 'i>,
) -> Result<Node<'a, 'i>, ErroLandXml> {
    let def = filho(sup, "Definition").ok_or_else(|| faltando(doc, sup, "Definition"))?;
    filho(def, "Pnts").ok_or_else(|| faltando(doc, def, "Pnts"))?;
    filho(def, "Faces").ok_or_else(|| faltando(doc, def, "Faces"))?;
    Ok(def)
}

/// Todos os `P` de todos os `Pnts` da `Definition`, em ordem.
pub(crate) fn pontos_de<'a, 'i>(def: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    filhos(def, "Pnts").flat_map(|pnts| filhos(pnts, "P"))
}

/// Todos os `F` de todos os `Faces` da `Definition`, em ordem.
pub(crate) fn faces_de<'a, 'i>(def: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    filhos(def, "Faces").flat_map(|faces| filhos(faces, "F"))
}

/// Lê uma `Surface`.
///
/// Os `id` de `P` valem só dentro da superfície (também entre vários `Pnts`). `F` com
/// `i="1"` é pulada sem ser lida. Vários `Pnts` e vários `Faces` são lidos todos; as faces
/// só são resolvidas depois de todos os pontos.
pub(crate) fn ler_bruta(doc: &Doc<'_>, sup: Node<'_, '_>) -> Result<SuperficieBruta, ErroLandXml> {
    let def = definicao(doc, sup)?;
    let mut pontos: Vec<Ponto3> = Vec::new();
    let mut indice_de: HashMap<&str, u32> = HashMap::new();
    for p in pontos_de(def) {
        let id = p
            .attribute("id")
            .ok_or_else(|| faltando(doc, p, "id"))?
            .trim();
        let [norte, leste, cota] = numeros_exatos::<3>(&texto_de(p))
            .map_err(|t| erro_em(doc, p, MotivoErro::NumeroInvalido(t)))?;
        let indice = u32::try_from(pontos.len()).unwrap_or(INDICE_INEXISTENTE);
        if indice_de.insert(id, indice).is_some() {
            return Err(erro_em(doc, p, MotivoErro::IdDuplicado(id.to_owned())));
        }
        pontos.push(ponto_de_norte_leste(norte, leste, cota));
    }
    let mut faces: Vec<[u32; 3]> = Vec::new();
    for f in faces_de(def) {
        if face_invisivel(f) {
            continue;
        }
        let texto = texto_de(f);
        let mut ids = texto.split_whitespace();
        let (Some(a), Some(b), Some(c), None) = (ids.next(), ids.next(), ids.next(), ids.next())
        else {
            return Err(erro_em(
                doc,
                f,
                MotivoErro::NumeroInvalido(abreviar(&texto)),
            ));
        };
        let indice = |id: &str| indice_de.get(id).copied().unwrap_or(INDICE_INEXISTENTE);
        faces.push([indice(a), indice(b), indice(c)]);
    }
    Ok(SuperficieBruta {
        nome: nome_atributo(sup),
        pontos,
        faces,
    })
}

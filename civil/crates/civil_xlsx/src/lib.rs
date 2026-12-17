//! Escritor mínimo de planilhas `.xlsx` (Office Open XML), escrito à mão: um zip com as partes
//! XML que uma planilha precisa, comprimidas com deflate pelo `flate2`. Só escreve; não lê.
//!
//! Escritor adaptado de BIMCraft `crates/core/src/xlsx.rs` (commit 2f80edc, MIT OR Apache-2.0,
//! <https://github.com/IPedrax/BIMCraft>); adaptações TRSul sob GPL-3.0-or-later.
//!
//! Texto vai como `inlineStr` (sem tabela de strings compartilhadas), número como `<v>` e nunca
//! como fórmula. Títulos saem em negrito. A saída é determinística: a mesma entrada dá os mesmos
//! bytes. Limites e regras de nome de aba: `docs/civil_xlsx.md`.
#![forbid(unsafe_code)]

use std::fmt;
use std::fmt::Write as _;
use std::io::Write as _;

use flate2::Compression;
use flate2::write::DeflateEncoder;

/// Linhas que uma planilha comporta.
const MAX_LINHAS: usize = 1_048_576;
/// Colunas que uma planilha comporta.
const MAX_COLUNAS: usize = 16_384;
/// Unidades UTF-16 que uma célula de texto comporta (o Excel conta assim, não em caracteres).
const MAX_TEXTO: usize = 32_767;
/// Caracteres que um nome de aba comporta.
const MAX_NOME_ABA: usize = 31;
/// Largura máxima de coluna que o Excel aceita, em caracteres.
const MAX_LARGURA: f64 = 255.0;
/// Nome que o Excel reserva para a aba de histórico (sem diferenciar maiúsculas).
const NOME_RESERVADO: &str = "History";
/// Data fixa das entradas do zip (1980-01-01), para a saída ser determinística.
const DATA_FIXA: u16 = 0x0021;
/// Bit 11 do cabeçalho do zip: nomes em UTF-8.
const FLAG_UTF8: u16 = 0x0800;
/// Método de compressão do zip: deflate.
const METODO_DEFLATE: u16 = 8;
/// Versão do zip exigida para ler (2.0).
const VERSAO_ZIP: u16 = 20;

/// Formato de exibição de um número. Só muda a exibição: o valor gravado é o mesmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formato {
    /// Geral: o número como ele é.
    Geral,
    /// Duas casas decimais (`0.00`).
    Casas2,
    /// Três casas decimais (`0.000`).
    Casas3,
}

/// Uma célula da planilha.
#[derive(Debug, Clone, PartialEq)]
pub enum Celula {
    /// Sem conteúdo: não é escrita.
    Vazia,
    /// Texto comum; nunca vira fórmula, mesmo que comece com `=`.
    Texto(String),
    /// Texto em negrito (cabeçalho).
    Titulo(String),
    /// Número, com o formato de exibição indicado.
    Numero(f64, Formato),
}

/// Uma aba: nome, larguras das colunas em caracteres (vazia = larguras padrão) e linhas.
#[derive(Debug, Clone, PartialEq)]
pub struct Aba {
    /// Nome pedido; é limpo ao gravar (ver as regras no `docs/civil_xlsx.md`).
    pub nome: String,
    /// Largura de cada coluna, a partir da A. Largura não finita ou não positiva é pulada; acima de
    /// 255 vira 255 (o máximo do Excel).
    pub larguras: Vec<f64>,
    /// Linhas, a partir da linha 1. Linha só com células vazias não é escrita.
    pub linhas: Vec<Vec<Celula>>,
}

/// Motivo pelo qual a planilha não foi montada.
#[derive(Debug, Clone, PartialEq)]
pub enum ErroXlsx {
    /// A lista de abas está vazia.
    SemAbas,
    /// Dois nomes de aba iguais sem diferenciar maiúsculas (depois de limpos).
    NomeRepetido(String),
    /// Nome de aba reservado pelo Excel (`History`, sem diferenciar maiúsculas).
    NomeReservado(String),
    /// Número que não é finito (NaN ou infinito), com a referência da célula.
    NumeroInvalido {
        /// Nome da aba.
        aba: String,
        /// Referência da célula, por exemplo `C7`.
        celula: String,
    },
    /// Texto com mais caracteres do que uma célula comporta.
    TextoLongo {
        /// Nome da aba.
        aba: String,
        /// Referência da célula, por exemplo `C7`.
        celula: String,
    },
    /// Planilha além dos limites do formato; a mensagem diz o quê.
    GrandeDemais(String),
    /// O codificador de deflate falhou; a mensagem traz a causa.
    Compressao(String),
}

impl fmt::Display for ErroXlsx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SemAbas => write!(f, "a planilha não tem nenhuma aba"),
            Self::NomeRepetido(nome) => {
                write!(
                    f,
                    "dois nomes de aba iguais (sem diferenciar maiúsculas): «{nome}»"
                )
            }
            Self::NumeroInvalido { aba, celula } => {
                write!(f, "número que não é finito na aba «{aba}», célula {celula}")
            }
            Self::NomeReservado(nome) => {
                write!(f, "nome de aba reservado pelo Excel: «{nome}»")
            }
            Self::TextoLongo { aba, celula } => write!(
                f,
                "texto com mais de 32 767 unidades UTF-16 na aba «{aba}», célula {celula}"
            ),
            Self::GrandeDemais(motivo) => {
                write!(f, "planilha grande demais para o formato .xlsx: {motivo}")
            }
            Self::Compressao(motivo) => write!(f, "falha ao compactar a planilha: {motivo}"),
        }
    }
}

impl std::error::Error for ErroXlsx {}

/// Monta uma pasta de trabalho (`.xlsx`) com as abas dadas, na ordem dada, e devolve os bytes.
///
/// # Errors
///
/// Lista de abas vazia, nomes repetidos ou reservados, número ou texto que a célula não aceita,
/// planilha acima dos limites do formato, ou falha de compressão.
pub fn pasta(abas: &[Aba]) -> Result<Vec<u8>, ErroXlsx> {
    if abas.is_empty() {
        return Err(ErroXlsx::SemAbas);
    }
    let nomes = nomes_das_abas(abas)?;
    let mut folhas = Vec::with_capacity(abas.len());
    for (aba, nome) in abas.iter().zip(&nomes) {
        folhas.push(folha(aba, nome)?);
    }
    let mut partes: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), tipos_de_conteudo(abas.len())),
        ("_rels/.rels".into(), RELS.into()),
        ("xl/workbook.xml".into(), workbook_xml(&nomes)),
        (
            "xl/_rels/workbook.xml.rels".into(),
            relacoes_da_pasta(abas.len()),
        ),
        ("xl/styles.xml".into(), ESTILOS.into()),
    ];
    for (n, xml) in folhas.into_iter().enumerate() {
        partes.push((format!("xl/worksheets/sheet{}.xml", n + 1), xml));
    }
    zip(&partes)
}

/// Nome da aba como ele vai para a planilha: sem `[ ] : * ? / \` nem controles, aparado de espaços
/// e apóstrofos, cortado em 31 caracteres. Vazio vira `Planilha<posicao>`.
fn nome_da_aba(nome: &str, posicao: usize) -> String {
    let limpo: String = nome
        .chars()
        .filter(|c| !"[]:*?/\\".contains(*c) && !c.is_control())
        .collect();
    let aparado = limpo.trim_matches(|c: char| c.is_whitespace() || c == '\'');
    let cortado: String = aparado.chars().take(MAX_NOME_ABA).collect();
    // Corte pode deixar espaço ou apóstrofo na ponta; o Excel recusa apóstrofo na ponta.
    let fim = cortado.trim_matches(|c: char| c.is_whitespace() || c == '\'');
    if fim.is_empty() {
        format!("Planilha{posicao}")
    } else {
        fim.to_owned()
    }
}

/// Nomes limpos de todas as abas, na ordem; dois iguais sem diferenciar maiúsculas são erro, e
/// `History` (reservado pelo Excel) também.
fn nomes_das_abas(abas: &[Aba]) -> Result<Vec<String>, ErroXlsx> {
    let mut nomes: Vec<String> = Vec::with_capacity(abas.len());
    for (posicao, aba) in abas.iter().enumerate() {
        let nome = nome_da_aba(&aba.nome, posicao + 1);
        let minusculo = nome.to_lowercase();
        if minusculo == NOME_RESERVADO.to_lowercase() {
            return Err(ErroXlsx::NomeReservado(nome));
        }
        if nomes.iter().any(|outro| outro.to_lowercase() == minusculo) {
            return Err(ErroXlsx::NomeRepetido(nome));
        }
        nomes.push(nome);
    }
    Ok(nomes)
}

/// Letras de uma coluna a partir do índice (0 é A, 25 é Z, 26 é AA).
fn coluna(indice: usize) -> String {
    let mut letras = Vec::new();
    let mut i = indice;
    loop {
        letras.push(b'A' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    letras.reverse();
    String::from_utf8_lossy(&letras).into_owned()
}

/// Caractere que o XML 1.0 aceita: `\t`, `\n`, `\r` e o resto a partir de U+0020, menos U+FFFE e U+FFFF.
fn aceito_no_xml(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r') || ((c as u32) >= 0x20 && c != '\u{FFFE}' && c != '\u{FFFF}')
}

/// Acrescenta `c` ao XML: a entidade, se for uma das cinco, ou o próprio caractere.
fn entidade(c: char, saida: &mut String) {
    match c {
        '&' => saida.push_str("&amp;"),
        '<' => saida.push_str("&lt;"),
        '>' => saida.push_str("&gt;"),
        '"' => saida.push_str("&quot;"),
        '\'' => saida.push_str("&apos;"),
        c => saida.push(c),
    }
}

/// Texto como o XML aceita: as cinco entidades e os caracteres que o XML 1.0 não aceita, retirados.
/// É a base de `escape_celula` (e, por ela, de `escape_nome_aba`); a regra do `_` fica lá.
fn escape(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len());
    for c in texto.chars().filter(|c| aceito_no_xml(*c)) {
        entidade(c, &mut saida);
    }
    saida
}

/// Texto de célula como o Excel o lê: o mesmo de `escape`, mais duas regras do próprio Excel. Um `_`
/// que inicia `_xHHHH_` (quatro hexadecimais) vira `_x005F_`, senão o Excel decodifica o texto
/// literal (`_x0041_` apareceria como `A`). `\r` vira `_x000D_`, porque o XML normaliza o fim de linha
/// e o `\r` se perderia. As duas regras rodam antes de `escape`: o que elas acrescentam não tem
/// caractere especial de XML.
fn escape_celula(texto: &str) -> String {
    let v: Vec<char> = texto.chars().filter(|c| aceito_no_xml(*c)).collect();
    let mut antes = String::with_capacity(texto.len());
    for (i, c) in v.iter().enumerate() {
        match c {
            '_' if inicia_escape(&v, i) => antes.push_str("_x005F_"),
            '\r' => antes.push_str("_x000D_"),
            c => antes.push(*c),
        }
    }
    escape(&antes)
}

/// Nome de aba como o XML o guarda. `CT_Sheet/@name` é `ST_Xstring` (sml.xsd), então vale a mesma regra
/// do `_` que `escape_celula`. O `\r` não chega aqui: `nome_da_aba` já o tirou como controle.
fn escape_nome_aba(nome: &str) -> String {
    escape_celula(nome)
}

/// Se o `_` na posição `i` inicia uma sequência `_xHHHH_`: `x` minúsculo, quatro hexadecimais e um
/// fechamento `_`, ou `\r`, que sai como `_x000D_` (começa com `_`, então é o mesmo que fechar).
/// `_X0041_` não conta: o ECMA-376 só define `x` minúsculo, e o Excel e o LibreOffice não decodificam
/// o maiúsculo (`docs/civil_xlsx.md`).
fn inicia_escape(v: &[char], i: usize) -> bool {
    let hex = |k: usize| v.get(i + k).is_some_and(char::is_ascii_hexdigit);
    v.get(i + 1) == Some(&'x') && (2..=5).all(hex) && matches!(v.get(i + 6), Some(&'_' | &'\r'))
}

/// Número como o XML o guarda: o `Display` do Rust, depois de arredondar a 15 algarismos significativos
/// (a precisão que o Excel mostra). Sem isso, o resto binário da conta aparece no arquivo: 0,40 × 0,40 × 3
/// gravaria `0.4800000000000001`. Perto de `f64::MAX` o arredondamento passa do maior finito e o `parse`
/// devolve `inf`: só os quatro maiores finitos caem nesse caso, e gravam o valor cheio (sem `inf`). Se a ida
/// e volta falhar (não deve), também grava o valor cheio. `-0.0` vira `0`, porque `-0.0 + 0.0` é `+0.0`.
fn numero_texto(valor: f64) -> String {
    // Perto de f64::MAX o arredondamento passa do maior finito e o `parse` devolve `inf`: fica o valor cheio.
    let arredondado = format!("{valor:.14e}")
        .parse::<f64>()
        .ok()
        .filter(|r| r.is_finite())
        .unwrap_or(valor);
    format!("{}", arredondado + 0.0)
}

/// Atributo de estilo (`s="n"`) de uma célula; vazio para o estilo 0.
fn estilo_de_numero(formato: Formato) -> &'static str {
    match formato {
        Formato::Geral => "",
        Formato::Casas2 => " s=\"2\"",
        Formato::Casas3 => " s=\"3\"",
    }
}

/// XML de uma célula. Vazia não tem XML (string vazia).
fn celula_xml(celula: &Celula, referencia: &str, aba: &str) -> Result<String, ErroXlsx> {
    let texto_de = |t: &str, estilo: &str| -> Result<String, ErroXlsx> {
        if t.encode_utf16().count() > MAX_TEXTO {
            return Err(ErroXlsx::TextoLongo {
                aba: aba.to_owned(),
                celula: referencia.to_owned(),
            });
        }
        Ok(format!(
            "<c r=\"{referencia}\"{estilo} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
            escape_celula(t)
        ))
    };
    match celula {
        Celula::Vazia => Ok(String::new()),
        Celula::Texto(t) => texto_de(t, ""),
        Celula::Titulo(t) => texto_de(t, " s=\"1\""),
        Celula::Numero(valor, formato) => {
            if !valor.is_finite() {
                return Err(ErroXlsx::NumeroInvalido {
                    aba: aba.to_owned(),
                    celula: referencia.to_owned(),
                });
            }
            Ok(format!(
                "<c r=\"{referencia}\"{}><v>{}</v></c>",
                estilo_de_numero(*formato),
                numero_texto(*valor)
            ))
        }
    }
}

/// `<cols>` com as larguras válidas (uma `<col>` por coluna); vazio se não há nenhuma.
fn colunas_xml(larguras: &[f64]) -> Result<String, ErroXlsx> {
    if larguras.len() > MAX_COLUNAS {
        return Err(ErroXlsx::GrandeDemais(
            "uma aba tem mais de 16 384 colunas".to_owned(),
        ));
    }
    let mut cols = String::new();
    for (i, largura) in larguras.iter().enumerate() {
        if !largura.is_finite() || *largura <= 0.0 {
            continue;
        }
        let n = i + 1;
        let largura = largura.min(MAX_LARGURA);
        let _ = write!(
            cols,
            "<col min=\"{n}\" max=\"{n}\" width=\"{largura}\" customWidth=\"1\"/>"
        );
    }
    if cols.is_empty() {
        Ok(String::new())
    } else {
        Ok(format!("<cols>{cols}</cols>"))
    }
}

/// XML da planilha de uma aba.
fn folha(aba: &Aba, nome: &str) -> Result<String, ErroXlsx> {
    if aba.linhas.len() > MAX_LINHAS {
        return Err(ErroXlsx::GrandeDemais(format!(
            "a aba «{nome}» tem mais de 1 048 576 linhas"
        )));
    }
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
    );
    xml.push_str(&colunas_xml(&aba.larguras)?);
    xml.push_str("<sheetData>");
    for (r, linha) in aba.linhas.iter().enumerate() {
        if linha.len() > MAX_COLUNAS {
            return Err(ErroXlsx::GrandeDemais(format!(
                "a aba «{nome}» tem mais de 16 384 colunas"
            )));
        }
        let mut celulas = String::new();
        for (c, celula) in linha.iter().enumerate() {
            let referencia = format!("{}{}", coluna(c), r + 1);
            celulas.push_str(&celula_xml(celula, &referencia, nome)?);
        }
        if !celulas.is_empty() {
            let _ = write!(xml, "<row r=\"{}\">{celulas}</row>", r + 1);
        }
    }
    xml.push_str("</sheetData></worksheet>");
    Ok(xml)
}

/// Os tipos de conteúdo: uma `sheetN.xml` por aba.
fn tipos_de_conteudo(folhas: usize) -> String {
    let mut sobrescritos = String::new();
    for n in 1..=folhas {
        let _ = write!(
            sobrescritos,
            "<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"
        );
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>{sobrescritos}<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/></Types>"
    )
}

/// `xl/workbook.xml`: as abas, com `sheetId` e `r:id` em ordem (`rId1` é a aba 1).
fn workbook_xml(nomes: &[String]) -> String {
    let mut abas = String::new();
    for (n, nome) in nomes.iter().enumerate() {
        let k = n + 1;
        let _ = write!(
            abas,
            "<sheet name=\"{}\" sheetId=\"{k}\" r:id=\"rId{k}\"/>",
            escape_nome_aba(nome)
        );
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>{abas}</sheets></workbook>"
    )
}

/// `xl/_rels/workbook.xml.rels`: uma relação por aba e a dos estilos, depois delas.
fn relacoes_da_pasta(folhas: usize) -> String {
    let mut rels = String::new();
    for n in 1..=folhas {
        let _ = write!(
            rels,
            "<Relationship Id=\"rId{n}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"
        );
    }
    let estilos = folhas + 1;
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}<Relationship Id=\"rId{estilos}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>"
    )
}

/// Relações da raiz do pacote: o `workbook.xml`.
const RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>";

/// Estilos: 0 geral, 1 negrito (títulos), 2 `0.00`, 3 `0.000`.
const ESTILOS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><numFmts count=\"1\"><numFmt numFmtId=\"164\" formatCode=\"0.000\"/></numFmts><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"4\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/><xf numFmtId=\"2\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/><xf numFmtId=\"164\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/></cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>";

/// Deflate de `dados` pelo `flate2`.
fn deflate(dados: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut codificador = DeflateEncoder::new(Vec::new(), Compression::default());
    codificador.write_all(dados)?;
    codificador.finish()
}

/// `valor` como `u32` do zip; passar de 4 GB é erro, sem truncar.
fn u32_de(valor: usize, o_que: &str) -> Result<u32, ErroXlsx> {
    u32::try_from(valor).map_err(|_| ErroXlsx::GrandeDemais(format!("{o_que} passa de 4 GB")))
}

/// Monta o zip: cada parte deflada, com cabeçalho local e entrada no diretório central.
fn zip(partes: &[(String, String)]) -> Result<Vec<u8>, ErroXlsx> {
    let mut saida: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (nome, texto) in partes {
        let dados = texto.as_bytes();
        let compactado =
            deflate(dados).map_err(|e| ErroXlsx::Compressao(format!("{nome}: {e}")))?;
        let mut crc = flate2::Crc::new();
        crc.update(dados);
        let crc = crc.sum();
        let deslocamento = u32_de(saida.len(), "a planilha")?;
        let tam_compactado = u32_de(compactado.len(), nome)?;
        let tam_original = u32_de(dados.len(), nome)?;
        let tam_nome = u16::try_from(nome.len())
            .map_err(|_| ErroXlsx::GrandeDemais(format!("nome de parte longo demais: {nome}")))?;

        // Cabeçalho local, dados e, no diretório central, a entrada que aponta para eles.
        saida.extend(0x0403_4b50u32.to_le_bytes());
        saida.extend(VERSAO_ZIP.to_le_bytes());
        saida.extend(FLAG_UTF8.to_le_bytes());
        saida.extend(METODO_DEFLATE.to_le_bytes());
        saida.extend(0u16.to_le_bytes()); // hora
        saida.extend(DATA_FIXA.to_le_bytes());
        saida.extend(crc.to_le_bytes());
        saida.extend(tam_compactado.to_le_bytes());
        saida.extend(tam_original.to_le_bytes());
        saida.extend(tam_nome.to_le_bytes());
        saida.extend(0u16.to_le_bytes()); // campo extra
        saida.extend(nome.as_bytes());
        saida.extend_from_slice(&compactado);

        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend(VERSAO_ZIP.to_le_bytes()); // feito por
        central.extend(VERSAO_ZIP.to_le_bytes()); // versão para extrair
        central.extend(FLAG_UTF8.to_le_bytes());
        central.extend(METODO_DEFLATE.to_le_bytes());
        central.extend(0u16.to_le_bytes()); // hora
        central.extend(DATA_FIXA.to_le_bytes());
        central.extend(crc.to_le_bytes());
        central.extend(tam_compactado.to_le_bytes());
        central.extend(tam_original.to_le_bytes());
        central.extend(tam_nome.to_le_bytes());
        central.extend(0u16.to_le_bytes()); // campo extra
        central.extend(0u16.to_le_bytes()); // comentário
        central.extend(0u16.to_le_bytes()); // disco
        central.extend(0u16.to_le_bytes()); // atributos internos
        central.extend(0u32.to_le_bytes()); // atributos externos
        central.extend(deslocamento.to_le_bytes());
        central.extend(nome.as_bytes());
    }
    let inicio_central = u32_de(saida.len(), "a planilha")?;
    let tam_central = u32_de(central.len(), "a planilha")?;
    let total = u16::try_from(partes.len())
        .map_err(|_| ErroXlsx::GrandeDemais("partes demais no arquivo".to_owned()))?;
    saida.extend_from_slice(&central);
    saida.extend(0x0605_4b50u32.to_le_bytes());
    saida.extend(0u16.to_le_bytes()); // disco
    saida.extend(0u16.to_le_bytes()); // disco do diretório central
    saida.extend(total.to_le_bytes());
    saida.extend(total.to_le_bytes());
    saida.extend(tam_central.to_le_bytes());
    saida.extend(inicio_central.to_le_bytes());
    saida.extend(0u16.to_le_bytes()); // comentário
    // O arquivo inteiro também tem de caber em u32, senão o diretório central estoura.
    u32_de(saida.len(), "a planilha")?;
    Ok(saida)
}

#[cfg(test)]
mod testes {
    use std::collections::BTreeMap;
    use std::io::Read;

    use super::*;

    /// Tamanho do registro de fim do diretório central do zip, sem comentário.
    const TAMANHO_EOCD: usize = 22;

    /// Partes de um zip pelo nome, já descomprimidas. Cada CRC e tamanho do cabeçalho local é conferido
    /// contra o conteúdo; o diretório central tem de bater com os cabeçalhos locais (offset, CRC e
    /// os dois tamanhos) e o EOCD com o número de entradas.
    fn descompactar(b: &[u8]) -> BTreeMap<String, String> {
        let u16_at = |i: usize| usize::from(u16::from_le_bytes([b[i], b[i + 1]]));
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let mut out = BTreeMap::new();
        // Posição do cabeçalho local -> (CRC, tamanho compactado, tamanho original).
        let mut cabecalhos: BTreeMap<usize, (u32, u32, u32)> = BTreeMap::new();
        let mut i = 0;
        while u32_at(i) == 0x0403_4b50 {
            let (crc, packed, size, name_len) = (
                u32_at(i + 14),
                u32_at(i + 18) as usize,
                u32_at(i + 22) as usize,
                u16_at(i + 26),
            );
            cabecalhos.insert(i, (u32_at(i + 14), u32_at(i + 18), u32_at(i + 22)));
            let name = String::from_utf8(b[i + 30..i + 30 + name_len].to_vec()).unwrap();
            assert_eq!(
                u16_at(i + 8),
                8,
                "{name}: método deflate no cabeçalho local"
            );
            let start = i + 30 + name_len + u16_at(i + 28);
            let mut raw = Vec::new();
            flate2::read::DeflateDecoder::new(&b[start..start + packed])
                .read_to_end(&mut raw)
                .unwrap();
            let mut c = flate2::Crc::new();
            c.update(&raw);
            assert_eq!((c.sum(), raw.len()), (crc, size), "{name}");
            out.insert(name, String::from_utf8_lossy(&raw).to_string());
            i = start + packed;
        }
        let end = b.len() - TAMANHO_EOCD;
        assert_eq!(u32_at(end), 0x0605_4b50);
        assert_eq!(
            (u16_at(end + 8), u16_at(end + 10), u32_at(end + 16) as usize),
            (out.len(), out.len(), i),
            "EOCD: entradas neste disco, no total e offset do diretório central"
        );
        assert_eq!(
            u32_at(end + 12) as usize,
            end - u32_at(end + 16) as usize,
            "tamanho do diretório central"
        );
        let mut names = 0;
        let mut locais = Vec::new();
        while u32_at(i) == 0x0201_4b50 {
            let name_len = u16_at(i + 28);
            let at = u32_at(i + 42) as usize;
            assert_eq!(u32_at(at), 0x0403_4b50);
            // CRC e tamanhos do diretório central têm de bater com os do cabeçalho local.
            let local = cabecalhos.get(&at).copied();
            assert_eq!(
                Some((u32_at(i + 16), u32_at(i + 20), u32_at(i + 24))),
                local,
                "CRC ou tamanhos no diretório central"
            );
            assert_eq!(u16_at(i + 10), 8, "método deflate no diretório central");
            // O offset tem de cair no cabeçalho local da mesma entrada.
            assert_eq!(
                &b[at + 30..at + 30 + name_len],
                &b[i + 46..i + 46 + name_len],
                "offset aponta para outra entrada"
            );
            locais.push(at);
            names += 1;
            i += 46 + name_len + u16_at(i + 30) + u16_at(i + 32);
        }
        assert_eq!((i, names), (end, out.len()));
        assert!(
            locais.windows(2).all(|w| w[0] < w[1]),
            "offsets fora de ordem"
        );
        out
    }

    fn aba(nome: &str, linhas: Vec<Vec<Celula>>) -> Aba {
        Aba {
            nome: nome.into(),
            larguras: Vec::new(),
            linhas,
        }
    }

    fn texto(t: &str) -> Celula {
        Celula::Texto(t.into())
    }

    /// Uma aba com `n` linhas vazias antes de uma linha `linha`.
    fn com_linha_em(n: usize, linha: Vec<Celula>) -> Aba {
        let mut linhas = vec![Vec::new(); n];
        linhas.push(linha);
        aba("Aba", linhas)
    }

    #[test]
    fn x1_duas_abas_com_acentos_e_escape_no_nome() {
        let abas = [
            aba("Lista de ferros", vec![vec![Celula::Titulo("POS.".into())]]),
            aba("Fôrma & Aço <1>", vec![]),
        ];
        let partes = descompactar(&pasta(&abas).unwrap());
        assert_eq!(
            partes.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "[Content_Types].xml",
                "_rels/.rels",
                "xl/_rels/workbook.xml.rels",
                "xl/styles.xml",
                "xl/workbook.xml",
                "xl/worksheets/sheet1.xml",
                "xl/worksheets/sheet2.xml"
            ]
        );
        let wb = &partes["xl/workbook.xml"];
        assert!(
            wb.contains(r#"<sheet name="Lista de ferros" sheetId="1" r:id="rId1"/>"#),
            "{wb}"
        );
        assert!(
            wb.contains(r#"<sheet name="Fôrma &amp; Aço &lt;1&gt;" sheetId="2" r:id="rId2"/>"#),
            "{wb}"
        );
        assert!(partes["xl/_rels/workbook.xml.rels"].contains(r#"Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles""#));
        assert!(partes["[Content_Types].xml"].contains(r#"PartName="/xl/worksheets/sheet2.xml""#));
        assert!(partes["xl/worksheets/sheet1.xml"].contains(
            r#"<c r="A1" s="1" t="inlineStr"><is><t xml:space="preserve">POS.</t></is></c>"#
        ));
    }

    #[test]
    fn x2_numeros_com_formato_e_valor_sem_arredondar() {
        let abas = [aba(
            "A",
            vec![
                vec![texto("x")],
                vec![
                    Celula::Vazia,
                    Celula::Numero(18.5, Formato::Geral),
                    Celula::Numero(2.0, Formato::Casas2),
                    Celula::Numero(3.0, Formato::Casas3),
                ],
            ],
        )];
        let partes = descompactar(&pasta(&abas).unwrap());
        let sheet = &partes["xl/worksheets/sheet1.xml"];
        assert!(sheet.contains(r#"<c r="B2"><v>18.5</v></c>"#), "{sheet}");
        assert!(sheet.contains(r#"<c r="C2" s="2"><v>2</v></c>"#), "{sheet}");
        assert!(sheet.contains(r#"<c r="D2" s="3"><v>3</v></c>"#), "{sheet}");
        assert!(partes["xl/styles.xml"].contains(r#"<numFmt numFmtId="164" formatCode="0.000"/>"#));
        assert!(partes["xl/styles.xml"].contains(r#"<cellXfs count="4">"#));
    }

    #[test]
    fn x3_numero_que_nao_e_finito_aponta_a_celula() {
        let nao_finitos = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
        for valor in nao_finitos {
            let abas = [com_linha_em(
                6,
                vec![
                    Celula::Vazia,
                    Celula::Vazia,
                    Celula::Numero(valor, Formato::Geral),
                ],
            )];
            assert_eq!(
                pasta(&abas),
                Err(ErroXlsx::NumeroInvalido {
                    aba: "Aba".into(),
                    celula: "C7".into()
                })
            );
        }
    }

    #[test]
    fn x4_nomes_repetidos_e_limpeza_do_nome() {
        // Apóstrofo na ponta sai antes do corte: 1 + 40 letras viram 31 letras, não 30.
        assert_eq!(
            nome_da_aba(&format!("'{}", "a".repeat(40)), 1)
                .chars()
                .count(),
            31
        );
        assert_eq!(
            pasta(&[aba("Aba", vec![]), aba("aba", vec![])]),
            Err(ErroXlsx::NomeRepetido("aba".into()))
        );
        assert_eq!(nome_da_aba("[]", 1), "Planilha1");
        assert_eq!(nome_da_aba("", 3), "Planilha3");
        assert_eq!(nome_da_aba(&"x".repeat(40), 1).chars().count(), 31);
        assert_eq!(nome_da_aba("  'Ab:c/d'  ", 1), "Abcd");
        assert_eq!(nome_da_aba("a*b?c\u{7}d", 1), "abcd");
    }

    #[test]
    fn x5_texto_com_igual_e_texto_nunca_formula() {
        let abas = [aba("A", vec![vec![texto("=SUM(A1)")]])];
        let sheet = &descompactar(&pasta(&abas).unwrap())["xl/worksheets/sheet1.xml"];
        assert!(
            sheet.contains(r#"<t xml:space="preserve">=SUM(A1)</t>"#),
            "{sheet}"
        );
        assert!(!sheet.contains("<f>"));
    }

    #[test]
    fn x6_letras_de_coluna_passam_de_z() {
        let letras: Vec<String> = [0, 25, 26, 701, 702].into_iter().map(coluna).collect();
        assert_eq!(letras, ["A", "Z", "AA", "ZZ", "AAA"]);
    }

    #[test]
    fn x7_saida_determinística_e_crc_conferido() {
        let abas = [
            aba(
                "Um",
                vec![vec![texto("ação"), Celula::Numero(0.1, Formato::Casas3)]],
            ),
            aba("Dois", vec![vec![Celula::Numero(-0.0, Formato::Geral)]]),
        ];
        let primeira = pasta(&abas).unwrap();
        assert_eq!(primeira, pasta(&abas).unwrap());
        let partes = descompactar(&primeira);
        assert!(partes["xl/worksheets/sheet2.xml"].contains("<v>0</v>"));
    }

    #[test]
    fn x8_larguras_viram_cols_so_quando_ha_alguma() {
        let mut com = aba("A", vec![vec![texto("x")]]);
        com.larguras = vec![8.0, 0.0, 14.5, f64::NAN];
        let sheet = &descompactar(&pasta(&[com]).unwrap())["xl/worksheets/sheet1.xml"];
        assert!(
            sheet.contains(r#"<cols><col min="1" max="1" width="8" customWidth="1"/><col min="3" max="3" width="14.5" customWidth="1"/></cols><sheetData>"#),
            "{sheet}"
        );
        let sem = &descompactar(&pasta(&[aba("A", vec![vec![texto("x")]])]).unwrap())["xl/worksheets/sheet1.xml"];
        assert!(!sem.contains("<cols>"));
    }

    #[test]
    fn x9_texto_longo_demais_e_erro_e_o_limite_passa() {
        let no_limite = "a".repeat(MAX_TEXTO);
        assert!(pasta(&[aba("A", vec![vec![texto(&no_limite)]])]).is_ok());
        let acima = "a".repeat(MAX_TEXTO + 1);
        assert_eq!(
            pasta(&[aba("A", vec![vec![texto(&acima)]])]),
            Err(ErroXlsx::TextoLongo {
                aba: "A".into(),
                celula: "A1".into()
            })
        );
    }

    #[test]
    fn x10_limites_de_linhas_e_colunas() {
        let colunas = vec![Celula::Vazia; MAX_COLUNAS + 1];
        assert!(matches!(
            pasta(&[aba("A", vec![colunas])]),
            Err(ErroXlsx::GrandeDemais(_))
        ));
        let linhas = vec![Vec::new(); MAX_LINHAS + 1];
        assert!(matches!(
            pasta(&[aba("A", linhas)]),
            Err(ErroXlsx::GrandeDemais(_))
        ));
    }

    #[test]
    fn x10b_no_limite_exato_ainda_cabe() {
        let colunas = vec![Celula::Vazia; MAX_COLUNAS];
        assert!(pasta(&[aba("A", vec![colunas])]).is_ok());
        let linhas = vec![Vec::new(); MAX_LINHAS];
        assert!(pasta(&[aba("A", linhas)]).is_ok());
        assert!(u32_de(usize::try_from(u32::MAX).unwrap(), "p").is_ok());
        assert!(u32_de(1usize << 32, "p").is_err(), "passa de 4 GB");
    }

    #[test]
    fn x12_linha_so_com_vazias_nao_e_escrita() {
        let abas = [aba(
            "A",
            vec![vec![Celula::Vazia, Celula::Vazia], vec![texto("x")]],
        )];
        let sheet = &descompactar(&pasta(&abas).unwrap())["xl/worksheets/sheet1.xml"];
        assert!(!sheet.contains(r#"<row r="1""#), "{sheet}");
        assert!(sheet.contains(r#"<row r="2"><c r="A2""#), "{sheet}");
    }

    #[test]
    fn x13_nomes_vazios_nao_se_repetem_e_letras_de_coluna() {
        assert!(pasta(&[aba("[]", vec![]), aba("", vec![])]).is_ok());
        let nomes = nomes_das_abas(&[aba("[]", vec![]), aba("", vec![])]).unwrap();
        assert_eq!(nomes, ["Planilha1", "Planilha2"]);
        let letras: Vec<String> = [0, 25, 26, 27, 701, 702].into_iter().map(coluna).collect();
        assert_eq!(letras, ["A", "Z", "AA", "AB", "ZZ", "AAA"]);
    }

    #[test]
    fn x14_escapes_numeros_e_limites_do_zip() {
        assert_eq!(escape("'\"<&>"), "&apos;&quot;&lt;&amp;&gt;");
        assert_eq!(numero_texto(-0.0), "0");
        assert_eq!(numero_texto(5000.0), "5000");
        assert_eq!(u32_de(u32::MAX as usize, "p").unwrap(), u32::MAX);
        assert!(matches!(
            u32_de(1usize << 32, "planilha"),
            Err(ErroXlsx::GrandeDemais(m)) if m.starts_with("planilha")
        ));
        let mut larguras = aba("A", vec![]);
        larguras.larguras = vec![1.0; MAX_COLUNAS];
        assert!(pasta(&[larguras]).is_ok());
        let mut demais = aba("A", vec![]);
        demais.larguras = vec![1.0; MAX_COLUNAS + 1];
        assert!(matches!(pasta(&[demais]), Err(ErroXlsx::GrandeDemais(_))));
    }

    #[test]
    fn x15_partes_do_pacote_e_relacoes() {
        let abas = [
            aba("Um", vec![vec![texto("a")]]),
            aba("Dois", vec![vec![texto("b")]]),
        ];
        let partes = descompactar(&pasta(&abas).unwrap());
        let tipos = &partes["[Content_Types].xml"];
        assert!(tipos.contains(r#"<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#));
        assert!(tipos.contains(r#"PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml""#), "{tipos}");
        let rels = &partes["xl/_rels/workbook.xml.rels"];
        assert!(rels.contains(r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>"#), "{rels}");
        assert!(rels.contains(r#"Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml""#), "{rels}");
        let wb = &partes["xl/workbook.xml"];
        assert!(
            wb.contains(r#"<sheet name="Dois" sheetId="2" r:id="rId2"/>"#),
            "{wb}"
        );
    }

    #[test]
    fn x16_repeticao_comprime_bem() {
        // Sem deflate (ou com nível zero) mil células de dez letras passariam de 10 KB.
        let repetido = aba("R", (0..1000).map(|_| vec![texto("abcdefghij")]).collect());
        assert!(pasta(&[repetido]).unwrap().len() < 10_000);
    }

    #[test]
    fn x17_nome_com_apostrofo_na_ponta_e_corte() {
        assert_eq!(
            nome_da_aba(&format!("'{}", "a".repeat(40)), 1)
                .chars()
                .count(),
            31
        );
    }

    #[test]
    fn x11_sem_abas_e_mensagens_em_portugues() {
        assert_eq!(pasta(&[]), Err(ErroXlsx::SemAbas));
        let erro = ErroXlsx::TextoLongo {
            aba: "A".into(),
            celula: "B2".into(),
        };
        assert_eq!(
            erro.to_string(),
            "texto com mais de 32 767 unidades UTF-16 na aba «A», célula B2"
        );
        assert_eq!(escape("a\u{1}b\tc"), "ab\tc");
        assert_eq!(escape("a\u{1F}b\u{FFFE}c\u{FFFF}d"), "abcd");
    }

    /// Planilha de uma aba com uma célula de texto em A1; devolve o XML da planilha.
    fn xml_da_celula(t: &str) -> String {
        let abas = [aba("A", vec![vec![texto(t)]])];
        descompactar(&pasta(&abas).unwrap())["xl/worksheets/sheet1.xml"].clone()
    }

    #[test]
    fn x18_underscore_x_hex_e_retorno_de_carro_no_texto_da_celula() {
        // Sem o escape, o Excel e o LibreOffice leem `_x0041_` como `A`.
        assert_eq!(escape_celula("_x0041_ literal"), "_x005F_x0041_ literal");
        assert!(
            xml_da_celula("_x0041_ literal")
                .contains(r#"<t xml:space="preserve">_x005F_x0041_ literal</t>"#)
        );
        // Padrões que não são `_xHHHH_` ficam como estão.
        assert_eq!(escape_celula("a_xZZZZ_b"), "a_xZZZZ_b");
        assert_eq!(escape_celula("_x41_"), "_x41_");
        // `\r` vai como `_x000D_`; o `\n` continua `\n`.
        assert_eq!(escape_celula("a\r\nb"), "a_x000D_\nb");
        // Cada `_` é avaliado no texto original: o fechamento de um pode abrir outro.
        assert_eq!(escape_celula("_x0041_x0042_"), "_x005F_x0041_x005F_x0042_");
    }

    #[test]
    fn x19_limite_de_texto_conta_unidades_utf16() {
        // Emoji fora do plano básico ocupa duas unidades UTF-16.
        let no_limite = format!("{}x", "🙂".repeat(16_383));
        assert_eq!(no_limite.encode_utf16().count(), 32_767);
        assert!(pasta(&[aba("A", vec![vec![texto(&no_limite)]])]).is_ok());
        let acima = "🙂".repeat(16_384);
        assert_eq!(acima.encode_utf16().count(), 32_768);
        assert_eq!(
            pasta(&[aba("A", vec![vec![texto(&acima)]])]),
            Err(ErroXlsx::TextoLongo {
                aba: "A".into(),
                celula: "A1".into()
            })
        );
    }

    #[test]
    fn x20_nome_reservado_e_largura_maxima() {
        assert_eq!(
            pasta(&[aba("Lista", vec![]), aba("history", vec![])]),
            Err(ErroXlsx::NomeReservado("history".into()))
        );
        assert_eq!(
            pasta(&[aba("HISTORY", vec![])]),
            Err(ErroXlsx::NomeReservado("HISTORY".into()))
        );
        assert!(pasta(&[aba("Historico", vec![])]).is_ok());
        let mut larga = aba("A", vec![vec![texto("x")]]);
        larga.larguras = vec![300.0];
        let sheet = &descompactar(&pasta(&[larga]).unwrap())["xl/worksheets/sheet1.xml"];
        assert!(
            sheet.contains(r#"<cols><col min="1" max="1" width="255" customWidth="1"/></cols>"#),
            "{sheet}"
        );
    }

    #[test]
    fn x21_cr_depois_de_xhhhh_fecha_o_padrao_e_ele_escapa() {
        // `\r` sai como `_x000D_`, que começa com `_`: o `_x0041` antes dele não pode ser lido como `A`.
        assert_eq!(escape_celula("_x0041\rfim"), "_x005F_x0041_x000D_fim");
        assert!(
            xml_da_celula("_x0041\rfim")
                .contains(r#"<t xml:space="preserve">_x005F_x0041_x000D_fim</t>"#)
        );
    }

    #[test]
    fn x22_controles_e_entidades_na_celula() {
        assert_eq!(
            escape_celula("a\u{1}b\u{1F}c\u{FFFE}d\u{FFFF}e&<>\"'"),
            "abcde&amp;&lt;&gt;&quot;&apos;"
        );
        // Tab e `\n` continuam como estão.
        assert_eq!(escape_celula("a\tb\nc"), "a\tb\nc");
        assert!(
            xml_da_celula("a\u{1}b\u{FFFE}c&<>\"'d")
                .contains(r#"<t xml:space="preserve">abc&amp;&lt;&gt;&quot;&apos;d</t>"#)
        );
        // O controle dentro de um padrão some antes da conta: `_x00<controle>41_` é `_x0041_` e
        // precisa do `_` escapado.
        assert_eq!(escape_celula("_x00\u{1}41_"), "_x005F_x0041_");
    }

    #[test]
    fn x23_bordas_do_padrao_de_escape() {
        // Hexadecimais minúsculos, maiúsculos ou misturados escapam.
        assert_eq!(escape_celula("_x00aF_"), "_x005F_x00aF_");
        assert_eq!(escape_celula("_x00e9_"), "_x005F_x00e9_");
        assert_eq!(escape_celula("_x00E9_"), "_x005F_x00E9_");
        // Menos de quatro hexadecimais, um caractere que não é hexadecimal ou falta o `_` final: não escapa.
        assert_eq!(escape_celula("_x041_"), "_x041_");
        assert_eq!(escape_celula("_x004G_"), "_x004G_");
        assert_eq!(escape_celula("_x0041 fim"), "_x0041 fim");
        assert_eq!(escape_celula("_x0041"), "_x0041");
        // Em `__x0041_` só o segundo `_` inicia o padrão.
        assert_eq!(escape_celula("__x0041_"), "__x005F_x0041_");
        // `_X0041_` fica como está: o ECMA-376 só define `x` minúsculo (decisão registrada na revisão).
        assert_eq!(escape_celula("_X0041_"), "_X0041_");
    }

    #[test]
    fn x24_nome_reservado_com_espacos_ou_minusculo() {
        assert_eq!(
            pasta(&[aba("  History  ", vec![])]),
            Err(ErroXlsx::NomeReservado("History".into()))
        );
        assert_eq!(
            pasta(&[aba("history", vec![])]),
            Err(ErroXlsx::NomeReservado("history".into()))
        );
    }

    #[test]
    fn x25_nome_de_aba_com_xhhhh_e_o_escape_do_underscore() {
        // `CT_Sheet/@name` é ST_Xstring: o `_` de `_x0041_` sai como `_x005F_` no `workbook.xml`.
        let wb = &descompactar(&pasta(&[aba("_x0041_", vec![])]).unwrap())["xl/workbook.xml"];
        assert!(wb.contains(r#"name="_x005F_x0041_""#), "{wb}");
        // A comparação de repetidos usa o nome limpo: `A` e `_x0041_` são nomes diferentes.
        assert!(pasta(&[aba("A", vec![]), aba("_x0041_", vec![])]).is_ok());
    }

    // X4 usa de propósito um literal com mais algarismos que o f64 guarda: é a entrada do caso.
    #[test]
    #[allow(clippy::excessive_precision)]
    fn x26_numero_arredondado_a_15_algarismos() {
        // X1: o resto binário da conta (0,4 × 0,4 × 3 = 0,4800000000000001) não aparece.
        assert_eq!(numero_texto(0.4 * 0.4 * 3.0), "0.48");
        // X2
        assert_eq!(numero_texto(0.1 + 0.2), "0.3");
        // X3: arredonda sem virar zero e sem notação científica.
        assert_eq!(numero_texto(1.0e-7), "0.0000001");
        // X4: 15 algarismos significativos.
        assert_eq!(numero_texto(123_456_789.123_456_789), "123456789.123457");
        // X5: os testes de antes continuam valendo.
        assert_eq!(numero_texto(-0.0), "0");
        assert_eq!(numero_texto(5000.0), "5000");
        assert_eq!(numero_texto(18.5), "18.5");
        // X6: 15 algarismos significativos voltam iguais (ida e volta).
        assert_eq!(numero_texto(0.123_456_789_012_345), "0.123456789012345");
    }

    #[test]
    fn x28_numero_enorme_nao_vira_infinito() {
        // Acima de ~1,797693134862315e308 o arredondamento passaria de f64::MAX: sai o valor cheio,
        // como o `Display` de antes (sem `inf`, que o XML não aceita como número).
        assert_eq!(numero_texto(f64::MAX), format!("{}", f64::MAX));
        assert_eq!(numero_texto(-f64::MAX), format!("{}", -f64::MAX));
        assert!(!numero_texto(f64::MAX).contains("inf"));
        assert!(!numero_texto(-f64::MAX).contains("inf"));
    }

    #[test]
    fn x27_volume_de_pilar_0_40_0_40_3_grava_0_48() {
        // X7: o volume do pilar P1 (0,40 × 0,40 × 3) do BIM, como a célula `Casas3` da planilha.
        let volume = 0.40 * 0.40 * 3.0;
        let partes = descompactar(
            &pasta(&[aba(
                "Elementos",
                vec![vec![Celula::Numero(volume, Formato::Casas3)]],
            )])
            .unwrap(),
        );
        let sheet = &partes["xl/worksheets/sheet1.xml"];
        assert!(sheet.contains("<v>0.48</v>"), "{sheet}");
    }
}

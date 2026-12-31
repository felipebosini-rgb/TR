//! Registro das pranchas de fôrma no desenho (Parte 2C2 do concreto genérico): o XRecord `FORMA_PRANCHAS`, no dicionário
//! `TRSUL_CIVIL`, ao lado do `ARMADURA_PRANCHAS` (o da armação não muda).
//!
//! Guarda o selo da obra (o mesmo `SeloObra` da armação) e, por prancha, o concreto (id), formato e escala (automáticos
//! quando vazios), títulos, vistas, notas, cortes gravados em relação à peça (`CorteGravadoForma`), a frente, a marca da
//! peça (`MarcaDaPeca`, D13) e a inserção.
//!
//! Formato (esquema 1). A 1ª entrada é o código 70, `Int16` = 1. Depois vêm só textos (código 1), uma linha lógica por
//! vez, nesta ordem:
//! - `S|cliente|obra|projeto|responsavel|registro|projetista|visto|desenhista` (logo após o esquema);
//! - por prancha: `P|nome|concreto|formato|escala|titulo|desenho|data|observacoes`; formato vazio = automático (ou
//!   A1, A2, A3); escala vazia = automática (ou um número);
//! - `V|planta|teto|ocultas|coordenadas` (S ou N); `F|mostrar|inverter|nome` (vista frontal); `L|…` (lateral);
//! - `N|referencia|agressividade|agua_cimento|modulo|tolerancias`, e `M|texto` por campo livre;
//! - `G|letra|x|y|z|plano` por corte; `Q|x|y` (frente, olhar da frontal); `K|x|y|z` (centro da marca), `H|nx|ny|área`
//!   (frente da marca, se houver), `J|xx|yy|zz|xy|xz|yz` (inércia da marca), `Y|x|y|z` (uma por quina da marca, depois do `K`);
//! - `I|x|y` (inserção, se houver); `R|numero|data|descricao|autor` por revisão.
//!
//! Campos de texto são escapados (`\\` para a barra, `\p` para `|`, `\n` e `\r` para quebra de linha), então a ida e a
//! volta é exata. Números pelo `Display` do `f64` (texto mais curto que volta ao mesmo valor). Linha lógica acima de
//! `LIMITE_LINHA` unidades UTF-16 parte em linhas físicas: a 1ª é a linha, as seguintes começam com `+` e se juntam a ela
//! sem separador. Erro de leitura diz a linha (a 1 é o esquema) e o começo da linha lógica.

use aco_lista::folha::FormatoFolha;
use aco_lista::forma_vista::MarcaDaPeca;
use civil_base::tol;
use ocs_plugin_api::host::{HostApi, XRecordEntry, XRecordValue};

use crate::armadura_concreto::texto_grande_demais;
use crate::prancha_registro::{Revisao, SeloObra, ler_registro};
use crate::projeto_dwg::DICIONARIO;

/// Nome do XRecord das pranchas de fôrma.
const NOME_FORMA_PRANCHAS: &str = "FORMA_PRANCHAS";
/// Versão do esquema (código 70).
const VERSAO_ESQUEMA: i16 = 1;
/// Unidades UTF-16 de uma linha física; acima disto a linha lógica parte. Abaixo do limite de 65 535 do DWG.
const LIMITE_LINHA: usize = 60_000;
/// Caracteres da linha lógica na mensagem de erro.
const TRECHO_NA_MENSAGEM: usize = 60;
/// Tolerâncias da nota padrão do quadro (M9, 5).
const TOLERANCIAS_PADRAO: &str = "NBR 14931";

/// Corte gravado em relação à peça: letra, olhar (direção do olhar, no sistema do desenho) e plano (`olhar · ponto`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CorteGravadoForma {
    pub letra: String,
    pub olhar: [f64; 3],
    pub plano: f64,
}

/// Uma vista: se aparece, se é invertida e o nome (vazio = o automático).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VistaGravada {
    pub mostrar: bool,
    pub inverter: bool,
    pub nome: String,
}

impl Default for VistaGravada {
    fn default() -> Self {
        Self {
            mostrar: true,
            inverter: false,
            nome: String::new(),
        }
    }
}

/// As vistas e opções da prancha. Padrão: planta, frontal e lateral; linhas ocultas e coordenadas ligadas; teto desligado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VistasGravadas {
    pub planta: bool,
    pub teto: bool,
    pub frontal: VistaGravada,
    pub lateral: VistaGravada,
    pub ocultas: bool,
    pub coordenadas: bool,
}

impl Default for VistasGravadas {
    fn default() -> Self {
        Self {
            planta: true,
            teto: false,
            frontal: VistaGravada::default(),
            lateral: VistaGravada::default(),
            ocultas: true,
            coordenadas: true,
        }
    }
}

/// Notas do quadro: referência de nível, agressividade, água/cimento, módulo, tolerâncias e os campos livres.
/// Padrão: tolerâncias «NBR 14931», o resto vazio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotasGravadas {
    pub referencia_de_nivel: String,
    pub agressividade: String,
    pub agua_cimento: String,
    pub modulo: String,
    pub tolerancias: String,
    pub livre: Vec<String>,
}

impl Default for NotasGravadas {
    fn default() -> Self {
        Self {
            referencia_de_nivel: String::new(),
            agressividade: String::new(),
            agua_cimento: String::new(),
            modulo: String::new(),
            tolerancias: TOLERANCIAS_PADRAO.to_owned(),
            livre: Vec::new(),
        }
    }
}

/// Uma prancha de fôrma gravada.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PranchaForma {
    pub nome: String,
    /// Id do concreto (o carimbo da peça).
    pub concreto: String,
    /// Formato da folha; `None` = automático.
    pub formato: Option<FormatoFolha>,
    /// Escala; `None` = automática.
    pub escala: Option<f64>,
    pub titulo: String,
    pub desenho: String,
    pub data: String,
    pub observacoes: String,
    pub revisoes: Vec<Revisao>,
    pub vistas: VistasGravadas,
    pub notas: NotasGravadas,
    pub cortes: Vec<CorteGravadoForma>,
    /// Olhar da vista frontal, X e Y, unitário.
    pub frente: [f64; 2],
    /// Marca da peça no momento em que a prancha foi feita (D13).
    pub marca: MarcaDaPeca,
    /// Ponto de inserção, se o usuário escolheu um.
    pub insercao: Option<[f64; 2]>,
}

/// Tudo o que o XRecord de pranchas de fôrma guarda: o selo da obra e as pranchas, na ordem.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct RegistroForma {
    pub obra: SeloObra,
    pub pranchas: Vec<PranchaForma>,
}

/// Escapa um texto para a linha: `\` vira `\\`, `|` vira `\p`, quebra de linha vira `\n` e `\r` vira `\r`.
fn escapar(texto: &str) -> String {
    let mut saida = String::new();
    for c in texto.chars() {
        match c {
            '\\' => saida.push_str("\\\\"),
            '|' => saida.push_str("\\p"),
            '\n' => saida.push_str("\\n"),
            '\r' => saida.push_str("\\r"),
            outro => saida.push(outro),
        }
    }
    saida
}

/// Desfaz `escapar`. Escape desconhecido ou barra solta no fim é erro.
fn desescapar(texto: &str) -> Result<String, String> {
    let mut saida = String::new();
    let mut resto = texto.chars();
    while let Some(c) = resto.next() {
        if c != '\\' {
            saida.push(c);
            continue;
        }
        match resto.next() {
            Some('\\') => saida.push('\\'),
            Some('p') => saida.push('|'),
            Some('n') => saida.push('\n'),
            Some('r') => saida.push('\r'),
            _ => return Err("escape inválido no texto".to_owned()),
        }
    }
    Ok(saida)
}

/// Trecho inicial da linha lógica para a mensagem de erro.
fn trecho(linha: &str) -> String {
    linha.chars().take(TRECHO_NA_MENSAGEM).collect()
}

/// Erro com o número da linha física e o trecho da linha lógica.
fn erro_linha(numero: usize, linha: &str, motivo: &str) -> String {
    format!("linha {numero}: {motivo} («{}»)", trecho(linha))
}

/// Uma linha lógica: o tipo e os campos (já escapados), separados por `|`.
fn montar(tipo: &str, campos: &[String]) -> String {
    let mut linha = tipo.to_owned();
    for c in campos {
        linha.push('|');
        linha.push_str(c);
    }
    linha
}

/// Número que a gravação aceita: finito (o `Display` de NaN ou infinito não volta).
fn numero_gravavel(x: f64) -> Result<String, String> {
    if x.is_finite() {
        Ok(format!("{x}"))
    } else {
        Err(format!("número {x} não é finito e não se grava"))
    }
}

/// Número que a leitura aceita: finito.
fn numero(texto: &str, numero_linha: usize, linha: &str) -> Result<f64, String> {
    texto
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| erro_linha(numero_linha, linha, "número inválido"))
}

/// `S` ou `N`.
fn sim_nao(texto: &str) -> Option<bool> {
    match texto {
        "S" => Some(true),
        "N" => Some(false),
        _ => None,
    }
}

/// Número por extenso, com vírgula decimal, para uma mensagem.
fn com_virgula(x: f64) -> String {
    x.to_string().replace('.', ",")
}

/// Escala aceita: vazia (automática) ou um número entre `ESCALA_MIN_COTA` e `ESCALA_MAX_COTA`.
pub(crate) fn conferir_escala(escala: Option<f64>) -> Result<(), String> {
    match escala {
        None => Ok(()),
        Some(e) if !e.is_finite() => Err(format!("escala {e} não é finita")),
        Some(e) if e < tol::ESCALA_MIN_COTA || e > tol::ESCALA_MAX_COTA => Err(format!(
            "escala 1:{} fora do limite (de 1:{} a 1:{})",
            com_virgula(e),
            com_virgula(tol::ESCALA_MIN_COTA),
            com_virgula(tol::ESCALA_MAX_COTA)
        )),
        Some(_) => Ok(()),
    }
}

/// Corte aceito: números finitos, olhar não nulo (módulo acima de `NULO_VISTA`) e letra que não repete a dos `outros`.
fn conferir_corte(corte: &CorteGravadoForma, outros: &[CorteGravadoForma]) -> Result<(), String> {
    let [x, y, z] = corte.olhar;
    if !(x.is_finite() && y.is_finite() && z.is_finite() && corte.plano.is_finite()) {
        return Err(format!("corte {}: número não finito", corte.letra));
    }
    let modulo = (x * x + y * y + z * z).sqrt();
    if modulo.is_nan() || modulo <= tol::NULO_VISTA {
        return Err(format!("corte {}: olhar nulo", corte.letra));
    }
    if outros.iter().any(|o| o.letra == corte.letra) {
        return Err(format!("corte {}: letra repetida na prancha", corte.letra));
    }
    Ok(())
}

/// Frente aceita: números finitos e módulo acima de `NULO_VISTA` (`Referencial::com_frente` recusa o resto).
fn conferir_frente([x, y]: [f64; 2]) -> Result<(), String> {
    let modulo = x.hypot(y);
    if modulo.is_finite() && modulo > tol::NULO_VISTA {
        Ok(())
    } else {
        Err("frente nula".to_owned())
    }
}

/// Obra sem nenhum campo preenchido (espaços não contam).
fn obra_vazia(obra: &SeloObra) -> bool {
    [
        &obra.cliente,
        &obra.obra,
        &obra.projeto,
        &obra.responsavel,
        &obra.registro,
        &obra.projetista,
        &obra.visto,
        &obra.desenhista,
    ]
    .iter()
    .all(|c| c.trim().is_empty())
}

/// Nome de prancha aceito: as mesmas regras da armação (`prancha_registro::nome_valido`). Auxiliar para o comando de
/// prancha de fôrma: a gravação e a leitura não recusam nome (o contrato não pede).
///
/// # Errors
/// Mensagem para o usuário, em português.
pub(crate) fn nome_valido(nome: &str) -> Result<String, String> {
    crate::prancha_registro::nome_valido(nome)
}

/// Acrescenta as linhas físicas de uma linha lógica: uma, ou várias com `+` quando passa de `LIMITE_LINHA`.
fn acrescentar(linha: &str, saida: &mut Vec<XRecordEntry>) -> Result<(), String> {
    let mut pedacos: Vec<String> = Vec::new();
    let mut atual = String::new();
    let mut tamanho = 0_usize;
    for c in linha.chars() {
        let n = c.len_utf16();
        if tamanho > 0 && tamanho + n > LIMITE_LINHA {
            pedacos.push(std::mem::take(&mut atual));
            tamanho = 0;
        }
        atual.push(c);
        tamanho += n;
    }
    pedacos.push(atual);
    for (k, pedaco) in pedacos.into_iter().enumerate() {
        let texto = if k == 0 { pedaco } else { format!("+{pedaco}") };
        let entrada = XRecordEntry::string(1, texto);
        if texto_grande_demais(&entrada) {
            return Err("linha do registro de fôrma grande demais".to_owned());
        }
        saida.push(entrada);
    }
    Ok(())
}

/// Entradas do XRecord para o registro. Recusa, sem gravar nada, o que a leitura não aceitaria (escala, corte, número
/// que não é finito).
///
/// # Errors
/// Escala fora da faixa, corte com olhar nulo ou letra repetida, número que não é finito.
pub(crate) fn entradas_do_registro(registro: &RegistroForma) -> Result<Vec<XRecordEntry>, String> {
    let mut saida = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA)];
    let o = &registro.obra;
    let obra = [
        &o.cliente,
        &o.obra,
        &o.projeto,
        &o.responsavel,
        &o.registro,
        &o.projetista,
        &o.visto,
        &o.desenhista,
    ]
    .iter()
    .map(|c| escapar(c))
    .collect::<Vec<String>>();
    acrescentar(&montar("S", &obra), &mut saida)?;
    for p in &registro.pranchas {
        let nome = p.nome.as_str();
        conferir_escala(p.escala).map_err(|m| format!("prancha {nome}: {m}"))?;
        conferir_frente(p.frente).map_err(|m| format!("prancha {nome}: {m}"))?;
        let mut anteriores: Vec<CorteGravadoForma> = Vec::new();
        for c in &p.cortes {
            conferir_corte(c, &anteriores).map_err(|m| format!("prancha {nome}: {m}"))?;
            anteriores.push(c.clone());
        }
        let formato = match p.formato {
            None => String::new(),
            Some(FormatoFolha::A1) => "A1".to_owned(),
            Some(FormatoFolha::A2) => "A2".to_owned(),
            Some(FormatoFolha::A3) => "A3".to_owned(),
        };
        let escala = match p.escala {
            None => String::new(),
            Some(e) => numero_gravavel(e)?,
        };
        let campos = [
            escapar(nome),
            escapar(&p.concreto),
            formato,
            escala,
            escapar(&p.titulo),
            escapar(&p.desenho),
            escapar(&p.data),
            escapar(&p.observacoes),
        ];
        acrescentar(&montar("P", &campos), &mut saida)?;
        let v = &p.vistas;
        let sn = |b: bool| if b { "S" } else { "N" }.to_owned();
        acrescentar(
            &montar(
                "V",
                &[sn(v.planta), sn(v.teto), sn(v.ocultas), sn(v.coordenadas)],
            ),
            &mut saida,
        )?;
        for (tipo, vista) in [("F", &v.frontal), ("L", &v.lateral)] {
            acrescentar(
                &montar(
                    tipo,
                    &[sn(vista.mostrar), sn(vista.inverter), escapar(&vista.nome)],
                ),
                &mut saida,
            )?;
        }
        let n = &p.notas;
        acrescentar(
            &montar(
                "N",
                &[
                    escapar(&n.referencia_de_nivel),
                    escapar(&n.agressividade),
                    escapar(&n.agua_cimento),
                    escapar(&n.modulo),
                    escapar(&n.tolerancias),
                ],
            ),
            &mut saida,
        )?;
        for livre in &n.livre {
            acrescentar(&montar("M", &[escapar(livre)]), &mut saida)?;
        }
        for c in &p.cortes {
            let [x, y, z] = c.olhar;
            acrescentar(
                &montar(
                    "G",
                    &[
                        escapar(&c.letra),
                        numero_gravavel(x)?,
                        numero_gravavel(y)?,
                        numero_gravavel(z)?,
                        numero_gravavel(c.plano)?,
                    ],
                ),
                &mut saida,
            )?;
        }
        let [frente_x, frente_y] = p.frente;
        acrescentar(
            &montar(
                "Q",
                &[numero_gravavel(frente_x)?, numero_gravavel(frente_y)?],
            ),
            &mut saida,
        )?;
        let m = &p.marca;
        let [cx, cy, cz] = m.centro;
        acrescentar(
            &montar(
                "K",
                &[
                    numero_gravavel(cx)?,
                    numero_gravavel(cy)?,
                    numero_gravavel(cz)?,
                ],
            ),
            &mut saida,
        )?;
        let inercia = m.inercia.iter().map(|x| numero_gravavel(*x));
        acrescentar(
            &montar("J", &inercia.collect::<Result<Vec<String>, String>>()?),
            &mut saida,
        )?;
        if let Some(([fx, fy], area)) = m.frente {
            acrescentar(
                &montar(
                    "H",
                    &[
                        numero_gravavel(fx)?,
                        numero_gravavel(fy)?,
                        numero_gravavel(area)?,
                    ],
                ),
                &mut saida,
            )?;
        }
        for q in &m.pontos {
            let [x, y, z] = *q;
            acrescentar(
                &montar(
                    "Y",
                    &[
                        numero_gravavel(x)?,
                        numero_gravavel(y)?,
                        numero_gravavel(z)?,
                    ],
                ),
                &mut saida,
            )?;
        }
        if let Some([x, y]) = p.insercao {
            acrescentar(
                &montar("I", &[numero_gravavel(x)?, numero_gravavel(y)?]),
                &mut saida,
            )?;
        }
        for r in &p.revisoes {
            acrescentar(
                &montar(
                    "R",
                    &[
                        escapar(&r.numero),
                        escapar(&r.data),
                        escapar(&r.descricao),
                        escapar(&r.autor),
                    ],
                ),
                &mut saida,
            )?;
        }
    }
    Ok(saida)
}

/// Prancha em leitura: a prancha, a linha do `P` (para o erro) e as linhas singulares já vistas.
struct EmLeitura {
    prancha: PranchaForma,
    linha_p: usize,
    v: bool,
    f: bool,
    l: bool,
    n: bool,
    q: bool,
    k: bool,
    j: bool,
}

impl EmLeitura {
    /// Linha singular que falta, se alguma falta.
    fn falta(&self) -> Option<&'static str> {
        [
            (self.v, "V"),
            (self.f, "F"),
            (self.l, "L"),
            (self.n, "N"),
            (self.q, "Q"),
            (self.k, "K"),
            (self.j, "J"),
        ]
        .into_iter()
        .find(|(visto, _)| !visto)
        .map(|(_, tipo)| tipo)
    }
}

/// Lê as entradas de um XRecord de pranchas de fôrma. Qualquer desvio do formato é erro com o número da linha e o trecho.
///
/// # Errors
/// Esquema diferente de 1; primeira linha de texto que não é a obra (`S`); linha que não lê, com campos a mais ou a
/// menos; linha singular repetida ou que falta numa prancha; escala, corte ou número que não passam.
pub(crate) fn entradas_para_registro(entradas: &[XRecordEntry]) -> Result<RegistroForma, String> {
    let Some(primeira) = entradas.first() else {
        return Err("XRecord de pranchas de fôrma vazio".to_owned());
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(v)) if *v == VERSAO_ESQUEMA => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!(
                "esquema de pranchas de fôrma {v} desconhecido (esperado {VERSAO_ESQUEMA})"
            ));
        }
        _ => return Err("XRecord de pranchas de fôrma sem esquema (código 70)".to_owned()),
    }
    // Junta as linhas físicas `+` à linha lógica que vem antes.
    let mut logicas: Vec<(usize, String)> = Vec::new();
    for (i, entrada) in entradas.iter().enumerate().skip(1) {
        let numero_fisico = i + 1;
        let XRecordValue::String(texto) = &entrada.value else {
            return Err(format!("linha {numero_fisico}: entrada que não é texto"));
        };
        if entrada.code != 1 {
            return Err(format!(
                "linha {numero_fisico}: código {} desconhecido (esperado 1)",
                entrada.code
            ));
        }
        if let Some(resto) = texto.strip_prefix('+') {
            match logicas.last_mut() {
                Some((_, acumulada)) => acumulada.push_str(resto),
                None => {
                    return Err(format!(
                        "linha {numero_fisico}: continuação sem linha antes"
                    ));
                }
            }
        } else {
            logicas.push((numero_fisico, texto.clone()));
        }
    }
    let mut registro = RegistroForma::default();
    let mut viu_obra = false;
    let mut atual: Option<EmLeitura> = None;
    for (numero_linha, linha) in &logicas {
        let numero_linha = *numero_linha;
        let partes: Vec<&str> = linha.split('|').collect();
        let tipo = partes.first().copied().unwrap_or("");
        match tipo {
            "S" => {
                if numero_linha != 2 {
                    return Err(erro_linha(
                        numero_linha,
                        linha,
                        "S (dados da obra) tem de vir logo depois do esquema",
                    ));
                }
                let [
                    _,
                    cliente,
                    obra,
                    projeto,
                    responsavel,
                    reg,
                    projetista,
                    visto,
                    desenhista,
                ] = partes.as_slice()
                else {
                    return Err(erro_linha(
                        numero_linha,
                        linha,
                        &format!(
                            "S com {} campos (esperado 8)",
                            partes.len().saturating_sub(1)
                        ),
                    ));
                };
                let mut campos: Vec<String> = Vec::new();
                for c in [
                    cliente,
                    obra,
                    projeto,
                    responsavel,
                    reg,
                    projetista,
                    visto,
                    desenhista,
                ] {
                    campos.push(desescapar(c).map_err(|m| erro_linha(numero_linha, linha, &m))?);
                }
                let [cl, ob, pr, rs, rg, pj, vi, de] = <[String; 8]>::try_from(campos)
                    .map_err(|_| erro_linha(numero_linha, linha, "S com campos a mais"))?;
                registro.obra = SeloObra {
                    cliente: cl,
                    obra: ob,
                    projeto: pr,
                    responsavel: rs,
                    registro: rg,
                    projetista: pj,
                    visto: vi,
                    desenhista: de,
                };
                viu_obra = true;
            }
            "P" => {
                if let Some(em) = atual.take() {
                    fechar(em, &mut registro)?;
                }
                let [
                    _,
                    nome,
                    concreto,
                    formato,
                    escala,
                    titulo,
                    desenho,
                    data,
                    observacoes,
                ] = partes.as_slice()
                else {
                    return Err(erro_linha(
                        numero_linha,
                        linha,
                        &format!(
                            "P com {} campos (esperado 8)",
                            partes.len().saturating_sub(1)
                        ),
                    ));
                };
                let formato = match *formato {
                    "" => None,
                    "A1" => Some(FormatoFolha::A1),
                    "A2" => Some(FormatoFolha::A2),
                    "A3" => Some(FormatoFolha::A3),
                    outro => {
                        return Err(erro_linha(
                            numero_linha,
                            linha,
                            &format!("formato «{outro}» desconhecido (vazio, A1, A2 ou A3)"),
                        ));
                    }
                };
                let escala = match *escala {
                    "" => None,
                    texto => Some(numero(texto, numero_linha, linha)?),
                };
                conferir_escala(escala).map_err(|m| erro_linha(numero_linha, linha, &m))?;
                let texto =
                    |c: &str| desescapar(c).map_err(|m| erro_linha(numero_linha, linha, &m));
                let prancha = PranchaForma {
                    nome: texto(nome)?,
                    concreto: texto(concreto)?,
                    formato,
                    escala,
                    titulo: texto(titulo)?,
                    desenho: texto(desenho)?,
                    data: texto(data)?,
                    observacoes: texto(observacoes)?,
                    revisoes: Vec::new(),
                    vistas: VistasGravadas::default(),
                    notas: NotasGravadas::default(),
                    cortes: Vec::new(),
                    frente: [0.0, 0.0],
                    marca: MarcaDaPeca {
                        centro: [0.0; 3],
                        inercia: [0.0; 6],
                        frente: None,
                        pontos: Vec::new(),
                    },
                    insercao: None,
                };
                atual = Some(EmLeitura {
                    prancha,
                    linha_p: numero_linha,
                    v: false,
                    f: false,
                    l: false,
                    n: false,
                    q: false,
                    k: false,
                    j: false,
                });
            }
            "M" | "G" | "Q" | "K" | "J" | "H" | "Y" | "I" | "R" | "V" | "F" | "L" | "N" => {
                let Some(em) = atual.as_mut() else {
                    return Err(erro_linha(
                        numero_linha,
                        linha,
                        &format!("{tipo} antes do primeiro P"),
                    ));
                };
                ler_linha_da_prancha(em, tipo, &partes, numero_linha, linha)?;
            }
            outro => {
                return Err(erro_linha(
                    numero_linha,
                    linha,
                    &format!("tipo «{outro}» desconhecido"),
                ));
            }
        }
    }
    if let Some(em) = atual.take() {
        fechar(em, &mut registro)?;
    }
    if !viu_obra {
        return Err("XRecord de pranchas de fôrma sem a linha da obra (S)".to_owned());
    }
    Ok(registro)
}

/// Aplica uma linha de conteúdo (V, F, L, N, M, G, Q, K, H, Y, I, R) à prancha em leitura.
fn ler_linha_da_prancha(
    em: &mut EmLeitura,
    tipo: &str,
    partes: &[&str],
    numero_linha: usize,
    linha: &str,
) -> Result<(), String> {
    let erro = |motivo: &str| erro_linha(numero_linha, linha, motivo);
    let conta = |esperado: usize| {
        erro(&format!(
            "{tipo} com {} campos (esperado {})",
            partes.len().saturating_sub(1),
            esperado
        ))
    };
    let singular = |visto: &mut bool| -> Result<(), String> {
        if *visto {
            Err(erro(&format!("{tipo} repetido na prancha")))
        } else {
            *visto = true;
            Ok(())
        }
    };
    let bool_de = |c: &str| sim_nao(c).ok_or_else(|| erro("campo S ou N esperado"));
    let texto = |c: &str| desescapar(c).map_err(|m| erro(&m));
    let num = |c: &str| numero(c, numero_linha, linha);
    match (tipo, partes) {
        ("V", [_, planta, teto, ocultas, coordenadas]) => {
            singular(&mut em.v)?;
            let p = &mut em.prancha.vistas;
            p.planta = bool_de(planta)?;
            p.teto = bool_de(teto)?;
            p.ocultas = bool_de(ocultas)?;
            p.coordenadas = bool_de(coordenadas)?;
        }
        ("V", _) => return Err(conta(4)),
        ("F", [_, mostrar, inverter, nome]) | ("L", [_, mostrar, inverter, nome]) => {
            let vista = VistaGravada {
                mostrar: bool_de(mostrar)?,
                inverter: bool_de(inverter)?,
                nome: texto(nome)?,
            };
            if tipo == "F" {
                singular(&mut em.f)?;
                em.prancha.vistas.frontal = vista;
            } else {
                singular(&mut em.l)?;
                em.prancha.vistas.lateral = vista;
            }
        }
        ("F", _) | ("L", _) => return Err(conta(3)),
        ("N", [_, referencia, agressividade, agua, modulo, tolerancias]) => {
            singular(&mut em.n)?;
            let n = &mut em.prancha.notas;
            n.referencia_de_nivel = texto(referencia)?;
            n.agressividade = texto(agressividade)?;
            n.agua_cimento = texto(agua)?;
            n.modulo = texto(modulo)?;
            n.tolerancias = texto(tolerancias)?;
        }
        ("N", _) => return Err(conta(5)),
        ("M", [_, livre]) => {
            let livre = texto(livre)?;
            em.prancha.notas.livre.push(livre);
        }
        ("M", _) => return Err(conta(1)),
        ("G", [_, letra, x, y, z, plano]) => {
            let corte = CorteGravadoForma {
                letra: texto(letra)?,
                olhar: [num(x)?, num(y)?, num(z)?],
                plano: num(plano)?,
            };
            conferir_corte(&corte, &em.prancha.cortes).map_err(|m| erro(&m))?;
            em.prancha.cortes.push(corte);
        }
        ("G", _) => return Err(conta(5)),
        ("Q", [_, x, y]) => {
            singular(&mut em.q)?;
            em.prancha.frente = [num(x)?, num(y)?];
            conferir_frente(em.prancha.frente).map_err(|m| erro(&m))?;
        }
        ("Q", _) => return Err(conta(2)),
        ("K", [_, x, y, z]) => {
            singular(&mut em.k)?;
            em.prancha.marca.centro = [num(x)?, num(y)?, num(z)?];
        }
        ("K", _) => return Err(conta(3)),
        ("J", [_, xx, yy, zz, xy, xz, yz]) => {
            singular(&mut em.j)?;
            em.prancha.marca.inercia = [num(xx)?, num(yy)?, num(zz)?, num(xy)?, num(xz)?, num(yz)?];
        }
        ("J", _) => return Err(conta(6)),
        ("H", [_, nx, ny, area]) => {
            if em.prancha.marca.frente.is_some() {
                return Err(erro("H repetido na prancha"));
            }
            em.prancha.marca.frente = Some(([num(nx)?, num(ny)?], num(area)?));
        }
        ("H", _) => return Err(conta(3)),
        ("Y", [_, x, y, z]) => {
            if !em.k {
                return Err(erro("Y antes do K da marca"));
            }
            em.prancha.marca.pontos.push([num(x)?, num(y)?, num(z)?]);
        }
        ("Y", _) => return Err(conta(3)),
        ("I", [_, x, y]) => {
            if em.prancha.insercao.is_some() {
                return Err(erro("I repetido na prancha"));
            }
            em.prancha.insercao = Some([num(x)?, num(y)?]);
        }
        ("I", _) => return Err(conta(2)),
        ("R", [_, numero_rev, data, descricao, autor]) => {
            em.prancha.revisoes.push(Revisao {
                numero: texto(numero_rev)?,
                data: texto(data)?,
                descricao: texto(descricao)?,
                autor: texto(autor)?,
            });
        }
        ("R", _) => return Err(conta(4)),
        _ => return Err(erro(&format!("tipo «{tipo}» sem tratamento"))),
    }
    Ok(())
}

/// Fecha a prancha em leitura: confere as linhas singulares e guarda a prancha no registro.
fn fechar(em: EmLeitura, registro: &mut RegistroForma) -> Result<(), String> {
    if let Some(falta) = em.falta() {
        return Err(format!(
            "linha {}: prancha {} sem a linha {falta}",
            em.linha_p, em.prancha.nome
        ));
    }
    registro.pranchas.push(em.prancha);
    Ok(())
}

/// Lê o registro do desenho. Sem o XRecord, é o registro vazio.
///
/// # Errors
/// O que `entradas_para_registro` recusa.
pub(crate) fn ler_registro_forma(host: &dyn HostApi) -> Result<RegistroForma, String> {
    match host.read_xrecord(DICIONARIO, NOME_FORMA_PRANCHAS) {
        Ok(entradas) => entradas_para_registro(&entradas),
        Err(_) => Ok(RegistroForma::default()),
    }
}

/// Grava (cria ou troca) o XRecord `FORMA_PRANCHAS` com o registro dado.
///
/// # Errors
/// O que `entradas_do_registro` recusa, ou falha do host ao criar ou trocar o XRecord.
pub(crate) fn gravar_registro_forma(
    host: &mut dyn HostApi,
    registro: &RegistroForma,
) -> Result<(), String> {
    let entradas = entradas_do_registro(registro)?;
    let gravado = if host.read_xrecord(DICIONARIO, NOME_FORMA_PRANCHAS).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_FORMA_PRANCHAS, entradas)
    } else {
        host.create_xrecord(DICIONARIO, NOME_FORMA_PRANCHAS, entradas)
    };
    gravado
        .map(|_| ())
        .map_err(|e| format!("não gravou o XRecord de pranchas de fôrma: {e}"))
}

/// Obra padrão de uma prancha nova: a do `FORMA_PRANCHAS` se tem algum campo; senão a do `ARMADURA_PRANCHAS`; senão a
/// obra vazia. Registro que não se lê conta como vazio, e o motivo volta nos avisos, para quem chama mostrar.
#[must_use]
pub(crate) fn obra_padrao(host: &dyn HostApi) -> (SeloObra, Vec<String>) {
    let mut avisos = Vec::new();
    let lidos = [
        ("fôrma", ler_registro_forma(host).map(|r| r.obra)),
        ("armação", ler_registro(host).map(|r| r.obra)),
    ];
    for (qual, lido) in lidos {
        match lido {
            Ok(obra) if !obra_vazia(&obra) => return (obra, avisos),
            Ok(_) => {}
            Err(motivo) => avisos.push(format!(
                "os dados da obra gravados nas pranchas de {qual} não se leem: {motivo}"
            )),
        }
    }
    (SeloObra::default(), avisos)
}

#[cfg(test)]
mod testes;

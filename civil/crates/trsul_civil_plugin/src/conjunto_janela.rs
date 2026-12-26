//! Dados da janela de `TRS_BARRA` guardados no desenho (Etapa 6B, Parte 3D1): XRecord `ARMADURA_CONJUNTOS_JANELA`
//! no dicionário `TRSUL_CIVIL` (esquema 1, uma linha `W|` por conjunto). Guarda o que foi digitado e clicado em
//! cada lançamento, para a edição reabrir a janela (Parte 3D2). Não é a receita: a receita está no registro
//! ([`crate::conjunto_dwg`]). Uma linha `W|` por conjunto, com o mesmo id do registro.
//!
//! Formato da linha: `W|id|campos|alvo|ref|ancora` (6 campos; a Parte 3D2 acrescentou a âncora, com 5 itens).
//! - `campos`: itens `chave=i:<índice>` (Choice) ou `chave=t:<texto>` (Text), separados por `;`, na ordem em que vieram.
//!   Em chave e texto, `%`, `|`, `;`, `=` e as quebras de linha vão escritos como `%25`, `%7C`, `%3B`, `%3D`, `%0A`, `%0D`.
//! - `alvo`: `P,x,y,z` (ponto de inserção) ou `L,<handle em hexadecimal>,x,y,z` (lado clicado e o ponto do clique).
//! - `ref`: `-` ou `rx,ry,ax,ay,ux,uy,cota` (referência do corte vertical usada no lançamento).
//! - `ancora`: `-` (por cotas) ou `lado,0|1,vertices,vertice,0|1` (a âncora da [`Ancora`]: o lado de referência, `1` se
//!   o clique estava mais perto do vértice inicial do lado, o número de vértices do contorno limpo, o vértice mais perto
//!   do clique e `1` se o contorno limpo é anti-horário, tudo no lançamento). Linha com a âncora de 3 itens (formato
//!   antigo) é ilegível. Quem é `L` em `alvo` tem âncora, e quem é `P` não tem. A âncora não depende do formato: a
//!   edição monta o clique sintético sobre o lado (ou no vértice) e escolhe os lados do formato de hoje. No formato Livre
//!   (Parte 8A) a âncora é fixa (`0,1,<vértices da linha limpa>,0,0`) e a edição relê a linha inteira.
//!
//! Todo número sai com `{}` (ida e volta exata) e é recusado se não for finito, nos dois sentidos.

use std::collections::HashMap;

use ocs_plugin_api::dialog::DialogValue;
use ocs_plugin_api::host::{Handle, HostApi, XRecordEntry, XRecordValue};

use aco_lista::conjunto::RegistroConjuntos;

use crate::barra_contorno::Referencia;
use crate::projeto_dwg::DICIONARIO;

/// Nome do XRecord dos dados da janela.
pub(crate) const NOME_JANELA: &str = "ARMADURA_CONJUNTOS_JANELA";
/// Esquema do XRecord (código 70 da primeira entrada).
const VERSAO_ESQUEMA: i16 = 1;

/// Valor de um campo da janela: o índice da opção escolhida (Choice) ou o texto digitado (Text).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CampoJanela {
    Indice(usize),
    Texto(String),
}

/// Onde o lançamento foi feito: o ponto de inserção (por cotas) ou o lado clicado da polilinha, com o ponto do clique.
/// `Registro` (`R`, Parte C2): conjunto convertido do Revit, sem lugar clicado; a pose é a do registro.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Alvo {
    Ponto([f64; 3]),
    Lado { handle: Handle, clique: [f64; 3] },
    Registro,
}

/// Âncora do lançamento no contorno, medida no contorno limpo: o lado de referência (o mais perto do clique), se o
/// clique estava mais perto do vértice inicial desse lado (`perto_do_inicio`), o número de vértices, o vértice mais
/// perto do clique (início do estribo) e o sentido do contorno. Não guarda o formato nem os índices dos lados do
/// formato: a edição refaz os lados do formato que está na janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ancora {
    /// Índice, no contorno limpo, do lado de referência.
    pub lado: usize,
    /// `true` se o clique estava mais perto de `V[lado]` que de `V[lado + 1]`.
    pub perto_do_inicio: bool,
    /// Número de vértices do contorno limpo no lançamento: se muda, a âncora não serve mais.
    pub vertices: usize,
    /// Índice, no contorno limpo, do vértice mais perto do clique: onde começa o estribo.
    pub vertice: usize,
    /// `true` se o contorno limpo era anti-horário no lançamento: se inverte, a âncora não serve mais.
    pub anti_horario: bool,
}

/// Dados de um conjunto para a janela: o id do conjunto no registro, os campos, o alvo, a referência do corte
/// vertical (quando o lançamento usou uma) e a âncora (só no lançamento pelo contorno).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DadosJanela {
    pub id: u32,
    pub campos: Vec<(String, CampoJanela)>,
    pub alvo: Alvo,
    pub referencia: Option<Referencia>,
    /// `None` no lançamento por cotas; no contorno, a âncora do clique.
    pub ancora: Option<Ancora>,
}

/// Mensagem de dados ilegíveis, com o motivo entre parênteses.
fn ilegivel(motivo: &str) -> String {
    format!("dados da janela ilegíveis ({motivo})")
}

/// Número para a linha: `{}` (ida e volta exata), recusado se não for finito.
fn numero(valor: f64) -> Result<String, String> {
    if valor.is_finite() {
        Ok(format!("{valor}"))
    } else {
        Err("número não finito".to_owned())
    }
}

/// Lê um número da linha; recusa o que não se lê ou não é finito.
fn ler_numero(texto: &str) -> Result<f64, String> {
    let valor: f64 = texto
        .parse()
        .map_err(|_| format!("número inválido «{texto}»"))?;
    if valor.is_finite() {
        Ok(valor)
    } else {
        Err("número não finito".to_owned())
    }
}

/// Ponto `x,y,z` (três números separados por vírgula, sem o rótulo).
fn ler_ponto(x: &str, y: &str, z: &str) -> Result<[f64; 3], String> {
    Ok([ler_numero(x)?, ler_numero(y)?, ler_numero(z)?])
}

/// Escreve um ponto `x,y,z`.
fn escreve_ponto(p: [f64; 3]) -> Result<String, String> {
    let [x, y, z] = p;
    Ok(format!("{},{},{}", numero(x)?, numero(y)?, numero(z)?))
}

/// Escapa o texto de chave ou valor: `%`, `|`, `;`, `=` e as quebras de linha.
pub(crate) fn escapa(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len());
    for ch in texto.chars() {
        match ch {
            '%' => saida.push_str("%25"),
            '|' => saida.push_str("%7C"),
            ';' => saida.push_str("%3B"),
            '=' => saida.push_str("%3D"),
            '\n' => saida.push_str("%0A"),
            '\r' => saida.push_str("%0D"),
            outro => saida.push(outro),
        }
    }
    saida
}

/// Desfaz [`escapa`]. Escape desconhecido ou incompleto é erro.
pub(crate) fn desescapa(texto: &str) -> Result<String, String> {
    let mut saida = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(pos) = resto.find('%') {
        let (antes, depois) = resto.split_at(pos);
        saida.push_str(antes);
        let codigo = depois
            .get(1..3)
            .ok_or_else(|| "escape incompleto no texto".to_owned())?;
        let ch = match codigo.to_ascii_uppercase().as_str() {
            "25" => '%',
            "7C" => '|',
            "3B" => ';',
            "3D" => '=',
            "0A" => '\n',
            "0D" => '\r',
            outro => return Err(format!("escape desconhecido %{outro}")),
        };
        saida.push(ch);
        resto = depois.get(3..).unwrap_or("");
    }
    saida.push_str(resto);
    Ok(saida)
}

/// Um item `chave=i:<índice>` ou `chave=t:<texto>`.
pub(crate) fn escreve_campo(chave: &str, campo: &CampoJanela) -> String {
    let valor = match campo {
        CampoJanela::Indice(i) => format!("i:{i}"),
        CampoJanela::Texto(t) => format!("t:{}", escapa(t)),
    };
    format!("{}={valor}", escapa(chave))
}

/// Lê um item de `campos`.
pub(crate) fn ler_campo(item: &str) -> Result<(String, CampoJanela), String> {
    let (chave, valor) = item
        .split_once('=')
        .ok_or_else(|| "campo sem «=»".to_owned())?;
    let chave = desescapa(chave)?;
    let campo = if let Some(indice) = valor.strip_prefix("i:") {
        CampoJanela::Indice(
            indice
                .parse()
                .map_err(|_| format!("índice inválido «{indice}»"))?,
        )
    } else if let Some(texto) = valor.strip_prefix("t:") {
        CampoJanela::Texto(desescapa(texto)?)
    } else {
        return Err(format!("valor de campo desconhecido «{valor}»"));
    };
    Ok((chave, campo))
}

fn escreve_alvo(alvo: Alvo) -> Result<String, String> {
    match alvo {
        Alvo::Ponto(p) => Ok(format!("P,{}", escreve_ponto(p)?)),
        Alvo::Lado { handle, clique } => {
            Ok(format!("L,{:X},{}", handle.value(), escreve_ponto(clique)?))
        }
        Alvo::Registro => Ok("R".to_owned()),
    }
}

fn ler_alvo(texto: &str) -> Result<Alvo, String> {
    let partes: Vec<&str> = texto.split(',').collect();
    match partes.as_slice() {
        ["R"] => Ok(Alvo::Registro),
        ["P", x, y, z] => Ok(Alvo::Ponto(ler_ponto(x, y, z)?)),
        ["L", handle, x, y, z] => {
            let valor = u64::from_str_radix(handle, 16)
                .map_err(|_| format!("handle inválido «{handle}»"))?;
            Ok(Alvo::Lado {
                handle: Handle::new(valor),
                clique: ler_ponto(x, y, z)?,
            })
        }
        _ => Err(format!("alvo desconhecido «{texto}»")),
    }
}

pub(crate) fn escreve_referencia(referencia: Option<Referencia>) -> Result<String, String> {
    match referencia {
        None => Ok("-".to_owned()),
        Some(r) => {
            let [rx, ry] = r.r;
            let [ax, ay] = r.a;
            let [ux, uy] = r.u;
            Ok(format!(
                "{},{},{},{},{},{},{}",
                numero(rx)?,
                numero(ry)?,
                numero(ax)?,
                numero(ay)?,
                numero(ux)?,
                numero(uy)?,
                numero(r.cota_m)?
            ))
        }
    }
}

fn escreve_ancora(ancora: Option<Ancora>) -> String {
    match ancora {
        None => "-".to_owned(),
        Some(a) => format!(
            "{},{},{},{},{}",
            a.lado,
            u8::from(a.perto_do_inicio),
            a.vertices,
            a.vertice,
            u8::from(a.anti_horario)
        ),
    }
}

fn ler_ancora(texto: &str) -> Result<Option<Ancora>, String> {
    if texto == "-" {
        return Ok(None);
    }
    let partes: Vec<&str> = texto.split(',').collect();
    let [lado, perto, vertices, vertice, anti] = partes.as_slice() else {
        return Err(format!("âncora com campos a mais ou a menos «{texto}»"));
    };
    let lado: usize = lado
        .parse()
        .map_err(|_| format!("lado da âncora inválido «{lado}»"))?;
    let perto_do_inicio = match *perto {
        "0" => false,
        "1" => true,
        outro => return Err(format!("sentido da âncora inválido «{outro}»")),
    };
    let vertices: usize = vertices
        .parse()
        .map_err(|_| format!("número de vértices da âncora inválido «{vertices}»"))?;
    let vertice: usize = vertice
        .parse()
        .map_err(|_| format!("vértice da âncora inválido «{vertice}»"))?;
    let anti_horario = match *anti {
        "0" => false,
        "1" => true,
        outro => return Err(format!("sentido do contorno da âncora inválido «{outro}»")),
    };
    Ok(Some(Ancora {
        lado,
        perto_do_inicio,
        vertices,
        vertice,
        anti_horario,
    }))
}

pub(crate) fn ler_referencia(texto: &str) -> Result<Option<Referencia>, String> {
    if texto == "-" {
        return Ok(None);
    }
    let partes: Vec<&str> = texto.split(',').collect();
    let [rx, ry, ax, ay, ux, uy, cota] = partes.as_slice() else {
        return Err(format!("referência com campos a mais ou a menos «{texto}»"));
    };
    Ok(Some(Referencia {
        r: [ler_numero(rx)?, ler_numero(ry)?],
        a: [ler_numero(ax)?, ler_numero(ay)?],
        u: [ler_numero(ux)?, ler_numero(uy)?],
        cota_m: ler_numero(cota)?,
    }))
}

impl DadosJanela {
    /// Uma linha `W|…` do XRecord. Recusa número não finito.
    ///
    /// # Errors
    /// `String` com o motivo (número não finito).
    pub(crate) fn para_linha(&self) -> Result<String, String> {
        let campos: Vec<String> = self
            .campos
            .iter()
            .map(|(chave, campo)| escreve_campo(chave, campo))
            .collect();
        Ok(format!(
            "W|{}|{}|{}|{}|{}",
            self.id,
            campos.join(";"),
            escreve_alvo(self.alvo)?,
            escreve_referencia(self.referencia)?,
            escreve_ancora(self.ancora)
        ))
    }

    /// Lê uma linha `W|…`. Campo a mais ou a menos, campo que não se lê e alvo ou referência desconhecidos são erro.
    /// Lado clicado sem `ancora`, ou `ancora` com alvo por cotas, também são erro (linha que não bate com o lançamento).
    ///
    /// # Errors
    /// `String` com o motivo.
    pub(crate) fn de_linha(linha: &str) -> Result<Self, String> {
        let partes: Vec<&str> = linha.split('|').collect();
        let [w, id, campos, alvo, referencia, ancora] = partes.as_slice() else {
            return Err(format!("linha com {} campo(s) em vez de 6", partes.len()));
        };
        if *w != "W" {
            return Err("linha que não começa por W".to_owned());
        }
        let id: u32 = id.parse().map_err(|_| format!("id inválido «{id}»"))?;
        let campos = if campos.is_empty() {
            Vec::new()
        } else {
            campos
                .split(';')
                .map(ler_campo)
                .collect::<Result<Vec<_>, String>>()?
        };
        let alvo = ler_alvo(alvo)?;
        let ancora = ler_ancora(ancora)?;
        match (alvo, ancora) {
            (Alvo::Lado { .. }, None) => return Err("lado clicado sem âncora".to_owned()),
            (Alvo::Ponto(_), Some(_)) => return Err("âncora num alvo por cotas".to_owned()),
            (Alvo::Registro, Some(_)) => return Err("âncora num alvo do registro".to_owned()),
            _ => {}
        }
        let referencia = ler_referencia(referencia)?;
        if matches!(alvo, Alvo::Registro) && referencia.is_some() {
            return Err("referência num alvo do registro".to_owned());
        }
        Ok(Self {
            id,
            campos,
            alvo,
            referencia,
            ancora,
        })
    }
}

/// Cabeçalho do XRecord: a primeira entrada é o esquema (código 70, versão 1). Sem ela, ou com outra versão, é erro.
fn conferir_cabecalho(entradas: &[XRecordEntry]) -> Result<(), String> {
    let Some(primeira) = entradas.first() else {
        return Err(ilegivel("XRecord vazio"));
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(VERSAO_ESQUEMA)) => Ok(()),
        (70, XRecordValue::Int16(v)) => Err(format!(
            "esquema dos dados da janela {v} desconhecido (esperado {VERSAO_ESQUEMA})"
        )),
        _ => Err(ilegivel("sem esquema (código 70)")),
    }
}

/// Dados da janela do desenho, com leitura estrita: qualquer linha ilegível é erro. Sem o XRecord, é a lista vazia.
/// A produção lê com [`ler_tolerante`]; esta fica para os testes.
#[cfg(test)]
pub(crate) fn ler(host: &dyn HostApi) -> Result<Vec<DadosJanela>, String> {
    let entradas = match host.read_xrecord(DICIONARIO, NOME_JANELA) {
        Err(_) => return Ok(Vec::new()),
        Ok(entradas) => entradas,
    };
    conferir_cabecalho(&entradas)?;
    let mut dados = Vec::with_capacity(entradas.len().saturating_sub(1));
    for entrada in entradas.iter().skip(1) {
        match &entrada.value {
            XRecordValue::String(linha) => {
                dados.push(DadosJanela::de_linha(linha).map_err(|motivo| ilegivel(&motivo))?);
            }
            _ => return Err(ilegivel("entrada que não é texto")),
        }
    }
    Ok(dados)
}

/// Id da linha `W|id|…`, se ele se lê. Linha ilegível sem id legível fica sem id.
fn id_da_linha(linha: &str) -> Option<u32> {
    linha.split('|').nth(1).and_then(|id| id.parse().ok())
}

/// Leitura tolerante (Parte 3D, rodada 2): linhas ilegíveis são puladas. Devolve os dados legíveis e, para cada linha
/// ilegível, o id dela (`None` se o id não se lê; entrada que não é texto também conta, sem id). Cabeçalho errado
/// (XRecord vazio, sem esquema 1) continua erro.
pub(crate) fn ler_tolerante_com_ids(
    host: &dyn HostApi,
) -> Result<(Vec<DadosJanela>, Vec<Option<u32>>), String> {
    let entradas = match host.read_xrecord(DICIONARIO, NOME_JANELA) {
        Err(_) => return Ok((Vec::new(), Vec::new())),
        Ok(entradas) => entradas,
    };
    conferir_cabecalho(&entradas)?;
    let mut dados = Vec::new();
    let mut ilegiveis = Vec::new();
    for entrada in entradas.iter().skip(1) {
        match &entrada.value {
            XRecordValue::String(linha) => match DadosJanela::de_linha(linha) {
                Ok(lido) => dados.push(lido),
                Err(_) => ilegiveis.push(id_da_linha(linha)),
            },
            _ => ilegiveis.push(None),
        }
    }
    Ok((dados, ilegiveis))
}

/// Dados legíveis da janela e quantas linhas ilegíveis foram puladas.
pub(crate) fn ler_tolerante(host: &dyn HostApi) -> Result<(Vec<DadosJanela>, usize), String> {
    let (dados, ilegiveis) = ler_tolerante_com_ids(host)?;
    Ok((dados, ilegiveis.len()))
}

/// Aviso de gravação com `k` linhas ilegíveis puladas: a gravação regrava as legíveis, e esses conjuntos perdem os
/// dados da janela (não poderão ser editados).
pub(crate) fn aviso_perdidos(comando: &str, k: usize) -> String {
    format!(
        "{comando}: aviso: {k} conjunto(s) perderam os dados da janela (linha ilegível) e não poderão ser editados"
    )
}

/// Grava os dados da janela (cria o XRecord ou atualiza o que existe).
pub(crate) fn gravar(host: &mut dyn HostApi, dados: &[DadosJanela]) -> Result<(), String> {
    let linhas = dados
        .iter()
        .map(DadosJanela::para_linha)
        .collect::<Result<Vec<String>, String>>()?;
    let mut entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA)];
    entradas.extend(
        linhas
            .into_iter()
            .map(|linha| XRecordEntry::string(1, linha)),
    );
    let gravado = if host.read_xrecord(DICIONARIO, NOME_JANELA).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_JANELA, entradas)
    } else {
        host.create_xrecord(DICIONARIO, NOME_JANELA, entradas)
    };
    gravado
        .map(|_| ())
        .map_err(|e| format!("não gravou os dados da janela: {e}"))
}

/// Lê os dados (tolerante), tira os que não têm conjunto no registro, acrescenta o `novo` (se houver) e grava. Se o
/// `novo` é de um id que já tinha linha (edição), a linha antiga sai: fica uma linha por id. Linhas ilegíveis saem
/// (a gravação regrava só as legíveis). Devolve quantas linhas ilegíveis perderam os dados de verdade: as de conjunto
/// que continua no registro, e as sem id legível. Linha ilegível de conjunto que já saiu do registro (apagado) não
/// conta: não há conjunto que perca nada.
pub(crate) fn atualizar(
    host: &mut dyn HostApi,
    registro: &RegistroConjuntos,
    novo: Option<DadosJanela>,
) -> Result<usize, String> {
    let (mut dados, ilegiveis) = ler_tolerante_com_ids(host)?;
    let perdidos = ilegiveis
        .iter()
        .filter(|id| match id {
            Some(id) => registro.conjuntos.iter().any(|c| c.id == *id),
            None => true,
        })
        .count();
    dados.retain(|d| registro.conjuntos.iter().any(|c| c.id == d.id));
    if let Some(novo) = &novo {
        dados.retain(|d| d.id != novo.id);
    }
    dados.extend(novo);
    gravar(host, &dados)?;
    Ok(perdidos)
}

/// Campos da janela que o desenho guarda: os valores de `Choice` (índice) e de `Text`, em ordem alfabética da
/// chave. Os outros tipos de valor não entram.
pub(crate) fn campos_do_mapa(mapa: &HashMap<String, DialogValue>) -> Vec<(String, CampoJanela)> {
    let mut campos: Vec<(String, CampoJanela)> = mapa
        .iter()
        .filter_map(|(chave, valor)| match valor {
            DialogValue::Choice { index, .. } => Some((chave.clone(), CampoJanela::Indice(*index))),
            // O nome da peça vai aparado (m8): o que o desenho guarda é o que o IFC usa.
            DialogValue::Text(texto) if chave == ID_NOME_PECA => {
                Some((chave.clone(), CampoJanela::Texto(texto.trim().to_owned())))
            }
            DialogValue::Text(texto) => Some((chave.clone(), CampoJanela::Texto(texto.clone()))),
            _ => None,
        })
        .collect();
    campos.sort_by(|a, b| a.0.cmp(&b.0));
    campos
}

/// Id do campo de texto «Peça de concreto no IFC» das janelas de barra e de malha (o nome da peça no IFC).
pub(crate) const ID_NOME_PECA: &str = "nome_peca";
/// Tamanho máximo do nome da peça, em caracteres (depois de aparado).
pub(crate) const MAX_NOME_PECA: usize = 60;
/// Rótulo do campo do nome da peça nas janelas.
pub(crate) const ROTULO_NOME_PECA: &str =
    "Peça de concreto no IFC (nome; vazio = achar pela posição)";

/// Nome da peça digitado na janela, aparado e validado. Vazio = achar a peça pela posição. Recusa mais de
/// [`MAX_NOME_PECA`] caracteres e `|`, `;`, `=` ou caractere de controle (quebra de linha): o nome vai para a linha
/// do desenho. A mensagem sai com o prefixo do comando.
pub(crate) fn nome_da_peca(
    mapa: &HashMap<String, DialogValue>,
    comando: &str,
) -> Result<String, String> {
    let bruto = match mapa.get(ID_NOME_PECA) {
        Some(DialogValue::Text(texto)) => texto.as_str(),
        _ => "",
    };
    validar_nome_peca(bruto, comando)
}

/// Nome da peça guardado nos campos de uma janela, aparado. Vazio se o campo não existe (desenho antigo) ou não é texto.
pub(crate) fn nome_dos_campos(campos: &[(String, CampoJanela)]) -> String {
    campos
        .iter()
        .find_map(|(chave, campo)| match campo {
            CampoJanela::Texto(texto) if chave == ID_NOME_PECA => Some(texto.trim().to_owned()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Confere o nome guardado nos campos (o que a janela mandou): usado antes do clique, para um pedido que chega
/// sem passar por [`nome_da_peca`]. Nome vazio passa.
pub(crate) fn validar_nome_nos_campos(
    campos: &[(String, CampoJanela)],
    comando: &str,
) -> Result<(), String> {
    validar_nome_peca(&nome_dos_campos(campos), comando).map(|_| ())
}

/// Aparado, com no máximo [`MAX_NOME_PECA`] caracteres e sem os caracteres proibidos.
fn validar_nome_peca(bruto: &str, comando: &str) -> Result<String, String> {
    let nome = bruto.trim();
    if nome.chars().count() > MAX_NOME_PECA {
        return Err(format!(
            "{comando}: nome da peça passa de {MAX_NOME_PECA} caracteres"
        ));
    }
    if let Some(proibido) = nome
        .chars()
        .find(|c| matches!(c, '|' | ';' | '=') || c.is_control())
    {
        return Err(format!(
            "{comando}: nome da peça não pode ter {}",
            if proibido.is_control() {
                "quebra de linha ou controle".to_owned()
            } else {
                format!("«{proibido}»")
            }
        ));
    }
    Ok(nome.to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use aco_lista::encosto::Distribuicao;
    use aco_lista::formato::{Receita, UsoDobra};
    use aco_lista::{Aco, Bitola, ListaDeFerros};

    use super::*;
    use crate::teste_host::FakeHost;

    /// Reta de 100 cm, Ø10 CA-50, uma barra, na origem (só para dar id ao registro).
    fn novo() -> aco_lista::conjunto::NovoConjunto {
        aco_lista::conjunto::NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D10,
            uso: UsoDobra::Barra,
            receita: Receita::reta(100.0),
            origem_m: [0.0, 0.0, 0.0],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao::unica(),
            cobrimento_cm: 0.0,
        }
    }

    /// Registro com `n` conjuntos (ids 1 a n).
    fn registro_com(n: u32) -> RegistroConjuntos {
        let mut r = RegistroConjuntos::default();
        for _ in 0..n {
            r.inserir(&ListaDeFerros::default(), novo())
                .expect("inserir");
        }
        r
    }

    /// Dados de exemplo: âncora (lado 0, perto do início, 4 vértices) quando o alvo é um lado; nenhuma quando é ponto.
    fn dados(id: u32, alvo: Alvo, referencia: Option<Referencia>) -> DadosJanela {
        let ancora = match alvo {
            Alvo::Lado { .. } => Some(Ancora {
                lado: 0,
                perto_do_inicio: true,
                vertices: 4,
                vertice: 0,
                anti_horario: true,
            }),
            Alvo::Ponto(_) | Alvo::Registro => None,
        };
        DadosJanela {
            id,
            campos: vec![
                ("a".to_owned(), CampoJanela::Indice(1)),
                ("b".to_owned(), CampoJanela::Texto("50".to_owned())),
            ],
            alvo,
            referencia,
            ancora,
        }
    }

    fn referencia() -> Referencia {
        Referencia {
            r: [0.1, -2.5e-7],
            a: [123.456789, 1.0 / 3.0],
            u: [0.6, 0.8],
            cota_m: 2.0,
        }
    }

    #[test]
    fn texto_com_separadores_e_quebras_vai_e_volta() {
        let texto = "a|b;c=d%e\nf\rg%25";
        let d = DadosJanela {
            id: 7,
            campos: vec![
                (
                    "chave|=;%x".to_owned(),
                    CampoJanela::Texto(texto.to_owned()),
                ),
                ("n".to_owned(), CampoJanela::Indice(3)),
            ],
            alvo: Alvo::Ponto([1.5, -0.25, 0.0]),
            referencia: None,
            ancora: None,
        };
        let linha = d.para_linha().expect("linha");
        assert!(!linha.contains('\n') && !linha.contains('\r'), "{linha}");
        assert_eq!(linha.split('|').count(), 6, "{linha}");
        assert_eq!(DadosJanela::de_linha(&linha), Ok(d));
    }

    #[test]
    fn lado_com_handle_e_referencia_vao_e_voltam_exatos() {
        let d = dados(
            3,
            Alvo::Lado {
                handle: Handle::new(0xABC_DEF),
                clique: [4.02, 0.15, 0.1 + 0.2],
            },
            Some(referencia()),
        );
        let linha = d.para_linha().expect("linha");
        assert!(
            linha.contains("|L,ABCDEF,4.02,0.15,0.30000000000000004|"),
            "{linha}"
        );
        assert!(linha.ends_with("|0,1,4,0,1"), "{linha}");
        assert_eq!(DadosJanela::de_linha(&linha), Ok(d));
    }

    #[test]
    fn sem_campos_e_com_ponto_tem_a_linha_minima() {
        let d = DadosJanela {
            id: 1,
            campos: Vec::new(),
            alvo: Alvo::Ponto([0.0, 0.0, 0.0]),
            referencia: None,
            ancora: None,
        };
        assert_eq!(d.para_linha(), Ok("W|1||P,0,0,0|-|-".to_owned()));
        assert_eq!(DadosJanela::de_linha("W|1||P,0,0,0|-|-"), Ok(d));
    }

    #[test]
    fn ancora_com_clique_mais_perto_do_fim_vai_e_volta() {
        let d = DadosJanela {
            ancora: Some(Ancora {
                lado: 2,
                perto_do_inicio: false,
                vertices: 5,
                vertice: 3,
                anti_horario: false,
            }),
            ..dados(
                5,
                Alvo::Lado {
                    handle: Handle::new(0x10),
                    clique: [1.0, 0.0, 0.0],
                },
                None,
            )
        };
        let linha = d.para_linha().expect("linha");
        assert!(linha.ends_with("|2,0,5,3,0"), "{linha}");
        assert_eq!(DadosJanela::de_linha(&linha), Ok(d));
    }

    #[test]
    fn numero_nao_finito_e_recusado_na_escrita() {
        let nan = dados(1, Alvo::Ponto([f64::NAN, 0.0, 0.0]), None);
        assert!(nan.para_linha().is_err());
        let inf = dados(
            1,
            Alvo::Lado {
                handle: Handle::new(1),
                clique: [0.0, f64::INFINITY, 0.0],
            },
            None,
        );
        assert!(inf.para_linha().is_err());
        let ref_inf = dados(
            1,
            Alvo::Ponto([0.0, 0.0, 0.0]),
            Some(Referencia {
                cota_m: f64::NEG_INFINITY,
                ..referencia()
            }),
        );
        assert!(ref_inf.para_linha().is_err());
    }

    #[test]
    fn linhas_que_nao_se_leem_viram_erro() {
        assert!(DadosJanela::de_linha("W|1|a=i:1|P,0,0,0|-|-").is_ok());
        assert!(DadosJanela::de_linha("W|1|a=i:1|L,1,0,0,0|-|0,1,4,0,1").is_ok());
        assert_eq!(
            DadosJanela::de_linha("W|1|a=i:1|P,0,0,0").err().as_deref(),
            Some("linha com 4 campo(s) em vez de 6")
        );
        for ruim in [
            "W|1|a=i:1|P,0,0,0",
            // 5 campos: o formato de 5 nunca foi publicado, e não se lê.
            "W|1|a=i:1|P,0,0,0|-",
            "W|1|a=i:x|P,0,0,0|-|-",
            "W|1|a=i:1|X,0,0,0|-|-",
            "W|1|a=i:1|P,NaN,0,0|-|-",
            "W|1|a=i:1|P,abc,0,0|-|-",
            "W|1|a=i:1|L,zz,0,0,0|-|0,1,0",
            "W|1|a=i:1|P,0,0,0|1,2,3,4,5,6|-",
            "W|1|a=q:1|P,0,0,0|-|-",
            "W|1|a%ZZ=i:1|P,0,0,0|-|-",
            "X|1|a=i:1|P,0,0,0|-|-",
            "W|x|a=i:1|P,0,0,0|-|-",
            "W|1|sem_igual|P,0,0,0|-|-",
            // Âncora: campos a mais ou a menos, número que não se lê, sentido que não é 0 nem 1.
            "W|1|a=i:1|P,0,0,0|-|1,2",
            "W|1|a=i:1|P,0,0,0|-|1,2,0,9",
            "W|1|a=i:1|P,0,0,0|-|1,2,0,9,0,0",
            "W|1|a=i:1|P,0,0,0|-|x,2,0,0,0",
            "W|1|a=i:1|P,0,0,0|-|1,y,0,0,0",
            "W|1|a=i:1|P,0,0,0|-|1,2,2,0,0",
            "W|1|a=i:1|L,1,0,0,0|-|1,1,x,0,0",
            "W|1|a=i:1|L,1,0,0,0|-|1,1,-2,0,0",
            // Formato antigo de 3 itens (nunca publicado): ilegível.
            "W|1|a=i:1|L,1,0,0,0|-|1,1,2",
            "W|1|a=i:1|L,1,0,0,0|-|1,1,2,x,0",
            "W|1|a=i:1|L,1,0,0,0|-|1,1,2,0,2",
            // Lado clicado sem âncora, e âncora num alvo por cotas.
            "W|1|a=i:1|L,1,0,0,0|-|-",
            "W|1|a=i:1|P,0,0,0|-|0,1,4,0,1",
        ] {
            assert!(DadosJanela::de_linha(ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn escapa_e_desescapa_vao_e_voltam() {
        for texto in ["", "100%", "%25", "a|b;c=d", "linha\nfim\r", "ok"] {
            assert_eq!(desescapa(&escapa(texto)), Ok(texto.to_owned()), "{texto}");
        }
        assert_eq!(escapa("a|b;c=d%"), "a%7Cb%3Bc%3Dd%25");
        assert_eq!(desescapa("%7c"), Ok("|".to_owned()));
        assert!(desescapa("100%").is_err());
        assert_eq!(
            desescapa("%7"),
            Err("escape incompleto no texto".to_owned())
        );
        assert!(desescapa("%ZZ").is_err());
    }

    #[test]
    fn campos_do_mapa_guarda_choice_e_text_em_ordem_e_ignora_o_resto() {
        let mut mapa: HashMap<String, DialogValue> = HashMap::new();
        mapa.insert(
            "formato".to_owned(),
            DialogValue::Choice {
                index: 2,
                text: "U".to_owned(),
            },
        );
        mapa.insert("a".to_owned(), DialogValue::Text("56".to_owned()));
        mapa.insert("espacamento".to_owned(), DialogValue::Text("15".to_owned()));
        mapa.insert("numero".to_owned(), DialogValue::Number(3.0));
        mapa.insert("flag".to_owned(), DialogValue::Bool(true));
        assert_eq!(
            campos_do_mapa(&mapa),
            vec![
                ("a".to_owned(), CampoJanela::Texto("56".to_owned())),
                (
                    "espacamento".to_owned(),
                    CampoJanela::Texto("15".to_owned())
                ),
                ("formato".to_owned(), CampoJanela::Indice(2)),
            ]
        );
    }

    #[test]
    fn gravar_atualiza_o_xrecord_que_ja_existe_mesmo_com_criar_recusado() {
        let mut host = FakeHost::default();
        gravar(&mut host, &[dados(1, Alvo::Ponto([0.0, 0.0, 0.0]), None)])
            .expect("primeira gravação");
        host.falha_create = true;
        gravar(&mut host, &[dados(2, Alvo::Ponto([1.0, 0.0, 0.0]), None)])
            .expect("atualizar sem criar");
        let lidos = ler(&host).expect("ler");
        assert_eq!(lidos.len(), 1);
        assert_eq!(lidos[0].id, 2);
    }

    #[test]
    fn gravar_recusado_diz_o_motivo() {
        let mut host = FakeHost {
            falha_create: true,
            ..Default::default()
        };
        assert_eq!(
            gravar(&mut host, &[dados(1, Alvo::Ponto([0.0, 0.0, 0.0]), None)]),
            Err("não gravou os dados da janela: falha simulada ao criar o XRecord".to_owned())
        );
    }

    #[test]
    fn sem_xrecord_e_vazio_e_gravar_vai_e_volta() {
        let mut host = FakeHost::default();
        assert_eq!(ler(&host), Ok(Vec::new()));
        let grav = vec![
            dados(1, Alvo::Ponto([0.0, 0.0, 0.0]), None),
            dados(
                2,
                Alvo::Lado {
                    handle: Handle::new(9),
                    clique: [1.0, 2.0, 3.0],
                },
                Some(referencia()),
            ),
        ];
        gravar(&mut host, &grav).expect("gravar");
        assert_eq!(ler(&host), Ok(grav));
        assert!(matches!(
            host.xrecords[NOME_JANELA][0].value,
            XRecordValue::Int16(1)
        ));
        // Gravar de novo atualiza o que existe.
        gravar(&mut host, &[]).expect("gravar vazio");
        assert_eq!(ler(&host), Ok(Vec::new()));
    }

    #[test]
    fn ler_recusa_registro_ilegivel_com_o_motivo() {
        let mut host = FakeHost::default();
        host.xrecords.insert(NOME_JANELA.to_owned(), Vec::new());
        assert!(ler(&host).unwrap_err().contains("XRecord vazio"));
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            vec![XRecordEntry::string(1, "W|1||P,0,0,0|-".to_owned())],
        );
        assert!(ler(&host).unwrap_err().contains("sem esquema"));
        host.xrecords
            .insert(NOME_JANELA.to_owned(), vec![XRecordEntry::int16(70, 2)]);
        assert_eq!(
            ler(&host),
            Err("esquema dos dados da janela 2 desconhecido (esperado 1)".to_owned())
        );
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            vec![XRecordEntry::int16(70, 1), XRecordEntry::int16(1, 5)],
        );
        assert!(ler(&host).unwrap_err().contains("entrada que não é texto"));
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            vec![
                XRecordEntry::int16(70, 1),
                XRecordEntry::string(1, "W|1|a=i:1|X|-|-".to_owned()),
            ],
        );
        assert!(
            ler(&host)
                .unwrap_err()
                .starts_with("dados da janela ilegíveis (alvo desconhecido")
        );
    }

    #[test]
    fn atualizar_com_id_que_ja_tem_linha_fica_so_com_a_nova() {
        let mut host = FakeHost::default();
        gravar(&mut host, &[dados(1, Alvo::Ponto([0.0, 0.0, 0.0]), None)]).expect("gravar");
        let novo = DadosJanela {
            campos: vec![("a".to_owned(), CampoJanela::Texto("70".to_owned()))],
            ..dados(1, Alvo::Ponto([0.0, 0.0, 0.0]), None)
        };
        atualizar(&mut host, &registro_com(1), Some(novo.clone())).expect("atualizar");
        assert_eq!(ler(&host), Ok(vec![novo]));
    }

    #[test]
    fn atualizar_tira_os_ids_sem_conjunto_e_acrescenta_o_novo() {
        let mut host = FakeHost::default();
        gravar(
            &mut host,
            &[
                dados(1, Alvo::Ponto([0.0, 0.0, 0.0]), None),
                dados(9, Alvo::Ponto([1.0, 0.0, 0.0]), None),
            ],
        )
        .expect("gravar");
        let registro = registro_com(2);
        atualizar(
            &mut host,
            &registro,
            Some(dados(2, Alvo::Ponto([2.0, 0.0, 0.0]), None)),
        )
        .expect("atualizar");
        let ids: Vec<u32> = ler(&host).expect("ler").iter().map(|d| d.id).collect();
        assert_eq!(ids, vec![1, 2]);
        // Sem novo (apagar): só tira o que saiu do registro.
        atualizar(&mut host, &registro_com(1), None).expect("atualizar sem novo");
        let ids: Vec<u32> = ler(&host).expect("ler").iter().map(|d| d.id).collect();
        assert_eq!(ids, vec![1]);
    }

    /// XRecord com esquema 1 e as linhas de texto dadas.
    fn xrecord_com(linhas: &[&str]) -> Vec<XRecordEntry> {
        let mut entradas = vec![XRecordEntry::int16(70, 1)];
        entradas.extend(
            linhas
                .iter()
                .map(|l| XRecordEntry::string(1, (*l).to_owned())),
        );
        entradas
    }

    #[test]
    fn ler_tolerante_pula_a_linha_ruim_no_meio_e_conta() {
        let mut host = FakeHost::default();
        let ok1 = dados(1, Alvo::Ponto([0.0, 0.0, 0.0]), None);
        let ok3 = dados(3, Alvo::Ponto([1.0, 0.0, 0.0]), None);
        let l1 = ok1.para_linha().expect("linha 1");
        let l3 = ok3.para_linha().expect("linha 3");
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            xrecord_com(&[&l1, "W|2|a=i:1|X,0,0,0|-|-", &l3]),
        );
        assert_eq!(ler_tolerante(&host), Ok((vec![ok1, ok3], 1)));
        assert_eq!(
            ler_tolerante_com_ids(&host).map(|(_, ids)| ids),
            Ok(vec![Some(2)])
        );
        // A leitura estrita (só dos testes) continua recusando o desenho com linha ruim.
        assert!(ler(&host).is_err());
    }

    #[test]
    fn linha_sem_id_legivel_fica_sem_id_e_conta() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            xrecord_com(&["W|x|lixo", "pedaço solto"]),
        );
        assert_eq!(ler_tolerante(&host), Ok((Vec::new(), 2)));
        assert_eq!(
            ler_tolerante_com_ids(&host),
            Ok((Vec::new(), vec![None, None]))
        );
    }

    #[test]
    fn cabecalho_ruim_continua_erro_na_leitura_tolerante() {
        let mut host = FakeHost::default();
        host.xrecords.insert(NOME_JANELA.to_owned(), Vec::new());
        assert!(ler_tolerante(&host).unwrap_err().contains("XRecord vazio"));
        host.xrecords
            .insert(NOME_JANELA.to_owned(), vec![XRecordEntry::int16(70, 2)]);
        assert_eq!(
            ler_tolerante(&host),
            Err("esquema dos dados da janela 2 desconhecido (esperado 1)".to_owned())
        );
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            vec![XRecordEntry::string(1, "W|1||P,0,0,0|-".to_owned())],
        );
        assert!(ler_tolerante(&host).unwrap_err().contains("sem esquema"));
    }

    #[test]
    fn atualizar_regrava_as_legiveis_tira_a_ruim_e_devolve_quantas_saiu() {
        let mut host = FakeHost::default();
        let ok1 = dados(1, Alvo::Ponto([0.0, 0.0, 0.0]), None);
        let l1 = ok1.para_linha().expect("linha");
        host.xrecords
            .insert(NOME_JANELA.to_owned(), xrecord_com(&[&l1, "W|2|lixo"]));
        let novo = dados(3, Alvo::Ponto([2.0, 0.0, 0.0]), None);
        let perdidos =
            atualizar(&mut host, &registro_com(3), Some(novo.clone())).expect("atualizar");
        assert_eq!(perdidos, 1);
        assert_eq!(ler(&host), Ok(vec![ok1, novo]));
    }

    #[test]
    fn aviso_de_linhas_perdidas_diz_quantas_e_o_que_fica() {
        assert_eq!(
            aviso_perdidos("TRS_BARRA", 2),
            "TRS_BARRA: aviso: 2 conjunto(s) perderam os dados da janela (linha ilegível) e não poderão ser editados"
        );
    }

    #[test]
    fn ancora_com_campos_que_nao_se_leem_e_recusada_e_a_ida_e_volta_e_exata() {
        let a = Ancora {
            lado: 3,
            perto_do_inicio: true,
            vertices: 7,
            vertice: 2,
            anti_horario: true,
        };
        assert_eq!(escreve_ancora(Some(a)), "3,1,7,2,1");
        assert_eq!(ler_ancora("3,1,7,2,1"), Ok(Some(a)));
        assert_eq!(ler_ancora("-"), Ok(None));
        assert!(ler_ancora("3,1").is_err());
        // Formato antigo (3 itens, sem vértice nem sentido): ilegível.
        assert!(ler_ancora("3,1,7").is_err());
        assert!(ler_ancora("x,1,7,2,1").is_err());
        assert!(ler_ancora("3,2,7,2,1").is_err());
        assert!(ler_ancora("3,1,x,2,1").is_err());
        assert!(ler_ancora("3,1,7,x,1").is_err());
        assert!(ler_ancora("3,1,7,2,2").is_err());
        assert!(ler_ancora("3,1,7,2,1,9").is_err());
        // Os dois sentidos trocados entre si: cada um vai para o seu campo.
        let cruzada = Ancora {
            lado: 0,
            perto_do_inicio: true,
            vertices: 4,
            vertice: 0,
            anti_horario: false,
        };
        assert_eq!(escreve_ancora(Some(cruzada)), "0,1,4,0,0");
        assert_eq!(ler_ancora("0,1,4,0,0"), Ok(Some(cruzada)));
        let cruzada_2 = Ancora {
            perto_do_inicio: false,
            anti_horario: true,
            ..cruzada
        };
        assert_eq!(escreve_ancora(Some(cruzada_2)), "0,0,4,0,1");
        assert_eq!(ler_ancora("0,0,4,0,1"), Ok(Some(cruzada_2)));
    }

    #[test]
    fn ler_tolerante_conta_entrada_que_nao_e_texto() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            vec![XRecordEntry::int16(70, 1), XRecordEntry::int16(1, 5)],
        );
        let (dados, ilegiveis) = ler_tolerante_com_ids(&host).expect("leitura");
        assert!(dados.is_empty());
        assert_eq!(ilegiveis, vec![None]);
    }

    #[test]
    fn atualizar_conta_so_a_ilegivel_de_conjunto_que_fica_no_registro() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            xrecord_com(&["W|2|lixo", "W|5|lixo", "pedaço solto"]),
        );
        // Registro com os conjuntos 1 a 3: a do 2 fica e conta; a do 5 já saiu do registro e não conta; a sem id
        // legível conta (não dá para saber de que conjunto é).
        let perdidos = atualizar(&mut host, &registro_com(3), None).expect("atualizar");
        assert_eq!(perdidos, 2);
        // Registro vazio (o conjunto 2 foi apagado): a linha dele não conta, e a sem id legível ainda conta.
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            xrecord_com(&["W|2|lixo", "pedaço solto"]),
        );
        let depois = atualizar(&mut host, &registro_com(0), None).expect("atualizar");
        assert_eq!(depois, 1);
    }

    #[test]
    fn linha_do_convertido_vai_e_volta_com_alvo_r() {
        // O conjunto convertido não tem lugar clicado; o alvo é `R`, com `-` na âncora e na referência.
        let d = DadosJanela {
            id: 9,
            campos: vec![
                ("modo".to_owned(), CampoJanela::Indice(1)),
                ("a".to_owned(), CampoJanela::Texto("300".to_owned())),
                ("peca".to_owned(), CampoJanela::Texto("3,0123".to_owned())),
            ],
            alvo: Alvo::Registro,
            referencia: None,
            ancora: None,
        };
        assert_eq!(
            d.para_linha(),
            Ok("W|9|modo=i:1;a=t:300;peca=t:3,0123|R|-|-".to_owned())
        );
        assert_eq!(
            DadosJanela::de_linha("W|9|modo=i:1;a=t:300;peca=t:3,0123|R|-|-"),
            Ok(d)
        );
        assert!(
            DadosJanela::de_linha("W|9|modo=i:1|R|0,0,1,0,0,1,0|-").is_err(),
            "referência num alvo do registro"
        );
        assert!(
            DadosJanela::de_linha("W|9|modo=i:1|R|-|0,1,4,0,1").is_err(),
            "âncora num alvo do registro"
        );
    }
}

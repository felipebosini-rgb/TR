//! Registro das pranchas de armação no desenho (Parte 7C1): selo da obra, pranchas, cortes e revisões.
//!
//! Sem comando e sem `HostApi` nas funções de dado: só a leitura e a gravação do XRecord
//! `ARMADURA_PRANCHAS` (dicionário `TRSUL_CIVIL`) usam o host. Regras:
//! - Esquema 1 (código 70). Depois, código 1, uma linha por vez, nesta ordem:
//!   `S|cliente|obra|projeto|responsavel|registro|projetista|visto|desenhista` (logo após o esquema);
//!   por prancha, `P|nome|A1, A2 ou A3|S ou N|titulo|desenho|data|observacoes`, seguida, se a prancha é de
//!   uma peça, de `E|armacao|B:id ou I:texto|nome|forma` (zero ou uma, logo depois do `P`; `nome` e `forma` são o
//!   `_nome` e a `_forma` da armação do Revit, vazios no BIM), de uma `C|corte` por corte e de
//!   uma `R|numero|data|descricao|autor` por revisão.
//! - Na gravação, `|` vira `/` e quebra de linha vira espaço (`limpar_campo`).
//! - Na leitura nada é descartado calado: esquema diferente de 1, linha que não lê (campos a mais ou a
//!   menos, tipo desconhecido, `C` ou `R` antes do primeiro `P`, formato desconhecido) é erro com o número
//!   da linha (a linha 1 é o esquema). Sem o XRecord, o registro é vazio.
//! - `nome_valido`: aparado; não pode ser vazio, ter `|` ou quebra de linha, ser «Todas» (sem diferença de
//!   maiúscula nem acento), nem ter slug vazio, nem passar de 60 letras no slug.
//! - `slug` tira acento, põe em maiúsculas, mantém letra e algarismo ASCII e troca cada sequência de outros
//!   caracteres por um `-` (sem `-` nas pontas). «Pilar 1 / viga» vira `PILAR-1-VIGA`.
//! - Nome de folha: `TRS-ARM-` + slug + `-` + índice + 1 com dois algarismos no mínimo. `indice_da_folha` faz
//!   a volta: o prefixo tem de bater exato (sem diferença de maiúscula) e o resto só tem algarismos, ≥ 1.

use aco_lista::folha::FormatoFolha;
use ocs_plugin_api::host::{HostApi, XRecordEntry, XRecordValue};

use crate::armadura_concreto::limpar_campo;
use crate::armadura_corte::sem_acento_minusculo;
use crate::armar_dwg::{OrigemPeca, ler_origem};
use crate::armar_ifc::Assinatura;

/// Dicionário do XRecord de pranchas (o mesmo do projeto).
pub(crate) const DICIONARIO: &[&str] = crate::projeto_dwg::DICIONARIO;
/// Nome do XRecord de pranchas.
const NOME_PRANCHAS: &str = "ARMADURA_PRANCHAS";
/// Esquema do XRecord de pranchas (código 70).
const VERSAO_ESQUEMA_PRANCHAS: i16 = 1;
/// Prefixo do nome das folhas de uma prancha.
const PREFIXO_FOLHA: &str = "TRS-ARM-";
/// Nome reservado para «ver todas as pranchas»: não pode ser nome de prancha.
const NOME_RESERVADO_PRANCHA: &str = "todas";
/// Tamanho máximo do slug do nome da prancha (com ele sai o nome da folha, que o desenho limita).
const LIMITE_NOME_LETRAS: usize = 60;

/// Dados da obra que vão no selo de todas as folhas.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct SeloObra {
    pub cliente: String,
    pub obra: String,
    pub projeto: String,
    pub responsavel: String,
    pub registro: String,
    pub projetista: String,
    pub visto: String,
    pub desenhista: String,
}

/// Uma revisão da prancha, na tabela de revisões do selo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Revisao {
    pub numero: String,
    pub data: String,
    pub descricao: String,
    pub autor: String,
}

/// Peça armada de uma prancha de peça: a armação (número no desenho), a origem da peça (id BIM ou texto do IFC)
/// e o nome do Revit guardado na armação (`_nome`; vazio no BIM e em armação sem nome). O número sozinho não basta:
/// ele é reaproveitado depois de apagar a última armação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PecaDaPrancha {
    pub armacao: u32,
    pub origem: OrigemPeca,
    pub nome: String,
    /// Forma da peça (`_forma` da armação, o texto de `Assinatura::para_texto`); vazia no BIM. É o que acha a peça
    /// depois que o Revit renumera o IFC (I1).
    pub forma: String,
}

/// Uma prancha gravada: nome, formato, cortes que ela mostra e os campos do selo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PranchaGravada {
    pub nome: String,
    pub formato: FormatoFolha,
    /// Nomes dos cortes (de `ARMADURA_CORTES`) que a prancha mostra, na ordem.
    pub cortes: Vec<String>,
    /// Se a prancha traz as posições sem barra (avulsas) que o usuário pôs na folha.
    pub avulsas: bool,
    pub titulo: String,
    pub desenho: String,
    pub data: String,
    pub observacoes: String,
    pub revisoes: Vec<Revisao>,
    /// Peça armada de que a prancha é (só as de peça); `None` nas pranchas comuns.
    pub peca: Option<PecaDaPrancha>,
}

/// Tudo o que o XRecord de pranchas guarda: o selo da obra e as pranchas, na ordem.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct RegistroPranchas {
    pub obra: SeloObra,
    pub pranchas: Vec<PranchaGravada>,
}

/// Entradas do XRecord para o registro: esquema, linha da obra e, por prancha, `P`, `C` e `R`.
#[must_use]
pub(crate) fn registro_para_entradas(registro: &RegistroPranchas) -> Vec<XRecordEntry> {
    let o = &registro.obra;
    let mut entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA_PRANCHAS)];
    let obra = [
        o.cliente.as_str(),
        o.obra.as_str(),
        o.projeto.as_str(),
        o.responsavel.as_str(),
        o.registro.as_str(),
        o.projetista.as_str(),
        o.visto.as_str(),
        o.desenhista.as_str(),
    ];
    entradas.push(XRecordEntry::string(1, montar_linha("S", &obra)));
    for p in &registro.pranchas {
        let formato = nome_formato(p.formato);
        let avulsas = if p.avulsas { "S" } else { "N" };
        let campos = [
            p.nome.as_str(),
            formato,
            avulsas,
            p.titulo.as_str(),
            p.desenho.as_str(),
            p.data.as_str(),
            p.observacoes.as_str(),
        ];
        entradas.push(XRecordEntry::string(1, montar_linha("P", &campos)));
        if let Some(peca) = &p.peca {
            let armacao = peca.armacao.to_string();
            let origem = peca.origem.para_texto();
            entradas.push(XRecordEntry::string(
                1,
                montar_linha(
                    "E",
                    &[
                        armacao.as_str(),
                        origem.as_str(),
                        peca.nome.as_str(),
                        peca.forma.as_str(),
                    ],
                ),
            ));
        }
        for c in &p.cortes {
            entradas.push(XRecordEntry::string(1, montar_linha("C", &[c.as_str()])));
        }
        for r in &p.revisoes {
            let campos = [
                r.numero.as_str(),
                r.data.as_str(),
                r.descricao.as_str(),
                r.autor.as_str(),
            ];
            entradas.push(XRecordEntry::string(1, montar_linha("R", &campos)));
        }
    }
    entradas
}

/// Uma linha do XRecord: o tipo e os campos separados por `|`, cada campo limpo.
fn montar_linha(tipo: &str, campos: &[&str]) -> String {
    let mut linha = String::from(tipo);
    for c in campos {
        linha.push('|');
        linha.push_str(&limpar_campo(c));
    }
    linha
}

/// Texto do formato, como vai na linha `P`.
fn nome_formato(formato: FormatoFolha) -> &'static str {
    match formato {
        FormatoFolha::A1 => "A1",
        FormatoFolha::A2 => "A2",
        FormatoFolha::A3 => "A3",
    }
}

/// Lê as entradas do XRecord de pranchas. Erro com o número da linha (a linha 1 é o esquema).
///
/// # Errors
/// Esquema diferente de 1, XRecord vazio ou sem a linha da obra logo depois do esquema, e qualquer linha
/// que não lê como `S`, `P`, `C` ou `R`.
pub(crate) fn entradas_para_registro(
    entradas: &[XRecordEntry],
) -> Result<RegistroPranchas, String> {
    let Some(primeira) = entradas.first() else {
        return Err("XRecord de pranchas vazio".to_owned());
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(VERSAO_ESQUEMA_PRANCHAS)) => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!(
                "esquema de pranchas {v} desconhecido (esperado {VERSAO_ESQUEMA_PRANCHAS})"
            ));
        }
        _ => return Err("XRecord de pranchas sem esquema (código 70)".to_owned()),
    }
    let mut registro = RegistroPranchas::default();
    let mut viu_obra = false;
    for (i, entrada) in entradas.iter().enumerate().skip(1) {
        let numero = i + 1;
        let XRecordValue::String(linha) = &entrada.value else {
            return Err(format!("linha {numero}: entrada que não é texto"));
        };
        if entrada.code != 1 {
            return Err(format!(
                "linha {numero}: código {} desconhecido (esperado 1)",
                entrada.code
            ));
        }
        let partes: Vec<&str> = linha.split('|').collect();
        let tipo = partes.first().copied().unwrap_or("");
        match tipo {
            "S" => {
                if i != 1 {
                    return Err(format!(
                        "linha {numero}: S (dados da obra) tem de vir logo depois do esquema"
                    ));
                }
                let [
                    _,
                    cliente,
                    obra,
                    projeto,
                    responsavel,
                    registro_cref,
                    projetista,
                    visto,
                    desenhista,
                ] = partes.as_slice()
                else {
                    return Err(format!(
                        "linha {numero}: S com {} campos (esperado 8)",
                        partes.len().saturating_sub(1)
                    ));
                };
                registro.obra = SeloObra {
                    cliente: (*cliente).to_owned(),
                    obra: (*obra).to_owned(),
                    projeto: (*projeto).to_owned(),
                    responsavel: (*responsavel).to_owned(),
                    registro: (*registro_cref).to_owned(),
                    projetista: (*projetista).to_owned(),
                    visto: (*visto).to_owned(),
                    desenhista: (*desenhista).to_owned(),
                };
                viu_obra = true;
            }
            "P" => {
                let [
                    _,
                    nome,
                    formato,
                    avulsas,
                    titulo,
                    desenho,
                    data,
                    observacoes,
                ] = partes.as_slice()
                else {
                    return Err(format!(
                        "linha {numero}: P com {} campos (esperado 7)",
                        partes.len().saturating_sub(1)
                    ));
                };
                let formato = match *formato {
                    "A1" => FormatoFolha::A1,
                    "A2" => FormatoFolha::A2,
                    "A3" => FormatoFolha::A3,
                    outro => {
                        return Err(format!(
                            "linha {numero}: formato «{outro}» desconhecido (A1, A2 ou A3)"
                        ));
                    }
                };
                let avulsas = match *avulsas {
                    "S" => true,
                    "N" => false,
                    outro => {
                        return Err(format!(
                            "linha {numero}: avulsas «{outro}» inválido (S ou N)"
                        ));
                    }
                };
                registro.pranchas.push(PranchaGravada {
                    nome: (*nome).to_owned(),
                    formato,
                    cortes: Vec::new(),
                    avulsas,
                    titulo: (*titulo).to_owned(),
                    desenho: (*desenho).to_owned(),
                    data: (*data).to_owned(),
                    observacoes: (*observacoes).to_owned(),
                    revisoes: Vec::new(),
                    peca: None,
                });
            }
            "E" => {
                let [_, armacao, origem, nome, forma] = partes.as_slice() else {
                    return Err(format!(
                        "linha {numero}: E com {} campos (esperado 4)",
                        partes.len().saturating_sub(1)
                    ));
                };
                let Some(prancha) = registro.pranchas.last_mut() else {
                    return Err(format!("linha {numero}: E antes do primeiro P"));
                };
                if prancha.peca.is_some() {
                    return Err(format!("linha {numero}: segunda linha E na mesma prancha"));
                }
                if !prancha.cortes.is_empty() || !prancha.revisoes.is_empty() {
                    return Err(format!(
                        "linha {numero}: E depois de um C ou R (a linha E vem logo depois do P)"
                    ));
                }
                let armacao: u32 = armacao
                    .parse()
                    .map_err(|_| format!("linha {numero}: armação «{armacao}» não é número"))?;
                let origem = ler_origem(origem).map_err(|e| format!("linha {numero}: {e}"))?;
                if !forma.is_empty() && Assinatura::de_texto(forma).is_none() {
                    return Err(format!("linha {numero}: forma da peça não se lê"));
                }
                prancha.peca = Some(PecaDaPrancha {
                    armacao,
                    origem,
                    nome: (*nome).to_owned(),
                    forma: (*forma).to_owned(),
                });
            }
            "C" => {
                let [_, corte] = partes.as_slice() else {
                    return Err(format!(
                        "linha {numero}: C com {} campos (esperado 1)",
                        partes.len().saturating_sub(1)
                    ));
                };
                let Some(prancha) = registro.pranchas.last_mut() else {
                    return Err(format!("linha {numero}: C antes do primeiro P"));
                };
                prancha.cortes.push((*corte).to_owned());
            }
            "R" => {
                let [_, num, data, descricao, autor] = partes.as_slice() else {
                    return Err(format!(
                        "linha {numero}: R com {} campos (esperado 4)",
                        partes.len().saturating_sub(1)
                    ));
                };
                let Some(prancha) = registro.pranchas.last_mut() else {
                    return Err(format!("linha {numero}: R antes do primeiro P"));
                };
                prancha.revisoes.push(Revisao {
                    numero: (*num).to_owned(),
                    data: (*data).to_owned(),
                    descricao: (*descricao).to_owned(),
                    autor: (*autor).to_owned(),
                });
            }
            outro => {
                return Err(format!("linha {numero}: tipo «{outro}» desconhecido"));
            }
        }
    }
    if !viu_obra {
        return Err("XRecord de pranchas sem a linha da obra (S)".to_owned());
    }
    Ok(registro)
}

/// Lê o registro do desenho. Sem o XRecord, é o registro vazio.
///
/// # Errors
/// O que `entradas_para_registro` recusa.
pub(crate) fn ler_registro(host: &dyn HostApi) -> Result<RegistroPranchas, String> {
    match host.read_xrecord(DICIONARIO, NOME_PRANCHAS) {
        Ok(entradas) => entradas_para_registro(&entradas),
        Err(_) => Ok(RegistroPranchas::default()),
    }
}

/// Maior número de armação citado por uma linha `E` do XRecord de pranchas (0 sem XRecord). Lê as entradas cruas,
/// linha a linha: uma linha que não se lê não conta, e um registro que não se lê inteiro não impede a conta (nunca
/// erro). Por isso o número de uma armação citada por prancha nunca volta (`armar_dwg::proximo_id_com`).
#[must_use]
pub(crate) fn maior_armacao_citada(host: &dyn HostApi) -> u32 {
    let Ok(entradas) = host.read_xrecord(DICIONARIO, NOME_PRANCHAS) else {
        return 0;
    };
    entradas
        .iter()
        .filter(|e| e.code == 1)
        .filter_map(|e| match &e.value {
            XRecordValue::String(linha) => numero_da_linha_e(linha),
            _ => None,
        })
        .max()
        .unwrap_or(0)
}

/// Número de armação de uma linha `E` que se lê (cinco campos, e o número é inteiro sem sinal).
fn numero_da_linha_e(linha: &str) -> Option<u32> {
    let partes: Vec<&str> = linha.split('|').collect();
    match partes.as_slice() {
        ["E", armacao, _, _, _] => armacao.parse().ok(),
        _ => None,
    }
}

/// Grava (cria ou substitui) o XRecord `ARMADURA_PRANCHAS` com o registro dado.
///
/// # Errors
/// Falha do host ao criar ou trocar o XRecord.
pub(crate) fn gravar_registro(
    host: &mut dyn HostApi,
    registro: &RegistroPranchas,
) -> Result<(), String> {
    let entradas = registro_para_entradas(registro);
    let gravado = if host.read_xrecord(DICIONARIO, NOME_PRANCHAS).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_PRANCHAS, entradas)
    } else {
        host.create_xrecord(DICIONARIO, NOME_PRANCHAS, entradas)
    };
    gravado
        .map(|_| ())
        .map_err(|e| format!("não gravou o XRecord de pranchas: {e}"))
}

/// Nome de prancha aceito: aparado, sem `|` nem quebra de linha, diferente de «Todas» e com slug não vazio.
///
/// # Errors
/// Mensagem para o usuário, em português.
pub(crate) fn nome_valido(nome: &str) -> Result<String, String> {
    let limpo = nome.trim();
    if limpo.is_empty() {
        return Err("informe o nome da prancha".to_owned());
    }
    if limpo.contains(['|', '\r', '\n']) {
        return Err("o nome da prancha não pode ter «|» nem quebra de linha".to_owned());
    }
    if sem_acento_minusculo(limpo) == NOME_RESERVADO_PRANCHA {
        return Err("nome reservado: «Todas» não pode ser nome de prancha".to_owned());
    }
    if slug(limpo).is_empty() {
        return Err("o nome da prancha precisa de letra ou algarismo".to_owned());
    }
    if slug(limpo).chars().count() > LIMITE_NOME_LETRAS {
        return Err(format!(
            "nome comprido demais (até {LIMITE_NOME_LETRAS} letras)"
        ));
    }
    Ok(limpo.to_owned())
}

/// Slug do nome: sem acento, em maiúsculas, só letra e algarismo ASCII, com `-` entre as partes.
#[must_use]
pub(crate) fn slug(nome: &str) -> String {
    let base = sem_acento_minusculo(nome).to_ascii_uppercase();
    let mut saida = String::new();
    let mut separador = false;
    for c in base.chars() {
        if c.is_ascii_alphanumeric() {
            if separador && !saida.is_empty() {
                saida.push('-');
            }
            separador = false;
            saida.push(c);
        } else {
            separador = true;
        }
    }
    saida
}

/// Nome da folha `indice` (a partir de 0) da prancha: `TRS-ARM-` + slug + `-` + número com 2 algarismos.
#[must_use]
pub(crate) fn nome_da_folha(prancha: &str, indice: usize) -> String {
    format!("{PREFIXO_FOLHA}{}-{:02}", slug(prancha), indice + 1)
}

/// Índice (a partir de 0) da folha `layout` da prancha, ou `None` se o nome não é de uma folha dela. Só vale o
/// nome que `nome_da_folha` gera (sem diferença de maiúscula): `TRS-ARM-P1-1` e `TRS-ARM-P1-001` não são a folha 1.
#[must_use]
pub(crate) fn indice_da_folha(prancha: &str, layout: &str) -> Option<usize> {
    let prefixo = format!("{PREFIXO_FOLHA}{}-", slug(prancha));
    let inicio = layout.get(..prefixo.len())?;
    if !inicio.eq_ignore_ascii_case(&prefixo) {
        return None;
    }
    let numero = layout.get(prefixo.len()..)?;
    if numero.is_empty() || !numero.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: usize = numero.parse().ok()?;
    let k = n.checked_sub(1)?;
    nome_da_folha(prancha, k)
        .eq_ignore_ascii_case(layout)
        .then_some(k)
}

#[cfg(test)]
mod testes;

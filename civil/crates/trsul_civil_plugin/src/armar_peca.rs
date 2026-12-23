//! Armação padrão de pilar e viga retangulares (Parte 6C1): da peça BIM ao pedido da biblioteca `aco_lista::peca`.
//! Funções puras, sem `HostApi`: a janela e o desenho ficam em `armar.rs`.
//!
//! Pilar: referencial `(A, B, L)` com `a = (cos r, sin r, 0)`, `b = (−sin r, cos r, 0)` e `L = +Z`. Viga: `L` ao longo
//! do eixo `inicio → fim`, `a = v` e `b = w` da mesma regra de `civil_bim::elementos::quadro_eixo` (reescrita aqui,
//! porque aquela é `pub(crate)` na crate de cálculo), com `w = u × v` e `b = +Z` em viga horizontal.

use std::collections::HashMap;

use aco_lista::peca::{
    ConjuntoDaPeca, ErroPeca, FileiraLongitudinal, PedidoEstribos, PedidoPele, PedidoPrisma,
    PoseDoPrisma, Prisma, ZonaDeEstribo, armar_prisma,
};
use aco_lista::{Aco, Bitola};
use civil_base::tol;
use civil_bim::ElementoBim;
use ocs_plugin_api::dialog::DialogValue;

use crate::armar_dwg::TipoArmacao;
use crate::conjunto_janela::CampoJanela;
use crate::malha_plano::{ACOS_MALHA, escolha_de, numero_de, positivo_de};

/// Prefixo das mensagens deste comando.
const COMANDO: &str = "TRS_ARMAR";
/// Espaço livre mínimo, em cm, além dos dois cobrimentos: peça mais curta é recusada antes da biblioteca.
const LIVRE_MINIMO_CM: f64 = 50.0;
/// Fator de centímetros por metro (as cotas do BIM vêm em m; a biblioteca trabalha em cm).
const CM_POR_M: f64 = 100.0;
/// Maior inteiro aceito num campo de número de barras.
const MAIOR_INTEIRO: u32 = 10_000;
/// Rótulo do número de barras por face de um pilar (inclui os cantos).
const ROTULO_LONG_N: &str = "Barras em cada face perpendicular à profundidade (inclui os cantos)";
/// Rótulo das barras intermediárias (pele) do pilar.
const ROTULO_INTER_N: &str = "Barras intermediárias em cada uma das outras duas faces";
/// Texto das pontas em U (a segunda opção do Choice «pontas»).
pub(crate) const PONTAS_TEXTO: [&str; 2] = ["Retas", "Dobradas em U (pernas para dentro)"];

/// Opções de um campo de escolha da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Opcoes {
    /// Aço: CA-50 ou CA-60.
    Aco,
    /// Bitola: a lista de `Bitola::TODAS`.
    Bitola,
    /// Pontas: reta ou em U (pernas para dentro).
    Ponta,
}

/// Controle de um campo da janela: escolha (com o índice padrão) ou texto (com o texto padrão).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Controle {
    /// Choice: as opções e o índice padrão.
    Escolha {
        /// Opções do Choice.
        opcoes: Opcoes,
        /// Índice padrão.
        padrao: usize,
    },
    /// Text: o texto padrão.
    Texto {
        /// Texto padrão.
        padrao: &'static str,
    },
}

/// Um campo da janela de armação: id, rótulo e controle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Campo {
    /// Id do campo (chave guardada no desenho).
    pub id: &'static str,
    /// Rótulo mostrado na janela.
    pub rotulo: String,
    /// Controle e padrão.
    pub controle: Controle,
}

impl Campo {
    /// Campo de escolha.
    fn escolha(id: &'static str, rotulo: &str, opcoes: Opcoes, padrao: usize) -> Self {
        Self {
            id,
            rotulo: rotulo.to_owned(),
            controle: Controle::Escolha { opcoes, padrao },
        }
    }

    /// Campo de texto.
    fn texto(id: &'static str, rotulo: &str, padrao: &'static str) -> Self {
        Self {
            id,
            rotulo: rotulo.to_owned(),
            controle: Controle::Texto { padrao },
        }
    }
}

/// Índice de uma bitola em `Bitola::TODAS` (o padrão do Choice). Bitola fora da lista é 0 (não acontece).
fn indice_bitola(bitola: Bitola) -> usize {
    Bitola::TODAS.iter().position(|b| *b == bitola).unwrap_or(0)
}

/// Rótulo da zona adensada (`comp` ou `esp`) no lado `lado` (`pé`, `topo`, `início` ou `fim`).
fn rotulo_zona(lado: &str, parte: &str) -> String {
    if parte == "comp" {
        format!("Zona adensada no {lado}: comprimento (cm; 0 = sem)")
    } else {
        format!("Zona adensada no {lado}: espaçamento (cm)")
    }
}

/// Campos dos estribos e das zonas (iguais no pilar e na viga; só mudam os nomes dos lados).
fn campos_estribos(lado_ini: &str, lado_fim: &str) -> Vec<Campo> {
    vec![
        Campo::escolha(
            "estribo_aco",
            "Aço dos estribos",
            Opcoes::Aco,
            INDICE_ACO_CA50,
        ),
        Campo::escolha(
            "estribo_bitola",
            "Estribos: bitola",
            Opcoes::Bitola,
            indice_bitola(Bitola::D6_3),
        ),
        Campo::texto("estribo_esp", "Estribos: espaçamento máximo (cm)", "15"),
        Campo::texto("zona_ini_comp", &rotulo_zona(lado_ini, "comp"), "0"),
        Campo::texto("zona_ini_esp", &rotulo_zona(lado_ini, "esp"), "10"),
        Campo::texto("zona_fim_comp", &rotulo_zona(lado_fim, "comp"), "0"),
        Campo::texto("zona_fim_esp", &rotulo_zona(lado_fim, "esp"), "10"),
    ]
}

/// Índice do CA-50 no Choice de aço (é a primeira opção).
const INDICE_ACO_CA50: usize = 0;

/// Campos da janela do pilar, na ordem da tabela da Parte 6C1. O pilar não tem barra em U.
pub(crate) fn campos_do_pilar() -> Vec<Campo> {
    let mut campos = vec![
        Campo::escolha("aco", "Aço das barras", Opcoes::Aco, INDICE_ACO_CA50),
        Campo::texto("cobrimento", "Cobrimento (cm)", "3"),
        Campo::escolha(
            "long_bitola",
            "Barras longitudinais: bitola",
            Opcoes::Bitola,
            indice_bitola(Bitola::D12_5),
        ),
        Campo::texto("long_n", ROTULO_LONG_N, "2"),
        Campo::texto("inter_n", ROTULO_INTER_N, "0"),
    ];
    campos.extend(campos_estribos("pé", "topo"));
    campos.push(Campo::texto(
        "espera",
        "Espera acima do topo (cm; 0 = sem)",
        "0",
    ));
    campos
}

/// Campos da janela da viga, na ordem da tabela da Parte 6C1.
pub(crate) fn campos_da_viga() -> Vec<Campo> {
    let mut campos = vec![
        Campo::escolha("aco", "Aço das barras", Opcoes::Aco, INDICE_ACO_CA50),
        Campo::texto("cobrimento", "Cobrimento (cm)", "3"),
        Campo::escolha(
            "inf_bitola",
            "Inferior: bitola",
            Opcoes::Bitola,
            indice_bitola(Bitola::D12_5),
        ),
        Campo::texto("inf_n", "Inferior: número de barras (0 = sem)", "3"),
        Campo::escolha("inf_ponta", "Inferior: pontas", Opcoes::Ponta, 0),
        Campo::texto("inf_perna", "Inferior: perna da dobra (cm)", "20"),
        Campo::escolha(
            "sup_bitola",
            "Superior: bitola",
            Opcoes::Bitola,
            indice_bitola(Bitola::D10),
        ),
        Campo::texto("sup_n", "Superior: número de barras (0 = sem)", "2"),
        Campo::escolha("sup_ponta", "Superior: pontas", Opcoes::Ponta, 0),
        Campo::texto("sup_perna", "Superior: perna da dobra (cm)", "20"),
        Campo::escolha(
            "pele_bitola",
            "Pele: bitola",
            Opcoes::Bitola,
            indice_bitola(Bitola::D8),
        ),
        Campo::texto("pele_n", "Pele: barras por lado (0 = sem)", "0"),
    ];
    campos.extend(campos_estribos("início", "fim"));
    campos
}

/// Campos da janela do tipo dado. Só pilar e viga têm campos nesta parte.
pub(crate) fn campos_do(tipo: TipoArmacao) -> Vec<Campo> {
    match tipo {
        TipoArmacao::Pilar => campos_do_pilar(),
        // Laje, sapata, muro e parede entram na parte 6C2; até lá o comando não os abre.
        TipoArmacao::Viga => campos_da_viga(),
        TipoArmacao::Laje | TipoArmacao::Sapata | TipoArmacao::Muro | TipoArmacao::Parede => {
            Vec::new()
        }
    }
}

/// Valores padrão da tabela, como pares (id, campo) para a janela.
pub(crate) fn padroes_da_tabela(campos: &[Campo]) -> Vec<(String, CampoJanela)> {
    campos
        .iter()
        .map(|campo| {
            let valor = match campo.controle {
                Controle::Escolha { padrao, .. } => CampoJanela::Indice(padrao),
                Controle::Texto { padrao } => CampoJanela::Texto(padrao.to_owned()),
            };
            (campo.id.to_owned(), valor)
        })
        .collect()
}

/// O mapa da janela a partir dos campos guardados (o mesmo formato que a resposta da janela traz).
pub(crate) fn mapa_de_campos(campos: &[(String, CampoJanela)]) -> HashMap<String, DialogValue> {
    campos
        .iter()
        .map(|(chave, campo)| {
            let valor = match campo {
                CampoJanela::Indice(index) => DialogValue::Choice {
                    index: *index,
                    text: String::new(),
                },
                CampoJanela::Texto(texto) => DialogValue::Text(texto.clone()),
            };
            (chave.clone(), valor)
        })
        .collect()
}

/// Tipo da peça BIM para a armação. Pilar e viga retangulares são armados; os outros tipos dão erro, com o rótulo do
/// tipo. Laje, sapata e muro ficam recusados até a parte 6C2 (o `match` já está pronto para ligá-los).
pub(crate) fn tipo_da_peca(elemento: &ElementoBim) -> Result<TipoArmacao, String> {
    match elemento {
        ElementoBim::PilarRetangular { .. } => Ok(TipoArmacao::Pilar),
        ElementoBim::VigaRetangular { .. } => Ok(TipoArmacao::Viga),
        ElementoBim::PilarCircular { .. }
        | ElementoBim::VigaT { .. }
        | ElementoBim::LajeMacica { .. }
        | ElementoBim::SapataIsolada { .. }
        | ElementoBim::MuroArrimo { .. }
        | ElementoBim::BueiroCelular { .. } => Err(format!(
            "{COMANDO}: {} ainda não tem armação padrão",
            elemento.tipo().rotulo()
        )),
    }
}

/// Dimensões e pose de um pilar retangular: `a` (largura) e `b` (profundidade), `L = +Z`. `None` para outro tipo.
pub(crate) fn prisma_do_pilar(elemento: &ElementoBim) -> Option<(Prisma, PoseDoPrisma)> {
    let ElementoBim::PilarRetangular {
        base,
        largura,
        profundidade,
        altura,
        rotacao_rad,
        ..
    } = elemento
    else {
        return None;
    };
    let (sin_r, cos_r) = rotacao_rad.sin_cos();
    let prisma = Prisma {
        largura_cm: largura * CM_POR_M,
        altura_cm: profundidade * CM_POR_M,
        comprimento_cm: altura * CM_POR_M,
    };
    let pose = PoseDoPrisma {
        origem_m: *base,
        a: [cos_r, sin_r, 0.0],
        b: [-sin_r, cos_r, 0.0],
    };
    Some((prisma, pose))
}

/// Produto vetorial `x × y`.
fn cruz(x: [f64; 3], y: [f64; 3]) -> [f64; 3] {
    [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ]
}

/// Dimensões e pose de uma viga retangular ao longo de `inicio → fim`. `None` para outro tipo. Eixo de comprimento
/// nulo é erro (a mensagem sem o prefixo do comando).
pub(crate) fn prisma_da_viga(
    elemento: &ElementoBim,
) -> Option<Result<(Prisma, PoseDoPrisma), String>> {
    let ElementoBim::VigaRetangular {
        inicio,
        fim,
        largura,
        altura,
        ..
    } = elemento
    else {
        return None;
    };
    let d = [fim[0] - inicio[0], fim[1] - inicio[1], fim[2] - inicio[2]];
    let comprimento_m = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if tol::nulo_comprimento(comprimento_m) {
        return Some(Err("eixo da viga com comprimento nulo".to_owned()));
    }
    let u = [
        d[0] / comprimento_m,
        d[1] / comprimento_m,
        d[2] / comprimento_m,
    ];
    let horizontal = u[0].hypot(u[1]);
    let v = if tol::nulo_comprimento(horizontal) {
        [1.0, 0.0, 0.0]
    } else {
        [-u[1] / horizontal, u[0] / horizontal, 0.0]
    };
    let w = cruz(u, v);
    let prisma = Prisma {
        largura_cm: largura * CM_POR_M,
        altura_cm: altura * CM_POR_M,
        comprimento_cm: comprimento_m * CM_POR_M,
    };
    let pose = PoseDoPrisma {
        origem_m: *inicio,
        a: v,
        b: w,
    };
    Some(Ok((prisma, pose)))
}

/// Inteiro digitado num campo `Text`: só dígitos (sem sinal, sem parte decimal), entre `minimo` e [`MAIOR_INTEIRO`].
fn inteiro_de(
    mapa: &HashMap<String, DialogValue>,
    id: &str,
    rotulo: &str,
    minimo: u32,
) -> Result<u32, String> {
    let texto = match mapa.get(id) {
        Some(DialogValue::Text(t)) => t.trim().to_owned(),
        _ => String::new(),
    };
    let valor = if !texto.is_empty() && texto.chars().all(|c| c.is_ascii_digit()) {
        texto.parse::<u32>().ok()
    } else {
        None
    };
    match valor {
        Some(v) if (minimo..=MAIOR_INTEIRO).contains(&v) => Ok(v),
        _ => Err(format!(
            "{COMANDO}: {rotulo}: use um número inteiro de {minimo} a {MAIOR_INTEIRO}"
        )),
    }
}

/// Número sem sinal negativo (zero vale). Vazio ou não numérico é erro com o rótulo.
fn nao_negativo_de(
    mapa: &HashMap<String, DialogValue>,
    id: &str,
    rotulo: &str,
) -> Result<f64, String> {
    let valor = numero_de(mapa, id, rotulo, COMANDO)?
        .ok_or_else(|| format!("{COMANDO}: {rotulo}: número inválido"))?;
    if valor >= 0.0 {
        Ok(valor)
    } else {
        Err(format!(
            "{COMANDO}: {rotulo}: o valor não pode ser negativo"
        ))
    }
}

/// Aço do Choice (CA-50 ou CA-60), pelo índice; fora da lista, CA-50.
fn aco_de(mapa: &HashMap<String, DialogValue>, id: &str) -> Aco {
    escolha_de(mapa, id, &ACOS_MALHA, Aco::CA50)
}

/// Bitola do Choice, pelo índice; fora da lista, `padrao`.
fn bitola_de(mapa: &HashMap<String, DialogValue>, id: &str, padrao: Bitola) -> Bitola {
    escolha_de(mapa, id, &Bitola::TODAS, padrao)
}

/// Pontas da fileira: `true` se for em U (a segunda opção).
fn em_u_de(mapa: &HashMap<String, DialogValue>, id: &str) -> bool {
    escolha_de(mapa, id, &[false, true], false)
}

/// Zona adensada: `comp` 0 é sem zona (e o espaçamento dela nem é lido). Lado: o rótulo de `rotulo_zona`.
fn zona_de(
    mapa: &HashMap<String, DialogValue>,
    prefixo: &str,
    lado: &str,
) -> Result<Option<ZonaDeEstribo>, String> {
    let comp = nao_negativo_de(mapa, &format!("{prefixo}_comp"), &rotulo_zona(lado, "comp"))?;
    if comp <= 0.0 {
        return Ok(None);
    }
    let espacamento = positivo_de(
        mapa,
        &format!("{prefixo}_esp"),
        &rotulo_zona(lado, "esp"),
        COMANDO,
    )?;
    Ok(Some(ZonaDeEstribo {
        comprimento_cm: comp,
        espacamento_cm: espacamento,
    }))
}

/// Estribos e zonas (campos iguais no pilar e na viga).
fn estribos_de(
    mapa: &HashMap<String, DialogValue>,
    lados: (&str, &str),
) -> Result<PedidoEstribos, String> {
    let aco = aco_de(mapa, "estribo_aco");
    let bitola = bitola_de(mapa, "estribo_bitola", Bitola::D6_3);
    let espacamento_cm = positivo_de(
        mapa,
        "estribo_esp",
        "Estribos: espaçamento máximo (cm)",
        COMANDO,
    )?;
    let zona_inicio = zona_de(mapa, "zona_ini", lados.0)?;
    let zona_fim = zona_de(mapa, "zona_fim", lados.1)?;
    Ok(PedidoEstribos {
        aco,
        bitola,
        espacamento_cm,
        zona_inicio,
        zona_fim,
    })
}

/// Pedido do pilar a partir do mapa da janela. Erro de campo sai com o rótulo, antes de qualquer gravação.
pub(crate) fn pedido_pilar(mapa: &HashMap<String, DialogValue>) -> Result<PedidoPrisma, String> {
    let aco = aco_de(mapa, "aco");
    let cobrimento_cm = positivo_de(mapa, "cobrimento", "Cobrimento (cm)", COMANDO)?;
    let bitola = bitola_de(mapa, "long_bitola", Bitola::D12_5);
    let n = inteiro_de(mapa, "long_n", ROTULO_LONG_N, 2)?;
    let inter = inteiro_de(mapa, "inter_n", ROTULO_INTER_N, 0)?;
    let estribos = estribos_de(mapa, ("pé", "topo"))?;
    let espera_cm = nao_negativo_de(mapa, "espera", "Espera acima do topo (cm; 0 = sem)")?;
    // Mesma barra nas duas faces B− e B+; o pilar não tem barra em U.
    let fileira = FileiraLongitudinal {
        bitola,
        n,
        perna_cm: None,
    };
    let pele = (inter > 0).then_some(PedidoPele {
        bitola,
        n_por_lado: inter,
    });
    Ok(PedidoPrisma {
        aco,
        cobrimento_cm,
        estribos,
        inferior: Some(fileira),
        superior: Some(fileira),
        pele,
        // O campo diz a espera acima do TOPO. A biblioteca conta a espera a partir de `comprimento − c`, então soma-se o
        // cobrimento para sair o que foi digitado; sem espera, zero.
        espera_cm: if espera_cm > 0.0 {
            espera_cm + cobrimento_cm
        } else {
            0.0
        },
    })
}

/// Fileira de uma face da viga (`prefixo` = `inf` ou `sup`). `n` 0 é sem fileira. A perna só é lida em U.
fn fileira_de(
    mapa: &HashMap<String, DialogValue>,
    prefixo: &str,
    lado: &str,
    padrao_bitola: Bitola,
) -> Result<Option<FileiraLongitudinal>, String> {
    let bitola = bitola_de(mapa, &format!("{prefixo}_bitola"), padrao_bitola);
    let n = inteiro_de(
        mapa,
        &format!("{prefixo}_n"),
        &format!("{lado}: número de barras (0 = sem)"),
        0,
    )?;
    let perna_cm = if em_u_de(mapa, &format!("{prefixo}_ponta")) {
        Some(positivo_de(
            mapa,
            &format!("{prefixo}_perna"),
            &format!("{lado}: perna da dobra (cm)"),
            COMANDO,
        )?)
    } else {
        None
    };
    if n == 0 {
        return Ok(None);
    }
    Ok(Some(FileiraLongitudinal {
        bitola,
        n,
        perna_cm,
    }))
}

/// Pedido da viga a partir do mapa da janela. A pele exige as duas fileiras (erro do plugin, antes da biblioteca).
pub(crate) fn pedido_viga(mapa: &HashMap<String, DialogValue>) -> Result<PedidoPrisma, String> {
    let aco = aco_de(mapa, "aco");
    let cobrimento_cm = positivo_de(mapa, "cobrimento", "Cobrimento (cm)", COMANDO)?;
    let inferior = fileira_de(mapa, "inf", "Inferior", Bitola::D12_5)?;
    let superior = fileira_de(mapa, "sup", "Superior", Bitola::D10)?;
    let pele_bitola = bitola_de(mapa, "pele_bitola", Bitola::D8);
    let pele_n = inteiro_de(mapa, "pele_n", "Pele: barras por lado (0 = sem)", 0)?;
    let pele = if pele_n > 0 {
        if inferior.is_none() || superior.is_none() {
            return Err(format!(
                "{COMANDO}: a pele pede as fileiras inferior e superior"
            ));
        }
        Some(PedidoPele {
            bitola: pele_bitola,
            n_por_lado: pele_n,
        })
    } else {
        None
    };
    let estribos = estribos_de(mapa, ("início", "fim"))?;
    Ok(PedidoPrisma {
        aco,
        cobrimento_cm,
        estribos,
        inferior,
        superior,
        pele,
        espera_cm: 0.0,
    })
}

/// Erro da biblioteca, em português, com a dica do que mudar (sempre com o prefixo do comando).
fn traduz(erro: ErroPeca) -> String {
    let texto = match erro {
        ErroPeca::ValorInvalido => "valor inválido na janela ou na peça".to_owned(),
        ErroPeca::NaoCabe => "as barras não cabem na peça: confira o cobrimento, o número de barras, as bitolas, as pernas e as zonas de estribo".to_owned(),
        ErroPeca::ZonasMaioresQueAPeca => "as zonas adensadas somam mais que o comprimento da peça".to_owned(),
        ErroPeca::EstriboPequeno => "a seção é pequena demais para o estribo com esse cobrimento e essa bitola".to_owned(),
        ErroPeca::PernaMaiorQueASecao => "a perna da dobra não cabe na altura da seção".to_owned(),
        ErroPeca::MuitasBarras => "barras demais num conjunto (mais de 10 000)".to_owned(),
        ErroPeca::Formato(erro) => {
            format!("dobra impossível com essas medidas (perna, bitola ou seção): {erro}")
        }
    };
    format!("{COMANDO}: {texto}")
}

/// Conta da armação de uma peça: o pedido da janela (campos guardados) na peça (elemento BIM), pela biblioteca.
/// Todo erro sai com o prefixo do comando, e nada é gravado aqui.
pub(crate) fn conta(
    elemento: &ElementoBim,
    tipo: TipoArmacao,
    campos: &[(String, CampoJanela)],
) -> Result<Vec<ConjuntoDaPeca>, String> {
    let mapa = mapa_de_campos(campos);
    let (prisma, pose, pedido) = match tipo {
        TipoArmacao::Pilar => {
            let (prisma, pose) = prisma_do_pilar(elemento).ok_or_else(|| {
                format!(
                    "{COMANDO}: {} ainda não tem armação padrão",
                    elemento.tipo().rotulo()
                )
            })?;
            (prisma, pose, pedido_pilar(&mapa)?)
        }
        TipoArmacao::Viga => {
            let (prisma, pose) = prisma_da_viga(elemento)
                .ok_or_else(|| {
                    format!(
                        "{COMANDO}: {} ainda não tem armação padrão",
                        elemento.tipo().rotulo()
                    )
                })?
                .map_err(|motivo| format!("{COMANDO}: {motivo}"))?;
            (prisma, pose, pedido_viga(&mapa)?)
        }
        TipoArmacao::Laje | TipoArmacao::Sapata | TipoArmacao::Muro | TipoArmacao::Parede => {
            return Err(format!(
                "{COMANDO}: {} ainda não tem armação padrão",
                elemento.tipo().rotulo()
            ));
        }
    };
    // A folga de arredondamento evita recusar a peça que tem exatos 50 cm livres (57 cm × 0,01 vira 56,999…).
    if prisma.comprimento_cm
        < 2.0 * pedido.cobrimento_cm + LIVRE_MINIMO_CM - tol::FOLGA_ARREDONDAMENTO_CORTE
    {
        return Err(format!(
            "{COMANDO}: peça curta demais para a armação padrão (menos de {} cm livres); lance as barras com TRS_BARRA",
            LIVRE_MINIMO_CM
        ));
    }
    armar_prisma(&prisma, &pedido, &pose).map_err(traduz)
}

#[cfg(test)]
mod testes {
    use super::*;
    use aco_lista::peca::PapelNaPeca;
    use civil_bim::MaterialConcreto;

    /// Vetores de 3 cotas iguais até 1e-9 (a pose sai de cos/sen, então não é comparação exata).
    fn vetor_perto(medido: [f64; 3], esperado: [f64; 3]) -> bool {
        medido
            .iter()
            .zip(esperado.iter())
            .all(|(m, e)| (m - e).abs() < 1e-9)
    }

    fn pilar(altura: f64, rotacao_rad: f64) -> ElementoBim {
        ElementoBim::PilarRetangular {
            id: "P1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [10.0, 20.0, 100.0],
            largura: 0.30,
            profundidade: 0.40,
            altura,
            rotacao_rad,
            material: MaterialConcreto::padrao(),
        }
    }

    fn viga(inicio: [f64; 3], fim: [f64; 3]) -> ElementoBim {
        ElementoBim::VigaRetangular {
            id: "V1".to_owned(),
            pavimento: "Térreo".to_owned(),
            inicio,
            fim,
            largura: 0.20,
            altura: 0.50,
            material: MaterialConcreto::padrao(),
        }
    }

    fn padrao(campos: &[Campo]) -> Vec<(String, CampoJanela)> {
        padroes_da_tabela(campos)
    }

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn pilar_pose_em_m_e_eixos_em_cm() {
        let (p, pose) = prisma_do_pilar(&pilar(3.0, 0.0)).expect("pilar");
        assert!(
            perto(p.largura_cm, 30.0) && perto(p.altura_cm, 40.0) && perto(p.comprimento_cm, 300.0)
        );
        assert!(
            vetor_perto(pose.origem_m, [10.0, 20.0, 100.0]),
            "{:?}",
            pose.origem_m
        );
        assert!(vetor_perto(pose.a, [1.0, 0.0, 0.0]), "{:?}", pose.a);
        assert!(vetor_perto(pose.b, [0.0, 1.0, 0.0]), "{:?}", pose.b);
        let (_, girado) = prisma_do_pilar(&pilar(3.0, std::f64::consts::FRAC_PI_2)).expect("pilar");
        assert!(
            perto(girado.a[0], 0.0) && perto(girado.a[1], 1.0),
            "{:?}",
            girado.a
        );
        assert!(
            perto(girado.b[0], -1.0) && perto(girado.b[1], 0.0),
            "{:?}",
            girado.b
        );
        assert!(prisma_do_pilar(&viga([0.0; 3], [1.0, 0.0, 0.0])).is_none());
    }

    #[test]
    fn viga_horizontal_tem_b_para_cima_e_eixo_o_inicio_fim() {
        let (p, pose) = prisma_da_viga(&viga([0.0, 0.0, 3.0], [5.0, 0.0, 3.0]))
            .expect("viga")
            .expect("eixo");
        assert!(
            perto(p.comprimento_cm, 500.0) && perto(p.largura_cm, 20.0) && perto(p.altura_cm, 50.0)
        );
        assert!(
            vetor_perto(pose.origem_m, [0.0, 0.0, 3.0]),
            "{:?}",
            pose.origem_m
        );
        assert!(vetor_perto(pose.a, [0.0, 1.0, 0.0]), "{:?}", pose.a);
        assert!(vetor_perto(pose.b, [0.0, 0.0, 1.0]), "{:?}", pose.b);
        for fim in [[-5.0, 0.0, 3.0], [0.0, 5.0, 3.0]] {
            let (_, pose) = prisma_da_viga(&viga([0.0, 0.0, 3.0], fim))
                .expect("viga")
                .expect("eixo");
            assert!(perto(pose.b[2], 1.0), "b = +Z: {:?}", pose.b);
        }
    }

    #[test]
    fn viga_vertical_e_eixo_nulo() {
        let (_, pose) = prisma_da_viga(&viga([1.0, 1.0, 0.0], [1.0, 1.0, 4.0]))
            .expect("viga")
            .expect("eixo");
        assert!(vetor_perto(pose.a, [1.0, 0.0, 0.0]), "{:?}", pose.a);
        assert!(perto(pose.b[1], 1.0), "{:?}", pose.b);
        let nula = viga([1.0, 1.0, 1.0], [1.0, 1.0, 1.0]);
        assert_eq!(
            prisma_da_viga(&nula).expect("viga"),
            Err("eixo da viga com comprimento nulo".to_owned())
        );
    }

    #[test]
    fn tipo_da_peca_recusa_o_que_nao_tem_armacao_nesta_parte() {
        assert_eq!(tipo_da_peca(&pilar(3.0, 0.0)), Ok(TipoArmacao::Pilar));
        assert_eq!(
            tipo_da_peca(&viga([0.0; 3], [1.0, 0.0, 0.0])),
            Ok(TipoArmacao::Viga)
        );
        let circular = ElementoBim::PilarCircular {
            id: "C1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [0.0; 3],
            diametro: 0.4,
            altura: 3.0,
            material: MaterialConcreto::padrao(),
        };
        assert_eq!(
            tipo_da_peca(&circular),
            Err("TRS_ARMAR: Pilar Circular ainda não tem armação padrão".to_owned())
        );
        let laje = ElementoBim::LajeMacica {
            id: "L1".to_owned(),
            pavimento: "Térreo".to_owned(),
            contorno_xy: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
            cota_topo: 0.2,
            espessura: 0.1,
            material: MaterialConcreto::padrao(),
        };
        assert_eq!(
            tipo_da_peca(&laje),
            Err("TRS_ARMAR: Laje Maciça ainda não tem armação padrão".to_owned())
        );
    }

    #[test]
    fn tabela_do_pilar_e_da_viga_tem_os_ids_e_padroes_certos() {
        let pilar_campos = campos_do_pilar();
        let ids: Vec<&str> = pilar_campos.iter().map(|c| c.id).collect();
        assert_eq!(
            ids,
            vec![
                "aco",
                "cobrimento",
                "long_bitola",
                "long_n",
                "inter_n",
                "estribo_aco",
                "estribo_bitola",
                "estribo_esp",
                "zona_ini_comp",
                "zona_ini_esp",
                "zona_fim_comp",
                "zona_fim_esp",
                "espera",
            ]
        );
        let mapa_padrao = mapa_de_campos(&padrao(&pilar_campos));
        let bitola_longitudinal = bitola_de(&mapa_padrao, "long_bitola", Bitola::D8);
        assert_eq!(bitola_longitudinal, Bitola::D12_5);
        assert_eq!(
            bitola_de(&mapa_padrao, "estribo_bitola", Bitola::D8),
            Bitola::D6_3
        );
        assert_eq!(
            pilar_campos
                .iter()
                .find(|c| c.id == "long_n")
                .map(|c| c.rotulo.as_str()),
            Some(ROTULO_LONG_N)
        );
        let viga_campos = campos_da_viga();
        let ids: Vec<&str> = viga_campos.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 19, "{ids:?}");
        let mapa_viga = mapa_de_campos(&padrao(&viga_campos));
        assert_eq!(
            bitola_de(&mapa_viga, "inf_bitola", Bitola::D8),
            Bitola::D12_5
        );
        assert_eq!(bitola_de(&mapa_viga, "sup_bitola", Bitola::D8), Bitola::D10);
        assert_eq!(
            bitola_de(&mapa_viga, "pele_bitola", Bitola::D16),
            Bitola::D8
        );
    }

    #[test]
    fn pedido_do_pilar_com_padroes_faz_duas_fileiras_retas_e_sem_pele() {
        let mapa = mapa_de_campos(&padrao(&campos_do_pilar()));
        let pedido = pedido_pilar(&mapa).expect("padrões");
        assert_eq!(pedido.aco, Aco::CA50);
        assert!(perto(pedido.cobrimento_cm, 3.0));
        assert!(pedido.pele.is_none());
        assert_eq!(pedido.inferior, pedido.superior);
        assert_eq!(pedido.inferior.map(|f| f.n), Some(2));
        assert!(pedido.inferior.is_some_and(|f| f.perna_cm.is_none()));
        assert!(pedido.estribos.zona_inicio.is_none() && pedido.estribos.zona_fim.is_none());
    }

    #[test]
    fn pedido_da_viga_zera_fileira_com_zero_barras_e_le_perna_so_em_u() {
        let mut campos = padrao(&campos_da_viga());
        set_texto(&mut campos, "sup_n", "0");
        set_texto(&mut campos, "inf_perna", "abc");
        set_indice(&mut campos, "inf_ponta", 1);
        assert!(
            pedido_viga(&mapa_de_campos(&campos)).is_err(),
            "em U, a perna é lida"
        );
        set_indice(&mut campos, "inf_ponta", 0);
        let pedido = pedido_viga(&mapa_de_campos(&campos)).expect("reta: a perna não é lida");
        assert!(pedido.superior.is_none());
        assert!(pedido.inferior.is_some_and(|f| f.perna_cm.is_none()));
    }

    #[test]
    fn campos_de_numero_recusam_decimal_negativo_e_acima_do_limite() {
        let mut campos = padrao(&campos_do_pilar());
        set_texto(&mut campos, "long_n", "2,5");
        let erro = pedido_pilar(&mapa_de_campos(&campos)).expect_err("decimal");
        assert_eq!(
            erro,
            "TRS_ARMAR: Barras em cada face perpendicular à profundidade (inclui os cantos): use um número inteiro de 2 a 10000"
        );
        set_texto(&mut campos, "long_n", "-3");
        assert!(pedido_pilar(&mapa_de_campos(&campos)).is_err());
        set_texto(&mut campos, "long_n", "10001");
        assert!(pedido_pilar(&mapa_de_campos(&campos)).is_err());
        set_texto(&mut campos, "long_n", "10000");
        assert!(pedido_pilar(&mapa_de_campos(&campos)).is_ok());
        set_texto(&mut campos, "cobrimento", "abc");
        assert_eq!(
            pedido_pilar(&mapa_de_campos(&campos)).expect_err("abc"),
            "TRS_ARMAR: Cobrimento (cm): número inválido"
        );
        set_texto(&mut campos, "cobrimento", "3");
        set_texto(&mut campos, "estribo_esp", "0");
        assert_eq!(
            pedido_pilar(&mapa_de_campos(&campos)).expect_err("zero"),
            "TRS_ARMAR: Estribos: espaçamento máximo (cm): o valor tem de ser maior que zero"
        );
    }

    #[test]
    fn zona_so_le_espacamento_quando_o_comprimento_e_positivo() {
        let mut campos = padrao(&campos_do_pilar());
        set_texto(&mut campos, "zona_ini_esp", "abc");
        let pedido = pedido_pilar(&mapa_de_campos(&campos)).expect("zona sem comprimento");
        assert!(pedido.estribos.zona_inicio.is_none());
        set_texto(&mut campos, "zona_ini_comp", "50");
        assert!(pedido_pilar(&mapa_de_campos(&campos)).is_err());
        set_texto(&mut campos, "zona_ini_esp", "7");
        let pedido = pedido_pilar(&mapa_de_campos(&campos)).expect("zona");
        assert_eq!(
            pedido.estribos.zona_inicio,
            Some(ZonaDeEstribo {
                comprimento_cm: 50.0,
                espacamento_cm: 7.0
            })
        );
    }

    #[test]
    fn pele_da_viga_sem_as_duas_fileiras_e_erro_do_plugin() {
        let mut campos = padrao(&campos_da_viga());
        set_texto(&mut campos, "inf_n", "0");
        set_texto(&mut campos, "pele_n", "2");
        assert_eq!(
            pedido_viga(&mapa_de_campos(&campos)).expect_err("pele"),
            "TRS_ARMAR: a pele pede as fileiras inferior e superior"
        );
    }

    #[test]
    fn traducao_dos_erros_da_biblioteca_tem_o_prefixo() {
        assert_eq!(
            traduz(ErroPeca::NaoCabe),
            "TRS_ARMAR: as barras não cabem na peça: confira o cobrimento, o número de barras, as bitolas, as pernas e as zonas de estribo"
        );
        let formato = traduz(ErroPeca::Formato(
            aco_lista::formato::ErroFormato::TrechoCurto { indice: 1 },
        ));
        assert!(
            formato.starts_with(
                "TRS_ARMAR: dobra impossível com essas medidas (perna, bitola ou seção): "
            ),
            "{formato}"
        );
    }

    #[test]
    fn peca_curta_e_recusada_antes_da_biblioteca() {
        let campos = padrao(&campos_do_pilar());
        let curto = pilar(0.40, 0.0);
        assert_eq!(
            conta(&curto, TipoArmacao::Pilar, &campos).expect_err("curta"),
            "TRS_ARMAR: peça curta demais para a armação padrão (menos de 50 cm livres); lance as barras com TRS_BARRA"
        );
        let limite = pilar(0.56, 0.0);
        assert!(
            conta(&limite, TipoArmacao::Pilar, &campos).is_ok(),
            "56 cm exatos passam"
        );
    }

    #[test]
    fn conta_do_pilar_tem_tres_papeis_quando_nao_ha_pele_nem_zona() {
        let campos = padrao(&campos_do_pilar());
        let conjuntos = conta(&pilar(3.0, 0.0), TipoArmacao::Pilar, &campos).expect("conta");
        let papeis: Vec<PapelNaPeca> = conjuntos.iter().map(|c| c.papel).collect();
        assert_eq!(
            papeis,
            vec![
                PapelNaPeca::EstriboMeio,
                PapelNaPeca::Inferior,
                PapelNaPeca::Superior
            ]
        );
    }

    /// Troca o texto de um campo (teste).
    fn set_texto(campos: &mut [(String, CampoJanela)], id: &str, valor: &str) {
        for (chave, campo) in campos.iter_mut() {
            if chave == id {
                *campo = CampoJanela::Texto(valor.to_owned());
            }
        }
    }

    /// Troca o índice de um campo de escolha (teste).
    fn set_indice(campos: &mut [(String, CampoJanela)], id: &str, indice: usize) {
        for (chave, campo) in campos.iter_mut() {
            if chave == id {
                *campo = CampoJanela::Indice(indice);
            }
        }
    }
}

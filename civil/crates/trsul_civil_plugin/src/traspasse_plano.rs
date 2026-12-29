//! Traspasse calculado das emendas (normas, Parte 2B): o único lugar do plugin que decide o traspasse, para laje, placa,
//! parede, muro e `TRS_MALHA`. Funções puras, sem `HostApi`: a janela, o desenho e as mensagens ficam nos chamadores.
//!
//! Três estados por direção: calcular (vazio no campo), não emendar (0) e o digitado. O valor de cada direção e face sai
//! de [`resolver`]: uma passada, ou duas se as emendas são alternadas e uma direção calculada ficou com mais da metade das
//! barras emendadas na mesma seção; e a recusa de um calculado que não cabe em barra de 12 m. A conta e a aderência são da biblioteca (`aco_lista::traspasse`).

use std::collections::HashMap;

use aco_lista::avisos::{Aviso, DadosDoTraspasse, avisos_do_traspasse};
use aco_lista::malha::{self, ErroMalha, PlanoMalha, ResumoDirecao};
use aco_lista::peca_malha::{
    ErroPecaMalha, MalhaDeFace, PapelArmado, PecaArmada, PedidoLaje, PedidoMuro, PedidoParede,
};
use aco_lista::traspasse::{
    Aderencia, FCK_MAX_MPA, FCK_MIN_MPA, Proporcao, Traspasse, aderencia, cm_inteiro,
    emenda_por_traspasse, traspasse_exato_cm,
};
use aco_lista::{Aco, Bitola};
use civil_base::{Ponto2, Vetor2};
use ocs_plugin_api::dialog::DialogValue;

use crate::barra::cota_texto;
use crate::conjunto_janela::CampoJanela;
use crate::malha_plano::numero_de;

/// Id do campo do fck da janela.
pub(crate) const ID_FCK: &str = "fck";
/// Rótulo do campo do fck (também a mensagem de número inválido).
pub(crate) const ROTULO_FCK: &str = "fck do concreto (MPa)";
/// fck padrão, em MPa: o da janela sem a chave (desenho antigo) e o da malha sem o campo.
pub(crate) const FCK_PADRAO_MPA: f64 = 25.0;
/// O mesmo fck padrão, como texto do campo.
pub(crate) const TEXTO_FCK_PADRAO: &str = "25";
/// Id do campo do traspasse (laje, placa, parede, muro).
pub(crate) const ID_TRASPASSE: &str = "traspasse";

/// Número digitado num campo de texto (vírgula ou ponto); `None` se não é um número finito.
fn numero_texto(texto: &str) -> Option<f64> {
    texto
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

/// fck da janela, em MPa. Sem a chave no mapa (desenho antigo), 25. Vazio ou texto que não é número: erro; fora de
/// 15 a 90: erro com os limites (os da biblioteca).
///
/// # Errors
/// Mensagem com o prefixo `comando` para número inválido ou fora da faixa.
pub(crate) fn fck_de(mapa: &HashMap<String, DialogValue>, comando: &str) -> Result<f64, String> {
    let valor = match mapa.get(ID_FCK) {
        None => return Ok(FCK_PADRAO_MPA),
        Some(DialogValue::Text(texto)) => numero_texto(texto),
        Some(_) => None,
    };
    let fck = valor.ok_or_else(|| format!("{comando}: {ROTULO_FCK}: número inválido"))?;
    if (FCK_MIN_MPA..=FCK_MAX_MPA).contains(&fck) {
        Ok(fck)
    } else {
        Err(format!(
            "{comando}: {ROTULO_FCK}: o valor tem de estar entre {} e {}",
            cota_texto(FCK_MIN_MPA),
            cota_texto(FCK_MAX_MPA)
        ))
    }
}

/// Traspasse de um campo: vazio ou sem a chave = calcular; 0 = não emendar; positivo = digitado.
///
/// # Errors
/// Negativo, ou texto que não é número (a mensagem de `numero_de`).
pub(crate) fn traspasse_de(
    mapa: &HashMap<String, DialogValue>,
    id: &str,
    rotulo: &str,
    comando: &str,
) -> Result<Traspasse, String> {
    match numero_de(mapa, id, rotulo, comando)? {
        None => Ok(Traspasse::Calcular),
        Some(v) if v < 0.0 => Err(format!(
            "{comando}: {rotulo}: o valor não pode ser negativo"
        )),
        Some(v) if v > 0.0 => Ok(Traspasse::Digitado(v)),
        Some(_) => Ok(Traspasse::NaoEmendar),
    }
}

/// O valor digitado do pedido: só `Digitado(v)` dá `Some(v)`.
pub(crate) const fn digitado(pedido: Traspasse) -> Option<f64> {
    match pedido {
        Traspasse::Digitado(v) => Some(v),
        Traspasse::Calcular | Traspasse::NaoEmendar => None,
    }
}

/// O fck da peça na janela: o valor limitado a 15 a 90 MPa, como texto.
pub(crate) fn fck_na_janela(fck_mpa: f64) -> CampoJanela {
    CampoJanela::Texto(cota_texto(fck_mpa.clamp(FCK_MIN_MPA, FCK_MAX_MPA)))
}

/// Janela de outra peça: o campo `traspasse` só fica se é número menor ou igual a zero; senão vira texto vazio.
pub(crate) fn para_outra_peca(campos: &mut [(String, CampoJanela)]) {
    for (chave, campo) in campos.iter_mut() {
        if chave.as_str() != ID_TRASPASSE {
            continue;
        }
        let fica = matches!(campo, CampoJanela::Texto(texto) if numero_texto(texto).is_some_and(|v| v <= 0.0));
        if !fica {
            *campo = CampoJanela::Texto(String::new());
        }
    }
}

/// `true` se o fck digitado passa do da peça, e os dois textos (com 2 casas) são diferentes.
pub(crate) fn fck_maior(digitado_mpa: f64, da_peca_mpa: f64) -> bool {
    digitado_mpa > da_peca_mpa && cota_texto(digitado_mpa) != cota_texto(da_peca_mpa)
}

/// Aviso do fck digitado maior que o da peça: «TRS_ARMAR: aviso: o fck digitado (30 MPa) é maior que o {de_quem}; confira».
pub(crate) fn aviso_do_fck(digitado_mpa: f64, de_quem: &str) -> String {
    format!(
        "TRS_ARMAR: aviso: o fck digitado ({} MPa) é maior que o {de_quem}; confira",
        cota_texto(digitado_mpa)
    )
}

/// Aderência das barras horizontais mais altas da peça: `h` = altura concretada, `c` = cobrimento, em cm. Vale para a face
/// de cima da laje e da sapata do muro e para as horizontais de parede (9.3.1, com seno zero).
pub(crate) fn horizontais(h: f64, c: f64) -> Aderencia {
    aderencia(0.0, h, h - c)
}

/// Laje deitada: (face de baixo, face de cima) = (boa, a de cima pela altura da peça).
pub(crate) fn deitada(h: f64, c: f64) -> (Aderencia, Aderencia) {
    (Aderencia::Boa, horizontais(h, c))
}

/// Placa em pé: aderência das direções 1 e 2 pelo seno de cada uma e pela altura do contorno em Z. `contorno` e a
/// espessura do plano em cm; `angulo_rad` é o da direção 1 no plano (já corrigido); `None` = lado mais comprido.
/// Se a direção não sai do contorno, o seno é zero (a conta recusa o contorno depois).
pub(crate) fn em_pe(
    contorno: &[Ponto2],
    angulo_rad: Option<f64>,
    plano: &PlanoMalha,
    c: f64,
) -> (Aderencia, Aderencia) {
    let alturas: Vec<f64> = contorno
        .iter()
        .map(|p| p.x * plano.u[2] + p.y * plano.v[2])
        .collect();
    let maior = alturas.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let menor = alturas.iter().copied().fold(f64::INFINITY, f64::min);
    let altura = if alturas.is_empty() {
        0.0
    } else {
        maior - menor
    };
    let pedida = angulo_rad.map(|a| Vetor2::novo(a.cos(), a.sin()));
    let (seno1, seno2) = match malha::direcao_alinhada(contorno, pedida) {
        Ok(d) => (
            d.x * plano.u[2] + d.y * plano.v[2],
            d.x * plano.v[2] - d.y * plano.u[2],
        ),
        Err(_) => (0.0, 0.0),
    };
    (
        aderencia(seno1, altura, altura - c),
        aderencia(seno2, altura, altura - c),
    )
}

/// Um conjunto de entradas da passada: bitola, aderência e o pedido da direção.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Direcao {
    /// Bitola da direção.
    pub bitola: Bitola,
    /// Aderência da barra nessa direção (9.3.1).
    pub aderencia: Aderencia,
    /// Pedido: calcular, não emendar ou digitado.
    pub pedido: Traspasse,
}

/// Dados comuns das direções: aço, fck da peça e se as emendas são alternadas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Emendas {
    /// Aço das barras.
    pub aco: Aco,
    /// fck da peça, em MPa.
    pub fck_mpa: f64,
    /// `true`: as emendas de linhas vizinhas ficam alternadas (a 1ª passada é com 1,8).
    pub alternadas: bool,
}

/// Resultado de uma direção: a bitola, o pedido, o traspasse usado (cm; `None` = sem emenda), o número de emendas numa
/// face e o aviso (no máximo um).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Resolvida {
    /// Bitola da direção.
    pub bitola: Bitola,
    /// Pedido da direção.
    pub pedido: Traspasse,
    /// Traspasse usado, em cm inteiros; `None` = a direção não emenda.
    pub usado_cm: Option<f64>,
    /// Emendas da direção, numa face.
    pub emendas: u32,
    /// Aviso do traspasse da direção, se houver.
    pub aviso: Option<Aviso>,
}

/// Motivo de uma recusa do resolvedor: um calculado que não cabe em barra de 12 m, ou o erro original da biblioteca.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Recusa<E> {
    /// O traspasse calculado da direção (bitola e cm) não cabe em barras de 12 m.
    CalculadoNaoCabe {
        /// Bitola da direção.
        bitola: Bitola,
        /// Traspasse calculado, em cm inteiros.
        traspasse_cm: f64,
    },
    /// Outro erro, com o erro da biblioteca.
    Outra(E),
}

impl<E> Recusa<E> {
    /// Texto da recusa, com o prefixo do comando. Nunca sugere aumentar o fck.
    pub(crate) fn texto(self, comando: &str, outra: impl FnOnce(E) -> String) -> String {
        match self {
            Self::CalculadoNaoCabe {
                bitola,
                traspasse_cm,
            } => format!(
                "{comando}: o traspasse calculado da barra de Ø{bitola} mm é {} cm e não cabe em barras de 12 m: use bitola menor, ou digite o traspasse (0 = não emendar)",
                cota_texto(traspasse_cm)
            ),
            Self::Outra(erro) => outra(erro),
        }
    }
}

/// Valor de cada direção numa passada: `None` para bitola que não emenda e para não emendar; o digitado; e o
/// calculado (`cm_inteiro` do exato, com a proporção dela nesta passada).
fn valores_da(e: &Emendas, direcoes: &[Direcao], proporcoes: &[Proporcao]) -> Vec<Option<f64>> {
    direcoes
        .iter()
        .zip(proporcoes.iter())
        .map(|(d, proporcao)| {
            if !emenda_por_traspasse(d.bitola) {
                return None;
            }
            match d.pedido {
                Traspasse::NaoEmendar => None,
                Traspasse::Digitado(v) => Some(v),
                Traspasse::Calcular => {
                    traspasse_exato_cm(e.aco, d.bitola, e.fck_mpa, d.aderencia, *proporcao)
                        .ok()
                        .map(cm_inteiro)
                }
            }
        })
        .collect()
}

/// Proporção medida no resumo (direção sem resumo não tem emenda: até metade).
fn proporcao_medida(resumo: Option<&ResumoDirecao>) -> Proporcao {
    match resumo {
        Some(r) if r.mais_da_metade_na_secao => Proporcao::AcimaDeMetade,
        _ => Proporcao::AteMetade,
    }
}

/// Acha a direção culpada de um erro de traspasse: para cada direção calculada com valor, na ordem, a biblioteca é
/// chamada só com o valor dela (e `None` nas outras). A primeira que dá erro de traspasse vira `CalculadoNaoCabe`.
fn culpada<T, E>(
    direcoes: &[Direcao],
    valores: &[Option<f64>],
    erro: E,
    e_traspasse: &impl Fn(&E) -> bool,
    arma: &impl Fn(&[Option<f64>]) -> Result<(T, Vec<Option<ResumoDirecao>>), E>,
) -> Recusa<E> {
    if !e_traspasse(&erro) {
        return Recusa::Outra(erro);
    }
    for (i, d) in direcoes.iter().enumerate() {
        if d.pedido != Traspasse::Calcular {
            continue;
        }
        let Some(Some(valor)) = valores.get(i).copied() else {
            continue;
        };
        let so: Vec<Option<f64>> = (0..direcoes.len())
            .map(|k| if k == i { Some(valor) } else { None })
            .collect();
        if let Err(outro) = arma(&so)
            && e_traspasse(&outro)
        {
            return Recusa::CalculadoNaoCabe {
                bitola: d.bitola,
                traspasse_cm: valor,
            };
        }
    }
    Recusa::Outra(erro)
}

/// Resolve o traspasse de cada direção e arma a peça. Passada 1: com 1,8 se as emendas são alternadas, senão com 2,0. Só
/// com alternadas: a direção calculada com mais da metade das barras na seção passa a 2,0, e a peça é armada de novo, uma
/// vez só. A `arma` recebe um valor por direção (na ordem) e devolve a peça e um resumo por direção (na mesma ordem).
///
/// # Errors
/// [`Recusa`]: `CalculadoNaoCabe` quando um calculado dá erro de traspasse; `Outra` com o erro da biblioteca nos demais.
pub(crate) fn resolver<T, E>(
    e: &Emendas,
    direcoes: &[Direcao],
    e_traspasse: impl Fn(&E) -> bool,
    arma: impl Fn(&[Option<f64>]) -> Result<(T, Vec<Option<ResumoDirecao>>), E>,
) -> Result<(T, Vec<Resolvida>), Recusa<E>> {
    let primeira = if e.alternadas {
        Proporcao::AteMetade
    } else {
        Proporcao::AcimaDeMetade
    };
    let mut proporcoes = vec![primeira; direcoes.len()];
    let mut valores = valores_da(e, direcoes, &proporcoes);
    let (mut peca, mut resumos) = match arma(&valores) {
        Ok(saida) => saida,
        Err(erro) => return Err(culpada(direcoes, &valores, erro, &e_traspasse, &arma)),
    };
    if e.alternadas {
        let mut mudou = false;
        for (i, d) in direcoes.iter().enumerate() {
            let medida = resumos.get(i).copied().flatten();
            if d.pedido == Traspasse::Calcular
                && proporcao_medida(medida.as_ref()) == Proporcao::AcimaDeMetade
                && proporcoes.get(i).copied() == Some(Proporcao::AteMetade)
            {
                if let Some(p) = proporcoes.get_mut(i) {
                    *p = Proporcao::AcimaDeMetade;
                }
                mudou = true;
            }
        }
        if mudou {
            valores = valores_da(e, direcoes, &proporcoes);
            (peca, resumos) = match arma(&valores) {
                Ok(saida) => saida,
                Err(erro) => return Err(culpada(direcoes, &valores, erro, &e_traspasse, &arma)),
            };
        }
    }
    let mut saida = Vec::with_capacity(direcoes.len());
    for (i, d) in direcoes.iter().enumerate() {
        let resumo = resumos.get(i).copied().flatten();
        let emendas = resumo.map_or(0, |r| r.emendas_por_face);
        let barra_longa = resumo.is_some_and(|r| r.barra_longa);
        let proporcao = proporcao_medida(resumo.as_ref());
        let aviso = avisos_do_traspasse(&DadosDoTraspasse {
            aco: e.aco,
            bitola: d.bitola,
            fck_mpa: e.fck_mpa,
            aderencia: d.aderencia,
            proporcao,
            digitado_cm: digitado(d.pedido),
            emendas,
            barra_longa,
        })
        .into_iter()
        .next();
        saida.push(Resolvida {
            bitola: d.bitola,
            pedido: d.pedido,
            usado_cm: valores.get(i).copied().flatten(),
            emendas,
            aviso,
        });
    }
    Ok((peca, saida))
}

/// Linha do calculado: «TRS_ARMAR: traspasse calculado com fck 25 MPa: Ø10 68 cm; Ø12,5 122 a 135 cm». Só das direções
/// calculadas com emenda, em ordem crescente de bitola; a mesma bitola dá um valor, ou «menor a maior». `None` se não há.
pub(crate) fn linha_do_calculado<'a>(
    comando: &str,
    fck_mpa: f64,
    direcoes: impl IntoIterator<Item = &'a Resolvida>,
) -> Option<String> {
    let mut faixas: Vec<(Bitola, f64, f64)> = Vec::new();
    for r in direcoes {
        if r.pedido != Traspasse::Calcular || r.emendas == 0 {
            continue;
        }
        let Some(usado) = r.usado_cm else {
            continue;
        };
        match faixas.iter_mut().find(|(b, _, _)| *b == r.bitola) {
            Some((_, menor, maior)) => {
                *menor = menor.min(usado);
                *maior = maior.max(usado);
            }
            None => faixas.push((r.bitola, usado, usado)),
        }
    }
    if faixas.is_empty() {
        return None;
    }
    faixas.sort_by(|a, b| a.0.diametro_mm().total_cmp(&b.0.diametro_mm()));
    let partes: Vec<String> = faixas
        .iter()
        .map(|(bitola, menor, maior)| {
            let (de, ate) = (cota_texto(*menor), cota_texto(*maior));
            if de == ate {
                format!("Ø{bitola} {de} cm")
            } else {
                format!("Ø{bitola} {de} a {ate} cm")
            }
        })
        .collect();
    Some(format!(
        "{comando}: traspasse calculado com fck {} MPa: {}",
        cota_texto(fck_mpa),
        partes.join("; ")
    ))
}

// ---------------------------------------------------------------- vagas das peças da biblioteca de malha

/// Uma direção de uma peça de malha, com o traspasse dela (o campo que o resolvedor preenche).
pub(crate) struct Vaga<'a> {
    /// Papel da face a que a direção pertence.
    pub papel: PapelArmado,
    /// `true` se é a segunda direção da face.
    pub segunda: bool,
    /// Bitola da direção.
    pub bitola: Bitola,
    /// Traspasse da direção na peça.
    pub traspasse: &'a mut Option<f64>,
}

/// Acrescenta as direções de uma face de malha (a 1 e, se houver, a 2).
fn vagas_da_face<'a>(face: &'a mut MalhaDeFace, papel: PapelArmado, saida: &mut Vec<Vaga<'a>>) {
    let MalhaDeFace {
        direcao_1,
        direcao_2,
        ..
    } = face;
    saida.push(Vaga {
        papel,
        segunda: false,
        bitola: direcao_1.bitola,
        traspasse: &mut direcao_1.traspasse_cm,
    });
    if let Some(d2) = direcao_2.as_mut() {
        saida.push(Vaga {
            papel,
            segunda: true,
            bitola: d2.bitola,
            traspasse: &mut d2.traspasse_cm,
        });
    }
}

/// Vagas da laje: a face do contorno (1 e 2) e a oposta (1 e 2), só as faces ligadas.
pub(crate) fn vagas_da_laje(p: &mut PedidoLaje) -> Vec<Vaga<'_>> {
    let mut saida = Vec::new();
    if let Some(face) = p.face_do_contorno.as_mut() {
        vagas_da_face(face, PapelArmado::LajeContorno, &mut saida);
    }
    if let Some(face) = p.face_oposta.as_mut() {
        vagas_da_face(face, PapelArmado::LajeOposta, &mut saida);
    }
    saida
}

/// Vagas da parede: as horizontais das faces mais e menos (a vertical não emenda).
pub(crate) fn vagas_da_parede(p: &mut PedidoParede) -> Vec<Vaga<'_>> {
    let mut saida = Vec::new();
    if let Some(f) = p.face_mais.as_mut() {
        saida.push(Vaga {
            papel: PapelArmado::ParedeMaisHorizontal,
            segunda: false,
            bitola: f.horizontal,
            traspasse: &mut f.traspasse_horizontal_cm,
        });
    }
    if let Some(f) = p.face_menos.as_mut() {
        saida.push(Vaga {
            papel: PapelArmado::ParedeMenosHorizontal,
            segunda: false,
            bitola: f.horizontal,
            traspasse: &mut f.traspasse_horizontal_cm,
        });
    }
    saida
}

/// Vagas do muro: as horizontais das faces mais e menos, e as duas direções de cada malha de sapata (superior e inferior).
pub(crate) fn vagas_do_muro(p: &mut PedidoMuro) -> Vec<Vaga<'_>> {
    let mut saida = Vec::new();
    if let Some(f) = p.face_mais.as_mut() {
        saida.push(Vaga {
            papel: PapelArmado::ParedeMaisHorizontal,
            segunda: false,
            bitola: f.horizontal,
            traspasse: &mut f.traspasse_horizontal_cm,
        });
    }
    if let Some(f) = p.face_menos.as_mut() {
        saida.push(Vaga {
            papel: PapelArmado::ParedeMenosHorizontal,
            segunda: false,
            bitola: f.horizontal,
            traspasse: &mut f.traspasse_horizontal_cm,
        });
    }
    if let Some(malha) = p.sapata_superior.as_mut() {
        vagas_da_face(malha, PapelArmado::SapataSuperior, &mut saida);
    }
    if let Some(malha) = p.sapata_inferior.as_mut() {
        vagas_da_face(malha, PapelArmado::SapataInferior, &mut saida);
    }
    saida
}

/// `true` para o erro de traspasse da biblioteca de malha (o que o resolvedor tenta culpar).
fn e_traspasse_peca(erro: &ErroPecaMalha) -> bool {
    matches!(erro, ErroPecaMalha::Malha(ErroMalha::Traspasse))
}

/// Arma uma peça de malha com o traspasse da janela (um só): cada direção recebe o valor resolvido e o resumo dela é o de
/// mesmo papel e mesma `segunda_direcao`. `aderencia` dá a aderência de cada (papel, segunda); `arma` é a biblioteca.
///
/// # Errors
/// [`Recusa`] do resolvedor, com `ErroPecaMalha::Malha(ErroMalha::Traspasse)` como erro de traspasse.
pub(crate) fn armar_peca<P: Copy>(
    e: &Emendas,
    pedido: P,
    traspasse: Traspasse,
    vagas: impl for<'a> Fn(&'a mut P) -> Vec<Vaga<'a>>,
    aderencia: impl Fn(PapelArmado, bool) -> Aderencia,
    arma: impl Fn(&P) -> Result<PecaArmada, ErroPecaMalha>,
) -> Result<(PecaArmada, Vec<Resolvida>), Recusa<ErroPecaMalha>> {
    let mut base = pedido;
    let chaves: Vec<(PapelArmado, bool, Bitola, Aderencia)> = vagas(&mut base)
        .iter()
        .map(|v| (v.papel, v.segunda, v.bitola, aderencia(v.papel, v.segunda)))
        .collect();
    let direcoes: Vec<Direcao> = chaves
        .iter()
        .map(|(_, _, bitola, ad)| Direcao {
            bitola: *bitola,
            aderencia: *ad,
            pedido: traspasse,
        })
        .collect();
    resolver(
        e,
        &direcoes,
        e_traspasse_peca,
        |valores: &[Option<f64>]| {
            let mut peca_pedido = base;
            for (vaga, valor) in vagas(&mut peca_pedido).into_iter().zip(valores.iter()) {
                *vaga.traspasse = *valor;
            }
            let peca = arma(&peca_pedido)?;
            let resumos: Vec<Option<ResumoDirecao>> = chaves
                .iter()
                .map(|(papel, segunda, _, _)| {
                    peca.resumos
                        .iter()
                        .find(|r| r.papel == *papel && r.resumo.segunda_direcao == *segunda)
                        .map(|r| r.resumo)
                })
                .collect();
            Ok((peca, resumos))
        },
    )
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp
)]
mod testes;

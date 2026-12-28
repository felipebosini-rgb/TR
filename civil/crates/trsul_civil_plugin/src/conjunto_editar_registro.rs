//! Edição do conjunto convertido do Revit (`TRS_CONJUNTOEDITAR` num conjunto com `Alvo::Registro`, Parte C3).
//!
//! A regra central: campo que o usuário não mudou não muda o conjunto. Cada campo confirmado na janela é comparado com
//! o guardado em `dados.campos` (o que a janela mostrou no lançamento, já arredondado); o registro guarda o valor exato,
//! que só sai quando o campo muda. Sem mudança nenhuma, a receita, a pose e a distribuição do registro voltam iguais.
//!
//! - Modo, plano e cota de referência não se trocam (erro, como no lançamento).
//! - Forma: Livre mantém cotas e desvios do registro (a, b, c ignoradas; gancho é erro). Mesmo formato Reta/L/U/Estribo
//!   troca só as cotas mudadas e mantém desvios (com sinal) e uso. Formato trocado: receita nova por `montar`, a 90°,
//!   com o sinal do 1º desvio da receita antiga.
//! - Lugar: a origem é a do registro. Se as duas formas têm canto, a 1ª cota muda e o 1º canto fica parado.
//! - Distribuição: nenhum campo mudou, a do registro; algum mudou, `distribuir` com os valores que mudaram, os exatos
//!   do registro nos que não mudaram e o início do registro. Quantidade mudada vale a quantidade; senão (ou apagada),
//!   vale o espaçamento (a janela sempre traz as duas).

use std::f64::consts::FRAC_PI_2;

use aco_lista::conjunto::ConjuntoModelado;
use aco_lista::encosto::{Distribuicao, RegraDistribuicao, distribuir};
use aco_lista::formato::{self, AnguloGancho, Gancho, Receita, UsoDobra};
use civil_base::tol;

use crate::armadura_converter;
use crate::barra::{self, Escolhas, Formato, Montagem, Planejado, Pose};
use crate::conjunto_editar::COMANDO;
use crate::conjunto_janela::{self, CampoJanela};

/// Campos de uma janela (a lista de `(id, valor)` de `DadosJanela`).
type Campos = [(String, CampoJanela)];

fn campo<'a>(campos: &'a Campos, id: &str) -> Option<&'a CampoJanela> {
    campos.iter().find(|(chave, _)| chave == id).map(|(_, v)| v)
}

/// Campos de texto que são número: valem pelo valor, e não pela escrita («15», «15,0» e «15.0» são o mesmo).
const CAMPOS_NUMERO: [&str; 7] = [
    barra::ID_A,
    barra::ID_B,
    barra::ID_C,
    barra::ID_COBRIMENTO,
    barra::ID_PECA,
    barra::ID_ESPACAMENTO,
    barra::ID_QUANTIDADE,
];

/// O usuário mudou o campo: o valor confirmado é outro que o guardado no lançamento.
fn mudou(guardados: &Campos, confirmados: &Campos, id: &str) -> bool {
    match (campo(guardados, id), campo(confirmados, id)) {
        (Some(CampoJanela::Texto(antes)), Some(CampoJanela::Texto(depois)))
            if CAMPOS_NUMERO.contains(&id) =>
        {
            match (numero(antes, id), numero(depois, id)) {
                (Ok(a), Ok(d)) => a.total_cmp(&d).is_ne(),
                _ => antes.trim() != depois.trim(),
            }
        }
        (antes, depois) => antes != depois,
    }
}

/// Texto do campo (vazio se não é texto).
fn texto(campos: &Campos, id: &str) -> String {
    match campo(campos, id) {
        Some(CampoJanela::Texto(s)) => s.clone(),
        _ => String::new(),
    }
}

/// Número com vírgula ou ponto; finito.
fn numero(texto: &str, campo: &str) -> Result<f64, String> {
    texto
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{COMANDO}: \"{campo}\" não é um número"))
}

/// Sinal da receita: o do 1º desvio não nulo (gancho de início, cantos, gancho de fim); sem nenhum, positivo.
pub(crate) fn sinal_da_receita(receita: &Receita) -> f64 {
    receita
        .gancho_inicio
        .map(|g| g.desvio_rad)
        .into_iter()
        .chain(receita.desvios_rad.iter().copied())
        .chain(receita.gancho_fim.map(|g| g.desvio_rad))
        .find(|d| d.abs() > tol::ANGULO)
        .map_or(1.0, f64::signum)
}

/// Formato que a janela mostra para a receita, sem contar os ganchos: Reta, L, U ou Livre (cantos fora de 90°), e
/// Estribo só com 4 cotas, três cantos de 90° e ganchos nas duas pontas. Ao contrário de `ConjuntoModelado::formato`,
/// um gancho não tira a Reta, a L ou a U do formato da janela.
pub(crate) fn formato_da_janela(receita: &Receita) -> &'static str {
    let reto = |d: &f64| (d.abs() - FRAC_PI_2).abs() <= tol::ANGULO;
    let cantos = &receita.desvios_rad;
    match receita.cotas_cm.len() {
        1 if cantos.is_empty() => "Reta",
        2 if cantos.len() == 1 && cantos.iter().all(reto) => "L",
        3 if cantos.len() == 2 && cantos.iter().all(reto) => "U",
        4 if cantos.len() == 3
            && cantos.iter().all(reto)
            && receita.gancho_inicio.is_some()
            && receita.gancho_fim.is_some() =>
        {
            "Estribo"
        }
        _ => "Livre",
    }
}

/// Índice do gancho na janela pelo ângulo guardado: 0 = Nenhum, 1 = 90°, 2 = 135°, 3 = 180°.
pub(crate) fn indice_do_gancho(gancho: Option<Gancho>) -> usize {
    let Some(gancho) = gancho else {
        return 0;
    };
    barra::ANGULOS
        .iter()
        .position(|angulo| {
            angulo.is_some_and(|a| (gancho.desvio_rad.abs() - a.radianos()).abs() <= tol::ANGULO)
        })
        .unwrap_or(0)
}

/// Gancho novo, com o desvio do sinal `sinal` (o de `barra::gancho` sai positivo).
fn gancho_com_sinal(
    angulo: AnguloGancho,
    bitola: aco_lista::Bitola,
    uso: UsoDobra,
    sinal: f64,
) -> Gancho {
    let g = barra::gancho(angulo, bitola, uso);
    Gancho {
        desvio_rad: g.desvio_rad * sinal,
        ponta_cm: g.ponta_cm,
    }
}

/// Aplica o sinal a todos os desvios e ganchos da receita (a de `montar` sai com desvios positivos).
fn aplicar_sinal(receita: &mut Receita, sinal: f64) {
    for desvio in &mut receita.desvios_rad {
        *desvio *= sinal;
    }
    for gancho in [&mut receita.gancho_inicio, &mut receita.gancho_fim]
        .into_iter()
        .flatten()
    {
        gancho.desvio_rad *= sinal;
    }
}

/// Desloca `p` por `fator` vezes `eixo`.
fn deslocar(p: [f64; 3], eixo: [f64; 3], fator: f64) -> [f64; 3] {
    let mut saida = p;
    for (valor, direcao) in saida.iter_mut().zip(eixo.iter()) {
        *valor += fator * direcao;
    }
    saida
}

/// Letras de cota que o formato usa.
fn letras_do_formato(formato: Formato) -> &'static [char] {
    match formato {
        Formato::Reta => &['a'],
        Formato::L | Formato::Estribo => &['a', 'b'],
        Formato::U => &['a', 'b', 'c'],
        Formato::Livre => &[],
    }
}

/// Índices, na receita, das cotas de uma letra (no Estribo, a e b se repetem nos lados 3 e 4).
fn indices_da_cota(formato: Formato, letra: char) -> &'static [usize] {
    match (formato, letra) {
        (Formato::Estribo, 'a') => &[0, 2],
        (Formato::Estribo, 'b') => &[1, 3],
        (_, 'a') => &[0],
        (_, 'b') => &[1],
        _ => &[2],
    }
}

/// Campo da janela de cota para a letra.
fn id_da_cota(letra: char) -> &'static str {
    match letra {
        'a' => barra::ID_A,
        'b' => barra::ID_B,
        _ => barra::ID_C,
    }
}

/// Campos da janela de um conjunto convertido editado: os do conversor (`dados_do_convertido`) com o nome da peça
/// digitado. É a linha `W|` do conjunto depois da edição.
pub(crate) fn campos_da_janela(
    conjunto: &ConjuntoModelado,
    confirmados: &Campos,
) -> Vec<(String, CampoJanela)> {
    let mut campos = armadura_converter::dados_do_convertido(conjunto).campos;
    let nome = campo(confirmados, conjunto_janela::ID_NOME_PECA)
        .cloned()
        .unwrap_or(CampoJanela::Texto(String::new()));
    for (chave, valor) in &mut campos {
        if chave == conjunto_janela::ID_NOME_PECA {
            *valor = nome.clone();
        }
    }
    campos
}

/// Distribuição pela janela. Peça vazia: uma barra só. Quantidade mudada vale a quantidade; senão (ou apagada), o
/// espaçamento. Espaçamento apagado vale a quantidade. O início é o do registro (a 1ª barra não sai do lugar). Peça e
/// espaçamento que o usuário não mudou valem o exato do registro: o da janela é arredondado, e o teto de `distribuir`
/// daria uma barra a mais. A peça digitada é para a bitola nova.
fn distribuicao_da_janela(
    conjunto: &ConjuntoModelado,
    confirmados: &Campos,
    bitola: aco_lista::Bitola,
    muda: impl Fn(&str) -> bool,
) -> Result<(Distribuicao, f64), String> {
    let Distribuicao {
        inicio_cm: inicio,
        passo_cm: passo,
        n: n_antes,
    } = conjunto.distribuicao;
    let texto_quantidade = texto(confirmados, barra::ID_QUANTIDADE);
    let quantidade_mudou = quantidade_digitada(confirmados, &muda);
    let peca = texto(confirmados, barra::ID_PECA);
    if peca.trim().is_empty() {
        if quantidade_mudou {
            return Err(format!(
                "{COMANDO}: \"Quantidade\" pede o comprimento da peça"
            ));
        }
        let unica = Distribuicao {
            inicio_cm: inicio,
            passo_cm: 0.0,
            n: 1,
        };
        return Ok((unica, 0.0));
    }
    let peca_cm = if n_antes > 1 && !muda(barra::ID_PECA) {
        f64::from(n_antes - 1) * passo + bitola.diametro_cm()
    } else {
        numero(&peca, "Comprimento da peça")? * 100.0
    };
    let cobrimento_cm = numero(&texto(confirmados, barra::ID_COBRIMENTO), "Cobrimento")?;
    if cobrimento_cm < 0.0 {
        return Err(format!("{COMANDO}: \"Cobrimento\" não pode ser negativo"));
    }
    // Espaçamento apagado: vale a quantidade que está na janela, como no `TRS_BARRA`.
    let sem_espacamento = texto(confirmados, barra::ID_ESPACAMENTO).trim().is_empty()
        && !texto_quantidade.trim().is_empty();
    let regra = if quantidade_mudou || sem_espacamento {
        let n = texto_quantidade
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| *n >= 1)
            .ok_or_else(|| {
                format!("{COMANDO}: \"Quantidade\" deve ser um número inteiro maior que zero")
            })?;
        RegraDistribuicao::Quantidade(n)
    } else if n_antes > 1 && !muda(barra::ID_ESPACAMENTO) {
        RegraDistribuicao::Espacamento(passo)
    } else {
        let espacamento = numero(
            &texto(confirmados, barra::ID_ESPACAMENTO),
            "Espaçamento máximo",
        )?;
        if espacamento <= 0.0 {
            return Err(format!(
                "{COMANDO}: \"Espaçamento máximo\" deve ser maior que zero"
            ));
        }
        RegraDistribuicao::Espacamento(espacamento)
    };
    let mut distribuicao = distribuir(peca_cm, cobrimento_cm, bitola.diametro_cm(), regra)
        .map_err(|erro| format!("{COMANDO}: {erro}"))?;
    distribuicao.inicio_cm = inicio;
    Ok((distribuicao, cobrimento_cm))
}

/// O usuário digitou outra quantidade. Campo apagado não conta: vale o espaçamento, como no `TRS_BARRA`.
fn quantidade_digitada(confirmados: &Campos, muda: impl Fn(&str) -> bool) -> bool {
    muda(barra::ID_QUANTIDADE) && !texto(confirmados, barra::ID_QUANTIDADE).trim().is_empty()
}

/// Conta da edição de um conjunto convertido, sem desenhar. `e` são as escolhas da janela, `confirmados` os campos
/// confirmados (o mapa da janela) e `guardados` os de `dados.campos` (o que a janela mostrou no lançamento).
/// Erro sem nada mudado.
pub(crate) fn planejar(
    conjunto: &ConjuntoModelado,
    guardados: &Campos,
    confirmados: &Campos,
    e: &Escolhas,
) -> Result<Planejado, String> {
    let muda = |id: &str| mudou(guardados, confirmados, id);
    if muda(barra::ID_MODO) || muda(barra::ID_PLANO) || muda(barra::ID_COTA_REF) {
        return Err(format!(
            "{COMANDO}: o lançamento (modo e plano) não se troca na edição; apague e lance de novo"
        ));
    }
    let sinal = sinal_da_receita(&conjunto.receita);
    let formato_mudou = muda(barra::ID_FORMATO);

    // Forma: receita, uso e ganchos.
    let (receita, uso, ganchos) = match e.formato {
        Formato::Livre => {
            if e.gancho_inicio.is_some() || e.gancho_fim.is_some() {
                return Err(format!("{COMANDO}: o formato Livre não usa gancho"));
            }
            let mut receita = conjunto.receita.clone();
            receita.gancho_inicio = None;
            receita.gancho_fim = None;
            (receita, conjunto.uso, (None, None))
        }
        formato if formato_mudou => {
            if let Some(motivo) = &e.erro_cota {
                return Err(motivo.clone());
            }
            // A cota que o usuário não mexeu é a exata do registro, não a arredondada da janela.
            let mut ajustado = e.clone();
            for letra in letras_do_formato(formato) {
                if mudou(guardados, confirmados, id_da_cota(*letra)) {
                    continue;
                }
                let exata = indices_da_cota(formato, *letra)
                    .first()
                    .and_then(|i| conjunto.receita.cotas_cm.get(*i).copied());
                if let Some(exata) = exata {
                    match *letra {
                        'a' => ajustado.a = exata,
                        'b' => ajustado.b = exata,
                        _ => ajustado.c = exata,
                    }
                }
            }
            let montagem = barra::montar(&ajustado)?;
            let mut receita = montagem.receita;
            aplicar_sinal(&mut receita, sinal);
            (receita, montagem.uso, montagem.ganchos)
        }
        formato => {
            if let Some(motivo) = &e.erro_cota {
                return Err(motivo.clone());
            }
            // Mesmo formato: troca só as cotas mudadas; desvios e uso são os do registro.
            let mut receita = conjunto.receita.clone();
            let valores = [('a', e.a), ('b', e.b), ('c', e.c)];
            for (letra, valor) in valores {
                if letras_do_formato(formato).contains(&letra)
                    && mudou(guardados, confirmados, id_da_cota(letra))
                {
                    for i in indices_da_cota(formato, letra) {
                        if let Some(cota) = receita.cotas_cm.get_mut(*i) {
                            *cota = valor;
                        }
                    }
                }
            }
            let uso = conjunto.uso;
            // No estribo o gancho do início vale para as duas pontas e não pode faltar.
            let ganchos = barra::ganchos_de(e)?;
            if muda(barra::ID_GANCHO_INICIO) || muda(barra::ID_GANCHO_FIM) || muda(barra::ID_BITOLA)
            {
                let (inicio, fim) = ganchos;
                receita.gancho_inicio = inicio.map(|g| gancho_com_sinal(g, e.bitola, uso, sinal));
                receita.gancho_fim = fim.map(|g| gancho_com_sinal(g, e.bitola, uso, sinal));
            }
            (receita, uso, ganchos)
        }
    };

    // Lugar: a origem é a do registro. Com canto nas duas formas, a 1ª cota nova desloca a origem para o 1º canto
    // ficar parado; na Reta, a ponta inicial fica.
    let canto_antes = !conjunto.receita.desvios_rad.is_empty();
    let canto_depois = !receita.desvios_rad.is_empty();
    let a0 = conjunto.receita.cotas_cm.first().copied().unwrap_or(0.0);
    let a1 = receita.cotas_cm.first().copied().unwrap_or(0.0);
    let origem_m = if canto_antes && canto_depois {
        deslocar(conjunto.origem_m, conjunto.eixo_x, -(a1 - a0) / 100.0)
    } else {
        conjunto.origem_m
    };

    // Distribuição: nenhum campo mudou, a do registro; algum mudou, a da janela.
    let distribuicao_mudou = muda(barra::ID_PECA)
        || muda(barra::ID_ESPACAMENTO)
        || quantidade_digitada(confirmados, muda)
        || muda(barra::ID_COBRIMENTO);
    let (distribuicao, cobrimento_cm) = if distribuicao_mudou {
        distribuicao_da_janela(conjunto, confirmados, e.bitola, muda)?
    } else {
        (conjunto.distribuicao, conjunto.cobrimento_cm)
    };

    let raio = formato::raio_eixo_cm(e.bitola, e.aco, uso)
        .map_err(|erro| barra::mensagem_erro(erro, e.aco, e.bitola))?;
    let eixo = formato::eixo_plano(&receita, raio, e.bitola.diametro_cm())
        .map_err(|erro| barra::mensagem_erro(erro, e.aco, e.bitola))?;
    let montagem = Montagem {
        comprimento_cm: eixo.comprimento_cm,
        cotas_usadas: receita.cotas_cm.clone(),
        ganchos,
        receita,
        uso,
        distribuicao,
        cobrimento_cm,
    };
    Ok(Planejado {
        montagem,
        pose: Pose {
            origem_m,
            eixo_x: conjunto.eixo_x,
            eixo_y: conjunto.eixo_y,
        },
        aviso: None,
        referencia: None,
        ancora: None,
    })
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp
)]
mod testes {
    use std::collections::HashMap;

    use aco_lista::conjunto::{ConjuntoModelado, NovoConjunto, RegistroConjuntos};
    use aco_lista::encosto::Distribuicao;
    use aco_lista::formato::{AnguloGancho, Receita, UsoDobra, ajuste_cota_cm, raio_eixo_cm};
    use aco_lista::{Aco, Bitola, ListaDeFerros};
    use ocs_plugin_api::dialog::DialogValue;

    use super::*;
    use crate::armadura_3d::criar_em_lotes;
    use crate::conjunto_dwg::{self, gravar_registro, ler_registro};
    use crate::conjunto_editar::editar;
    use crate::conjunto_janela::{self, Alvo, DadosJanela};
    use crate::teste_host::FakeHost;

    const TOL: f64 = 1e-9;

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() <= TOL
    }

    fn perto3(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b.iter()).all(|(x, y)| perto(*x, *y))
    }

    /// Conjunto de teste no plano x–y: aço e bitola dados, origem na (1, 2) m e eixo X ao longo de +x.
    fn conjunto(aco: Aco, bitola: Bitola, receita: Receita, n: u32, passo_cm: f64) -> NovoConjunto {
        NovoConjunto {
            aco,
            bitola,
            uso: UsoDobra::Barra,
            receita,
            origem_m: [1.0, 2.0, 0.0],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao {
                inicio_cm: 0.0,
                passo_cm,
                n,
            },
            cobrimento_cm: 0.0,
        }
    }

    fn u(a: f64, b: f64, c: f64) -> Receita {
        Receita::u(a, b, c)
    }

    /// Desenho com um conjunto convertido (sem N de lista), as barras e a linha da janela, como a conversão deixa.
    fn fixture(novo: NovoConjunto) -> (FakeHost, DadosJanela) {
        let mut host = FakeHost::default();
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), novo)
            .expect("inserir");
        gravar_registro(&mut host, &registro).expect("gravar");
        let conj = atual(&host);
        criar_em_lotes(
            &mut host,
            barra::entidades_do_conjunto(&conj).expect("entidades"),
        );
        let dados = DadosJanela {
            id: conj.id,
            campos: armadura_converter::dados_do_convertido(&conj).campos,
            alvo: Alvo::Registro,
            referencia: None,
            ancora: None,
        };
        conjunto_janela::gravar(&mut host, std::slice::from_ref(&dados)).expect("janela");
        (host, dados)
    }

    fn atual(host: &FakeHost) -> ConjuntoModelado {
        ler_registro(host)
            .expect("registro")
            .conjuntos
            .first()
            .cloned()
            .expect("conjunto")
    }

    /// Dados da janela do conjunto como estão no desenho agora (o que a próxima edição vê).
    fn dados_atuais(host: &FakeHost) -> DadosJanela {
        let (dados, _) = conjunto_janela::ler_tolerante(host).expect("janela");
        dados.into_iter().next().expect("dados")
    }

    /// Campos com alguns valores trocados (o que o usuário digita).
    fn com(
        campos: &[(String, CampoJanela)],
        pares: &[(&str, CampoJanela)],
    ) -> Vec<(String, CampoJanela)> {
        campos
            .iter()
            .map(|(chave, valor)| {
                let novo = pares
                    .iter()
                    .find(|(id, _)| id == chave)
                    .map_or_else(|| valor.clone(), |(_, v)| v.clone());
                (chave.clone(), novo)
            })
            .collect()
    }

    fn texto(s: &str) -> CampoJanela {
        CampoJanela::Texto(s.to_owned())
    }

    fn indice(i: usize) -> CampoJanela {
        CampoJanela::Indice(i)
    }

    /// Mapa da janela, como ela devolve os campos confirmados.
    fn mapa(campos: &[(String, CampoJanela)]) -> HashMap<String, DialogValue> {
        campos
            .iter()
            .map(|(chave, valor)| {
                let v = match valor {
                    CampoJanela::Indice(i) => DialogValue::Choice {
                        index: *i,
                        text: String::new(),
                    },
                    CampoJanela::Texto(s) => DialogValue::Text(s.clone()),
                };
                (chave.clone(), v)
            })
            .collect()
    }

    /// Edita o conjunto com os campos confirmados `campos`; `dados` é a janela como está no desenho.
    fn editar_com(
        host: &mut FakeHost,
        dados: &DadosJanela,
        campos: &[(String, CampoJanela)],
    ) -> Result<(), String> {
        editar(host, dados, &mapa(campos))
    }

    /// Barras do conjunto no desenho: vértices de cada polilinha (com a camada), em ordem.
    fn barras(host: &FakeHost, id: u32) -> Vec<Vec<[f64; 3]>> {
        let mut todas: Vec<Vec<[f64; 3]>> = host
            .doc
            .entities()
            .filter(|e| conjunto_dwg::id_do_carimbo(e) == Some(id))
            .filter_map(|e| match e {
                ocs_plugin_api::host::document::entities::EntityType::Polyline3D(p) => Some(
                    p.vertices
                        .iter()
                        .map(|v| [v.position.x, v.position.y, v.position.z])
                        .collect(),
                ),
                _ => None,
            })
            .collect();
        todas.sort_by_key(|a| format!("{a:?}"));
        todas
    }

    /// Canto do eixo depois do 1º lado: origem + eixo_x · (a − ajuste)/100 (com desvio de 90°).
    fn canto_1(c: &ConjuntoModelado) -> [f64; 3] {
        let raio = raio_eixo_cm(c.bitola, c.aco, c.uso).expect("raio");
        let ajuste = ajuste_cota_cm(FRAC_PI_2, raio, c.bitola.diametro_cm());
        let s = (c.receita.cotas_cm[0] - ajuste) / 100.0;
        let mut p = c.origem_m;
        for (v, e) in p.iter_mut().zip(c.eixo_x.iter()) {
            *v += s * e;
        }
        p
    }

    #[test]
    fn sem_mudanca_deixa_registro_barras_e_janela_iguais() {
        let casos = [
            conjunto(Aco::CA50, Bitola::D10, Receita::reta(300.0), 1, 0.0),
            conjunto(Aco::CA50, Bitola::D10, Receita::l(120.0, 80.0), 1, 0.0),
            conjunto(Aco::CA60, Bitola::D12_5, u(30.0, 200.0, 30.0), 4, 12.0),
            conjunto(
                Aco::CA50,
                Bitola::D10,
                Receita {
                    cotas_cm: vec![300.0, 200.0],
                    desvios_rad: vec![37f64.to_radians()],
                    gancho_inicio: None,
                    gancho_fim: None,
                },
                1,
                0.0,
            ),
        ];
        for novo in casos {
            let (mut host, dados) = fixture(novo);
            let antes_registro = ler_registro(&host).expect("registro");
            let antes_barras = barras(&host, dados.id);
            let antes_janela = dados_atuais(&host);
            let campos = dados.campos.clone();
            editar_com(&mut host, &dados, &campos).expect("edição sem mudança");
            assert_eq!(ler_registro(&host).expect("registro"), antes_registro);
            assert_eq!(barras(&host, dados.id), antes_barras);
            assert_eq!(dados_atuais(&host), antes_janela);
        }
    }

    #[test]
    fn u_a_40_recua_a_ponta_inicial_e_o_1o_canto_fica_parado() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D12_5,
            u(30.0, 200.0, 30.0),
            1,
            0.0,
        ));
        let antes = atual(&host);
        let campos = com(&dados.campos, &[(barra::ID_A, texto("40"))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        assert!(perto(depois.receita.cotas_cm[0], 40.0));
        assert!(
            perto3(depois.origem_m, [0.9, 2.0, 0.0]),
            "{:?}",
            depois.origem_m
        );
        assert!(perto3(canto_1(&antes), canto_1(&depois)));
        assert_eq!(depois.receita.desvios_rad, antes.receita.desvios_rad);
    }

    #[test]
    fn u_b_210_deixa_o_1o_canto_e_o_1o_lado_parados() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D12_5,
            u(30.0, 200.0, 30.0),
            1,
            0.0,
        ));
        let antes = atual(&host);
        let campos = com(&dados.campos, &[(barra::ID_B, texto("210"))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        assert!(perto(depois.receita.cotas_cm[1], 210.0));
        assert!(perto3(depois.origem_m, antes.origem_m));
        assert!(perto3(canto_1(&antes), canto_1(&depois)));
    }

    #[test]
    fn u_inclinado_com_desvios_negativos_desloca_a_origem_pelo_eixo() {
        let mut novo = conjunto(Aco::CA50, Bitola::D10, u(30.0, 200.0, 30.0), 1, 0.0);
        novo.receita.desvios_rad = vec![-FRAC_PI_2, -FRAC_PI_2];
        novo.eixo_x = [0.6, 0.0, 0.8];
        novo.eixo_y = [0.0, 1.0, 0.0];
        let (mut host, dados) = fixture(novo);
        let antes = atual(&host);
        let campos = com(&dados.campos, &[(barra::ID_A, texto("40"))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        let esperado = [
            antes.origem_m[0] - 0.06,
            antes.origem_m[1],
            antes.origem_m[2] - 0.08,
        ];
        assert!(perto3(depois.origem_m, esperado), "{:?}", depois.origem_m);
        assert!(perto3(canto_1(&antes), canto_1(&depois)));
    }

    #[test]
    fn bitola_troca_a_bitola_e_mantem_as_barras() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            1,
            0.0,
        ));
        let campos = com(&dados.campos, &[(barra::ID_BITOLA, indice(4))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        assert_eq!(depois.bitola, Bitola::D12_5);
        assert_eq!(barras(&host, dados.id).len(), 1);
    }

    #[test]
    fn aco_troca_o_aco_do_conjunto() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            1,
            0.0,
        ));
        let campos = com(&dados.campos, &[(barra::ID_ACO, indice(1))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        assert_eq!(atual(&host).aco, Aco::CA60);
    }

    #[test]
    fn espacamento_mudado_com_quantidade_igual_vale_o_espacamento() {
        // 5 barras a cada 10 cm; a janela traz espaçamento 20 e a quantidade de antes (5).
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            5,
            10.0,
        ));
        let campos = com(&dados.campos, &[(barra::ID_ESPACAMENTO, texto("20"))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        assert!(depois.distribuicao.n < 5, "{:?}", depois.distribuicao);
        assert!(depois.distribuicao.passo_cm <= 20.0 + TOL);
    }

    #[test]
    fn quantidade_mudada_vale_a_quantidade() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            5,
            10.0,
        ));
        let campos = com(&dados.campos, &[(barra::ID_QUANTIDADE, texto("3"))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        assert_eq!(atual(&host).distribuicao.n, 3);
    }

    #[test]
    fn peca_esvaziada_deixa_uma_barra_so() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            5,
            10.0,
        ));
        let campos = com(&dados.campos, &[(barra::ID_PECA, texto(""))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        assert_eq!(atual(&host).distribuicao.n, 1);
        assert_eq!(barras(&host, dados.id).len(), 1);
    }

    #[test]
    fn livre_vira_u_com_cotas_da_janela_e_canto_de_90() {
        let novo = conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita {
                cotas_cm: vec![300.0, 200.0],
                desvios_rad: vec![37f64.to_radians()],
                gancho_inicio: None,
                gancho_fim: None,
            },
            1,
            0.0,
        );
        let (mut host, dados) = fixture(novo);
        let campos = com(
            &dados.campos,
            &[
                (barra::ID_FORMATO, indice(2)),
                (barra::ID_A, texto("30")),
                (barra::ID_B, texto("200")),
                (barra::ID_C, texto("30")),
            ],
        );
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        assert_eq!(depois.receita.cotas_cm, vec![30.0, 200.0, 30.0]);
        assert_eq!(depois.receita.desvios_rad.len(), 2);
        assert!(
            depois
                .receita
                .desvios_rad
                .iter()
                .all(|d| perto(*d, FRAC_PI_2))
        );
    }

    #[test]
    fn u_vira_livre_e_mantem_cotas_e_desvios_do_registro() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            u(30.0, 200.0, 30.0),
            1,
            0.0,
        ));
        let antes = atual(&host);
        let campos = com(&dados.campos, &[(barra::ID_FORMATO, indice(4))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        assert_eq!(depois.receita, antes.receita);
    }

    #[test]
    fn u_vira_l_e_a_cota_c_some() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            u(30.0, 200.0, 30.0),
            1,
            0.0,
        ));
        let campos = com(&dados.campos, &[(barra::ID_FORMATO, indice(1))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        assert_eq!(depois.receita.cotas_cm, vec![30.0, 200.0]);
        assert_eq!(depois.receita.desvios_rad.len(), 1);
    }

    #[test]
    fn reta_vira_l_nao_desloca_a_origem_so_com_canto_depois() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            1,
            0.0,
        ));
        let antes = atual(&host);
        let campos = com(
            &dados.campos,
            &[
                (barra::ID_FORMATO, indice(1)),
                (barra::ID_A, texto("120")),
                (barra::ID_B, texto("200")),
            ],
        );
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        assert_eq!(depois.receita.desvios_rad.len(), 1);
        assert!(perto(depois.receita.cotas_cm[0], 120.0));
        assert!(
            perto3(depois.origem_m, antes.origem_m),
            "{:?} != {:?}",
            depois.origem_m,
            antes.origem_m
        );
    }

    #[test]
    fn gancho_posto_e_tirado() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            1,
            0.0,
        ));
        let campos = com(&dados.campos, &[(barra::ID_GANCHO_INICIO, indice(1))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let posto = atual(&host).receita.gancho_inicio.expect("gancho");
        assert!(perto(posto.desvio_rad.abs(), FRAC_PI_2));
        let dados = dados_atuais(&host);
        let tirado = com(&dados.campos, &[(barra::ID_GANCHO_INICIO, indice(0))]);
        editar_com(&mut host, &dados, &tirado).expect("editar");
        assert!(atual(&host).receita.gancho_inicio.is_none());
    }

    #[test]
    fn gancho_com_troca_de_bitola_refaz_a_ponta() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            1,
            0.0,
        ));
        let com_gancho = com(&dados.campos, &[(barra::ID_GANCHO_INICIO, indice(1))]);
        editar_com(&mut host, &dados, &com_gancho).expect("editar");
        let dados = dados_atuais(&host);
        let troca = com(&dados.campos, &[(barra::ID_BITOLA, indice(4))]);
        editar_com(&mut host, &dados, &troca).expect("editar");
        let depois = atual(&host);
        let ponta = depois.receita.gancho_inicio.expect("gancho").ponta_cm;
        let esperada = barra::gancho(
            barra::ANGULOS[1].expect("90"),
            Bitola::D12_5,
            UsoDobra::Barra,
        )
        .ponta_cm;
        assert!(perto(ponta, esperada));
    }

    #[test]
    fn duas_edicoes_seguidas_as_duas_valem() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D12_5,
            u(30.0, 200.0, 30.0),
            1,
            0.0,
        ));
        let antes = atual(&host);
        let primeira = com(&dados.campos, &[(barra::ID_A, texto("40"))]);
        editar_com(&mut host, &dados, &primeira).expect("primeira");
        let dados = dados_atuais(&host);
        let segunda = com(&dados.campos, &[(barra::ID_B, texto("210"))]);
        editar_com(&mut host, &dados, &segunda).expect("segunda");
        let depois = atual(&host);
        assert!(perto(depois.receita.cotas_cm[0], 40.0));
        assert!(perto(depois.receita.cotas_cm[1], 210.0));
        assert!(perto3(canto_1(&antes), canto_1(&depois)));
    }

    #[test]
    fn livre_com_gancho_da_erro_e_nada_muda() {
        let novo = conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita {
                cotas_cm: vec![300.0, 200.0],
                desvios_rad: vec![37f64.to_radians()],
                gancho_inicio: None,
                gancho_fim: None,
            },
            1,
            0.0,
        );
        let (mut host, dados) = fixture(novo);
        let antes = ler_registro(&host).expect("registro");
        let campos = com(&dados.campos, &[(barra::ID_GANCHO_INICIO, indice(1))]);
        assert_eq!(
            editar_com(&mut host, &dados, &campos),
            Err("TRS_CONJUNTOEDITAR: o formato Livre não usa gancho".to_owned())
        );
        assert_eq!(ler_registro(&host).expect("registro"), antes);
    }

    #[test]
    fn recusa_de_criar_nao_troca_o_registro() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            1,
            0.0,
        ));
        let antes = ler_registro(&host).expect("registro");
        host.recusa_entidades = true;
        let campos = com(&dados.campos, &[(barra::ID_A, texto("400"))]);
        assert!(editar_com(&mut host, &dados, &campos).is_err());
        assert_eq!(ler_registro(&host).expect("registro"), antes);
    }
    #[test]
    fn peca_trocada_refaz_a_distribuicao_pela_janela() {
        // 5 barras a cada 10 cm numa peça de 41 cm; a peça passa a 1 m e o espaçamento (10) fica: mais barras.
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            5,
            10.0,
        ));
        let campos = com(&dados.campos, &[(barra::ID_PECA, texto("1"))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        assert!(
            atual(&host).distribuicao.n > 5,
            "{:?}",
            atual(&host).distribuicao
        );
    }

    #[test]
    fn recusa_de_apagar_nao_troca_o_registro() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            1,
            0.0,
        ));
        let antes = ler_registro(&host).expect("registro");
        host.falha_remocao = true;
        let campos = com(&dados.campos, &[(barra::ID_A, texto("400"))]);
        let erro = editar_com(&mut host, &dados, &campos).expect_err("recusa");
        assert!(erro.contains("recusou apagar"), "{erro}");
        assert_eq!(ler_registro(&host).expect("registro"), antes);
    }
    #[test]
    fn livre_negativo_vira_u_com_o_sinal_do_registro() {
        // Livre com canto de -37°: o U que o usuário escolhe sai com os cantos de -90° (o sinal do 1º desvio).
        let mut novo = conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita {
                cotas_cm: vec![300.0, 200.0],
                desvios_rad: vec![-37f64.to_radians()],
                gancho_inicio: None,
                gancho_fim: None,
            },
            1,
            0.0,
        );
        novo.receita.desvios_rad = vec![-37f64.to_radians()];
        let (mut host, dados) = fixture(novo);
        let campos = com(
            &dados.campos,
            &[
                (barra::ID_FORMATO, indice(2)),
                (barra::ID_A, texto("30")),
                (barra::ID_B, texto("200")),
                (barra::ID_C, texto("30")),
            ],
        );
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        assert_eq!(depois.receita.desvios_rad.len(), 2);
        assert!(
            depois
                .receita
                .desvios_rad
                .iter()
                .all(|d| perto(*d, -FRAC_PI_2))
        );
    }

    #[test]
    fn formato_da_janela_ignora_ganchos_e_indice_do_gancho_pelo_angulo() {
        let g = |angulo: AnguloGancho| barra::gancho(angulo, Bitola::D10, UsoDobra::Barra);
        let mut reta = Receita::reta(300.0);
        reta.gancho_inicio = Some(g(AnguloGancho::G90));
        assert_eq!(formato_da_janela(&reta), "Reta");
        assert_eq!(formato_da_janela(&Receita::u(30.0, 200.0, 30.0)), "U");
        assert_eq!(formato_da_janela(&Receita::l(30.0, 200.0)), "L");
        let estribo = Receita::estribo(30.0, 20.0, g(AnguloGancho::G135));
        assert_eq!(formato_da_janela(&estribo), "Estribo");
        let livre = Receita {
            cotas_cm: vec![300.0, 200.0],
            desvios_rad: vec![37f64.to_radians()],
            gancho_inicio: None,
            gancho_fim: None,
        };
        assert_eq!(formato_da_janela(&livre), "Livre");
        assert_eq!(indice_do_gancho(None), 0);
        assert_eq!(indice_do_gancho(Some(g(AnguloGancho::G90))), 1);
        assert_eq!(indice_do_gancho(Some(g(AnguloGancho::G135))), 2);
        assert_eq!(indice_do_gancho(Some(g(AnguloGancho::G180))), 3);
        let mut cinco = g(AnguloGancho::G90);
        cinco.desvio_rad = -cinco.desvio_rad;
        assert_eq!(
            indice_do_gancho(Some(cinco)),
            1,
            "o sinal do gancho não conta"
        );
    }

    /// Estribo Ø8 de 30 × 20 com ganchos de 135°, a partir de um U convertido de sinal dado.
    fn estribo(sinal: f64) -> (FakeHost, DadosJanela) {
        let mut novo = conjunto(Aco::CA50, Bitola::D8, u(30.0, 60.0, 30.0), 3, 15.0);
        novo.receita.desvios_rad = vec![sinal * FRAC_PI_2; 2];
        let (mut host, dados) = fixture(novo);
        let campos = com(
            &dados.campos,
            &[
                (barra::ID_FORMATO, indice(3)),
                (barra::ID_GANCHO_INICIO, indice(2)),
            ],
        );
        editar_com(&mut host, &dados, &campos).expect("vira estribo");
        let dados = dados_atuais(&host);
        (host, dados)
    }

    #[test]
    fn u_negativo_vira_estribo_com_todos_os_desvios_e_ganchos_do_mesmo_sinal() {
        let (mut host, dados) = estribo(-1.0);
        let c = atual(&host);
        assert_eq!(c.uso, UsoDobra::Estribo, "o uso muda com o formato");
        assert_eq!(c.receita.cotas_cm, vec![30.0, 60.0, 30.0, 60.0]);
        assert_eq!(c.receita.desvios_rad, vec![-FRAC_PI_2; 3]);
        for gancho in [c.receita.gancho_inicio, c.receita.gancho_fim] {
            assert!(gancho.is_some_and(|g| g.desvio_rad < 0.0), "{gancho:?}");
        }
        assert_eq!(dados.campos[3].1, indice(3), "a janela mostra Estribo");
        // Só o gancho do início muda: vale para as duas pontas, com o sinal do conjunto.
        let campos = com(&dados.campos, &[(barra::ID_GANCHO_INICIO, indice(1))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let c = atual(&host);
        for gancho in [c.receita.gancho_inicio, c.receita.gancho_fim] {
            assert!(
                gancho.is_some_and(|g| perto(g.desvio_rad, -FRAC_PI_2)),
                "{gancho:?}"
            );
        }
    }

    #[test]
    fn no_estribo_a_e_b_mudam_nos_dois_lados_e_o_1o_canto_fica() {
        let (mut host, dados) = estribo(1.0);
        let antes = atual(&host);
        let campos = com(
            &dados.campos,
            &[(barra::ID_A, texto("40")), (barra::ID_B, texto("70"))],
        );
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        assert_eq!(depois.receita.cotas_cm, vec![40.0, 70.0, 40.0, 70.0]);
        assert!(perto3(canto_1(&antes), canto_1(&depois)));
    }

    #[test]
    fn cota_que_a_janela_arredonda_segue_exata_quando_outra_muda() {
        // 29,994 aparece como «29,99»: mudar só o b, ou só o formato, não troca o a pelo arredondado.
        let novo = || conjunto(Aco::CA50, Bitola::D10, u(29.994, 199.996, 40.004), 1, 0.0);
        let (mut host, dados) = fixture(novo());
        let campos = com(&dados.campos, &[(barra::ID_B, texto("210"))]);
        editar_com(&mut host, &dados, &campos).expect("b");
        assert_eq!(atual(&host).receita.cotas_cm, vec![29.994, 210.0, 40.004]);
        let campos = com(&dados_atuais(&host).campos, &[(barra::ID_C, texto("50"))]);
        let dados = dados_atuais(&host);
        editar_com(&mut host, &dados, &campos).expect("c");
        assert_eq!(atual(&host).receita.cotas_cm, vec![29.994, 210.0, 50.0]);
        let (mut host, dados) = fixture(novo());
        let campos = com(&dados.campos, &[(barra::ID_FORMATO, indice(1))]);
        editar_com(&mut host, &dados, &campos).expect("L");
        assert_eq!(atual(&host).receita.cotas_cm, vec![29.994, 199.996]);
    }

    #[test]
    fn distribuicao_nova_mantem_o_inicio_e_guarda_o_cobrimento() {
        let mut novo = conjunto(Aco::CA50, Bitola::D10, Receita::reta(300.0), 5, 10.0);
        novo.distribuicao.inicio_cm = 4.0;
        let (mut host, dados) = fixture(novo);
        let campos = com(&dados.campos, &[(barra::ID_COBRIMENTO, texto("2,5"))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let depois = atual(&host);
        // Vão de 40 cm menos 2 × 2,5 = 35 cm: 4 vãos de 8,75 cm (espaçamento máximo de 10 cm).
        assert_eq!(depois.distribuicao.n, 5);
        assert!(perto(depois.distribuicao.passo_cm, 8.75));
        assert!(perto(depois.distribuicao.inicio_cm, 4.0));
        assert!(perto(depois.cobrimento_cm, 2.5));
        // No Livre a conta das cotas não roda: o cobrimento é conferido na distribuição.
        let negativo = com(
            &dados.campos,
            &[
                (barra::ID_FORMATO, indice(4)),
                (barra::ID_COBRIMENTO, texto("-1")),
            ],
        );
        let antes = ler_registro(&host).expect("registro");
        assert!(
            editar_com(&mut host, &dados, &negativo)
                .is_err_and(|e| e.contains("não pode ser negativo"))
        );
        assert_eq!(ler_registro(&host).expect("registro"), antes);
    }

    #[test]
    fn modo_ou_plano_trocado_e_erro_e_nada_muda() {
        let reta = || conjunto(Aco::CA50, Bitola::D10, Receita::reta(300.0), 1, 0.0);
        for par in [
            (barra::ID_MODO, indice(0)),
            (barra::ID_PLANO, indice(1)),
            (barra::ID_COTA_REF, texto("5")),
        ] {
            let (mut host, dados) = fixture(reta());
            let antes = ler_registro(&host).expect("registro");
            let campos = com(&dados.campos, std::slice::from_ref(&par));
            let erro = editar_com(&mut host, &dados, &campos).expect_err("lançamento trocado");
            assert!(erro.contains("não se troca na edição"), "{par:?}: {erro}");
            assert_eq!(ler_registro(&host).expect("registro"), antes);
        }
    }

    #[test]
    fn livre_com_gancho_so_no_fim_tambem_da_erro() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            u(30.0, 200.0, 30.0),
            1,
            0.0,
        ));
        let campos = com(
            &dados.campos,
            &[
                (barra::ID_FORMATO, indice(4)),
                (barra::ID_GANCHO_FIM, indice(1)),
            ],
        );
        assert!(
            editar_com(&mut host, &dados, &campos)
                .is_err_and(|e| e.contains("o formato Livre não usa gancho"))
        );
    }

    #[test]
    fn nome_da_peca_digitado_fica_na_janela() {
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            1,
            0.0,
        ));
        let campos = com(
            &dados.campos,
            &[(conjunto_janela::ID_NOME_PECA, texto("Viga V1"))],
        );
        editar_com(&mut host, &dados, &campos).expect("editar");
        assert_eq!(
            campo(&dados_atuais(&host).campos, conjunto_janela::ID_NOME_PECA),
            Some(&texto("Viga V1"))
        );
    }

    #[test]
    fn quatro_lados_retos_sem_gancho_e_livre_e_nao_estribo() {
        let mut receita = Receita::estribo(
            30.0,
            20.0,
            barra::gancho(AnguloGancho::G135, Bitola::D8, UsoDobra::Estribo),
        );
        receita.gancho_inicio = None;
        receita.gancho_fim = None;
        assert_eq!(formato_da_janela(&receita), "Livre");
    }

    #[test]
    fn a_mesma_medida_com_outra_escrita_nao_muda_nada() {
        // N1 do SFQ: 45 × 14,849545… cm; a janela mostra «14,8495», e o teto de `distribuir` daria 46 barras.
        let passo = 653.38 / 44.0;
        let mut novo = conjunto(
            Aco::CA50,
            Bitola::D8,
            Receita::l(200.404, 200.396),
            45,
            passo,
        );
        novo.distribuicao.passo_cm = passo;
        let (mut host, dados) = fixture(novo);
        let antes = (ler_registro(&host).expect("registro"), dados_atuais(&host));
        for (id, outra) in [
            (barra::ID_ESPACAMENTO, "14.84950"),
            (barra::ID_COBRIMENTO, "0,0"),
            (barra::ID_PECA, " 6.541800"),
            (barra::ID_QUANTIDADE, " 45 "),
            (barra::ID_QUANTIDADE, ""),
            (barra::ID_A, "200.40"),
        ] {
            let campos = com(&dados.campos, &[(id, texto(outra))]);
            editar_com(&mut host, &dados, &campos).expect(id);
            let depois = (ler_registro(&host).expect("registro"), dados_atuais(&host));
            assert_eq!(depois, antes, "{id} = «{outra}»");
        }
    }

    #[test]
    fn espacamento_novo_usa_a_peca_exata_e_nao_a_da_janela() {
        // Vão de 24,69135 cm (a janela arredonda a peça para cima): a cada 2,469135 cm são 11 barras, e não 12.
        let reta = Receita::reta(300.0);
        let (mut host, dados) = fixture(conjunto(Aco::CA50, Bitola::D12_5, reta, 3, 12.345_675));
        let campos = com(&dados.campos, &[(barra::ID_ESPACAMENTO, texto("2,469135"))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        assert_eq!(atual(&host).distribuicao.n, 11);
    }

    #[test]
    fn quantidade_apagada_vale_o_espacamento() {
        let reta = |n, passo| conjunto(Aco::CA50, Bitola::D12_5, Receita::reta(300.0), n, passo);
        let (mut host, dados) = fixture(reta(5, 15.0));
        let campos = com(
            &dados.campos,
            &[
                (barra::ID_QUANTIDADE, texto("")),
                (barra::ID_ESPACAMENTO, texto("10")),
            ],
        );
        editar_com(&mut host, &dados, &campos).expect("editar");
        let d = atual(&host).distribuicao;
        assert_eq!(d.n, 7);
        assert!(perto(d.passo_cm, 10.0));
        // Uma barra só, com quantidade e sem peça: não dá para distribuir.
        let (mut host, dados) = fixture(reta(1, 0.0));
        let campos = com(&dados.campos, &[(barra::ID_QUANTIDADE, texto("5"))]);
        let erro = editar_com(&mut host, &dados, &campos).expect_err("sem peça");
        assert!(erro.contains("pede o comprimento da peça"), "{erro}");
    }

    #[test]
    fn peca_digitada_com_a_bitola_vale_para_a_bitola_nova() {
        // Ø10 vira Ø12,5 numa peça de 1,2125 m: 120 cm de vão, 9 barras a cada 15 cm.
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            5,
            15.0,
        ));
        let campos = com(
            &dados.campos,
            &[
                (barra::ID_BITOLA, indice(4)),
                (barra::ID_PECA, texto("1,2125")),
            ],
        );
        editar_com(&mut host, &dados, &campos).expect("editar");
        let d = atual(&host).distribuicao;
        assert_eq!(d.n, 9);
        assert!(perto(d.passo_cm, 15.0));
    }

    #[test]
    fn estribo_sem_gancho_da_erro_com_o_nome_do_comando() {
        let (mut host, dados) = estribo(1.0);
        let antes = ler_registro(&host).expect("registro");
        let campos = com(&dados.campos, &[(barra::ID_GANCHO_INICIO, indice(0))]);
        let erro = editar_com(&mut host, &dados, &campos).expect_err("sem gancho");
        assert!(
            erro.starts_with("TRS_CONJUNTOEDITAR: estribo pede gancho"),
            "{erro}"
        );
        assert_eq!(ler_registro(&host).expect("registro"), antes);
    }
    #[test]
    fn b_e_c_com_outra_escrita_ficam_as_exatas() {
        // A janela mostra «200,40» para 200,396 cm: «200.4» é o mesmo número, e a cota fica a exata do registro.
        let receita = Receita::u(30.0, 200.396, 45.604);
        let (mut host, dados) = fixture(conjunto(Aco::CA50, Bitola::D10, receita, 3, 15.0));
        let antes = ler_registro(&host).expect("registro");
        for (id, outra) in [(barra::ID_B, "200.4"), (barra::ID_C, " 45.6 ")] {
            let campos = com(&dados.campos, &[(id, texto(outra))]);
            editar_com(&mut host, &dados, &campos).expect(id);
            assert_eq!(ler_registro(&host).expect("registro"), antes, "{id}");
        }
    }

    #[test]
    fn campo_vazio_com_espacos_nao_e_mudanca() {
        // Uma barra só: peça e quantidade vazias. Espaços no lugar do vazio não refazem a distribuição, que zeraria o
        // cobrimento do registro.
        let mut novo = conjunto(Aco::CA50, Bitola::D10, Receita::reta(300.0), 1, 0.0);
        novo.cobrimento_cm = 2.5;
        let (mut host, dados) = fixture(novo);
        let antes = ler_registro(&host).expect("registro");
        let campos = com(
            &dados.campos,
            &[
                (barra::ID_PECA, texto("  ")),
                (barra::ID_QUANTIDADE, texto(" ")),
            ],
        );
        editar_com(&mut host, &dados, &campos).expect("editar");
        assert_eq!(ler_registro(&host).expect("registro"), antes);
    }

    #[test]
    fn uma_barra_com_peca_distribui_pelo_espacamento_ou_pela_quantidade() {
        // Ø10 numa peça de 61 cm: 60 cm de vão. A cada 15 cm (o padrão da janela) são 5; com quantidade 4, a cada 20.
        let uma = || conjunto(Aco::CA50, Bitola::D10, Receita::reta(300.0), 1, 0.0);
        for (quantidade, n, passo) in [("", 5, 15.0), ("4", 4, 20.0)] {
            let (mut host, dados) = fixture(uma());
            let campos = com(
                &dados.campos,
                &[
                    (barra::ID_PECA, texto("0,61")),
                    (barra::ID_QUANTIDADE, texto(quantidade)),
                ],
            );
            editar_com(&mut host, &dados, &campos).expect("editar");
            let d = atual(&host).distribuicao;
            assert_eq!(d.n, n, "«{quantidade}»");
            assert!(perto(d.passo_cm, passo), "{}", d.passo_cm);
        }
    }

    #[test]
    fn bitola_e_espacamento_juntos_mantem_o_vao_dos_eixos() {
        // 5 barras a cada 15 cm: 60 cm entre a 1ª e a última. Ø10 vira Ø20 a cada 10 cm: 7 barras, com o mesmo vão.
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            5,
            15.0,
        ));
        let campos = com(
            &dados.campos,
            &[
                (barra::ID_BITOLA, indice(6)),
                (barra::ID_ESPACAMENTO, texto("10")),
            ],
        );
        editar_com(&mut host, &dados, &campos).expect("editar");
        assert_eq!(atual(&host).bitola, Bitola::D20);
        let d = atual(&host).distribuicao;
        assert_eq!(d.n, 7);
        assert!(perto(d.passo_cm, 10.0), "{}", d.passo_cm);
    }

    #[test]
    fn peca_nova_usa_o_espacamento_exato_e_nao_o_da_janela() {
        // 45 barras a cada 14,849545… cm (a janela mostra «14,8495»). Na peça de vão dobrado são 89, e não 90.
        let passo = 653.38 / 44.0;
        let reta = Receita::reta(300.0);
        let (mut host, dados) = fixture(conjunto(Aco::CA50, Bitola::D8, reta, 45, passo));
        let campos = com(&dados.campos, &[(barra::ID_PECA, texto("13,0756"))]);
        editar_com(&mut host, &dados, &campos).expect("editar");
        let d = atual(&host).distribuicao;
        assert_eq!(d.n, 89);
        assert!(perto(d.passo_cm, passo), "{}", d.passo_cm);
    }

    #[test]
    fn espacamento_e_quantidade_zero_dizem_o_campo() {
        let livre = Receita {
            cotas_cm: vec![100.0, 80.0],
            desvios_rad: vec![37.0_f64.to_radians()],
            gancho_inicio: None,
            gancho_fim: None,
        };
        for receita in [Receita::reta(300.0), livre] {
            let (mut host, dados) = fixture(conjunto(Aco::CA50, Bitola::D10, receita, 5, 15.0));
            let antes = ler_registro(&host).expect("registro");
            for (id, nome) in [
                (barra::ID_ESPACAMENTO, "\"Espaçamento máximo\" deve ser"),
                (barra::ID_QUANTIDADE, "\"Quantidade\" deve ser"),
            ] {
                let campos = com(&dados.campos, &[(id, texto("0"))]);
                let erro = editar_com(&mut host, &dados, &campos).expect_err(id);
                assert!(erro.contains(nome), "{erro}");
                assert_eq!(ler_registro(&host).expect("registro"), antes);
            }
        }
    }
    #[test]
    fn espacamento_apagado_vale_a_quantidade_da_janela() {
        // 5 barras a cada 15 cm. Peça de 1,21 m (120 cm de vão) sem espaçamento: as mesmas 5, a cada 30.
        let (mut host, dados) = fixture(conjunto(
            Aco::CA50,
            Bitola::D10,
            Receita::reta(300.0),
            5,
            15.0,
        ));
        let campos = com(
            &dados.campos,
            &[
                (barra::ID_PECA, texto("1,21")),
                (barra::ID_ESPACAMENTO, texto("")),
            ],
        );
        editar_com(&mut host, &dados, &campos).expect("editar");
        let d = atual(&host).distribuicao;
        assert_eq!(d.n, 5);
        assert!(perto(d.passo_cm, 30.0), "{}", d.passo_cm);
        // Os dois apagados: falta o espaçamento.
        let campos = com(&campos, &[(barra::ID_QUANTIDADE, texto(""))]);
        let erro = editar_com(&mut host, &dados, &campos).expect_err("sem os dois");
        assert!(erro.contains("Espaçamento máximo"), "{erro}");
    }
}

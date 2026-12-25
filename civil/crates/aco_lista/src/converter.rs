//! Conversão de posições do Revit em conjuntos modelados (Parte C1 do converter).
//!
//! A lista do Revit guarda só o eixo 3D de cada barra. [`converter_posicao`] acha, para uma
//! posição, os conjuntos modelados equivalentes: receita (cotas e desvios), pose (origem e eixos)
//! e distribuição de cada trecho regular. Não mexe em barra nenhuma: quem troca é
//! [`RegistroConjuntos::adotar`](crate::conjunto::RegistroConjuntos::adotar) e
//! [`tirar_convertidos`], que usa a [`MarcaConvertida`] para não dobrar o aço no reimporte.
//!
//! Segue `prototipo/converter.py` do diretor, função por função. A conta é em cm, com a origem
//! e o eixo 3D em metros; ângulos em radianos. Tolerâncias vêm de [`civil_base::tol`].

use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};
use std::fmt;

use aco_catalogo::formato::{self, ErroFormato, Receita, UsoDobra};
use civil_base::tol;

use crate::conjunto::{ErroConjunto, NovoConjunto, c_unt_do_comprimento};
use crate::corte::dividir_eixos;
use crate::croqui;
use crate::encosto::{Distribuicao, MAX_BARRAS_CONJUNTO};
use crate::ifc::PASSO_ARCO_RAD;
use crate::{Aco, Bitola, ListaDeFerros, PosicaoLista};

/// Ponto ou vetor 3D como `[x, y, z]`.
type P3 = [f64; 3];
/// Ponto ou vetor 2D como `[x, y]`.
type P2 = [f64; 2];
/// Barra de um conjunto: pontos do eixo.
type Barra = Vec<P3>;

/// Fator de metro para centímetro (a subtração da origem vem antes).
const CM_POR_M: f64 = 100.0;
/// Fator de centímetro para metro, na volta da origem.
const M_POR_CM: f64 = 0.01;
/// Centésimos por unidade, para o arredondamento de cotas (cm) e de desvios (grau).
const CENTESIMOS: f64 = 100.0;
/// Centésimos de grau de um ângulo de 90° (9000 = 90,00°), a régua do arredondamento.
const NOVENTA_GRAUS_CENTESIMOS: i64 = 9000;
/// Múltiplo do ruído abaixo do qual as barras estão no mesmo lugar, ou o passo é nulo.
const FATOR_RUIDO_MINIMO: f64 = 10.0;
/// Componente vertical acima disto troca a referência da normal de barra única (fator geométrico).
const LIMIAR_EIXO_Z: f64 = 0.7;
/// Iterações do ajuste rígido (Gauss-Newton), como no protótipo.
const ITERACOES_AJUSTE: usize = 6;

/// Motivo de uma posição do Revit não virar conjunto modelado.
///
/// [`fmt::Display`] é curto e em português, para caber em «N5: motivo».
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NaoConverte {
    /// Posição avulsa (incluída à mão, sem barras do Revit).
    Avulsa,
    /// Posição ajustada pelo projetista (`VAR.`), ou com algum `*_modelo` preenchido.
    Ajustada,
    /// Posição sem eixo legível.
    SemEixo,
    /// `quantidade` da lista diferente do número de eixos.
    QuantidadeDiferente {
        /// Quantidade de barras da lista.
        lista: u32,
        /// Número de eixos (barras) gravados.
        eixos: usize,
    },
    /// Barras de um conjunto com número de pontos ou forma diferentes.
    BarrasDiferentes,
    /// Barras que não estão num plano.
    NaoPlana,
    /// Eixo que não é reta por partes (curva, ou trecho que o croqui não lê).
    Curva,
    /// Barras no mesmo lugar: não há distribuição que as ordene.
    MesmoLugar,
    /// Arco com número de pontos diferente do desenho do formato.
    ArcoDiferente,
    /// Desvio máximo, em cm, de uma barra refeita pelo modelo, acima da tolerância.
    Desvio(f64),
    /// Erro do motor de formatos (raio, trecho curto, combinação sem pino).
    Formato(ErroFormato),
    /// Valor inválido: coordenada não finita, barra com menos de dois pontos, trecho com mais barras
    /// que o teto, ou direção sem vetor unitário.
    ValorInvalido,
}

impl fmt::Display for NaoConverte {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Avulsa => f.write_str("posição avulsa"),
            Self::Ajustada => f.write_str("tem ajuste VAR."),
            Self::SemEixo => f.write_str("sem eixo legível"),
            Self::QuantidadeDiferente { lista, eixos } => {
                write!(f, "quantidade {lista} e {eixos} barras no eixo")
            }
            Self::BarrasDiferentes => f.write_str("barras diferentes no conjunto"),
            Self::NaoPlana => f.write_str("a barra não é plana"),
            Self::Curva => f.write_str("a barra é curva"),
            Self::MesmoLugar => f.write_str("barras no mesmo lugar"),
            Self::ArcoDiferente => f.write_str("desenho do arco diferente"),
            Self::Desvio(cm) => {
                let texto = format!("{cm:.2}").replace('.', ",");
                write!(f, "desvio de {texto} cm")
            }
            Self::Formato(e) => write!(f, "{e}"),
            Self::ValorInvalido => f.write_str("valor inválido"),
        }
    }
}

impl std::error::Error for NaoConverte {}

/// Um trecho convertido: conjunto `origem` do Revit, no grupo `grupo` da posição, com o maior
/// desvio medido (`desvio_cm`).
#[derive(Debug, Clone, PartialEq)]
pub struct ConjuntoConvertido {
    /// Grupo de barras de mesma receita dentro da posição (0, 1, …).
    pub grupo: usize,
    /// Índice do conjunto do Revit na posição (o de `dividir_eixos`).
    pub origem: usize,
    /// Dados do conjunto modelado: receita, pose e distribuição.
    pub novo: NovoConjunto,
    /// Maior desvio, em cm, entre as barras do trecho e as barras refeitas.
    pub desvio_cm: f64,
    /// Comprimento unitário do conjunto modelado, em cm inteiros (o de [`crate::conjunto::ConjuntoModelado::c_unt_cm`]).
    pub c_unt_cm: u32,
}

/// Converte uma posição do Revit em conjuntos modelados (Parte C1, P1).
///
/// Recusas antes da conta, nesta ordem: avulsa; `ajustada` ou algum `*_modelo` preenchido; sem
/// eixos; `quantidade` diferente do número de eixos; barra com menos de dois pontos ou coordenada
/// não finita. Depois, a conta do protótipo para cada raio candidato (o de barra e, se for diferente,
/// o de estribo). Uso sem pino é pulado. Vale o primeiro raio em que a posição inteira converte; se
/// nenhum serve, o erro é o do primeiro raio tentado. O erro de pino só sai se nenhum raio foi tentado.
///
/// # Errors
/// Os motivos de [`NaoConverte`]. A posição é tudo ou nada: um conjunto que falha recusa a posição.
pub fn converter_posicao(p: &PosicaoLista) -> Result<Vec<ConjuntoConvertido>, NaoConverte> {
    if p.avulsa {
        return Err(NaoConverte::Avulsa);
    }
    if p.ajustada
        || p.quant_modelo.is_some()
        || p.c_unt_modelo_cm.is_some()
        || p.bitola_modelo.is_some()
    {
        return Err(NaoConverte::Ajustada);
    }
    if p.eixos.is_empty() {
        return Err(NaoConverte::SemEixo);
    }
    let n_eixos = p.eixos.len();
    if usize::try_from(p.quantidade).ok() != Some(n_eixos) {
        return Err(NaoConverte::QuantidadeDiferente {
            lista: p.quantidade,
            eixos: n_eixos,
        });
    }
    if !p.eixos.iter().all(|barra| barra_utilizavel(barra)) {
        return Err(NaoConverte::ValorInvalido);
    }
    let partes = dividir_eixos(&p.eixos, &p.conjuntos);
    let origem_m = partes
        .first()
        .and_then(|barras| barras.first())
        .and_then(|barra| barra.first())
        .copied()
        .ok_or(NaoConverte::ValorInvalido)?;

    // Erro do 1º raio tentado; o de pino (uso sem pino na norma) só vale se nenhum raio foi tentado.
    let mut primeiro_erro: Option<NaoConverte> = None;
    let mut sem_pino: Option<NaoConverte> = None;
    let mut candidatos: Vec<(UsoDobra, f64)> = Vec::new();
    for uso in [UsoDobra::Barra, UsoDobra::Estribo] {
        match formato::raio_eixo_cm(p.bitola, p.aco, uso) {
            Ok(raio) => {
                let repetido = candidatos
                    .iter()
                    .any(|(_, outro)| tol::igual_comprimento(*outro, raio));
                if !repetido {
                    candidatos.push((uso, raio));
                }
            }
            Err(e) => {
                sem_pino.get_or_insert(NaoConverte::Formato(e));
            }
        }
    }
    for (uso, raio) in candidatos {
        match tentar(p, &partes, origem_m, uso, raio) {
            Ok(saida) => return Ok(saida),
            Err(e) => {
                primeiro_erro.get_or_insert(e);
            }
        }
    }
    Err(primeiro_erro
        .or(sem_pino)
        .unwrap_or(NaoConverte::ValorInvalido))
}

/// Barra utilizável: pelo menos dois pontos e todas as coordenadas finitas.
fn barra_utilizavel(barra: &[P3]) -> bool {
    barra.len() >= 2 && barra.iter().all(|p| p.iter().all(|c| c.is_finite()))
}

/// Conjunto do Revit lido em cm, relativo à origem da posição, com a forma do 1º lado e a normal.
#[derive(Debug, Clone)]
struct Conj {
    /// Índice do conjunto do Revit na posição.
    origem: usize,
    /// Barras em cm, na ordem do Revit.
    barras: Vec<Barra>,
    /// Centro (média dos pontos) de cada barra.
    centros: Vec<P3>,
    /// Barra média: a forma sem o centro.
    media: Vec<P3>,
    /// Comprimentos dos trechos retos do eixo.
    retos: Vec<f64>,
    /// Desvios com sinal, em rad (um a menos que os retos).
    desvios: Vec<f64>,
    /// Direção unitária do 1º lado.
    direcao: P3,
    /// Normal do plano da barra, se a barra não é reta.
    normal: Option<P3>,
    /// Cotas externas, em cm, da conta (vazias até `tentar` preenchê-las).
    cotas: Vec<f64>,
}

/// Forma da barra média: retos, desvios, direção do 1º lado e normal.
type Forma = (Vec<f64>, Vec<f64>, P3, Option<P3>);

/// Um trecho regular: origem, eixos do plano, passo, nº de barras e desvio medido.
#[derive(Debug, Clone, Copy)]
struct Trecho {
    /// Origem da 1ª barra do trecho, em cm a partir da origem da posição.
    o: P3,
    /// Eixo x do plano, unitário.
    x: P3,
    /// Eixo y do plano, unitário e ortogonal a `x`.
    y: P3,
    /// Passo entre barras, em cm (zero com uma barra só).
    passo: f64,
    /// Número de barras do trecho.
    n: usize,
    /// Maior desvio entre as barras do trecho e as refeitas, em cm.
    dev: f64,
}

/// Tenta a posição inteira com um uso e um raio (`tentar` do protótipo).
fn tentar(
    p: &PosicaoLista,
    partes: &[Vec<Barra>],
    origem_m: P3,
    uso: UsoDobra,
    r: f64,
) -> Result<Vec<ConjuntoConvertido>, NaoConverte> {
    let d = p.bitola.diametro_cm();
    let mut cs: Vec<Conj> = Vec::with_capacity(partes.len());
    for (origem, barras) in partes.iter().enumerate() {
        cs.push(ler_conj(origem, barras, origem_m, d)?);
    }

    let mut grupos: Vec<Vec<Conj>> = Vec::new();
    for mut c in cs {
        c.cotas = cotas_de_retos(&c.retos, &c.desvios, r, d);
        let mut indice = grupos
            .iter()
            .position(|g| g.first().is_some_and(|q| bate(&c, q)));
        if indice.is_none() && c.cotas.len() > 1 {
            let mut invertido = invertida(&c, d)?;
            invertido.cotas = cotas_de_retos(&invertido.retos, &invertido.desvios, r, d);
            if let Some(k) = grupos
                .iter()
                .position(|g| g.first().is_some_and(|q| bate(&invertido, q)))
            {
                indice = Some(k);
                c = invertido;
            }
        }
        match indice.and_then(|k| grupos.get_mut(k)) {
            Some(grupo) => grupo.push(c),
            None => grupos.push(vec![c]),
        }
    }

    let mut saida = Vec::new();
    for (ig, q) in grupos.iter().enumerate() {
        let Some(primeiro) = q.first() else {
            continue;
        };
        let pesos: Vec<usize> = q.iter().map(|c| c.barras.len()).collect();
        let total: usize = pesos.iter().sum();
        let mut cotas = Vec::with_capacity(primeiro.cotas.len());
        for i in 0..primeiro.cotas.len() {
            cotas.push(arredonda_cm(media_ponderada(
                q,
                &pesos,
                total,
                |c| &c.cotas,
                i,
            )?));
        }
        let mut desvios = Vec::with_capacity(primeiro.desvios.len());
        for i in 0..primeiro.desvios.len() {
            desvios.push(arredonda_grau(media_ponderada(
                q,
                &pesos,
                total,
                |c| &c.desvios,
                i,
            )?));
        }
        let pontos = modelo(&cotas, &desvios, r, d)?;
        for c in q {
            for t in posar(c, &pontos)? {
                let novo = novo_conjunto(p, uso, &cotas, &desvios, origem_m, &t)?;
                let c_unt_cm = c_unt_do_novo(&novo)?;
                saida.push(ConjuntoConvertido {
                    grupo: ig,
                    origem: c.origem,
                    novo,
                    desvio_cm: t.dev,
                    c_unt_cm,
                });
            }
        }
    }
    Ok(saida)
}

/// Média de `campo(c)[i]` no grupo, ponderada pelo nº de barras de cada conjunto.
fn media_ponderada(
    q: &[Conj],
    pesos: &[usize],
    total: usize,
    campo: impl Fn(&Conj) -> &Vec<f64>,
    i: usize,
) -> Result<f64, NaoConverte> {
    let mut soma_pesada = 0.0;
    for (c, peso) in q.iter().zip(pesos) {
        let valor = campo(c).get(i).copied().ok_or(NaoConverte::ValorInvalido)?;
        soma_pesada += valor * usize_f64(*peso);
    }
    Ok(soma_pesada / usize_f64(total))
}

/// Monta o conjunto modelado de um trecho: origem em metros e eixos do plano.
fn novo_conjunto(
    p: &PosicaoLista,
    uso: UsoDobra,
    cotas: &[f64],
    desvios: &[f64],
    origem_m: P3,
    t: &Trecho,
) -> Result<NovoConjunto, NaoConverte> {
    let n = u32::try_from(t.n).map_err(|_| NaoConverte::ValorInvalido)?;
    if n > MAX_BARRAS_CONJUNTO || n == 0 {
        return Err(NaoConverte::ValorInvalido);
    }
    let origem = soma(origem_m, escala(M_POR_CM, t.o));
    Ok(NovoConjunto {
        aco: p.aco,
        bitola: p.bitola,
        uso,
        receita: Receita {
            cotas_cm: cotas.to_vec(),
            desvios_rad: desvios.to_vec(),
            gancho_inicio: None,
            gancho_fim: None,
        },
        origem_m: origem,
        eixo_x: t.x,
        eixo_y: t.y,
        distribuicao: Distribuicao {
            inicio_cm: 0.0,
            passo_cm: t.passo,
            n,
        },
        cobrimento_cm: 0.0,
    })
}

/// Comprimento unitário que o conjunto modelado de `novo` terá (a conta de `ConjuntoModelado::c_unt_cm`:
/// eixo com o raio do uso, arredondado ao cm).
fn c_unt_do_novo(novo: &NovoConjunto) -> Result<u32, NaoConverte> {
    let raio =
        formato::raio_eixo_cm(novo.bitola, novo.aco, novo.uso).map_err(NaoConverte::Formato)?;
    let eixo = formato::eixo_plano(&novo.receita, raio, novo.bitola.diametro_cm())
        .map_err(NaoConverte::Formato)?;
    Ok(c_unt_do_comprimento(eixo.comprimento_cm))
}

/// Lê um conjunto do Revit: barras em cm relativas à origem, barra média, centros e forma.
fn ler_conj(origem: usize, barras_m: &[Barra], origem_m: P3, d: f64) -> Result<Conj, NaoConverte> {
    let barras: Vec<Barra> = barras_m
        .iter()
        .map(|barra| {
            barra
                .iter()
                .map(|p| escala(CM_POR_M, sub(*p, origem_m)))
                .collect()
        })
        .collect();
    let (media, centros) = media_das_barras(&barras)?;
    let (retos, desvios, direcao, normal) = forma(&media, d)?;
    Ok(Conj {
        origem,
        barras,
        centros,
        media,
        retos,
        desvios,
        direcao,
        normal,
        cotas: Vec::new(),
    })
}

/// Barra média e centros de um conjunto. Barras com número de pontos diferente, ou com forma que
/// se afasta da média em mais de `FORMA_CONVERSAO_CM` (componente a componente), são recusadas.
fn media_das_barras(barras: &[Barra]) -> Result<(Vec<P3>, Vec<P3>), NaoConverte> {
    let n = barras.first().map_or(0, Vec::len);
    if barras.iter().any(|barra| barra.len() != n) {
        return Err(NaoConverte::BarrasDiferentes);
    }
    let centros: Vec<P3> = barras.iter().map(|barra| media_pontos(barra)).collect();
    let mut media = vec![[0.0_f64; 3]; n];
    for (barra, centro) in barras.iter().zip(&centros) {
        for (acc, p) in media.iter_mut().zip(barra) {
            *acc = soma(*acc, sub(*p, *centro));
        }
    }
    let k = usize_f64(barras.len());
    for acc in &mut media {
        *acc = escala(1.0 / k, *acc);
    }
    for (barra, centro) in barras.iter().zip(&centros) {
        for (f, m) in barra.iter().zip(&media) {
            let diferenca = sub(sub(*f, *centro), *m);
            if diferenca.iter().any(|c| c.abs() > tol::FORMA_CONVERSAO_CM) {
                return Err(NaoConverte::BarrasDiferentes);
            }
        }
    }
    Ok((media, centros))
}

/// Forma da barra média: retos, desvios com sinal, direção do 1º lado e normal (`forma` do protótipo).
///
/// O plano sai do candidato de menor afastamento máximo; o 1º desvio sai sempre positivo; desvio
/// perto de múltiplo de 45° vai para ele com a folga de ruído do protótipo.
fn forma(m: &[P3], d: f64) -> Result<Forma, NaoConverte> {
    let retas = croqui::retas(m, d).map_err(|_| NaoConverte::Curva)?;
    let mut u: Vec<P3> = Vec::with_capacity(retas.len());
    let mut comprimentos: Vec<f64> = Vec::with_capacity(retas.len());
    for reta in &retas {
        let s = sub(ponto(m, reta.i1)?, ponto(m, reta.i0)?);
        comprimentos.push(norma(s));
        u.push(unitario(s)?);
    }
    let primeira = *u.first().ok_or(NaoConverte::Curva)?;
    if retas.len() == 1 {
        return Ok((comprimentos, Vec::new(), primeira, None));
    }

    // Para cada dobra: direção do lado de antes, do lado de depois e o vão entre os dois.
    let mut dobras: Vec<(P3, P3, P3)> = Vec::with_capacity(retas.len() - 1);
    for (par_r, par_u) in retas.windows(2).zip(u.windows(2)) {
        if let ([ri, rn], [ui, un]) = (par_r, par_u) {
            let vao = sub(ponto(m, rn.i0)?, ponto(m, ri.i1)?);
            dobras.push((*ui, *un, vao));
        }
    }
    let lados: Vec<P3> = dobras.iter().map(|(ui, _, vao)| cross(*ui, *vao)).collect();

    // Candidatos a plano, na ordem do protótipo (empate vai para o primeiro).
    let mut candidatos: Vec<P3> = lados.clone();
    candidatos.extend(dobras.iter().map(|(_, un, vao)| cross(*un, *vao)));
    for (i, ui) in u.iter().enumerate() {
        for uj in u.iter().skip(i + 1) {
            candidatos.push(cross(*ui, *uj));
        }
    }
    let p0 = ponto(m, 0)?;
    let mut melhor: (f64, Option<P3>) = (f64::INFINITY, None);
    for v in &candidatos {
        let modulo = norma(*v);
        if modulo <= tol::COMPRIMENTO {
            continue;
        }
        let unitario_v = escala(1.0 / modulo, *v);
        let afastamento = m
            .iter()
            .map(|p| dot(sub(*p, p0), unitario_v).abs())
            .fold(0.0_f64, f64::max);
        if afastamento < melhor.0 {
            melhor = (afastamento, Some(unitario_v));
        }
    }
    if melhor.0 > tol::DESVIO_CONVERSAO_CM {
        return Err(NaoConverte::NaoPlana);
    }
    let plano = melhor.1.ok_or(NaoConverte::NaoPlana)?;
    let lado0 = *lados.first().ok_or(NaoConverte::ValorInvalido)?;
    let normal = if dot(plano, lado0) < 0.0 {
        escala(-1.0, plano)
    } else {
        plano
    };

    let mut desvios = Vec::with_capacity(dobras.len());
    for (i, ((ui, un, _), lado)) in dobras.iter().zip(&lados).enumerate() {
        let (Some(c_i), Some(c_n)) = (comprimentos.get(i), comprimentos.get(i + 1)) else {
            return Err(NaoConverte::ValorInvalido);
        };
        let mut t = ang(*ui, *un);
        let folga = tol::RUIDO_CONVERSAO_CM * (1.0 / c_i + 1.0 / c_n);
        let q = (t / FRAC_PI_4).round() * FRAC_PI_4;
        if q > 0.0 && (t - q).abs() <= folga {
            t = q;
        }
        desvios.push(if dot(*lado, normal) > 0.0 { t } else { -t });
    }
    Ok((comprimentos, desvios, primeira, Some(normal)))
}

/// Polilinha 2D do modelo do formato, com arcos de 10° (`modelo` do protótipo).
fn modelo(cotas: &[f64], desvios: &[f64], r: f64, d: f64) -> Result<Vec<P2>, NaoConverte> {
    let receita = Receita {
        cotas_cm: cotas.to_vec(),
        desvios_rad: desvios.to_vec(),
        gancho_inicio: None,
        gancho_fim: None,
    };
    let eixo = formato::eixo_plano(&receita, r, d).map_err(NaoConverte::Formato)?;
    let pontos = eixo
        .polilinha(PASSO_ARCO_RAD)
        .map_err(NaoConverte::Formato)?;
    Ok(pontos.into_iter().map(|p| [p.x, p.y]).collect())
}

/// Desvio arredondado a centésimos de grau, em rad: `math.radians(round(graus, 2))`. Um desvio que
/// arredonda para 90° vira `FRAC_PI_2` exato (a `formato()` lê centésimos de grau).
fn arredonda_grau(rad: f64) -> f64 {
    let centesimos = (rad.to_degrees() * CENTESIMOS).round();
    let inteiro = centesimos as i64;
    if inteiro == NOVENTA_GRAUS_CENTESIMOS {
        FRAC_PI_2
    } else if inteiro == -NOVENTA_GRAUS_CENTESIMOS {
        -FRAC_PI_2
    } else {
        (centesimos / CENTESIMOS).to_radians()
    }
}

/// Cota arredondada a 0,01 cm: `round(x, 2)`.
fn arredonda_cm(cm: f64) -> f64 {
    (cm * CENTESIMOS).round() / CENTESIMOS
}

/// `true` se as duas formas são do mesmo grupo: cotas a até `FORMA_CONVERSAO_CM`, desvios a até
/// `ANGULO_CONVERSAO` (`bate` do protótipo).
fn bate(a: &Conj, b: &Conj) -> bool {
    a.cotas.len() == b.cotas.len()
        && a.desvios.len() == b.desvios.len()
        && a.cotas
            .iter()
            .zip(&b.cotas)
            .all(|(x, y)| (x - y).abs() <= tol::FORMA_CONVERSAO_CM)
        && a.desvios
            .iter()
            .zip(&b.desvios)
            .all(|(x, y)| (x - y).abs() <= tol::ANGULO_CONVERSAO.to_radians())
}

/// Conjunto com a ordem das barras invertida (`inverter` do protótipo): a forma é recalculada e o
/// centro de cada barra fica o mesmo.
fn invertida(c: &Conj, d: f64) -> Result<Conj, NaoConverte> {
    let barras: Vec<Barra> = c
        .barras
        .iter()
        .map(|barra| barra.iter().rev().copied().collect())
        .collect();
    let media: Vec<P3> = c.media.iter().rev().copied().collect();
    let (retos, desvios, direcao, normal) = forma(&media, d)?;
    Ok(Conj {
        origem: c.origem,
        barras,
        centros: c.centros.clone(),
        media,
        retos,
        desvios,
        direcao,
        normal,
        cotas: Vec::new(),
    })
}

/// Cotas externas a partir dos retos e dos desvios (`cotas_de_retos` do protótipo).
fn cotas_de_retos(retos: &[f64], desvios: &[f64], r: f64, d: f64) -> Vec<f64> {
    retos
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let esquerda = if i > 0 { desvios.get(i - 1) } else { None };
            let direita = desvios.get(i);
            let aj = |t: &f64| formato::ajuste_cota_cm(*t, r, d);
            *s + esquerda.map_or(0.0, aj) + direita.map_or(0.0, aj)
        })
        .collect()
}

/// Posiciona o modelo sobre as barras do conjunto: ordem, trechos de passo regular, ajuste rígido e
/// desvio final (`posar` do protótipo).
fn posar(c: &Conj, pontos: &[P2]) -> Result<Vec<Trecho>, NaoConverte> {
    let x = c.direcao;
    let c0 = ponto(&c.centros, 0)?;
    let w = match c.normal {
        Some(normal) => normal,
        None if c.barras.len() > 1 => {
            let mut maior = (f64::NEG_INFINITY, 0_usize);
            for (i, ci) in c.centros.iter().enumerate() {
                let distancia = norma(sub(*ci, c0));
                if distancia > maior.0 {
                    maior = (distancia, i);
                }
            }
            let vetor = sub(ponto(&c.centros, maior.1)?, c0);
            let vetor = sub(vetor, escala(dot(vetor, x), x));
            if norma(vetor) < FATOR_RUIDO_MINIMO * tol::RUIDO_CONVERSAO_CM {
                return Err(NaoConverte::MesmoLugar);
            }
            unitario(vetor)?
        }
        None => fallback_w(x)?,
    };
    let y = cross(w, x);

    // Ordem pela posição ao longo de `w`, estável (empate fica na ordem do Revit).
    let mut pares: Vec<(f64, usize)> = c
        .centros
        .iter()
        .map(|ci| dot(sub(*ci, c0), w))
        .zip(0..)
        .collect();
    pares.sort_by(|a, b| a.0.total_cmp(&b.0));
    let q: Vec<f64> = pares.iter().map(|(valor, _)| *valor).collect();
    let barras: Vec<&Barra> = pares.iter().filter_map(|(_, k)| c.barras.get(*k)).collect();
    let mut saida = Vec::new();
    if barras.first().map_or(0, |b| b.len()) != pontos.len() {
        return Err(NaoConverte::ArcoDiferente);
    }
    for (i, j) in cortar(&q)? {
        let trecho: &[&Barra] = barras.get(i..=j).ok_or(NaoConverte::ValorInvalido)?;
        let m = trecho.len();
        let passo = if m > 1 {
            (at_f(&q, j)? - at_f(&q, i)?) / usize_f64(m - 1)
        } else {
            0.0
        };
        if m > 1 && passo < FATOR_RUIDO_MINIMO * tol::RUIDO_CONVERSAO_CM {
            return Err(NaoConverte::MesmoLugar);
        }
        let primeira = trecho.first().ok_or(NaoConverte::ValorInvalido)?;
        let medio = media_2d(pontos);
        let o_inicial = sub(media_pontos(primeira), combina(medio[0], x, medio[1], y));
        let (o, x2, y2, passo_aj) = ajustar(pontos, trecho, o_inicial, x, y, passo)?;
        let passo_final = if m > 1 {
            arredonda_cm(passo_aj * usize_f64(m - 1)) / usize_f64(m - 1)
        } else {
            passo_aj
        };
        let w2 = cross(x2, y2);
        let mut dev = 0.0_f64;
        for (k, barra) in trecho.iter().enumerate() {
            let deslocamento = escala(usize_f64(k) * passo_final, w2);
            for (p, real) in pontos.iter().zip(barra.iter()) {
                let g = soma(modelo_em(o, *p, x2, y2), deslocamento);
                dev = dev.max(norma(sub(g, *real)));
            }
        }
        if dev > tol::DESVIO_CONVERSAO_CM {
            return Err(NaoConverte::Desvio(dev));
        }
        saida.push(Trecho {
            o,
            x: x2,
            y: y2,
            passo: passo_final,
            n: m,
            dev,
        });
    }
    Ok(saida)
}

/// Trechos de passo regular de uma sequência ordenada (`cortar` do protótipo). Cada trecho é um
/// par `(início, fim)` de índices, com o fim incluído.
fn cortar(q: &[f64]) -> Result<Vec<(usize, usize)>, NaoConverte> {
    let n = q.len();
    let mut saida = Vec::new();
    let mut i = 0;
    while i < n {
        let inicio = at_f(q, i)?;
        let mut lo = f64::NEG_INFINITY;
        let mut hi = f64::INFINITY;
        let mut j = i;
        while j + 1 < n {
            let k = usize_f64(j + 1 - i);
            let x = at_f(q, j + 1)? - inicio;
            let a = (x - tol::PASSO_CONVERSAO_CM) / k;
            let b = (x + tol::PASSO_CONVERSAO_CM) / k;
            if lo.max(a) > hi.min(b) {
                break;
            }
            lo = lo.max(a);
            hi = hi.min(b);
            j += 1;
        }
        saida.push((i, j));
        i = j + 1;
    }
    Ok(saida)
}

/// Ajuste rígido por mínimos quadrados (Gauss-Newton, 6 voltas) das barras do modelo às reais:
/// origem, giro e passo. O sistema 3×3 sai por Cramer, com a matriz e o termo divididos pelo traço.
fn ajustar(
    pontos: &[P2],
    barras: &[&Barra],
    o0: P3,
    x0: P3,
    y0: P3,
    passo0: f64,
) -> Result<(P3, P3, P3, f64), NaoConverte> {
    let n = barras.len();
    let ks: Vec<f64> = (0..n).map(usize_f64).collect();
    let k_medio = media_escalares(&ks);
    let k0: Vec<f64> = ks.iter().map(|k| k - k_medio).collect();
    let (mut o, mut x, mut y, mut passo) = (o0, x0, y0, passo0);
    for _ in 0..ITERACOES_AJUSTE {
        let w = cross(x, y);
        let mut amostras: Vec<(P3, P3)> = Vec::with_capacity(n * pontos.len());
        for (k, barra) in barras.iter().enumerate() {
            let deslocamento = escala(usize_f64(k) * passo, w);
            for (p, real) in pontos.iter().zip(barra.iter()) {
                let g = soma(modelo_em(o, *p, x, y), deslocamento);
                amostras.push((g, sub(*real, g)));
            }
        }
        let quantos = usize_f64(amostras.len());
        let c = escala(
            1.0 / quantos,
            amostras.iter().fold([0.0; 3], |acc, (g, _)| soma(acc, *g)),
        );
        let e = escala(
            1.0 / quantos,
            amostras
                .iter()
                .fold([0.0; 3], |acc, (_, ex)| soma(acc, *ex)),
        );
        let mut mat_r = [[0.0_f64; 3]; 3];
        let mut soma_r2 = 0.0_f64;
        let mut termo = [0.0_f64; 3];
        for (g, ex) in &amostras {
            let r = sub(*g, c);
            let erro = sub(*ex, e);
            soma_r2 += dot(r, r);
            mat_r = mat_soma(mat_r, produto_externo(r));
            termo = soma(termo, cross(r, erro));
        }
        let sistema = mat_soma(mat_escala(soma_r2, identidade()), mat_escala(-1.0, mat_r));
        let traco_1 = traco(sistema);
        let regularizado = mat_soma(
            sistema,
            mat_escala(tol::REGULARIZACAO_AJUSTE_CONVERSAO * traco_1, identidade()),
        );
        let traco_2 = traco(regularizado);
        let om = cramer(
            mat_escala(1.0 / traco_2, regularizado),
            escala(1.0 / traco_2, termo),
        )
        .ok_or(NaoConverte::ValorInvalido)?;

        let dco = sub(o, c);
        o = soma(soma(soma(c, dco), cross(om, dco)), e);
        x = unitario(soma(x, cross(om, x)))?;
        y = soma(y, cross(om, y));
        y = unitario(sub(y, escala(dot(y, x), x)))?;

        if n > 1 {
            let w = cross(x, y);
            let mut a_k: Vec<f64> = Vec::with_capacity(n);
            for barra in barras {
                let soma_barra: f64 = pontos
                    .iter()
                    .zip(barra.iter())
                    .map(|(p, real)| dot(sub(*real, modelo_em(o, *p, x, y)), w))
                    .sum();
                a_k.push(soma_barra / usize_f64(pontos.len()));
            }
            let a_medio = media_escalares(&a_k);
            let numerador: f64 = a_k.iter().zip(&k0).map(|(a, k)| a * k).sum();
            let denominador: f64 = k0.iter().map(|k| k * k).sum();
            passo = numerador / denominador;
            o = soma(o, escala(a_medio - passo * k_medio, w));
        }
    }
    Ok((o, x, y, passo))
}

// ---------------------------------------------------------------------------------------------
// Álgebra pequena em `[f64; 3]` e matrizes `[[f64; 3]; 3]`
// ---------------------------------------------------------------------------------------------

/// Soma de dois vetores.
fn soma(p: P3, q: P3) -> P3 {
    let [a, b, c] = p;
    let [d, e, f] = q;
    [a + d, b + e, c + f]
}

/// Diferença de dois vetores, `p − q`.
fn sub(p: P3, q: P3) -> P3 {
    let [a, b, c] = p;
    let [d, e, f] = q;
    [a - d, b - e, c - f]
}

/// Vetor multiplicado por `k`.
fn escala(k: f64, p: P3) -> P3 {
    let [a, b, c] = p;
    [k * a, k * b, k * c]
}

/// `a·p + b·q`.
fn combina(a: f64, p: P3, b: f64, q: P3) -> P3 {
    soma(escala(a, p), escala(b, q))
}

/// Produto escalar.
fn dot(p: P3, q: P3) -> f64 {
    let [a, b, c] = p;
    let [d, e, f] = q;
    a * d + b * e + c * f
}

/// Produto vetorial.
fn cross(p: P3, q: P3) -> P3 {
    let [a, b, c] = p;
    let [d, e, f] = q;
    [b * f - c * e, c * d - a * f, a * e - b * d]
}

/// Módulo do vetor.
fn norma(p: P3) -> f64 {
    dot(p, p).sqrt()
}

/// Vetor unitário; zero (ou quase) não tem direção.
fn unitario(p: P3) -> Result<P3, NaoConverte> {
    let modulo = norma(p);
    if modulo > tol::COMPRIMENTO {
        Ok(escala(1.0 / modulo, p))
    } else {
        Err(NaoConverte::ValorInvalido)
    }
}

/// Ângulo entre dois vetores, em rad, com `atan2(|a × b|, a·b)`.
fn ang(a: P3, b: P3) -> f64 {
    norma(cross(a, b)).atan2(dot(a, b))
}

/// Ponto do modelo no plano 3D: `o + p0·x + p1·y`.
fn modelo_em(o: P3, p: P2, x: P3, y: P3) -> P3 {
    let [p0, p1] = p;
    soma(o, combina(p0, x, p1, y))
}

/// Média dos pontos de uma barra (centro).
fn media_pontos(barra: &[P3]) -> P3 {
    let total = barra.iter().fold([0.0; 3], |acc, p| soma(acc, *p));
    escala(1.0 / usize_f64(barra.len()), total)
}

/// Média dos pontos 2D, como `[x, y]`.
fn media_2d(pontos: &[P2]) -> P2 {
    let total = pontos
        .iter()
        .fold([0.0_f64; 2], |[ax, ay], [px, py]| [ax + px, ay + py]);
    let k = 1.0 / usize_f64(pontos.len());
    [total[0] * k, total[1] * k]
}

/// Média de uma lista de escalares (zero se vazia).
fn media_escalares(valores: &[f64]) -> f64 {
    if valores.is_empty() {
        return 0.0;
    }
    valores.iter().sum::<f64>() / usize_f64(valores.len())
}

/// Conversão de contagem para `f64`, sem perda para os tamanhos desta conta.
fn usize_f64(n: usize) -> f64 {
    n as f64
}

/// Elemento `i` de um vetor de vetores, ou `ValorInvalido` se não existe.
fn ponto(v: &[P3], i: usize) -> Result<P3, NaoConverte> {
    v.get(i).copied().ok_or(NaoConverte::ValorInvalido)
}

/// Escalar `i` de um vetor, ou `ValorInvalido` se não existe.
fn at_f(v: &[f64], i: usize) -> Result<f64, NaoConverte> {
    v.get(i).copied().ok_or(NaoConverte::ValorInvalido)
}

/// Normal de uma barra reta única: Z do mundo (ou X, se a barra é quase vertical), ortogonalizado.
fn fallback_w(u: P3) -> Result<P3, NaoConverte> {
    let [_, _, uz] = u;
    let a = if uz.abs() < LIMIAR_EIXO_Z {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    unitario(sub(a, escala(dot(a, u), u)))
}

/// Matriz identidade 3×3.
fn identidade() -> [[f64; 3]; 3] {
    let mut m = [[0.0_f64; 3]; 3];
    for (i, linha) in m.iter_mut().enumerate() {
        if let Some(cel) = linha.get_mut(i) {
            *cel = 1.0;
        }
    }
    m
}

/// Matriz `r rᵀ`.
fn produto_externo(r: P3) -> [[f64; 3]; 3] {
    let mut m = [[0.0_f64; 3]; 3];
    for (linha, ri) in m.iter_mut().zip(r.iter()) {
        for (cel, rj) in linha.iter_mut().zip(r.iter()) {
            *cel = ri * rj;
        }
    }
    m
}

/// Soma de duas matrizes 3×3.
fn mat_soma(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut m = [[0.0_f64; 3]; 3];
    for ((linha, la), lb) in m.iter_mut().zip(a.iter()).zip(b.iter()) {
        for ((cel, ca), cb) in linha.iter_mut().zip(la.iter()).zip(lb.iter()) {
            *cel = ca + cb;
        }
    }
    m
}

/// Matriz 3×3 multiplicada por `k`.
fn mat_escala(k: f64, a: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut m = [[0.0_f64; 3]; 3];
    for (linha, la) in m.iter_mut().zip(a.iter()) {
        for (cel, ca) in linha.iter_mut().zip(la.iter()) {
            *cel = k * ca;
        }
    }
    m
}

/// Traço da matriz 3×3.
fn traco(a: [[f64; 3]; 3]) -> f64 {
    a.iter()
        .enumerate()
        .map(|(i, linha)| linha.get(i).copied().unwrap_or(0.0))
        .sum()
}

/// Sistema 3×3 por Cramer. `None` se o resultado não é finito (matriz singular).
fn cramer(a: [[f64; 3]; 3], b: P3) -> Option<P3> {
    let [[a00, a01, a02], [a10, a11, a12], [a20, a21, a22]] = a;
    let [b0, b1, b2] = b;
    let det = a00 * (a11 * a22 - a12 * a21) - a01 * (a10 * a22 - a12 * a20)
        + a02 * (a10 * a21 - a11 * a20);
    let dx =
        b0 * (a11 * a22 - a12 * a21) - a01 * (b1 * a22 - a12 * b2) + a02 * (b1 * a21 - a11 * b2);
    let dy =
        a00 * (b1 * a22 - a12 * b2) - b0 * (a10 * a22 - a12 * a20) + a02 * (a10 * b2 - b1 * a20);
    let dz =
        a00 * (a11 * b2 - b1 * a21) - a01 * (a10 * b2 - b1 * a20) + b0 * (a10 * a21 - a11 * a20);
    let x = [dx / det, dy / det, dz / det];
    if x.iter().all(|v| v.is_finite()) {
        Some(x)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------------------------
// Marca da conversão e tirada dos convertidos (P3)
// ---------------------------------------------------------------------------------------------

/// Marca que um conjunto do Revit convertido deixa, para reimportar o IFC sem dobrar o aço.
///
/// A caixa (`caixa_m`) guarda `[x mín, y mín, z mín, x máx, y máx, z máx]` dos eixos do conjunto,
/// em metros; o centro (`centro_m`) é a média de todos os pontos; as pontas (`pontas_m`) são o 1º e o
/// último ponto da 1ª barra e da última barra. `pos` é o N do Revit na conversão; `n` é o nº de barras
/// do conjunto. Caixa, centro e pontas são coordenadas UTM absolutas.
///
/// A caixa sozinha não separa diagonais «/» e «\», nem L girado de U virado; por isso o centro, as
/// pontas e o espalhamento entram no casamento (ver [`tirar_convertidos`]).
#[derive(Debug, Clone, PartialEq)]
pub struct MarcaConvertida {
    /// Ids dos conjuntos modelados que saíram deste conjunto do Revit (não vazio).
    pub ids: Vec<u32>,
    /// N do Revit da posição na conversão.
    pub pos: u32,
    /// Categoria do aço.
    pub aco: Aco,
    /// Bitola da barra.
    pub bitola: Bitola,
    /// Comprimento unitário da posição, em cm inteiros.
    pub c_unt_cm: u32,
    /// Número de barras do conjunto do Revit.
    pub n: u32,
    /// Caixa envolvente dos eixos, em metros: `[x mín, y mín, z mín, x máx, y máx, z máx]`.
    pub caixa_m: [f64; 6],
    /// Centro do conjunto, em metros: média de todos os pontos de todas as barras.
    pub centro_m: [f64; 3],
    /// Pontas, em metros: 1º e último ponto da 1ª barra, depois 1º e último ponto da última barra (com uma
    /// barra só, os mesmos dois pontos repetidos).
    pub pontas_m: [[f64; 3]; 4],
    /// Espalhamento, em metros, por eixo: raiz da média de `(ponto − centro)²` sobre todos os pontos do
    /// conjunto. Separa o Z de abas w/2 e alma h do Z de abas h/2 e alma w, que têm a mesma caixa e centro.
    pub espalha_m: [f64; 3],
}

/// Números de um campo da marca, separados por `,`, em texto que volta igual (`f64` com a ida e volta
/// exata do `Display`).
fn juntar_numeros(valores: &[f64]) -> String {
    valores
        .iter()
        .map(f64::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Lê um campo de números separados por `,`. Número ilegível ou não finito: `LinhaInvalida`.
fn numeros_de(texto: &str) -> Result<Vec<f64>, ErroConjunto> {
    texto
        .split(',')
        .map(|t| match t.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(v),
            _ => Err(ErroConjunto::LinhaInvalida),
        })
        .collect()
}

impl MarcaConvertida {
    /// Uma linha de texto da marca: `V|ids|pos|aço|bitola_mm|c_unt|n|caixa|centro|pontas|espalha`, com `,`
    /// entre os números de cada campo (6 na caixa, 3 no centro, 12 nas pontas, 3 no espalhamento). Ida e
    /// volta exata: a leitura recupera os mesmos bits.
    pub fn para_linha(&self) -> String {
        let ids = self
            .ids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let caixa = juntar_numeros(&self.caixa_m);
        let centro = juntar_numeros(&self.centro_m);
        let pontas: Vec<f64> = self.pontas_m.iter().flatten().copied().collect();
        let pontas = juntar_numeros(&pontas);
        let espalha = juntar_numeros(&self.espalha_m);
        format!(
            "V|{ids}|{}|{}|{}|{}|{}|{caixa}|{centro}|{pontas}|{espalha}",
            self.pos,
            self.aco.nome(),
            self.bitola.diametro_mm(),
            self.c_unt_cm,
            self.n
        )
    }

    /// Lê uma linha de [`MarcaConvertida::para_linha`].
    ///
    /// # Errors
    /// `LinhaInvalida` para campo a mais ou a menos, campo ilegível, número não finito, `ids` vazio,
    /// id, `pos` ou `n` zero, ou aço e bitola que o catálogo não tem.
    pub fn de_linha(linha: &str) -> Result<Self, ErroConjunto> {
        let campos: Vec<&str> = linha.split('|').collect();
        let [
            v,
            ids,
            pos,
            aco,
            bitola,
            c_unt,
            n,
            caixa,
            centro,
            pontas,
            espalha,
        ] = campos.as_slice()
        else {
            return Err(ErroConjunto::LinhaInvalida);
        };
        if *v != "V" {
            return Err(ErroConjunto::LinhaInvalida);
        }
        let ids: Vec<u32> = ids
            .split(',')
            .map(|t| t.parse::<u32>().map_err(|_| ErroConjunto::LinhaInvalida))
            .collect::<Result<_, _>>()?;
        if ids.is_empty() || ids.contains(&0) {
            return Err(ErroConjunto::LinhaInvalida);
        }
        let pos: u32 = pos.parse().map_err(|_| ErroConjunto::LinhaInvalida)?;
        let n: u32 = n.parse().map_err(|_| ErroConjunto::LinhaInvalida)?;
        if pos == 0 || n == 0 {
            return Err(ErroConjunto::LinhaInvalida);
        }
        let aco = match *aco {
            "CA-50" => Aco::CA50,
            "CA-60" => Aco::CA60,
            _ => return Err(ErroConjunto::LinhaInvalida),
        };
        let bitola_mm: f64 = bitola.parse().map_err(|_| ErroConjunto::LinhaInvalida)?;
        let bitola = Bitola::de_mm(bitola_mm).map_err(|_| ErroConjunto::LinhaInvalida)?;
        let c_unt_cm: u32 = c_unt.parse().map_err(|_| ErroConjunto::LinhaInvalida)?;
        let caixa_m: [f64; 6] = numeros_de(caixa)?
            .try_into()
            .map_err(|_| ErroConjunto::LinhaInvalida)?;
        let centro_m: [f64; 3] = numeros_de(centro)?
            .try_into()
            .map_err(|_| ErroConjunto::LinhaInvalida)?;
        let [p0, p1, p2, p3, p4, p5, p6, p7, p8, p9, p10, p11]: [f64; 12] = numeros_de(pontas)?
            .try_into()
            .map_err(|_| ErroConjunto::LinhaInvalida)?;
        let pontas_m = [[p0, p1, p2], [p3, p4, p5], [p6, p7, p8], [p9, p10, p11]];
        let espalha_m: [f64; 3] = numeros_de(espalha)?
            .try_into()
            .map_err(|_| ErroConjunto::LinhaInvalida)?;
        Ok(Self {
            ids,
            pos,
            aco,
            bitola,
            c_unt_cm,
            n,
            caixa_m,
            centro_m,
            pontas_m,
            espalha_m,
        })
    }
}

/// Caixa envolvente dos eixos de um conjunto, em metros, como `[x mín, y mín, z mín, x máx, y máx,
/// z máx]`.
fn caixa_de(barras: &[Barra]) -> [f64; 6] {
    let mut minimo = [f64::INFINITY; 3];
    let mut maximo = [f64::NEG_INFINITY; 3];
    for [x, y, z] in barras.iter().flatten().copied() {
        let [a0, a1, a2] = minimo;
        let [b0, b1, b2] = maximo;
        minimo = [a0.min(x), a1.min(y), a2.min(z)];
        maximo = [b0.max(x), b1.max(y), b2.max(z)];
    }
    let [a0, a1, a2] = minimo;
    let [b0, b1, b2] = maximo;
    [a0, a1, a2, b0, b1, b2]
}

/// Centro (média de todos os pontos) e pontas (1º e último ponto da 1ª barra, depois da última) de um
/// conjunto, em metros. `None` sem barras ou com barra vazia. A média soma as diferenças ao 1º ponto e
/// soma-o no fim, para não perder casas em coordenada UTM.
fn centro_e_pontas(barras: &[Barra]) -> Option<(P3, [P3; 4])> {
    let primeira = barras.first()?;
    let ultima = barras.last()?;
    let origem = *primeira.first()?;
    let pontas = [
        *primeira.first()?,
        *primeira.last()?,
        *ultima.first()?,
        *ultima.last()?,
    ];
    let mut soma_dos_desvios = [0.0; 3];
    let mut pontos = 0usize;
    for p in barras.iter().flatten() {
        soma_dos_desvios = soma(soma_dos_desvios, sub(*p, origem));
        pontos += 1;
    }
    let media = escala(1.0 / usize_f64(pontos), soma_dos_desvios);
    Some((soma(origem, media), pontas))
}

/// `true` se os três números de `a` e de `b` diferem até `CAIXA_CONVERSAO_M` cada um.
fn perto_m(a: P3, b: P3) -> bool {
    a.iter()
        .zip(b.iter())
        .all(|(x, y)| (x - y).abs() <= tol::CAIXA_CONVERSAO_M)
}

/// `true` se alguma barra tem as pontas `a` e `b`, na ordem ou trocadas (a até `CAIXA_CONVERSAO_M`).
fn tem_barra_entre(barras: &[Barra], a: P3, b: P3) -> bool {
    barras
        .iter()
        .any(|barra| match (barra.first(), barra.last()) {
            (Some(i), Some(f)) => {
                (perto_m(*i, a) && perto_m(*f, b)) || (perto_m(*i, b) && perto_m(*f, a))
            }
            _ => false,
        })
}

/// Marcas de uma posição do Revit, uma por conjunto que tem ids (`ids_por_origem[k]` são os ids do
/// conjunto `k`, o índice de `dividir_eixos`). Conjunto sem ids, ou sem barras, não gera marca.
#[must_use]
pub fn marcas_da_posicao(p: &PosicaoLista, ids_por_origem: &[Vec<u32>]) -> Vec<MarcaConvertida> {
    let partes = dividir_eixos(&p.eixos, &p.conjuntos);
    partes
        .iter()
        .enumerate()
        .filter_map(|(k, barras)| {
            let ids = ids_por_origem.get(k).filter(|v| !v.is_empty())?;
            let n = u32::try_from(barras.len()).ok()?;
            let (centro_m, pontas_m) = centro_e_pontas(barras)?;
            Some(MarcaConvertida {
                ids: ids.clone(),
                pos: p.pos,
                aco: p.aco,
                bitola: p.bitola,
                c_unt_cm: p.c_unt_cm,
                n,
                caixa_m: caixa_de(barras),
                centro_m,
                pontas_m,
                espalha_m: espalha_de(barras, centro_m),
            })
        })
        .collect()
}

/// Posição que pode ter conjuntos tirados: não avulsa, com barras e `quantidade` igual ao nº de eixos.
fn elegivel(p: &PosicaoLista) -> bool {
    !p.avulsa && !p.eixos.is_empty() && usize::try_from(p.quantidade).ok() == Some(p.eixos.len())
}

/// Faixas `(início, tamanho)` das barras de cada conjunto da posição, como em `dividir_eixos`.
fn faixas(p: &PosicaoLista) -> Vec<(usize, usize)> {
    if !consistente(p) {
        return vec![(0, p.eixos.len())];
    }
    let mut saida = Vec::new();
    let mut inicio = 0;
    for &n in &p.conjuntos {
        let tamanho = usize::try_from(n).unwrap_or(0);
        if tamanho == 0 {
            continue;
        }
        saida.push((inicio, tamanho));
        inicio += tamanho;
    }
    saida
}

/// `true` se `conjuntos` soma o nº de eixos (divisão conhecida). Vazio ou não somando: a posição
/// inteira é um conjunto só.
fn consistente(p: &PosicaoLista) -> bool {
    let soma: u64 = p.conjuntos.iter().map(|&n| u64::from(n)).sum();
    !p.conjuntos.is_empty() && usize::try_from(soma).ok() == Some(p.eixos.len())
}

/// Espalhamento por eixo, em metros: raiz da média de `(ponto − centro)²` sobre todos os pontos do
/// conjunto. Sem pontos, `[0, 0, 0]`.
fn espalha_de(barras: &[Barra], centro: P3) -> [f64; 3] {
    let mut soma_quadrados = [0.0; 3];
    let mut pontos = 0usize;
    for p in barras.iter().flatten() {
        let d = sub(*p, centro);
        for (acumulado, v) in soma_quadrados.iter_mut().zip(d) {
            *acumulado += v * v;
        }
        pontos += 1;
    }
    if pontos == 0 {
        return [0.0; 3];
    }
    let n = usize_f64(pontos);
    soma_quadrados.map(|s| (s / n).sqrt())
}

/// Distância, em metros, do centro da marca ao centro do conjunto `inicio..inicio+tamanho` da posição,
/// se a marca casa com esse conjunto; `None` se não casa. Casa: aço, bitola, `c_unt_cm` e nº de barras
/// iguais; cada número da caixa, o centro e o espalhamento por eixo a até `CAIXA_CONVERSAO_M`; cada par de
/// pontas (1º e último ponto da 1ª barra, depois da última) também. As pontas valem na ordem ou trocadas,
/// em qualquer barra do conjunto: a ordem das barras e a inversão de cada uma não importam.
fn distancia_se_casa(
    marca: &MarcaConvertida,
    p: &PosicaoLista,
    inicio: usize,
    tamanho: usize,
) -> Option<f64> {
    let barras = p.eixos.get(inicio..inicio + tamanho)?;
    let (centro, _) = centro_e_pontas(barras)?;
    let caixa = caixa_de(barras);
    let [a, b, c, d] = marca.pontas_m;
    let casa = marca.aco == p.aco
        && marca.bitola == p.bitola
        && marca.c_unt_cm == p.c_unt_cm
        && usize::try_from(marca.n).ok() == Some(tamanho)
        && marca
            .caixa_m
            .iter()
            .zip(caixa.iter())
            .all(|(x, y)| (x - y).abs() <= tol::CAIXA_CONVERSAO_M)
        && perto_m(marca.centro_m, centro)
        && perto_m(marca.espalha_m, espalha_de(barras, centro))
        && tem_barra_entre(barras, a, b)
        && tem_barra_entre(barras, c, d);
    casa.then(|| norma(sub(marca.centro_m, centro)))
}

/// Tira da lista os conjuntos que casam com as marcas (P3). Um para um: cada marca casa no máximo
/// um conjunto, o livre de centro mais próximo do centro da marca (empate, o primeiro da lista). O
/// conjunto que casa sai (eixos, `conjuntos`, `quantidade`); posição sem conjunto sai da lista; o resto
/// fica igual, na mesma ordem.
///
/// Devolve a lista nova e, por marca, se ela casou.
#[must_use]
pub fn tirar_convertidos(
    lista: ListaDeFerros,
    marcas: &[MarcaConvertida],
) -> (ListaDeFerros, Vec<bool>) {
    let mut candidatos: Vec<(usize, usize, usize)> = Vec::new();
    for (pi, p) in lista.posicoes.iter().enumerate() {
        if elegivel(p) {
            for (inicio, tamanho) in faixas(p) {
                candidatos.push((pi, inicio, tamanho));
            }
        }
    }
    let mut livre = vec![true; candidatos.len()];
    let mut casou = vec![false; marcas.len()];
    for (mi, marca) in marcas.iter().enumerate() {
        // Entre os livres que casam, o de centro mais próximo da marca; empate, o primeiro da lista.
        let mut escolhido: Option<(usize, f64)> = None;
        for (k, ((pi, inicio, tamanho), disponivel)) in
            candidatos.iter().zip(livre.iter()).enumerate()
        {
            if !*disponivel {
                continue;
            }
            let Some(d) = lista
                .posicoes
                .get(*pi)
                .and_then(|p| distancia_se_casa(marca, p, *inicio, *tamanho))
            else {
                continue;
            };
            let melhora = match escolhido {
                None => true,
                Some((_, melhor)) => d < melhor,
            };
            if melhora {
                escolhido = Some((k, d));
            }
        }
        if let Some((k, _)) = escolhido {
            if let Some(l) = livre.get_mut(k) {
                *l = false;
            }
            if let Some(c) = casou.get_mut(mi) {
                *c = true;
            }
        }
    }

    let ListaDeFerros { posicoes, avisos } = lista;
    let mut novas = Vec::with_capacity(posicoes.len());
    for (pi, p) in posicoes.into_iter().enumerate() {
        let saem: BTreeSet<usize> = candidatos
            .iter()
            .zip(livre.iter())
            .filter(|((cp, _, _), disponivel)| *cp == pi && !**disponivel)
            .map(|((_, inicio, _), _)| *inicio)
            .collect();
        if saem.is_empty() {
            novas.push(p);
            continue;
        }
        let sobram: Vec<(usize, usize)> = faixas(&p)
            .into_iter()
            .filter(|(inicio, _)| !saem.contains(inicio))
            .collect();
        if sobram.is_empty() {
            continue;
        }
        let eixos: Vec<Barra> = sobram
            .iter()
            .filter_map(|(inicio, tamanho)| p.eixos.get(*inicio..*inicio + *tamanho))
            .flatten()
            .cloned()
            .collect();
        let conjuntos: Vec<u32> = if consistente(&p) {
            sobram
                .iter()
                .filter_map(|(_, tamanho)| u32::try_from(*tamanho).ok())
                .collect()
        } else {
            Vec::new()
        };
        let mut p = p;
        p.quantidade = u32::try_from(eixos.len()).unwrap_or(u32::MAX);
        p.eixos = eixos;
        p.conjuntos = conjuntos;
        novas.push(p);
    }
    (
        ListaDeFerros {
            posicoes: novas,
            avisos,
        },
        casou,
    )
}

#[cfg(test)]
mod testes {
    use std::f64::consts::FRAC_PI_2;

    use super::*;

    /// Tolerância dos testes desta conta (bem abaixo da do arquivo dourado).
    const TOL: f64 = 1e-6;

    fn perto(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// Posição de teste com aço CA-50, em metros, sem ajuste.
    fn posicao(eixos: Vec<Vec<P3>>, conjuntos: Vec<u32>, bitola: Bitola) -> PosicaoLista {
        PosicaoLista {
            pos: 5,
            aco: Aco::CA50,
            bitola,
            quantidade: u32::try_from(eixos.len()).unwrap_or(0),
            c_unt_cm: 300,
            formato: String::new(),
            parametros_cm: Vec::new(),
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos,
            conjuntos,
        }
    }

    /// Barra reta de `comprimento_m` ao longo de +x, a partir de `origem`.
    fn reta_m(origem: P3, comprimento_m: f64) -> Vec<P3> {
        vec![origem, soma(origem, [comprimento_m, 0.0, 0.0])]
    }

    /// `true` se a marca casa com o conjunto `inicio..inicio+tamanho` (ver [`distancia_se_casa`]).
    fn casa(marca: &MarcaConvertida, p: &PosicaoLista, inicio: usize, tamanho: usize) -> bool {
        distancia_se_casa(marca, p, inicio, tamanho).is_some()
    }

    /// Barra gerada pelo próprio motor de formatos (plano x–z, em metros), para ter a forma exata.
    fn barra_do_formato(receita: &Receita, bitola: Bitola, origem: P3) -> Vec<P3> {
        let raio = formato::raio_eixo_cm(bitola, Aco::CA50, UsoDobra::Barra).expect("raio");
        let eixo = formato::eixo_plano(receita, raio, bitola.diametro_cm()).expect("eixo");
        let pontos = eixo.polilinha(PASSO_ARCO_RAD).expect("polilinha");
        pontos
            .iter()
            .map(|p| {
                [
                    origem[0] + M_POR_CM * p.x,
                    origem[1],
                    origem[2] + M_POR_CM * p.y,
                ]
            })
            .collect()
    }

    #[test]
    fn display_usa_virgula_e_motivo_curto() {
        assert_eq!(NaoConverte::Desvio(0.32).to_string(), "desvio de 0,32 cm");
        assert_eq!(NaoConverte::Ajustada.to_string(), "tem ajuste VAR.");
        assert_eq!(NaoConverte::NaoPlana.to_string(), "a barra não é plana");
        assert_eq!(
            NaoConverte::QuantidadeDiferente { lista: 3, eixos: 2 }.to_string(),
            "quantidade 3 e 2 barras no eixo"
        );
    }

    #[test]
    fn recusas_antes_da_conta_seguem_a_ordem() {
        let mut p = posicao(vec![reta_m([0.0; 3], 3.0)], vec![], Bitola::D12_5);
        p.avulsa = true;
        assert_eq!(converter_posicao(&p), Err(NaoConverte::Avulsa));
        p.avulsa = false;
        p.ajustada = true;
        assert_eq!(converter_posicao(&p), Err(NaoConverte::Ajustada));
        p.ajustada = false;
        p.quant_modelo = Some(1);
        assert_eq!(converter_posicao(&p), Err(NaoConverte::Ajustada));
        let vazia = posicao(vec![], vec![], Bitola::D12_5);
        assert_eq!(converter_posicao(&vazia), Err(NaoConverte::SemEixo));
        let mut dif = posicao(vec![reta_m([0.0; 3], 3.0)], vec![], Bitola::D12_5);
        dif.quantidade = 3;
        assert_eq!(
            converter_posicao(&dif),
            Err(NaoConverte::QuantidadeDiferente { lista: 3, eixos: 1 })
        );
        let um_ponto = posicao(vec![vec![[0.0; 3]]], vec![], Bitola::D12_5);
        assert_eq!(
            converter_posicao(&um_ponto),
            Err(NaoConverte::ValorInvalido)
        );
        let nao_finita = posicao(
            vec![vec![[f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]]],
            vec![],
            Bitola::D12_5,
        );
        assert_eq!(
            converter_posicao(&nao_finita),
            Err(NaoConverte::ValorInvalido)
        );
    }

    #[test]
    fn barra_reta_vira_um_trecho_sem_desvio() {
        let origem = [650_000.0, 7_000_000.0, 300.0];
        let p = posicao(vec![reta_m(origem, 3.0)], vec![1], Bitola::D10);
        let saida = converter_posicao(&p).expect("reta converte");
        assert_eq!(saida.len(), 1);
        let t = saida.first().expect("um trecho");
        assert_eq!((t.grupo, t.origem), (0, 0));
        assert!(t.novo.receita.desvios_rad.is_empty());
        assert!(
            t.novo
                .receita
                .cotas_cm
                .first()
                .is_some_and(|c| perto(*c, 300.0, TOL))
        );
        assert_eq!(t.novo.distribuicao.n, 1);
        assert!(perto(t.novo.distribuicao.passo_cm, 0.0, TOL));
        assert!(
            t.novo
                .origem_m
                .iter()
                .zip(origem)
                .all(|(a, b)| perto(*a, b, TOL))
        );
        assert!(perto(t.novo.eixo_x[0], 1.0, TOL));
    }

    #[test]
    fn barra_em_l_recupera_cotas_e_desvio_de_90_graus() {
        let receita = Receita::l(50.0, 400.0);
        let barra = barra_do_formato(&receita, Bitola::D12_5, [1.0, 2.0, 3.0]);
        let p = posicao(vec![barra], vec![1], Bitola::D12_5);
        let saida = converter_posicao(&p).expect("L converte");
        let t = saida.first().expect("um trecho");
        let cotas = &t.novo.receita.cotas_cm;
        assert!(
            cotas.first().is_some_and(|c| perto(*c, 50.0, 0.01)),
            "cotas {cotas:?}"
        );
        assert!(
            cotas.get(1).is_some_and(|c| perto(*c, 400.0, 0.01)),
            "cotas {cotas:?}"
        );
        let desvio = t.novo.receita.desvios_rad.first().copied().unwrap_or(0.0);
        assert!(perto(desvio, FRAC_PI_2, 1e-12), "desvio {desvio}");
    }

    #[test]
    fn grupo_de_mesma_receita_e_um_so() {
        let receita = Receita::l(50.0, 400.0);
        let a = barra_do_formato(&receita, Bitola::D12_5, [0.0, 0.0, 0.0]);
        let b = barra_do_formato(&receita, Bitola::D12_5, [1.0, 0.0, 0.0]);
        let p = posicao(vec![a, b], vec![1, 1], Bitola::D12_5);
        let saida = converter_posicao(&p).expect("dois conjuntos iguais convertem");
        assert_eq!(saida.len(), 2);
        assert!(saida.iter().all(|t| t.grupo == 0));
        let origens: Vec<usize> = saida.iter().map(|t| t.origem).collect();
        assert_eq!(origens, vec![0, 1]);
        let segundo_origem = saida.get(1).map(|t| t.novo.origem_m).unwrap_or([9.0; 3]);
        assert!(
            perto(segundo_origem[0], 1.0, TOL),
            "origem da 2ª barra: {segundo_origem:?}"
        );
    }

    #[test]
    fn formas_diferentes_nao_se_juntam_num_grupo() {
        let a = barra_do_formato(&Receita::l(50.0, 400.0), Bitola::D12_5, [0.0; 3]);
        let b = barra_do_formato(&Receita::l(50.0, 300.0), Bitola::D12_5, [1.0, 0.0, 0.0]);
        let receita_89 = Receita {
            cotas_cm: vec![50.0, 400.0],
            desvios_rad: vec![89.5_f64.to_radians()],
            gancho_inicio: None,
            gancho_fim: None,
        };
        let c = barra_do_formato(&receita_89, Bitola::D12_5, [2.0, 0.0, 0.0]);
        let p = posicao(vec![a, b, c], vec![1, 1, 1], Bitola::D12_5);
        let saida = converter_posicao(&p).expect("três formas convertem");
        let grupos: Vec<usize> = saida.iter().map(|t| t.grupo).collect();
        assert_eq!(
            grupos,
            vec![0, 1, 2],
            "cota e desvio fora da tolerância separam grupos"
        );
    }

    #[test]
    fn barras_no_mesmo_lugar_e_de_tamanho_diferente_sao_recusadas() {
        let a = reta_m([0.0; 3], 3.0);
        let p = posicao(vec![a.clone(), a], vec![2], Bitola::D12_5);
        assert_eq!(converter_posicao(&p), Err(NaoConverte::MesmoLugar));
        let curta = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let longa = vec![[0.0, 0.1, 0.0], [1.0, 0.1, 0.0], [2.0, 0.1, 0.0]];
        let q = posicao(vec![curta.clone(), longa.clone()], vec![2], Bitola::D12_5);
        assert_eq!(converter_posicao(&q), Err(NaoConverte::BarrasDiferentes));
        let r = posicao(vec![longa, curta], vec![2], Bitola::D12_5);
        assert_eq!(converter_posicao(&r), Err(NaoConverte::BarrasDiferentes));
        let dobrada = vec![[0.0, 0.0, 0.0], [3.0, 0.2, 0.0], [6.0, 0.0, 0.0]];
        let reta = vec![[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [6.0, 0.0, 0.0]];
        let s = posicao(vec![reta, dobrada], vec![2], Bitola::D12_5);
        assert_eq!(
            converter_posicao(&s),
            Err(NaoConverte::BarrasDiferentes),
            "forma 2 mm fora da média"
        );
    }

    #[test]
    fn cortar_separa_passo_regular_do_irregular() {
        assert_eq!(
            cortar(&[0.0, 10.0, 20.0, 30.0]).expect("cortar"),
            vec![(0, 3)]
        );
        assert_eq!(
            cortar(&[0.0, 10.0, 25.0]).expect("cortar"),
            vec![(0, 1), (2, 2)]
        );
        assert_eq!(cortar(&[]).expect("cortar vazio"), Vec::new());
        // Intervalos que se tocam num ponto ainda são o mesmo passo (1,91 é o x exato em f64).
        assert_eq!(
            cortar(&[0.0, 1.0, 1.91]).expect("cortar tocando"),
            vec![(0, 2)]
        );
    }

    fn conj_com(cotas: Vec<f64>, desvios: Vec<f64>) -> Conj {
        Conj {
            origem: 0,
            barras: Vec::new(),
            centros: Vec::new(),
            media: Vec::new(),
            retos: Vec::new(),
            desvios,
            direcao: [1.0, 0.0, 0.0],
            normal: None,
            cotas,
        }
    }

    #[test]
    fn bate_aceita_a_tolerancia_exata_e_recusa_desvios_de_outro_tamanho() {
        let a = conj_com(vec![0.0], Vec::new());
        let igual_no_limite = conj_com(vec![tol::FORMA_CONVERSAO_CM], Vec::new());
        assert!(
            bate(&a, &igual_no_limite),
            "cota a exatamente FORMA_CONVERSAO_CM bate"
        );
        let fora = conj_com(vec![tol::FORMA_CONVERSAO_CM * 1.5], Vec::new());
        assert!(!bate(&a, &fora));
        let com_desvio = conj_com(Vec::new(), vec![0.1]);
        assert!(!bate(&conj_com(Vec::new(), Vec::new()), &com_desvio));
    }

    #[test]
    fn desvio_pequeno_nao_e_encaixado_em_zero() {
        let theta = 0.009_f64;
        let m = vec![
            [0.0, 0.0, 0.0],
            [3.0, 0.0, 0.0],
            [3.0 + 3.0 * theta.cos(), 3.0 * theta.sin(), 0.0],
        ];
        let (_, desvios, _, _) = forma(&m, Bitola::D12_5.diametro_cm()).expect("forma");
        let d = desvios.first().copied().unwrap_or(0.0);
        assert!(perto(d.abs(), theta, 1e-9), "desvio {d} perdido no encaixe");
    }

    #[test]
    fn plano_com_afastamento_exato_da_tolerancia_ainda_e_plano() {
        let m = vec![
            [0.0, 0.0, 0.0],
            [25.0, 0.1, 0.0],
            [50.0, 0.0, 0.0],
            [50.0, 0.0, 400.0],
        ];
        let r = forma(&m, Bitola::D12_5.diametro_cm());
        assert!(
            r.is_ok(),
            "afastamento igual a DESVIO_CONVERSAO_CM não é recusa"
        );
    }

    #[test]
    fn ajuste_converge_de_um_chute_com_giro_de_meio_radiano() {
        let pontos: Vec<P2> = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]];
        let o_v: P3 = [1.0, 2.0, 3.0];
        let x_v: P3 = [0.5_f64.cos(), 0.5_f64.sin(), 0.0];
        let y_v: P3 = [-0.5_f64.sin(), 0.5_f64.cos(), 0.0];
        let passo_v = 2.0;
        let w = cross(x_v, y_v);
        let barras: Vec<Barra> = (0..4_usize)
            .map(|k| {
                pontos
                    .iter()
                    .map(|p| {
                        soma(
                            modelo_em(o_v, *p, x_v, y_v),
                            escala(usize_f64(k) * passo_v, w),
                        )
                    })
                    .collect()
            })
            .collect();
        let refs: Vec<&Barra> = barras.iter().collect();
        let (o, x, y, passo) = ajustar(
            &pontos,
            &refs,
            [0.0; 3],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.0,
        )
        .expect("ajuste");
        for (obtido, esperado) in o
            .iter()
            .zip(&o_v)
            .chain(x.iter().zip(&x_v))
            .chain(y.iter().zip(&y_v))
        {
            assert!(
                perto(*obtido, *esperado, 1e-9),
                "obtido {obtido} esperado {esperado}"
            );
        }
        assert!(perto(passo, passo_v, 1e-6), "passo {passo}");
    }

    #[test]
    fn media_recusa_barras_de_comprimentos_diferentes() {
        // A longa tem o mesmo centro e o mesmo prefixo: só o tamanho diferente a recusa.
        let curta: Barra = vec![[0.0; 3], [2.0, 0.0, 0.0]];
        let longa: Barra = vec![[0.0; 3], [2.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        assert_eq!(
            media_das_barras(&[curta, longa]),
            Err(NaoConverte::BarrasDiferentes)
        );
    }

    #[test]
    fn elegivel_exige_eixos_e_quantidade_igual() {
        let vazia = posicao(Vec::new(), Vec::new(), Bitola::D12_5);
        assert!(!elegivel(&vazia), "posição sem eixo não é elegível");
        assert_eq!(
            faixas(&vazia),
            vec![(0, 0)],
            "sem conjuntos, a posição inteira é um conjunto"
        );
        assert!(!consistente(&vazia));
    }

    #[test]
    fn unitario_recusa_so_o_que_nao_chega_a_um_comprimento() {
        assert!(unitario([1.5 * tol::COMPRIMENTO, 0.0, 0.0]).is_ok());
        assert!(unitario([tol::COMPRIMENTO, 0.0, 0.0]).is_err());
        assert!(unitario([0.0; 3]).is_err());
    }

    #[test]
    fn cramer_resolve_e_recusa_matriz_singular() {
        let a = [[2.0, 0.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 5.0]];
        let x = cramer(a, [2.0, 8.0, 15.0]).expect("sistema diagonal");
        assert!(perto(x[0], 1.0, TOL) && perto(x[1], 2.0, TOL) && perto(x[2], 3.0, TOL));
        assert!(cramer([[0.0; 3]; 3], [1.0, 1.0, 1.0]).is_none());
    }

    #[test]
    fn arredonda_grau_fixa_90_graus_e_centesimos() {
        assert!(perto(arredonda_grau(FRAC_PI_2 + 1e-7), FRAC_PI_2, 1e-15));
        assert!(perto(arredonda_grau(-FRAC_PI_2 - 1e-7), -FRAC_PI_2, 1e-15));
        let quase = 10.004_f64.to_radians();
        assert!(perto(arredonda_grau(quase), 10.0_f64.to_radians(), 1e-12));
        assert!(perto(arredonda_cm(36.624), 36.62, TOL));
        assert!(
            perto(arredonda_cm(36.626), 36.63, TOL),
            "arredonda para cima no meio do centésimo"
        );
        let entre = 10.006_f64.to_radians();
        assert!(perto(arredonda_grau(entre), 10.01_f64.to_radians(), 1e-12));
        let noventa_e_um = 90.01_f64.to_radians();
        assert!(
            perto(arredonda_grau(noventa_e_um), noventa_e_um, 1e-12),
            "90,01° não é 90° e não encaixa"
        );
        assert!(perto(arredonda_grau(-noventa_e_um), -noventa_e_um, 1e-12));
    }

    #[test]
    fn caixa_tem_minimos_e_depois_maximos() {
        let barras = vec![
            vec![[0.0, 1.0, 2.0], [0.5, -1.0, 2.5]],
            vec![[3.0, 0.0, 5.0]],
        ];
        assert_eq!(caixa_de(&barras), [0.0, -1.0, 2.0, 3.0, 1.0, 5.0]);
    }

    #[test]
    fn casa_respeita_um_milimetro_na_caixa() {
        let eixos = vec![reta_m([0.0; 3], 3.0)];
        let p = posicao(eixos.clone(), vec![], Bitola::D12_5);
        let caixa = caixa_de(&eixos);
        let (centro_m, pontas_m) = centro_e_pontas(&eixos).expect("centro e pontas");
        let mut marca = MarcaConvertida {
            ids: vec![1],
            pos: 5,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            c_unt_cm: 300,
            n: 1,
            caixa_m: caixa,
            centro_m,
            pontas_m,
            espalha_m: espalha_de(&eixos, centro_m),
        };
        assert!(casa(&marca, &p, 0, 1));
        marca.caixa_m[3] = caixa[3] + 0.0009;
        assert!(casa(&marca, &p, 0, 1));
        marca.caixa_m[3] = caixa[3] + 0.0011;
        assert!(!casa(&marca, &p, 0, 1));
        marca.caixa_m[3] = caixa[3];
        marca.n = 2;
        assert!(!casa(&marca, &p, 0, 1), "nº de barras diferente não casa");
        marca.n = 1;
        marca.c_unt_cm = 301;
        assert!(
            !casa(&marca, &p, 0, 1),
            "comprimento unitário diferente não casa"
        );
    }

    #[test]
    fn faixas_seguem_os_conjuntos_ou_a_posicao_inteira() {
        let eixos = vec![
            reta_m([0.0; 3], 1.0),
            reta_m([0.0, 1.0, 0.0], 1.0),
            reta_m([0.0, 2.0, 0.0], 1.0),
        ];
        let com = posicao(eixos.clone(), vec![2, 1], Bitola::D12_5);
        assert_eq!(faixas(&com), vec![(0, 2), (2, 1)]);
        let sem = posicao(eixos, vec![], Bitola::D12_5);
        assert_eq!(faixas(&sem), vec![(0, 3)]);
        let soma_errada = posicao(
            vec![
                reta_m([0.0; 3], 1.0),
                reta_m([0.0, 1.0, 0.0], 1.0),
                reta_m([0.0, 2.0, 0.0], 1.0),
            ],
            vec![2],
            Bitola::D12_5,
        );
        assert_eq!(
            faixas(&soma_errada),
            vec![(0, 3)],
            "conjuntos que não somam os eixos: um só"
        );
    }

    #[test]
    fn marca_vai_e_volta_e_recusa_linha_ruim() {
        let marca = MarcaConvertida {
            ids: vec![7, 8],
            pos: 61,
            aco: Aco::CA60,
            bitola: Bitola::D8,
            c_unt_cm: 512,
            n: 28,
            caixa_m: [0.1, -0.25, 3.0, 4.5, 5.0, 6.125],
            centro_m: [1.5, -0.125, 4.0],
            pontas_m: [
                [0.1, -0.25, 3.0],
                [4.5, 5.0, 6.125],
                [0.5, 0.0, 3.25],
                [4.0, 5.0, 6.0],
            ],
            espalha_m: [0.5, 0.25, 1.0],
        };
        let linha = marca.para_linha();
        assert_eq!(
            linha,
            "V|7,8|61|CA-60|8|512|28|0.1,-0.25,3,4.5,5,6.125|1.5,-0.125,4|0.1,-0.25,3,4.5,5,6.125,0.5,0,3.25,4,5,6|0.5,0.25,1"
        );
        assert_eq!(MarcaConvertida::de_linha(&linha), Ok(marca.clone()));
        assert!(MarcaConvertida::de_linha(&format!("{linha}|extra")).is_err());
        assert_eq!(
            MarcaConvertida::de_linha("V|7,8|61|CA-60|8|512|28|0.1,-0.25,3,4.5,5,6.125"),
            Err(ErroConjunto::LinhaInvalida),
            "formato antigo, sem centro nem pontas"
        );
        assert_eq!(
            MarcaConvertida::de_linha(&linha.replace("|0.5,0.25,1", "")),
            Err(ErroConjunto::LinhaInvalida),
            "formato de 10 campos, sem espalhamento"
        );
        assert_eq!(
            MarcaConvertida::de_linha(&linha.replace("|0.5,0.25,1", "|0.5,0.25")),
            Err(ErroConjunto::LinhaInvalida),
            "espalhamento com 2 números"
        );
        assert_eq!(
            MarcaConvertida::de_linha(&linha.replace("|1.5,-0.125,4|", "|1.5,-0.125|")),
            Err(ErroConjunto::LinhaInvalida),
            "centro com 2 números"
        );
        assert_eq!(
            MarcaConvertida::de_linha(
                &linha.replace("|0.1,-0.25,3,4.5,5,6.125,", "|0.1,-0.25,3,4.5,5,6.125,9,")
            ),
            Err(ErroConjunto::LinhaInvalida),
            "pontas com 13 números"
        );
        assert!(MarcaConvertida::de_linha(&linha.replace("3.25,4,5,6", "3.25,4,5,inf")).is_err());
        assert!(MarcaConvertida::de_linha(&linha.replace("V|7,8|", "V||")).is_err());
        assert!(MarcaConvertida::de_linha(&linha.replace("V|7,8|", "V|0,8|")).is_err());
        assert!(MarcaConvertida::de_linha(&linha.replace("|61|", "|0|")).is_err());
        assert!(MarcaConvertida::de_linha(&linha.replace("|28|", "|0|")).is_err());
        assert_eq!(
            MarcaConvertida::de_linha(&linha.replace("0.1,", "NaN,")),
            Err(ErroConjunto::LinhaInvalida),
            "número ilegível ou não finito"
        );
        assert!(MarcaConvertida::de_linha(&linha.replace("V|", "X|")).is_err());
        assert!(
            MarcaConvertida::de_linha(&linha.replace("|8|512|", "|8|0.5|")).is_err(),
            "c_unt não inteiro é recusado"
        );
    }

    #[test]
    fn marcas_pulam_conjunto_sem_ids() {
        let p = posicao(
            vec![reta_m([0.0; 3], 1.0), reta_m([0.0, 1.0, 0.0], 1.0)],
            vec![1, 1],
            Bitola::D12_5,
        );
        let marcas = marcas_da_posicao(&p, &[vec![], vec![9]]);
        assert_eq!(marcas.len(), 1);
        assert_eq!(marcas.first().map(|m| m.n), Some(1));
        assert_eq!(marcas.first().map(|m| m.pos), Some(p.pos));
        assert_eq!(marcas.first().map(|m| m.ids.clone()), Some(vec![9]));
    }

    #[test]
    fn tirar_convertidos_um_para_um_e_tira_a_posicao_vazia() {
        let a = posicao(
            vec![reta_m([0.0; 3], 1.0), reta_m([0.0, 1.0, 0.0], 1.0)],
            vec![1, 1],
            Bitola::D12_5,
        );
        let mut b = posicao(vec![reta_m([0.0, 5.0, 0.0], 2.0)], vec![1], Bitola::D12_5);
        b.pos = 9;
        let lista = ListaDeFerros {
            posicoes: vec![a.clone(), b.clone()],
            avisos: vec![],
        };
        let marca_a2 = marcas_da_posicao(&a, &[vec![], vec![4]]);
        let marca_b = marcas_da_posicao(&b, &[vec![5]]);
        let duas_para_a2 = [marca_a2.clone(), marca_a2].concat();
        let (sobra, casou) = tirar_convertidos(lista.clone(), &duas_para_a2);
        assert_eq!(casou, vec![true, false]);
        assert_eq!(sobra.posicoes.len(), 2);
        assert_eq!(sobra.posicoes.first().map(|p| p.quantidade), Some(1));
        assert_eq!(
            sobra.posicoes.first().map(|p| p.conjuntos.clone()),
            Some(vec![1])
        );
        let (vazia, casou_b) = tirar_convertidos(lista, &marca_b);
        assert_eq!(casou_b, vec![true]);
        assert_eq!(vazia.posicoes.len(), 1);
        assert_eq!(vazia.posicoes.first().map(|p| p.pos), Some(5));
    }

    #[test]
    fn media_pontos_e_normal_do_plano() {
        assert!(perto(
            media_pontos(&[[0.0, 0.0, 0.0], [2.0, 4.0, 6.0]])[1],
            2.0,
            TOL
        ));
        let n = fallback_w([1.0, 0.0, 0.0]).expect("normal");
        assert!(perto(n[2], 1.0, TOL) && perto(dot(n, [1.0, 0.0, 0.0]), 0.0, TOL));
    }

    /// Soma dos quadrados das distâncias do modelo às barras: o que [`ajustar`] minimiza.
    fn residuo(pontos: &[P2], barras: &[&Barra], o: P3, x: P3, y: P3, passo: f64) -> f64 {
        let w = cross(x, y);
        let mut total = 0.0;
        for (k, barra) in barras.iter().enumerate() {
            for (p, real) in pontos.iter().zip(barra.iter()) {
                let g = soma(modelo_em(o, *p, x, y), escala(usize_f64(k) * passo, w));
                total += dot(sub(g, *real), sub(g, *real));
            }
        }
        total
    }

    #[test]
    fn ajuste_e_o_minimo_com_barras_escalonadas_e_ruido() {
        // Chute girado nos três eixos, barras com escorregamento lateral e pontas fora do plano: no
        // mínimo, nenhum giro, deslocamento ou passo vizinho diminui o resíduo.
        let pontos: Vec<P2> = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]];
        let barras: Vec<Barra> = (0..5_usize)
            .map(|k| {
                let k = usize_f64(k);
                vec![
                    [0.05 * k, 0.0, 6.0 * k + 0.03],
                    [10.0 + 0.05 * k, 0.03 * k, 6.0 * k],
                    [10.0 + 0.05 * k, 5.0 + 0.03 * k, 6.0 * k - 0.04],
                ]
            })
            .collect();
        let refs: Vec<&Barra> = barras.iter().collect();
        let gira = |om: P3, v: P3| soma(v, cross(om, v));
        let x0 = unitario(gira([0.08, -0.06, 0.05], [1.0, 0.0, 0.0])).expect("x0");
        let y0 = gira([0.08, -0.06, 0.05], [0.0, 1.0, 0.0]);
        let y0 = unitario(sub(y0, escala(dot(y0, x0), x0))).expect("y0");
        let (o, x, y, passo) =
            ajustar(&pontos, &refs, [0.4, -0.3, 0.2], x0, y0, 5.8).expect("ajuste");
        assert!(perto(norma(x), 1.0, 1e-12) && perto(dot(x, y), 0.0, 1e-12));
        let minimo = residuo(&pontos, &refs, o, x, y, passo);
        let delta = 1e-4;
        for sinal in [-delta, delta] {
            for eixo in [[sinal, 0.0, 0.0], [0.0, sinal, 0.0], [0.0, 0.0, sinal]] {
                let x1 = unitario(gira(eixo, x)).expect("x1");
                let y1 = gira(eixo, y);
                let y1 = unitario(sub(y1, escala(dot(y1, x1), x1))).expect("y1");
                // Giro em torno do centro das barras, para não misturar com o deslocamento.
                let centro = media_pontos(&barras.concat());
                let o1 = soma(centro, gira(eixo, sub(o, centro)));
                assert!(
                    residuo(&pontos, &refs, o1, x1, y1, passo) > minimo,
                    "giro {eixo:?} melhora o ajuste"
                );
                assert!(
                    residuo(&pontos, &refs, soma(o, eixo), x, y, passo) > minimo,
                    "deslocamento {eixo:?} melhora o ajuste"
                );
            }
            assert!(
                residuo(&pontos, &refs, o, x, y, passo + sinal) > minimo,
                "passo {sinal} melhora o ajuste"
            );
        }
    }

    #[test]
    fn recusas_da_conta_dizem_o_motivo_certo() {
        // Duas barras em L no mesmo lugar: passo zero não é distribuição.
        let l = barra_do_formato(&Receita::l(50.0, 100.0), Bitola::D10, [0.0; 3]);
        let p = posicao(vec![l.clone(), l], vec![2], Bitola::D10);
        assert_eq!(converter_posicao(&p), Err(NaoConverte::MesmoLugar));
        // Barra do meio 0,24 cm fora do lugar: as pontas ficam a 0,08 cm, a do meio a 0,16 cm.
        let retas = |dx: [f64; 3]| -> Vec<Barra> {
            dx.iter()
                .zip([0.0, 0.15, 0.30])
                .map(|(dx, y)| reta_m([*dx, y, 0.0], 2.0))
                .collect()
        };
        let p = posicao(retas([0.0, 0.0024, 0.0]), vec![3], Bitola::D10);
        assert!(
            matches!(converter_posicao(&p), Err(NaoConverte::Desvio(d)) if perto(d, 0.16, 0.002)),
            "{:?}",
            converter_posicao(&p)
        );
        // Comprimentos 200,0 e 200,3 cm: cada ponta a 0,075 cm da barra média.
        let p = posicao(
            vec![reta_m([0.0; 3], 2.0), reta_m([0.0, 0.15, 0.0], 2.003)],
            vec![2],
            Bitola::D10,
        );
        assert_eq!(converter_posicao(&p), Err(NaoConverte::BarrasDiferentes));
        // U com a ponta 0,5 cm fora do plano.
        let mut u = barra_do_formato(&Receita::u(60.0, 200.0, 60.0), Bitola::D10, [0.0; 3]);
        if let Some(ponta) = u.last_mut() {
            ponta[1] += 0.005;
        }
        let p = posicao(vec![u], vec![1], Bitola::D10);
        assert_eq!(converter_posicao(&p), Err(NaoConverte::NaoPlana));
        // Dobra de raio 2,9 cm: o de barra (2,4) erra menos que o de estribo (1,6). Vale o erro do 1º.
        let eixo = formato::eixo_plano(&Receita::l(60.0, 60.0), 2.9, 0.8).expect("eixo");
        let barra = eixo.polilinha(PASSO_ARCO_RAD).expect("polilinha");
        let barra = barra
            .iter()
            .map(|p| [M_POR_CM * p.x, 0.0, M_POR_CM * p.y])
            .collect();
        let r = converter_posicao(&posicao(vec![barra], vec![1], Bitola::D8));
        assert!(matches!(r, Err(NaoConverte::Desvio(d)) if d < 0.5), "{r:?}");
        // Trecho com mais barras que o teto do conjunto.
        let muitas: Vec<Barra> = (0..=MAX_BARRAS_CONJUNTO)
            .map(|k| reta_m([0.0, 0.01 * f64::from(k), 0.0], 1.0))
            .collect();
        let p = posicao(muitas, Vec::new(), Bitola::D10);
        assert_eq!(converter_posicao(&p), Err(NaoConverte::ValorInvalido));
        // Os outros dois campos de modelo também recusam.
        let mut p = posicao(vec![reta_m([0.0; 3], 3.0)], vec![], Bitola::D10);
        p.c_unt_modelo_cm = Some(300);
        assert_eq!(converter_posicao(&p), Err(NaoConverte::Ajustada));
        p.c_unt_modelo_cm = None;
        p.bitola_modelo = Some(Bitola::D10);
        assert_eq!(converter_posicao(&p), Err(NaoConverte::Ajustada));
    }

    #[test]
    fn tirar_respeita_aco_e_bitola_e_guarda_os_avisos() {
        let p = posicao(vec![reta_m([0.0; 3], 3.0)], vec![1], Bitola::D10);
        let marcas = marcas_da_posicao(&p, &[vec![1]]);
        let mut outro_aco = p.clone();
        outro_aco.aco = Aco::CA60;
        let mut outra_bitola = p.clone();
        outra_bitola.bitola = Bitola::D8;
        let lista = ListaDeFerros {
            posicoes: vec![outro_aco.clone(), outra_bitola.clone(), p],
            avisos: vec!["aviso".to_owned()],
        };
        let (sobra, casou) = tirar_convertidos(lista, &marcas);
        assert_eq!(casou, vec![true]);
        assert_eq!(sobra.posicoes, vec![outro_aco, outra_bitola]);
        assert_eq!(sobra.avisos, vec!["aviso".to_owned()]);
    }

    /// Cinco barras de Ø10 a cada 15 cm em y: «/» (de (0;0;0) a (1;0;1)) ou, se `espelhada`, «\» (de (0;0;1)
    /// a (1;0;0)). Mesma caixa e mesmo centro; só as pontas mudam.
    fn diagonais(espelhada: bool) -> Vec<Barra> {
        (0..5)
            .map(|k| {
                let y = 0.15 * f64::from(k);
                if espelhada {
                    vec![[0.0, y, 1.0], [1.0, y, 0.0]]
                } else {
                    vec![[0.0, y, 0.0], [1.0, y, 1.0]]
                }
            })
            .collect()
    }

    #[test]
    fn diagonal_espelhada_na_mesma_caixa_nao_casa() {
        let convertida = posicao(diagonais(false), vec![5], Bitola::D10);
        let marcas = marcas_da_posicao(&convertida, &[vec![3]]);
        let nova = posicao(diagonais(true), vec![5], Bitola::D10);
        let lista = ListaDeFerros {
            posicoes: vec![nova.clone()],
            avisos: vec![],
        };
        let (sobra, casou) = tirar_convertidos(lista, &marcas);
        assert_eq!(casou, vec![false]);
        assert_eq!(sobra.posicoes, vec![nova], "a posição fica");
    }

    #[test]
    fn tira_a_barra_certa_quando_a_espelhada_vem_antes_na_lista() {
        let mut espelhada = posicao(diagonais(true), vec![5], Bitola::D10);
        espelhada.pos = 9;
        let convertida = posicao(diagonais(false), vec![5], Bitola::D10);
        let marcas = marcas_da_posicao(&convertida, &[vec![4]]);
        let lista = ListaDeFerros {
            posicoes: vec![espelhada.clone(), convertida],
            avisos: vec![],
        };
        let (sobra, casou) = tirar_convertidos(lista, &marcas);
        assert_eq!(casou, vec![true]);
        assert_eq!(sobra.posicoes, vec![espelhada]);
    }

    #[test]
    fn l_girado_e_u_virado_na_mesma_caixa_nao_casam() {
        // L girado 180° no próprio retângulo: as pontas trocam de lugar, e só o centro difere.
        let l = vec![vec![[0.0, 0.0, 0.0], [0.3, 0.0, 0.0], [0.3, 0.0, 0.5]]];
        let l_girado = vec![vec![[0.3, 0.0, 0.5], [0.0, 0.0, 0.5], [0.0, 0.0, 0.0]]];
        // U virado de cima para baixo: mesmos pontos, mas as pontas mudam de altura.
        let u = vec![vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.3],
            [0.4, 0.0, 0.3],
            [0.4, 0.0, 0.0],
        ]];
        let u_virado = vec![vec![
            [0.0, 0.0, 0.3],
            [0.0, 0.0, 0.0],
            [0.4, 0.0, 0.0],
            [0.4, 0.0, 0.3],
        ]];
        for (feita, nova) in [(l, l_girado), (u, u_virado)] {
            let convertida = posicao(feita, vec![1], Bitola::D10);
            let marcas = marcas_da_posicao(&convertida, &[vec![2]]);
            let outra = posicao(nova, vec![1], Bitola::D10);
            let lista = ListaDeFerros {
                posicoes: vec![outra.clone()],
                avisos: vec![],
            };
            let (sobra, casou) = tirar_convertidos(lista, &marcas);
            assert_eq!(casou, vec![false]);
            assert_eq!(sobra.posicoes, vec![outra]);
        }
    }

    #[test]
    fn v_e_lambda_de_mesmas_pontas_nao_casam() {
        // Mesmas pontas (0;0) e (1;0,4) e mesma caixa; só o ponto do meio muda.
        let a = vec![vec![[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [1.0, 0.0, 0.4]]];
        let b = vec![vec![[0.0, 0.0, 0.0], [0.5, 0.0, 0.4], [1.0, 0.0, 0.4]]];
        let convertida = posicao(a, vec![1], Bitola::D10);
        let marcas = marcas_da_posicao(&convertida, &[vec![2]]);
        let outra = posicao(b, vec![1], Bitola::D10);
        let lista = ListaDeFerros {
            posicoes: vec![outra.clone()],
            avisos: vec![],
        };
        let (sobra, casou) = tirar_convertidos(lista, &marcas);
        assert_eq!(casou, vec![false]);
        assert_eq!(sobra.posicoes, vec![outra]);
    }

    #[test]
    fn mesmo_conjunto_em_ordem_inversa_e_barras_invertidas_casa() {
        let b1 = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.5]];
        let b2 = vec![[0.1, 0.2, 0.0], [1.2, 0.2, 0.3]];
        let b3 = vec![[0.0, 0.4, 0.2], [0.8, 0.4, 0.9]];
        let convertida = posicao(
            vec![b1.clone(), b2.clone(), b3.clone()],
            vec![3],
            Bitola::D10,
        );
        let marcas = marcas_da_posicao(&convertida, &[vec![6]]);
        let invertida = |b: &Barra| b.iter().rev().copied().collect::<Barra>();
        let nova = posicao(
            vec![invertida(&b3), invertida(&b2), invertida(&b1)],
            vec![3],
            Bitola::D10,
        );
        let lista = ListaDeFerros {
            posicoes: vec![nova],
            avisos: vec![],
        };
        let (sobra, casou) = tirar_convertidos(lista, &marcas);
        assert_eq!(casou, vec![true]);
        assert!(sobra.posicoes.is_empty());
    }

    #[test]
    fn marca_em_utm_vai_e_volta_por_texto_e_casa() {
        let barras = vec![
            vec![
                [512345.123456, 7123456.654321, 812.3456789],
                [512346.5, 7123457.25, 813.0],
            ],
            vec![
                [512345.0, 7123456.9, 812.0],
                [512347.125, 7123456.1, 812.75],
            ],
        ];
        let p = posicao(barras, vec![2], Bitola::D10);
        let marcas = marcas_da_posicao(&p, &[vec![21]]);
        let marca = marcas.first().cloned().expect("uma marca");
        let linha = marca.para_linha();
        let lida = MarcaConvertida::de_linha(&linha).expect("linha lida");
        assert_eq!(lida, marca);
        let lista = ListaDeFerros {
            posicoes: vec![p],
            avisos: vec![],
        };
        let (sobra, casou) = tirar_convertidos(lista, &[lida]);
        assert_eq!(casou, vec![true]);
        assert!(sobra.posicoes.is_empty());
    }

    #[test]
    fn casa_exige_centro_e_cada_par_de_pontas_a_um_milimetro() {
        let eixos = vec![reta_m([0.0; 3], 3.0), reta_m([0.0, 0.5, 0.0], 3.0)];
        let p = posicao(eixos.clone(), vec![2], Bitola::D10);
        let (centro_m, pontas_m) = centro_e_pontas(&eixos).expect("centro e pontas");
        let mut marca = MarcaConvertida {
            ids: vec![1],
            pos: 5,
            aco: Aco::CA50,
            bitola: Bitola::D10,
            c_unt_cm: 300,
            n: 2,
            caixa_m: caixa_de(&eixos),
            centro_m,
            pontas_m,
            espalha_m: espalha_de(&eixos, centro_m),
        };
        assert!(casa(&marca, &p, 0, 2));
        marca.centro_m[1] += 0.0009;
        assert!(casa(&marca, &p, 0, 2), "centro a 0,9 mm casa");
        marca.centro_m[1] += 0.0002;
        assert!(!casa(&marca, &p, 0, 2), "centro a 1,1 mm não casa");
        marca.centro_m[1] = centro_m[1] - 0.0011;
        assert!(
            !casa(&marca, &p, 0, 2),
            "centro a 1,1 mm para baixo não casa"
        );
        marca.centro_m = centro_m;
        marca.pontas_m[3][2] += 0.0011;
        assert!(!casa(&marca, &p, 0, 2), "ponta a 1,1 mm não casa");
        marca.pontas_m = [pontas_m[1], pontas_m[0], pontas_m[3], pontas_m[2]];
        assert!(casa(&marca, &p, 0, 2), "pontas trocadas casam");
    }

    #[test]
    fn centro_e_pontas_media_utm_e_uma_barra_so() {
        let utm = vec![vec![
            [512345.0, 7123456.0, 800.0],
            [512346.0, 7123457.0, 801.0],
        ]];
        let (centro, pontas) = centro_e_pontas(&utm).expect("centro");
        assert!(
            perto(centro[0], 512345.5, TOL)
                && perto(centro[1], 7123456.5, TOL)
                && perto(centro[2], 800.5, TOL)
        );
        assert_eq!(pontas[0], [512345.0, 7123456.0, 800.0]);
        assert_eq!(pontas[1], [512346.0, 7123457.0, 801.0]);
        assert_eq!(pontas[2], pontas[0], "uma barra só: as pontas repetem");
        assert_eq!(pontas[3], pontas[1]);
        let vazias: Vec<Barra> = Vec::new();
        assert!(centro_e_pontas(&vazias).is_none());
        assert!(centro_e_pontas(&[Vec::new()]).is_none());
    }

    #[test]
    fn perto_m_e_tem_barra_entre_nos_limites() {
        let t = tol::CAIXA_CONVERSAO_M;
        assert!(perto_m([0.0; 3], [t, 0.0, 0.0]), "a tolerância exata casa");
        assert!(!perto_m([0.0; 3], [1.0001 * t, 0.0, 0.0]));
        assert!(
            !perto_m([0.0; 3], [-2.0 * t, 0.0, 0.0]),
            "diferença negativa conta pelo módulo"
        );
        let vazia: Barra = Vec::new();
        assert!(!tem_barra_entre(&[vazia], [0.0; 3], [1.0, 0.0, 0.0]));
    }

    #[test]
    fn c_unt_convertido_e_o_do_conjunto_modelado() {
        let l = barra_do_formato(&Receita::l(50.0, 100.0), Bitola::D10, [0.0; 3]);
        let p = posicao(vec![l], vec![1], Bitola::D10);
        let saida = converter_posicao(&p).expect("L converte");
        assert!(!saida.is_empty());
        for conv in &saida {
            let novo = &conv.novo;
            let modelado = crate::conjunto::ConjuntoModelado {
                id: 1,
                pos: 5,
                aco: novo.aco,
                bitola: novo.bitola,
                uso: novo.uso,
                receita: novo.receita.clone(),
                origem_m: novo.origem_m,
                eixo_x: novo.eixo_x,
                eixo_y: novo.eixo_y,
                distribuicao: novo.distribuicao,
                cobrimento_cm: novo.cobrimento_cm,
            };
            assert_eq!(modelado.c_unt_cm(), Ok(conv.c_unt_cm));
        }
    }

    #[test]
    fn ca60_sem_pino_de_estribo_nao_esconde_a_nao_planaridade() {
        // U de Ø12,5 CA-60: a barra tem pino (Tabela 9.1), o estribo não (Tabela 9.2). Ponta 2 cm fora do plano.
        let receita = Receita::u(30.0, 40.0, 30.0);
        let raio = formato::raio_eixo_cm(Bitola::D12_5, Aco::CA60, UsoDobra::Barra).expect("raio");
        let eixo = formato::eixo_plano(&receita, raio, Bitola::D12_5.diametro_cm()).expect("eixo");
        let plana: Barra = eixo
            .polilinha(PASSO_ARCO_RAD)
            .expect("polilinha")
            .iter()
            .map(|p| [M_POR_CM * p.x, 0.0, M_POR_CM * p.y])
            .collect();
        let mut torta = plana.clone();
        if let Some(ponta) = torta.last_mut() {
            ponta[1] += 0.02;
        }
        let mut p = posicao(vec![torta], vec![1], Bitola::D12_5);
        p.aco = Aco::CA60;
        assert_eq!(converter_posicao(&p), Err(NaoConverte::NaoPlana));
        let mut q = posicao(vec![plana], vec![1], Bitola::D12_5);
        q.aco = Aco::CA60;
        assert!(converter_posicao(&q).is_ok(), "a barra plana converte");
    }

    #[test]
    fn i1_da_revisao_tres_conjuntos_um_n_so() {
        // Caso I1 da revisão: Ø10 inclinada 0,597 rad; conjuntos de 1, 60 e 40 barras, com cotas de
        // 500,000, 500,042 e 500,052 cm. Os grupos 0 e 1 saem com a mesma cota (500,05) e levam um N só.
        let t: f64 = 0.597;
        let q4 = |v: f64| (v * 1e4).round() / 1e4;
        let barra = |l: f64, y: f64| -> Barra {
            vec![
                [0.0, y, 0.0],
                [q4(l * t.cos() / 100.0), y, q4(l * t.sin() / 100.0)],
            ]
        };
        let mk = |l: f64, y0: f64, n: usize| -> Vec<Barra> {
            (0..n).map(|i| barra(l, y0 + 0.15 * i as f64)).collect()
        };
        let eixos = [
            mk(500.0, 0.0, 1),
            mk(500.042, 5.0, 60),
            mk(500.052, 20.0, 40),
        ]
        .concat();
        let p = posicao(eixos, vec![1, 60, 40], Bitola::D10);
        let saida = converter_posicao(&p).expect("converte");
        let lista = ListaDeFerros {
            posicoes: vec![p],
            avisos: vec![],
        };
        let mut reg = crate::conjunto::RegistroConjuntos::default();
        let ids = reg.adotar(&lista, &[(5, saida)]).expect("adota");
        let ns: Vec<u32> = ids.iter().flatten().map(|(_, n)| *n).collect();
        assert_eq!(ns, vec![5, 5, 5]);
        assert_eq!(reg.conjuntos.len(), 3);
    }

    #[test]
    fn cada_ponta_da_marca_conta_e_a_ordem_das_barras_nao() {
        // Duas diagonais que se cruzam no meio: caixa, centro e nº de barras não mudam se uma delas vira.
        let marca_de = |eixos: Vec<Barra>| {
            let p = posicao(eixos, vec![3], Bitola::D10);
            marcas_da_posicao(&p, &[vec![1]])
        };
        let casou = |marcas: &[MarcaConvertida], eixos: Vec<Barra>| {
            let lista = ListaDeFerros {
                posicoes: vec![posicao(eixos, vec![3], Bitola::D10)],
                avisos: vec![],
            };
            tirar_convertidos(lista, marcas).1
        };
        let subir = |y: f64| vec![[0.0, y, 0.0], [1.0, y, 1.0]];
        let descer = |y: f64| vec![[0.0, y, 1.0], [1.0, y, 0.0]];
        let marcas = marca_de(vec![subir(0.0), subir(0.2), subir(0.4)]);
        let primeira_virada = vec![descer(0.0), subir(0.2), subir(0.4)];
        assert_eq!(casou(&marcas, primeira_virada), vec![false], "1ª barra");
        let ultima_virada = vec![subir(0.0), subir(0.2), descer(0.4)];
        assert_eq!(casou(&marcas, ultima_virada), vec![false], "última barra");
        let outra_ordem = vec![subir(0.2), subir(0.0), subir(0.4)];
        assert_eq!(casou(&marcas, outra_ordem), vec![true], "1ª no meio");
        let outra_ordem = vec![subir(0.0), subir(0.4), subir(0.2)];
        assert_eq!(casou(&marcas, outra_ordem), vec![true], "última no meio");
    }

    #[test]
    fn marca_leva_todos_os_ids_do_conjunto() {
        // Conjunto do Revit que virou três trechos: os três ids ficam na marca e na linha.
        let p = posicao(
            vec![reta_m([0.0; 3], 3.0), reta_m([0.0, 0.5, 0.0], 3.0)],
            vec![1, 1],
            Bitola::D10,
        );
        let marcas = marcas_da_posicao(&p, &[vec![7, 8, 12], vec![9]]);
        let ids: Vec<Vec<u32>> = marcas
            .iter()
            .map(|m| {
                MarcaConvertida::de_linha(&m.para_linha())
                    .expect("linha")
                    .ids
            })
            .collect();
        assert_eq!(ids, vec![vec![7, 8, 12], vec![9]]);
    }

    #[test]
    fn espalhamento_separa_conjuntos_de_mesma_caixa_centro_e_pontas() {
        // A e B têm a mesma caixa, centro e pontas; só as barras do meio de B mudam, e com elas o espalhamento
        // em y (0,50 m contra 0,41 m).
        let a = posicao(
            vec![
                vec![[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [1.0, 0.0, 0.0]],
                vec![[0.0, 1.0, 0.0], [0.5, 1.0, 0.0], [1.0, 1.0, 0.0]],
            ],
            vec![2],
            Bitola::D10,
        );
        let b = posicao(
            vec![
                vec![[0.0, 0.0, 0.0], [0.5, 0.5, 0.0], [1.0, 0.0, 0.0]],
                vec![[0.0, 1.0, 0.0], [0.5, 0.5, 0.0], [1.0, 1.0, 0.0]],
            ],
            vec![2],
            Bitola::D10,
        );
        let marcas = marcas_da_posicao(&a, &[vec![1]]);
        assert_eq!(marcas.len(), 1);
        assert!(perto(marcas[0].espalha_m[1], 0.5, TOL));
        assert!(casa(&marcas[0], &a, 0, 2));
        assert!(!casa(&marcas[0], &b, 0, 2), "outra distribuição não casa");
        let (_, casou) = tirar_convertidos(
            ListaDeFerros {
                posicoes: vec![b],
                avisos: vec![],
            },
            &marcas,
        );
        assert_eq!(casou, vec![false]);
    }

    #[test]
    fn tirar_escolhe_o_livre_de_centro_mais_proximo() {
        // Dois conjuntos dentro de 1 mm da marca: o de 0,6 mm (1º na lista) e o de 0,3 mm. Sai o de 0,3 mm.
        let base = vec![
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            vec![[0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
        ];
        let deslocada = |dy: f64| -> Vec<Vec<P3>> {
            base.iter()
                .map(|barra| barra.iter().map(|p| [p[0], p[1] + dy, p[2]]).collect())
                .collect()
        };
        let marcas = marcas_da_posicao(&posicao(base.clone(), vec![2], Bitola::D10), &[vec![1]]);
        let longe = deslocada(0.0006);
        let proximo = deslocada(-0.0003);
        let lista = ListaDeFerros {
            posicoes: vec![
                posicao(longe, vec![2], Bitola::D10),
                posicao(proximo, vec![2], Bitola::D10),
            ],
            avisos: vec![],
        };
        let (novo, casou) = tirar_convertidos(lista, &marcas);
        assert_eq!(casou, vec![true]);
        assert_eq!(novo.posicoes.len(), 1, "sobrou só o de 0,6 mm");
        let y_restante = novo
            .posicoes
            .first()
            .and_then(|p| p.eixos.first())
            .and_then(|barra| barra.first())
            .map(|p| p[1]);
        assert!(y_restante.is_some_and(|y| perto(y, 0.0006, TOL)));
    }
}

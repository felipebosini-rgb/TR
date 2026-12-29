//! Contas da peça de concreto do IFC para a armação (Partes 6D2a e 6D2b). Funções puras, sem `HostApi`: o comando
//! (`TRS_ARMAR` com o clique numa aresta do `TRS_CONCRETO3D`) está em `armar_revit`.
//!
//! Cada sólido da peça é reconhecido por `aco_lista::forma` (prisma reto). A receita sai da forma: caixa sem vão
//! tem pilar, viga, parede ou laje (a proposta é a de `propor`); o resto (prisma que não é caixa, ou caixa com
//! vão) tem só a placa, que é a laje armada no plano do contorno (deitada, ou em pé com o eixo horizontal).
//! Os vãos entram por `PrismaReto::com_aberturas` antes de qualquer receita: nenhuma pode ignorar um vão.
//!
//! Lado positivo (`lado`): a face com normal de componente dominante positiva. Dá nome às faces da placa e aos
//! lados da parede («Lado +X», «Superior»…). Os ids dos campos são sempre os de `campos_da_placa` e
//! `campos_da_parede`: `inf`/`sup` (placa) e `mais`/`menos` (parede), com `inf` e `menos` no lado negativo.
//!
//! Assinatura (`Assinatura`): caixa envolvente, área e centro da superfície, área e centro da placa líquida do
//! sólido. O rearmar a usa para achar a peça quando o Revit troca os ids do IFC. Os centros separam o que a caixa e
//! as áreas não separam: peça espelhada ou girada na mesma caixa, e janela que andou. Peça espelhada em S (mesmo
//! centro) ainda sai igual. Tolerâncias e folgas ficam aqui, com nome e motivo.
//!
//! Usado por `armar_revit` (o `TRS_ARMAR` numa peça do Revit).

use std::collections::HashMap;
use std::f64::consts::FRAC_1_SQRT_2;

use aco_lista::concreto::{PecaConcreto, SolidoConcreto};
use aco_lista::forma::{
    AberturaRecusada, Caixa, Forma, PrismaReto, ReceitaProposta, propor, reconhecer,
};
use aco_lista::peca_malha::{
    PapelArmado, PecaArmada, PedidoParede, PoseDaPeca, armar_laje, armar_parede,
};
use aco_lista::traspasse::Aderencia;
use civil_base::tol;
use ocs_plugin_api::dialog::DialogValue;

use crate::armar::COMANDO;
use crate::armar_avisos::{self, Apoio};
use crate::armar_dwg::TipoArmacao;
use crate::armar_peca::{
    Campo, Conta, MINIMO_TRECHO_CM, RotulosParede, RotulosPlaca, brita_de, campos_da_parede,
    campos_da_placa, campos_da_viga, campos_do_pilar, conta_com_avisos, emendas_de, mapa_de_campos,
    pedido_parede, pedido_pilar, pedido_placa, pedido_viga, traduz_malha, traduz_malha_laje,
};
use crate::barra::cota_texto;
use crate::conjunto_janela::CampoJanela;
use crate::malha_plano::escolha_de;
use crate::traspasse_plano;
#[cfg(test)]
use aco_lista::conjunto::NovoConjunto;

/// Vetor 3D em metros.
type V3 = [f64; 3];

/// Tolerância angular da forma (seno ou cosseno), em `civil_base::tol`: empate de eixo e 45° exato.
const TOL_ANG: f64 = tol::ANGULO_FORMA;
/// Cosseno de 45°: a face com `|n.z|` a partir daqui conta como deitada (eixo vertical).
const COS45: f64 = FRAC_1_SQRT_2;
/// Nomes com mais caracteres que isto são encurtados em `nome_curto`.
const NOME_MAX_CHARS: usize = 40;
/// Caracteres do início do nome que ficam ao encurtar.
const NOME_INICIO_CHARS: usize = 25;
/// Caracteres do fim do nome que ficam ao encurtar.
const NOME_FIM_CHARS: usize = 14;
/// Texto do nome vazio.
const NOME_VAZIO: &str = "sem nome";
/// Reticências entre o início e o fim do nome encurtado.
const RETICENCIAS: &str = "…";
/// Diferença máxima, em metros, de cada cota da caixa envolvente para dizer que é a mesma peça (1 mm).
const TOL_CAIXA_M: f64 = 1e-3;
/// Diferença relativa máxima entre áreas para dizer que são iguais (0,1%).
const RELATIVA_AREA_ASSINATURA: f64 = 1e-3;
/// Folga absoluta, em metros quadrados, somada à diferença relativa de área (0,0001 m²).
const FOLGA_AREA_ASSINATURA_M2: f64 = 1e-4;
/// Casas decimais dos números da assinatura gravada como texto.
const CASAS_ASSINATURA: usize = 4;
/// Números na assinatura de texto: 6 cotas, área e centro da superfície, área e centro da placa líquida.
const NUMEROS_ASSINATURA: usize = 14;
/// Recusa de um sólido de peça com vão quando a receita pedida não é a de placa.
const MSG_VAZADA: &str = "a peça com vãos só tem a receita de placa";
/// Recusa de um sólido que não é caixa quando a receita pedida não é a de placa.
const MSG_NAO_CAIXA: &str = "a peça não é uma caixa; só tem a receita de placa";

/// Eixo de um lado: o eixo coordenado dominante da normal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Eixo {
    /// Eixo X.
    X,
    /// Eixo Y.
    Y,
    /// Eixo Z (vertical).
    Z,
}

/// Um sólido da peça do IFC reconhecido como prisma reto, com a placa (vãos já cortados).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SolidoIfc {
    /// Id da peça no desenho (`#<id STEP>`).
    pub id: String,
    /// Nome da peça (como veio do IFC).
    pub nome: String,
    /// Índice do sólido na peça, a partir de 0.
    pub k: usize,
    /// Quantos sólidos a peça tem.
    pub solidos: usize,
    /// Forma reconhecida do sólido, sem os vãos.
    pub forma: Forma,
    /// Placa do sólido com os vãos cortados (igual a `forma.como_placa()` se não há vão).
    pub placa: PrismaReto,
    /// `true` se algum vão da peça foi cortado da placa.
    pub vazada: bool,
    /// Quantos vãos a placa tem: os furos e os vãos que tocam a borda (porta), que viram recorte do contorno.
    pub vaos: usize,
}

/// Assinatura geométrica de um sólido: caixa envolvente (mín. x, y, z e máx. x, y, z), área e centro da superfície,
/// e área e centro da placa líquida (com os vãos), em metros e metros quadrados. Se o sólido não é prisma reto (ou um
/// vão não serve), `liquida` é −1 e `centro_liquido` repete `centro`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Assinatura {
    /// Mín. x, y, z e máx. x, y, z, em metros, no mundo.
    pub caixa: [f64; 6],
    /// Área da superfície do sólido, em metros quadrados.
    pub area: f64,
    /// Centro da superfície (média das faces pesada pela área), em metros, no mundo.
    pub centro: V3,
    /// Área líquida da placa (contorno menos furos), em metros quadrados; −1 se não há placa.
    pub liquida: f64,
    /// Centro da placa líquida, no meio da espessura, em metros, no mundo; igual a `centro` se não há placa.
    pub centro_liquido: V3,
}

/// Monta o sólido `k` da peça para a armação. Erros saem com o nome curto da peça (sem o prefixo do comando).
pub(crate) fn solido_ifc(peca: &PecaConcreto, k: usize) -> Result<SolidoIfc, String> {
    let nome = nome_curto(&peca.nome);
    let solido = peca
        .solidos
        .get(k)
        .ok_or_else(|| format!("a peça «{nome}» não tem o sólido {}", k + 1))?;
    let forma = reconhecer(solido).map_err(|motivo| {
        format!(
            "o sólido {} da peça «{nome}» não é prisma reto ({motivo}); arme com TRS_BARRA ou TRS_MALHA",
            k + 1
        )
    })?;
    let (base, placa) = placa_com_vaos(&forma, &peca.aberturas)
        .map_err(|erro| format!("peça «{nome}»: {erro}; arme com TRS_BARRA ou TRS_MALHA"))?;
    let vazada = placa != base;
    // porta vira recorte do contorno, e não furo: contar só `furos_m` diria «0 vão(s)» na parede com porta
    let cortados = peca
        .aberturas
        .iter()
        .filter(|a| {
            base.com_aberturas(std::slice::from_ref(*a))
                .map_or(true, |p| p.furos_m.len() == base.furos_m.len() && p != base)
        })
        .count();
    let vaos = placa.furos_m.len() + cortados;
    Ok(SolidoIfc {
        id: peca.id.clone(),
        nome: peca.nome.clone(),
        k,
        solidos: peca.solidos.len(),
        forma,
        placa,
        vazada,
        vaos,
    })
}

/// A placa da forma sem os vãos e com eles. Na caixa de duas medidas menores iguais (pilar ou viga de seção quadrada),
/// `como_placa` fica com uma delas pela ordem das faces no IFC, e o vão pode atravessar a outra: se a primeira recusa,
/// vale a primeira das empatadas que aceita todos os vãos. Se nenhuma aceita, a recusa é a da primeira.
fn placa_com_vaos(
    forma: &Forma,
    aberturas: &[SolidoConcreto],
) -> Result<(PrismaReto, PrismaReto), AberturaRecusada> {
    let base = forma.como_placa();
    let recusa = match base.com_aberturas(aberturas) {
        Ok(placa) => return Ok((base, placa)),
        Err(recusa) => recusa,
    };
    let Forma::Caixa(cx) = forma else {
        return Err(recusa);
    };
    cx.medidas_m
        .iter()
        .enumerate()
        .filter(|(_, m)| (**m - base.comprimento_m).abs() <= tol::EMPATE_FORMA * base.comprimento_m)
        .find_map(|(i, _)| {
            let outra = cx.como_placa(Some(i));
            let placa = outra.com_aberturas(aberturas).ok()?;
            Some((outra, placa))
        })
        .ok_or(recusa)
}

impl SolidoIfc {
    /// Origem do sólido no texto do XRecord e do desenho: `<id>.<k>` (ex.: `#803.0`).
    pub(crate) fn origem_texto(&self) -> String {
        format!("{}.{}", self.id, self.k)
    }
}

/// Lê a origem `<id>.<k>` (divide no último ponto). `None` se não tem ponto ou o `k` não é inteiro.
pub(crate) fn ler_origem_ifc(texto: &str) -> Option<(String, usize)> {
    let (id, k) = texto.rsplit_once('.')?;
    Some((id.to_owned(), k.parse::<usize>().ok()?))
}

/// Nome da peça para a mensagem: aparado; vazio vira «sem nome»; mais de 40 caracteres saem os 25 primeiros, «…»
/// e os 14 últimos.
pub(crate) fn nome_curto(nome: &str) -> String {
    let aparado = nome.trim();
    if aparado.is_empty() {
        return NOME_VAZIO.to_owned();
    }
    let total = aparado.chars().count();
    if total <= NOME_MAX_CHARS {
        return aparado.to_owned();
    }
    let inicio: String = aparado.chars().take(NOME_INICIO_CHARS).collect();
    let fim: String = aparado
        .chars()
        .skip(total.saturating_sub(NOME_FIM_CHARS))
        .collect();
    format!("{inicio}{RETICENCIAS}{fim}")
}

/// Caixa do sólido, se ele é caixa (prisma de contorno retangular sem furo).
fn caixa_de(s: &SolidoIfc) -> Option<&Caixa> {
    match &s.forma {
        Forma::Caixa(cx) => Some(cx),
        Forma::Prisma(_) => None,
    }
}

/// Receitas que valem para o sólido: caixa sem vão tem as quatro; o resto tem só a placa (laje).
pub(crate) fn receitas(s: &SolidoIfc) -> Vec<TipoArmacao> {
    if caixa_de(s).is_some() && !s.vazada {
        vec![
            TipoArmacao::Pilar,
            TipoArmacao::Viga,
            TipoArmacao::Parede,
            TipoArmacao::Laje,
        ]
    } else {
        vec![TipoArmacao::Laje]
    }
}

/// Receita proposta: a de `propor` para caixa sem vão; a placa (laje) no resto.
pub(crate) fn proposta(s: &SolidoIfc) -> TipoArmacao {
    if s.vazada {
        return TipoArmacao::Laje;
    }
    match propor(&s.forma) {
        Some(ReceitaProposta::Pilar) => TipoArmacao::Pilar,
        Some(ReceitaProposta::Viga) => TipoArmacao::Viga,
        Some(ReceitaProposta::Parede) => TipoArmacao::Parede,
        _ => TipoArmacao::Laje,
    }
}

/// `true` se nenhuma receita serve: prisma que não é caixa e é comprido demais para laje.
pub(crate) fn sem_proposta(s: &SolidoIfc) -> bool {
    propor(&s.forma).is_none()
}

fn sinal_de(c: f64) -> f64 {
    if c < 0.0 { -1.0 } else { 1.0 }
}

/// Lado positivo de uma normal unitária `n`: `(sinal, eixo)`. `|n.z| ≥ cos 45°` (com a folga `tol::ANGULO_FORMA`,
/// para o 45° exato cair do mesmo lado) é `Z`; senão o maior entre `|n.x|` e `|n.y|`, com empate (dentro de
/// `tol::ANGULO_FORMA`) indo para X. O sinal é o da componente desse eixo (`+1` no zero).
pub(crate) fn lado(n: V3) -> (f64, Eixo) {
    if n[2].abs() >= COS45 - TOL_ANG {
        return (sinal_de(n[2]), Eixo::Z);
    }
    if n[1].abs() > n[0].abs() + TOL_ANG {
        (sinal_de(n[1]), Eixo::Y)
    } else {
        (sinal_de(n[0]), Eixo::X)
    }
}

/// Nomes do lado negativo e positivo de um eixo: (−, +). Z é «Inferior» e «Superior».
pub(crate) fn nomes_do_lado(eixo: Eixo) -> (&'static str, &'static str) {
    match eixo {
        Eixo::Z => ("Inferior", "Superior"),
        Eixo::X => ("Lado −X", "Lado +X"),
        Eixo::Y => ("Lado −Y", "Lado +Y"),
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn soma(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn esc(k: f64, a: V3) -> V3 {
    [k * a[0], k * a[1], k * a[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalizado(a: V3) -> V3 {
    esc(1.0 / dot(a, a).sqrt(), a)
}

/// Rótulos da placa: deitada (eixo vertical) usa os da laje BIM; em pé, os nomes do lado do eixo horizontal.
fn rotulos_placa(placa: &PrismaReto) -> RotulosPlaca {
    let (_, eixo) = lado(placa.w);
    if eixo == Eixo::Z {
        RotulosPlaca::laje()
    } else {
        let (neg, pos) = nomes_do_lado(eixo);
        RotulosPlaca::em_pe(neg, pos)
    }
}

/// Rótulos da parede: `mais` é o lado positivo do eixo de `e2` (a espessura) e `menos` o negativo.
fn rotulos_parede(pose: &PoseDaPeca) -> RotulosParede {
    let (_, eixo) = lado(pose.e2);
    let (neg, pos) = nomes_do_lado(eixo);
    RotulosParede {
        mais: pos.to_owned(),
        menos: neg.to_owned(),
    }
}

/// Campos da janela da receita do sólido. Tipo fora de `receitas(s)` não tem campos (vazio).
pub(crate) fn campos_da_receita(s: &SolidoIfc, tipo: TipoArmacao) -> Vec<Campo> {
    if !receitas(s).contains(&tipo) {
        return Vec::new();
    }
    match tipo {
        TipoArmacao::Pilar => campos_do_pilar(),
        TipoArmacao::Viga => campos_da_viga(),
        TipoArmacao::Parede => match caixa_de(s).map(|cx| cx.como_parede()) {
            Some((_, pose)) => campos_da_parede(&rotulos_parede(&pose)),
            None => Vec::new(),
        },
        TipoArmacao::Laje => campos_da_placa(&rotulos_placa(&s.placa)),
        TipoArmacao::Sapata | TipoArmacao::Muro => Vec::new(),
    }
}

/// Recusa de um tipo que o sólido não tem (ou a receita de placa de peça com vão e de prisma).
fn recusa_receita(s: &SolidoIfc) -> String {
    if s.vazada {
        MSG_VAZADA.to_owned()
    } else {
        MSG_NAO_CAIXA.to_owned()
    }
}

/// Conta da placa (laje, deitada ou em pé): as faces trocadas se o lado pedir, e o ângulo da direção 1 pelo
/// eixo real da placa. Deitada: a face de cima é a oposta se o lado é positivo (`sinal` ≥ 0), senão a do contorno;
/// em pé: a aderência de cada direção sai do contorno (`em_pe`), com o ângulo já corrigido.
fn conta_placa(s: &SolidoIfc, mapa: &HashMap<String, DialogValue>) -> Result<Conta, String> {
    let rotulos = rotulos_placa(&s.placa);
    let mut pedido = pedido_placa(mapa, &rotulos)?;
    let (laje, plano) = s.placa.laje();
    let (sinal, eixo) = lado(s.placa.w);
    if sinal < 0.0 {
        // o lado positivo é −w: a face do contorno (normal −w) é a positiva
        std::mem::swap(&mut pedido.face_do_contorno, &mut pedido.face_oposta);
    }
    let a = pedido.angulo_rad.unwrap_or(0.0);
    let np = esc(sinal, s.placa.w);
    let r = if eixo == Eixo::Z {
        normalizado(sub([1.0, 0.0, 0.0], esc(dot([1.0, 0.0, 0.0], np), np)))
    } else {
        normalizado(cross([0.0, 0.0, 1.0], np))
    };
    let d = soma(esc(a.cos(), r), esc(a.sin(), cross(np, r)));
    pedido.angulo_rad = Some(dot(d, s.placa.v).atan2(dot(d, s.placa.u)));
    let dobra = escolha_de(mapa, "dobra", &[false, true], false);
    let (emendas, pedido_traspasse) = emendas_de(mapa, pedido.aco, pedido.emendas_alternadas)?;
    let (h, c) = (laje.espessura_cm, pedido.cobrimento_cm);
    let cima = if sinal < 0.0 {
        PapelArmado::LajeContorno
    } else {
        PapelArmado::LajeOposta
    };
    let angulo_corrigido = pedido.angulo_rad;
    let aderencia = |papel: PapelArmado, segunda: bool| {
        if eixo == Eixo::Z {
            if papel == cima {
                traspasse_plano::horizontais(h, c)
            } else {
                Aderencia::Boa
            }
        } else {
            let (direcao_1, direcao_2) =
                traspasse_plano::em_pe(&laje.contorno, angulo_corrigido, &plano, c);
            if segunda { direcao_2 } else { direcao_1 }
        }
    };
    let (peca, direcoes) = traspasse_plano::armar_peca(
        &emendas,
        pedido,
        pedido_traspasse,
        traspasse_plano::vagas_da_laje,
        aderencia,
        |p| armar_laje(&laje, p, &plano),
    )
    .map_err(|recusa| recusa.texto(COMANDO, |erro| traduz_malha_laje(erro, dobra)))?;
    let avisos = armar_avisos::da_laje(laje.espessura_cm, &pedido, &peca);
    let curtos = curtos_de(&peca);
    Ok(Conta::com_malha(
        peca,
        curtos,
        avisos,
        emendas.fck_mpa,
        direcoes,
    ))
}

/// Trechos curtos descartados de uma malha: a soma das faces de cada direção.
fn curtos_de(peca: &PecaArmada) -> u32 {
    peca.resumos.iter().map(|r| r.resumo.curtos_por_face).sum()
}

/// Só os conjuntos de [`conta_com_curtos`].
#[cfg(test)]
pub(crate) fn conta_ifc(
    s: &SolidoIfc,
    tipo: TipoArmacao,
    campos: &[(String, CampoJanela)],
) -> Result<Vec<NovoConjunto>, String> {
    conta_com_curtos(s, tipo, campos).map(|conta| conta.conjuntos)
}

/// Conta da armação do sólido para a receita `tipo`, com os campos guardados da janela, e os trechos menores que o
/// comprimento mínimo, que não são armados. Peça pequena em que nenhuma barra cabe é erro. Erros saem sem o prefixo do
/// comando. Nada é gravado aqui.
pub(crate) fn conta_com_curtos(
    s: &SolidoIfc,
    tipo: TipoArmacao,
    campos: &[(String, CampoJanela)],
) -> Result<Conta, String> {
    let conta = conta_da_receita(s, tipo, campos)?;
    if conta.conjuntos.is_empty() {
        return Err(format!(
            "peça pequena demais para esta receita: toda barra sairia com menos de {} cm; troque a receita ou lance as barras com TRS_BARRA",
            cota_texto(MINIMO_TRECHO_CM)
        ));
    }
    Ok(conta)
}

/// A conta de [`conta_com_curtos`], sem a recusa da peça em que nenhuma barra cabe.
fn conta_da_receita(
    s: &SolidoIfc,
    tipo: TipoArmacao,
    campos: &[(String, CampoJanela)],
) -> Result<Conta, String> {
    if tipo != TipoArmacao::Laje && !receitas(s).contains(&tipo) {
        return Err(recusa_receita(s));
    }
    let mapa = mapa_de_campos(campos);
    match tipo {
        TipoArmacao::Pilar | TipoArmacao::Viga => {
            let cx = caixa_de(s).ok_or_else(|| MSG_NAO_CAIXA.to_owned())?;
            let (prisma, pose, pedido) = if tipo == TipoArmacao::Pilar {
                let (prisma, pose) = cx.como_pilar();
                (prisma, pose, pedido_pilar(&mapa)?)
            } else {
                let (prisma, pose) = cx.como_viga();
                (prisma, pose, pedido_viga(&mapa)?)
            };
            let brita_mm = brita_de(&mapa)?;
            conta_com_avisos(tipo, &prisma, &pose, &pedido, brita_mm, Apoio::default())
        }
        TipoArmacao::Parede => {
            let cx = caixa_de(s).ok_or_else(|| MSG_NAO_CAIXA.to_owned())?;
            let (parede, pose) = cx.como_parede();
            let mut pedido: PedidoParede = pedido_parede(&mapa, &rotulos_parede(&pose))?;
            let (sinal, _) = lado(pose.e2);
            if sinal < 0.0 {
                // T+ tem normal +e2; com e2 apontando para o lado negativo, a face «mais» é a T−
                std::mem::swap(&mut pedido.face_mais, &mut pedido.face_menos);
            }
            let (emendas, pedido_traspasse) =
                emendas_de(&mapa, pedido.aco, pedido.emendas_alternadas)?;
            // Parede do IFC: as horizontais têm a aderência da barra mais alta (9.3.1), com a altura da parede.
            let altura = parede.altura_cm;
            let c = pedido.cobrimento_cm;
            let aderencia =
                |_papel: PapelArmado, _segunda: bool| traspasse_plano::horizontais(altura, c);
            let (peca, direcoes) = traspasse_plano::armar_peca(
                &emendas,
                pedido,
                pedido_traspasse,
                traspasse_plano::vagas_da_parede,
                aderencia,
                |p| armar_parede(&parede, p, &pose, None),
            )
            .map_err(|recusa| recusa.texto(COMANDO, traduz_malha))?;
            let avisos = armar_avisos::da_parede(&parede, &pedido, &peca);
            let curtos = curtos_de(&peca);
            Ok(Conta::com_malha(
                peca,
                curtos,
                avisos,
                emendas.fck_mpa,
                direcoes,
            ))
        }
        TipoArmacao::Laje => conta_placa(s, &mapa),
        TipoArmacao::Sapata | TipoArmacao::Muro => Err(recusa_receita(s)),
    }
}

/// Nome da receita para a mensagem: «pilar», «viga», «parede», «laje» (deitada) ou «placa» (em pé).
pub(crate) fn nome_da_receita(s: &SolidoIfc, tipo: TipoArmacao) -> &'static str {
    match tipo {
        TipoArmacao::Pilar => "pilar",
        TipoArmacao::Viga => "viga",
        TipoArmacao::Parede => "parede",
        TipoArmacao::Laje | TipoArmacao::Sapata | TipoArmacao::Muro => {
            if lado(s.placa.w).1 == Eixo::Z {
                "laje"
            } else {
                "placa"
            }
        }
    }
}

/// Uma casa decimal, com vírgula, para a mensagem de medidas em cm.
pub(crate) fn cm_texto(valor: f64) -> String {
    cota_texto((valor * 10.0).round() / 10.0)
}

/// Medidas da receita em cm, para a janela: pilar, viga e parede pela caixa; o resto pela placa.
pub(crate) fn medidas_texto(s: &SolidoIfc, tipo: TipoArmacao) -> String {
    let cx = caixa_de(s);
    match (tipo, cx) {
        (TipoArmacao::Pilar, Some(cx)) => {
            let (p, _) = cx.como_pilar();
            format!(
                "largura {} × profundidade {} × altura {} cm",
                cm_texto(p.largura_cm),
                cm_texto(p.altura_cm),
                cm_texto(p.comprimento_cm)
            )
        }
        (TipoArmacao::Viga, Some(cx)) => {
            let (p, _) = cx.como_viga();
            format!(
                "largura {} × altura {} × comprimento {} cm",
                cm_texto(p.largura_cm),
                cm_texto(p.altura_cm),
                cm_texto(p.comprimento_cm)
            )
        }
        (TipoArmacao::Parede, Some(cx)) => {
            let (p, _) = cx.como_parede();
            format!(
                "comprimento {} × altura {} × espessura {} cm",
                cm_texto(p.comprimento_cm),
                cm_texto(p.altura_cm),
                cm_texto(p.espessura_base_cm)
            )
        }
        _ => format!(
            "espessura {} cm, contorno com {} lados, {} vão(s)",
            cm_texto(s.placa.comprimento_m * 100.0),
            s.placa.contorno_m.len(),
            s.vaos
        ),
    }
}

/// Coordenada `c` (0 = x, 1 = y, 2 = z) de um ponto.
fn coord(p: &V3, c: usize) -> f64 {
    match c {
        0 => p[0],
        1 => p[1],
        _ => p[2],
    }
}

/// Área (módulo do vetor de Newell) e centro de um laço plano, com os pontos relativos a `p0` (o centro também sai
/// relativo). Laço sem área tem centro na origem.
fn area_e_centro_do_laco(laco: &[V3], p0: V3) -> (f64, V3) {
    let rel: Vec<V3> = laco.iter().map(|p| sub(*p, p0)).collect();
    let pares = || rel.iter().zip(rel.iter().cycle().skip(1));
    let normal = pares().fold([0.0; 3], |acc, (a, b)| soma(acc, cross(*a, *b)));
    let modulo = dot(normal, normal).sqrt();
    let Some(base) = rel.first().filter(|_| modulo > 0.0) else {
        return (0.0, [0.0; 3]);
    };
    // leque de triângulos a partir do 1º ponto, cada um com o sinal da normal do laço (vale para laço côncavo)
    let momento = pares().fold([0.0; 3], |acc, (a, b)| {
        let peso = dot(cross(sub(*a, *base), sub(*b, *base)), normal) / modulo;
        soma(acc, esc(peso / 3.0, soma(*base, soma(*a, *b))))
    });
    (modulo / 2.0, esc(1.0 / modulo, momento))
}

/// Soma de áreas com centro: laço de fora menos os furos. Devolve a área e o momento (área × centro).
fn area_e_momento(lacos: &[Vec<V3>], p0: V3) -> (f64, V3) {
    lacos
        .iter()
        .enumerate()
        .fold((0.0, [0.0; 3]), |(area, momento), (i, laco)| {
            let sinal = if i == 0 { 1.0 } else { -1.0 };
            let (a, c) = area_e_centro_do_laco(laco, p0);
            (area + sinal * a, soma(momento, esc(sinal * a, c)))
        })
}

/// Centro a partir da área e do momento relativos a `p0`; área nula dá o próprio `p0`.
fn centro_de(area: f64, momento: V3, p0: V3) -> V3 {
    if area > 0.0 {
        soma(p0, esc(1.0 / area, momento))
    } else {
        p0
    }
}

/// Área líquida da placa (contorno menos furos) e o centro dela, no meio da espessura, no mundo.
fn placa_liquida(placa: &PrismaReto) -> (f64, V3) {
    let no_mundo = |laco: &Vec<[f64; 2]>| -> Vec<V3> {
        laco.iter()
            .map(|q| {
                soma(
                    esc(q[0], placa.u),
                    soma(esc(q[1], placa.v), esc(placa.comprimento_m / 2.0, placa.w)),
                )
            })
            .collect()
    };
    let lacos: Vec<Vec<V3>> = std::iter::once(&placa.contorno_m)
        .chain(placa.furos_m.iter())
        .map(no_mundo)
        .collect();
    let (area, momento) = area_e_momento(&lacos, [0.0; 3]);
    (area, centro_de(area, momento, placa.origem_m))
}

/// Assinatura do sólido `k` da peça. `None` se não há o sólido, ele não tem ponto, ou tem coordenada não finita.
pub(crate) fn assinatura(peca: &PecaConcreto, k: usize) -> Option<Assinatura> {
    let solido = peca.solidos.get(k)?;
    let pontos: Vec<V3> = solido.iter().flatten().flatten().copied().collect();
    let p0 = *pontos.first()?;
    if pontos.iter().any(|p| !p.iter().all(|c| c.is_finite())) {
        return None;
    }
    let minimo = |c: usize| {
        pontos
            .iter()
            .map(|p| coord(p, c))
            .fold(f64::INFINITY, f64::min)
    };
    let maximo = |c: usize| {
        pontos
            .iter()
            .map(|p| coord(p, c))
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let caixa = [
        minimo(0),
        minimo(1),
        minimo(2),
        maximo(0),
        maximo(1),
        maximo(2),
    ];
    let (area, momento) = solido
        .iter()
        .fold((0.0, [0.0; 3]), |(area, momento), face| {
            let (a, m) = area_e_momento(face, p0);
            (area + a, soma(momento, m))
        });
    let centro = centro_de(area, momento, p0);
    let (liquida, centro_liquido) = match solido_ifc(peca, k) {
        Ok(s) => placa_liquida(&s.placa),
        Err(_) => (-1.0, centro),
    };
    Some(Assinatura {
        caixa,
        area,
        centro,
        liquida,
        centro_liquido,
    })
}

/// Dois números de área são o mesmo: a menos de 0,1% (do maior) mais 1e-4 m².
fn areas_iguais(a: f64, b: f64) -> bool {
    (a - b).abs() < RELATIVA_AREA_ASSINATURA * a.abs().max(b.abs()) + FOLGA_AREA_ASSINATURA_M2
}

/// Dois pontos a menos de `TOL_CAIXA_M` em cada coordenada.
fn mesmo_centro(a: &V3, b: &V3) -> bool {
    a.iter()
        .zip(b.iter())
        .all(|(x, y)| (x - y).abs() < TOL_CAIXA_M)
}

impl Assinatura {
    /// Texto da assinatura: 14 números com 4 casas separados por espaço (6 cotas, área e centro da superfície, área
    /// e centro da placa líquida).
    pub(crate) fn para_texto(&self) -> String {
        let mut numeros: Vec<f64> = self.caixa.to_vec();
        numeros.push(self.area);
        numeros.extend(self.centro);
        numeros.push(self.liquida);
        numeros.extend(self.centro_liquido);
        numeros
            .iter()
            .map(|x| format!("{x:.CASAS$}", CASAS = CASAS_ASSINATURA))
            .collect::<Vec<String>>()
            .join(" ")
    }

    /// Lê o texto de `para_texto`. Qualquer desvio (quantidade de números, número inválido, não finito) é `None`.
    pub(crate) fn de_texto(texto: &str) -> Option<Assinatura> {
        let numeros: Vec<f64> = texto
            .split_whitespace()
            .map(|t| t.parse::<f64>().ok())
            .collect::<Option<Vec<f64>>>()?;
        if !numeros.iter().all(|x| x.is_finite()) {
            return None;
        }
        let [a, b, c, d, e, f, area, cx, cy, cz, liquida, lx, ly, lz] =
            <[f64; NUMEROS_ASSINATURA]>::try_from(numeros.as_slice()).ok()?;
        Some(Assinatura {
            caixa: [a, b, c, d, e, f],
            area,
            centro: [cx, cy, cz],
            liquida,
            centro_liquido: [lx, ly, lz],
        })
    }

    /// Mesma peça: as 6 cotas da caixa e o centro da superfície a menos de 1 mm, e a área pelo critério de área.
    pub(crate) fn mesma_peca(&self, outra: &Assinatura) -> bool {
        self.caixa
            .iter()
            .zip(outra.caixa.iter())
            .all(|(x, y)| (x - y).abs() < TOL_CAIXA_M)
            && areas_iguais(self.area, outra.area)
            && mesmo_centro(&self.centro, &outra.centro)
    }

    /// Peças iguais, com os mesmos vãos: `mesma_peca`, a área líquida e o centro da placa líquida pelos mesmos critérios.
    pub(crate) fn iguais(&self, outra: &Assinatura) -> bool {
        self.mesma_peca(outra)
            && areas_iguais(self.liquida, outra.liquida)
            && mesmo_centro(&self.centro_liquido, &outra.centro_liquido)
    }
}

#[cfg(test)]
mod testes;

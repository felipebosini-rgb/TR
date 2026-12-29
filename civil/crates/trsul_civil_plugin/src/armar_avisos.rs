//! Avisos de detalhamento do `TRS_ARMAR` (normas, Parte 1B): funções puras que levam os dados da armação já calculada
//! à biblioteca `aco_lista::avisos`, e transformam o resultado em linhas de mensagem.
//!
//! O aviso não impede nada e não muda o desenho: é só o que a peça não cumpre, com o valor, o limite e o item da norma.
//! Os textos dos avisos vêm da biblioteca; aqui fica só o que a peça do plugin sabe (estribos, malhas, pedidos).

use aco_lista::avisos::{
    Aviso, Barras, Camada, DadosArranque, DadosDaFace, DadosPilar, DadosSapata, DadosViga,
    DirecaoDaFace, avisos_da_face, avisos_da_sapata, avisos_da_viga, avisos_do_pilar, piores,
};
use aco_lista::peca::{ConjuntoDaPeca, PapelNaPeca, PedidoPrisma, PoseDoPrisma, Prisma};
use aco_lista::peca_malha::{
    FaceDaParede, MalhaDeFace, Muro, PapelArmado, Parede, PecaArmada, PedidoLaje, PedidoMuro,
    PedidoParede, PedidoSapata, Sapata,
};
use aco_lista::{Aco, Bitola};

use crate::armar::COMANDO;
use crate::armar_dwg::TipoArmacao;

/// Última linha de todo grupo de avisos: os avisos não são dimensionamento.
pub(crate) const FRASE_FINAL: &str = "TRS_ARMAR: os avisos não substituem o dimensionamento";

/// Centímetros por metro (as posições e o eixo da pose vêm em metros).
const CM_POR_M: f64 = 100.0;

/// O que a peça tem sob ela, para a regra do cobrimento junto da fundação e a da emenda no pé.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Apoio {
    /// Há uma sapata sob a peça, armada ou não (o pilar fica sobre ela).
    pub sobre_sapata: bool,
    /// Há uma sapata com arranque sob a peça: a barra do pilar tem emenda no pé.
    pub emenda_no_pe: bool,
}

/// Produto vetorial `x × y`.
fn cruz(x: [f64; 3], y: [f64; 3]) -> [f64; 3] {
    [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ]
}

/// Posições, em cm ao longo da peça, de TODOS os estribos (início, meio e fim). Cada conjunto de estribos dá as barras em
/// `t + k·passo`, com `t` medido a partir da origem da pose: as origens se subtraem antes do produto, por causa do
/// ruído de UTM. É o vão real entre estribos vizinhos, e não o passo digitado por zona.
pub(crate) fn posicoes_dos_estribos(pose: &PoseDoPrisma, conjuntos: &[ConjuntoDaPeca]) -> Vec<f64> {
    let eixo_l = cruz(pose.a, pose.b);
    let mut posicoes = Vec::new();
    for c in conjuntos {
        let estribo = matches!(
            c.papel,
            PapelNaPeca::EstriboInicio | PapelNaPeca::EstriboMeio | PapelNaPeca::EstriboFim
        );
        if !estribo {
            continue;
        }
        let origem = c.novo.origem_m;
        let ao_longo_m = (origem[0] - pose.origem_m[0]) * eixo_l[0]
            + (origem[1] - pose.origem_m[1]) * eixo_l[1]
            + (origem[2] - pose.origem_m[2]) * eixo_l[2];
        let distribuicao = c.novo.distribuicao;
        let inicio = ao_longo_m * CM_POR_M + distribuicao.inicio_cm;
        posicoes.extend((0..distribuicao.n).map(|k| inicio + f64::from(k) * distribuicao.passo_cm));
    }
    posicoes
}

/// Avisos de um pilar retangular armado. Sem barra longitudinal na fileira inferior, não há o que conferir (lista vazia).
pub(crate) fn do_pilar(
    prisma: &Prisma,
    pose: &PoseDoPrisma,
    p: &PedidoPrisma,
    conjuntos: &[ConjuntoDaPeca],
    brita_mm: f64,
    apoio: Apoio,
) -> Vec<Aviso> {
    let Some(inferior) = p.inferior else {
        return Vec::new();
    };
    let dados = DadosPilar {
        largura_cm: prisma.largura_cm,
        altura_cm: prisma.altura_cm,
        cobrimento_cm: p.cobrimento_cm,
        aco: p.aco,
        barra: inferior.bitola,
        n: inferior.n,
        inter: p.pele.map_or(0, |pele| pele.n_por_lado),
        aco_estribo: p.estribos.aco,
        estribo: p.estribos.bitola,
        posicoes_estribos_cm: posicoes_dos_estribos(pose, conjuntos),
        espera_cm: p.espera_cm,
        emenda_no_pe: apoio.emenda_no_pe,
        brita_mm,
        sobre_sapata: apoio.sobre_sapata,
    };
    avisos_do_pilar(&dados)
}

/// Avisos de uma viga retangular armada: fileiras, pele, estribos e brita.
pub(crate) fn da_viga(
    prisma: &Prisma,
    pose: &PoseDoPrisma,
    p: &PedidoPrisma,
    conjuntos: &[ConjuntoDaPeca],
    brita_mm: f64,
) -> Vec<Aviso> {
    let barras = |f: aco_lista::peca::FileiraLongitudinal| Barras {
        bitola: f.bitola,
        n: f.n,
    };
    let dados = DadosViga {
        largura_cm: prisma.largura_cm,
        altura_cm: prisma.altura_cm,
        cobrimento_cm: p.cobrimento_cm,
        aco: p.aco,
        inferior: p.inferior.map(barras),
        superior: p.superior.map(barras),
        pele: p.pele.map(|pele| Barras {
            bitola: pele.bitola,
            n: pele.n_por_lado,
        }),
        aco_estribo: p.estribos.aco,
        estribo: p.estribos.bitola,
        posicoes_estribos_cm: posicoes_dos_estribos(pose, conjuntos),
        brita_mm,
    };
    avisos_da_viga(&dados)
}

/// Passo, linhas com barra e bitola de uma direção de uma face da peça, pelo papel e pela direção (`segunda`). O passo e as
/// linhas vêm dos resumos da biblioteca, nunca dos conjuntos (a emenda alternada dobra o passo deles). Linhas com barra são
/// as linhas menos as vazias, e zero se a face não tem barra. `None` se a peça não tem essa direção.
fn direcao_da_peca(
    peca: &PecaArmada,
    papel: PapelArmado,
    segunda: bool,
    bitola: Bitola,
) -> Option<DirecaoDaFace> {
    let resumo = peca
        .resumos
        .iter()
        .find(|r| r.papel == papel && r.resumo.segunda_direcao == segunda)?
        .resumo;
    let linhas_com_barra = if resumo.barras_por_face == 0 {
        0
    } else {
        resumo.linhas.saturating_sub(resumo.linhas_vazias)
    };
    Some(DirecaoDaFace {
        bitola,
        passo_cm: resumo.passo_cm,
        linhas_com_barra,
    })
}

/// Avisos de uma face de malha pedida (laje, ou sapata do muro): as duas direções do papel, com a camada de fora trocada se
/// `externa_e_a_2`. `principal` segue a regra de [`avisos_da_face`].
fn avisos_da_malha(
    peca: &PecaArmada,
    papel: PapelArmado,
    malha: &MalhaDeFace,
    espessura_cm: f64,
    cobrimento_cm: f64,
    aco: Aco,
    principal: Option<Camada>,
) -> Vec<Aviso> {
    let direcao_1 = direcao_da_peca(peca, papel, false, malha.direcao_1.bitola);
    let direcao_2 = malha
        .direcao_2
        .and_then(|d| direcao_da_peca(peca, papel, true, d.bitola));
    let (externa, interna) = if malha.externa_e_a_2 {
        (direcao_2, direcao_1)
    } else {
        (direcao_1, direcao_2)
    };
    avisos_da_face(&DadosDaFace {
        espessura_cm,
        cobrimento_cm,
        aco,
        externa,
        interna,
        principal,
    })
}

/// Avisos de uma laje: a face do contorno e a oposta, cada uma sozinha (sem principal), juntas pelo pior de cada código.
pub(crate) fn da_laje(espessura_cm: f64, p: &PedidoLaje, peca: &PecaArmada) -> Vec<Aviso> {
    let faces = [
        (p.face_do_contorno, PapelArmado::LajeContorno),
        (p.face_oposta, PapelArmado::LajeOposta),
    ];
    let avisos = faces.into_iter().filter_map(|(malha, papel)| {
        malha.map(|m| avisos_da_malha(peca, papel, &m, espessura_cm, p.cobrimento_cm, p.aco, None))
    });
    piores(avisos.flatten())
}

/// Avisos das faces de uma parede: por face, a externa é a vertical (passo e número do primeiro conjunto de papel vertical) e
/// a interna é a horizontal (do resumo). A espessura é a menor de base e topo; a principal é a externa.
fn avisos_da_parede(
    parede: &Parede,
    cobrimento_cm: f64,
    aco: Aco,
    mais: Option<&FaceDaParede>,
    menos: Option<&FaceDaParede>,
    peca: &PecaArmada,
) -> Vec<Aviso> {
    let espessura_cm = parede.espessura_base_cm.min(parede.espessura_topo_cm);
    let faces = [
        (
            mais,
            PapelArmado::ParedeMaisVertical,
            PapelArmado::ParedeMaisHorizontal,
        ),
        (
            menos,
            PapelArmado::ParedeMenosVertical,
            PapelArmado::ParedeMenosHorizontal,
        ),
    ];
    let avisos = faces.into_iter().filter_map(|(face, papel_v, papel_h)| {
        face.map(|f| {
            let externa =
                peca.conjuntos
                    .iter()
                    .find(|c| c.papel == papel_v)
                    .map(|c| DirecaoDaFace {
                        bitola: f.vertical,
                        passo_cm: c.novo.distribuicao.passo_cm,
                        linhas_com_barra: c.novo.distribuicao.n,
                    });
            let interna = direcao_da_peca(peca, papel_h, false, f.horizontal);
            avisos_da_face(&DadosDaFace {
                espessura_cm,
                cobrimento_cm,
                aco,
                externa,
                interna,
                principal: Some(Camada::Externa),
            })
        })
    });
    piores(avisos.flatten())
}

/// Avisos de uma parede do IFC, pela mesma regra da parede do muro (sem sapata).
pub(crate) fn da_parede(parede: &Parede, p: &PedidoParede, peca: &PecaArmada) -> Vec<Aviso> {
    avisos_da_parede(
        parede,
        p.cobrimento_cm,
        p.aco,
        p.face_mais.as_ref(),
        p.face_menos.as_ref(),
        peca,
    )
}

/// Avisos de um muro: a parede, mais as malhas superior e inferior da sapata (a direção 1 são as transversais, por isso a
/// principal é a externa), tudo pelo pior de cada código.
pub(crate) fn do_muro(muro: &Muro, p: &PedidoMuro, peca: &PecaArmada) -> Vec<Aviso> {
    let parede = avisos_da_parede(
        &muro.parede,
        p.cobrimento_cm,
        p.aco,
        p.face_mais.as_ref(),
        p.face_menos.as_ref(),
        peca,
    );
    let sapatas = [
        (p.sapata_superior, PapelArmado::SapataSuperior),
        (p.sapata_inferior, PapelArmado::SapataInferior),
    ];
    let da_sapata = sapatas.into_iter().filter_map(|(malha, papel)| {
        malha.map(|m| {
            avisos_da_malha(
                peca,
                papel,
                &m,
                muro.espessura_sapata_cm,
                p.cobrimento_cm,
                p.aco,
                Some(Camada::Externa),
            )
        })
    });
    piores(parede.into_iter().chain(da_sapata.flatten()))
}

/// Avisos de uma sapata isolada: pontas da malha, altura do bloco, bitolas e, com arranque, o do pilar. O arranque só entra
/// se o pilar tem barras inferiores.
pub(crate) fn da_sapata(sapata: &Sapata, p: &PedidoSapata) -> Vec<Aviso> {
    let direcao_1 = p.malha.direcao_1.bitola;
    let direcao_2 = p.malha.direcao_2.map_or(direcao_1, |d| d.bitola);
    let arranque = p.pilar.and_then(|pilar| {
        pilar.inferior.map(|barra| DadosArranque {
            cobrimento_cm: pilar.cobrimento_cm,
            aco_estribo: pilar.aco_estribo,
            estribo: pilar.estribo,
            barra: barra.bitola,
        })
    });
    let dados = DadosSapata {
        altura_bloco_cm: sapata.altura_bloco_cm,
        cobrimento_cm: p.cobrimento_cm,
        aco: p.aco,
        direcao_1,
        direcao_2,
        dobrada: p.malha.dobra_na_borda,
        arranque,
    };
    avisos_da_sapata(&dados)
}

/// Artigo do aviso de uma peça: «no» para pilar e muro (masculinos), «na» para os outros tipos.
pub(crate) const fn artigo(tipo: TipoArmacao) -> &'static str {
    match tipo {
        TipoArmacao::Pilar | TipoArmacao::Muro => "no",
        _ => "na",
    }
}

/// Linhas de mensagem de uma peça: uma por aviso, `TRS_ARMAR: aviso no|na {nome} {id}: {texto}`, e a frase final no fim. Sem
/// aviso, nenhuma linha. «no» para pilar e muro; «na» para os outros tipos.
pub(crate) fn linhas_de_uma(
    tipo: TipoArmacao,
    nome: &str,
    id: &str,
    avisos: &[Aviso],
) -> Vec<String> {
    if avisos.is_empty() {
        return Vec::new();
    }
    let mut linhas: Vec<String> = avisos
        .iter()
        .map(|aviso| {
            format!(
                "{COMANDO}: aviso {} {nome} {id}: {}",
                artigo(tipo),
                aviso.texto()
            )
        })
        .collect();
    linhas.push(FRASE_FINAL.to_owned());
    linhas
}

#[cfg(test)]
mod testes;

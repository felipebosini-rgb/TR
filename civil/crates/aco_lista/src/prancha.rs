//! Aço de cada prancha (Parte 7A): quanto aço cabe em cada folha, e o que sobra fora delas.
//!
//! Espelha, função por função, o protótipo do diretor (`prototipo/prancha.py` da Parte 7A). Uma
//! posição da lista tem um ou mais conjuntos de barras (`dividir_eixos`); cada conjunto vai para uma
//! única prancha. Regras, em português simples:
//!
//! - Conjunto: é o mesmo índice de `conjuntos_da_lista`. Tamanho = número de barras.
//! - Dono do conjunto = o 1º pedido, na ordem dada, que o mostra e em que ele conta. `contam` `None`
//!   quer dizer todos os conjuntos mostrados; um índice em `contam` que não está em `mostrados` não faz
//!   nada. O conjunto conta inteiro, numa prancha só.
//! - `sem_barra`: posições sem eixo (avulsas ou IFC ilegível) que o usuário pôs na folha. Dono = o 1º
//!   pedido que a lista.
//! - Quantidade da posição numa prancha: se todos os conjuntos dela têm o mesmo dono (ou nenhum tem
//!   dono, para a sobra), vale a quantidade adotada (com o `VAR.`). Senão, a soma das barras dos
//!   conjuntos daquele dono.
//! - `linhas`: na ordem da lista, a posição que tem quantidade, `ver` ou `barras_sem_prancha`. `ver` são
//!   as OUTRAS pranchas donas de conjuntos que esta mostra (e, para uma posição sem barra que esta lista,
//!   a prancha dona dela), em ordem crescente e sem repetir. `barras_sem_prancha` são as barras de
//!   conjuntos mostrados aqui e sem dono: é a vizinha do clique na peça.
//! - `lista` de cada prancha e `sobra`: uma `PosicaoLista` por posição com quantidade > 0, na ordem da
//!   lista, sem avisos. Posição inteira é um clone. Posição dividida é um clone com a quantidade do
//!   pedaço, `quant_modelo = None`, `ajustada` se houver `c_unt_modelo_cm` ou `bitola_modelo`, e só os
//!   eixos e conjuntos daquele dono.
//! - Erros, pedido a pedido: antes os `mostrados`, depois os `sem_barra`.
//! - Avisos, nesta ordem: (a) posição dividida cuja quantidade adotada difere da soma das barras; (b)
//!   conjuntos sem dono, com as barras e as posições (até 10 N); (c) posições sem barra e sem dono.
//!   Sem pedidos, (a) não se aplica e (b) e (c) saem.

use std::collections::BTreeMap;
use std::fmt;

use crate::corte::dividir_eixos;
use crate::{ListaDeFerros, PosicaoLista};

/// Número máximo de posições listadas num aviso; o resto vai como ` e mais {r}`.
const LIMITE_POSICOES_AVISO: usize = 10;

/// Pedido de uma prancha: quais conjuntos ela mostra, em quais ela conta e quais posições sem barra
/// ela traz.
///
/// `mostrados` e `contam` são índices da lista COMPLETA passada a [`distribuir_aco`] (os de
/// `conjuntos_da_lista` sobre ela). Nunca corte uma lista filtrada e use o índice dela: ele aponta
/// para outro conjunto. `nome` é texto livre digitado pelo usuário. `ver` traz índices de pranchas:
/// quem escreve «ver prancha X» usa o `nome` daquele índice. Nome vazio ou repetido é recusado por
/// quem chama (7C), não aqui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoPrancha {
    /// Nome da prancha (sai nos resultados). Texto livre; vazio ou repetido é recusado por quem chama.
    pub nome: String,
    /// Índices dos conjuntos de `conjuntos_da_lista` sobre a lista completa que a prancha mostra.
    pub mostrados: Vec<usize>,
    /// Índices dos conjuntos (também da lista completa) em que a prancha conta; `None` quer dizer
    /// todos os mostrados.
    pub contam: Option<Vec<usize>>,
    /// Posições (`N`) sem eixo que o usuário pôs na folha.
    pub sem_barra: Vec<u32>,
}

/// Linha de uma posição numa prancha: o que a folha mostra dela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaPrancha {
    /// Número da posição (`N`).
    pub pos: u32,
    /// Quantidade de barras desta posição na prancha.
    pub quantidade: u32,
    /// Pranchas (índices em `AcoDasPranchas::pranchas`) donas de conjuntos que esta mostra.
    pub ver: Vec<usize>,
    /// Barras de conjuntos mostrados aqui que não têm dono.
    pub barras_sem_prancha: u32,
}

/// Aço de uma prancha: a lista dela e as linhas para a folha.
#[derive(Debug, Clone, PartialEq)]
pub struct AcoDaPrancha {
    /// Nome da prancha, como pedido.
    pub nome: String,
    /// Lista de aço da prancha (uma posição por N com quantidade).
    pub lista: ListaDeFerros,
    /// Linhas para a folha, na ordem da lista.
    pub linhas: Vec<LinhaPrancha>,
}

/// Resultado da distribuição: uma entrada por prancha, a sobra fora das pranchas e os avisos.
#[derive(Debug, Clone, PartialEq)]
pub struct AcoDasPranchas {
    /// Aço de cada prancha, na ordem dos pedidos.
    pub pranchas: Vec<AcoDaPrancha>,
    /// Aço que não cabe em nenhuma prancha.
    pub sobra: ListaDeFerros,
    /// Número de conjuntos sem dono (fora de todas as pranchas).
    pub conjuntos_sem_prancha: u32,
    /// Avisos, uma linha cada, na ordem (a), (b), (c).
    pub avisos: Vec<String>,
}

/// Erros do pedido de pranchas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroPrancha {
    /// Um `mostrados` aponta para conjunto que não existe; traz o índice.
    ConjuntoInexistente(usize),
    /// Um `sem_barra` aponta para posição que não existe na lista; traz o N.
    PosicaoInexistente(u32),
    /// Um `sem_barra` aponta para posição com barras (tem eixo); traz o N.
    PosicaoComBarras(u32),
}

impl fmt::Display for ErroPrancha {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConjuntoInexistente(c) => write!(f, "conjunto {c} não existe na lista"),
            Self::PosicaoInexistente(n) => write!(f, "posição N{n} não existe na lista"),
            Self::PosicaoComBarras(n) => {
                write!(f, "posição N{n} tem barras: não é posição sem barra")
            }
        }
    }
}

impl std::error::Error for ErroPrancha {}

/// Conjunto de barras da lista com a posição a que pertence (índice em `posicoes`) e o dono.
struct Conjunto {
    pos_idx: usize,
    barras: Vec<Vec<[f64; 3]>>,
    dono: Option<usize>,
}

impl Conjunto {
    fn n(&self) -> u32 {
        u32::try_from(self.barras.len()).unwrap_or(u32::MAX)
    }
}

/// Conjuntos da lista, na ordem de `conjuntos_da_lista` (mesma divisão por `dividir_eixos`).
fn conjuntos_de(lista: &ListaDeFerros) -> Vec<Conjunto> {
    let mut saida = Vec::new();
    for (i, p) in lista.posicoes.iter().enumerate() {
        if p.eixos.is_empty() {
            continue;
        }
        for barras in dividir_eixos(&p.eixos, &p.conjuntos) {
            saida.push(Conjunto {
                pos_idx: i,
                barras,
                dono: None,
            });
        }
    }
    saida
}

/// Posição dividida: os donos dos conjuntos dela não são todos iguais.
fn dividida(donos: &[Option<usize>]) -> bool {
    match donos.first() {
        Some(primeiro) => donos.iter().any(|d| d != primeiro),
        None => false,
    }
}

/// Lista de N com o limite de `LIMITE_POSICOES_AVISO`, depois ` e mais {r}`.
fn lista_de_n(ns: &[u32]) -> String {
    let mut texto = ns
        .iter()
        .take(LIMITE_POSICOES_AVISO)
        .map(|n| format!("N{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    if ns.len() > LIMITE_POSICOES_AVISO {
        texto.push_str(&format!(" e mais {}", ns.len() - LIMITE_POSICOES_AVISO));
    }
    texto
}

/// Posição de uma prancha (ou da sobra) com quantidade `qd` para o dono `dono`. Posição inteira é
/// clone; dividida recebe só os conjuntos do dono.
fn peca(
    p: &PosicaoLista,
    conjuntos: &[Conjunto],
    pos_idx: usize,
    qd: u32,
    dono: Option<usize>,
    parte: bool,
) -> PosicaoLista {
    let mut nova = p.clone();
    nova.quantidade = qd;
    if parte {
        let proprios: Vec<&Conjunto> = conjuntos
            .iter()
            .filter(|c| c.pos_idx == pos_idx && c.dono == dono)
            .collect();
        nova.quant_modelo = None;
        nova.ajustada = p.c_unt_modelo_cm.is_some() || p.bitola_modelo.is_some();
        nova.eixos = proprios
            .iter()
            .flat_map(|c| c.barras.iter().cloned())
            .collect();
        nova.conjuntos = proprios.iter().map(|c| c.n()).collect();
    }
    nova
}

/// Distribui o aço da lista pelas pranchas pedidas.
///
/// # Errors
/// `ConjuntoInexistente` se um `mostrados` passa do número de conjuntos; `PosicaoInexistente` e
/// `PosicaoComBarras` para um `sem_barra` que não existe ou tem barras. Os erros saem na ordem dos
/// pedidos, primeiro `mostrados`, depois `sem_barra`.
pub fn distribuir_aco(
    lista: &ListaDeFerros,
    pedidos: &[PedidoPrancha],
) -> Result<AcoDasPranchas, ErroPrancha> {
    let mut conjuntos = conjuntos_de(lista);
    let total = conjuntos.len();
    let mut dono_sem_barra: BTreeMap<u32, usize> = BTreeMap::new();
    for (k, pd) in pedidos.iter().enumerate() {
        if let Some(&c) = pd.mostrados.iter().find(|&&c| c >= total) {
            return Err(ErroPrancha::ConjuntoInexistente(c));
        }
        for &c in &pd.mostrados {
            let conta = pd.contam.as_ref().is_none_or(|v| v.contains(&c));
            if let Some(cj) = conjuntos.get_mut(c)
                && cj.dono.is_none()
                && conta
            {
                cj.dono = Some(k);
            }
        }
        for &s in &pd.sem_barra {
            let Some(p) = lista.posicoes.iter().find(|p| p.pos == s) else {
                return Err(ErroPrancha::PosicaoInexistente(s));
            };
            if !p.eixos.is_empty() {
                return Err(ErroPrancha::PosicaoComBarras(s));
            }
            dono_sem_barra.entry(s).or_insert(k);
        }
    }

    let mut donos_pos: Vec<Vec<Option<usize>>> = vec![Vec::new(); lista.posicoes.len()];
    for cj in &conjuntos {
        if let Some(v) = donos_pos.get_mut(cj.pos_idx) {
            v.push(cj.dono);
        }
    }
    let donos_de = |i: usize| -> &[Option<usize>] { donos_pos.get(i).map_or(&[], Vec::as_slice) };
    let quantidade = |i: usize, k: Option<usize>| -> u32 {
        let Some(p) = lista.posicoes.get(i) else {
            return 0;
        };
        let donos = donos_de(i);
        if donos.is_empty() {
            return if dono_sem_barra.get(&p.pos).copied() == k {
                p.quantidade
            } else {
                0
            };
        }
        if donos.iter().all(|d| *d == k) {
            return p.quantidade;
        }
        conjuntos
            .iter()
            .filter(|c| c.pos_idx == i && c.dono == k)
            .map(Conjunto::n)
            .sum()
    };

    let mut pranchas: Vec<AcoDaPrancha> = Vec::with_capacity(pedidos.len());
    for (k, pd) in pedidos.iter().enumerate() {
        let mut mostrados = pd.mostrados.clone();
        mostrados.sort_unstable();
        mostrados.dedup();
        let mut linhas: Vec<LinhaPrancha> = Vec::new();
        let mut posicoes: Vec<PosicaoLista> = Vec::new();
        for (i, p) in lista.posicoes.iter().enumerate() {
            let vis: Vec<usize> = mostrados
                .iter()
                .copied()
                .filter(|&c| conjuntos.get(c).is_some_and(|cj| cj.pos_idx == i))
                .collect();
            let qd = quantidade(i, Some(k));
            let mut ver: Vec<usize> = vis
                .iter()
                .filter_map(|&c| conjuntos.get(c).and_then(|cj| cj.dono))
                .filter(|&d| d != k)
                .collect();
            ver.sort_unstable();
            ver.dedup();
            let sem: u32 = vis
                .iter()
                .filter_map(|&c| conjuntos.get(c))
                .filter(|cj| cj.dono.is_none())
                .map(Conjunto::n)
                .sum();
            if pd.sem_barra.contains(&p.pos)
                && let Some(&d) = dono_sem_barra.get(&p.pos)
                && d != k
            {
                ver = vec![d];
            }
            if qd > 0 || !ver.is_empty() || sem > 0 {
                linhas.push(LinhaPrancha {
                    pos: p.pos,
                    quantidade: qd,
                    ver,
                    barras_sem_prancha: sem,
                });
            }
            if qd > 0 {
                posicoes.push(peca(p, &conjuntos, i, qd, Some(k), dividida(donos_de(i))));
            }
        }
        pranchas.push(AcoDaPrancha {
            nome: pd.nome.clone(),
            lista: ListaDeFerros {
                posicoes,
                avisos: Vec::new(),
            },
            linhas,
        });
    }

    let mut sobra_posicoes: Vec<PosicaoLista> = Vec::new();
    for (i, p) in lista.posicoes.iter().enumerate() {
        let qd = quantidade(i, None);
        if qd > 0 {
            sobra_posicoes.push(peca(p, &conjuntos, i, qd, None, dividida(donos_de(i))));
        }
    }

    let mut avisos: Vec<String> = Vec::new();
    for (i, p) in lista.posicoes.iter().enumerate() {
        let barras: u32 = conjuntos
            .iter()
            .filter(|c| c.pos_idx == i)
            .map(Conjunto::n)
            .sum();
        if dividida(donos_de(i)) && p.quantidade != barras {
            avisos.push(format!(
                "N{}: a quantidade ajustada ({}) só vale com todo o aço numa prancha; usadas as {} barras do modelo",
                p.pos, p.quantidade, barras
            ));
        }
    }

    let sem_dono: Vec<&Conjunto> = conjuntos.iter().filter(|c| c.dono.is_none()).collect();
    let conjuntos_sem_prancha = u32::try_from(sem_dono.len()).unwrap_or(u32::MAX);
    if !sem_dono.is_empty() {
        let barras_sem: u32 = sem_dono.iter().map(|c| c.n()).sum();
        let mut posicoes_sem: Vec<u32> = Vec::new();
        for c in &sem_dono {
            if let Some(p) = lista.posicoes.get(c.pos_idx)
                && !posicoes_sem.contains(&p.pos)
            {
                posicoes_sem.push(p.pos);
            }
        }
        let rotulo_conj = if conjuntos_sem_prancha == 1 {
            "conjunto"
        } else {
            "conjuntos"
        };
        let rotulo_barra = if barras_sem == 1 { "barra" } else { "barras" };
        avisos.push(format!(
            "{} {}, {} {}, fora de todas as pranchas: {}",
            conjuntos_sem_prancha,
            rotulo_conj,
            barras_sem,
            rotulo_barra,
            lista_de_n(&posicoes_sem)
        ));
    }

    let sem_barra_fora: Vec<u32> = lista
        .posicoes
        .iter()
        .filter(|p| p.eixos.is_empty() && !dono_sem_barra.contains_key(&p.pos))
        .map(|p| p.pos)
        .collect();
    if !sem_barra_fora.is_empty() {
        avisos.push(format!(
            "posições sem barra no modelo fora das pranchas: {}",
            lista_de_n(&sem_barra_fora)
        ));
    }

    Ok(AcoDasPranchas {
        pranchas,
        sobra: ListaDeFerros {
            posicoes: sobra_posicoes,
            avisos: Vec::new(),
        },
        conjuntos_sem_prancha,
        avisos,
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::{Aco, Bitola};

    /// Posição com um eixo fictício por barra de cada conjunto.
    fn posicao(pos: u32, quantidade: u32, conjuntos: &[u32]) -> PosicaoLista {
        let total: u32 = conjuntos.iter().sum();
        PosicaoLista {
            pos,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            quantidade,
            c_unt_cm: 500,
            formato: "00".to_owned(),
            parametros_cm: vec![('A', 500)],
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: (0..total)
                .map(|_| vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0]])
                .collect(),
            conjuntos: conjuntos.to_vec(),
        }
    }

    fn lista(posicoes: Vec<PosicaoLista>) -> ListaDeFerros {
        ListaDeFerros {
            posicoes,
            avisos: Vec::new(),
        }
    }

    fn pedido(
        nome: &str,
        mostrados: &[usize],
        contam: Option<&[usize]>,
        sem: &[u32],
    ) -> PedidoPrancha {
        PedidoPrancha {
            nome: nome.to_owned(),
            mostrados: mostrados.to_vec(),
            contam: contam.map(<[usize]>::to_vec),
            sem_barra: sem.to_vec(),
        }
    }

    fn pares(p: &PosicaoLista) -> (u32, u32) {
        (p.pos, p.quantidade)
    }

    #[test]
    fn compra_do_plano_conta_uma_vez_e_soma_o_peso() {
        let l = lista(vec![posicao(1, 21, &[21])]);
        let pedidos = [pedido("P1", &[0], None, &[]), pedido("P2", &[0], None, &[])];
        let r = distribuir_aco(&l, &pedidos).expect("distribuição");
        assert_eq!(
            r.pranchas[0]
                .lista
                .posicoes
                .iter()
                .map(pares)
                .collect::<Vec<_>>(),
            vec![(1, 21)]
        );
        assert!(r.pranchas[1].lista.posicoes.is_empty());
        assert_eq!(
            r.pranchas[1].linhas,
            vec![LinhaPrancha {
                pos: 1,
                quantidade: 0,
                ver: vec![0],
                barras_sem_prancha: 0,
            }]
        );
        let resumo = r.pranchas[0].lista.resumo(0.0).expect("resumo");
        let kg: f64 = resumo.por_aco.iter().map(|t| t.massa_sem_perda_kg).sum();
        assert!((kg - 101.1).abs() <= 0.1, "massa {kg} kg");
        assert!(r.avisos.is_empty(), "avisos {:?}", r.avisos);
    }

    #[test]
    fn var_inteira_fica_numa_prancha_e_dividida_avisa() {
        let l = lista(vec![posicao(2, 15, &[12, 6])]);
        let inteira = distribuir_aco(&l, &[pedido("P1", &[0, 1], None, &[])]).expect("inteira");
        assert_eq!(
            inteira.pranchas[0]
                .lista
                .posicoes
                .iter()
                .map(pares)
                .collect::<Vec<_>>(),
            vec![(2, 15)]
        );
        assert!(inteira.avisos.is_empty(), "avisos {:?}", inteira.avisos);

        let dividida = distribuir_aco(
            &l,
            &[pedido("P1", &[0], None, &[]), pedido("P2", &[1], None, &[])],
        )
        .expect("dividida");
        assert_eq!(
            dividida.pranchas[0]
                .lista
                .posicoes
                .iter()
                .map(pares)
                .collect::<Vec<_>>(),
            vec![(2, 12)]
        );
        assert_eq!(
            dividida.pranchas[1]
                .lista
                .posicoes
                .iter()
                .map(pares)
                .collect::<Vec<_>>(),
            vec![(2, 6)]
        );
        assert_eq!(
            dividida.avisos,
            vec!["N2: a quantidade ajustada (15) só vale com todo o aço numa prancha; usadas as 18 barras do modelo".to_owned()]
        );
    }

    #[test]
    fn sem_barra_na_folha_e_conjunto_fora_vao_para_a_sobra() {
        let l = lista(vec![posicao(1, 2, &[2]), posicao(5, 9, &[])]);
        let r = distribuir_aco(&l, &[pedido("P1", &[], None, &[5])]).expect("sem barra");
        assert_eq!(
            r.pranchas[0].linhas,
            vec![LinhaPrancha {
                pos: 5,
                quantidade: 9,
                ver: Vec::new(),
                barras_sem_prancha: 0,
            }]
        );
        assert_eq!(
            r.sobra.posicoes.iter().map(pares).collect::<Vec<_>>(),
            vec![(1, 2)]
        );
        assert_eq!(r.conjuntos_sem_prancha, 1);
        assert_eq!(
            r.avisos,
            vec!["1 conjunto, 2 barras, fora de todas as pranchas: N1".to_owned()]
        );
    }

    #[test]
    fn sem_pedidos_saem_so_os_avisos_b_e_c() {
        let l = lista(vec![posicao(1, 2, &[2]), posicao(5, 9, &[])]);
        let r = distribuir_aco(&l, &[]).expect("sem pedidos");
        assert!(r.pranchas.is_empty());
        assert_eq!(
            r.avisos,
            vec![
                "1 conjunto, 2 barras, fora de todas as pranchas: N1".to_owned(),
                "posições sem barra no modelo fora das pranchas: N5".to_owned(),
            ]
        );
    }

    #[test]
    fn erros_saem_pedido_a_pedido_primeiro_mostrados() {
        let l = lista(vec![posicao(1, 2, &[2]), posicao(5, 9, &[])]);
        assert_eq!(
            distribuir_aco(&l, &[pedido("P1", &[7], None, &[99])]).map(|_| ()),
            Err(ErroPrancha::ConjuntoInexistente(7))
        );
        assert_eq!(
            distribuir_aco(&l, &[pedido("P1", &[], None, &[99])]).map(|_| ()),
            Err(ErroPrancha::PosicaoInexistente(99))
        );
        assert_eq!(
            distribuir_aco(&l, &[pedido("P1", &[], None, &[1])]).map(|_| ()),
            Err(ErroPrancha::PosicaoComBarras(1))
        );
    }

    #[test]
    fn peca_dividida_fica_ajustada_com_so_um_dos_modelos() {
        let mut p = posicao(3, 15, &[12, 6]);
        p.c_unt_modelo_cm = Some(500);
        let r = distribuir_aco(
            &lista(vec![p]),
            &[pedido("P1", &[0], None, &[]), pedido("P2", &[1], None, &[])],
        )
        .expect("dividida");
        for prancha in &r.pranchas {
            let peca = prancha.lista.posicoes.first().expect("pedaço");
            assert!(peca.ajustada, "pedaço sem a marca VAR.");
            assert_eq!(peca.quant_modelo, None);
        }
    }

    #[test]
    fn lista_de_n_corta_em_dez() {
        let onze: Vec<u32> = (1..=11).collect();
        assert_eq!(
            lista_de_n(&onze),
            "N1, N2, N3, N4, N5, N6, N7, N8, N9, N10 e mais 1"
        );
        assert_eq!(lista_de_n(&[1, 4]), "N1, N4");
    }

    #[test]
    fn dividida_so_com_donos_diferentes() {
        assert!(!dividida(&[]));
        assert!(!dividida(&[Some(0), Some(0)]));
        assert!(dividida(&[Some(0), Some(1)]));
        assert!(dividida(&[Some(0), None]));
    }
}

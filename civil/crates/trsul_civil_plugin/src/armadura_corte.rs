//! Corte de armaduras no desenho (Etapa 6B, Parte 2B-1): funções puras, sem `HostApi`.
//!
//! `camada_bitola` e `ler_posicoes` servem ao `TRS_ARMADURA3D`. `desenhar_corte` e `camada_corte`
//! ficam prontas e testadas para o `TRS_ARMADURACORTE` (Parte 2B-2), que ainda não tem comando:
//! por isso o `allow(dead_code)` nesses itens, e só neles.

use std::collections::BTreeSet;

use aco_lista::corte::{ChamadaCorte, ConjuntoNoCorte};

/// Altura do texto do corte por unidade de escala: 1:50 dá 0,125 m.
#[allow(dead_code)]
pub(crate) const ALTURA_TEXTO_POR_ESCALA: f64 = 0.0025;
/// Raio mínimo de ponto cortado e de topo, por unidade de escala: 1:50 dá 0,01 m.
#[allow(dead_code)]
const RAIO_MINIMO_POR_ESCALA: f64 = 0.0002;
/// Altura do título, em alturas de texto.
#[allow(dead_code)]
const FATOR_TITULO: f64 = 1.5;
/// Distância do título abaixo do desenho, em alturas de texto.
#[allow(dead_code)]
const DESLOCAMENTO_TITULO: f64 = 2.5;
/// Maior diferença `b - a` aceita numa faixa `a-b` de `ler_posicoes`: `1-10000` (10 000 posições)
/// passa e `1-10001` é recusada.
const LIMITE_FAIXA: u32 = 10_000;

/// Desenho do corte em primitivas 2D, no sistema do desenho (metros, XY, sem rotação).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DesenhoCorte {
    /// Pontos cortados: centro e raio.
    pub pontos: Vec<([f64; 2], f64)>,
    /// Topos (barras vistas de ponta): centro e raio.
    pub topos: Vec<([f64; 2], f64)>,
    /// Linhas das barras, sem corte e cortadas.
    pub linhas: Vec<Vec<[f64; 2]>>,
    /// Chamadas com texto, linha de chamada e sequência.
    pub chamadas: Vec<ChamadaDesenho>,
    /// Título `CORTE <nome>`: canto inferior esquerdo do texto.
    pub titulo: ([f64; 2], String),
    /// Altura do título, 1,5 vez a altura do texto das chamadas.
    pub altura_titulo: f64,
    /// Canto inferior esquerdo da caixa de corte em coordenadas do corte, `(umin, vmin)`: é o
    /// valor subtraído de cada ponto antes de somar `insercao`. Serve à Parte 2B-2 para converter
    /// do desenho de volta para `(u, v)` sem refazer a caixa.
    pub origem_caixa: [f64; 2],
}

/// Uma chamada já no desenho.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChamadaDesenho {
    /// Identificador `N{pos}_{k}`.
    pub id: String,
    /// Texto da chamada.
    pub texto: String,
    /// Canto inferior esquerdo do texto.
    pub insercao: [f64; 2],
    /// Altura do texto.
    pub altura: f64,
    /// Linha de chamada, da ponta do texto até a âncora no elemento.
    pub linha_chamada: [[f64; 2]; 2],
    /// Sequência cortada da chamada (vazia na vista).
    pub sequencia: Vec<[f64; 2]>,
}

/// Camada de um diâmetro de barra: `ARM_` mais o diâmetro em milímetros com uma casa.
#[must_use]
pub(crate) fn camada_bitola(diametro_m: f64) -> String {
    format!("ARM_{:.1}", diametro_m * 1000.0)
}

/// Lê a lista de posições pedida pelo usuário, como `*`, `N1, n3-5; 9` ou `N3-N7`.
///
/// Devolve `(escolhidas, inexistentes)`, ambas ordenadas e sem repetição. Escolhidas são as que
/// existem em `existentes`; inexistentes são as pedidas que não existem (ignoradas). Erro se o texto
/// não tem nenhum item, se um item é inválido, se a faixa é invertida ou grande demais, ou se
/// nenhuma posição pedida existe.
pub(crate) fn ler_posicoes(
    texto: &str,
    existentes: &[u32],
) -> Result<(Vec<u32>, Vec<u32>), String> {
    let conhecidas: BTreeSet<u32> = existentes.iter().copied().collect();
    let mut pedidas: BTreeSet<u32> = BTreeSet::new();
    let mut itens = 0usize;
    for item in texto
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|t| !t.is_empty())
    {
        itens += 1;
        if item == "*" {
            pedidas.extend(conhecidas.iter().copied());
        } else {
            pedidas.extend(numeros_do_item(item)?);
        }
    }
    if itens == 0 {
        return Err("informe as posições, ex.: * ou N1, N3-N7".to_owned());
    }
    let escolhidas: Vec<u32> = pedidas
        .iter()
        .copied()
        .filter(|n| conhecidas.contains(n))
        .collect();
    if escolhidas.is_empty() {
        return Err("nenhuma das posições pedidas existe no desenho".to_owned());
    }
    let inexistentes: Vec<u32> = pedidas
        .iter()
        .copied()
        .filter(|n| !conhecidas.contains(n))
        .collect();
    Ok((escolhidas, inexistentes))
}

/// Números de um item: `N5` ou `5` (um número), `N3-N5` ou `3-5` (faixa, inclusive).
fn numeros_do_item(item: &str) -> Result<Vec<u32>, String> {
    match item.split_once('-') {
        None => numero(item)
            .map(|n| vec![n])
            .ok_or_else(|| format!("posição inválida: «{item}»")),
        Some((a, b)) => {
            let (Some(inicio), Some(fim)) = (numero(a), numero(b)) else {
                return Err(format!("faixa inválida: «{item}»"));
            };
            if inicio > fim {
                return Err(format!("faixa invertida: «{item}»"));
            }
            if fim - inicio >= LIMITE_FAIXA {
                return Err(format!("faixa grande demais: «{item}»"));
            }
            Ok((inicio..=fim).collect())
        }
    }
}

/// Número de posição com `N` ou `n` opcional na frente; só dígitos depois disso.
fn numero(texto: &str) -> Option<u32> {
    let digitos = texto
        .strip_prefix('N')
        .or_else(|| texto.strip_prefix('n'))
        .unwrap_or(texto);
    if digitos.is_empty() || !digitos.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digitos.parse::<u32>().ok()
}

/// Canto inferior esquerdo de um conjunto de pontos (mínimo de u e de v). Guarda só o mínimo: um
/// canto superior nunca entra, porque ele é sempre maior que o ponto de inserção do texto.
#[derive(Default)]
#[allow(dead_code)]
struct Caixa(Option<[f64; 2]>);

impl Caixa {
    fn inclui(&mut self, [x, y]: [f64; 2]) {
        self.0 = Some(match self.0 {
            None => [x, y],
            Some([a, b]) => [a.min(x), b.min(y)],
        });
    }
}

/// Desenha o corte no sistema do usuário.
///
/// `insercao` é o ponto do usuário: o canto inferior esquerdo da caixa de todos os pontos, linhas,
/// topos, linhas cortadas e textos vai para ele, sem rotação nem escala (1:1 em metros). A caixa
/// usa o mínimo de u e de v; o texto entra pelo seu ponto de inserção (o canto superior direito
/// do texto nunca é menor que ele, então não muda a caixa). A altura do texto é `0,0025 · escala`;
/// quem chama deve passar essa mesma altura a `posicionar_chamadas`. O título fica `2,5` alturas
/// abaixo de `insercao`.
///
/// O raio dos pontos e dos topos não entra na caixa: um ponto no canto pode ficar até o raio
/// além da inserção (0,01 m a 1:50, desprezível). Os pontos de `ConjuntoNoCorte::cortados` e
/// `topos` são todos transladados com a mesma conta, inclusive a sequência das chamadas.
#[allow(dead_code)]
pub(crate) fn desenhar_corte(
    elementos: &[ConjuntoNoCorte],
    chamadas: &[ChamadaCorte],
    insercao: [f64; 2],
    escala: f64,
    nome: &str,
) -> DesenhoCorte {
    let h = ALTURA_TEXTO_POR_ESCALA * escala;
    let raio_minimo = RAIO_MINIMO_POR_ESCALA * escala;

    let mut caixa = Caixa::default();
    for el in elementos {
        for p in el.cortados.iter().chain(&el.topos) {
            caixa.inclui(*p);
        }
        for linha in el.linhas.iter().chain(&el.linhas_cortadas) {
            for p in &linha.pontos {
                caixa.inclui(*p);
            }
        }
    }
    for ch in chamadas {
        caixa.inclui(ch.insercao);
    }
    let [umin, vmin] = caixa.0.unwrap_or([0.0, 0.0]);
    let [x0, y0] = insercao;
    let mover = |[u, v]: [f64; 2]| [x0 + (u - umin), y0 + (v - vmin)];
    let raio = |diametro_m: f64| (diametro_m / 2.0).max(raio_minimo);

    let mut pontos = Vec::new();
    let mut topos = Vec::new();
    let mut linhas = Vec::new();
    for el in elementos {
        let r = raio(el.diametro_m);
        pontos.extend(el.cortados.iter().map(|p| (mover(*p), r)));
        topos.extend(el.topos.iter().map(|p| (mover(*p), r)));
        for linha in el.linhas.iter().chain(&el.linhas_cortadas) {
            linhas.push(linha.pontos.iter().map(|p| mover(*p)).collect());
        }
    }

    let chamadas_desenho = chamadas
        .iter()
        .map(|ch| ChamadaDesenho {
            id: ch.id.clone(),
            texto: ch.texto.clone(),
            insercao: mover(ch.insercao),
            altura: h,
            linha_chamada: [mover(ch.ponta), mover(ch.ancora)],
            sequencia: ch.sequencia.iter().map(|p| mover(*p)).collect(),
        })
        .collect();

    DesenhoCorte {
        pontos,
        topos,
        linhas,
        chamadas: chamadas_desenho,
        titulo: ([x0, y0 - DESLOCAMENTO_TITULO * h], format!("CORTE {nome}")),
        altura_titulo: FATOR_TITULO * h,
        origem_caixa: [umin, vmin],
    }
}

/// Camada do corte para cada tipo: `barras` (linhas), `pontos` (pontos e topos) e `chamadas`
/// (textos, linhas de chamada, sequência e título). Tipo desconhecido vai para `ARM_CORTE_BARRAS`.
#[allow(dead_code)]
pub(crate) fn camada_corte(tipo: &str) -> &'static str {
    match tipo {
        "pontos" | "topos" => "ARM_CORTE_PONTOS",
        "chamadas" | "textos" | "titulo" => "ARM_CORTE_CHAMADAS",
        _ => "ARM_CORTE_BARRAS",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use aco_lista::corte::{Lado, LinhaCorte, TipoChamada};

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    fn perto2(a: [f64; 2], b: [f64; 2]) -> bool {
        perto(a[0], b[0]) && perto(a[1], b[1])
    }

    fn conjunto(
        diametro_m: f64,
        cortados: Vec<[f64; 2]>,
        topos: Vec<[f64; 2]>,
        linhas: Vec<Vec<[f64; 2]>>,
    ) -> ConjuntoNoCorte {
        ConjuntoNoCorte {
            indice: 0,
            pos: 1,
            diametro_m,
            c_unt_cm: 250,
            espacamento_cm: None,
            cortados,
            cortados_barra: Vec::new(),
            cortados_ordem: Vec::new(),
            linhas: linhas
                .into_iter()
                .map(|pontos| LinhaCorte {
                    pontos,
                    multiplicidade: 1,
                })
                .collect(),
            linhas_cortadas: Vec::new(),
            topos,
            visiveis: 0,
            em_vista: 0,
        }
    }

    fn chamada(
        texto: &str,
        insercao: [f64; 2],
        largura: f64,
        ponta: [f64; 2],
        ancora: [f64; 2],
    ) -> ChamadaCorte {
        ChamadaCorte {
            id: "N1_1".to_owned(),
            pos: 1,
            tipo: TipoChamada::Corte,
            quantidade: 1,
            texto: texto.to_owned(),
            elemento: 0,
            sequencia: Vec::new(),
            ancora,
            peca: 0,
            lado: Lado::Cima,
            fileira: 0,
            largura,
            insercao,
            ponta,
        }
    }

    #[test]
    fn camada_bitola_tem_uma_casa_decimal() {
        assert_eq!(camada_bitola(0.0125), "ARM_12.5");
        assert_eq!(camada_bitola(0.01), "ARM_10.0");
        assert_eq!(camada_bitola(0.008), "ARM_8.0");
        assert_eq!(camada_bitola(0.02), "ARM_20.0");
        assert_eq!(camada_bitola(0.016), "ARM_16.0");
    }

    #[test]
    fn posicoes_estrela_pega_todas() {
        let (ok, nao) = ler_posicoes("*", &[1, 2, 3]).expect("todas");
        assert_eq!(ok, vec![1, 2, 3]);
        assert!(nao.is_empty());
    }

    #[test]
    fn posicoes_lista_com_faixas_separadores_e_n_opcional() {
        let (ok, nao) = ler_posicoes("N1, n3-5; 9", &[1, 2, 3, 4, 5, 6]).expect("lista");
        assert_eq!(ok, vec![1, 3, 4, 5]);
        assert_eq!(nao, vec![9]);
        let (ok, _) = ler_posicoes("N3-N5", &[3, 4, 5, 6]).expect("faixa com N");
        assert_eq!(ok, vec![3, 4, 5]);
    }

    #[test]
    fn posicoes_sem_repeticao_e_faixa_de_um_so_numero() {
        let (ok, _) = ler_posicoes("1,1,N1,1-1", &[1, 2]).expect("repetidas");
        assert_eq!(ok, vec![1]);
        let (ok, _) = ler_posicoes("3-3", &[3]).expect("faixa de um");
        assert_eq!(ok, vec![3]);
    }

    #[test]
    fn posicoes_erros() {
        assert!(ler_posicoes("", &[1, 2]).is_err());
        assert!(ler_posicoes(" , ; ", &[1, 2]).is_err());
        assert!(ler_posicoes("N", &[1, 2]).is_err());
        assert!(ler_posicoes("x", &[1, 2]).is_err());
        assert!(ler_posicoes("5-3", &[3, 4, 5]).is_err());
        assert!(ler_posicoes("N9", &[1, 2]).is_err());
        assert!(ler_posicoes("*", &[]).is_err());
        assert!(ler_posicoes("1-99999", &[1, 2]).is_err());
        let vazio = ler_posicoes("", &[1, 2]).expect_err("vazio");
        assert!(vazio.contains("informe as posições"), "{vazio}");
    }

    #[test]
    fn numero_so_com_digitos_sem_sinal() {
        // `u32::from_str` aceita `+5`; a leitura da lista não.
        assert!(ler_posicoes("+5", &[5]).is_err());
        assert!(ler_posicoes("N+5", &[5]).is_err());
        assert!(ler_posicoes("5a", &[5]).is_err());
    }

    #[test]
    fn faixa_invertida_por_um_e_erro() {
        assert!(ler_posicoes("5-4", &[4, 5]).is_err());
        assert!(ler_posicoes("4-5", &[4, 5]).is_ok());
    }

    #[test]
    fn teto_da_faixa_aceita_10000_e_recusa_10001() {
        let (ok, _) = ler_posicoes("1-10000", &[1]).expect("10 000 posições passam");
        assert_eq!(ok, vec![1]);
        assert!(ler_posicoes("1-10001", &[1]).is_err());
    }

    #[test]
    fn translacao_leva_o_canto_do_conjunto_para_a_insercao() {
        let el = [conjunto(0.0125, vec![[10.0, 300.0]], vec![], vec![])];
        let d = desenhar_corte(&el, &[], [0.0, 0.0], 50.0, "A");
        let (centro, raio) = d.pontos[0];
        assert!(perto2(centro, [0.0, 0.0]));
        assert!(perto(raio, 0.01));
    }

    #[test]
    fn raio_do_ponto_pelo_diametro_quando_maior_que_o_minimo() {
        let el = [conjunto(0.025, vec![[0.0, 0.0]], vec![], vec![])];
        let d = desenhar_corte(&el, &[], [0.0, 0.0], 50.0, "A");
        assert!(perto(d.pontos[0].1, 0.0125));
    }

    #[test]
    fn topo_usa_o_raio_minimo_quando_o_diametro_e_pequeno() {
        let el = [conjunto(0.001, vec![], vec![[0.0, 0.0]], vec![])];
        let d = desenhar_corte(&el, &[], [0.0, 0.0], 50.0, "A");
        assert!(perto(d.topos[0].1, 0.01));
    }

    #[test]
    fn caixa_inclui_o_texto_da_chamada() {
        let el = [conjunto(0.0125, vec![[0.0, 0.0]], vec![], vec![])];
        let ch = [chamada("5N7", [-1.0, 0.5], 0.35, [-0.5, 0.6], [0.0, 0.0])];
        let d = desenhar_corte(&el, &ch, [100.0, 200.0], 50.0, "A");
        assert!(perto2(d.pontos[0].0, [101.0, 200.0]));
        assert!(perto2(d.chamadas[0].insercao, [100.0, 200.5]));
        assert!(perto(d.chamadas[0].altura, 0.125));
        assert!(perto2(d.origem_caixa, [-1.0, 0.0]));
    }

    #[test]
    fn topo_sozinho_e_transladado_com_a_inserção() {
        // Sem pontos cortados e sem chamadas: o topo define a caixa e vai para a inserção.
        let el = [conjunto(0.0125, vec![], vec![[10.0, 300.0]], vec![])];
        let d = desenhar_corte(&el, &[], [100.0, 200.0], 50.0, "A");
        assert!(perto2(d.topos[0].0, [100.0, 200.0]));
        assert!(perto2(d.origem_caixa, [10.0, 300.0]));
    }

    #[test]
    fn linha_cortada_define_o_minimo_da_caixa() {
        // A linha cortada tem u menor que o ponto cortado: a caixa tem de incluí-la.
        let mut el = conjunto(0.0125, vec![[10.0, 300.0]], vec![], vec![]);
        el.linhas_cortadas = vec![LinhaCorte {
            pontos: vec![[5.0, 302.0], [10.0, 302.0]],
            multiplicidade: 1,
        }];
        let d = desenhar_corte(&[el], &[], [100.0, 200.0], 50.0, "A");
        assert!(perto2(d.linhas[0][0], [100.0, 202.0]));
        assert!(perto2(d.origem_caixa, [5.0, 300.0]));
    }

    #[test]
    fn sequencia_da_chamada_leva_a_mesma_translacao() {
        let el = [conjunto(0.0125, vec![[0.0, 0.0]], vec![], vec![])];
        let mut ch = chamada("5N7", [-1.0, 0.5], 0.35, [-0.5, 0.6], [0.0, 0.0]);
        ch.sequencia = vec![[1.0, 0.0], [2.0, 1.0]];
        let d = desenhar_corte(&el, &[ch], [100.0, 200.0], 50.0, "A");
        assert!(perto2(d.chamadas[0].sequencia[0], [102.0, 200.0]));
        assert!(perto2(d.chamadas[0].sequencia[1], [103.0, 201.0]));
    }

    #[test]
    fn caixa_nao_inclui_o_canto_do_texto_alem_da_insercao() {
        // Um texto só: a caixa é o canto da inserção, e o texto fica na inserção do usuário.
        let el = [conjunto(0.0125, vec![[0.0, 0.0]], vec![], vec![])];
        let ch = [chamada("5N7", [0.0, 0.0], 0.35, [0.0, 0.0], [0.0, 0.0])];
        let d = desenhar_corte(&el, &ch, [100.0, 200.0], 50.0, "A");
        assert!(perto2(d.origem_caixa, [0.0, 0.0]));
        assert!(perto2(d.chamadas[0].insercao, [100.0, 200.0]));
    }

    #[test]
    fn linha_de_chamada_vai_da_ponta_a_ancora() {
        let el = [conjunto(0.0125, vec![[0.0, 0.0]], vec![], vec![])];
        let ch = [chamada("5N7", [-1.0, 0.5], 0.35, [-0.5, 0.6], [0.0, 0.0])];
        let d = desenhar_corte(&el, &ch, [100.0, 200.0], 50.0, "A");
        assert!(perto2(d.chamadas[0].linha_chamada[0], [100.5, 200.6]));
        assert!(perto2(d.chamadas[0].linha_chamada[1], [101.0, 200.0]));
    }

    #[test]
    fn titulo_fica_abaixo_do_desenho_com_altura_de_um_e_meio() {
        let d = desenhar_corte(&[], &[], [100.0, 200.0], 50.0, "A");
        assert_eq!(d.titulo.1, "CORTE A");
        assert!(perto2(d.titulo.0, [100.0, 199.6875]));
        assert!(perto(d.altura_titulo, 0.1875));
    }

    #[test]
    fn sem_elementos_so_sai_o_titulo() {
        let d = desenhar_corte(&[], &[], [0.0, 0.0], 50.0, "B");
        assert!(d.pontos.is_empty());
        assert!(d.topos.is_empty());
        assert!(d.linhas.is_empty());
        assert!(d.chamadas.is_empty());
        assert_eq!(d.titulo.1, "CORTE B");
    }

    #[test]
    fn linhas_passam_com_a_mesma_translacao() {
        let mut el = conjunto(
            0.0125,
            vec![[10.0, 300.0]],
            vec![],
            vec![vec![[10.0, 300.0], [12.0, 301.0]]],
        );
        el.linhas_cortadas = vec![LinhaCorte {
            pontos: vec![[10.0, 300.0], [10.0, 302.0]],
            multiplicidade: 1,
        }];
        let d = desenhar_corte(&[el], &[], [0.0, 0.0], 50.0, "A");
        assert_eq!(d.linhas.len(), 2);
        assert!(perto2(d.linhas[0][1], [2.0, 1.0]));
        assert!(perto2(d.linhas[1][1], [0.0, 2.0]));
    }

    #[test]
    fn camada_do_corte_por_tipo() {
        assert_eq!(camada_corte("barras"), "ARM_CORTE_BARRAS");
        assert_eq!(camada_corte("pontos"), "ARM_CORTE_PONTOS");
        assert_eq!(camada_corte("topos"), "ARM_CORTE_PONTOS");
        assert_eq!(camada_corte("chamadas"), "ARM_CORTE_CHAMADAS");
        assert_eq!(camada_corte("titulo"), "ARM_CORTE_CHAMADAS");
        assert_eq!(camada_corte("desconhecido"), "ARM_CORTE_BARRAS");
    }

    /// Planta z = 3 do IFC de gabarito (203 chamadas). Sem a variável, pula. O caminho nunca é
    /// impresso: nem a leitura, nem o erro.
    #[test]
    fn sfq_planta_z3_tem_203_chamadas_e_pontos_da_biblioteca() {
        let Ok(caminho) = std::env::var("TR_GABARITO_SFQ_IFC") else {
            eprintln!("SFQ: pulado (TR_GABARITO_SFQ_IFC não definida)");
            return;
        };
        let Ok(lista) = aco_lista::ListaDeFerros::ler_arquivo(std::path::Path::new(&caminho))
        else {
            panic!("leitura do IFC de gabarito falhou");
        };
        let conjuntos = aco_lista::corte::conjuntos_da_lista(&lista);
        let plano = aco_lista::corte::PlanoDeCorte::horizontal(3.0, 0.3, None).expect("plano");
        let el = aco_lista::corte::cortar(&conjuntos, &plano);
        let mut ch = aco_lista::corte::gerar_chamadas(&el, aco_lista::corte::EstiloChamada::Curta);
        aco_lista::corte::posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        let d = desenhar_corte(&el, &ch, [0.0, 0.0], 50.0, "SFQ");
        let cortados: usize = el.iter().map(|e| e.cortados.len()).sum();
        assert_eq!(ch.len(), 203);
        assert_eq!(d.chamadas.len(), 203);
        assert_eq!(d.pontos.len(), cortados);
    }
}

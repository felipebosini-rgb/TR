//! Corte de armaduras no desenho (Etapas 6B, Partes 2B-1 e 2B-2): funções puras, sem `HostApi`.
//!
//! `camada_bitola` e `ler_posicoes` servem ao `TRS_ARMADURA3D`. O resto serve ao
//! `TRS_ARMADURACORTE` e ao `TRS_ARMADURACORTEREFAZER` (módulo `armadura_corte_comando`): validação
//! dos campos da janela, plano, montagem do corte, entidades do desenho e o XRecord `ARMADURA_CORTES`.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use aco_lista::ListaDeFerros;
use aco_lista::concreto::{ContornoConcreto, PecaConcreto, cortar_concreto};
use aco_lista::corte::{
    ChamadaCorte, ConjuntoNoCorte, EstiloChamada, PlanoDeCorte, conjuntos_da_lista, cortar,
    gerar_chamadas, posicionar_chamadas,
};
use ocs_plugin_api::host::document::entities::{
    BoundaryEdge, BoundaryPath, Circle, CircularArcEdge, Hatch, Line, LwPolyline, Text,
};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    EntityType, ExtendedDataRecord, XDataValue, XRecordEntry, XRecordValue,
};

use crate::canal_escrita::APP_XDATA;

/// Altura do texto do corte por unidade de escala: 1:50 dá 0,125 m.
pub(crate) const ALTURA_TEXTO_POR_ESCALA: f64 = 0.0025;
/// Raio mínimo de ponto cortado e de topo, por unidade de escala: 1:50 dá 0,01 m.
const RAIO_MINIMO_POR_ESCALA: f64 = 0.0002;
/// Altura do título, em alturas de texto.
const FATOR_TITULO: f64 = 1.5;
/// Distância do título abaixo do desenho, em alturas de texto.
const DESLOCAMENTO_TITULO: f64 = 2.5;
/// Maior número de posições numa faixa `a-b` de `ler_posicoes`: `1-10000` (10 000 posições) passa
/// e `1-10001` é recusada.
const LIMITE_FAIXA: u32 = 10_000;
/// Largura mínima da janela de planta, em cada eixo: 1 mm. Abaixo disso A e B não delimitam área.
const LARGURA_MINIMA_JANELA: f64 = 0.001;
/// Esquema do XRecord `ARMADURA_CORTES` (código 70).
pub(crate) const VERSAO_ESQUEMA_CORTES: i16 = 1;
/// Versão do XDATA de geometria (`carimbo_geometria`): hachura, círculo e polilinha das barras guardam a
/// posição de origem. Versão 1 (`carimbo_corte`) é o desenho antes dessa regra.
pub(crate) const VERSAO_CARIMBO_GEOMETRIA: i16 = 2;
/// Classe do XDATA das entidades do corte (linhas, pontos, título).
pub(crate) const CLASSE_CORTE: &str = "ARMADURA_CORTE";
/// Classe do XDATA dos textos de chamada: nome do corte, id e posição padrão (`orig`) do texto.
pub(crate) const CLASSE_CORTE_TEXTO: &str = "ARMADURA_CORTE_TEXTO";

/// Desenho do corte em primitivas 2D, no sistema do desenho (metros, XY, sem rotação).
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
    /// Contorno do concreto cortado: uma entrada por polilinha, `(fechada, pontos)` já no desenho, na
    /// ordem dos contornos e das polilinhas de cada contorno. Vazio sem concreto.
    pub concreto: Vec<(bool, Vec<[f64; 2]>)>,
}

/// Uma chamada já no desenho.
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
pub(crate) fn desenhar_corte(
    elementos: &[ConjuntoNoCorte],
    chamadas: &[ChamadaCorte],
    insercao: [f64; 2],
    escala: f64,
    nome: &str,
) -> DesenhoCorte {
    desenhar_corte_com_concreto(elementos, chamadas, &[], insercao, escala, nome)
}

/// Como `desenhar_corte`, mais o contorno do concreto (`contornos`, de `cortar_concreto`), que sai no
/// desenho com a mesma conta de translação das barras. A caixa sai só das barras e das chamadas: o
/// concreto não entra nela, para que um corte antigo que ganha concreto não mude as barras de lugar.
/// Única exceção: sem nenhuma barra nem chamada, a caixa é a do concreto (mínimo de u e de v dos seus
/// pontos).
pub(crate) fn desenhar_corte_com_concreto(
    elementos: &[ConjuntoNoCorte],
    chamadas: &[ChamadaCorte],
    contornos: &[ContornoConcreto],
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
    let mut caixa_concreto = Caixa::default();
    for pl in contornos.iter().flat_map(|c| &c.polilinhas) {
        for p in &pl.pontos {
            caixa_concreto.inclui(*p);
        }
    }
    let [umin, vmin] = caixa.0.or(caixa_concreto.0).unwrap_or([0.0, 0.0]);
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

    let concreto = contornos
        .iter()
        .flat_map(|c| &c.polilinhas)
        .map(|pl| (pl.fechada, pl.pontos.iter().map(|p| mover(*p)).collect()))
        .collect();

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
        concreto,
    }
}

/// Camada do corte para cada tipo: `barras` (linhas), `pontos` (pontos e topos), `chamadas`
/// (textos, linhas de chamada, sequência e título) e `concreto` (contorno do concreto). Tipo
/// desconhecido vai para `ARM_CORTE_BARRAS`.
pub(crate) fn camada_corte(tipo: &str) -> &'static str {
    match tipo {
        "pontos" | "topos" => "ARM_CORTE_PONTOS",
        "chamadas" | "textos" | "titulo" => "ARM_CORTE_CHAMADAS",
        "concreto" => "ARM_CORTE_CONCRETO",
        _ => "ARM_CORTE_BARRAS",
    }
}

/// Ponta da linha de chamada de um texto movido: a das duas pontas laterais na meia altura, `(x, y +
/// h/2)` ou `(x + largura, y + h/2)`, que está mais perto da âncora (`(x, y)` é a inserção do texto).
/// Empate vai para a esquerda. A linha não entra no texto, mesmo com a âncora embaixo dele.
#[must_use]
pub(crate) fn ponta_do_texto_movido(
    ancora: [f64; 2],
    insercao: [f64; 2],
    largura: f64,
    altura: f64,
) -> [f64; 2] {
    let [ax, _] = ancora;
    let [x, y] = insercao;
    let meia_altura = y + altura / 2.0;
    let esquerda = x;
    let direita = x + largura;
    if (ax - esquerda).abs() <= (ax - direita).abs() {
        [esquerda, meia_altura]
    } else {
        [direita, meia_altura]
    }
}

// ---------------------------------------------------------------------------------------------
// Parâmetros do corte: validação dos campos da janela, plano e montagem.
// ---------------------------------------------------------------------------------------------

/// Tipo do corte: vertical (linha A-B, olhando para a esquerda de A-B) ou planta (janela A-B numa
/// cota z, olhando para baixo).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum TipoCorte {
    Vertical,
    Planta,
}

/// Um corte como fica gravado no desenho (XRecord `ARMADURA_CORTES`). Os números são os da janela,
/// já validados.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CorteGravado {
    pub nome: String,
    pub tipo: TipoCorte,
    /// Pontos A e B, com z (como o usuário clicou).
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub profundidade: f64,
    /// Cota z da planta (só na planta).
    pub z_planta: Option<f64>,
    /// Cotas mínima e máxima do vertical: as duas ou nenhuma.
    pub cota_min: Option<f64>,
    pub cota_max: Option<f64>,
    pub escala: f64,
    pub estilo: EstiloChamada,
    /// Canto inferior esquerdo da caixa do corte, no desenho.
    pub insercao: [f64; 2],
}

/// Campos da janela `TRS_ARMADURACORTE_JANELA` como o usuário os digitou. Os números vêm como texto
/// (o controle `Number` corta e troca texto inválido por padrão sem aviso) e são validados aqui.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CamposCorte {
    pub nome: String,
    /// `true` para vertical, `false` para planta.
    pub vertical: bool,
    pub profundidade: String,
    pub cota_planta: String,
    pub cota_min: String,
    pub cota_max: String,
    pub escala: String,
    /// `true` para a chamada completa, `false` para a curta.
    pub completa: bool,
}

/// Valida os campos da janela e os pontos, e devolve o corte. Erro com a mensagem para o usuário.
pub(crate) fn validar_campos(
    campos: &CamposCorte,
    a: [f64; 3],
    b: [f64; 3],
    insercao: [f64; 2],
) -> Result<CorteGravado, String> {
    let nome = nome_valido(&campos.nome)?;
    let profundidade = numero_campo(&campos.profundidade, "profundidade (m)")?;
    if profundidade <= 0.0 {
        return Err("a profundidade deve ser maior que zero".to_owned());
    }
    let escala = numero_campo(&campos.escala, "escala")?;
    if escala <= 0.0 {
        return Err("a escala deve ser maior que zero".to_owned());
    }
    let (tipo, z_planta, cota_min, cota_max) = if campos.vertical {
        let cota_min = opcional(&campos.cota_min, "cota mínima (m)")?;
        let cota_max = opcional(&campos.cota_max, "cota máxima (m)")?;
        if cota_min.is_some() != cota_max.is_some() {
            return Err("informe as duas cotas (mínima e máxima) ou nenhuma".to_owned());
        }
        (TipoCorte::Vertical, None, cota_min, cota_max)
    } else {
        let z = numero_campo(&campos.cota_planta, "cota da planta z (m)")?;
        (TipoCorte::Planta, Some(z), None, None)
    };
    let estilo = if campos.completa {
        EstiloChamada::Completa
    } else {
        EstiloChamada::Curta
    };
    // Os números já vêm nas 6 casas que o XRecord grava: o primeiro desenho e o refazer usam os mesmos.
    let seis = |p: [f64; 3]| p.map(seis_casas);
    Ok(CorteGravado {
        nome,
        tipo,
        a: seis(a),
        b: seis(b),
        profundidade: seis_casas(profundidade),
        z_planta: z_planta.map(seis_casas),
        cota_min: cota_min.map(seis_casas),
        cota_max: cota_max.map(seis_casas),
        escala: seis_casas(escala),
        estilo,
        insercao: insercao.map(seis_casas),
    })
}

/// Nome do corte sem espaços nas pontas. Não pode ser vazio nem ter `|` ou quebra de linha (o
/// XRecord separa os campos por `|`), nem ser o nome reservado «Todos» (sem diferença de maiúsculas
/// nem de acento), que é a opção de refazer todos os cortes.
pub(crate) fn nome_valido(nome: &str) -> Result<String, String> {
    let limpo = nome.trim();
    if limpo.is_empty() {
        return Err("informe o nome do corte".to_owned());
    }
    if limpo.contains(['|', '\r', '\n']) {
        return Err("o nome do corte não pode ter «|» nem quebra de linha".to_owned());
    }
    if sem_acento_minusculo(limpo) == sem_acento_minusculo(NOME_RESERVADO) {
        return Err(format!(
            "nome reservado: «{NOME_RESERVADO}» é a opção de refazer todos os cortes"
        ));
    }
    Ok(limpo.to_owned())
}

/// Nome que não pode ser dado a um corte.
const NOME_RESERVADO: &str = "Todos";

/// Texto em minúsculas e sem acento, para comparar nomes.
pub(crate) fn sem_acento_minusculo(texto: &str) -> String {
    texto
        .chars()
        .map(|c| match c.to_lowercase().next().unwrap_or(c) {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            outro => outro,
        })
        .collect()
}

/// Arredonda a 6 casas, como o XRecord grava. Assim o desenho do primeiro corte e o do refazer saem
/// dos mesmos números.
pub(crate) fn seis_casas(valor: f64) -> f64 {
    format!("{valor:.6}").parse::<f64>().unwrap_or(valor)
}

/// Número digitado, com vírgula ou ponto. Texto que não é número finito é erro (sem padrão silencioso).
fn numero_campo(texto: &str, campo: &str) -> Result<f64, String> {
    let limpo = texto.trim();
    limpo
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{campo} inválido: «{limpo}»"))
}

/// Como `numero_campo`, mas texto vazio vale `None` (sem limite).
fn opcional(texto: &str, campo: &str) -> Result<Option<f64>, String> {
    if texto.trim().is_empty() {
        Ok(None)
    } else {
        numero_campo(texto, campo).map(Some)
    }
}

/// Primeiro nome livre na sequência A, B, …, Z; depois de Z, `A1`, `B1`, …, `Z1`, `A2`, …
#[must_use]
pub(crate) fn nome_padrao(cortes: &[CorteGravado]) -> String {
    let usados: BTreeSet<&str> = cortes.iter().map(|c| c.nome.as_str()).collect();
    let letras = || (b'A'..=b'Z').map(char::from);
    if let Some(letra) = letras().find(|l| !usados.contains(l.to_string().as_str())) {
        return letra.to_string();
    }
    let mut numero = 1u32;
    loop {
        if let Some(nome) = letras()
            .map(|l| format!("{l}{numero}"))
            .find(|n| !usados.contains(n.as_str()))
        {
            return nome;
        }
        numero = numero.saturating_add(1);
    }
}

/// Plano de corte do pedido. Na planta, a janela é o retângulo A-B; A e B quase alinhados (menos de
/// 1 mm em x ou em y) não delimitam área e são erro.
pub(crate) fn plano_de_corte(corte: &CorteGravado) -> Result<PlanoDeCorte, String> {
    match corte.tipo {
        TipoCorte::Vertical => {
            let cotas = match (corte.cota_min, corte.cota_max) {
                (Some(min), Some(max)) => Some([min, max]),
                _ => None,
            };
            let [ax, ay, _] = corte.a;
            let [bx, by, _] = corte.b;
            PlanoDeCorte::vertical([ax, ay], [bx, by], corte.profundidade, cotas)
                .map_err(|e| e.to_string())
        }
        TipoCorte::Planta => {
            let [ax, ay, az] = corte.a;
            let [bx, by, _] = corte.b;
            if (bx - ax).abs() < LARGURA_MINIMA_JANELA || (by - ay).abs() < LARGURA_MINIMA_JANELA {
                return Err(
                    "janela sem área: A e B precisam estar a pelo menos 1 mm um do outro em x e em y"
                        .to_owned(),
                );
            }
            let janela = [ax.min(bx), ax.max(bx), ay.min(by), ay.max(by)];
            let z = corte.z_planta.unwrap_or(az);
            PlanoDeCorte::horizontal(z, corte.profundidade, Some(janela)).map_err(|e| e.to_string())
        }
    }
}

/// Corte montado: o desenho, a largura do texto de cada chamada (por id), se não sobrou barra, e o
/// resumo do concreto (peças com contorno no corte e peças abertas).
pub(crate) struct Montagem {
    pub desenho: DesenhoCorte,
    pub larguras: BTreeMap<String, f64>,
    /// Nenhum conjunto tem barra visível no corte.
    pub vazio: bool,
    /// Peças de concreto com contorno no corte (contornos com pelo menos 1 polilinha).
    pub pecas_cortadas: usize,
    /// Nome de cada peça com `pontas_soltas > 0` (ou o id, se o nome é vazio).
    pub pecas_abertas: Vec<String>,
}

/// Lista → conjuntos → corte → chamadas → desenho. Igual para desenhar e para refazer. Sem peças de
/// concreto: é `montar_com_concreto` com `&[]`.
#[cfg(test)]
pub(crate) fn montar(corte: &CorteGravado, lista: &ListaDeFerros) -> Result<Montagem, String> {
    montar_com_concreto(corte, lista, &[])
}

/// Corte cortado da lista e do concreto: as barras no plano e os contornos das peças. Não depende da escala: o
/// mesmo `CorteCortado` serve a cada escala (`montar_cortado`).
pub(crate) struct CorteCortado {
    pub elementos: Vec<ConjuntoNoCorte>,
    pub contornos: Vec<ContornoConcreto>,
}

/// Corta a lista e as peças de concreto pelo plano do corte (sem escala).
///
/// # Errors
/// Plano de corte inválido (`plano_de_corte`).
pub(crate) fn cortar_para(
    corte: &CorteGravado,
    lista: &ListaDeFerros,
    pecas: &[PecaConcreto],
) -> Result<CorteCortado, String> {
    let plano = plano_de_corte(corte)?;
    let conjuntos = conjuntos_da_lista(lista);
    Ok(CorteCortado {
        elementos: cortar(&conjuntos, &plano),
        contornos: cortar_concreto(pecas, &plano),
    })
}

/// Monta o corte já cortado (`cortar_para`) na escala do corte: chamadas, desenho e resumo do concreto.
///
/// # Errors
/// Texto de chamada que não posiciona (`posicionar_chamadas`).
pub(crate) fn montar_cortado(
    cortado: &CorteCortado,
    corte: &CorteGravado,
    pecas: &[PecaConcreto],
) -> Result<Montagem, String> {
    let elementos = &cortado.elementos;
    let contornos = &cortado.contornos;
    let mut chamadas = gerar_chamadas(elementos, corte.estilo);
    posicionar_chamadas(
        &mut chamadas,
        elementos,
        ALTURA_TEXTO_POR_ESCALA * corte.escala,
    )
    .map_err(|e| e.to_string())?;
    let larguras = chamadas
        .iter()
        .map(|ch| (ch.id.clone(), ch.largura))
        .collect();
    let desenho = desenhar_corte_com_concreto(
        elementos,
        &chamadas,
        contornos,
        corte.insercao,
        corte.escala,
        &corte.nome,
    );
    let pecas_cortadas = contornos
        .iter()
        .filter(|c| !c.polilinhas.is_empty())
        .count();
    let pecas_abertas = contornos
        .iter()
        .filter(|c| c.pontas_soltas > 0)
        .filter_map(|c| pecas.get(c.peca))
        .map(|p| {
            if p.nome.is_empty() {
                p.id.clone()
            } else {
                p.nome.clone()
            }
        })
        .collect();
    Ok(Montagem {
        desenho,
        larguras,
        vazio: elementos.is_empty(),
        pecas_cortadas,
        pecas_abertas,
    })
}

/// `montar` mais o contorno do concreto de `pecas` cortadas pelo plano do corte.
pub(crate) fn montar_com_concreto(
    corte: &CorteGravado,
    lista: &ListaDeFerros,
    pecas: &[PecaConcreto],
) -> Result<Montagem, String> {
    let cortado = cortar_para(corte, lista, pecas)?;
    montar_cortado(&cortado, corte, pecas)
}

fn numero_opcional_str(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_owned(), |x| format!("{x:.6}"))
}

// ---------------------------------------------------------------------------------------------
// Entidades do corte (sem inserir nada: quem chama cria, num grupo de desfazer).
// ---------------------------------------------------------------------------------------------

/// Entidades do corte. Cada entidade leva o XDATA `ARMADURA_CORTE` (com o nome do corte); cada texto
/// de chamada leva `ARMADURA_CORTE_TEXTO` com o id e a posição padrão. `movidas` (id → posição do
/// usuário) põe o texto na posição movida e faz a linha de chamada seguir o texto até
/// `ponta_do_texto_movido`; `larguras` (id → largura) é o que essa ponta precisa.
#[must_use]
pub(crate) fn entidades_do_corte(
    nome: &str,
    desenho: &DesenhoCorte,
    movidas: &BTreeMap<String, [f64; 2]>,
    larguras: &BTreeMap<String, f64>,
) -> Vec<EntityType> {
    let mut saida = Vec::new();
    // O concreto vem primeiro: sem concreto, a saída é a de sempre.
    let camada_concreto = camada_corte("concreto");
    for (fechada, pontos) in &desenho.concreto {
        let carimbo = pontos.first().map_or_else(
            || carimbo_corte(nome),
            |&origem| carimbo_concreto(nome, origem),
        );
        if let Some(e) = polilinha_com(camada_concreto, pontos, carimbo, *fechada) {
            saida.push(e);
        }
    }
    let camada_pontos = camada_corte("pontos");
    for &(centro, raio) in &desenho.pontos {
        let hachura = EntityType::Hatch(Box::new(circulo_cheio(centro, raio)));
        saida.push(com_dados(
            hachura,
            camada_pontos,
            carimbo_geometria(nome, centro),
        ));
    }
    for &([x, y], raio) in &desenho.topos {
        let circulo = Circle {
            center: v3(x, y),
            radius: raio,
            ..Default::default()
        };
        saida.push(com_dados(
            EntityType::Circle(circulo),
            camada_pontos,
            carimbo_geometria(nome, [x, y]),
        ));
    }
    for linha in &desenho.linhas {
        let carimbo = linha.first().map_or_else(
            || carimbo_corte(nome),
            |&origem| carimbo_geometria(nome, origem),
        );
        if let Some(e) = polilinha(camada_corte("barras"), linha, carimbo) {
            saida.push(e);
        }
    }
    let camada_chamadas = camada_corte("chamadas");
    for ch in &desenho.chamadas {
        let [ponta_padrao, ancora] = ch.linha_chamada;
        let (insercao, ponta) = match movidas.get(&ch.id) {
            Some(&pos) => {
                let largura = larguras.get(&ch.id).copied().unwrap_or(0.0);
                (pos, ponta_do_texto_movido(ancora, pos, largura, ch.altura))
            }
            None => (ch.insercao, ponta_padrao),
        };
        saida.push(com_dados(
            texto(&ch.texto, insercao, ch.altura),
            camada_chamadas,
            carimbo_texto(nome, &ch.id, ch.insercao),
        ));
        let [px, py] = ponta;
        let [ax, ay] = ancora;
        saida.push(com_dados(
            EntityType::Line(Line::from_points(v3(px, py), v3(ax, ay))),
            camada_chamadas,
            carimbo_corte(nome),
        ));
        if let Some(e) = polilinha(camada_chamadas, &ch.sequencia, carimbo_corte(nome)) {
            saida.push(e);
        }
    }
    let ([tx, ty], rotulo) = &desenho.titulo;
    saida.push(com_dados(
        texto(rotulo, [*tx, *ty], desenho.altura_titulo),
        camada_corte("titulo"),
        carimbo_corte(nome),
    ));
    saida
}

/// Hachura sólida de um círculo cheio: dois arcos de 180 graus, contorno externo.
fn circulo_cheio([x, y]: [f64; 2], raio: f64) -> Hatch {
    let mut caminho = BoundaryPath::external();
    for (inicio, fim) in [(0.0, PI), (PI, 2.0 * PI)] {
        caminho.add_edge(BoundaryEdge::CircularArc(CircularArcEdge {
            center: Vector2::new(x, y),
            radius: raio,
            start_angle: inicio,
            end_angle: fim,
            counter_clockwise: true,
        }));
    }
    let mut hachura = Hatch::solid();
    hachura.add_path(caminho);
    hachura
}

/// Polilinha aberta pelos pontos; menos de dois pontos não vira nada.
fn polilinha(camada: &str, pontos: &[[f64; 2]], carimbo: ExtendedDataRecord) -> Option<EntityType> {
    polilinha_com(camada, pontos, carimbo, false)
}

/// Polilinha pelos pontos, fechada se `fechada`; menos de dois pontos não vira nada.
fn polilinha_com(
    camada: &str,
    pontos: &[[f64; 2]],
    carimbo: ExtendedDataRecord,
    fechada: bool,
) -> Option<EntityType> {
    if pontos.len() < 2 {
        return None;
    }
    let mut poli = LwPolyline::new();
    for &[x, y] in pontos {
        poli.add_point(Vector2::new(x, y));
    }
    poli.is_closed = fechada;
    Some(com_dados(EntityType::LwPolyline(poli), camada, carimbo))
}

fn texto(valor: &str, ponto: [f64; 2], altura: f64) -> EntityType {
    let [x, y] = ponto;
    let mut t = Text::with_value(valor, v3(x, y));
    t.height = altura;
    EntityType::Text(t)
}

fn v3(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn com_dados(mut e: EntityType, camada: &str, carimbo: ExtendedDataRecord) -> EntityType {
    e.common_mut().layer = camada.into();
    e.common_mut().extended_data.add_record(carimbo);
    e
}

/// XDATA `ARMADURA_CORTE`: classe, versão e o nome do corte.
pub(crate) fn carimbo_corte(nome: &str) -> ExtendedDataRecord {
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(CLASSE_CORTE.into()));
    r.add_value(XDataValue::Integer16(1));
    r.add_value(XDataValue::String(nome.into()));
    r
}

/// XDATA das barras do corte (hachura dos pontos, círculo do topo, polilinha da barra), versão 2: classe,
/// versão, nome e a posição de origem `orig` (centro da hachura ou do círculo; 1º vértice da polilinha),
/// com 6 casas. É a referência que diz se o corte inteiro foi movido.
fn carimbo_geometria(nome: &str, orig: [f64; 2]) -> ExtendedDataRecord {
    let [x, y] = orig;
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(CLASSE_CORTE.into()));
    r.add_value(XDataValue::Integer16(VERSAO_CARIMBO_GEOMETRIA));
    r.add_value(XDataValue::String(nome.into()));
    r.add_value(XDataValue::String(format!("{x:.6}")));
    r.add_value(XDataValue::String(format!("{y:.6}")));
    r
}

/// Marca do contorno do concreto no carimbo de geometria (6º valor; os 5 primeiros são os das barras).
const MARCA_CONCRETO: &str = "CONCRETO";

/// XDATA do contorno do concreto: o de `carimbo_geometria` mais a marca `CONCRETO`.
fn carimbo_concreto(nome: &str, orig: [f64; 2]) -> ExtendedDataRecord {
    let mut r = carimbo_geometria(nome, orig);
    r.add_value(XDataValue::String(MARCA_CONCRETO.into()));
    r
}

/// `true` se o carimbo de geometria é o do contorno do concreto.
pub(crate) fn e_carimbo_de_concreto(r: &ExtendedDataRecord) -> bool {
    matches!(r.values.get(5), Some(XDataValue::String(m)) if m == MARCA_CONCRETO)
}

/// Posição atual de uma barra do corte: centro do 1º arco do 1º caminho (hachura), centro (círculo) ou
/// 1º vértice (polilinha). `None` se o tipo não tem essa leitura.
pub(crate) fn posicao_da_barra(ent: &EntityType) -> Option<[f64; 2]> {
    match ent {
        EntityType::Hatch(h) => h.paths.first()?.edges.iter().find_map(|borda| match borda {
            BoundaryEdge::CircularArc(arco) => Some([arco.center.x, arco.center.y]),
            _ => None,
        }),
        EntityType::Circle(c) => Some([c.center.x, c.center.y]),
        EntityType::LwPolyline(p) => p.vertices.first().map(|v| [v.location.x, v.location.y]),
        _ => None,
    }
}

/// Origem gravada no carimbo de geometria versão 2 do corte `nome`. `None` se o carimbo é de outro corte,
/// é a versão 1 (desenho antigo) ou não se lê.
pub(crate) fn origem_do_carimbo_geometria(r: &ExtendedDataRecord, nome: &str) -> Option<[f64; 2]> {
    let (
        Some(XDataValue::String(classe)),
        Some(XDataValue::Integer16(VERSAO_CARIMBO_GEOMETRIA)),
        Some(XDataValue::String(n)),
        Some(XDataValue::String(ox)),
        Some(XDataValue::String(oy)),
    ) = (
        r.values.first(),
        r.values.get(1),
        r.values.get(2),
        r.values.get(3),
        r.values.get(4),
    )
    else {
        return None;
    };
    if classe != CLASSE_CORTE || n != nome {
        return None;
    }
    Some([ox.parse::<f64>().ok()?, oy.parse::<f64>().ok()?])
}

/// XDATA `ARMADURA_CORTE_TEXTO`: classe, versão, nome, id e a posição padrão (`orig`, 6 casas).
fn carimbo_texto(nome: &str, id: &str, orig: [f64; 2]) -> ExtendedDataRecord {
    let [x, y] = orig;
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(CLASSE_CORTE_TEXTO.into()));
    r.add_value(XDataValue::Integer16(1));
    r.add_value(XDataValue::String(nome.into()));
    r.add_value(XDataValue::String(id.into()));
    r.add_value(XDataValue::String(format!("{x:.6}")));
    r.add_value(XDataValue::String(format!("{y:.6}")));
    r
}

// ---------------------------------------------------------------------------------------------
// XRecord ARMADURA_CORTES (dicionário TRSUL_CIVIL): uma linha `K|` por corte.
// ---------------------------------------------------------------------------------------------

/// Entradas do XRecord `ARMADURA_CORTES`: esquema (código 70) e uma linha `K|` por corte.
///
/// Linha: `K|nome|V|ax|ay|az|bx|by|bz|prof|z_planta|cmin|cmax|escala|C|insx|insy`. Tipo `V` = vertical,
/// `H` = planta. Estilo `C` = chamada curta, `L` = completa. Cota vazia = `-`. Números com 6 casas.
#[must_use]
pub(crate) fn cortes_para_entradas(cortes: &[CorteGravado]) -> Vec<XRecordEntry> {
    let mut entradas = Vec::with_capacity(1 + cortes.len());
    entradas.push(XRecordEntry::int16(70, VERSAO_ESQUEMA_CORTES));
    for c in cortes {
        entradas.push(XRecordEntry::string(1, linha_do_corte(c)));
    }
    entradas
}

fn linha_do_corte(c: &CorteGravado) -> String {
    let tipo = match c.tipo {
        TipoCorte::Vertical => "V",
        TipoCorte::Planta => "H",
    };
    let estilo = match c.estilo {
        EstiloChamada::Curta => "C",
        EstiloChamada::Completa => "L",
    };
    let [ax, ay, az] = c.a;
    let [bx, by, bz] = c.b;
    let [ix, iy] = c.insercao;
    format!(
        "K|{}|{tipo}|{ax:.6}|{ay:.6}|{az:.6}|{bx:.6}|{by:.6}|{bz:.6}|{:.6}|{}|{}|{}|{:.6}|{estilo}|{ix:.6}|{iy:.6}",
        c.nome,
        c.profundidade,
        numero_opcional_str(c.z_planta),
        numero_opcional_str(c.cota_min),
        numero_opcional_str(c.cota_max),
        c.escala,
    )
}

/// Lê as entradas do XRecord `ARMADURA_CORTES`. Esquema diferente de `VERSAO_ESQUEMA_CORTES` é erro;
/// linha que não lê é erro com a própria linha.
pub(crate) fn entradas_para_cortes(entradas: &[XRecordEntry]) -> Result<Vec<CorteGravado>, String> {
    let Some(primeira) = entradas.first() else {
        return Err("XRecord de cortes vazio".to_owned());
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(VERSAO_ESQUEMA_CORTES)) => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!(
                "esquema de cortes {v} desconhecido (esperado {VERSAO_ESQUEMA_CORTES})"
            ));
        }
        _ => return Err("XRecord de cortes sem esquema (código 70)".to_owned()),
    }
    let mut cortes = Vec::new();
    for entrada in entradas.iter().skip(1) {
        let XRecordValue::String(linha) = &entrada.value else {
            return Err("entrada de corte que não é texto".to_owned());
        };
        let corte =
            corte_da_linha(linha).ok_or_else(|| format!("linha de corte malformada: «{linha}»"))?;
        cortes.push(corte);
    }
    Ok(cortes)
}

fn corte_da_linha(linha: &str) -> Option<CorteGravado> {
    let partes: Vec<&str> = linha.split('|').collect();
    let [
        k,
        nome,
        tipo,
        ax,
        ay,
        az,
        bx,
        by,
        bz,
        prof,
        zp,
        cmin,
        cmax,
        escala,
        estilo,
        ix,
        iy,
    ] = partes.as_slice()
    else {
        return None;
    };
    if *k != "K" || nome.is_empty() {
        return None;
    }
    let num = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
    // Profundidade e escala têm de ser positivas: um XRecord editado à mão com zero ou negativo é erro.
    let positivo = |s: &str| num(s).filter(|v| *v > 0.0);
    let opt = |s: &str| -> Option<Option<f64>> {
        if s == "-" {
            Some(None)
        } else {
            num(s).map(Some)
        }
    };
    let tipo = match *tipo {
        "V" => TipoCorte::Vertical,
        "H" => TipoCorte::Planta,
        _ => return None,
    };
    let estilo = match *estilo {
        "C" => EstiloChamada::Curta,
        "L" => EstiloChamada::Completa,
        _ => return None,
    };
    Some(CorteGravado {
        nome: (*nome).to_owned(),
        tipo,
        a: [num(ax)?, num(ay)?, num(az)?],
        b: [num(bx)?, num(by)?, num(bz)?],
        profundidade: positivo(prof)?,
        z_planta: opt(zp)?,
        cota_min: opt(cmin)?,
        cota_max: opt(cmax)?,
        escala: positivo(escala)?,
        estilo,
        insercao: [num(ix)?, num(iy)?],
    })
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

    fn campos(nome: &str, vertical: bool) -> CamposCorte {
        CamposCorte {
            nome: nome.into(),
            vertical,
            profundidade: "0,5".into(),
            cota_planta: "1,5".into(),
            cota_min: String::new(),
            cota_max: String::new(),
            escala: "50".into(),
            completa: false,
        }
    }

    fn corte(nome: &str, tipo: TipoCorte) -> CorteGravado {
        CorteGravado {
            nome: nome.into(),
            tipo,
            a: [1.0, 2.0, 3.0],
            b: [4.0, 5.0, 6.0],
            profundidade: 0.5,
            z_planta: None,
            cota_min: None,
            cota_max: None,
            escala: 50.0,
            estilo: EstiloChamada::Curta,
            insercao: [0.0, 0.0],
        }
    }

    #[test]
    fn nome_todos_e_reservado_em_qualquer_caixa_e_acento() {
        for nome in ["Todos", "TODOS", " todos ", "Tódos"] {
            let erro = nome_valido(nome).err().unwrap_or_default();
            assert!(erro.contains("nome reservado"), "{nome}: {erro}");
        }
        assert!(nome_valido("Todo").is_ok());
        assert!(nome_valido("T1").is_ok());
    }

    #[test]
    fn numeros_do_corte_ficam_nas_seis_casas_do_xrecord() {
        let campos_grandes = CamposCorte {
            profundidade: "0,1234567".into(),
            ..campos("A", true)
        };
        let c = validar_campos(
            &campos_grandes,
            [0.1234567, 1.0, 0.0],
            [2.0, 1.0, 0.0],
            [0.0000004, 0.0],
        )
        .expect("válido");
        assert!(
            (c.profundidade - 0.123457).abs() < 1e-12,
            "{}",
            c.profundidade
        );
        assert!((c.a[0] - 0.123457).abs() < 1e-12, "{}", c.a[0]);
        assert!(c.insercao[0].abs() < 1e-12, "{}", c.insercao[0]);
        // O que o XRecord devolve é exatamente o corte validado: o desenho e o refazer usam os mesmos.
        let volta = entradas_para_cortes(&cortes_para_entradas(std::slice::from_ref(&c)))
            .expect("lê o XRecord");
        assert_eq!(volta, vec![c]);
    }

    #[test]
    fn ponta_do_texto_movido_fica_na_borda_mais_perto_da_ancora() {
        // Âncora à esquerda do texto: a ponta é o canto esquerdo, na meia altura.
        let p = ponta_do_texto_movido([0.0, 0.0], [1.0, 1.0], 0.35, 0.125);
        assert!(perto2(p, [1.0, 1.0625]));
        // Âncora à direita: a ponta é o canto direito.
        let p = ponta_do_texto_movido([2.0, 0.0], [1.0, 1.0], 0.35, 0.125);
        assert!(perto2(p, [1.35, 1.0625]));
        // Âncora embaixo do texto, mais perto do canto direito (0,15 m) que do esquerdo (0,2 m): a
        // ponta é o canto direito, e a linha não entra no texto.
        let p = ponta_do_texto_movido([1.2, 0.0], [1.0, 1.0], 0.35, 0.125);
        assert!(perto2(p, [1.35, 1.0625]));
    }

    #[test]
    fn ponta_nunca_fica_dentro_do_texto_em_x() {
        // Varre âncoras de x = -1 a 3 (passo de 1 cm): a ponta é sempre um dos dois cantos laterais.
        for i in 0..=400 {
            let ax = -1.0 + f64::from(i) * 0.01;
            let p = ponta_do_texto_movido([ax, 0.0], [1.0, 1.0], 0.35, 0.125);
            assert!(
                perto(p[0], 1.0) || perto(p[0], 1.35),
                "âncora x={ax}: ponta em x={}",
                p[0]
            );
            assert!(perto(p[1], 1.0625));
        }
    }

    #[test]
    fn ponta_com_largura_negativa_usa_o_mesmo_intervalo() {
        let p = ponta_do_texto_movido([2.0, 0.0], [1.0, 1.0], -0.35, 0.125);
        assert!(perto2(p, [1.0, 1.0625]));
    }

    #[test]
    fn xrecord_ida_e_volta_com_vertical_com_cotas_e_planta_sem() {
        let vertical = CorteGravado {
            nome: "A".into(),
            tipo: TipoCorte::Vertical,
            a: [650_000.123_456, 7_000_000.5, 0.125],
            b: [650_010.75, 7_000_003.0, -0.5],
            profundidade: 0.3,
            z_planta: None,
            cota_min: Some(-1.5),
            cota_max: Some(2.25),
            escala: 50.0,
            estilo: EstiloChamada::Completa,
            insercao: [100.0, 200.5],
        };
        let planta = CorteGravado {
            nome: "B".into(),
            tipo: TipoCorte::Planta,
            a: [0.0, 0.0, 3.0],
            b: [5.0, 4.0, 3.0],
            profundidade: 0.3,
            z_planta: Some(3.0),
            cota_min: None,
            cota_max: None,
            escala: 50.0,
            estilo: EstiloChamada::Curta,
            insercao: [0.0, 0.0],
        };
        let entradas = cortes_para_entradas(&[vertical.clone(), planta.clone()]);
        assert_eq!(entradas.len(), 3, "esquema + uma linha por corte");
        let volta = entradas_para_cortes(&entradas).expect("ida e volta");
        assert_eq!(volta, vec![vertical, planta]);
    }

    #[test]
    fn xrecord_esquema_diferente_e_erro() {
        let entradas = vec![XRecordEntry::int16(70, 2)];
        let erro = entradas_para_cortes(&entradas).expect_err("esquema 2");
        assert!(erro.contains("desconhecido"), "{erro}");
        let sem_esquema = vec![XRecordEntry::string(1, "K|A".to_owned())];
        assert!(entradas_para_cortes(&sem_esquema).is_err());
    }

    #[test]
    fn xrecord_linha_malformada_da_erro_com_a_linha() {
        let ruim = "K|A|V|1|2";
        let entradas = vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, ruim.to_owned()),
        ];
        let erro = entradas_para_cortes(&entradas).expect_err("malformada");
        assert!(erro.contains("malformada"), "{erro}");
        assert!(erro.contains(ruim), "{erro}");
    }

    #[test]
    fn xrecord_recusa_tipo_e_estilo_desconhecidos() {
        let tipo_x = vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, "K|A|X|1|2|3|4|5|6|0.5|-|-|-|50|C|0|0".to_owned()),
        ];
        assert!(entradas_para_cortes(&tipo_x).is_err());
        let estilo_x = vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, "K|A|V|1|2|3|4|5|6|0.5|-|-|-|50|Z|0|0".to_owned()),
        ];
        assert!(entradas_para_cortes(&estilo_x).is_err());
    }

    #[test]
    fn nome_padrao_proximo_livre_e_depois_de_z() {
        assert_eq!(nome_padrao(&[]), "A");
        let ab = vec![
            corte("A", TipoCorte::Vertical),
            corte("B", TipoCorte::Planta),
        ];
        assert_eq!(nome_padrao(&ab), "C");
        let az: Vec<CorteGravado> = (b'A'..=b'Z')
            .map(|c| corte(&char::from(c).to_string(), TipoCorte::Vertical))
            .collect();
        assert_eq!(nome_padrao(&az), "A1");
        let mut com_a1 = az.clone();
        com_a1.push(corte("A1", TipoCorte::Vertical));
        assert_eq!(nome_padrao(&com_a1), "B1");
    }

    #[test]
    fn janela_sem_area_e_erro_e_um_milimetro_passa() {
        let mut c = corte("A", TipoCorte::Planta);
        c.a = [0.0, 0.0, 1.0];
        c.b = [5.0, 0.0005, 1.0];
        let erro = plano_de_corte(&c).expect_err("0,5 mm em y");
        assert!(erro.contains("janela sem área"), "{erro}");
        c.b = [0.0005, 5.0, 1.0];
        assert!(plano_de_corte(&c).is_err(), "0,5 mm em x");
        // Exatamente 1 mm em y ainda tem área.
        c.b = [5.0, 0.001, 1.0];
        assert!(plano_de_corte(&c).is_ok());
        // E 1 mm em x também.
        c.b = [0.001, 5.0, 1.0];
        assert!(plano_de_corte(&c).is_ok());
    }

    #[test]
    fn vertical_com_uma_cota_so_e_erro() {
        let mut c = campos("A", true);
        c.cota_min = "-1,5".into();
        let erro = validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).expect_err("uma cota");
        assert!(erro.contains("duas cotas"), "{erro}");
        c.cota_min = String::new();
        c.cota_max = "2".into();
        assert!(validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).is_err());
        c.cota_min = "-1,5".into();
        let ok = validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).expect("duas cotas");
        assert_eq!(ok.cota_min, Some(-1.5));
        assert_eq!(ok.cota_max, Some(2.0));
    }

    #[test]
    fn campos_numericos_aceitam_virgula_e_recusam_lixo() {
        let mut c = campos("A", false);
        c.profundidade = "0,3".into();
        let ok = validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).expect("0,3");
        assert!(perto(ok.profundidade, 0.3));
        for ruim in ["abc", "0", "-1", "inf", "NaN", ""] {
            c.profundidade = ruim.into();
            assert!(
                validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).is_err(),
                "profundidade «{ruim}» deveria ser recusada"
            );
        }
        c.profundidade = "0,3".into();
        c.escala = "0".into();
        assert!(validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).is_err());
        c.escala = "50".into();
        c.cota_planta = String::new();
        assert!(
            validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).is_err(),
            "planta sem cota z"
        );
    }

    #[test]
    fn vertical_ignora_a_cota_da_planta_e_nome_invalido_e_erro() {
        let mut c = campos("A", true);
        c.cota_planta = "lixo".into();
        assert!(validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).is_ok());
        c.nome = "  ".into();
        assert!(validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).is_err());
        c.nome = "A|B".into();
        assert!(validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).is_err());
        c.nome = "  Corte 1 ".into();
        let ok = validar_campos(&c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).expect("nome");
        assert_eq!(ok.nome, "Corte 1");
    }

    #[test]
    fn topo_guarda_o_centro_no_carimbo_v2_e_posicao_da_barra_le_o_mesmo() {
        // m1 (c): o topo (círculo) do corte. O carimbo v2 guarda o centro como origem, e posicao_da_barra
        // devolve o mesmo ponto.
        let el = [conjunto(0.0125, vec![], vec![[1.0, 0.0]], vec![])];
        let d = desenhar_corte(&el, &[], [0.0, 0.0], 50.0, "A");
        let ents = entidades_do_corte("A", &d, &BTreeMap::new(), &BTreeMap::new());
        let circulo = ents
            .iter()
            .find(|e| matches!(e, EntityType::Circle(_)))
            .expect("um topo");
        let centro = d.topos.first().expect("um topo").0;
        let lido = posicao_da_barra(circulo).expect("o círculo tem posição");
        assert!(perto2(lido, centro), "{lido:?} ≠ {centro:?}");
        let r = circulo
            .common()
            .extended_data
            .records()
            .first()
            .expect("carimbo");
        assert!(
            matches!(r.values.get(1), Some(XDataValue::Integer16(v)) if *v == VERSAO_CARIMBO_GEOMETRIA),
            "carimbo versão 2"
        );
        assert!(origem_do_carimbo_geometria(r, "A").is_some_and(|o| perto2(o, centro)));
    }

    #[test]
    fn entidades_do_corte_contam_hachura_textos_e_titulo() {
        let el = [conjunto(
            0.0125,
            vec![[0.0, 0.0]],
            vec![[1.0, 0.0]],
            vec![vec![[0.0, 0.0], [2.0, 0.0]]],
        )];
        let ch = [chamada("5N7", [-1.0, 0.5], 0.35, [-0.5, 0.6], [0.0, 0.0])];
        let d = desenhar_corte(&el, &ch, [0.0, 0.0], 50.0, "A");
        let ents = entidades_do_corte("A", &d, &BTreeMap::new(), &BTreeMap::new());
        let hachuras = ents
            .iter()
            .filter(|e| matches!(e, EntityType::Hatch(_)))
            .count();
        let circulos = ents
            .iter()
            .filter(|e| matches!(e, EntityType::Circle(_)))
            .count();
        let linhas = ents
            .iter()
            .filter(|e| matches!(e, EntityType::LwPolyline(_)))
            .count();
        let textos = ents
            .iter()
            .filter(|e| matches!(e, EntityType::Text(_)))
            .count();
        let retas = ents
            .iter()
            .filter(|e| matches!(e, EntityType::Line(_)))
            .count();
        assert_eq!((hachuras, circulos, linhas), (1, 1, 1));
        assert_eq!(
            (textos, retas),
            (2, 1),
            "chamada + título; uma linha de chamada"
        );
        for e in &ents {
            let r = e.common().extended_data.records();
            assert!(!r.is_empty(), "toda entidade do corte leva XDATA");
        }
    }

    #[test]
    fn texto_movido_sai_na_posicao_movida_e_a_linha_segue_a_ponta() {
        let el = [conjunto(0.0125, vec![[0.0, 0.0]], vec![], vec![])];
        let ch = [chamada("5N7", [-1.0, 0.5], 0.35, [-0.5, 0.6], [0.0, 0.0])];
        let d = desenhar_corte(&el, &ch, [0.0, 0.0], 50.0, "A");
        let ancora = d.chamadas[0].linha_chamada[1];
        let mut movidas = BTreeMap::new();
        movidas.insert("N1_1".to_owned(), [10.0, 20.0]);
        let mut larguras = BTreeMap::new();
        larguras.insert("N1_1".to_owned(), 0.35);
        let ents = entidades_do_corte("A", &d, &movidas, &larguras);
        let texto = ents
            .iter()
            .find_map(|e| match e {
                EntityType::Text(t) if t.value == "5N7" => Some(t),
                _ => None,
            })
            .expect("texto da chamada");
        assert!(perto(texto.insertion_point.x, 10.0));
        assert!(perto(texto.insertion_point.y, 20.0));
        let esperada = ponta_do_texto_movido(ancora, [10.0, 20.0], 0.35, 0.125);
        let linha = ents
            .iter()
            .find_map(|e| match e {
                EntityType::Line(l) => Some(l),
                _ => None,
            })
            .expect("linha de chamada");
        assert!(perto(linha.start.x, esperada[0]));
        assert!(perto(linha.start.y, esperada[1]));
        assert!(perto(linha.end.x, ancora[0]));
        assert!(perto(linha.end.y, ancora[1]));
    }

    /// Sintético de eixo (mesmo arquivo dos testes da biblioteca), lido como a lista do desenho.
    fn lista_sintetica() -> ListaDeFerros {
        let caminho = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../aco_lista/tests/dados/eixos_sintetico.ifc"
        );
        let texto = std::fs::read_to_string(caminho).expect("IFC sintético");
        aco_lista::ler_ifc_armaduras(&texto).expect("lista do sintético")
    }

    fn valido(c: &CamposCorte) -> CorteGravado {
        validar_campos(c, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 2]).expect("válido")
    }

    #[test]
    fn opcional_com_so_espacos_e_sem_limite() {
        let mut c = campos("A", true);
        c.cota_min = "   ".into();
        c.cota_max = "  ".into();
        let ok = valido(&c);
        assert_eq!(ok.cota_min, None);
        assert_eq!(ok.cota_max, None);
    }

    #[test]
    fn estilo_vem_do_campo_da_chamada() {
        let mut c = campos("A", true);
        assert_eq!(valido(&c).estilo, EstiloChamada::Curta);
        c.completa = true;
        assert_eq!(valido(&c).estilo, EstiloChamada::Completa);
    }

    #[test]
    fn nome_padrao_usa_z_quando_a_y_estao_usados() {
        let ate_y: Vec<CorteGravado> = (b'A'..=b'Y')
            .map(|c| corte(&char::from(c).to_string(), TipoCorte::Vertical))
            .collect();
        assert_eq!(nome_padrao(&ate_y), "Z");
    }

    #[test]
    fn plano_da_planta_tem_a_janela_de_a_e_b_e_a_cota_do_ponto_a_sem_z() {
        let mut c = corte("P", TipoCorte::Planta);
        c.a = [5.0, 4.0, 3.0];
        c.b = [1.0, 0.0, 3.0];
        c.z_planta = None;
        let plano = plano_de_corte(&c).expect("planta");
        let j = plano.janela().expect("janela");
        assert!(perto(j[0], 1.0) && perto(j[1], 5.0) && perto(j[2], 0.0) && perto(j[3], 4.0));
        assert!(
            perto(plano.origem()[2], 3.0),
            "sem z, a cota é a do ponto A"
        );
        c.z_planta = Some(1.5);
        let plano = plano_de_corte(&c).expect("planta com z");
        assert!(perto(plano.origem()[2], 1.5));
    }

    #[test]
    fn vertical_com_cotas_leva_as_cotas_para_a_janela_do_plano() {
        let mut c = corte("V", TipoCorte::Vertical);
        c.a = [0.0, 0.0, 0.0];
        c.b = [10.0, 0.0, 0.0];
        c.cota_min = Some(-1.5);
        c.cota_max = Some(2.25);
        let j = plano_de_corte(&c)
            .expect("vertical")
            .janela()
            .expect("janela");
        assert!(perto(j[1], 10.0), "u vai de 0 até |AB|");
        assert!(perto(j[2], -1.5) && perto(j[3], 2.25));
    }

    #[test]
    fn montagem_posiciona_o_texto_com_a_altura_de_um_oitavo_de_metro_em_1_50() {
        let lista = lista_sintetica();
        let c = CorteGravado {
            nome: "A".into(),
            tipo: TipoCorte::Vertical,
            a: [10.5, 15.0, 0.0],
            b: [10.5, 25.0, 0.0],
            profundidade: 0.5,
            z_planta: None,
            cota_min: None,
            cota_max: None,
            escala: 50.0,
            estilo: EstiloChamada::Curta,
            insercao: [0.0, 0.0],
        };
        let m = montar(&c, &lista).expect("montagem");
        // Referência escrita à mão: a mesma cadeia com a altura 0,125 m (1:50).
        let plano = plano_de_corte(&c).expect("plano");
        let el = cortar(&conjuntos_da_lista(&lista), &plano);
        let mut ch = gerar_chamadas(&el, c.estilo);
        posicionar_chamadas(&mut ch, &el, 0.125).expect("altura");
        let esperado = desenhar_corte(&el, &ch, [0.0, 0.0], 50.0, "A");
        assert!(!m.desenho.chamadas.is_empty());
        assert_eq!(m.desenho, esperado);
        assert!(!m.vazio);
    }

    #[test]
    fn xrecord_escreve_o_formato_com_seis_casas_e_traco_nas_cotas_vazias() {
        let v = CorteGravado {
            nome: "A".into(),
            tipo: TipoCorte::Vertical,
            a: [1.0, 2.0, 3.0],
            b: [4.0, 5.0, 6.0],
            profundidade: 0.5,
            z_planta: None,
            cota_min: Some(-1.5),
            cota_max: Some(2.0),
            escala: 50.0,
            estilo: EstiloChamada::Curta,
            insercao: [100.0, 200.0],
        };
        let p = CorteGravado {
            nome: "B".into(),
            tipo: TipoCorte::Planta,
            a: [0.0, 0.0, 3.0],
            b: [5.0, 4.0, 3.0],
            profundidade: 0.5,
            z_planta: Some(3.0),
            cota_min: None,
            cota_max: None,
            escala: 50.0,
            estilo: EstiloChamada::Completa,
            insercao: [0.0, 0.0],
        };
        let entradas = cortes_para_entradas(&[v, p]);
        let XRecordValue::String(l1) = &entradas[1].value else {
            panic!("linha 1")
        };
        assert_eq!(
            l1,
            "K|A|V|1.000000|2.000000|3.000000|4.000000|5.000000|6.000000|0.500000|-|-1.500000|2.000000|50.000000|C|100.000000|200.000000"
        );
        let XRecordValue::String(l2) = &entradas[2].value else {
            panic!("linha 2")
        };
        assert_eq!(
            l2,
            "K|B|H|0.000000|0.000000|3.000000|5.000000|4.000000|3.000000|0.500000|3.000000|-|-|50.000000|L|0.000000|0.000000"
        );
    }

    #[test]
    fn linha_com_tipo_k_errado_ou_nome_vazio_e_erro() {
        let resto = "|A|V|1|2|3|4|5|6|0.5|-|-|-|50|C|0|0";
        let certa = vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, format!("K{resto}")),
        ];
        assert_eq!(entradas_para_cortes(&certa).map(|c| c.len()), Ok(1));
        for ruim in [
            format!("X{resto}"),
            "K||V|1|2|3|4|5|6|0.5|-|-|-|50|C|0|0".to_owned(),
            "K|A|V|NaN|2|3|4|5|6|0.5|-|-|-|50|C|0|0".to_owned(),
            "K|A|V|1|2|3|4|5|6|0.5|-|-|-|inf|C|0|0".to_owned(),
        ] {
            let entradas = vec![XRecordEntry::int16(70, 1), XRecordEntry::string(1, ruim)];
            assert!(entradas_para_cortes(&entradas).is_err());
        }
    }

    #[test]
    fn entidades_do_corte_tem_camada_xdata_e_geometria() {
        let el = [conjunto(
            0.0125,
            vec![[0.0, 0.0]],
            vec![[1.0, 0.0]],
            vec![vec![[0.0, 0.0], [2.0, 0.0]]],
        )];
        let ch = [chamada("5N7", [-1.0, 0.5], 0.35, [-0.5, 0.6], [0.0, 0.0])];
        let d = desenhar_corte(&el, &ch, [0.0, 0.0], 50.0, "A");
        let ents = entidades_do_corte("A", &d, &BTreeMap::new(), &BTreeMap::new());
        let mut vistas = (0, 0, 0, 0);
        for e in &ents {
            let r = e.common().extended_data.records();
            assert_eq!(r.len(), 1, "um carimbo por entidade");
            match e {
                EntityType::Hatch(h) => {
                    vistas.0 += 1;
                    assert_eq!(e.common().layer, "ARM_CORTE_PONTOS");
                    assert_eq!(h.paths.len(), 1);
                    let caminho = h.paths.first().expect("caminho");
                    assert_eq!(caminho.edges.len(), 2, "dois arcos de 180 graus");
                    for (i, borda) in caminho.edges.iter().enumerate() {
                        let BoundaryEdge::CircularArc(arco) = borda else {
                            panic!("borda que não é arco")
                        };
                        assert!(perto(arco.radius, d.pontos[0].1));
                        assert!(perto2([arco.center.x, arco.center.y], d.pontos[0].0));
                        assert!(arco.counter_clockwise);
                        let (ini, fim) = if i == 0 { (0.0, PI) } else { (PI, 2.0 * PI) };
                        assert!(perto(arco.start_angle, ini) && perto(arco.end_angle, fim));
                    }
                }
                EntityType::Circle(c) => {
                    vistas.1 += 1;
                    assert_eq!(e.common().layer, "ARM_CORTE_PONTOS");
                    assert!(perto(c.radius, d.topos[0].1));
                }
                EntityType::LwPolyline(p) => {
                    vistas.2 += 1;
                    assert_eq!(e.common().layer, "ARM_CORTE_BARRAS");
                    assert!(!p.is_closed, "barra aberta");
                }
                EntityType::Text(t) => {
                    vistas.3 += 1;
                    assert_eq!(e.common().layer, "ARM_CORTE_CHAMADAS");
                    if t.value == "5N7" {
                        assert!(perto(t.height, 0.125));
                        assert_eq!(
                            r[0].values[0],
                            XDataValue::String(CLASSE_CORTE_TEXTO.into())
                        );
                        assert_eq!(r[0].values[3], XDataValue::String("N1_1".into()));
                        assert_eq!(r[0].values[4], XDataValue::String("0.000000".into()));
                        assert_eq!(r[0].values[5], XDataValue::String("0.500000".into()));
                    } else {
                        assert!(perto(t.height, d.altura_titulo));
                        assert_eq!(r[0].values[0], XDataValue::String(CLASSE_CORTE.into()));
                    }
                }
                EntityType::Line(l) => {
                    assert_eq!(e.common().layer, "ARM_CORTE_CHAMADAS");
                    let [ponta, ancora] = d.chamadas[0].linha_chamada;
                    assert!(perto2([l.start.x, l.start.y], ponta));
                    assert!(perto2([l.end.x, l.end.y], ancora));
                }
                outra => panic!("entidade inesperada: {outra:?}"),
            }
        }
        assert_eq!(
            vistas,
            (1, 1, 1, 2),
            "hachura, círculo, barra, dois textos e uma linha"
        );
        assert_eq!(ents.len(), 6);
    }

    #[test]
    fn texto_movido_sem_largura_conhecida_usa_largura_zero() {
        let el = [conjunto(0.0125, vec![[0.0, 0.0]], vec![], vec![])];
        let ch = [chamada("5N7", [-1.0, 0.5], 0.35, [-0.5, 0.6], [0.0, 0.0])];
        let d = desenhar_corte(&el, &ch, [0.0, 0.0], 50.0, "A");
        let ancora = d.chamadas[0].linha_chamada[1];
        let mut movidas = BTreeMap::new();
        // Inserção movida (0,5; 20): a âncora (x = 1) cai dentro de um texto de largura 1, não de 0.
        movidas.insert("N1_1".to_owned(), [0.5, 20.0]);
        let ents = entidades_do_corte("A", &d, &movidas, &BTreeMap::new());
        let linha = ents
            .iter()
            .find_map(|e| match e {
                EntityType::Line(l) => Some(l),
                _ => None,
            })
            .expect("linha de chamada");
        let esperada = ponta_do_texto_movido(ancora, [0.5, 20.0], 0.0, 0.125);
        assert!(perto(linha.start.x, esperada[0]), "x {}", linha.start.x);
        assert!(perto(linha.start.y, esperada[1]));
    }

    /// Caixa de concreto de `lo` a `hi`, com 6 faces; `sem_face` tira uma face (0 a 5) para deixar a peça
    /// aberta. A face 1 é a de cima (z máximo).
    fn caixa(id: &str, lo: [f64; 3], hi: [f64; 3], sem_face: Option<usize>) -> PecaConcreto {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        let faces: [[[f64; 3]; 4]; 6] = [
            [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1], [x0, y0, z1]],
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
        ];
        PecaConcreto {
            id: id.into(),
            tipo: "Pilar".into(),
            nome: id.into(),
            solidos: vec![
                faces
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| Some(*i) != sem_face)
                    .map(|(_, q)| vec![q.to_vec()])
                    .collect(),
            ],
            aberturas: Vec::new(),
        }
    }

    /// Peça padrão dos testes: caixa de (10; 20; 0) a (10,4; 20,6; 3), id e nome «P1».
    fn p1() -> PecaConcreto {
        caixa("P1", [10.0, 20.0, 0.0], [10.4, 20.6, 3.0], None)
    }

    /// Corte de planta z = 1,5 na janela A (9; 19), B (11; 21), inserção (100; 200), escala 50.
    fn corte_planta_z15() -> CorteGravado {
        CorteGravado {
            nome: "K1".into(),
            tipo: TipoCorte::Planta,
            a: [9.0, 19.0, 1.5],
            b: [11.0, 21.0, 1.5],
            profundidade: 2.0,
            z_planta: Some(1.5),
            cota_min: None,
            cota_max: None,
            escala: 50.0,
            estilo: EstiloChamada::Curta,
            insercao: [100.0, 200.0],
        }
    }

    /// Corte vertical A (9; 20,3) → B (11; 20,3), inserção (0; 0), escala 50, com as cotas dadas.
    fn corte_vertical_y203(cotas: Option<[f64; 2]>) -> CorteGravado {
        CorteGravado {
            nome: "K2".into(),
            tipo: TipoCorte::Vertical,
            a: [9.0, 20.3, 0.0],
            b: [11.0, 20.3, 0.0],
            profundidade: 1.0,
            z_planta: None,
            cota_min: cotas.map(|c| c[0]),
            cota_max: cotas.map(|c| c[1]),
            escala: 50.0,
            estilo: EstiloChamada::Curta,
            insercao: [0.0, 0.0],
        }
    }

    /// `true` se `conc` tem uma polilinha de 2 pontos entre `a` e `b` (em qualquer ordem).
    fn tem_segmento(conc: &[(bool, Vec<[f64; 2]>)], a: [f64; 2], b: [f64; 2]) -> bool {
        conc.iter().any(|(_, p)| {
            p.len() == 2
                && ((perto2(p[0], a) && perto2(p[1], b)) || (perto2(p[0], b) && perto2(p[1], a)))
        })
    }

    #[test]
    fn camada_do_concreto() {
        assert_eq!(camada_corte("concreto"), "ARM_CORTE_CONCRETO");
    }

    #[test]
    fn sem_concreto_igual_a_antes() {
        let lista = lista_sintetica();
        let corte = validar_campos(
            &campos("A", true),
            [10.5, 15.0, 0.0],
            [10.5, 25.0, 0.0],
            [0.0, 0.0],
        )
        .expect("válido");
        let com = montar_com_concreto(&corte, &lista, &[]).expect("montagem");
        let sem = montar(&corte, &lista).expect("montagem");
        assert_eq!(com.desenho, sem.desenho);
        assert!(com.desenho.concreto.is_empty());
        assert_eq!(com.pecas_cortadas, 0);
        assert!(com.pecas_abertas.is_empty());
        assert_eq!(com.vazio, sem.vazio);
        assert_eq!(com.larguras, sem.larguras);
    }

    #[test]
    fn concreto_fora_da_caixa() {
        let lista = lista_sintetica();
        let corte = validar_campos(
            &campos("A", true),
            [10.5, 15.0, 0.0],
            [10.5, 25.0, 0.0],
            [0.0, 0.0],
        )
        .expect("válido");
        let sem = montar(&corte, &lista).expect("sem concreto");
        // Caixa que o plano x = 10,5 corta e que passa além das barras em y (de 14 a 26).
        let pecas = [caixa("P2", [10.0, 14.0, 0.0], [11.0, 26.0, 3.0], None)];
        let com = montar_com_concreto(&corte, &lista, &pecas).expect("com concreto");
        assert!(!com.desenho.concreto.is_empty(), "o plano corta a caixa");
        assert_eq!(com.desenho.pontos, sem.desenho.pontos);
        assert_eq!(com.desenho.topos, sem.desenho.topos);
        assert_eq!(com.desenho.linhas, sem.desenho.linhas);
        assert_eq!(com.desenho.chamadas, sem.desenho.chamadas);
        assert_eq!(com.desenho.titulo, sem.desenho.titulo);
        assert!(perto2(com.desenho.origem_caixa, sem.desenho.origem_caixa));
        // Cada ponto do concreto é o da biblioteca, menos a origem da caixa, mais a inserção.
        let plano = plano_de_corte(&corte).expect("plano");
        let origem = com.desenho.origem_caixa;
        let [ix, iy] = corte.insercao;
        let esperados: Vec<(bool, Vec<[f64; 2]>)> = cortar_concreto(&pecas, &plano)
            .iter()
            .flat_map(|c| &c.polilinhas)
            .map(|pl| {
                (
                    pl.fechada,
                    pl.pontos
                        .iter()
                        .map(|[u, v]| [u - origem[0] + ix, v - origem[1] + iy])
                        .collect(),
                )
            })
            .collect();
        assert_eq!(com.desenho.concreto.len(), esperados.len());
        for ((f1, p1), (f2, p2)) in com.desenho.concreto.iter().zip(&esperados) {
            assert_eq!(f1, f2);
            assert_eq!(p1.len(), p2.len());
            for (a, b) in p1.iter().zip(p2) {
                assert!((a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn so_concreto_planta() {
        let corte = corte_planta_z15();
        let m = montar_com_concreto(&corte, &ListaDeFerros::default(), &[p1()]).expect("montagem");
        assert_eq!(m.desenho.concreto.len(), 1);
        let (fechada, pontos) = &m.desenho.concreto[0];
        assert!(*fechada, "laço fechado");
        assert_eq!(pontos.len(), 4);
        for esperado in [
            [100.0, 200.0],
            [100.0, 200.6],
            [100.4, 200.6],
            [100.4, 200.0],
        ] {
            assert!(pontos.iter().any(|p| perto2(*p, esperado)), "{esperado:?}");
        }
        // Sem barra, a caixa é a do concreto: (10; 20).
        assert!(perto2(m.desenho.origem_caixa, [10.0, 20.0]));
        assert!(m.vazio);
        assert_eq!(m.pecas_cortadas, 1);
    }

    #[test]
    fn so_concreto_vertical() {
        let corte = corte_vertical_y203(None);
        let m = montar_com_concreto(&corte, &ListaDeFerros::default(), &[p1()]).expect("montagem");
        assert_eq!(m.desenho.concreto.len(), 1);
        let (fechada, pontos) = &m.desenho.concreto[0];
        assert!(*fechada, "laço fechado");
        assert_eq!(pontos.len(), 4);
        for esperado in [[0.0, 0.0], [0.0, 3.0], [0.4, 3.0], [0.4, 0.0]] {
            assert!(pontos.iter().any(|p| perto2(*p, esperado)), "{esperado:?}");
        }
        assert!(perto2(m.desenho.origem_caixa, [1.0, 0.0]));
    }

    #[test]
    fn vertical_com_cotas_aberta() {
        let corte = corte_vertical_y203(Some([1.0, 2.0]));
        let m = montar_com_concreto(&corte, &ListaDeFerros::default(), &[p1()]).expect("montagem");
        assert_eq!(m.desenho.concreto.len(), 2);
        for (fechada, pontos) in &m.desenho.concreto {
            assert!(!*fechada, "corte entre cotas não fecha");
            assert_eq!(pontos.len(), 2);
        }
        assert!(tem_segmento(&m.desenho.concreto, [0.0, 0.0], [0.0, 1.0]));
        assert!(tem_segmento(&m.desenho.concreto, [0.4, 0.0], [0.4, 1.0]));
    }

    #[test]
    fn plano_fora() {
        let mut corte = corte_planta_z15();
        corte.z_planta = Some(5.0);
        let m = montar_com_concreto(&corte, &ListaDeFerros::default(), &[p1()]).expect("montagem");
        assert!(m.desenho.concreto.is_empty());
        assert_eq!(m.pecas_cortadas, 0);
    }

    #[test]
    fn peca_aberta_avisa() {
        let corte = corte_vertical_y203(None);
        // Sem a face de cima: o contorno tem pontas soltas e a peça sai como aberta.
        let aberta = caixa("P1", [10.0, 20.0, 0.0], [10.4, 20.6, 3.0], Some(1));
        let plano = plano_de_corte(&corte).expect("plano");
        let contornos = cortar_concreto(std::slice::from_ref(&aberta), &plano);
        let soltas: usize = contornos.iter().map(|c| c.pontas_soltas).sum();
        assert_eq!(soltas, 2, "pontas soltas medidas");
        let m = montar_com_concreto(
            &corte,
            &ListaDeFerros::default(),
            std::slice::from_ref(&aberta),
        )
        .expect("montagem");
        assert_eq!(m.pecas_abertas, vec!["P1".to_owned()]);
        // Sem nome, a peça aberta sai pelo id.
        let mut sem_nome = aberta;
        sem_nome.id = "P9".into();
        sem_nome.nome.clear();
        let m =
            montar_com_concreto(&corte, &ListaDeFerros::default(), &[sem_nome]).expect("montagem");
        assert_eq!(m.pecas_abertas, vec!["P9".to_owned()]);
    }

    #[test]
    fn entidades_do_concreto() {
        let m = montar_com_concreto(&corte_planta_z15(), &ListaDeFerros::default(), &[p1()])
            .expect("montagem");
        let ents = entidades_do_corte("K1", &m.desenho, &BTreeMap::new(), &m.larguras);
        let primeira = ents.first().expect("entidade");
        let EntityType::LwPolyline(poli) = primeira else {
            panic!("o concreto sai como polilinha")
        };
        assert_eq!(primeira.common().layer, "ARM_CORTE_CONCRETO");
        assert!(poli.is_closed);
        assert_eq!(poli.vertices.len(), 4);
        let registros = primeira.common().extended_data.records();
        let r = registros.first().expect("carimbo");
        assert!(matches!(r.values.first(), Some(XDataValue::String(c)) if c == CLASSE_CORTE));
        assert!(matches!(r.values.get(1), Some(XDataValue::Integer16(2))));
        assert!(matches!(r.values.get(2), Some(XDataValue::String(n)) if n == "K1"));
        assert!(matches!(r.values.get(3), Some(XDataValue::String(x)) if x == "100.000000"));
        assert!(matches!(r.values.get(4), Some(XDataValue::String(y)) if y == "200.000000"));
        let origem = origem_do_carimbo_geometria(r, "K1").expect("origem");
        assert!(perto2(origem, [100.0, 200.0]));
        let pos = posicao_da_barra(primeira).expect("posição");
        assert!(perto2(pos, [100.0, 200.0]));
    }

    #[test]
    fn entidades_aberta() {
        let m = montar_com_concreto(
            &corte_vertical_y203(Some([1.0, 2.0])),
            &ListaDeFerros::default(),
            &[p1()],
        )
        .expect("montagem");
        let ents = entidades_do_corte("K2", &m.desenho, &BTreeMap::new(), &m.larguras);
        let concreto: Vec<&EntityType> = ents
            .iter()
            .filter(|e| e.common().layer == "ARM_CORTE_CONCRETO")
            .collect();
        assert_eq!(concreto.len(), 2);
        for e in concreto {
            let EntityType::LwPolyline(p) = e else {
                panic!("o concreto sai como polilinha")
            };
            assert!(!p.is_closed);
        }
    }

    #[test]
    fn concreto_com_um_ponto_nao_vira_nada() {
        let mut d = desenhar_corte(&[], &[], [0.0, 0.0], 50.0, "A");
        d.concreto.push((false, vec![[1.0, 1.0]]));
        let ents = entidades_do_corte("A", &d, &BTreeMap::new(), &BTreeMap::new());
        assert!(
            ents.iter()
                .all(|e| e.common().layer != "ARM_CORTE_CONCRETO")
        );
    }
}

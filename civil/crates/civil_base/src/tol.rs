//! Tolerâncias numéricas por grandeza (único lugar com números de tolerância).
//!
//! Todas as tolerâncias são absolutas, exceto [`RELATIVA_HIDRAULICA`], [`RELATIVA_TESTE`],
//! [`RELATIVA_AREA`], [`RELATIVA_METODOS`], [`FORMA_TRIANGULO`], [`FOLGA_BARICENTRICA`],
//! [`EMPATE_FRACAO`], [`HORIZONTAL_CORTE_PECA`], [`EMPATE_LADO_CORTE_PECA`], [`PLANO_SOLIDO_RELATIVA`],
//! [`PARALELO_SOLIDO`], [`VERTICAL_SOLIDO`], [`RUIDO_COORDENADA`] e [`FOLGA_RELATIVA_AVISO`], que são adimensionais.
//! A comparação é inclusiva (`|a - b| <= TOL`) e devolve `false` se qualquer argumento for
//! NaN ou infinito (inclusive `+inf` contra `+inf`).

/// Tolerância de comprimento, em metros.
pub const COMPRIMENTO: f64 = 1e-4;
/// Tolerância de área, em metros quadrados.
pub const AREA: f64 = 1e-6;
/// Área, em metros quadrados, acima da qual a interseção de dois polígonos de planta conta
/// como "há interseção" na envoltória inferior (`AREA · 1e-6`, 1e-12 m²). Um pedaço de
/// recorte com área até [`AREA`] continua sendo descartado; o limiar de interseção é menor
/// porque um triângulo já picotado tem pedaços pequenos, e uma sobreposição de 1e-7 a 1e-6 m²
/// entre eles não pode passar despercebida.
pub const AREA_INTERSECAO: f64 = AREA * 1e-6;
/// Tolerância de volume, em metros cúbicos.
pub const VOLUME: f64 = 1e-6;
/// Tolerância de ângulo, em radianos.
pub const ANGULO: f64 = 1e-9;
/// Tolerância de declividade, em m/m.
pub const DECLIVIDADE: f64 = 1e-7;
/// Tolerância de vazão, em m³/s.
pub const VAZAO: f64 = 1e-6;
/// Tolerância relativa (adimensional) dos cálculos hidráulicos: parada da bisseção, quando a
/// largura do intervalo cai a esta fração da altura máxima da seção.
pub const RELATIVA_HIDRAULICA: f64 = 1e-10;
/// Tolerância relativa (adimensional) dos testes que comparam um resultado calculado com a
/// conta feita à mão (volume de um prisma, área de um trapézio): `1e-9` do maior módulo.
pub const RELATIVA_TESTE: f64 = 1e-9;
/// Tolerância relativa (adimensional) da conferência de área do volume entre superfícies: a
/// soma das áreas dos pedaços de um triângulo (ou pedaço) recortado pelos triângulos de outra
/// TIN não pode passar da área dele vezes `1 + RELATIVA_AREA` (mais [`AREA`]); acima disso a
/// outra TIN tem triângulos sobrepostos em planta.
pub const RELATIVA_AREA: f64 = 1e-4;
/// Distância em planta, em metros, abaixo da qual dois pontos de uma TIN montada por recorte
/// viram um só (o mesmo ponto calculado duas vezes, que difere por arredondamento). 0,1 µm: as
/// interseções do recorte erram até ~1e-8 m em coordenadas locais de centenas de metros. Vale
/// também para a solda e a partição da malha refeita da colagem (`civil_superficie::malha`): um
/// vértice a mais de 0,1 µm de uma quebra não a parte, e fica na lasca que a sopa já tinha.
pub const SOLDA_PLANTA: f64 = 1e-7;
/// Afastamento em planta, em metros, que a TIN de escavação dá a um trecho vertical da linha de
/// superfície (degrau do revestimento ou talude vertical), para não ter dois pontos na mesma
/// planta. Só a TIN muda; as seções e as áreas, não.
pub const DEGRAU_TIN: f64 = 1e-3;
/// Distância, em metros, entre o fim de um trecho de diretriz de eixo 3D de barra do IFC e o
/// início do seguinte: acima disso a curva é descontínua (a barra sai sem eixo); abaixo, é a
/// mesma junta e o ponto repetido sai.
pub const JUNTA_EIXO: f64 = 1e-3;
/// Tolerância relativa (adimensional) entre os métodos de volume (entre superfícies contra
/// semissoma): `5e-3` (0,5%, igual à tolerância da semissoma contra o gabarito, D5). Acima
/// disso o relatório avisa que os métodos divergem.
pub const RELATIVA_METODOS: f64 = 5e-3;
/// Tolerância de inclinação (H:V, adimensional e absoluta): dois trechos de lance com H:V diferindo
/// até isto contam como o mesmo talude na classificação de crista e pé (`civil_secao::cava`).
pub const HV: f64 = 1e-6;
/// Área em planta, em metros quadrados, abaixo da qual um furo fechado da malha refeita é
/// preenchido (sobra de recorte). Os furos medidos na cava ficam até 6,4e-6 m².
pub const AREA_FURO: f64 = 1e-4;
/// Razão adimensional: triângulo com `|área2| ≤ FORMA_TRIANGULO · maior lado²` é degenerado. É a
/// mesma regra que a base aplica ao recusar a superfície (`add_tin_surface_from_triangles`).
pub const FORMA_TRIANGULO: f64 = 1e-12;
/// Folga adimensional das coordenadas baricêntricas ao localizar um ponto num triângulo da sopa
/// (cota de vértice novo de cruzamento e centróide das faces da malha refeita).
pub const FOLGA_BARICENTRICA: f64 = 1e-9;
/// Precisão da bissecção de uma estaca extra da ligação lance a lance do corredor, em metros de
/// estaca: o R- e o R+ de uma troca de assinatura ficam a até 1e-9 m um do outro.
pub const PRECISAO_ESTACA_EXTRA: f64 = 1e-9;
/// Folga da fatia de corte de armadura, em metros: ponto até esta distância atrás do plano de corte
/// ainda conta como visível (`aco_lista::corte`).
pub const FOLGA_FATIA_CORTE: f64 = 1e-3;
/// Grade, em metros, das ordenações e dos desempates do corte de armadura: 1 micrômetro. Duas
/// coordenadas que caem na mesma casa da grade empatam (`aco_lista::corte`).
pub const QUANTUM_ORDEM_CORTE: f64 = 1e-6;
/// Folga de arredondamento contra erro de ponto flutuante nas contas do espaçamento nominal de
/// corte de armadura. Sem unidade: vale tanto em centímetros quanto em número de passos
/// (`aco_lista::corte`).
pub const FOLGA_ARREDONDAMENTO_CORTE: f64 = 1e-9;
/// Metade de 0,1 mm, em centímetros: dois inícios de barra a até isto são o mesmo alinhamento
/// (agrupamento das barras de uma direção, `aco_lista::malha`), e a faixa da barra pode pisar até
/// isto na região proibida sem ser cortada (0,05 mm no cobrimento, `aco_lista::malha`).
pub const MEIO_DECIMO_MM: f64 = 0.005;
/// Ângulo, em graus, abaixo do qual um lado do contorno e a barra são a mesma direção: lado e
/// barra a menos disto são a mesma direção (`aco_lista::malha`, alinhamento e extremos).
pub const ALINHAMENTO_BARRA_GRAUS: f64 = 0.1;
/// Folga, em centímetros, do alinhamento dos extremos das barras: um lado com desnível de até isto
/// conta como quase paralelo à barra. Dois vértices arredondados a 1 mm desencontram até 1,41 mm,
/// então isto não é degrau (`aco_lista::malha`, extremos b0 e b1).
pub const FOLGA_ALINHAMENTO_CM: f64 = 0.15;
/// Solda de nós do contorno do concreto cortado por plano, em casas da grade de 1 µm (3 casas,
/// 3 µm): dois nós a até isto viram um só (`aco_lista::concreto`).
pub const SOLDA_CONCRETO_EM_QUANTA: f64 = 3.0;
/// Tolerância de ponto sobre um segmento do contorno do concreto, em casas da grade de 1 µm (4
/// casas, 4 µm): um ponto a até isto da reta conta como em cima dela (`aco_lista::concreto`).
pub const TOL_PONTO_CONCRETO_EM_QUANTA: f64 = 4.0;
/// Afastamento das amostras de cada lado de um pedaço do contorno do concreto, em casas da grade
/// de 1 µm (10 casas, 10 µm), para decidir se o pedaço é borda (`aco_lista::concreto`).
pub const EPS_LADO_CONCRETO_EM_QUANTA: f64 = 10.0;
/// Vértice a até isto, em casas da grade de 1 µm (4 casas, 4 µm), da reta dos seus vizinhos é
/// colinear e sai do contorno do concreto (`aco_lista::concreto`).
pub const DIST_COLINEAR_CONCRETO_EM_QUANTA: f64 = 4.0;
/// Distância, na unidade do próprio arquivo IFC (metro ou milímetro, como o arquivo gravar, e não em
/// metros), abaixo da qual o último ponto de uma polilinha de perfil repete o primeiro e sai
/// (`aco_lista::ifc::concreto`, B5). 1e-9: uma parte em um bilhão da unidade do arquivo.
pub const PONTO_REPETIDO_PERFIL_IFC: f64 = 1e-9;
/// Empate entre frações adimensionais (0 a 1) de comprimento de conjunto dentro de peças: duas
/// frações a até isto contam como iguais, e então vence a peça de menor volume
/// (`civil_bim::vinculo`).
pub const EMPATE_FRACAO: f64 = 1e-9;
/// Tolerância de plano da forma do concreto (`aco_lista::forma`), em metros: vértice no plano de uma
/// tampa, ponto igual a outro e ponto de laço que se confunde com o vizinho (1 µm).
pub const PLANO_FORMA: f64 = 1e-6;
/// Tolerância angular da forma do concreto (`aco_lista::forma`), adimensional: seno (paralelo) ou
/// cosseno (perpendicular) abaixo disto contam como a direção pedida.
pub const ANGULO_FORMA: f64 = 1e-6;
/// Área mínima, em metros quadrados, de uma face ou tampa da forma do concreto (`aco_lista::forma`).
pub const AREA_FACE_FORMA: f64 = 1e-9;
/// Empate relativo entre medidas e folga das regras de proposta da forma do concreto
/// (`aco_lista::forma`), adimensional: medidas a até isto (1 ppm) contam como iguais, e a fronteira de
/// uma regra cai sempre do mesmo lado. Substitui `EMPATE_FRACAO` nessa forma.
pub const EMPATE_FORMA: f64 = 1e-6;
/// Quanto a abertura convexa da forma do concreto é alargada para achar o entalhe na borda da peça
/// (`aco_lista::forma::entalhar`), em metros (10 µm, 1ª tentativa). O entalhe sai de 10 a 40 µm maior que
/// a abertura: quatro tentativas, com 1×, 2×, 3× e 4× esta constante.
pub const ALARGA_ABERTURA_FORMA: f64 = 1e-5;
/// Planicidade e reta do croqui de barra, em centímetros: ponto a mais deste desvio da reta ou do
/// plano é barra não plana ou curva (`aco_lista::croqui`).
pub const PLANO_CROQUI_CM: f64 = 0.05;
/// Ponto repetido do eixo da barra, em centímetros: ponto a até isto do anterior sai, e a grade
/// `q(x)` do croqui tem este passo (`aco_lista::croqui`).
pub const PONTO_REPETIDO_CROQUI_CM: f64 = 0.01;
/// Confere o comprimento do croqui com a polilinha, em centímetros: a diferença admitida é esta mais
/// 0,3% do comprimento dos arcos (`aco_lista::croqui`).
pub const COMPRIMENTO_CROQUI_CM: f64 = 0.2;
/// Folga do meio centímetro das cotas do croqui, em centímetros: uma cota de x,5 cm (com a folga) sobe
/// para o inteiro de cima (`aco_lista::croqui`).
pub const MEIO_CM_CROQUI: f64 = 0.02;
/// Tolerância de comprimento da folha de armação, em milímetros de papel (1 µm): caixas, cotas e
/// pontos a menos disto são o mesmo, e a grade `q(x)` do arranjo tem este passo (`aco_lista::folha`).
pub const FOLHA_MM: f64 = 0.001;
/// Comprimento abaixo do qual um segmento da folha é degenerado, em milímetros de papel (1e-9); o
/// mesmo limite vale para um lado do croqui de entrada, em centímetros (`aco_lista::folha`).
pub const DEGENERADO_FOLHA_MM: f64 = 1e-9;
/// Folga adimensional da contagem de trechos de um arco do croqui esquemático da folha: a conta
/// `ceil(|giro| / 15° − folga)` absorve o erro de ponto flutuante em cima de um número inteiro
/// (`aco_lista::folha::celula`).
pub const PASSO_ARCO_FOLHA: f64 = 1e-6;
/// Folga da janela do corte de peça em volta dos eixos das barras, em metros: a janela da vista
/// e das seções vai até isto além da caixa das barras (`aco_lista::cortes_da_peca`).
pub const JANELA_CORTE_PECA: f64 = 0.15;
/// Folga do eixo da barra ao plano de corte de peça, em metros: o plano fica a `Ø/2` mais isto do
/// eixo, para a barra inteira ficar do lado certo (`aco_lista::cortes_da_peca`).
pub const FOLGA_CORTE_PECA: f64 = 0.005;
/// Trecho de eixo mais curto que isto, em metros, não define a direção da peça (`aco_lista::cortes_da_peca`).
pub const COMPRIMENTO_MIN_DIRECAO_CORTE_PECA: f64 = 0.01;
/// Grade, em metros, do comprimento do trecho na escolha da direção da peça: 1 mm, o mesmo passo do
/// protótipo (`aco_lista::cortes_da_peca`).
pub const QUANTUM_DIRECAO_CORTE_PECA: f64 = 1e-3;
/// Passo angular, em radianos, da chave de desempate da direção da peça: 1 µrad. Ângulos a menos
/// disto (e o de `-90°`, que vira `+90°`) empatam (`aco_lista::cortes_da_peca`).
pub const PASSO_ANGULO_CORTE_PECA: f64 = 1e-6;
/// Profundidade, em metros, da seção que não acha barra transversal para mirar: 5 cm
/// (`aco_lista::cortes_da_peca`).
pub const PROFUNDIDADE_SEM_TRANSVERSAL_CORTE_PECA: f64 = 0.05;
/// Faixa de coordenada, em metros, dentro da qual uma barra transversal conta como cortada pela
/// seção: 1 µm, a grade do corte (`aco_lista::cortes_da_peca`).
pub const FAIXA_CORTE_PECA: f64 = 1e-6;
/// Maior vão, em metros, até a próxima barra da mesma camada da laje, para a seção ir até ela: 35 cm,
/// pouco acima do maior espaçamento usual de malha (33 cm) (`aco_lista::cortes_da_peca`).
pub const VAO_CAMADA_CORTE_PECA: f64 = 0.35;
/// Inclinação relativa (desnível sobre comprimento, adimensional) abaixo da qual um trecho de barra
/// é horizontal, para achar o nível de uma camada: 1% (`aco_lista::cortes_da_peca`).
pub const HORIZONTAL_CORTE_PECA: f64 = 0.01;
/// Empate, em componente de vetor unitário (adimensional), entre os eixos X e Y para dar o nome do
/// lado de uma elevação (`aco_lista::cortes_da_peca`).
pub const EMPATE_LADO_CORTE_PECA: f64 = 1e-9;
/// Grade, em centímetros, do espaçamento das barras na assinatura de uma seção: 0,001 cm. Duas
/// seções com o mesmo espaçamento nesta grade são a mesma (`aco_lista::cortes_da_peca`).
pub const QUANTUM_ESPACAMENTO_CM: f64 = 1e-3;
/// Folga, em décimos de milímetro (1e-5 cm), somada antes do arredondamento de uma cota de barra para
/// a chave e o N do conjunto modelado (`aco_lista::conjunto`). Uma cota no meio de um décimo (36,625 cm
/// com ruído de ponto flutuante) sobe sempre para o décimo de cima, e barras iguais não viram N
/// diferentes.
pub const EMPATE_DECIMO_MM: f64 = 1e-3;

/// Ruído do eixo do Revit ao converter (`aco_lista::converter`), em cm. A lista grava cada eixo com 4 casas em
/// metro (até 0,005 cm por coordenada), e a diferença de dois pontos em 3D cabe em 0,02 cm.
pub const RUIDO_CONVERSAO_CM: f64 = 0.02;
/// Cotas (e desvios, por `ANGULO_CONVERSAO`) de barras do mesmo grupo de conversão valem até isto, em cm
/// (`aco_lista::converter`).
pub const FORMA_CONVERSAO_CM: f64 = 0.05;
/// Barra fora do passo regular de um trecho, em cm (`aco_lista::converter`): o cone de passos tem esta folga
/// em relação à 1ª barra.
pub const PASSO_CONVERSAO_CM: f64 = 0.03;
/// Desvio máximo, barra a barra, entre o eixo refeito pelo modelo e o do Revit, em cm
/// (`aco_lista::converter`).
pub const DESVIO_CONVERSAO_CM: f64 = 0.1;
/// Desvio de canto de barras do mesmo grupo de conversão, em graus (`aco_lista::converter`). Vale também
/// para o desvio das barras de um grupo contra o do 1º conjunto.
pub const ANGULO_CONVERSAO: f64 = 0.1;
/// Marca de um conjunto do Revit contra um conjunto da lista, em metros: cada número da caixa envolvente, do
/// centro e de cada ponta vale até 1 mm (`aco_lista::converter`, `tirar_convertidos`).
pub const CAIXA_CONVERSAO_M: f64 = 1e-3;
/// Regularização relativa (fração do traço) do sistema 3×3 do ajuste rígido da conversão, para o caso de
/// uma barra reta, que deixa o giro em torno do próprio eixo sem restrição (`aco_lista::converter`).
pub const REGULARIZACAO_AJUSTE_CONVERSAO: f64 = 1e-9;

/// Folga relativa do sólido livre (`civil_bim::livre`), adimensional: um vértice conta como no plano de
/// uma face se a distância dele ao plano é menor que isto vezes `max(diagonal da caixa, 1 m)`. O fundo
/// da peça usa a mesma folga na cota mínima.
pub const PLANO_SOLIDO_RELATIVA: f64 = 1e-6;
/// Folga de cosseno do sólido livre (`civil_bim::livre`), adimensional: "normal paralela", "horizontal" e
/// o limite de 45° de uma face plana valem até isto (em módulo de `|n·w| − 1` ou de `nz`).
pub const PARALELO_SOLIDO: f64 = 1e-9;
/// Componente vertical do sólido livre (`civil_bim::livre`), adimensional: uma face plana com `|nz|` até
/// isto é face vertical (parede).
pub const VERTICAL_SOLIDO: f64 = 1e-6;
/// Ruído da coordenada do sólido livre (`civil_bim::livre`), adimensional: a área dupla de um triângulo
/// com vértice de ruído fica até `RUIDO_COORDENADA · f64::EPSILON · max(maior |coordenada|, diagonal)`
/// vezes o maior lado. Abaixo disso, o vértice está na reta (a coordenada tem só as casas do f64 que ela
/// tem) e a triangulação o tira de uma face sem orelha, em vez de recusar o sólido.
pub const RUIDO_COORDENADA: f64 = 8.0;
/// Folga, em centímetros, da comparação de uma medida com o limite de um aviso de detalhamento (`aco_lista::avisos`): a peça lida do
/// Revit tem 4 casas em metro. O valor só avisa se passa do limite por mais que isto.
pub const FOLGA_AVISO_CM: f64 = 0.02;
/// Folga relativa (adimensional) da taxa e da área de aço nos avisos de detalhamento (`aco_lista::avisos`).
pub const FOLGA_RELATIVA_AVISO: f64 = 1e-9;

fn igual(a: f64, b: f64, tol: f64) -> bool {
    a.is_finite() && b.is_finite() && (a - b).abs() <= tol
}

fn nulo(a: f64, tol: f64) -> bool {
    a.is_finite() && a.abs() <= tol
}

/// Indica se dois comprimentos diferem no máximo de [`COMPRIMENTO`]; `false` se NaN ou infinito.
pub fn igual_comprimento(a: f64, b: f64) -> bool {
    igual(a, b, COMPRIMENTO)
}
/// Indica se um comprimento é nulo (`|a| <= COMPRIMENTO`); `false` se NaN ou infinito.
pub fn nulo_comprimento(a: f64) -> bool {
    nulo(a, COMPRIMENTO)
}
/// Indica se duas áreas diferem no máximo de [`AREA`]; `false` se NaN ou infinito.
pub fn igual_area(a: f64, b: f64) -> bool {
    igual(a, b, AREA)
}
/// Indica se uma área é nula (`|a| <= AREA`); `false` se NaN ou infinito.
pub fn nulo_area(a: f64) -> bool {
    nulo(a, AREA)
}
/// Indica se dois volumes diferem no máximo de [`VOLUME`]; `false` se NaN ou infinito.
pub fn igual_volume(a: f64, b: f64) -> bool {
    igual(a, b, VOLUME)
}
/// Indica se um volume é nulo (`|a| <= VOLUME`); `false` se NaN ou infinito.
pub fn nulo_volume(a: f64) -> bool {
    nulo(a, VOLUME)
}
/// Indica se dois ângulos diferem no máximo de [`ANGULO`]; `false` se NaN ou infinito.
/// Não trata a volta de 2π.
pub fn igual_angulo(a: f64, b: f64) -> bool {
    igual(a, b, ANGULO)
}
/// Indica se um ângulo é nulo (`|a| <= ANGULO`); `false` se NaN ou infinito.
pub fn nulo_angulo(a: f64) -> bool {
    nulo(a, ANGULO)
}
/// Indica se duas declividades diferem no máximo de [`DECLIVIDADE`]; `false` se NaN ou infinito.
pub fn igual_declividade(a: f64, b: f64) -> bool {
    igual(a, b, DECLIVIDADE)
}
/// Indica se uma declividade é nula (`|a| <= DECLIVIDADE`); `false` se NaN ou infinito.
pub fn nulo_declividade(a: f64) -> bool {
    nulo(a, DECLIVIDADE)
}
/// Indica se duas vazões diferem no máximo de [`VAZAO`]; `false` se NaN ou infinito.
pub fn igual_vazao(a: f64, b: f64) -> bool {
    igual(a, b, VAZAO)
}
/// Indica se uma vazão é nula (`|a| <= VAZAO`); `false` se NaN ou infinito.
pub fn nulo_vazao(a: f64) -> bool {
    nulo(a, VAZAO)
}
/// Indica se dois valores hidráulicos diferem no máximo de [`RELATIVA_HIDRAULICA`] vezes o
/// maior dos módulos (`|a - b| <= RELATIVA_HIDRAULICA * max(|a|, |b|)`); `false` se NaN ou
/// infinito. Perto de zero a comparação é quase exata: dois valores só são iguais a 0 se
/// forem idênticos.
pub fn igual_relativa_hidraulica(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite() && (a - b).abs() <= RELATIVA_HIDRAULICA * a.abs().max(b.abs())
}

/// Indica se dois valores diferem no máximo de [`RELATIVA_TESTE`] vezes o maior dos módulos
/// (`|a - b| <= RELATIVA_TESTE * max(|a|, |b|)`); `false` se NaN ou infinito. Perto de zero a
/// comparação é quase exata: dois valores só são iguais a 0 se forem idênticos (para esperado
/// nulo, use `nulo_*` da grandeza).
pub fn igual_relativa_teste(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite() && (a - b).abs() <= RELATIVA_TESTE * a.abs().max(b.abs())
}

/// Indica se a área `parte` cabe em `todo`: `parte <= todo · (1 + RELATIVA_AREA) + AREA`;
/// `false` se NaN ou infinito. Usada na conferência de área do volume entre superfícies (a
/// soma dos pedaços recortados não pode passar da área do que foi recortado).
pub fn area_cabe(parte: f64, todo: f64) -> bool {
    parte.is_finite() && todo.is_finite() && parte <= todo * (1.0 + RELATIVA_AREA) + AREA
}

/// Indica se uma diferença relativa entre métodos de volume (adimensional, por exemplo
/// `(a - b) / b`) está dentro de [`RELATIVA_METODOS`] (`|relativa| <= RELATIVA_METODOS`);
/// `false` se NaN ou infinita.
pub fn dentro_relativa_metodos(relativa: f64) -> bool {
    nulo(relativa, RELATIVA_METODOS)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Base grande (coordenada UTM típica), exatamente representável.
    const GRANDE: f64 = 7_500_000.0;

    /// Soma `passos` ULPs (positivos) a `a`; a diferença `b - a` é exata para
    /// números do mesmo binade, então é múltiplo exato do ULP.
    fn mais_ulps(a: f64, passos: u64) -> f64 {
        f64::from_bits(a.to_bits() + passos)
    }

    /// Verifica uma grandeza completa.
    ///
    /// Perto de 0: diferenças de 0,99·tol e 1,01·tol (representáveis com folga).
    ///
    /// Perto de 7,5e6 o espaçamento de f64 é 2^-30 (~9,3e-10), então 0,99·tol e
    /// 1,01·tol não são representáveis para tol de 1e-6 a 1e-9 (para 1e-9 há apenas
    /// 1 ULP abaixo da tolerância). Por isso a diferença é construída em ULPs:
    /// `n = floor(tol/ulp)` passos dão diferença `n·ulp <= tol` (igual) e `n+1` passos
    /// dão `(n+1)·ulp > tol` (diferente). A divisão por potência de 2 é exata, logo
    /// isto não depende de arredondamento.
    fn confere(tol: f64, igual_fn: fn(f64, f64) -> bool, nulo_fn: fn(f64) -> bool) {
        // Perto de 0.
        let dentro = 0.99 * tol;
        let fora = 1.01 * tol;
        assert!(igual_fn(0.0, dentro));
        assert!(igual_fn(dentro, 0.0));
        assert!(igual_fn(0.0, -dentro));
        assert!(!igual_fn(0.0, fora));
        assert!(!igual_fn(fora, 0.0));
        assert!(!igual_fn(0.0, -fora));
        assert!(igual_fn(0.0, 0.0));
        assert!(igual_fn(1.0, 1.0));
        // O limite é inclusivo e exato (0,0 e `tol` são exatos): `<=`, nunca `<`.
        assert!(igual_fn(0.0, tol));
        assert!(igual_fn(tol, 0.0));
        assert!(nulo_fn(tol));
        assert!(nulo_fn(dentro));
        assert!(nulo_fn(-dentro));
        assert!(!nulo_fn(fora));
        assert!(!nulo_fn(-fora));
        assert!(nulo_fn(0.0));
        assert!(nulo_fn(-0.0));
        // Perto de 7,5e6.
        let ulp = mais_ulps(GRANDE, 1) - GRANDE;
        let n = (tol / ulp).floor() as u64;
        assert!(n >= 1, "a tolerância deve valer ao menos 1 ULP");
        let b_dentro = mais_ulps(GRANDE, n);
        let b_fora = mais_ulps(GRANDE, n + 1);
        assert!(igual_fn(GRANDE, b_dentro));
        assert!(igual_fn(b_dentro, GRANDE));
        assert!(!igual_fn(GRANDE, b_fora));
        assert!(!igual_fn(b_fora, GRANDE));
        assert!(igual_fn(-GRANDE, -b_dentro));
        assert!(!igual_fn(-GRANDE, -b_fora));
        // Mesmo valor igual a si mesmo.
        assert!(igual_fn(GRANDE, GRANDE));
        // NaN em cada posição.
        assert!(!igual_fn(f64::NAN, 0.0));
        assert!(!igual_fn(0.0, f64::NAN));
        assert!(!igual_fn(f64::NAN, f64::NAN));
        assert!(!nulo_fn(f64::NAN));
        // Infinitos.
        assert!(!igual_fn(f64::INFINITY, f64::INFINITY));
        assert!(!igual_fn(f64::NEG_INFINITY, f64::NEG_INFINITY));
        assert!(!igual_fn(f64::INFINITY, f64::NEG_INFINITY));
        assert!(!igual_fn(f64::INFINITY, 0.0));
        assert!(!igual_fn(0.0, f64::INFINITY));
        assert!(!nulo_fn(f64::INFINITY));
        assert!(!nulo_fn(f64::NEG_INFINITY));
        // -0,0 contra 0,0.
        assert!(igual_fn(-0.0, 0.0));
        assert!(igual_fn(0.0, -0.0));
        // Simetria.
        for (a, b) in [
            (0.0, dentro),
            (0.0, fora),
            (GRANDE, b_dentro),
            (GRANDE, b_fora),
            (3.0, -2.0),
        ] {
            assert_eq!(igual_fn(a, b), igual_fn(b, a));
        }
    }

    #[test]
    fn constantes_batem_com_a_arquitetura() {
        assert_eq!(COMPRIMENTO.to_bits(), 1e-4_f64.to_bits());
        assert_eq!(AREA.to_bits(), 1e-6_f64.to_bits());
        assert_eq!(VOLUME.to_bits(), 1e-6_f64.to_bits());
        assert_eq!(ANGULO.to_bits(), 1e-9_f64.to_bits());
        assert_eq!(DECLIVIDADE.to_bits(), 1e-7_f64.to_bits());
        assert_eq!(VAZAO.to_bits(), 1e-6_f64.to_bits());
        assert_eq!(RELATIVA_HIDRAULICA.to_bits(), 1e-10_f64.to_bits());
        assert_eq!(RELATIVA_TESTE.to_bits(), 1e-9_f64.to_bits());
        assert_eq!(RELATIVA_AREA.to_bits(), 1e-4_f64.to_bits());
        assert_eq!(RELATIVA_METODOS.to_bits(), 5e-3_f64.to_bits());
        assert_eq!(SOLDA_CONCRETO_EM_QUANTA.to_bits(), 3.0_f64.to_bits());
        assert_eq!(TOL_PONTO_CONCRETO_EM_QUANTA.to_bits(), 4.0_f64.to_bits());
        assert_eq!(EPS_LADO_CONCRETO_EM_QUANTA.to_bits(), 10.0_f64.to_bits());
        assert_eq!(
            DIST_COLINEAR_CONCRETO_EM_QUANTA.to_bits(),
            4.0_f64.to_bits()
        );
        assert_eq!(PONTO_REPETIDO_PERFIL_IFC.to_bits(), 1e-9_f64.to_bits());
        assert_eq!(EMPATE_FRACAO.to_bits(), 1e-9_f64.to_bits());
        assert_eq!(FOLGA_AVISO_CM.to_bits(), 0.02_f64.to_bits());
        assert_eq!(FOLGA_RELATIVA_AVISO.to_bits(), 1e-9_f64.to_bits());
    }

    #[test]
    fn constantes_da_forma_do_concreto() {
        assert_eq!(PLANO_FORMA.to_bits(), 1e-6_f64.to_bits());
        assert_eq!(ANGULO_FORMA.to_bits(), 1e-6_f64.to_bits());
        assert_eq!(AREA_FACE_FORMA.to_bits(), 1e-9_f64.to_bits());
        assert_eq!(EMPATE_FORMA.to_bits(), 1e-6_f64.to_bits());
        assert_eq!(ALARGA_ABERTURA_FORMA.to_bits(), 1e-5_f64.to_bits());
    }

    #[test]
    fn area_cabe_na_outra() {
        // 100 m²: cabe até 100 · (1 + 1e-4) + 1e-6 = 100,010001 m².
        assert!(area_cabe(100.0, 100.0));
        assert!(area_cabe(100.01, 100.0));
        assert!(!area_cabe(100.0101, 100.0));
        // Perto de zero vale a folga absoluta de AREA.
        assert!(area_cabe(0.5 * AREA, 0.0));
        assert!(!area_cabe(2.0 * AREA, 0.0));
        assert!(area_cabe(0.0, 1.0));
        assert!(!area_cabe(f64::NAN, 1.0));
        assert!(!area_cabe(1.0, f64::NAN));
        assert!(!area_cabe(f64::INFINITY, f64::INFINITY));
    }

    #[test]
    fn relativa_metodos() {
        assert!(dentro_relativa_metodos(0.0));
        assert!(dentro_relativa_metodos(0.004));
        assert!(dentro_relativa_metodos(-0.004));
        assert!(dentro_relativa_metodos(RELATIVA_METODOS));
        assert!(!dentro_relativa_metodos(0.006));
        assert!(!dentro_relativa_metodos(-0.006));
        assert!(!dentro_relativa_metodos(f64::NAN));
        assert!(!dentro_relativa_metodos(f64::INFINITY));
    }

    #[test]
    fn relativa_teste() {
        // Escala 1: dentro e fora do limite, nos dois sentidos.
        assert!(igual_relativa_teste(1.0, 1.0));
        assert!(igual_relativa_teste(1.0, 1.0 + 0.5 * RELATIVA_TESTE));
        assert!(igual_relativa_teste(1.0 + 0.5 * RELATIVA_TESTE, 1.0));
        assert!(!igual_relativa_teste(1.0, 1.0 + 2.0 * RELATIVA_TESTE));
        assert!(!igual_relativa_teste(1.0 + 2.0 * RELATIVA_TESTE, 1.0));
        // Escala 1e6 (volume de um prisma grande): o mesmo erro relativo vale mais em absoluto.
        let grande = 1.0e6;
        assert!(igual_relativa_teste(
            grande,
            grande * (1.0 + 0.5 * RELATIVA_TESTE)
        ));
        assert!(!igual_relativa_teste(
            grande,
            grande * (1.0 + 2.0 * RELATIVA_TESTE)
        ));
        // Sinais opostos nunca são iguais fora do zero.
        assert!(!igual_relativa_teste(1.0, -1.0));
        // Perto de zero é quase exata.
        assert!(igual_relativa_teste(0.0, 0.0));
        assert!(igual_relativa_teste(-0.0, 0.0));
        assert!(!igual_relativa_teste(0.0, 1.0e-300));
        // NaN e infinitos.
        assert!(!igual_relativa_teste(f64::NAN, 1.0));
        assert!(!igual_relativa_teste(1.0, f64::NAN));
        assert!(!igual_relativa_teste(f64::INFINITY, f64::INFINITY));
        assert!(!igual_relativa_teste(f64::NEG_INFINITY, 1.0));
    }

    #[test]
    fn relativa_hidraulica() {
        // Escala 1: dentro e fora do limite, nos dois sentidos.
        assert!(igual_relativa_hidraulica(1.0, 1.0));
        assert!(igual_relativa_hidraulica(
            1.0,
            1.0 + 0.5 * RELATIVA_HIDRAULICA
        ));
        assert!(!igual_relativa_hidraulica(
            1.0,
            1.0 + 2.0 * RELATIVA_HIDRAULICA
        ));
        assert!(igual_relativa_hidraulica(
            1.0 + 0.5 * RELATIVA_HIDRAULICA,
            1.0
        ));
        // Escala 1e6: o mesmo erro relativo vale em valor absoluto 1e6 vezes maior.
        let grande = 1.0e6;
        assert!(igual_relativa_hidraulica(
            grande,
            grande * (1.0 + 0.5 * RELATIVA_HIDRAULICA)
        ));
        assert!(!igual_relativa_hidraulica(
            grande,
            grande * (1.0 + 2.0 * RELATIVA_HIDRAULICA)
        ));
        // Perto de zero é quase exata.
        assert!(igual_relativa_hidraulica(0.0, 0.0));
        assert!(!igual_relativa_hidraulica(0.0, 1.0e-300));
        // NaN e infinitos.
        assert!(!igual_relativa_hidraulica(f64::NAN, 1.0));
        assert!(!igual_relativa_hidraulica(1.0, f64::NAN));
        assert!(!igual_relativa_hidraulica(f64::INFINITY, f64::INFINITY));
        assert!(!igual_relativa_hidraulica(f64::NEG_INFINITY, 1.0));
    }

    #[test]
    fn comprimento() {
        confere(COMPRIMENTO, igual_comprimento, nulo_comprimento);
    }
    #[test]
    fn area() {
        confere(AREA, igual_area, nulo_area);
    }
    #[test]
    fn volume() {
        confere(VOLUME, igual_volume, nulo_volume);
    }
    #[test]
    fn angulo() {
        confere(ANGULO, igual_angulo, nulo_angulo);
    }
    #[test]
    fn declividade() {
        confere(DECLIVIDADE, igual_declividade, nulo_declividade);
    }
    #[test]
    fn vazao() {
        confere(VAZAO, igual_vazao, nulo_vazao);
    }

    #[test]
    fn tolerancias_sao_independentes_por_grandeza() {
        // 5e-7 é igual para área e vazão (1e-6), mas diferente para ângulo e declividade.
        assert!(igual_area(0.0, 5e-7));
        assert!(igual_vazao(0.0, 5e-7));
        assert!(!igual_declividade(0.0, 5e-7));
        assert!(!igual_angulo(0.0, 5e-7));
    }
}

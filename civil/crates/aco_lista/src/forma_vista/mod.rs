//! Superfícies, geometria 2D, arestas e vistas da prancha de fôrma (Partes 2A e 2B), e a face de cada
//! triângulo da malha do sólido (Parte 2C1, `faces`: regras F1 a F6b).
//!
//! Porta para Rust, linha a linha, o protótipo Python do diretor (`prototipo/superficie.py`,
//! `geo2d.py`, `corte_concreto.py` e `forma_vistas.py`, 28/12/2026). O Python é a especificação.
//! `PecaForma::nova` mede a peça (Parte 1); `PecaForma::referencial` e `PecaForma::vista` desenham
//! (Parte 2): ver `docs/aco_lista.md`, seção «Vistas da prancha de fôrma».
//!
//! Regras (copiadas do protótipo):
//! - N1 cada face traz a superfície dela: plano, cone (o cilindro é cone de semiângulo 0), esfera,
//!   toro ou spline. A normal num ponto sai da fórmula da superfície, nunca da malha. Cone: raio na
//!   altura `h` é `raio + h·tg`, normal = radial − eixo·tg. Esfera: ponto − centro. Toro: ponto −
//!   (ponto mais perto do círculo do eixo).
//! - N2 spline: B-spline racional como o ACIS guarda (`pontos` homogêneos, já multiplicados pelo
//!   peso; `u` mais rápido). Acha (u, v) do ponto por Gauss-Newton a partir da melhor de 9 × 33
//!   amostras, com 30 voltas; normal = Su × Sv.
//! - N3 o sinal sai da malha: a normal exata é virada para o lado do triângulo (que já aponta para
//!   fora do concreto). Não se usa a orientação da superfície.
//! - N4 normal indefinida (ápice de cone, centro de esfera, eixo do toro, Su × Sv nulo) ou superfície
//!   sem leitor: média das normais dos triângulos da MESMA face em volta do vértice, com peso do
//!   ângulo; a face fica marcada `aproximada`.
//! - A1 aresta = aresta da malha entre dois triângulos de faces diferentes. Dentro de uma face
//!   (inclusive a costura do cilindro) não há aresta. Aresta com 1 triângulo (malha aberta) ou mais
//!   de 2 (sólidos que se tocam) é contada como viva.
//! - A2 lisa ou viva: ângulo entre as normais exatas das duas faces nas DUAS pontas da aresta. Viva
//!   se passa de 0,1 grau em alguma das pontas; senão é lisa. Se uma das faces tem normal
//!   aproximada, o limite sobe para 5 graus.
//! - V1 referencial: frente = maior face plana vertical; empate por centro de massa e distância; peça
//!   simétrica nos dois sentidos usa a normal mais perto de -Y, depois de -X.
//! - V2 planta: olhar para baixo, direita = e0, cima = e1; o norte sai em `norte_na_planta`.
//! - V3 corte: vértice com `d·p - plano <= 0` é de cá; a seção sai da malha (cada aresta cortada tem
//!   um ponto na grade de 1 µm, calculado de cá para lá); segmento orientado pelo triângulo, par
//!   contrário se anula, laço fino (até 4 µm) sai.
//! - V4 vista além: recorte em `d·p >= plano`; o que cai dentro da seção, ou a até 2 mm dela, some.
//! - V5 lado alto: `+1` lado de cá à esquerda da linha, `-1` à direita, `0` sem degrau.
//! - A3 contorno aparente das faces curvas: troca de sinal de `normal·olhar`; o zero conta de costas.
//! - A4 cada ponto do contorno sai da corda e vai para a superfície (com as normais das pontas).
//! - A5 visibilidade do contorno com o segmento afastado `2·flecha + 0,01 mm` (flecha por face).
//! - A6 ponto que chega em aresta viva vai para a curva comum às duas faces.
//! - V6 cobertura: a linha é coberta pelos triângulos encolhidos; se sobra trecho visível, uma segunda
//!   passada com a linha deslocada `JUNTA_VISTA` para cada lado, sem triângulos de perfil e com fundo de
//!   1 mm, fecha a fresta de emenda (B1 da revisão).
//! - A7 segmentos emendados e simplificados (Douglas-Peucker, 0,05 mm); o lado alto de cada trecho sai
//!   da normal da A5 e do próprio trecho (K3).
//! - A8 o corte é feito na malha: num plano que não passa pelos vértices, o nó da seção fica dentro da
//!   corda, até uma flecha para dentro do concreto. Só para as COTAS (`linhas`), cada nó vai para a
//!   superfície exata SEM SAIR DO PLANO (A9) e o laço é simplificado com folga `RETO_CONTORNO_VISTA`
//!   (maior flecha da peça, se alguma face é aproximada), a partir do vértice mais longe do meio da
//!   CAIXA do laço (empate `EMPATE_LACO_VISTA`). Desenho, hachura e área usam o laço da malha.
//! - A9 nó exato: em cada triângulo do nó, `h = ½ Σ w_i (v_i − p)·n_i` (a conta de A4) e `m` = normal
//!   interpolada, no papel. Normais iguais nos triângulos do nó (`|m1 × m2| < PARALELAS_VISTA`) desloca
//!   `h m / |m|²`; diferentes, resolve `d·m1 = h1`, `d·m2 = h2`. Superfície quase paralela ao plano
//!   (`|m| < RASANTE_VISTA`) não desloca.
//! - A10 cumes (só para as cotas): ponto em que uma linha CURVA é extrema no eixo `k` do papel (0
//!   horizontal, 1 vertical). Vale nas arestas vivas curvas (tangente = produto das duas normais) e nos
//!   segmentos do corte em face curva (tangente = perpendicular de `m`). Tangentes das pontas com
//!   sinais contrários em `k`: o ponto sai da cúbica de Hermite com essas tangentes; tangente nula
//!   numa ponta (`|t_k| <= TANGENTE_CUME_VISTA`): o ponto é a ponta. Só fica o cume a até 2 flechas +
//!   `CUME_REPETIDO_VISTA` de uma linha de `linhas`; o sentido (+1 o lado alto está em +k) sai dela.
//!   Repetidos a menos de `CUME_REPETIDO_VISTA` saem uma vez.
//! - M8 planta de teto (`planta_de_teto`): a vista para +Z espelhada em `x`; `direita` é `−r`, `cima` é
//!   `u`. O sentido de cada linha fica e o lado alto troca de sinal; o cume do eixo horizontal troca de
//!   sentido.
//! - G1 retas: dois segmentos estão na mesma reta quando as duas pontas do segundo ficam a até
//!   2 µm da reta do primeiro. Os segmentos entram do mais comprido para o mais curto; cada um vira
//!   um intervalo de inteiros (µm) ao longo da reta, com direção canônica (dx > 0, ou dx = 0 e dy > 0).
//! - G2 união: intervalos da mesma reta que se tocam ou se cobrem viram um. Subtração: intervalo a
//!   intervalo.
//! - G3 fora da região: de um segmento sai o que está dentro da região (par-ímpar) ou a até `dist`
//!   da borda dela.
//! - G6 laços: segmentos orientados (material à esquerda); em nó com mais de uma saída segue a de
//!   maior giro à esquerda. Laço de área positiva é contorno de fora; negativa, vazio.
//! - G7 toco: o limite de comprimento vale para o CONJUNTO de segmentos ligados pelas pontas (nós a
//!   até 20 µm), não para cada segmento.
//! - G8 cadeia: segmentos ligados num nó de exatamente 2 pontas, com giro de até 30 graus, viram uma
//!   linha contínua. A cadeia começa na ponta solta de menor (x, y); fechada, no menor nó.
//!
//! Diferenças em relação ao Python (e só estas):
//! 1. Origem de trabalho: `PecaForma::nova` acha `M = max |coordenada|`. Se `M > 100` m, a origem é
//!    `floor(mínimo)` de cada eixo; senão, zero. Vértices e superfícies são guardados já sem a origem.
//! 2. Triângulo com vértice repetido (`[3, 3, 7]`) é descartado antes das conferências, com a face
//!    dele. Se não sobra nenhum, `MalhaVazia`.
//! 3. Ordem das conferências em `nova`: tamanhos; índices; faces; coordenadas; superfícies; vazia.
//! 4. `SplineRacional::em` e `achar` são por ponto, não vetorizados: mesma conta.
//! 5. Igualdade exata de float do Python (`dx == 0`, `L > 0.0`) vira comparação por `<`, `>` ou
//!    `<=`, nunca `==`. Ordenação de tuplas de float compara `-0,0` e `0,0` como iguais, como o Python.
//! 6. Face sem triângulo fica com `desvio` 0 (o Python falharia no `max` de vazio).
//! 7. A vista devolve `OlharInvalido` quando o olhar é paralelo ao `cima` do referencial (produto
//!    vetorial nulo): o Python não tratava esse caso.
//! 8. O plano do pedido é local (`plano - d·origem`); `PecaForma::plano_local` faz a conversão.
//!
//! Ver a tabela de tolerâncias em `civil_base::tol` (`SUPERFICIE_NULA`, `ARESTA_LISA_GRAUS`, ...).

pub(crate) mod circulos;
mod contorno;
mod cumes;
mod faces;
mod movimento;
mod peca;
pub(crate) mod plano;
mod referencial;
mod secao;
mod superficie;
mod vista;

/// Leitor do dourado (`tests/forma_vista_comum`), só para os testes internos: lido aqui uma vez.
#[cfg(test)]
#[path = "../../tests/forma_vista_comum/mod.rs"]
mod comum;

pub use circulos::Circulo;
pub use faces::{FacesDaMalha, faces_da_malha};
pub use movimento::{Certeza, MarcaDaPeca, Movimento};
pub use peca::{MalhaForma, PecaForma};
pub use referencial::{FrenteDaPeca, Referencial};
pub use superficie::{SplineRacional, SuperficieFace};
pub use vista::{CumeDaVista, LinhaDaVista, PedidoDeVista, RegiaoCortada, VistaDaPeca};

use std::fmt;

/// Erros da geometria da vista e da seção.
#[derive(Debug, Clone, PartialEq)]
pub enum ErroFormaVista {
    /// A malha não tem nenhum triângulo útil (vazia, ou só com triângulos de vértice repetido).
    MalhaVazia,
    /// `face_do_triangulo` e `triangulos` têm tamanhos diferentes.
    TamanhosDiferentes,
    /// Um triângulo aponta para um vértice que não existe (`triangulo` é o índice na lista de entrada).
    VerticeInexistente {
        /// Índice do triângulo na lista de entrada.
        triangulo: usize,
    },
    /// Um triângulo aponta para uma face que não existe (`triangulo` é o índice na lista de entrada).
    FaceInexistente {
        /// Índice do triângulo na lista de entrada.
        triangulo: usize,
    },
    /// Um vértice tem coordenada não finita, ou, já sem a origem de trabalho, módulo acima de 1e6 m
    /// (`vertice` é o índice na lista de entrada).
    CoordenadaNaoFinita {
        /// Índice do vértice na lista de entrada.
        vertice: usize,
    },
    /// A superfície de uma face é inválida (normal ou eixo nulo, spline mal formada etc.).
    SuperficieInvalida {
        /// Índice da face.
        face: usize,
    },
    /// Olhar (direção da vista) nulo ou não finito, ou plano de corte não finito.
    OlharInvalido,
    /// Seção aberta: a malha da peça não é fechada.
    SecaoAberta,
    /// Seção com vazio fora do concreto.
    VazioForaDoConcreto,
    /// Faces de sentidos misturados: `arestas` arestas em que a ida e a volta não batem (K4).
    FacesEmSentidosMisturados {
        /// Número de arestas com sentidos misturados.
        arestas: usize,
    },
}

impl fmt::Display for ErroFormaVista {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalhaVazia => write!(f, "malha vazia: nenhum triângulo útil"),
            Self::TamanhosDiferentes => {
                write!(f, "face_do_triangulo e triangulos têm tamanhos diferentes")
            }
            Self::VerticeInexistente { triangulo } => {
                write!(
                    f,
                    "triângulo {triangulo} aponta para um vértice que não existe"
                )
            }
            Self::FaceInexistente { triangulo } => {
                write!(
                    f,
                    "triângulo {triangulo} aponta para uma face que não existe"
                )
            }
            Self::CoordenadaNaoFinita { vertice } => {
                write!(
                    f,
                    "vértice {vertice} tem coordenada não finita ou grande demais (acima de 1e6 m)"
                )
            }
            Self::SuperficieInvalida { face } => write!(f, "superfície da face {face} é inválida"),
            Self::OlharInvalido => write!(f, "olhar (direção da vista) inválido"),
            Self::SecaoAberta => write!(f, "seção aberta: a malha da peça não é fechada"),
            Self::VazioForaDoConcreto => write!(f, "seção com vazio fora do concreto"),
            Self::FacesEmSentidosMisturados { arestas } => {
                write!(f, "faces em sentidos misturados: {arestas} arestas")
            }
        }
    }
}

impl std::error::Error for ErroFormaVista {}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mensagens_em_portugues() {
        assert_eq!(
            ErroFormaVista::SecaoAberta.to_string(),
            "seção aberta: a malha da peça não é fechada"
        );
        assert_eq!(
            ErroFormaVista::VazioForaDoConcreto.to_string(),
            "seção com vazio fora do concreto"
        );
        assert!(
            ErroFormaVista::FaceInexistente { triangulo: 4 }
                .to_string()
                .contains('4')
        );
    }
}

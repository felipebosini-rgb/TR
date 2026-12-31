//! Face de cada triângulo da malha do sólido (regras F1 a F6b do protótipo `rotulo.py`, 29/12/2026).
//!
//! A malha que o CAD devolve não traz a face de cada triângulo; esta conta acha, por geometria, a qual
//! superfície cada triângulo pertence. O protótipo é a especificação, linha a linha:
//!
//! - F1 as superfícies vêm na ordem das faces do ACIS (lump > shell > face > next_face), a mesma em que o CAD
//!   põe os triângulos. Quem chama monta essa ordem (`prancha`/plugin); aqui ela só é usada como veio.
//! - F2 o triângulo CABE na face se os 3 cantos ficam a até `FACE_DA_MALHA` (1 µm) da superfície e
//!   `|normal exata no centro · normal do triângulo| >= ALINHAMENTO_DA_FACE` (0,5). Triângulo sem área
//!   (`|produto vetorial| < TRIANGULO_SEM_AREA`) ou normal exata indefinida no centro: só a distância conta
//!   (alinhamento 1). Face sem leitor cabe sempre (alinhamento 0).
//! - F3 varredura: a face atual `f`; o triângulo que cabe em `f` fica em `f`. Se `f` não tem leitor (regra b), tenta,
//!   nesta ordem: as faces COM leitor seguintes a 1 µm (a primeira vira a atual); a melhor face de todas a 1 µm (conta
//!   em `fora_de_ordem`); a melhor face de todas com a folga de ruído (10 µm) e depois com a de 1 mm quase paralela
//!   (`ALINHAMENTO_FOLGADO`), que contam em `folgados`. Nas três últimas a atual não muda. Se nenhuma, fica na atual.
//!   Porquê: depois de uma `SemLeitor` pode vir uma fila de faces com vértice a mais de 1 µm; cada triângulo delas
//!   ficaria preso na `SemLeitor`, e as arestas entre elas sumiriam.
//! - F4 não cabe em `f`: avança para a primeira face `g` com leitor, antes da próxima `SemLeitor` `s`, em que ele
//!   cabe a 1 µm. Ao avançar, os últimos triângulos já postos em `f` que também cabem em `g` são repartidos: o corte
//!   fica onde a soma do alinhamento `|normal · normal|` é maior; empate (`EMPATE_ALINHAMENTO`), o corte mais tarde
//!   (`escolher_corte`, uma passada).
//! - F4 com folga (regra a): se nenhuma `g` com leitor cabe a 1 µm e existe `s` adiante, antes de aceitar `s` tenta a
//!   folga de ruído e depois a de 1 mm quase paralela, em `f` e nas com leitor entre `f` e `s`, na ordem (a primeira
//!   vira a atual, sem repartir). Conta em `folgados`. Só então `s`. O 1 mm sem ser quase paralelo não serve aqui: a
//!   1ª tira de uma face sem leitor tangente a `f` cabe nele, e a peça ganha uma aresta falsa.
//! - F5 nenhuma `g > f` e nenhuma `SemLeitor` adiante: procura em todas as faces com leitor (ordem quebrada); vence o
//!   maior alinhamento, empate o menor número. A atual não muda. Conta em `fora_de_ordem`.
//! - F6b (1 mm) se F5 não acha nenhuma face com 1 µm, repete com folga de `FACE_DA_MALHA_FOLGADA` (1 mm), mesma
//!   exigência de alinhamento: primeiro a face atual (se tem leitor), depois as seguintes na ordem (a primeira
//!   vira a atual, sem repartir os anteriores), depois todas (maior alinhamento, empate menor número; a atual
//!   não muda). Só faces com leitor. Conta em `folgados`. Por quê: o sólido de outro CAD, ou o da base em
//!   coordenada UTM (1,16 µm medido), tem vértice a mais de 1 µm da superfície.
//! - F6 em nenhuma face (nem com a folga): face extra sem leitor no fim da lista. Conta em `sem_face`.
//!
//! Diferenças em relação ao protótipo (e só estas):
//! 1. Coordenada local: se a maior coordenada passa de 100 m, tira-se `floor(mínimo)` de cada eixo, de vértices e
//!    superfícies, só para a conta. As superfícies devolvidas são as de entrada (as inválidas viram `SemLeitor`).
//! 2. Superfície inválida (`valida` falha, por exemplo NaN) vira `SemLeitor`, sem erro (regra de entrada).
//! 3. Vértice com coordenada não finita é erro (`CoordenadaNaoFinita`), e índice de vértice fora da lista é
//!    `VerticeInexistente`.
//! 4. As amostras da spline saem uma vez por face (`amostras_da_face`); o resultado de cada par (triângulo, face)
//!    fica guardado enquanto ainda pode ser usado (quem está antes de `ini` sai da memória).
//!
//! Limites (correção 2 da 2C1; sem solução por geometria): ruído de coordenada de 0,2 mm perde ou põe linhas (acima de
//! 10 µm a conta não garante); duas `SemLeitor` seguidas que se encontram em quina não dão a aresta entre elas (11 de
//! 12 arestas numa caixa); malha de arquivo com triângulos fora da ordem das faces dá uma linha a mais (chanfro com a
//! face 7 trocada: 89 em vez de 79). O aviso de face sem fórmula manda conferir.

use std::collections::HashMap;

use civil_base::tol;

use super::peca::ORIGEM_ACIMA_DE_M;
use super::superficie::{V3, cruz, norma, produto, sub, unitaria};
use super::{ErroFormaVista, SuperficieFace};

/// Atribuição de face dos triângulos da malha (`faces_da_malha`).
#[derive(Debug, Clone, PartialEq)]
pub struct FacesDaMalha {
    /// Face de cada triângulo (índice em `superficies`).
    pub face_do_triangulo: Vec<usize>,
    /// As superfícies de entrada, na mesma ordem (as inválidas viram `SemLeitor`), mais uma `SemLeitor` no
    /// fim se algum triângulo ficou sem face (F6).
    pub superficies: Vec<SuperficieFace>,
    /// Triângulos que só acharam face fora da ordem (F5).
    pub fora_de_ordem: usize,
    /// Triângulos que só cabem com a folga de 1 mm (F6b).
    pub folgados: usize,
    /// Triângulos que não cabem em nenhuma face (F6), na face extra.
    pub sem_face: usize,
}

/// Geometria de um triângulo, em coordenadas locais.
struct Geometria {
    /// Os três cantos.
    cantos: [V3; 3],
    /// Centro (média dos cantos).
    centro: V3,
    /// Normal unitária do triângulo (zero se não tem área).
    normal: V3,
    /// `true` se o módulo do produto vetorial é menor que `TRIANGULO_SEM_AREA`.
    sem_area: bool,
}

/// Quanto um triângulo pode se afastar da face para caber nela, e com que alinhamento (F2, F6b e regras a e b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Folga {
    /// `FACE_DA_MALHA` (1 µm) e `ALINHAMENTO_DA_FACE`.
    Nenhuma,
    /// `FACE_DA_MALHA_RUIDO` (10 µm) e `ALINHAMENTO_DA_FACE`: o ruído de coordenada (UTM, outro CAD).
    Ruido,
    /// `FACE_DA_MALHA_FOLGADA` (1 mm) e `ALINHAMENTO_FOLGADO`: vértice fora de lugar, face quase paralela.
    Paralela,
    /// `FACE_DA_MALHA_FOLGADA` (1 mm) e `ALINHAMENTO_DA_FACE` (F6b).
    Toda,
}

/// Folgas tentadas, na ordem, quando há face sem leitor em jogo (regras a e b).
const FOLGAS_COM_SEM_LEITOR: [Folga; 2] = [Folga::Ruido, Folga::Paralela];

/// Juiz de F2: guarda a geometria, as superfícies locais e as amostras, e memoriza `(triângulo, face, folga)`.
struct Juiz {
    geometria: Vec<Geometria>,
    superficies: Vec<SuperficieFace>,
    amostras: Vec<Vec<(f64, f64, V3)>>,
    leitor: Vec<bool>,
    memo: HashMap<(usize, usize, Folga), (bool, f64)>,
    podado_ate: usize,
}

impl Juiz {
    /// Face `f` tem leitor (superfície que não é `SemLeitor`).
    fn tem_leitor(&self, f: usize) -> bool {
        self.leitor.get(f).copied().unwrap_or(false)
    }

    /// O triângulo `t` cabe na face `f` (com `folga` = 1 mm, senão 1 µm), e o alinhamento dele com a face.
    /// O alinhamento sai mesmo quando não cabe (F4 soma os dois lados).
    fn cabe(&mut self, t: usize, f: usize, folga: Folga) -> (bool, f64) {
        if let Some(&r) = self.memo.get(&(t, f, folga)) {
            return r;
        }
        let r = self.calcula(t, f, folga);
        self.memo.insert((t, f, folga), r);
        r
    }

    /// O 1º canto do triângulo `t` está a mais de 1 mm da face `f`: não cabe em nenhum nível. Sem memória (a conta é
    /// de um canto só), para a face sem leitor grande não guardar um resultado por par (triângulo, face).
    fn longe(&self, t: usize, f: usize) -> bool {
        let (Some(s), Some(geo), Some(am)) = (
            self.superficies.get(f),
            self.geometria.get(t),
            self.amostras.get(f),
        ) else {
            return true;
        };
        let [canto, _, _] = geo.cantos;
        s.normal_e_distancia_com(canto, am)
            .is_some_and(|(_, d)| d > tol::FACE_DA_MALHA_FOLGADA)
    }

    fn calcula(&self, t: usize, f: usize, folga: Folga) -> (bool, f64) {
        if !self.tem_leitor(f) {
            return (true, 0.0);
        }
        let (Some(superficie), Some(geo), Some(amostras)) = (
            self.superficies.get(f),
            self.geometria.get(t),
            self.amostras.get(f),
        ) else {
            return (false, 0.0);
        };
        let (limite, minimo) = match folga {
            Folga::Nenhuma => (tol::FACE_DA_MALHA, tol::ALINHAMENTO_DA_FACE),
            Folga::Ruido => (tol::FACE_DA_MALHA_RUIDO, tol::ALINHAMENTO_DA_FACE),
            Folga::Paralela => (tol::FACE_DA_MALHA_FOLGADA, tol::ALINHAMENTO_FOLGADO),
            Folga::Toda => (tol::FACE_DA_MALHA_FOLGADA, tol::ALINHAMENTO_DA_FACE),
        };
        let mut dentro = true;
        for canto in geo.cantos {
            match superficie.normal_e_distancia_com(canto, amostras) {
                Some((_, d)) => dentro &= d <= limite,
                None => return (true, 0.0),
            }
        }
        let Some((normal_centro, _)) = superficie.normal_e_distancia_com(geo.centro, amostras)
        else {
            return (true, 0.0);
        };
        let nula = normal_centro.is_none() || geo.sem_area;
        let alinhamento = normal_centro.map_or(0.0, |n| produto(n, geo.normal).abs());
        let cabe = dentro && (nula || alinhamento >= minimo);
        (cabe, if nula { 1.0 } else { alinhamento })
    }

    /// Esquece o que não pode mais ser usado: triângulos antes de `ini` (a conta só olha de `ini` para a frente).
    fn podar(&mut self, ini: usize) {
        if ini > self.podado_ate {
            self.memo.retain(|&(t, _, _), _| t >= ini);
            self.podado_ate = ini;
        }
    }
}

/// Superfície de entrada que a conta usa: a própria se é válida, senão `SemLeitor` (regra 2).
fn superficie_usavel(s: &SuperficieFace) -> SuperficieFace {
    if s.valida() {
        s.clone()
    } else {
        SuperficieFace::SemLeitor
    }
}

/// Todas as coordenadas do vértice são finitas.
fn finito(v: &[f64; 3]) -> bool {
    v.iter().all(|c| c.is_finite())
}

/// Atribui a cada triângulo da malha a face dele (F1 a F6b). `vertices` e `triangulos` são a malha do CAD;
/// `superficies` são as superfícies das faces, na ordem em que o CAD põe os triângulos (F1).
///
/// Erros: lista de triângulos vazia (`MalhaVazia`); índice de vértice fora da lista (`VerticeInexistente`, com
/// o número do triângulo); coordenada não finita (`CoordenadaNaoFinita`). Superfície inválida não é erro: vira
/// `SemLeitor`. Sem nenhuma superfície, todo triângulo vai para a face extra.
pub fn faces_da_malha(
    vertices: &[[f64; 3]],
    triangulos: &[[usize; 3]],
    superficies: Vec<SuperficieFace>,
) -> Result<FacesDaMalha, ErroFormaVista> {
    if triangulos.is_empty() {
        return Err(ErroFormaVista::MalhaVazia);
    }
    for (t, tri) in triangulos.iter().enumerate() {
        if tri.iter().any(|&v| v >= vertices.len()) {
            return Err(ErroFormaVista::VerticeInexistente { triangulo: t });
        }
    }
    for (k, v) in vertices.iter().enumerate() {
        if !finito(v) {
            return Err(ErroFormaVista::CoordenadaNaoFinita { vertice: k });
        }
    }

    let origem = origem_de_trabalho(vertices);
    let locais: Vec<V3> = vertices.iter().map(|v| sub(*v, origem)).collect();
    let n = superficies.len();
    let usaveis: Vec<SuperficieFace> = superficies.iter().map(superficie_usavel).collect();
    let deslocadas: Vec<SuperficieFace> = usaveis.iter().map(|s| s.deslocada(origem)).collect();
    let geometria: Vec<Geometria> = triangulos
        .iter()
        .map(|tri| geometria_do_triangulo(&locais, *tri))
        .collect();
    let mut juiz = Juiz {
        geometria,
        amostras: deslocadas.iter().map(|s| s.amostras_da_face()).collect(),
        leitor: deslocadas
            .iter()
            .map(|s| !matches!(s, SuperficieFace::SemLeitor))
            .collect(),
        superficies: deslocadas,
        memo: HashMap::new(),
        podado_ate: 0,
    };
    let atribuicao = varredura(&mut juiz, n, triangulos.len());

    let mut superficies_saida = usaveis;
    if atribuicao.sem_face > 0 {
        superficies_saida.push(SuperficieFace::SemLeitor);
    }
    Ok(FacesDaMalha {
        face_do_triangulo: atribuicao.face,
        superficies: superficies_saida,
        fora_de_ordem: atribuicao.fora_de_ordem,
        folgados: atribuicao.folgados,
        sem_face: atribuicao.sem_face,
    })
}

/// Origem de trabalho da conta: `floor(mínimo)` de cada eixo quando a maior coordenada passa de 100 m; senão zero.
fn origem_de_trabalho(vertices: &[[f64; 3]]) -> V3 {
    let maior = vertices
        .iter()
        .flat_map(|v| v.iter())
        .fold(0.0_f64, |acc, c| acc.max(c.abs()));
    let mut origem = [0.0_f64; 3];
    if maior > ORIGEM_ACIMA_DE_M {
        for (eixo, o) in origem.iter_mut().enumerate() {
            let menor = vertices
                .iter()
                .map(|v| v.get(eixo).copied().unwrap_or(0.0))
                .fold(f64::INFINITY, f64::min);
            *o = menor.floor();
        }
    }
    origem
}

/// Geometria do triângulo `tri` em coordenadas locais.
fn geometria_do_triangulo(locais: &[V3], tri: [usize; 3]) -> Geometria {
    let canto = |i: usize| {
        tri.get(i)
            .and_then(|&v| locais.get(v))
            .copied()
            .unwrap_or([0.0; 3])
    };
    let cantos = [canto(0), canto(1), canto(2)];
    let [a, b, c] = cantos;
    let centro = [
        (a[0] + b[0] + c[0]) / 3.0,
        (a[1] + b[1] + c[1]) / 3.0,
        (a[2] + b[2] + c[2]) / 3.0,
    ];
    let produto_vetorial = cruz(sub(b, a), sub(c, a));
    Geometria {
        cantos,
        centro,
        normal: unitaria(produto_vetorial),
        sem_area: norma(produto_vetorial) < tol::TRIANGULO_SEM_AREA,
    }
}

/// Resultado da varredura (antes de montar `FacesDaMalha`).
struct Varredura {
    face: Vec<usize>,
    fora_de_ordem: usize,
    folgados: usize,
    sem_face: usize,
}

/// A varredura F3 a F6b. `n` é o número de superfícies de entrada (a face extra é a de número `n`).
fn varredura(juiz: &mut Juiz, n: usize, total: usize) -> Varredura {
    let mut saida: Vec<usize> = Vec::with_capacity(total);
    let mut f = 0_usize;
    let mut ini = 0_usize;
    let mut fora_de_ordem = 0_usize;
    let mut folgados = 0_usize;
    let mut sem_face = 0_usize;
    let mut t = 0_usize;
    while t < total {
        juiz.podar(ini);
        // F3: a face atual, se tem leitor e o triângulo cabe nela a 1 µm.
        if f < n && juiz.tem_leitor(f) && juiz.cabe(t, f, Folga::Nenhuma).0 {
            saida.push(f);
            t += 1;
            continue;
        }
        // Regra b: a atual não tem leitor.
        if f < n && !juiz.tem_leitor(f) {
            match destino_na_sem_leitor(juiz, t, f, n) {
                Destino::Avanca(g) => {
                    f = g;
                    ini = t;
                    saida.push(g);
                }
                Destino::ForaDeOrdem(h) => {
                    saida.push(h);
                    fora_de_ordem += 1;
                }
                Destino::Folgado(h) => {
                    saida.push(h);
                    folgados += 1;
                }
                Destino::Fica => saida.push(f),
            }
            t += 1;
            continue;
        }
        // Regra a: a atual tem leitor (ou não há atual, n = 0) e o triângulo não cabe nela a 1 µm. A busca vai até a
        // próxima `SemLeitor` `s` (exclusive); sem `s`, até o fim.
        let s_prox = (f + 1..n).find(|&g| !juiz.tem_leitor(g));
        let fim_da_busca = s_prox.unwrap_or(n);
        if let Some(g) =
            (f + 1..fim_da_busca).find(|&g| juiz.tem_leitor(g) && juiz.cabe(t, g, Folga::Nenhuma).0)
        {
            if f < n {
                repartir(juiz, &mut saida, &mut ini, f, g, t);
            } else {
                ini = t;
            }
            f = g;
            saida.push(f);
            t += 1;
            continue;
        }
        if let Some(s) = s_prox {
            // Antes de aceitar `s`: 10 µm, depois 1 mm quase paralelo, na atual e nas com leitor entre `f` e `s`.
            let achou = FOLGAS_COM_SEM_LEITOR.iter().find_map(|&folga| {
                (f..s).find(|&g| juiz.tem_leitor(g) && juiz.cabe(t, g, folga).0)
            });
            if let Some(g) = achou {
                if g != f {
                    f = g;
                    ini = t;
                }
                saida.push(g);
                folgados += 1;
                t += 1;
                continue;
            }
            // `s` vira a atual, e o mesmo triângulo passa pela regra b: `s` pode não ter triângulo nenhum.
            ini = t;
            f = s;
            continue;
        }
        // Sem `SemLeitor` adiante: F5 (ordem quebrada), depois F6b (folga de 1 mm), depois F6 (face extra).
        if let Some(h) = melhor_face(juiz, t, n, Folga::Nenhuma) {
            saida.push(h);
            fora_de_ordem += 1;
            t += 1;
            continue;
        }
        if f < n && juiz.cabe(t, f, Folga::Toda).0 {
            saida.push(f);
            folgados += 1;
            t += 1;
            continue;
        }
        if let Some(g) = (f + 1..n).find(|&g| juiz.tem_leitor(g) && juiz.cabe(t, g, Folga::Toda).0)
        {
            f = g;
            ini = t;
            saida.push(g);
            folgados += 1;
            t += 1;
            continue;
        }
        if let Some(h) = melhor_face(juiz, t, n, Folga::Toda) {
            saida.push(h);
            folgados += 1;
            t += 1;
            continue;
        }
        saida.push(n);
        sem_face += 1;
        t += 1;
    }
    Varredura {
        face: saida,
        fora_de_ordem,
        folgados,
        sem_face,
    }
}

/// Para onde vai um triângulo quando a face atual não tem leitor (regra b).
enum Destino {
    /// Cabe a 1 µm numa face seguinte, que vira a atual.
    Avanca(usize),
    /// Cabe a 1 µm numa face anterior; a atual não muda.
    ForaDeOrdem(usize),
    /// Só cabe com folga; a atual não muda.
    Folgado(usize),
    /// Não cabe em nenhuma face com leitor.
    Fica,
}

/// Regra b: destino do triângulo `t` quando a face atual `f` não tem leitor.
fn destino_na_sem_leitor(juiz: &mut Juiz, t: usize, f: usize, n: usize) -> Destino {
    let seguinte = (f + 1..n)
        .find(|&g| juiz.tem_leitor(g) && !juiz.longe(t, g) && juiz.cabe(t, g, Folga::Nenhuma).0);
    if let Some(g) = seguinte {
        return Destino::Avanca(g);
    }
    if let Some(h) = melhor_face(juiz, t, n, Folga::Nenhuma) {
        return Destino::ForaDeOrdem(h);
    }
    FOLGAS_COM_SEM_LEITOR
        .iter()
        .find_map(|&folga| melhor_face(juiz, t, n, folga))
        .map_or(Destino::Fica, Destino::Folgado)
}

/// Regra F4: repartição dos últimos triângulos de `f` (a partir de `ini`) que também cabem em `g`. O corte fica onde a
/// soma do alinhamento é maior (`escolher_corte`); `saida` e `ini` são ajustados.
fn repartir(juiz: &mut Juiz, saida: &mut [usize], ini: &mut usize, f: usize, g: usize, t: usize) {
    let mut k = t;
    while k > *ini && saida.get(k - 1) == Some(&f) && juiz.cabe(k - 1, g, Folga::Nenhuma).0 {
        k -= 1;
    }
    let a: Vec<f64> = (k..t).map(|i| juiz.cabe(i, f, Folga::Nenhuma).1).collect();
    let b: Vec<f64> = (k..t).map(|i| juiz.cabe(i, g, Folga::Nenhuma).1).collect();
    let corte = k + escolher_corte(&a, &b);
    if let Some(trecho) = saida.get_mut(corte..t) {
        trecho.fill(g);
    }
    *ini = corte;
}

/// Corte da repartição em uma passada. `a[j]` e `b[j]` são os alinhamentos do triângulo `j` com a face de trás (`f`) e
/// com a da frente (`g`). Para cada corte `c` (de `len` para trás, como antes), a soma é `Σ_{j<c} a[j] + Σ_{j≥c} b[j]`;
/// a soma só troca o melhor se passa dele por mais de `EMPATE_ALINHAMENTO`, então empate fica com o corte mais tarde.
/// Devolve `c`, de 0 a `len` (`len`: tudo fica em `f`).
fn escolher_corte(a: &[f64], b: &[f64]) -> usize {
    let len = a.len().min(b.len());
    // Soma do corte `c` menos a soma do corte `len`: Σ_{j≥c} (b[j] − a[j]). Com a e b iguais dá zero exato.
    let (mut ganho, mut melhor, mut corte) = (0.0_f64, 0.0_f64, len);
    for (c, (x, y)) in a.iter().zip(b).enumerate().rev() {
        ganho += y - x;
        if ganho > melhor + tol::EMPATE_ALINHAMENTO {
            (melhor, corte) = (ganho, c);
        }
    }
    corte
}

/// Face com leitor de maior alinhamento que cabe no triângulo `t` (com a folga se `folga`); empate, a de
/// número menor. `None` se nenhuma cabe.
fn melhor_face(juiz: &mut Juiz, t: usize, n: usize, folga: Folga) -> Option<usize> {
    let mut melhor: Option<(f64, usize)> = None;
    for h in 0..n {
        if !juiz.tem_leitor(h) || juiz.longe(t, h) {
            continue;
        }
        let (cabe, alinhamento) = juiz.cabe(t, h, folga);
        if !cabe {
            continue;
        }
        let melhora = match melhor {
            None => true,
            Some((ba, _)) => alinhamento > ba,
        };
        if melhora {
            melhor = Some((alinhamento, h));
        }
    }
    melhor.map(|(_, h)| h)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Plano horizontal em `z = z0`, normal para cima.
    fn plano_z(z0: f64) -> SuperficieFace {
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, z0],
            normal: [0.0, 0.0, 1.0],
        }
    }

    /// Plano vertical em `x = x0`, normal para +X.
    fn plano_x(x0: f64) -> SuperficieFace {
        SuperficieFace::Plano {
            ponto: [x0, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        }
    }

    /// Dois triângulos no plano z = 0 e um no plano x = 0.
    fn malha_pequena() -> (Vec<[f64; 3]>, Vec<[usize; 3]>) {
        let vertices = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        let triangulos = vec![[0, 1, 2], [0, 2, 3], [0, 3, 4]];
        (vertices, triangulos)
    }

    #[test]
    fn lista_vazia_e_malha_vazia() {
        let r = faces_da_malha(&[[0.0; 3]], &[], vec![plano_z(0.0)]);
        assert_eq!(r, Err(ErroFormaVista::MalhaVazia));
    }

    #[test]
    fn indice_de_vertice_fora_da_lista_nomeia_o_triangulo() {
        let r = faces_da_malha(&[[0.0; 3]], &[[0, 0, 5]], vec![plano_z(0.0)]);
        assert_eq!(r, Err(ErroFormaVista::VerticeInexistente { triangulo: 0 }));
    }

    #[test]
    fn vertice_nao_finito_e_erro() {
        let r = faces_da_malha(&[[f64::NAN, 0.0, 0.0]], &[[0, 0, 0]], vec![plano_z(0.0)]);
        assert_eq!(r, Err(ErroFormaVista::CoordenadaNaoFinita { vertice: 0 }));
    }

    #[test]
    fn superficie_com_nan_vira_sem_leitor_sem_erro() {
        let (vertices, triangulos) = malha_pequena();
        let ruim = SuperficieFace::Plano {
            ponto: [f64::NAN, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let r = faces_da_malha(&vertices, &triangulos, vec![ruim, plano_x(0.0)]);
        let Ok(r) = r else {
            panic!("não deveria dar erro");
        };
        assert_eq!(r.superficies[0], SuperficieFace::SemLeitor);
        assert_eq!(r.superficies.len(), 2, "sem triângulo sem face, sem extra");
    }

    #[test]
    fn sem_nenhuma_superficie_tudo_vai_para_a_extra() {
        let (vertices, triangulos) = malha_pequena();
        let r = faces_da_malha(&vertices, &triangulos, Vec::new());
        let Ok(r) = r else {
            panic!("não deveria dar erro");
        };
        assert_eq!(r.face_do_triangulo, vec![0, 0, 0]);
        assert_eq!(r.sem_face, 3);
        assert_eq!(r.superficies, vec![SuperficieFace::SemLeitor]);
    }

    #[test]
    fn caixa_de_dois_planos_separa_as_faces() {
        let (vertices, triangulos) = malha_pequena();
        let r = faces_da_malha(&vertices, &triangulos, vec![plano_z(0.0), plano_x(0.0)]);
        let Ok(r) = r else {
            panic!("não deveria dar erro");
        };
        assert_eq!(r.face_do_triangulo, vec![0, 0, 1]);
        assert_eq!((r.fora_de_ordem, r.folgados, r.sem_face), (0, 0, 0));
    }

    #[test]
    fn face_sem_leitor_nao_recebe_triangulo_que_cabe_na_proxima() {
        // Face 0 sem leitor (plano com NaN) e face 1 com leitor no z = 0. Os dois triângulos estão no z = 0:
        // a face 0 não pode ficar com eles, mesmo sendo a face atual no começo da varredura.
        let vertices = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let triangulos = vec![[0, 1, 2], [0, 2, 3]];
        let ruim = SuperficieFace::Plano {
            ponto: [f64::NAN, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let r = faces_da_malha(&vertices, &triangulos, vec![ruim, plano_z(0.0)]);
        let Ok(r) = r else {
            panic!("não deveria dar erro");
        };
        assert_eq!(r.face_do_triangulo, vec![1, 1]);
        assert_eq!((r.fora_de_ordem, r.folgados, r.sem_face), (0, 0, 0));
    }

    #[test]
    fn triangulo_sem_area_no_plano_entra_na_face() {
        // Três pontos colineares no plano z = 0: não têm normal, então só contam os cantos (regra de F2).
        let vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let r = faces_da_malha(&vertices, &[[0, 1, 2]], vec![plano_z(0.0)]);
        let Ok(r) = r else {
            panic!("não deveria dar erro");
        };
        assert_eq!(r.face_do_triangulo, vec![0]);
        assert_eq!((r.fora_de_ordem, r.folgados, r.sem_face), (0, 0, 0));
    }

    #[test]
    fn folga_em_face_anterior_conta_como_folgado() {
        // Face 0 no z = 0, face 1 no x = 0. O terceiro triângulo está a 0,5 mm do z = 0 (cabe só com a folga)
        // e a face atual (1) não o aceita: sai pela melhor face com folga, a 0.
        let vertices = vec![
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 0.0, 2.0],
            [1.0, 0.0, 0.000_5],
            [2.0, 0.0, 0.000_5],
            [2.0, 1.0, 0.000_5],
        ];
        let triangulos = vec![[0, 1, 2], [3, 4, 5], [6, 7, 8]];
        let r = faces_da_malha(&vertices, &triangulos, vec![plano_z(0.0), plano_x(0.0)]);
        let Ok(r) = r else {
            panic!("não deveria dar erro");
        };
        assert_eq!(r.face_do_triangulo, vec![0, 1, 0]);
        assert_eq!((r.fora_de_ordem, r.folgados, r.sem_face), (0, 1, 0));
    }

    /// Face 0: z = 0. Face 1: y = 0. O segundo triângulo é uma lâmina junto ao eixo X, com a ponta em
    /// `(0,5; cy; cz)`: cabe nas duas faces (`cy`, `cz` até 1 µm) e tem alinhamento `|cz|/|n|` com a face 0 e
    /// `|cy|/|n|` com a face 1. O terceiro está só no y = 0 e força F4 (a repartição com o corte).
    fn reparticao_com_lamina(cy: f64, cz: f64) -> FacesDaMalha {
        let vertices = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.5, cy, cz],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 2.0],
        ];
        let triangulos = vec![[0, 1, 2], [3, 4, 5], [6, 7, 8]];
        let plano_y = SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 1.0, 0.0],
        };
        let Ok(r) = faces_da_malha(&vertices, &triangulos, vec![plano_z(0.0), plano_y]) else {
            panic!("não deveria dar erro");
        };
        r
    }

    #[test]
    fn reparticao_passa_o_corte_para_a_face_de_mais_alinhamento() {
        // Lâmina com alinhamento 0,6 na face 0 e 0,8 na face 1: a repartição passa a lâmina para a face 1.
        let r = reparticao_com_lamina(6e-7, 8e-7);
        assert_eq!(r.face_do_triangulo, vec![0, 1, 1]);
        assert_eq!((r.fora_de_ordem, r.folgados, r.sem_face), (0, 0, 0));
    }

    #[test]
    fn reparticao_mantem_o_corte_quando_a_face_atual_alinha_mais() {
        // Lâmina com alinhamento 0,8 na face 0 e 0,6 na face 1: o corte fica em 2 e a lâmina segue na face 0.
        let r = reparticao_com_lamina(8e-7, 6e-7);
        assert_eq!(r.face_do_triangulo, vec![0, 0, 1]);
        assert_eq!((r.fora_de_ordem, r.folgados, r.sem_face), (0, 0, 0));
    }

    #[test]
    fn reparticao_com_empate_deixa_o_corte_mais_tarde() {
        // Lâmina com alinhamento igual (0,7071) nas duas faces: empate, o corte fica mais tarde (na face 0).
        let r = reparticao_com_lamina(7e-7, 7e-7);
        assert_eq!(r.face_do_triangulo, vec![0, 0, 1]);
    }

    #[test]
    fn avanco_com_folga_para_face_posterior_conta_folgado() {
        // Face 0: x = 5. Face 1: z = 0,6 mm. O primeiro triângulo está em x = 5 (face 0). O segundo, a 0,1 mm
        // do z = 0,6 mm, não cabe na face 0 nem sem folga em nenhuma face: avança para a face 1 com a folga.
        let vertices = vec![
            [5.0, 0.0, 0.0],
            [5.0, 1.0, 0.0],
            [5.0, 0.0, 1.0],
            [0.0, 0.0, 0.000_5],
            [0.000_1, 0.0, 0.000_5],
            [0.0, 0.000_1, 0.000_5],
        ];
        let r = faces_da_malha(
            &vertices,
            &[[0, 1, 2], [3, 4, 5]],
            vec![plano_x(5.0), plano_z(0.000_6)],
        );
        let Ok(r) = r else {
            panic!("não deveria dar erro");
        };
        assert_eq!(r.face_do_triangulo, vec![0, 1]);
        assert_eq!((r.fora_de_ordem, r.folgados, r.sem_face), (0, 1, 0));
    }

    #[test]
    fn melhor_face_com_folga_escolhe_o_maior_alinhamento_e_empate_vai_para_a_menor() {
        // Faces 1 e 2 são planos z = 0,6 mm e z = 0,3 mm (alinhamento 1 com o triângulo, ambas dentro da folga);
        // a face 0 é um plano inclinado (alinhamento 0,8). Só a face 3 (x = 5) é a atual, e o segundo triângulo
        // não cabe nela: sai pela melhor face com folga, que é a 1 (empate com a 2, vence a de número menor).
        let vertices = vec![
            [5.0, 0.0, 0.0],
            [5.0, 1.0, 0.0],
            [5.0, 0.0, 1.0],
            [0.0, 0.0, 0.000_5],
            [0.000_1, 0.0, 0.000_5],
            [0.0, 0.000_1, 0.000_5],
        ];
        let triangulos = vec![[0, 1, 2], [3, 4, 5]];
        let inclinado = SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.000_5],
            normal: [0.0, 0.6, 0.8],
        };
        let superficies = vec![inclinado, plano_z(0.000_6), plano_z(0.000_3), plano_x(5.0)];
        let r = faces_da_malha(&vertices, &triangulos, superficies);
        let Ok(r) = r else {
            panic!("não deveria dar erro");
        };
        assert_eq!(r.face_do_triangulo, vec![3, 1]);
        assert_eq!((r.fora_de_ordem, r.folgados, r.sem_face), (0, 1, 0));
    }

    #[test]
    fn folga_na_face_atual_vence_a_melhor_face_com_folga() {
        // Face 0 inclinada (alinhamento 0,8) e face 1 em z = 0,6 mm (alinhamento 1). O triângulo está a 0,1 mm
        // das duas: a face atual (0) cabe com a folga e tem de ficar com ele, mesmo a face 1 tendo mais alinhamento.
        let vertices = vec![
            [0.0, 0.0, 0.000_5],
            [0.000_1, 0.0, 0.000_5],
            [0.0, 0.000_1, 0.000_5],
        ];
        let inclinado = SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.000_5],
            normal: [0.0, 0.6, 0.8],
        };
        let r = faces_da_malha(&vertices, &[[0, 1, 2]], vec![inclinado, plano_z(0.000_6)]);
        let Ok(r) = r else {
            panic!("não deveria dar erro");
        };
        assert_eq!(r.face_do_triangulo, vec![0]);
        assert_eq!((r.fora_de_ordem, r.folgados, r.sem_face), (0, 1, 0));
    }

    /// Corte da F4 como era antes da correção 1 da 2C1: a soma de cada corte refeita do zero (quadrática). Referência
    /// do teste de igualdade com `escolher_corte`.
    fn corte_antigo(a: &[f64], b: &[f64]) -> usize {
        let len = a.len().min(b.len());
        let mut melhor: Option<(f64, usize)> = None;
        for c in (0..=len).rev() {
            let mut soma = 0.0_f64;
            for x in a.iter().take(c) {
                soma += x;
            }
            for x in b.iter().take(len).skip(c) {
                soma += x;
            }
            let melhora = match melhor {
                None => true,
                Some((bs, _)) => soma > bs + tol::EMPATE_ALINHAMENTO,
            };
            if melhora {
                melhor = Some((soma, c));
            }
        }
        melhor.map_or(len, |(_, c)| c)
    }

    #[test]
    fn corte_com_ganho_igual_ao_empate_fica_com_o_mais_tarde() {
        // Diferença exatamente igual a `EMPATE_ALINHAMENTO` (1e-9) é empate: o corte mais tarde (`len`). Um pouco acima
        // do empate, o corte passa para a frente (0).
        assert_eq!(escolher_corte(&[0.0], &[1e-9]), 1);
        assert_eq!(escolher_corte(&[0.0], &[2e-9]), 0);
    }

    #[test]
    fn rev2_corte_empate_longo() {
        for v in [0.7_f64, 0.713, 0.9998] {
            assert_eq!(
                escolher_corte(&vec![v; 20_000], &vec![v; 20_000]),
                20_000,
                "{v}"
            );
        }
    }

    #[test]
    fn corte_em_uma_passada_da_o_mesmo_corte_que_a_conta_antiga() {
        // Semente fixa (LCG de 64 bits). Valores de alinhamento com empates de propósito (0,5; 0,8; 1) e contínuos.
        let mut estado: u64 = 0x2C1_C0DE;
        let mut sorteio = move || {
            estado = estado
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (estado >> 11) as f64 / (1_u64 << 53) as f64
        };
        let escolhas = [0.5_f64, 0.8, 1.0, std::f64::consts::FRAC_1_SQRT_2];
        for caso in 0..3000 {
            let len = (sorteio() * 40.0) as usize;
            let valor = |sorteio: &mut dyn FnMut() -> f64| {
                let u = sorteio();
                if caso % 2 == 0 {
                    escolhas[(u * 4.0) as usize % 4]
                } else {
                    u
                }
            };
            let a: Vec<f64> = (0..len).map(|_| valor(&mut sorteio)).collect();
            let b: Vec<f64> = (0..len).map(|_| valor(&mut sorteio)).collect();
            assert_eq!(
                escolher_corte(&a, &b),
                corte_antigo(&a, &b),
                "caso {caso}: a = {a:?}, b = {b:?}"
            );
        }
    }

    #[test]
    fn podar_solta_so_o_que_ficou_para_tras() {
        let mut juiz = Juiz {
            geometria: Vec::new(),
            superficies: Vec::new(),
            amostras: Vec::new(),
            leitor: Vec::new(),
            memo: HashMap::new(),
            podado_ate: 0,
        };
        for t in 0..10 {
            juiz.memo.insert((t, 0, Folga::Nenhuma), (true, 1.0));
        }
        juiz.podar(5);
        assert_eq!(juiz.memo.len(), 5);
        assert!(juiz.memo.keys().all(|&(t, _, _)| t >= 5));
        assert_eq!(juiz.podado_ate, 5);
        juiz.podar(3);
        assert_eq!(juiz.memo.len(), 5, "poda para trás não faz nada");
    }

    #[test]
    fn origem_de_trabalho_so_para_coordenada_grande() {
        assert_eq!(origem_de_trabalho(&[[1.0, 2.0, 3.0]]), [0.0, 0.0, 0.0]);
        // Exatamente 100 m ainda é "não passa de 100 m": sem origem.
        let na_borda = [[100.0, 50.5, 3.0], [99.0, 60.0, 4.0]];
        assert_eq!(origem_de_trabalho(&na_borda), [0.0, 0.0, 0.0]);
        let o = origem_de_trabalho(&[
            [650_000.5, 7_100_000.25, 100.0],
            [650_010.0, 7_100_001.0, 101.0],
        ]);
        assert_eq!(o, [650_000.0, 7_100_000.0, 100.0]);
    }
}

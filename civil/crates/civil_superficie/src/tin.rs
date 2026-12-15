//! A superfície TIN: carga de triângulos prontos e consulta de cota.

use std::borrow::Cow;

use civil_base::{
    Degeneracao, ErroCivil, Grandeza, Invalida, Origem, Ponto2, Ponto3, Retangulo, tol,
};

use crate::Superficie;
use crate::grade::Grade;

/// Contagens do que foi descartado ou corrigido em [`Tin::de_triangulos`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AvisosTin {
    /// Faces descartadas por citar um índice que não existe em `pontos`.
    pub faces_com_indice_inexistente: usize,
    /// Faces descartadas por terem área em planta menor que [`tol::AREA`] (inclui
    /// vértices repetidos e vértices colineares).
    pub triangulos_degenerados: usize,
    /// Faces válidas que vieram em sentido horário e foram invertidas para anti-horário.
    pub faces_reorientadas: usize,
}

/// Rede irregular de triângulos (TIN) com origem de trabalho.
///
/// Os vértices ficam em coordenada local (relativa a [`Tin::origem`]) e todos os
/// triângulos ficam em sentido anti-horário em planta. Triângulos sobrepostos em planta
/// não são detectados.
#[derive(Debug, Clone)]
pub struct Tin {
    origem: Origem,
    triangulos: Vec<[Ponto3; 3]>,
    limite: Retangulo,
    grade: Grade,
}

fn nao_finito() -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento))
}

fn fora_da_faixa() -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento))
}

/// Dobro da área com sinal do triângulo em planta (positivo se anti-horário).
pub(crate) fn dobro_area(a: Ponto2, b: Ponto2, c: Ponto2) -> f64 {
    (b - a).vetorial(c - a)
}

/// Cota do plano do triângulo (anti-horário, não degenerado) no ponto `p` de planta.
fn interpolar(t: &[Ponto3; 3], p: Ponto2) -> f64 {
    let [a, b, c] = *t;
    let (ab, ac) = (b.xy() - a.xy(), c.xy() - a.xy());
    let det = ab.vetorial(ac);
    let l1 = (p - a.xy()).vetorial(ac) / det;
    let l2 = ab.vetorial(p - a.xy()) / det;
    let l0 = 1.0 - l1 - l2;
    l0 * a.z + l1 * b.z + l2 * c.z
}

/// Indica se `p` está dentro do triângulo anti-horário ou sobre o seu contorno (teste
/// exato, sem folga).
fn contem_exato(t: &[Ponto3; 3], p: Ponto2) -> bool {
    let [a, b, c] = *t;
    [(a, b), (b, c), (c, a)]
        .into_iter()
        .all(|(u, v)| (v.xy() - u.xy()).vetorial(p - u.xy()) >= 0.0)
}

/// Parâmetro (em 0..=1) do ponto do segmento `u`-`v` mais próximo de `p`.
fn parametro_no_segmento(p: Ponto2, u: Ponto2, v: Ponto2) -> f64 {
    let e = v - u;
    let quadrado = e.escalar(e);
    if quadrado > 0.0 {
        ((p - u).escalar(e) / quadrado).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Ponto do segmento `u`-`v` (com cota) mais próximo de `p`, e a distância a ele.
fn mais_proximo_no_segmento(p: Ponto2, u: Ponto3, v: Ponto3) -> (f64, f64) {
    let s = parametro_no_segmento(p, u.xy(), v.xy());
    let q = Ponto2::novo(u.x + (v.x - u.x) * s, u.y + (v.y - u.y) * s);
    (p.distancia(q), u.z + (v.z - u.z) * s)
}

/// Distância euclidiana de `p` ao triângulo (zero dentro dele ou sobre o contorno).
pub(crate) fn distancia_ao_triangulo(t: &[Ponto3; 3], p: Ponto2) -> f64 {
    if contem_exato(t, p) {
        return 0.0;
    }
    let [a, b, c] = *t;
    [(a, b), (b, c), (c, a)]
        .into_iter()
        .map(|(u, v)| mais_proximo_no_segmento(p, u, v).0)
        .fold(f64::INFINITY, f64::min)
}

/// Indica se `p` está dentro do triângulo ou a no máximo [`tol::COMPRIMENTO`] (distância
/// euclidiana, às arestas como segmentos) do seu contorno.
pub(crate) fn contem_com_folga(t: &[Ponto3; 3], p: Ponto2) -> bool {
    distancia_ao_triangulo(t, p) <= tol::COMPRIMENTO
}

/// Cota do triângulo no ponto de planta `p`, que o contém ou fica a uma folga dele.
///
/// Dentro do triângulo vale o plano. Fora (aceito só pela folga de [`tol::COMPRIMENTO`])
/// vale a cota do ponto **mais próximo** do triângulo, sobre a aresta: extrapolar o plano
/// daria cota absurda em lasca (triângulo muito estreito). A cota devolvida nunca sai do
/// intervalo entre a menor e a maior cota dos vértices.
pub(crate) fn cota_no_triangulo(t: &[Ponto3; 3], p: Ponto2) -> f64 {
    let [a, b, c] = *t;
    let z = if contem_exato(t, p) {
        interpolar(t, p)
    } else {
        [(a, b), (b, c), (c, a)]
            .into_iter()
            .map(|(u, v)| mais_proximo_no_segmento(p, u, v))
            .fold((f64::INFINITY, a.z), |m, x| if x.0 < m.0 { x } else { m })
            .1
    };
    // o arredondamento do plano em lasca pode passar dos vértices por um ulp ou mais
    let minimo = a.z.min(b.z).min(c.z);
    let maximo = a.z.max(b.z).max(c.z);
    z.max(minimo).min(maximo)
}

impl Tin {
    /// Monta a TIN de uma lista de pontos e faces (índices em `pontos`).
    ///
    /// `pontos` vem em coordenada **global**; a carga subtrai `origem` de x e y. Faces com
    /// índice inexistente e triângulos com área em planta menor que [`tol::AREA`] são
    /// descartados e contados em [`AvisosTin`]. Faces em sentido horário são invertidas.
    ///
    /// Erros:
    /// - [`Invalida::NaoFinito`] (comprimento) se algum ponto de `pontos` (usado ou não)
    ///   tiver coordenada NaN ou infinita.
    /// - [`Invalida::ForaDaFaixa`] (comprimento) se as dimensões estourarem `f64`: uma
    ///   coordenada local que deixe de ser finita ao subtrair a origem, a área em planta
    ///   de uma face que não seja finita ou o índice espacial que não caiba nos tetos.
    /// - [`Degeneracao::SuperficieVazia`] se nenhum triângulo restar.
    pub fn de_triangulos(
        origem: Origem,
        pontos: &[Ponto3],
        faces: &[[u32; 3]],
    ) -> Result<(Tin, AvisosTin), ErroCivil> {
        let locais: Vec<Ponto3> = pontos.iter().map(|&p| origem.para_local(p)).collect();
        if !pontos.iter().all(|p| p.e_finito()) {
            return Err(nao_finito());
        }
        if !locais.iter().all(|p| p.e_finito()) {
            return Err(fora_da_faixa());
        }
        let mut avisos = AvisosTin::default();
        let mut triangulos: Vec<[Ponto3; 3]> = Vec::with_capacity(faces.len());
        for &[i, j, k] in faces {
            let busca = |n: u32| usize::try_from(n).ok().and_then(|n| locais.get(n).copied());
            let (Some(a), Some(b), Some(c)) = (busca(i), busca(j), busca(k)) else {
                avisos.faces_com_indice_inexistente += 1;
                continue;
            };
            let dobro = dobro_area(a.xy(), b.xy(), c.xy());
            if !dobro.is_finite() {
                return Err(fora_da_faixa());
            }
            if dobro.abs() * 0.5 < tol::AREA {
                avisos.triangulos_degenerados += 1;
            } else if dobro > 0.0 {
                triangulos.push([a, b, c]);
            } else {
                avisos.faces_reorientadas += 1;
                triangulos.push([a, c, b]);
            }
        }
        let limite = Retangulo::de_pontos(triangulos.iter().flatten().map(|p| p.xy()))
            .ok_or(ErroCivil::Degenerada(Degeneracao::SuperficieVazia))?;
        let grade = Grade::nova(&triangulos, &limite)?;
        Ok((
            Tin {
                origem,
                triangulos,
                limite,
                grade,
            },
            avisos,
        ))
    }

    /// Monta a TIN de triângulos já em coordenada local de `origem` e anti-horários, sem descartar
    /// nenhum por área. É a carga da malha refeita (`malha::refazer_malha`), cujos triângulos
    /// legítimos podem ter área menor que [`tol::AREA`] (até 2,7e-10 m² na cava).
    ///
    /// Erros:
    /// - [`Invalida::NaoFinito`] (comprimento) se algum vértice não for finito;
    /// - [`Degeneracao::SuperficieVazia`] se a lista estiver vazia.
    pub(crate) fn de_locais_conformes(
        origem: Origem,
        triangulos: Vec<[Ponto3; 3]>,
    ) -> Result<Tin, ErroCivil> {
        if !triangulos.iter().flatten().all(|p| p.e_finito()) {
            return Err(nao_finito());
        }
        let limite = Retangulo::de_pontos(triangulos.iter().flatten().map(|p| p.xy()))
            .ok_or(ErroCivil::Degenerada(Degeneracao::SuperficieVazia))?;
        let grade = Grade::nova(&triangulos, &limite)?;
        Ok(Tin {
            origem,
            triangulos,
            limite,
            grade,
        })
    }

    /// Origem de trabalho: as coordenadas de consulta são locais em relação a ela.
    pub fn origem(&self) -> Origem {
        self.origem
    }

    /// Quantidade de triângulos válidos da superfície.
    pub fn numero_de_triangulos(&self) -> usize {
        self.triangulos.len()
    }

    pub(crate) fn triangulo(&self, i: usize) -> Option<&[Ponto3; 3]> {
        self.triangulos.get(i)
    }

    pub(crate) fn grade(&self) -> &Grade {
        &self.grade
    }

    /// Triângulos em coordenada local (anti-horários, não degenerados).
    pub(crate) fn lista_de_triangulos(&self) -> &[[Ponto3; 3]] {
        &self.triangulos
    }

    /// A mesma TIN com os vértices em coordenada local de `origem`, passando pela coordenada
    /// global (`para_global` da origem própria, depois `para_local` da nova). Se a origem for
    /// a mesma (bit a bit), devolve a própria TIN sem cópia: a ida e volta pela global
    /// arredondaria os vértices sem necessidade.
    ///
    /// Erro: [`Invalida::ForaDaFaixa`] (comprimento) se uma coordenada convertida deixar de
    /// ser finita, ou os do índice espacial.
    pub(crate) fn na_origem(&self, origem: Origem) -> Result<Cow<'_, Tin>, ErroCivil> {
        let (a, b) = (self.origem.ponto(), origem.ponto());
        if a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits() {
            return Ok(Cow::Borrowed(self));
        }
        let conv = |p: Ponto3| origem.para_local(self.origem.para_global(p));
        let triangulos: Vec<[Ponto3; 3]> = self
            .triangulos
            .iter()
            .map(|&[p, q, r]| [conv(p), conv(q), conv(r)])
            .collect();
        if !triangulos.iter().flatten().all(|p| p.e_finito()) {
            return Err(fora_da_faixa());
        }
        let limite = Retangulo::de_pontos(triangulos.iter().flatten().map(|p| p.xy()))
            .ok_or(ErroCivil::Degenerada(Degeneracao::SuperficieVazia))?;
        let grade = Grade::nova(&triangulos, &limite)?;
        Ok(Cow::Owned(Tin {
            origem,
            triangulos,
            limite,
            grade,
        }))
    }
}

impl Superficie for Tin {
    /// Interpolação no plano do triângulo que contém `p`. Ponto sobre aresta ou vértice:
    /// cota do primeiro triângulo (na ordem de carga) que o contém. Só se nenhum triângulo
    /// contiver `p` exatamente, vale o primeiro que fique a no máximo [`tol::COMPRIMENTO`]
    /// de `p` (distância euclidiana ao contorno do triângulo); nesse caso a cota é a do
    /// ponto do triângulo mais próximo de `p` (nunca extrapola o plano). Fora da
    /// superfície, em buraco ou não finito: `None`.
    fn cota(&self, p: Ponto2) -> Option<f64> {
        if !p.e_finito() {
            return None;
        }
        let (min, max) = (self.limite.min(), self.limite.max());
        let folga = tol::COMPRIMENTO;
        if p.x < min.x - folga || p.x > max.x + folga || p.y < min.y - folga || p.y > max.y + folga
        {
            return None;
        }
        let celula = self
            .grade
            .celula(self.grade.coluna(p.x), self.grade.linha(p.y));
        let candidatos = || celula.iter().filter_map(|&i| self.triangulos.get(i));
        // o teste exato vem primeiro em todos os candidatos: a folga de um triângulo
        // (sobretudo na ponta de uma agulha) não pode roubar o ponto de outro que o contém
        candidatos()
            .find(|t| contem_exato(t, p))
            .or_else(|| candidatos().find(|t| contem_com_folga(t, p)))
            .map(|t| cota_no_triangulo(t, p))
    }

    fn limite(&self) -> Option<Retangulo> {
        Some(self.limite)
    }

    fn triangulos(&self) -> Box<dyn Iterator<Item = [Ponto3; 3]> + '_> {
        Box::new(self.triangulos.iter().copied())
    }
}

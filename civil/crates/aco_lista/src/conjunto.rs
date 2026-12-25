//! Conjunto modelado (Parte 3A2 do módulo de armaduras).
//!
//! Um conjunto modelado é uma barra lançada no TRSul e repetida `n` vezes na direção
//! perpendicular ao seu plano. O registro guarda a RECEITA (não o eixo): aço, bitola, uso, cotas,
//! desvios, ganchos, o referencial 3D do formato e a distribuição. O eixo de cada barra é
//! recalculado da receita ([`ConjuntoModelado::eixos_m`]). A lista completa do desenho é a
//! composição da lista existente com os conjuntos ([`RegistroConjuntos::compor`]). A numeração N
//! é uma sequência só para o desenho inteiro.
//!
//! Biblioteca pura, sem janela. Cotas e coordenadas do plano em centímetros; coordenadas 3D em
//! metros, como as posições da lista.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use aco_catalogo::formato::{self, EixoPlano, ErroFormato, Gancho, Receita, UsoDobra};
use civil_base::{Ponto3, Vetor3, tol};

use crate::converter::ConjuntoConvertido;
use crate::corte::dividir_eixos;
use crate::encosto::{Distribuicao, Encosto, MAX_BARRAS_CONJUNTO};
use crate::{Aco, Bitola, ListaDeFerros, PosicaoLista, excede_comprimento_padrao};

/// Fator de conversão de centímetros para metros (o eixo 3D e a origem ficam em metros).
const CM_PARA_M: f64 = 0.01;

/// Erros do conjunto modelado, do registro e da composição.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroConjunto {
    /// Número não finito, `n = 0`, passo negativo, cobrimento negativo, ou eixos do referencial
    /// não unitários ou não perpendiculares.
    ValorInvalido,
    /// Erro do motor de formatos (inclui `SemPinoNaNorma`).
    Formato(ErroFormato),
    /// Texto do registro que não se lê.
    LinhaInvalida,
    /// O mesmo N numa posição da lista e num conjunto modelado (na composição).
    PosicaoRepetida(u32),
    /// Dois conjuntos com o mesmo id ao ler o registro.
    IdRepetido(u32),
    /// `substituir` pediu um id que não está no registro.
    Inexistente(u32),
}

impl fmt::Display for ErroConjunto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ValorInvalido => f.write_str(
                "valor inválido no conjunto modelado: número não finito, n zero, passo ou cobrimento negativo, ou eixo do referencial que não é unitário ou perpendicular",
            ),
            Self::Formato(e) => write!(f, "motor de formatos: {e}"),
            Self::LinhaInvalida => f.write_str("linha do registro de conjuntos inválida"),
            Self::PosicaoRepetida(n) => {
                write!(f, "N{n} já existe na lista e também como conjunto modelado")
            }
            Self::IdRepetido(id) => write!(f, "id {id} repetido no registro de conjuntos"),
            Self::Inexistente(id) => write!(f, "conjunto {id} não está no registro"),
        }
    }
}

impl std::error::Error for ErroConjunto {}

/// Um conjunto modelado: receita, pose 3D e distribuição de uma barra repetida `n` vezes.
#[derive(Debug, Clone, PartialEq)]
pub struct ConjuntoModelado {
    /// Identificador do conjunto no desenho (nunca reaproveitado).
    pub id: u32,
    /// Número da posição (N).
    pub pos: u32,
    /// Categoria do aço.
    pub aco: Aco,
    /// Bitola da barra.
    pub bitola: Bitola,
    /// Uso da dobra: barra longitudinal ou estribo.
    pub uso: UsoDobra,
    /// Cotas em cm, desvios em radianos com sinal e ganchos com sinal.
    pub receita: Receita,
    /// Ponto 3D (m) da origem do plano do formato.
    pub origem_m: [f64; 3],
    /// Direção 3D unitária do 1º lado.
    pub eixo_x: [f64; 3],
    /// Direção 3D unitária da esquerda do 1º lado; `w = eixo_x × eixo_y`.
    pub eixo_y: [f64; 3],
    /// Início e passo, em cm, ao longo de `+w`; `n` barras.
    pub distribuicao: Distribuicao,
    /// Cobrimento, em cm. Só informação (0 quando não houve contorno).
    pub cobrimento_cm: f64,
}

impl ConjuntoModelado {
    /// Confere os números: tudo finito; `id` e `pos` não nulos (regra D3); `1 <= n <= MAX_BARRAS_CONJUNTO`;
    /// passo `>= 0`; `|eixo_x|` e `|eixo_y|` a menos de `tol::HV` de 1; `|eixo_x · eixo_y| <= tol::HV`;
    /// cobrimento `>= 0`.
    ///
    /// # Errors
    /// `ValorInvalido` quando algum desses números falha.
    pub fn validar(&self) -> Result<(), ErroConjunto> {
        let r = &self.receita;
        let finitos = self.origem_m.iter().all(|v| v.is_finite())
            && self.eixo_x.iter().all(|v| v.is_finite())
            && self.eixo_y.iter().all(|v| v.is_finite())
            && [
                self.cobrimento_cm,
                self.distribuicao.inicio_cm,
                self.distribuicao.passo_cm,
            ]
            .iter()
            .all(|v| v.is_finite())
            && r.cotas_cm.iter().all(|v| v.is_finite())
            && r.desvios_rad.iter().all(|v| v.is_finite())
            && gancho_finito(r.gancho_inicio)
            && gancho_finito(r.gancho_fim);
        if !finitos
            || self.id == 0
            || self.pos == 0
            || self.distribuicao.n == 0
            || self.distribuicao.n > MAX_BARRAS_CONJUNTO
            || self.distribuicao.passo_cm < 0.0
            || self.cobrimento_cm < 0.0
        {
            return Err(ErroConjunto::ValorInvalido);
        }
        let ex = vetor(self.eixo_x);
        let ey = vetor(self.eixo_y);
        if (ex.comprimento() - 1.0).abs() > tol::HV
            || (ey.comprimento() - 1.0).abs() > tol::HV
            || ex.escalar(ey).abs() > tol::HV
        {
            return Err(ErroConjunto::ValorInvalido);
        }
        Ok(())
    }

    /// Eixo plano: `eixo_plano(&receita, raio_eixo_cm(bitola, aco, uso)?, bitola.diametro_cm())`.
    ///
    /// # Errors
    /// `Formato` quando o motor recusa a receita ou a combinação de aço e bitola não tem pino.
    pub fn eixo(&self) -> Result<EixoPlano, ErroConjunto> {
        let raio = formato::raio_eixo_cm(self.bitola, self.aco, self.uso)
            .map_err(ErroConjunto::Formato)?;
        formato::eixo_plano(&self.receita, raio, self.bitola.diametro_cm())
            .map_err(ErroConjunto::Formato)
    }

    /// Comprimento unitário da lista: comprimento do eixo arredondado ao cm mais próximo (`round`),
    /// no mínimo 1.
    ///
    /// # Errors
    /// Os mesmos de [`ConjuntoModelado::eixo`].
    pub fn c_unt_cm(&self) -> Result<u32, ErroConjunto> {
        Ok(c_unt_do_comprimento(self.eixo()?.comprimento_cm))
    }

    /// Eixo 3D de cada barra, em metros. Barra `k` (0..n): origem_k = origem_m + 0,01·(inicio_cm +
    /// k·passo_cm)·w; pontos = `polilinha_3d(passo_rad, origem_k, eixo_x, eixo_y, 0.01)`.
    ///
    /// # Errors
    /// `Formato` pelo eixo ou pelo passo do arco (`passo_rad` precisa ser finito e positivo).
    pub fn eixos_m(&self, passo_rad: f64) -> Result<Vec<Vec<[f64; 3]>>, ErroConjunto> {
        let eixo = self.eixo()?;
        let ex = vetor(self.eixo_x);
        let ey = vetor(self.eixo_y);
        let w = ex.vetorial(ey);
        let [o0, o1, o2] = self.origem_m;
        let mut saida = Vec::new();
        for k in 0..self.distribuicao.n {
            let desloc = (self.distribuicao.inicio_cm + f64::from(k) * self.distribuicao.passo_cm)
                * CM_PARA_M;
            let origem = Ponto3::novo(o0 + desloc * w.x, o1 + desloc * w.y, o2 + desloc * w.z);
            let pontos = eixo
                .polilinha_3d(passo_rad, origem, ex, ey, CM_PARA_M)
                .map_err(ErroConjunto::Formato)?;
            saida.push(pontos.into_iter().map(|p| [p.x, p.y, p.z]).collect());
        }
        Ok(saida)
    }

    /// Nome do formato (regra D1 da rodada 3). Lê os valores inteiros de `Inteiros`, a mesma base
    /// da chave: o nome e o N nunca discordam. «90°» quer dizer desvio de 9000 centésimos de grau em
    /// módulo (comparação exata de inteiros, sem tolerância de ângulo).
    /// - `"Reta"`: 1 cota e nenhum gancho.
    /// - `"L"`: 2 cotas, um desvio de 90°, nenhum gancho.
    /// - `"U"`: 3 cotas, dois desvios de 90° de mesmo sinal, nenhum gancho.
    /// - `"Estribo"`: 4 cotas, três desvios de 90° de mesmo sinal, gancho nas duas pontas,
    ///   `cotas[2] = cotas[0]` e `cotas[3] = cotas[1]` em décimos de mm.
    /// - `"Livre"`: o resto (sem detalhe de dobra desenhado).
    pub fn formato(&self) -> &'static str {
        let i = Inteiros::de(&self.receita, 1.0);
        let sem_ganchos = i.gancho_inicio.is_none() && i.gancho_fim.is_none();
        match i.cotas.len() {
            1 if sem_ganchos && i.desvios.is_empty() => "Reta",
            2 if sem_ganchos && cantos_retos(&i.desvios, 1) => "L",
            3 if sem_ganchos && cantos_retos(&i.desvios, 2) => "U",
            4 if estribo_ok(&i) => "Estribo",
            _ => "Livre",
        }
    }

    /// Cotas arredondadas ao cm (`round`), com letras a partir de `A` na ordem das cotas. No
    /// `"Estribo"`: só `A` = `cotas[0]`, `B` = `cotas[1]` e `C` = ponta reta do gancho de início. No
    /// `"Livre"`: todas as cotas, ganchos não entram.
    pub fn parametros_cm(&self) -> Vec<(char, i32)> {
        let cotas: Vec<i32> = self
            .receita
            .cotas_cm
            .iter()
            .map(|c| arredonda_cm(*c))
            .collect();
        if self.formato() == "Estribo" {
            let a = cotas.first().copied().unwrap_or(0);
            let b = cotas.get(1).copied().unwrap_or(0);
            let c = self
                .receita
                .gancho_inicio
                .map_or(0, |g| arredonda_cm(g.ponta_cm));
            return vec![('A', a), ('B', b), ('C', c)];
        }
        cotas
            .into_iter()
            .enumerate()
            .map(|(i, v)| (letra(i), v))
            .collect()
    }

    /// Chave da posição: aço, bitola, uso, cotas em décimos de mm, desvios em centésimos de grau e,
    /// para cada gancho, o desvio em centésimos de grau e a ponta em décimos de mm. Se o primeiro
    /// desvio de [gancho de início, cantos, gancho de fim] for negativo, troca-se o sinal de todos.
    pub fn chave(&self) -> ChaveModelado {
        let i = Inteiros::de(&self.receita, sinal_da_chave(&self.receita));
        ChaveModelado {
            aco: self.aco,
            bitola: self.bitola,
            uso: self.uso,
            cotas: i.cotas,
            desvios: i.desvios,
            gancho_inicio: i.gancho_inicio,
            gancho_fim: i.gancho_fim,
        }
    }

    /// Uma linha de texto do registro: `J|id|pos|aco|bitola_mm|uso|cotas|desvios|g_ini|g_fim|
    /// origem|eixo_x|eixo_y|inicio|passo|n|cobrimento`.
    pub fn para_linha(&self) -> String {
        let r = &self.receita;
        let uso = match self.uso {
            UsoDobra::Barra => "B",
            UsoDobra::Estribo => "E",
        };
        format!(
            "J|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            self.id,
            self.pos,
            self.aco.nome(),
            self.bitola.diametro_mm(),
            uso,
            junta(&r.cotas_cm),
            junta(&r.desvios_rad),
            texto_gancho(r.gancho_inicio),
            texto_gancho(r.gancho_fim),
            junta(&self.origem_m),
            junta(&self.eixo_x),
            junta(&self.eixo_y),
            self.distribuicao.inicio_cm,
            self.distribuicao.passo_cm,
            self.distribuicao.n,
            self.cobrimento_cm,
        )
    }

    /// Lê uma linha `J|…` do registro. Já chama [`ConjuntoModelado::validar`].
    ///
    /// # Errors
    /// `LinhaInvalida` quando o número de campos, um campo ou a validação falham.
    pub fn de_linha(linha: &str) -> Result<Self, ErroConjunto> {
        let campos: Vec<&str> = linha.split('|').collect();
        let [
            j,
            id,
            pos,
            aco,
            bitola,
            uso,
            cotas,
            desvios,
            g_ini,
            g_fim,
            origem,
            eixo_x,
            eixo_y,
            inicio,
            passo,
            n,
            cobrimento,
        ] = campos.as_slice()
        else {
            return Err(ErroConjunto::LinhaInvalida);
        };
        if *j != "J" {
            return Err(ErroConjunto::LinhaInvalida);
        }
        let bitola_mm: f64 = ler(bitola)?;
        let conjunto = Self {
            id: ler(id)?,
            pos: ler(pos)?,
            aco: ler_aco(aco)?,
            bitola: Bitola::de_mm(bitola_mm).map_err(|_| ErroConjunto::LinhaInvalida)?,
            uso: ler_uso(uso)?,
            receita: Receita {
                cotas_cm: numeros(cotas)?,
                desvios_rad: if desvios.is_empty() {
                    Vec::new()
                } else {
                    numeros(desvios)?
                },
                gancho_inicio: ler_gancho(g_ini)?,
                gancho_fim: ler_gancho(g_fim)?,
            },
            origem_m: ler_vetor3(origem)?,
            eixo_x: ler_vetor3(eixo_x)?,
            eixo_y: ler_vetor3(eixo_y)?,
            distribuicao: Distribuicao {
                inicio_cm: ler(inicio)?,
                passo_cm: ler(passo)?,
                n: ler(n)?,
            },
            cobrimento_cm: ler(cobrimento)?,
        };
        conjunto
            .validar()
            .map_err(|_| ErroConjunto::LinhaInvalida)?;
        // O motor precisa montar o eixo: linha que o `compor` recusaria depois é recusada já aqui
        // (revisão M3).
        conjunto.eixo().map_err(|_| ErroConjunto::LinhaInvalida)?;
        Ok(conjunto)
    }
}

/// Chave de posição de um conjunto modelado. Dois conjuntos com a mesma chave têm o mesmo N.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChaveModelado {
    aco: Aco,
    bitola: Bitola,
    uso: UsoDobra,
    cotas: Vec<i64>,
    desvios: Vec<i64>,
    gancho_inicio: Option<(i64, i64)>,
    gancho_fim: Option<(i64, i64)>,
}

impl ChaveModelado {
    /// `true` se as duas chaves podem dividir um N na leitura do registro: tudo igual, menos cada cota
    /// e cada ponta de gancho, que podem diferir de até 1 décimo de mm.
    ///
    /// Motivo (Parte 8A): num desenho anterior à folga do décimo, um N junta cotas que hoje caem em
    /// dois décimos VIZINHOS (36,62 e 36,62499999: 3662 e 3663), nunca mais longe. Inserir, trocar e
    /// apagar com a regra nova só põem ou tiram do N uma chave que já está nele, então a diferença
    /// continua em até 1 décimo, qualquer que seja o conjunto que sai.
    fn divide_o_n_com(&self, outra: &Self) -> bool {
        let vizinhos = |a: i64, b: i64| a.abs_diff(b) <= 1;
        let ganchos = |a: Option<(i64, i64)>, b: Option<(i64, i64)>| match (a, b) {
            (None, None) => true,
            (Some((angulo_a, ponta_a)), Some((angulo_b, ponta_b))) => {
                angulo_a == angulo_b && vizinhos(ponta_a, ponta_b)
            }
            _ => false,
        };
        self.aco == outra.aco
            && self.bitola == outra.bitola
            && self.uso == outra.uso
            && self.desvios == outra.desvios
            && self.cotas.len() == outra.cotas.len()
            && self
                .cotas
                .iter()
                .zip(&outra.cotas)
                .all(|(a, b)| vizinhos(*a, *b))
            && ganchos(self.gancho_inicio, outra.gancho_inicio)
            && ganchos(self.gancho_fim, outra.gancho_fim)
    }
}

/// Comprimento unitário da lista, em cm inteiros, a partir do comprimento do eixo: arredondado ao cm mais
/// próximo (`round`), no mínimo 1. Usado por [`ConjuntoModelado::c_unt_cm`] e pelo conversor.
pub(crate) fn c_unt_do_comprimento(comprimento_cm: f64) -> u32 {
    comprimento_cm.round().max(1.0) as u32
}

/// Leva o encosto 2D (cm, coordenadas do contorno) ao referencial 3D do formato.
///
/// `origem_plano_m` é o ponto 3D da origem das coordenadas do contorno; `u` e `v` são os eixos
/// unitários do plano. `origem_m = origem_plano_m + 0,01·(G.x·u + G.y·v)`;
/// `eixo_x = d.x·u + d.y·v`; `eixo_y = −d.y·u + d.x·v`.
pub fn referencial_do_encosto(
    encosto: &Encosto,
    origem_plano_m: [f64; 3],
    u: [f64; 3],
    v: [f64; 3],
) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let g = encosto.origem;
    let d = encosto.direcao;
    let origem = soma(origem_plano_m, escala(CM_PARA_M, combina(g.x, u, g.y, v)));
    let eixo_x = combina(d.x, u, d.y, v);
    let eixo_y = combina(-d.y, u, d.x, v);
    (origem, eixo_x, eixo_y)
}

/// Dados de um conjunto novo (sem id nem N, que o registro dá).
#[derive(Debug, Clone, PartialEq)]
pub struct NovoConjunto {
    /// Categoria do aço.
    pub aco: Aco,
    /// Bitola da barra.
    pub bitola: Bitola,
    /// Uso da dobra.
    pub uso: UsoDobra,
    /// Receita do formato.
    pub receita: Receita,
    /// Ponto 3D (m) da origem do plano do formato.
    pub origem_m: [f64; 3],
    /// Direção 3D unitária do 1º lado.
    pub eixo_x: [f64; 3],
    /// Direção 3D unitária da esquerda do 1º lado.
    pub eixo_y: [f64; 3],
    /// Distribuição das barras.
    pub distribuicao: Distribuicao,
    /// Cobrimento, em cm (só informação).
    pub cobrimento_cm: f64,
}

/// Registro dos conjuntos modelados de um desenho.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RegistroConjuntos {
    /// Conjuntos, em ordem crescente de id.
    pub conjuntos: Vec<ConjuntoModelado>,
    /// Maior N já usado por um conjunto modelado (não desce ao remover).
    pub maior_pos: u32,
    /// Maior id já usado (não desce ao remover).
    pub maior_id: u32,
}

impl RegistroConjuntos {
    /// Insere um conjunto: valida (inclusive [`ConjuntoModelado::eixo`]), dá `id = maior_id + 1` e
    /// o N da regra 4. Devolve `(id, pos)`.
    ///
    /// Se já existe conjunto com a mesma chave, o N é o dele. Senão, o N é
    /// `max(maior_pos, maior N de lista.posicoes, maior N dos conjuntos) + 1`.
    ///
    /// # Errors
    /// `ValorInvalido` pela validação; `Formato` pelo eixo.
    pub fn inserir(
        &mut self,
        lista: &ListaDeFerros,
        novo: NovoConjunto,
    ) -> Result<(u32, u32), ErroConjunto> {
        let id = self
            .maior_id
            .checked_add(1)
            .ok_or(ErroConjunto::ValorInvalido)?;
        let conjunto = ConjuntoModelado {
            id,
            // N provisório, só para `validar` (que exige N não nulo, regra D3). O N definitivo sai abaixo.
            pos: 1,
            aco: novo.aco,
            bitola: novo.bitola,
            uso: novo.uso,
            receita: novo.receita,
            origem_m: novo.origem_m,
            eixo_x: novo.eixo_x,
            eixo_y: novo.eixo_y,
            distribuicao: novo.distribuicao,
            cobrimento_cm: novo.cobrimento_cm,
        };
        conjunto.validar()?;
        conjunto.eixo()?;
        let chave = conjunto.chave();
        let pos = match self.conjuntos.iter().find(|c| c.chave() == chave) {
            Some(existente) => existente.pos,
            None => {
                let maior_lista = lista.posicoes.iter().map(|p| p.pos).max().unwrap_or(0);
                let maior_conjunto = self.conjuntos.iter().map(|c| c.pos).max().unwrap_or(0);
                self.maior_pos
                    .max(maior_lista)
                    .max(maior_conjunto)
                    .checked_add(1)
                    .ok_or(ErroConjunto::ValorInvalido)?
            }
        };
        self.maior_pos = self.maior_pos.max(pos);
        self.maior_id = id;
        self.conjuntos.push(ConjuntoModelado { pos, ..conjunto });
        Ok((id, pos))
    }

    /// Substitui o conjunto `id` pelos dados de `novo`, sem trocar o id nem a posição no vetor.
    /// Devolve o N do conjunto depois da troca. Em qualquer erro o registro fica como estava.
    ///
    /// Regras do N, nesta ordem: (c) chave nova igual à antiga: o N fica; (d) senão, se OUTRO
    /// conjunto tem a chave nova: o N dele; (e) senão, se nenhum OUTRO conjunto usa o N antigo: o
    /// N antigo fica; (f) senão, `max(maior_pos, maior N da lista, maior N dos conjuntos) + 1`,
    /// como o `inserir`. `maior_pos` sobe se preciso; `maior_id` não muda.
    ///
    /// # Errors
    /// `Inexistente` se `id` não está no registro; `ValorInvalido` e `Formato` pela validação do
    /// novo (como o `inserir`).
    pub fn substituir(
        &mut self,
        lista: &ListaDeFerros,
        id: u32,
        novo: NovoConjunto,
    ) -> Result<u32, ErroConjunto> {
        let (chave_antiga, pos_antiga) = match self.conjuntos.iter().find(|c| c.id == id) {
            Some(atual) => (atual.chave(), atual.pos),
            None => return Err(ErroConjunto::Inexistente(id)),
        };
        let conjunto = ConjuntoModelado {
            id,
            // N provisório, só para `validar`; o definitivo sai abaixo.
            pos: 1,
            aco: novo.aco,
            bitola: novo.bitola,
            uso: novo.uso,
            receita: novo.receita,
            origem_m: novo.origem_m,
            eixo_x: novo.eixo_x,
            eixo_y: novo.eixo_y,
            distribuicao: novo.distribuicao,
            cobrimento_cm: novo.cobrimento_cm,
        };
        conjunto.validar()?;
        conjunto.eixo()?;
        let chave = conjunto.chave();
        let pos = if chave == chave_antiga {
            pos_antiga
        } else if let Some(outro) = self
            .conjuntos
            .iter()
            .find(|c| c.id != id && c.chave() == chave)
        {
            outro.pos
        } else if self
            .conjuntos
            .iter()
            .all(|c| c.id == id || c.pos != pos_antiga)
        {
            pos_antiga
        } else {
            let maior_lista = lista.posicoes.iter().map(|p| p.pos).max().unwrap_or(0);
            let maior_conjunto = self.conjuntos.iter().map(|c| c.pos).max().unwrap_or(0);
            self.maior_pos
                .max(maior_lista)
                .max(maior_conjunto)
                .checked_add(1)
                .ok_or(ErroConjunto::ValorInvalido)?
        };
        let alvo = self
            .conjuntos
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or(ErroConjunto::Inexistente(id))?;
        *alvo = ConjuntoModelado { pos, ..conjunto };
        self.maior_pos = self.maior_pos.max(pos);
        Ok(pos)
    }

    /// Troca um grupo de conjuntos de uma vez: tira os `antigos` e insere todos os `novos`, ou não
    /// muda nada. Com `antigos` vazio é a criação em grupo. Devolve `(id, pos)` de cada novo, na
    /// ordem de `novos`.
    ///
    /// Ids: `maior_id + 1, + 2, …`, na ordem. O N sai em duas passadas. Na 1ª, cada novo com chave
    /// igual à de um conjunto que fica leva o N dele; senão, com chave igual à de um antigo, leva o
    /// N dele. Na 2ª, as chaves que sobram (na ordem da 1ª aparição; chave repetida = mesmo N)
    /// pegam o menor N antigo ainda livre (de antigo que nenhum conjunto que fica usa e nenhum novo
    /// pegou); sem livre, `max(maior_pos, maior N da lista, maior N dos conjuntos) + 1`, e assim por
    /// diante. `maior_pos` e `maior_id` sobem se preciso, nunca descem.
    ///
    /// # Errors
    /// `Inexistente(id)` se um id de `antigos` não está no registro; `ValorInvalido` e `Formato`
    /// pela validação de cada novo (como o `inserir`), inclusive estouro de id. Em erro, o registro
    /// fica como estava.
    pub fn trocar_grupo(
        &mut self,
        lista: &ListaDeFerros,
        antigos: &[u32],
        novos: Vec<NovoConjunto>,
    ) -> Result<Vec<(u32, u32)>, ErroConjunto> {
        let mut ids_antigos: Vec<u32> = Vec::with_capacity(antigos.len());
        for &id in antigos {
            if !self.conjuntos.iter().any(|c| c.id == id) {
                return Err(ErroConjunto::Inexistente(id));
            }
            if !ids_antigos.contains(&id) {
                ids_antigos.push(id);
            }
        }

        let mut maior_id = self.maior_id;
        let mut construidos: Vec<ConjuntoModelado> = Vec::with_capacity(novos.len());
        for novo in novos {
            maior_id = maior_id.checked_add(1).ok_or(ErroConjunto::ValorInvalido)?;
            let conjunto = ConjuntoModelado {
                id: maior_id,
                // N provisório, só para `validar`; o definitivo sai abaixo.
                pos: 1,
                aco: novo.aco,
                bitola: novo.bitola,
                uso: novo.uso,
                receita: novo.receita,
                origem_m: novo.origem_m,
                eixo_x: novo.eixo_x,
                eixo_y: novo.eixo_y,
                distribuicao: novo.distribuicao,
                cobrimento_cm: novo.cobrimento_cm,
            };
            conjunto.validar()?;
            conjunto.eixo()?;
            construidos.push(conjunto);
        }
        // Cada chave é calculada uma vez só.
        let chaves_novas: Vec<ChaveModelado> =
            construidos.iter().map(ConjuntoModelado::chave).collect();
        let chaves_ficam: Vec<(ChaveModelado, u32)> = self
            .conjuntos
            .iter()
            .filter(|c| !ids_antigos.contains(&c.id))
            .map(|c| (c.chave(), c.pos))
            .collect();
        let chaves_saem: Vec<(ChaveModelado, u32)> = self
            .conjuntos
            .iter()
            .filter(|c| ids_antigos.contains(&c.id))
            .map(|c| (c.chave(), c.pos))
            .collect();

        // 1ª passada: chave de um que fica, depois chave de um antigo.
        let mut atribuido: Vec<Option<u32>> = chaves_novas
            .iter()
            .map(|chave| {
                chaves_ficam
                    .iter()
                    .find(|(k, _)| k == chave)
                    .or_else(|| chaves_saem.iter().find(|(k, _)| k == chave))
                    .map(|(_, p)| *p)
            })
            .collect();

        // Livres: N dos antigos que nenhum conjunto que fica usa e nenhum novo pegou.
        let usados_pelos_que_ficam: BTreeSet<u32> = chaves_ficam.iter().map(|(_, p)| *p).collect();
        let mut livres: BTreeSet<u32> = chaves_saem
            .iter()
            .map(|(_, p)| *p)
            .filter(|p| !usados_pelos_que_ficam.contains(p))
            .collect();
        for p in atribuido.iter().flatten() {
            livres.remove(p);
        }

        // 2ª passada: menor livre, ou o teto + 1, + 2, … ; chave repetida reusa o N.
        let maior_lista = lista.posicoes.iter().map(|p| p.pos).max().unwrap_or(0);
        let maior_conjunto = self.conjuntos.iter().map(|c| c.pos).max().unwrap_or(0);
        let mut alto = self.maior_pos.max(maior_lista).max(maior_conjunto);
        let mut feitos: Vec<(&ChaveModelado, u32)> = Vec::new();
        for (slot, chave) in atribuido.iter_mut().zip(chaves_novas.iter()) {
            if slot.is_some() {
                continue;
            }
            if let Some((_, p)) = feitos.iter().find(|(k, _)| *k == chave) {
                *slot = Some(*p);
                continue;
            }
            let pos = match livres.pop_first() {
                Some(livre) => livre,
                None => {
                    alto = alto.checked_add(1).ok_or(ErroConjunto::ValorInvalido)?;
                    alto
                }
            };
            *slot = Some(pos);
            feitos.push((chave, pos));
        }

        let mut novos_finais: Vec<ConjuntoModelado> = Vec::with_capacity(construidos.len());
        for (conjunto, pos) in construidos.into_iter().zip(atribuido) {
            let pos = pos.ok_or(ErroConjunto::ValorInvalido)?;
            novos_finais.push(ConjuntoModelado { pos, ..conjunto });
        }

        let mut conjuntos: Vec<ConjuntoModelado> = self
            .conjuntos
            .iter()
            .filter(|c| !ids_antigos.contains(&c.id))
            .cloned()
            .collect();
        let resultado: Vec<(u32, u32)> = novos_finais.iter().map(|c| (c.id, c.pos)).collect();
        for c in &novos_finais {
            self.maior_pos = self.maior_pos.max(c.pos);
        }
        conjuntos.extend(novos_finais);
        self.conjuntos = conjuntos;
        self.maior_id = maior_id;
        Ok(resultado)
    }

    /// Adota os conjuntos convertidos de cada posição do Revit (Parte C1, P2). Cada conjunto ganha um id
    /// novo, em sequência, e o N do seu grupo, na ordem da entrada. Os grupos da posição são pela chave
    /// (`chave()`), e não pelo `grupo` do conversor: conjuntos de chave igual dividem um N só.
    ///
    /// N de cada grupo da posição, com os grupos por nº de barras (maior primeiro; empate, menor `grupo`
    /// da 1ª aparição):
    /// (a) chave igual à de um conjunto já no registro (antigo ou recém-adotado): o N dele; (b) senão, o 1º
    /// grupo que não caiu em (a) leva o N da posição; (c) senão, `max(maior_pos, maior N da lista, maior N
    /// dos conjuntos, e dos N de `posicoes`) + 1`, e os seguintes sobem de um em um. Se o N da posição já é de um conjunto do
    /// registro, `PosicaoRepetida`. Tudo ou nada: em erro, o registro fica como estava.
    ///
    /// Devolve, por posição, `(id, N)` de cada conjunto, na ordem da entrada.
    ///
    /// # Errors
    /// `PosicaoRepetida` se o N de uma posição já é de conjunto do registro; `ValorInvalido` para N zero
    /// ou estouro de id ou de N; `Formato` e `ValorInvalido` pela validação de cada conjunto, como o `inserir`.
    pub fn adotar(
        &mut self,
        lista: &ListaDeFerros,
        posicoes: &[(u32, Vec<ConjuntoConvertido>)],
    ) -> Result<Vec<Vec<(u32, u32)>>, ErroConjunto> {
        let mut trabalho = self.clone();
        let maior_lista = lista.posicoes.iter().map(|p| p.pos).max().unwrap_or(0);
        // Os N das posições da própria entrada contam no teto: a lista pode não as ter.
        let maior_entrada = posicoes.iter().map(|(pos, _)| *pos).max().unwrap_or(0);
        let mut saida = Vec::with_capacity(posicoes.len());
        for (pos_revit, convertidos) in posicoes {
            if *pos_revit == 0 {
                return Err(ErroConjunto::ValorInvalido);
            }
            if trabalho.conjuntos.iter().any(|c| c.pos == *pos_revit) {
                return Err(ErroConjunto::PosicaoRepetida(*pos_revit));
            }
            // Conjuntos validados como no `inserir`, com id em sequência e N provisório (só para `validar`).
            let mut construidos: Vec<(usize, ConjuntoModelado)> =
                Vec::with_capacity(convertidos.len());
            for conv in convertidos {
                trabalho.maior_id = trabalho
                    .maior_id
                    .checked_add(1)
                    .ok_or(ErroConjunto::ValorInvalido)?;
                let novo = &conv.novo;
                let conjunto = ConjuntoModelado {
                    id: trabalho.maior_id,
                    pos: 1,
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
                conjunto.validar()?;
                conjunto.eixo()?;
                construidos.push((conv.grupo, conjunto));
            }

            // Grupos da posição pela chave, e não pelo `grupo` do conversor: a cota final arredondada pode
            // igualar dois grupos. Chave igual, um grupo só, com as barras de todos. Maior nº de barras
            // primeiro; empate, menor `grupo` da 1ª aparição.
            let mut grupos: Vec<(usize, ChaveModelado, usize)> = Vec::new();
            for (grupo, c) in &construidos {
                let barras = usize::try_from(c.distribuicao.n).unwrap_or(0);
                let chave = c.chave();
                match grupos.iter_mut().find(|(_, k, _)| *k == chave) {
                    Some(entrada) => entrada.2 += barras,
                    None => grupos.push((*grupo, chave, barras)),
                }
            }
            grupos.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));

            // (a) chave já no registro, antigo ou adotado nesta chamada.
            let mut atribuido: Vec<Option<u32>> = vec![None; grupos.len()];
            for (slot, (_, chave, _)) in atribuido.iter_mut().zip(&grupos) {
                *slot = trabalho
                    .conjuntos
                    .iter()
                    .find(|c| c.chave() == *chave)
                    .map(|c| c.pos);
            }
            // (b) o 1º grupo sem N leva o N da posição.
            if let Some(slot) = atribuido.iter_mut().find(|s| s.is_none()) {
                *slot = Some(*pos_revit);
            }
            // (c) os demais sobem a partir do maior N usado.
            let maior_conjunto = trabalho.conjuntos.iter().map(|c| c.pos).max().unwrap_or(0);
            let mut alto = trabalho
                .maior_pos
                .max(maior_lista)
                .max(maior_conjunto)
                .max(maior_entrada);
            for slot in &mut atribuido {
                if slot.is_none() {
                    alto = alto.checked_add(1).ok_or(ErroConjunto::ValorInvalido)?;
                    *slot = Some(alto);
                }
            }

            let mut resultado = Vec::with_capacity(construidos.len());
            for (_, conjunto) in construidos {
                let chave = conjunto.chave();
                let k = grupos
                    .iter()
                    .position(|(_, g, _)| *g == chave)
                    .ok_or(ErroConjunto::ValorInvalido)?;
                let pos = atribuido
                    .get(k)
                    .copied()
                    .flatten()
                    .ok_or(ErroConjunto::ValorInvalido)?;
                trabalho.maior_pos = trabalho.maior_pos.max(pos);
                resultado.push((conjunto.id, pos));
                trabalho
                    .conjuntos
                    .push(ConjuntoModelado { pos, ..conjunto });
            }
            saida.push(resultado);
        }
        *self = trabalho;
        Ok(saida)
    }

    /// Remove o conjunto `id`. `true` se existia. `maior_pos` e `maior_id` não mudam.
    pub fn remover(&mut self, id: u32) -> bool {
        let antes = self.conjuntos.len();
        self.conjuntos.retain(|c| c.id != id);
        self.conjuntos.len() < antes
    }

    /// Piso para a numeração da lista: `maior_pos`.
    pub const fn piso(&self) -> u32 {
        self.maior_pos
    }

    /// Lista completa (regra 6): cópia das posições da lista mais uma posição por N dos conjuntos,
    /// em ordem crescente de N.
    ///
    /// # Errors
    /// `PosicaoRepetida` se um N de conjunto já existe na lista; `Formato` ou `ValorInvalido` de
    /// algum conjunto.
    pub fn compor(
        &self,
        lista: &ListaDeFerros,
        passo_rad: f64,
    ) -> Result<ListaDeFerros, ErroConjunto> {
        let existentes: BTreeSet<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        let mut ordenados: Vec<&ConjuntoModelado> = self.conjuntos.iter().collect();
        ordenados.sort_by_key(|c| c.id);
        let mut grupos: BTreeMap<u32, Vec<&ConjuntoModelado>> = BTreeMap::new();
        for c in ordenados {
            grupos.entry(c.pos).or_default().push(c);
        }
        let mut posicoes = lista.posicoes.clone();
        let mut avisos = lista.avisos.clone();
        for (n, grupo) in &grupos {
            if existentes.contains(n) {
                return Err(ErroConjunto::PosicaoRepetida(*n));
            }
            let Some(primeiro) = grupo.first() else {
                continue;
            };
            let c_unt = primeiro.c_unt_cm()?;
            let mut eixos = Vec::new();
            let mut conjuntos = Vec::new();
            let mut quantidade: u32 = 0;
            for c in grupo {
                eixos.extend(c.eixos_m(passo_rad)?);
                conjuntos.push(c.distribuicao.n);
                quantidade = quantidade.saturating_add(c.distribuicao.n);
            }
            if excede_comprimento_padrao(c_unt) {
                avisos.push(format!("Barra com comprimento > 12 m ({c_unt} cm)"));
            }
            posicoes.push(PosicaoLista {
                pos: *n,
                aco: primeiro.aco,
                bitola: primeiro.bitola,
                quantidade,
                c_unt_cm: c_unt,
                formato: primeiro.formato().to_owned(),
                parametros_cm: primeiro.parametros_cm(),
                avulsa: false,
                ajustada: false,
                quant_modelo: None,
                c_unt_modelo_cm: None,
                bitola_modelo: None,
                eixos,
                conjuntos,
            });
        }
        posicoes.sort_by_key(|p| p.pos);
        Ok(ListaDeFerros { posicoes, avisos })
    }

    /// Índices, em `conjuntos_da_lista(completa)`, dos conjuntos modelados cujo `id` é escolhido por
    /// `escolhe`. Saída crescente.
    ///
    /// `completa` é a saída de [`RegistroConjuntos::compor`]. Um conjunto modelado de N = `pos` é a
    /// k-ésima parte da posição `pos` (k pela ordem crescente de `id` entre os do mesmo N), na divisão
    /// de `dividir_eixos`. Posição sem eixo não conta, como em `conjuntos_da_lista`. Se a posição
    /// não tem tantas partes quantos conjuntos o registro tem naquele N (lista de outra origem), ela
    /// não devolve nada.
    #[must_use]
    pub fn indices_na_lista(
        &self,
        completa: &ListaDeFerros,
        escolhe: impl Fn(u32) -> bool,
    ) -> Vec<usize> {
        let mut saida = Vec::new();
        let mut inicio = 0_usize;
        for posicao in &completa.posicoes {
            if posicao.eixos.is_empty() {
                continue;
            }
            let partes = dividir_eixos(&posicao.eixos, &posicao.conjuntos).len();
            let mut ids: Vec<u32> = self
                .conjuntos
                .iter()
                .filter(|c| c.pos == posicao.pos)
                .map(|c| c.id)
                .collect();
            ids.sort_unstable();
            if ids.len() == partes {
                for (k, id) in ids.into_iter().enumerate() {
                    if escolhe(id) {
                        saida.push(inicio + k);
                    }
                }
            }
            inicio += partes;
        }
        saida
    }

    /// Linhas do registro: a 1ª é `H|maior_pos|maior_id`; depois uma `J|…` por conjunto.
    pub fn para_linhas(&self) -> Vec<String> {
        let mut linhas = vec![format!("H|{}|{}", self.maior_pos, self.maior_id)];
        linhas.extend(self.conjuntos.iter().map(ConjuntoModelado::para_linha));
        linhas
    }

    /// Lê as linhas. Sem linhas = registro vazio. Linha em branco é ignorada. A 1ª linha tem de
    /// ser `H|`. `maior_pos` e `maior_id` lidos sobem para o maior dos conjuntos, se for o caso.
    ///
    /// # Errors
    /// `LinhaInvalida` para linha que não se lê, ou para dois conjuntos com o mesmo N e barras
    /// diferentes (cota ou ponta de gancho a mais de 1 décimo de mm, ou qualquer outra diferença);
    /// `IdRepetido` para dois conjuntos com o mesmo id.
    pub fn de_linhas(linhas: &[String]) -> Result<Self, ErroConjunto> {
        // Cada linha é aparada (tira `\r` do fim de CRLF e espaços das pontas) antes de ler.
        let mut uteis = linhas.iter().map(|l| l.trim()).filter(|l| !l.is_empty());
        let Some(cabecalho) = uteis.next() else {
            return Ok(Self::default());
        };
        let partes: Vec<&str> = cabecalho.split('|').collect();
        let (maior_pos, maior_id): (u32, u32) = match partes.as_slice() {
            ["H", pos, id] => (ler(pos)?, ler(id)?),
            _ => return Err(ErroConjunto::LinhaInvalida),
        };
        let mut conjuntos = Vec::new();
        for linha in uteis {
            conjuntos.push(ConjuntoModelado::de_linha(linha)?);
        }
        conjuntos.sort_by_key(|c| c.id);
        for par in conjuntos.windows(2) {
            if let [a, b] = par
                && a.id == b.id
            {
                return Err(ErroConjunto::IdRepetido(a.id));
            }
        }
        // Dois conjuntos com o mesmo N têm de ser a mesma posição (revisão M4): senão o `compor`
        // fundiria formatos diferentes numa só posição. Desenho anterior à Parte 8A tem, no mesmo N,
        // cotas em décimos vizinhos: ver [`ChaveModelado::divide_o_n_com`]. Cada N guarda só as chaves
        // distintas (uma, quase sempre), e a nova é conferida contra todas.
        let mut chaves: BTreeMap<u32, Vec<ChaveModelado>> = BTreeMap::new();
        for c in &conjuntos {
            let chave = c.chave();
            let grupo = chaves.entry(c.pos).or_default();
            if grupo.contains(&chave) {
                continue;
            }
            if !grupo.iter().all(|k| k.divide_o_n_com(&chave)) {
                return Err(ErroConjunto::LinhaInvalida);
            }
            grupo.push(chave);
        }
        let maior_pos = conjuntos.iter().map(|c| c.pos).fold(maior_pos, u32::max);
        let maior_id = conjuntos.iter().map(|c| c.id).fold(maior_id, u32::max);
        Ok(Self {
            conjuntos,
            maior_pos,
            maior_id,
        })
    }
}

/// Vetor 3D a partir do vetor de três números.
fn vetor(a: [f64; 3]) -> Vetor3 {
    let [x, y, z] = a;
    Vetor3::novo(x, y, z)
}

/// `a·p + b·q`, componente a componente.
fn combina(a: f64, p: [f64; 3], b: f64, q: [f64; 3]) -> [f64; 3] {
    let [p0, p1, p2] = p;
    let [q0, q1, q2] = q;
    [a * p0 + b * q0, a * p1 + b * q1, a * p2 + b * q2]
}

/// Soma de dois vetores de três números.
fn soma(p: [f64; 3], q: [f64; 3]) -> [f64; 3] {
    let [p0, p1, p2] = p;
    let [q0, q1, q2] = q;
    [p0 + q0, p1 + q1, p2 + q2]
}

/// Vetor de três números multiplicado por `k`.
fn escala(k: f64, p: [f64; 3]) -> [f64; 3] {
    let [p0, p1, p2] = p;
    [k * p0, k * p1, k * p2]
}

/// Gancho, se houver, com desvio e ponta finitos.
fn gancho_finito(g: Option<Gancho>) -> bool {
    g.is_none_or(|g| g.desvio_rad.is_finite() && g.ponta_cm.is_finite())
}

/// Ângulo de 90° em centésimos de grau (9000), a régua exata do nome do formato (regra D1).
const NOVENTA_GRAUS_CENTESIMOS: u64 = 9000;

/// Valores inteiros de uma receita: a base comum do nome do formato e da chave (regra D1), para que
/// os dois nunca discordem. Cotas e pontas dos ganchos em décimos de mm; desvios e ângulos dos
/// ganchos em centésimos de grau, já multiplicados pelo `sinal` dado.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Inteiros {
    cotas: Vec<i64>,
    desvios: Vec<i64>,
    gancho_inicio: Option<(i64, i64)>,
    gancho_fim: Option<(i64, i64)>,
}

impl Inteiros {
    /// Valores inteiros da receita, com o `sinal` (+1 ou −1) aplicado aos ângulos.
    fn de(r: &Receita, sinal: f64) -> Self {
        Self {
            cotas: r.cotas_cm.iter().map(|c| decimos_mm(*c)).collect(),
            desvios: r
                .desvios_rad
                .iter()
                .map(|d| centesimos_grau(sinal * d))
                .collect(),
            gancho_inicio: r.gancho_inicio.map(|g| {
                (
                    centesimos_grau(sinal * g.desvio_rad),
                    decimos_mm(g.ponta_cm),
                )
            }),
            gancho_fim: r.gancho_fim.map(|g| {
                (
                    centesimos_grau(sinal * g.desvio_rad),
                    decimos_mm(g.ponta_cm),
                )
            }),
        }
    }
}

/// Sinal da chave: −1 quando o primeiro desvio de [gancho de início, cantos, gancho de fim] é
/// negativo (então os ângulos da chave são espelhados e ganchos espelhados viram a mesma posição).
fn sinal_da_chave(r: &Receita) -> f64 {
    let primeiro = r
        .gancho_inicio
        .map(|g| g.desvio_rad)
        .or_else(|| r.desvios_rad.first().copied())
        .or_else(|| r.gancho_fim.map(|g| g.desvio_rad));
    if primeiro.is_some_and(|d| d < 0.0) {
        -1.0
    } else {
        1.0
    }
}

/// `true` se há `n` desvios, todos de 90° (módulo de 9000 centésimos de grau) e de mesmo sinal.
fn cantos_retos(desvios: &[i64], n: usize) -> bool {
    let mesmo_sinal = desvios
        .first()
        .is_some_and(|p| desvios.iter().all(|d| d.signum() == p.signum()));
    desvios.len() == n
        && desvios
            .iter()
            .all(|d| d.unsigned_abs() == NOVENTA_GRAUS_CENTESIMOS)
        && (n == 1 || mesmo_sinal)
}

/// Estribo: quatro cotas, três desvios de 90° de mesmo sinal, gancho nas duas pontas e as cotas
/// opostas iguais (`cotas[2] = cotas[0]` e `cotas[3] = cotas[1]` em décimos de mm).
fn estribo_ok(i: &Inteiros) -> bool {
    if i.gancho_inicio.is_none() || i.gancho_fim.is_none() {
        return false;
    }
    let fechado = match i.cotas.as_slice() {
        [a0, b0, a1, b1] => a0 == a1 && b0 == b1,
        _ => false,
    };
    fechado && cantos_retos(&i.desvios, 3)
}

/// Cota em cm arredondada ao inteiro mais próximo.
fn arredonda_cm(cm: f64) -> i32 {
    cm.round() as i32
}

/// Letra da cota de índice `i`, a partir de `A`.
fn letra(i: usize) -> char {
    let deslocado = u32::try_from(i).unwrap_or(0);
    char::from_u32(u32::from('A') + deslocado).unwrap_or('?')
}

/// Cota em décimos de milímetro (1 cm = 100 décimos), com a folga `tol::EMPATE_DECIMO_MM` somada antes
/// do arredondamento: o meio décimo com ruído de ponto flutuante sobe sempre (36,625 cm vira 3663, e
/// 36,62499999 também). Vale para cotas e pontas de ganchos.
fn decimos_mm(cm: f64) -> i64 {
    (cm * 100.0 + tol::EMPATE_DECIMO_MM).round() as i64
}

/// Ângulo em centésimos de grau.
fn centesimos_grau(rad: f64) -> i64 {
    (rad.to_degrees() * 100.0).round() as i64
}

/// Lista de números separada por `;`, com a precisão de ida e volta do `Display` do Rust.
fn junta(valores: &[f64]) -> String {
    valores
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(";")
}

/// Texto de um gancho: `-` quando não há, senão `desvio;ponta`.
fn texto_gancho(g: Option<Gancho>) -> String {
    match g {
        None => "-".to_owned(),
        Some(g) => format!("{};{}", g.desvio_rad, g.ponta_cm),
    }
}

/// Lê um campo com `FromStr`; erro vira `LinhaInvalida`.
fn ler<T: FromStr>(texto: &str) -> Result<T, ErroConjunto> {
    texto.parse::<T>().map_err(|_| ErroConjunto::LinhaInvalida)
}

/// Lê números separados por `;`.
fn numeros(texto: &str) -> Result<Vec<f64>, ErroConjunto> {
    texto.split(';').map(ler::<f64>).collect()
}

/// Lê três números separados por `;`.
fn ler_vetor3(texto: &str) -> Result<[f64; 3], ErroConjunto> {
    let valores = numeros(texto)?;
    match valores.as_slice() {
        [x, y, z] => Ok([*x, *y, *z]),
        _ => Err(ErroConjunto::LinhaInvalida),
    }
}

/// Lê um gancho: `-` ou `desvio;ponta`.
fn ler_gancho(texto: &str) -> Result<Option<Gancho>, ErroConjunto> {
    if texto == "-" {
        return Ok(None);
    }
    let valores = numeros(texto)?;
    match valores.as_slice() {
        [desvio, ponta] => Ok(Some(Gancho {
            desvio_rad: *desvio,
            ponta_cm: *ponta,
        })),
        _ => Err(ErroConjunto::LinhaInvalida),
    }
}

/// Lê o aço pelo nome exato.
fn ler_aco(texto: &str) -> Result<Aco, ErroConjunto> {
    match texto {
        "CA-50" => Ok(Aco::CA50),
        "CA-60" => Ok(Aco::CA60),
        _ => Err(ErroConjunto::LinhaInvalida),
    }
}

/// Lê o uso: `B` (barra) ou `E` (estribo).
fn ler_uso(texto: &str) -> Result<UsoDobra, ErroConjunto> {
    match texto {
        "B" => Ok(UsoDobra::Barra),
        "E" => Ok(UsoDobra::Estribo),
        _ => Err(ErroConjunto::LinhaInvalida),
    }
}

#[cfg(test)]
mod testes {
    use std::f64::consts::{FRAC_PI_2, PI};

    use civil_base::{Ponto2, Vetor2};

    use super::*;
    use crate::encosto::{PedidoEncosto, Ponta, encostar};

    /// Tolerância dos números do protótipo (1e-6 m, como no briefing).
    const TOL: f64 = 1e-6;

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() <= TOL
    }

    /// Tolerância da faixa do referencial (±1e-9, como no briefing).
    fn perto_fino_ponto(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= 1e-9)
    }

    fn perto_ponto(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b.iter()).all(|(x, y)| perto(*x, *y))
    }

    /// Conjunto mínimo para testes de chave e de texto (a pose não entra na chave).
    fn modelo(receita: Receita, bitola: Bitola, uso: UsoDobra) -> ConjuntoModelado {
        ConjuntoModelado {
            id: 1,
            pos: 1,
            aco: Aco::CA50,
            bitola,
            uso,
            receita,
            origem_m: [0.0, 0.0, 0.0],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao::unica(),
            cobrimento_cm: 0.0,
        }
    }

    /// U de 56 × 20 × 56 com os desvios dados (nos dois cantos).
    fn receita_u(desvio: f64) -> Receita {
        Receita {
            desvios_rad: vec![desvio, desvio],
            ..Receita::u(56.0, 20.0, 56.0)
        }
    }

    /// Dados de um U de Ø12,5 CA-50, uso barra, origem do protótipo C1.
    fn novo_u(desvio: f64, n: u32) -> NovoConjunto {
        NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            uso: UsoDobra::Barra,
            receita: receita_u(desvio),
            origem_m: [650003.39, 7000000.05625, 102.5],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao {
                inicio_cm: 5.625,
                passo_cm: 14.4375,
                n,
            },
            cobrimento_cm: 5.0,
        }
    }

    /// Reta de 250 cm, Ø12,5 CA-50, uma barra.
    fn novo_reta(n: u32) -> NovoConjunto {
        NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            uso: UsoDobra::Barra,
            receita: Receita::reta(250.0),
            origem_m: [650000.0, 7000000.0, 102.5],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao {
                inicio_cm: 0.0,
                passo_cm: 0.0,
                n,
            },
            cobrimento_cm: 0.0,
        }
    }

    /// Estribo 34 × 54, Ø10 CA-50, ganchos de 135° com ponta de 5 cm.
    fn novo_estribo(origem: [f64; 3], n: u32) -> NovoConjunto {
        NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D10,
            uso: UsoDobra::Estribo,
            receita: Receita::estribo(
                34.0,
                54.0,
                Gancho {
                    desvio_rad: 0.75 * PI,
                    ponta_cm: 5.0,
                },
            ),
            origem_m: origem,
            eixo_x: [0.0, 1.0, 0.0],
            eixo_y: [0.0, 0.0, 1.0],
            distribuicao: Distribuicao {
                inicio_cm: 3.5,
                passo_cm: 243.0 / 11.0,
                n,
            },
            cobrimento_cm: 3.0,
        }
    }

    fn posicao(pos: u32) -> PosicaoLista {
        PosicaoLista {
            pos,
            aco: Aco::CA50,
            bitola: Bitola::D10,
            quantidade: 1,
            c_unt_cm: 100,
            formato: "00".to_owned(),
            parametros_cm: vec![('A', 100)],
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: Vec::new(),
            conjuntos: Vec::new(),
        }
    }

    fn lista_com(posicoes: &[u32]) -> ListaDeFerros {
        ListaDeFerros {
            posicoes: posicoes.iter().map(|p| posicao(*p)).collect(),
            avisos: Vec::new(),
        }
    }

    /// Troca o campo `idx` (0 = `J`) de uma linha `J|…`.
    fn trocar(linha: &str, idx: usize, novo: &str) -> String {
        let mut campos: Vec<String> = linha.split('|').map(str::to_owned).collect();
        if let Some(c) = campos.get_mut(idx) {
            *c = novo.to_owned();
        }
        campos.join("|")
    }

    #[test]
    fn c1_u_de_12_5_confere_com_o_prototipo() {
        let c = ConjuntoModelado {
            id: 1,
            pos: 3,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            uso: UsoDobra::Barra,
            receita: Receita::u(56.0, 20.0, 56.0),
            origem_m: [650003.39, 7000000.05625, 102.5],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao {
                inicio_cm: 5.625,
                passo_cm: 14.4375,
                n: 21,
            },
            cobrimento_cm: 5.0,
        };
        assert_eq!(c.validar(), Ok(()));
        let barras = c.eixos_m(PI / 18.0).expect("eixos de C1");
        assert_eq!(barras.len(), 21);
        assert!(barras.iter().all(|b| b.len() == 22));
        let b0 = barras.first().expect("barra 0");
        let b20 = barras.last().expect("barra 20");
        assert!(perto_ponto(
            *b0.first().expect("1º ponto"),
            [650003.39, 7000000.05625, 102.55625]
        ));
        assert!(perto_ponto(
            *b0.last().expect("último ponto"),
            [650003.39, 7000000.24375, 102.55625]
        ));
        assert!(perto(b20.first().expect("1º ponto")[2], 105.44375));
        assert!(perto(b20.last().expect("último ponto")[2], 105.44375));
        // Valor medido 126,280972450961727 cm. Conta: retos 51,625 + 11,25 + 51,625 = 114,5 cm,
        // mais dois cantos de 90° com raio de eixo 3,75 cm: 2 · (π/2) · 3,75 = 3,75·π cm.
        let comprimento = c.eixo().expect("eixo").comprimento_cm;
        assert!(perto(comprimento, 126.28097245096173));
        assert_eq!(c.c_unt_cm(), Ok(126));
        assert_eq!(c.formato(), "U");
    }

    #[test]
    fn c2_estribo_confere_com_o_prototipo() {
        let c = modelo(
            Receita::estribo(
                34.0,
                54.0,
                Gancho {
                    desvio_rad: 0.75 * PI,
                    ponta_cm: 5.0,
                },
            ),
            Bitola::D10,
            UsoDobra::Estribo,
        );
        let c = ConjuntoModelado {
            origem_m: [10.0, 20.03, 5.035],
            eixo_x: [0.0, 1.0, 0.0],
            eixo_y: [0.0, 0.0, 1.0],
            distribuicao: Distribuicao {
                inicio_cm: 3.5,
                passo_cm: 243.0 / 11.0,
                n: 12,
            },
            cobrimento_cm: 3.0,
            ..c
        };
        assert_eq!(c.validar(), Ok(()));
        let barras = c.eixos_m(PI / 18.0).expect("eixos de C2");
        assert_eq!(barras.len(), 12);
        assert!(barras.iter().all(|b| b.len() == 62));
        let b0 = barras.first().expect("barra 0");
        let b11 = barras.last().expect("barra 11");
        // Valores medidos com todas as casas. Contas, em relação à origem (10; 20,03; 5,035):
        // 1º ponto, y = 0,01·(2,5 + 1,5√2) e z = 0,01·(2 + 3,5√2); último, y = 0,01·(2,5 + 3,5√2)
        // e z = 0,01·(2 + 1,5√2). Conferido: as diferenças batem com as medidas até 1e-15.
        assert!(perto_ponto(
            *b0.first().expect("1º ponto"),
            [10.035, 20.076_213_203_435_596, 5.104_497_474_683_058]
        ));
        assert!(perto_ponto(
            *b0.last().expect("último ponto"),
            [10.035, 20.10449747468306, 5.076213203435596]
        ));
        assert!(perto(b11.first().expect("1º ponto")[0], 12.465));
        assert!(perto(b11.last().expect("último ponto")[0], 12.465));
        // Valor medido 184,849555921538752 cm. Conta: retos 156 cm, mais 3 cantos de 90° (raio 2 cm:
        // 3π), mais 2 ganchos de 135° (raio 2 cm, 3π/4 cada: 3π), mais 2 pontas de 5 cm: 156 + 6π + 10.
        assert!(perto(
            c.eixo().expect("eixo").comprimento_cm,
            184.84955592153875
        ));
        assert_eq!(c.c_unt_cm(), Ok(185));
        assert_eq!(c.formato(), "Estribo");
        assert_eq!(c.parametros_cm(), vec![('A', 34), ('B', 54), ('C', 5)]);
    }

    #[test]
    fn referencial_do_caso_e09_da_3a1() {
        // Encosto E09 da 3A1: U na ponta direita da parede 400 × 30, pernas 56, cobrimento 5, Ø12,5.
        let parede = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(400.0, 0.0),
            Ponto2::novo(400.0, 30.0),
            Ponto2::novo(0.0, 30.0),
        ];
        let pedido = crate::encosto::PedidoEncosto {
            primeiro: 0,
            n_lados: 3,
            inverter: false,
            cobrimento_cm: 5.0,
            diametro_cm: 1.25,
            raio_eixo_cm: 3.75,
            ponta_inicio: crate::encosto::Ponta::Cota(56.0),
            ponta_fim: crate::encosto::Ponta::Cota(56.0),
            gancho_inicio: None,
            gancho_fim: None,
        };
        let enc = crate::encosto::encostar(&parede, &pedido).expect("E09");
        let (origem, ex, ey) = referencial_do_encosto(
            &enc,
            [650000.0, 7000000.0, 102.5],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        );
        assert!(perto_fino_ponto(origem, [650003.39, 7000000.05625, 102.5]));
        assert!(perto_fino_ponto(ex, [1.0, 0.0, 0.0]));
        assert!(perto_fino_ponto(ey, [0.0, 1.0, 0.0]));
    }

    #[test]
    fn referencial_com_direcao_inclinada_e_plano_girado() {
        // Só origem e direção importam: G = (10; 20) cm, d = (0,6; 0,8).
        let enc = Encosto {
            receita: Receita::reta(1.0),
            origem: Ponto2::novo(10.0, 20.0),
            direcao: Vetor2::novo(0.6, 0.8),
            dentro_a_esquerda: true,
        };
        let (origem, ex, ey) =
            referencial_do_encosto(&enc, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        assert!(perto_fino_ponto(origem, [0.1, 0.2, 0.0]));
        assert!(perto_fino_ponto(ex, [0.6, 0.8, 0.0]));
        assert!(perto_fino_ponto(ey, [-0.8, 0.6, 0.0]));
        // Plano girado: u = (0;1;0), v = (0;0;1), origem 3D (5; 5; 5).
        let (origem2, ex2, ey2) =
            referencial_do_encosto(&enc, [5.0, 5.0, 5.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        assert!(perto_fino_ponto(origem2, [5.0, 5.1, 5.2]));
        assert!(perto_fino_ponto(ex2, [0.0, 0.6, 0.8]));
        assert!(perto_fino_ponto(ey2, [0.0, -0.8, 0.6]));
    }

    #[test]
    fn formato_e_parametros_por_contagem_de_cotas() {
        let reta = modelo(Receita::reta(250.0), Bitola::D10, UsoDobra::Barra);
        assert_eq!(reta.formato(), "Reta");
        assert_eq!(reta.parametros_cm(), vec![('A', 250)]);

        let l = modelo(Receita::l(100.0, 20.0), Bitola::D10, UsoDobra::Barra);
        assert_eq!(l.formato(), "L");
        assert_eq!(l.parametros_cm(), vec![('A', 100), ('B', 20)]);

        let u = modelo(Receita::u(56.0, 20.0, 56.0), Bitola::D10, UsoDobra::Barra);
        assert_eq!(u.formato(), "U");
        assert_eq!(u.parametros_cm(), vec![('A', 56), ('B', 20), ('C', 56)]);

        let livre = modelo(
            Receita {
                cotas_cm: vec![30.0, 40.0, 50.0, 60.0],
                desvios_rad: vec![FRAC_PI_2, FRAC_PI_2, FRAC_PI_2],
                gancho_inicio: None,
                gancho_fim: None,
            },
            Bitola::D10,
            UsoDobra::Barra,
        );
        assert_eq!(livre.formato(), "Livre");
        assert_eq!(
            livre.parametros_cm(),
            vec![('A', 30), ('B', 40), ('C', 50), ('D', 60)]
        );
    }

    #[test]
    fn formato_quatro_cotas_com_um_gancho_ou_desvios_mistos_e_livre() {
        let gancho = Some(Gancho {
            desvio_rad: 0.75 * PI,
            ponta_cm: 5.0,
        });
        let so_um_gancho = modelo(
            Receita {
                cotas_cm: vec![34.0, 54.0, 34.0, 54.0],
                desvios_rad: vec![FRAC_PI_2, FRAC_PI_2, FRAC_PI_2],
                gancho_inicio: gancho,
                gancho_fim: None,
            },
            Bitola::D10,
            UsoDobra::Estribo,
        );
        assert_eq!(so_um_gancho.formato(), "Livre");
        let mistos = modelo(
            Receita {
                cotas_cm: vec![34.0, 54.0, 34.0, 54.0],
                desvios_rad: vec![FRAC_PI_2, -FRAC_PI_2, FRAC_PI_2],
                gancho_inicio: gancho,
                gancho_fim: gancho,
            },
            Bitola::D10,
            UsoDobra::Estribo,
        );
        assert_eq!(mistos.formato(), "Livre");
    }

    #[test]
    fn parametros_arredondam_ao_cm_mais_proximo() {
        let c = modelo(Receita::l(56.4, 56.6), Bitola::D10, UsoDobra::Barra);
        assert_eq!(c.parametros_cm(), vec![('A', 56), ('B', 57)]);
    }

    #[test]
    fn chave_ignora_o_sinal_dos_desvios_em_u() {
        let mais = modelo(receita_u(FRAC_PI_2), Bitola::D12_5, UsoDobra::Barra);
        let menos = modelo(receita_u(-FRAC_PI_2), Bitola::D12_5, UsoDobra::Barra);
        assert_eq!(mais.chave(), menos.chave());
    }

    #[test]
    fn chave_distingue_ordem_de_lados_bitola_uso_e_cotas() {
        let l1 = modelo(Receita::l(100.0, 20.0), Bitola::D10, UsoDobra::Barra);
        let l2 = modelo(Receita::l(20.0, 100.0), Bitola::D10, UsoDobra::Barra);
        assert_ne!(l1.chave(), l2.chave());

        let d10 = modelo(Receita::l(100.0, 20.0), Bitola::D10, UsoDobra::Barra);
        let d125 = modelo(Receita::l(100.0, 20.0), Bitola::D12_5, UsoDobra::Barra);
        assert_ne!(d10.chave(), d125.chave());

        let barra = modelo(Receita::reta(250.0), Bitola::D10, UsoDobra::Barra);
        let estribo = modelo(Receita::reta(250.0), Bitola::D10, UsoDobra::Estribo);
        assert_ne!(barra.chave(), estribo.chave());

        let cota56 = modelo(Receita::reta(56.0), Bitola::D10, UsoDobra::Barra);
        let cota5602 = modelo(Receita::reta(56.02), Bitola::D10, UsoDobra::Barra);
        assert_ne!(cota56.chave(), cota5602.chave());
    }

    #[test]
    fn chave_arredonda_cotas_em_decimos_de_mm() {
        let cota56 = modelo(Receita::reta(56.0), Bitola::D10, UsoDobra::Barra);
        let cota56004 = modelo(Receita::reta(56.004), Bitola::D10, UsoDobra::Barra);
        assert_eq!(cota56.chave(), cota56004.chave());
        let cota56006 = modelo(Receita::reta(56.006), Bitola::D10, UsoDobra::Barra);
        assert_ne!(cota56.chave(), cota56006.chave());
    }

    #[test]
    fn l_pela_linha_e_l_do_encostar_tem_a_mesma_chave_e_o_mesmo_n() {
        // Parte 8A: o eixo de um L encostado (cantos (3,4), (36,4), (36,57) no pilar 40 × 60) dado pela
        // linha do eixo sai com a mesma receita, a mesma chave e o mesmo N.
        let contorno = vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(40.0, 0.0),
            Ponto2::novo(40.0, 60.0),
            Ponto2::novo(0.0, 60.0),
        ];
        let pedido = PedidoEncosto {
            primeiro: 0,
            n_lados: 2,
            inverter: false,
            cobrimento_cm: 3.0,
            diametro_cm: 2.0,
            raio_eixo_cm: 9.0,
            ponta_inicio: Ponta::Cobrimento,
            ponta_fim: Ponta::Cobrimento,
            gancho_inicio: None,
            gancho_fim: None,
        };
        let enc = encostar(&contorno, &pedido).expect("encostar");
        let linha = [
            Ponto2::novo(3.0, 4.0),
            Ponto2::novo(36.0, 4.0),
            Ponto2::novo(36.0, 57.0),
        ];
        let pela = crate::encosto::pela_linha(&linha, 9.0, 2.0).expect("pela linha");
        let a = modelo(enc.receita.clone(), Bitola::D12_5, UsoDobra::Barra);
        let b = modelo(pela.receita.clone(), Bitola::D12_5, UsoDobra::Barra);
        assert_eq!(a.chave(), b.chave());
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        let novo_a = NovoConjunto {
            receita: enc.receita.clone(),
            ..novo_u(FRAC_PI_2, 1)
        };
        let novo_b = NovoConjunto {
            receita: pela.receita.clone(),
            ..novo_u(FRAC_PI_2, 1)
        };
        let (_, na) = reg.inserir(&vazia, novo_a).expect("L do encostar");
        let (_, nb) = reg.inserir(&vazia, novo_b).expect("L pela linha");
        assert_eq!(na, nb);
    }

    #[test]
    fn decimos_com_folga_sobem_o_meio_decimo_com_ruido() {
        // Parte 8A: 36,625 é o meio de um décimo; o ruído de ponto flutuante não pode mudar o décimo.
        assert_eq!(decimos_mm(36.62), 3662);
        assert_eq!(decimos_mm(36.63), 3663);
        assert_eq!(decimos_mm(36.625), 3663);
        assert_eq!(decimos_mm(36.625 - 1e-12), 3663);
        assert_eq!(decimos_mm(36.625 + 1e-12), 3663);
        assert_eq!(decimos_mm(36.625 - 5e-7), 3663);
        // A mais de 1e-5 cm do meio já não é ruído: fica no décimo de baixo.
        assert_eq!(decimos_mm(36.625 - 2e-5), 3662);
    }

    #[test]
    fn u_no_meio_de_decimo_tem_o_mesmo_n_com_ruido() {
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        let base = NovoConjunto {
            receita: Receita::u(36.625, 72.25, 36.625),
            ..novo_u(FRAC_PI_2, 1)
        };
        let (_, n0) = reg.inserir(&vazia, base).expect("U exato");
        for ruido in [-1e-12, 1e-12, -5e-7] {
            let novo = NovoConjunto {
                receita: Receita::u(36.625 + ruido, 72.25, 36.625 + ruido),
                ..novo_u(FRAC_PI_2, 1)
            };
            let (_, n) = reg.inserir(&vazia, novo).expect("U com ruído");
            assert_eq!(n, n0, "ruído {ruido}");
        }
        // A cota do meio com ruído também casa.
        let meio = NovoConjunto {
            receita: Receita::u(36.625 - 1e-12, 72.25 + 1e-12, 36.625),
            ..novo_u(FRAC_PI_2, 1)
        };
        let (_, n) = reg.inserir(&vazia, meio).expect("U com ruído no meio");
        assert_eq!(n, n0);
    }

    #[test]
    fn cotas_36_62_e_36_63_ganham_n_diferentes() {
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        let (_, a) = reg.inserir(&vazia, reta(36.62, 1)).expect("36,62");
        let (_, b) = reg.inserir(&vazia, reta(36.63, 1)).expect("36,63");
        assert_ne!(a, b);
    }

    #[test]
    fn registro_antigo_com_36_62_e_36_62499999_no_mesmo_n_abre() {
        // Desenho antigo: as duas cotas tinham a mesma chave (3662) e o mesmo N. Com a folga são 3662 e
        // 3663, décimos vizinhos: abre, e o compor sai com 1 posição.
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&vazia, reta(36.62, 1)).expect("36,62");
        let segundo = modelado_com_pos(2, 1, reta(36.62499999, 1));
        reg.conjuntos.push(segundo);
        reg.maior_id = 2;
        let linhas = reg.para_linhas();
        let lido = RegistroConjuntos::de_linhas(&linhas).expect("abre");
        assert_eq!(lido.conjuntos.len(), 2);
        let composta = lido.compor(&vazia, PI / 18.0).expect("composição");
        assert_eq!(composta.posicoes.len(), 1);
    }

    #[test]
    fn registro_com_36_625_e_36_625_menos_1e_12_no_mesmo_n_abre() {
        // Com a folga as duas são 3663: o N que a regra nova dá na inserção se lê de volta.
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&vazia, reta(36.625, 1)).expect("36,625");
        reg.conjuntos
            .push(modelado_com_pos(2, 1, reta(36.625 - 1e-12, 1)));
        reg.maior_id = 2;
        let lido = RegistroConjuntos::de_linhas(&reg.para_linhas()).expect("abre");
        assert_eq!(lido.conjuntos.len(), 2);
    }

    #[test]
    fn registro_antigo_com_decimos_vizinhos_segue_legivel_depois_de_inserir_trocar_e_apagar() {
        // Desenho antigo com 36,62 (id 1) e 36,62499999 (id 2) no N 1. Lançar 36,625 leva o N 1 (chave da
        // id 2): o N fica com três cotas, e 36,62 × 36,625 diferem pela regra nova e pela antiga. O desenho
        // tem de reabrir, também depois de apagar a do meio.
        let vazia = ListaDeFerros::default();
        let antigo = || {
            let mut reg = RegistroConjuntos::default();
            reg.inserir(&vazia, reta(36.62, 1)).expect("36,62");
            reg.conjuntos
                .push(modelado_com_pos(2, 1, reta(36.62499999, 1)));
            reg.maior_id = 2;
            RegistroConjuntos::de_linhas(&reg.para_linhas()).expect("desenho antigo")
        };
        let reabre = |reg: &RegistroConjuntos| {
            let lido = RegistroConjuntos::de_linhas(&reg.para_linhas()).expect("reabre");
            assert_eq!(&lido, reg);
            let composta = lido.compor(&vazia, PI / 18.0).expect("composição");
            assert_eq!(composta.posicoes.len(), 1);
        };
        let mut reg = antigo();
        assert_eq!(reg.inserir(&vazia, reta(36.625, 1)), Ok((3, 1)));
        reabre(&reg);
        assert!(reg.remover(2));
        reabre(&reg);
        let mut reg = antigo();
        assert_eq!(reg.substituir(&vazia, 2, reta(36.625, 1)), Ok(1));
        reabre(&reg);
        let mut reg = antigo();
        let trocados = reg.trocar_grupo(&vazia, &[2], vec![reta(36.625, 1)]);
        assert_eq!(trocados, Ok(vec![(3, 1)]));
        reabre(&reg);
    }

    #[test]
    fn mesmo_n_so_aceita_cota_e_ponta_em_decimos_vizinhos() {
        // A folga da leitura é de 1 décimo por cota e por ponta de gancho; o resto tem de ser igual.
        let base = NovoConjunto {
            receita: Receita {
                gancho_inicio: Some(Gancho {
                    desvio_rad: FRAC_PI_2,
                    ponta_cm: 10.0,
                }),
                gancho_fim: Some(Gancho {
                    desvio_rad: FRAC_PI_2,
                    ponta_cm: 10.0,
                }),
                ..Receita::u(40.0, 72.0, 40.0)
            },
            ..novo_u(FRAC_PI_2, 1)
        };
        let abre = |mudar: &dyn Fn(&mut NovoConjunto)| {
            let mut outro = base.clone();
            mudar(&mut outro);
            let reg = RegistroConjuntos {
                conjuntos: vec![
                    modelado_com_pos(1, 1, base.clone()),
                    modelado_com_pos(2, 1, outro),
                ],
                maior_pos: 1,
                maior_id: 2,
            };
            match RegistroConjuntos::de_linhas(&reg.para_linhas()) {
                Ok(_) => true,
                Err(erro) => {
                    assert_eq!(erro, ErroConjunto::LinhaInvalida);
                    false
                }
            }
        };
        let gancho = |desvio_rad: f64, ponta_cm: f64| {
            Some(Gancho {
                desvio_rad,
                ponta_cm,
            })
        };
        assert!(abre(&|_| {}));
        for sinal in [1.0, -1.0] {
            assert!(abre(&|n| n.receita.cotas_cm[2] += sinal * 0.01));
            assert!(!abre(&|n| n.receita.cotas_cm[2] += sinal * 0.02));
            assert!(abre(
                &|n| n.receita.gancho_inicio = gancho(FRAC_PI_2, 10.0 + sinal * 0.01)
            ));
            assert!(!abre(
                &|n| n.receita.gancho_inicio = gancho(FRAC_PI_2, 10.0 + sinal * 0.02)
            ));
            assert!(abre(
                &|n| n.receita.gancho_fim = gancho(FRAC_PI_2, 10.0 + sinal * 0.01)
            ));
            assert!(!abre(
                &|n| n.receita.gancho_fim = gancho(FRAC_PI_2, 10.0 + sinal * 0.02)
            ));
        }
        assert!(!abre(&|n| n.receita.gancho_fim = None));
        assert!(!abre(&|n| n.receita.gancho_inicio = gancho(PI, 10.0)));
        assert!(!abre(&|n| n.receita.gancho_fim = gancho(PI, 10.0)));
        assert!(!abre(&|n| n.receita.desvios_rad[1] = FRAC_PI_2 + 1e-3));
        assert!(!abre(&|n| n.aco = Aco::CA60));
        assert!(!abre(&|n| n.bitola = Bitola::D10));
        assert!(!abre(&|n| n.uso = UsoDobra::Estribo));
        assert!(!abre(&|n| {
            n.receita.cotas_cm.pop();
            n.receita.desvios_rad.pop();
        }));
    }

    #[test]
    fn registro_com_36_62_e_36_70_no_mesmo_n_e_linha_invalida() {
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&vazia, reta(36.62, 1)).expect("36,62");
        reg.conjuntos.push(modelado_com_pos(2, 1, reta(36.70, 1)));
        reg.maior_id = 2;
        assert_eq!(
            RegistroConjuntos::de_linhas(&reg.para_linhas()),
            Err(ErroConjunto::LinhaInvalida)
        );
    }

    #[test]
    fn tres_decimos_seguidos_no_mesmo_n_e_linha_invalida_em_qualquer_ordem() {
        // 36,62 e 36,64 não são vizinhos, mesmo com 36,63 entre os dois: a conferência é contra todas as
        // chaves do N, não só contra uma.
        for cotas in [
            [36.62, 36.63, 36.64],
            [36.63, 36.62, 36.64],
            [36.64, 36.62, 36.63],
        ] {
            let mut linhas = vec!["H|1|3".to_owned()];
            for (id, cota) in (1..).zip(cotas) {
                linhas.push(modelado_com_pos(id, 1, reta(cota, 1)).para_linha());
            }
            assert_eq!(
                RegistroConjuntos::de_linhas(&linhas),
                Err(ErroConjunto::LinhaInvalida),
                "{cotas:?}"
            );
            linhas.pop();
            let dois = RegistroConjuntos::de_linhas(&linhas);
            assert_eq!(
                dois.is_ok(),
                (cotas[0] - cotas[1]).abs() < 0.015,
                "{cotas:?}"
            );
        }
    }

    #[test]
    fn registro_antigo_com_dois_n_que_agora_casam_abre_sem_renumerar() {
        // O inverso: 36,625 no N 1 e 36,62499999 no N 2 têm a mesma chave nova (3663). Abrem como estão.
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&vazia, reta(36.625, 1)).expect("36,625");
        reg.conjuntos
            .push(modelado_com_pos(2, 2, reta(36.62499999, 1)));
        reg.maior_id = 2;
        reg.maior_pos = 2;
        let linhas = reg.para_linhas();
        let lido = RegistroConjuntos::de_linhas(&linhas).expect("abre");
        let ns: Vec<u32> = lido.conjuntos.iter().map(|c| c.pos).collect();
        assert_eq!(ns, vec![1, 2]);
        let composta = lido.compor(&vazia, PI / 18.0).expect("composição");
        let posicoes: Vec<u32> = composta.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(posicoes, vec![1, 2]);
    }

    #[test]
    fn numeracao_de_insercao_e_remocao() {
        let lista = lista_com(&[1, 2, 3, 4, 5]);
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&lista, novo_u(FRAC_PI_2, 21)), Ok((1, 6)));
        assert_eq!(reg.piso(), 6);
        // Espelhado: mesma chave, mesmo N.
        let espelho = NovoConjunto {
            receita: Receita {
                desvios_rad: vec![-FRAC_PI_2, -FRAC_PI_2],
                ..Receita::u(56.0, 20.0, 56.0)
            },
            ..novo_u(FRAC_PI_2, 21)
        };
        assert_eq!(reg.inserir(&lista, espelho), Ok((2, 6)));
        let l = NovoConjunto {
            receita: Receita::l(100.0, 20.0),
            ..novo_u(FRAC_PI_2, 1)
        };
        assert_eq!(reg.inserir(&lista, l), Ok((3, 7)));
        assert!(reg.remover(3));
        assert!(!reg.remover(3));
        assert_eq!(reg.inserir(&lista, novo_reta(1)), Ok((4, 8)));
        assert_eq!(reg.maior_pos, 8);
        assert_eq!(reg.maior_id, 4);
    }

    /// Reta de `cota` cm, Ø12,5 CA-50, `n` barras: chave distinta por cota.
    fn reta(cota: f64, n: u32) -> NovoConjunto {
        NovoConjunto {
            receita: Receita::reta(cota),
            ..novo_reta(n)
        }
    }

    #[test]
    fn trocar_grupo_tudo_igual_mantem_os_n() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&lista, reta(250.0, 1)), Ok((1, 3)));
        assert_eq!(reg.inserir(&lista, reta(300.0, 1)), Ok((2, 4)));
        let troca = reg.trocar_grupo(&lista, &[1, 2], vec![reta(250.0, 1), reta(300.0, 1)]);
        assert_eq!(troca, Ok(vec![(3, 3), (4, 4)]));
        assert_eq!(reg.maior_id, 4);
        assert_eq!(reg.maior_pos, 4);
        let ids: Vec<(u32, u32)> = reg.conjuntos.iter().map(|c| (c.id, c.pos)).collect();
        assert_eq!(ids, vec![(3, 3), (4, 4)]);
    }

    #[test]
    fn trocar_grupo_chave_que_muda_pega_o_n_livre() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&lista, reta(250.0, 1)).ok();
        reg.inserir(&lista, reta(300.0, 1)).ok();
        // O antigo 250 (N 3) sai; o 300 fica (N 4). A chave 260 não casa com nenhum: pega o 3.
        assert_eq!(
            reg.trocar_grupo(&lista, &[1], vec![reta(260.0, 1)]),
            Ok(vec![(3, 3)])
        );
    }

    #[test]
    fn trocar_grupo_n_antigo_usado_por_quem_fica_nao_e_livre() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&lista, reta(250.0, 1)).ok(); // id 1, N 3
        reg.inserir(&lista, reta(300.0, 1)).ok(); // id 2, N 4
        // O id 2 passa a ter a chave 250: N 3, o do id 1 (outro conjunto com a chave).
        assert_eq!(reg.substituir(&lista, 2, reta(250.0, 1)), Ok(3));
        // Sai o id 1 (N 3), que o id 2 ainda usa: não é livre. Teto = max(4, 2, 3) + 1 = 5.
        assert_eq!(
            reg.trocar_grupo(&lista, &[1], vec![reta(260.0, 1)]),
            Ok(vec![(3, 5)])
        );
    }

    #[test]
    fn trocar_grupo_mais_chaves_que_livres_sobe_do_maximo() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&lista, reta(250.0, 1)).ok(); // id 1, N 3
        let troca = reg.trocar_grupo(
            &lista,
            &[1],
            vec![reta(260.0, 1), reta(270.0, 1), reta(280.0, 1)],
        );
        // 260 pega o 3 (livre); 270 e 280 não têm livre: teto 3 + 1 = 4, depois 5.
        assert_eq!(troca, Ok(vec![(2, 3), (3, 4), (4, 5)]));
        assert_eq!(reg.maior_id, 4);
        assert_eq!(reg.maior_pos, 5);
    }

    #[test]
    fn trocar_grupo_erro_no_ultimo_novo_nao_muda_nada() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&lista, reta(250.0, 1)).ok();
        let antes = reg.clone();
        let invalido = NovoConjunto {
            distribuicao: Distribuicao {
                inicio_cm: 0.0,
                passo_cm: 0.0,
                n: 0,
            },
            ..reta(260.0, 1)
        };
        let erro = reg.trocar_grupo(&lista, &[1], vec![reta(270.0, 1), invalido]);
        assert_eq!(erro, Err(ErroConjunto::ValorInvalido));
        assert_eq!(reg, antes);
        assert_eq!(
            reg.trocar_grupo(&lista, &[9], vec![]),
            Err(ErroConjunto::Inexistente(9))
        );
        assert_eq!(reg, antes);
    }

    #[test]
    fn trocar_grupo_sem_antigos_e_a_criacao_em_grupo() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&lista, reta(300.0, 1)), Ok((1, 3)));
        // A chave 300 casa com o que fica (N 3); a 260 e a 250 não têm livre: teto 3 + 1, + 2.
        let troca = reg.trocar_grupo(
            &lista,
            &[],
            vec![reta(300.0, 1), reta(260.0, 1), reta(250.0, 1)],
        );
        assert_eq!(troca, Ok(vec![(2, 3), (3, 4), (4, 5)]));
    }

    #[test]
    fn trocar_grupo_chaves_iguais_novas_dividem_um_n() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        assert_eq!(
            reg.trocar_grupo(&lista, &[], vec![reta(250.0, 1), reta(250.0, 1)]),
            Ok(vec![(1, 3), (2, 3)])
        );
        assert_eq!(reg.maior_pos, 3);
    }

    #[test]
    fn trocar_grupo_chave_que_nao_casa_nao_rouba_o_n_de_quem_casa() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&lista, reta(250.0, 1)).ok(); // id 1, N 3
        reg.inserir(&lista, reta(300.0, 1)).ok(); // id 2, N 4
        // A chave 260 vem antes da 250, que casa com o antigo 1 (N 3): o 3 é da 250.
        let troca = reg.trocar_grupo(&lista, &[1], vec![reta(260.0, 1), reta(250.0, 1)]);
        assert_eq!(troca, Ok(vec![(3, 5), (4, 3)]));
    }

    #[test]
    fn trocar_grupo_repetido_em_antigos_conta_uma_vez() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&lista, reta(250.0, 1)).ok();
        let troca = reg.trocar_grupo(&lista, &[1, 1], vec![reta(250.0, 1)]);
        assert_eq!(troca, Ok(vec![(2, 3)]));
        assert_eq!(reg.conjuntos.len(), 1);
    }

    #[test]
    fn trocar_grupo_pega_o_menor_n_livre_primeiro() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        reg.inserir(&lista, reta(250.0, 1)).ok(); // id 1, N 3
        reg.inserir(&lista, reta(300.0, 1)).ok(); // id 2, N 4
        // Os dois saem: os N 3 e 4 ficam livres; a primeira chave nova leva o menor.
        assert_eq!(
            reg.trocar_grupo(&lista, &[1, 2], vec![reta(260.0, 1), reta(270.0, 1)]),
            Ok(vec![(3, 3), (4, 4)])
        );
    }

    #[test]
    fn trocar_grupo_teto_considera_o_maior_n_da_lista() {
        // Sem antigos e sem conjuntos, o teto vem da lista: 7 + 1.
        let lista = lista_com(&[1, 2, 7]);
        let mut reg = RegistroConjuntos::default();
        assert_eq!(
            reg.trocar_grupo(&lista, &[], vec![reta(250.0, 1)]),
            Ok(vec![(1, 8)])
        );
    }

    /// Conjunto modelado de `novo`, com id e N dados (sem passar pelo registro).
    fn modelado_com_pos(id: u32, pos: u32, novo: NovoConjunto) -> ConjuntoModelado {
        ConjuntoModelado {
            id,
            pos,
            aco: novo.aco,
            bitola: novo.bitola,
            uso: novo.uso,
            receita: novo.receita,
            origem_m: novo.origem_m,
            eixo_x: novo.eixo_x,
            eixo_y: novo.eixo_y,
            distribuicao: novo.distribuicao,
            cobrimento_cm: novo.cobrimento_cm,
        }
    }

    #[test]
    fn trocar_grupo_quem_fica_vale_antes_do_antigo_com_a_mesma_chave() {
        // Dois conjuntos com a mesma chave (250 cm) e N diferentes: o id 1 (N 1) sai, o id 2
        // (N 7) fica. O novo de chave 250 pega o N de quem fica, não o do antigo.
        let lista = lista_com(&[1]);
        let mut reg = RegistroConjuntos {
            conjuntos: vec![
                modelado_com_pos(1, 1, reta(250.0, 1)),
                modelado_com_pos(2, 7, reta(250.0, 1)),
            ],
            maior_pos: 7,
            maior_id: 2,
        };
        assert_eq!(
            reg.trocar_grupo(&lista, &[1], vec![reta(250.0, 1)]),
            Ok(vec![(3, 7)])
        );
    }

    #[test]
    fn trocar_grupo_receita_impossivel_da_formato_e_nao_muda_o_registro() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&lista, reta(250.0, 1)), Ok((1, 3)));
        let antes = reg.clone();
        // Perna de 0,5 cm não comporta a dobra de Ø12,5: o segundo novo falha e nada muda.
        let ruim = NovoConjunto {
            receita: Receita::l(0.5, 100.0),
            ..novo_reta(1)
        };
        let troca = reg.trocar_grupo(&lista, &[1], vec![reta(260.0, 1), ruim]);
        assert!(matches!(troca, Err(ErroConjunto::Formato(_))), "{troca:?}");
        assert_eq!(reg, antes);
    }

    #[test]
    fn numeracao_com_registro_e_lista_vazios() {
        let mut reg = RegistroConjuntos::default();
        assert_eq!(
            reg.inserir(&ListaDeFerros::default(), novo_u(FRAC_PI_2, 1)),
            Ok((1, 1))
        );
    }

    #[test]
    fn compor_junta_posicoes_e_conjuntos_em_ordem() {
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&lista, novo_u(FRAC_PI_2, 21)), Ok((1, 3)));
        assert_eq!(reg.inserir(&lista, novo_u(FRAC_PI_2, 5)), Ok((2, 3)));
        assert_eq!(reg.inserir(&lista, novo_reta(1)), Ok((3, 4)));
        let composta = reg.compor(&lista, PI / 18.0).expect("composição");
        let posicoes: Vec<u32> = composta.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(posicoes, vec![1, 2, 3, 4]);
        let n3 = composta.posicoes.get(2).expect("N3");
        assert_eq!(n3.quantidade, 26);
        assert_eq!(n3.conjuntos, vec![21, 5]);
        assert_eq!(n3.eixos.len(), 26);
        assert_eq!(n3.formato, "U");
        assert_eq!(n3.c_unt_cm, 126);
        assert_eq!(lista.posicoes.len(), 2);
    }

    #[test]
    fn compor_com_n_repetido_da_erro() {
        let mut reg = RegistroConjuntos::default();
        assert_eq!(
            reg.inserir(&lista_com(&[1, 2]), novo_u(FRAC_PI_2, 1)),
            Ok((1, 3))
        );
        assert_eq!(
            reg.compor(&lista_com(&[1, 2, 3]), PI / 18.0),
            Err(ErroConjunto::PosicaoRepetida(3))
        );
    }

    #[test]
    fn compor_avisa_barra_de_mais_de_12_m() {
        let mut reg = RegistroConjuntos::default();
        let vazia = ListaDeFerros::default();
        let reta = NovoConjunto {
            receita: Receita::reta(1250.0),
            ..novo_reta(1)
        };
        assert_eq!(reg.inserir(&vazia, reta), Ok((1, 1)));
        let composta = reg.compor(&vazia, PI / 18.0).expect("composição");
        assert_eq!(
            composta.avisos,
            vec!["Barra com comprimento > 12 m (1250 cm)".to_owned()]
        );
    }

    #[test]
    fn compor_nao_avisa_barra_de_exatos_12_m() {
        let mut reg = RegistroConjuntos::default();
        let vazia = ListaDeFerros::default();
        let reta = NovoConjunto {
            receita: Receita::reta(1200.0),
            ..novo_reta(1)
        };
        assert_eq!(reg.inserir(&vazia, reta), Ok((1, 1)));
        let composta = reg.compor(&vazia, PI / 18.0).expect("composição");
        assert!(composta.avisos.is_empty());
    }

    #[test]
    fn linhas_fazem_ida_e_volta_exata() {
        let lista = lista_com(&[5]);
        let mut reg = RegistroConjuntos::default();
        assert!(reg.inserir(&lista, novo_u(FRAC_PI_2, 21)).is_ok());
        let estribo = novo_estribo([0.1 + 0.2, 1.0 / 3.0, 5.035], 12);
        assert!(reg.inserir(&lista, estribo).is_ok());
        let reta = NovoConjunto {
            origem_m: [1.0 / 3.0, 0.1 + 0.2, 0.0],
            ..novo_reta(1)
        };
        assert!(reg.inserir(&lista, reta).is_ok());
        let extra = NovoConjunto {
            receita: Receita::reta(300.0),
            ..novo_reta(1)
        };
        let (id_extra, _) = reg.inserir(&lista, extra).expect("extra");
        assert!(reg.remover(id_extra));
        assert_eq!(reg.conjuntos.len(), 3);
        let linhas = reg.para_linhas();
        assert_eq!(RegistroConjuntos::de_linhas(&linhas), Ok(reg));
    }

    #[test]
    fn linhas_vazias_e_em_branco() {
        assert_eq!(
            RegistroConjuntos::de_linhas(&[]),
            Ok(RegistroConjuntos::default())
        );
        let so_cabecalho = vec!["H|4|2".to_owned(), "   ".to_owned()];
        let lido = RegistroConjuntos::de_linhas(&so_cabecalho).expect("cabeçalho");
        assert_eq!(lido.maior_pos, 4);
        assert_eq!(lido.maior_id, 2);
        assert!(lido.conjuntos.is_empty());
    }

    #[test]
    fn linhas_invalidas_viram_erro() {
        let mut reg = RegistroConjuntos::default();
        assert!(reg.inserir(&lista_com(&[]), novo_u(FRAC_PI_2, 21)).is_ok());
        let linhas = reg.para_linhas();
        let cabecalho = linhas.first().expect("cabeçalho").clone();
        let j = linhas.get(1).expect("linha J").clone();
        let caso = |nova: &str| -> Result<RegistroConjuntos, ErroConjunto> {
            RegistroConjuntos::de_linhas(&[cabecalho.clone(), nova.to_owned()])
        };
        // Campo a menos.
        let sem_ultimo = j
            .rsplit_once('|')
            .map(|(a, _)| a.to_owned())
            .expect("campo");
        assert_eq!(caso(&sem_ultimo), Err(ErroConjunto::LinhaInvalida));
        // Aço fora da lista.
        assert_eq!(
            caso(&trocar(&j, 3, "CA-70")),
            Err(ErroConjunto::LinhaInvalida)
        );
        // Bitola 11 mm não existe.
        assert_eq!(caso(&trocar(&j, 4, "11")), Err(ErroConjunto::LinhaInvalida));
        // Uso desconhecido.
        assert_eq!(caso(&trocar(&j, 5, "X")), Err(ErroConjunto::LinhaInvalida));
        // n = 0.
        assert_eq!(caso(&trocar(&j, 15, "0")), Err(ErroConjunto::LinhaInvalida));
        // eixo_x não unitário.
        assert_eq!(
            caso(&trocar(&j, 11, "2;0;0")),
            Err(ErroConjunto::LinhaInvalida)
        );
        // Primeira linha que não é H.
        assert_eq!(
            RegistroConjuntos::de_linhas(std::slice::from_ref(&j)),
            Err(ErroConjunto::LinhaInvalida)
        );
        // Dois conjuntos com o mesmo id.
        assert_eq!(
            RegistroConjuntos::de_linhas(&[cabecalho.clone(), j.clone(), j.clone()]),
            Err(ErroConjunto::IdRepetido(1))
        );
    }

    #[test]
    fn invalidos_na_insercao() {
        let lista = lista_com(&[]);
        let mut reg = RegistroConjuntos::default();
        let sem_barras = NovoConjunto {
            distribuicao: Distribuicao {
                inicio_cm: 5.625,
                passo_cm: 14.4375,
                n: 0,
            },
            ..novo_u(FRAC_PI_2, 1)
        };
        assert_eq!(
            reg.inserir(&lista, sem_barras),
            Err(ErroConjunto::ValorInvalido)
        );
        let passo_negativo = NovoConjunto {
            distribuicao: Distribuicao {
                inicio_cm: 5.625,
                passo_cm: -1.0,
                n: 2,
            },
            ..novo_u(FRAC_PI_2, 2)
        };
        assert_eq!(
            reg.inserir(&lista, passo_negativo),
            Err(ErroConjunto::ValorInvalido)
        );
        let nao_perpendicular = NovoConjunto {
            eixo_y: [0.6, 0.8, 0.0],
            ..novo_u(FRAC_PI_2, 1)
        };
        assert_eq!(
            reg.inserir(&lista, nao_perpendicular),
            Err(ErroConjunto::ValorInvalido)
        );
        let origem_nan = NovoConjunto {
            origem_m: [f64::NAN, 0.0, 0.0],
            ..novo_u(FRAC_PI_2, 1)
        };
        assert_eq!(
            reg.inserir(&lista, origem_nan),
            Err(ErroConjunto::ValorInvalido)
        );
        let sem_pino = NovoConjunto {
            aco: Aco::CA60,
            uso: UsoDobra::Estribo,
            ..novo_u(FRAC_PI_2, 1)
        };
        assert_eq!(
            reg.inserir(&lista, sem_pino),
            Err(ErroConjunto::Formato(ErroFormato::SemPinoNaNorma))
        );
        assert!(reg.conjuntos.is_empty());
        assert_eq!(reg.maior_id, 0);
    }

    #[test]
    fn eixos_m_recusa_passo_de_arco_invalido() {
        let c = modelo(Receita::u(56.0, 20.0, 56.0), Bitola::D12_5, UsoDobra::Barra);
        assert!(matches!(c.eixos_m(0.0), Err(ErroConjunto::Formato(_))));
    }

    #[test]
    fn invalidos_eixo_de_comprimento_menor_que_um() {
        let mut reg = RegistroConjuntos::default();
        let curto = NovoConjunto {
            eixo_x: [0.5, 0.0, 0.0],
            ..novo_u(FRAC_PI_2, 1)
        };
        assert_eq!(
            reg.inserir(&lista_com(&[]), curto),
            Err(ErroConjunto::ValorInvalido)
        );
    }

    #[test]
    fn c_unt_minimo_de_um_cm() {
        let c = modelo(Receita::reta(0.4), Bitola::D10, UsoDobra::Barra);
        assert_eq!(c.c_unt_cm(), Ok(1));
    }

    #[test]
    fn chave_do_espelho_com_desvios_de_sinais_mistos_e_igual() {
        let cotas = vec![30.0, 40.0, 50.0];
        let direta = modelo(
            Receita {
                cotas_cm: cotas.clone(),
                desvios_rad: vec![FRAC_PI_2, -FRAC_PI_2],
                gancho_inicio: None,
                gancho_fim: None,
            },
            Bitola::D10,
            UsoDobra::Barra,
        );
        let espelho = modelo(
            Receita {
                cotas_cm: cotas,
                desvios_rad: vec![-FRAC_PI_2, FRAC_PI_2],
                gancho_inicio: None,
                gancho_fim: None,
            },
            Bitola::D10,
            UsoDobra::Barra,
        );
        assert_eq!(direta.chave(), espelho.chave());
    }

    #[test]
    fn de_linha_recusa_primeiro_campo_que_nao_e_j() {
        let mut reg = RegistroConjuntos::default();
        assert!(reg.inserir(&lista_com(&[]), novo_u(FRAC_PI_2, 1)).is_ok());
        let linha = reg.para_linhas().get(1).expect("linha J").clone();
        assert!(ConjuntoModelado::de_linha(&linha).is_ok());
        assert_eq!(
            ConjuntoModelado::de_linha(&trocar(&linha, 0, "H")),
            Err(ErroConjunto::LinhaInvalida)
        );
    }

    #[test]
    fn compor_usa_o_conjunto_de_menor_id_do_grupo() {
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        let primeiro = NovoConjunto {
            receita: Receita::reta(56.4995),
            ..novo_reta(1)
        };
        let segundo = NovoConjunto {
            receita: Receita::reta(56.5005),
            ..novo_reta(1)
        };
        assert_eq!(reg.inserir(&vazia, primeiro), Ok((1, 1)));
        assert_eq!(reg.inserir(&vazia, segundo), Ok((2, 1)));
        let composta = reg.compor(&vazia, PI / 18.0).expect("composição");
        let n1 = composta.posicoes.first().expect("N1");
        assert_eq!(n1.parametros_cm, vec![('A', 56)]);
        assert_eq!(n1.c_unt_cm, 56);
        assert_eq!(n1.quantidade, 2);
    }

    #[test]
    fn compor_ordena_por_n_mesmo_com_posicao_da_lista_depois() {
        let mut reg = RegistroConjuntos::default();
        assert_eq!(
            reg.inserir(&lista_com(&[1, 2]), novo_u(FRAC_PI_2, 1)),
            Ok((1, 3))
        );
        let composta = reg
            .compor(&lista_com(&[1, 2, 5]), PI / 18.0)
            .expect("composição");
        let posicoes: Vec<u32> = composta.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(posicoes, vec![1, 2, 3, 5]);
    }

    #[test]
    fn remover_tira_so_o_id_pedido() {
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&vazia, novo_u(FRAC_PI_2, 1)), Ok((1, 1)));
        assert_eq!(reg.inserir(&vazia, novo_reta(1)), Ok((2, 2)));
        assert!(reg.remover(1));
        let ids: Vec<u32> = reg.conjuntos.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![2]);
        assert_eq!(reg.maior_id, 2);
        assert_eq!(reg.maior_pos, 2);
    }

    #[test]
    fn de_linhas_aceita_linhas_fora_de_ordem() {
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&vazia, novo_u(FRAC_PI_2, 1)), Ok((1, 1)));
        assert_eq!(reg.inserir(&vazia, novo_reta(1)), Ok((2, 2)));
        let linhas = reg.para_linhas();
        let trocadas = vec![linhas[0].clone(), linhas[2].clone(), linhas[1].clone()];
        assert_eq!(RegistroConjuntos::de_linhas(&trocadas), Ok(reg));
    }

    /// Gancho de `graus` (em graus, com sinal) e ponta de `ponta_cm`.
    fn gancho_graus(graus: f64, ponta_cm: f64) -> Option<Gancho> {
        Some(Gancho {
            desvio_rad: graus.to_radians(),
            ponta_cm,
        })
    }

    #[test]
    fn formato_livre_para_z_l_com_gancho_reta_com_ganchos_e_trapezio() {
        // Regra de 3A2 (revisão I3): o que não tem a forma exata cai em "Livre", sem detalhe.
        let z = modelo(
            Receita {
                cotas_cm: vec![50.0, 20.0, 50.0],
                desvios_rad: vec![FRAC_PI_2, -FRAC_PI_2],
                gancho_inicio: None,
                gancho_fim: None,
            },
            Bitola::D10,
            UsoDobra::Barra,
        );
        assert_eq!(z.formato(), "Livre");
        assert_eq!(z.parametros_cm(), vec![('A', 50), ('B', 20), ('C', 50)]);

        let l135 = modelo(
            Receita {
                cotas_cm: vec![100.0, 20.0],
                desvios_rad: vec![0.75 * PI],
                gancho_inicio: None,
                gancho_fim: None,
            },
            Bitola::D10,
            UsoDobra::Barra,
        );
        assert_eq!(l135.formato(), "Livre");
        assert_eq!(l135.parametros_cm(), vec![('A', 100), ('B', 20)]);

        let reta_com_ganchos = modelo(
            Receita {
                cotas_cm: vec![390.0],
                desvios_rad: Vec::new(),
                gancho_inicio: gancho_graus(90.0, 10.0),
                gancho_fim: gancho_graus(90.0, 10.0),
            },
            Bitola::D10,
            UsoDobra::Barra,
        );
        assert_eq!(reta_com_ganchos.formato(), "Livre");
        assert_eq!(reta_com_ganchos.parametros_cm(), vec![('A', 390)]);

        let trapezio = modelo(
            Receita {
                cotas_cm: vec![60.0, 97.0, 50.0, 100.0],
                desvios_rad: vec![1.0, 1.2, 0.9],
                gancho_inicio: gancho_graus(90.0, 10.0),
                gancho_fim: gancho_graus(90.0, 10.0),
            },
            Bitola::D10,
            UsoDobra::Estribo,
        );
        assert_eq!(trapezio.formato(), "Livre");
        assert_eq!(
            trapezio.parametros_cm(),
            vec![('A', 60), ('B', 97), ('C', 50), ('D', 100)]
        );
    }

    #[test]
    fn formato_estribo_de_contorno_horario_e_estribo() {
        // Três desvios de −90° e ganchos negativos (revisão S13): é estribo, como o anti-horário.
        let horario = modelo(
            Receita {
                cotas_cm: vec![34.0, 54.0, 34.0, 54.0],
                desvios_rad: vec![-FRAC_PI_2; 3],
                gancho_inicio: gancho_graus(-135.0, 5.0),
                gancho_fim: gancho_graus(-135.0, 5.0),
            },
            Bitola::D10,
            UsoDobra::Estribo,
        );
        assert_eq!(horario.formato(), "Estribo");
        assert_eq!(
            horario.parametros_cm(),
            vec![('A', 34), ('B', 54), ('C', 5)]
        );
    }

    #[test]
    fn formato_estribo_com_cotas_opostas_diferentes_e_livre() {
        let aberto = modelo(
            Receita {
                cotas_cm: vec![34.0, 54.0, 40.0, 54.0],
                desvios_rad: vec![FRAC_PI_2; 3],
                gancho_inicio: gancho_graus(135.0, 5.0),
                gancho_fim: gancho_graus(135.0, 5.0),
            },
            Bitola::D10,
            UsoDobra::Estribo,
        );
        assert_eq!(aberto.formato(), "Livre");
    }

    #[test]
    fn parametros_do_estribo_tiram_c_do_gancho_de_inicio() {
        // Revisão S14: C é a ponta do gancho de INÍCIO, mesmo que o de fim tenha outra ponta.
        let mut receita = Receita::estribo(
            34.0,
            54.0,
            Gancho {
                desvio_rad: 0.75 * PI,
                ponta_cm: 5.0,
            },
        );
        receita.gancho_fim = gancho_graus(135.0, 7.0);
        let c = modelo(receita, Bitola::D10, UsoDobra::Estribo);
        assert_eq!(c.formato(), "Estribo");
        assert_eq!(c.parametros_cm(), vec![('A', 34), ('B', 54), ('C', 5)]);
    }

    #[test]
    fn chave_distingue_a_ponta_de_cada_gancho() {
        // Revisão S02: a ponta do gancho entra na chave, no início e no fim.
        let com_pontas = |ini: f64, fim: f64| Receita {
            cotas_cm: vec![250.0],
            desvios_rad: Vec::new(),
            gancho_inicio: Some(Gancho {
                desvio_rad: FRAC_PI_2,
                ponta_cm: ini,
            }),
            gancho_fim: Some(Gancho {
                desvio_rad: FRAC_PI_2,
                ponta_cm: fim,
            }),
        };
        let base_c = modelo(com_pontas(10.0, 10.0), Bitola::D10, UsoDobra::Barra);
        let ponta_ini = modelo(com_pontas(12.0, 10.0), Bitola::D10, UsoDobra::Barra);
        let ponta_fim = modelo(com_pontas(10.0, 12.0), Bitola::D10, UsoDobra::Barra);
        assert_ne!(base_c.chave(), ponta_ini.chave());
        assert_ne!(base_c.chave(), ponta_fim.chave());
    }

    #[test]
    fn chave_normaliza_ganchos_espelhados() {
        // Revisão S03: uma reta com ganchos de −90° é a mesma posição que a de +90°.
        let com_ganchos = |d: f64| Receita {
            cotas_cm: vec![250.0],
            desvios_rad: Vec::new(),
            gancho_inicio: Some(Gancho {
                desvio_rad: d,
                ponta_cm: 10.0,
            }),
            gancho_fim: Some(Gancho {
                desvio_rad: d,
                ponta_cm: 10.0,
            }),
        };
        let direta = modelo(com_ganchos(FRAC_PI_2), Bitola::D10, UsoDobra::Barra);
        let espelho = modelo(com_ganchos(-FRAC_PI_2), Bitola::D10, UsoDobra::Barra);
        assert_eq!(direta.chave(), espelho.chave());
    }

    #[test]
    fn validar_recusa_produto_escalar_negativo_e_cobrimento_negativo() {
        // Revisão S15 (produto escalar sem módulo) e S18 (cobrimento entre −1 e 0).
        let ok = modelo(Receita::reta(250.0), Bitola::D10, UsoDobra::Barra);
        let obliquo = ConjuntoModelado {
            eixo_y: [-0.6, 0.8, 0.0],
            ..ok.clone()
        };
        assert_eq!(obliquo.validar(), Err(ErroConjunto::ValorInvalido));
        let cobrimento = ConjuntoModelado {
            cobrimento_cm: -0.5,
            ..ok.clone()
        };
        assert_eq!(cobrimento.validar(), Err(ErroConjunto::ValorInvalido));
        assert_eq!(ok.validar(), Ok(()));
    }

    #[test]
    fn teto_de_barras_na_insercao() {
        // Revisão M2: acima de MAX_BARRAS_CONJUNTO não entra; no teto, entra.
        let vazia = lista_com(&[]);
        let mut reg = RegistroConjuntos::default();
        assert_eq!(
            reg.inserir(&vazia, novo_u(FRAC_PI_2, 10_001)),
            Err(ErroConjunto::ValorInvalido)
        );
        assert_eq!(reg.inserir(&vazia, novo_u(FRAC_PI_2, 10_000)), Ok((1, 1)));
    }

    #[test]
    fn numeracao_nao_volta_ao_reusar_a_chave_depois_de_remover() {
        // Revisão S04: U (N1), L (N2), remove L, U espelhado (N1) e reta → N3, não N2.
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&vazia, novo_u(FRAC_PI_2, 1)), Ok((1, 1)));
        let l = NovoConjunto {
            receita: Receita::l(100.0, 20.0),
            ..novo_u(FRAC_PI_2, 1)
        };
        assert_eq!(reg.inserir(&vazia, l), Ok((2, 2)));
        assert!(reg.remover(2));
        let espelho = NovoConjunto {
            receita: Receita {
                desvios_rad: vec![-FRAC_PI_2, -FRAC_PI_2],
                ..Receita::u(56.0, 20.0, 56.0)
            },
            ..novo_u(FRAC_PI_2, 1)
        };
        assert_eq!(reg.inserir(&vazia, espelho), Ok((3, 1)));
        assert_eq!(reg.inserir(&vazia, novo_reta(1)), Ok((4, 3)));
        assert_eq!(reg.maior_pos, 3);
    }

    #[test]
    fn compor_ordena_os_conjuntos_do_grupo_pelo_id() {
        // Revisão S06: o registro guarda os conjuntos fora de ordem de id; o compor ordena.
        let lista = lista_com(&[1, 2]);
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&lista, novo_u(FRAC_PI_2, 21)), Ok((1, 3)));
        assert_eq!(reg.inserir(&lista, novo_u(FRAC_PI_2, 5)), Ok((2, 3)));
        reg.conjuntos.reverse();
        let composta = reg.compor(&lista, PI / 18.0).expect("composição");
        let n3 = composta.posicoes.get(2).expect("N3");
        assert_eq!(n3.conjuntos, vec![21, 5]);
    }

    #[test]
    fn compor_mantem_os_avisos_da_lista_na_frente() {
        // Revisão S07: os avisos da lista antiga ficam, na frente dos novos.
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        let reta = NovoConjunto {
            receita: Receita::reta(1250.0),
            ..novo_reta(1)
        };
        assert_eq!(reg.inserir(&vazia, reta), Ok((1, 1)));
        let com_aviso = ListaDeFerros {
            posicoes: Vec::new(),
            avisos: vec!["antigo".to_owned()],
        };
        let composta = reg.compor(&com_aviso, PI / 18.0).expect("composição");
        assert_eq!(
            composta.avisos,
            vec![
                "antigo".to_owned(),
                "Barra com comprimento > 12 m (1250 cm)".to_owned()
            ]
        );
    }

    #[test]
    fn dois_conjuntos_no_mesmo_n_fazem_ida_e_volta() {
        // Revisão S12: o mesmo N com a mesma chave é o caso normal do compor; não é id repetido.
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&vazia, novo_u(FRAC_PI_2, 21)), Ok((1, 1)));
        assert_eq!(reg.inserir(&vazia, novo_u(FRAC_PI_2, 5)), Ok((2, 1)));
        assert_eq!(RegistroConjuntos::de_linhas(&reg.para_linhas()), Ok(reg));
    }

    #[test]
    fn de_linhas_sobe_o_maior_id_do_cabecalho() {
        // Revisão S11: cabeçalho com maior_id menor que o id dos conjuntos é corrigido na leitura.
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&vazia, novo_u(FRAC_PI_2, 1)), Ok((1, 1)));
        assert_eq!(reg.inserir(&vazia, novo_reta(1)), Ok((2, 2)));
        let mut linhas = reg.para_linhas();
        if let Some(cabecalho) = linhas.first_mut() {
            *cabecalho = "H|2|0".to_owned();
        }
        let lido = RegistroConjuntos::de_linhas(&linhas).expect("registro");
        assert_eq!(lido.maior_id, 2);
        assert_eq!(lido.maior_pos, 2);
    }

    #[test]
    fn linhas_com_crlf_e_espacos_nas_pontas_lem_bem() {
        let mut reg = RegistroConjuntos::default();
        assert!(reg.inserir(&lista_com(&[]), novo_u(FRAC_PI_2, 21)).is_ok());
        let crlf: Vec<String> = reg
            .para_linhas()
            .into_iter()
            .map(|l| format!("{l}\r"))
            .collect();
        assert_eq!(RegistroConjuntos::de_linhas(&crlf), Ok(reg.clone()));
        let com_espacos: Vec<String> = reg
            .para_linhas()
            .into_iter()
            .map(|l| format!("  {l} \r\n"))
            .collect();
        assert_eq!(RegistroConjuntos::de_linhas(&com_espacos), Ok(reg));
    }

    #[test]
    fn linha_com_ponta_de_gancho_negativa_e_recusada_na_leitura() {
        // Revisão M3: lê campo a campo, mas o motor recusa a ponta; a leitura já recusa.
        let mut reg = RegistroConjuntos::default();
        assert!(reg.inserir(&lista_com(&[]), novo_u(FRAC_PI_2, 1)).is_ok());
        let linha = reg.para_linhas().get(1).expect("linha J").clone();
        let ponta_negativa = trocar(&linha, 8, "1.5707963267948966;-1");
        assert_eq!(
            ConjuntoModelado::de_linha(&ponta_negativa),
            Err(ErroConjunto::LinhaInvalida)
        );
    }

    #[test]
    fn mesmo_n_com_chaves_diferentes_e_linha_invalida() {
        // Revisão M4: um U e uma reta com o mesmo N não podem ser lidos juntos.
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&vazia, novo_u(FRAC_PI_2, 1)), Ok((1, 1)));
        assert_eq!(reg.inserir(&vazia, novo_reta(1)), Ok((2, 2)));
        let linhas = reg.para_linhas();
        let cabecalho = linhas.first().expect("cabeçalho").clone();
        let u = linhas.get(1).expect("linha do U").clone();
        let reta_em_n1 = trocar(linhas.get(2).expect("linha da reta"), 2, "1");
        assert_eq!(
            RegistroConjuntos::de_linhas(&[cabecalho, u, reta_em_n1]),
            Err(ErroConjunto::LinhaInvalida)
        );
    }

    /// Gira os pontos (cm) de `graus`, no sentido anti-horário, em torno de `origem` (cm).
    fn girado(pontos: &[(f64, f64)], origem: (f64, f64), graus: f64) -> Vec<Ponto2> {
        let (seno, cosseno) = graus.to_radians().sin_cos();
        pontos
            .iter()
            .map(|(x, y)| {
                Ponto2::novo(
                    origem.0 + cosseno * x - seno * y,
                    origem.1 + seno * x + cosseno * y,
                )
            })
            .collect()
    }

    /// Origem UTM do desenho (cm), a mesma da revisão 2.
    const ORIGEM_UTM: (f64, f64) = (65_001_234.5, 740_004_567.8);

    #[test]
    fn estribo_girado_em_utm_continua_estribo() {
        // Regra D1: pilar 40 × 60 girado em UTM. A rotação não muda o nome nem as cotas A, B e C.
        let pilar = [(0.0, 0.0), (40.0, 0.0), (40.0, 60.0), (0.0, 60.0)];
        for graus in [1.0, 31.0, 61.5] {
            let contorno = girado(&pilar, ORIGEM_UTM, graus);
            let pedido = PedidoEncosto {
                primeiro: 0,
                n_lados: 4,
                inverter: false,
                cobrimento_cm: 2.5,
                diametro_cm: 0.5,
                raio_eixo_cm: 1.0,
                ponta_inicio: Ponta::Cobrimento,
                ponta_fim: Ponta::Cobrimento,
                gancho_inicio: Some(Gancho {
                    desvio_rad: 0.75 * PI,
                    ponta_cm: 5.0,
                }),
                gancho_fim: Some(Gancho {
                    desvio_rad: 0.75 * PI,
                    ponta_cm: 5.0,
                }),
            };
            let encosto = encostar(&contorno, &pedido).expect("estribo");
            let (origem_m, eixo_x, eixo_y) =
                referencial_do_encosto(&encosto, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
            let mut registro = RegistroConjuntos::default();
            registro
                .inserir(
                    &lista_com(&[]),
                    NovoConjunto {
                        aco: Aco::CA60,
                        bitola: Bitola::D5,
                        uso: UsoDobra::Estribo,
                        receita: encosto.receita.clone(),
                        origem_m,
                        eixo_x,
                        eixo_y,
                        distribuicao: Distribuicao::unica(),
                        cobrimento_cm: 2.5,
                    },
                )
                .expect("insere");
            let c = registro.conjuntos.first().expect("conjunto");
            assert_eq!(c.formato(), "Estribo", "{graus}°");
            assert_eq!(
                c.parametros_cm(),
                vec![('A', 35), ('B', 55), ('C', 5)],
                "{graus}°"
            );
        }
    }

    #[test]
    fn u_girado_em_utm_continua_u() {
        // Regra D1: parede 400 × 20 girada 13° em UTM, U com pernas 56 (Ø12,5, raio 3,75, cobrimento 5).
        let parede = [(0.0, 0.0), (400.0, 0.0), (400.0, 20.0), (0.0, 20.0)];
        let contorno = girado(&parede, ORIGEM_UTM, 13.0);
        let pedido = PedidoEncosto {
            primeiro: 0,
            n_lados: 3,
            inverter: false,
            cobrimento_cm: 5.0,
            diametro_cm: 1.25,
            raio_eixo_cm: 3.75,
            ponta_inicio: Ponta::Cota(56.0),
            ponta_fim: Ponta::Cota(56.0),
            gancho_inicio: None,
            gancho_fim: None,
        };
        let encosto = encostar(&contorno, &pedido).expect("U");
        let (origem_m, eixo_x, eixo_y) =
            referencial_do_encosto(&encosto, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(
                &lista_com(&[]),
                NovoConjunto {
                    aco: Aco::CA50,
                    bitola: Bitola::D12_5,
                    uso: UsoDobra::Barra,
                    receita: encosto.receita.clone(),
                    origem_m,
                    eixo_x,
                    eixo_y,
                    distribuicao: Distribuicao::unica(),
                    cobrimento_cm: 5.0,
                },
            )
            .expect("insere");
        let c = registro.conjuntos.first().expect("conjunto");
        assert_eq!(c.formato(), "U");
        assert_eq!(c.parametros_cm(), vec![('A', 56), ('B', 10), ('C', 56)]);
    }

    #[test]
    fn mesma_chave_tem_o_mesmo_nome() {
        // Regra D1: U exato e U com desvios de π/2 + 5e-9 têm a mesma chave, logo o mesmo nome.
        let exato = modelo(receita_u(FRAC_PI_2), Bitola::D12_5, UsoDobra::Barra);
        let desviado = modelo(receita_u(FRAC_PI_2 + 5e-9), Bitola::D12_5, UsoDobra::Barra);
        assert_eq!(exato.chave(), desviado.chave());
        assert_eq!(exato.formato(), "U");
        assert_eq!(desviado.formato(), "U");
    }

    #[test]
    fn borda_de_noventa_graus_pela_regra_de_centesimos() {
        // Regra D1: 9000 centésimos de grau em módulo. 90,004° e 89,996° viram 9000 ("L"); 90,006° e
        // 89,994° viram 9001 e 8999 ("Livre"). O sinal não muda o nome.
        let l = |graus: f64| {
            modelo(
                Receita {
                    cotas_cm: vec![100.0, 20.0],
                    desvios_rad: vec![graus.to_radians()],
                    gancho_inicio: None,
                    gancho_fim: None,
                },
                Bitola::D10,
                UsoDobra::Barra,
            )
        };
        assert_eq!(l(90.004).formato(), "L");
        assert_eq!(l(-90.004).formato(), "L");
        assert_eq!(l(89.996).formato(), "L");
        assert_eq!(l(90.006).formato(), "Livre");
        assert_eq!(l(89.994).formato(), "Livre");
    }

    #[test]
    fn ganchos_so_numa_ponta_viram_livre() {
        // Revisão N2 (rodada 3): L e U com gancho numa só ponta são "Livre"; reta com gancho só no
        // início ou só no fim também. Sem ganchos, continuam "L", "U" e "Reta".
        let l_ini = modelo(
            Receita {
                cotas_cm: vec![100.0, 20.0],
                desvios_rad: vec![FRAC_PI_2],
                gancho_inicio: gancho_graus(90.0, 10.0),
                gancho_fim: None,
            },
            Bitola::D10,
            UsoDobra::Barra,
        );
        assert_eq!(l_ini.formato(), "Livre");
        let l_fim = modelo(
            Receita {
                gancho_inicio: None,
                gancho_fim: gancho_graus(90.0, 10.0),
                ..l_ini.receita.clone()
            },
            Bitola::D10,
            UsoDobra::Barra,
        );
        assert_eq!(l_fim.formato(), "Livre");

        let u_ini = modelo(
            Receita {
                gancho_inicio: gancho_graus(90.0, 10.0),
                ..receita_u(FRAC_PI_2)
            },
            Bitola::D10,
            UsoDobra::Barra,
        );
        assert_eq!(u_ini.formato(), "Livre");
        let u_fim = modelo(
            Receita {
                gancho_fim: gancho_graus(90.0, 10.0),
                ..receita_u(FRAC_PI_2)
            },
            Bitola::D10,
            UsoDobra::Barra,
        );
        assert_eq!(u_fim.formato(), "Livre");
        let u_sem = modelo(receita_u(FRAC_PI_2), Bitola::D10, UsoDobra::Barra);
        assert_eq!(u_sem.formato(), "U");

        let reta = |ini: Option<Gancho>, fim: Option<Gancho>| {
            modelo(
                Receita {
                    cotas_cm: vec![250.0],
                    desvios_rad: Vec::new(),
                    gancho_inicio: ini,
                    gancho_fim: fim,
                },
                Bitola::D10,
                UsoDobra::Barra,
            )
        };
        assert_eq!(reta(gancho_graus(90.0, 10.0), None).formato(), "Livre");
        assert_eq!(reta(None, gancho_graus(90.0, 10.0)).formato(), "Livre");
        assert_eq!(reta(None, None).formato(), "Reta");
    }

    #[test]
    fn estribo_com_so_a_cota_b_oposta_diferente_e_livre() {
        // Revisão N11 (rodada 3): cotas[2] = cotas[0], mas cotas[3] ≠ cotas[1]: "Livre".
        let receita = Receita {
            cotas_cm: vec![34.0, 54.0, 34.0, 55.0],
            desvios_rad: vec![FRAC_PI_2; 3],
            gancho_inicio: gancho_graus(135.0, 5.0),
            gancho_fim: gancho_graus(135.0, 5.0),
        };
        assert_eq!(
            modelo(receita, Bitola::D10, UsoDobra::Estribo).formato(),
            "Livre"
        );
    }

    #[test]
    fn id_e_n_zero_viram_linha_invalida() {
        // Revisão M-N2 (rodada 3): id 0 e N 0 não são conjunto válido (regra D3). A linha original lê.
        let base_c = modelo(Receita::reta(250.0), Bitola::D10, UsoDobra::Barra);
        let linha = base_c.para_linha();
        assert!(ConjuntoModelado::de_linha(&linha).is_ok());
        assert_eq!(
            ConjuntoModelado::de_linha(&trocar(&linha, 1, "0")),
            Err(ErroConjunto::LinhaInvalida)
        );
        assert_eq!(
            ConjuntoModelado::de_linha(&trocar(&linha, 2, "0")),
            Err(ErroConjunto::LinhaInvalida)
        );
        let id_zero = ConjuntoModelado {
            id: 0,
            ..base_c.clone()
        };
        assert_eq!(id_zero.validar(), Err(ErroConjunto::ValorInvalido));
        let pos_zero = ConjuntoModelado { pos: 0, ..base_c };
        assert_eq!(pos_zero.validar(), Err(ErroConjunto::ValorInvalido));
    }

    /// Registro da 3B2 para `substituir`: c1 e c2 com a chave do U (N1); c3 com a chave da reta de
    /// 250 cm (N2). Lista vazia na inserção.
    fn registro_abc() -> RegistroConjuntos {
        let vazia = ListaDeFerros::default();
        let mut reg = RegistroConjuntos::default();
        assert_eq!(reg.inserir(&vazia, novo_u(FRAC_PI_2, 21)), Ok((1, 1)));
        assert_eq!(reg.inserir(&vazia, novo_u(FRAC_PI_2, 5)), Ok((2, 1)));
        assert_eq!(reg.inserir(&vazia, novo_reta(1)), Ok((3, 2)));
        reg
    }

    /// Chave nova: L de `a` × 20 cm, Ø12,5 CA-50, barra.
    fn novo_l(a: f64) -> NovoConjunto {
        NovoConjunto {
            receita: Receita::l(a, 20.0),
            ..novo_u(FRAC_PI_2, 1)
        }
    }

    fn pos_de(reg: &RegistroConjuntos, id: u32) -> Option<u32> {
        reg.conjuntos.iter().find(|c| c.id == id).map(|c| c.pos)
    }

    #[test]
    fn substituir_chave_sem_dono_fica_com_o_n_antigo_regra_e() {
        let vazia = ListaDeFerros::default();
        let mut reg = registro_abc();
        assert_eq!(reg.substituir(&vazia, 3, novo_l(100.0)), Ok(2));
        assert_eq!(pos_de(&reg, 3), Some(2));
        assert_eq!(reg.maior_pos, 2);
    }

    #[test]
    fn substituir_por_chave_de_outro_usa_o_n_dele_regra_d() {
        let vazia = ListaDeFerros::default();
        let mut reg = registro_abc();
        assert_eq!(reg.substituir(&vazia, 3, novo_u(FRAC_PI_2, 1)), Ok(1));
        assert_eq!(pos_de(&reg, 3), Some(1));
        let mut reg = registro_abc();
        assert_eq!(reg.substituir(&vazia, 1, novo_reta(1)), Ok(2));
        assert_eq!(pos_de(&reg, 1), Some(2));
    }

    #[test]
    fn substituir_com_chave_nova_ocupada_pelo_proprio_n_regra_f() {
        let vazia = ListaDeFerros::default();
        let mut reg = registro_abc();
        assert_eq!(reg.substituir(&vazia, 1, novo_l(100.0)), Ok(3));
        assert_eq!(pos_de(&reg, 1), Some(3));
        assert_eq!(reg.maior_pos, 3);
        // maior_pos subiu: a próxima inserção de chave nova sai em N4.
        assert_eq!(reg.inserir(&vazia, novo_l(140.0)), Ok((4, 4)));
    }

    #[test]
    fn substituir_mesma_chave_outra_distribuicao_fica_com_o_n_regra_c() {
        let vazia = ListaDeFerros::default();
        let mut reg = registro_abc();
        assert_eq!(reg.substituir(&vazia, 1, novo_u(FRAC_PI_2, 7)), Ok(1));
        let c1 = reg.conjuntos.iter().find(|c| c.id == 1).expect("c1");
        assert_eq!(c1.distribuicao.n, 7);
        assert_eq!(c1.pos, 1);
    }

    #[test]
    fn substituir_c1_por_c_depois_c2_por_d_deixa_c2_no_n_antigo() {
        let vazia = ListaDeFerros::default();
        let mut reg = registro_abc();
        assert_eq!(reg.substituir(&vazia, 1, novo_l(100.0)), Ok(3));
        assert_eq!(reg.substituir(&vazia, 2, novo_l(120.0)), Ok(1));
        assert_eq!(pos_de(&reg, 2), Some(1));
        assert_eq!(pos_de(&reg, 1), Some(3));
    }

    #[test]
    fn substituir_com_posicao_7_na_lista_da_8() {
        let lista = lista_com(&[7]);
        let mut reg = registro_abc();
        assert_eq!(reg.substituir(&lista, 1, novo_l(100.0)), Ok(8));
        assert_eq!(reg.maior_pos, 8);
    }

    #[test]
    fn substituir_id_inexistente_da_erro_e_nao_muda_nada() {
        let vazia = ListaDeFerros::default();
        let mut reg = registro_abc();
        let antes = reg.para_linhas();
        assert_eq!(
            reg.substituir(&vazia, 99, novo_l(100.0)),
            Err(ErroConjunto::Inexistente(99))
        );
        assert_eq!(reg.para_linhas(), antes);
        assert_eq!(
            ErroConjunto::Inexistente(99).to_string(),
            "conjunto 99 não está no registro"
        );
    }

    #[test]
    fn substituir_receita_invalida_da_erro_e_nao_muda_nada() {
        let vazia = ListaDeFerros::default();
        let mut reg = registro_abc();
        let antes = reg.para_linhas();
        let cobrimento_negativo = NovoConjunto {
            cobrimento_cm: -1.0,
            ..novo_l(100.0)
        };
        assert_eq!(
            reg.substituir(&vazia, 1, cobrimento_negativo),
            Err(ErroConjunto::ValorInvalido)
        );
        let sem_barras = NovoConjunto {
            distribuicao: Distribuicao {
                inicio_cm: 0.0,
                passo_cm: 0.0,
                n: 0,
            },
            ..novo_l(100.0)
        };
        assert_eq!(
            reg.substituir(&vazia, 1, sem_barras),
            Err(ErroConjunto::ValorInvalido)
        );
        assert_eq!(reg.para_linhas(), antes);
    }

    #[test]
    fn substituir_mantem_id_posicao_no_vetor_e_maior_id() {
        let vazia = ListaDeFerros::default();
        let mut reg = registro_abc();
        assert_eq!(reg.substituir(&vazia, 1, novo_l(100.0)), Ok(3));
        let ids: Vec<u32> = reg.conjuntos.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(reg.maior_id, 3);
    }

    #[test]
    fn substituir_ida_e_volta_e_compor_sem_posicao_repetida() {
        let vazia = ListaDeFerros::default();
        let mut reg = registro_abc();
        assert_eq!(reg.substituir(&vazia, 1, novo_l(100.0)), Ok(3));
        assert_eq!(
            RegistroConjuntos::de_linhas(&reg.para_linhas()),
            Ok(reg.clone())
        );
        let composta = reg
            .compor(&vazia, PI / 18.0)
            .expect("composição sem N repetido");
        let posicoes: Vec<u32> = composta.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(posicoes, vec![1, 2, 3]);
    }
}

#[cfg(test)]
mod adocao_testes {
    use aco_catalogo::formato::{Receita, UsoDobra};
    use aco_catalogo::{Aco, Bitola};

    use super::*;
    use crate::PosicaoLista;
    use crate::converter::ConjuntoConvertido;

    /// Conjunto convertido de teste: reta de `cota` cm, `n` barras, na origem do Revit `0`.
    fn convertido(grupo: usize, cota: f64, n: u32) -> ConjuntoConvertido {
        ConjuntoConvertido {
            grupo,
            origem: 0,
            novo: NovoConjunto {
                aco: Aco::CA50,
                bitola: Bitola::D12_5,
                uso: UsoDobra::Barra,
                receita: Receita::reta(cota),
                origem_m: [0.0; 3],
                eixo_x: [1.0, 0.0, 0.0],
                eixo_y: [0.0, 1.0, 0.0],
                distribuicao: Distribuicao {
                    inicio_cm: 0.0,
                    passo_cm: 0.0,
                    n,
                },
                cobrimento_cm: 0.0,
            },
            desvio_cm: 0.0,
            c_unt_cm: 100,
        }
    }

    /// Lista só com as posições dos N dados (para o maior N da lista).
    fn lista_com(posicoes: &[u32]) -> ListaDeFerros {
        ListaDeFerros {
            posicoes: posicoes
                .iter()
                .map(|&pos| PosicaoLista {
                    pos,
                    aco: Aco::CA50,
                    bitola: Bitola::D12_5,
                    quantidade: 1,
                    c_unt_cm: 100,
                    formato: String::new(),
                    parametros_cm: Vec::new(),
                    avulsa: false,
                    ajustada: false,
                    quant_modelo: None,
                    c_unt_modelo_cm: None,
                    bitola_modelo: None,
                    eixos: Vec::new(),
                    conjuntos: Vec::new(),
                })
                .collect(),
            avisos: Vec::new(),
        }
    }

    #[test]
    fn mesma_chave_do_registro_leva_o_n_dele() {
        let mut reg = RegistroConjuntos::default();
        let antes = lista_com(&[5]);
        let primeira = reg
            .adotar(&antes, &[(5, vec![convertido(0, 100.0, 2)])])
            .expect("primeira posição");
        assert_eq!(primeira, vec![vec![(1, 5)]]);
        let segunda = reg
            .adotar(&antes, &[(7, vec![convertido(0, 100.0, 3)])])
            .expect("mesma chave em outra posição");
        assert_eq!(
            segunda,
            vec![vec![(2, 5)]],
            "chave igual: N do registro, não o da posição"
        );
        assert_eq!(reg.maior_id, 2);
    }

    #[test]
    fn grupo_com_mais_barras_leva_o_n_da_posicao_e_o_outro_sobe() {
        let mut reg = RegistroConjuntos::default();
        let lista = lista_com(&[3]);
        let saida = reg
            .adotar(
                &lista,
                &[(3, vec![convertido(0, 100.0, 2), convertido(1, 200.0, 3)])],
            )
            .expect("posição com dois grupos");
        assert_eq!(saida, vec![vec![(1, 4), (2, 3)]]);
        assert_eq!(reg.maior_pos, 4);
    }

    #[test]
    fn grupos_de_mesmo_tamanho_seguem_a_ordem_do_grupo() {
        let mut reg = RegistroConjuntos::default();
        let lista = lista_com(&[3]);
        let saida = reg
            .adotar(
                &lista,
                &[(3, vec![convertido(0, 100.0, 2), convertido(1, 200.0, 2)])],
            )
            .expect("dois grupos de 2 barras");
        assert_eq!(saida, vec![vec![(1, 3), (2, 4)]]);
    }

    #[test]
    fn n_de_posicao_ja_no_registro_e_recusado_sem_mudar_nada() {
        let mut reg = RegistroConjuntos::default();
        let lista = lista_com(&[3]);
        reg.adotar(&lista, &[(3, vec![convertido(0, 100.0, 2)])])
            .expect("primeira");
        let antes = reg.clone();
        let erro = reg
            .adotar(&lista, &[(3, vec![convertido(0, 150.0, 2)])])
            .expect_err("N repetido");
        assert_eq!(erro, ErroConjunto::PosicaoRepetida(3));
        assert_eq!(reg, antes);
    }

    #[test]
    fn falha_numa_posicao_nao_adota_nenhuma() {
        let mut reg = RegistroConjuntos::default();
        let lista = lista_com(&[4]);
        let antes = reg.clone();
        let erro = reg
            .adotar(
                &lista,
                &[
                    (4, vec![convertido(0, 100.0, 2)]),
                    (0, vec![convertido(0, 120.0, 1)]),
                ],
            )
            .expect_err("N zero");
        assert_eq!(erro, ErroConjunto::ValorInvalido);
        assert_eq!(reg, antes, "tudo ou nada");
    }

    #[test]
    fn ids_seguem_em_sequencia_na_ordem_da_entrada() {
        let mut reg = RegistroConjuntos::default();
        let lista = lista_com(&[1, 2]);
        let saida = reg
            .adotar(
                &lista,
                &[
                    (1, vec![convertido(0, 100.0, 2), convertido(1, 90.0, 1)]),
                    (2, vec![convertido(0, 120.0, 4)]),
                ],
            )
            .expect("duas posições");
        let ids: Vec<u32> = saida.iter().flatten().map(|(id, _)| *id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(reg.maior_id, 3);
        assert_eq!(reg.para_linhas().len(), 4, "cabeçalho e três conjuntos");
    }

    #[test]
    fn grupo_maior_conta_barras_e_nao_conjuntos() {
        let mut reg = RegistroConjuntos::default();
        let entrada = vec![
            convertido(0, 100.0, 1),
            convertido(0, 100.0, 3),
            convertido(1, 200.0, 3),
        ];
        let saida = reg
            .adotar(&lista_com(&[3]), &[(3, entrada)])
            .expect("grupo de 4 barras em dois conjuntos e grupo de 3");
        assert_eq!(saida, vec![vec![(1, 3), (2, 3), (3, 4)]]);
    }

    #[test]
    fn conjunto_que_o_inserir_recusa_nao_e_adotado() {
        let mut reg = RegistroConjuntos::default();
        let lista = lista_com(&[3, 4]);
        let bom = (3, vec![convertido(0, 100.0, 2)]);
        let mut torto = convertido(0, 120.0, 1);
        torto.novo.eixo_x = [2.0, 0.0, 0.0];
        assert_eq!(
            reg.adotar(&lista, &[bom.clone(), (4, vec![torto])]),
            Err(ErroConjunto::ValorInvalido)
        );
        let mut curto = convertido(0, 120.0, 1);
        curto.novo.receita = Receita::l(1.0, 1.0);
        assert!(matches!(
            reg.adotar(&lista, &[bom, (4, vec![curto])]),
            Err(ErroConjunto::Formato(_))
        ));
        assert_eq!(reg, RegistroConjuntos::default(), "tudo ou nada");
    }

    #[test]
    fn grupos_de_chave_igual_na_mesma_posicao_dividem_um_n() {
        // I1 da revisão: dois grupos da posição com a mesma cota (500,05 cm, depois do arredondamento)
        // somam 100 barras e levam um N só. Antes, cada grupo ganhava o seu N.
        let mut reg = RegistroConjuntos::default();
        let entrada = vec![(
            5,
            vec![convertido(0, 500.05, 60), convertido(1, 500.05, 40)],
        )];
        let saida = reg.adotar(&lista_com(&[]), &entrada).expect("adota");
        let ns: Vec<u32> = saida.iter().flatten().map(|(_, n)| *n).collect();
        assert_eq!(ns, vec![5, 5]);
        assert_eq!(reg.conjuntos.len(), 2);
        assert_eq!(reg.maior_pos, 5);
    }

    #[test]
    fn grupos_de_chave_igual_somam_as_barras_antes_de_ordenar() {
        // A (cota 500,05) soma 60 + 40 = 100 barras, mais que B (70). A leva o N da posição; B sobe.
        // Se as barras de A não fossem somadas, B iria na frente.
        let mut reg = RegistroConjuntos::default();
        let entrada = vec![(
            5,
            vec![
                convertido(0, 500.05, 60),
                convertido(1, 500.05, 40),
                convertido(2, 300.0, 70),
            ],
        )];
        let saida = reg.adotar(&lista_com(&[]), &entrada).expect("adota");
        let ns: Vec<u32> = saida.iter().flatten().map(|(_, n)| *n).collect();
        assert_eq!(ns, vec![5, 5, 6]);
    }

    #[test]
    fn empate_de_chave_repetida_vale_o_grupo_da_primeira_aparicao() {
        // A (grupos 0 e 2, mesma cota) soma 4 barras; B (grupo 1) tem 4. No empate, A leva o N da posição.
        let mut reg = RegistroConjuntos::default();
        let entrada = vec![
            convertido(0, 500.05, 2),
            convertido(1, 300.0, 4),
            convertido(2, 500.05, 2),
        ];
        let saida = reg
            .adotar(&lista_com(&[5]), &[(5, entrada)])
            .expect("adota");
        assert_eq!(saida, vec![vec![(1, 5), (2, 6), (3, 5)]]);
    }

    #[test]
    fn n_novo_conta_os_n_das_posicoes_mesmo_fora_da_lista() {
        // A N1 não está na lista. Sem o teto pela entrada, os dois grupos sairiam com N1.
        let mut reg = RegistroConjuntos::default();
        let entrada = vec![(1, vec![convertido(0, 300.0, 5), convertido(1, 300.2, 3)])];
        let saida = reg.adotar(&lista_com(&[]), &entrada).expect("adota");
        assert_eq!(saida, vec![vec![(1, 1), (2, 2)]]);
    }
}

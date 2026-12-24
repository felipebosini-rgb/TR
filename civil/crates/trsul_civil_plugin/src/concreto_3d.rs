//! `TRS_CONCRETO3D` (Parte 6D2a): desenha as arestas das peças de concreto do IFC (XRecord `ARMADURA_CONCRETO`) como
//! linhas, para o usuário ver as peças e clicar numa aresta no `TRS_ARMAR` (a ligação vem na 6D2b).
//!
//! Cada aresta é uma `Line` com o carimbo XDATA `CONCRETO_3D` (classe, versão 1, id da peça, parte `S<k>` para sólido
//! ou `V<j>` para abertura). Sólidos vão à camada `ARM_CONCRETO_3D` e aberturas à `ARM_CONCRETO_3D_VAOS`. Refazer apaga
//! todas as linhas com o carimbo e desenha de novo, num só grupo de desfazer.
//!
//! As funções de carimbo e de clique (`carimbo_do_concreto`, `solido_do_clique`) são usadas por `armar_revit` (o clique
//! do `TRS_ARMAR` e o apagar).

use aco_lista::concreto::{PecaConcreto, SolidoConcreto};
use civil_base::tol;
use ocs_plugin_api::host::document::entities::Line;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{EntityType, ExtendedDataRecord, Handle, HostApi, XDataValue};
use std::collections::HashSet;

use crate::armadura_3d::criar_em_lotes;
use crate::armadura_concreto::ler_concreto_dwg;
use crate::canal_escrita::APP_XDATA;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_CONCRETO3D";
/// Classe do XDATA das arestas deste comando.
const CLASSE: &str = "CONCRETO_3D";
/// Versão do XDATA das arestas.
const VERSAO: i16 = 1;
/// Camada das arestas de sólido.
const CAMADA_SOLIDOS: &str = "ARM_CONCRETO_3D";
/// Camada das arestas de abertura (vão).
const CAMADA_VAOS: &str = "ARM_CONCRETO_3D_VAOS";
/// Entidades por chamada de `remove_entities` (o mesmo lote de `armadura_3d`: 5000, ~3 s por lote na base).
const LOTE: usize = 5000;
/// Rótulo do grupo de desfazer.
const ROTULO_DESFAZER: &str = "TRSul: concreto em 3D";
/// Mensagem quando o desenho não tem concreto de IFC.
const SEM_CONCRETO: &str = "nenhum concreto de IFC no desenho; importe o IFC com TRS_ARMADURAIFC";
/// Mensagem quando a aresta clicada não confere com o concreto guardado.
pub(crate) const NAO_CONFERE: &str = "o desenho 3D do concreto não confere com o IFC guardado (IFC reimportado ou aresta mudada); rode TRS_CONCRETO3D de novo";

/// Parte do sólido de onde veio uma aresta: sólido `k` ou abertura `j`, a partir de 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parte {
    /// Sólido `k` da peça.
    Solido(usize),
    /// Abertura (vão) `j` da peça.
    Abertura(usize),
}

impl Parte {
    /// Texto da parte no XDATA: `S<k>` ou `V<j>`.
    fn texto(self) -> String {
        match self {
            Self::Solido(k) => format!("S{k}"),
            Self::Abertura(j) => format!("V{j}"),
        }
    }

    /// Lê o texto `S<k>` ou `V<j>`. Qualquer outro texto é `None`.
    fn de_texto(texto: &str) -> Option<Self> {
        if let Some(k) = texto.strip_prefix('S') {
            k.parse::<usize>().ok().map(Self::Solido)
        } else if let Some(j) = texto.strip_prefix('V') {
            j.parse::<usize>().ok().map(Self::Abertura)
        } else {
            None
        }
    }
}

/// Carimbo de uma aresta: id da peça e parte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CarimboConcreto {
    /// Id da peça no desenho (`#<id STEP>`).
    pub peca: String,
    /// Sólido ou abertura de onde veio a aresta.
    pub parte: Parte,
}

/// Comando: lê o concreto do desenho e desenha as arestas, refazendo as anteriores.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let pecas = match ler_concreto_dwg(host) {
        Ok(p) => p,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    if pecas.is_empty() {
        host.push_error(&format!("{COMANDO}: {SEM_CONCRETO}"));
        return;
    }
    let mut entidades: Vec<EntityType> = Vec::new();
    let (mut solidos, mut vaos) = (0usize, 0usize);
    for peca in &pecas {
        for (k, solido) in peca.solidos.iter().enumerate() {
            solidos += 1;
            for par in arestas_do_solido(solido) {
                entidades.push(aresta_entidade(
                    par,
                    &peca.id,
                    Parte::Solido(k),
                    CAMADA_SOLIDOS,
                ));
            }
        }
        for (j, abertura) in peca.aberturas.iter().enumerate() {
            vaos += 1;
            for par in arestas_do_solido(abertura) {
                entidades.push(aresta_entidade(
                    par,
                    &peca.id,
                    Parte::Abertura(j),
                    CAMADA_VAOS,
                ));
            }
        }
    }
    let pedidas = entidades.len();

    host.begin_undo_group(ROTULO_DESFAZER);
    let (apagadas, recusou) = apagar_anteriores(host);
    if recusou {
        host.end_undo_group();
        let mut motivo =
            "não foi possível apagar as arestas 3D anteriores (camada travada?)".to_owned();
        if apagadas > 0 {
            host.set_dirty();
            motivo.push_str(&format!(
                "; {apagadas} aresta(s) já saíram do desenho; desfaça uma vez para voltar"
            ));
        }
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }
    let criadas = criar_em_lotes(host, entidades);
    host.end_undo_group();
    if criadas + apagadas > 0 {
        host.set_dirty();
    }
    if criadas != pedidas {
        host.push_error(&format!(
            "{COMANDO}: o desenho recusou {} de {} arestas",
            pedidas.saturating_sub(criadas),
            pedidas
        ));
        return;
    }
    host.push_info(&format!(
        "{COMANDO}: {} peça(s), {solidos} sólido(s), {vaos} vão(s), {criadas} aresta(s) desenhada(s) ({apagadas} apagada(s)); rode TRS_ARMAR e clique numa aresta para armar a peça",
        pecas.len()
    ));
}

/// Arestas de um sólido (ou de uma abertura): cada par de pontos seguidos de cada laço, com o fechamento do último
/// ao primeiro. Arestas de comprimento até `tol::PLANO_FORMA` saem. Aresta igual (nos dois sentidos) sai uma vez só,
/// comparada pela coordenada relativa ao 1º ponto arredondada à grade de `tol::PLANO_FORMA`. A ordem é a da 1ª
/// aparição, e os pontos saem sem arredondar.
pub(crate) fn arestas_do_solido(s: &SolidoConcreto) -> Vec<[[f64; 3]; 2]> {
    let Some(p0) = s.iter().flatten().flatten().next().copied() else {
        return Vec::new();
    };
    let mut vistas: HashSet<[[i64; 3]; 2]> = HashSet::new();
    let mut saida: Vec<[[f64; 3]; 2]> = Vec::new();
    for face in s {
        for laco in face {
            for (a, b) in laco.iter().zip(laco.iter().cycle().skip(1)) {
                if distancia(*a, *b) <= tol::PLANO_FORMA {
                    continue;
                }
                let (ka, kb) = (grade(*a, p0), grade(*b, p0));
                let chave = if ka <= kb { [ka, kb] } else { [kb, ka] };
                if vistas.insert(chave) {
                    saida.push([*a, *b]);
                }
            }
        }
    }
    saida
}

/// Coordenada `c` (0 = x, 1 = y, 2 = z) de um ponto.
fn coord(p: [f64; 3], c: usize) -> f64 {
    match c {
        0 => p[0],
        1 => p[1],
        _ => p[2],
    }
}

/// Distância entre dois pontos, em metros.
fn distancia(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Coordenada relativa ao 1º ponto, em inteiros da grade `tol::PLANO_FORMA`.
fn grade(p: [f64; 3], p0: [f64; 3]) -> [i64; 3] {
    let g = |c: usize| ((coord(p, c) - coord(p0, c)) / tol::PLANO_FORMA).round() as i64;
    [g(0), g(1), g(2)]
}

/// Uma `Line` com o carimbo da peça e da parte, na camada dada.
fn aresta_entidade(par: [[f64; 3]; 2], peca: &str, parte: Parte, camada: &str) -> EntityType {
    let [a, b] = par;
    let v = |p: [f64; 3]| Vector3::new(p[0], p[1], p[2]);
    let mut e = EntityType::Line(Line::from_points(v(a), v(b)));
    e.common_mut().layer = camada.into();
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(CLASSE.into()));
    r.add_value(XDataValue::Integer16(VERSAO));
    r.add_value(XDataValue::String(peca.into()));
    r.add_value(XDataValue::String(parte.texto()));
    e.common_mut().extended_data.add_record(r);
    e
}

/// Apaga as linhas com o carimbo `CONCRETO_3D` (em lotes, até o primeiro com recusa). Devolve quantas saíram e se
/// alguma foi recusada.
fn apagar_anteriores(host: &mut dyn HostApi) -> (usize, bool) {
    let velhas: Vec<Handle> = {
        let leitor: &dyn HostApi = &*host;
        leitor
            .document()
            .entities()
            .map(|e| e.common().handle)
            .filter(|h| carimbo_do_concreto(leitor, *h).is_some())
            .collect()
    };
    let mut apagadas = 0usize;
    for lote in velhas.chunks(LOTE) {
        let resultado = host.remove_entities(lote.to_vec());
        apagadas += resultado.iter().filter(|ok| **ok).count();
        if resultado.len() != lote.len() || resultado.iter().any(|ok| !*ok) {
            return (apagadas, true);
        }
    }
    (apagadas, false)
}

/// Carimbo da aresta (classe, versão 1, id da peça e parte legível), ou `None` para qualquer outra entidade.
pub(crate) fn carimbo_do_concreto(host: &dyn HostApi, handle: Handle) -> Option<CarimboConcreto> {
    let r = host.read_record(handle, APP_XDATA)?;
    if !matches!(r.values.first(), Some(XDataValue::String(c)) if c == CLASSE) {
        return None;
    }
    if !matches!(r.values.get(1), Some(XDataValue::Integer16(v)) if *v == VERSAO) {
        return None;
    }
    let peca = match r.values.get(2) {
        Some(XDataValue::String(p)) if !p.is_empty() => p.clone(),
        _ => return None,
    };
    let parte = match r.values.get(3) {
        Some(XDataValue::String(t)) => Parte::de_texto(t)?,
        _ => return None,
    };
    Some(CarimboConcreto { peca, parte })
}

/// Mesma coordenada (por componente) a menos de `tol::COMPRIMENTO`.
fn mesmo_ponto(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter()
        .zip(b.iter())
        .all(|(x, y)| (x - y).abs() < tol::COMPRIMENTO)
}

/// Clique numa aresta do `TRS_CONCRETO3D`: `Ok(None)` se a entidade não tem o carimbo; senão `(índice da peça em
/// `pecas`, k)`, com `k` o sólido (a abertura vale o sólido 0 se a peça tem um só). A aresta tem de ser uma linha que
/// casa com uma aresta do sólido (ou do vão) guardado; senão, o erro de conferência (sem o prefixo do comando).
pub(crate) fn solido_do_clique(
    host: &dyn HostApi,
    handle: Handle,
    pecas: &[PecaConcreto],
) -> Result<Option<(usize, usize)>, String> {
    let Some(carimbo) = carimbo_do_concreto(host, handle) else {
        return Ok(None);
    };
    let indice = pecas
        .iter()
        .position(|p| p.id == carimbo.peca)
        .ok_or_else(|| NAO_CONFERE.to_owned())?;
    let peca = pecas.get(indice).ok_or_else(|| NAO_CONFERE.to_owned())?;
    let solido = match carimbo.parte {
        Parte::Solido(k) => peca.solidos.get(k),
        Parte::Abertura(j) => peca.aberturas.get(j),
    }
    .ok_or_else(|| NAO_CONFERE.to_owned())?;
    let Some(EntityType::Line(linha)) = host.document().get_entity(handle) else {
        return Err(NAO_CONFERE.to_owned());
    };
    let a = [linha.start.x, linha.start.y, linha.start.z];
    let b = [linha.end.x, linha.end.y, linha.end.z];
    let confere = arestas_do_solido(solido).iter().any(|[p, q]| {
        (mesmo_ponto(a, *p) && mesmo_ponto(b, *q)) || (mesmo_ponto(a, *q) && mesmo_ponto(b, *p))
    });
    if !confere {
        return Err(NAO_CONFERE.to_owned());
    }
    match carimbo.parte {
        Parte::Solido(k) => Ok(Some((indice, k))),
        Parte::Abertura(_) => {
            if peca.solidos.len() == 1 {
                Ok(Some((indice, 0)))
            } else {
                Err(format!(
                    "a aresta clicada é de um vão, e a peça tem {} sólidos; clique numa aresta do sólido",
                    peca.solidos.len()
                ))
            }
        }
    }
}

#[cfg(test)]
mod testes;

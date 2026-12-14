//! Contornos dos patamares da cava: leitura da polilinha fechada, o pedido montado pela janela e o
//! comando interativo que pede os cliques (`PegaContornos`).
//!
//! Sem `HostApi`: os callbacks de `InteractiveCommand` não o recebem. A polilinha é lida pelo
//! `Document` que o comando já tem em mãos (`contorno_da_polilinha`).

use civil_base::Ponto2;
use civil_cli::CavaDefinicao;
use civil_cli::formato::fixo;
use civil_secao::{VerticePolilinha, cordas_da_polilinha};
use ocs_plugin_api::host::{CommandStep, Document, EntityType, Handle, InteractiveCommand};

use crate::cava_janela::{COMANDO_EXECUTAR, PENDENTE_EXECUTAR};
use crate::importar_landxml::guardar;

/// De onde vem o contorno de uma linha da tabela de patamares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FonteLinha {
    /// Patamar novo: o contorno sai de um clique.
    Nova,
    /// Patamar já gravado, pelo índice (0-based) em `CavaDefinicao::patamares`.
    Gravado(usize),
    /// Polilinha pré-selecionada ao rodar o comando.
    Pre(Handle),
}

/// Uma linha da tabela, já validada pela janela.
#[derive(Debug, Clone)]
pub(crate) struct LinhaCava {
    /// Nome do patamar, aparado.
    pub nome: String,
    /// Cota em metros.
    pub cota: f64,
    /// Regularização em metros, zero se vazia.
    pub regularizacao: f64,
    /// De onde vem o contorno, se não houver clique.
    pub fonte: FonteLinha,
    /// Polilinha escolhida no clique (substitui a da fonte).
    pub clicado: Option<Handle>,
}

/// O que a janela pediu, validado e pronto para virar registro e desenho.
#[derive(Debug, Clone)]
pub(crate) struct PedidoCava {
    /// Registro da cava editada; `None` = cava nova.
    pub registro: Option<String>,
    /// Nome da cava antes da edição (para apagar a superfície antiga se mudou de nome).
    pub nome_antigo: Option<String>,
    /// Cava gravada lida com os vínculos já aplicados (cortes e contornos de origem).
    pub antigo: Option<CavaDefinicao>,
    /// Avisos da leitura dos vínculos, saem junto com o resultado.
    pub avisos: Vec<String>,
    /// Nome da cava, aparado.
    pub nome: String,
    /// Nome da superfície do terreno no desenho.
    pub terreno: String,
    /// Nome da superfície da rocha, se houver.
    pub rocha: Option<String>,
    /// Chaves do texto com valor digitado (taludes, bermas, malha), como texto aparado.
    pub chaves: Vec<(&'static str, String)>,
    /// Flecha da malha, em metros, para as cordas dos cliques.
    pub flecha: f64,
    /// Uma linha por patamar, na ordem da tabela.
    pub linhas: Vec<LinhaCava>,
}

/// Handle em texto: hexadecimal maiúsculo, como em `patamar.N.polilinha`.
pub(crate) fn handle_para_texto(handle: Handle) -> String {
    format!("{:X}", handle.value())
}

/// Handle lido do texto (hexadecimal). `None` se não for hexadecimal válido.
pub(crate) fn handle_do_texto(texto: &str) -> Option<Handle> {
    u64::from_str_radix(texto.trim(), 16).ok().map(Handle::new)
}

/// Número como o texto da cava: vírgula decimal e a menor representação que volta ao mesmo `f64`.
pub(crate) fn numero_texto(valor: f64) -> String {
    format!("{valor}").replace('.', ",")
}

/// Vértice `N; E`, o formato de `patamar.N.vertice`.
pub(crate) fn vertice_texto(ponto: Ponto2) -> String {
    format!("{}; {}", numero_texto(ponto.y), numero_texto(ponto.x))
}

/// Nome curto do tipo de entidade, para a mensagem de um clique recusado.
pub(crate) fn nome_tipo(entidade: &EntityType) -> &'static str {
    match entidade {
        EntityType::Line(_) => "Line",
        EntityType::Circle(_) => "Circle",
        EntityType::Arc(_) => "Arc",
        EntityType::Ellipse(_) => "Ellipse",
        EntityType::Polyline(_) => "Polyline",
        EntityType::Polyline2D(_) => "Polyline2D",
        EntityType::Polyline3D(_) => "Polyline3D",
        EntityType::LwPolyline(_) => "LwPolyline",
        EntityType::Text(_) => "Text",
        EntityType::Hatch(_) => "Hatch",
        EntityType::Spline(_) => "Spline",
        EntityType::Face3D(_) => "Face3D",
        EntityType::Extended(_) => "entidade do Civil 3D",
        _ => "entidade",
    }
}

/// `true` se a entidade do handle é uma `LwPolyline` fechada (o único contorno aceito).
pub(crate) fn e_polilinha_fechada(doc: &Document, handle: Handle) -> bool {
    matches!(doc.get_entity(handle), Some(EntityType::LwPolyline(p)) if p.is_closed)
}

/// Contorno de um patamar a partir da polilinha do handle: pontos `(E, N)` com os arcos em cordas
/// (flecha `flecha`) e o número de vértices da própria polilinha.
///
/// # Erros
/// Mensagens que citam o patamar: entidade inexistente, polilinha aberta, outro tipo de entidade
/// e cordas inválidas.
pub(crate) fn contorno_da_polilinha(
    doc: &Document,
    handle: Handle,
    flecha: f64,
    patamar: &str,
) -> Result<(Vec<Ponto2>, usize), String> {
    let Some(entidade) = doc.get_entity(handle) else {
        return Err(format!(
            "o contorno do patamar «{patamar}» não existe mais no desenho"
        ));
    };
    let linha = match entidade {
        EntityType::LwPolyline(p) if p.is_closed => p,
        EntityType::LwPolyline(_) => {
            return Err(format!(
                "o contorno do patamar «{patamar}» é uma polilinha aberta; feche a polilinha"
            ));
        }
        outro => {
            return Err(format!(
                "o contorno do patamar «{patamar}» é uma {}; use polilinha fechada",
                nome_tipo(outro)
            ));
        }
    };
    let vertices: Vec<VerticePolilinha> = linha
        .vertices
        .iter()
        .map(|v| VerticePolilinha {
            ponto: Ponto2::novo(v.location.x, v.location.y),
            bulge: v.bulge,
        })
        .collect();
    let pontos = cordas_da_polilinha(&vertices, true, flecha)
        .map_err(|erro| format!("o contorno do patamar «{patamar}» é inválido: {erro}"))?;
    Ok((pontos, vertices.len()))
}

/// Comando interativo que pede o clique de cada contorno que falta, na ordem da tabela.
///
/// Cada clique em objeto guarda o handle no patamar da vez; o último clique guarda o pedido completo
/// em `PENDENTE_EXECUTAR` (o prazo de 10 s começa ali) e manda o `TRS_CAVA_EXECUTAR`. Esc cancela
/// pela base e nada é gravado.
#[derive(Debug)]
pub(crate) struct PegaContornos {
    pedido: PedidoCava,
    faltam: Vec<usize>,
    atual: usize,
}

impl PegaContornos {
    /// Comando que pede os cliques das linhas `faltam` (índices em `pedido.linhas`).
    pub(crate) fn new(pedido: PedidoCava, faltam: Vec<usize>) -> Self {
        Self {
            pedido,
            faltam,
            atual: 0,
        }
    }

    /// Linha que o próximo clique vai preencher, se ainda falta alguma.
    fn da_vez(&self) -> Option<&LinhaCava> {
        self.faltam
            .get(self.atual)
            .and_then(|&i| self.pedido.linhas.get(i))
    }
}

impl InteractiveCommand for PegaContornos {
    fn prompt(&self) -> String {
        match self.da_vez() {
            Some(linha) => format!(
                "Clique o contorno do patamar «{}» (cota {}) [{} de {}]",
                linha.nome,
                fixo(linha.cota, 3),
                self.atual + 1,
                self.faltam.len()
            ),
            None => crate::cava::COMANDO_CAVA.into(),
        }
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn on_enter(&mut self) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        true
    }

    fn on_object_pick(&mut self, handle: Handle, _pt: [f64; 3]) -> CommandStep {
        if let Some(&i) = self.faltam.get(self.atual)
            && let Some(linha) = self.pedido.linhas.get_mut(i)
        {
            linha.clicado = Some(handle);
        }
        self.atual += 1;
        if self.atual < self.faltam.len() {
            return CommandStep::NeedPoint;
        }
        guardar(&PENDENTE_EXECUTAR, Ok(self.pedido.clone()));
        CommandStep::Dispatch(COMANDO_EXECUTAR.to_owned())
    }
}

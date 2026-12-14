//! `TRS_CAVASECAO` (D3): seleção das linhas de corte da cava, cortes pela cava e as seções desenhadas
//! ao lado dela (camada `TRS-CAVA-SECOES`), com a marca do nome de cada corte em planta (camada
//! `TRS-CAVA`).
//!
//! Fluxo: a escolha da cava (ou a única) abre `PegaLinhas`; o Enter guarda os handles e manda
//! `TRS_CAVASECAO_EXECUTAR`, que valida a seleção, calcula os cortes e desenha, num só grupo de
//! desfazer. Enter sem seleção redesenha os cortes gravados, relendo cada linha vinculada.

use std::sync::Mutex;

use civil_base::{Ponto2, tol};
use civil_cli::formato::fixo;
use civil_cli::{CavaDefinicao, CorteCalculado, CorteDaCava, ErroCli, ResultadoCava, cortar_cava};
use civil_secao::{VerticePolilinha, cordas_da_polilinha};
use civil_superficie::Superficie as _;
use ocs_plugin_api::host::{CommandStep, EntityType, Handle, HostApi, InteractiveCommand};

use crate::canal::avisos;
use crate::canal_escrita::{APP_XDATA, Camada, Desenhado, desenhar_no_grupo};
use crate::cava::{CAMADA_CAVA, CAMADA_CAVA_SECOES, COMANDO_SECAO};
use crate::cava_contorno::{handle_do_texto, handle_para_texto, nome_tipo};
use crate::cava_desenho::{apagar_em_lotes, e_carimbo_antigo};
use crate::cava_escolha::{
    Escolha, calcular_com_desenho, carregar, erro_versao_antiga, escolher, fonte_do_desenho,
    regravar, tirar_escolha, tirar_pendente,
};
use crate::cava_registro::ler_cava;
use crate::desenho_canal::{Forma, Peca};
use crate::importar_landxml::{Guarda, guardar};
use crate::painel::sem_repetir;

/// Comando interno: retoma a escolha de `TRS_CAVASECAO` e abre a seleção.
pub(crate) const COMANDO_SECAO_SELECIONAR: &str = "TRS_CAVASECAO_SELECIONAR";
/// Comando interno: valida a seleção (ou o último traçado) e desenha as seções.
pub(crate) const COMANDO_SECAO_EXECUTAR: &str = "TRS_CAVASECAO_EXECUTAR";
/// Rótulo do grupo de desfazer das seções.
const ROTULO_SECOES: &str = "TRSul: seções da cava";
/// Máximo de cortes válidos numa cava.
const MAX_CORTES: usize = 200;
/// Altura do texto da marca do corte em planta.
const ALTURA_MARCA: f64 = 2.0;
/// Altura do texto do título de cada célula.
const ALTURA_TITULO: f64 = 1.0;
/// Espaço entre a caixa da escavação e a 1ª célula, em metros.
const FOLGA_CELULAS: f64 = 20.0;
/// Espaço entre células, em metros.
const ESPACO_CELULAS: f64 = 10.0;
/// Letras dos nomes dos cortes: `A`..`Z`, depois `A1`..`Z1`, `A2`...
const LETRAS: &[u8; 26] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// Classes das seções e marcas desta cava (filtradas pelo registro no carimbo).
pub(crate) const CLASSES_SECOES: [&str; 6] = [
    "CAVA_SECAO_TERRENO",
    "CAVA_SECAO_ROCHA",
    "CAVA_SECAO_ESCAVACAO",
    "CAVA_SECAO_QUADRO",
    "CAVA_SECAO_TITULO",
    "CAVA_SECAO_MARCA",
];

/// Escolha pendente de `TRS_CAVASECAO` (registro).
static PENDENTE_ESCOLHA_SECAO: Guarda<String> = Mutex::new(None);
/// Seleção pendente, guardada no Enter (`TRS_CAVASECAO_EXECUTAR`).
static PENDENTE_SECAO: Guarda<PedidoSecao> = Mutex::new(None);

/// O que o Enter da seleção entrega: o registro da cava e os handles acumulados.
#[derive(Debug, Clone)]
struct PedidoSecao {
    registro: String,
    handles: Vec<Handle>,
}

/// Nome do corte de índice `indice` (0-based): `A`..`Z`, depois `A1`..`Z1`, `A2`...
pub(crate) fn nome_do_corte(indice: usize) -> String {
    let letra = LETRAS.get(indice % 26).map_or('?', |b| char::from(*b));
    match indice / 26 {
        0 => letra.to_string(),
        ciclo => format!("{letra}{ciclo}"),
    }
}

/// Comprimento de uma polilinha em planta (soma dos trechos).
fn comprimento(pontos: &[Ponto2]) -> f64 {
    pontos
        .windows(2)
        .map(|w| match w {
            [a, b] => a.distancia(*b),
            _ => 0.0,
        })
        .sum()
}

/// Seleção de linhas de corte. Acumula os conjuntos que a base entrega (sem repetir, na ordem de
/// chegada); o Enter guarda o pedido e manda `TRS_CAVASECAO_EXECUTAR`. Esc cancela sem gravar.
#[derive(Debug)]
pub(crate) struct PegaLinhas {
    registro: String,
    nome: String,
    handles: Vec<Handle>,
}

impl PegaLinhas {
    /// Seleção da cava `registro` (nome `nome`), ainda sem linhas.
    pub(crate) fn new(registro: &str, nome: &str) -> Self {
        Self {
            registro: registro.to_owned(),
            nome: nome.to_owned(),
            handles: Vec::new(),
        }
    }
}

impl InteractiveCommand for PegaLinhas {
    fn prompt(&self) -> String {
        format!(
            "Selecione as linhas de corte da cava «{}» (Enter encerra; Enter sem seleção redesenha os cortes gravados)",
            self.nome
        )
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn is_selection_gathering(&self) -> bool {
        true
    }

    fn accepts_drag_selection(&self) -> bool {
        true
    }

    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CommandStep {
        for h in handles {
            if !self.handles.contains(&h) {
                self.handles.push(h);
            }
        }
        CommandStep::NeedPoint
    }

    fn on_enter(&mut self) -> CommandStep {
        guardar(
            &PENDENTE_SECAO,
            Ok(PedidoSecao {
                registro: self.registro.clone(),
                handles: self.handles.clone(),
            }),
        );
        CommandStep::Dispatch(COMANDO_SECAO_EXECUTAR.to_owned())
    }
}

/// Comando `TRS_CAVASECAO`: escolhe a cava (ou usa a única) e abre a seleção.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    match escolher(
        host,
        COMANDO_SECAO,
        COMANDO_SECAO_SELECIONAR,
        &PENDENTE_ESCOLHA_SECAO,
    ) {
        Escolha::Erro(motivo) => host.push_error(&motivo),
        Escolha::Janela => {}
        Escolha::Direta(registro) => selecionar(host, &registro),
    }
}

/// Comando interno `TRS_CAVASECAO_SELECIONAR`: retoma a escolha e abre a seleção.
pub(crate) fn selecionar_escolhida(host: &mut dyn HostApi) {
    if let Some(registro) = tirar_escolha(host, COMANDO_SECAO, &PENDENTE_ESCOLHA_SECAO) {
        selecionar(host, &registro);
    }
}

/// Abre a seleção da cava, se ela é do desenho (registro antigo `CAVA` dá erro, sem mudar nada).
fn selecionar(host: &mut dyn HostApi, registro: &str) {
    let def = match ler_cava(&*host, registro) {
        Ok(def) => def,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_SECAO}: {motivo}"));
            return;
        }
    };
    if !fonte_do_desenho(&def) {
        host.push_error(&erro_versao_antiga(COMANDO_SECAO, registro));
        return;
    }
    let nome = def.nome.clone().unwrap_or_else(|| registro.to_owned());
    host.start_interactive(Box::new(PegaLinhas::new(registro, &nome)));
}

/// Resultado de classificar um handle da seleção.
#[derive(Debug, Clone)]
enum Linha {
    /// Entidade do próprio plugin (carimbo `TRSUL_CIVIL`): ignorada em silêncio.
    Silenciosa,
    /// Linha de corte válida, com os vértices `(E, N)`.
    Valida(Vec<Ponto2>),
    /// Recusada, com o aviso.
    Recusada(String),
}

/// Classifica o handle: carimbo do plugin, `Line`, `LwPolyline` aberta (arcos viram cordas), ou
/// recusa com o aviso do item 4.3.
fn classificar_linha(host: &dyn HostApi, handle: Handle, flecha: f64) -> Linha {
    if host.read_record(handle, APP_XDATA).is_some() {
        return Linha::Silenciosa;
    }
    let sem_comprimento = || Linha::Recusada("corte ignorado: linha sem comprimento".to_owned());
    match host.document().get_entity(handle) {
        Some(EntityType::Line(l)) => {
            let a = Ponto2::novo(l.start.x, l.start.y);
            let b = Ponto2::novo(l.end.x, l.end.y);
            if a.distancia(b) <= tol::COMPRIMENTO {
                sem_comprimento()
            } else {
                Linha::Valida(vec![a, b])
            }
        }
        Some(EntityType::LwPolyline(p)) if !p.is_closed => {
            let vertices: Vec<VerticePolilinha> = p
                .vertices
                .iter()
                .map(|v| VerticePolilinha {
                    ponto: Ponto2::novo(v.location.x, v.location.y),
                    bulge: v.bulge,
                })
                .collect();
            match cordas_da_polilinha(&vertices, false, flecha) {
                Ok(pontos) if comprimento(&pontos) > tol::COMPRIMENTO => Linha::Valida(pontos),
                _ => sem_comprimento(),
            }
        }
        Some(EntityType::LwPolyline(_)) => Linha::Recusada(
            "corte ignorado: polilinha fechada (use linha ou polilinha aberta)".to_owned(),
        ),
        Some(outro) => Linha::Recusada(format!(
            "corte ignorado: {} (use linha ou polilinha aberta)",
            nome_tipo(outro)
        )),
        None => Linha::Recusada("corte ignorado: entidade não existe mais".to_owned()),
    }
}

/// Valida a seleção: `(cortes válidos na ordem, avisos)`. Entidades do plugin não geram aviso.
fn validar_selecao(
    host: &dyn HostApi,
    handles: &[Handle],
    flecha: f64,
) -> (Vec<(Handle, Vec<Ponto2>)>, Vec<String>) {
    let mut validas = Vec::new();
    let mut avisos_v = Vec::new();
    for &h in handles {
        match classificar_linha(host, h, flecha) {
            Linha::Silenciosa => {}
            Linha::Valida(vertices) => validas.push((h, vertices)),
            Linha::Recusada(aviso) => avisos_v.push(aviso),
        }
    }
    (validas, avisos_v)
}

/// Cortes gravados relidos (Enter sem seleção): a linha vinculada, se ainda é linha válida, dá os
/// vértices novos; senão fica a cópia gravada, com aviso.
fn releitura(
    host: &dyn HostApi,
    gravados: &[CorteDaCava],
    flecha: f64,
    avisos_v: &mut Vec<String>,
) -> Vec<CorteDaCava> {
    let mut saida = Vec::with_capacity(gravados.len());
    for c in gravados {
        let viva = c
            .linha
            .as_deref()
            .and_then(handle_do_texto)
            .map(|h| classificar_linha(host, h, flecha));
        match viva {
            Some(Linha::Valida(vertices)) => saida.push(CorteDaCava {
                nome: c.nome.clone(),
                linha: c.linha.clone(),
                vertices,
            }),
            _ => {
                avisos_v.push(format!(
                    "linha do corte «{}» não existe mais; usando o último traçado gravado",
                    c.nome
                ));
                saida.push(c.clone());
            }
        }
    }
    saida
}

/// `true` se os dois conjuntos de cortes têm os mesmos nomes, linhas e vértices (tolerância).
fn cortes_iguais(a: &[CorteDaCava], b: &[CorteDaCava]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.nome == y.nome
                && x.linha == y.linha
                && x.vertices.len() == y.vertices.len()
                && x.vertices.iter().zip(&y.vertices).all(|(p, q)| {
                    (p.x - q.x).abs() <= tol::COMPRIMENTO && (p.y - q.y).abs() <= tol::COMPRIMENTO
                })
        })
}

/// Comando interno `TRS_CAVASECAO_EXECUTAR`: valida a seleção (ou relê os cortes gravados), calcula
/// os cortes e desenha as seções num só grupo de desfazer.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let Some(pedido) = tirar_pendente(
        host,
        COMANDO_SECAO,
        &PENDENTE_SECAO,
        "nenhuma seleção pendente",
        "a seleção venceu",
    ) else {
        return;
    };
    let carga = match carregar(&*host, &pedido.registro) {
        Ok(c) => c,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_SECAO}: {motivo}"));
            return;
        }
    };
    if !fonte_do_desenho(&carga.def) {
        host.push_error(&erro_versao_antiga(COMANDO_SECAO, &pedido.registro));
        return;
    }
    let flecha = carga.def.parametros.flecha;
    let mut avisos_v = carga.avisos.clone();

    let novos: Vec<CorteDaCava> = if pedido.handles.is_empty() {
        if carga.def.cortes.is_empty() {
            host.push_error(&format!("{COMANDO_SECAO}: selecione ao menos uma linha"));
            return;
        }
        releitura(&*host, &carga.def.cortes, flecha, &mut avisos_v)
    } else {
        let (validas, avisos_sel) = validar_selecao(&*host, &pedido.handles, flecha);
        avisos_v.extend(avisos_sel);
        if validas.is_empty() {
            avisos(host, &sem_repetir(&[avisos_v.as_slice()]));
            host.push_error(&format!("{COMANDO_SECAO}: selecione ao menos uma linha"));
            return;
        }
        if validas.len() > MAX_CORTES {
            avisos(host, &sem_repetir(&[avisos_v.as_slice()]));
            host.push_error(&format!(
                "{COMANDO_SECAO}: no máximo {MAX_CORTES} cortes por cava"
            ));
            return;
        }
        validas
            .into_iter()
            .enumerate()
            .map(|(i, (handle, vertices))| CorteDaCava {
                nome: nome_do_corte(i),
                linha: Some(handle_para_texto(handle)),
                vertices,
            })
            .collect()
    };

    let cortes_mudaram = !cortes_iguais(&novos, &carga.def.cortes);
    let mut def = carga.def.clone();
    def.cortes = novos.clone();
    let cava_nome = def.nome.clone().unwrap_or_else(|| pedido.registro.clone());

    let entradas: Vec<(String, Vec<Ponto2>)> = novos
        .iter()
        .map(|c| (c.nome.clone(), c.vertices.clone()))
        .collect();
    let calculado = calcular_com_desenho(
        host,
        &carga.def,
        "cortando seções da cava",
        move |res: &ResultadoCava| {
            let mut saida = Vec::with_capacity(entradas.len());
            for (nome, vertices) in &entradas {
                let corte = cortar_cava(res, vertices)
                    .map_err(|e| ErroCli::dados(format!("corte «{nome}»: {}", e.mensagem)))?;
                saida.push(corte);
            }
            Ok(saida)
        },
    );
    let (res, calculados) = match calculado {
        Ok(par) => par,
        Err(falha) => {
            let mut todos = avisos_v.clone();
            todos.extend(falha.avisos.iter().cloned());
            avisos(host, &sem_repetir(&[todos.as_slice()]));
            host.push_error(&format!("{COMANDO_SECAO}: {}", falha.motivo));
            return;
        }
    };
    let pecas = match pecas_das_secoes(&cava_nome, &res, &novos, &calculados) {
        Ok(p) => p,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_SECAO}: {motivo}"));
            return;
        }
    };

    let mut mudou = false;
    host.begin_undo_group(ROTULO_SECOES);
    let gravado = gravar_secoes(
        host,
        &pedido.registro,
        &def,
        cortes_mudaram || carga.mudou,
        &pecas,
        &mut mudou,
    );
    host.end_undo_group();
    if gravado.is_ok() || mudou {
        host.set_dirty();
    }

    avisos_v.extend(res.avisos.iter().cloned());
    match gravado {
        Err(motivo) => {
            avisos(host, &sem_repetir(&[avisos_v.as_slice()]));
            host.push_error(&format!("{COMANDO_SECAO}: {motivo}"));
        }
        Ok(desenhado) => {
            avisos_v.extend(desenhado.avisos);
            avisos(host, &sem_repetir(&[avisos_v.as_slice()]));
            host.push_info(&format!(
                "{COMANDO_SECAO}: cava «{cava_nome}»: {} corte(s) desenhado(s) na camada {CAMADA_CAVA_SECOES}",
                novos.len()
            ));
        }
    }
}

/// Apaga todas as seções antigas do desenho (carimbo de 2 valores das classes `CLASSES_SECOES`), em
/// lotes. Nunca toca nas seções de uma cava nova (carimbo com o registro, 3 valores) nem em outras
/// classes `CAVA_*` de 2 valores (`CAVA_CONTORNO` etc. são da migração do `TRS_CAVA`).
fn apagar_secoes_antigas(host: &mut dyn HostApi, mudou: &mut bool) -> Result<(), String> {
    let velhas: Vec<Handle> = {
        let leitor: &dyn HostApi = &*host;
        leitor
            .document()
            .entities()
            .map(|e| e.common().handle)
            .filter(|h| e_carimbo_antigo(leitor, *h, &CLASSES_SECOES))
            .collect()
    };
    if apagar_em_lotes(host, &velhas, mudou) {
        Ok(())
    } else {
        Err("não foi possível apagar as seções antigas (camada travada?)".to_owned())
    }
}

/// Corpo do grupo de desfazer: regrava o XRecord (se os cortes ou o vínculo mudaram), apaga as
/// seções antigas (carimbo de 2 valores) e as desta cava, e desenha as novas.
fn gravar_secoes(
    host: &mut dyn HostApi,
    registro: &str,
    def: &CavaDefinicao,
    regravar_xrecord: bool,
    pecas: &[Peca],
    mudou: &mut bool,
) -> Result<Desenhado, String> {
    if regravar_xrecord {
        regravar(host, registro, def)?;
        *mudou = true;
    }
    apagar_secoes_antigas(host, mudou)?;
    let camadas: [Camada; 2] = [(CAMADA_CAVA_SECOES, false), (CAMADA_CAVA, false)];
    desenhar_no_grupo(
        host,
        &CLASSES_SECOES,
        Some(registro),
        pecas,
        &camadas,
        // Comprimento de hachura: não se aplica às seções (sem efeito aqui).
        FOLGA_CELULAS,
        // Classe das faces 3D da seção e classe do terreno final: nenhuma delas se desenha aqui.
        "CAVA_SECAO_ESCAVACAO",
        "",
        mudou,
    )
}

/// Peças das seções: uma célula por corte, em fila ao lado da escavação (à direita, na ordem dos
/// cortes), e a marca do nome nos dois extremos de cada corte em planta.
fn pecas_das_secoes(
    cava: &str,
    res: &ResultadoCava,
    cortes: &[CorteDaCava],
    calculados: &[CorteCalculado],
) -> Result<Vec<Peca>, String> {
    let esc = res.cava.escavacao();
    let Some(lim) = esc.limite() else {
        return Err("a superfície de escavação da cava está vazia".to_owned());
    };
    let og = esc.origem();
    let (x0, y0, x1, y1) = (lim.min().x, lim.min().y, lim.max().x, lim.max().y);
    let globais =
        [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| og.para_global2(Ponto2::novo(x, y)));
    let e_max = globais
        .iter()
        .map(|p| p.x)
        .fold(f64::NEG_INFINITY, f64::max);
    let n_min = globais.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);

    let mut z_min = f64::INFINITY;
    let mut z_max = f64::NEG_INFINITY;
    // Começa em 1,0 de propósito: a largura mínima da célula é 11 m (`s_max + 10`, arredondado para
    // cima), mesmo quando nenhum perfil passa de 1 m de afastamento.
    let mut s_max = 1.0_f64;
    for c in calculados {
        for p in c
            .terreno
            .iter()
            .flatten()
            .chain(c.rocha.iter().flatten())
            .chain(c.escavacao.iter().flatten())
        {
            s_max = s_max.max(p.x);
            z_min = z_min.min(p.y);
            z_max = z_max.max(p.y);
        }
    }
    if !z_min.is_finite() || !z_max.is_finite() {
        z_min = 0.0;
        z_max = 10.0;
    }

    let largura = (s_max + ESPACO_CELULAS).ceil();
    let altura = ((z_max - z_min) + 8.0).ceil().max(10.0);
    let passo = largura + ESPACO_CELULAS;
    let (ox0, oy) = (e_max + FOLGA_CELULAS, n_min);

    let mut pecas = Vec::new();
    for (i, (corte, calc)) in cortes.iter().zip(calculados).enumerate() {
        let ox = ox0 + i as f64 * passo;
        let map_pt = move |p: Ponto2| [ox + 5.0 + p.x, oy + 4.0 + (p.y - z_min)];
        pecas.push(Peca {
            classe: "CAVA_SECAO_QUADRO",
            camada: CAMADA_CAVA_SECOES,
            estaca: None,
            lado: None,
            forma: Forma::Poli2d {
                pontos: vec![
                    [ox, oy],
                    [ox + largura, oy],
                    [ox + largura, oy + altura],
                    [ox, oy + altura],
                ],
                fechada: true,
            },
        });
        let titulo = format!(
            "Corte {} – cava «{cava}» – área de corte {} m²",
            corte.nome,
            fixo(calc.area_corte, 2)
        );
        pecas.push(Peca {
            classe: "CAVA_SECAO_TITULO",
            camada: CAMADA_CAVA_SECOES,
            estaca: None,
            lado: None,
            forma: Forma::Texto {
                ponto: [ox + 2.0, oy + altura + 1.5, 0.0],
                altura: ALTURA_TITULO,
                rotacao: 0.0,
                valor: titulo,
            },
        });
        for (classe, perfis) in [
            ("CAVA_SECAO_TERRENO", &calc.terreno),
            ("CAVA_SECAO_ROCHA", &calc.rocha),
            ("CAVA_SECAO_ESCAVACAO", &calc.escavacao),
        ] {
            for linha in perfis.iter().filter(|l| l.len() >= 2) {
                pecas.push(Peca {
                    classe,
                    camada: CAMADA_CAVA_SECOES,
                    estaca: None,
                    lado: None,
                    forma: Forma::Poli2d {
                        pontos: linha.iter().copied().map(map_pt).collect(),
                        fechada: false,
                    },
                });
            }
        }
        if let (Some(primeiro), Some(ultimo)) = (corte.vertices.first(), corte.vertices.last()) {
            for v in [primeiro, ultimo] {
                pecas.push(Peca {
                    classe: "CAVA_SECAO_MARCA",
                    camada: CAMADA_CAVA,
                    estaca: None,
                    lado: None,
                    forma: Forma::Texto {
                        ponto: [v.x, v.y, 0.0],
                        altura: ALTURA_MARCA,
                        rotacao: 0.0,
                        valor: corte.nome.clone(),
                    },
                });
            }
        }
    }
    Ok(pecas)
}

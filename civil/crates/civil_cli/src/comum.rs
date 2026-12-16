//! Partes comuns aos comandos `volumes` e `hidraulica`: ler o projeto e o LandXML, escolher
//! superfícies, eixo e perfil por nome, montar as estacas e calcular o corredor.

use std::fmt;
use std::fs;
use std::path::Path;

use civil_alinhamento::{AvisoEixo, EixoPlanta, ElementoPlanta, PerfilProjeto, estacas_de_calculo};
use civil_base::{ErroCivil, Estaca, Material, Talude, TipoTalude, tol};
use civil_landxml::{AlinhamentoLido, ArquivoLandXml, Ignorado, PerfilLido, SuperficieLida};
use civil_secao::{
    AvisoCorredor, Bermas, Corredor, ErroNoCorredor, ParametrosLado, Revestimento, SecaoTipoCanal,
};
use civil_superficie::{AvisosTin, Tin};

use crate::formato::{CASAS_ANGULO, CASAS_FINAS, CASAS_METRICAS, fixo};
use crate::projeto::{Fonte, ParametrosDoLado, Projeto, TipoProjeto};

/// Número máximo de estacas de um cálculo (100 km a cada metro). Acima disso o corredor
/// levaria minutos e centenas de MB: o programa recusa e pede um intervalo maior.
pub const MAX_ESTACAS: usize = 100_000;

/// Erro de um comando: código de saída (1 erro nos dados, 2 uso errado), mensagem em português
/// e, se o comando já tinha um resultado parcial, o que foi calculado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroCli {
    /// Código de saída: 1 para erro nos dados, 2 para uso errado.
    pub codigo: u8,
    /// Mensagem, sem o prefixo `erro:`.
    pub mensagem: String,
    /// Resultado parcial para a saída padrão (vazio na maioria dos erros).
    pub parcial: String,
    /// Avisos já conhecidos quando o erro aconteceu (por exemplo os da leitura do projeto),
    /// sem o prefixo `aviso:`; saem na saída de erro antes do `erro:`.
    pub avisos: Vec<String>,
}

impl ErroCli {
    /// Erro nos dados (código 1).
    pub fn dados(mensagem: impl Into<String>) -> Self {
        ErroCli {
            codigo: 1,
            mensagem: mensagem.into(),
            parcial: String::new(),
            avisos: Vec::new(),
        }
    }

    /// Uso errado da linha de comando (código 2).
    pub fn uso(mensagem: impl Into<String>) -> Self {
        ErroCli {
            codigo: 2,
            mensagem: mensagem.into(),
            parcial: String::new(),
            avisos: Vec::new(),
        }
    }
}

impl ErroCli {
    /// Põe `anteriores` (avisos que já existiam) antes dos avisos que o erro já leva.
    pub(crate) fn com_avisos_antes(mut self, anteriores: &[String]) -> Self {
        let mut todos = anteriores.to_vec();
        todos.append(&mut self.avisos);
        self.avisos = todos;
        self
    }
}

impl fmt::Display for ErroCli {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.mensagem)
    }
}

impl std::error::Error for ErroCli {}

/// Resultado de um comando: o CSV e os avisos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Corpo {
    /// Texto para a saída padrão (CSV).
    pub csv: String,
    /// Avisos, um por item, sem o prefixo `aviso:`.
    pub avisos: Vec<String>,
}

/// Escreve a estaca no formato `E 12+7,350`, com a estaca de `comprimento` m (chave
/// `estacas.comprimento`, nunca o intervalo de cálculo); se não der, em metros.
pub fn estaca_texto(e: Estaca, comprimento: f64) -> String {
    e.formatar(comprimento)
        .unwrap_or_else(|_| format!("{} m", fixo(e.metros(), CASAS_METRICAS)))
}

/// Lê um arquivo de texto UTF-8.
pub(crate) fn ler_texto(caminho: &Path, o_que: &str) -> Result<String, ErroCli> {
    fs::read_to_string(caminho).map_err(|e| {
        ErroCli::dados(format!(
            "não foi possível ler {o_que} «{}»: {e}",
            caminho.display()
        ))
    })
}

/// Lê o `projeto.txt` no caminho dado.
pub(crate) fn ler_projeto(caminho: &str) -> Result<Projeto, ErroCli> {
    let caminho = Path::new(caminho);
    let texto = ler_texto(caminho, "o projeto")?;
    let pasta = caminho
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Projeto::ler(&texto, pasta).map_err(|e| ErroCli::dados(format!("{}: {e}", caminho.display())))
}

pub(crate) fn nomes<'a>(it: impl Iterator<Item = &'a str>) -> String {
    let v: Vec<String> = it.map(|n| format!("«{n}»")).collect();
    if v.is_empty() {
        "(nenhum)".to_owned()
    } else {
        v.join(", ")
    }
}

/// Escolhe a superfície pelo nome; erro lista os nomes que existem.
pub(crate) fn superficie<'a>(
    arquivo: &'a ArquivoLandXml,
    nome: &str,
    chave: &str,
) -> Result<&'a SuperficieLida, ErroCli> {
    arquivo
        .superficies
        .iter()
        .find(|s| s.nome == nome)
        .ok_or_else(|| {
            ErroCli::dados(format!(
                "`{chave}`: a superfície «{nome}» não existe no LandXML; existentes: {}",
                nomes(arquivo.superficies.iter().map(|s| s.nome.as_str()))
            ))
        })
}

/// Erro do eixo ou do perfil escolhido que `ler_tolerante` pulou. Diz qual item foi e o motivo
/// que `ler` daria (com o caminho do arquivo, como nos outros erros de leitura).
fn erro_ignorado(caminho: &Path, i: &Ignorado) -> ErroCli {
    match &i.perfil {
        None => ErroCli::dados(format!(
            "`eixo`: o alinhamento «{}» foi ignorado na leitura: {}: {}",
            i.alinhamento,
            caminho.display(),
            i.erro
        )),
        Some(p) => ErroCli::dados(format!(
            "`perfil`: o perfil «{p}» do alinhamento «{}» foi ignorado na leitura: {}: {}",
            i.alinhamento,
            caminho.display(),
            i.erro
        )),
    }
}

/// Alinhamentos que `ler_tolerante` pulou (os `Ignorado` sem perfil).
fn alinhamentos_ignorados(arquivo: &ArquivoLandXml) -> Vec<&Ignorado> {
    arquivo
        .ignorados
        .iter()
        .filter(|i| i.perfil.is_none())
        .collect()
}

/// Perfis que `ler_tolerante` pulou no alinhamento `alinhamento`.
fn perfis_ignorados<'a>(arquivo: &'a ArquivoLandXml, alinhamento: &str) -> Vec<&'a Ignorado> {
    arquivo
        .ignorados
        .iter()
        .filter(|i| i.alinhamento == alinhamento && i.perfil.is_some())
        .collect()
}

/// Escolhe o alinhamento pelo nome ou, sem nome, o único do arquivo. Quem foi pulado por
/// `ler_tolerante` conta como item: escolhido, dá o erro dele.
pub(crate) fn alinhamento<'a>(
    arquivo: &'a ArquivoLandXml,
    nome: Option<&str>,
    caminho: &Path,
) -> Result<&'a AlinhamentoLido, ErroCli> {
    let ignorados = alinhamentos_ignorados(arquivo);
    let lista = nomes(
        arquivo
            .alinhamentos
            .iter()
            .map(|a| a.nome.as_str())
            .chain(ignorados.iter().map(|i| i.alinhamento.as_str())),
    );
    match nome {
        Some(n) => {
            // Nome repetido (lido ou ignorado) deixa a escolha ambígua. Sem nome, o único item
            // não se repete: com um só, não há o que comparar.
            let repetidos = arquivo.alinhamentos.iter().filter(|a| a.nome == n).count()
                + ignorados.iter().filter(|i| i.alinhamento == n).count();
            if repetidos > 1 {
                return Err(ErroCli::dados(format!(
                    "`eixo`: nome de alinhamento repetido no LandXML: «{n}»"
                )));
            }
            if let Some(i) = ignorados.iter().find(|i| i.alinhamento == n) {
                return Err(erro_ignorado(caminho, i));
            }
            arquivo
                .alinhamentos
                .iter()
                .find(|a| a.nome == n)
                .ok_or_else(|| {
                    ErroCli::dados(format!(
                        "`eixo`: o alinhamento «{n}» não existe no LandXML; existentes: {lista}"
                    ))
                })
        }
        None => match (arquivo.alinhamentos.as_slice(), ignorados.as_slice()) {
            ([unico], []) => Ok(unico),
            ([], [unico]) => Err(erro_ignorado(caminho, unico)),
            ([], []) => Err(ErroCli::dados("o LandXML não tem alinhamento")),
            _ => Err(ErroCli::dados(format!(
                "o LandXML tem mais de um alinhamento: informe `eixo`; existentes: {lista}"
            ))),
        },
    }
}

/// Escolhe o perfil pelo nome ou, sem nome, o único do alinhamento. Quem foi pulado por
/// `ler_tolerante` conta como item: escolhido, dá o erro dele.
pub(crate) fn perfil<'a>(
    arquivo: &ArquivoLandXml,
    al: &'a AlinhamentoLido,
    nome: Option<&str>,
    caminho: &Path,
) -> Result<&'a PerfilLido, ErroCli> {
    // Só os perfis ignorados do alinhamento escolhido. Nome de alinhamento repetido já falhou em
    // `alinhamento`, então `al.nome` identifica um único alinhamento.
    let ignorados = perfis_ignorados(arquivo, &al.nome);
    let lista = nomes(
        al.perfis
            .iter()
            .map(|p| p.nome.as_str())
            .chain(ignorados.iter().filter_map(|i| i.perfil.as_deref())),
    );
    match nome {
        Some(n) => {
            // Nome repetido (lido ou ignorado) deixa a escolha ambígua, como no alinhamento.
            let repetidos = al.perfis.iter().filter(|p| p.nome == n).count()
                + ignorados
                    .iter()
                    .filter(|i| i.perfil.as_deref() == Some(n))
                    .count();
            if repetidos > 1 {
                return Err(ErroCli::dados(format!(
                    "`perfil`: nome de perfil repetido no alinhamento «{}» do LandXML: «{n}»",
                    al.nome
                )));
            }
            if let Some(i) = ignorados.iter().find(|i| i.perfil.as_deref() == Some(n)) {
                return Err(erro_ignorado(caminho, i));
            }
            al.perfis.iter().find(|p| p.nome == n).ok_or_else(|| {
                ErroCli::dados(format!(
                    "`perfil`: o perfil «{n}» não existe no alinhamento «{}»; existentes: {lista}",
                    al.nome
                ))
            })
        }
        None => match (al.perfis.as_slice(), ignorados.as_slice()) {
            ([unico], []) => Ok(unico),
            ([], [unico]) => Err(erro_ignorado(caminho, unico)),
            ([], []) => Err(ErroCli::dados(format!(
                "o alinhamento «{}» não tem perfil de projeto",
                al.nome
            ))),
            _ => Err(ErroCli::dados(format!(
                "o alinhamento «{}» tem mais de um perfil: informe `perfil`; existentes: {lista}",
                al.nome
            ))),
        },
    }
}

/// Estacas de cálculo (as de `estacas_de_calculo`) recortadas por `estacas.inicio` e
/// `estacas.fim`; início e fim entram como estacas também.
fn estacas(
    eixo: &EixoPlanta,
    perfil: &PerfilProjeto,
    projeto: &Projeto,
) -> Result<Vec<Estaca>, ErroCli> {
    let todas = estacas_de_calculo(eixo, perfil, projeto.intervalo)
        .map_err(|e| ErroCli::dados(format!("`estacas.intervalo`: {e}")))?;
    let (Some(primeira), Some(ultima)) = (todas.first(), todas.last()) else {
        return Err(ErroCli::dados(
            "o eixo e o perfil não se sobrepõem em nenhuma estaca",
        ));
    };
    let (a, b) = (primeira.metros(), ultima.metros());
    // Trecho comum de comprimento zero: o eixo e o perfil só se encostam num ponto.
    if b - a <= tol::COMPRIMENTO {
        return Err(ErroCli::dados(format!(
            "o eixo e o perfil se sobrepõem só num ponto (estaca {})",
            estaca_texto(*primeira, projeto.comprimento_estaca)
        )));
    }
    let intervalo_comum = format!(
        "{} a {}",
        estaca_texto(*primeira, projeto.comprimento_estaca),
        estaca_texto(*ultima, projeto.comprimento_estaca)
    );
    let limite = |chave: &str, dado: Option<Estaca>, padrao: f64| -> Result<f64, ErroCli> {
        match dado {
            None => Ok(padrao),
            Some(e) if e.metros() >= a - tol::COMPRIMENTO && e.metros() <= b + tol::COMPRIMENTO => {
                Ok(e.metros().max(a).min(b))
            }
            Some(e) => Err(ErroCli::dados(format!(
                "`{chave}` ({}) fica fora do trecho comum do eixo e do perfil ({intervalo_comum})",
                estaca_texto(e, projeto.comprimento_estaca)
            ))),
        }
    };
    let inicio = limite("estacas.inicio", projeto.estaca_inicio, a)?;
    let fim = limite("estacas.fim", projeto.estaca_fim, b)?;
    if fim - inicio <= tol::COMPRIMENTO {
        return Err(ErroCli::dados(
            "`estacas.fim` deve ser maior que `estacas.inicio`",
        ));
    }
    let mut v: Vec<f64> = Vec::new();
    v.push(inicio);
    v.extend(
        todas
            .iter()
            .map(|e| e.metros())
            .filter(|&e| e > inicio + tol::COMPRIMENTO && e < fim - tol::COMPRIMENTO),
    );
    v.push(fim);
    if v.len() > MAX_ESTACAS {
        return Err(ErroCli::dados(format!(
            "{} estacas passam do limite de {MAX_ESTACAS}: aumente `estacas.intervalo` ou \
             recorte com `estacas.inicio` e `estacas.fim`",
            v.len()
        )));
    }
    Ok(v.into_iter().map(Estaca).collect())
}

fn parametros_do_lado(p: &ParametrosDoLado) -> Result<ParametrosLado, ErroCivil> {
    Ok(ParametrosLado {
        talude_rocha: Talude::novo(p.talude_rocha, TipoTalude::Corte, Material::Rocha)?,
        bermas_rocha: Bermas {
            altura: p.berma_rocha_altura,
            largura: p.berma_rocha_largura,
        },
        largura_transicao: p.largura_transicao,
        talude_solo: Talude::novo(p.talude_solo, TipoTalude::Corte, Material::Solo)?,
        bermas_solo: Bermas {
            altura: p.berma_solo_altura,
            largura: p.berma_solo_largura,
        },
        talude_aterro: Talude::novo(p.talude_aterro, TipoTalude::Aterro, Material::Solo)?,
    })
}

fn secao_tipo(projeto: &Projeto) -> Result<SecaoTipoCanal, ErroCivil> {
    let revestimento = projeto.revestimento.as_ref().map(|r| Revestimento {
        espessura_fundo: r.espessura_fundo,
        espessura_taludes: r.espessura_taludes,
        altura: r.altura,
        material: r.material.clone(),
    });
    SecaoTipoCanal::nova(
        projeto.largura_fundo,
        parametros_do_lado(&projeto.esquerdo)?,
        parametros_do_lado(&projeto.direito)?,
        revestimento,
        projeto.faixa_busca,
    )
}

/// Erro do corredor com a estaca (formatada e em metros) e o lado.
pub(crate) fn descrever_erro_do_corredor(e: &ErroNoCorredor, comprimento: f64) -> String {
    let mut t = e.erro.to_string();
    if let Some(est) = e.estaca {
        t.push_str(&format!(
            " na estaca {} ({} m)",
            estaca_texto(est, comprimento),
            fixo(est.metros(), CASAS_METRICAS)
        ));
    }
    if let Some(est) = e.outra_estaca {
        t.push_str(&format!(" e na estaca {}", estaca_texto(est, comprimento)));
    }
    if let Some(l) = e.lado {
        t.push_str(&format!(", {l}"));
    }
    t
}

pub(crate) fn aviso_do_eixo(a: &AvisoEixo, comprimento: f64) -> String {
    match a {
        AvisoEixo::QuebraDeDirecao { estaca, angulo } => format!(
            "eixo com quebra de direção de {} graus na estaca {}",
            fixo(angulo.to_degrees(), CASAS_ANGULO),
            estaca_texto(*estaca, comprimento)
        ),
        _ => "aviso do eixo não descrito".to_owned(),
    }
}

/// Texto de um aviso do corredor, com as estacas no formato do projeto (`E 12+7,350`), como os
/// demais avisos com estaca (`ligar` e os de superfície, sem `Display` com metros).
pub(crate) fn aviso_do_corredor(a: &AvisoCorredor, comprimento: f64) -> String {
    match a {
        AvisoCorredor::CunhaNaSuperficie { estaca, lado, area } => format!(
            "estaca {}: superfície de escavação com cunha de {} m² sobre o topo do \
             revestimento ({lado}); a semissoma usa a área da seção",
            estaca_texto(*estaca, comprimento),
            fixo(*area, CASAS_FINAS)
        ),
        AvisoCorredor::LigacaoSemSecoesExtras {
            estaca,
            outra_estaca,
        } => format!(
            "ligação sem seções extras entre as estacas {} e {} (seção intermediária não fechou)",
            estaca_texto(*estaca, comprimento),
            estaca_texto(*outra_estaca, comprimento)
        ),
        AvisoCorredor::LigacaoIncompleta {
            estaca,
            outra_estaca,
            lado,
        } => format!(
            "ligação incompleta entre as estacas {} e {} ({lado}): limite de seções extras atingido",
            estaca_texto(*estaca, comprimento),
            estaca_texto(*outra_estaca, comprimento)
        ),
        _ => a.to_string(),
    }
}

pub(crate) fn aviso_da_superficie(nome: &str, a: &AvisosTin) -> Option<String> {
    let total = a.faces_com_indice_inexistente + a.triangulos_degenerados + a.faces_reorientadas;
    (total > 0).then(|| {
        format!(
            "superfície «{nome}»: {} face(s) com índice inexistente descartada(s), {} \
             triângulo(s) degenerado(s) descartado(s), {} face(s) reorientada(s)",
            a.faces_com_indice_inexistente, a.triangulos_degenerados, a.faces_reorientadas
        )
    })
}

/// Tudo o que `volumes` e `hidraulica` precisam depois de calcular o corredor.
#[derive(Debug)]
pub(crate) struct Calculo {
    /// Corredor calculado.
    pub corredor: Corredor,
    /// Nome do alinhamento escolhido (`Alignment@name`).
    pub nome_eixo: String,
    /// Perfil de projeto usado.
    pub perfil: PerfilProjeto,
    /// Nome do perfil de projeto escolhido (`ProfAlign@name`).
    pub nome_perfil: String,
    /// Eixo em planta usado (para o desenho do plugin).
    pub eixo: EixoPlanta,
    /// Estacas calculadas.
    pub estacas: Vec<Estaca>,
    /// Avisos do carregamento e do corredor, com a estaca (sem os da leitura do projeto, que
    /// ficam em `Projeto::avisos`).
    pub avisos: Vec<String>,
    /// TIN do terreno usada no corredor (para o volume entre superfícies).
    pub terreno: Tin,
    /// TIN da rocha usada no corredor, se houver.
    pub rocha: Option<Tin>,
}

/// Dados geométricos já lidos (do LandXML ou dos objetos nativos do desenho) prontos para calcular.
#[derive(Debug, Clone)]
pub struct Entrada {
    /// TIN do terreno.
    pub terreno: Tin,
    /// Nome da superfície do terreno (para avisos).
    pub nome_terreno: String,
    /// Avisos da carga da TIN do terreno.
    pub avisos_terreno: AvisosTin,
    /// TIN da rocha (com nome e avisos), se houver.
    pub rocha: Option<(String, Tin, AvisosTin)>,
    /// Eixo em planta já validado.
    pub eixo: EixoPlanta,
    /// Nome do eixo.
    pub nome_eixo: String,
    /// Avisos da construção do eixo.
    pub avisos_eixo: Vec<AvisoEixo>,
    /// Perfil longitudinal já validado.
    pub perfil: PerfilProjeto,
    /// Nome do perfil.
    pub nome_perfil: String,
    /// Mensagens de itens ignorados na leitura do arquivo.
    pub ignorados: Vec<String>,
}

/// Lê o LandXML do projeto e extrai superfícies, eixo e perfil em [`Entrada`].
///
/// # Erros
/// Projeto com `fonte = desenho`, falha de leitura do arquivo ou dados inválidos no LandXML.
pub fn entrada_do_landxml(projeto: &Projeto) -> Result<Entrada, ErroCli> {
    if projeto.fonte == Fonte::Desenho {
        return Err(ErroCli::dados("este projeto lê do desenho; rode no CAD"));
    }
    let texto = ler_texto(&projeto.landxml, "o LandXML")?;
    let arquivo = civil_landxml::ler_tolerante(&texto, None)
        .map_err(|e| ErroCli::dados(format!("{}: {e}", projeto.landxml.display())))?;
    let terreno = superficie(&arquivo, &projeto.superficie_terreno, "superficie.terreno")?;
    let rocha = match &projeto.superficie_rocha {
        Some(nome) => {
            let r = superficie(&arquivo, nome, "superficie.rocha")?;
            Some((r.nome.clone(), r.tin.clone(), r.avisos))
        }
        None => None,
    };
    let al = alinhamento(&arquivo, projeto.eixo.as_deref(), &projeto.landxml)?;
    let pf = perfil(&arquivo, al, projeto.perfil.as_deref(), &projeto.landxml)?;
    let ignorados = arquivo
        .ignorados
        .iter()
        .map(|i| match &i.perfil {
            None => format!("alinhamento «{}» ignorado: {}", i.alinhamento, i.erro),
            Some(p) => format!(
                "perfil «{p}» do alinhamento «{}» ignorado: {}",
                i.alinhamento, i.erro
            ),
        })
        .collect();
    Ok(Entrada {
        terreno: terreno.tin.clone(),
        nome_terreno: terreno.nome.clone(),
        avisos_terreno: terreno.avisos,
        rocha,
        eixo: al.eixo.clone(),
        nome_eixo: al.nome.clone(),
        avisos_eixo: al.avisos.clone(),
        perfil: pf.perfil.clone(),
        nome_perfil: pf.nome.clone(),
        ignorados,
    })
}

/// Dados geométricos já lidos (do LandXML ou dos objetos nativos do desenho) para obras cujo
/// perfil longitudinal é opcional (como ensecadeira e barragem de aterro com crista fixa).
#[derive(Debug, Clone)]
pub struct EntradaObra {
    /// TIN do terreno.
    pub terreno: Tin,
    /// Nome da superfície do terreno (para avisos).
    pub nome_terreno: String,
    /// Avisos da carga da TIN do terreno.
    pub avisos_terreno: AvisosTin,
    /// TIN da rocha (com nome e avisos), se houver.
    pub rocha: Option<(String, Tin, AvisosTin)>,
    /// Eixo em planta já validado.
    pub eixo: EixoPlanta,
    /// Nome do eixo.
    pub nome_eixo: String,
    /// Avisos da construção do eixo.
    pub avisos_eixo: Vec<AvisoEixo>,
    /// Perfil longitudinal já validado, quando a obra usa perfil.
    pub perfil: Option<PerfilProjeto>,
}

/// Lê o LandXML do projeto e extrai superfícies, eixo e perfil opcional em [`EntradaObra`].
///
/// # Erros
/// Projeto com `fonte = desenho`, falha de leitura do arquivo ou dados inválidos no LandXML.
pub fn entrada_obra_do_landxml(
    projeto: &Projeto,
    nome_eixo: Option<&str>,
    nome_perfil: Option<&str>,
) -> Result<EntradaObra, ErroCli> {
    if projeto.fonte == Fonte::Desenho {
        return Err(ErroCli::dados("este projeto lê do desenho; rode no CAD"));
    }
    let texto = ler_texto(&projeto.landxml, "o LandXML")?;
    let arquivo = civil_landxml::ler_tolerante(&texto, None)
        .map_err(|e| ErroCli::dados(format!("{}: {e}", projeto.landxml.display())))?;
    let terreno = superficie(&arquivo, &projeto.superficie_terreno, "superficie.terreno")?;
    let rocha = match &projeto.superficie_rocha {
        Some(nome) => {
            let r = superficie(&arquivo, nome, "superficie.rocha")?;
            Some((r.nome.clone(), r.tin.clone(), r.avisos))
        }
        None => None,
    };
    let al = alinhamento(&arquivo, nome_eixo, &projeto.landxml)?;
    let pf = match nome_perfil {
        Some(nome_p) => Some(
            perfil(&arquivo, al, Some(nome_p), &projeto.landxml)?
                .perfil
                .clone(),
        ),
        None => None,
    };
    Ok(EntradaObra {
        terreno: terreno.tin.clone(),
        nome_terreno: terreno.nome.clone(),
        avisos_terreno: terreno.avisos,
        rocha,
        eixo: al.eixo.clone(),
        nome_eixo: al.nome.clone(),
        avisos_eixo: al.avisos.clone(),
        perfil: pf,
    })
}

/// Monta as estacas e calcula o corredor usando uma [`Entrada`] já pronta.
pub(crate) fn calcular_com(projeto: &Projeto, entrada: &Entrada) -> Result<Calculo, ErroCli> {
    let estacas = estacas(&entrada.eixo, &entrada.perfil, projeto)?;
    let secao = secao_tipo(projeto)
        .map_err(|e| ErroCli::dados(format!("parâmetros da seção inválidos: {e}")))?;
    let rocha_tin = entrada.rocha.as_ref().map(|(_, t, _)| t);
    let corredor = Corredor::calcular(
        &entrada.eixo,
        &entrada.perfil,
        &entrada.terreno,
        rocha_tin,
        &secao,
        &estacas,
    )
    .map_err(|e| ErroCli::dados(descrever_erro_do_corredor(&e, projeto.comprimento_estaca)))?;

    let mut avisos = Vec::new();
    if rocha_tin.is_none() {
        avisos.push("sem superfície de rocha (`superficie.rocha`): todo o corte é solo".to_owned());
    }
    avisos.extend(entrada.ignorados.iter().cloned());
    // Avisos de estaca do perfil em relação ao eixo. Se o texto da estaca do perfil e o do eixo
    // forem iguais (mesmo arredondados), não há o que avisar.
    let c = projeto.comprimento_estaca;
    let (ini_perfil, ini_eixo) = (
        entrada.perfil.estaca_inicial(),
        entrada.eixo.estaca_inicial(),
    );
    let (fim_perfil, fim_eixo) = (entrada.perfil.estaca_final(), entrada.eixo.estaca_final());
    let (txt_ini_perfil, txt_ini_eixo) = (estaca_texto(ini_perfil, c), estaca_texto(ini_eixo, c));
    let (txt_fim_perfil, txt_fim_eixo) = (estaca_texto(fim_perfil, c), estaca_texto(fim_eixo, c));
    let comeca_antes =
        ini_perfil.0 < ini_eixo.0 - tol::COMPRIMENTO && txt_ini_perfil != txt_ini_eixo;
    if let (true, Some(primeira), Some(ultima)) = (comeca_antes, estacas.first(), estacas.last()) {
        avisos.push(format!(
            "perfil «{}» começa na estaca {txt_ini_perfil}, antes do início do eixo (estaca {txt_ini_eixo}); calculado só de {} a {}",
            entrada.nome_perfil,
            estaca_texto(*primeira, c),
            estaca_texto(*ultima, c),
        ));
    }
    // Sem aviso no lado que o usuário recortou com `estacas.inicio` / `estacas.fim`: `estacas()`
    // já recusa recorte fora do trecho comum, então o recorte informado cobre o trecho sem cálculo.
    let comeca_depois =
        ini_perfil.0 > ini_eixo.0 + tol::COMPRIMENTO && txt_ini_perfil != txt_ini_eixo;
    if comeca_depois && projeto.estaca_inicio.is_none() {
        avisos.push(format!(
            "atenção: perfil «{}» começa na estaca {txt_ini_perfil}, depois do início do eixo (estaca {txt_ini_eixo}); de {txt_ini_eixo} a {txt_ini_perfil} não há cálculo",
            entrada.nome_perfil,
        ));
    }
    let termina_antes =
        fim_perfil.0 < fim_eixo.0 - tol::COMPRIMENTO && txt_fim_perfil != txt_fim_eixo;
    // Mesma regra do início: sem aviso quando o usuário recortou o fim com `estacas.fim`.
    if termina_antes && projeto.estaca_fim.is_none() {
        avisos.push(format!(
            "atenção: perfil «{}» termina na estaca {txt_fim_perfil}, antes do fim do eixo (estaca {txt_fim_eixo}); de {txt_fim_perfil} a {txt_fim_eixo} não há cálculo",
            entrada.nome_perfil,
        ));
    }
    avisos.extend(
        entrada
            .avisos_eixo
            .iter()
            .map(|a| aviso_do_eixo(a, projeto.comprimento_estaca)),
    );
    avisos.extend(aviso_da_superficie(
        &entrada.nome_terreno,
        &entrada.avisos_terreno,
    ));
    if let Some((nome, _, av)) = &entrada.rocha {
        avisos.extend(aviso_da_superficie(nome, av));
    }
    for s in corredor.secoes() {
        for a in s.secao.avisos() {
            // Sem rocha o aviso já saiu uma vez, para o projeto inteiro.
            if rocha_tin.is_none() && matches!(a, civil_secao::AvisoSecao::SemRocha) {
                continue;
            }
            // Em acessos, aterro é normal: não sai aviso de margem sem contenção.
            if projeto.tipo == TipoProjeto::Acesso
                && matches!(a, civil_secao::AvisoSecao::MargemSemContencao(_))
            {
                continue;
            }
            avisos.push(format!(
                "estaca {}: {a}",
                estaca_texto(s.estaca, projeto.comprimento_estaca)
            ));
        }
    }
    if projeto.tipo == TipoProjeto::Acesso {
        avisos_de_acesso(projeto, &entrada.eixo, &entrada.perfil, &mut avisos);
    }
    for a in corredor.avisos() {
        avisos.push(aviso_do_corredor(a, projeto.comprimento_estaca));
    }
    Ok(Calculo {
        corredor,
        nome_eixo: entrada.nome_eixo.clone(),
        nome_perfil: entrada.nome_perfil.clone(),
        perfil: entrada.perfil.clone(),
        eixo: entrada.eixo.clone(),
        estacas,
        avisos,
        terreno: entrada.terreno.clone(),
        rocha: rocha_tin.cloned(),
    })
}

/// Avisos específicos de acessos: rampa entre PIVs consecutivos acima da máxima e curvas
/// horizontais com raio abaixo do mínimo.
fn avisos_de_acesso(
    projeto: &Projeto,
    eixo: &EixoPlanta,
    perfil: &PerfilProjeto,
    avisos: &mut Vec<String>,
) {
    for par in perfil.pivs().windows(2) {
        let [a, b] = par else { continue };
        let ds = b.estaca.metros() - a.estaca.metros();
        if ds > tol::COMPRIMENTO {
            let rampa_pct = (b.cota - a.cota).abs() / ds * 100.0;
            if rampa_pct > projeto.rampa_maxima {
                avisos.push(format!(
                    "rampa de {}% entre as estacas {} e {} acima da máxima ({}%)",
                    fixo(rampa_pct, 1),
                    estaca_texto(a.estaca, projeto.comprimento_estaca),
                    estaca_texto(b.estaca, projeto.comprimento_estaca),
                    fixo(projeto.rampa_maxima, 1),
                ));
            }
        }
    }
    for el in eixo.elementos() {
        if let ElementoPlanta::Arco { inicio, centro, .. } = el.elemento() {
            let raio = (inicio.x - centro.x).hypot(inicio.y - centro.y);
            if raio < projeto.raio_minimo {
                avisos.push(format!(
                    "curva na estaca {} com raio de {} m abaixo do mínimo ({} m)",
                    estaca_texto(el.estaca_inicio(), projeto.comprimento_estaca),
                    fixo(raio, CASAS_METRICAS),
                    fixo(projeto.raio_minimo, CASAS_METRICAS),
                ));
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use civil_secao::Lado;

    #[test]
    fn avisos_de_ligacao_saem_com_as_estacas_no_formato_do_projeto() {
        // Comprimento de 20 m: 10 m é `E 0+10,000` e 510 m é `E 25+10,000`.
        let (e, o) = (Estaca(10.0), Estaca(510.0));
        let incompleta = AvisoCorredor::LigacaoIncompleta {
            estaca: e,
            outra_estaca: o,
            lado: Lado::Esquerdo,
        };
        assert_eq!(
            aviso_do_corredor(&incompleta, 20.0),
            "ligação incompleta entre as estacas E 0+10,000 e E 25+10,000 (lado esquerdo): \
             limite de seções extras atingido"
        );
        let sem_secoes = AvisoCorredor::LigacaoSemSecoesExtras {
            estaca: e,
            outra_estaca: o,
        };
        assert_eq!(
            aviso_do_corredor(&sem_secoes, 20.0),
            "ligação sem seções extras entre as estacas E 0+10,000 e E 25+10,000 \
             (seção intermediária não fechou)"
        );
    }
}

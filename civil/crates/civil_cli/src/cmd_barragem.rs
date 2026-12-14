//! Comando `barragem`: corredor e volumes por material (semissoma por estaca), em CSV.

use civil_alinhamento::{EixoPlanta, PerfilProjeto, Piv, estacas_de_calculo};
use civil_base::{Estaca, Origem, tol};
use civil_secao::{
    BermaTalude, CorredorBarragemAterro, CristaEnsecadeira, ParametrosBarragemAterro,
    ProtecaoTalude, SecaoTipoBarragemAterro, TapeteDrenante, TrincheiraEnsecadeira,
    ZonaEnsecadeira, ZonaPolilinha,
};
use civil_volume::{
    AvisoVolume, EntradaVolumeBarragemAterro, RelatorioVolumeBarragemAterro, SemissomaPorEstaca,
};

use crate::comum::{
    Corpo, EntradaObra, ErroCli, MAX_ESTACAS, aviso_da_superficie, aviso_do_eixo,
    descrever_erro_do_corredor, entrada_obra_do_landxml, estaca_texto, ler_projeto,
};
use crate::formato::{CASAS_METRICAS, celula, fixo};
use crate::projeto::{BarragemDoProjeto, CristaDaEnsecadeira, Projeto};

/// Calcula o corredor e os volumes da barragem de aterro no `projeto.txt` dado e devolve o CSV.
///
/// Quando `nome` é `None`, aceita apenas projetos com exatamente uma barragem; se houver mais
/// de uma, retorna erro listando os nomes existentes.
///
/// # Erros
/// Projeto ou LandXML inválido, barragem ausente ou ambígua, erro do corredor (com estaca e lado)
/// ou do volume (código 1).
pub fn barragem(caminho_projeto: &str, nome: Option<&str>) -> Result<Corpo, ErroCli> {
    let projeto = ler_projeto(caminho_projeto)?;
    barragem_do_projeto(&projeto, nome)
}

/// Corredor de barragem de aterro calculado a partir de um [`Projeto`] já lido, para o plugin
/// do CAD.
#[derive(Debug, Clone)]
pub struct CorredorBarragemDoProjeto {
    /// Identificador da barragem no `projeto.txt`.
    pub id: String,
    /// Nome de exibição da barragem.
    pub nome: String,
    /// Seções nas estacas e avisos do corredor.
    pub corredor: CorredorBarragemAterro,
    /// Origem de trabalho do terreno (coordenadas locais do corredor).
    pub origem: Origem,
    /// Eixo em planta usado no cálculo.
    pub eixo: EixoPlanta,
    /// Avisos do projeto (`Projeto::avisos`) e depois os do cálculo, nessa ordem.
    pub avisos: Vec<String>,
}

/// Calcula o corredor de uma barragem de aterro de um [`Projeto`] já lido, sem CSV.
///
/// # Erros
/// Projeto ou LandXML inválido, barragem ausente ou ambígua, ou erro do corredor (com estaca e
/// lado). Os avisos da leitura do projeto saem junto com o erro, antes dele.
pub fn corredor_barragem_do_projeto(
    projeto: &Projeto,
    nome: Option<&str>,
) -> Result<CorredorBarragemDoProjeto, ErroCli> {
    let bar = escolher_barragem(projeto, nome).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    let _ = construir_secao_tipo(bar).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    let nome_eixo = bar.eixo.as_deref().or(projeto.eixo.as_deref());
    let nome_perfil = match &bar.crista {
        CristaDaEnsecadeira::CotaFixa(_) => None,
        CristaDaEnsecadeira::Perfil(p) => Some(p.as_str()),
    };
    let entrada =
        entrada_obra_do_landxml(&projeto_da_barragem(projeto, bar), nome_eixo, nome_perfil)
            .map_err(|e| rotular_superficie_propria(e, bar).com_avisos_antes(&projeto.avisos))?;
    corredor_barragem_do_projeto_com(projeto, nome, &entrada)
}

/// Projeto com as superfícies próprias da barragem: `bar.terreno` e `bar.rocha`, quando `Some`,
/// trocam `superficie_terreno` e `superficie_rocha`; `None` mantém a do projeto.
pub fn projeto_da_barragem(projeto: &Projeto, bar: &BarragemDoProjeto) -> Projeto {
    let mut proprio = projeto.clone();
    if let Some(terreno) = &bar.terreno {
        proprio.superficie_terreno = terreno.clone();
    }
    if let Some(rocha) = &bar.rocha {
        proprio.superficie_rocha = Some(rocha.clone());
    }
    proprio
}

/// Troca, no erro de `entrada_obra_do_landxml`, a menção à superfície do projeto pela da
/// barragem (`barragem.<id>.terreno` / `.rocha`), quando ela tem superfície própria.
fn rotular_superficie_propria(mut erro: ErroCli, bar: &BarragemDoProjeto) -> ErroCli {
    if bar.terreno.is_some() {
        erro.mensagem = erro.mensagem.replacen(
            "`superficie.terreno`",
            &format!("`barragem.{}.terreno`", bar.id),
            1,
        );
    }
    if bar.rocha.is_some() {
        erro.mensagem = erro.mensagem.replacen(
            "`superficie.rocha`",
            &format!("`barragem.{}.rocha`", bar.id),
            1,
        );
    }
    erro
}

/// Calcula o corredor de uma barragem de aterro de um [`Projeto`] usando uma [`EntradaObra`] já
/// carregada (do LandXML ou do desenho), sem CSV. A `entrada` deve ter sido carregada de
/// [`projeto_da_barragem`] para respeitar as superfícies próprias.
///
/// # Erros
/// Barragem ausente ou ambígua, perfil ausente quando exigido pela crista, ou erro do corredor
/// (com estaca e lado). Os avisos da leitura do projeto saem junto com o erro, antes dele.
pub fn corredor_barragem_do_projeto_com(
    projeto: &Projeto,
    nome: Option<&str>,
    entrada: &EntradaObra,
) -> Result<CorredorBarragemDoProjeto, ErroCli> {
    calcular_corredor_barragem_com(projeto, nome, entrada)
        .map_err(|e| e.com_avisos_antes(&projeto.avisos))
}

/// Calcula os volumes de uma barragem de aterro de um [`Projeto`] já lido e devolve o CSV.
///
/// # Erros
/// Os de [`barragem`], com os avisos da leitura do projeto anexados antes do erro.
pub fn barragem_do_projeto(projeto: &Projeto, nome: Option<&str>) -> Result<Corpo, ErroCli> {
    let calc = corredor_barragem_do_projeto(projeto, nome)?;
    volumes_da_barragem(calc, projeto.comprimento_estaca)
        .map_err(|e| e.com_avisos_antes(&projeto.avisos))
}

/// Calcula os volumes de uma barragem de aterro de um [`Projeto`] usando uma [`EntradaObra`] já
/// carregada (do LandXML ou do desenho) e devolve o CSV. A `entrada` deve ter sido carregada de
/// [`projeto_da_barragem`] para respeitar as superfícies próprias.
///
/// # Erros
/// Os de [`corredor_barragem_do_projeto_com`] ou do cálculo de volumes, com os avisos da leitura
/// do projeto anexados antes do erro.
pub fn barragem_do_projeto_com(
    projeto: &Projeto,
    nome: Option<&str>,
    entrada: &EntradaObra,
) -> Result<Corpo, ErroCli> {
    let calc = corredor_barragem_do_projeto_com(projeto, nome, entrada)?;
    volumes_da_barragem(calc, projeto.comprimento_estaca)
        .map_err(|e| e.com_avisos_antes(&projeto.avisos))
}

fn escolher_barragem<'a>(
    projeto: &'a Projeto,
    nome: Option<&str>,
) -> Result<&'a BarragemDoProjeto, ErroCli> {
    let lista = || {
        projeto
            .barragens
            .iter()
            .map(|b| {
                if b.id == b.nome {
                    format!("«{}»", b.nome)
                } else {
                    format!("«{}» (id `{}`)", b.nome, b.id)
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    match nome {
        Some(alvo) => projeto
            .barragens
            .iter()
            .find(|b| b.id == alvo || b.nome == alvo)
            .ok_or_else(|| {
                if projeto.barragens.is_empty() {
                    ErroCli::dados(format!(
                        "barragem «{alvo}» não encontrada: o projeto não define nenhuma barragem"
                    ))
                } else {
                    ErroCli::dados(format!(
                        "barragem «{alvo}» não encontrada; existentes: {}",
                        lista()
                    ))
                }
            }),
        None => match projeto.barragens.as_slice() {
            [unica] => Ok(unica),
            [] => Err(ErroCli::dados(
                "o projeto não define nenhuma barragem (`barragem.<id>.*`)",
            )),
            _ => Err(ErroCli::dados(format!(
                "o projeto tem mais de uma barragem: informe o nome ou id; existentes: {}",
                lista()
            ))),
        },
    }
}

fn construir_secao_tipo(b: &BarragemDoProjeto) -> Result<SecaoTipoBarragemAterro, ErroCli> {
    let crista = match &b.crista {
        CristaDaEnsecadeira::CotaFixa(z) => CristaEnsecadeira::CotaFixa(*z),
        CristaDaEnsecadeira::Perfil(p) => CristaEnsecadeira::Perfil(p.clone()),
    };
    let zonas = b
        .zonas
        .iter()
        .map(|z| ZonaEnsecadeira {
            nome: z.nome.clone(),
            material: z.material.clone(),
            afastamento: z.afastamento,
            largura_topo: z.largura_topo,
            rebaixo_topo: z.rebaixo_topo,
            talude_montante: z.talude_montante,
            talude_jusante: z.talude_jusante,
        })
        .collect();
    let zonas_polilinha = b
        .zonas_polilinha
        .iter()
        .map(|z| ZonaPolilinha {
            nome: z.nome.clone(),
            material: z.material.clone(),
            pontos_xz: z.pontos_xz.clone(),
        })
        .collect();
    let bermas = b
        .bermas
        .iter()
        .map(|bm| BermaTalude {
            lado: bm.lado,
            cota: bm.cota,
            largura: bm.largura,
        })
        .collect();
    let protecoes = b
        .protecoes
        .iter()
        .map(|pr| ProtecaoTalude {
            lado: pr.lado,
            espessura: pr.espessura,
            cota_minima: pr.cota_minima,
            material: pr.material.clone(),
        })
        .collect();
    let tapete = b.tapete.as_ref().map(|tp| TapeteDrenante {
        x_inicio: tp.x_inicio,
        x_fim: tp.x_fim,
        espessura: tp.espessura,
        material: tp.material.clone(),
    });
    let trincheira = b.trincheira.as_ref().map(|tr| TrincheiraEnsecadeira {
        largura_fundo: tr.largura_fundo,
        talude: tr.talude,
        afastamento: tr.afastamento,
        material: tr.material.clone(),
    });
    SecaoTipoBarragemAterro::nova(ParametrosBarragemAterro {
        nome: b.nome.clone(),
        crista,
        largura_crista: b.largura_crista,
        afastamento_crista: b.afastamento_crista,
        talude_montante: b.talude_montante,
        talude_jusante: b.talude_jusante,
        material_casca: b.material_casca.clone(),
        zonas,
        zonas_polilinha,
        espessura_limpeza: b.espessura_limpeza,
        trincheira,
        bermas,
        protecoes,
        tapete,
        na_max: b.na_max,
        borda_livre_min: b.borda_livre_min,
        faixa_busca: b.faixa_busca,
    })
    .map_err(|err| ErroCli::dados(format!("barragem «{}»: {err}", b.nome)))
}

fn estacas_da_barragem(
    eixo: &EixoPlanta,
    perfil_opt: Option<&PerfilProjeto>,
    projeto: &Projeto,
    bar: &BarragemDoProjeto,
) -> Result<Vec<Estaca>, ErroCli> {
    let intervalo = bar.intervalo.unwrap_or(projeto.intervalo);
    let estaca_inicio = bar.estaca_inicio.or(projeto.estaca_inicio);
    let estaca_fim = bar.estaca_fim.or(projeto.estaca_fim);

    let perfil_ref: PerfilProjeto;
    let pf: &PerfilProjeto = match perfil_opt {
        Some(p) => p,
        None => {
            perfil_ref = PerfilProjeto::novo(vec![
                Piv {
                    estaca: eixo.estaca_inicial(),
                    cota: 0.0,
                    curva: None,
                },
                Piv {
                    estaca: eixo.estaca_final(),
                    cota: 0.0,
                    curva: None,
                },
            ])
            .map_err(|e| ErroCli::dados(format!("estaqueamento do eixo: {e}")))?;
            &perfil_ref
        }
    };

    let todas = estacas_de_calculo(eixo, pf, intervalo)
        .map_err(|e| ErroCli::dados(format!("`estacas.intervalo`: {e}")))?;
    let (Some(primeira), Some(ultima)) = (todas.first(), todas.last()) else {
        return Err(ErroCli::dados(
            "o eixo e o perfil da barragem não se sobrepõem em nenhuma estaca",
        ));
    };
    let (a, b) = (primeira.metros(), ultima.metros());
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
                "`{chave}` ({}) fica fora do trecho válido ({intervalo_comum})",
                estaca_texto(e, projeto.comprimento_estaca)
            ))),
        }
    };
    let inicio = limite("estacas.inicio", estaca_inicio, a)?;
    let fim = limite("estacas.fim", estaca_fim, b)?;
    if fim - inicio <= tol::COMPRIMENTO {
        return Err(ErroCli::dados(
            "`estacas.fim` deve ser maior que `estacas.inicio`",
        ));
    }
    let mut v = Vec::new();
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

fn calcular_corredor_barragem_com(
    projeto: &Projeto,
    nome: Option<&str>,
    entrada: &EntradaObra,
) -> Result<CorredorBarragemDoProjeto, ErroCli> {
    let bar = escolher_barragem(projeto, nome)?;
    let secao_tipo = construir_secao_tipo(bar)?;

    let perfil_ref = match &bar.crista {
        CristaDaEnsecadeira::CotaFixa(_) => None,
        CristaDaEnsecadeira::Perfil(nome_p) => Some(entrada.perfil.as_ref().ok_or_else(|| {
            ErroCli::dados(format!(
                "a barragem «{}» exige o perfil longitudinal «{nome_p}»",
                bar.nome
            ))
        })?),
    };

    let estacas = estacas_da_barragem(&entrada.eixo, perfil_ref, projeto, bar)?;
    let rocha_tin = entrada.rocha.as_ref().map(|(_, t, _)| t);

    let corredor = CorredorBarragemAterro::calcular(
        &entrada.eixo,
        perfil_ref,
        &entrada.terreno,
        rocha_tin,
        &secao_tipo,
        &estacas,
    )
    .map_err(|e| ErroCli::dados(descrever_erro_do_corredor(&e, projeto.comprimento_estaca)))?;

    let mut avisos = projeto.avisos.clone();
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
    if let Some((nome_r, _, av_r)) = &entrada.rocha {
        avisos.extend(aviso_da_superficie(nome_r, av_r));
    }
    for a in corredor.avisos() {
        avisos.push(format!(
            "estaca {}: {}",
            estaca_texto(a.estaca, projeto.comprimento_estaca),
            a.aviso
        ));
    }

    Ok(CorredorBarragemDoProjeto {
        id: bar.id.clone(),
        nome: bar.nome.clone(),
        origem: entrada.terreno.origem(),
        corredor,
        eixo: entrada.eixo.clone(),
        avisos,
    })
}

fn volumes_da_barragem(
    calc: CorredorBarragemDoProjeto,
    comprimento_estaca: f64,
) -> Result<Corpo, ErroCli> {
    let entrada = EntradaVolumeBarragemAterro::do_corredor(&calc.corredor)
        .map_err(|e| ErroCli::dados(format!("áreas da barragem: {e}")))?;
    let relatorio = SemissomaPorEstaca
        .calcular_barragem_aterro(&entrada)
        .map_err(|e| ErroCli::dados(format!("volume da barragem: {e}")))?;

    let mut avisos = calc.avisos;
    for a in &relatorio.avisos {
        avisos.push(match a {
            AvisoVolume::DistanciaGrande { estaca } => {
                format!("estaca {}: {a}", estaca_texto(*estaca, comprimento_estaca))
            }
            _ => a.to_string(),
        });
    }

    Ok(Corpo {
        csv: csv_da_barragem(&relatorio, comprimento_estaca),
        avisos,
    })
}

/// Formata o relatório de volume de barragem de aterro como CSV (`;`, vírgula decimal, 3 casas).
pub fn csv_da_barragem(r: &RelatorioVolumeBarragemAterro, comprimento: f64) -> String {
    let metodo = match r.metodo {
        civil_volume::MetodoVolume::Semissoma => "Semissoma",
        _ => "Outro",
    };

    let mut cab = vec![
        "estaca".to_owned(),
        "estaca_m".to_owned(),
        "metodo".to_owned(),
    ];
    for mat in &r.materiais {
        let m = celula(mat);
        cab.push(format!("area_{m}_m2"));
        cab.push(format!("parcial_{m}_m3"));
        cab.push(format!("acumulado_{m}_m3"));
    }
    for comp in [
        "limpeza",
        "trincheira",
        "tapete",
        "protecao_montante",
        "protecao_jusante",
        "casca",
        "aterro_total",
    ] {
        cab.push(format!("area_{comp}_m2"));
        cab.push(format!("parcial_{comp}_m3"));
        cab.push(format!("acumulado_{comp}_m3"));
    }

    let mut out = cab.join(";");
    out.push('\n');

    for l in &r.linhas {
        let mut row = vec![
            estaca_texto(l.estaca, comprimento),
            fixo(l.estaca.metros(), CASAS_METRICAS),
            metodo.to_owned(),
        ];
        for i in 0..r.materiais.len() {
            let area = l.areas.materiais.get(i).copied().unwrap_or(0.0);
            let parc = l.parcial.materiais.get(i).copied().unwrap_or(0.0);
            let acum = l.acumulado.materiais.get(i).copied().unwrap_or(0.0);
            row.push(fixo(area, CASAS_METRICAS));
            row.push(fixo(parc, CASAS_METRICAS));
            row.push(fixo(acum, CASAS_METRICAS));
        }
        let pares = [
            (l.areas.limpeza, l.parcial.limpeza, l.acumulado.limpeza),
            (
                l.areas.trincheira,
                l.parcial.trincheira,
                l.acumulado.trincheira,
            ),
            (l.areas.tapete, l.parcial.tapete, l.acumulado.tapete),
            (
                l.areas.protecao_montante,
                l.parcial.protecao_montante,
                l.acumulado.protecao_montante,
            ),
            (
                l.areas.protecao_jusante,
                l.parcial.protecao_jusante,
                l.acumulado.protecao_jusante,
            ),
            (l.areas.casca, l.parcial.casca, l.acumulado.casca),
            (
                l.areas.aterro_total(),
                l.parcial.aterro_total(),
                l.acumulado.aterro_total(),
            ),
        ];
        for (a, p, ac) in pares {
            row.push(fixo(a, CASAS_METRICAS));
            row.push(fixo(p, CASAS_METRICAS));
            row.push(fixo(ac, CASAS_METRICAS));
        }
        out.push_str(&row.join(";"));
        out.push('\n');
    }

    let mut tot = vec!["TOTAL".to_owned(), String::new(), metodo.to_owned()];
    for i in 0..r.materiais.len() {
        let vol = r.totais.materiais.get(i).copied().unwrap_or(0.0);
        tot.push(String::new());
        tot.push(fixo(vol, CASAS_METRICAS));
        tot.push(fixo(vol, CASAS_METRICAS));
    }
    for vol in [
        r.totais.limpeza,
        r.totais.trincheira,
        r.totais.tapete,
        r.totais.protecao_montante,
        r.totais.protecao_jusante,
        r.totais.casca,
        r.totais.aterro_total(),
    ] {
        tot.push(String::new());
        tot.push(fixo(vol, CASAS_METRICAS));
        tot.push(fixo(vol, CASAS_METRICAS));
    }
    out.push_str(&tot.join(";"));
    out.push('\n');

    out
}

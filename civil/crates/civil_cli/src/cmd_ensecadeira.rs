//! Comando `ensecadeira`: corredor e volumes por material (semissoma por estaca), em CSV.

use civil_alinhamento::{EixoPlanta, PerfilProjeto, Piv, estacas_de_calculo};
use civil_base::{Estaca, Origem, tol};
use civil_secao::{
    CorredorEnsecadeira, CristaEnsecadeira, ParametrosEnsecadeira, SecaoTipoEnsecadeira,
    TrincheiraEnsecadeira, ZonaEnsecadeira,
};
use civil_volume::{
    AvisoVolume, EntradaVolumeEnsecadeira, RelatorioVolumeEnsecadeira, SemissomaPorEstaca,
};

use crate::comum::{
    Corpo, EntradaObra, ErroCli, MAX_ESTACAS, aviso_da_superficie, aviso_do_eixo,
    descrever_erro_do_corredor, entrada_obra_do_landxml, estaca_texto, ler_projeto,
};
use crate::formato::{CASAS_METRICAS, celula, fixo};
use crate::projeto::{CristaDaEnsecadeira, EnsecadeiraDoProjeto, Projeto};

/// Calcula o corredor e os volumes da ensecadeira no `projeto.txt` dado e devolve o CSV.
///
/// Quando `nome` é `None`, aceita apenas projetos com exatamente uma ensecadeira; se houver
/// mais de uma, retorna erro listando os nomes existentes.
///
/// # Erros
/// Projeto ou LandXML inválido, ensecadeira ausente ou ambígua, erro do corredor (com estaca
/// e lado) ou do volume (código 1).
pub fn ensecadeira(caminho_projeto: &str, nome: Option<&str>) -> Result<Corpo, ErroCli> {
    let projeto = ler_projeto(caminho_projeto)?;
    ensecadeira_do_projeto(&projeto, nome)
}

/// Corredor de ensecadeira calculado a partir de um [`Projeto`] já lido, para quem desenha
/// (plugin do CAD).
#[derive(Debug, Clone)]
pub struct CorredorEnsecadeiraDoProjeto {
    /// Identificador da ensecadeira no `projeto.txt`.
    pub id: String,
    /// Nome de exibição da ensecadeira.
    pub nome: String,
    /// Seções nas estacas e avisos do corredor.
    pub corredor: CorredorEnsecadeira,
    /// Origem de trabalho do terreno (coordenadas locais do corredor).
    pub origem: Origem,
    /// Eixo em planta usado no cálculo.
    pub eixo: EixoPlanta,
    /// Avisos do projeto (`Projeto::avisos`) e depois os do cálculo, nessa ordem.
    pub avisos: Vec<String>,
}

/// Calcula o corredor de uma ensecadeira de um [`Projeto`] já lido, sem CSV.
///
/// # Erros
/// Projeto ou LandXML inválido, ensecadeira ausente ou ambígua, ou erro do corredor (com
/// estaca e lado). Os avisos da leitura do projeto saem junto com o erro, antes dele.
pub fn corredor_ensecadeira_do_projeto(
    projeto: &Projeto,
    nome: Option<&str>,
) -> Result<CorredorEnsecadeiraDoProjeto, ErroCli> {
    let ens =
        escolher_ensecadeira(projeto, nome).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    let _ = construir_secao_tipo(ens).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    let nome_eixo = ens.eixo.as_deref().or(projeto.eixo.as_deref());
    let nome_perfil = match &ens.crista {
        CristaDaEnsecadeira::CotaFixa(_) => None,
        CristaDaEnsecadeira::Perfil(p) => Some(p.as_str()),
    };
    let projeto_ens = projeto_da_ensecadeira(projeto, ens);
    let entrada = entrada_obra_do_landxml(&projeto_ens, nome_eixo, nome_perfil)
        .map_err(|e| rotular_superficie_propria(e, ens).com_avisos_antes(&projeto.avisos))?;
    corredor_ensecadeira_do_projeto_com(projeto, nome, &entrada)
}

/// Clona o projeto trocando as superfícies pelas próprias da ensecadeira, quando informadas
/// (`ensecadeira.<id>.terreno` e `ensecadeira.<id>.rocha`). `None` mantém a do projeto.
pub fn projeto_da_ensecadeira(projeto: &Projeto, ens: &EnsecadeiraDoProjeto) -> Projeto {
    let mut proprio = projeto.clone();
    if let Some(terreno) = &ens.terreno {
        proprio.superficie_terreno = terreno.clone();
    }
    if let Some(rocha) = &ens.rocha {
        proprio.superficie_rocha = Some(rocha.clone());
    }
    proprio
}

/// Rotula o erro de `entrada_obra_do_landxml` com a chave própria da ensecadeira: se ela tem
/// `terreno` ou `rocha` próprios, a mensagem cita `ensecadeira.<id>.terreno` (ou `.rocha`) em vez
/// de `superficie.terreno` (ou `.rocha`). Sem superfície própria, o erro sai como veio.
pub fn rotular_superficie_propria(mut erro: ErroCli, ens: &EnsecadeiraDoProjeto) -> ErroCli {
    if ens.terreno.is_some() {
        erro.mensagem = erro.mensagem.replacen(
            "`superficie.terreno`",
            &format!("`ensecadeira.{}.terreno`", ens.id),
            1,
        );
    }
    if ens.rocha.is_some() {
        erro.mensagem = erro.mensagem.replacen(
            "`superficie.rocha`",
            &format!("`ensecadeira.{}.rocha`", ens.id),
            1,
        );
    }
    erro
}

/// Calcula o corredor de uma ensecadeira de um [`Projeto`] usando uma [`EntradaObra`] já
/// carregada (do LandXML ou do desenho), sem CSV. A `entrada` deve ter sido carregada de
/// `projeto_da_ensecadeira(..)` para respeitar as superfícies próprias.
///
/// # Erros
/// Ensecadeira ausente ou ambígua, perfil ausente quando exigido pela crista, ou erro do corredor
/// (com estaca e lado). Os avisos da leitura do projeto saem junto com o erro, antes dele.
pub fn corredor_ensecadeira_do_projeto_com(
    projeto: &Projeto,
    nome: Option<&str>,
    entrada: &EntradaObra,
) -> Result<CorredorEnsecadeiraDoProjeto, ErroCli> {
    calcular_corredor_ensecadeira_com(projeto, nome, entrada)
        .map_err(|e| e.com_avisos_antes(&projeto.avisos))
}

/// Calcula os volumes de uma ensecadeira de um [`Projeto`] já lido e devolve o CSV.
///
/// # Erros
/// Os de [`ensecadeira`], com os avisos da leitura do projeto anexados antes do erro.
pub fn ensecadeira_do_projeto(projeto: &Projeto, nome: Option<&str>) -> Result<Corpo, ErroCli> {
    let calc = corredor_ensecadeira_do_projeto(projeto, nome)?;
    volumes_da_ensecadeira(calc, projeto.comprimento_estaca)
        .map_err(|e| e.com_avisos_antes(&projeto.avisos))
}

/// Calcula os volumes de uma ensecadeira de um [`Projeto`] usando uma [`EntradaObra`] já
/// carregada (do LandXML ou do desenho) e devolve o CSV. A `entrada` deve ter sido carregada de
/// `projeto_da_ensecadeira(..)` para respeitar as superfícies próprias.
///
/// # Erros
/// Os de [`corredor_ensecadeira_do_projeto_com`] ou do cálculo de volumes, com os avisos da
/// leitura do projeto anexados antes do erro.
pub fn ensecadeira_do_projeto_com(
    projeto: &Projeto,
    nome: Option<&str>,
    entrada: &EntradaObra,
) -> Result<Corpo, ErroCli> {
    let calc = corredor_ensecadeira_do_projeto_com(projeto, nome, entrada)?;
    volumes_da_ensecadeira(calc, projeto.comprimento_estaca)
        .map_err(|e| e.com_avisos_antes(&projeto.avisos))
}

fn escolher_ensecadeira<'a>(
    projeto: &'a Projeto,
    nome: Option<&str>,
) -> Result<&'a EnsecadeiraDoProjeto, ErroCli> {
    let lista = || {
        projeto
            .ensecadeiras
            .iter()
            .map(|e| {
                if e.id == e.nome {
                    format!("«{}»", e.nome)
                } else {
                    format!("«{}» (id `{}`)", e.nome, e.id)
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    match nome {
        Some(alvo) => projeto
            .ensecadeiras
            .iter()
            .find(|e| e.id == alvo || e.nome == alvo)
            .ok_or_else(|| {
                if projeto.ensecadeiras.is_empty() {
                    ErroCli::dados(format!(
                        "ensecadeira «{alvo}» não encontrada: o projeto não define nenhuma \
                         ensecadeira"
                    ))
                } else {
                    ErroCli::dados(format!(
                        "ensecadeira «{alvo}» não encontrada; existentes: {}",
                        lista()
                    ))
                }
            }),
        None => match projeto.ensecadeiras.as_slice() {
            [unica] => Ok(unica),
            [] => Err(ErroCli::dados(
                "o projeto não define nenhuma ensecadeira (`ensecadeira.<id>.*`)",
            )),
            _ => Err(ErroCli::dados(format!(
                "o projeto tem mais de uma ensecadeira: informe o nome ou id; existentes: {}",
                lista()
            ))),
        },
    }
}

fn construir_secao_tipo(e: &EnsecadeiraDoProjeto) -> Result<SecaoTipoEnsecadeira, ErroCli> {
    let crista = match &e.crista {
        CristaDaEnsecadeira::CotaFixa(z) => CristaEnsecadeira::CotaFixa(*z),
        CristaDaEnsecadeira::Perfil(p) => CristaEnsecadeira::Perfil(p.clone()),
    };
    let zonas = e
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
    let trincheira = e.trincheira.as_ref().map(|tr| TrincheiraEnsecadeira {
        largura_fundo: tr.largura_fundo,
        talude: tr.talude,
        afastamento: tr.afastamento,
        material: tr.material.clone(),
    });
    SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: e.nome.clone(),
        crista,
        largura_crista: e.largura_crista,
        afastamento_crista: e.afastamento_crista,
        talude_montante: e.talude_montante,
        talude_jusante: e.talude_jusante,
        material_casca: e.material_casca.clone(),
        zonas,
        espessura_limpeza: e.espessura_limpeza,
        trincheira,
        faixa_busca: e.faixa_busca,
    })
    .map_err(|err| ErroCli::dados(format!("ensecadeira «{}»: {err}", e.nome)))
}

fn estacas_da_ensecadeira(
    eixo: &EixoPlanta,
    perfil_opt: Option<&PerfilProjeto>,
    projeto: &Projeto,
    ens: &EnsecadeiraDoProjeto,
) -> Result<Vec<Estaca>, ErroCli> {
    let intervalo = ens.intervalo.unwrap_or(projeto.intervalo);
    let estaca_inicio = ens.estaca_inicio.or(projeto.estaca_inicio);
    let estaca_fim = ens.estaca_fim.or(projeto.estaca_fim);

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
            "o eixo e o perfil da ensecadeira não se sobrepõem em nenhuma estaca",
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

fn calcular_corredor_ensecadeira_com(
    projeto: &Projeto,
    nome: Option<&str>,
    entrada: &EntradaObra,
) -> Result<CorredorEnsecadeiraDoProjeto, ErroCli> {
    let ens = escolher_ensecadeira(projeto, nome)?;
    let secao_tipo = construir_secao_tipo(ens)?;

    let perfil_ref = match &ens.crista {
        CristaDaEnsecadeira::CotaFixa(_) => None,
        CristaDaEnsecadeira::Perfil(nome_p) => Some(entrada.perfil.as_ref().ok_or_else(|| {
            ErroCli::dados(format!(
                "a ensecadeira «{}» exige o perfil longitudinal «{nome_p}»",
                ens.nome
            ))
        })?),
    };

    let estacas = estacas_da_ensecadeira(&entrada.eixo, perfil_ref, projeto, ens)?;
    let rocha_tin = entrada.rocha.as_ref().map(|(_, t, _)| t);

    let corredor = CorredorEnsecadeira::calcular(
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

    Ok(CorredorEnsecadeiraDoProjeto {
        id: ens.id.clone(),
        nome: ens.nome.clone(),
        origem: entrada.terreno.origem(),
        corredor,
        eixo: entrada.eixo.clone(),
        avisos,
    })
}

fn volumes_da_ensecadeira(
    calc: CorredorEnsecadeiraDoProjeto,
    comprimento_estaca: f64,
) -> Result<Corpo, ErroCli> {
    let entrada = EntradaVolumeEnsecadeira::do_corredor(&calc.corredor)
        .map_err(|e| ErroCli::dados(format!("áreas da ensecadeira: {e}")))?;
    let relatorio = SemissomaPorEstaca
        .calcular_ensecadeira(&entrada)
        .map_err(|e| ErroCli::dados(format!("volume da ensecadeira: {e}")))?;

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
        csv: csv_da_ensecadeira(&relatorio, comprimento_estaca),
        avisos,
    })
}

/// Formata o relatório de volume de ensecadeira como CSV (`;`, vírgula decimal, 3 casas).
///
/// Informa explicitamente o método (`Semissoma`) na coluna `metodo` e traz, para cada
/// estaca e na linha `TOTAL`: estaca, área, volume parcial e volume acumulado de cada
/// material de aterro, limpeza, escavação da trincheira e aterro total.
pub fn csv_da_ensecadeira(r: &RelatorioVolumeEnsecadeira, comprimento: f64) -> String {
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
    cab.extend([
        "area_limpeza_m2".to_owned(),
        "parcial_limpeza_m3".to_owned(),
        "acumulado_limpeza_m3".to_owned(),
        "area_trincheira_m2".to_owned(),
        "parcial_trincheira_m3".to_owned(),
        "acumulado_trincheira_m3".to_owned(),
        "area_aterro_total_m2".to_owned(),
        "parcial_aterro_total_m3".to_owned(),
        "acumulado_aterro_total_m3".to_owned(),
    ]);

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
        row.push(fixo(l.areas.limpeza, CASAS_METRICAS));
        row.push(fixo(l.parcial.limpeza, CASAS_METRICAS));
        row.push(fixo(l.acumulado.limpeza, CASAS_METRICAS));
        row.push(fixo(l.areas.trincheira, CASAS_METRICAS));
        row.push(fixo(l.parcial.trincheira, CASAS_METRICAS));
        row.push(fixo(l.acumulado.trincheira, CASAS_METRICAS));
        row.push(fixo(l.areas.aterro_total(), CASAS_METRICAS));
        row.push(fixo(l.parcial.aterro_total(), CASAS_METRICAS));
        row.push(fixo(l.acumulado.aterro_total(), CASAS_METRICAS));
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
    tot.push(String::new());
    tot.push(fixo(r.totais.limpeza, CASAS_METRICAS));
    tot.push(fixo(r.totais.limpeza, CASAS_METRICAS));
    tot.push(String::new());
    tot.push(fixo(r.totais.trincheira, CASAS_METRICAS));
    tot.push(fixo(r.totais.trincheira, CASAS_METRICAS));
    tot.push(String::new());
    tot.push(fixo(r.totais.aterro_total(), CASAS_METRICAS));
    tot.push(fixo(r.totais.aterro_total(), CASAS_METRICAS));
    out.push_str(&tot.join(";"));
    out.push('\n');

    out
}

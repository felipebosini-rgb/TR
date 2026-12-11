//! Comandos `exportar` (LandXML do canal, para voltar ao Civil 3D) e `ficha` (seção-tipo em
//! CSV). A escrita do LandXML é de `civil_landxml`; aqui só se monta a `Exportacao` a partir
//! do cálculo do corredor.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use civil_landxml::{
    AlinhamentoExportado, Carimbo, Exportacao, PerfilExportado, SuperficieExportada, escrever,
};
use civil_superficie::{AvisosColagem, Tin, colar};

use crate::cmd_corredor::CorredorDoProjeto;
use crate::comum::{Corpo, Entrada, ErroCli, calcular_com, entrada_do_landxml, ler_projeto};
use crate::formato::{CASAS_METRICAS, celula, fixo};
use crate::projeto::{ParametrosDoLado, Projeto};

/// Resultado de [`exportar_do_projeto`]: texto do LandXML, terreno final e avisos.
#[derive(Debug, Clone)]
pub struct SaidaExportar {
    /// Texto do LandXML (terreno final, escavação, eixo e perfil).
    pub landxml: String,
    /// Terreno com a escavação colada (para o plugin desenhar).
    pub terreno_final: Tin,
    /// O que a colagem cortou e achou.
    pub avisos_colagem: AvisosColagem,
    /// Avisos do projeto, do cálculo e da colagem, nessa ordem.
    pub avisos: Vec<String>,
}

/// Escolhe a forma do substantivo pelo número: `um` só com 1, `varios` com os demais (inclusive 0).
fn plural(n: usize, um: &'static str, varios: &'static str) -> &'static str {
    if n == 1 { um } else { varios }
}

/// Textos dos avisos da colagem, na ordem em que `exportar_do_projeto` os põe: pontos de borda
/// ajustados, junções em T resolvidas e junções em T restantes. Cada um só sai se o número for
/// maior que 0; sem nenhum, a lista é vazia.
pub fn avisos_da_colagem(a: &AvisosColagem) -> Vec<String> {
    let mut avisos = Vec::new();
    if a.pontos_ajustados_na_borda > 0 {
        let n = a.pontos_ajustados_na_borda;
        avisos.push(format!(
            "terreno final: {n} {} de borda {} à cota da escavação (rampa curta entre o terreno e o canal, como o Paste Surface do Civil 3D)",
            plural(n, "ponto", "pontos"),
            plural(n, "ajustado", "ajustados"),
        ));
    }
    if a.juncoes_resolvidas > 0 {
        let n = a.juncoes_resolvidas;
        avisos.push(format!(
            "terreno final: {n} {} em T {}",
            plural(n, "junção", "junções"),
            plural(n, "resolvida", "resolvidas"),
        ));
    }
    if a.juncoes_restantes > 0 {
        let n = a.juncoes_restantes;
        avisos.push(format!(
            "terreno final: {n} {} em T não {} (o LANDXMLIMPORT do TRSul pode recusar a superfície)",
            plural(n, "junção", "junções"),
            plural(n, "resolvida", "resolvidas"),
        ));
    }
    avisos
}

/// Corredor do projeto e o terreno final (a escavação colada no terreno), para o plugin desenhar.
#[derive(Debug, Clone)]
pub struct TerrenoFinalDoProjeto {
    /// O mesmo que `corredor_do_projeto` devolve; `avisos` termina com os de [`avisos_da_colagem`]
    /// ou, se a colagem falhou, com o aviso de terreno final não desenhado.
    pub corredor: CorredorDoProjeto,
    /// Terreno com a escavação colada; `None` se a colagem falhou.
    pub terreno_final: Option<Tin>,
    /// O que a colagem cortou e achou; `None` se a colagem falhou.
    pub avisos_colagem: Option<AvisosColagem>,
}

/// Calcula o corredor do projeto e cola a escavação no terreno, como [`exportar_do_projeto`],
/// mas sem gravar nada e sem falhar por causa da colagem: se a colagem falha, devolve o corredor
/// com um aviso e sem terreno final.
///
/// # Erros
/// Erro do cálculo (código 1), com os avisos da leitura antes dele.
pub fn terreno_final_do_projeto(projeto: &Projeto) -> Result<TerrenoFinalDoProjeto, ErroCli> {
    let entrada = entrada_do_landxml(projeto).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    terreno_final_do_projeto_com(projeto, &entrada)
}

/// Calcula o corredor e cola a escavação no terreno usando uma [`Entrada`] já carregada.
///
/// # Erros
/// Erro do cálculo (código 1), com os avisos da leitura antes dele.
pub fn terreno_final_do_projeto_com(
    projeto: &Projeto,
    entrada: &Entrada,
) -> Result<TerrenoFinalDoProjeto, ErroCli> {
    let calculo =
        calcular_com(projeto, entrada).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    let mut avisos = projeto.avisos.clone();
    avisos.extend(calculo.avisos);
    let (terreno_final, avisos_colagem) =
        match colar(&calculo.terreno, calculo.corredor.escavacao()) {
            Ok((tin, a)) => {
                avisos.extend(avisos_da_colagem(&a));
                (Some(tin), Some(a))
            }
            Err(e) => {
                avisos.push(format!(
                    "terreno final não desenhado: colagem da escavação no terreno: {e}"
                ));
                (None, None)
            }
        };
    Ok(TerrenoFinalDoProjeto {
        corredor: CorredorDoProjeto {
            origem: calculo.terreno.origem(),
            corredor: calculo.corredor,
            eixo: calculo.eixo,
            perfil: calculo.perfil,
            avisos,
        },
        terreno_final,
        avisos_colagem,
    })
}

/// LandXML do canal a partir de um [`Projeto`] já lido, sem gravar arquivo: terreno final (o
/// terreno com a escavação colada), superfície de escavação do corredor, eixo em planta e perfil
/// de projeto, nos nomes `"<eixo> - TRSul terreno final"`, `"<eixo> - TRSul escavação"`,
/// `"<eixo> - TRSul"` e `"<perfil> - TRSul"`.
///
/// `projeto_nome` vai em `<Project name>`; `carimbo` é a data e a hora da escrita (quem chama
/// escolhe; esta função não lê o relógio).
///
/// # Erros
/// Erro do cálculo (código 1), com os avisos da leitura antes dele; erro da colagem (código 1),
/// com os avisos do projeto e do cálculo antes; ou erro de escrita (código 1, por número que não
/// é finito).
pub fn exportar_do_projeto(
    projeto: &Projeto,
    projeto_nome: &str,
    carimbo: Carimbo,
) -> Result<SaidaExportar, ErroCli> {
    let entrada = entrada_do_landxml(projeto).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    exportar_do_projeto_com(projeto, &entrada, projeto_nome, carimbo)
}

/// Gera o LandXML do canal a partir de um [`Projeto`] e uma [`Entrada`] já carregada.
///
/// # Erros
/// Erro do cálculo, da colagem ou de escrita do LandXML (código 1).
pub fn exportar_do_projeto_com(
    projeto: &Projeto,
    entrada: &Entrada,
    projeto_nome: &str,
    carimbo: Carimbo,
) -> Result<SaidaExportar, ErroCli> {
    let calculo =
        calcular_com(projeto, entrada).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    let mut avisos = projeto.avisos.clone();
    avisos.extend(calculo.avisos.iter().cloned());
    let (terreno_final, avisos_colagem) = colar(&calculo.terreno, calculo.corredor.escavacao())
        .map_err(|e| {
            ErroCli::dados(format!("colagem da escavação no terreno: {e}"))
                .com_avisos_antes(&avisos)
        })?;
    avisos.extend(avisos_da_colagem(&avisos_colagem));
    let nome_terreno = format!("{} - TRSul terreno final", calculo.nome_eixo);
    let nome_escavacao = format!("{} - TRSul escavação", calculo.nome_eixo);
    let nome_alinhamento = format!("{} - TRSul", calculo.nome_eixo);
    let nome_perfil = format!("{} - TRSul", calculo.nome_perfil);
    let exportacao = Exportacao {
        origem: calculo.terreno.origem(),
        projeto: projeto_nome,
        carimbo,
        superficies: vec![
            SuperficieExportada {
                nome: &nome_terreno,
                tin: &terreno_final,
            },
            SuperficieExportada {
                nome: &nome_escavacao,
                tin: calculo.corredor.escavacao(),
            },
        ],
        alinhamentos: vec![AlinhamentoExportado {
            nome: &nome_alinhamento,
            eixo: &calculo.eixo,
            perfil: Some(PerfilExportado {
                nome: &nome_perfil,
                perfil: &calculo.perfil,
            }),
        }],
    };
    let landxml = escrever(&exportacao).map_err(|e| ErroCli::dados(format!("LandXML: {e}")))?;
    Ok(SaidaExportar {
        landxml,
        terreno_final,
        avisos_colagem,
        avisos,
    })
}

/// LandXML do canal como [`Corpo`]: `csv` leva o texto do LandXML e `avisos` os de
/// [`exportar_do_projeto`].
///
/// # Erros
/// Os de [`exportar_do_projeto`].
pub fn landxml_do_projeto(
    projeto: &Projeto,
    projeto_nome: &str,
    carimbo: Carimbo,
) -> Result<Corpo, ErroCli> {
    let saida = exportar_do_projeto(projeto, projeto_nome, carimbo)?;
    Ok(Corpo {
        csv: saida.landxml,
        avisos: saida.avisos,
    })
}

/// Ficha da seção-tipo do projeto em CSV (`parametro;lado;valor;unidade`), com os valores
/// resolvidos (padrões incluídos), um bloco por lado e o revestimento se houver. Não calcula
/// nada: só lê os parâmetros.
pub fn ficha_secao_tipo(projeto: &Projeto) -> String {
    let mut t = String::from("parametro;lado;valor;unidade\n");
    linha(
        &mut t,
        "largura_fundo",
        "",
        &fixo(projeto.largura_fundo, CASAS_METRICAS),
        "m",
    );
    linha(
        &mut t,
        "faixa_busca",
        "",
        &fixo(projeto.faixa_busca, CASAS_METRICAS),
        "m",
    );
    for (lado, p) in [
        ("esquerdo", &projeto.esquerdo),
        ("direito", &projeto.direito),
    ] {
        bloco_do_lado(&mut t, lado, p);
    }
    if let Some(r) = &projeto.revestimento {
        linha(
            &mut t,
            "revestimento.espessura_fundo",
            "",
            &fixo(r.espessura_fundo, CASAS_METRICAS),
            "m",
        );
        linha(
            &mut t,
            "revestimento.espessura_taludes",
            "",
            &fixo(r.espessura_taludes, CASAS_METRICAS),
            "m",
        );
        linha(
            &mut t,
            "revestimento.altura",
            "",
            &fixo(r.altura, CASAS_METRICAS),
            "m",
        );
        linha(
            &mut t,
            "revestimento.material",
            "",
            &celula(&r.material),
            "",
        );
    }
    t
}

/// Uma linha da ficha.
fn linha(t: &mut String, parametro: &str, lado: &str, valor: &str, unidade: &str) {
    t.push_str(&format!("{parametro};{lado};{valor};{unidade}\n"));
}

/// As oito grandezas de um lado da seção-tipo, na ordem da ficha.
fn bloco_do_lado(t: &mut String, lado: &str, p: &ParametrosDoLado) {
    let m = |v: f64| fixo(v, CASAS_METRICAS);
    linha(t, "talude_rocha", lado, &m(p.talude_rocha), "H:V");
    linha(t, "berma_rocha_altura", lado, &m(p.berma_rocha_altura), "m");
    linha(
        t,
        "berma_rocha_largura",
        lado,
        &m(p.berma_rocha_largura),
        "m",
    );
    linha(t, "largura_transicao", lado, &m(p.largura_transicao), "m");
    linha(t, "talude_solo", lado, &m(p.talude_solo), "H:V");
    linha(t, "berma_solo_altura", lado, &m(p.berma_solo_altura), "m");
    linha(t, "berma_solo_largura", lado, &m(p.berma_solo_largura), "m");
    linha(t, "talude_aterro", lado, &m(p.talude_aterro), "H:V");
}

/// Comando `exportar`: lê o projeto e devolve o LandXML. O nome do projeto é só o do arquivo;
/// a data e a hora são as do relógio (erro do relógio: instante zero).
pub(crate) fn exportar(caminho: &str) -> Result<Corpo, ErroCli> {
    let projeto = ler_projeto(caminho)?;
    let nome = Path::new(caminho)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let segundos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    landxml_do_projeto(&projeto, &nome, Carimbo::de_segundos_unix(segundos))
}

/// Comando `ficha`: lê o projeto e devolve a ficha da seção-tipo.
pub(crate) fn ficha(caminho: &str) -> Result<Corpo, ErroCli> {
    let projeto = ler_projeto(caminho)?;
    Ok(Corpo {
        csv: ficha_secao_tipo(&projeto),
        avisos: projeto.avisos.clone(),
    })
}

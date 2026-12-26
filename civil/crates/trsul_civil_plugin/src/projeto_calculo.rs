//! Projeto do desenho pronto para calcular (passo 4C, C3): lê o texto guardado no DWG, acha o
//! LandXML (pelo caminho salvo ou pelo nome na pasta do desenho) e avisa quando o arquivo mudou
//! desde a importação. Sem janela; os erros são as mensagens que o comando repassa.

use std::path::{Path, PathBuf};

use civil_cli::projeto::{CristaDaEnsecadeira, Fonte, Projeto};
use civil_cli::{
    Entrada, EntradaObra, ErroCli, entrada_do_landxml, entrada_obra_do_landxml,
    projeto_da_barragem, projeto_da_ensecadeira, rotular_superficie_propria,
};
use ocs_plugin_api::host::HostApi;

use crate::landxml_dwg::{self, RegistroLandXml};
use crate::leitura_nativa::{
    DadosNativosBrutos, PerfilRequisito, extrair_dados_nativos_para, montar_entrada_nativa,
    montar_entrada_nativa_obra,
};
use crate::projeto::texto_do_registro;
use crate::projeto_dwg::DICIONARIO;

/// Caminho alternativo do LandXML: um arquivo de mesmo nome na pasta do desenho, se existir.
/// `None` sem pasta do desenho ou sem o arquivo ali.
pub(crate) fn alternativa(salvo: &Path, pasta_do_dwg: Option<&Path>) -> Option<PathBuf> {
    let pasta = pasta_do_dwg?;
    let nome = salvo.file_name()?;
    let candidato = pasta.join(nome);
    candidato.is_file().then_some(candidato)
}

/// Aviso de que o LandXML mudou desde a importação (compara o registro gravado com o arquivo de agora).
/// O `TRS_CANALCOMPLETO` não o mostra, nem no canal (`sem_aviso_do_landxml`) nem nos volumes (`ja_mostrados`),
/// porque a janela já traz o arquivo que vale. Com superfícies velhas no desenho, o registro guarda o
/// tamanho e a data antigos, e quem avisa é o aviso de superfície velha (`superficies`), em toda rodada
/// até o usuário apagá-las.
pub(crate) const AVISO_LANDXML_MUDOU: &str =
    "o LandXML mudou desde a importação (tamanho ou data); os desenhos usam o arquivo atual";

/// `true` se o arquivo em uso difere do registrado na importação: tamanho diferente ou data
/// diferente quando as duas existem. Sem data de um dos lados, compara só o tamanho.
pub(crate) fn mudou(salvo: &RegistroLandXml, atual: &RegistroLandXml) -> bool {
    if salvo.tamanho != atual.tamanho {
        return true;
    }
    match (salvo.modificado, atual.modificado) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

/// Fonte geométrica do projeto pronta para o fio de cálculo.
#[derive(Debug, Clone)]
pub(crate) enum FonteCalculo {
    LandXml,
    Desenho(Box<DadosNativosBrutos>),
}

/// Projeto, fonte geométrica e identificadores de eixo/perfil resolvidos para ensecadeira ou
/// barragem.
pub(crate) struct ObraPreparada {
    pub projeto: Projeto,
    pub fonte: FonteCalculo,
    pub avisos: Vec<String>,
    pub nome_eixo: Option<String>,
    pub nome_perfil: Option<String>,
}

/// Constrói a [`Entrada`] a partir da fonte escolhida (para rodar dentro do fio com pulso).
pub(crate) fn entrada_da_fonte(
    projeto: &Projeto,
    fonte: &FonteCalculo,
) -> Result<Entrada, ErroCli> {
    let res = match fonte {
        FonteCalculo::LandXml => entrada_do_landxml(projeto),
        FonteCalculo::Desenho(brutos) => montar_entrada_nativa(brutos).map_err(ErroCli::dados),
    };
    res.map_err(|mut e| {
        let mut todos = projeto.avisos.clone();
        todos.append(&mut e.avisos);
        e.avisos = todos;
        e
    })
}

/// [`entrada_obra_da_fonte`] para a ensecadeira `id`: erro da superfície própria dela sai com a
/// chave `ensecadeira.<id>.terreno`/`.rocha` no texto, e não com `superficie.terreno`/`.rocha`.
pub(crate) fn entrada_obra_da_ensecadeira(
    projeto: &Projeto,
    id: &str,
    fonte: &FonteCalculo,
    nome_eixo: Option<&str>,
    nome_perfil: Option<&str>,
) -> Result<EntradaObra, ErroCli> {
    entrada_obra_da_fonte(projeto, fonte, nome_eixo, nome_perfil).map_err(|erro| {
        match projeto
            .ensecadeiras
            .iter()
            .find(|e| e.id == id || e.nome == id)
        {
            Some(ens) => rotular_superficie_propria(erro, ens),
            None => erro,
        }
    })
}

/// Constrói a [`EntradaObra`] (com perfil longitudinal opcional) a partir da fonte escolhida.
pub(crate) fn entrada_obra_da_fonte(
    projeto: &Projeto,
    fonte: &FonteCalculo,
    nome_eixo: Option<&str>,
    nome_perfil: Option<&str>,
) -> Result<EntradaObra, ErroCli> {
    let res = match fonte {
        FonteCalculo::LandXml => entrada_obra_do_landxml(projeto, nome_eixo, nome_perfil),
        FonteCalculo::Desenho(brutos) => montar_entrada_nativa_obra(brutos).map_err(ErroCli::dados),
    };
    res.map_err(|mut e| {
        let mut todos = projeto.avisos.clone();
        todos.append(&mut e.avisos);
        e.avisos = todos;
        e
    })
}

/// Lê e interpreta o texto do projeto guardado no desenho, sem resolver LandXML nem objetos
/// nativos.
pub(crate) fn ler_projeto_do_texto(texto: &str) -> Result<Projeto, String> {
    Projeto::ler(texto, Path::new(""))
        .map_err(|e| format!("o projeto do desenho está incompleto ou inválido: {e}"))
}

/// Lê o projeto padrão (`TRSUL_CIVIL`) do desenho sem resolver LandXML nem objetos nativos.
pub(crate) fn ler_projeto_do_desenho(host: &dyn HostApi) -> Result<Projeto, String> {
    let texto = texto_do_registro(host, crate::projeto_dwg::NOME)?.ok_or_else(|| {
        "o desenho não tem projeto TRSul; rode TRS_IMPORTARLANDXML e TRS_SECAOTIPO (ou TRS_PROJETO)"
            .to_owned()
    })?;
    ler_projeto_do_texto(&texto)
}

/// Lê o projeto do desenho para calcular. Devolve o projeto (com a fonte já resolvida) e os
/// avisos próprios desta etapa (troca de arquivo e LandXML mudado). Os avisos do próprio projeto
/// vêm depois, pelo corredor.
///
/// # Erros
/// Sem projeto no desenho, projeto incompleto ou inválido, LandXML ausente (também na pasta do
/// desenho), ou arquivo que não se consegue ler.
pub(crate) fn projeto_para_calcular(
    host: &dyn HostApi,
) -> Result<(Projeto, FonteCalculo, Vec<String>), String> {
    projeto_do_registro(host, crate::projeto_dwg::NOME)
}

/// Lê e resolve o projeto a partir de um XRecord específico no dicionário `TRSUL_CIVIL`.
pub(crate) fn projeto_do_registro(
    host: &dyn HostApi,
    registro: &str,
) -> Result<(Projeto, FonteCalculo, Vec<String>), String> {
    let texto = texto_do_registro(host, registro)?.ok_or_else(|| {
        if registro == crate::projeto_dwg::NOME {
            "o desenho não tem projeto TRSul; rode TRS_IMPORTARLANDXML e TRS_SECAOTIPO (ou TRS_PROJETO)"
                .to_owned()
        } else {
            format!("o acesso «{registro}» não existe no desenho")
        }
    })?;
    projeto_de_texto(host, &texto)
}

/// Lê e resolve a fonte (`LandXml` ou `Desenho`) de um texto de projeto já pronto em memória.
pub(crate) fn projeto_de_texto(
    host: &dyn HostApi,
    texto: &str,
) -> Result<(Projeto, FonteCalculo, Vec<String>), String> {
    let mut projeto = ler_projeto_do_texto(texto)?;
    let nome_eixo = projeto.eixo.clone();
    let nome_perfil = projeto.perfil.clone();
    let (fonte, avisos) = resolver_fonte_para(
        host,
        &mut projeto,
        nome_eixo.as_deref(),
        PerfilRequisito::Obrigatorio(nome_perfil.as_deref()),
    )?;
    Ok((projeto, fonte, avisos))
}

/// Resolve a fonte geométrica (`LandXml` ou `Desenho`) para o eixo e requisito de perfil dados.
pub(crate) fn resolver_fonte_para(
    host: &dyn HostApi,
    projeto: &mut Projeto,
    nome_eixo: Option<&str>,
    perfil_req: PerfilRequisito<'_>,
) -> Result<(FonteCalculo, Vec<String>), String> {
    let mut avisos = Vec::new();

    if projeto.fonte == Fonte::Desenho {
        let brutos = extrair_dados_nativos_para(
            host.document(),
            &projeto.superficie_terreno,
            projeto.superficie_rocha.as_deref(),
            nome_eixo,
            perfil_req,
        )?;
        return Ok((FonteCalculo::Desenho(Box::new(brutos)), avisos));
    }

    let pasta_do_dwg = host
        .document_path(host.tab_id())
        .and_then(|p| p.parent().map(Path::to_path_buf));
    if !projeto.landxml.exists() {
        let salvo = projeto.landxml.display().to_string();
        match alternativa(&projeto.landxml, pasta_do_dwg.as_deref()) {
            Some(novo) => {
                avisos.push(format!(
                    "o LandXML «{salvo}» não existe; usando «{}», da pasta do desenho",
                    novo.display()
                ));
                projeto.landxml = novo;
            }
            None => {
                return Err(format!(
                    "o LandXML «{salvo}» não existe (nem na pasta do desenho); importe de novo com TRS_IMPORTARLANDXML"
                ));
            }
        }
    }

    let atual = landxml_dwg::do_arquivo(&projeto.landxml)?;
    let salvo = match host.read_xrecord(DICIONARIO, landxml_dwg::NOME) {
        Ok(entradas) => landxml_dwg::de_entradas(&entradas).ok(),
        Err(_) => None,
    };
    if let Some(salvo) = salvo
        && mudou(&salvo, &atual)
    {
        avisos.push(AVISO_LANDXML_MUDOU.to_owned());
    }
    Ok((FonteCalculo::LandXml, avisos))
}

/// Resolve o projeto e a fonte geométrica (`LandXml` ou `Desenho`) para uma ensecadeira específica,
/// sem exigir perfil longitudinal quando a crista é fixa.
pub(crate) fn preparar_ensecadeira(
    host: &dyn HostApi,
    texto: Option<&str>,
    alvo: Option<&str>,
) -> Result<ObraPreparada, String> {
    let projeto = match texto {
        Some(t) => ler_projeto_do_texto(t)?,
        None => ler_projeto_do_desenho(host)?,
    };
    let ens = match alvo {
        Some(nome) => projeto
            .ensecadeiras
            .iter()
            .find(|e| e.id == nome || e.nome == nome)
            .ok_or_else(|| format!("ensecadeira «{nome}» não encontrada no projeto"))?,
        None => match projeto.ensecadeiras.as_slice() {
            [unica] => unica,
            [] => return Err("o projeto não define nenhuma ensecadeira".to_owned()),
            _ => return Err("o projeto tem mais de uma ensecadeira; informe o nome".to_owned()),
        },
    };
    let nome_eixo = ens.eixo.clone().or_else(|| projeto.eixo.clone());
    let nome_perfil = match &ens.crista {
        CristaDaEnsecadeira::CotaFixa(_) => None,
        CristaDaEnsecadeira::Perfil(p) => Some(p.clone()),
    };
    let perfil_req = match nome_perfil.as_deref() {
        Some(p) => PerfilRequisito::Obrigatorio(Some(p)),
        None => PerfilRequisito::Nenhum,
    };
    // Superfícies próprias da ensecadeira valem antes de resolver a fonte (LandXML ou desenho).
    let mut projeto = projeto_da_ensecadeira(&projeto, ens);
    let (fonte, avisos) =
        resolver_fonte_para(host, &mut projeto, nome_eixo.as_deref(), perfil_req)?;
    Ok(ObraPreparada {
        projeto,
        fonte,
        avisos,
        nome_eixo,
        nome_perfil,
    })
}

/// Resolve o projeto e a fonte geométrica (`LandXml` ou `Desenho`) para uma barragem específica,
/// sem exigir perfil longitudinal quando a crista é fixa.
pub(crate) fn preparar_barragem(
    host: &dyn HostApi,
    texto: Option<&str>,
    alvo: Option<&str>,
) -> Result<ObraPreparada, String> {
    let projeto = match texto {
        Some(t) => ler_projeto_do_texto(t)?,
        None => ler_projeto_do_desenho(host)?,
    };
    let bar = match alvo {
        Some(nome) => projeto
            .barragens
            .iter()
            .find(|b| b.id == nome || b.nome == nome)
            .ok_or_else(|| format!("barragem «{nome}» não encontrada no projeto"))?,
        None => match projeto.barragens.as_slice() {
            [unica] => unica,
            [] => return Err("o projeto não define nenhuma barragem".to_owned()),
            _ => return Err("o projeto tem mais de uma barragem; informe o nome".to_owned()),
        },
    };
    let nome_eixo = bar.eixo.clone().or_else(|| projeto.eixo.clone());
    let nome_perfil = match &bar.crista {
        CristaDaEnsecadeira::CotaFixa(_) => None,
        CristaDaEnsecadeira::Perfil(p) => Some(p.clone()),
    };
    let perfil_req = match nome_perfil.as_deref() {
        Some(p) => PerfilRequisito::Obrigatorio(Some(p)),
        None => PerfilRequisito::Nenhum,
    };
    let mut projeto = projeto_da_barragem(&projeto, bar);
    let (fonte, avisos) =
        resolver_fonte_para(host, &mut projeto, nome_eixo.as_deref(), perfil_req)?;
    Ok(ObraPreparada {
        projeto,
        fonte,
        avisos,
        nome_eixo,
        nome_perfil,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;

    /// Pasta temporária única para o teste (apagada no fim).
    struct Pasta(PathBuf);

    impl Pasta {
        fn nova(nome: &str) -> Self {
            let p = std::env::temp_dir().join(format!("trsul-4c-{nome}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Pasta(p)
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn reg(tamanho: u64, modificado: Option<u64>) -> RegistroLandXml {
        RegistroLandXml {
            caminho: "/x/terreno.xml".to_owned(),
            tamanho,
            modificado,
        }
    }

    #[test]
    fn alternativa_acha_o_mesmo_nome_na_pasta_do_desenho() {
        let pasta = Pasta::nova("alt-existe");
        let no_dwg = pasta.0.join("terreno.xml");
        std::fs::write(&no_dwg, "<x/>").unwrap();
        let salvo = PathBuf::from("/outra/pasta/terreno.xml");
        assert_eq!(alternativa(&salvo, Some(&pasta.0)), Some(no_dwg));
    }

    #[test]
    fn alternativa_sem_o_arquivo_na_pasta_e_none() {
        let pasta = Pasta::nova("alt-nao-existe");
        let salvo = PathBuf::from("/outra/pasta/terreno.xml");
        assert_eq!(alternativa(&salvo, Some(&pasta.0)), None);
    }

    #[test]
    fn alternativa_sem_pasta_do_desenho_e_none() {
        let salvo = PathBuf::from("/outra/pasta/terreno.xml");
        assert_eq!(alternativa(&salvo, None), None);
    }

    #[test]
    fn alternativa_ignora_pasta_com_o_nome_no_lugar_de_arquivo() {
        let pasta = Pasta::nova("alt-pasta");
        std::fs::create_dir_all(pasta.0.join("terreno.xml")).unwrap();
        let salvo = PathBuf::from("/outra/pasta/terreno.xml");
        assert_eq!(alternativa(&salvo, Some(&pasta.0)), None);
    }

    #[test]
    fn landxml_mudado_desde_a_importacao_avisa_e_o_mesmo_nao() {
        use crate::teste_host::{PLANO_XML, host_com_projeto};
        let mut h = host_com_projeto("50", "");
        let arquivo = landxml_dwg::do_arquivo(Path::new(PLANO_XML)).unwrap();
        let salvo = RegistroLandXml {
            tamanho: arquivo.tamanho + 1,
            ..arquivo.clone()
        };
        h.xrecords.insert(
            landxml_dwg::NOME.to_owned(),
            landxml_dwg::para_entradas(&salvo),
        );
        let (_, _, avisos) = projeto_para_calcular(&h).unwrap();
        assert!(
            avisos
                .iter()
                .any(|a| a.starts_with("o LandXML mudou desde a importação")),
            "{avisos:?}"
        );
        h.xrecords.insert(
            landxml_dwg::NOME.to_owned(),
            landxml_dwg::para_entradas(&arquivo),
        );
        let (_, _, avisos) = projeto_para_calcular(&h).unwrap();
        assert!(avisos.is_empty(), "{avisos:?}");
    }

    #[test]
    fn entrada_obra_da_ensecadeira_cita_o_terreno_proprio_inexistente() {
        use crate::teste_host::PLANO_XML;
        // Sem host: o LandXML de teste do plugin e um projeto lido direto do texto (A2).
        let texto = format!(
            "\
landxml = {PLANO_XML}
superficie.terreno = TERRENO
ensecadeira.e1.cota_crista = 10
ensecadeira.e1.largura_crista = 6
ensecadeira.e1.talude_montante = 2
ensecadeira.e1.talude_jusante = 1,5
ensecadeira.e1.material_casca = enrocamento
ensecadeira.e1.terreno = NAO_EXISTE
"
        );
        let proj = Projeto::ler(&texto, Path::new(".")).unwrap();
        // Como em `preparar_ensecadeira`: o projeto já sai com as superfícies próprias da ensecadeira.
        let proprio = projeto_da_ensecadeira(&proj, &proj.ensecadeiras[0]);
        let erro = match entrada_obra_da_ensecadeira(
            &proprio,
            "e1",
            &FonteCalculo::LandXml,
            Some("Eixo"),
            None,
        ) {
            Err(e) => e,
            Ok(_) => panic!("terreno próprio inexistente deveria falhar"),
        };
        let msg = erro.to_string();
        assert!(msg.contains("NAO_EXISTE"), "mensagem: {msg}");
        assert!(msg.contains("ensecadeira.e1.terreno"), "mensagem: {msg}");
        assert!(!msg.contains("superficie.terreno"), "mensagem: {msg}");
    }

    #[test]
    fn mesmo_tamanho_e_mesma_data_nao_mudou() {
        assert!(!mudou(&reg(100, Some(5)), &reg(100, Some(5))));
    }

    #[test]
    fn tamanho_diferente_mudou_mesmo_com_a_mesma_data() {
        assert!(mudou(&reg(100, Some(5)), &reg(101, Some(5))));
    }

    #[test]
    fn data_diferente_mudou_com_o_mesmo_tamanho() {
        assert!(mudou(&reg(100, Some(5)), &reg(100, Some(6))));
    }

    #[test]
    fn data_ausente_de_um_lado_compara_so_o_tamanho() {
        assert!(!mudou(&reg(100, None), &reg(100, Some(6))));
        assert!(!mudou(&reg(100, Some(5)), &reg(100, None)));
        assert!(mudou(&reg(100, None), &reg(99, Some(6))));
    }
}

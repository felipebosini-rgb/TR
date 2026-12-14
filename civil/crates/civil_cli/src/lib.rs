//! Programa de linha de comando `trsul-civil` da extensão civil: toda a lógica fica aqui
//! (testável); o `main.rs` só lê os argumentos, chama [`executar`] e escreve a saída.
//!
//! Comandos (ver `docs/civil_cli.md`):
//! - `trsul-civil sumario ARQUIVO.xml`: superfícies e alinhamentos do LandXML;
//! - `trsul-civil volumes PROJETO.txt`: semissoma por estaca (corte em solo e rocha, aterro,
//!   revestimento);
//! - `trsul-civil superficies PROJETO.txt`: volume entre superfícies (TIN), bruto e descontado
//!   da cunha, lado a lado com a semissoma (só totais);
//! - `trsul-civil hidraulica PROJETO.txt`: tabela do canal e perda de carga da adução;
//! - `trsul-civil exportar PROJETO.txt`: LandXML do canal (terreno final, superfície de
//!   escavação, eixo e perfil) na saída padrão, para voltar ao Civil 3D;
//! - `trsul-civil ficha PROJETO.txt`: ficha da seção-tipo (CSV);
//! - `trsul-civil comparar <A.xml> <SUP_A> <B.xml> <SUP_B> [--passo P] [--volume-referencia V]`:
//!   compara duas superfícies TIN (área comum, volumes e diferença de cota `B − A`);
//! - `trsul-civil cava ARQUIVO.cava [--saida-csv CSV] [--saida-xml XML] [--terreno-final XML] [--passo-conferencia 2.0]`:
//!   cálculo de cava por contorno, volumes e conferência por fatias;
//! - `trsul-civil bim --entrada PROJETO.json --ifc SAIDA.ifc`: quantitativos BIM e IFC;
//! - `trsul-civil ferros ARQUIVO.ifc [--perda 10] [--saida CSV] [--xlsx XLSX]`: lista de ferros de
//!   armaduras (CSV; com `--xlsx`, também a planilha `.xlsx`);
//! - `trsul-civil ajuda`.
//!
//! O plugin `trsul_civil_plugin` usa esta lib pelas funções `volumes_do_projeto`,
//! `superficies_do_projeto`, `hidraulica_do_projeto`, `corredor_do_projeto`,
//! `terreno_final_do_projeto` (com `avisos_da_colagem`), `exportar_do_projeto`,
//! `ficha_secao_tipo` e `calcular_cava_definicao`.
//!
//! O resultado (CSV com `;` e vírgula decimal; LandXML no `exportar`) vai para a saída padrão;
//! avisos e erros, em português, para a de erro, prefixados `aviso:` e `erro:`. Código de saída:
//! 0 ok, 1 erro nos dados, 2 uso errado.
#![forbid(unsafe_code)]

mod cmd_barragem;
mod cmd_bim;
mod cmd_cava;
mod cmd_comparar;
mod cmd_corredor;
mod cmd_ensecadeira;
mod cmd_exportar;
pub mod cmd_ferros;
mod cmd_hidraulica;
mod cmd_sumario;
mod cmd_superficies;
mod cmd_volumes;
mod comum;
pub mod formato;
pub mod projeto;

pub use civil_landxml::Carimbo;
pub use civil_superficie::AvisosColagem;
pub use cmd_barragem::{
    CorredorBarragemDoProjeto, barragem, barragem_do_projeto, barragem_do_projeto_com,
    corredor_barragem_do_projeto, corredor_barragem_do_projeto_com, csv_da_barragem,
    projeto_da_barragem,
};
pub use cmd_bim::bim;
pub use cmd_cava::{
    CavaDefinicao, ConferenciaFatias, CorteCalculado, CorteDaCava, FonteSuperficieCava,
    PASSO_CONFERENCIA_PADRAO, ResultadoCava, calcular_cava_com_superficies,
    calcular_cava_definicao, cava, conferir_por_fatias, cortar_cava, csv_da_cava, landxml_da_cava,
    terreno_final_da_cava,
};
pub use cmd_comparar::{
    PASSO_PADRAO, ResultadoComparacao, TOLERANCIA_VEREDITO_PCT, VereditoComparacao, comparar,
    comparar_arquivos, comparar_tins, csv_da_comparacao,
};
pub use cmd_corredor::{CorredorDoProjeto, corredor_do_projeto, corredor_do_projeto_com};
pub use cmd_ensecadeira::{
    CorredorEnsecadeiraDoProjeto, corredor_ensecadeira_do_projeto,
    corredor_ensecadeira_do_projeto_com, csv_da_ensecadeira, ensecadeira, ensecadeira_do_projeto,
    ensecadeira_do_projeto_com, projeto_da_ensecadeira, rotular_superficie_propria,
};
pub use cmd_exportar::{
    SaidaExportar, TerrenoFinalDoProjeto, avisos_da_colagem, exportar_do_projeto,
    exportar_do_projeto_com, terreno_final_do_projeto, terreno_final_do_projeto_com,
};
use cmd_exportar::{exportar, ficha};
pub use cmd_exportar::{ficha_secao_tipo, landxml_do_projeto};
pub use cmd_ferros::ferros;
pub use cmd_hidraulica::{
    LinhaCanal, csv_do_canal, csv_do_circuito, hidraulica, hidraulica_do_projeto,
    hidraulica_do_projeto_com,
};
pub use cmd_sumario::{csv_do_sumario, sumario};
pub use cmd_superficies::{
    csv_das_superficies, superficies, superficies_do_projeto, superficies_do_projeto_com,
};
pub use cmd_volumes::{csv_do_volume, volumes, volumes_do_projeto, volumes_do_projeto_com};
pub use comum::{
    Corpo, Entrada, EntradaObra, ErroCli, MAX_ESTACAS, entrada_do_landxml, entrada_obra_do_landxml,
    estaca_texto,
};

/// Texto de ajuda.
pub const AJUDA: &str = "\
trsul-civil: cálculo civil da extensão TRSul (volumes, hidráulica, cava e exportação do canal de desvio)

uso:
  trsul-civil sumario ARQUIVO.xml     lista superfícies e alinhamentos do LandXML
  trsul-civil volumes PROJETO.txt     volumes por semissoma (corte em solo e rocha, aterro,
                                      revestimento), por estaca
  trsul-civil superficies PROJETO.txt volume entre superfícies (TIN), bruto e descontado da
                                      cunha, lado a lado com a semissoma (só totais)
  trsul-civil hidraulica PROJETO.txt  tabela hidráulica do canal e perda de carga da adução
  trsul-civil exportar PROJETO.txt    LandXML do canal (terreno final, superfície de
                                      escavação, eixo e perfil) para voltar ao Civil 3D
  trsul-civil ficha PROJETO.txt       ficha da seção-tipo (CSV)
  trsul-civil ensecadeira PROJETO.txt [NOME]  volumes por material da ensecadeira (CSV)
  trsul-civil barragem PROJETO.txt [NOME]     volumes por material da barragem de aterro (CSV)
  trsul-civil comparar A.xml SUP_A B.xml SUP_B [--passo P] [--volume-referencia V]
                                      compara duas superfícies TIN (área comum, volumes e
                                      diferença de cota B − A)
  trsul-civil cava ARQUIVO.cava [opções]
                                      cava por contorno, volumes, conferência por fatias,
                                      --saida-csv, --saida-xml, --terreno-final, --passo-conferencia
  trsul-civil bim --entrada J --ifc I quantitativos BIM e exportação IFC4/IFC2X3
  trsul-civil ferros ARQUIVO.ifc [--perda 10] [--saida CSV] [--xlsx XLSX]
                                      lista de ferros a partir de IFC de armaduras
  trsul-civil ajuda                   mostra este texto (também -h e --help)

O resultado é um CSV (separador `;`, vírgula decimal) na saída padrão; no `exportar`, LandXML.
Avisos e erros vão para a saída de erro, com os prefixos `aviso:` e `erro:`.
Código de saída: 0 ok; 1 erro nos dados; 2 uso errado.
O formato do PROJETO.txt está em docs/civil_cli.md e em exemplos/projeto-exemplo.txt.
";

/// Saída de uma execução: o que escrever em cada fluxo e o código de saída.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saida {
    /// Texto para a saída padrão.
    pub stdout: String,
    /// Texto para a saída de erro.
    pub stderr: String,
    /// Código de saída do processo.
    pub codigo: u8,
}

/// Executa o programa com os argumentos (sem o nome do programa).
///
/// Nunca entra em pânico: qualquer problema vira código de saída 1 (dados) ou 2 (uso).
pub fn executar(args: &[String]) -> Saida {
    let resposta = match args {
        [] => Err(ErroCli::uso("faltou o comando")),
        [c, resto @ ..] if c == "bim" => bim(resto),
        [c] if e_ajuda(c) => {
            return Saida {
                stdout: AJUDA.to_owned(),
                stderr: String::new(),
                codigo: 0,
            };
        }
        [c, resto @ ..] if c == "comparar" => cmd_comparar::executar_comparar(resto),
        [c, resto @ ..] if c == "cava" => cava(resto),
        [c, rest @ ..] if c == "ferros" => ferros(rest),
        [c, arquivo] => match c.as_str() {
            "sumario" => sumario(arquivo),
            "volumes" => volumes(arquivo),
            "superficies" => superficies(arquivo),
            "hidraulica" => hidraulica(arquivo),
            "exportar" => exportar(arquivo),
            "ficha" => ficha(arquivo),
            "ensecadeira" => ensecadeira(arquivo, None),
            "barragem" => barragem(arquivo, None),
            outro if e_ajuda(outro) => Err(ErroCli::uso("`ajuda` não leva argumento")),
            outro => Err(ErroCli::uso(format!("comando desconhecido: `{outro}`"))),
        },
        [c, arquivo, nome] if c == "ensecadeira" => ensecadeira(arquivo, Some(nome)),
        [c, arquivo, nome] if c == "barragem" => barragem(arquivo, Some(nome)),
        [c, ..] => match c.as_str() {
            "ensecadeira" => Err(ErroCli::uso(
                "`ensecadeira` leva o arquivo do projeto e, opcionalmente, o nome/id da ensecadeira",
            )),
            "barragem" => Err(ErroCli::uso(
                "`barragem` leva o arquivo do projeto e, opcionalmente, o nome/id da barragem",
            )),
            "sumario" | "volumes" | "superficies" | "hidraulica" | "exportar" | "ficha" => Err(
                ErroCli::uso(format!("`{c}` leva exatamente um argumento (o arquivo)")),
            ),
            outro if e_ajuda(outro) => Err(ErroCli::uso("`ajuda` não leva argumento")),
            outro => Err(ErroCli::uso(format!("comando desconhecido: `{outro}`"))),
        },
    };
    match resposta {
        Ok(corpo) => Saida {
            stdout: corpo.csv,
            stderr: corpo.avisos.iter().map(|a| linha("aviso", a)).collect(),
            codigo: 0,
        },
        Err(e) => {
            // Os avisos de antes do erro (por exemplo «1.000» lido como 1) vêm primeiro.
            let mut stderr: String = e.avisos.iter().map(|a| linha("aviso", a)).collect();
            stderr.push_str(&linha("erro", &e.mensagem));
            if e.codigo == 2 {
                stderr.push_str(
                    "uso: trsul-civil <sumario|volumes|superficies|hidraulica|exportar|ficha|ensecadeira|barragem|cava|bim|ferros|ajuda> [ARQUIVO]\n",
                );
                stderr.push_str(
                    "uso: trsul-civil comparar <A.xml> <SUPERFICIE_A> <B.xml> <SUPERFICIE_B> [--passo P] [--volume-referencia V]\n",
                );
            }
            Saida {
                stdout: e.parcial,
                stderr,
                codigo: e.codigo,
            }
        }
    }
}

fn e_ajuda(c: &str) -> bool {
    matches!(c, "ajuda" | "-h" | "--help")
}

/// Uma linha de saída de erro: prefixo, texto numa linha só e quebra de linha.
fn linha(prefixo: &str, texto: &str) -> String {
    format!("{prefixo}: {}\n", texto.replace(['\n', '\r'], " "))
}

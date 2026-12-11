//! Leitura de armaduras em IFC (STEP), agrupamento por posição, numeração estável
//! (`N1..Nn`), posições avulsas, ajustes do projetista (`VAR.`), resumo por aço e bitola
//! com perda configurável e exportação CSV.
//!
//! Depende apenas de `civil_base`, `aco_catalogo` e da biblioteca padrão.
#![forbid(unsafe_code)]

pub mod chamadas;
mod ifc;

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::fs;
use std::path::Path;

pub use aco_catalogo::{Aco, Bitola, ErroCatalogo, excede_comprimento_padrao};
pub use chamadas::{
    Barra3D, ChamadaAgrupada, CotaExterna, DetalheDobrado, ElementoCorte, ErroChamada, PlanoCorte,
    TipoDobra, agrupar_chamadas, formatar_etiqueta_detalhe, formatar_texto_chamada,
    gerar_detalhe_dobrado,
};
pub use ifc::ler_ifc_armaduras;

/// Perda padrão de aço (10% = 0,10).
pub const PERDA_PADRAO: f64 = 0.10;

/// Erros da lista de armaduras e do leitor IFC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroLista {
    /// Falha ao ler o arquivo IFC do disco.
    LeituraArquivo(String),
    /// Arquivo IFC sem nenhuma entidade STEP reconhecida.
    IfcSemEntidades,
    /// Diâmetro no IFC não corresponde a nenhuma bitola do catálogo.
    Catalogo(ErroCatalogo),
    /// Comprimento unitário inválido no IFC ou na entrada.
    ComprimentoInvalido,
    /// Quantidade inválida (deve ser maior que zero).
    QuantidadeInvalida,
    /// Percentual ou fração de perda inválido (NaN, infinito ou negativo).
    PerdaInvalida,
    /// Posição solicitada não existe na lista.
    PosicaoNaoEncontrada(u32),
}

impl From<ErroCatalogo> for ErroLista {
    fn from(erro: ErroCatalogo) -> Self {
        Self::Catalogo(erro)
    }
}

impl fmt::Display for ErroLista {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LeituraArquivo(msg) => write!(f, "não foi possível ler o IFC: {msg}"),
            Self::IfcSemEntidades => write!(f, "arquivo IFC sem entidades STEP válidas"),
            Self::Catalogo(e) => write!(f, "{e}"),
            Self::ComprimentoInvalido => {
                write!(f, "comprimento de barra inválido: deve ser maior que zero")
            }
            Self::QuantidadeInvalida => {
                write!(f, "quantidade de barras inválida: deve ser maior que zero")
            }
            Self::PerdaInvalida => {
                write!(
                    f,
                    "perda inválida: deve ser um número finito e não negativo"
                )
            }
            Self::PosicaoNaoEncontrada(pos) => {
                write!(f, "posição N{pos} não encontrada na lista")
            }
        }
    }
}

impl std::error::Error for ErroLista {}

/// Uma posição consolidada na lista de ferros (`N1..Nn`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PosicaoLista {
    /// Número da posição (`1` corresponde a `N1`).
    pub pos: u32,
    /// Categoria do aço (`CA-50` ou `CA-60`).
    pub aco: Aco,
    /// Bitola adotada.
    pub bitola: Bitola,
    /// Quantidade de barras adotada.
    pub quantidade: u32,
    /// Comprimento unitário adotado, em centímetros inteiros.
    pub c_unt_cm: u32,
    /// Código de formato ISO CD 3766 (ou descrição de formato).
    pub formato: String,
    /// Parâmetros geométricos do formato em centímetros inteiros.
    pub parametros_cm: Vec<(char, i32)>,
    /// Indica se a posição foi inserida manualmente como avulsa (etapa 6.3).
    pub avulsa: bool,
    /// Indica se a posição sofreu ajuste manual do projetista (`VAR.`).
    pub ajustada: bool,
    /// Quantidade original do modelo antes do ajuste, quando alterada.
    pub quant_modelo: Option<u32>,
    /// Comprimento unitário original do modelo (cm) antes do ajuste, quando alterado.
    pub c_unt_modelo_cm: Option<u32>,
    /// Bitola original do modelo antes do ajuste, quando alterada.
    pub bitola_modelo: Option<Bitola>,
}

impl PosicaoLista {
    /// Comprimento total da posição, em centímetros (`quantidade * c_unt_cm`).
    #[must_use]
    pub const fn c_tot_cm(&self) -> u64 {
        (self.quantidade as u64) * (self.c_unt_cm as u64)
    }

    /// Etiqueta da coluna `OBS.` (`"avulsa"`, `"VAR."`, `"avulsa, VAR."` ou `""`).
    #[must_use]
    pub fn observacao(&self) -> &'static str {
        match (self.avulsa, self.ajustada) {
            (true, true) => "avulsa, VAR.",
            (true, false) => "avulsa",
            (false, true) => "VAR.",
            (false, false) => "",
        }
    }
}

/// Dados para inclusão de uma posição avulsa (etapa 6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NovaAvulsa {
    /// Categoria do aço.
    pub aco: Aco,
    /// Bitola da barra.
    pub bitola: Bitola,
    /// Quantidade de barras.
    pub quantidade: u32,
    /// Comprimento unitário em centímetros inteiros.
    pub c_unt_cm: u32,
    /// Código ou descrição do formato.
    pub formato: String,
    /// Parâmetros geométricos em centímetros inteiros.
    pub parametros_cm: Vec<(char, i32)>,
}

/// Ajustes manuais do projetista sobre uma posição existente (etapa 6.3).
///
/// Os campos `Some(...)` substituem o valor adotado mantendo o valor original do modelo
/// preservado nos campos `*_modelo` da [`PosicaoLista`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AjustePosicao {
    /// Nova quantidade adotada.
    pub quantidade: Option<u32>,
    /// Novo comprimento unitário adotado, em cm.
    pub c_unt_cm: Option<u32>,
    /// Nova bitola adotada.
    pub bitola: Option<Bitola>,
}

/// Linha do resumo de aço por categoria (`CA-50` / `CA-60`) e bitola.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinhaResumo {
    /// Categoria do aço.
    pub aco: Aco,
    /// Bitola.
    pub bitola: Bitola,
    /// Comprimento total sem perda, em metros.
    pub comprimento_sem_perda_m: f64,
    /// Comprimento total com perda aplicada, em metros.
    pub comprimento_com_perda_m: f64,
    /// Massa total sem perda, em kg.
    pub massa_sem_perda_kg: f64,
    /// Massa total com perda aplicada, em kg.
    pub massa_com_perda_kg: f64,
}

/// Totais consolidados de uma categoria de aço (`CA-50` ou `CA-60`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TotalPorAco {
    /// Categoria do aço.
    pub aco: Aco,
    /// Comprimento total sem perda, em metros.
    pub comprimento_sem_perda_m: f64,
    /// Comprimento total com perda, em metros.
    pub comprimento_com_perda_m: f64,
    /// Massa total sem perda, em kg.
    pub massa_sem_perda_kg: f64,
    /// Massa total com perda, em kg.
    pub massa_com_perda_kg: f64,
}

/// Resumo completo da lista de armaduras.
#[derive(Debug, Clone, PartialEq)]
pub struct ResumoLista {
    /// Fração de perda aplicada (ex.: `0.10` para `10%`).
    pub perda_fracao: f64,
    /// Linhas agrupadas e ordenadas por `(aco, bitola)`.
    pub linhas: Vec<LinhaResumo>,
    /// Totais separados por categoria de aço (`CA-50` e `CA-60`).
    pub por_aco: Vec<TotalPorAco>,
    /// Número total de barras somando todas as posições.
    pub total_barras: u64,
    /// Comprimento total sem perda, em metros.
    pub total_sem_perda_m: f64,
    /// Comprimento total com perda, em metros.
    pub total_com_perda_m: f64,
    /// Massa total sem perda, em kg.
    pub total_sem_perda_kg: f64,
    /// Massa total com perda, em kg.
    pub total_com_perda_kg: f64,
}

/// Lista consolidada de posições de armadura e seus avisos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListaDeFerros {
    /// Posições da lista, com numeração estável `N1..Nn`.
    pub posicoes: Vec<PosicaoLista>,
    /// Avisos gerados na leitura ou inclusão (ex.: bitola fora da NBR 7480, barra > 12 m).
    pub avisos: Vec<String>,
}

impl ListaDeFerros {
    /// Lê um arquivo IFC (STEP) do disco e consolida as posições de armadura.
    pub fn ler_arquivo(caminho: &Path) -> Result<Self, ErroLista> {
        let conteudo = fs::read_to_string(caminho)
            .map_err(|e| ErroLista::LeituraArquivo(format!("{}: {e}", caminho.display())))?;
        ler_ifc_armaduras(&conteudo)
    }

    /// Adiciona uma posição avulsa com numeração estável (`max_pos + 1`) e marcada como `avulsa`.
    pub fn adicionar_avulsa(&mut self, nova: NovaAvulsa) -> Result<u32, ErroLista> {
        if nova.quantidade == 0 {
            return Err(ErroLista::QuantidadeInvalida);
        }
        if nova.c_unt_cm == 0 {
            return Err(ErroLista::ComprimentoInvalido);
        }
        if !nova.bitola.dentro_nbr7480() {
            self.avisos.push(format!(
                "Bitola fora da NBR 7480 padrão: Ø{} mm",
                nova.bitola.texto_mm()
            ));
        }
        if excede_comprimento_padrao(nova.c_unt_cm) {
            self.avisos.push(format!(
                "Barra com comprimento > 12 m ({} cm)",
                nova.c_unt_cm
            ));
        }
        let prox = self
            .posicoes
            .iter()
            .map(|p| p.pos)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        self.posicoes.push(PosicaoLista {
            pos: prox,
            aco: nova.aco,
            bitola: nova.bitola,
            quantidade: nova.quantidade,
            c_unt_cm: nova.c_unt_cm,
            formato: nova.formato,
            parametros_cm: nova.parametros_cm,
            avulsa: true,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
        });
        Ok(prox)
    }

    /// Remove a posição `pos`, preservando a numeração (e eventuais buracos) das demais.
    pub fn remover_posicao(&mut self, pos: u32) -> bool {
        let antes = self.posicoes.len();
        self.posicoes.retain(|p| p.pos != pos);
        self.posicoes.len() < antes
    }

    /// Renumera sequencialmente as posições atuais (`1..=len`), fechando eventuais buracos.
    pub fn renumerar(&mut self) {
        for (idx, p) in self.posicoes.iter_mut().enumerate() {
            p.pos = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        }
    }

    /// Aplica ajustes manuais do projetista na posição `pos`, preservando os valores
    /// originais do modelo nos campos `*_modelo` e marcando `ajustada = true` (`VAR.`).
    pub fn ajustar_posicao(&mut self, pos: u32, ajuste: AjustePosicao) -> Result<(), ErroLista> {
        if let Some(q) = ajuste.quantidade
            && q == 0
        {
            return Err(ErroLista::QuantidadeInvalida);
        }
        if let Some(c) = ajuste.c_unt_cm
            && c == 0
        {
            return Err(ErroLista::ComprimentoInvalido);
        }
        let Some(p) = self.posicoes.iter_mut().find(|p| p.pos == pos) else {
            return Err(ErroLista::PosicaoNaoEncontrada(pos));
        };

        if let Some(q) = ajuste.quantidade
            && q != p.quantidade
        {
            if p.quant_modelo.is_none() {
                p.quant_modelo = Some(p.quantidade);
            }
            p.quantidade = q;
            p.ajustada = true;
        }
        if let Some(c) = ajuste.c_unt_cm
            && c != p.c_unt_cm
        {
            if p.c_unt_modelo_cm.is_none() {
                p.c_unt_modelo_cm = Some(p.c_unt_cm);
            }
            p.c_unt_cm = c;
            p.ajustada = true;
        }
        if let Some(b) = ajuste.bitola
            && b != p.bitola
        {
            if p.bitola_modelo.is_none() {
                p.bitola_modelo = Some(p.bitola);
            }
            p.bitola = b;
            p.ajustada = true;
        }
        Ok(())
    }

    /// Calcula o resumo consolidado por aço (`CA-50` e `CA-60`) e bitola com a perda informada
    /// (por exemplo `0.10` para 10%).
    pub fn resumo(&self, perda_fracao: f64) -> Result<ResumoLista, ErroLista> {
        if !perda_fracao.is_finite() || perda_fracao < 0.0 {
            return Err(ErroLista::PerdaInvalida);
        }

        let mut por_chave: BTreeMap<(Aco, Bitola), u64> = BTreeMap::new();
        let mut total_barras: u64 = 0;

        for p in &self.posicoes {
            total_barras = total_barras.saturating_add(u64::from(p.quantidade));
            let entry = por_chave.entry((p.aco, p.bitola)).or_insert(0);
            *entry = entry.saturating_add(p.c_tot_cm());
        }

        let mut linhas = Vec::with_capacity(por_chave.len());
        let mut total_sem_perda_m = 0.0;
        let mut total_com_perda_m = 0.0;
        let mut total_sem_perda_kg = 0.0;
        let mut total_com_perda_kg = 0.0;

        let mut acum_aco: BTreeMap<Aco, (f64, f64, f64, f64)> = BTreeMap::new();

        for ((aco, bitola), tot_cm) in por_chave {
            let sem_m = (tot_cm as f64) / 100.0;
            let com_m = sem_m * (1.0 + perda_fracao);
            let massa_lin = bitola.massa_nominal_kg_m();
            let sem_kg = sem_m * massa_lin;
            let com_kg = com_m * massa_lin;

            total_sem_perda_m += sem_m;
            total_com_perda_m += com_m;
            total_sem_perda_kg += sem_kg;
            total_com_perda_kg += com_kg;

            let aco_entry = acum_aco.entry(aco).or_insert((0.0, 0.0, 0.0, 0.0));
            aco_entry.0 += sem_m;
            aco_entry.1 += com_m;
            aco_entry.2 += sem_kg;
            aco_entry.3 += com_kg;

            linhas.push(LinhaResumo {
                aco,
                bitola,
                comprimento_sem_perda_m: sem_m,
                comprimento_com_perda_m: com_m,
                massa_sem_perda_kg: sem_kg,
                massa_com_perda_kg: com_kg,
            });
        }

        let por_aco = acum_aco
            .into_iter()
            .map(|(aco, (sm, cm, skg, ckg))| TotalPorAco {
                aco,
                comprimento_sem_perda_m: sm,
                comprimento_com_perda_m: cm,
                massa_sem_perda_kg: skg,
                massa_com_perda_kg: ckg,
            })
            .collect();

        Ok(ResumoLista {
            perda_fracao,
            linhas,
            por_aco,
            total_barras,
            total_sem_perda_m,
            total_com_perda_m,
            total_sem_perda_kg,
            total_com_perda_kg,
        })
    }

    /// Exporta a lista no formato CSV (`POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.` + `RESUMO`).
    pub fn exportar_csv(&self, perda_fracao: f64) -> Result<String, ErroLista> {
        let resumo = self.resumo(perda_fracao)?;
        let mut out = String::new();
        out.push_str("POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.\n");
        for p in &self.posicoes {
            let _ = writeln!(
                out,
                "{};{};{};{};{};{}",
                p.pos,
                p.bitola.texto_mm(),
                p.quantidade,
                p.c_unt_cm,
                p.c_tot_cm(),
                p.observacao()
            );
        }

        let perda_pct = (perda_fracao * 100.0).round() as u32;
        let _ = writeln!(out, "\nRESUMO +{perda_pct}%");
        out.push_str("Aço;Diâmetro (mm);Total(m);Peso(kg)\n");
        for l in &resumo.linhas {
            let _ = writeln!(
                out,
                "{};{};{};{}",
                l.aco,
                l.bitola.texto_mm(),
                format!("{:.2}", l.comprimento_com_perda_m).replace('.', ","),
                format!("{:.2}", l.massa_com_perda_kg).replace('.', ","),
            );
        }
        let _ = writeln!(
            out,
            ";;TOTAL;{}",
            format!("{:.2}", resumo.total_com_perda_kg).replace('.', ",")
        );
        Ok(out)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn lista_exemplo() -> ListaDeFerros {
        ListaDeFerros {
            posicoes: vec![
                PosicaoLista {
                    pos: 1,
                    aco: Aco::CA50,
                    bitola: Bitola::D10,
                    quantidade: 10,
                    c_unt_cm: 200,
                    formato: "00".to_owned(),
                    parametros_cm: vec![('A', 200)],
                    avulsa: false,
                    ajustada: false,
                    quant_modelo: None,
                    c_unt_modelo_cm: None,
                    bitola_modelo: None,
                },
                PosicaoLista {
                    pos: 2,
                    aco: Aco::CA60,
                    bitola: Bitola::D5,
                    quantidade: 20,
                    c_unt_cm: 100,
                    formato: "51".to_owned(),
                    parametros_cm: vec![('A', 20), ('B', 30)],
                    avulsa: false,
                    ajustada: false,
                    quant_modelo: None,
                    c_unt_modelo_cm: None,
                    bitola_modelo: None,
                },
            ],
            avisos: Vec::new(),
        }
    }

    #[test]
    fn posicao_avulsa_e_numeracao_estavel_com_buraco_e_renumerar() {
        let mut lista = lista_exemplo();
        let pos_avulsa = lista
            .adicionar_avulsa(NovaAvulsa {
                aco: Aco::CA50,
                bitola: Bitola::D12_5,
                quantidade: 4,
                c_unt_cm: 350,
                formato: "21".to_owned(),
                parametros_cm: vec![('A', 50), ('B', 250), ('C', 50)],
            })
            .expect("avulsa válida");
        assert_eq!(pos_avulsa, 3);
        assert!(lista.posicoes[2].avulsa);
        assert_eq!(lista.posicoes[2].observacao(), "avulsa");

        // Remove N2 preservando o buraco (N1 e N3 permanecem)
        assert!(lista.remover_posicao(2));
        assert!(!lista.remover_posicao(99));
        let nums: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(nums, vec![1, 3]);

        // Nova avulsa após buraco pega max + 1 = 4
        let pos_4 = lista
            .adicionar_avulsa(NovaAvulsa {
                aco: Aco::CA50,
                bitola: Bitola::D8,
                quantidade: 2,
                c_unt_cm: 120,
                formato: "00".to_owned(),
                parametros_cm: vec![('A', 120)],
            })
            .expect("avulsa válida");
        assert_eq!(pos_4, 4);

        // Renumerar fecha os buracos para 1..=3
        lista.renumerar();
        let nums_renum: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(nums_renum, vec![1, 2, 3]);
    }

    #[test]
    fn ajuste_manual_preserva_valor_do_modelo_e_marca_var() {
        let mut lista = lista_exemplo();
        lista
            .ajustar_posicao(
                1,
                AjustePosicao {
                    quantidade: Some(15),
                    c_unt_cm: Some(220),
                    bitola: Some(Bitola::D12_5),
                },
            )
            .expect("ajuste válido");

        let p = &lista.posicoes[0];
        assert!(p.ajustada);
        assert_eq!(p.observacao(), "VAR.");
        assert_eq!(p.quantidade, 15);
        assert_eq!(p.c_unt_cm, 220);
        assert_eq!(p.bitola, Bitola::D12_5);
        // Valores originais do modelo preservados!
        assert_eq!(p.quant_modelo, Some(10));
        assert_eq!(p.c_unt_modelo_cm, Some(200));
        assert_eq!(p.bitola_modelo, Some(Bitola::D10));

        // Segundo ajuste não sobrescreve o valor original do modelo
        lista
            .ajustar_posicao(
                1,
                AjustePosicao {
                    quantidade: Some(18),
                    c_unt_cm: None,
                    bitola: None,
                },
            )
            .expect("segundo ajuste válido");
        let p = &lista.posicoes[0];
        assert_eq!(p.quantidade, 18);
        assert_eq!(p.quant_modelo, Some(10));
    }

    #[test]
    fn resumo_separa_ca50_e_ca60_e_aplica_perda() {
        let lista = lista_exemplo();
        let r = lista.resumo(PERDA_PADRAO).expect("resumo válido");
        assert_eq!(r.por_aco.len(), 2);
        assert_eq!(r.por_aco[0].aco, Aco::CA50);
        assert_eq!(r.por_aco[1].aco, Aco::CA60);
        assert_eq!(r.total_barras, 30);
        // CA-50: 10*200cm = 20 m -> +10% = 22 m * 0.617 = 13.574 kg
        // CA-60: 20*100cm = 20 m -> +10% = 22 m * 0.154 = 3.388 kg
        assert!((r.total_sem_perda_m - 40.0).abs() <= 1e-9);
        assert!((r.total_com_perda_m - 44.0).abs() <= 1e-9);
        assert!((r.total_com_perda_kg - (13.574 + 3.388)).abs() <= 1e-6);

        let csv = lista.exportar_csv(PERDA_PADRAO).expect("csv válido");
        assert!(csv.contains("POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS."));
        assert!(csv.contains("RESUMO +10%"));
        assert!(csv.contains("CA-50;10;22,00;13,57"));
        assert!(csv.contains("CA-60;5;22,00;3,39"));
    }

    #[test]
    fn leitor_ifc_respeita_unidade_centi_milli_e_metre() {
        let ifc_centi = "\
ISO-10303-21;
DATA;
#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);
#20=IFCPRODUCTDEFINITIONSHAPE($,$,(#21));
#21=IFCSHAPEREPRESENTATION(#1,'Body','SweptSolid',(#22,#23));
#30=IFCREINFORCINGBAR('g',#1,'B1',$,'CA-50',#1,#20,$,$,1.25,$,500.0,$,$);
ENDSEC;
END-ISO-10303-21;
";
        let lista = ler_ifc_armaduras(ifc_centi).expect("ifc válido");
        assert_eq!(lista.posicoes.len(), 1);
        assert_eq!(lista.posicoes[0].quantidade, 2);
        assert_eq!(lista.posicoes[0].bitola, Bitola::D12_5);
        assert_eq!(lista.posicoes[0].c_unt_cm, 500);
    }

    #[test]
    fn gabarito_sfq_cm_super_ifc() {
        let Ok(caminho_str) = std::env::var("TR_GABARITO_SFQ_IFC") else {
            return;
        };
        let caminho = Path::new(&caminho_str);
        if !caminho.exists() {
            return;
        }
        let lista = ListaDeFerros::ler_arquivo(caminho).expect("leitura do gabarito IFC");
        let resumo = lista.resumo(0.0).expect("resumo sem perda");
        assert_eq!(lista.posicoes.len(), 68);
        assert_eq!(resumo.total_barras, 7694);
        assert!(
            (resumo.total_sem_perda_m - 31659.34).abs() <= 0.1,
            "comprimento total = {:.2} m",
            resumo.total_sem_perda_m
        );
        let total_t = resumo.total_sem_perda_kg / 1000.0;
        assert!(
            (total_t - 41.59).abs() <= 0.05,
            "massa total = {total_t:.4} t"
        );

        let por_bitola = |b: Bitola| -> f64 {
            resumo
                .linhas
                .iter()
                .filter(|l| l.bitola == b)
                .map(|l| l.comprimento_sem_perda_m)
                .sum()
        };
        assert!((por_bitola(Bitola::D8) - 702.24).abs() <= 0.05);
        assert!((por_bitola(Bitola::D10) - 7273.15).abs() <= 0.05);
        assert!((por_bitola(Bitola::D12_5) - 11254.98).abs() <= 0.05);
        assert!((por_bitola(Bitola::D16) - 5250.00).abs() <= 0.05);
        assert!((por_bitola(Bitola::D20) - 7178.97).abs() <= 0.05);
    }
}

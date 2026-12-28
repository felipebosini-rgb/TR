//! Armação padrão de peça (Parte 6C1): XRecord `ARMADURA_PECAS` no dicionário `TRSUL_CIVIL`, esquema 1 (código 70),
//! com uma linha `A|…` por peça armada. O registro de conjuntos continua sendo a fonte da receita; aqui ficam o que
//! o rearmar precisa: a origem da peça (o id BIM, ou o texto do IFC do Revit), o tipo, os campos da janela e a faixa
//! de ids dos conjuntos (`primeiro-ultimo`, contígua porque o `trocar_grupo` dá ids seguidos).
//!
//! Formato da linha: `A|id|origem|tipo|campos|primeiro-ultimo`.
//! - `id`: número da armação no desenho (maior id + 1, contando as linhas ilegíveis cujo id se lê e os números que as
//!   pranchas de peça citam).
//! - `origem`: `B:<id da peça BIM>` ou `I:<texto>`. Divide no PRIMEIRO `:` (o id pode ter `:`).
//! - `tipo`: `pilar`, `viga`, `laje`, `sapata`, `muro` ou `parede`. Pilar, viga, laje, sapata e muro são armados pelo
//!   comando; a parede é só lida e regravada.
//! - `campos`: os da janela, no formato de [`crate::conjunto_janela`] (separados por `;`); vazio = nenhum.
//! - `primeiro-ultimo`: faixa dos ids dos conjuntos da armação.
//!
//! Leitura tolerante: linha ilegível vai para `ilegiveis` e a gravação a regrava igual; entrada do XRecord que não é
//! texto também sai crua. Uma linha cuja faixa não tem mais conjunto no registro vale como peça não armada e sai na
//! próxima gravação.

use aco_lista::conjunto::RegistroConjuntos;
use ocs_plugin_api::host::{HostApi, XRecordEntry, XRecordValue};

use crate::conjunto_janela::{self, CampoJanela};
use crate::projeto_dwg::DICIONARIO;

/// Nome do XRecord das armações de peça.
pub(crate) const NOME_PECAS: &str = "ARMADURA_PECAS";
/// Versão do esquema (primeira entrada do XRecord, código 70).
const VERSAO_ESQUEMA: i16 = 1;
/// Limite, em unidades UTF-16, de uma linha que vai ao XRecord: acima disso o desenho corta o texto sem avisar.
const LIMITE_LINHA_UTF16: usize = 60_000;

/// Tipo da peça armada. Pilar, viga, laje, sapata e muro são armados (Partes 6C1 e 6C2); a parede é lida e regravada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TipoArmacao {
    /// Pilar retangular.
    Pilar,
    /// Viga retangular.
    Viga,
    /// Laje maciça.
    Laje,
    /// Sapata isolada.
    Sapata,
    /// Muro de arrimo.
    Muro,
    /// Parede (só lida e regravada; a parede do muro é armada pelo muro).
    Parede,
}

impl TipoArmacao {
    /// Texto do tipo na linha do XRecord.
    pub(crate) const fn texto(self) -> &'static str {
        match self {
            Self::Pilar => "pilar",
            Self::Viga => "viga",
            Self::Laje => "laje",
            Self::Sapata => "sapata",
            Self::Muro => "muro",
            Self::Parede => "parede",
        }
    }

    /// Tipo a partir do texto da linha; outro texto é `None`.
    fn de_texto(texto: &str) -> Option<Self> {
        match texto {
            "pilar" => Some(Self::Pilar),
            "viga" => Some(Self::Viga),
            "laje" => Some(Self::Laje),
            "sapata" => Some(Self::Sapata),
            "muro" => Some(Self::Muro),
            "parede" => Some(Self::Parede),
            _ => None,
        }
    }
}

/// Origem da peça armada: o id do sólido BIM do TRSul, ou o texto (nome) da peça do IFC do Revit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OrigemPeca {
    /// Id da peça BIM (carimbo `TRSBIM`).
    Bim(String),
    /// Nome da peça do IFC do Revit.
    Ifc(String),
}

impl OrigemPeca {
    /// O id (BIM) ou o texto (IFC), sem o prefixo da linha.
    pub(crate) fn texto(&self) -> &str {
        match self {
            Self::Bim(t) | Self::Ifc(t) => t.as_str(),
        }
    }

    /// `B:<id>` ou `I:<texto>`, como vai para a linha.
    pub(crate) fn para_texto(&self) -> String {
        match self {
            Self::Bim(t) => format!("B:{t}"),
            Self::Ifc(t) => format!("I:{t}"),
        }
    }
}

/// Lê a origem da linha. Prefixo diferente de `B` e `I`, ou texto vazio depois do `:`, é erro.
pub(crate) fn ler_origem(texto: &str) -> Result<OrigemPeca, String> {
    let (prefixo, resto) = texto
        .split_once(':')
        .ok_or_else(|| format!("origem sem «:»: «{texto}»"))?;
    if resto.is_empty() {
        return Err(format!("origem sem texto: «{texto}»"));
    }
    match prefixo {
        "B" => Ok(OrigemPeca::Bim(resto.to_owned())),
        "I" => Ok(OrigemPeca::Ifc(resto.to_owned())),
        outro => Err(format!("origem desconhecida «{outro}»")),
    }
}

/// Confere o texto que vai na linha (id BIM, ou nome do IFC): `|`, `;`, `=`, caractere de controle, texto vazio ou
/// mais de [`conjunto_janela::MAX_NOME_PECA`] caracteres são recusados antes de qualquer gravação.
pub(crate) fn validar_id_peca(id: &str) -> Result<(), String> {
    let ruim = id.is_empty()
        || id.chars().count() > conjunto_janela::MAX_NOME_PECA
        || id
            .chars()
            .any(|c| matches!(c, '|' | ';' | '=') || c.is_control());
    if ruim {
        Err(format!(
            "TRS_ARMAR: o id da peça «{id}» não pode ter |, ; ou = nem passar de {} caracteres; recrie a peça com outro id",
            conjunto_janela::MAX_NOME_PECA
        ))
    } else {
        Ok(())
    }
}

/// Uma peça armada do desenho: o que a janela guardou e a faixa de ids dos conjuntos dela.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DadosPeca {
    /// Número da armação no desenho (não é id de conjunto).
    pub id: u32,
    /// Peça armada (id BIM, ou nome do IFC).
    pub origem: OrigemPeca,
    /// Tipo da peça.
    pub tipo: TipoArmacao,
    /// Campos da janela, para reabrir a janela no rearmar.
    pub campos: Vec<(String, CampoJanela)>,
    /// Primeiro id de conjunto da armação.
    pub primeiro: u32,
    /// Último id de conjunto da armação (inclusive).
    pub ultimo: u32,
}

impl DadosPeca {
    /// `true` se o conjunto `id` é desta armação (a faixa é contígua).
    pub(crate) const fn contem(&self, id: u32) -> bool {
        self.primeiro <= id && id <= self.ultimo
    }

    /// Uma linha `A|…` nova do XRecord. Recusa origem com caractere que quebra a linha, e linha longa demais para o
    /// desenho, antes de qualquer gravação.
    pub(crate) fn para_linha(&self) -> Result<String, String> {
        validar_id_peca(self.origem.texto())?;
        let linha = self.escreve();
        if linha.encode_utf16().count() > LIMITE_LINHA_UTF16 {
            return Err(
                "TRS_ARMAR: os campos da janela são longos demais para guardar no desenho"
                    .to_owned(),
            );
        }
        Ok(linha)
    }

    /// A linha como está, sem conferir: é o que se regrava de uma linha já lida (que não é conferida de novo).
    fn escreve(&self) -> String {
        let campos: Vec<String> = self
            .campos
            .iter()
            .map(|(chave, campo)| conjunto_janela::escreve_campo(chave, campo))
            .collect();
        format!(
            "A|{}|{}|{}|{}|{}-{}",
            self.id,
            self.origem.para_texto(),
            self.tipo.texto(),
            campos.join(";"),
            self.primeiro,
            self.ultimo
        )
    }

    /// Lê uma linha `A|…`. Qualquer campo que não se lê, ou a contagem de campos errada, é erro.
    pub(crate) fn de_linha(linha: &str) -> Result<Self, String> {
        let partes: Vec<&str> = linha.split('|').collect();
        let [a, id, origem, tipo, campos, faixa] = partes.as_slice() else {
            return Err(format!("linha com {} campo(s) em vez de 6", partes.len()));
        };
        if *a != "A" {
            return Err("linha que não começa por A".to_owned());
        }
        let id: u32 = id.parse().map_err(|_| format!("id inválido «{id}»"))?;
        let origem = ler_origem(origem)?;
        let tipo =
            TipoArmacao::de_texto(tipo).ok_or_else(|| format!("tipo desconhecido «{tipo}»"))?;
        let campos = if campos.is_empty() {
            Vec::new()
        } else {
            campos
                .split(';')
                .map(conjunto_janela::ler_campo)
                .collect::<Result<Vec<_>, String>>()?
        };
        let (primeiro, ultimo) = faixa
            .split_once('-')
            .ok_or_else(|| format!("faixa de conjuntos sem «-»: «{faixa}»"))?;
        let primeiro: u32 = primeiro
            .parse()
            .map_err(|_| format!("primeiro conjunto inválido «{primeiro}»"))?;
        let ultimo: u32 = ultimo
            .parse()
            .map_err(|_| format!("último conjunto inválido «{ultimo}»"))?;
        if ultimo < primeiro {
            return Err(format!("faixa invertida «{faixa}»"));
        }
        Ok(Self {
            id,
            origem,
            tipo,
            campos,
            primeiro,
            ultimo,
        })
    }
}

/// Linhas do XRecord: as legíveis, o texto das ilegíveis e as entradas que não são texto, tudo para a gravação
/// preservar (estas vão cruas, como vieram).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Lido {
    /// Armações que se leem.
    pub legiveis: Vec<DadosPeca>,
    /// Linhas de texto que não se leem (regravadas iguais).
    pub ilegiveis: Vec<String>,
    /// Entradas que não são texto (regravadas cruas).
    pub nao_texto: Vec<XRecordEntry>,
}

/// Id da linha `A|id|…`, se ele se lê.
fn id_da_linha(linha: &str) -> Option<u32> {
    linha.split('|').nth(1).and_then(|id| id.parse().ok())
}

/// Lê as armações do desenho. Sem o XRecord, é a lista vazia. Cabeçalho errado (sem esquema 1) é erro; linha
/// ilegível vai para `ilegiveis`.
pub(crate) fn ler(host: &dyn HostApi) -> Result<Lido, String> {
    let entradas = match host.read_xrecord(DICIONARIO, NOME_PECAS) {
        Err(_) => return Ok(Lido::default()),
        Ok(entradas) => entradas,
    };
    let Some(primeira) = entradas.first() else {
        return Err("dados das peças armadas ilegíveis (XRecord vazio)".to_owned());
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(VERSAO_ESQUEMA)) => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!(
                "esquema das peças armadas {v} desconhecido (esperado {VERSAO_ESQUEMA})"
            ));
        }
        _ => {
            return Err("dados das peças armadas ilegíveis (sem esquema, código 70)".to_owned());
        }
    }
    let mut lido = Lido::default();
    for entrada in entradas.iter().skip(1) {
        match &entrada.value {
            XRecordValue::String(linha) => match DadosPeca::de_linha(linha) {
                Ok(peca) => lido.legiveis.push(peca),
                Err(_) => lido.ilegiveis.push(linha.clone()),
            },
            _ => lido.nao_texto.push(entrada.clone()),
        }
    }
    Ok(lido)
}

/// Quantas linhas das armações não se leem (as de texto ilegível e as que não são texto). Cabeçalho que não se lê
/// conta como uma, como nas barras e nas malhas.
pub(crate) fn ilegiveis(host: &dyn HostApi) -> usize {
    ler(host).map_or(1, |lido| lido.ilegiveis.len() + lido.nao_texto.len())
}

/// Próximo número de armação: o maior entre as legíveis, as ilegíveis (cujo id se lê) e `citada` (o maior número que
/// uma prancha ainda cita, de `prancha_registro::maior_armacao_citada`), mais um. Número citado nunca é dado de novo.
pub(crate) fn proximo_id_com(lido: &Lido, citada: u32) -> u32 {
    let legiveis = lido.legiveis.iter().map(|p| p.id);
    let ilegiveis = lido.ilegiveis.iter().filter_map(|l| id_da_linha(l));
    legiveis
        .chain(ilegiveis)
        .chain(std::iter::once(citada))
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

/// `proximo_id_com` sem números citados por pranchas (os testes de antes).
#[cfg(test)]
fn proximo_id(lido: &Lido) -> u32 {
    proximo_id_com(lido, 0)
}

/// A armação legível desta origem que AINDA tem conjunto no registro (linha sem conjunto vale como peça não armada).
/// Com duas linhas da mesma origem, vale a de maior `ultimo`.
pub(crate) fn armacao_da_origem<'a>(
    lido: &'a Lido,
    registro: &RegistroConjuntos,
    origem: &OrigemPeca,
) -> Option<&'a DadosPeca> {
    lido.legiveis
        .iter()
        .filter(|p| p.origem == *origem && tem_conjunto(p, registro))
        .max_by_key(|p| p.ultimo)
}

/// `true` se há linha ILEGÍVEL desta origem (3º campo) cuja faixa (6º campo) ainda tem conjunto no registro. Quem
/// arma por cima dessa linha dobraria o aço sem aviso, então o comando recusa. Faixa que não se lê, ou sem conjunto
/// no registro, não conta: a peça vale como não armada (a linha ilegível nunca sai do desenho, e sem conjunto ela
/// travaria a peça para sempre).
pub(crate) fn ilegivel_da_origem(
    lido: &Lido,
    registro: &RegistroConjuntos,
    origem: &OrigemPeca,
) -> bool {
    let texto = origem.para_texto();
    lido.ilegiveis.iter().any(|linha| {
        let partes: Vec<&str> = linha.split('|').collect();
        let faixa = partes
            .get(5)
            .and_then(|f| f.split_once('-'))
            .and_then(|(p, u)| Some((p.parse::<u32>().ok()?, u.parse::<u32>().ok()?)));
        partes.get(2) == Some(&texto.as_str())
            && faixa
                .is_some_and(|(p, u)| registro.conjuntos.iter().any(|c| (p..=u).contains(&c.id)))
    })
}

/// A armação legível do tipo dado com o maior `ultimo` entre as que ainda têm conjunto (a «janela lembra o último»).
pub(crate) fn ultima_do_tipo<'a>(
    lido: &'a Lido,
    registro: &RegistroConjuntos,
    tipo: TipoArmacao,
) -> Option<&'a DadosPeca> {
    lido.legiveis
        .iter()
        .filter(|p| p.tipo == tipo && tem_conjunto(p, registro))
        .max_by_key(|p| p.ultimo)
}

/// `true` se alguma conjunto do registro cai na faixa da armação.
fn tem_conjunto(peca: &DadosPeca, registro: &RegistroConjuntos) -> bool {
    registro.conjuntos.iter().any(|c| peca.contem(c.id))
}

/// Grava as armações: as legíveis cuja faixa ainda tem conjunto no `registro` (menos a de mesmo `id` de `novo`), mais
/// `novo`, e as ilegíveis e as que não são texto como vieram. As legíveis saem sem conferência (só `novo` é conferido,
/// antes, por [`DadosPeca::para_linha`]): uma linha que se lê não pode travar a gravação de outra peça. Cria o XRecord
/// ou atualiza o que existe.
pub(crate) fn atualizar(
    host: &mut dyn HostApi,
    registro: &RegistroConjuntos,
    novo: Option<DadosPeca>,
) -> Result<(), String> {
    atualizar_varias(host, registro, novo.into_iter().collect())
}

/// Como [`atualizar`], para várias armações novas de uma vez: sai toda linha legível cujo `id` é o de alguma nova, e
/// as novas entram no fim, na ordem dada. Todas as linhas novas são conferidas antes de qualquer gravação.
pub(crate) fn atualizar_varias(
    host: &mut dyn HostApi,
    registro: &RegistroConjuntos,
    novas: Vec<DadosPeca>,
) -> Result<(), String> {
    let lido = ler(host)?;
    let mut linhas: Vec<String> = Vec::new();
    for peca in lido
        .legiveis
        .iter()
        .filter(|p| !novas.iter().any(|n| n.id == p.id))
        .filter(|p| tem_conjunto(p, registro))
    {
        linhas.push(peca.escreve());
    }
    for peca in &novas {
        linhas.push(peca.para_linha()?);
    }
    linhas.extend(lido.ilegiveis.iter().cloned());

    let mut entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA)];
    entradas.extend(linhas.into_iter().map(|l| XRecordEntry::string(1, l)));
    entradas.extend(lido.nao_texto.iter().cloned());
    let gravado = if host.read_xrecord(DICIONARIO, NOME_PECAS).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_PECAS, entradas)
    } else {
        host.create_xrecord(DICIONARIO, NOME_PECAS, entradas)
    };
    gravado
        .map(|_| ())
        .map_err(|e| format!("não gravou as peças armadas: {e}"))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::teste_host::FakeHost;
    use aco_lista::conjunto::NovoConjunto;

    fn peca(id: u32, origem: OrigemPeca, primeiro: u32, ultimo: u32) -> DadosPeca {
        DadosPeca {
            id,
            origem,
            tipo: TipoArmacao::Pilar,
            campos: vec![
                ("cobrimento".to_owned(), CampoJanela::Texto("3".to_owned())),
                ("aco".to_owned(), CampoJanela::Indice(0)),
            ],
            primeiro,
            ultimo,
        }
    }

    /// Registro com `n` conjuntos de ids 1 a `n` (origens distintas, para não casar a chave).
    fn registro_com(n: u32) -> RegistroConjuntos {
        let mut r = RegistroConjuntos::default();
        for i in 0..n {
            let novo = NovoConjunto {
                aco: aco_lista::Aco::CA50,
                bitola: aco_lista::Bitola::D10,
                uso: aco_lista::formato::UsoDobra::Barra,
                receita: aco_lista::formato::Receita::reta(100.0),
                origem_m: [f64::from(i) * 0.5, 0.0, 0.0],
                eixo_x: [1.0, 0.0, 0.0],
                eixo_y: [0.0, 1.0, 0.0],
                distribuicao: aco_lista::encosto::Distribuicao::unica(),
                cobrimento_cm: 0.0,
            };
            r.inserir(&aco_lista::ListaDeFerros::default(), novo)
                .expect("conjunto de teste");
        }
        r
    }

    #[test]
    fn linha_vai_e_volta_nos_seis_tipos_e_origens() {
        let tipos = [
            TipoArmacao::Pilar,
            TipoArmacao::Viga,
            TipoArmacao::Laje,
            TipoArmacao::Sapata,
            TipoArmacao::Muro,
            TipoArmacao::Parede,
        ];
        for tipo in tipos {
            let mut original = peca(3, OrigemPeca::Bim("P:1".to_owned()), 1, 16);
            original.tipo = tipo;
            let linha = original.para_linha().expect("linha");
            assert_eq!(linha.split('|').count(), 6, "{linha}");
            assert!(linha.starts_with("A|3|B:P:1|"), "{linha}");
            assert_eq!(DadosPeca::de_linha(&linha).expect("lê"), original);
        }
        let ifc = DadosPeca {
            id: 4,
            origem: OrigemPeca::Ifc("Pilar do Revit 7".to_owned()),
            tipo: TipoArmacao::Viga,
            campos: Vec::new(),
            primeiro: 17,
            ultimo: 17,
        };
        let linha = ifc.para_linha().expect("linha");
        assert_eq!(linha, "A|4|I:Pilar do Revit 7|viga||17-17");
        assert_eq!(DadosPeca::de_linha(&linha).expect("lê"), ifc);
    }

    #[test]
    fn origem_recusa_caractere_que_quebra_a_linha() {
        let ruins = [
            "P|1".to_owned(),
            "P;1".to_owned(),
            "P=1".to_owned(),
            "P\n1".to_owned(),
            String::new(),
            "x".repeat(61),
        ];
        for ruim in ruins {
            let peca = peca(1, OrigemPeca::Bim(ruim), 1, 2);
            let erro = peca.para_linha().expect_err("recusa");
            assert!(erro.starts_with("TRS_ARMAR: o id da peça"), "{erro}");
        }
        let limite = "x".repeat(60);
        assert!(validar_id_peca(&limite).is_ok());
    }

    #[test]
    fn linha_malformada_e_erro() {
        let boa = peca(1, OrigemPeca::Bim("P1".to_owned()), 1, 2)
            .para_linha()
            .expect("linha");
        assert!(DadosPeca::de_linha(&format!("{boa}|x")).is_err());
        assert!(DadosPeca::de_linha(&boa.replacen("A|", "B|", 1)).is_err());
        assert!(
            DadosPeca::de_linha("A|1||pilar||1-2").is_err(),
            "origem vazia"
        );
        assert!(
            DadosPeca::de_linha("A|1|X:P1|pilar||1-2").is_err(),
            "prefixo X"
        );
        assert!(DadosPeca::de_linha("A|1|P1|pilar||1-2").is_err(), "sem «:»");
        assert!(
            DadosPeca::de_linha("A|1|B:P1|circular||1-2").is_err(),
            "tipo"
        );
        assert!(
            DadosPeca::de_linha("A|1|B:P1|pilar||5-3").is_err(),
            "invertida"
        );
        assert!(
            DadosPeca::de_linha("A|1|B:P1|pilar||53").is_err(),
            "sem «-»"
        );
        assert!(DadosPeca::de_linha("A|zz|B:P1|pilar||1-2").is_err(), "id");
    }

    #[test]
    fn leitura_tolerante_preserva_ilegivel_e_nao_texto() {
        let mut host = FakeHost::default();
        let cru = XRecordEntry::int16(71, 42);
        let lixo = "A|9|X:lixo|pilar||1-2".to_owned();
        let entradas = vec![
            XRecordEntry::int16(70, VERSAO_ESQUEMA),
            XRecordEntry::string(
                1,
                peca(1, OrigemPeca::Bim("P1".to_owned()), 1, 16)
                    .para_linha()
                    .expect("linha"),
            ),
            XRecordEntry::string(1, lixo.clone()),
            cru.clone(),
        ];
        host.xrecords.insert(NOME_PECAS.to_owned(), entradas);
        assert_eq!(ilegiveis(&host), 2);
        let registro = registro_com(0);
        atualizar(&mut host, &registro, None).expect("grava");
        let gravadas = host.read_xrecord(DICIONARIO, NOME_PECAS).expect("lê");
        assert!(
            gravadas
                .iter()
                .any(|e| matches!(&e.value, XRecordValue::String(t) if *t == lixo))
        );
        assert_eq!(gravadas.last(), Some(&cru));
        assert_eq!(ilegiveis(&host), 2);
    }

    #[test]
    fn proximo_id_com_numero_citado_maior_menor_ou_ausente() {
        let lido = Lido {
            legiveis: vec![peca(3, OrigemPeca::Bim("P1".to_owned()), 1, 2)],
            ilegiveis: vec!["A|9|lixo".to_owned()],
            nao_texto: Vec::new(),
        };
        // Citado maior: o próximo passa dele (o número citado nunca volta).
        assert_eq!(proximo_id_com(&lido, 50), 51);
        // Citado menor: as armações vivas decidem, como antes.
        assert_eq!(proximo_id_com(&lido, 2), 10);
        // Ausente (zero): igual ao de antes.
        assert_eq!(proximo_id_com(&lido, 0), 10);
        // Sem armação nenhuma, o citado conta: a primeira armação nova passa dele.
        assert_eq!(proximo_id_com(&Lido::default(), 7), 8);
        assert_eq!(proximo_id_com(&Lido::default(), 0), 1);
    }

    #[test]
    fn proximo_id_conta_ilegivel_e_cabecalho_ilegivel_conta_uma() {
        let lido = Lido {
            legiveis: vec![peca(3, OrigemPeca::Bim("P1".to_owned()), 1, 2)],
            ilegiveis: vec!["A|9|lixo".to_owned(), "A|x|lixo".to_owned()],
            nao_texto: Vec::new(),
        };
        assert_eq!(proximo_id(&lido), 10);
        assert_eq!(proximo_id(&Lido::default()), 1);
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_PECAS.to_owned(), vec![XRecordEntry::int16(70, 9)]);
        assert_eq!(ilegiveis(&host), 1);
        assert!(ler(&host).is_err());
    }

    #[test]
    fn faixa_sem_conjunto_nao_conta_como_armada_e_sai_no_atualizar() {
        let mut host = FakeHost::default();
        let registro = registro_com(2);
        let viva = peca(1, OrigemPeca::Bim("P1".to_owned()), 1, 2);
        let morta = peca(2, OrigemPeca::Bim("P2".to_owned()), 40, 42);
        host.xrecords.insert(
            NOME_PECAS.to_owned(),
            vec![
                XRecordEntry::int16(70, VERSAO_ESQUEMA),
                XRecordEntry::string(1, viva.para_linha().expect("linha")),
                XRecordEntry::string(1, morta.para_linha().expect("linha")),
            ],
        );
        let lido = ler(&host).expect("lê");
        assert!(armacao_da_origem(&lido, &registro, &OrigemPeca::Bim("P2".to_owned())).is_none());
        assert!(armacao_da_origem(&lido, &registro, &OrigemPeca::Bim("P1".to_owned())).is_some());
        atualizar(&mut host, &registro, None).expect("grava");
        let lido = ler(&host).expect("lê");
        assert_eq!(lido.legiveis, vec![viva]);
    }

    #[test]
    fn com_duas_linhas_da_mesma_origem_vale_a_de_maior_ultimo() {
        let registro = registro_com(4);
        let antiga = peca(1, OrigemPeca::Bim("P1".to_owned()), 1, 2);
        let nova = peca(2, OrigemPeca::Bim("P1".to_owned()), 3, 4);
        let lido = Lido {
            legiveis: vec![nova.clone(), antiga],
            ilegiveis: Vec::new(),
            nao_texto: Vec::new(),
        };
        let achada = armacao_da_origem(&lido, &registro, &OrigemPeca::Bim("P1".to_owned()));
        assert_eq!(achada.map(|p| p.id), Some(2));
    }

    #[test]
    fn contem_so_a_faixa() {
        let p = peca(1, OrigemPeca::Bim("P1".to_owned()), 5, 9);
        assert!(p.contem(5) && p.contem(9));
        assert!(!p.contem(4) && !p.contem(10));
    }

    #[test]
    fn origem_ifc_passa_pelo_atualizar_sem_mudar() {
        let mut host = FakeHost::default();
        let registro = registro_com(1);
        let ifc = DadosPeca {
            id: 1,
            origem: OrigemPeca::Ifc("Pilar P2".to_owned()),
            tipo: TipoArmacao::Pilar,
            campos: Vec::new(),
            primeiro: 1,
            ultimo: 1,
        };
        atualizar(&mut host, &registro, Some(ifc.clone())).expect("grava");
        assert_eq!(ler(&host).expect("lê").legiveis, vec![ifc]);
    }

    #[test]
    fn limite_de_60_mil_unidades_na_linha_nova() {
        let com = |n: usize| DadosPeca {
            id: 1,
            origem: OrigemPeca::Bim("P1".to_owned()),
            tipo: TipoArmacao::Pilar,
            campos: vec![("x".to_owned(), CampoJanela::Texto("9".repeat(n)))],
            primeiro: 1,
            ultimo: 3,
        };
        let vazio = com(0).para_linha().expect("linha").encode_utf16().count();
        let cabe = 60_000 - vazio;
        let linha = com(cabe).para_linha().expect("60 000 unidades cabem");
        assert_eq!(linha.encode_utf16().count(), 60_000);
        assert_eq!(
            com(cabe + 1).para_linha(),
            Err(
                "TRS_ARMAR: os campos da janela são longos demais para guardar no desenho"
                    .to_owned()
            )
        );
    }
}

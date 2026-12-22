//! Malhas lançadas no desenho (Parte 4B): XRecord `ARMADURA_MALHAS` no dicionário `TRSUL_CIVIL`, esquema 1 (código 70),
//! com uma linha `M|…` por malha. O registro de conjuntos continua sendo a fonte da receita; aqui fica o que a edição
//! precisa para refazer a malha: a janela (campos), o contorno e as aberturas (handles), a referência do corte vertical
//! e a faixa de ids dos conjuntos (`primeiro-ultimo`, contígua porque o `trocar_grupo` dá ids seguidos).
//!
//! Formato da linha: `M|id|campos|contorno|aberturas|ref|primeiro-ultimo|ordem`.
//! - `id`: número da malha (maior id de malha + 1).
//! - `campos`: os da janela, no formato de [`crate::conjunto_janela`] (`chave=i:…` ou `chave=t:…`, separados por `;`).
//! - `contorno`: handle em hexadecimal. `aberturas`: handles em hexadecimal separados por `,`, ou `-`.
//! - `ref`: `-` ou a referência do corte vertical (formato de `conjunto_janela`).
//! - `primeiro-ultimo`: faixa dos ids dos conjuntos da malha, no desenho atual (a edição a troca).
//! - `ordem`: o último id de conjunto do lançamento. É o número que vale para a «mesma referência»: a edição o
//!   preserva, então editar uma malha antiga não a torna a «última».
//!
//! Leitura tolerante: linha ilegível é pulada na leitura e guardada como texto, e a gravação a regrava igual. Entrada
//! do XRecord que não é texto é guardada crua e regravada igual. Ao gravar, saem as malhas cuja faixa não tem mais
//! nenhum conjunto no registro.

use ocs_plugin_api::host::{Handle, HostApi, XRecordEntry, XRecordValue};

use aco_lista::conjunto::RegistroConjuntos;

use crate::barra_contorno::Referencia;
use crate::conjunto_janela::{self, CampoJanela};
use crate::projeto_dwg::DICIONARIO;

/// Nome do XRecord das malhas.
pub(crate) const NOME_MALHAS: &str = "ARMADURA_MALHAS";
/// Versão do esquema (primeira entrada do XRecord, código 70).
const VERSAO_ESQUEMA: i16 = 1;
/// Texto que marca «nenhum» nos campos opcionais.
const SEM: &str = "-";

/// Uma malha do desenho: o que a janela guardou e a faixa de ids dos conjuntos dela.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DadosMalha {
    /// Número da malha no desenho (não é id de conjunto).
    pub id: u32,
    /// Campos da janela, para reabrir a janela na edição.
    pub campos: Vec<(String, CampoJanela)>,
    /// Polilinha do contorno (lida de novo pelo handle na edição).
    pub contorno: Handle,
    /// Aberturas: polilinhas e círculos, pelos handles.
    pub aberturas: Vec<Handle>,
    /// Referência do corte vertical usada no lançamento; `None` na planta.
    pub referencia: Option<Referencia>,
    /// Primeiro id de conjunto da malha.
    pub primeiro: u32,
    /// Último id de conjunto da malha (inclusive), no desenho atual.
    pub ultimo: u32,
    /// Último id de conjunto do lançamento: é o que a «mesma referência» compara. Na edição não muda.
    pub ordem: u32,
}

impl DadosMalha {
    /// `true` se o conjunto `id` é desta malha (a faixa é contígua).
    pub(crate) const fn contem(&self, id: u32) -> bool {
        self.primeiro <= id && id <= self.ultimo
    }

    /// Uma linha `M|…` do XRecord. Recusa número não finito (pelo formato da referência).
    pub(crate) fn para_linha(&self) -> Result<String, String> {
        let campos: Vec<String> = self
            .campos
            .iter()
            .map(|(chave, campo)| conjunto_janela::escreve_campo(chave, campo))
            .collect();
        let aberturas = if self.aberturas.is_empty() {
            SEM.to_owned()
        } else {
            self.aberturas
                .iter()
                .map(|h| escreve_handle(*h))
                .collect::<Vec<String>>()
                .join(",")
        };
        Ok(format!(
            "M|{}|{}|{}|{}|{}|{}-{}|{}",
            self.id,
            campos.join(";"),
            escreve_handle(self.contorno),
            aberturas,
            conjunto_janela::escreve_referencia(self.referencia)?,
            self.primeiro,
            self.ultimo,
            self.ordem
        ))
    }

    /// Lê uma linha `M|…`. Qualquer campo que não se lê, ou a contagem de campos errada, é erro.
    pub(crate) fn de_linha(linha: &str) -> Result<Self, String> {
        let partes: Vec<&str> = linha.split('|').collect();
        let [m, id, campos, contorno, aberturas, referencia, faixa, ordem] = partes.as_slice()
        else {
            return Err(format!("linha com {} campo(s) em vez de 8", partes.len()));
        };
        if *m != "M" {
            return Err("linha que não começa por M".to_owned());
        }
        let id: u32 = id.parse().map_err(|_| format!("id inválido «{id}»"))?;
        let campos = if campos.is_empty() {
            Vec::new()
        } else {
            campos
                .split(';')
                .map(conjunto_janela::ler_campo)
                .collect::<Result<Vec<_>, String>>()?
        };
        let aberturas = if *aberturas == SEM {
            Vec::new()
        } else {
            aberturas
                .split(',')
                .map(ler_handle)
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
        let ordem: u32 = ordem
            .parse()
            .map_err(|_| format!("ordem inválida «{ordem}»"))?;
        Ok(Self {
            id,
            campos,
            contorno: ler_handle(contorno)?,
            aberturas,
            referencia: conjunto_janela::ler_referencia(referencia)?,
            primeiro,
            ultimo,
            ordem,
        })
    }
}

/// Handle em hexadecimal, como o `conjunto_janela` escreve o lado clicado.
fn escreve_handle(handle: Handle) -> String {
    format!("{:X}", handle.value())
}

/// Lê um handle em hexadecimal.
fn ler_handle(texto: &str) -> Result<Handle, String> {
    u64::from_str_radix(texto, 16)
        .map(Handle::new)
        .map_err(|_| format!("handle inválido «{texto}»"))
}

/// Linhas do XRecord: as legíveis, o texto das ilegíveis e as entradas que não são texto, tudo para a gravação
/// preservar (estas vão cruas, como vieram).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Lido {
    pub legiveis: Vec<DadosMalha>,
    pub ilegiveis: Vec<String>,
    pub nao_texto: Vec<XRecordEntry>,
}

/// Id da linha `M|id|…`, se ele se lê.
fn id_da_linha(linha: &str) -> Option<u32> {
    linha.split('|').nth(1).and_then(|id| id.parse().ok())
}

/// Lê as malhas do desenho. Sem o XRecord, é a lista vazia. Cabeçalho errado (sem esquema 1) é erro; linha ilegível
/// vai para `ilegiveis`.
pub(crate) fn ler(host: &dyn HostApi) -> Result<Lido, String> {
    let entradas = match host.read_xrecord(DICIONARIO, NOME_MALHAS) {
        Err(_) => return Ok(Lido::default()),
        Ok(entradas) => entradas,
    };
    let Some(primeira) = entradas.first() else {
        return Err("dados das malhas ilegíveis (XRecord vazio)".to_owned());
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(VERSAO_ESQUEMA)) => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!(
                "esquema das malhas {v} desconhecido (esperado {VERSAO_ESQUEMA})"
            ));
        }
        _ => return Err("dados das malhas ilegíveis (sem esquema, código 70)".to_owned()),
    }
    let mut lido = Lido::default();
    for entrada in entradas.iter().skip(1) {
        match &entrada.value {
            XRecordValue::String(linha) => match DadosMalha::de_linha(linha) {
                Ok(malha) => lido.legiveis.push(malha),
                Err(_) => lido.ilegiveis.push(linha.clone()),
            },
            _ => lido.nao_texto.push(entrada.clone()),
        }
    }
    Ok(lido)
}

/// Referências das malhas do desenho, com a `ordem` de cada uma (o último id de conjunto do lançamento, que é o que
/// a «mesma referência» compara com os ids do `TRS_BARRA`). Só entram as malhas com conjunto no registro. Leitura
/// tolerante: erro de cabeçalho dá a lista vazia (quem conta o erro é [`ilegiveis`]).
pub(crate) fn referencias(host: &dyn HostApi) -> Vec<(u32, Referencia)> {
    let registro = crate::conjunto_dwg::ler_registro(host).unwrap_or_default();
    ler(host).map_or_else(
        |_| Vec::new(),
        |lido| {
            lido.legiveis
                .iter()
                .filter(|m| registro.conjuntos.iter().any(|c| m.contem(c.id)))
                .filter_map(|m| m.referencia.map(|r| (m.ordem, r)))
                .collect()
        },
    )
}

/// Quantas linhas das malhas não se leem (as de texto ilegível e as que não são texto). Cabeçalho que não se lê
/// conta como uma, como nas barras.
pub(crate) fn ilegiveis(host: &dyn HostApi) -> usize {
    ler(host).map_or(1, |lido| lido.ilegiveis.len() + lido.nao_texto.len())
}

/// Próximo número de malha: o maior entre as legíveis e as ilegíveis (cujo id se lê), mais um.
pub(crate) fn proximo_id(lido: &Lido) -> u32 {
    let legiveis = lido.legiveis.iter().map(|m| m.id);
    let ilegiveis = lido.ilegiveis.iter().filter_map(|l| id_da_linha(l));
    legiveis
        .chain(ilegiveis)
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

/// Grava as malhas: as legíveis cuja faixa ainda tem conjunto no `registro` (menos a de `novo`, se houver), mais `novo`,
/// e as ilegíveis como texto. Cria o XRecord ou atualiza o que existe.
pub(crate) fn atualizar(
    host: &mut dyn HostApi,
    registro: &RegistroConjuntos,
    novo: Option<DadosMalha>,
) -> Result<(), String> {
    let lido = ler(host)?;
    let id_novo = novo.as_ref().map(|m| m.id);
    let mut linhas: Vec<String> = Vec::new();
    for malha in lido
        .legiveis
        .iter()
        .filter(|m| Some(m.id) != id_novo)
        .filter(|m| registro.conjuntos.iter().any(|c| m.contem(c.id)))
    {
        linhas.push(malha.para_linha()?);
    }
    if let Some(malha) = &novo {
        linhas.push(malha.para_linha()?);
    }
    linhas.extend(lido.ilegiveis.iter().cloned());

    let mut entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA)];
    entradas.extend(linhas.into_iter().map(|l| XRecordEntry::string(1, l)));
    entradas.extend(lido.nao_texto.iter().cloned());
    let gravado = if host.read_xrecord(DICIONARIO, NOME_MALHAS).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_MALHAS, entradas)
    } else {
        host.create_xrecord(DICIONARIO, NOME_MALHAS, entradas)
    };
    gravado
        .map(|_| ())
        .map_err(|e| format!("não gravou os dados das malhas: {e}"))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::teste_host::FakeHost;
    use aco_lista::conjunto::RegistroConjuntos;

    fn malha(id: u32, primeiro: u32, ultimo: u32) -> DadosMalha {
        DadosMalha {
            id,
            campos: vec![
                ("plano".to_owned(), CampoJanela::Indice(2)),
                ("cota_ref".to_owned(), CampoJanela::Texto("12,5".to_owned())),
            ],
            contorno: Handle::new(0x1A),
            aberturas: vec![Handle::new(0x2B), Handle::new(0x3C)],
            referencia: Some(Referencia {
                r: [1.0, 2.0],
                a: [3.0, 4.0],
                u: [1.0, 0.0],
                cota_m: 5.0,
            }),
            primeiro,
            ultimo,
            ordem: ultimo,
        }
    }

    #[test]
    fn linha_vai_e_volta_com_campos_aberturas_e_referencia() {
        let original = malha(3, 1, 16);
        let linha = original.para_linha().expect("linha");
        assert_eq!(linha.split('|').count(), 8, "{linha}");
        assert!(linha.starts_with("M|3|"), "{linha}");
        assert!(linha.ends_with("|1-16|16"), "{linha}");
        assert_eq!(DadosMalha::de_linha(&linha).expect("lê"), original);
    }

    #[test]
    fn ordem_diferente_do_ultimo_vai_e_volta() {
        // Malha editada: a faixa é nova (21 a 36), a ordem é a do lançamento (16).
        let mut editada = malha(3, 21, 36);
        editada.ordem = 16;
        let linha = editada.para_linha().expect("linha");
        assert!(linha.ends_with("|21-36|16"), "{linha}");
        assert_eq!(DadosMalha::de_linha(&linha).expect("lê"), editada);
    }

    #[test]
    fn sem_aberturas_nem_referencia_usa_traco() {
        let mut sem = malha(4, 17, 20);
        sem.aberturas.clear();
        sem.referencia = None;
        sem.campos.clear();
        let linha = sem.para_linha().expect("linha");
        assert_eq!(linha, "M|4||1A|-|-|17-20|20");
        assert_eq!(DadosMalha::de_linha(&linha).expect("lê"), sem);
    }

    #[test]
    fn linha_malformada_e_erro() {
        let boa = malha(1, 1, 2).para_linha().expect("linha");
        assert!(DadosMalha::de_linha(&format!("{boa}|x")).is_err());
        assert!(DadosMalha::de_linha("M|1|||1A|-|1-2").is_err(), "sem ordem");
        assert!(DadosMalha::de_linha("M|1|||1A|-|5-3|5").is_err());
        assert!(DadosMalha::de_linha("M|1|||1A|-|53|5").is_err());
        assert!(DadosMalha::de_linha("M|1|||zz|-|1-2|2").is_err());
        assert!(DadosMalha::de_linha("M|1|||1A|-|1-2|x").is_err());
        assert!(DadosMalha::de_linha(&boa.replacen("M|", "N|", 1)).is_err());
    }

    #[test]
    fn contem_so_a_faixa() {
        let m = malha(1, 5, 9);
        assert!(m.contem(5) && m.contem(9));
        assert!(!m.contem(4) && !m.contem(10));
    }

    #[test]
    fn proximo_id_passa_do_maior_legivel_ou_ilegivel() {
        let lido = Lido {
            legiveis: vec![malha(3, 1, 2)],
            ilegiveis: vec!["M|9|lixo".to_owned(), "M|x|lixo".to_owned()],
            nao_texto: Vec::new(),
        };
        assert_eq!(proximo_id(&lido), 10);
        assert_eq!(proximo_id(&Lido::default()), 1);
    }

    #[test]
    fn gravacao_poda_faixa_sem_conjunto_e_preserva_ilegivel() {
        let mut host = FakeHost::default();
        let velha = malha(1, 1, 16);
        let lixo = "M|7|isto não se lê".to_owned();
        let entradas = vec![
            XRecordEntry::int16(70, VERSAO_ESQUEMA),
            XRecordEntry::string(1, velha.para_linha().expect("linha")),
            XRecordEntry::string(1, lixo.clone()),
        ];
        host.xrecords.insert(NOME_MALHAS.to_owned(), entradas);
        atualizar(&mut host, &RegistroConjuntos::default(), None).expect("grava");
        let lido = ler(&host).expect("lê");
        assert!(lido.legiveis.is_empty(), "{:?}", lido.legiveis);
        assert_eq!(lido.ilegiveis, vec![lixo]);
    }

    #[test]
    fn ilegiveis_conta_cabecalho_errado_como_uma() {
        let mut host = FakeHost::default();
        assert_eq!(ilegiveis(&host), 0);
        host.xrecords
            .insert(NOME_MALHAS.to_owned(), vec![XRecordEntry::int16(70, 9)]);
        assert_eq!(ilegiveis(&host), 1);
        assert!(ler(&host).is_err());
    }

    #[test]
    fn referencias_vem_com_a_ordem_da_malha() {
        let mut host = FakeHost::default();
        let mut m = malha(2, 5, 9);
        m.ordem = 6; // a faixa (5 a 9) não é a ordem: a referência vem com a ordem do lançamento
        let entradas = vec![
            XRecordEntry::int16(70, VERSAO_ESQUEMA),
            XRecordEntry::string(1, m.para_linha().expect("linha")),
        ];
        host.xrecords.insert(NOME_MALHAS.to_owned(), entradas);
        assert!(referencias(&host).is_empty()); // sem conjunto na faixa, a malha não dá referência
        let mut registro = RegistroConjuntos {
            maior_id: 6,
            ..Default::default()
        };
        let novo = aco_lista::conjunto::NovoConjunto {
            aco: aco_lista::Aco::CA50,
            bitola: aco_lista::Bitola::D10,
            uso: aco_lista::formato::UsoDobra::Barra,
            receita: aco_lista::formato::Receita::reta(100.0),
            origem_m: [0.0; 3],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: aco_lista::encosto::Distribuicao::unica(),
            cobrimento_cm: 0.0,
        };
        registro
            .inserir(&aco_lista::ListaDeFerros::default(), novo)
            .expect("conjunto 7");
        crate::conjunto_dwg::gravar_registro(&mut host, &registro).expect("grava");
        let refs = referencias(&host);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs.first().map(|(id, _)| *id), Some(6));
    }

    #[test]
    fn entrada_que_nao_e_texto_sai_crua_na_gravacao() {
        let mut host = FakeHost::default();
        let cru = XRecordEntry::int16(71, 42);
        let entradas = vec![
            XRecordEntry::int16(70, VERSAO_ESQUEMA),
            XRecordEntry::string(1, malha(1, 1, 16).para_linha().expect("linha")),
            cru.clone(),
        ];
        host.xrecords.insert(NOME_MALHAS.to_owned(), entradas);
        assert_eq!(ilegiveis(&host), 1);
        let registro = RegistroConjuntos::default();
        atualizar(&mut host, &registro, None).expect("grava");
        let gravadas = host.read_xrecord(DICIONARIO, NOME_MALHAS).expect("lê");
        assert_eq!(gravadas.last(), Some(&cru));
        assert_eq!(ilegiveis(&host), 1);
    }
}

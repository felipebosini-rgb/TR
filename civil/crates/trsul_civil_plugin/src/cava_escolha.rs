//! Escolha e cálculo comuns aos três comandos da cava (D3): `TRS_CAVAVOLUMES`, `TRS_CAVATERRENOFINAL`
//! e `TRS_CAVASECAO`.
//!
//! - Escolha: 0 cavas é erro; 1 cava segue direto; 2 ou mais abre a janela «TRSul: cavas do desenho»
//!   (só com as cavas, sem «(nova cava)»). A janela só guarda o registro escolhido e manda o comando
//!   de continuação (`on_dialog_response` não tem `HostApi`).
//! - Carga: lê a cava e aplica os vínculos com as polilinhas (`atualizar_vinculos`, com a flecha da
//!   própria cava). Quem grava regrava o registro quando o vínculo mudou.
//! - Cálculo: TINs pelos nomes do desenho e `calcular_cava_com_superficies`, dentro de `com_pulso`.

use std::time::Instant;

use civil_cli::{
    CavaDefinicao, ErroCli, FonteSuperficieCava, PASSO_CONFERENCIA_PADRAO, ResultadoCava,
    calcular_cava_com_superficies,
};
use civil_superficie::Tin;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow};
use ocs_plugin_api::host::{CommandStep, Document, HostApi, InteractiveCommand};

use crate::canal::avisos;
use crate::cava_desenho::tins_por_nomes;
use crate::cava_registro::{atualizar_vinculos, ler_cava, listar_cavas};
use crate::cava_validacao::escolha_de;
use crate::importar_landxml::{Guarda, guardar, tirar};
use crate::projeto::{gravar_registro, vencido};
use crate::pulso::com_pulso;

/// Título da janela de escolha, igual nos três comandos.
const TITULO_ESCOLHA: &str = "TRSul: cavas do desenho";

/// Janela de escolha de cava: só as cavas do desenho. Guarda o registro e manda o comando de
/// continuação (sem cálculo aqui).
#[derive(Debug)]
pub(crate) struct JanelaEscolhaCava {
    /// Comando público (aparece no prompt).
    pub(crate) comando: &'static str,
    /// Comando interno que retoma a escolha.
    pub(crate) continuacao: &'static str,
    /// Guarda onde o registro escolhido fica até a continuação.
    pub(crate) pendente: &'static Guarda<String>,
    /// `(registro, nome)` de cada cava, na ordem da lista.
    pub(crate) cavas: Vec<(String, String)>,
}

impl InteractiveCommand for JanelaEscolhaCava {
    fn prompt(&self) -> String {
        self.comando.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let opcoes: Vec<String> = self.cavas.iter().map(|(_, n)| n.clone()).collect();
        Some(
            DialogDef::new(TITULO_ESCOLHA)
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "Escolha a cava.".into(),
                    align_h: None,
                }))
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: "cava".into(),
                    label: "Cava".into(),
                    options: opcoes,
                    default_index: 0,
                })),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        let DialogResponse::Submitted(valores) = response else {
            return CommandStep::Cancel;
        };
        let idx = escolha_de(&valores, "cava").unwrap_or(0);
        let Some((registro, _)) = self.cavas.get(idx).cloned() else {
            return CommandStep::Cancel;
        };
        guardar(self.pendente, Ok(registro));
        CommandStep::Dispatch(self.continuacao.to_owned())
    }
}

/// Resultado da escolha da cava.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Escolha {
    /// Não dá para escolher (sem cava): a mensagem de erro.
    Erro(String),
    /// A janela de escolha foi aberta; a continuação retoma o comando.
    Janela,
    /// Cava única (ou a escolhida): o registro.
    Direta(String),
}

/// Escolha da cava para um comando público. Com 2 ou mais cavas abre a janela e guarda o pedido em
/// `pendente` quando o usuário responder.
pub(crate) fn escolher(
    host: &mut dyn HostApi,
    comando: &'static str,
    continuacao: &'static str,
    pendente: &'static Guarda<String>,
) -> Escolha {
    let mut cavas = listar_cavas(host);
    match cavas.len() {
        0 => Escolha::Erro(format!("{comando}: o desenho não tem cava; rode TRS_CAVA")),
        1 => match cavas.pop() {
            Some((registro, _)) => Escolha::Direta(registro),
            None => Escolha::Erro(format!("{comando}: o desenho não tem cava; rode TRS_CAVA")),
        },
        _ => {
            host.start_interactive(Box::new(JanelaEscolhaCava {
                comando,
                continuacao,
                pendente,
                cavas,
            }));
            Escolha::Janela
        }
    }
}

/// Tira o pedido guardado em `pendente` (uma vez). Com erro (lock envenenado, nada guardado, pedido
/// vencido, erro guardado) manda a mensagem do comando `publico` e devolve `None`. `falta` e `vencida`
/// são o trecho da mensagem para «nada guardado» e «venceu» (ex.: «a escolha venceu»).
pub(crate) fn tirar_pendente<T>(
    host: &mut dyn HostApi,
    publico: &str,
    pendente: &Guarda<T>,
    falta: &str,
    vencida: &str,
) -> Option<T> {
    match tirar(pendente) {
        Err(()) => {
            host.push_error(&format!(
                "{publico}: estado interno envenenado; repita o comando"
            ));
            None
        }
        Ok(None) => {
            host.push_error(&format!("{publico}: {falta}; rode {publico} de novo"));
            None
        }
        Ok(Some((inicio, _))) if vencido(inicio, Instant::now()) => {
            host.push_error(&format!("{publico}: {vencida}; rode {publico} de novo"));
            None
        }
        Ok(Some((_, Err(motivo)))) => {
            host.push_error(&format!("{publico}: {motivo}"));
            None
        }
        Ok(Some((_, Ok(valor)))) => Some(valor),
    }
}

/// Retoma a escolha guardada pela janela de cava (comando interno). Com erro manda a mensagem e
/// devolve `None`.
pub(crate) fn tirar_escolha(
    host: &mut dyn HostApi,
    publico: &str,
    pendente: &Guarda<String>,
) -> Option<String> {
    tirar_pendente(
        host,
        publico,
        pendente,
        "nenhuma escolha de cava pendente",
        "a escolha venceu",
    )
}

/// Falha de um passo da cava: os avisos juntos e o motivo, que vão ao usuário.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Falha {
    /// Avisos acumulados até a falha.
    pub(crate) avisos: Vec<String>,
    /// Motivo, sem o prefixo do comando.
    pub(crate) motivo: String,
}

impl Falha {
    /// Falha sem avisos.
    pub(crate) fn motivo(motivo: impl Into<String>) -> Self {
        Self {
            avisos: Vec::new(),
            motivo: motivo.into(),
        }
    }
}

/// Mostra os avisos da falha e a mensagem de erro com o prefixo do comando.
pub(crate) fn mostrar_falha(host: &mut dyn HostApi, comando: &str, falha: &Falha) {
    avisos(host, &falha.avisos);
    host.push_error(&format!("{comando}: {}", falha.motivo));
}

/// Mensagem da cava de registro antigo (esquema 1), para os comandos que pedem o desenho.
pub(crate) fn erro_versao_antiga(comando: &str, registro: &str) -> String {
    format!("{comando}: a cava «{registro}» é de versão antiga; abra e grave por TRS_CAVA antes")
}

/// `true` se o terreno (e a rocha, se houver) da cava são superfícies do desenho.
pub(crate) fn fonte_do_desenho(def: &CavaDefinicao) -> bool {
    let rocha_ok = match &def.rocha {
        None => true,
        Some(FonteSuperficieCava::Desenho { .. }) => true,
        Some(_) => false,
    };
    matches!(def.terreno, FonteSuperficieCava::Desenho { .. }) && rocha_ok
}

/// Carga comum: lê a cava do registro e aplica os vínculos com as polilinhas (flecha da própria
/// cava). Não grava nada. Devolve a cava, os avisos do vínculo e se o vínculo mudou o contorno.
pub(crate) fn carregar(host: &dyn HostApi, registro: &str) -> Result<Carga, String> {
    let mut def = ler_cava(host, registro)?;
    let flecha = def.parametros.flecha;
    let (mudou, avisos) = atualizar_vinculos(host.document(), &mut def, flecha)?;
    Ok(Carga { def, avisos, mudou })
}

/// O que `carregar` devolve.
#[derive(Debug, Clone)]
pub(crate) struct Carga {
    /// Cava lida, com os contornos já vinculados.
    pub(crate) def: CavaDefinicao,
    /// Avisos do vínculo (polilinha que sumiu ou ficou aberta).
    pub(crate) avisos: Vec<String>,
    /// `true` se o contorno mudou: o XRecord precisa ser regravado.
    pub(crate) mudou: bool,
}

/// Regrava o XRecord da cava com o texto de `def.escrever()`.
pub(crate) fn regravar(
    host: &mut dyn HostApi,
    registro: &str,
    def: &CavaDefinicao,
) -> Result<(), String> {
    let texto = def.escrever().map_err(|e| e.mensagem)?;
    gravar_registro(host, registro, &texto)
        .map(|_| ())
        .map_err(|motivo| format!("não foi possível gravar a cava no desenho: {motivo}"))
}

/// TINs (terreno e rocha) pelos nomes da cava. Erro se a cava não usa superfícies do desenho.
pub(crate) fn tins_da_cava(
    doc: &Document,
    def: &CavaDefinicao,
) -> Result<(Tin, Option<Tin>), String> {
    match (&def.terreno, def.rocha.as_ref()) {
        (FonteSuperficieCava::Desenho { nome }, None) => tins_por_nomes(doc, nome, None),
        (
            FonteSuperficieCava::Desenho { nome },
            Some(FonteSuperficieCava::Desenho { nome: rocha }),
        ) => tins_por_nomes(doc, nome, Some(rocha)),
        _ => Err("a cava não usa superfícies do desenho".to_owned()),
    }
}

/// Cálculo comum com as superfícies do desenho, dentro de `com_pulso`. `depois` roda na mesma
/// conta (terreno final, seções). Devolve o resultado e o que `depois` produziu.
pub(crate) fn calcular_com_desenho<T: Send + 'static>(
    host: &mut dyn HostApi,
    def: &CavaDefinicao,
    rotulo: &str,
    depois: impl FnOnce(&ResultadoCava) -> Result<T, ErroCli> + Send + 'static,
) -> Result<(ResultadoCava, T), Falha> {
    let (terreno, rocha) = tins_da_cava(host.document(), def).map_err(Falha::motivo)?;
    let def_fio = def.clone();
    let calculado = com_pulso(host, rotulo, move || {
        let res =
            calcular_cava_com_superficies(&def_fio, terreno, rocha, PASSO_CONFERENCIA_PADRAO)?;
        let extra = depois(&res)?;
        Ok::<_, ErroCli>((res, extra))
    });
    match calculado {
        None => Err(Falha::motivo("o cálculo falhou sem resposta")),
        Some(Err(erro)) => Err(Falha {
            avisos: erro.avisos,
            motivo: erro.mensagem,
        }),
        Some(Ok(par)) => Ok(par),
    }
}

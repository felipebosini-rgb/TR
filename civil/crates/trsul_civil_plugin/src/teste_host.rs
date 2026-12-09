//! `HostApi` falso para os testes do `TRS_IMPORTARLANDXML` (passo 4B, achado 4 da revisão 1).
//! Só existe em `cargo test`. Guarda o desenho num `Document` e registra as chamadas que importam
//! para a ordem (desfazer, XRecord, comandos) e as mensagens. Falhas são ligadas por campos.

use std::any::Any;
use std::collections::{BTreeMap, HashMap};

use ocs_plugin_api::host::{
    CadDocumentReader, CommandOutcome, CommandRequest, Document, DocumentReader, EntityType,
    ExtendedDataRecord, Handle, HostApi, InteractiveCommand, XRecordEntry,
};

/// Host de mentira com um desenho em memória.
#[derive(Default)]
pub(crate) struct FakeHost {
    /// Entidades do desenho.
    pub(crate) doc: Document,
    /// XRecords por nome (o dicionário não entra na chave).
    pub(crate) xrecords: BTreeMap<String, Vec<XRecordEntry>>,
    /// Carimbos XDATA por (entidade, aplicação).
    pub(crate) carimbos: HashMap<(Handle, String), ExtendedDataRecord>,
    /// Chamadas que importam para a ordem: `begin:<rótulo>`, `end`, `create_xrecord:<nome>`,
    /// `update_xrecord:<nome>`, `run_command`, `remove_entity`, `write_record`.
    pub(crate) eventos: Vec<String>,
    /// Mensagens de `push_info`.
    pub(crate) infos: Vec<String>,
    /// Mensagens de `push_error`.
    pub(crate) erros: Vec<String>,
    /// Pedidos de `run_command`, na ordem.
    pub(crate) comandos: Vec<CommandRequest>,
    /// Resposta de `run_command`; `None` é "concluído, sem erro".
    pub(crate) resposta_comando: Option<Result<CommandOutcome, String>>,
    /// `create_xrecord` falha.
    pub(crate) falha_create: bool,
    /// `write_record` devolve `false` (o carimbo não grava).
    pub(crate) falha_carimbo: bool,
    /// `remove_entity` devolve `false` (como numa camada travada).
    pub(crate) falha_remocao: bool,
}

impl HostApi for FakeHost {
    fn tab_index(&self) -> usize {
        0
    }

    fn document(&self) -> &Document {
        &self.doc
    }

    fn document_mut(&mut self) -> &mut Document {
        &mut self.doc
    }

    fn add_entity(&mut self, entity: EntityType) -> Handle {
        self.doc.add_entity(entity).unwrap_or(Handle::NULL)
    }

    fn remove_entity(&mut self, handle: Handle) -> bool {
        self.eventos.push("remove_entity".to_owned());
        if self.falha_remocao {
            return false;
        }
        self.doc.remove_entity(handle).is_some()
    }

    fn bump_geometry(&mut self) {}

    fn read_record(&self, handle: Handle, app_name: &str) -> Option<&ExtendedDataRecord> {
        self.carimbos.get(&(handle, app_name.to_owned()))
    }

    fn write_record(&mut self, handle: Handle, record: ExtendedDataRecord) -> bool {
        self.eventos.push("write_record".to_owned());
        if self.falha_carimbo {
            return false;
        }
        self.carimbos
            .insert((handle, record.application_name.clone()), record);
        true
    }

    fn remove_record(&mut self, handle: Handle, app_name: &str) -> bool {
        self.carimbos
            .remove(&(handle, app_name.to_owned()))
            .is_some()
    }

    fn push_undo(&mut self, label: &str) {
        self.eventos.push(format!("undo:{label}"));
    }

    fn begin_undo_group(&mut self, label: &str) {
        self.eventos.push(format!("begin:{label}"));
    }

    fn end_undo_group(&mut self) {
        self.eventos.push("end".to_owned());
    }

    fn set_dirty(&mut self) {}

    fn push_info(&mut self, msg: &str) {
        self.infos.push(msg.to_owned());
    }

    fn push_output(&mut self, _msg: &str) {}

    fn push_error(&mut self, msg: &str) {
        self.erros.push(msg.to_owned());
    }

    fn start_interactive(&mut self, _command: Box<dyn InteractiveCommand>) {}

    fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn Any + Send + Sync)> {
        None
    }

    fn plugin_state_any_mut(&mut self, _plugin_id: &str) -> Option<&mut (dyn Any + Send + Sync)> {
        None
    }

    fn ensure_plugin_state_any(
        &mut self,
        _plugin_id: &'static str,
        _init: &mut dyn FnMut() -> Box<dyn Any + Send + Sync>,
    ) -> Option<&mut (dyn Any + Send + Sync)> {
        None
    }

    fn document_reader(&self) -> Box<dyn DocumentReader + '_> {
        Box::new(CadDocumentReader(&self.doc))
    }

    fn list_xrecords(&self, _dictionary_path: &[&str]) -> Result<Vec<String>, String> {
        Ok(self.xrecords.keys().cloned().collect())
    }

    fn read_xrecord(
        &self,
        _dictionary_path: &[&str],
        name: &str,
    ) -> Result<Vec<XRecordEntry>, String> {
        self.xrecords
            .get(name)
            .cloned()
            .ok_or_else(|| format!("XRecord «{name}» não existe"))
    }

    fn create_xrecord(
        &mut self,
        _dictionary_path: &[&str],
        name: &str,
        entries: Vec<XRecordEntry>,
    ) -> Result<Handle, String> {
        self.eventos.push(format!("create_xrecord:{name}"));
        if self.falha_create {
            return Err("falha simulada ao criar o XRecord".to_owned());
        }
        self.xrecords.insert(name.to_owned(), entries);
        Ok(Handle::NULL)
    }

    fn update_xrecord(
        &mut self,
        _dictionary_path: &[&str],
        name: &str,
        entries: Vec<XRecordEntry>,
    ) -> Result<Handle, String> {
        self.eventos.push(format!("update_xrecord:{name}"));
        self.xrecords.insert(name.to_owned(), entries);
        Ok(Handle::NULL)
    }

    fn run_command(&mut self, request: CommandRequest) -> Result<CommandOutcome, String> {
        self.eventos.push("run_command".to_owned());
        self.comandos.push(request);
        self.resposta_comando
            .clone()
            .unwrap_or_else(|| Ok(CommandOutcome::default()))
    }
}

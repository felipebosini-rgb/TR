//! `HostApi` falso para os testes do `TRS_IMPORTARLANDXML` (passo 4B, achado 4 da revisão 1).
//! Só existe em `cargo test`. Guarda o desenho num `Document` e registra as chamadas que importam
//! para a ordem (desfazer, XRecord, comandos) e as mensagens. Falhas são ligadas por campos.

use std::any::Any;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;

use ocs_plugin_api::dialog::{DialogValue, PanelDef};
use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{
    CadDocumentReader, CommandOutcome, CommandRequest, Document, DocumentReader, EntityType,
    ExtendedDataRecord, Handle, HostApi, InteractiveCommand, LayerConfig, SolidOperation,
    TableOperation, XRecord, XRecordEntry,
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
    /// `update_xrecord:<nome>`, `run_command`, `remove_entity`, `write_record`, `solid_operation`.
    pub(crate) eventos: Vec<String>,
    /// Mensagens de `push_info`.
    pub(crate) infos: Vec<String>,
    /// Mensagens de `push_error`.
    pub(crate) erros: Vec<String>,
    /// Pedidos de `run_command`, na ordem.
    pub(crate) comandos: Vec<CommandRequest>,
    /// Resposta de `run_command`; `None` é "concluído, sem erro".
    pub(crate) resposta_comando: Option<Result<CommandOutcome, String>>,
    /// Respostas de `run_command` na ordem: cada chamada consome a primeira; depois de vazia, vale
    /// `resposta_comando`.
    pub(crate) fila_comando: VecDeque<Result<CommandOutcome, String>>,
    /// Seleção atual, como a que `set_selection` deixou.
    pub(crate) selecao: Vec<Handle>,
    /// Arquivo que `run_command` grava (`%PDF-1.4`) antes de responder, como o `-PUBLISH`.
    /// `None` = o comando não grava nada.
    pub(crate) arquivo_do_comando: Option<PathBuf>,
    /// `create_xrecord` falha.
    pub(crate) falha_create: bool,
    /// `update_xrecord` falha para o XRecord deste nome (ex.: a janela numa edição).
    pub(crate) falha_update: Option<String>,
    /// `update_xrecord` falha para este nome a partir da n-ésima atualização dele (0 é a primeira, que já falha se n é 0):
    /// a 1ª passa e a 2ª falha, para o registro que grava e não volta.
    pub(crate) falha_update_a_partir_de: Option<(String, usize)>,
    /// `write_record` devolve `false` (o carimbo não grava).
    pub(crate) falha_carimbo: bool,
    /// `remove_entity` devolve `false` (como numa camada travada).
    pub(crate) falha_remocao: bool,
    /// `solid_operation` falha com erro simulado.
    pub(crate) falha_solido: bool,
    /// `set_selection` falha (a seleção da base não muda; ex.: a janela de seleção recusa).
    pub(crate) falha_selecao: bool,
    /// Operações de sólido recebidas por `solid_operation`, na ordem.
    pub(crate) operacoes_solidos: Vec<SolidOperation>,
    /// `add_entity` devolve nulo para qualquer entidade (o desenho recusa tudo).
    pub(crate) recusa_entidades: bool,
    /// `add_entity` devolve nulo só para hachuras (a base recusa o contorno).
    pub(crate) recusa_hachura: bool,
    /// `add_entities` devolve lista vazia (falha no lote inteiro, como na base).
    pub(crate) lote_vazio: bool,
    /// `remove_entities` devolve lista vazia (resposta curta).
    pub(crate) remocao_vazia: bool,
    /// Tamanho de cada chamada de `remove_entities`, na ordem.
    pub(crate) lotes_removidos: Vec<usize>,
    /// Tamanho de cada chamada de `add_entities`, na ordem.
    pub(crate) lotes_adicionados: Vec<usize>,
    /// Depois de quantas chamadas de `remove_entities` as próximas voltam vazias.
    pub(crate) remocao_vazia_depois_de: Option<usize>,
    /// Entidades pedidas a `add_entity` até agora, contando a atual.
    pub(crate) pedidas: usize,
    /// A partir da n-ésima entidade pedida (1 é a primeira), `add_entity` devolve nulo.
    pub(crate) recusa_a_partir_de: Option<usize>,
    /// Entidades pedidas a `remove_entity` até agora (contando as recusadas).
    pub(crate) remocoes_pedidas: usize,
    /// A partir da n-ésima remoção pedida (0 é a primeira), `remove_entity` recusa; as anteriores saem. Para recusa
    /// parcial (uma barra recusada, as outras saem).
    pub(crate) recusa_remocao_a_partir_de: Option<usize>,
    /// `add_layer` cria a camada na primeira vez e devolve `Some`, como a base. Sem isso, `None`.
    pub(crate) cria_camadas: bool,
    /// Camadas criadas por `add_layer`: nome e se saíram desligadas.
    pub(crate) camadas: Vec<(String, bool)>,
    /// `set_dirty` foi chamado.
    pub(crate) sujo: bool,
    /// Painéis pedidos a `register_panel`, na ordem.
    pub(crate) paineis: Vec<PanelDef>,
    /// Pedidos de `update_panel`: id e valores.
    pub(crate) atualizacoes: Vec<(String, HashMap<String, DialogValue>)>,
    /// Pedidos de `toggle_panel`: id e mostrar.
    pub(crate) mostrados: Vec<(String, Option<bool>)>,
    /// `register_panel` recusa (devolve `false`).
    pub(crate) recusa_painel: bool,
    /// Caminho do desenho em `document_path` (`None` = desenho nunca salvo).
    pub(crate) caminho: Option<PathBuf>,
    /// Janelas abertas por `start_interactive`, na conta.
    pub(crate) janelas: usize,
    /// Última janela aberta por `start_interactive` (para inspecionar o diálogo e responder).
    pub(crate) janela_aberta: Option<Box<dyn InteractiveCommand>>,
    /// Ordem completa das chamadas que mudam o desenho ou a seleção, incluindo as adições (que
    /// `eventos` não guarda): `add`, `remove`, `begin:<rótulo>`, `end`, `set_selection:<n>`,
    /// `run_command`.
    pub(crate) sequencia: Vec<String>,
    /// Handles devolvidos por `add_entity` com sucesso, na ordem.
    pub(crate) desenhadas: Vec<Handle>,
    /// Seleção pedida a cada `set_selection`, na ordem (a lista inteira, não só o tamanho).
    pub(crate) selecoes_pedidas: Vec<Vec<Handle>>,
    /// Título de cada janela aberta por `start_interactive`, na ordem (vazio se não for janela).
    pub(crate) titulos: Vec<String>,
    /// `LANDXMLIMPORT` cria uma TIN com o nome do `<Surface name="…">` do arquivo e responde
    /// `completed` (a base aceita a superfície).
    pub(crate) importa_superficie: bool,
    /// Como `importa_superficie`, mas cria a superfície duas vezes (a base duplica o nome).
    pub(crate) duplica_superficie: bool,
    /// Cota mínima (z) dos pontos do LandXML que `importa_superficie` leu, por nome da superfície.
    pub(crate) zmin_xml: BTreeMap<String, f64>,
}

/// Decodifica as cinco entidades XML de um valor de atributo. `&amp;` vai por último, para não
/// decodificar duas vezes (`&amp;lt;` vira `&lt;`, não `<`).
fn desescapar_xml(texto: &str) -> String {
    texto
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

impl FakeHost {
    /// Caso `importa_superficie` ou `duplica_superficie`: lê o nome da superfície no LandXML da
    /// linha `LANDXMLIMPORT "<caminho>"` e cria a TIN plana no desenho.
    fn importa_superficies_do_landxml(&mut self, line: &str) -> Result<(), String> {
        let caminho = line
            .split('"')
            .nth(1)
            .ok_or_else(|| "linha sem caminho".to_owned())?;
        let xml = std::fs::read_to_string(caminho).map_err(|e| e.to_string())?;
        let nome = xml
            .split("<Surface ")
            .nth(1)
            .and_then(|resto| resto.split("name=\"").nth(1))
            .and_then(|resto| resto.split('"').next())
            .ok_or_else(|| "o LandXML não tem superfície".to_owned())?;
        let nome = desescapar_xml(nome);
        // Cota mínima: o terceiro número (N E Z) de cada `<P id="…">` do arquivo.
        let zmin = xml
            .split("<P ")
            .skip(1)
            .filter_map(|trecho| trecho.split_once('>').map(|(_, resto)| resto))
            .filter_map(|texto| texto.split("</P>").next())
            .filter_map(|valor| {
                valor
                    .split_whitespace()
                    .nth(2)
                    .and_then(|z| z.parse::<f64>().ok())
            })
            .fold(f64::INFINITY, f64::min);
        self.zmin_xml.insert(nome.clone(), zmin);
        let vertices = [
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
            Vector3::new(10.0, 10.0, 0.0),
            Vector3::new(0.0, 10.0, 0.0),
        ];
        let vezes = if self.duplica_superficie { 2 } else { 1 };
        for _ in 0..vezes {
            add_tin_surface_from_triangles(
                &mut self.doc,
                &nome,
                &vertices,
                &[[0, 1, 2], [0, 2, 3]],
                &[false, false],
                None,
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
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
        self.pedidas += 1;
        if self.recusa_entidades
            || (self.recusa_hachura && matches!(entity, EntityType::Hatch(_)))
            || self.recusa_a_partir_de.is_some_and(|n| self.pedidas >= n)
        {
            return Handle::NULL;
        }
        // Como a base: o XDATA que vem no `common` da entidade vale como carimbo dela.
        let registros: Vec<ExtendedDataRecord> = entity.common().extended_data.records().to_vec();
        let handle = self.doc.add_entity(entity).unwrap_or(Handle::NULL);
        self.sequencia.push("add".to_owned());
        if !handle.is_null() {
            self.desenhadas.push(handle);
            for registro in registros {
                self.carimbos
                    .insert((handle, registro.application_name.clone()), registro);
            }
        }
        handle
    }

    fn add_entities(&mut self, entities: Vec<EntityType>) -> Vec<Handle> {
        self.lotes_adicionados.push(entities.len());
        if self.lote_vazio {
            return Vec::new();
        }
        entities.into_iter().map(|e| self.add_entity(e)).collect()
    }

    fn remove_entities(&mut self, handles: Vec<Handle>) -> Vec<bool> {
        self.lotes_removidos.push(handles.len());
        if self.remocao_vazia {
            return Vec::new();
        }
        if self
            .remocao_vazia_depois_de
            .is_some_and(|n| self.lotes_removidos.len() > n)
        {
            return Vec::new();
        }
        handles.into_iter().map(|h| self.remove_entity(h)).collect()
    }

    fn add_layer(&mut self, config: LayerConfig) -> Option<Handle> {
        if !self.cria_camadas || self.camadas.iter().any(|(nome, _)| *nome == config.name) {
            return None;
        }
        self.camadas
            .push((config.name.clone(), config.off == Some(true)));
        Some(Handle::NULL)
    }

    fn remove_entity(&mut self, handle: Handle) -> bool {
        self.eventos.push("remove_entity".to_owned());
        self.sequencia.push("remove".to_owned());
        let anteriores = self.remocoes_pedidas;
        self.remocoes_pedidas += 1;
        if self.falha_remocao
            || self
                .recusa_remocao_a_partir_de
                .is_some_and(|n| anteriores >= n)
        {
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
        self.sequencia.push(format!("begin:{label}"));
    }

    fn end_undo_group(&mut self) {
        self.eventos.push("end".to_owned());
        self.sequencia.push("end".to_owned());
    }

    fn set_dirty(&mut self) {
        self.sujo = true;
    }

    fn push_info(&mut self, msg: &str) {
        self.infos.push(msg.to_owned());
    }

    fn push_output(&mut self, _msg: &str) {}

    fn push_error(&mut self, msg: &str) {
        self.erros.push(msg.to_owned());
    }

    fn start_interactive(&mut self, command: Box<dyn InteractiveCommand>) {
        self.janelas += 1;
        self.titulos
            .push(command.modal_dialog().map(|d| d.title).unwrap_or_default());
        self.janela_aberta = Some(command);
    }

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

    fn register_panel(&mut self, panel: PanelDef) -> bool {
        self.paineis.push(panel);
        !self.recusa_painel
    }

    fn update_panel(&mut self, panel_id: &str, values: HashMap<String, DialogValue>) -> bool {
        self.atualizacoes.push((panel_id.to_owned(), values));
        true
    }

    fn toggle_panel(&mut self, panel_id: &str, show: Option<bool>) -> bool {
        self.mostrados.push((panel_id.to_owned(), show));
        true
    }

    fn document_path(&self, _tab_id: u64) -> Option<PathBuf> {
        self.caminho.clone()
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
        let antes = self
            .eventos
            .iter()
            .filter(|e| e.strip_prefix("update_xrecord:") == Some(name))
            .count();
        self.eventos.push(format!("update_xrecord:{name}"));
        if self.falha_update.as_deref() == Some(name) {
            return Err("falha simulada ao atualizar o XRecord".to_owned());
        }
        if let Some((nome, n)) = &self.falha_update_a_partir_de
            && nome == name
            && antes >= *n
        {
            return Err("falha simulada ao atualizar o XRecord (depois da 1ª)".to_owned());
        }
        self.xrecords.insert(name.to_owned(), entries);
        Ok(Handle::NULL)
    }

    fn table_operation(&mut self, operation: TableOperation) -> Result<Handle, String> {
        use ocs_plugin_api::host::document::objects::ObjectType;
        match operation {
            TableOperation::LayoutCreate { name } => {
                self.doc.add_layout(&name).map_err(|e| e.to_string())
            }
            TableOperation::LayoutDelete { name } => {
                let alvo = self.doc.objects.iter().find_map(|(h, obj)| match obj {
                    ObjectType::Layout(l) if l.name.eq_ignore_ascii_case(&name) => {
                        Some((*h, l.block_record))
                    }
                    _ => None,
                });
                if let Some((h, blk)) = alvo {
                    let donas: Vec<Handle> = self
                        .doc
                        .entities()
                        .filter(|e| e.common().owner_handle == blk)
                        .map(|e| e.common().handle)
                        .collect();
                    for ent in donas {
                        self.doc.remove_entity(ent);
                    }
                    self.doc.objects.remove(&h);
                    Ok(h)
                } else {
                    Err(format!("layout {name} não existe"))
                }
            }
            TableOperation::LayoutSetPage { .. } | TableOperation::LayoutSetTabOrder { .. } => {
                Ok(Handle::NULL)
            }
            _ => Err("operação de tabela não suportada no FakeHost".to_owned()),
        }
    }

    fn set_selection(&mut self, handles: &[Handle]) -> Result<(), String> {
        self.eventos
            .push(format!("set_selection:{}", handles.len()));
        self.sequencia
            .push(format!("set_selection:{}", handles.len()));
        self.selecoes_pedidas.push(handles.to_vec());
        if self.falha_selecao {
            return Err("seleção recusada pelo desenho".to_owned());
        }
        if handles
            .iter()
            .any(|h| self.doc.entities().all(|e| e.common().handle != *h))
        {
            return Err("seleção com handle ausente no desenho".to_owned());
        }
        self.selecao = handles.to_vec();
        Ok(())
    }

    fn selection(&self) -> Vec<Handle> {
        self.selecao.clone()
    }

    fn delete_xrecord(&mut self, _dictionary_path: &[&str], name: &str) -> Result<XRecord, String> {
        self.eventos.push(format!("delete_xrecord:{name}"));
        let entradas = self
            .xrecords
            .remove(name)
            .ok_or_else(|| format!("XRecord «{name}» não existe"))?;
        let mut registro = XRecord::new();
        registro.name = name.to_owned();
        registro.entries = entradas;
        Ok(registro)
    }

    fn run_command(&mut self, request: CommandRequest) -> Result<CommandOutcome, String> {
        self.eventos.push("run_command".to_owned());
        self.sequencia.push("run_command".to_owned());
        let linha_landxml = match &request {
            CommandRequest::Run { line } if line.starts_with("LANDXMLIMPORT") => Some(line.clone()),
            _ => None,
        };
        self.comandos.push(request);
        if let Some(arquivo) = &self.arquivo_do_comando {
            std::fs::write(arquivo, b"%PDF-1.4\n").map_err(|e| e.to_string())?;
        }
        if let Some(proxima) = self.fila_comando.pop_front() {
            return proxima;
        }
        if let Some(line) = linha_landxml {
            if self.importa_superficie || self.duplica_superficie {
                self.importa_superficies_do_landxml(&line)?;
            }
            if self.resposta_comando.is_none() {
                return Ok(CommandOutcome {
                    status: "completed".to_owned(),
                    ..CommandOutcome::default()
                });
            }
        }
        self.resposta_comando
            .clone()
            .unwrap_or_else(|| Ok(CommandOutcome::default()))
    }

    fn solid_operation(&mut self, operation: SolidOperation) -> Result<Handle, String> {
        self.eventos.push("solid_operation".to_owned());
        self.operacoes_solidos.push(operation.clone());
        if self.falha_solido {
            return Err("falha simulada em solid_operation".to_owned());
        }
        match operation {
            SolidOperation::Create { layer, .. } => {
                let mut solid = ocs_plugin_api::host::document::entities::Solid3D::default();
                if let Some(nome_camada) = layer {
                    solid.common.layer = nome_camada;
                }
                self.doc
                    .add_entity(EntityType::Solid3D(solid))
                    .map_err(|e| format!("erro ao adicionar Solid3D no FakeHost: {e}"))
            }
            _ => Err("operação de sólido não suportada no FakeHost".to_owned()),
        }
    }
}

/// Host de teste com o projeto do plano gravado no desenho, como `TRS_IMPORTARLANDXML` deixa:
/// LandXML absoluto (`tests/dados/plano.xml`), intervalo `intervalo` e as chaves `extra`.
pub(crate) fn host_com_projeto(intervalo: &str, extra: &str) -> FakeHost {
    let caminho = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dados/plano.xml");
    let texto = format!(
        "landxml = {caminho}\nsuperficie.terreno = TERRENO\neixo = Eixo\nperfil = Perfil\n\
         estacas.intervalo = {intervalo}\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
         secao.talude_aterro = 2\nsecao.talude_rocha = 0,25\n{extra}"
    );
    host_com_texto(&texto)
}

/// Host de teste com o `texto` do projeto gravado no desenho (XRecord `PROJETO`), como ele fica.
pub(crate) fn host_com_texto(texto: &str) -> FakeHost {
    let mut host = FakeHost::default();
    let entradas = crate::projeto_dwg::texto_para_entradas(texto).unwrap();
    host.xrecords
        .insert(crate::projeto_dwg::NOME.to_owned(), entradas);
    host
}

/// Caminho do `plano.xml` de teste, para o `landxml` do projeto.
pub(crate) const PLANO_XML: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dados/plano.xml");

/// Põe no desenho uma linha com o carimbo `classe` (como o comando deixaria), e devolve o handle.
pub(crate) fn marcar(host: &mut FakeHost, classe: &str) -> Handle {
    use ocs_plugin_api::host::{XDataValue, document::entities::Line};
    let linha = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
    let handle = host.add_entity(EntityType::Line(linha));
    let mut registro = ExtendedDataRecord::new("TRSUL_CIVIL");
    registro.add_value(XDataValue::String(classe.into()));
    registro.add_value(XDataValue::Integer16(1));
    assert!(host.write_record(handle, registro));
    handle
}

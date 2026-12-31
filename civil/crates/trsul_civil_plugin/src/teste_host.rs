//! `HostApi` falso para os testes do `TRS_IMPORTARLANDXML` (passo 4B, achado 4 da revisão 1).
//! Só existe em `cargo test`. Guarda o desenho num `Document` e registra as chamadas que importam
//! para a ordem (desfazer, XRecord, comandos) e as mensagens. Falhas são ligadas por campos.

use std::any::Any;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;

use ocs_plugin_api::dialog::{DialogValue, PanelDef};
use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
use ocs_plugin_api::host::document::objects::ObjectType;
use ocs_plugin_api::host::document::types::{Color, Vector3};
use ocs_plugin_api::host::{
    CadDocumentReader, CommandOutcome, CommandRequest, Document, DocumentReader, EntityType,
    ExtendedDataRecord, Handle, HostApi, HostSettingValue, InteractiveCommand, LayerConfig,
    SolidOperation, TableOperation, TextStyleConfig, XRecord, XRecordEntry,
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
    /// Valor de `INSUNITS` (`None` = a variável não existe no desenho).
    pub(crate) insunits: Option<f64>,
    /// `delete_xrecord` falha para este nome (o registro fica).
    pub(crate) falha_apagar_xrecord: Option<String>,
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
    /// `LayoutCreate` e `LayoutSetPage` falham para este nome (a base recusa a folha).
    pub(crate) falha_layout: Option<String>,
    /// `LayerModify` falha para esta camada (a base recusa a cor).
    pub(crate) falha_cor_camada: Option<String>,
    /// Estilos de texto pedidos a `TextStyleCreate`, na ordem.
    pub(crate) estilos_criados: Vec<String>,
    /// Estilos de cota pedidos a `DimStyleCreate`, na ordem: nome e propriedades (JSON, como o plugin manda).
    pub(crate) estilos_de_cota: Vec<(String, String)>,
    /// Configuração inteira de cada estilo de texto pedido a `TextStyleCreate`, na ordem.
    pub(crate) configs_de_estilo_texto: Vec<TextStyleConfig>,
    /// Configuração inteira de cada camada que `add_layer` criou, na ordem.
    pub(crate) configs_de_camada: Vec<LayerConfig>,
    /// Página de cada `LayoutSetPage` que deu certo: nome e papel em mm, na ordem.
    pub(crate) paginas: Vec<(String, [f64; 2])>,
    /// Cor de cada camada no instante do `-PUBLISH` (a última publicação).
    pub(crate) cores_na_publicacao: Vec<(String, ocs_plugin_api::host::document::types::Color)>,
    /// `LayerModify` que devolve a cor de antes (não é a cor 7 de plotagem) falha para estas camadas.
    pub(crate) falha_cor_volta: Vec<String>,
    /// Quantas vezes `document()` foi lido (a base copia o desenho a cada leitura).
    pub(crate) leituras_documento: Cell<usize>,
    /// Aba ativa (`CTAB`): `None` é o Model; senão, o nome da folha. Entidade sem dono nenhum entra nela, como
    /// na base.
    pub(crate) aba_ativa: Option<String>,
    /// Cada `LayoutSetCurrent` pedido, na ordem (o nome pedido). Fica fora de `sequencia`.
    pub(crate) trocas_de_aba: Vec<String>,
    /// `LayoutSetCurrent` para este nome é recusado (ex.: `Model`, ou a folha de antes).
    pub(crate) recusa_troca_para: Option<String>,
    /// `CTAB` não existe para o host (`system_variable` devolve `None`), como um host que não diz a aba.
    pub(crate) sem_ctab: bool,
    /// Malha que `MESHSMOOTH` devolve no lugar do sólido selecionado (o CAD apaga o original e põe a malha).
    pub(crate) malha_suavizada: Option<ocs_plugin_api::host::document::entities::Mesh>,
    /// `MESHSMOOTH` responde este erro e não mexe no desenho (a cópia fica para a limpeza).
    pub(crate) erro_suavizacao: Option<String>,
    /// Sólido que o `MESHSMOOTH` recebeu (a cópia selecionada), guardado antes de qualquer resposta.
    pub(crate) solido_suavizado: Option<ocs_plugin_api::host::document::entities::Solid3D>,
    /// Valor de `FACETERMESHTYPE` do processo (padrão 0), trocado por `RunQuiet "FACETERMESHTYPE n"`.
    pub(crate) facetermeshtype: i32,
    /// `MESHOPTIONS` está aberto (entre `Start` e `Cancel`).
    pub(crate) meshoptions_aberto: bool,
    /// Valor de `FACETERMESHTYPE` que cada `MESHSMOOTH` viu, na ordem.
    pub(crate) faceter_na_suavizacao: Vec<i32>,
    /// Com `true`, o `MESHOPTIONS` não limpa a seleção (só para teste que quer a seleção de antes). O padrão limpa, como o
    /// CAD (achado da sonda da 2C1): `MESHSMOOTH` sem seleção não acha o sólido.
    pub(crate) mantem_selecao_no_meshoptions: bool,
    /// Um comando interativo (como `LINE` com um ponto) está ativo: `Start` e `RunQuiet` são recusados, e `Cancel` o fecha.
    pub(crate) comando_ativo: bool,
    /// O `MESHSMOOTH` fica esperando entrada (como sem seleção no CAD): devolve `waiting_input` e deixa o comando ativo.
    pub(crate) suavizacao_pede_entrada: bool,
    /// `SCRIPTCOMMANDS` desligado: o CAD recusa todo pedido, menos o `Cancel`.
    pub(crate) comandos_desligados: bool,
    /// `RunQuiet "FACETERMESHTYPE n"` com este `n` é recusado (o CAD recusa o valor): para testar a restauração que falha.
    pub(crate) recusa_faceter_em: Option<i32>,
    /// Todo `RunQuiet "FACETERMESHTYPE n"` é recusado.
    pub(crate) recusa_todo_faceter: bool,
    /// `CommandRequest::Cancel` fecha o comando aberto. O padrão (`false`) é o da tela: com um comando do plugin
    /// rodando, `Cancel` vira o pedido de parada ao plugin (`cancel_plugin_run`) e o comando da base fica aberto.
    /// Campo com sentido invertido porque o `FakeHost` tem `Default` derivado (padrão = tela).
    pub(crate) cancel_fecha_comando: bool,
    /// Quantos `Cancel` pediram a parada do plugin com um comando aberto (o CAD escreve «Solicitado parar …»).
    pub(crate) pedidos_de_parada: usize,
    /// `execute_command("CANCEL")` diz que cancelou, mas não fecha o comando: para testar o erro de «não fechou».
    pub(crate) cancel_nao_fecha: bool,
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
    /// Bloco do layout `nome` (sem diferença de maiúscula), se existe.
    fn bloco_de_layout(&self, nome: &str) -> Option<Handle> {
        self.doc.objects.values().find_map(|o| match o {
            ObjectType::Layout(l) if l.name.eq_ignore_ascii_case(nome) => Some(l.block_record),
            _ => None,
        })
    }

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
        self.leituras_documento
            .set(self.leituras_documento.get() + 1);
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
        let mut entity = entity;
        // Como a base: sem dono, a entidade vai para a aba ativa (o Model, se não há folha ativa).
        if entity.common().owner_handle.is_null()
            && let Some(folha) = self.aba_ativa.clone()
            && let Some(bloco) = self.bloco_de_layout(&folha)
        {
            entity.common_mut().owner_handle = bloco;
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
        self.configs_de_camada.push(config.clone());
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

    fn system_variable(&self, name: &str) -> Option<HostSettingValue> {
        if name == "INSUNITS" {
            return self.insunits.map(HostSettingValue::Number);
        }
        (name == "CTAB" && !self.sem_ctab).then(|| {
            HostSettingValue::Text(self.aba_ativa.clone().unwrap_or_else(|| "Model".to_owned()))
        })
    }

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
        match operation {
            TableOperation::LayoutCreate { name } => {
                if self.falha_layout.as_deref() == Some(name.as_str()) {
                    return Err(format!("layout {name} recusado pelo desenho"));
                }
                self.doc.add_layout(&name).map_err(|e| e.to_string())
            }
            TableOperation::LayoutSetPage {
                name, paper_size, ..
            } => {
                if self.falha_layout.as_deref() == Some(name.as_str()) {
                    return Err(format!("página de {name} recusada pelo desenho"));
                }
                self.paginas.push((name, paper_size.unwrap_or([0.0, 0.0])));
                Ok(Handle::NULL)
            }
            TableOperation::LayerModify { config } => {
                if self.falha_cor_camada.as_deref() == Some(config.name.as_str()) {
                    return Err(format!("camada {} recusou a mudança", config.name));
                }
                let cor_de_volta = config.color != Some(Color::Index(7));
                if cor_de_volta && self.falha_cor_volta.contains(&config.name) {
                    return Err(format!("camada {} recusou a volta da cor", config.name));
                }
                match self.doc.layers.get_mut(&config.name) {
                    Some(camada) => {
                        if let Some(cor) = config.color {
                            camada.color = cor;
                        }
                        self.eventos.push(format!("layer_modify:{}", config.name));
                        Ok(Handle::NULL)
                    }
                    None => Err(format!("camada {} não existe", config.name)),
                }
            }
            TableOperation::TextStyleCreate { config } => {
                self.configs_de_estilo_texto.push(config.clone());
                self.estilos_criados.push(config.name);
                Ok(Handle::NULL)
            }
            TableOperation::DimStyleCreate {
                name, properties, ..
            } => {
                self.estilos_de_cota.push((name, properties));
                Ok(Handle::NULL)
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
            TableOperation::LayoutSetTabOrder { .. } => Ok(Handle::NULL),
            TableOperation::LayoutSetCurrent { name } => {
                self.trocas_de_aba.push(name.clone());
                if self
                    .recusa_troca_para
                    .as_deref()
                    .is_some_and(|r| r.eq_ignore_ascii_case(&name))
                {
                    return Err(format!("não foi para a aba {name} (recusado)"));
                }
                if name.eq_ignore_ascii_case("Model") {
                    self.aba_ativa = None;
                    return Ok(Handle::NULL);
                }
                match self.bloco_de_layout(&name) {
                    Some(bloco) => {
                        self.aba_ativa = Some(name);
                        Ok(bloco)
                    }
                    None => Err(format!("layout {name} não existe")),
                }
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
        if self.falha_apagar_xrecord.as_deref() == Some(name) {
            return Err(format!("apagar «{name}» recusado (simulado)"));
        }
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
        if matches!(&request, CommandRequest::Run { line } if line.starts_with("-PUBLISH")) {
            self.cores_na_publicacao = self
                .doc
                .layers
                .iter()
                .map(|l| (l.name.clone(), l.color))
                .collect();
        }
        if self.comandos_desligados && !matches!(&request, CommandRequest::Cancel) {
            self.comandos.push(request);
            return Err(
                "running commands from a script is turned off (SCRIPTCOMMANDS = 0); turn it on at the command line with SCRIPTCOMMANDS 1"
                    .to_owned(),
            );
        }
        let ativo = self.comando_ativo || self.meshoptions_aberto;
        // Como na tela: `Cancel` com um comando aberto pede a parada do plugin e o comando segue aberto.
        if matches!(&request, CommandRequest::Cancel) && !self.cancel_fecha_comando {
            self.comandos.push(request);
            if ativo {
                self.pedidos_de_parada += 1;
                return Ok(CommandOutcome {
                    status: "waiting_input".to_owned(),
                    ..CommandOutcome::default()
                });
            }
            return Ok(CommandOutcome::default());
        }
        // Sem comando aberto, o CAD responde ao Enter com este erro (é como se conferia o cancelamento).
        if matches!(&request, CommandRequest::Enter) && !ativo {
            self.comandos.push(request);
            return Err("no command is waiting for input".to_owned());
        }
        // Com um comando ativo, o CAD recusa `Start` e `RunQuiet` (sem mexer em nada) e o `Cancel` fecha o comando.
        if ativo
            && matches!(
                &request,
                CommandRequest::Start { .. } | CommandRequest::RunQuiet { .. }
            )
        {
            self.comandos.push(request);
            return Err("a command is already active; cancel it first".to_owned());
        }
        if self.comando_ativo && matches!(&request, CommandRequest::Cancel) {
            self.comando_ativo = false;
            self.comandos.push(request);
            return Ok(CommandOutcome::default());
        }
        let suavizar =
            matches!(&request, CommandRequest::RunQuiet { line } if line == "MESHSMOOTH");
        let opcao_de_malha = self.responde_opcao_de_malha(&request);
        self.comandos.push(request);
        if let Some(resposta) = opcao_de_malha {
            return Ok(resposta);
        }
        if suavizar {
            self.faceter_na_suavizacao.push(self.facetermeshtype);
        }
        if suavizar && self.fila_comando.is_empty() {
            if let Some(EntityType::Solid3D(s)) =
                self.selecao.first().and_then(|&h| self.doc.get_entity(h))
            {
                self.solido_suavizado = Some(s.clone());
            }
            if self.suavizacao_pede_entrada {
                self.comando_ativo = true;
                return Ok(CommandOutcome {
                    status: "waiting_input".to_owned(),
                    command: "MESHSMOOTH".to_owned(),
                    prompt: "Selecione objetos: ".to_owned(),
                    ..CommandOutcome::default()
                });
            }
            if let Some(erro) = self.erro_suavizacao.clone() {
                return Ok(CommandOutcome {
                    error: Some(erro),
                    ..CommandOutcome::default()
                });
            }
            if let (Some(malha), Some(&alvo)) = (self.malha_suavizada.clone(), self.selecao.first())
            {
                self.doc.remove_entity(alvo);
                let _ = self.doc.add_entity(EntityType::Mesh(malha));
            }
            return Ok(CommandOutcome::default());
        }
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

    /// Só `CANCEL` (o `Escape` direto ao comando ativo, como o CAD faz): fecha o MESHOPTIONS ou o comando aberto.
    fn execute_command(&mut self, cmd: &str) -> bool {
        if !cmd.trim().eq_ignore_ascii_case("CANCEL") {
            return false;
        }
        self.eventos.push("execute_command:CANCEL".to_owned());
        if !self.cancel_nao_fecha {
            self.comando_ativo = false;
            self.meshoptions_aberto = false;
        }
        true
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

impl FakeHost {
    /// Respostas do `MESHOPTIONS` (`Start`, `Token T`, `Cancel`) e do `FACETERMESHTYPE n` (`RunQuiet`). `None` para
    /// os outros pedidos, que seguem o caminho de sempre.
    fn responde_opcao_de_malha(&mut self, request: &CommandRequest) -> Option<CommandOutcome> {
        let com_prompt = |prompt: String| CommandOutcome {
            status: "waiting_input".to_owned(),
            prompt,
            ..CommandOutcome::default()
        };
        match request {
            CommandRequest::Start { name } if name == "MESHOPTIONS" => {
                self.meshoptions_aberto = true;
                if !self.mantem_selecao_no_meshoptions {
                    self.selecao.clear();
                }
                Some(com_prompt(
                    "Opções de malha (T = tipo de face): ".to_owned(),
                ))
            }
            CommandRequest::Token { text } if self.meshoptions_aberto && text == "T" => Some(
                com_prompt(format!("FACETERMESHTYPE <{}>: ", self.facetermeshtype)),
            ),
            CommandRequest::Cancel if self.meshoptions_aberto => {
                self.meshoptions_aberto = false;
                Some(CommandOutcome::default())
            }
            CommandRequest::RunQuiet { line } if line.starts_with("FACETERMESHTYPE ") => {
                let valor = line
                    .strip_prefix("FACETERMESHTYPE ")
                    .and_then(|n| n.trim().parse::<i32>().ok());
                match valor {
                    Some(v) if self.recusa_todo_faceter || self.recusa_faceter_em == Some(v) => {
                        Some(CommandOutcome {
                            error: Some("FACETERMESHTYPE: valor recusado".to_owned()),
                            ..CommandOutcome::default()
                        })
                    }
                    Some(v) => {
                        self.facetermeshtype = v;
                        Some(CommandOutcome::default())
                    }
                    None => Some(CommandOutcome {
                        error: Some("FACETERMESHTYPE: valor inválido".to_owned()),
                        ..CommandOutcome::default()
                    }),
                }
            }
            _ => None,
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

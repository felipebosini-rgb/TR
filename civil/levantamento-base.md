# Levantamento do CAD base (Passo 1, item 1)

Lido em 07/12/2026, só em leitura, no clone raso de `felipebosini-rgb/TrsulCAD`
(commit `b8f0745`, "Merge pull request #4336", de 07/12/2026). Caminhos relativos à raiz
do repositório. Onde está escrito "não conferido", eu não li o código que comprova.

## 1. O que é a base e qual a licença

- O fork é o **Open CAD Studio** (`HakanSeven12/OpenCADStudio`), versão `2026.49.0`
  (`Cargo.toml:3`). O README e os links apontam para esse projeto (`README.md:27-45`).
  A origem foi deduzida do README e do `Cargo.toml`; a API do GitHub não respondeu
  nesta sessão, então o campo "fork de" não foi conferido lá.
- Não achei nenhum arquivo ou commit próprio do TRSul no fork (busca por "TRSul" só
  encontra textos do projeto de origem). O fork está igual ao upstream do dia.
- Licença: **GPL-3.0-or-later** (`Cargo.toml:5`, `LICENSE`). A crate de contrato de
  plugins é **GPL-3.0-only** (`crates/ocs_plugin_api/Cargo.toml:6`).
- Terceiros: solidcore, Apache-2.0; Open BIM Suite, LGPL-3.0-or-later
  (`THIRD_PARTY.md:3-32`).
- Efeito prático (leitura minha, não parecer jurídico): uso interno, sem distribuir o
  programa, não obriga a publicar código. Se um binário for entregue a terceiros
  (cliente, empreiteira, consultor), quem recebe tem direito ao código-fonte sob GPL,
  inclusive o da extensão que liga com `ocs_plugin_api`. O fork é público: tudo o que
  for commitado nele fica público.

## 2. A base já tem um módulo Civil

Achado que muda o Passo 1: a base já traz uma aba "Civil" que espelha comandos do
Civil 3D e grava **objetos nativos do Civil 3D** (classes `AECC_*`) no DWG.

- Comandos: `CREATEPOINTS`, `CREATEALIGNMENT`, `-CREATESURFACE`, `CREATEPROFILE`,
  `CREATESURFACEPROFILE`, `CREATEPROFILEVIEW`, `CREATEFEATURELINE`, `CREATEASSEMBLY`,
  `CREATECORRIDOR`, `CREATESAMPLELINES`, `CREATESECTIONVIEWS`, redes de tubos
  (`crates/ocs_commands/src/modules/civil/mod.rs:58-84`). Pendentes na própria base:
  `CREATESURFACEFROMTIN`, `CREATESURFACEFROMGISDATA` (`mod.rs:44-47`).
- A execução grava registros nativos pelo codec (`src/app/civil.rs:1-6`).
- A base **lê** superfícies TIN e de grade de um DWG do Civil 3D
  (`crates/ocs_model/src/entities/civil.rs:357`), desenha alinhamentos, corredores,
  seções e pontos COGO (`civil.rs:472-1110`) e calcula corte e aterro de uma superfície
  de volume (`civil.rs:1460`, função privada).
- Superfícies de volume TIN e de grade são criadas pelo codec
  (`src/app/commands/surfaces.rs:946-947`).
- Existe `LANDXMLIMPORT` (`src/app/commands/mod.rs:1270`, `src/app/commands/display.rs:217-240`).
- Consequência: o DWG de exemplo do Juliano talvez abra direto na base, com geometria.
  Não testei (não há binário compilado nesta sessão).
- O assembly da base é rodoviário (pista, acostamento, pavimento: `mod.rs:112-120`).
  Não há canal, ensecadeira, classes de material nem hidráulica.

## 3. Como uma extensão entra na base

A base tem arquitetura de plugins documentada e "aceita" (`docs/plugin-architecture.md:1-17`).

- Plugin é uma biblioteca `cdylib` carregada **em outro processo**; fala com a base por
  IPC (`docs/plugin-architecture.md:12-17`, `:992-1001`). Um travamento do plugin não
  derruba o CAD.
- Três camadas: base, plugin, e **crate de motor só com `std`**, sem UI nem codec
  (`docs/plugin-architecture.md:41-73`). É a mesma separação que o Passo 1 pedia.
- Contrato: crate `ocs_plugin_api`, API na versão 46, mínima 3
  (`crates/ocs_plugin_api/src/manifest.rs:278`, `:285`).
- Manifesto: `PluginManifest` com `id`, `xdata_apps` e `command_prefixes`
  (`manifest.rs:439-448`), espelhado num `plugin.toml`
  (`docs/plugin-template-v2/plugin.toml`).
- Ponto de entrada: trait `BuiltinPlugin` (`crates/ocs_plugin_api/src/host.rs:1144-1284`):
  `manifest`, `ribbon`, `dispatch`, `on_load`, `on_notification`, `entity_classes`,
  `on_custom_grip_event`, `tools`, `ribbon_tabs`. Exportado por `export_plugin!`.
- Comandos: o plugin é dono dos prefixos declarados; o roteador da base chama o plugin
  primeiro (`docs/plugin-architecture.md:281-286`).
- Comandos com cliques: `HostApi::start_interactive` (`host.rs:1856`) e a trait
  `InteractiveCommand` (`host.rs:1323-1427`): `on_point`, `on_object_pick`,
  `on_cursor_move` (pré-visualização), `on_selection_complete`, `modal_dialog`,
  `on_undo_step`. Passos em `CommandStep` (`host.rs:1682-1702`).
- Atalhos: a base não tem registro de alias pelo plugin. Os aliases vêm do arquivo
  `ocad.pgp` (`src/app/alias.rs:1-19`) e podem apontar para comando de plugin
  (`src/app/alias.rs:439-441`). Importa `.pgp` do AutoCAD por `ALIASEDIT`
  (`docs/pgp-import.md:1-12`).
- Faixa (ribbon): `CadModule`, `RibbonGroup`, `ToolDef` (`crates/ocs_plugin_api/src/ribbon.rs`);
  abas extras e contextuais (`docs/plugin-architecture.md:348-364`).
- Painéis e diálogos: `DialogDef` e `PanelDef` (`crates/ocs_plugin_api/src/dialog.rs:535`, `:622`);
  `show_dialog`, `register_panel`, `update_panel`, `panel_snapshot`
  (`host.rs:2413-2507`); tabelas e SVG em painel (`host.rs:2688`,
  `crates/ocs_plugin_api/ARCHITECTURE.md:20-41`).
- Entidades com nome próprio: `EntityClasses` (`manifest.rs:343`) dá rótulo a entidades
  carimbadas por XDATA; classes de plugin com parâmetros editáveis no painel de
  propriedades (`host.rs:2361-2404`, `docs/plugin-architecture.md:676-761`).
- Cadeias paramétricas de alinhamento e perfil avaliadas pela base
  (`host.rs:2321-2336`, tipos em `host.rs:2818-2943`).

## 4. Tipos que a extensão reutiliza

- Ponto na fronteira com a base: `[f64; 3]` (`host.rs:1327`, `:1342`).
- Identidade: `Handle`; documento: `Document`; entidade: `EntityType`, reexportados
  do codec (`host.rs:34`).
- O plugin enxerga o `Document` como **cópia local**; só valem as escritas feitas por
  `add_entity`, `update_entity`, `remove_entity`, `add_entities` e `write_record`
  (`host.rs:1774-1804`, `:1935`, `:2765-2772`).
- Leitura em lote: `query_entities` (`host.rs:1843`), `entities_batch` (`host.rs:2239`),
  leitor por memória compartilhada (`host.rs:1875-1880`, `:3263`).
- Internamente a base usa `glam` e `Vector2`/`Vector3` do codec (`src/app/civil.rs:5`).
  O motor da extensão não pode depender deles (regra das camadas).

## 5. Undo, seleção, snapping, persistência

- Undo: `push_undo(label)` (`host.rs:1824`); `begin_undo_group`/`end_undo_group` para
  um passo só com várias mensagens (`host.rs:1830-1834`);
  `update_entities_transaction` (`host.rs:1977`).
- Seleção: `selection()` e `set_selection()` (`host.rs:1986-1992`); aviso de mudança por
  `on_notification` (`host.rs:1169`, `:552`).
- Mudanças do desenho: `DocumentChangedDelta` com adicionados, modificados e apagados
  (`docs/plugin-architecture.md:567-610`).
- Snapping: a base conduz o comando interativo pelo fluxo normal de coleta de pontos
  (`docs/plugin-architecture.md:310-314`). Que o ponto entregue ao plugin já vem com
  osnap aplicado é o esperado, mas **não conferi no código**.
- Persistência: XDATA na entidade, por `read_record`/`write_record`
  (`host.rs:1812-1821`), e XRecords no dicionário do desenho
  (`host.rs:2072-2137`, lotes em `:2262-2285`). A regra da base é guardar o dado de
  domínio no próprio DWG, não em banco lateral (`docs/plugin-architecture.md:379-383`).
- Sólidos: `solid_operation` (`host.rs:1999`, `SolidOperation` em `host.rs:450`).
- Georreferência: `set_geo_location` (`host.rs:2567`).

## 6. Tolerâncias e unidades da base

- Não há módulo único de tolerância. Constantes espalhadas na geometria:
  `COPLANARITY_TOLERANCE = 1e-9` (`crates/ocs_geom/src/space/plane.rs:28`),
  `ANGLE_EPSILON = 1e-9` (`crates/ocs_geom/src/geom2d/construct.rs:8`),
  `DETERMINANT_EPSILON = 1e-10` e `PROXIMITY_EPSILON = 1e-9`
  (`crates/ocs_geom/src/geom2d/intersect.rs:25`, `:32`),
  `POSITION_EPSILON = 1e-5` e `JOIN_EPSILON = 1e-4`
  (`crates/ocs_geom/src/geom2d/offset.rs:28`, `:31`).
- Teto da tolerância declarada por plugin em cadeia paramétrica: `1e-2`
  (`docs/plugin-architecture.md:666-669`).
- Unidades: variáveis do desenho (`INSUNITS`, `LUNITS`, `LUPREC`, `AUNITS`, `ANGDIR`)
  em `crates/ocs_model/src/entities/header_vars.rs:112-353`; o plugin lê por
  `system_variable` (`host.rs:1947-1959`).
- Convenções da base no módulo civil: afastamento negativo à esquerda
  (`civil/mod.rs:257`), declividade como subida sobre corrida, "-0.5 é 2:1 descendo"
  (`civil/mod.rs:119`).

## 7. Lacunas da base

1. **Objetos nativos do Civil 3D são opacos para o plugin.** A política de cobertura
   lista `Extended` como tipo opaco (`crates/ocs_plugin_api/entity_coverage_policy.json:7-10`).
   O plugin consegue ler o `Document`, mas criar ou editar alinhamento, superfície ou
   corredor nativo pela `HostApi` não está garantido. O caminho que existe é mandar a
   base executar o comando dela (`run_command`, `host.rs:2006`).
2. O cálculo civil da base mora no aplicativo e nos comandos
   (`src/app/civil.rs`, `crates/ocs_commands/src/modules/civil/`), não numa crate sem
   janela. Não dá para chamar de fora nem testar isolado.
3. Sem módulo de tolerâncias (item 6).
4. Sem registro de alias por plugin (item 3). Sai por arquivo `.pgp`.
5. A versão web não carrega plugins nativos (`docs/plugin-architecture.md:1045-1048`).
6. O leitor de LandXML é do aplicativo (`src/app/commands/display.rs:217`), não
   reaproveitável em teste do motor.
7. A base muda todo dia (4.336 PRs; API de plugin na versão 46). A extensão precisa
   fixar uma versão da base e atualizar de propósito.
8. Snapping em comando de plugin: não conferido (item 5).

## 8. Plugins de terceiros que já cobrem parte do assunto

No catálogo da base (`plugins/registry.json`), não lidos nem com licença conferida:
"Land Survey" (TIN, volumes de terraplenagem, LandXML), "Terén" (pontos e TIN,
curvas de nível, LandXML) e "Open Infra Studio" (alinhamentos, perfis e corredores).

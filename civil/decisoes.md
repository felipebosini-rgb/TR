# Decisões que dependem do Felipe (Passo 1)

Estado em 07/12/2026: D1, D2, D3, D4, D9 e D10 decididas. D5 a D8 decididas pelo Felipe em 07/12/2026, por cards, na thread da Etapa 1.

| # | Decisão | Recomendação |
|---|---|---|
| D1 | Forma da extensão | Decidida pelo Felipe em 07/12/2026: plugin fora da árvore; não mexer no módulo Civil embutido |
| D2 | Onde mora o código | Resolvida: repositório privado `felipebosini-rgb/TRsul-cad` (registrado em outra thread em 07/12/2026). Proposta: pasta `civil/` com workspace próprio, sem tocar nas pastas da base |
| D3 | Objetos nativos do Civil 3D | Decidida pelo Felipe em 07/12/2026: ler os existentes; objetos de usina com entidades comuns e XDATA |
| D4 | Tolerâncias por grandeza | Decidida pelo Felipe em 07/12/2026: adotar a tabela da seção 4, com revisão no primeiro gabarito |
| D5 | Tolerância contra o gabarito | Decidida pelo Felipe em 07/12/2026: adotar a seção 8 e rever com o primeiro relatório |
| D6 | Versão da base | Decidida pelo Felipe em 07/12/2026: fixar na revisão `9664d83` e atualizar só quando precisar (a recomendação era mensal). Atualizada em 07/12/2026 para `5b40868`: correções da base nos PRs 2, 3 e 4 (página DYNPROMPT, regra do `design_center` e confinamento do `output_path` no MCP). Exceções fora de `civil/` que a guarda do `ci.sh` aceita: `.github/workflows/civil-release.yml` e, como segunda exceção, `.github/workflows/civil-ci.yml` (Parte CI); `src/app/tool_windows.rs`, exceção aprovada pelo Felipe em 17/12/2026: janela de diálogo limitada à área útil da tela; `crates/ocs_mcp/src/mcp_http.rs` e `crates/ocs_mcp/src/mcp.rs`, correções pedidas pelo Felipe em 22/12/2026: a resposta encerra a conexão e cada captura usa a própria pasta temporária; `.github/workflows/ci.yml`, `.github/workflows/mcp-conformance.yml` e `.github/workflows/web-check.yml`, aprovada pelo Felipe em 29/12/2026: a base só é testada quando muda, sem macOS |
| D7 | Plugins de terceiros (Land Survey, Terén, Open Infra) | Decidida pelo Felipe em 07/12/2026: motor próprio; os deles só como referência |
| D8 | `roxmltree` 0.21 em `civil_landxml` | Decidida pelo Felipe em 07/12/2026: aceitar; é a mesma que a base já usa |
| D9 | Ordem das entradas de dados | Felipe em 07/12/2026: LandXML primeiro. No MVP, superfície, eixo e perfil entram por LandXML; a leitura direta do DWG do Civil 3D vem depois, após teste com o DWG de exemplo |
| D10 | Volta ao Civil 3D | Confirmada pelo Felipe em 07/12/2026 (ficha da seção-tipo e superfície final em LandXML ficam, se o custo for baixo). Requisito: o projeto não pode gerar problema ao voltar para o Civil 3D. Proposta: nunca gravar no DWG original; trabalho em DWG TRSul próprio; saída por LandXML e geometria comum; teste de ida e volta com o Juliano antes de usar em projeto real. A exportação inclui ficha da seção-tipo (tabela de parâmetros) e a superfície final do canal em LandXML, para remontar o corredor no Civil 3D; transição em paralelo até o teste passar |
| D11 | `spade` =2.15.1 em `civil_superficie` para refazer a malha por CDT | Decidida pelo Felipe, card de 15/12/2026. Licença MIT OR Apache-2.0; mesma versão que a base usa em `ocs_geom` |

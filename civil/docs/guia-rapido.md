# Guia rápido — Aba "Usina" (TRSul Civil)

## 1. Abrir o CAD e acessar a aba "Usina"

1. Abra o **Open CAD Studio** com o plugin `br.trsul.civil` instalado.
2. Crie um desenho novo (`NEW`) ou abra um DWG de trabalho da TRSul (nunca grave diretamente em um DWG original do Civil 3D).
3. Na faixa de opções superior, clique na aba **Usina**.

## 2. Ordem dos botões na aba "Usina"

Os 14 botões estão organizados em 5 grupos na sequência natural do projeto (o primeiro botão de cada grupo é grande):

| Grupo | Ordem dos botões | Comando acionado |
|---|---|---|
| **Terreno** | 1. **Importar pontos**<br>2. Criar superfície<br>3. Importar LandXML | `IMPORTPOINTS` (base)<br>`CREATESURFACE` (base)<br>`TRS_IMPORTARLANDXML` |
| **Eixo e perfil** | 1. **Criar eixo**<br>2. Perfil do terreno<br>3. Criar perfil<br>4. Vista de perfil | `CREATEALIGNMENT` (base)<br>`CREATESURFACEPROFILE` (base)<br>`CREATEPROFILE` (base)<br>`CREATEPROFILEVIEW` (base) |
| **Desvio** | 1. **Seção-tipo**<br>2. Canal de desvio<br>3. Seções | `TRS_SECAOTIPO`<br>`TRS_CANALDESVIO`<br>`TRS_SECOES` |
| **Resultados** | 1. **Volumes**<br>2. Hidráulica | `TRS_VOLUMES`<br>`TRS_HIDRAULICA` |
| **Projeto** | 1. **Projeto**<br>2. Exportar LandXML | `TRS_PROJETO`<br>`TRS_EXPORTARLANDXML` |

### Fluxo típico de canal de desvio

1. **Importar LandXML** (ou **Projeto** → importar `projeto.txt`) para carregar terreno, rocha, eixo e perfil.
2. **Seção-tipo** para definir largura de fundo, taludes, bermas e revestimento.
3. **Canal de desvio** e **Seções** para gerar o corredor em planta, a malha de escavação, o terreno final e as seções transversais.
4. **Volumes** e **Hidráulica** para abrir os painéis laterais e gravar os CSVs ao lado do DWG.
5. **Exportar LandXML** para gerar o LandXML final e a ficha da seção-tipo.

## 3. Atalhos do Civil 3D (`trsul.pgp`)

O arquivo `civil/crates/trsul_civil_plugin/trsul.pgp` (entregue junto do plugin) mapeia os nomes usuais do Civil 3D para os comandos `TRS_`:

| Atalho digitado | Comando executado |
|---|---|
| `CREATECORRIDOR` | `TRS_CANALDESVIO` |
| `CREATEASSEMBLY` | `TRS_SECAOTIPO` |
| `CREATESAMPLELINES`, `CREATESECTIONVIEWS` | `TRS_SECOES` |
| `COMPUTEMATERIALS` | `TRS_VOLUMES` |
| `LANDXMLIN` | `TRS_IMPORTARLANDXML` |
| `LANDXMLOUT` | `TRS_EXPORTARLANDXML` |
| `HID` | `TRS_HIDRAULICA` |

Os comandos nativos da base (`IMPORTPOINTS`, `CREATESURFACE`, `CREATEALIGNMENT`, `CREATESURFACEPROFILE`, `CREATEPROFILE`, `CREATEPROFILEVIEW`) não recebem atalho. Qualquer comando da base encoberto por alias continua acessível com `_` na frente (por exemplo, `_CREATECORRIDOR`).

### Como instalar os atalhos

1. Feche o Open CAD Studio.
2. Localize o arquivo `ocad.pgp` na pasta de configuração do usuário:
   - **Windows**: `%APPDATA%\OpenCADStudio\ocad.pgp`
   - **Linux**: `~/.config/OpenCADStudio/ocad.pgp` (ou `$XDG_CONFIG_HOME/OpenCADStudio/ocad.pgp`)
   - **macOS**: `~/Library/Application Support/OpenCADStudio/ocad.pgp`
3. Acrescente ao final de `ocad.pgp` as linhas de `trsul.pgp` (sem apagar seus atalhos existentes) e salve.
4. Reabra o Open CAD Studio. Os atalhos passam a funcionar imediatamente na linha de comando.

> **Nota sobre o comando `ALIASEDIT`:** na versão atual da base, o botão de importar `.pgp` da tela `ALIASEDIT` filtra apenas comandos nativos da base e pode ignorar alvos `TRS_`. Acrescentar as linhas diretamente ao `ocad.pgp` (ou adicioná-las manualmente nas linhas do `ALIASEDIT` e clicar em *Apply*) evita esse filtro.

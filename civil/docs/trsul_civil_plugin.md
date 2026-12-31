# trsul_civil_plugin

A única crate que conhece a base. `cdylib` com `ocs_plugin_api` (feature `host`).

## O que tem
- `manifest`: id `br.trsul.civil`, app XDATA `TRSUL_CIVIL`, prefixo `TRS_`, e o
  `plugin.toml` com os mesmos valores.
- `comandos/`: um arquivo por comando (`TRS_CANALDESVIO` primeiro).
- `faixa`: aba "Usina" com 11 grupos e 61 botões (contagem do teste `grupos_na_ordem_e_contagem_exata` de `faixa.rs`: Terreno 4, Eixo e perfil 4, Desvio 8 (com «Canal completo», `TRS_CANALCOMPLETO`, na frente), Resultados 2, Projeto 2, Pranchas 1, Acessos 3, Barragem 3, Cava 4, BIM 9 (com «Prancha de fôrma», «Refazer fôrma» e «Apagar fôrma», `TRS_FORMAPRANCHA`, `TRS_FORMAPRANCHAREFAZER` e `TRS_FORMAPRANCHAAPAGAR`, depois de «Remover concreto»), Armaduras 21 (com «Converter do Revit», `TRS_ARMADURACONVERTER`, depois de «Barras 3D»; «Concreto 3D», `TRS_CONCRETO3D`, depois de «Converter do Revit»; «Prancha», «Refazer prancha» e «Apagar prancha», `TRS_ARMADURAPRANCHA`, `TRS_ARMADURAPRANCHAREFAZER` e `TRS_ARMADURAPRANCHAAPAGAR`, depois de «Refazer corte»), com «Armar peça» e «Apagar armação» (`TRS_ARMAR`, `TRS_ARMARAPAGAR`) depois dos da malha, com «Apagar conjunto» (`TRS_CONJUNTOAPAGAR`), «Editar conjunto» (`TRS_CONJUNTOEDITAR`) e «Sincronizar conjuntos» (`TRS_CONJUNTOSINCRONIZAR`), e «Malha», «Editar malha» e «Apagar malha» (`TRS_MALHA`, `TRS_MALHAEDITAR`, `TRS_MALHAAPAGAR`); "Usar desenho" fica no grupo `Terreno`), ícones SVG em `icones/` e tabela de atalhos em `trsul.pgp`.
- `desenho/leitura`: do `Document` para os tipos do motor (superfície e eixo nativos
  do Civil 3D, polilinhas, XDATA e XRecords da extensão).
- `desenho/escrita`: do resultado do motor para entidades, XDATA e XRecords.
- `paineis`: tabelas de volume e de perda de carga.
- `projeto_dwg`: esquema 1 do XRecord que guarda o `projeto.txt` no DWG (texto e entradas,
  sem `HostApi`).
- `projeto`: comando `TRS_PROJETO` (janela) e `TRS_PROJETO_EXECUTAR` (interno): importar,
  exportar e mostrar.
- `projeto_texto`: lê e troca chaves no texto do projeto (`valor`, `definir`) sem mexer nas
  outras linhas nem nos comentários (sem `HostApi`).
- `landxml_dwg`: XRecord `LANDXML` (caminho, tamanho e data do arquivo), esquema 1 (sem
  `HostApi` na parte de entradas).
- `desenho_eixo`: geometria do eixo (vértices com bulge) e do perfil (pontos e quadro); só
  números, sem entidades.
- `secao_tipo`: janela `TRS_SECAOTIPO` e a parte pura (campos da janela ↔ chaves do projeto).
- `importar_landxml`: janelas e comandos internos de `TRS_IMPORTARLANDXML`.
- `exportar_landxml`: janela e comando interno de `TRS_EXPORTARLANDXML` (grava o LandXML e a ficha;
  não altera o desenho).
- `canal`, `secoes`: comandos `TRS_CANALDESVIO` e `TRS_SECOES` (sem janela); `projeto_calculo`
  (projeto para o cálculo), `desenho_canal` (geometria pura, sem `HostApi`) e `canal_escrita`
  (apagar, criar camadas e desenhar em lotes).
- `teste_host`: `HostApi` falso, só em `cargo test`, para os caminhos de falha dentro do grupo de
  desfazer do importar (não é código do produto).
- `pulso`: pulso de 3 s em `set_status_text` para leitura longa num fio separado.
- `painel`: painéis laterais de resultado (`br.trsul.civil.volumes` e `br.trsul.civil.hidraulica`):
  montagem pura dos controles a partir dos CSV do `civil_cli`, e `mostrar` (registra, trava as tabelas e
  mostra).
- `csv_saida`: CSV ao lado do desenho (`<desenho>-volumes.csv` e `<desenho>-hidraulica.csv`), com BOM.
- `volumes`: comando `TRS_VOLUMES` (sem janela).
- `hidraulica`: janela `TRS_HIDRAULICA` (vazão, n e adução) e comando interno `TRS_HIDRAULICA_EXECUTAR`.

## O que só quem mexe aqui precisa saber
- O `Document` que a `HostApi` entrega é cópia local. Só valem `add_entity`,
  `update_entity`, `remove_entity` e `write_record` (XDATA); os XRecords são
  `create_xrecord`, `read_xrecord` e `update_xrecord`
  (`crates/ocs_plugin_api/src/host.rs:1786-1818` e `2072-2122`).
- Uma mensagem de IPC leva no máximo 64 MiB. TIN grande é lida por página
  (`query_entities`) ou pelo leitor de memória compartilhada, nunca clonando o
  documento a cada comando.
- Chamada do plugin tem prazo (30 s por padrão). Cálculo longo roda fora da chamada e
  grava depois, dentro de `begin_undo_group`.
- O estado em memória do plugin some quando a base reinicia o processo (troca de
  idioma, por exemplo). Tudo o que importa está no DWG.
- Objetos nativos do Civil 3D são opacos para edição pelo plugin. Para criar um, usar
  `run_command` com o comando da base.
- Esquema do XDATA e dos XRecords fica nesta página, seção Esquema (a partir do 4A).
- Nunca gravar no DWG original do Civil 3D. O trabalho fica em DWG TRSul próprio; se
  o original for aberto na base, é para ler. Motivo: não está provado que a base regrava
  os objetos `AECC_*` sem perda.
- Nenhuma conta aqui. Se apareceu uma fórmula, ela pertence a uma crate de cálculo.
- A base é fixada por revisão no `Cargo.toml`. Atualizar é tarefa própria, com teste.

## Carregar e testar (passo 4.0)
- Carga embarcada: a base lê `OCS_BUNDLED_PLUGINS_DIR=<pasta>`, com
  `<pasta>/br.trsul.civil/plugin.toml` e a biblioteca `libtrsul_civil_plugin.so` ao
  lado. Assim o plugin carrega sem pedir consentimento.
- `scripts/plugin_carga.py` monta essa pasta numa temporária, sobe `<bin> --serve`,
  roda `TRS_VERSAO` e confere o `history`. O `ci.sh` o chama se a variável `OCS_BIN`
  estiver definida, com o executável da base:
  `OCS_BIN=/caminho/OpenCADStudio ./ci.sh`. Sem ela, a carga é pulada e o CI avisa.
- `Cargo.lock`: os pacotes externos comuns à raiz do repositório têm de ter a mesma
  versão e a mesma fonte. `python3 -I scripts/regras.py lock` confere e mostra o
  `cargo update -p ... --precise ...` que resolve cada divergência.
- Feature `sondas`: comandos `TRS_SONDA_*` descartáveis, fora do produto. Só compilam
  com `--features sondas`; o `ci.sh` os passa pelo clippy com essa feature.

## Prazos e janelas (respostas do passo 4.0)
- Janela: usar comando interativo (`modal_dialog` / `on_dialog_response`); pode ficar
  aberta o tempo que for. `on_dialog_response`, `modal_dialog` e ações de diálogo têm
  teto de 10 s: só guardar os valores e devolver `CommandStep::Dispatch` para um comando
  `TRS_` que faz o trabalho.
- `host.show_dialog` dentro de `dispatch` não serve: devolve `Cancelled` na hora e o
  envio se perde.
- `run_command` (ex.: `LANDXMLIMPORT "<caminho>"`) funciona no `dispatch` e via `Dispatch`;
  exige `SCRIPTCOMMANDS = 1` (padrão).
- Diálogo: `Number` é cortado no `max` e texto inválido volta como o padrão, sem erro:
  validar no plugin. `Fields` aninha campos e devolve um mapa. `Table` não é editável pela
  automação `--serve`.
- Prazo: 30 s de silêncio por chamada; cada pedido à base renova; teto de 300 s. Estourou,
  a base mata o plugin e não o reinicia: os `TRS_` viram "Unknown command" até fechar e abrir
  o CAD (o Gerenciador de plugins continua mostrando o plugin como carregado e não oferece
  "Reiniciar").
- **Regra do plugin**: comando que pode passar de 20 s roda a conta num fio separado e
  "pulsa" `set_status_text("br.trsul.civil.progresso", ...)` a cada 3 s, mostrando o
  progresso; limpa o slot no fim. Conta que possa passar de 300 s tem de ser dividida.
  Prova: sonda `TRS_SONDA_DEMORA_PULSO` (45 s, plugin vivo) contra `TRS_SONDA_DEMORA`
  (35 s sem pulso, plugin morto).

## Esquema (a partir do 4A)
- XRecord do projeto: dicionário `TRSUL_CIVIL`, nome `PROJETO`. É o único dado de domínio da
  extensão civil no desenho para o `projeto.txt`.
- Entradas: a 1ª é código `70` com `Int16(1)` (versão do esquema); depois uma entrada por linha do
  texto, código `1` com `String`, sem o `\n`.
- Normalização na importação: tira o BOM (`\u{feff}`) do início e troca `\r\n` por `\n`. A volta
  (exportação) é byte a byte com o texto normalizado.
- Limites: 10.000 linhas e 2000 caracteres por linha; caractere de controle é recusado (só o
  tabulador passa; um `\r` solto também é recusado).
- Caminhos relativos (LandXML) valem a partir da pasta do DWG, não da pasta do `projeto.txt`. A
  importação avisa quando o caminho é relativo.
- Desenho com objetos `AECC_*` do Civil 3D e sem projeto TRSul: a importação segue, com aviso
  («desenho com objetos do Civil 3D (AECC); projeto TRSul será gravado em TRSUL_CIVIL sem alterar os
  objetos AECC»). Os objetos AECC não são alterados. Limite conhecido: a checagem
  lê a cópia do documento (`host.document()`); se a base não conseguir entregá-la, a checagem não vê
  os AECC. Trocar por `query_entities` paginado quando a leitura de TIN (4B) o adotar.
- Importar com projeto já presente atualiza o XRecord (`update_xrecord`); sem projeto, cria
  (`create_xrecord`). Cada importação é um passo de desfazer, com o rótulo "TRSul: importar projeto".
  Importar num desenho cujo projeto está num esquema mais novo que o do plugin é recusado; registro
  corrompido (sem versão ou com entrada inesperada) é regravado.
- XRecord `LANDXML` (dicionário `TRSUL_CIVIL`, nome `LANDXML`, esquema 1): a 1ª entrada é código `70`
  com `Int16(1)`; depois 3 entradas código `1` com `String`: caminho absoluto do LandXML, tamanho em
  bytes e data de modificação em segundos desde 1970-01-01 UTC (texto vazio quando o sistema não
  informa). O caminho é absoluto porque é o que o usuário escolheu (desvio D5 do plano); o 4C procura
  o arquivo pelo nome na pasta do DWG se o absoluto sumir. Registro de esquema mais novo que o deste
  plugin não é regravado: sai o aviso e o resto do importar segue.
- Carimbos XDATA `TRSUL_CIVIL` nas entidades do eixo e do perfil: 1º valor é a classe (`EIXO`,
  `PERFIL` ou `PERFIL_REF`), 2º é a versão (`Integer16(1)`); `EIXO` e `PERFIL` trazem o nome do
  alinhamento ou do perfil como 3º valor.
- Camadas: `TRS-DESVIO-EIXO` (polilinha do eixo) e `TRS-DESVIO-PERFIL` (polilinha do perfil, linha de
  referência e texto).
- Canal de desvio (4C): entidades com XDATA `TRSUL_CIVIL` de classe, no formato do carimbo: 1º valor
  a classe, 2º `Integer16(1)`, 3º a estaca em metros com três casas (`String`), quando a peça tem
  estaca. Classes do `TRS_CANALDESVIO`: `CANAL_PE`, `CANAL_CRISTA`, `CANAL_BERMA`, `CANAL_ESTACA`,
  `CANAL_ESCAVACAO` e `CANAL_TERRENO_FINAL`. Classes do `TRS_SECOES`: `SECAO_TERRENO`, `SECAO_ROCHA`, `SECAO_FACE`,
  `SECAO_ESCAVACAO`, `SECAO_REVESTIMENTO`, `SECAO_EIXO`, `SECAO_QUADRO`, `SECAO_GRADE`, `SECAO_TITULO`
  e `SECAO_AREAS`.
- Camadas do canal: `TRS-DESVIO-CANAL` (pé, crista, bermas e linha de estaca), `TRS-DESVIO-ESCAVACAO`
  (faces da malha, criada desligada), `TRS-DESVIO-TERRENO-FINAL` (faces do terreno com a escavação
  colada, criada desligada) e `TRS-DESVIO-SECOES` (células das seções, com hachura e textos).

## TRS_PROJETO
- Janela (`modal_dialog`, título "TRSul: projeto do canal"): ação (importar, exportar ou mostrar o
  projeto do desenho), campo de arquivo para importar e campo para exportar.
- A janela só guarda o pedido e devolve `CommandStep::Dispatch("TRS_PROJETO_EXECUTAR")`. O trabalho
  com arquivo e com o host roda no comando interno, fora do teto de 10 s do diálogo; vale o prazo
  de 30 s por chamada.
- Precisa de `SCRIPTCOMMANDS = 1` (padrão): a janela entrega o pedido por `Dispatch`.
- O pedido guardado pela janela vale 10 s (`VALIDADE_PEDIDO`). Se o `Dispatch` foi recusado e
  `TRS_PROJETO_EXECUTAR` roda depois desse prazo, nada é feito e a resposta é "o pedido de
  TRS_PROJETO venceu; rode TRS_PROJETO de novo".
- `TRS_PROJETO_EXECUTAR` é interno: digitado sem pedido, responde "é interno; use TRS_PROJETO".
- Mensagens de erro começam por `TRS_PROJETO: ` (projeto inválido, sem projeto no desenho,
  arquivo que não é UTF-8); as duas do comando interno ("é interno" e "venceu") não têm o
  prefixo. Avisos do `projeto.txt` saem com o prefixo `aviso:`.
- Importar valida o texto com `civil_cli::projeto::Projeto::ler` antes de gravar; se falha, nada é
  gravado.
- Exportar sobrescreve o arquivo escolhido. Mostrar lista as linhas úteis do projeto do desenho
  (sem vazias e sem comentários `#`). A linha de comando da base guarda só as últimas 64 linhas:
  um projeto com mais linhas úteis aparece cortado no começo; para ler tudo, exporte.
- Roteiro de integração: `scripts/plugin_projeto.py` (casos C1 a C9), rodado pelo `ci.sh` quando
  `OCS_BIN` está definido.

## TRS_IMPORTARLANDXML
- Três etapas, cada uma num comando (`Dispatch`, teto de 10 s do diálogo): `TRS_IMPORTARLANDXML`
  abre a janela do arquivo (título "TRSul: importar LandXML"); `TRS_IMPORTARLANDXML_LER` lê o sumário
  num fio com pulso e abre a janela de escolha (título "TRSul: superfícies e eixo do LandXML"), com
  superfície do terreno, superfície do topo da rocha (ou "(sem rocha)") e o par eixo/perfil;
  `TRS_IMPORTARLANDXML_EXECUTAR` grava e desenha. Leitura longa pulsa o progresso (regra do 4.0).
- Ordem (D3): o aviso AECC (sem projeto TRSul) vem antes de qualquer janela; a janela de importar abre
  depois dele, sem recusa. Depois, o projeto e o
  eixo/perfil são gravados num só grupo de desfazer; só então roda `LANDXMLIMPORT`.
- O `LANDXMLIMPORT` é chamado por `run_command` com a linha `LANDXMLIMPORT "<caminho>"` (a base respeita
  aspas; caminho com aspas é recusado já na 1ª janela, antes de gravar). Se o `LANDXMLIMPORT` pede
  mais entrada, o comando é cancelado e vira falha. `Start` + `Text` trava dentro do plugin (rodada 2 do 4B). Roda
  dentro da chamada do plugin e conta no prazo de 30 s; medir com o LandXML real (risco aberto para o 4C/4E).
- Superfícies (D4): o `LANDXMLIMPORT` traz todas as superfícies do arquivo, então só roda se nenhuma
  delas existe no desenho com o mesmo nome. Se todas existem, pula com aviso; se só parte existe, pula
  e avisa quais faltam ("apague as superfícies … e rode de novo").
- Eixo e perfil (D6, D7): entidades comuns carimbadas com XDATA; rodar de novo apaga as anteriores e
  redesenha. Se o host recusa apagar alguma delas (camada travada), o comando para com erro antes de
  desenhar. O perfil fica num quadro abaixo da planta, com exagero vertical 10.
- Projeto incompleto (D1): o comando grava só as chaves do arquivo; entre os comandos o projeto do
  desenho pode ficar incompleto. `conferir_rascunho` valida o texto antes de gravar (erro: nada é
  gravado) e os avisos saem como `aviso: ...`.
- Desfazer: o 1º desfaz o `LANDXMLIMPORT` (superfícies); o 2º desfaz o projeto, o registro `LANDXML`,
  eixo e perfil.
- Mensagens de erro começam por `TRS_IMPORTARLANDXML: ` (arquivo sem UTF-8, sumário,
  falha do `LANDXMLIMPORT`); o aviso de objetos AECC também começa por esse prefixo, mas é aviso, não erro: o comando segue e abre a janela; os internos respondem "é interno; use TRS_IMPORTARLANDXML" ou, com o
  pedido vencido, "o pedido de TRS_IMPORTARLANDXML venceu; rode TRS_IMPORTARLANDXML de novo", sem
  prefixo.
- Roteiro de integração: `scripts/plugin_landxml.py` (casos L1 a L13, com L10b), rodado pelo `ci.sh`
  quando `OCS_BIN` está definido.

## TRS_SECAOTIPO
- Janela "TRSul: seção-tipo do canal" com quatro grupos de campos de texto (Fundo, Lado esquerdo, Lado
  direito, Revestimento). Campo de texto, não `Number`: o `Number` corta no máximo e devolve o padrão
  sem aviso (D9). O texto vai para o projeto como está (só `trim`); quem valida é `conferir_rascunho`.
- Lados iguais gravam `secao.<x>`; lados diferentes gravam `secao.esquerdo.<x>` e `secao.direito.<x>`;
  campo vazio apaga a chave. Obrigatórios: largura do fundo e, por lado, talude em solo e de aterro, e
  talude em rocha quando o projeto tem `superficie.rocha`.
- Comando interno `TRS_SECAOTIPO_EXECUTAR` grava num grupo de desfazer "TRSul: seção-tipo" e segue a
  mesma recusa AECC e o mesmo tratamento de pedido vencido do `TRS_IMPORTARLANDXML`. Mensagens com
  prefixo `TRS_SECAOTIPO: `; ex.: "preencha «Largura do fundo (m)»".
- Projeto incompleto é aceito (D1): com o talude em rocha vazio e sem `superficie.rocha`, a seção grava;
  importar depois com superfície de rocha dá o aviso de projeto incompleto citando `talude_rocha`.
- Roteiro: `scripts/plugin_landxml.py` (casos L5 a L11).

## TRS_CANALCOMPLETO
- Botão **Canal completo**, primeiro do grupo "Desvio" (grande). Faz em um comando o que hoje são
  Importar LandXML (ou Usar desenho), Seção-tipo, Canal de desvio e Volumes. Os botões atuais continuam
  iguais; este é um atalho que não os substitui.
- Etapas: `TRS_CANALCOMPLETO` (janela 1 «TRSul: canal completo (1 de 2)») → `TRS_CANALCOMPLETO_LER`
  (lê o LandXML ou os objetos do desenho e abre a janela 2) → `TRS_CANALCOMPLETO_EXECUTAR`.
- Janela 1: arquivo LandXML (padrão: `landxml` do projeto). Só quando o desenho tem superfície, eixo e
  perfil nativos que servem aparece antes o grupo «Terreno, eixo e perfil vêm de» (Arquivo LandXML /
  Objetos deste desenho). Padrão: objetos do desenho se o projeto tem `fonte = desenho` ou se o desenho
  ainda não tem projeto. Com objetos do desenho o campo do arquivo é ignorado.
- Janela 2 «TRSul: canal completo (2 de 2)»: origem, ignorados (se houver), `Choice` terreno, rocha
  («(sem rocha)» no índice 0) e eixo/perfil (`rotulo_do_par`), uma nota de talude e berma (`InfoText`), e
  `Fields` «secao» com `largura_fundo`,
  `talude_solo`, `talude_rocha`, `talude_aterro`, `berma_solo_altura`, `berma_solo_largura`,
  `berma_rocha_altura`, `berma_rocha_largura` e `largura_transicao` (rótulos de `secao_tipo`, um valor para
  os dois lados). Campo cujos lados gravados diferem não aparece e não muda; um `InfoText` lista os
  mantidos. Com revestimento no projeto, `InfoText` diz que ele é mantido. Campo de lados diferentes com um
  lado vazio não é campo da janela: a mensagem manda usar a Seção-tipo («falta «…» no lado direito…»).
- Texto novo (`texto_novo`, função pura): só troca o que veio na resposta (campo ausente fica como está no
  projeto); base = projeto do desenho ou cabeçalho; chaves da fonte (landxml:
  `fonte`, `landxml`, `superficie.terreno`, `superficie.rocha`, `eixo`, `perfil`; desenho: as cinco sem
  `landxml`); depois a seção pela regra de `secao_tipo::mudancas`, filtrada às chaves que aparecem. Revestimento,
  `secao.faixa_busca`, `hidraulica.*` e `estacas.*` ficam como estão.
- Validação (nada gravado): obrigatório mostrado vazio («preencha «<rótulo>»», sem lado), par de berma com
  só um lado preenchido («preencha» o vazio), rocha igual ao terreno, validação do projeto
  (`conferir_rascunho`, `Projeto::ler`, `texto_para_entradas`). A mensagem do projeto é traduzida para a
  janela (`mensagem_para_a_janela`: sem «linha N», `secao.<x>` vira o rótulo entre «»). Erro desses dá
  `push_error` com `TRS_CANALCOMPLETO: ` e reabre a janela 2 com tudo o que foi digitado e a mensagem em
  destaque no topo (`StyledText` `Danger`).
- Depois da validação: LandXML lido (eixo e perfil com pulso, `landxml_dwg::do_arquivo`); cálculo do canal a
  partir do texto novo, antes de gravar (`canal::calcular`). Se o cálculo falha, grava o projeto e as
  superfícies num grupo, sem o canal, e dá erro «… (os dados ficaram gravados; corrija e rode
  TRS_CANALCOMPLETO de novo)». Canal desenhado antes fica como estava.
- Falha de gravação ou de desenho: se nada mudou no desenho, só o erro. Se algo já mudou (o projeto
  gravado, por exemplo), o erro diz «O desenho ficou incompleto: desfaça uma vez (UNDO), resolva a causa e
  rode TRS_CANALCOMPLETO de novo».
- Sucesso: um único grupo de desfazer «TRSul: canal completo» com o XRecord do projeto (ou `PROJETO` no
  desenho), o XRecord `LANDXML`, eixo e perfil, o canal (`desenhar_no_grupo`) e o `LANDXMLIMPORT` das
  superfícies. Com «Objetos deste desenho», saem no mesmo grupo o eixo e o perfil do LandXML desenhados
  antes: só as entidades com o carimbo do comando e nas camadas `TRS-DESVIO-EIXO` e `TRS-DESVIO-PERFIL`
  (uma cópia feita pelo usuário em outra camada fica). Se o projeto anterior tinha o caminho do LandXML,
  sai o aviso de troca de fonte («fonte mudou de landxml para desenho»), também quando o cálculo falha.
  Um desfazer tira o canal e os dados do projeto;
  o CSV e o painel de volumes ficam. Depois do grupo, `volumes::executar_em` com registro, painel e sufixo
  de `TRS_VOLUMES`, sem repetir os avisos que o canal já deu. Última linha: «TRS_CANALCOMPLETO: pronto.
  Desfazer uma vez tira o canal e os dados do projeto; o CSV e o painel de volumes ficam. Salve o desenho
  para guardar.» Se os volumes não saem, a última linha é «canal desenhado; os volumes não saíram (veja o
  erro acima)».
- Superfícies velhas: se o desenho já tem superfície do arquivo e o LandXML mudou (tamanho ou data), o
  registro `LANDXML` guarda o tamanho e a data antigos, e o aviso de superfície velha sai em toda rodada
  até o usuário apagar as superfícies; antes da última linha sai um aviso curto dizendo que elas podem ser
  do arquivo antigo (o programa não distingue uma cópia com outra data) e que, se forem, devem ser
  apagadas.
- Avisos: o aviso «o LandXML mudou desde a importação…» (`AVISO_LANDXML_MUDOU`) não sai no comando, nem no
  canal nem nos volumes, porque a janela já mostra o arquivo que vale. Cada aviso sai uma vez: o do canal
  não se repete nos volumes, e a linha «landxml ignorado porque fonte = desenho» sai uma vez só.
  AECC: aviso uma vez, no comando público.
- Roteiro: `scripts/plugin_canal_completo.py` (casos Q1 a Q11). Q1 compara o botão único com os três botões
  mais `TRS_VOLUMES` (contagens por camada, projeto exportado e CSV iguais; CSV contra `trsul-civil volumes`).

## Objetos nativos do desenho (`TRS_USARDESENHO` e `leitura_nativa`)
- `leitura_nativa`: converte objetos civis nativos (`EntityType::Extended` / `ArchEntityData`) do documento em `Entrada` do `civil_cli` usando a origem local de `civil_base::origem`:
  - `TinSurface` (`tin_surface()` ou `tin_snapshot()`): filtra apenas triângulos visíveis (`is_visible()`), compacta vértices descartando órfãos e recusa superfície não triangulada (`"a superfície «X» ainda não foi triangulada"`).
  - `Alignment` (`alignment_pieces_with_curvature()` e `alignment_start_station()`): converte segmentos `Line` e `Curve` (sinal de curvatura negativo = horário) para `ElementoPlanta` e recusa `Spiral` ou outro elemento não suportado (`"o eixo «X» tem um elemento que o TRSul não calcula (espiral)"`).
  - `Profile` (`profile_pvis()` e `profile_alignment()`): associa o perfil ao eixo pelo handle e converte PVIs (`point.x` = estaca, `point.y` = cota, `curve_length` = comprimento da parábola simétrica).
- `TRS_USARDESENHO` (etapas: `TRS_USARDESENHO` → `TRS_USARDESENHO_EXECUTAR`): lista superfícies TIN, eixos e perfis nativos do desenho na janela `"TRSul: usar objetos do desenho"`, grava `fonte = desenho`, `superficie.terreno`, `superficie.rocha`, `eixo` e `perfil` no grupo de desfazer `"TRSul: usar desenho"`, sem desenhar entidades.
- **Regra D5**: a caixa `"Este desenho é uma cópia de trabalho do TRSul (não é o DWG original do Civil 3D)"` saiu da janela; `TRS_USARDESENHO` grava o projeto sem ela (e avisa especialmente se houver objetos `AECC_*` sem projeto TRSul).
- `projeto_para_calcular` devolve a fonte (`LandXml` ou `Desenho(DadosNativosBrutos)`); quando `fonte = desenho`, lê os objetos nativos na chamada do comando e executa conversão e cálculo dentro do fio com pulso. `TRS_CANALDESVIO`, `TRS_SECOES`, `TRS_VOLUMES`, `TRS_HIDRAULICA` e `TRS_EXPORTARLANDXML` usam a fonte devolvida mantendo o caminho `fonte = landxml` inalterado.
- Roteiro de integração: `scripts/plugin_nativo.py` (casos N1 a N7), rodado pelo `ci.sh` quando `OCS_BIN` está definido.

## TRS_CANALDESVIO
- Sem janela. Lê o projeto do desenho (XRecord `PROJETO`) e o LandXML (XRecord `LANDXML`), calcula
  num fio com pulso e desenha. Vale o prazo de 30 s por chamada.
- Sem projeto TRSul no desenho: recusa com "TRS_CANALDESVIO: o desenho não tem projeto TRSul; rode
  TRS_IMPORTARLANDXML e TRS_SECAOTIPO (ou TRS_PROJETO)". Nada é criado.
- LandXML: se o caminho gravado não existe, procura o arquivo de mesmo nome na pasta do desenho e,
  se achar, usa esse com o aviso "o LandXML «…» não existe; usando «…», da pasta do desenho". Se não
  achar: erro "o LandXML «…» não existe (nem na pasta do desenho); importe de novo com
  TRS_IMPORTARLANDXML". Caminho relativo no XRecord não é resolvido pela pasta do desenho (escolha
  registrada no relatório); o importador grava sempre caminho absoluto.
- Antes de desenhar, apaga só as entidades das classes do próprio comando (`CANAL_*`), no grupo de
  desfazer "TRSul: canal de desvio". EIXO, PERFIL e `SECAO_*` ficam. Se a camada não deixa apagar:
  erro "não foi possível apagar as anteriores (camada travada?)", sem desenhar. Se o desenho recusa
  alguma entidade no meio, as desta rodada são apagadas e o erro diz quantas foram recusadas.
- Pé e crista dos dois lados, afastados de metade da largura do fundo. A crista é a ponta da face do
  lado; em aterro, a ponta é o pé do aterro.
- Bermas: pareadas por índice. A berma k de uma seção liga à berma k da seção seguinte; a seção que não
  tem a berma k quebra a linha. Limite: se uma berma inferior some, as de cima trocam de índice; seção
  em rocha ao lado de seção em solo liga bermas de cotas diferentes. Trecho de um ponto só é
  descartado. Berma é segmento horizontal (Δz até a tolerância) com largura maior que a tolerância.
- Malha de escavação: uma face por triângulo. Acima de `MAX_FACES` = 100 000 triângulos, a malha não é
  desenhada e sai o aviso "malha de escavação com N triângulos (acima de 100000): não desenhada"; o
  resto do canal é desenhado.
- Terreno final: a escavação colada no terreno (a mesma conta do `TRS_EXPORTARLANDXML`) desenha uma
  face por triângulo na camada `TRS-DESVIO-TERRENO-FINAL`, classe `CANAL_TERRENO_FINAL`. Mesmo limite
  de `MAX_FACES`: acima dele, nenhuma face e o aviso "terreno final com N triângulos (acima de 100000):
  não desenhado". Se a colagem falha, o comando segue sem o terreno final e sai o aviso "terreno final
  não desenhado: colagem da escavação no terreno: …". Apagar as anteriores é feito em lotes de 5 000
  entidades, uma chamada por lote (apagar 48 mil de uma vez passa dos 30 s). Limitação conhecida (4F):
  no C2 real, a 2ª rodada leva ~35 s com a base em depuração, quase tudo no `remove_entities` da base
  (30,15 s para 48 948 entidades, ~3 s por lote); a 1ª rodada leva ~4,7 s. O X6 do
  `plugin_exportar.py` limita a 2ª rodada do exemplo a 30 s. Reabrir na próxima etapa medindo com a
  base em release; se passar de 10 s, desenhar o terreno final como uma `PolyfaceMesh` única ou num
  comando próprio.
- Mensagem final: "TRS_CANALDESVIO: N seções de E … a E …; malha de escavação com F faces na camada
  TRS-DESVIO-ESCAVACAO; terreno final com G faces na camada TRS-DESVIO-TERRENO-FINAL", com " (desligada)"
  nas duas camadas só na rodada em que cada uma foi criada (nas seguintes ela já existe e a mensagem não
  diz isso). Avisos saem como `aviso: …`.
- Desfazer: um passo por rodada.
- Se o comando falha depois de apagar ou criar entidades, o desenho fica marcado como modificado. Vale
  para os dois comandos (`TRS_CANALDESVIO` e `TRS_SECOES`), porque ambos usam a mesma escrita.
- Roteiro: `scripts/plugin_canal.py` (K1 a K8, com K7b), rodado pelo `ci.sh` quando `OCS_BIN` está
  definido. O terreno final é conferido pelo `scripts/plugin_exportar.py` (X5).

## TRS_EXPORTARLANDXML
- Janela (`TRSul: exportar LandXML`) e comando interno `TRS_EXPORTARLANDXML_EXECUTAR`, que calcula num
  fio com pulso e grava. Os dois são só leitura do desenho: nenhuma entidade, nenhum XRecord, nenhum
  grupo de desfazer e nenhum "sujo". O desenho não é alterado; por isso não recusa desenho do Civil 3D
  (AECC).
- Sem projeto TRSul: erro "TRS_EXPORTARLANDXML: o desenho não tem projeto TRSul; rode TRS_IMPORTARLANDXML
  e TRS_SECAOTIPO (ou TRS_PROJETO)", sem janela. Erro de leitura do projeto: "TRS_EXPORTARLANDXML: …", sem
  janela.
- Caminho sugerido na janela: `<pasta do DWG>/<nome do desenho sem extensão>-canal.xml`. Desenho que
  nunca foi salvo: campo vazio (a janela não sugere nada).
- Campo vazio: erro "escolha o arquivo". Caminho relativo: recusado com a mensagem de caminho completo.
  Sem extensão `xml` (sem diferenciar maiúsculas), `.xml` é acrescentado ao nome inteiro: `/a/canal`
  vira `/a/canal.xml` e `/a/canal v1.2` vira `/a/canal v1.2.xml`. Cancelar deixa "Command cancelled"
  e não grava nada.
- Arquivos gravados: primeiro o LandXML, com o terreno final (o terreno com a escavação colada), a
  superfície de escavação, o eixo e o perfil, pelo mesmo texto do `trsul-civil exportar`. Ele sai por um
  arquivo temporário (nome inteiro + `.tmp`, na mesma pasta; um `<arquivo>.tmp` que já existe é
  substituído), gravado e forçado no disco (`sync_all`) antes do `rename` para o nome final. Erro de
  gravação: apaga o `.tmp`, mostra "TRS_EXPORTARLANDXML: não foi possível gravar «…»: … (a pasta existe?
  o arquivo está aberto em outro programa?)" e não grava a ficha. Depois, a ficha de `ficha_secao_tipo`
  em `<pasta>/<nome do XML sem extensão>-secao-tipo.csv`, com BOM (`gravar_csv`). Falha na ficha vira
  aviso; o XML fica.
- Um arquivo que já existe é substituído sem pergunta. No Windows, o `rename` falha se o destino está
  aberto em outro programa, e aí vale a mensagem de gravação acima.
- Mensagem final: "TRS_EXPORTARLANDXML: gravado «…» (terreno final com N triângulos, escavação, eixo e
  perfil) e a ficha «…»; o desenho não foi alterado". Com a ficha que falhou: "…; a ficha não foi
  gravada; o desenho não foi alterado". Avisos do projeto e do cálculo saem antes, como `aviso: …`.
- Roteiro: `scripts/plugin_exportar.py` (X1 a X5), rodado pelo `ci.sh` quando `OCS_BIN` está definido.
  X1 confere que o XML é igual ao do `trsul-civil exportar` do exemplo (zerados só `date`/`time` da raiz
  e `name` do `<Project>`) e que a ficha é igual ao `trsul-civil ficha`. X5 confere que a camada está
  desligada e tem tantas `Face3D` quantas `<F>` a 1ª `<Surface>` do XML tem.

## TRS_SECOES
- Sem janela. Uma célula por seção na camada `TRS-DESVIO-SECOES`, em escala 1:1, em grade de
  `nc = ceil(raiz(n))` colunas (espaçamento 10 entre colunas e 16 entre linhas, em unidades do
  desenho). Cada célula traz terreno, rocha, face, escavação, revestimento, eixo, quadro, grade, título
  com a estaca e os textos de área: "Corte em solo", "Corte em rocha", "Aterro" e
  "Revestimento (material)", em m² com três casas.
- A hachura de revestimento é ilustrativa: as áreas dos textos vêm do cálculo, não da geometria da
  hachura. Hachura recusada pela base vira aviso "estaca E …: hachura não desenhada" e o
  resto da seção segue.
- O terreno e a rocha aparecem só entre as pontas da face (o motor entrega o perfil do terreno já
  recortado); mostrar o terreno além da crista fica para depois.
- Apaga só as `SECAO_*` anteriores; não mexe em EIXO, PERFIL nem CANAL. Rodar de novo não duplica.
- Acima de `MAX_SECOES` = 2 000 seções recusa sem desenhar: "TRS_SECOES: N seções passam do limite de
  2000: aumente estacas.intervalo ou recorte com estacas.inicio e estacas.fim". Os avisos do projeto e
  do corredor saem antes do erro.
- Sem projeto TRSul: mesma recusa do `TRS_CANALDESVIO`. Mensagem final: "TRS_SECOES: N seções
  desenhadas".
- Roteiro: `scripts/plugin_canal.py` (K4 a K6 e K8).

## TRS_VOLUMES
- Sem janela e sem gravar no desenho (sem grupo de desfazer, sem `set_dirty`). Lê o projeto (`projeto_para_calcular`),
  calcula volumes e, se deu certo, o volume entre superfícies, num fio com pulso (`volumes_do_projeto` e
  `superficies_do_projeto`). Os números são os textos do `civil_cli`, célula por célula.
- Mensagens de erro com prefixo `TRS_VOLUMES: `. Falha de superfícies vira aviso
  (`volume entre superfícies não calculado: …`) e o painel mostra a semissoma no lugar.
- CSV gravado ao lado do desenho: `<desenho>-volumes.csv`, com BOM UTF-8. Conteúdo = CSV do volume, linha em
  branco e CSV das superfícies (só o do volume se as superfícies falharam). Sem o desenho salvo, não grava: o
  aviso diz para salvar e rodar de novo.
- Painel `br.trsul.civil.volumes` (título "TRSul: volumes", 600 px): situação, totais por material (`totais`),
  e por estaca em três tabelas (`areas`, `parciais`, `acumulados`), com a linha `TOTAL` no fim. Botão
  `recalcular` (ação `TRS_VOLUMES`). Acima de 500 estacas, mostra as 500 primeiras e a `TOTAL`.
- Células travadas por `Enabled(false)`: o painel mostra resultado, não edita.
- Mensagem final: `TRS_VOLUMES: N estacas de a a b; corte total c m³ e aterro t m³ (semissoma); painel «TRSul: volumes»`.
- Roteiro de integração: `scripts/plugin_paineis.py` (casos Q1 a Q4, Q4b, Q8 e Q10).

## TRS_HIDRAULICA
- Janela "TRSul: hidráulica do canal" (1280 px): vazão do canal e n de Manning, sentido da água (escolha),
  vazão e queda bruta da adução, e a tabela dos elementos do circuito (na ordem da água). Vírgula ou ponto
  decimal; tudo da adução vazio = sem adução.
- A janela só guarda o pedido e devolve `Dispatch("TRS_HIDRAULICA_EXECUTAR")`. O interno valida o pedido e
  chama `executar_com`: se o pedido venceu (`VALIDADE_PEDIDO`), responde "o pedido de TRS_HIDRAULICA venceu";
  digitado sem pedido, "TRS_HIDRAULICA_EXECUTAR é interno; use TRS_HIDRAULICA".
- Valida e grava as chaves `hidraulica.vazao`, `canal.n`, `canal.sentido` (só quando `decrescente`), `aducao.vazao`,
  `aducao.queda_bruta` e `aducao.1 … aducao.k` no projeto do desenho, num grupo de desfazer
  "TRSul: hidráulica". Erro de validação (tipo vazio com outra célula cheia, `;` ou caractere de controle em
  célula, `=` no Tipo, caractere de controle num campo, mais de 200 elementos) recusa antes de gravar. Os `aducao.N`
  antigos saem e os novos vão para o fim do projeto (o comentário acima deles fica órfão).
- Mensagens finais (no estilo do 4C): "Vazão, n e adução gravados no projeto do desenho. Salve o desenho para
  guardar."; "TRS_HIDRAULICA: N trechos, M com erro; painel «TRSul: hidráulica»"; "TRS_HIDRAULICA: adução com perda
  total p m e queda líquida q m". Se a adução dá erro, o painel e o CSV saem com a tabela do canal e depois sai o
  erro; a info de adução não aparece.
- Aviso da leitura do projeto (ex.: vírgula em número) sai uma vez, mesmo que o cálculo também o traga.
- Depois de gravar, calcula (`hidraulica_do_projeto`) num fio com pulso. Sem projeto completo (por exemplo
  rascunho sem LandXML), grava e sai o aviso `aviso: hidráulica não calculada: …`.
- CSV ao lado do desenho: `<desenho>-hidraulica.csv` (com BOM). Conteúdo = `corpo.csv` do `civil_cli`.
- Painel `br.trsul.civil.hidraulica` ("TRSul: hidráulica", 600 px): situação; tabela de trechos (9 colunas
  do canal); tabela de resultados (profundidades, velocidade, Froude, regime, folga, perda e erro); texto da
  adução; tabela do circuito (com `TOTAL` e `QUEDA_LIQUIDA`); botão "Alterar vazão, n e adução" (ação
  `TRS_HIDRAULICA`). Erro na adução mostra a tabela do canal e "Adução: não calculada. …".
- Células travadas por `Enabled(false)` (como no volume).
- Roteiro de integração: `scripts/plugin_paineis.py` (casos Q5 a Q7 e Q9).

## Painéis: limites conhecidos
- O painel é um por programa, não por desenho, e não se atualiza sozinho: rode o comando ou clique no botão.
  Erro no cálculo põe "ATENÇÃO: o último cálculo falhou…" na situação.
- Cada rodada repõe a largura do painel (600 px).
- Painel de volumes com mais de 500 estacas corta nas 500 primeiras e mostra a `TOTAL`.
- Os `aducao.N` antigos saem e os novos vão para o fim do projeto; o comentário acima deles fica órfão.
- Erro de validação do `TRS_HIDRAULICA` fecha a janela e a tabela digitada se perde.
- A tabela da adução não é editável pela automação `--serve` (o roteiro só confere ida e volta).

## Aba "Usina" e atalhos (passo 4E)
- `faixa.rs` declara a aba `Usina` (id `br.trsul.civil`, o id do plugin, e não o do módulo `trsul_civil`) a partir da tabela estática `GRUPOS` (`const`),
  fácil de estender com os grupos futuros (`Pranchas`, `Ensecadeira` e `Acessos`).
- 11 grupos e 61 botões (contagem atual, a do teste `grupos_na_ordem_e_contagem_exata`; a lista abaixo é a do passo 4E, que cresceu depois), com o primeiro botão de cada grupo como `LargeTool` e os
  demais como `LabeledTool`, todos usando `IconKind::Svg(include_bytes!(...))` com traço único sem texto
  em `civil/crates/trsul_civil_plugin/icones/`:
  - `Terreno`: `Importar pontos` (`IMPORTPOINTS`), `Criar superfície` (`CREATESURFACE`), `Importar LandXML` (`TRS_IMPORTARLANDXML`).
  - `Eixo e perfil`: `Criar eixo` (`CREATEALIGNMENT`), `Perfil do terreno` (`CREATESURFACEPROFILE`), `Criar perfil` (`CREATEPROFILE`), `Vista de perfil` (`CREATEPROFILEVIEW`).
  - `Desvio`: `Canal completo` (`TRS_CANALCOMPLETO`, primeiro e grande), `Seção-tipo` (`TRS_SECAOTIPO`), `Canal de desvio` (`TRS_CANALDESVIO`), `Seções` (`TRS_SECOES`).
  - `Resultados`: `Volumes` (`TRS_VOLUMES`), `Hidráulica` (`TRS_HIDRAULICA`).
  - `Projeto`: `Projeto` (`TRS_PROJETO`), `Exportar LandXML` (`TRS_EXPORTARLANDXML`).
  - A lista completa (11 grupos, 61 botões) está na tabela de `civil/docs/guia-rapido.md`.
- Atalhos do Civil 3D em `civil/crates/trsul_civil_plugin/trsul.pgp` (8 linhas `ALIAS, *COMANDO`, todas
  apontando para comandos `TRS_` existentes), entregues pelo caminho (B) — arquivo próprio + instruções
  de instalação em `civil/docs/guia-rapido.md`.
- Roteiro de aceite: `scripts/plugin_aceite.py` (casos A1 a A4), chamado pelo `ci.sh` quando `OCS_BIN`
  está definido.
## Armaduras (etapa 6 — passos 6.4 e 6.5)
- `armaduras`: comandos `TRS_ARMADURAIFC` (e interno `TRS_ARMADURAIFC_EXECUTAR`),
  `TRS_POSICAOAVULSA` (e interno `TRS_POSICAOAVULSA_EXECUTAR`), `TRS_LISTAFERROS` e `TRS_CHAMADAS`.
- Aba `"Usina"` (`faixa.rs`): grupo `"Armaduras"` com botões e ícones SVG em `assets/icons/`.
- XRecord `ARMADURAS` no dicionário `TRSUL_CIVIL` (grava esquema `3` se alguma posição tem conjuntos, senão `2`; lê `1`, `2` e `3` e recusa os outros; linha `C|<pos>|n1,n2,…` com o nº de barras de cada conjunto, logo depois do `P|`, só no esquema 3 (e erro se vier em esquema 1 ou 2); linha `E|<pos>|x,y,z;…` em metros, `{:.4}`, uma por barra, logo depois do `P|` (e da `C|`, se houver)): persiste `ListaDeFerros`
  completa (posições, flags `avulsa`/`ajustada`, valores originais do modelo e avisos).
- `TRS_LISTAFERROS`: desenha o quadro gráfico na camada `TRS-ARMADURA-QUADRO` (carimbo XDATA
  `ARMADURA_QUADRO`) com `POS. | BIT. | QUANT. | C.UNT. | C.Tot. | OBS.` + `RESUMO +10%` e
  exporta `<desenho>-ferros.csv` com BOM UTF-8 e `<desenho>-ferros.xlsx` (aba `Lista de ferros`, sem fórmulas; erro ao gravar o `.xlsx` vira aviso e o CSV segue).
- `TRS_CHAMADAS`: desenha corte (`ARMADURA_CORTE_BARRA`), chamadas agrupadas (`N60`, `5N267`)
  com carimbo `ARMADURA_CHAMADA_TEXTO` (guarda `id_chamada` e posição padrão para preservar a
  posição de textos movidos pelo usuário ao redesenhar), e detalhes dobrados na camada
  `TRS-ARMADURA-DETALHES` (`ARMADURA_DETALHE`) com etiqueta `N96 Ø12.5 mm C/15 cm C=500 cm`.

## Malha de armadura (`TRS_MALHA`, `TRS_MALHAEDITAR`, `TRS_MALHAAPAGAR`, Parte 4B)
- Gancho: no Revit é «Armadura de área»; aqui é `TRS_MALHA`.
- Código: `malha.rs` (janela, passos e lançamento), `malha_plano.rs` (escolhas da janela → `PedidoMalha`/`PlanoMalha`,
  aberturas, contagem e mensagem), `malha_dwg.rs` (XRecord `ARMADURA_MALHAS`) e `malha_editar.rs` (editar e apagar). A
  conta é da biblioteca `aco_lista::malha`, que o plugin só chama.
- `TRS_MALHA`: janela «TRSul: malha de armadura». Plano: planta que sobe ou desce a partir do contorno, ou vista
  vertical com nova referência ou com a mesma referência do lançamento mais recente do desenho (corte, malha ou barra:
  o de maior id de conjunto; editar uma malha antiga não a torna a mais recente, a edição preserva o id de lançamento
  dela, `ordem`). Cobrimento, faces,
  aço (CA-50 ou CA-60), bitola e espaçamento de cada direção (a 2ª pode ficar vazia), fck (o da janela, 25 sem o campo),
  traspasse por direção (vazio = calculado pela bitola e pelo fck; 0 = não emendar), emendas
  alternadas ou na mesma seção, barras de fora, pontas dobradas na borda e nas aberturas, perna e mínimo. Padrões: Ø10
  (índice 3 de `Bitola::TODAS`) na 1ª direção e na 2ª, duas faces, espaçamento 15 cm.
- Passos: contorno (polilinha fechada), aberturas (polilinhas fechadas ou círculos, pela seleção; Enter sem seleção
  = nenhuma; círculo vira polígono de 36 lados circunscrito), R, A e B só na vista vertical nova, e execução. Um grupo
  de desfazer «TRSul: malha de armadura».
- Mensagem: `TRS_MALHA: 148 barras em 16 conjuntos (N1 a N6), 451,80 kg; direção 1: Ø12.5, 27 linhas a cada 15,0 cm;
  direção 2: Ø10, 31 linhas a cada 19,6 cm`. A emenda acrescenta `27 emenda(s) de 70 cm por face` (só quando há
  emenda: traspasse sem barra longa não aparece). Na vista vertical, a mensagem final (lançamento e edição)
  termina com a referência usada: `; referência A (900,000; 0,000), cota 50,000 m`, para a «mesma referência» ficar
  conferível. Avisos em linhas à parte, só quando há.
- XRecord `ARMADURA_MALHAS` (dicionário `TRSUL_CIVIL`): uma linha `M|id|campos|contorno|aberturas|ref|primeiro-ultimo|ordem`
  por malha. `ordem` é o último id de conjunto do lançamento: é o que a «mesma referência» compara, e a edição a
  preserva. A leitura é tolerante: linha ilegível é pulada e preservada na gravação, e entrada do XRecord que não é
  texto sai crua na gravação. Malhas cuja faixa de conjuntos sumiu do registro saem na gravação. Linha ilegível bloqueia
  a «mesma referência» (também no `TRS_BARRA`) até ser corrigida ou apagada; nenhum comando a tira, e a janela oferece
  «nova referência» como saída. A linha é nova: o formato ainda não foi publicado.
- `TRS_MALHAEDITAR`: clique numa barra da malha; a janela traz os valores guardados e refaz no mesmo contorno (o
  contorno é relido pelo handle, então um vértice movido é acompanhado). Troca todos os conjuntos ainda existentes da
  faixa, num grupo «TRSul: editar malha». Não troca planta por vertical: o plugin responde «o plano não se troca na
  edição; apague e lance de novo». A cota de R digitada na edição não vale: a edição mantém a do lançamento (a janela
  mostra a guardada). Editar uma malha copiada (mesmo carimbo) refaz a original, no contorno original, e tira também as
  barras da cópia; a mensagem diz `saíram também <k> objeto(s) além do previsto (cópia da malha?)`. Abertura guardada que sumiu, com «Manter», dá erro; «Escolher de novo» pede as
  aberturas outra vez. Barra que não é de malha manda para `TRS_CONJUNTOEDITAR`, e o inverso também. Nome inválido na janela sai antes de abrir a seleção das aberturas.
- Reeditar a malha recria os conjuntos: a chave `J<id>` e o GUID do IFC mudam (editar um conjunto simples com `TRS_CONJUNTOEDITAR` mantém os dois). `TRS_ARMADURAIFC` não reimporta o que já está lançado (ver a exportação acima).
- `TRS_MALHAAPAGAR`: apaga a malha inteira de cada barra selecionada (barras, conjuntos e linha da malha), num grupo
  «TRSul: apagar malha». Mensagem: `TRS_MALHAAPAGAR: 1 malha(s) apagada(s), 16 conjunto(s), 148 barra(s)`; apagar pela
  cópia de uma malha tira as barras da cópia também, e a mensagem acrescenta `; saíram também <k> objeto(s) além do previsto (cópia da malha?)`. Seleção sem
  barra de malha dá erro e nada muda.
- Falha na gravação ou no apagar da malha: a mensagem termina com «desfaça (undo) para voltar ao estado anterior» só
  quando algo mudou de fato (barra antiga que saiu, barra nova que ficou, ou registro que não voltou); senão, termina com
  «nada mudou», como na armação de peça. No apagar, o desenho só fica sujo se algo saiu dele ou se o registro foi gravado;
  no lançar e no editar, também quando barras foram criadas e retiradas em seguida (a mensagem diz «nada mudou»).
- Avisos de bitola (Parte 1B): depois das linhas da mensagem, uma `TRS_MALHA: aviso: <texto>` por bitola distinta das duas
  direções, em ordem crescente de diâmetro, quando aço e bitola não existem juntos (NBR 7480, 4.1). Ex.: laje A1 com CA-50
  Ø5 nas duas direções: uma linha, «TRS_MALHA: aviso: CA-50 com Ø5 mm; a barra CA-50 começa em Ø6,3 mm (NBR 7480, 4.1)».
  Com CA-60 de Ø12,5 e Ø16 nas direções, duas linhas, nesta ordem. Com CA-60 de Ø5 e Ø10, nenhuma. Os avisos não entram na
  mensagem de `TRS_MALHAEDITAR`.
- Traspasse calculado (Parte 2B, `traspasse_plano.rs`): o campo `traspasse` de cada direção vazio calcula pela bitola e
  pelo fck da janela (`fck`, 25 sem o campo; a janela nova lembra só o fck da malha de maior `ordem` do desenho); `0` não
  emenda; número digitado vale. A mensagem final vem seguida de `TRS_MALHA: traspasse calculado com fck 25 MPa: Ø10 68 a 97 cm`
  (uma linha, só com as direções calculadas que emendam; `Ø10 68 cm` quando é uma bitola de um valor), depois, por direção
  com aviso, `TRS_MALHA: aviso na direção 1: traspasse de 60 cm; o calculado para a barra na tensão máxima é 76 cm (NBR 6118,
  9.5.2.2)`, e as cópias. A barra longa avisa só com `0` em bitola que emenda: `14 barra(s) com mais de 12 m: com traspasse 0
  elas não emendam; deixe o campo vazio para o programa calcular`. Ø40 com mais de 12 m não emenda, e o aviso de bitola é
  por direção. Vista vertical, idem. Na edição (`TRS_MALHAEDITAR`), malha guardada sem o campo `fck` abre com 25 e com os
  traspasses que não são número como `0`, porque o vazio antigo queria dizer não emendar.
- `TRS_CONJUNTOAPAGAR` e `TRS_CONJUNTOSINCRONIZAR` seguem por conjunto, sem mudança.
- Roteiro no CAD: `scripts/plugin_armaduras.py`, casos A15 a A17.

## Armar peça (`TRS_ARMAR`, `TRS_ARMARAPAGAR`, Partes 6C1, 6C2 e 6C3)
- `TRS_ARMAR`: clique numa peça BIM do TRSul (pilar, viga retangular, laje, sapata ou muro), ou numa aresta do concreto
  do Revit desenhada por `TRS_CONCRETO3D` (seção «Peça do Revit»). Clique numa barra de uma armação vale como clique na
  peça dela (a armação se acha pelo id do conjunto; a de peça do Revit se acha pela origem e pela geometria). Com peças já selecionadas não há clique: `TRS_ARMAR`
  vai direto para a janela delas (uma ou várias; ver «Várias peças»). Abre a janela «TRSul: armar pilar P1» (ou «rearmar»,
  se a peça já tem armação de peça do próprio tipo), com os padrões: (a) os campos da armação que a própria peça já tem, se
  ela é do tipo atual da peça; (b) senão, os da última armação do mesmo tipo; (c) senão, a tabela padrão desta parte. Enter executa: a armação sai da biblioteca
  `aco_lista::peca::armar_prisma`, troca os conjuntos da peça no registro (`trocar_grupo`), grava a linha da peça e
  lança as barras no desenho, tudo num grupo de desfazer «TRSul: armar peça». Botão «Armar peça» no grupo Armaduras.
  Comandos internos: `TRS_ARMAR_JANELA` e `TRS_ARMAR_EXECUTAR` (não são de digitação); da peça do Revit,
  `TRS_ARMAR_REVIT_RECEITA` e `TRS_ARMAR_REVIT_EXECUTAR`.
- `TRS_ARMARAPAGAR`: apaga a armação de peça escolhida (barras, conjuntos e a linha da peça). Com seleção, apaga direto
  (a armação de cada peça selecionada e a armação inteira de cada barra selecionada); sem seleção, pede as peças e as
  barras. O sólido da peça nunca é apagado. Botão
  «Apagar armação». Interno: `TRS_ARMARAPAGAR_EXECUTAR`. Seleção sem armação de peça nem barra de armação dá erro e nada muda.
- Tipos armáveis: pilar e viga retangulares (6C1), laje maciça, sapata isolada e muro de arrimo (6C2, seção própria
  abaixo). Pilar circular, viga T e bueiro celular dão `TRS_ARMAR: <tipo> ainda não tem armação padrão`.
- XRecord `ARMADURA_PECAS` (dicionário `TRSUL_CIVIL`), esquema `1`: uma linha por armação, no formato
  `A|id|origem|tipo|campos|primeiro-ultimo`.
  - `id`: número da armação no desenho (maior id, contando as linhas ilegíveis cujo id se lê e os números que as pranchas de peça citam, mais um).
  - `origem`: `B:<id da peça BIM>` (carimbo `TRSBIM`) ou `I:<texto>` (peça do IFC do Revit). Divide no primeiro `:`, então
    o id BIM pode ter `:`. `I:` só é lido, guardado e regravado nesta parte.
  - `tipo`: `pilar`, `viga`, `laje`, `sapata`, `muro` ou `parede`. Os cinco primeiros são armados pelo comando; a parede é
    lida e regravada. Armação guardada de outro tipo, com o mesmo id da peça, não é padrão nem «rearmar»: a peça abre como
    nova (padrões do tipo atual), e ao gravar a linha antiga sai e a nova fica com o mesmo `id` de linha e o tipo novo.
    A mensagem diz «armada» (não «rearmada») e acrescenta `TRS_ARMAR: saiu a armação antiga de viga X1: 39 barra(s)`.
  - `campos`: os da janela, no mesmo formato de `ARMADURA_CONJUNTOS_JANELA`, separados por `;`.
  - `primeiro-ultimo`: faixa contígua dos ids dos conjuntos da armação (`ultimo < primeiro` é linha ilegível).
  - Linha ilegível e entrada que não é texto são preservadas como estão na gravação. Cabeçalho ilegível conta 1 em
    `ilegiveis`; não para a exportação IFC (como nos outros registros).
- Id da peça na linha: até 60 caracteres, sem `|`, `;` nem `=`; caso contrário `TRS_ARMAR: o id da peça «…» não pode ter
  |, ; ou = nem passar de 60 caracteres; recrie a peça com outro id`.
- Campos do pilar (`campos_do_pilar`): `aco`, `cobrimento` (cm, padrão 3), `long_bitola` (padrão Ø12,5 mm), `long_n`
  (barras em cada face perpendicular à profundidade, inclui os cantos; padrão 2), `inter_n` (barras intermediárias por
  lado, a pele; padrão 0), `estribo_aco`, `estribo_bitola` (padrão Ø6,3 mm), `estribo_esp` (cm, padrão 15), zonas adensadas
  `zona_ini_comp`/`zona_ini_esp` (pé) e `zona_fim_comp`/`zona_fim_esp` (topo) (comprimento 0 = sem zona; o espaçamento
  só é lido se o comprimento for maior que zero), `espera` (cm acima do topo; 0 = sem). A espera é medida do topo do
  pilar: com espera 40, a barra sai 40 cm acima do topo; com espera 0, ela para o cobrimento abaixo do topo.
  `brita` (Parte 1B): dimensão máxima da brita, em mm, com o rótulo «Brita: dimensão máxima (mm)»; padrão 19. Armação guardada
  sem o campo vale 19. Zero ou negativo dá `TRS_ARMAR: Brita: dimensão máxima (mm): o valor tem de ser maior que zero`; texto que
  não é número dá `…: número inválido`.
- Campos da viga (`campos_da_viga`): `aco`, `cobrimento`, `estribo_aco`, `estribo_bitola`, `estribo_esp`, zonas de estribo
  (`zona_ini_*`, `zona_fim_*`), e por fileira (`inf_*` e `sup_*`): `inf_n`/`sup_n` (número de barras; padrão 3 e 2; 0 = sem
  fileira), `inf_bitola`/`sup_bitola` (padrão Ø12,5 e Ø10 mm), `inf_ponta`/`sup_ponta` (pontas: reta ou em U) e
  `inf_perna`/`sup_perna` (perna da dobra em cm, lida só se a ponta é em U; padrão 20). `pele_n` (barras por lado, padrão 0),
  `pele_bitola` (padrão Ø8 mm); a pele pede as duas fileiras (inferior e superior), senão `TRS_ARMAR: a pele pede as
  fileiras inferior e superior`. `brita`, como no pilar (padrão 19 mm; armação guardada sem o campo vale 19).
- Geometria: a seção do pilar fica em `a` = largura e `b` = profundidade, com a rotação do pilar, e L = +Z. A viga vai de
  `inicio` a `fim`; `a` é horizontal e perpendicular ao eixo, `b` é `u × a` (para cima numa viga horizontal). Viga vertical:
  `a = [1, 0, 0]`. Eixo de comprimento nulo dá erro.
- Cobrimento sugerido (Parte 1B): o pilar novo sobre uma sapata sugere 4,5 cm (cobrimento de junto da fundação), ou o
  lembrado da última armação de pilar, se é maior; se a sapata já está armada com arranque, vale o `p_cobrimento` guardado
  dela. O pilar já armado abre com o dele. Sem sapata embaixo, vale o lembrado, ou o padrão 3. No lote de peças, o valor da janela é o maior entre os sugeridos (ver «Várias peças»).
- Avisos de detalhamento (Parte 1B, `armar_avisos`): depois da mensagem de armação, cada item fora do limite da norma sai numa
  linha `TRS_ARMAR: aviso no|na <tipo> <id>: <texto>` (com o valor medido, o limite e a referência), e, só quando há aviso, a
  última linha é `TRS_ARMAR: os avisos não substituem o dimensionamento`. Os avisos não impedem a armação e não mudam o
  desenho. Lista dos textos: guia rápido, «Avisos de detalhamento».
- Dica do pilar estreito (Parte 1B): quando a seção não comporta o estribo com esse cobrimento e essa bitola, ou as barras
  não cabem nela, a recusa do pilar termina em `; se o pilar é estreito, diminua o cobrimento`. Só o pilar recebe essa dica; a viga não.
- Mensagens (sucesso): `TRS_ARMAR: pilar P1 armado: 3 conjunto(s), 25 barra(s), <faixas>` (ou `rearmado`; a viga sai
  `armada`/`rearmada`); `TRS_ARMARAPAGAR: 1 armação(ões) apagada(s), 3 conjunto(s), 25 barra(s)`. Se barras de cópias da
  peça saíram junto, a mensagem acrescenta `N barra(s) a mais saíram junto (cópia das barras da armação?)`.
- Falha na gravação: a mensagem termina com `desfaça (undo) para voltar ao estado anterior` quando algo mudou no desenho
  de fato; quando nada mudou, termina com `nada mudou`.
- Linha ilegível da própria peça: se a armação guardada de uma peça não se lê e ainda tem conjuntos no registro,
  `TRS_ARMAR` recusa antes da janela e antes de gravar: `TRS_ARMAR: a armação guardada da peça P1 não se lê; apague as
  barras dela com TRS_CONJUNTOAPAGAR e arme de novo`. Linha ilegível que não tem mais conjunto não impede o armar.
- Linha nova com mais de 60 000 unidades UTF-16 é recusada antes de gravar: `TRS_ARMAR: os campos da janela são longos
  demais para guardar no desenho`, sem nada gravado.
- Limites conhecidos:
  - Peça movida com `MOVE` não é vista: a armação sai no lugar dos parâmetros da peça (o `base` do sólido).
  - Mudar o tamanho da peça não rearma sozinho: rode `TRS_ARMAR` de novo na peça.
  - Peça apagada deixa a armação no desenho: apague com `TRS_ARMARAPAGAR`, selecionando as barras da armação.
  - Com qualquer cópia de peça BIM no desenho (COPY leva o carimbo `TRSBIM`), `TRS_ARMAR` recusa todas as peças até a
    cópia sair.
  - `TRS_ARMARAPAGAR` numa cópia do sólido apaga a armação da peça original, sem avisar pelo nome dela.
  - Uma barra selecionada apaga a armação inteira (não só a barra).
  - O pilar não tem barra em U (a mesma barra nas duas faces B- e B+).
  - Peça curta (comprimento menor que 2 × cobrimento + 50 cm) é recusada: `TRS_ARMAR: peça curta demais para a armação
    padrão (menos de 50 cm livres); lance as barras com TRS_BARRA`.
  - Conjunto de armação de peça não se edita com `TRS_CONJUNTOEDITAR` (a mensagem manda usar `TRS_ARMAR` na peça);
    `TRS_CONJUNTOAPAGAR` segue por conjunto; apagar um conjunto de armação deixa a linha da peça sem esse conjunto, e a
    linha sem conjunto nenhum vale como peça não armada.
  - No IFC, todo conjunto da armação leva o nome da peça (o id BIM; na peça do Revit, o nome do Revit guardado em
    `_nome`, ou o texto da origem se não há), o que é o que o campo «Peça de concreto no IFC» faria.
- Roteiro no CAD (`scripts/plugin_armaduras.py`, casos A28 a A34, Parte 6E2; A33 é da Parte 1B; A34 é da Parte 2B, o traspasse
  calculado, digitado e com o fck da janela, na laje e na malha; A16 (c) confere a linha do aviso de traspasse): pilar P1 armado e rearmado, com a caixa de
  3 cm, o topo, o undo e `TRS_ARMARAPAGAR` (A28); salvar, reabrir e rearmar com long_n 3 e estribo_esp 12 (A29); viga V1,
  laje L1 e muro M1 com a caixa do cobrimento, `TRS_LISTAFERROS` e o IFC pelo nome (A30); sapata S1 com arranque do
  pilar P1, com a janela, o aviso e as duas peças independentes (A31); recusas: clique numa linha, pilar circular,
  `TRS_CONJUNTOEDITAR` numa barra de armação, e salvar, reabrir e desfazer sem nada feito (A32); A33 (Parte 1B): pilar P1
  com estribo a cada 23,4 cm e aviso de estribo, rearmado com brita 38 (aviso de brita) e com brita 0 (recusa sem mexer no
  desenho), e a sapata S2 de 0,90 com pontas dobradas recusada e com pontas retas aceita (aviso da malha). Rodar à mão:
  `python3 -I scripts/plugin_armaduras.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so>`.
- Roteiro no CAD, casos A50 a A54 (Parte 6D2b r2): IFC gerado em UTM com pilar, viga, parede com janela e laje em L, com a conta de linhas do 3D (S = 54, V = 12), undo e rerun (A50); pilar e viga pela aresta; na viga, «Receita» trocada para parede abre a janela da parede sem gravar, e rearmar de volta a viga tira a armação de parede (A51); parede com janela sem barra no vão (A52); salvar, reabrir, rearmar pela barra, IFC renumerado (o número novo fica na linha), pilar aumentado e renumerado sem dobrar o aço, e exportação (A53); IFC do cliente só com `TR_GABARITO_SFQ_IFC`, com tempos e nenhuma barra dentro do vão da placa (A54). Rodar com `SCRIPTCOMMANDS=1 python3 -I scripts/plugin_armaduras.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> --casos A50,A51,A52,A53,A54`.

### Laje, sapata e muro (`TRS_ARMAR`, Parte 6C2)
As três peças usam a biblioteca `aco_lista::peca_malha` (`armar_laje`, `armar_sapata`, `armar_muro`), sem mudança nela.
Os testes conferem a folga das barras ao sólido do desenho (oráculo que não usa a pose do código: distância ao triângulo
mais próximo de `gerar_malha`, com sinal pela paridade de cortes de um raio torto) e as faixas medidas abaixo.

- Laje (`LajeMacica`): âncora no 1º vértice do contorno; o contorno vai em cm relativo à âncora (não perde precisão em UTM).
  O plano do contorno é a face de BAIXO (`cota_topo − espessura`). A direção 1 corre ao longo de X com ângulo 0 (medido
  na L1: 28 barras nessa direção, 34 na 2). A laje BIM não tem abertura: a biblioteca recebe o contorno sem furos.
  Campos: `aco` (CA-50); `cobrimento` (3 cm); `angulo` (ângulo da direção 1 em relação a X, em graus; 0); `inf` e `sup`
  (malha em cada face, Sim); `inf_bitola1`/`inf_esp1` e `inf_bitola2`/`inf_esp2`, e as mesmas com `sup_` (Ø10 e 15 cm);
  `dobra` (Retas, ou «Dobradas a 90° para dentro»); `fck` (o da peça) e `traspasse` (vazio = calcular; 0 = não emendar). Face desligada não valida os
  campos dela; as duas desligadas dão `TRS_ARMAR: ligue ao menos uma face da laje`. Emendas alternadas. Com `dobra`
  ligada, só a falha da dobra (formato) ganha a dica «; com a laje fina, use pontas retas ou bitola menor» (traspasse
  grande demais ou contorno que se cruza não ganham).
  Contorno de laje com dois vértices a menos de 0,1 mm é recusado com «o contorno cruza ou encosta em si mesmo», embora o
  BIM o aceite; hoje `TRS_LAJE` só cria retângulos, então é raro.
  - Avisos da laje (Parte 1B): o passo das barras principais de cada face não pode passar do limite: 15 Ø para Ø de 20 mm
    ou mais; para Ø menor, o menor entre 20 cm e 2 vezes a espessura da laje. Exemplo medido: laje de 5 × 4 m, 15 cm, com
    `inf_esp1` 25 e `inf_esp2` 30 cm: «aviso na laje L1: barras principais a cada 24,6 cm; o máximo é 20 cm (NBR 6118, 20.1)».
    Basta uma direção cumprir esse limite: ela é a principal, e a outra (secundária) só avisa acima de 33 cm. Direção com uma
    linha só de barra não tem passo a conferir. A barra não pode passar de 1/8 da espessura.
- Sapata (`SapataIsolada`): origem no centro da base. A direção 1 da malha corre ao longo de X e a 2 ao longo de Y
  (medido na S1). Campos: `aco` (CA-50); `cobrimento` (5 cm); `m_bitola1`/`m_esp1` (direção 1, barras ao longo de X) e
  `m_bitola2`/`m_esp2` (direção 2, ao longo de Y) (Ø12,5 e 15 cm); `m_dobra` (Retas, ou «Dobradas a 90° para cima»; padrão a dobrada, Parte 1B);
  `arranque` (Não ou Sim); o pilar do arranque: `p_largura`, `p_profundidade`, `p_cobrimento` (4,5 de padrão, Parte 1B; ver abaixo), `p_bitola` (Ø12,5),
  `p_n` (2), `p_inter` (0), `p_estribo_aco`, `p_estribo_bitola` (Ø6,3), `p_estribos` (2); `pe` (30 cm) e `espera` (60 cm
  acima do topo). Sem traspasse nas malhas da sapata.
  - Pilar sobre a sapata (`pilar_sobre`): o pilar retangular do projeto cuja base está na cota do topo da sapata
    (`centro_base.z + altura_base + altura_pescoco`, com `tol::igual_comprimento`) e cujo centro da base cai dentro do
    retângulo do topo, com `tol::COMPRIMENTO` de folga (a borda exata conta; logo fora, não). Pilar circular, ou com a base
    fora dessa cota, não conta como pilar sobre a sapata: é como não ter pilar.
  - Padrões da janela, só na sapata ainda não armada (a armada mostra os campos guardados, sem puxar nada): os campos da
    última sapata armada valem, menos `arranque`, `p_largura` e `p_profundidade`, que partem sempre de «Não» e do topo
    desta sapata (`topo_x`, `topo_y`, em cm). Depois entra o que há em cima: com um pilar, `arranque = Sim` com as medidas
    dele e, se ele está armado, as barras dele (`p_cobrimento`, `p_bitola`, `p_n`, `p_inter`, `p_estribo_aco`,
    `p_estribo_bitola`); sem pilar, `arranque = Não`. Com mais de um pilar, `arranque = Não` e aviso. A janela avisa:
    «TRS_ARMAR: arranque preenchido com as barras do pilar P1», ou «TRS_ARMAR: arranque com as medidas do pilar P1, que
    ainda não tem armação; confira as barras», ou «TRS_ARMAR: há mais de um pilar sobre a sapata S1; o arranque padrão
    serve a um pilar só».
  - Na execução, o centro do arranque é o da base do pilar em relação ao centro da sapata (cm), e o ângulo é o do pilar.
    Um desvio de centro menor que `tol::COMPRIMENTO` (0,1 mm, em UTM) vale zero, e uma medida do pilar que passa do topo
    por menos de 0,01 cm vale a do topo (ruído de arredondamento da janela). O centro do pilar que passa da borda do topo por menos de 0,01 cm é
    encostado para dentro (ruído de até 4e-8 cm em UTM); com o pilar mais perto de 90° que de 0°, a largura dele é
    comparada com o topo do outro eixo. Com arranque «Sim» e mais de um pilar sobre a
    sapata, a conta recusa: «TRS_ARMAR: há mais de um pilar sobre a sapata; arme com arranque = Não ou deixe um pilar só».
    Sem pilar, o centro é a origem e o ângulo é zero.
  - Avisos depois de gravar uma sapata (uma linha a mais por aviso, depois da mensagem final; a armação sai do mesmo
    jeito). Com `arranque = Sim`: sem pilar retangular com a base no topo da sapata na hora da execução, «TRS_ARMAR: não
    há pilar retangular com a base no topo da sapata S1; o arranque ficou no centro dela, sem giro»; com um pilar de outra
    seção que a digitada (`p_largura`/`p_profundidade`, comparadas em cm com 0,01 cm de folga), «TRS_ARMAR: a seção do
    arranque (30 × 40 cm) não é a do pilar P1 (50 × 50 cm); confira»; e, se o pilar está armado como pilar, um dos seis
    campos do arranque (`p_cobrimento`, `p_bitola`, `p_n`, `p_inter`, `p_estribo_aco`, `p_estribo_bitola`) que não é o do
    pilar: «TRS_ARMAR: as barras do arranque não são as do pilar P1; confira». Seção antes de barras. Índice compara por
    igualdade; texto que é número compara como número (vírgula ou ponto, folga `tol::HV`: «3» e «3,0» são iguais); texto
    que não é número compara pelo texto aparado; campo ausente num dos lados difere. Com `arranque = Não`, só se a sapata
    já estava armada (rearmar) e há um pilar em cima: «TRS_ARMAR: há o pilar P1 sobre a sapata S1, e ela está sem
    arranque». A 1ª armação com «Não» não avisa. Mais de um pilar, e peça que não é sapata, não têm aviso. Ao rearmar, a
    sapata já armada não puxa o pilar de novo: valem os campos guardados, e a diferença para as barras do pilar aparece
    no aviso de barras.
  - O aço das barras do arranque é o da sapata (`aco`), não o do pilar: pilar em CA-60 dá arranque em CA-50, se a sapata é
    CA-50. Só os campos listados acima vêm do pilar.
  - Cobrimento do arranque e dicas (Parte 1B): `p_cobrimento` sugere 4,5 cm (cobrimento de junto da fundação), ou o maior
    valor lembrado: `cobrimento_no_solo` devolve o texto lembrado, como está, se é número maior que 4,5; senão, `4,5`. Sem
    lembrança, `4,5`. A sapata armada mostra o que guardou. Avisos novos da sapata (uma linha cada, depois da mensagem):
    «aviso na sapata S1: cobrimento de 3 cm no pilar junto da fundação; o mínimo é 4,5 cm (NBR 6118, Tabela 7.2, nota d)»,
    e, com pontas retas, «aviso na sapata S1: malha com pontas retas; use as pontas dobradas para cima (NBR 6118, 22.6.4.1.1)».
    Recusa com pontas dobradas: se as pontas retas passam, a mensagem ganha «; com as pontas da malha retas a sapata aceita
    estas barras: use pontas retas, ou diminua o pé ou a bitola da malha»; se o que falha é o estribo do pilar no arranque,
    ganha «; diminua o cobrimento do pilar ou a bitola do estribo». Bloco baixo ou estreito: «armadura de área: a espessura
    não comporta as duas camadas de barras» (sem dica, se nem as pontas retas passam).
  - Campos do pilar com arranque «Não» não são validados.
- Muro (`MuroArrimo`): o eixo vai do início ao fim; a origem da peça é o fundo da sapata, no meio da largura. Face
  esquerda (`esq`) = lado esquerdo de quem olha do início para o fim; direita (`dir`) = o outro. Campos: `aco` (CA-50);
  `cobrimento` (4 cm); por face, `esq`/`dir` (Sim), `*_v_bitola`/`*_v_esp` (verticais, Ø12,5 e 15 cm) e
  `*_h_bitola`/`*_h_esp` (horizontais, Ø10 e 20 cm); `pe` (pé das verticais dentro da sapata, 30 cm); `ss` e `si`
  (malha superior e inferior da sapata, Sim), com `*_t_*` (transversais, Ø12,5 e 15 cm; correm na direção 1, perpendiculares
  à parede) e `*_l_*` (longitudinais, Ø10 e 20 cm); `fck` (o da peça) e `traspasse` (vazio = calcular; 0 = não emendar). Sem face, `TRS_ARMAR: ligue
  ao menos uma face da parede`. Topo mais grosso que a base é recusado antes da biblioteca: `TRS_ARMAR: muro com o topo
  mais grosso que a base não tem armação padrão`. Base mais larga que a sapata do muro também é recusada antes da
  biblioteca: `TRS_ARMAR: a base da parede é mais larga que a sapata do muro`.
  - Espessura da sapata: a biblioteca confere a espessura da parede (`min(et, eb)·cos α` contra o cobrimento e as camadas),
    mas a espessura da sapata só entra pelo pé da vertical: o pé tem de ficar abaixo da malha superior da sapata. No teste
    M4 (cobrimento 4 cm, Ø12,5 e Ø10 nas malhas, pé a 7,5 cm), o limite da malha superior é espessura − 4 − 2,25 cm: a
    sapata de 0,12 m recusa (7,5 > 5,75 cm) com «TRS_ARMAR: as barras não cabem na peça: confira cobrimento, bitolas, pé,
    espera e a altura da sapata»; a de 0,15 m (limite 8,75 cm) é aceita.
  - Topo do eixo da vertical: a vertical acompanha a face inclinada, e o canto da ponta fica a `c` do coroamento. Por
    isso o topo do EIXO da vertical fica `(Øv/2)·tan α` abaixo de `c` (no M1, espessura 0,40 → 0,25 em 3 m, tan α = 0,025,
    Ø12,5: 0,00625 × 0,025 = 0,00015625 m). M1: topo do eixo em 3,359843798805 m (3,36 − 0,00015625 = 3,35984375).
    Malha inferior da sapata no M1: z mínimo 0,04625 m (faixa 0,045 a 0,0463).
  - Pé das verticais (`pe`): o ponto mais afastado do eixo do muro, no pé, cresce com `pe` cm a cm (teste M8, muro M1:
    com 20 cm, 0,355921096313 m; com 30 cm, 0,455921096313 m; diferença de 0,10 m).
  - Avisos do muro (Parte 1B): o passo das principais passa de 20 cm, ou do limite pela espessura menor da parede (base e
    topo: 2 vezes essa espessura), e a barra passa de um oitavo da espessura menor. Medidos: muro de 15 m com `esq_v_esp` 25,
    `dir_h_esp` 40 e `si_t_esp` 30: «barras principais a cada 29,8 cm; o máximo é 20 cm» e «barras secundárias a cada 35,9 cm;
    o máximo é 33 cm»; topo de 8 cm com base de 40 cm: «barras principais a cada 17,8 cm; o máximo é 16 cm» (2 × 8 cm) e
    «o máximo é Ø10 mm, 1/8 da espessura» (8 cm). As malhas da
    sapata do muro são conferidas do mesmo jeito, pela espessura da sapata, com as transversais como principais; as pontas
    delas não são conferidas (o aviso das pontas é só da sapata isolada).
- Mensagens das três peças: sucesso no formato `TRS_ARMAR: laje L1 armada: 4 conjunto(s), N barra(s), <faixas>` (sapata
  «armada», muro «armado»; «rearmada»/«rearmado» se já tinha armação). Erros da biblioteca saem em português com o prefixo
  `TRS_ARMAR: `, e nada é gravado: valor inválido; espessura que não comporta as camadas com esse cobrimento; dobra que não
  cabe na espessura; pilar que não cabe no topo da sapata; pé que sai da sapata; seção do pilar pequena demais para o
  estribo; mais de 10 000 barras num conjunto; barras que não cabem na peça (na sapata com arranque, a mensagem manda
  conferir a seção do pilar, o cobrimento, as bitolas, o pé, a espera e a altura da sapata); armadura de área; dobra
  impossível. A malha pode entrar até 0,1 mm (1e-4 m) no cobrimento: é o arredondamento da biblioteca, documentado em
  `aco_lista.md`; o critério de 1e-6 m vale para as verticais e os arranques (com o pilar girado junto à borda vale o item (h) de
  `aco_lista.md`), não para as barras de malha.
- Limites herdados da biblioteca: laje BIM sem aberturas; pilar de divisa (sem espaço para o arranque) não tem arranque
  padrão; a haste do muro atravessa a malha superior; barra fora da malha não é dividida acima de 12 m (na laje de 15 m
  com traspasse 0, a barra tem 14,94 m; com o traspasse vazio ou digitado, a divisão sai em barras de 12 m).
- Peça prismática curta (pilar e viga): o limite de 50 cm livres usa a folga `tol::HV` (1e-6 cm), e não a de
  arredondamento de corte, para que uma viga de 50 cm exatos em UTM seja aceita.

### Traspasse calculado (`traspasse_plano.rs`, normas, Parte 2B)
- Três estados por direção: vazio (calcular pela bitola e pelo fck), `0` (não emendar) e número (digitado; negativo é
  recusado). `traspasse_de` lê o campo; `fck_de` lê o `fck` da janela, entre 15 e 90 MPa; sem a chave
  no mapa (desenho antigo), 25.
- Duas passadas, só com emendas alternadas: a 1ª usa o coeficiente α = 1,8 (até metade das barras emendadas na mesma seção;
  68 cm no CA-50 Ø10 com fck 25 e boa aderência); a direção calculada que ficou com mais da metade passa a α = 2,0 (76 cm) e a
  peça é armada de novo, uma vez só. Emendas todas na mesma seção: uma passada, com α = 2,0. O digitado não pede 2ª passada.
- Aderência (9.3.1), com o topo das barras a um cobrimento do topo da peça. Peça com menos de 60 cm: boa se esse topo está a até
  30 cm do fundo; de 60 cm em diante, má. Que face é a de cima, e que altura vale:
  - laje BIM: a oposta, com a espessura; a de baixo é sempre boa;
  - laje deitada do Revit: a oposta se o eixo da placa aponta para cima, a do contorno se aponta para baixo; espessura;
  - muro: a malha superior da sapata, com a espessura da sapata; as horizontais, com a altura da parede, sem a sapata;
  - parede do Revit: as horizontais, com a altura da parede;
  - placa em pé e `TRS_MALHA` vertical: cada direção por si; com mais de 45° da horizontal é boa, senão vale a altura do contorno
    em Z;
  - `TRS_MALHA` em planta: a oposta se a peça sobe, a do contorno se desce; a direção tem um traspasse só, o da pior face usada.
- Recusa: um calculado que a biblioteca não consegue emendar em barra de 12 m é recusado com
  `TRS_ARMAR: o traspasse calculado da barra de Ø32 mm é 310 cm e não cabe em barras de 12 m: use bitola menor, ou digite o
  traspasse (0 = não emendar)`, e nada é gravado. O digitado que dá erro sai com a mensagem da biblioteca.
- Barra acima de Ø32 não emenda por traspasse (NBR 6118): com mais de 12 m, ela fica inteira e o aviso diz `barra de Ø40 mm com
  mais de 12 m ficou inteira`. Nas malhas, o mesmo, por direção.
- Desenho antigo: a peça guardada sem o campo `fck` abre com o fck dela (peça do Revit: 25) e mantém o `traspasse` guardado; a
  peça nova abre com o traspasse vazio, ou com 0 se a última do tipo tinha 0 (nunca com o número de outra peça). Lote: o `fck` sugerido é o menor das peças e vale para todas, com a linha
  «As peças têm fck de 25 a 30 MPa: o sugerido é o menor e vale para todas.» quando diferem.
- Exemplos: laje 15 × 4 × 0,40 m, fck 25, Ø10 c/15: `TRS_ARMAR: traspasse calculado com fck 25 MPa: Ø10 68 a 97 cm`;
  com 60 digitado, `TRS_ARMAR: aviso na laje L1: traspasse de 60 cm; o calculado para a barra na tensão máxima é 97 cm
  (NBR 6118, 9.5.2.2)` e a frase final.

### Várias peças (`TRS_ARMAR`, Parte 6C3)
- Como selecionar: com peças já selecionadas, `TRS_ARMAR` vai direto para elas. Sem seleção, `TRS_ARMAR` pede a peça; o
  Enter (em vez de clicar) abre a seleção (`TRS_ARMAR_SELECIONAR`): selecione as peças do mesmo tipo (ou barras das
  armações delas) e tecle Enter. Enter sem nada selecionado dá `TRS_ARMAR: nada selecionado`.
- Uma peça só: com ela pré-selecionada não há clique, e abre direto a janela «TRSul: armar pilar P1», como a de várias. Sem
  pré-seleção, segue o caminho de sempre (clique, janela, gravação). Pelo Enter, uma peça só também abre direto. Depois de
  armar uma peça pré-selecionada, a seleção sai, e o próximo `TRS_ARMAR` pede o clique de novo (não reabre a mesma peça);
  pelo Enter, a seleção não é tocada.
- Sólido manda sobre barra: se a seleção tem algum sólido BIM, só os sólidos contam e as barras pegas junto são ignoradas
  em silêncio. Sem sólido, cada barra de armação vale como a peça dela. Ids repetidos contam uma vez; outros objetos
  são ignorados.
- Seleção sem peça de concreto do TRSul: com `TRS_ARMAR` pré-selecionado, avisa e segue para o clique; no Enter da
  seleção, dá erro. Peça do Revit na seleção (arestas do 3D ou barras `I:`): um sólido só abre a janela dele; mais de um
  dá `TRS_ARMAR: peça do Revit é armada uma por vez; selecione ou clique uma só`. Junto de peças BIM (barras ou
  armações BIM, sem sólido BIM na seleção), as do Revit ficam de fora com o motivo «é peça do Revit; arme uma por vez».
- Tipos misturados: nada muda e não abre janela. Ex.: `TRS_ARMAR: a seleção mistura tipos (3 pilares, 2 sapatas);
  selecione peças de um tipo só`.
- Quem não serve vai para a lista de «não armadas», com o motivo, sem parar as outras: não está no projeto BIM; id
  inválido; tipo sem armação padrão (pilar circular, viga T, bueiro); armação guardada ilegível, que sai numa linha só, sem o
  id: «a armação guardada não se lê; apague as barras com TRS_CONJUNTOAPAGAR e arme de novo»; peça do IFC.
- Janela única, «TRSul: armar 8 pilares» (ou «armar 1 pilar»). Tem os campos de `TRS_ARMAR` do tipo e, no alto, «Peças:
  P1, P2, P3.» (até 12 nomes; depois «P1, …, P12 e mais N»), «2 já têm armação, que será trocada: P1, P3.» e «Ficam de
  fora: X1, X2.». Padrões: (a) a armação do mesmo tipo entre as selecionadas com o maior `ultimo`; (b) senão, a última
  do tipo no desenho; (c) senão, a tabela.
- Sapata: a janela põe o arranque «Sim» se alguma sapata tem pilar em cima, e a seção do arranque é a menor do topo entre
  elas. Na gravação, cada sapata com arranque «Sim» usa a seção do pilar em cima dela e, se esse pilar tem armação, as
  barras dele. Sem pilar: os campos digitados, com aviso (`sem pilar retangular com a base no topo, o arranque ficou no
  centro, sem giro: S2`). Pilar sem armação: a seção dele e as barras digitadas, com aviso (`pilar em cima ainda sem
  armação, arranque com as barras digitadas (confira): S3`). Sapata já armada como sapata, com arranque «Não» e um pilar em
  cima, fica sem arranque, com aviso (`há pilar em cima e a sapata está sem arranque: S1`): é a mesma regra do aviso de uma
  peça só (`avisos_do_arranque`).
- Sapata com mais de um pilar em cima: ao abrir, aviso «TRS_ARMAR: há mais de um pilar em cima; o arranque padrão serve a um
  pilar só: S1, S2». Com arranque «Sim», a conta recusa e essas sapatas ficam de fora (arme com arranque «Não» ou deixe um
  pilar só); com «Não», armam sem arranque.
- Sapatas já todas armadas como sapata (a seleção inteira): a janela abre com os campos guardados da armação de maior `ultimo`
  (arranque e seção inclusos), como no clique, e não recalcula pelos pilares. Se alguma ainda não tem armação de sapata, vale a
  regra de cima.
- Gravação tudo ou nada, num só grupo de desfazer «TRSul: armar várias peças», com uma só troca do registro (`trocar_grupo`):
  os números N antigos ficam livres e são reaproveitados, e os ids de linha seguem os da armação anterior (ou são novos).
  Peça que não cabe na receita fica de fora e a armação que ela tinha continua como está. Se nenhuma cabe, sai um erro
  com a lista de fora e «; nada mudou», sem grupo de desfazer.
- Mensagens, nesta ordem: o resumo (`TRS_ARMAR: 7 pilares armados: 21 conjunto(s), 175 barra(s), N1 a N3`, com «(2 já
  tinham armação, que foi trocada)» quando há rearme); as barras de cópias a mais, se houver; uma linha por motivo das
  não armadas, com todos os nomes (`TRS_ARMAR: 2 não armadas (P5, P7): <motivo>`); se algo ficou de fora e há sólido
  para selecionar, `TRS_ARMAR: as não armadas ficaram selecionadas; rode TRS_ARMAR para armá-las com outros valores`; se
  nenhuma delas entrou na conta (só motivo fixo: circular, fora do projeto, mudou de tipo ou armação ilegível, que outros valores não resolvem), sai só
  `TRS_ARMAR: as não armadas ficaram selecionadas`; e os avisos das sapatas. Com todas armadas, a seleção sai (vazia).
- Limites: o pedido da seleção e o da janela valem 10 s, como os outros comandos de pedido (depois disso, a mensagem manda
  rodar `TRS_ARMAR` de novo). Os passos internos são `TRS_ARMAR_SELECIONAR`, `TRS_ARMAR_VARIAS` e
  `TRS_ARMAR_VARIAS_EXECUTAR`: não entram na lista de digitação nem na faixa. Desfaça (undo) uma vez para voltar tudo
  de uma armação em várias peças.

- Contas da peça do IFC (`armar_ifc.rs`, Parte 6D2a, funções puras, sem `HostApi`; ligadas ao comando em `armar_revit.rs`,
  Parte 6D2b): dado um sólido do concreto
  guardado (`ARMADURA_CONCRETO`), reconhece o prisma (`aco_lista::forma`), escolhe as receitas (caixa sem vão: pilar,
  viga, parede e laje; com vão, ou prisma que não é caixa: só a laje) e monta o mesmo pedido de armação que o `TRS_ARMAR`
  usaria para a peça do IFC. Lado da placa pela normal (`|n_z| ≥ cos 45°` é deitada; senão o eixo dominante); face e
  ângulo saem com o sinal da normal. Também guarda a assinatura da peça (caixa envolvente, área e centro da superfície,
  área e centro da placa com os vãos) para dizer se duas peças são a mesma. A ligação ao comando está na seção «Peça do
  Revit».

- Cobrimento do lote (Parte 1B): para cada pilar, o cobrimento sugerido é o de junto da fundação se ele é novo e tem sapata
  embaixo (ou o `p_cobrimento` guardado da sapata, se ela está armada com arranque); senão, o lembrado. Vale o MAIOR número
  (texto que não é número não entra). A linha do lote só recebe esse valor quando há ao menos um pilar novo sobre sapata;
  aí a janela ganha, na última linha, «Há pilar novo sobre sapata: o cobrimento sugerido é o de junto da fundação e vale
  para todos.». Sem pilar novo sobre sapata, o lote segue a lembrança de sempre (sem essa linha).
- Ordem das mensagens (Parte 1B): resumo, cópias, peças de fora, avisos novos das peças, frase da seleção, avisos das sapatas
  (os de sempre), e `TRS_ARMAR: os avisos não substituem o dimensionamento` por último, só se houve aviso novo.
  Parte 2B: a linha do traspasse calculado vem logo depois das cópias (ou da mensagem final, no lançamento de uma peça), e o
  aviso do fck (digitado maior que o da peça) logo depois dela, os dois antes das peças de fora. Os avisos do traspasse entram
  nos avisos das peças, no fim da ordem do enum.
- Como o aviso agrupa (Parte 1B): um aviso por código, na ordem do enum. Uma peça: `TRS_ARMAR: aviso no pilar P1: <texto>`.
  Várias: `TRS_ARMAR: aviso em 13 pilares (P1, … e mais 1): <texto>`, com até 12 nomes; se o texto não é o mesmo em todas,
  `, no pior caso` e o texto da peça com o pior valor (em empate, a que pede mais, como em vigas sem pele; depois, a primeira). Se o texto é o mesmo em todas, sem `, no pior caso`.
  Exemplo do lote de 14 pilares (um deles com 0,12 × 0,40 não armado): «aviso em 8 pilares (P3, P5, P6, P8, P9, P11, P12, P14),
  no pior caso: barras longitudinais a cada 51,7 cm, de eixo a eixo; o máximo é 40 cm (NBR 6118, 18.4.2.2)».

## Concreto guardado no desenho (`ARMADURA_CONCRETO`, Parte C2a)
- `armadura_concreto.rs` guarda no desenho as peças de concreto do IFC, no XRecord `ARMADURA_CONCRETO` do
  dicionário `TRSUL_CIVIL`. Esquema 1: 1ª entrada código 70 `Int16` = 1; depois linhas de texto, uma por entrada:
  `P|<id>|<tipo>|<nome>` (peça), `S` (sólido), `V` (abertura), `F|x,y,z;…` (face: laço de fora), `H|x,y,z;…` (furo),
  `+|x,y,z;…` (continua o laço). Números com `Display` do `f64`, sem arredondar; até 400 pontos por linha.
  Leitura estrita: qualquer desvio é erro, e o XRecord ilegível não é gravado por cima.
- R1: um IFC com peças de concreto SUBSTITUI o `ARMADURA_CONCRETO` antes da lista, no mesmo grupo de desfazer. Exceção: quando o comando diz «Nada novo a importar» (arquivo do TRSul só com posições já lançadas), nada é gravado, nem o concreto.
- R2: um IFC sem peça de concreto não toca no `ARMADURA_CONCRETO`; se ele existe, sai uma informação. Se o IFC tem
  barras e o concreto dele não se lê, a lista é gravada e saem os avisos do concreto.
- R3: um IFC só de concreto (sem barras) não lê nem grava a lista `ARMADURAS`; sai a mensagem «o IFC não tem armaduras».
  Se nenhuma peça de concreto se lê (geometria que o leitor não entende), o IFC só de concreto não grava nada: sai o
  aviso do concreto e «nada foi gravado».
- Texto de um XRecord de concreto acima de 65 535 unidades UTF-16 (limite da string no DWG) é erro na gravação: nada
  é gravado, nem em linha de pontos nem em `P|`.
- Se a lista de armaduras falha depois de o concreto ter sido trocado no mesmo grupo de desfazer, o erro termina com
  «; o concreto do IFC já foi guardado no desenho».
- Mensagens: `aviso: concreto: …` (no máximo 20, depois `e mais <n> avisos`) e `TRS_ARMADURAIFC: concreto: <p> peças, <s> sólidos, <a> aberturas guardados no desenho`.
- Peças BIM (`TRS_PILAR` etc.) entram como concreto por `pecas_do_desenho` (malha triangulada, um sólido por peça), sem serem gravadas no XRecord.
- Limitação: peça BIM exportada para IFC e reimportada aparece duas vezes (a peça BIM do desenho e a do IFC).

## Concreto do Revit em 3D (`TRS_CONCRETO3D`, Parte 6D2a)
- `TRS_CONCRETO3D` desenha, a partir do concreto guardado no desenho (`ARMADURA_CONCRETO`, seção acima), as arestas de
  cada sólido e de cada abertura (vão) como linhas 3D. É para ver as peças antes de armar. Botão «Concreto 3D» no grupo
  Armaduras da aba Usina, com o ícone de «Barras 3D» (`armadura_3d.svg`). Sem concreto no desenho, dá erro e nada é desenhado.
- Camadas: arestas de sólido em `ARM_CONCRETO_3D`; arestas de abertura em `ARM_CONCRETO_3D_VAOS`.
- Carimbo (XDATA da aplicação `TRSUL_CIVIL`) em cada linha: classe `CONCRETO_3D`, versão 1, id da peça e a parte, `S<k>`
  (sólido de índice `k`, a partir de 0) ou `V<j>` (abertura de índice `j`).
- Refazer apaga só as linhas com o carimbo e desenha de novo, tudo num grupo de desfazer «TRSul: concreto em 3D». As
  linhas e barras que o usuário desenhou não são tocadas. Desenha em lotes de 5000 entidades.
- Arestas: cada par de pontos seguidos de cada laço (fora e furos). Uma aresta igual à outra (nos dois sentidos) sai uma
  vez só, comparada por uma grade de `tol::PLANO_FORMA` (1e-6 m) relativa ao primeiro ponto; arestas de até 1e-6 m não
  entram. Caixa: 12 arestas; caixa com furo: 24.
- Mensagem final: `TRS_CONCRETO3D: <p> peça(s), <s> sólido(s), <v> vão(s), <a> aresta(s) desenhada(s) (<x> apagada(s));
  rode TRS_ARMAR e clique numa aresta para armar a peça`. O clique existe desde a 6D2b (seção «Peça do Revit»). A
  conferência do clique (`solido_do_clique`): a aresta tem de
  bater com uma do sólido (em qualquer sentido, dentro de `tol::COMPRIMENTO`), senão a aresta é de outra peça ou foi
  mudada; clique numa aresta de vão vale o sólido 0 se a peça tem um só sólido, e dá erro se tem mais.
- Se o desenho 3D não bate com o IFC guardado (IFC reimportado ou aresta mudada), a conferência recusa com a mensagem
  «rode TRS_CONCRETO3D de novo».

## Peça do Revit (`TRS_ARMAR` numa aresta do concreto, Parte 6D2b)
- Passos: importar o IFC (`TRS_ARMADURAIFC`); rodar `TRS_CONCRETO3D`; `TRS_ARMAR` e clicar numa aresta da peça (ou numa
  barra da armação dela). A janela «TRSul: armar <receita> «<nome>»» (ou «rearmar») traz, no alto, a peça e as medidas, e
  a receita proposta pela forma. Cada sólido do IFC é uma peça armada: a armação leva a origem `I:<id>.<k>` (ex.:
  `I:#803.0`); peça de vários sólidos tem uma armação por sólido.
- Traspasse e fck (Parte 2B): laje, placa e parede têm os campos `fck` (25 por padrão, na peça do Revit) e `traspasse`
  (vazio calcula, 0 não emenda), com a mesma regra de «Traspasse calculado». A linha do calculado sai depois da mensagem
  final; a peça do Revit não tem fck de peça para comparar, então não sai o aviso de fck. O campo gravado é o digitado.
- Receitas: caixa sem vão tem pilar, viga, parede e laje; com vão, ou prisma que não é caixa, só a placa. A laje deitada
  é «Laje»; a placa em pé é «Placa» (a direção 1 é horizontal, com ângulo 0; as malhas ficam nos dois lados, nomeados
  pelo eixo que cada lado olha). Trocar o campo «Receita» e confirmar abre a janela da outra receita, sem gravar nada.
- Nenhuma receita põe barra num vão. Vão que não atravessa o sólido, sólido que não é prisma reto e peça curta são
  recusados com a mensagem da conta (com um só prefixo `TRS_ARMAR: `); nada muda. Sólido que não é prisma: arme com
  `TRS_BARRA` ou `TRS_MALHA`.
- Peça comprida que não é caixa (sem receita de caixa) sai com o aviso «peça que não é caixa, com N cm de comprimento: a
  malha fica só nas duas pontas, e o comprimento fica sem barra; para armá-lo, use TRS_BARRA ou TRS_MALHA». Para o meio
  dela, use `TRS_BARRA` ou `TRS_MALHA`.
- Ângulo da direção 1: quando a janela de uma peça abre com os padrões da última armação de outra peça, o ângulo volta ao
  padrão da tabela se a peça de destino é do Revit ou se a armação emprestada é de peça do Revit (a laje deitada mede de X,
  a placa em pé mede da horizontal, e um ângulo não serve de uma para a outra). BIM → BIM passa como antes; rearmar a
  própria peça mantém o ângulo guardado.
- Chaves internas da linha: `_forma` (assinatura da geometria: caixa envolvente, área e centro da superfície, área e
  centro da placa com os vãos) e `_nome` (o nome do Revit, sem controle, até 60 caracteres; o nome mais longo perde o meio, com «…», porque é no fim
  que o Revit põe o número do elemento). A exportação IFC usa `_nome` como nome da peça; se outra peça do Revit armada tem o
  mesmo nome, ou se uma peça BIM tem esse id, sai «Nome (#id.k)», para não juntar as duas. Não aparecem na janela e não passam de uma peça para outra.
- Aresta coincidente (duas peças encostadas, com uma face em comum): o clique pega uma delas, e a janela diz qual (peça e
  sólido). A aresta guarda o carimbo da peça dela, então o clique não confunde as duas.
- Limite conhecido: um vão que o leitor do IFC não conseguiu ler (o aviso «abertura não lida» na importação) não aparece no
  desenho nem segura a armação. Confira os avisos da importação antes de armar.
- Trechos curtos: barra com menos de 30 cm (`MINIMO_TRECHO_CM`) não é lançada. Se sobra alguma, a mensagem final conta os
  trechos que faltaram; se não sobra nenhuma, a recusa é «peça pequena demais para esta receita». Nas peças BIM a regra é a
  mesma, mas sem o aviso (não mudou).
- Reimportação: o Revit renumera as peças a cada exportação, e um número velho pode passar a ser de outra peça. Por isso a
  armação se acha assim, nesta ordem: (1) pela geometria (`_forma`), com qualquer número: aviso «foi feita com outro número
  do IFC», e a linha passa para a origem nova ao confirmar; se só os vãos mudaram, há aviso dos vãos; (2) se a forma guardada
  não casa com sólido nenhum (órfã: a peça mudou), pelo nome do Revit; sem peça com esse nome, pelo número. Nos dois casos as
  caixas têm de ter em comum ao menos 10 % do volume da menor (`SOBREPOSICAO_MINIMA`); entre várias, vale a mais parecida, e o
  aviso diz «a peça mudou desde a armação». Armação de peça que continua no IFC nunca é tirada por outra.
- Órfã que pode ser desta peça mas não se liga com segurança (peça que andou, ou outra no mesmo lugar) não é tirada: a janela
  avisa «há no desenho uma armação sem peça no IFC». Limite: se todas as peças têm o mesmo nome, a peça que anda para longe E
  muda de número não tem como ser ligada nem avisada.
- Entre a janela e a gravação, a forma da peça e a armação achada são conferidas de novo (`Vista`); se mudaram (reimportação
  por script, por exemplo), nada é gravado.
- Clique em barra de armação antiga de peça que já tem outra: é recusa, com o caminho.
- Barra cuja peça sumiu do concreto: `TRS_ARMAR` recusa com «a peça desta armação não está no concreto do desenho
  (IFC reimportado?)»; apague a armação com `TRS_ARMARAPAGAR` (pela barra) e arme a peça de novo.
- `TRS_ARMARAPAGAR` aceita aresta (do sólido, ou do vão de peça de um sólido só) e barra. Aresta de vão em peça de vários
  sólidos é ignorada. Aresta desatualizada é ignorada, com a contagem na mensagem; se é a única, dá o erro de conferência.
  O desenho 3D do concreto nunca é apagado por este comando.
- Reimportou o IFC: rode `TRS_CONCRETO3D` de novo (o clique confere a aresta com o concreto guardado e recusa a antiga).
- Avisos da peça do Revit (Parte 1B): as mesmas linhas `TRS_ARMAR: aviso no|na <receita> «<nome>»: <texto>` de «Armar peça», com a
  frase final no fim, só quando há aviso. Não há aviso de cobrimento junto da fundação nem dica de sapata: a peça do Revit
  não sabe se está sobre sapata. A brita (19 de padrão) é gravada na janela do pilar e da viga, e não na laje nem na parede.
  Medidos com caixas do Revit: pilar de 0,3 × 0,4 × 3 m com `estribo_esp` 20 cm, «estribos a cada 19,7 cm; o máximo é 15 cm»;
  viga de 5 × 0,2 × 0,7 m com o padrão, «armadura de pele de 0 cm² por face; o mínimo é 1,4 cm²»; laje de 5 × 4 × 0,10 m,
  «principais a cada 24,7 cm; o máximo é 20 cm»; parede de 5 × 0,12 × 3 m, «principais a cada 29,1 cm; o máximo é 20 cm» e
  «secundárias a cada 36,6 cm; o máximo é 33 cm».

## Corte de armaduras (`TRS_ARMADURACORTE`, `TRS_ARMADURACORTEREFAZER`, Parte 2B-2)
- `armadura_corte` (função pura: planos, cortes, chamadas, desenho e XRecord) e `armadura_corte_comando`
  (comandos). `TRS_ARMADURA3D` (Parte 2B-1) mostra as barras em 3D; o corte usa as mesmas barras.
- Fluxo de `TRS_ARMADURACORTE`: ponto A → ponto B → janela (nome, tipo, profundidade, cota da planta, cotas
  mín./máx., escala, chamada curta ou completa) → ponto de inserção. Nome repetido, janela sem área (A e B a
  menos de 1 mm em x ou em y) e só uma das duas cotas dão erro e não mudam o desenho.
- Tipo `Vertical` (padrão): a linha A→B é o plano de corte e o corte olha para a ESQUERDA de A→B.
  Tipo `Planta`: a janela é o retângulo A–B no plano z da cota; o corte olha para baixo.
- Ponto cortado: barra que cruza o plano a 30° ou mais. Cada ponto vira uma hachura sólida (`Hatch`); cada
  fileira de pontos ganha uma chamada (`ARMADURA_CORTE_TEXTO`, com linha de ligação e, se for o caso, a
  sequência). O título do corte é o texto `CORTE <nome>` com o carimbo `ARMADURA_CORTE`.
- O corte fica gravado no XRecord `ARMADURA_CORTES` (esquema 1): uma linha por corte com o nome, o plano, as
  cotas, a escala, o estilo (`C` curta, `L` completa) e a inserção.
- `TRS_ARMADURACORTEREFAZER` refaz um corte gravado (ou `Todos`) depois de reimportar o IFC. Os textos de
  chamada que o usuário moveu são mantidos na posição (a diferença para a posição original vem do XDATA).
  Conta como movido só o texto que sai da posição padrão a mais de 0,1 mm e também do deslocamento do
  corte. Textos que você não moveu acompanham o corte. As chamadas são recriadas. A linha de chamada de
  um texto movido vai até o canto do texto mais perto da âncora, na meia altura. Se um texto movido não
  tiver mais chamada correspondente, a mensagem avisa.
- Corte movido inteiro: quem diz se o corte foi movido são as barras (pontos, topos e linhas), que você não
  move uma a uma. Cada barra guarda no XDATA a sua posição de origem (carimbo versão 2). Se as barras
  andaram todas juntas, a inserção nova é a gravada mais esse deslocamento, vai para o XRecord, e os textos
  que você não moveu acompanham. Mover só o título, ou o título e textos, não move o corte: o título volta
  ao lugar, e os textos movidos ficam como estão. Se as barras andaram de modos diferentes (uma a uma,
  giradas ou copiadas), o refazer recusa esse corte com «as barras do corte <nome> saíram do lugar de modos
  diferentes», sem gravar nem apagar nada; em `Todos`, se algum corte estiver nessa situação, nenhum é
  refeito. A saída é desfazer, apagar as barras soltas ou a cópia inteira (com os textos e o título) ou
  mover o corte inteiro, e refazer. Cortes sem barras nem contorno do concreto e cortes feitos antes desta
  versão seguem a regra do título (título e pelo menos metade dos textos). Nesse caso o deslocamento é o do título (`CORTE <nome>`
  contra a posição padrão, `inserção + (0; −2,5·h)`, com mais de 0,1 mm). Sem título (apagado), nada se
  desloca. Depois de atualizar, rode `TRS_ARMADURACORTEREFAZER` `Todos` uma vez antes de mover cortes antigos.
- Camada travada: se alguma das camadas do corte (`ARM_CORTE_BARRAS`, `ARM_CORTE_PONTOS`,
  `ARM_CORTE_CHAMADAS`, `ARM_CORTE_CONCRETO`) estiver travada, o refazer desse corte recusa com «camada <nome> travada; destrave e
  refaça», sem mudar o XRecord nem as entidades.
- Título: no refazer ele volta à posição padrão, salvo quando o corte inteiro foi movido pelas barras,
  em que tudo acompanha.
  Não há comando para apagar um corte do registro (fica para depois): um corte cujas entidades o usuário
  apagou volta no refazer.
- Números: a janela aceita vírgula ou ponto; lixo, `inf` e `NaN` dão erro com o nome do campo. O desenho e o
  refazer usam os números arredondados a 6 casas, os mesmos que o XRecord grava.
- XRecord: `ARMADURA_CORTES` é gravado antes das entidades. Se o desenho recusar parte delas, o XRecord volta
  à lista anterior, e a mensagem diz quantas foram recusadas.
- Com uma folha (layout) ativa, `TRS_ARMADURACORTE` recusa em todos os passos, com erro que cita a folha: «vá para a aba Model e rode o comando de novo». Nada muda no desenho. A aba Model em qualquer grafia segue normal.
- Passos internos (`TRS_ARMADURACORTE_JANELA`, `_INSERIR`, `_EXECUTAR`) só valem encadeados pelo comando:
  digitados à mão sem pedido válido, dão «use TRS_ARMADURACORTE» e nada mais. O pedido vale 5 min nos passos
  `_JANELA` e `_INSERIR` e 10 s no `_EXECUTAR`; é consumido ao usar. (O passo interno do refazer tem mensagem
  própria, «use TRS_ARMADURACORTEREFAZER».)
- Nome `Todos` é reservado (sem diferença de maiúsculas nem de acento): a opção `Todos` do refazer não tem
  conflito com um corte.
- Gancho para o fluxo do Revit (nomes do Revit a confirmar): «No Revit: vista de Corte + Identificar por
  categoria + Anotação de vários vergalhões. No TRSul: TRS_ARMADURA3D para ver as barras, TRS_ARMADURACORTE
  para o corte com as chamadas, TRS_ARMADURACORTEREFAZER depois de reimportar o IFC.»
- Contorno do concreto (Parte C2b): o corte também desenha o contorno das peças de concreto do desenho (as do
  XRecord `ARMADURA_CONCRETO` e as peças BIM do TRSul), na camada `ARM_CORTE_CONCRETO`. Sai sempre por peça, sem
  hachura: uma polilinha por laço cortado pelo plano (fechada se a peça fecha no plano; aberta se a janela ou as
  cotas cortam o contorno). O contorno é recortado pela janela do corte (A–B e cotas) e sai com o mesmo
  deslocamento das barras, mas fora da caixa de inserção: a caixa continua sendo a das barras e das chamadas; só
  sem barra nem chamada a caixa é a do concreto.
- No refazer, o contorno do concreto é apagado e refeito com o corte. As BARRAS decidem o deslocamento do corte: com
  barras no corte, o concreto acompanha o corte inteiro e volta ao lugar se foi movido sozinho (o refazer não
  recusa). Só num corte sem barras o concreto decide, porque o contorno leva um carimbo próprio (marca `CONCRETO`);
  se os contornos desse corte andaram de modos diferentes, o refazer recusa com a mesma mensagem das barras.
  Cópia só do contorno (COPY) leva o carimbo do corte: num corte com barras, o refazer a apaga sem avisar, como já
  faz com a cópia de um título ou de uma linha de chamada.
  Com a camada `ARM_CORTE_CONCRETO` desligada ou congelada, o concreto não atrapalha: volta ao lugar certo no refazer.
  Camada travada: o refazer recusa («camada ARM_CORTE_CONCRETO travada; destrave e refaça»), como nas outras três.
- Corte só de concreto: sem a lista `ARMADURAS` no desenho (nem XRecord nem conjuntos) mas com peça de concreto, o
  `TRS_ARMADURACORTE` abre e o corte e o refazer seguem só com o contorno do concreto; sai a linha «sem lista de
  armaduras no desenho; o corte sai só com o concreto». Sem concreto, continua o erro de sempre. Se a lista existe e
  não se lê (por exemplo, gravada por um plugin mais novo), o corte e o refazer dão erro e não mexem nas barras.
- Mensagens: com peça de concreto no desenho, saem `TRS_ARMADURACORTE: corte <nome>: contorno do concreto de <k>
  peça(s)` (ou `nenhuma peça de concreto no corte`), uma linha `aviso` por peça aberta («pode estar aberta; o
  contorno dela pode sair incompleto») e, uma vez por comando, os avisos das peças BIM (`aviso: <comando>: …`). Os
  avisos BIM saem sempre que existem, mesmo sem nenhuma peça de concreto (caso típico: sólido BIM copiado com COPY;
  enquanto a cópia existir, nenhuma peça BIM entra no corte). A linha de resumo (`desenhado:` ou `refeito:`) continua sendo a última do corte. Sem peça
  de concreto e sem aviso BIM, as mensagens são as de antes.
- Concreto ilegível (XRecord `ARMADURA_CONCRETO` que não se lê): o corte e o refazer dão «concreto do desenho
  ilegível» e não mudam nada.
- Limitações do contorno: só o que o plano corta (sem arestas em vista); para esconder o concreto, congele ou
  desligue a camada `ARM_CORTE_CONCRETO`; «pontas soltas» indica peça possivelmente aberta, não prova; peça BIM
  exportada e reimportada sai duas vezes (ver a seção da C2a).
- Sólido BIM movido com MOVE: o contorno sai na posição dos parâmetros da peça, não onde o sólido foi parar (o
  projeto BIM guarda parâmetros, não a posição do sólido).
- Plano exatamente em cima de vértices de peça BIM inclinada ou girada pode deixar uma polilinha de poucos
  micrômetros; às vezes é a única, e a mensagem diz «1 peça».
- Corte só de concreto que depois ganha barras: o contorno muda de lugar no refazer, porque a caixa passa a ser a
  das barras (a regra da caixa só usa o concreto quando não há barra nem chamada).
- Limites conhecidos: o refazer sempre marca o desenho como alterado (handles novos); não há comando para
  tirar um corte do registro.

## Prancha de armação (`TRS_ARMADURAPRANCHA`, `TRS_ARMADURAPRANCHAREFAZER`, `TRS_ARMADURAPRANCHAAPAGAR`, Parte 7C2)
- Comandos: `TRS_ARMADURAPRANCHA` (criar; a janela, no OK, passa a `TRS_ARMADURAPRANCHA_EXECUTAR`, e a edição de uma prancha também), `TRS_ARMADURAPRANCHAREFAZER` (escolhe uma prancha ou «Todas»; uma prancha abre a janela de edição, `_REFAZER_JANELA`, e a edição segue para `TRS_ARMADURAPRANCHA_EXECUTAR`; «Todas» vai direto a `_REFAZER_EXECUTAR`) e `TRS_ARMADURAPRANCHAAPAGAR` (escolhe a prancha e passa a `_APAGAR_EXECUTAR`). Os `_EXECUTAR` são internos: digitados à mão avisam «é interno; use …». O pedido guardado entre a janela e o executor vale `VALIDADE_PEDIDO` (10 s).
- Janela de criar e editar: nome (sem «Todas»; não pode repetir outra prancha, nem sem diferença de maiúscula, nem com o mesmo slug, como «Planta A» e «Planta-A»); formato Automático, A1, A2 ou A3 (criando, o padrão é Automático; editando, o da prancha); cortes (lista de múltipla escolha; vêm marcados os cortes que nenhuma prancha leva); avulsas; cartela (título, desenho, data, observações); revisão; selo da obra (comum a todas as pranchas); refazer cortes (ligado por padrão) e PDF (ligado se o desenho já foi salvo). Sem corte marcado e sem avulsas, a janela recusa.
- Revisão: na edição aparece a última. Tudo vazio não muda nada; número igual a uma revisão gravada a substitui; número novo acrescenta; campo preenchido sem número é erro («informe o número da revisão»).
- Desenho: cada prancha vira layouts `TRS-ARM-<slug>-01…` (uma folha por número de folhas de `aco_lista`; o nome é o que `nome_da_folha` gera, sem zero a menos: `TRS-ARM-P1-1` é layout do usuário e não é a folha 1). No refazer, uma folha `k < n` que já existe é reusada se a prancha já está gravada, e numa prancha nova um layout com esse nome recusa com «já existe um layout X que não é da prancha; apague ou renomeie o layout e rode de novo» (conferido para todas as folhas que a prancha vai usar). Folha que sobra e só tem desenho da prancha sai, com o aviso «a folha X saiu: não é mais usada»; folha que sobra sem nada da prancha fica em silêncio. Folha renomeada pelo usuário (`TRS-ARM-P1-01` para `EMITIDA`) passa a ser dele: o refazer cria outra `-01`, os viewports movidos voltam ao arranjo, e o apagar deixa a `EMITIDA`. Cada corte vira um viewport travado (`ARMADURA_PRANCHA_JANELA`), com o alvo no centro da caixa do corte no modelo e altura de vista = altura do viewport × escala / 1000 m (sem mínimo). As entidades de papel (quadro, cartela, textos) levam XDATA `ARMADURA_PRANCHA`, versão 1, com o nome da prancha, e cor ByLayer. Tudo sai num só grupo de desfazer, `TRSul: prancha de armação`.
- Registro: XRecord `ARMADURA_PRANCHAS` no dicionário `TRSUL_CIVIL` (esquema 1, com o selo da obra, as pranchas, os cortes, o formato e as revisões). A linha `E` (peça da prancha) é `E|<armação>|<origem>|<nome>`, três campos: a versão anterior, com dois, não se lê mais («E com 2 campos (esperado 3)»).
- Refazer: refaz os cortes das pranchas alvo pela mesma regra de `TRS_ARMADURACORTEREFAZER` (a inserção gravada mais o deslocamento das barras). Com «refazer cortes» desligado, um corte sem entidade no modelo recusa a prancha («não está no desenho»; o que estiver numa folha não conta); ligado, o corte é refeito antes, e a caixa dele sai da mesma conta do refazer (`prever_corte`), só recusando se o refazer não criar nada. Com uma folha como aba ativa, o corte é refeito no Model e a aba volta à de antes, também em erro; se não der para ir ao Model, nada é apagado nem criado: o corte e o registro ficam como estavam (a mensagem, sem nada mudado, ainda termina em «desfaça com U para voltar», porque `mudou` já está verdadeiro antes do primeiro refazer). Viewport movido à mão fica no lugar novo (marca `movida` no XDATA; tolerância 0,01 mm), e o refazer não o devolve; um viewport numa folha que não é a do XDATA conta como movido, mesmo sem sair do lugar. Viewport apagado à mão volta no refazer, no lugar do corte. Se o mesmo corte tem mais de um viewport na prancha, fica o da folha que o XDATA diz, depois o do centro gravado e depois o de menor desvio, e avisa «o corte X tinha N janelas na prancha P; ficou uma». Trocar o formato (A1 ou A3) descarta as posições movidas, com aviso. Só contam as entidades dos layouts da família da prancha com o XDATA dela (versão 1); peça de outra prancha ou de versão diferente é alheia, e um layout copiado (`-LAYOUT COPY`) com nome que não é de folha da família fica intacto. Cópia com nome de folha da família (`TRS-ARM-P1-02`) é folha dela e sai no refazer, com aviso. Layout com entidade de usuário fica e avisa.
- Apagar: tira a prancha do registro, apaga as entidades dela e os layouts sem entidade alheia (com alheia, o layout fica e avisa). Os cortes ficam. Registro sem pranchas mantém o selo da obra. Camada de plotagem da prancha travada recusa antes de qualquer mudança. Lista de pranchas ou cortes ilegível não para o apagar: o aviso diz «não deu para conferir as outras pranchas: <motivo>».
- Conferências antes de qualquer mudança (`planejar`, só leitura, roda antes do grupo de desfazer; erro dele = nenhum evento no host, sem grupo e sem `set_dirty`; erro depois da primeira mudança termina em «; desfaça com U para voltar»):
  - nome repetido ou slug igual;
  - layout alheio com o nome de uma folha que a prancha vai usar (`TRS-ARM-…`, ver acima);
  - corte que não está no modelo (sem refazer, é preciso ter entidade dele no modelo; com refazer, a previsão tem de dar barras além do título);
  - camada `ARM_CORTE_*` travada;
  - barras do corte que saíram do lugar de modos diferentes (refazer recusa e não muda nada).

  Corte que não cabe na folha (por exemplo 1:5 em A3) recusa com «não cabe», com os handles do corte intactos.
- PDF: um por prancha, ao lado do desenho, `<dwg>-<slug>.pdf`, por `-PUBLISH` com os layouts da prancha. Antes, as camadas de plotagem e as `ARM_CORTE_*` vão para a cor 7 (preto) e voltam à cor de antes, também quando o `-PUBLISH` falha. Falha de cor ou de PDF não desfaz as folhas: saem os avisos e a linha «desenhada/refeita», e o erro vem depois, com cada camada que não mudou (`não mudou a cor da camada X: motivo`) ou não voltou (`a cor da camada X não voltou: motivo`). A mensagem de cor que não muda termina em «; o PDF não foi gerado». Desenho sem salvar: só avisa.
- Avisos (`aviso: …`, sem repetição): corte desatualizado (rode `TRS_ARMADURACORTEREFAZER`); pranchas que mudaram por causa de outra (`a prancha P2 mudou` ou `as pranchas P2, P3 mudaram`; rode `TRS_ARMADURAPRANCHAREFAZER`); corte com mais de um viewport na prancha (ver acima); folha que não é mais usada e tem desenho seu (apague à mão); conjuntos que não estão em nenhuma prancha; posições sem barra no modelo fora das pranchas; quantidade ajustada de uma posição dividida entre pranchas (ou com parte fora delas), que não vale (a tabela sai com as barras do modelo, e o aviso diz isso).
- Botões do grupo Armaduras: «Prancha», «Refazer prancha» e «Apagar prancha».
- Roteiro no CAD: `scripts/plugin_armaduras.py`, casos A60 (criar com PDF, layouts, viewports, `%PDF-`, cores de todas as camadas que já existiam iguais com uma `ARM_CORTE_*` pintada antes, e undo), A61 (viewport movido, refazer «Todas», reabrir, `-LAYOUT COPY` da folha que sai intacta no refazer e no apagar, apagar) e A62 (só com `TR_GABARITO_SFQ_IFC`: planta z = 3, prancha A1 com PDF no corte 1:50, A3 com um segundo corte em 1:100, cada uma abaixo de 30 s, e uma P3 A3 com o corte de 1:50 recusada «não cabe» com os handles iguais). `--guardar-pranchas PASTA` copia o .dwg e o .pdf dos casos A60 e A62.

### Modo pela peça (Parte 7D2b)
- `TRS_ARMADURAPRANCHA` sem seleção pergunta «Clique na peça armada, ou Enter para escolher os cortes já feitos». Clicar numa peça armada (BIM, ou do Revit pela aresta) abre a janela «prancha da peça»; com a peça pré-selecionada, ela abre direto. Enter leva ao modo antigo, pelos cortes já feitos.
- Na janela da peça: nome (padrão: o nome da peça BIM, se livre; senão `P1`, `P2`…), formato Automático (padrão), A1, A2 ou A3, escala dos cortes (Automática, 1:20 a 1:100), PDF. Os cortes não se escolhem: são os que a armação pede (`cortes_da_peca`), mostrados como «Cortes automáticos: …».
- Formato Automático: escolhe a menor folha entre A3, A2 e A1 que serve a todos os cortes da prancha; a mensagem final diz qual («prancha P1 desenhada: 1 folha(s) A2, 3 corte(s)»). Corte que não cabe (m4): pela janela, com escala fixa na A2 ou A3, «o corte X não cabe na folha F em 1:N; escolha uma escala menor, uma folha maior ou Automático»; com escala fixa na A1, «…; escolha uma escala menor ou Automática»; já em 1:100, na A1, «o corte X não cabe nem em 1:100 na folha A1; faça os cortes à mão com TRS_ARMADURACORTE», e na A2 ou A3, «o corte X não cabe na folha F nem em 1:100; escolha uma folha maior ou Automático»; com Automático, na A2 ou A3 «…; escolha uma folha maior» e na A1 a frase de fazer à mão. Pelos cortes de uma prancha, «…; faça outro corte com escala menor» mais a folha maior quando há (na A2, «ou use a folha A1»; na A3, «ou use a folha A2 ou A1»).
- Peça que já tem prancha recusa com «a peça X já está na prancha Y; use TRS_ARMADURAPRANCHAREFAZER ou apague a prancha». Nome de corte que já está em outra prancha recusa e pede outro nome para a prancha. Um corte já existente com o mesmo nome é reaproveitado (inserção mantida) e a mensagem avisa «o corte X já existia: foi refeito na posição em que estava».
- Peça do Revit: a prancha grava, na linha `E|<armacao>|<origem>|<nome>|<forma>`, a armação, a origem, o nome e a forma (`_forma` da armação, o texto da assinatura de 14 números; vazia no BIM). O número citado por uma prancha nunca vai para uma armação nova: ela recebe número maior que todos os citados (`maior_armacao_citada`, lido linha a linha das linhas `E` de todas as pranchas, mesmo quando o registro não se lê inteiro; `proximo_id_com`). Por isso o número da armação, com a forma ou o nome, prova a ligação. O `#id` do IFC muda quando o Revit reexporta, e o número do elemento (o fim do nome) pode ser de mais de um sólido: nenhum dos dois prova a peça sozinho. Ao refazer, a peça de hoje é achada assim: (a) a armação `Ifc` com conjunto no registro, de id igual ao da gravada e com a mesma forma ou o nome compatível (com número de elemento dos dois lados, o número igual; senão, o nome inteiro, vazio com vazio): é ela (o nome barra a vizinha que ficou com a armação de uma peça que saiu do IFC, porque o `TRS_ARMAR` por cima guarda o número); `mudou` é `true` se a forma dela não é a da gravada, e a prancha avisa «a prancha P1 passou a seguir a peça Y de hoje (a peça mudou no modelo)»; (b) senão, as armações com conjunto, nome compatível e forma igual à da gravada (a peça foi desarmada e armada de novo): só uma, ela, sem aviso; mais de uma, nenhuma; (c) senão, a peça não está mais armada, com o aviso de hoje. Custo aceito: peça desarmada, mudada no modelo e armada de novo sai «não está mais armada»; refaça a prancha (apague e crie de novo). Gravada sem forma casa só pelo (a). Armação do Revit que não se lê recusa o refazer, sem mudar o desenho, com a mensagem de ilegível. Criar e refazer gravam de volta a peça achada de hoje.
- REFAZER com «refazer os cortes» troca o plano dos cortes `<prancha> <papel>` pelos propostos (inserção, escala e estilo ficam). Papel que a peça tem e a prancha não: aviso «a peça X agora pede o corte «…», que não está na prancha P1; para incluir, apague a prancha e crie de novo» (não cria). Peça que não está mais armada: aviso «a peça X não está mais armada; a prancha P1 ficou sem aço», e os cortes são refeitos com o plano gravado. Corte que a peça deixou de pedir, mas que segue na prancha: aviso «a peça X não pede mais o corte «Y», que segue na prancha Z». A armação de peça do Revit que não se lê recusa o refazer (sem mudar o desenho); no apagar, vira o aviso «não deu para conferir as outras pranchas». Refazer «Todas» refaz todas as pranchas gravadas, na ordem de criação; a prancha de peça que não está mais no desenho e cujos cortes saem vazios é pulada, com o aviso «a peça X não está mais no desenho; apague a prancha P1 com TRS_ARMADURAPRANCHAAPAGAR»; sozinha, ou se todas estão assim, a mesma frase é o erro, sem mudar nada. Corte refeito que sai vazio, porque a peça mudou e não o pede mais: erro «o corte X ficou sem desenho, porque a peça mudou; apague a prancha P1 com TRS_ARMADURAPRANCHAAPAGAR e crie de novo». Aviso de mudança (a peça mudou desde a armação) só para as pranchas alvo do pedido. Corte que o pedido não refaz (sem «refazer os cortes» e sem peça trocada) fica com a caixa que tem no desenho, como única opção (I4).
- Desfazer (um undo) tira folhas, viewports, cortes e registro da prancha criada.
- Aviso «há outro desenho na área do corte X; ele sai na prancha»: uma vez por corte, quando uma entidade do Model (de qualquer tipo, que não é deste corte, em camada que não está desligada nem congelada; camada que não está na tabela conta como ligada) entra mais de 1 mm na caixa do corte nos dois eixos; linha de espessura zero conta se toca a caixa encolhida 1 mm. Entidade dentro de definição de bloco não conta; o bloco inserido conta pela caixa da definição, com escala, giro e matriz de colunas e linhas (até 4 níveis de bloco dentro de bloco). Sólido 3D sem caixa vale pelos vértices da peça BIM dele (carimbo `TRSBIM`); sem peça, não avisa. Os cortes novos da fila não avisam entre si.
- Escala fixa que não cabe na folha: nada muda (sem grupo de desfazer, sem evento, sem `set_dirty`). Coberto no FakeHost (`escala_fixa_que_nao_cabe_nao_muda_nada_e_nao_abre_grupo`); ainda sem roteiro de automação.

## Barra e conjunto (`TRS_BARRA`, Partes 1B, 3B1, 3B2 e 3C)
- Abre a janela «TRSul: barra de armadura». A primeira linha, «Lançamento», escolhe o modo: **No contorno** (padrão;
  campo ausente ou de tipo errado também vale este) ou **Por cotas**. Depois vêm formato (Reta, L, U, Estribo ou Livre), aço
  (CA-50 ou CA-60), bitola (as 11 de `Bitola::TODAS`), cotas a, b e c (cm, padrão vazio), ganchos de início e de fim (Nenhum, 90°,
  135° ou 180°), cobrimento (cm, padrão 5), comprimento da peça (m, padrão vazio = uma barra só), espaçamento máximo
  (cm, padrão 15) e quantidade (vazia; se preenchida, vale no lugar do espaçamento). Números são texto: vírgula ou
  ponto decimal, espaços nas pontas. O texto de ajuda da janela resume as cotas de cada modo.
- **Livre** (Parte 8A, só «No contorno»): clicar numa polilinha aberta de lados retos; ela é o eixo da barra (a barra
  segue os cantos vivos, e o motor arredonda as dobras). Não usa cota nem gancho, não tem aviso de folga e a edição
  refaz a barra pela polilinha, com vértice movido, acrescentado ou tirado.
- **Peça de concreto no IFC** (Parte 5B, campo `nome_peca`, rótulo «Peça de concreto no IFC (nome; vazio = achar pela
  posição)»; padrão vazio): é o nome da peça BIM onde a barra vai no IFC. Até 60 caracteres, aparado; `|`, `;`, `=` e
  quebra de linha ou controle são recusados antes do clique («TRS_BARRA: nome da peça não pode ter …»). Fica guardado
  nos campos do conjunto (`ARMADURA_CONJUNTOS_JANELA`, Text) e na malha (`M|`, `TRS_MALHA` e `TRS_MALHAEDITAR` dão o
  nome a todos os conjuntos da malha). `TRS_CONJUNTOEDITAR` mostra e mantém o nome. Desenho antigo, sem o campo, lê
  vazio. O nome não entra na chave do N nem na lista de ferros. Leitura: `conjuntos_ifc::nomes_de_peca`.
- **No contorno** (Parte 3B2). O usuário clica num lado de uma polilinha fechada (`LwPolyline`) de lados retos e a barra
  encosta nela por dentro, com o cobrimento. O lado clicado escolhe os lados do contorno: Reta, um lado a partir da
  ponta mais perto do clique; L, o lado do clique e o vizinho do canto mais perto; U, o lado do clique é o do meio
  (o 1º lado é o anterior a ele); Estribo, todos os lados a partir do vértice mais perto, no sentido dos vértices.
  Cotas da ponta (mapa): Reta = (a, —); L = (a, b); U = (a, c); Estribo = (—, —). Cota vazia ou 0 leva a ponta até o
  cobrimento; a cota que não entra no mapa (b no U) não é lida. Cota negativa dá «TRS_BARRA: cotas inválidas (use
  valores maiores que zero)»; texto que não é número dá o erro de cota de sempre. O cobrimento é obrigatório e maior
  que zero, mesmo sem peça («TRS_BARRA: cobrimento tem de ser maior que zero»). Estribo usa o gancho do início nas
  duas pontas. No estribo, os ganchos ficam no vértice mais perto do clique e a barra anda no sentido dos vértices:
  com a polilinha no sentido horário, os ganchos mudam de canto (medido: anti-horário (3,8355; 0,1114) e horário
  (3,8355; 0,1886), mesmo C). As cotas externas saem da biblioteca (`aco_lista::encosto`), a partir do contorno e do cobrimento. O
  conjunto repete em +Z a partir da elevação da polilinha (a cota z do plano do contorno). Isso vale para o plano
  «Planta ou desenho no lugar» (padrão); os cortes verticais têm plano próprio (abaixo).
  No Revit, o vergalhão era esboçado no plano de trabalho com restrição ao cobrimento do hospedeiro; no TRSul é clicar
  no lado do contorno (os nomes do Revit a confirmar com o Edsãn).
- Fluxo no contorno: janela → `TRS_BARRA_INSERIR` (valida o que não depende do contorno: cotas, cobrimento, peça e
  distribuição) → pede «TRS_BARRA: clique num lado do contorno (polilinha fechada)» → `TRS_BARRA_EXECUTAR`. Clique no
  vazio pede de novo. Os ganchos, o raio e os trechos da receita só são conferidos no clique.
- **Plano do contorno** (Parte 3C; campo «Plano do contorno», só no modo No contorno; no modo por cotas vale o plano
  no lugar). Três opções: **«Planta ou desenho no lugar (repete em Z)»** (padrão, o plano de antes); **«Corte vertical:
  nova referência (3 pontos)»**; **«Corte vertical: mesma referência do último corte lançado neste desenho»**. Índice ausente ou de tipo
  errado vale «no lugar».
- **Corte vertical com nova referência.** A polilinha é o desenho do corte, rebatido em XY, e a barra vai para a
  posição real em 3D: de pé, no plano vertical que passa pela linha de corte da planta. Depois do lado, o usuário dá
  três pontos: **R** (um ponto do desenho do corte, por exemplo um canto do contorno), **A** (o lugar real de R na
  planta, x e y) e **B** (outro ponto da linha de corte na planta; A→B é a direção real do +X do desenho). A cota real
  de R vem do campo «Corte vertical: cota real do ponto de referência (m)» (padrão 0; vírgula ou ponto, negativa
  também). Texto que não é número dá «TRS_BARRA: cota de referência "<texto>" não é um número» no passo de inserção.
  O +Y do desenho é o +Z real. A peça segue para a ESQUERDA de A→B: a origem fica o comprimento da peça à esquerda de
  A, o conjunto repete para a direita de A→B, e a linha A→B fica na face da peça onde a distribuição começa (a folga
  é igual nas duas faces). A elevação da polilinha é ignorada no corte vertical. R, A e B usam só x e y (o z é ignorado).
- Fluxo: clique no lado → `TRS_BARRA_REFERENCIA` (pede, nessa ordem: «TRS_BARRA: ponto R (ponto do desenho do corte)»,
  «TRS_BARRA: ponto A (lugar real de R na planta)», «TRS_BARRA: ponto B (outro ponto da linha de corte, sentido do +X
  do desenho)») → `TRS_BARRA_EXECUTAR`. O prazo de 10 s vale para cada salto (do clique para o passo dos pontos, e
  dele para o desenho); a espera entre os pontos não conta. Se A e B coincidem em XY: «TRS_BARRA:
  os pontos A e B da linha de corte coincidem»; coordenada não finita: «TRS_BARRA: ponto de referência inválido».
- **Corte vertical com mesma referência.** Usa a referência do conjunto mais novo do desenho que tem uma (o maior id
  com `ref` nos dados da janela, `ARMADURA_CONJUNTOS_JANELA`, ou a `ordem` de uma malha com referência, `ARMADURA_MALHAS`),
  com a cota dela (o campo da cota não vale). A referência é
  por desenho: cada desenho tem a sua, e nada fica na memória do plugin. Sem nenhuma no desenho, o erro «TRS_BARRA: este
  desenho ainda não tem referência de corte vertical; escolha "nova referência"» sai já no passo de inserção, antes do
  clique, e nada é criado. Se alguma linha da janela do desenho é ilegível (ou o cabeçalho não se lê), a opção «mesma
  referência» também recusa no passo de inserção, com «TRS_BARRA: há dados de janela ilegíveis neste desenho; escolha
  "nova referência"»: a referência achada pode estar na linha que não se lê. Lançamento que falha (não cabe, contorno inválido) não cria referência, e um conjunto que o
  desenho recusa também não. Apagar o conjunto da última referência passa a referência ao próximo conjunto mais novo
  que a tem.
- No Revit o vergalhão já nasce no plano de trabalho do corte; no TRSul o corte é um desenho, e a referência diz onde
  ele fica (nomes do Revit a confirmar com o Edsãn).
- Erros do contorno (prefixo «TRS_BARRA: »): o objeto clicado não é polilinha fechada; o contorno tem arco («contorno
  com arco ainda não é aceito (só lados retos)»); o contorno não serve (menos de 3 lados ou área nula); dois lados
  seguidos estão alinhados («junte-os num lado só»); o contorno não tem lados suficientes para o formato; a barra não
  cabe com o cobrimento («a barra não cabe no contorno com cobrimento de <c> cm»); valor fora da faixa. Polilinha
  apagada entre o clique e o desenho: «o contorno clicado não existe mais». Nada é criado nesses casos.
  Polilinha 2D antiga (fechada) não é aceita: «TRS_BARRA: polilinha 2D antiga não é aceita; converta para polilinha
  leve (LWPOLYLINE)». Contorno fora do plano XY (normal que não é +Z) dá «TRS_BARRA: o contorno tem de estar no plano
  XY do desenho (normal +Z)». Bulge negativo também é arco («contorno com arco»).
- Cota de ponta maior que o lado do contorno não é recusada: o aviso de folga sai e a barra fica, fora da peça. É a
  regra do briefing («o aviso não impede»); recusar essa cota é decisão de produto em aberto.
- **Aviso de folga** (no contorno; linha própria depois da mensagem final, e não impede o lançamento): «TRS_BARRA:
  aviso: a barra encosta ou sai do contorno» quando o eixo encosta ou sai do contorno; «TRS_BARRA: aviso: a barra fica a
  <f> cm da face, menos que o cobrimento de <c> cm» quando a folga é menor que o cobrimento. Por cotas não há aviso.
- **Aviso de aço e bitola** (Parte 1B; só no desenho, por cotas ou no contorno): `TRS_BARRA: aviso: <texto>` depois do
  aviso de folga, quando o aço e a bitola não existem juntos (NBR 7480, 4.1): «CA-60 com Ø12,5 mm; o fio CA-60 vai até Ø10 mm
  (NBR 7480, 4.1)», «CA-50 com Ø5 mm; a barra CA-50 começa em Ø6,3 mm (NBR 7480, 4.1)». A barra segue como foi pedida; CA-60
  de Ø5 não avisa.
- **Por cotas** (Partes 1B e 3B1). Só as cotas que o formato usa são lidas; texto que não é número numa delas dá
  «TRS_BARRA: "Cota <letra> (cm)" não é um número: «<texto>»». A distribuição só é lida com a peça preenchida:
  cobrimento, espaçamento e quantidade inválidos dão «TRS_BARRA: "Cobrimento" não é um número» (idem para
  «Comprimento da peça» e «Espaçamento máximo»), «TRS_BARRA: "Quantidade" deve ser um número inteiro maior que zero»,
  «… "Cobrimento" não pode ser negativo» ou «… "Espaçamento máximo" deve ser maior que zero». Nesses casos nada é
  desenhado nem gravado. Fluxo: janela → `TRS_BARRA_INSERIR` (valida a receita e a distribuição e pede o ponto) →
  `TRS_BARRA_EXECUTAR`. O pedido de ponto é «TRS_BARRA: ponto de inserção (ponta externa do 1º lado, sobre o eixo da
  barra)».
- Nos dois modos, os passos internos digitados à mão sem pedido válido dão «é interno; use TRS_BARRA»; pedido vencido
  (10 s) dá «o pedido de TRS_BARRA venceu; rode TRS_BARRA de novo». O pedido vai dentro do passo que pede o lugar: no
  contorno, o clique no lado; por cotas, o ponto de inserção. O prazo de 10 s conta desse último clique ou ponto, não da
  janela. Vale para os dois modos (N3 da revisão 2).
- Cada chamada grava um conjunto modelado no registro `ARMADURA_CONJUNTOS` (ver «Conjuntos modelados») e desenha uma
  `Polyline3D` por barra: o eixo no plano XY. No modo por cotas, o 1º lado vai para +X, a partir do ponto clicado; no
  contorno, o 1º lado segue o contorno e a origem vem da polilinha. As barras repetem em +Z
  (ver a distribuição abaixo). O desenho está em metros (escala 0,01). Camada `ARM_<bitola>`, num grupo de desfazer
  «TRSul: barra de armadura», com o XDATA `CONJUNTO`. Criar as barras e gravar o registro são um grupo só: se o
  desenho recusar alguma barra, ou o registro não gravar, as barras criadas saem de novo. Se nem todas saem nessa
  volta (camada travada), a mensagem diz quantas ficaram: «…; <k> barra(s) ficaram no desenho sem conjunto: apague-as
  à mão». Lista ou registro ilegível dão erro e nada é criado.
- Dados da janela (Parte 3D1): depois de gravar o registro, no mesmo grupo de desfazer, o lançamento guarda a sua linha
  em `ARMADURA_CONJUNTOS_JANELA` (ver «Conjuntos modelados»). Se ler ou gravar esses dados falhar, a barra vale e sai a
  linha «TRS_BARRA: aviso: os dados da janela não foram guardados (<motivo>); o conjunto não poderá ser editado».
- Ganchos: a ponta do gancho segue o mínimo da NBR 6118 aplicado pelo motor; o estribo usa o gancho do início nas
  duas pontas e ignora o do fim.
- Mensagem final: `TRS_BARRA: N<pos>, <n> × <formato> Ø<bitola> <aço>, cotas <a> × <b> × <c> cm, C = <L> cm (corte
  <L> cm)[, a cada <passo> cm], <massa> kg[ (acima de 12 m)]`. Ex.: uma barra, U 56 × 394 × 56, Ø12,5 CA-50:
  `TRS_BARRA: N1, 1 × U Ø12.5 CA-50, cotas 56 × 394 × 56 cm, C = 500,28 cm (corte 500 cm), 4,82 kg`. «a cada» só com
  mais de uma barra (passo com 1 casa, vírgula); massa = n × C/100 × kg/m, 2 casas; cotas com até 2 casas, sem zeros.
  «(acima de 12 m)» decide pelo corte (cm inteiro arredondado). Erros do motor (cota que não comporta a dobra, aço sem
  pino na NBR 6118, cota zero ou negativa) saem como mensagem, sem desenhar nada e sem pedir ponto. Peça curta demais
  dá «TRS_BARRA: a peça de <m> m não comporta uma barra com cobrimento de <c> cm»; mais de 10 000 barras dá «mais de
  10 000 barras num conjunto».
- XDATA da barra: `[CONJUNTO, Integer16(1), id]`, app `TRSUL_CIVIL` (ver «Conjuntos modelados»). O carimbo
  `BARRA_SOLTA` da Parte 1B (com o resumo de texto) não é mais gravado. Barras desenhadas antes desta versão continuam
  no desenho, não entram no registro e `TRS_CONJUNTOAPAGAR` não as reconhece: apague-as à mão.
- Limites: o contorno só aceita lados retos (arco, inclusive bulge negativo, dá erro; polilinha 2D antiga também). Formato «Livre» (combinação que não é Reta, L, U nem
  Estribo) é gravado e numerado, sem detalhe de dobra desenhado.

## Conjuntos modelados (Parte 3B1)
- **XRecord `ARMADURA_CONJUNTOS`** no dicionário `TRSUL_CIVIL`, esquema 1 (código 70 = 1 na primeira entrada). As
  demais entradas são linhas de texto (código 1): `H|maior_pos|maior_id` (sempre a primeira) e uma `J|…` por conjunto,
  com os campos separados por `|`: `J|id|pos|aço|bitola_mm|uso|cotas|desvios|gancho_início|gancho_fim|origem|eixo_x|eixo_y|início|passo|n|cobrimento`
  (`uso` = `B` barra ou `E` estribo; números com a precisão de ida e volta). Sem o XRecord, o registro é vazio. Esquema
  diferente de 1 dá «esquema de conjuntos <v> desconhecido (esperado 1)»; linha que não se lê dá «registro de conjuntos
  ilegível (<motivo>)».
- **XRecord `ARMADURA_CONJUNTOS_JANELA`** (Parte 3D1, `conjunto_janela.rs`): no `TRSUL_CIVIL`, esquema 1 (código 70 = 1
  na primeira entrada, como o registro), e uma linha de texto `W|id|campos|alvo|ref|ancora` por conjunto, com o mesmo id do
  registro. Guarda o que foi digitado e clicado no lançamento, para a edição (Parte 3D2) reabrir a janela:
  - `campos`: os valores da janela (Choice pelo índice, Text pelo texto), `chave=i:<índice>` ou `chave=t:<texto>`,
    separados por `;`, em ordem alfabética da chave. Em chave e texto, `%`, `|`, `;`, `=` e quebras de linha vão como
    `%25`, `%7C`, `%3B`, `%3D`, `%0A`, `%0D`.
  - `alvo`: `P,x,y,z` (ponto de inserção, por cotas) ou `L,<handle em hexadecimal>,x,y,z` (lado clicado e ponto do clique,
    no contorno).
  - `ref`: `-` ou `rx,ry,ax,ay,ux,uy,cota` (a referência do corte vertical usada no lançamento; `-` no plano «no lugar»
    e no modo por cotas).
  - `ancora` (Partes 3D2 e 3D3): `-` (por cotas) ou `lado,0|1,vertices,vertice,0|1`, tudo medido no contorno limpo (sem
    vértice repetido seguido): o lado de referência (a partir de 0), `1` quando o clique ficou na metade do lado perto
    do vértice inicial (`0`: perto do fim), o número de vértices, o vértice mais perto do clique (onde o estribo começa)
    e `1` quando o contorno é anti-horário. Linha com outro número de campos (inclusive a âncora de 3 itens, da 3D2,
    que nunca foi publicada) é ilegível. No formato Livre a âncora é fixa, `0,1,<vértices da linha limpa>,0,0`, e a
    edição não a usa enquanto o formato for Livre.
  - Número com `{}` (ida e volta exata); número que não é finito é recusado, na escrita e na leitura.
  - `TRS_BARRA` acrescenta a linha do conjunto novo e tira as linhas de ids que não estão mais no registro.
    `TRS_CONJUNTOAPAGAR` (apagar e limpeza) regrava sem os ids que saíram. Esquema diferente de 1, ou cabeçalho sem
    esquema, é erro no molde do registro: «dados da janela ilegíveis (<motivo>)». Sem XRecord, a lista é vazia. Uma linha
    ilegível não impede a leitura: a leitura pula a linha e conta. Os lançamentos, as edições e os apagares regravam as
    linhas legíveis e tiram a ilegível. Avisam quantos conjuntos perderam os dados da janela («…: aviso: <k>
    conjunto(s) perderam os dados da janela (linha ilegível) e não poderão ser editados») só pelas linhas ilegíveis de
    conjuntos que continuam no registro (ou de linhas sem id legível): a linha de um conjunto já apagado não conta.
- **Carimbo XDATA `CONJUNTO`**: `[String("CONJUNTO"), Integer16(1), String(id)]`, app `TRSUL_CIVIL`, em cada
  `Polyline3D` do conjunto. O id nunca é reaproveitado (`maior_id` não desce ao remover).
- **Numeração (N)**: um conjunto novo leva o N de outro conjunto com a mesma chave (aço, bitola, uso, cotas, desvios e
  ganchos). Senão, leva o maior entre `maior_pos` (não desce ao remover), o maior N da
  lista do Revit e o maior N dos conjuntos, mais um. Por isso um N apagado não volta.
- **ERASE e COPY não mudam a lista.** Apagar as barras pelo ERASE comum deixa o conjunto no registro e na lista;
  a cópia de uma barra leva o XDATA e entra na contagem do conjunto. `TRS_LISTAFERROS` avisa quando a contagem não
  bate: «TRS_LISTAFERROS: aviso: conjunto N<pos> (id <id>): <k> barra(s) no registro e <m> no desenho», e depois a
  linha «a lista segue o registro; para tirar um conjunto sem barras, rode TRS_CONJUNTOAPAGAR e tecle Enter sem
  selecionar nada». Com mais de 10 conjuntos nessa situação, saem 9 linhas e «e mais <x> conjunto(s)».
- **Piso da lista do Revit**: a reimportação do IFC (`TRS_ARMADURAIFC`) e a posição avulsa (`TRS_POSICAOAVULSA`) numeram
  as posições novas a partir de `max(maior N da lista, maior_pos do registro) + 1`, para não repetir o N de um conjunto.
  A lista do Revit (`ARMADURAS`) não muda de formato.
- **Lista completa** (`conjunto_dwg::ler_lista_completa`): a lista do Revit mais uma posição por N dos conjuntos, em
  ordem de N; a quantidade é a soma dos n de cada N; o comprimento unitário é o do eixo arredondado ao cm. Um N de
  conjunto que já existe na lista do Revit dá «lista de armaduras inconsistente». Sem `ARMADURAS` e sem conjunto, vale a
  mensagem de sempre de cada comando.
  - Leem a lista completa: `TRS_LISTAFERROS`, `TRS_CHAMADAS`, `TRS_BIMPRANCHA` (o Quadro Resumo), `TRS_EXPORTARIFC`
    (pelos conjuntos de `conjuntos_ifc::conjuntos_do_desenho`; a lista do Revit entra só na opção «Todas»; um registro
    ilegível sai como erro e nada é gravado) e os comandos de corte (`armadura_corte_comando::ler_lista`).
  - Não leem: `TRS_ARMADURA3D`, que segue só com as barras do Revit (as modeladas já estão desenhadas pelo `TRS_BARRA`).
- **Distribuição** (`TRS_BARRA` com peça; biblioteca `aco_lista::encosto::distribuir`): `D = peça − 2·cobrimento − Ø`.
  Com espaçamento máximo `s`, `n = teto(D/s) + 1`; com quantidade `n`, o passo é `D/(n − 1)`. O eixo da 1ª barra fica a
  `cobrimento + Ø/2` da face inicial da peça. As barras repetem em +Z (w = eixo_x × eixo_y) a partir do ponto clicado, a
  cada passo; com uma barra só, passo zero. Teto de 10 000 barras por conjunto. Ex.: peça 3 m, cobrimento 5 cm,
  espaçamento 15 cm, Ø12,5: `D` = 288,75 cm, `n` = 21, passo 14,4375 cm, 1ª barra em z = 0,05625 m, última em 2,94375 m.
- **`TRS_CONJUNTOAPAGAR`** (`conjunto_apagar.rs`): com barras selecionadas antes do comando, usa-as; sem seleção, abre
  a seleção («TRS_CONJUNTOAPAGAR: selecione barras dos conjuntos a apagar e tecle Enter») e termina no Enter, por um passo
  interno `TRS_CONJUNTOAPAGAR_EXECUTAR` com prazo de 10 s. Só o carimbo `CONJUNTO` conta: uma barra de outra classe
  com o mesmo número não é apagada. Para cada id de conjunto da seleção, as barras do desenho com esse id saem primeiro,
  num grupo «TRSul: apagar conjunto»; só então o conjunto sai do registro, e o registro é gravado. Se o desenho recusa
  alguma barra (camada travada), o registro não muda e o erro diz quantas foram recusadas: «TRS_CONJUNTOAPAGAR: o
  desenho recusou apagar <n> barra(s) (camada travada?); nada mudou no registro». Se alguma barra já saiu nessa volta
  (ou se a gravação do registro falha depois de as barras saírem), o erro acrescenta «; <s> barra(s) já saíram do
  desenho: desfaça (undo) para trazê-las de volta». As que saíram ficam apagadas até o desfazer, e o aviso de contagem
  de `TRS_LISTAFERROS` mostra a diferença. Id que não está no registro (cópia órfã) só tem as barras apagadas.
  Mensagem: `TRS_CONJUNTOAPAGAR: 1 conjunto(s) apagado(s) (N2), 2 barra(s)
  do desenho` (N distintos em ordem; sem conjunto, sai sem o trecho entre parênteses).
  **Apagar uma cópia de barra apaga o conjunto inteiro**: uma cópia (COPY) leva o carimbo `CONJUNTO` do original, e
  `TRS_CONJUNTOAPAGAR` apaga o conjunto pelo id. Saem o original e todas as cópias, e o conjunto sai do registro. A
  mensagem conta todas as barras que saíram (por exemplo, `42 barra(s)` depois de uma cópia de um conjunto de 21).
  Os dados da janela desse conjunto saem também; se regravá-los falha, sai o aviso «TRS_CONJUNTOAPAGAR: aviso: os dados
  da janela não foram atualizados (<motivo>); o apagar vale».
- **Limpeza de conjunto sem barras**: sem barra de conjunto na seleção (ou com a seleção vazia, tecle Enter), o
  comando tira do registro os conjuntos que não têm nenhuma barra no desenho: `TRS_CONJUNTOAPAGAR: 1 conjunto(s) sem
  barras tirado(s) do registro (N1)`. Se não há nenhum, o erro é «TRS_CONJUNTOAPAGAR: nenhuma barra de conjunto
  selecionada e nenhum conjunto sem barras no registro». Essa limpeza não apaga nenhuma barra, e tira também os dados
  da janela dos conjuntos tirados.
- **`TRS_CONJUNTOSINCRONIZAR`** (Parte 3D1, `conjunto_sincronizar.rs`): redesenha as barras a partir do registro, para
  consertar barras apagadas, copiadas ou movidas à mão. Pede a seleção como o `TRS_CONJUNTOAPAGAR` (passo interno
  `TRS_CONJUNTOSINCRONIZAR_EXECUTAR`, prazo de 10 s). Alvos: os conjuntos das barras selecionadas; sem nenhuma barra de
  conjunto na seleção (Enter sem nada, ou seleção de outras entidades), **todos** os conjuntos do registro. Para cada alvo
  que está no registro, apaga todas as barras do desenho com o carimbo desse id (cópias inclusive) e cria as `n` barras de
  novo, com a camada e o carimbo do `TRS_BARRA` (a mesma função `entidades_do_conjunto`). Tudo num grupo de desfazer,
  «TRSul: sincronizar conjuntos». **O desenho segue o registro**: o registro não muda. Não segue uma mudança do contorno
  (a polilinha que a peça usa): isso é da edição (Parte 3D2).
  - Se a base recusa apagar barras (camada travada), o conjunto não é redesenhado e conta como recusado. Se a base recusa
    criar, as barras criadas saem de novo e o conjunto também conta como não redesenhado.
  - Ids selecionados que não estão no registro (órfãos) não são tocados: são contados e a mensagem manda usar
    `TRS_CONJUNTOAPAGAR` para eles.
  - Mensagem: `TRS_CONJUNTOSINCRONIZAR: 1 conjunto(s) redesenhado(s), 21 barra(s)`, com, quando há, `; <r> conjunto(s)
    não redesenhado(s): o desenho recusou apagar barras (camada travada?)`, `; <s> barra(s) já saíram do desenho: desfaça
    (undo) para trazê-las de volta` (barras de conjuntos que ficaram sem redesenho), e `; <o> barra(s) de conjunto fora do
    registro (use TRS_CONJUNTOAPAGAR)`.
  - Registro vazio: erro «TRS_CONJUNTOSINCRONIZAR: o desenho não tem conjuntos modelados». Registro ilegível: erro com o
    motivo, e nada muda.
- **`TRS_CONJUNTOEDITAR`** (Parte 3D2, `conjunto_editar.rs`): o clique numa barra de um conjunto (com `needs_object_pick`)
  abre a janela do `TRS_BARRA` com o que foi digitado no lançamento, lido de `ARMADURA_CONJUNTOS_JANELA`. O usuário muda o
  que quiser (bitola, cotas, ganchos, cobrimento, peça, espaçamento, quantidade, formato) e o conjunto é refeito no mesmo
  lugar. Três passos: `TRS_CONJUNTOEDITAR` (clique na barra), `TRS_CONJUNTOEDITAR_JANELA` e `TRS_CONJUNTOEDITAR_EXECUTAR`
  (internos, com o prazo de 10 s entre os saltos, como os outros comandos de conjunto; a janela pode ficar aberta o tempo que
  o usuário quiser).
  - **O que se edita**: tudo o que a janela do `TRS_BARRA` tem. **O que não se troca**: o modo (por cotas ou no contorno)
    e o plano (no lugar, ou corte vertical; a nova e a mesma referência contam como corte vertical). Trocar um deles dá
    «o lançamento (modo e plano) não se troca na edição; apague e lance de novo». No corte vertical vale sempre a referência
    guardada no lançamento: o campo «cota real» da janela é ignorado.
  - **Contorno**: o conjunto segue a polilinha do lançamento (pelo handle guardado) e a âncora guardada: o lado de
    referência, a metade do lado em que o clique ficou, o vértice mais perto do clique, o número de vértices e o sentido
    do contorno no lançamento. Se um vértice mudou de lugar, a barra segue o contorno novo, no mesmo lado. Se o número
    de vértices mudou (vértice acrescentado ou retirado), a edição recusa com «o contorno mudou de número de lados desde
    o lançamento; apague o conjunto e lance de novo», e nada muda. Se o contorno foi invertido (a polilinha foi revertida
    com REVERSE, por exemplo), a edição recusa com «o contorno foi invertido desde o lançamento; apague o conjunto e lance
    de novo». Limitação: vértice tirado e outro posto em seguida (o número fica igual e a ordem muda) não é detectado;
    só a contagem e o sentido são conferidos. Se a polilinha sumiu, ou deixou de ser fechada de lados retos, o erro é «o contorno do conjunto não existe
    mais ou não serve (…); apague e lance de novo». Trocar o formato no contorno (por exemplo, de U para L) usa a âncora:
    sai o que um lançamento novo daria com o mesmo clique original. Para Reta, L e U, o lado guardado (a metade em que o
    clique ficou); para o estribo, o vértice guardado. Assim, a edição sem mudança de nada dá sempre a mesma barra, e o
    estribo começa no mesmo canto em qualquer formato de contorno (trapézio, L, T, triângulo).
  - **Formato Livre** (Parte 8A): a polilinha tem de estar aberta, e a edição a relê inteira, sem a âncora: vale vértice
    movido, acrescentado ou tirado, e a polilinha revertida. Trocar de Livre para outro formato, ou o contrário, só serve
    depois de fechar ou abrir a polilinha; senão sai «o contorno do conjunto não existe mais ou não serve (…)», e nada muda.
  - **Número N**: o id não muda. O número fica se só este conjunto o usa ou se a barra não mudou; passa ao número de
    outro conjunto igual, se a nova forma já existe; senão ganha número novo (regra da biblioteca, `substituir`).
  - **Desfazer**: a edição é um só grupo de desfazer («TRSul: editar conjunto»): um desfazer volta ao conjunto anterior,
    barras, registro e dados da janela. Uma mudança de vértice feita antes da edição não é desfeita por ele.
  - **Erros sem mudança**: objeto que não é barra de conjunto («o objeto clicado não é barra de conjunto»); barra órfã
    (o conjunto saiu do registro: «use TRS_CONJUNTOAPAGAR»); conjunto sem linha da janela («não guarda os dados da
    janela», lançado por versão anterior); linha da janela do próprio conjunto ilegível («os dados da janela do conjunto
    N<pos> estão ilegíveis; apague e lance de novo»; linhas ilegíveis de outros conjuntos não impedem a edição); registro
    ilegível, com o motivo; camada travada («o desenho recusou apagar k
    barra(s) (camada travada?); nada mudou no registro», com o complemento de quantas já saíram, se houver).
  - **Falha depois de apagar** (criar barras ou gravar o registro): a mensagem traz o motivo e «desfaça (undo) para
    voltar ao conjunto anterior». Falha só nos dados da janela é aviso: a edição vale.
  - **Dados da janela**: depois da edição, a linha `W|` do conjunto guarda os campos novos, o mesmo alvo, a referência e
    a âncora. Conjuntos sem essa linha (antes da Parte 3D1) não se editam.
  - **Mensagem**: a mesma linha do `TRS_BARRA` para o conjunto novo, com o prefixo `TRS_CONJUNTOEDITAR` (por exemplo
    `TRS_CONJUNTOEDITAR: N1, 30 × U Ø12.5 CA-50, …`), e o aviso de folga quando couber.
  - **De onde vem**: no Revit era selecionar o vergalhão e mudar as propriedades (a confirmar com o Edsãn).
- **De onde vem**: no Revit, o conjunto de vergalhões com "Espaçamento máximo" ou "Número fixo" (nomes a confirmar com o Edsãn).

## Converter barras do Revit (`TRS_ARMADURACONVERTER`, Parte C2)

- **O que faz**: transforma as barras que vieram do Revit (posições da lista, desenhadas pelo `TRS_ARMADURA3D`) em
  conjuntos modelados do TRSul, por posição inteira, sem mover barra e mantendo o N. As barras do Revit das posições
  convertidas saem do desenho, e os conjuntos entram na lista de ferros e no IFC como qualquer conjunto.
- **Comando**: com barras selecionadas, converte as posições delas. Sem seleção, pede «TRS_ARMADURACONVERTER: selecione
  barras do Revit a converter e tecle Enter (Enter sem seleção = todas)». Alvos: as posições dos carimbos `ARMADURA_3D`
  da seleção; seleção vazia: todas as posições não avulsas. Seleção com entidades e nenhuma barra do Revit: erro
  «nenhuma barra do Revit na seleção (TRS_ARMADURA3D desenha as barras); nada mudou». Barra de posição que não está na
  lista: contada e ignorada («<k> barra(s) de posição fora da lista»).
- **O que fica como barra do Revit**: a posição que a conta recusa (arco, sem eixo, desvio acima da tolerância, barra não
  plana, ajuste VAR., avulsa). A mensagem diz o motivo: «N61 fica como barra do Revit: a barra não é plana». Se nenhuma
  posição converte, erro «nenhuma posição convertida; nada mudou».
- **Undo**: tudo num grupo de desfazer «TRSul: converter barras do Revit». Um undo volta às barras do Revit. Se a base
  recusar apagar (camada travada), nada muda no registro. Falha no meio: a mensagem traz o motivo e «desfaça (undo) para
  voltar às barras do Revit». As barras são desenhadas mesmo que as do Revit não estivessem no desenho.
- **Gravação**: marcas (abaixo), registro de conjuntos, lista de ferros e dados da janela. A janela do convertido tem alvo
  `R`: o conjunto não tem lugar clicado, e a pose é a do registro. `TRS_CONJUNTOEDITAR` edita o conjunto convertido (abaixo,
  «Editar conjunto convertido»). Antes de gravar, o `compor` tem de dar certo e o nº de barras tem de ser o mesmo de
  antes; senão erro e nada muda.
- **Marcas `ARMADURA_CONVERTIDOS`**: XRecord no dicionário `TRSUL_CIVIL`, código 70 = 1 e uma linha `V|…` por conjunto do
  Revit convertido (ids dos conjuntos do TRSul, N do Revit, aço, bitola, comprimento unitário, nº de barras, caixa,
  centro, pontas e espalhamento; formato em `aco_lista.md`). Marca viva é a que tem algum id no registro. Toda gravação
  tira as mortas. Marca de conjunto apagado inteiro não vale: a barra do Revit volta na reimportação (parte apagada, abaixo,
  não tira a marca). Outro esquema ou linha ilegível: erro «marcas de conversão ilegíveis (<motivo>)», e nada muda.
- **Reimportação do IFC do Revit**: com IFC de N não gravado, os conjuntos que casam com marca viva saem da lista antes da
  mescla, para não dobrar o aço: «<k> conjunto(s) do IFC já convertido(s) para o TRSul: não importado(s) de novo». Marca
  viva que não casa (o Revit mudou ou tirou a barra) vira aviso com os N, «aviso: <k> conjunto(s) convertido(s) não
  está(ão) igual(is) no IFC (N5, N7): …», e a barra do TRSul fica como estava. Casa pelo aço, bitola, comprimento unitário,
  nº de barras, caixa, centro, espalhamento e pontas, a 1 mm; o N não conta. Entre os livres que casam, pega o de centro
  mais próximo. O IFC com todas as barras convertidas grava a lista vazia (mais as avulsas) e não diz que o IFC não tem
  armaduras. Com N gravado (o IFC do próprio TRSul), a conta de N já tirou os lançados, e a marca que não casa não sai
  como aviso. Se um conjunto do N foi editado ou apagado depois de exportar, os outros, iguais no desenho, saem do
  arquivo («<k> conjunto(s) do arquivo já estão iguais no desenho: não importado(s) de novo»); só entra a versão antiga do
  que mudou, com o aviso de que o aço pode ter dobrado.
- **Parte apagada de conjunto convertido**: apagar só parte dos conjuntos de uma conversão (`TRS_CONJUNTOAPAGAR`)
  não traz a barra do Revit de volta, e a reimportação diz «aviso: parte de um conjunto convertido foi apagada (N5) e não
  volta; para a barra do Revit voltar, apague o conjunto inteiro». Apagar o conjunto inteiro tira a marca, e a barra do
  Revit volta.
- **Ordem de gravação**: marcas, depois registro, depois lista. Falha nas marcas não grava registro nem lista.
  Falha na criação das barras do TRSul apaga as que já foram criadas; se a base não apagar algumas, a mensagem diz
  quantas ficaram no desenho sem conjunto. Saída com barras do Revit já apagadas marca o desenho como sujo, mesmo
  quando a falha vem depois.
- **Conjunto irregular vira vários**: no Revit há conjuntos de passo irregular, e a conversão divide cada um em 2 ou 3 de
  passo regular. Assim, um conjunto do Revit pode virar mais de um conjunto do TRSul, e o corte (uma chamada por conjunto)
  ganha chamadas com as mesmas barras. No SFQ, o corte em planta z = 3 vai de 205 para 219 chamadas (N41 +2, N52 +4,
  N56 +8), com os mesmos 1140 pontos cortados e as mesmas 1040 barras em vista.
- **Mensagens** (infos, nesta ordem): `TRS_ARMADURACONVERTER: <p> posição(ões) convertida(s), <c> conjunto(s), <b>
  barra(s), <m> m, <kg> kg`; «N5: <k> barra(s) têm outra dobra e viraram N68»; «N5 passou a ser N7 (barra igual já
  lançada)», com todos os N de destino («N7, N8») quando há mais de um; «N5: comprimento de 300 para 301 cm
  (arredondamento)»; «N5: cota B de 364 para 365 cm (arredondamento)»; «peso total da lista: <antes> → <depois> kg»,
  quando o peso muda mais de 0,005 kg. Cada tipo com no máximo 10 linhas e «e mais <k>».
- **Editar conjunto convertido (`TRS_CONJUNTOEDITAR`)**: o conjunto convertido tem a janela com os dados da receita e
  se edita como o do TRSul. Regras (`conjunto_editar_registro.rs`):
  - Modo, plano e cota de referência não se trocam: a mensagem manda apagar e lançar de novo.
  - Livre mantém a geometria do registro; gancho num Livre dá «o formato Livre não usa gancho». A janela não
    conta os ganchos no formato, e mostra U também para a barra em Z (3 cotas, cantos de 90° para lados opostos), que a
    lista chama de Livre; mudar uma cota mantém o Z.
  - Trocar o formato (Reta, L, U, Estribo) remonta a receita: letras que não mudaram ficam com as cotas do registro, e o
    sinal do desvio antigo vale.
  - Mesmo formato: só as cotas que mudaram são trocadas; ganchos são recalculados se gancho ou bitola mudam.
  - Lugar: se a 1ª cota muda e a forma tem canto antes e depois, o 1º canto fica parado e a ponta inicial anda. Na reta
    (ou de reta para outro formato, e o contrário), a ponta inicial fica.
  - Distribuição: refeita só se peça, espaçamento, quantidade ou cobrimento mudaram; quantidade mudada vale sobre o
    espaçamento; quantidade apagada deixa valer o espaçamento, e espaçamento apagado, a quantidade. Número igual com
    outra escrita («15» e «15,0») não é mudança. A peça digitada vale para a bitola nova. A 1ª barra não sai do lugar, e
    as outras vão para o lado das demais. O campo «peça» é o vão entre a primeira e a última barra mais o diâmetro, e o
    cobrimento começa em 0: depois de cada edição a janela volta a mostrar o vão real, o espaçamento real e o cobrimento
    0, e não o que foi digitado.
  - Cada conjunto de um convertido irregular (um por trecho de passo regular) se edita sozinho.
- **Testes**: `armadura_converter::testes` (com `FakeHost`: seleção, recusas de apagar e de criar, reimportação, marcas
  ilegíveis, janela). Roteiro `scripts/plugin_armaduras.py`: A70 (IFC sintético: converte, undo, refaz, reimporta e
  `TRS_CONJUNTOAPAGAR` num convertido) e A71 (só com `TR_GABARITO_SFQ_IFC`: 66 posições, 546 conjuntos, 7.438 barras;
  corte com 203 a 205 chamadas antes e mais 12 a 16 depois; 7.694 barras e 41.591,30 kg depois de salvar, reabrir e
  reimportar). A72 (edição do convertido: sem mudança o registro, as barras e a janela ficam iguais; espaçamento 5 cm;
  bitola Ø10, cada uma com undo; reimportar não traz a barra do Revit de volta) e A73 (só com `TR_GABARITO_SFQ_IFC`:
  exporta o IFC do TRSul antes de converter, converte, reimporta; 7.438 + 256 = 7.694 barras e kg ±0,02 do 41.591,30), e
  A74 (só com `TR_GABARITO_SFQ_IFC`: exporta o IFC do TRSul depois de converter, edita a bitola de um conjunto da N59 e um
  da N46, com undo de uma edição antes; reimporta: entram só as barras dos dois, com o aviso de aço em dobro). Rodar A72 a
  A74 com `--casos A72,A73,A74`.

## Testes
- Conversões de leitura e escrita com documentos montados em memória.
- Roteiro da cava: `scripts/plugin_cava.py` (C1 a C9, no CAD de verdade). Entra no `ci.sh` com `OCS_BIN`, depois de
  `plugin_acessos.py`, com `--cli`. Sai 0 só com C1 a C9 `PASSA`. Não usa comandos `TRS_SONDA_*`: roda com o plugin
  sem `--features sondas`. Rodar à mão: `xvfb-run -a python3 -I scripts/plugin_cava.py --bin <OpenCADStudio>
  --lib <libtrsul_civil_plugin.so> --cli <trsul-civil> [--tempo 60]`. Confere a conta da cava de um semicírculo
  com cordas digitadas pela CLI (`trsul-civil cava`) e o retângulo 30 x 10 pela mesma CLI.
- Os comandos são exercitados pela automação da base (`--serve`), em tarefa de CI
  separada, porque precisam do binário da base.

## Pranchas automáticas (`TRS_PRANCHAS`, Parte 3)
- Módulo puro `folhas.rs` (sem `HostApi`): `formato` (`A1` 841×594 mm / útil 811×574 mm / planta 801×289 mm / perfil 801×200 mm; `A3` 420×297 mm / útil 390×277 mm / planta 380×112 mm / perfil 380×80 mm), `folhas_de_planta` (sobreposição padrão 20 m) e `grade_de_secoes` (célula com +10 m largura e +16 m altura como `TRS_SECOES`).
- Comando `TRS_PRANCHAS` (janela) + `TRS_PRANCHAS_EXECUTAR`:
  - Parâmetros persistidos no XRecord `TRSUL_CIVIL/PRANCHAS` (esquema 1, `chave = valor`).
  - Desenha no modelo em `TRS-PRANCHA-PERFIL` e `TRS-PRANCHA-SECOES` sem alterar `TRS_SECOES` nem `TRS_CANALDESVIO`.
  - Exagero vertical do perfil variável (`folhas.rs`, `exagero_que_cabe`): o maior de `[10, 5, 2, 1]` tal que `faixa de cotas · e + 2 · 5 m <= altura da vista` (a altura da vista do perfil é `200 mm · escala / 1000`). O título diz `(exagero vertical {e}x)`. Se nem com 1x couber, o perfil sai cortado. Avisos por folha: `TRS_PRANCHAS: folha i: o perfil não cabe com exagero 10; usado {e}x` (exagero menor que 10) e `... sai cortado; use uma escala menor` (cortado). Espaçamento por janela (não pelo quadro): a janela do viewport de cada perfil tem `vh = 200 mm · escala / 1000` de altura e o quadro fica centrado nela; cada faixa de perfil tem altura `max(vh, altura do quadro)` e as faixas ficam 20 m afastadas, para as janelas não se tocarem nem mostrarem o perfil vizinho. A 1ª janela de seções fica 20 m abaixo da faixa do último perfil (sem perfis, abaixo do topo de referência dos perfis), com altura `vh = 499 mm · escala_secoes / 1000`, e cada folha seguinte desce `vh + 20 m`.
  - Viewports: o centro do modelo vai em `view_target` e `view_center` fica zerado, como o ALIGNSPACE (a planta gira `twist_angle = -θ` do trecho; o perfil e as seções têm giro 0). Os viewports do papel ficam em y = 10 + 65 + 5 mm para o perfil e 290 mm para a planta (recuo de 5 mm da moldura).
  - Cria layouts `TRS-PP-01...` e `TRS-SE-01...`, ajusta página, cria `Viewport`s com `owner_handle = layout.block_record` e desenha o carimbo isolado (`180 x 60 mm` em `TRS-PRANCHA-CARIMBO` com `"folha i de N"`).
  - Limite de 200 folhas por rodada (`MAX_FOLHAS`, conferido antes de alocar a lista de trechos da planta); reexecução limpa layouts `TRS-PP-*`/`TRS-SE-*` e entidades `PRANCHA_*` dentro do grupo de desfazer `"TRSul: pranchas"`.
  - Exporta PDF multipágina `<desenho>-pranchas.pdf` via `-PUBLISH "<caminho>" <layouts>`. Antes apaga o PDF antigo (se não der para apagar, erro e nenhum `-PUBLISH`). Só anuncia `PDF gravado em …` quando o arquivo existe depois do comando: erro do `-PUBLISH` (`outcome.error`) vira `TRS_PRANCHAS: falha ao gerar PDF: …`, e sem arquivo, `TRS_PRANCHAS: o -PUBLISH terminou sem gravar …`. Desenho nunca salvo cria as folhas, não gera PDF e avisa `TRS_PRANCHAS: aviso: o desenho ainda não foi salvo; …`.
- Aba `Usina`: grupo `Pranchas` com botão `Pranchas` (`TRS_PRANCHAS`, ícone `icones/pranchas.svg`). Aliases `CREATEVIEWFRAMES` e `CREATESHEETS` em `trsul.pgp`.
- Roteiro de integração: `scripts/plugin_pranchas.py` (P1–P6), chamado pelo `ci.sh` quando `OCS_BIN` está definido. Usa só as ops da automação (`start`, `action`, `history`, `state`, `new`, `save`, `layouts`, `cancel`) no molde de `plugin_canal.py`; `submit` é valor de `action`. Antes de cada submit fixa na janela `formato=0` (A1), `escala_planta=500`, `escala_secoes=200` e `gerar=0` (tudo). No P1 e no P2 confere a linha `PDF gravado em` e que nenhuma linha nova do history contém `TRS_PRANCHAS:` com erro (`falha`, `não foi possível`, `terminou sem gravar`). Confere a contagem de `TRS-PP-*` com a fórmula F (`n_pp` da mensagem final = fórmula, e número de layouts = `n_pp`) e a de `TRS-SE-*` com o `n_se` da mensagem final `(… planta/perfil, S seções)`. A conta G (seções por folha) não trava o caso: o número de seções sai só como evidência, e o cálculo à mão vai no relatório. Confere também o PDF (`%PDF`, uma página por layout) e o tempo de cada submit (limite 30 s). `--guardar-pdf <caminho>` copia o PDF da P1 para conferência.

## Família de folhas e registro da prancha de fôrma (Etapa 2C2, Partes B1, itens 1 a 3)

**Selo comum.** `DadosSelo.prancha` é `FolhaDoSelo<'a>` (nome, formato, título, desenho, data, observações e `revisoes`
emprestados), com `From<&PranchaGravada>`. A armação e a montagem passam `prancha.into()`; o desenho não mudou.

**Família de folhas** (`prancha_familia.rs`). `Familia { prefixo, classe_prancha, classe_janela }` com duas constantes:
`ARMADURA` (`TRS-ARM-`, `ARMADURA_PRANCHA`, `ARMADURA_PRANCHA_JANELA`) e `FORMA` (`TRS-FOR-`, `FORMA_PRANCHA`,
`FORMA_JANELA`; ainda sem uso de produção, por isso `allow(dead_code)`). As funções que antes eram de `prancha_registro`
e `prancha_desenho` recebem `&Familia`: nome e índice da folha, criação e ajuste da página do layout, tirar as folhas que
sobram, carimbo, `e_nossa`, entidades e blocos com as nossas, `conferir_folhas_livres(f, host, ja_gravada, ..)`,
`janelas_movidas`, `apagar_nossas_entidades`. A pintura em preto recebe a lista de camadas e prefixos
(`camadas_para_preto`, `gerar_pdfs`). `prancha_desenho` chama tudo com `&ARMADURA`, sem mudança de comportamento.
Limite: `TRS-FOR-` com o slug mais longo cabe no mesmo limite de nome de layout de `TRS-ARM-` (teste
`nome_da_folha_com_o_slug_maximo_cabe_no_limite_do_layout`). Testes: uma prancha «P1» nas duas famílias não se vê nem se
apaga pela outra (`prancha_familia/testes.rs`).

**Registro `FORMA_PRANCHAS`** (`forma_prancha_registro.rs`, dicionário `TRSUL_CIVIL`, ao lado de `ARMADURA_PRANCHAS`, que
não muda). Esquema 1, código 70 = 1, depois linhas de texto (código 1):

| Linha | Conteúdo |
|---|---|
| `S` | selo da obra (9 campos, logo após o esquema) |
| `P` | prancha: nome, concreto (id), formato e escala (vazios = automáticos), títulos, data, observações |
| `V` | `planta`, `teto`, `ocultas`, `coordenadas` (S ou N) |
| `F`, `L` | vista frontal e lateral: mostrar, inverter, nome (vazio = automático) |
| `N`, `M` | notas (referência de nível, agressividade, a/c, módulo, tolerâncias) e um `M` por campo livre |
| `G` | corte: letra, olhar (x, y, z) e plano (`olhar · ponto`, no sistema do desenho) |
| `Q` | frente: olhar da frontal (X e Y) |
| `K`, `Y` | centro da marca da peça, e uma linha `Y` por quina |
| `H` | frente da marca (normal X, Y e área), se houver |
| `I` | inserção, se houver |
| `R` | revisão: número, data, descrição, autor |

`V`, `F`, `L`, `N`, `Q` e `K` são obrigatórias uma vez por prancha; a leitura diz «prancha X sem a linha Y» se faltarem.
Números pelo `Display` do `f64` (ida e volta exata). Textos são escapados (`\\` para a barra, `\p` para `|`, `\n` e `\r`
para quebra de linha): a armação não escapa, e aqui a volta tem de ser exata. Linha lógica acima de 60 000 unidades
UTF-16 parte em linhas físicas; a continuação começa com `+` e junta-se sem separador. Erro de leitura diz o número da
linha física (a 1 é o esquema) e o começo da linha. Recusas, antes de gravar ou ao ler: escala fora de
`ESCALA_MIN_COTA..=ESCALA_MAX_COTA`; corte com olhar de módulo não acima de `NULO_VISTA` (1e-12) ou número não finito;
letra repetida na prancha. O nome da prancha não é recusado na gravação nem na leitura: `nome_valido` (as regras da
armação) é um auxiliar para o comando de fôrma (Parte B2), que deve chamá-lo antes de gravar.

**Padrões.** Notas: tolerâncias «NBR 14931», o resto vazio. Vistas: planta, frontal, lateral, ocultas e coordenadas
ligadas; só o teto desligado (`VistasGravadas::default`). `obra_padrao(host)`: a do `FORMA_PRANCHAS` se tem algum campo
preenchido (espaços não contam); senão a do `ARMADURA_PRANCHAS` com a mesma regra; senão a obra vazia. Registro que não se
lê conta como vazio, sem erro.

## Prancha de fôrma: desenho no CAD (Etapa 2C2, Parte B2; `forma_prancha_desenho.rs`, `forma_prancha_entidades.rs`)

Funções para a 2C3 (a janela e os comandos do usuário ainda não existem): `sugestao(host, alvo)` (prancha nova com os
cortes sugeridos marcados, letras A, B, C; não grava), `executar(host, comando, &PedidoForma)` (desenha ou redesenha),
`refazer(host, comando, nome, pdf)` e `apagar(host, comando, nome)`.

- **Ordem (D12).** (a) `atualizar_mudados` e `garantir` (cada um com o seu passo de desfazer); (b) planejar só lendo:
  movimento da peça, vistas, folha (`forma_folha::montar`), nome, camada `FOR_*` travada, layout de mesmo nome. Erro aqui
  não muda o desenho; (c) um grupo: registro, camadas e estilos, apagar o que é da prancha, entidades no modelo, folhas,
  janelas e selo; (d) PDF. Erro depois da primeira mudança termina em «; desfaça com U para voltar».
- **Movimento (D13).** `movimento_desde` da marca gravada. `Movida`: cortes e frente giram e andam junto, e a marca nova
  é gravada; aviso informativo com o giro e a distância entre os centros. `MudouNoLugar`: os cortes ficam, a marca nova é
  gravada e o aviso manda conferir. `Incerta`: idem, com o aviso de forma e lugar. `NoLugar`: a marca não é regravada.
  O plano do corte é guardado no sistema do desenho e vira local por `plano_local` na hora de desenhar.
- **Entidades.** Ponto do modelo: `inserção + (folha·(largura do papel + 50) + canto_mm − caixa_mm[0..2] + p)·escala/1000`
  em x, e o mesmo em y sem o termo da folha. Camadas `FOR_CORTE` (0,70), `FOR_VISIVEL` (0,35), `FOR_MARCA` (0,35),
  `FOR_LETRA` (0,25), `FOR_COTA`, `FOR_OCULTA`, `FOR_EIXO`, `FOR_HACHURA`, `FOR_JANELA` (0,18; não planta), cor 7. Linha →
  `LwPolyline` (dois pontos: `Line`); cheio → `Solid` de 3 pontos (repete o 3º); texto → `Text` em `ARM-PRANCHA`, girado
  90° se vertical, altura × escala/1000; hachura → `Hatch` de uma linha a 45° com passo 2 mm de papel; cota →
  `DimensionLinear` com estilo `TRS-FOR-<escala>` (sem ponto nem vírgula no nome: `62,5` vira `TRS-FOR-62-5`),
  texto imposto (`user_text`), posição do texto imposta no meio da caixa, subida de 0,1 mm de papel (regra S1 da
  sonda), linha de cota em `set_offset`.
- **Carimbo.** Toda entidade leva o XDATA `TRSUL_CIVIL` da família `FORMA` (classe `FORMA_PRANCHA` ou `FORMA_JANELA`,
  versão 1, nome) e o `id` do desenho (ou `papel`). Refazer e apagar tiram só o que tem o carimbo desta prancha, no
  modelo e nos layouts; entidade do usuário fica. Entidade copiada com COPY leva o carimbo e some no refazer.
- **Folha.** Uma janela por desenho, travada, centro e tamanho da caixa mais `FOLGA_JANELA_MM` (1 mm, a única definição) de
  cada lado, altura da vista = tamanho × escala/1000. Janela movida pelo usuário: o centro dele vale e o tamanho é o
  novo. Se o desenho agora cai noutra folha, o centro antigo não vale: volta ao automático com o aviso «a janela do
  desenho <id> mudou de folha e voltou ao lugar automático».
- **Avisos e mensagens (2C2 B2 r2).** Os avisos da folha (`folha.avisos`: escala menor que 1:100, Ø sem rótulo, corte
  fora da peça, marca sobreposta) e os do desenho (`pronta.forma.avisos`) saem junto com os do plano. Mensagens: «N
  folha(s), N desenho(s)» (conta janelas, não cortes); apagar: «prancha X apagada». `*mudou` vira verdadeiro só depois da
  primeira chamada que muda o desenho.
- **Correções da 2C2 B2 r2 (A1 a A11).** Papel com escala 1000 (1 unidade = 1 mm): textos de 2,5 e 3,5 mm no papel.
  Selo da obra gravado no registro do refazer (`registro_novo.obra = pedido.obra`). Estilo de cota só o da escala usada
  (`TRS-FOR-<escala>`, por `garantir_estilos_forma(host, &[folha.escala])`; `ESCALAS_DE_COTA` apagada), escala no selo
  com a vírgula da folha (`texto_escala_do_selo`: «1:33,33»). Letras dos cortes sugeridos: conta só os marcados, o primeiro
  marcado é A; base 26 (A…Z, AA, AB…). Tique da cota `TIQUE_COTA_MM` = 1,25 (DIMTSZ: a base traça 2·DIMTSZ = 2,5 mm de ponta a ponta,
  M9; medido no PDF). A janela usa só `FOLGA_JANELA_MM`.
- **Correção 2 (2C2 B2 r3).** Padrão da sugestão: `VistasGravadas::default()` (planta, frontal, lateral, linhas ocultas e
  coordenadas ligadas; teto desligado). Larguras de texto (`aco_lista::forma_folha`, ver a doc dele): título de desenho e
  de quadro com 0,90 por letra, notas, ESC., EL., Ø e letras com 0,80, números de cota e colisões com 0,65.
  Linha oculta tracejada no papel: traço de 2,2 mm e intervalo de 0,55 mm em FOR_OCULTA (0,18), a conta é feita em mm
  de papel e não depende de LTSCALE (`tracos_ocultos`). Mensagem do movimento com vírgula decimal e só o que aparece
  na casa mostrada: «a peça foi girada 30,0° e andou 2,21 m; os cortes foram junto», «a peça andou 5,00 m; …»,
  «a peça foi girada 30,0°; …» (`informe_do_movimento`). UNION: depois dele, refazer dá erro com o nome da peça e manda
  rodar TRS_CONCRETO no sólido novo; com TRS_CONCRETO no sólido de mesmo nome, refazer funciona e diz que a peça mudou
  de forma.
- **PDF.** Família `FORMA`: `<stem>-<slug>.forma.pdf`, nunca o arquivo da armação. Camadas de plotagem em preto.
- **Sonda.** A sonda `TRS_SONDA_FORMAPRANCHA` usada na prova do CAD saiu do repositório; fica em `2c2/sonda-b2.patch`.
- **Correções do passo 0 (2C2 B1).** `Certeza::MudouNoLugar`; a inércia da marca (linha `J` do registro); `EMPATE_MOVIMENTO`;
  PDF da fôrma com `.forma` (`caminho_pdf_prancha`); `obra_padrao` devolve os avisos de registro ilegível; testes de
  tomada e âncora levadas vértice a vértice e da laje nervurada que cresce dois passos.

## Ensecadeira (`TRS_ENSECADEIRA`, `TRS_ENSECADEIRASECOES`, `TRS_ENSECADEIRAVOLUMES`)

Módulos `desenho_ensecadeira`, `ensecadeira`, `ensecadeira_secoes` e `ensecadeira_volumes`.
Os três comandos aparecem no grupo **Desvio** da aba **Usina** (`faixa.rs`): `Ensecadeira`,
`Seções Ensec.` e `Vol. Ensec.`.

### Esquema no XRecord `PROJETO`, camadas e carimbo XDATA
- **Chaves no XRecord `PROJETO`**: várias ensecadeiras podem coexistir no mesmo desenho sob
  `ensecadeira.<id>.*`, preservando o canal e as demais ensecadeiras:
  - `ensecadeira.<id>.nome`, `eixo` (opcional), `cota_crista` **ou** `perfil`, `largura_crista`,
    `afastamento_crista`, `talude_montante`, `talude_jusante`, `material_casca`,
    `espessura_limpeza`, `faixa_busca`;
  - trincheira opcional: `ensecadeira.<id>.trincheira.{largura_fundo, talude, afastamento, material}`;
  - zonas (`1..=8`, em ordem de prioridade): `ensecadeira.<id>.zona.<k>.{nome, material, afastamento, largura_topo, rebaixo_topo, talude_montante, talude_jusante}`.
  - superfícies próprias `ensecadeira.<id>.terreno` e `ensecadeira.<id>.rocha` (ausentes = `superficie.terreno` e `superficie.rocha` do projeto). A janela não altera as superfícies globais do projeto, salvo no projeto novo sem `superficie.terreno`.
- **Camadas**:
  - `TRS-ENSECADEIRA`: planta (bordas da crista, pés de montante e jusante, traços e rótulos de estaca).
  - `TRS-ENSECADEIRA-SECOES`: seções transversais em escala 1:1.
- **Carimbo XDATA (`TRSUL_CIVIL`)**:
  `[String(classe), Integer16(1), String(nome_ensecadeira)]`, com 4º valor `String(estaca_3_casas)`
  quando a entidade pertence a uma estaca específica.
  - Classes da planta (`TRS_ENSECADEIRA`): `ENSECADEIRA_CRISTA`, `ENSECADEIRA_PE`,
    `ENSECADEIRA_ESTACA`, `ENSECADEIRA_ROTULO`.
  - Classes das seções (`TRS_ENSECADEIRASECOES`): `ENSECADEIRA_SECAO_TERRENO`,
    `ENSECADEIRA_SECAO_ROCHA`, `ENSECADEIRA_SECAO_LIMPEZA`, `ENSECADEIRA_SECAO_TRINCHEIRA`,
    `ENSECADEIRA_SECAO_CONTORNO`, `ENSECADEIRA_SECAO_ZONA`, `ENSECADEIRA_SECAO_EIXO`,
    `ENSECADEIRA_SECAO_QUADRO`, `ENSECADEIRA_SECAO_GRADE`, `ENSECADEIRA_SECAO_TITULO`,
    `ENSECADEIRA_SECAO_AREAS`.
  - O redesenho filtra simultaneamente por **classe** e **nome da ensecadeira**, garantindo
    isolamento total entre planta, seções, canal e outras ensecadeiras do mesmo DWG.

### `TRS_ENSECADEIRA`
- Recusa DWG original do Civil 3D (`AECC_*` sem projeto TRSul).
- Janela interativa (`modal_dialog`, campos de texto para evitar limites de `Number`, e `Table` de
  0 a 8 linhas para zonas) pré-preenchida a partir do XRecord `PROJETO`. Guarda o pedido com
  `VALIDADE_PEDIDO` e devolve `CommandStep::Dispatch("TRS_ENSECADEIRA_EXECUTAR")`.
- `TRS_ENSECADEIRA_EXECUTAR` valida os campos, grava as chaves `ensecadeira.<id>.*` no XRecord
  `PROJETO`, calcula o corredor em fio separado com `com_pulso` e desenha a planta na camada
  `TRS-ENSECADEIRA` dentro de um único grupo de desfazer (`TRSul: ensecadeira`). Seções vazias em
  ombreira quebram as polilinhas longitudinais em trechos contínuos.
- Escolha da ensecadeira: com ensecadeiras no desenho, `TRS_ENSECADEIRA` abre antes a lista
  (`TRSul: ensecadeiras do desenho`) com as existentes e `(nova ensecadeira)`; a escolha segue para o
  interno `TRS_ENSECADEIRA_ABRIR`. Sem ensecadeira, a janela abre direto.
- Renomear ensecadeira não é suportado: `TRS_ENSECADEIRA_EXECUTAR` recusa nome diferente do salvo na
  ensecadeira editada e recusa nova ensecadeira com nome de uma existente (nada é gravado).

### `TRS_ENSECADEIRASECOES`
- Se o projeto tem apenas uma ensecadeira, executa diretamente; se tem mais de uma, abre janela de
  escolha (`DialogControl::Choice`) e despacha `TRS_ENSECADEIRASECOES_EXECUTAR` com
  `VALIDADE_PEDIDO`.
- Recalcula sempre a partir do projeto salvo no DWG em fio separado com `com_pulso`.
- Desenha todas as seções em escala 1:1 na camada `TRS-ENSECADEIRA-SECOES` (grade igual a
  `TRS_SECOES`, limite `MAX_SECOES = 2000`): terreno, rocha, limpeza, trincheira, contorno externo,
  zonas hachuradas a partir de `SecaoEnsecadeira::poligonos()` (hachura recusada vira aviso sem
  falhar o comando), eixo, quadro, grade, título e quadro de textos com estaca e áreas em m² com 3
  casas decimais.
- Tudo gravado em um único grupo de desfazer (`TRSul: seções da ensecadeira`).

### `TRS_ENSECADEIRAVOLUMES` e `TRS_ENSECADEIRAVOLUMES_CSV`
- Mesma regra de seleção (direto para 1 ensecadeira; janela de escolha →
  `TRS_ENSECADEIRAVOLUMES_EXECUTAR` para mais de uma).
- Somente leitura do desenho: sem grupo de desfazer, sem `set_dirty` e sem recusa AECC (idêntico a
  `TRS_VOLUMES`).
- Calcula volumes por material (semissoma por estaca) em fio separado com `com_pulso` via
  `civil_cli::ensecadeira_do_projeto`.
- Exibe o painel lateral dedicado `br.trsul.civil.volumes_ensecadeira` (título `"TRSul: volumes da
  ensecadeira"`, largura `600.0`, todas as tabelas travadas com `Enabled(false)`): tabela de totais
  por grandeza, tabelas por estaca (`areas`, `parciais`, `acumulados`) com linha `TOTAL` e corte em
  `MAX_LINHAS_PAINEL = 500` estacas, botão **Exportar CSV** (`TRS_ENSECADEIRAVOLUMES_CSV`) e botão
  **Recalcular** (`TRS_ENSECADEIRAVOLUMES`).
- `TRS_ENSECADEIRAVOLUMES_CSV` grava `<desenho>-ensecadeira-<slug>-volumes.csv` com BOM UTF-8 ao
  lado do DWG; se o desenho ainda não foi salvo, avisa para salvar antes de exportar.

### `TRS_ENSECADEIRA3D`
- Módulo `ensecadeira_3d`. Abre sempre a janela (escolha da ensecadeira e a caixa «Converter em
  sólido (CONVTOSOLID)», desmarcada). Sem ensecadeira no projeto: o mesmo erro do
  `TRS_ENSECADEIRASECOES`, e nada abre.
- O que faz: um corpo 3D por zona (material) em `PolyfaceMesh`, na camada
  `TRS-ENSECADEIRA-3D-<MATERIAL>` (ex.: `TRS-ENSECADEIRA-3D-NUCLEO`). Com a caixa, cada malha passa
  por `CONVTOSOLID`, e o sólido herda a camada e o XDATA.
- Carimbo `TRSUL_CIVIL` (8 valores): `ENSECADEIRA_CORPO3D`, `1`, nome da ensecadeira, estaca inicial,
  material, tipo (`LIGADO` ou `BLOCO`), estaca final e volume da malha (3 casas). A limpeza apaga só
  as entidades com essa classe e esse nome (malha ou sólido); planta, seções, canal e outras
  ensecadeiras ficam.
- Limites: `LIMITE_MALHA = 30 000` vértices por corpo sem converter; `LIMITE_SOLIDO = 4 000` com a
  caixa (a base leva ~27 s para 12 mil vértices no `CONVTOSOLID`). Corpo acima de 32 764 vértices,
  com malha aberta ou com índice fora dos vértices não é desenhado: vira aviso com material e estacas.
- Conversão: `ORCAMENTO_CONVERSAO_S = 200`. O tempo conta do início do comando (cálculo incluído),
  não do início da conversão; passado esse tempo, as malhas restantes ficam em malha, com um aviso
  com a contagem. Se o cálculo já levou mais de 200 s, nenhuma malha é convertida. Falha de uma conversão (erro do
  `CONVTOSOLID` ou do host) deixa só aquela malha, com aviso com material, estacas e o texto do erro.
- Um grupo de desfazer (`TRSul: ensecadeira 3D`): um `undo` desfaz limpeza, desenho e conversão.
- Recalcular a planta (`TRS_ENSECADEIRA`) NÃO refaz o 3D: rode `TRS_ENSECADEIRA3D` de novo.
- Mensagem final: total «N corpos (S sólidos, M malhas)», uma linha por material com volume, os
  avisos (motor, corredor, curva fechada por material, conversão) e «Volume oficial:
  TRS_ENSECADEIRAVOLUMES.».

## Acessos de obra (`TRS_ACESSO`, `TRS_ACESSOSECOES`, `TRS_ACESSOVOLUMES`)

- Armazenamento: cada acesso é gravado em XRecord próprio (`ACESSO_01` a `ACESSO_99`) no dicionário
  `TRSUL_CIVIL`, com o mesmo esquema 1 do `PROJETO` (`tipo = acesso`, `fonte = desenho`, `nome` único).
- Camadas: `TRS-ACESSO` (planta: plataforma, pés, cristas, bermas e estacas), `TRS-ACESSO-SECOES`
  (seções transversais 1:1) e `TRS-ACESSO-ESCAVACAO` (malha 3D, criada desligada).
- Classes XDATA (lista exata de `CONTEXTO_ACESSO`, `desenho_canal.rs`): `ACESSO_PE`, `ACESSO_CRISTA`,
  `ACESSO_BERMA`, `ACESSO_ESTACA`, `ACESSO_ESCAVACAO`, `ACESSO_TERRENO_FINAL`, `ACESSO_SECAO_TERRENO`,
  `ACESSO_SECAO_ROCHA`, `ACESSO_SECAO_FACE`, `ACESSO_SECAO_ESCAVACAO`, `ACESSO_SECAO_REVESTIMENTO`,
  `ACESSO_SECAO_EIXO`, `ACESSO_SECAO_QUADRO`, `ACESSO_SECAO_GRADE`, `ACESSO_SECAO_TITULO`,
  `ACESSO_SECAO_AREAS`. Toda entidade de acesso grava o nome do seu registro (`ACESSO_NN`) no fim do
  registro XDATA `TRSUL_CIVIL`, garantindo que redesenhar um acesso preserve todos os demais no mesmo
  desenho, e o canal (`CANAL_*`) não apaga entidades de acesso nem o contrário.
- Um grupo de desfazer por rodada de `TRS_ACESSO`: a gravação do `ACESSO_NN` e o desenho saem no mesmo
  grupo (um UNDO desfaz os dois). Se o cálculo não sair, o texto digitado é gravado sozinho num grupo
  próprio, para não perder a janela.
- Comandos:
  - `TRS_ACESSO` (internos `TRS_ACESSO_ABRIR` e `TRS_ACESSO_EXECUTAR`): cadastra um novo acesso ou
    edita um existente a partir de superfície TIN, rocha opcional, eixo e perfil nativos do desenho;
    grava `ACESSO_NN` e desenha a planta.
  - `TRS_ACESSOSECOES` (interno `TRS_ACESSOSECOES_EXECUTAR`): desenha as seções transversais do
    acesso escolhido em `TRS-ACESSO-SECOES` (pergunta qual acesso quando há mais de um).
  - `TRS_ACESSOVOLUMES` (interno `TRS_ACESSOVOLUMES_EXECUTAR`): exibe os volumes no painel
    `br.trsul.civil.acesso` e grava `<desenho>-acesso-<slug>-volumes.csv` ao lado do DWG. O slug é o
    mesmo das ensecadeiras e barragens (`slug_do_nome`): "Acesso A" vira `acesso_a`. Dois nomes que
    dão o mesmo slug ("A/B" e "A-B") não podem coexistir, porque gravariam o mesmo arquivo.
- Faixa de opções: grupo `"Acessos"` na aba `"Usina"` com os botões `TRS_ACESSO`, `TRS_ACESSOSECOES`
  e `TRS_ACESSOVOLUMES`.
- Roteiro de integração: `scripts/plugin_acessos.py`, chamado pelo `ci.sh` quando `OCS_BIN` está definido.
## Barragem de Aterro (`TRS_BARRAGEM`, `TRS_BARRAGEMSECOES`, `TRS_BARRAGEMVOLUMES`)

Módulos `desenho_barragem`, `barragem`, `barragem_secoes` e `barragem_volumes`.
Os três comandos aparecem no grupo **Barragem** da aba **Usina** (`faixa.rs`): `Barragem`, `Seções Barr.` e `Vol. Barr.`.

### Esquema no XRecord `PROJETO`, camadas e carimbo XDATA
- **Chaves no XRecord `PROJETO`**: múltiplas barragens podem coexistir no desenho sob `barragem.<id>.*`, isoladas de canal e ensecadeiras:
  - `barragem.<id>.nome`, `eixo` (opcional), `terreno` e `rocha` (superfícies próprias, opcionais), `cota_crista` **ou** `perfil`, `largura_crista`, `afastamento_crista`, `talude_montante`, `talude_jusante`, `material_casca`, `espessura_limpeza`, `faixa_busca`, `na_max` (opcional), `borda_livre_min`;
  - bermas (`berma.<k>.{lado, cota, largura}`), proteções (`protecao.<k>.{lado, espessura (perpendicular à face), cota_minima, material}`), tapete (`tapete.{x_inicio, x_fim, espessura, material}`), trincheira (`trincheira.{largura_fundo, talude, afastamento, material}`), zonas por medidas (`zona.<k>.*`) e zonas por polilinha (`zona_polilinha.<k>.{nome, material, pontos}`).
- **Camadas**:
  - `TRS-BARRAGEM`: planta (crista, pés de montante e jusante, traços e rótulos de estaca).
  - `TRS-BARRAGEM-SECOES`: seções transversais em escala 1:1.
- **Carimbo XDATA (`TRSUL_CIVIL`)**: `[String(classe), Integer16(1), String(nome_barragem)]` (com 4º campo `String(estaca)` nas seções).
  - Planta (`TRS_BARRAGEM`): `BARRAGEM_CRISTA`, `BARRAGEM_PE`, `BARRAGEM_ESTACA`, `BARRAGEM_ROTULO`.
  - Seções (`TRS_BARRAGEMSECOES`): `BARRAGEM_SECAO_TERRENO`, `BARRAGEM_SECAO_ROCHA`, `BARRAGEM_SECAO_LIMPEZA`, `BARRAGEM_SECAO_TRINCHEIRA`, `BARRAGEM_SECAO_CONTORNO`, `BARRAGEM_SECAO_ZONA`, `BARRAGEM_SECAO_EIXO`, `BARRAGEM_SECAO_QUADRO`, `BARRAGEM_SECAO_GRADE`, `BARRAGEM_SECAO_TITULO`, `BARRAGEM_SECAO_AREAS`.

### `TRS_BARRAGEM`, `TRS_BARRAGEMSECOES` e `TRS_BARRAGEMVOLUMES`
- **`TRS_BARRAGEM`**: recusa DWG AECC sem projeto TRSul, abre janela interativa pré-preenchida e despacha `TRS_BARRAGEM_EXECUTAR` (com `VALIDADE_PEDIDO`). A janela não altera `superficie.terreno` nem `superficie.rocha` do projeto (só grava `barragem.<id>.terreno/rocha`); a exceção é o projeto novo, sem `superficie.terreno`, em que o terreno digitado vira a global. Grava `barragem.<id>.*` no XRecord `PROJETO`, calcula o corredor em fio separado com `com_pulso` e desenha a planta na camada `TRS-BARRAGEM` num grupo de desfazer (`TRSul: barragem`).
- **Escolha da barragem**: com barragens no desenho, `TRS_BARRAGEM` abre antes a lista (`TRSul: barragens do desenho`) com as existentes e `(nova barragem)`; a escolha segue para o interno `TRS_BARRAGEM_ABRIR`, que abre a janela com os dados da barragem escolhida (ou com `Barragem N+1` vazia, para nova). Sem barragem, a janela abre direto. Renomear barragem não é suportado: `TRS_BARRAGEM_EXECUTAR` recusa nome diferente do salvo na barragem editada e recusa nova barragem com nome de uma existente (nada é gravado).
- **`TRS_BARRAGEMSECOES`**: escolhe a barragem (direto se houver 1, diálogo de escolha caso contrário), recalcula em fio separado com `com_pulso` e desenha as seções em grade 1:1 na camada `TRS-BARRAGEM-SECOES` (limite `MAX_SECOES = 2000`, grupo de desfazer `TRSul: seções da barragem`).
- **`TRS_BARRAGEMVOLUMES` e `TRS_BARRAGEMVOLUMES_CSV`**: somente leitura do desenho (sem grupo de desfazer, sem `set_dirty`, sem recusa AECC). Calcula volumes por semissoma via `civil_cli::barragem_do_projeto`, exibe o painel `br.trsul.civil.volumes_barragem` (largura `600.0`, tabelas travadas com `Enabled(false)` e limite `MAX_LINHAS_PAINEL = 500`, botões **Exportar CSV** e **Recalcular**) e exporta `<desenho>-barragem-<slug>-volumes.csv` com BOM UTF-8.
## TRS_CAVA, TRS_CAVASECAO, TRS_CAVAVOLUMES e TRS_CAVATERRENOFINAL (Partes D1 a D4)
- `TRS_CAVA` (D2): janela própria da cava. Com superfície de terreno no desenho (sem contar as que
  as próprias cavas geram), a janela abre direto se não há cava, ou pede a escolha entre as cavas
  existentes e «(nova cava)». Polilinhas fechadas selecionadas antes do comando viram patamares
  pré-selecionados (cota = elevação da polilinha). Depois do OK, os patamares sem contorno (ou todos,
  com a caixa «escolher de novo os contornos») pedem o clique da polilinha fechada, na ordem da tabela. A cota de cada patamar é a da tabela (na pré-seleção, vem da elevação da polilinha). O clique só troca o contorno; a elevação da polilinha clicada não muda a cota. Para trocar a polilinha de um patamar já gravado, marque «Escolher de novo os contornos».
- Internos: `TRS_CAVA_ABRIR`, `TRS_CAVA_CONTORNOS` e `TRS_CAVA_EXECUTAR` (não são do usuário; sem
  pedido guardado mandam «comando interno — use TRS_CAVA…»).
- Registros: uma cava por XRecord `CAVA_NN` (`CAVA_01`..`CAVA_99`, dicionário `TRSUL_CIVIL`, texto do
  esquema 2 com a chave `nome`). Limite de 99 cavas por desenho. O `CAVA_NN` é o identificador
  estável: renomear a cava não cria outra nem deixa entidade órfã.
- Marca XDATA das entidades: `[classe, 1, CAVA_NN]` (o registro, não o nome). Redesenhar apaga só as
  entidades daquela cava (`desenhar_no_grupo` com `marca_registro`).
- Vínculo com a polilinha: o patamar guarda o handle em hexadecimal maiúsculo (`patamar.N.polilinha`).
  Polilinha apagada usa a cópia gravada e avisa «polilinha do
  patamar «X» não existe mais; usando o último contorno gravado». Polilinha que não é mais fechada
  (aberta, ou outro tipo de entidade) também usa a cópia e avisa «a polilinha do patamar «X» não é mais
  uma polilinha fechada; usando o último contorno gravado». Erro ao ler o contorno cita o patamar, e
  nada é gravado.
- Vértices no texto como `patamar.N.vertice = <N>; <E>` (norte primeiro).
- A janela, ao abrir, relê a polilinha com a flecha GRAVADA; a gravação relê com a flecha digitada.
- A pré-seleção ignora as entidades com carimbo `TRSUL_CIVIL`; clicar uma delas dá a mensagem «…é um desenho gerado pelo TRSul; clique a polilinha original». As superfícies geradas pelas cavas não contam como «outra superfície».
- Uma polilinha COPIADA de um desenho do TRSul pode levar o carimbo e ser recusada: desenhe uma nova por cima.
- Nome da cava único no desenho (sem diferença de maiúsculas, inclusive acentuadas, via
  `to_lowercase`, nem espaços nas pontas). O nome gerado «<nome> - escavação» não pode coincidir com o
  terreno, a rocha escolhidos nem com outra superfície do desenho. Os cortes
  gravados (`corte.N.*`) são preservados quando a cava é regravada.
- Superfície: `<nome> - escavação` criada por `LANDXMLIMPORT` (pelo arquivo temporário
  `trsul-cava-CAVA_NN-<processo>-<n>.xml`, com o pid do processo do plugin (um por CAD aberto) e um
  número por gravação: dois CADs abertos com a mesma `CAVA_01` não dividem o arquivo). Aceita =
  `completed`, sem erro e exatamente uma superfície com o nome.
  Recusada = as faces 3D (`CAVA_MALHA`) são desenhadas, com o aviso «a base recusou a superfície da
  cava; desenhadas as faces 3D» (e o erro da base, se houver). A linha de encontro com o terreno vem
  em `CAVA_ENCONTRO` (bordas externas da escavação).
- Desenho em quatro camadas:
  - `TRS-CAVA`: o contorno de cada patamar (`CAVA_CONTORNO`), a linha de encontro (`CAVA_ENCONTRO`), as
    faces 3D se a base recusar a superfície (`CAVA_MALHA`) e as marcas dos cortes (`TRS_CAVASECAO`).
  - `TRS-CAVA-RAIOS`: um raio por vértice do contorno (`CAVA_RAIO`), em polilinha 3D na cota real.
  - `TRS-CAVA-CRISTA`: as cristas dos lances de talude (`CAVA_CRISTA`), em polilinha 3D na cota real. Um
    rótulo (patamar, tipo, material e ordinal) vira uma polilinha; uma linha que outro patamar ou o terreno
    cortou em pedaços vira várias.
  - `TRS-CAVA-PE`: os pés dos lances (`CAVA_PE`), no mesmo formato das cristas.
  - Crista e pé saem em polilinha 3D (`Forma::Poli3d`) com a cota real de cada vértice. Linha fechada (anel
    inteiro) repete o primeiro ponto no fim: `Forma::Poli3d` não tem a flag de fechada do DWG. Um lance só
    (sem bermas nem rocha) não tem linha.
  - Regravar a cava apaga as peças dela das quatro camadas (pelo registro `CAVA_NN`, incluindo as
    `CAVA_CRISTA` e `CAVA_PE`) e desenha de novo: não duplica. Um `CAVA_RAIO` antigo que ficou na `TRS-CAVA`
    (desenho de versão anterior) sai no redesenho e volta na `TRS-CAVA-RAIOS`.
- Um grupo de desfazer por gravação («TRSul: cava»): gravar, apagar o que for antigo, a superfície e
  as peças. Falha ao gravar o XRecord não deixa nada desenhado.
- Migração: o XRecord antigo `CAVA` (esquema 1) aparece na escolha como «CAVA». Só ao editar essa
  cava (e não em outra gravação) a gravação vira `CAVA_NN` (`delete_xrecord:CAVA`), e as entidades
  antigas `CAVA_CONTORNO`, `CAVA_RAIO` e `CAVA_MALHA` (carimbo de 2 valores) são apagadas. Um `CAVA_NN`
  já existente não é apagado por essa migração.
- Mensagem final: «TRS_CAVA: cava «X» gravada em CAVA_NN: n patamar(es), corte total … m³; superfície
  «X - escavação» criada» (ou «; faces 3D desenhadas» se recusada).
- Código: `cava_janela` (janelas e pré-seleção), `cava_validacao` (validação da resposta e montagem do
  pedido), `cava_contorno` (cliques e polilinha), `cava_registro` (registros, lista, vínculos),
  `cava_desenho` (núcleo, superfície e peças), `cava_escolha` (escolha da cava, carga comum e cálculo),
  `cava_volumes` (`TRS_CAVAVOLUMES` e `TRS_CAVATERRENOFINAL`) e `cava_secao` (`TRS_CAVASECAO`).
  `cava.rs` ficou só com os nomes dos comandos e a pasta do desenho.
- Registro antigo `CAVA` (esquema 1): `TRS_CAVAVOLUMES` ainda calcula por ele (só leitura). `TRS_CAVASECAO`
  e `TRS_CAVATERRENOFINAL` recusam a cava antiga com «…é de versão antiga; abra e grave por TRS_CAVA antes».
- `TRS_CAVAVOLUMES` (D3): escolhe a cava (uma cava vai direto; mais de uma abre a escolha «TRSul: cavas do
  desenho»), calcula o corte total e a conferência pelo mesmo cálculo de `TRS_CAVA` e abre o painel lateral
  `br.trsul.civil.cava` («TRSul: volumes da cava») com três botões: «Recalcular» (refaz sem janela,
  `TRS_CAVAVOLUMES_RECALCULAR`), «Terreno final» (`TRS_CAVATERRENOFINAL_PAINEL`) e «Exportar CSV»
  (`TRS_CAVAVOLUMES_CSV`). O CSV sai ao lado do desenho como `<desenho>-<slug>-volumes.csv`, com BOM UTF-8
  (`<slug>` é o nome da cava normalizado; o antigo `<desenho>-cava-volumes.csv` deixou de ser gerado).
  Mensagem: «TRS_CAVAVOLUMES: cava «X»: corte total … m³ (conferência … m³); painel «TRSul: volumes da cava»».
  Se a polilinha viva mudou o vínculo, a cava é regravada no grupo próprio «TRSul: vínculos da cava» (só o
  vínculo muda; a flecha é a gravada na cava). Desfazer esse grupo volta o registro ao vínculo anterior.
  O painel vale só para o desenho e a cava em que foi calculado. Os três botões conferem o caminho do desenho
  e o nome da cava lido do registro: se algum não confere (outro desenho aberto, a cava do registro regravada
  com outro nome, ou o registro apagado), dão «…: o painel é de outro desenho ou a cava mudou; rode
  TRS_CAVAVOLUMES de novo» e não fazem nada (nenhuma superfície, nenhum CSV, o painel igual). Dois desenhos
  não salvos têm caminho igual (vazio): aí só o nome da cava os separa, e é a conferência que vale. Um
  desenho calculado sem caminho que depois é salvo também recusa: basta rodar `TRS_CAVAVOLUMES` de novo.
  Com dois desenhos não salvos que têm a mesma cava (mesmo nome no mesmo registro, por exemplo duas «Cava 1» em
  `CAVA_01`), o painel não distingue os desenhos e os botões agem no desenho atual. Salve o desenho antes, ou
  rode `TRS_CAVAVOLUMES` de novo ao trocar de desenho.
- `TRS_CAVATERRENOFINAL` (D3): cria a superfície «<nome> - terreno final» (a escavação colada no terreno, a
  mesma conta do `TRS_EXPORTARLANDXML`), por `LANDXMLIMPORT`. Rodar de novo refaz a superfície (não duplica).
  Feito num grupo de desfazer «TRSul: terreno final da cava». Mensagem: «TRS_CAVATERRENOFINAL: superfície
  «<nome> - terreno final» criada (n triângulos)»; recusada pela base: «…a base recusou a superfície do terreno
  final: <erro, ou sem detalhe da base>». O nome entra na validação de unicidade (não pode coincidir com o
  terreno, a rocha nem outra superfície) e fica fora da lista de terrenos escolhíveis. Internos:
  `TRS_CAVATERRENOFINAL_EXECUTAR` e `TRS_CAVATERRENOFINAL_PAINEL` (o botão do painel).
  O terreno final NÃO é refeito pelo `TRS_CAVA`: regravar a cava apaga o terreno final dela («<nome> - terreno
  final») e avisa «o terreno final da cava «X» foi apagado porque a cava foi regravada; rode TRS_CAVATERRENOFINAL
  de novo». Renomear a cava apaga também o «<nome antigo> - terreno final» e avisa do mesmo jeito, com o nome
  atual. Sem terreno final, não há aviso. O terreno final de outra cava não é tocado (mesmo handle).
- `TRS_CAVASECAO` (D3): `TRS_CAVASECAO_SELECIONAR` pede as linhas (`PegaLinhas`), e `TRS_CAVASECAO_EXECUTAR`
  calcula e desenha.
  - Cada linha ou polilinha aberta selecionada vira um corte. Seleções sucessivas acumulam, sem repetir.
    Polilinha fechada e círculo são recusados com «corte ignorado: …»; entidade já carimbada (desenho gerado
    pelo TRSul) é ignorada em silêncio. O comando segue com o que sobra; se nada sobra, a seleção é recusada
    com «selecione ao menos uma linha».
  - Enter sem seleção redesenha os cortes gravados. Linha movida: usa o traçado novo. Linha apagada: usa o
    último traçado gravado e avisa «linha do corte «X» não existe mais; usando o último traçado gravado».
  - Limite de 200 cortes por cava («no máximo 200 cortes por cava»). Nomes: A a Z, depois A1 a Z1, A2…
  - Desenho: um quadro por corte na camada `TRS-CAVA-SECOES`, ao lado da cava (origem em E máximo + 20, N
    mínimo; células lado a lado, todas com a mesma largura e a mesma altura, calculadas com os perfis de todos os cortes,
    e espaço de 10 m), com o título «Corte {nome}
    – cava «{cava}» – área de corte {área} m²», o perfil do terreno, da rocha e da escavação. Duas marcas com o
    nome, nas extremidades da linha, na camada `TRS-CAVA` (classe `CAVA_SECAO_MARCA`).
  - Substitui as seções antigas: o grupo «TRSul: seções da cava» apaga as `CAVA_SECAO_*` de carimbo antigo
    (2 valores) e as anteriores da mesma cava. Um desfazer tira o desenho inteiro do comando.
  - Mensagem: «TRS_CAVASECAO: cava «X»: n corte(s) desenhado(s) na camada TRS-CAVA-SECOES».
  - Regravar a cava pelo `TRS_CAVA` mantém as seções e as marcas (mesmos handles).
- Desfazer, em resumo: cada comando é um grupo. `TRS_CAVA` tira a gravação, a superfície e as peças;
  `TRS_CAVATERRENOFINAL` tira a superfície nova e devolve a superfície anterior, com o mesmo handle, se havia uma;
  um desfazer do `TRS_CAVA` que apagou o terreno final dela devolve essa superfície, com o mesmo handle;
  `TRS_CAVASECAO` tira os cortes novos e devolve os antigos.
- Aba `"Usina"` (`faixa.rs`): grupo `"Cava"` com os quatro botões (`TRS_BTN_CAVA`, `TRS_BTN_CAVASECAO`, `TRS_BTN_CAVAVOLUMES` e `TRS_BTN_CAVATERRENOFINAL`), comandos pelas constantes `cava::COMANDO_CAVA`, `cava::COMANDO_SECAO`, `cava::COMANDO_VOLUMES` e `cava_volumes::COMANDO_TERRENO`, e ícones SVG em `icones/`. Sem atalho do Civil 3D para a cava ainda (`trsul.pgp` não mudou).
## Comandos BIM (Etapa 5.4–5.6, `bim.rs`)
- **Comandos de criação 3D**: `TRS_PILAR`, `TRS_VIGA`, `TRS_LAJE`, `TRS_SAPATA`, `TRS_MURO`, `TRS_BUEIRO` e `TRS_BIM` (seletor geral).
- **Campos numéricos**: as janelas do BIM usam campos de texto (a base troca um `Number` ilegível pelo padrão, sem aviso). Aceitam vírgula ou ponto decimal (`0,25` ou `0.25`). Texto vazio, ou número com mais de uma vírgula ou com vírgula e ponto (`1.234,5`), é recusado.
- **Cópia de peça BIM**: COPY ou MIRROR levam o carimbo XDATA `TRSBIM` junto, e o id passa a aparecer em mais de um sólido. `TRS_BIMQUANTITATIVOS`, `TRS_EXPORTARIFC` e `TRS_BIMPRANCHA` recusam o desenho e listam os ids repetidos (ex.: `` `P1` (2 sólidos) ``), e criar a peça com um id repetido também é recusado. Apague as cópias ou crie a peça com outro id.
- **Concreto de sólido** (`TRS_CONCRETO`, `TRS_CONCRETOREMOVER`; `concreto_comando.rs`, `concreto_solido.rs`, `concreto_registro.rs`): um sólido 3D do CAD vira concreto livre (`civil_bim::livre`). `TRS_CONCRETO` pede o clique (ou usa o sólido selecionado) e abre a janela «TRSul: concreto» (Nome, Pavimento ou estrutura, fck (MPa) e «Fundo apoiado no terreno (não conta fôrma)», marcado por padrão). Grava o carimbo XDATA `TRSBIM` (id e tipo `Concreto`) no sólido e um XRecord próprio `CONCRETO_<16 hex>` (FNV-1a do id) com a assinatura do sólido, a malha, as áreas e o volume. A malha sai de uma cópia do sólido que o `MESHSMOOTH` triangula (a cópia é apagada depois); a cópia é convertida com a translação do ACIS zerada, e a translação é somada de volta aos vértices. Sólido, assinatura e registro não mudam. A cópia mantém o formato do ACIS (texto ou binário); se o corpo não usa o primeiro registro `transform`, a cópia segue sem mudança. Tudo roda num grupo de desfazer só. A forma para a prancha de fôrma (2C1, `concreto_solido.rs`, `extrair_forma`, e o XRecord `FORMA_<mesmo hash>` de `forma_registro.rs`, lido por `garantir`) guarda a malha com a face de cada triângulo e a superfície de cada face; a leitura põe `FACETERMESHTYPE 2` e volta ao valor de antes. M4 e M6 ficam como estão, sem outro modo de fazer: a leitura que falha deixa um passo vazio no desfazer («TRSul: ler a peça»), como o `TRS_CONCRETO` faz, e o `MESHOPTIONS` e o `MESHSMOOTH` escrevem na linha de comando as linhas em inglês da base (prompt do `MESHOPTIONS` e «Command cancelled»). Quantitativos, IFC, prancha e corte de armaduras leem o concreto pelo registro. Antes desses comandos, `atualizar_mudados` relê os sólidos cuja assinatura mudou e avisa ``TRSul: concreto `X` mudou: volume a → b m³, fôrma c → d m²``; um erro na releitura impede o comando. Id repetido (cópia por COPY) e sólido dentro de bloco são recusados pelo comando que os lê; `TRS_PILAR` e os demais recusam um id de concreto. `TRS_CONCRETOREMOVER` tira o carimbo e o registro e o sólido fica. Com INSUNITS diferente de metro, a mensagem avisa que volume e fôrma supõem metro. Órfão (o registro de um concreto cujo sólido saiu do desenho, por ERASE ou UNION): a 1ª vez, os comandos que leem o concreto recusam citando o nome e o registro sai; a 2ª roda. `proximo_nome` pula o nome do órfão, e um `TRS_CONCRETO` com o nome dele grava por cima e avisa que o registro antigo foi trocado. Cópia que fica no lugar do original (original saiu por ERASE ou UNION) passa a valer como o concreto, com a mensagem «o sólido original de `X` saiu do desenho» uma vez só. Sólido na aba de papel recusa com o nome; malha aberta ou recusa na releitura ganha «, ou tire-a com TRS_CONCRETOREMOVER».
- **Peça BIM dentro de bloco**: ARRAY associativo, BLOCK ou INSERT põem o sólido carimbado dentro de um bloco (anônimo no ARRAY, nomeado no BLOCK) (o original some do espaço do modelo). Esses comandos recusam o desenho com a lista dos ids (ex.: `` `P1` ``), e `TRS_PILAR` e os demais recusam criar a peça com esse id. Exploda o arranjo ou bloco e rode PURGE (a definição do bloco fica no desenho depois do EXPLODE ou do ERASE), apague as cópias ou crie a peça com outro id.
- Cada comando abre janela modal (`DialogDef`), constrói `civil_bim::ElementoBim`, materializa a geometria 3D na camada `TRSul-BIM`:
  - `HostApi::solid_operation(SolidOperation::Create { primitive: SolidPrimitive::Box | Cylinder, .. })` para pilares retangulares sem rotação, pilares circulares e vigas retangulares horizontais ortogonais;
  - `EntityType::PolyfaceMesh` (a partir de `civil_bim::gerar_malha`) para geometrias rotacionadas, inclinadas ou compostas (sapata tronco-piramidal, muro trapezoidal, laje poligonal, bueiro multicelular, viga T).
- **Idempotência e XDATA**: ao recriar um elemento com o mesmo `id`, a entidade anterior com carimbo XDATA `TRSBIM` correspondente é removida antes da criação. Cada entidade recebe o registro XDATA `TRSBIM` (`id`, `tipo`, `pavimento`, `fck_mpa`, `volume_m3`, `area_forma_m2`, `peso_kn`) e o projeto é persistido no XRecord `TRS_BIM_PROJETO` (dicionário `TRSUL_CIVIL`, esquema 1).
- **`TRS_BIMQUANTITATIVOS`**: lê os elementos ativos do projeto BIM, calcula `civil_bim::resumir_projeto`, atualiza/abre o painel `br.trsul.civil.bim` ("TRSul: quantitativos BIM") com tabelas por elemento, por pavimento e por tipo, e grava `<desenho>-bim-quantitativos.csv` (com BOM UTF-8) e `<desenho>-bim-quantitativos.xlsx` (abas `Elementos` e `Pavimentos`, sem fórmulas).
- **`TRS_EXPORTARIFC`** (Parte 5B): lê o projeto BIM (sem projeto BIM no desenho, vale o padrão, sem elementos) e os conjuntos de armadura por `conjuntos_ifc::conjuntos_do_desenho(host, so_trsul)`: os modelados (`ARMADURA_CONJUNTOS`, um por conjunto, chave `J<id>`) e, na opção «Todas», a lista do Revit por posição (chave `P<N>-<k>`). Chama `civil_bim::exportar_ifc_de_conjuntos` (`IFC4` ou `IFC2X3`, com `Pset_TRSulQuantitativos`, um `IFCREINFORCINGBAR` por conjunto, `Pset_TRSulArmadura` e `IFCRELAGGREGATES`) e grava o `.ifc` de forma atômica (janela `FilePicker` ou XRecord `TRS_BIM_EXPORTAR` para automação). A montagem do IFC roda em `com_pulso`, com o rótulo «exportando IFC».
  - **Barras**: a janela tem o campo «Barras de armadura» com «Todas» (padrão) e «Só as lançadas no TRSul» (só os conjuntos modelados; a lista do Revit nem é lida, e uma lista ilegível não bloqueia). Na automação, o XRecord `TRS_BIM_EXPORTAR` aceita a linha `BARRAS:TRSUL` (ou `BARRAS:TODAS`); outro texto com `BARRAS:` vale «Todas» e sai um aviso na linha de comando. Com «Só as lançadas» e só lista do Revit no desenho, a mensagem é «nenhum conjunto lançado no TRSul neste desenho; escolha «Todas» para exportar a lista importada».
  - **Linha ilegível (I5)**: linha ilegível nos dados da janela das barras (`ARMADURA_CONJUNTOS_JANELA`) ou das malhas (`ARMADURA_MALHAS`) não para a exportação. O arquivo é gravado; o nome da peça desses conjuntos não é lido, então eles saem «pela posição» (ou «sem peça»), e a mensagem final ganha uma linha: «k linha(s) de dados de janela ilegíveis: o nome da peça desses conjuntos não foi lido». Sem linha ilegível, essa linha não existe. O registro de conjuntos (`ARMADURA_CONJUNTOS`, linhas `J|`) ilegível continua sendo erro, com o motivo e nada gravado. Linha órfã (sem conjunto) conta no k. Cabeçalho ilegível de um desses dois registros (vazio, sem esquema ou esquema desconhecido) também não para a exportação: conta como uma linha, e nenhum nome desse registro é lido.
  - **Cota ilegível** (letra repetida ou dígito, na lista do Revit): a posição sai sem `ShapeParameter` e a mensagem final conta «N posição(ões) sem cotas no IFC (cotas ilegíveis)»; a exportação não para.
  - **Projeto BIM**: sem projeto BIM no desenho, vale o padrão (só armadura). Com sólido BIM e sem o XRecord do projeto, o erro de antes volta.
  - **Desenho sem peça BIM** exporta se houver ao menos um conjunto (nome do projeto padrão). Sem peça e sem conjunto, dá o erro «desenho sem elementos BIM nem armaduras…» antes de abrir a janela (e de gravar). Registro de conjuntos ilegível dá erro com o motivo e nada é gravado.
  - **Mensagem final**: `N conjunto(s) de armadura: a pelo nome, b pela posição, c em grupo, d sem peça`; sem armadura, `0 grupo(s) de armadura`. Com peça BIM no desenho e `d > 0`, aviso «d conjunto(s) fora de todas as peças».
  - **Vínculo**: pelo nome (a peça BIM com esse nome); pela posição (nome vazio, conjunto dentro de um elemento, como a malha dentro da laje); em grupo (nome digitado que não é peça BIM do desenho: o IFC cria um `IFCELEMENTASSEMBLY` com esse nome e põe a barra nele); sem peça (nome vazio fora de todos os elementos).
  - **Nome guardado aparado**: o nome gravado no desenho sai sem os espaços das pontas (o IFC usa o mesmo nome que a janela mostra).
  - **Reimportação do próprio IFC (`TRS_ARMADURAIFC`)**: com o `N` gravado pelo TRSul no arquivo, a posição só é tida como já lançada quando N, aço, bitola, comprimento unitário (o do conjunto de menor id do mesmo N) e soma das quantidades dos conjuntos modelados de mesmo N batem com a posição, **e** a caixa envolvente dos eixos bate nos dois lados (mínimo e máximo de x, y e z, com tolerância de 1 mm em cada um dos seis números; `TOL_CAIXA_EIXOS_M` em `armaduras.rs`, o IFC grava os eixos com 9 casas; 1 mm cobre com folga). Sem eixo de um dos lados, ou com caixa diferente, a posição entra e vai para as suspeitas. Com o mesmo aço e a mesma bitola e comprimento a 1 cm do de menor id do N (para mais ou para menos), a posição também entra e vai para as suspeitas (m1, rodada 6); a 2 cm ou mais, entra sem aviso. As já lançadas saem na mensagem «N posição(ões) do arquivo já estão no desenho como conjuntos lançados e não foram importadas de novo (N1, N3, …)», com até 10 N. As suspeitas (mesma barra, mas quantidade, comprimento a 1 cm ou eixos diferentes) entram e vão para o aviso «confira se o aço não entrou em dobro (N…)». Se o arquivo não traz nenhuma posição nova e ao menos uma foi pulada, o comando diz «Nada novo a importar: as posições do arquivo já estão lançadas neste desenho.», **não chama a mescla e não grava nada** (lista do Revit, quadro, concreto guardado e XRecord ficam como estavam; sem grupo de desfazer, sem marcar o desenho como alterado). Arquivo que já vem sem posição nenhuma segue o caminho de antes. A avulsa de mesmo N e mesma chave é a mesma posição: fica a avulsa; com a mesma quantidade avisa «N{n} (avulsa): já está na lista; não importada de novo»; com quantidade diferente, mantém a da lista e avisa. A nova de N diferente não é absorvida pela avulsa, e a absorvida não casa outra vez pela chave com uma antiga. Arquivo do Revit (sem `N` gravado) segue a regra antiga, que casa só pela barra. Ida e volta em desenho novo perde a marca «avulsa» da coluna OBS (aceito).
  - **Limitações aceitas**: (a) uma posição com quantidade ajustada (`VAR.`), reimportada do próprio arquivo, passa a ter a quantidade adotada como a do modelo e perde os eixos (a regra da caixa não vale para ela: é posição da lista, não conjunto lançado); (b) um desenho só com conjuntos lançados, depois de reimportar e apagar o conjunto, não tem o que exportar, nem com «Só as lançadas» nem com «Todas».
  - **Mesmo N, um comprimento só**: no IFC, todos os conjuntos lançados de um mesmo N saem com o comprimento unitário e as cotas do conjunto de menor id desse N, os mesmos do quadro; o peso de cada conjunto é a quantidade dele vezes esse comprimento vezes a massa nominal. A conferência de «já lançada» compara o comprimento da posição do arquivo só com o desse conjunto. Motivo: a chave do N usa cotas em 0,1 mm e o comprimento é arredondado ao cm por conjunto; duas barras iguais com o comprimento na fronteira do meio centímetro (301,4999999925 e 301,5 cm) saíam com 301 e 302 cm no mesmo N, o leitor renumerava e reimportar o próprio arquivo dobrava o aço.
  - **Pendência do B1** (causa de raiz, não mudada): a chave do N arredonda as cotas a 0,1 mm e o comprimento da lista arredonda ao cm. (i) A mensagem do `TRS_BARRA` mostra o «corte» de cada conjunto, que pode ser 301 num e 302 noutro do mesmo N; vale o do quadro. (ii) Apagar o conjunto de menor id de um N pode mudar em 1 cm o comprimento desse N no quadro e no IFC; um arquivo exportado antes disso deixa de ser «já lançado» nesse N. Reeditar uma malha (que recria os conjuntos) também pode mudar esse comprimento em 1 cm; nesse caso, o arquivo exportado antes entra com o aviso «confira se o aço não entrou em dobro» (m1, rodada 6). Com 2 cm ou mais de diferença, entra sem aviso. (iii) Arquivo exportado por versão anterior com um N em dois comprimentos continua lido com a renumeração e o aviso «N… com aço, bitola, formato ou comprimento diferentes»: exporte de novo.
  - **Resíduo aceito**: um arquivo exportado com «Só as lançadas no TRSul» e reimportado depois de mover ou mudar um conjunto (a posição deixa de ser «já lançada») passa pela mescla como arquivo completo: as posições do Revit que não estão no arquivo saem da lista, com o aviso de posições retiradas, e a posição do conjunto entra de novo, com o aviso «confira se o aço não entrou em dobro». O aviso só sai quando a barra continua a mesma (aço, bitola e comprimento a até 1 cm): se a mudança foi de bitola, de aço ou de 2 cm ou mais no comprimento, a posição entra sem aviso; confira o quadro. Desfaça e reimporte um arquivo exportado com «Todas».
  - **Limite da regra**: dois desenhos diferentes com o mesmo detalhe nas mesmas coordenadas (por exemplo, os dois desenhados na origem) têm N, barra, quantidade e caixa iguais. Importar no segundo o arquivo do primeiro pula a posição, com «Nada novo a importar» e o N: o aço do outro desenho não entra na lista.
- **`TRS_BIMPRANCHA`** (Etapa 5.7–5.8, `bim_prancha.rs`): lê `TRS_BIM_PROJETO` e a lista completa (`ARMADURAS` mais os conjuntos modelados, como `TRS_LISTAFERROS`; um registro de conjuntos ilegível sai como erro «TRS_BIMPRANCHA: <motivo>» e a prancha segue sem as barras modeladas), gera na camada dedicada `TRS-BIM-PRANCHA` (com carimbo XDATA `TRSBIM`/`BIM_PRANCHA` para idempotência) a planta esquemática com cotas dos elementos e o **Quadro Resumo BIM + Aço** (`Elemento`, `Pavimento`, `Volume m3`, `Forma m2`, `Aco kg`, `Taxa kg/m3`).
- Aba `"Usina"` (`faixa.rs`): inclui o grupo `"BIM"` (`TRS_BIM`, `TRS_BIMQUANTITATIVOS`, `TRS_BIMPRANCHA`, `TRS_EXPORTARIFC`) integrado ao grupo `"Armaduras"`.

## Prancha de fôrma: comandos e janelas (Etapa 2C3; `forma_prancha_comando.rs`, `forma_prancha_janela.rs`)

Os três comandos do usuário: `TRS_FORMAPRANCHA` (criar), `TRS_FORMAPRANCHAREFAZER` (refazer uma ou todas) e
`TRS_FORMAPRANCHAAPAGAR` (apagar uma). As contas e o desenho são da 2C2 (`forma_prancha_desenho.rs`); aqui ficam a
conversa com o usuário, as regras que a janela decide sem tocar no desenho, e a edição com a armadilha da peça movida.

**Criar.** Com um só sólido selecionado, usa ele; senão (nada, vários, ou uma entidade que não é sólido) pede o clique no
sólido (`TRS_FORMAPRANCHA_ALVO` guarda o handle). A janela 1, «TRSul: prancha de fôrma» (largura 880), traz: a peça com o volume e a fôrma, nome (único, sem diferença
de maiúscula nem de acento: as folhas levam o slug), formato (automático, A1, A2, A3), escala (vazia = automática; aceita
50, 1:50, 1 : 50, 33,33), as vistas (planta, teto, ocultas,
coordenadas; frontal e lateral com inversão e nome), a lista «Cortes desta prancha (as letras se acertam no OK)» (os sugeridos
vêm marcados; a lista não muda com a janela aberta, e o corte marcado ali fica sem letra até o OK), a lista
«Inverter o olhar de», «Ao dar OK» (Continuar, Acrescentar corte vertical, Acrescentar corte horizontal, com a elevação)
e o PDF. OK com «Continuar» vai à janela 2, «TRSul: prancha de fôrma, notas e selo» (notas, tolerâncias, três notas livres,
cartela: título, desenho, data, observações, revisão e obra). OK na janela 2 chama `executar`, que desenha.

**Cortes.** Vertical: dois cliques (`TRS_FORMAPRANCHA_CORTE`); os pontos a menos de 1 cm são recusados, e um corte que
não passa pela peça também. Se a linha faz menos de 1° com um eixo horizontal da peça, alinha a ele (`tol::ALINHAMENTO_CORTE_FORMA_GRAUS`).
Com uma folha ativa, o plugin vai
para a aba Model antes dos cliques (os pontos do papel dariam um corte errado) e avisa. Horizontal: pela elevação, que tem de
ficar entre o fundo e o topo da peça, a mais de 1 mm deles (a mensagem diz de quanto a quanto). Corte que coincide com um da lista (olhar paralelo e planos a menos de 1 mm, `tol::PLANO_CORTE_FORMA_M`) não
entra de novo: marca o que existe. Letras: os gravados marcados mantêm a letra; os novos marcados, e o
gravado que foi desmarcado e marcado de novo, recebem a primeira livre (A…Z sem I, O e Q, depois AA…). Com vista frontal
e lateral, cabem 21 cortes: cada vista também usa uma das 23 letras. A distância à borda é medida no eixo da peça, a mesma
para os dois sentidos do olhar. Textos repetidos ganham « (2)», « (3)».

**Texto do corte (2D).** Corte paralelo a um eixo da peça diz a direção: «A-A: transversal, a 1,80 m da borda, sugerido»
(transversal = perpendicular ao lado horizontal maior da peça; longitudinal = paralelo a ele; com os dois lados iguais,
até `tol::LADO_IGUAL_FORMA_M` (1 mm), «direção 1» para o olhar em e0 e «direção 2» para o olhar em e1). «Invertido» vem depois
da origem quando o olhar está no sentido contrário ao da sugestão no eixo (`sentido_sugerido`: −e0 para e0, +e1 para e1),
como em «B-B: longitudinal, a 4,00 m da borda, gravado, invertido». O corte horizontal diz a elevação e, só quando olha
para cima, «olhando para cima» (sem «invertido»). Corte inclinado: «vertical inclinado 37,4°», como antes. Quem clica um corte
que já existe no sentido contrário marca o que existe e inverte o olhar dele, com o aviso «o corte A-A já existia; o olhar
foi invertido» (`acrescentar`, em `forma_prancha_comando.rs`). A elevação digitada não diz o lado: o horizontal que olha para
cima só é marcado. Os eixos e0 e e1 do texto, das sugestões e do alinhamento são os da frente da prancha, que anda com a peça
(`referencial_da_prancha`): uma peça simétrica troca de frente quando gira, e com a frente de hoje os cortes gravados sairiam
«invertido» sem ninguém os inverter. Se a frente da prancha já não é um eixo da peça, valem os eixos da peça.

**Limite:** o plugin não recebe a tecla Esc num comando interativo: Esc num clique cancela o comando e
desiste da prancha. Para voltar à janela 1 sem acrescentar nada, Enter no primeiro ponto do corte. O rascunho fica na memória por 10 s (`VALIDADE_PEDIDO`) e some.

**Mensagens.** As medidas saem com vírgula decimal (`8052,3 × 6073,9 mm`, `escala inválida: 0,5`, e a face que se afasta
da superfície em metros, com vírgula); as da base ficam como estão. Peça que sumiu do desenho: «o sólido da peça `X` sumiu; rode
TRS_CONCRETO num sólido com esse nome, ou apague a prancha com TRS_FORMAPRANCHAAPAGAR» (`forma_da_peca`).

**Erros.** A janela 1 não grava nada antes de conferir. Escala que não é número, nome repetido, nenhuma vista nem corte
marcado, elevação fora da peça ou corte fora da peça: a janela reabre com os campos digitados (o texto cru), a mesma opção
em «Ao dar OK» e a mensagem. Erro ao desenhar, antes de o desenho mudar (`Feito::Recusada`: a folha não sai na escala pedida,
camada travada, falta de letra), também reabre a janela 1, com o que foi digitado nas duas.
Um passo interno digitado à mão (`TRS_FORMAPRANCHA_JANELA`, `…_SELO`, `…_EXECUTAR`, `…_CORTE`, `…_ALVO`,
`TRS_FORMAPRANCHAREFAZER_JANELA`, `…_EXECUTAR`, `TRS_FORMAPRANCHAAPAGAR_EXECUTAR`) responde «é interno; use TRS_FORMAPRANCHA»
(ou o comando de cima). Cada comando começa do zero: `limpar_passos` esvazia os sete passos guardados.

**Editar (refazer).** `TRS_FORMAPRANCHAREFAZER` lista as pranchas e «Todas» (último, marcado por padrão, refaz na ordem de
criação; erro numa não para as outras, e a conta sai no fim: «N refeita(s), M com erro»). Uma prancha abre a janela 1
«TRSul: editar prancha de fôrma <nome>», com o nome fixo, e a janela 2. Antes de abrir, a peça vai para a posição de agora
(`trazer_para_agora`): cortes e frente andam com ela, e a marca passa a ser a de agora (`Movimento` com certeza
`NoLugar`/`Movida`/`MudouNoLugar`/`Incerta`). Os avisos e informes do movimento saem no histórico.

**Armadilha (a peça que se mexeu).** Depois de `trazer_para_agora`, um corte novo clicado na posição de agora não pode
ser levado de novo: `planejar` vê `NoLugar`, não mexe nos cortes e não dá informe. O teste está em
`forma_prancha_desenho/testes.rs` (`corte_novo_clicado_na_posicao_de_agora_nao_e_movido_de_novo`) e o roteiro F5 mostra o
mesmo no CAD.

**Apagar.** `TRS_FORMAPRANCHAAPAGAR` escolhe a prancha e apaga as folhas, os desenhos dela no Model e o registro.
O sólido, o concreto e o que o usuário desenhou ficam (a janela diz isso: «Saem as folhas e os desenhos dela no Model. Ficam a peça e o que você desenhou.»). Um U desfaz a criação ou a edição (um grupo de desfazer por comando).

**Botões.** Grupo BIM da aba Usina: «Prancha de fôrma», «Refazer fôrma», «Apagar fôrma» (ícones
`assets/icons/forma_prancha*.svg`, traço único, 24 × 24).

**Testes.** `cargo test -p trsul_civil_plugin forma_prancha`: regras puras (escala, letras, inversão, coincidência, dois
cliques com os valores por conta à parte, giro de 0,9° e 1,1°, elevação, UTM, textos, mapas de resposta) em
`forma_prancha_janela/testes.rs`; fluxo no `FakeHost` (criar, erro que volta, cancelar, interno à mão, edição sem mudança,
«Todas» com peça sumida, apagar, nome repetido, corte pelos dois cliques) em `forma_prancha_comando/testes.rs`.

**Roteiro.** `civil/scripts/plugin_forma.py` (F1 a F8, no `ci.sh` com `OCS_BIN`): caixa com furo e PDF; corte vertical,
horizontal e inversão; edição; mover e girar com «Todas»; a armadilha; apagar; os erros; U. Sem dado do cliente.

**Fora desta etapa.** Escape no comando interativo (ver o limite acima); prova de prancha de armação intacta depois de
apagar a de fôrma (a 2C2 faz a prova de desenho; o roteiro não cobre armação nesta etapa).

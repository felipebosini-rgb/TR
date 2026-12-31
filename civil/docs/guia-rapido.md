# Guia rápido — Aba "Usina" (TRSul Civil)

## 1. Abrir o CAD e acessar a aba "Usina"

1. Abra o **Open CAD Studio** com o plugin `br.trsul.civil` instalado.
2. Crie um desenho novo (`NEW`) ou abra um DWG de trabalho da TRSul (nunca grave diretamente em um DWG original do Civil 3D).
3. Na faixa de opções superior, clique na aba **Usina**.

## 2. Ordem dos botões na aba "Usina"

Os 61 botões estão organizados em 11 grupos, na ordem em que a aba os mostra (o primeiro botão de cada grupo é grande). A ordem é a da tabela `GRUPOS` de `civil/crates/trsul_civil_plugin/src/faixa.rs`; o teste `grupos_na_ordem_e_contagem_exata` confere a contagem.

| Grupo | Ordem dos botões (comando) |
|---|---|
| **Terreno** | 1. **Importar pontos** (`IMPORTPOINTS`, base)<br>2. Criar superfície (`CREATESURFACE`, base)<br>3. Importar LandXML (`TRS_IMPORTARLANDXML`)<br>4. Usar desenho (`TRS_USARDESENHO`) |
| **Eixo e perfil** | 1. **Criar eixo** (`CREATEALIGNMENT`, base)<br>2. Perfil do terreno (`CREATESURFACEPROFILE`, base)<br>3. Criar perfil (`CREATEPROFILE`, base)<br>4. Vista de perfil (`CREATEPROFILEVIEW`, base) |
| **Desvio** | 1. **Canal completo** (`TRS_CANALCOMPLETO`)<br>2. Seção-tipo (`TRS_SECAOTIPO`)<br>3. Canal de desvio (`TRS_CANALDESVIO`)<br>4. Seções (`TRS_SECOES`)<br>5. Ensecadeira (`TRS_ENSECADEIRA`)<br>6. Seções Ensec. (`TRS_ENSECADEIRASECOES`)<br>7. Vol. Ensec. (`TRS_ENSECADEIRAVOLUMES`)<br>8. Ensecadeira 3D (`TRS_ENSECADEIRA3D`) |
| **Resultados** | 1. **Volumes** (`TRS_VOLUMES`)<br>2. Hidráulica (`TRS_HIDRAULICA`) |
| **Projeto** | 1. **Projeto** (`TRS_PROJETO`)<br>2. Exportar LandXML (`TRS_EXPORTARLANDXML`) |
| **Pranchas** | 1. **Pranchas** (`TRS_PRANCHAS`) |
| **Acessos** | 1. **Acesso** (`TRS_ACESSO`)<br>2. Seções acesso (`TRS_ACESSOSECOES`)<br>3. Volumes acesso (`TRS_ACESSOVOLUMES`) |
| **Barragem** | 1. **Barragem** (`TRS_BARRAGEM`)<br>2. Seções Barr. (`TRS_BARRAGEMSECOES`)<br>3. Vol. Barr. (`TRS_BARRAGEMVOLUMES`) |
| **Cava** | 1. **Cava** (`TRS_CAVA`)<br>2. Seções cava (`TRS_CAVASECAO`)<br>3. Volumes cava (`TRS_CAVAVOLUMES`)<br>4. Terreno final (`TRS_CAVATERRENOFINAL`) |
| **BIM** | 1. **Projeto BIM** (`TRS_BIM`)<br>2. Concreto (`TRS_CONCRETO`)<br>3. Remover concreto (`TRS_CONCRETOREMOVER`)<br>4. Prancha de fôrma (`TRS_FORMAPRANCHA`)<br>5. Refazer fôrma (`TRS_FORMAPRANCHAREFAZER`)<br>6. Apagar fôrma (`TRS_FORMAPRANCHAAPAGAR`)<br>7. Quantitativos (`TRS_BIMQUANTITATIVOS`)<br>8. Prancha BIM (`TRS_BIMPRANCHA`)<br>9. Exportar IFC (`TRS_EXPORTARIFC`) |
| **Armaduras** | 1. **Armadura IFC** (`TRS_ARMADURAIFC`)<br>2. Posição Avulsa (`TRS_POSICAOAVULSA`)<br>3. Lista de Ferros (`TRS_LISTAFERROS`)<br>4. Detalhes (`TRS_CHAMADAS`)<br>5. Barras 3D (`TRS_ARMADURA3D`)<br>6. Converter do Revit (`TRS_ARMADURACONVERTER`)<br>7. Concreto 3D (`TRS_CONCRETO3D`)<br>8. Corte (`TRS_ARMADURACORTE`)<br>9. Refazer corte (`TRS_ARMADURACORTEREFAZER`)<br>10. Prancha (`TRS_ARMADURAPRANCHA`)<br>11. Refazer prancha (`TRS_ARMADURAPRANCHAREFAZER`)<br>12. Apagar prancha (`TRS_ARMADURAPRANCHAAPAGAR`)<br>13. Barra (`TRS_BARRA`)<br>14. Apagar conjunto (`TRS_CONJUNTOAPAGAR`)<br>15. Editar conjunto (`TRS_CONJUNTOEDITAR`)<br>16. Sincronizar conjuntos (`TRS_CONJUNTOSINCRONIZAR`)<br>17. Malha (`TRS_MALHA`)<br>18. Editar malha (`TRS_MALHAEDITAR`)<br>19. Apagar malha (`TRS_MALHAAPAGAR`)<br>20. Armar peça (`TRS_ARMAR`; com peças selecionadas, arma as do mesmo tipo de uma vez)<br>21. Apagar armação (`TRS_ARMARAPAGAR`) |

### Fluxo típico de canal de desvio

1. **Canal completo** (um passo): escolha o LandXML (ou os objetos deste desenho), confira terreno, rocha,
   eixo e perfil e a seção-tipo na segunda janela. Sai o canal desenhado com os volumes. Um **desfazer**
   tira o canal e os dados do projeto; o CSV e o painel de volumes ficam.
2. Salve o desenho para guardar.

Alternativa, com os botões separados: **Importar LandXML** (ou **Usar desenho**; ou **Projeto** → importar
`projeto.txt`), **Seção-tipo**, **Canal de desvio** e **Volumes**. Os passos abaixo são opcionais: **Seções** (seções transversais), **Hidráulica**,
**Pranchas** e **Exportar LandXML** (LandXML final e a ficha da seção-tipo).

### Fluxo típico da cava

1. Tenha a superfície de terreno no desenho (e a de rocha, se houver).
2. Desenhe uma `LwPolyline` FECHADA por patamar, com a elevação na cota do patamar.
3. Selecione as polilinhas e rode **Cava** (`TRS_CAVA`): a janela pede nome, terreno, rocha, taludes, bermas, malha e a tabela de patamares. Patamar sem contorno pede um clique na polilinha. A cota de cada patamar é a da tabela (na pré-seleção, vem da elevação da polilinha). O clique só troca o contorno; a elevação da polilinha clicada não muda a cota. Para trocar a polilinha de um patamar já gravado, marque «Escolher de novo os contornos».
4. A cava segue a polilinha: se você editar a polilinha, rode **Cava** de novo.
5. **Volumes cava** (`TRS_CAVAVOLUMES`) abre o painel, grava o CSV ao lado do desenho e tem o botão **Terreno final**.
6. **Terreno final** (`TRS_CAVATERRENOFINAL`) cria a superfície «<nome> - terreno final».
7. **Seções cava** (`TRS_CAVASECAO`): selecione `Line` ou `LwPolyline` abertas e tecle Enter. Enter sem seleção redesenha os cortes gravados.

- O `TRS_CAVA` pergunta qual cava já com 1 cava no desenho (há «(nova cava)»); sem cava, a janela abre direto; `TRS_CAVAVOLUMES`, `TRS_CAVATERRENOFINAL` e `TRS_CAVASECAO` perguntam quando há 2 ou mais.
- Regravar a cava (**Cava** de novo) apaga o terreno final dela: rode **Terreno final** de novo.
- O desenho da cava fica em quatro camadas: `TRS-CAVA` (contorno, linha de encontro e marcas dos cortes),
  `TRS-CAVA-RAIOS` (os raios), `TRS-CAVA-CRISTA` (as cristas dos taludes) e `TRS-CAVA-PE` (os pés). Crista e
  pé são polilinhas 3D na cota real de cada lance; um talude simples, de um lance só (sem bermas nem troca de rocha para solo), não tem crista nem pé.
- Salve o desenho antes de usar os botões do painel de **Volumes cava** (`civil/docs/trsul_civil_plugin.md`, seção da cava).
- Ainda não há atalho do Civil 3D para a cava.

## Corte de armaduras (`TRS_ARMADURACORTE`)

- Comandos: `TRS_ARMADURACORTE` (novo corte), `TRS_ARMADURACORTEREFAZER` (refaz um corte gravado, ou `Todos`,
  depois de reimportar o IFC). As barras em 3D vêm antes, com `TRS_ARMADURA3D`.
- Para mudar o corte de lugar, mova o corte inteiro, com as barras (pontos, topos e linhas), e refaça: ele
  fica na posição nova e os textos que você não moveu acompanham. Mover só o título, ou o título e os textos,
  não move o corte: o título volta ao lugar, e os textos movidos ficam como estão. Se as barras andaram de
  modos diferentes (uma a uma, girando ou copiando), o refazer recusa esse corte e não muda nada: desfaça,
  apague as barras soltas ou a cópia inteira (com os textos e o título) ou mova o corte inteiro, e refaça.
  Se uma camada do corte estiver travada, o refazer também recusa e não muda nada. Depois de atualizar,
  rode `TRS_ARMADURACORTEREFAZER` `Todos` uma vez antes de mover cortes antigos.
- Fluxo: ponto A → ponto B → janela (nome, tipo, profundidade, cota, escala, chamada) → ponto de inserção.
- Regras de leitura: o tipo Vertical olha para a ESQUERDA de A→B; o tipo Planta olha para baixo. Ponto cortado
  é a barra que cruza o plano a 30° ou mais. Cada fileira de pontos vira uma chamada.
- Texto de chamada movido à mão é preservado quando o corte é refeito.
- O corte também desenha o contorno do concreto (camada `ARM_CORTE_CONCRETO`, uma ou mais linhas por peça, sem
  hachura). Para escondê-lo, congele ou desligue essa camada. Peça aberta no plano sai com aviso.
- Sem a lista de armaduras, mas com concreto no desenho, o corte sai só com o contorno do concreto.
- Mover o corte com a camada do concreto desligada ou congelada não atrapalha o refazer: as barras mandam. Com a
  camada travada, o refazer recusa e não muda nada.
- Gancho para o fluxo do Revit (nomes do Revit a confirmar): «No Revit: vista de Corte + Identificar por
  categoria + Anotação de vários vergalhões. No TRSul: TRS_ARMADURA3D para ver as barras, TRS_ARMADURACORTE
  para o corte com as chamadas, TRS_ARMADURACORTEREFAZER depois de reimportar o IFC.»
- No Revit era a vista de corte com o concreto; no TRSul o corte de armaduras desenha o contorno do concreto lido
  do IFC (e das peças BIM do TRSul).

## Prancha de armação (`TRS_ARMADURAPRANCHA`)

- Botões «Prancha», «Refazer prancha» e «Apagar prancha» no grupo Armaduras, depois de «Refazer corte».
- Pela peça: clique na peça armada (pilar, viga…) e a janela «prancha da peça» abre com o nome da peça, formato Automático (a menor folha, A3, A2 ou A1, que serve a todos os cortes; a mensagem diz qual), escala e PDF. Os cortes são os que a armação pede. Enter na pergunta do clique leva ao modo antigo, pelos cortes já feitos.
- Crie a prancha com os cortes que quiser (vêm marcados os que ainda não estão em prancha), nome P1, P2… (não pode repetir), formato Automático, A1, A2 ou A3, e o PDF (ligado se o desenho já foi salvo). Ela vira layouts `TRS-ARM-…`, um viewport por corte.
- Se outro desenho (linha, bloco, peça) cai na área de um corte, sai o aviso «há outro desenho na área do corte X; ele sai na prancha»: ele vai para a folha junto com o corte.
- Peça do Revit: a prancha segue a peça pelo número da armação (ele nunca se repete depois de citado por uma prancha) e pela forma dela no modelo. O `#id` do IFC muda a cada exportação do Revit e não prova nada. Se a peça mudou no modelo, a prancha passa a seguir a peça de hoje e avisa; se a peça mudou desde a armação, o aviso diz «a peça X mudou desde a armação (prancha P1); rode TRS_ARMAR nela». Peça desarmada, mudada no modelo e armada de novo sai «não está mais armada»: refaça a prancha (apague e crie de novo).
- Corte que não cabe na folha: com escala fixa, escolha uma escala menor, uma folha maior ou Automático (na A1, uma escala menor ou Automático); em 1:100 na A1 ele é grande demais e precisa ser feito à mão, com TRS_ARMADURACORTE.
- Salve o desenho antes de criar a prancha se quiser o PDF: ele fica ao lado do .dwg, com o nome da prancha.
- Mexeu no corte? Rode «Refazer corte» e depois «Refazer prancha» (ou `TRS_ARMADURAPRANCHAREFAZER` com «Todas»): só o «Refazer corte» não atualiza a prancha. Viewport que você moveu continua no lugar novo.
- «Apagar prancha» tira os layouts e os viewports, e deixa os cortes.
- Avisos: linhas `aviso:` no histórico de comandos, com a lista do que mudou e o que sobrou (não há janela de avisos). Detalhes em `docs/trsul_civil_plugin.md`, «Prancha de armação».

## Barra de armadura (`TRS_BARRA`)

- Comando: `TRS_BARRA` abre a janela (lançamento «No contorno» ou «Por cotas», formato, aço, bitola, cotas a, b, c e os
  ganchos). As cotas são texto: vírgula ou ponto decimal (padrões vazios). Clique um ponto (por cotas) ou um lado de
  uma polilinha fechada (no contorno), e o TRSul desenha um CONJUNTO de barras iguais: uma linha 3D por barra, na
  camada `ARM_<bitola>`. O conjunto entra na lista de ferros (`TRS_LISTAFERROS`), com o seu N, e no IFC (uma barra do
  IFC por conjunto). Um `undo` desfaz o conjunto inteiro.
- Cotas são externas. Reta usa a; L usa a e b; U usa a, b e c; Estribo usa a e b e o gancho do início nas duas pontas.
- Livre (só no contorno): clique numa polilinha aberta, que é o próprio eixo da barra, com os cantos vivos; sem cota nem
  gancho, e a ponta é a da polilinha. No Revit é o «esboço do vergalhão» (nome a confirmar com o Edsãn).
- Gancho do Revit: «no Revit era Estrutura > Vergalhão, escolhendo o formato no navegador de formatos; no TRSul é
  TRS_BARRA (um conjunto de barras iguais por lançamento, na lista de ferros)».
- Peça de concreto no IFC: o campo «Peça de concreto no IFC» põe a barra na peça BIM com esse nome (até 60 caracteres,
  sem `|`, `;`, `=`). Vazio: o IFC acha a peça pela posição da barra.
- Barras lidas do Revit: `TRS_ARMADURACONVERTER` (botão «Converter do Revit») transforma em conjuntos do TRSul as posições que convertem; as que não convertem ficam como barra do Revit, e um undo volta tudo. Um conjunto convertido se edita com «Editar conjunto», como os outros.

## Concreto de sólido (`TRS_CONCRETO`)

Um sólido 3D do CAD (uma caixa, um corte de sólido, um SUBTRACT) vira concreto: entra no volume, na fôrma, no corte de armaduras e no IFC.

1. Selecione o sólido e rode `TRS_CONCRETO` (ou rode o comando e clique no sólido).
2. Na janela «TRSul: concreto», preencha o **Nome** (único no desenho, ex.: `B1`), o **Pavimento ou estrutura** e o **fck (MPa)**. Deixe marcado «Fundo apoiado no terreno» quando a face de baixo encosta no terreno: ela não conta fôrma.
3. OK. A linha de resposta traz o volume e a fôrma, com as parcelas (laterais, tetos, curvas e inclinadas).

**Regra da fôrma:** contam as laterais, os tetos (faces voltadas para baixo), as curvas e as inclinadas de mais de 45°. Não contam a face de cima (topo), a face de baixo apoiada no terreno (quando marcada) e as inclinadas de até 45°.

- Mudou o sólido (MOVE, SCALE, STRETCH)? Os quantitativos e o IFC avisam `mudou` com o volume e a fôrma novos; não é preciso rodar o comando de novo.
- COPY leva o concreto junto: os quantitativos recusam o desenho até você rodar `TRS_CONCRETO` na cópia com outro nome.
- Se o sólido de concreto sai do desenho (ERASE, ou UNION que o refez), os comandos que leem o concreto recusam na primeira vez e rodam na segunda: se foi UNION, rode `TRS_CONCRETO` no sólido novo; se apagou de propósito, repita o comando. Se o original saiu e a cópia ficou no lugar, a cópia passa a valer como o concreto e o aviso diz isso uma vez. O sólido que a UNION cria não é concreto: rode `TRS_CONCRETO` nele.
- Peça levada à aba de papel, ou com malha que o CAD não fecha, recusa os comandos com o nome dela: volte o sólido ao Model, refaça-o, ou tire o concreto com `TRS_CONCRETOREMOVER`.
- Se o CAD não transforma o sólido em malha («o CAD não conseguiu transformar este sólido em malha»), refaça o sólido e rode `TRS_CONCRETO` de novo.
- `TRS_CONCRETOREMOVER` tira o concreto e deixa o sólido no desenho.
- Um sólido de concreto não pode ter o mesmo nome de peça BIM (`TRS_PILAR`, `TRS_VIGA`…) nem estar em camada travada (destrave a camada antes).
- Sólido numa aba de papel (layout) é recusado: o concreto vale só no espaço do modelo; mova o sólido para o Model.
- Curva (cilindro, esfera, toro) é aproximada por facetas: no padrão a flecha é de 1 mm (cilindro de raio 1 e altura 5 dá 15,702; o exato é 15,708). Volume e fôrma saem dessa malha.
- Sólido com mais de 100 000 triângulos de curva é recusado com «o sólido tem curvas demais»: divida o sólido, ou aumente a deviação de facetas do desenho (`FACETERDEVSURFACE`: valor maior, menos facetas).
- Esferas ou toros muito grandes (raio de dezenas de metros) podem passar de 30 s. Se o CAD disser que o plugin parou, dê um U e reabra o programa.
- Erro depois da leitura do sólido pode deixar no desfazer um passo vazio: a cópia temporária que o `MESHSMOOTH` triangula entra e sai do desenho. Desfazer esse passo não muda nada.
- Com `SCRIPTCOMMANDS` desligado, o plugin avisa: digite `SCRIPTCOMMANDS` e 1 para ligar.

## Prancha de fôrma (`TRS_FORMAPRANCHA`)

**O que faz.** Desenha a prancha de fôrma de uma peça de concreto: folhas com planta, teto, frontal e lateral, cortes
com letra, cotas, cartela e selo. Cria as folhas (layouts `TRS-FOR-<nome>-01`, …), os viewports e, se pedir, o PDF.

**Quando usar.** Depois de `TRS_CONCRETO` na peça, quando ela estiver pronta para a fôrma.

**Passo a passo.**
- Obrigatório: (1) selecione o sólido de concreto e rode o comando, ou rode-o e clique no sólido; sem concreto ele
  manda rodar `TRS_CONCRETO` antes. (2) Na janela 1, «TRSul: prancha de fôrma», dê o **Nome** (único no
  desenho; acento e maiúscula não fazem diferença; ex.: `P1`) e marque pelo menos uma vista ou um corte. (3) OK com «Continuar» vai à janela 2 (notas, cartela e selo); OK nela desenha.
- Opcional: formato (Automático, A1, A2, A3); escala (vazia = automática; `50`, `1:50` ou `33,33`); «Inverter» da frontal
  e da lateral; nome das vistas; «Inverter o olhar de» (um corte); «Gerar o PDF»; na janela 2, notas, tolerâncias, até
  três notas livres e a cartela (título, desenho, data, observações, revisão e obra).
- Cortes. «Acrescentar corte vertical (dois cliques)»: clique o 1º ponto e o 2º; o corte olha para a esquerda de quem
  vai do 1º ao 2º. Se a linha faz menos de 1° com um eixo da peça, ela é alinhada e o aviso diz isso. «Acrescentar corte
  horizontal»: digite a elevação em metros com vírgula (`109,00`), entre o fundo e o topo da peça.
- Corte igual a um que já está na lista não entra de novo: marca o que existe. Se o clique veio no sentido contrário,
  o olhar do que existe é invertido e o aviso diz «o corte A-A já existia; o olhar foi invertido». A elevação digitada não
  diz o lado: o horizontal que já olha para cima continua assim.
- As letras se acertam no OK: o corte que você marca com a janela aberta aparece sem letra até lá, e os que não estavam
  gravados podem trocar a deles.
- Texto de cada corte na lista: «A-A: transversal, a 1,80 m da borda, sugerido»; «B-B: longitudinal, a 4,00 m da borda,
  gravado, invertido»; «horizontal na EL. 3,00, olhando para cima». Transversal é o corte perpendicular ao lado maior
  da peça; longitudinal, o paralelo a ele; com lados iguais (1 mm) vem «direção 1» e «direção 2». «Invertido» é o sentido
  contrário ao da sugestão naquela direção (o corte sugerido olha como a vista frontal ou a lateral, sem «Inverter»).

**O que sai.** As folhas (layouts); no Model, os desenhos que elas mostram, com as vistas, os cortes e as cotas; e, com
«Gerar o PDF» marcado e o desenho salvo, o PDF ao lado do .dwg, `<desenho>-<nome>.forma.pdf`.

**Cuidados.**
- **Esc nos cliques desiste da prancha.** O plugin não recebe Esc: Enter no 1º ponto volta à janela 1 sem cortar.
- Desenho ainda não salvo: as folhas saem, e o aviso diz que o PDF não foi gerado (salve e rode de novo).
- Se a prancha não cabe mais no lugar dela no Model, o refazer a leva para um canto livre e avisa; o que você desenhou
  junto dela fica no lugar antigo.
- `SCRIPTCOMMANDS` tem de estar em 1 (digite `SCRIPTCOMMANDS` e 1). Com 0, a janela 1 abre, mas o OK é recusado pela
  base com uma mensagem em inglês («running commands from a script is turned off»), e o que você digitou se perde.
- Se o sólido de concreto saiu do desenho, a mensagem diz: «o sólido da peça `X` sumiu; rode TRS_CONCRETO num sólido com
  esse nome, ou apague a prancha com TRS_FORMAPRANCHAAPAGAR».
- Escala fora do limite, elevação fora da peça, corte que não passa pela peça e nenhuma vista nem corte marcados: a janela
  volta com o que você digitou e a mensagem diz o que corrigir.

## Refazer fôrma (`TRS_FORMAPRANCHAREFAZER`)

**O que faz.** Refaz uma prancha de fôrma, ou todas, com a peça de hoje: se a peça foi movida ou girada, cortes e frente
vão com ela, e o desenho é refeito.

**Quando usar.** Depois de mover, girar ou editar a peça.

**Passo a passo.**
- Obrigatório: escolha a prancha, ou «Todas» (vem marcada; refaz na ordem de criação). OK.
- Opcional: «Gerar o PDF».
- Uma prancha abre a janela 1 com o nome fixo e a janela 2: OK nelas refaz. Com «Todas» não há janelas: o refazer
  passa por todas.

**O que sai.** O desenho refeito e, no fim de «Todas», a conta: «N refeita(s), M com erro». Uma prancha com erro não
para as outras.

**Cuidados.**
- «Todas» não para com Esc.
- Mexeu no concreto ou apagou o sólido? A prancha com erro diz o que rodar (ver a mensagem acima).

## Apagar fôrma (`TRS_FORMAPRANCHAAPAGAR`)

**O que faz.** Apaga uma prancha de fôrma: as folhas, os desenhos dela no Model e o registro. A peça, o concreto e o que
você desenhou ficam.

**Quando usar.** Quando a prancha não serve mais, ou para refazê-la do zero (apague e crie de novo).

**Passo a passo.** Escolha a prancha e OK. Um U desfaz o apagar.

**Cuidados.** Se a prancha tem anotações suas dentro da área dela, elas ficam no Model; só as folhas e os desenhos da
prancha saem.

## Exportar IFC (`TRS_EXPORTARIFC`)

- A janela tem o campo «Barras de armadura»: «Todas» (padrão, inclui a lista de ferros do Revit) ou «Só as lançadas no TRSul» (só o que foi lançado com `TRS_BARRA`, `TRS_MALHA` e os demais comandos de conjunto; a lista do Revit nem é lida).
- Desenho só com armadura (sem peça BIM) exporta: uma barra do IFC por conjunto. Sem peça e sem armadura, o comando
  avisa e não grava nada.
- A mensagem final diz quantos conjuntos foram pelo nome, pela posição, em grupo ou sem peça. Conjuntos sem peça
  aparecem como aviso quando o desenho tem peças BIM.
- «Em grupo» é o nome digitado no campo «Peça de concreto no IFC» que não é o nome de nenhuma peça BIM do desenho: o IFC
  cria um grupo com esse nome e põe a barra nele.
- Conjuntos do mesmo N saem no IFC com o comprimento e as cotas do quadro (os do primeiro conjunto lançado desse N).
- Linha ilegível nos dados da janela das barras ou das malhas não para a exportação: o arquivo é gravado, os conjuntos
  dela saem pela posição (ou sem peça) e a mensagem final ganha uma linha «k linha(s) de dados de janela ilegíveis: o
  nome da peça desses conjuntos não foi lido». Sem linha ilegível, essa linha não aparece. Cabeçalho ilegível de um
  desses dois registros (vazio, sem esquema ou esquema desconhecido) também não para a exportação: conta como uma linha,
  e nenhum nome desse registro é lido.
- Reimportar no mesmo desenho o IFC que ele mesmo exportou (`TRS_ARMADURAIFC`) não dobra o aço. A posição do arquivo só
  é tida como já lançada quando N, barra, comprimento (o do conjunto de menor id do N) e quantidade batem com os conjuntos lançados do mesmo N e os eixos
  também batem (a caixa envolvente dos eixos, com 1 mm de tolerância em cada um dos seis números). Se só os eixos
  diferem, ou se o comprimento difere 1 cm (mesmo aço e bitola), a posição entra e vai para o aviso «confira se o aço não entrou em dobro». A avulsa absorvida com a mesma
  quantidade avisa «já está na lista; não importada de novo».
- Se o arquivo não traz nenhuma posição nova (todas já lançadas), o comando diz «Nada novo a importar: as posições do
  arquivo já estão lançadas neste desenho.» e não grava nada: a lista do Revit, o quadro, o concreto guardado e o desenho ficam como estavam.
- Resíduo aceito: um arquivo exportado com «Só as lançadas no TRSul» e reimportado depois de mover ou mudar um conjunto (a
  posição deixa de ser «já lançada») passa pela mescla como arquivo completo: as posições do Revit que não estão no
  arquivo saem da lista, com o aviso de posições retiradas, e a posição do conjunto entra de novo, com o aviso «confira se
  o aço não entrou em dobro». Reeditar uma malha (que recria os conjuntos) também pode mudar 1 cm no comprimento do N; nesse
  caso o arquivo exportado antes entra com o mesmo aviso de conferir o aço em dobro. O aviso só sai quando a barra continua
  a mesma (aço, bitola e comprimento a até 1 cm): se a mudança foi de bitola, de aço ou de 2 cm ou mais no comprimento, a
  posição entra sem aviso; confira o quadro. Desfaça e reimporte um arquivo exportado com «Todas».
- Limite da regra: dois desenhos diferentes com o mesmo detalhe nas mesmas coordenadas (por exemplo, os dois desenhados
  na origem) têm N, barra, quantidade e caixa iguais. Importar no segundo o arquivo do primeiro pula a posição, com «Nada
  novo a importar» e o N: o aço do outro desenho não entra na lista.
- Reeditar uma malha (`TRS_MALHAEDITAR`) muda a chave e o GUID dos conjuntos dela;
  editar uma barra simples (`TRS_CONJUNTOEDITAR`) não muda.
- Peça de concreto no IFC: o nome é guardado aparado (espaços das pontas saem).

## Malha de armadura (`TRS_MALHA`)

- Gancho do Revit: no Revit é «Armadura de área»; aqui é `TRS_MALHA`.
- Botão «Malha» (grupo Armaduras): janela com o plano (planta sobe ou desce, ou vista vertical), cobrimento, faces,
  aço, bitolas e espaçamentos das duas direções, fck, traspasse das barras maiores que 12 m (vazio = o programa calcula; 0 = não emendar) e as pontas.
- Depois da janela: clique no contorno (polilinha fechada), selecione as aberturas (polilinhas ou círculos) e tecle
  Enter; Enter sem seleção = nenhuma abertura. Na vista vertical nova, indique R, A e B.
- A linha de resultado diz quantas barras, conjuntos e kg saíram, e as faixas de N. Na vista vertical, ela termina com
  a referência A e a cota usadas. Um undo desfaz a malha inteira.
- «Mesma referência» usa o lançamento mais recente do desenho (corte, malha ou barra). Editar uma malha antiga não a
  torna a mais recente.
- «Editar malha» (`TRS_MALHAEDITAR`): clique numa barra da malha e troque os valores; o plano não se troca na edição, e
  a cota de R digitada na edição não vale (fica a do lançamento). Editar uma malha copiada refaz a original e tira as
  barras da cópia também, com aviso.
- «Apagar malha» (`TRS_MALHAAPAGAR`): selecione barras da malha; a malha inteira sai (barras, conjuntos e a linha).
  `TRS_CONJUNTOAPAGAR` e `TRS_CONJUNTOSINCRONIZAR` continuam trabalhando por conjunto.

## Armar peça (`TRS_ARMAR`)

- O que arma: pilar e viga retangulares, laje maciça, sapata isolada (com arranque do pilar sobre ela) e muro de arrimo.
  Pilar circular, viga T e bueiro ainda não têm armação padrão (a mensagem diz isso e nada muda).
- Botão «Armar peça» (grupo Armaduras). Clique na peça (ou numa barra da armação dela); abre a janela com os padrões
  (os da própria armação, se a peça já está armada; senão, os da última armação do mesmo tipo). Enter executa.
- A linha de resultado diz quantos conjuntos e barras saíram, e as faixas de N. Um undo desfaz a armação inteira.
- Rearmar: a mesma janela, com o título «rearmar»; a armação antiga sai e a nova entra no lugar.
- Sapata armada pela 1ª vez com um pilar em cima: a janela vem com arranque «Sim» e as medidas do pilar (e as barras dele,
  se ele está armado; aparece o aviso). A espera do arranque é medida do topo da sapata. Rearmar a sapata não mexe no pilar.
- Rearmar a sapata não puxa o pilar de novo: valem os campos guardados, e um aviso diz se a seção ou as barras do arranque
  não são as do pilar, ou se há pilar e ela está sem arranque. Para puxar, apague a armação da sapata e arme de novo.
- «Apagar armação» (`TRS_ARMARAPAGAR`): com seleção, apaga direto a armação de cada peça selecionada (ou a de cada barra);
  sem seleção, pede as peças e as barras. O sólido da peça não é apagado.
- Limites: peça movida com MOVE não é vista (a armação fica no lugar dos parâmetros); cópia de peça BIM no desenho faz
  `TRS_ARMAR` recusar todas as peças até a cópia sair; pilar ou viga com menos de 50 cm livres é recusado; a armação padrão não é
  dimensionamento: o engenheiro confere as barras, o cobrimento e as bitolas (veja «Avisos de detalhamento», abaixo).
- Várias peças do mesmo tipo de uma vez: selecione as peças antes do comando, ou tecle Enter em vez de clicar e selecione-as.
  Uma janela só vale para todas; as que não couberem ficam como estavam, com o motivo, e continuam selecionadas.

### Avisos de detalhamento

Depois de armar, o programa pode mostrar linhas «aviso no pilar P1: …», com o valor, o limite e o item da norma. O aviso não impede nada e
não muda o desenho: quem decide é o engenheiro. Os avisos não substituem o dimensionamento.

Por que cada regra existe:
- Estribos do pilar muito afastados: o estribo impede a barra comprimida de entortar para fora; longe demais, a barra fica solta no meio.
- Barra do pilar fina ou grossa demais: a fina entorta com facilidade; a grossa não cabe bem numa seção pequena.
- Estribo fino para a barra: ele tem de aguentar o empurrão da barra que segura.
- Vão livre pequeno entre barras: o concreto e a brita precisam passar, senão fica vazio dentro da peça.
- Barras do pilar muito afastadas: um lado grande sem barra fica sem amarração.
- Barra longe do canto do estribo: só o canto segura de verdade; as barras do meio pedem grampo suplementar.
- Pouco aço no pilar: não cobre os esforços que o cálculo não vê. Aço demais: o concreto não entra, e na emenda as barras contam em dobro.
- Pilar com um lado mais de 5 vezes o outro: trabalha como parede e pede conferência própria.
- Cobrimento do pilar junto da fundação (4,5 cm): ali a umidade do solo ataca mais o aço.
- Estribo grosso ou afastado na viga: o grosso não dobra bem em viga estreita; o afastado deixa passar a fissura inclinada.
- Pele em viga com mais de 60 cm: sem ela, o lado alto da viga fissura no meio.
- Barra da laje grossa ou muito afastada: abre fissura maior entre uma barra e outra. Basta uma direção cumprir o limite das barras principais.
- Pontas da malha da sapata: a barra precisa de comprimento para ancorar perto da borda; a ponta dobrada dá isso.
- Brita grande para o cobrimento: a pedra não passa entre a barra e a forma. A brita se digita na janela do pilar e da viga (padrão 19 mm).
- Aço e bitola que não existem juntos: o fio CA-60 vai até 10 mm; a barra CA-50 começa em 6,3 mm.
- Cobrimento menor que o diâmetro da barra: o concreto em volta não segura a barra e racha.
- Traspasse curto: a força passa de uma barra para a outra pelo concreto entre elas; num trecho curto a emenda escorrega e a peça abre ali.
- Barra acima de 32 mm com mais de 12 m: grossa demais para emendar encostada, ela racha o concreto em volta; use luva ou solda.

O que não é conferido: na viga, o limite menor do estribo quando a força cortante é alta (20 cm e 0,3 da altura útil), os ramos do estribo, a relação entre vão
e altura e o aço máximo; na laje, os 20 % da armadura principal na direção secundária; no pilar-parede, os 25 % da armadura transversal; na sapata, o
fendilhamento com barra de 25 mm ou mais; o vão entre barras dentro da emenda; a peça do Revit não sabe se está sobre sapata; na emenda, os estribos e as barras que a atravessam, e o comprimento da espera do pilar. Fôrma deslizante não é tratada; nela a aderência é má, e o traspasse calculado sai curto: digite o valor.

A sapata nova vem com as pontas dobradas. Se o bloco é baixo ou estreito e a mensagem recusar, use pontas retas, ou pé ou bitola menor. O pilar novo sobre uma
sapata vem com cobrimento de 4,5 cm, ou o último que você usou, se for maior; em pilar estreito, pode ser preciso diminuir.

### Traspasse das emendas

A barra vem com 12 m. Quando a peça é maior, uma barra termina e a outra começa ao lado dela, e as duas correm juntas por um trecho: é o traspasse. Ele vale para laje,
muro, parede, placa e `TRS_MALHA`.

- Campo vazio: o programa calcula, e a mensagem diz quanto usou em cada bitola, por exemplo «traspasse calculado com fck 25 MPa: Ø10 68 a 97 cm».
- Campo com 0: a barra não é emendada, mesmo com mais de 12 m. Campo com número: vale o que você digitou; se é menor que o calculado, sai um aviso. Com valor digitado, o calculado do aviso vale para as emendas como ficaram; se mudar o valor, elas mudam de lugar e o aviso pode pedir um pouco mais. O campo vazio resolve isso.

Por que o valor muda:
- Barra mais grossa leva mais força e precisa de mais trecho. Concreto mais fraco segura menos: fck menor, traspasse maior.
- Barra de cima, em peça alta, e barra deitada de parede: a água do concreto fresco sobe e deixa o concreto mais fraco embaixo da barra. Por isso a mesma bitola pode ter dois valores.
- Mais da metade das barras emendadas no mesmo lugar: aquele ponto fica mais fraco, e o trecho aumenta.

O cálculo supõe a barra trabalhando no máximo, porque o programa não calcula esforços. Se há aço sobrando, o engenheiro pode digitar um valor menor. O fck vem da própria peça do TRSul;
na peça do Revit e no `TRS_MALHA`, confira o número: ele começa em 25, ou no último usado. Se a mensagem disser que o traspasse não cabe em barras de 12 m, use bitola menor.

Desenho antigo não muda sozinho: ao rearmar, o traspasse guardado continua no campo; apague-o para o programa calcular. Malha antiga com o campo vazio abre com 0, porque era o que queria dizer.

## Peça do Revit (`TRS_CONCRETO3D` e `TRS_ARMAR`)

Serve para armar no CAD uma peça de concreto que foi modelada no Revit e exportada em IFC.

**Armar pela primeira vez**

1. Rode `TRS_ARMADURAIFC` (botão «Armadura IFC») e escolha o arquivo IFC do Revit. Leia os avisos da importação: um vão que
   não foi lido não aparece no desenho, e a armação passa por cima dele.
2. Digite `TRS_CONCRETO3D`. O CAD desenha as arestas de todas as peças; as dos vãos ficam em outra camada.
3. Rode `TRS_ARMAR` (botão «Armar peça») e clique numa aresta da peça. Abre a janela «armar pilar «nome da peça»».
4. Confira, no alto da janela, o nome e as medidas. Se duas peças se encostam, o clique pega uma delas, e é ali que você vê
   qual. Se não é a que você queria, cancele e clique em outra aresta.
5. Confira a receita. O programa propõe pilar, viga, parede, laje ou placa pela forma da peça. Para trocar, mude o campo
   «Receita» e confirme: abre a janela da outra receita, e nada é desenhado ainda.
6. Confira o cobrimento, as bitolas e os espaçamentos, e confirme. As barras aparecem, e a linha de resultado diz quantas
   são. Um undo desfaz tudo.

A armação proposta é um ponto de partida, não um dimensionamento: quem define as barras é o engenheiro.

**Mudar ou apagar**

- Mudar: rode `TRS_ARMAR` e clique na mesma peça, ou numa barra dela. O título diz «rearmar». Ao confirmar, a armação antiga
  sai e a nova entra no lugar.
- Apagar: rode `TRS_ARMARAPAGAR` e selecione arestas ou barras das peças. As arestas do concreto ficam.
- Peça do Revit é armada uma por vez.

**Quando o projeto do Revit muda**

1. Importe o IFC novo com `TRS_ARMADURAIFC` e rode `TRS_CONCRETO3D` de novo. As arestas antigas não servem mais, e o comando
   avisa se você clicar numa delas.
2. Clique com `TRS_ARMAR` nas peças que mudaram. As barras não mudam sozinhas: a armação antiga só sai quando você confirma
   a janela. O programa acha a armação da peça mesmo que o Revit tenha trocado os números, e avisa se a peça ou os vãos mudaram.
3. Se a janela avisar «há no desenho uma armação sem peça no IFC», pare e olhe. Se for a armação antiga desta peça (por
   exemplo, a peça mudou de lugar), cancele, apague-a com `TRS_ARMARAPAGAR` numa barra dela e arme de novo. Sem isso, o aço
   sai em dobro.
4. Peça que saiu do projeto: a armação dela continua no desenho. Apague-a com `TRS_ARMARAPAGAR` numa barra.

**O que não é aceito**

| Mensagem | O que fazer |
|---|---|
| «não é prisma reto» | A peça tem forma que as receitas não atendem. Use `TRS_BARRA` ou `TRS_MALHA`. |
| «abertura que não atravessa a peça» | O vão é um rebaixo ou nicho. Use `TRS_BARRA` ou `TRS_MALHA`. |
| «peça pequena demais para esta receita» | Toda barra sairia com menos de 30 cm. Troque a receita ou use `TRS_BARRA`. |
| «trecho(s) menor(es) que 30 cm não armado(s)» | A peça foi armada, mas faltam essas barras curtas. Se precisar delas, use `TRS_BARRA`. |
| «a peça desta barra já tem outra armação» | A barra clicada sobrou de antes. Apague-a com `TRS_ARMARAPAGAR`. |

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

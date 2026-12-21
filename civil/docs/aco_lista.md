# aco_lista

Leitor STEP/IFC puro em `std` para armaduras (`IFCREINFORCINGBAR`, unidade `LENGTHUNIT`,
contagem de barras na `IFCPRODUCTDEFINITIONSHAPE`/`IFCSHAPEREPRESENTATION` e propriedades
`ISOCD3766ShapeCode` / `ISOCD3766ShapeParameter_*`), agrupamento por posição, numeração
estável `N1..Nn`, inclusão de posições avulsas, ajustes manuais do projetista (`VAR.`),
resumo separado por aço (`CA-50` / `CA-60`) e bitola com perda configurável (padrão `10%`),
e exportação CSV no padrão `POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.` + `RESUMO`.

## Módulo `chamadas` (passos 6.4 e 6.5)

- `PlanoCorte` + `Barra3D`: recorta e projeta barras 3D dentro da profundidade de visão;
  barras perpendiculares ao plano (cortadas) viram `ElementoCorte::Ponto` e barras no plano
  viram `ElementoCorte::Linha`.
- `agrupar_chamadas` / `formatar_texto_chamada`: agrupa barras vizinhas da mesma posição
  dentro do raio de agrupamento (`1` barra -> `"N60"`, `5` barras -> `"5N267"`), com
  identificador determinístico `N{pos}_{indice}` para carimbo XDATA.
- `formatar_etiqueta_detalhe`: formata a etiqueta de detalhe no padrão do escritório com
  ponto decimal (`"N96 Ø12.5 mm C/15 cm C=500 cm"`).
- `gerar_detalhe_dobrado` / `TipoDobra`: gera vértices 2D, ganchos e `CotaExterna` para
  detalhes dobrados (`Reta`, `L`, `U`, `EstriboFechado`).

Depende apenas de `civil_base`, `aco_catalogo` e da biblioteca padrão (`#![forbid(unsafe_code)]`).
Reexporta na raiz `Aco`, `Bitola`, `ErroCatalogo`, `excede_comprimento_padrao` e o módulo `formato` (de `aco_catalogo`), para o plugin usar pelo mesmo caminho; quando o plugin depender de `aco_catalogo` direto (Parte 3), o reexport sai.

## Módulo `corte` (Parte 2A: corte por plano e chamadas)
Biblioteca pura, sem CAD. Unidades em metros. O espelho do protótipo do diretor está em
`armadura-corte/prototipo/corte.py`; os números dos testes saem de `casos.py`. Não é reexportado
na raiz da crate: use `aco_lista::corte::…`.

- Campo `conjuntos` de `PosicaoLista`: tamanho (nº de barras) de cada conjunto, na ordem de
  `eixos`; a soma é `eixos.len()`. Vazio = divisão desconhecida (a posição inteira é um conjunto).
  Um conjunto é um grupo de barras iguais distribuídas, ou seja, um `IfcReinforcingBar` do Revit.
  Desenho com XRecord de esquema 1 ou 2 não tem conjuntos: a posição vira um conjunto só, e o «C/…»
  do texto completo sai misturado; reimportar o IFC resolve.
- `conjuntos_da_lista`: uma `ConjuntoBarras` por conjunto (diâmetro em metros, comprimento em cm
  inteiros e espaçamento nominal). Sem soma exata, a posição inteira vira um conjunto.
- `PlanoDeCorte::vertical` e `PlanoDeCorte::horizontal`: o plano de corte. O vertical vale só no trecho
  A→B (u de 0 a |AB|, com a cota de baixo e de cima, se houver) e olha para a esquerda de A→B. O
  horizontal é a planta na cota z, olhando para baixo. `cortar` devolve, para cada conjunto com barra
  visível, os pontos cortados, as linhas e os topos.
- `gerar_chamadas` e `posicionar_chamadas`: uma chamada de corte por sequência de pontos cortados
  (dentro de cada fileira, ver R5) e uma de vista por conjunto com linhas ou topos; o texto e a
  posição na borda da peça.
- Regras (o texto abaixo segue o protótipo):
  - **R1, visibilidade.** Distância atrás do plano `d = (p − O)·w`. Visível se `−1 mm ≤ d ≤ profundidade`
    e o ponto está dentro da janela (se houver).
  - **R2, ponto cortado.** Um trecho que troca de lado do plano conta como cortado se a inclinação
    tem seno de pelo menos 0,5 (30°). O ponto fica na posição em que o trecho cruza o plano, e
    precisa cair dentro da janela (com a tolerância de 0,1 mm). d só conta como frente se
    d < −0,5 µm (na grade de 1 µm, −0,5 µm exato vale 0). O ponto cortado é interpolado com os
    valores crus de d; uma barra que termina a menos de 0,5 µm à frente do plano pode dar o ponto
    até 1 µm além da ponta (sem efeito no desenho). Vértice no plano: barra que vem da frente e
    termina no plano é cortada; a que sai do plano para trás não é.
  - **R3, linhas.** O eixo recortado pela fatia e pela janela vira uma polilinha em `(u, v)`. Um
    pedaço cuja caixa tem diagonal menor que 1,5 diâmetro é um ponto de topo (centro da caixa), a
    não ser que a mesma barra tenha ponto cortado a menos de 1,5 diâmetro dele.
  - **R4, por conjunto.** Barra com ponto cortado manda as linhas para `linhas_cortadas` (só
    desenho) e não conta na vista. Barra sem ponto cortado conta uma vez em `em_vista` e manda
    linhas e topos para a chamada de vista. Linhas iguais (mesmos vértices a 0,1 mm) viram uma só,
    com a multiplicidade somada, também quando uma está desenhada no sentido oposto da outra. A
    exceção: se uma coordenada cai exatamente na meia casa da grade de 1 µm (k + 0,5 µm), as duas
    linhas podem não se juntar.
  - **R5, chamadas.** Por conjunto, os pontos cortados se separam em FILEIRAS pela ordem do ponto ao
    longo da sua barra (`cortados_ordem`: o 1º cruzamento de cada barra forma uma fileira, o 2º
    outra, e assim por diante). A ordem conta TODOS os cruzamentos da barra (com seno de pelo menos
    0,5), também os que caem fora da janela; só os de dentro entram em `cortados`. Assim, com barras
    iguais, cada perna fica na mesma fileira mesmo quando a janela corta a 1ª perna de algumas barras.
    Se `cortados_barra` ou `cortados_ordem` não tem o tamanho de `cortados` (conjunto montado à mão),
    cada ponto vira uma barra própria, na ordem 0. Dentro de cada fileira: uma `Corte` por sequência
    (quantidade = nº de BARRAS distintas entre os pontos da sequência; a sequência quebra quando um vão
    passa de 2,5 vezes o vão mediano). **U cortado duas vezes: uma chamada por fileira de pontos (uma em
    cada perna).** Uma barra reta (um cruzamento só) fica na fileira 0; com janela, o ponto que sobra
    mantém a ordem do seu cruzamento. Uma `Vista`
    (quantidade = `em_vista`) se houver linhas ou topos. A ordem final é posição, âncora pela grade
    (`u`, `v`), tipo. Id `N{pos}_{k}`, com `k` contado de 1 por posição.
    Avisos: conjunto com barras em sentidos opostos mistura as pernas nas fileiras; estribo com
    transpasse cortado na sobreposição dá chamadas sobrepostas; barra em V que só encosta no plano
    pela frente dá 2 pontos coincidentes e 2 chamadas empilhadas; por trás, nenhum ponto. A soma das
    quantidades `Corte` é o nº de pontos cortados, não de barras.
  - **Conjunto com diâmetro inválido** (não finito ou não positivo) é ignorado por `cortar`, e nada
    dele entra na saída.
  - **Grade de 1 µm.** Toda ordenação e todo desempate do módulo comparam coordenadas arredondadas à
    grade `civil_base::tol::QUANTUM_ORDEM_CORTE` (1 micrômetro), nunca o número cru: duas coordenadas na
    mesma casa empatam, e vale a ordem de desempate. Assim, o ruído de ponto flutuante não decide a
    ordem. A distância 2D é `sqrt(dx² + dy²)`.
  - **Texto.** Curto: `N7` ou `5N7`. Completo: `5 N7 Ø12.5 mm C/15 cm C=250 cm`, sem `C/…` se não
    houver espaçamento. Diâmetro e espaçamento com ponto decimal e sem zeros à direita.
  - **R6, posição do texto.** Cada chamada vai para a borda da sua peça (conjuntos a até 8 alturas de
    texto uns dos outros). O lado é o candidato mais perto da borda, com empate na ordem cima, baixo,
    esquerda, direita: um lado só troca o anterior se ganha mais de 0,1 mm. O candidato «perto» da
    borda é o que fica até 0,1 mm além do mínimo do lado. As duas comparações são feitas na grade de
    1 µm (ver Grade de 1 µm, acima). Em cima e embaixo, o texto vai em fileiras (passo 1,8 altura).
    Nas laterais, é uma pilha (passo 1,6 altura), recentrada pela metade do empurrão médio.
    A âncora final é o ponto do elemento mais perto da ponta do texto. A largura é 0,7 altura ×
    número de caracteres.
- Erros (`ErroCorte`): plano com A = B, profundidade não positiva ou coordenada não finita
  (`PlanoInvalido`); janela com mínimo não menor que o máximo ou com NaN (`JanelaInvalida`);
  altura de texto não positiva ou não finita (`AlturaTextoInvalida`). Barra com menos de dois pontos
  ou com coordenada não finita é ignorada; nada entra em pânico.

De onde vem: no Revit, a vista de Corte, depois «Identificar por categoria» e «Anotação de vários
vergalhões», uma chamada por vez (nomes a confirmar com o Edsãn). No TRSul, `TRS_ARMADURACORTE`
(Parte 2B) corta e chama tudo de uma vez.

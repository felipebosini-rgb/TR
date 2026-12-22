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

## Módulo `encosto` (Parte 3A1: encosto da barra no contorno e distribuição)

Biblioteca pura, em centímetros, no plano 2D do contorno. Segue o protótipo do diretor
(`prototipo/encosto.py`) linha a linha, exceto nos três pontos corrigidos na revisão da rodada 2:
lado do meio com projeção com sinal, área do contorno relativa ao primeiro vértice e teto de
barras. Não é reexportado na raiz: use `aco_lista::encosto::…`.

- Cobrimento: distância da face do concreto à face da barra. O eixo da barra anda sobre o
  contorno deslocado para dentro de `e = cobrimento + Ø/2` (a face da barra fica a um
  cobrimento da face do concreto, e o eixo, a meio diâmetro dela).
- Lado de dentro: `σ = +1` quando o contorno é anti-horário e não se inverte (ou horário e
  invertido). A normal para dentro de um lado de direção `d` é `σ · (−d.y, d.x)`.
- Canto: o vértice do eixo é o cruzamento das retas do eixo de dois lados seguidos. O desvio
  do canto é o ângulo entre as direções, com sinal.
- Cota externa de um lado: o trecho da reta do eixo até o vértice, menos `r · tan(|θ|/2)`,
  mais o ajuste do motor (`ajuste_cota_cm`). Vale por canto em cada ponta do lado.
- Lado do meio (de uma barra de três lados ou mais): a cota é a PROJEÇÃO COM SINAL de
  `A_j − A_{j−1}` sobre a direção do lado, mais as sobras dos dois cantos (não é a distância).
  Assim, um lado que não cabe dá projeção não positiva e o erro é `NaoCabe`, e não uma barra que
  parece caber (regra D2 abaixo).
- Lado que não cabe (regra D2 da rodada 3): no 1º lado com ponta no cobrimento, nos lados do meio e no
  último lado com ponta no cobrimento, a projeção com sinal é testada ANTES de somar as sobras dos
  cantos. Se ela não passa de `tol::COMPRIMENTO`, o erro é `NaoCabe`, e não uma cota positiva que o
  motor recusa depois como `TrechoCurto`. Cota digitada não passa por essa conta.
- Ponta livre «no cobrimento»: a ponta termina a um cobrimento da reta do lado vizinho (o
  lado que vem antes do primeiro, ou depois do último). O ponto `G` é esse cruzamento no
  início.
  - Ponta no cobrimento só é exata em canto reto: em canto agudo, o gancho ou a ponta do estribo
    pode entrar no cobrimento; o comando avisa pela folga mínima.
  - Com vizinho reentrante, a ponta no cobrimento passa um cobrimento além do canto, para dentro
    da outra perna da peça.
- Ponta livre com cota digitada: a cota externa do lado vale o número digitado, contado a
  partir do canto. Numa barra de um lado só, a cota de fim não é aceita.
- Ganchos: o ângulo entra positivo no pedido; o encosto põe o sinal (vira para dentro do
  contorno).
- Distribuição (`distribuir`): `D = comprimento − 2·cobrimento − Ø` (as barras de ponta com a
  face no cobrimento). Com espaçamento máximo `s`, `n = teto(D/s) + 1`, regra medida no Revit.
  Com quantidade `n`, o passo é `D/(n − 1)`. O início é `cobrimento + Ø/2`. Uma barra só dá
  passo zero. `D` negativo dentro de `tol::COMPRIMENTO` vale zero; abaixo disso a peça não
  comporta a barra.
- Teto de barras: `MAX_BARRAS_CONJUNTO` (10 000). `distribuir` devolve `ValorInvalido` se o número
  de barras, calculado ou pedido, passar do teto. A conta é feita em `f64` e comparada ANTES da
  conversão para inteiro, para que um espaçamento minúsculo não aloque milhões de eixos.
- Área do contorno (`limpar_contorno`): a área com sinal é calculada em coordenadas relativas ao
  primeiro vértice. Em coordenadas de UTM, o produto em coordenadas absolutas perderia a
  precisão. Os vértices devolvidos não mudam.
- Clique (`escolher_lados`): o lado de referência é o mais perto do clique, comparado na grade
  de `tol::QUANTUM_ORDEM_CORTE`; empate vai para o menor índice.
- `folga_minima_cm`: menor distância entre a polilinha do eixo e a borda do contorno. Devolve
  `None` se a polilinha cruza a borda ou tem vértice fora do contorno. Serve só para AVISAR:
  a barra de arranque pode sair do contorno de propósito.
- Tolerâncias: todas vêm de `civil_base::tol` (`ANGULO`, `HV`, `COMPRIMENTO`, `AREA`,
  `QUANTUM_ORDEM_CORTE`, `FOLGA_ARREDONDAMENTO_CORTE`). Nenhum número de tolerância fica no módulo.

## Módulo `conjunto` (Parte 3A2)

Biblioteca pura. Não é reexportado na raiz: use `aco_lista::conjunto::…`. Um conjunto modelado é
uma barra lançada no TRSul e repetida `n` vezes na direção perpendicular ao seu plano. O registro
guarda a receita (não o eixo); o eixo de cada barra é recalculado da receita.

- Chave de posição: aço, bitola, uso, cotas em décimos de mm, desvios em centésimos de grau e, para
  cada gancho, o desvio em centésimos de grau e a ponta em décimos de mm. Se o primeiro desvio da
  sequência [gancho de início, cantos, gancho de fim] for negativo, o sinal de todos é trocado: a
  barra espelhada é a mesma barra virada. A ordem dos lados não se normaliza (L de 100 × 20 e L de
  20 × 100 são posições diferentes).
- Numeração (N) de um conjunto novo: se já existe conjunto com a mesma chave, o N dele. Senão, o
  maior entre o maior N já usado por conjunto (não desce ao remover), o maior N da lista e o maior
  N dos conjuntos, mais um. Conjunto modelado nunca casa com posição da lista, mesmo com medidas
  iguais.
- Substituição (`RegistroConjuntos::substituir(lista, id, novo)`): troca os dados de um conjunto
  sem trocar o id nem a posição no vetor; devolve o N. Id que não existe é `Inexistente(id)`. O
  novo passa pela mesma validação do `inserir` (inclusive o eixo). Regras do N, nesta ordem: (c)
  chave nova igual à antiga: o N fica; (d) senão, se OUTRO conjunto tem a chave nova: o N dele; (e)
  senão, se nenhum OUTRO conjunto usa o N antigo: o N antigo fica (a posição só mudou de forma);
  (f) senão, o mesmo cálculo do `inserir` (maior entre `maior_pos`, o maior N da lista e o maior N
  dos conjuntos, mais um). `maior_pos` sobe se preciso; `maior_id` não muda. Em qualquer erro, o
  registro fica como estava.
- Registro em texto: a primeira linha é `H|maior_pos|maior_id`; depois, uma `J|…` por conjunto, com
  os campos separados por `|`. Os números são escritos com a precisão de ida e volta do Rust, então
  a leitura reproduz o registro exato. Linha que não se lê, ou que falha na validação, vira erro.
- Composição (`compor`): a saída é a lista atual mais uma posição por N dos conjuntos, em ordem de
  N. A quantidade é a soma dos `n`; o comprimento unitário vem do eixo arredondado ao cm; cada
  barra tem o seu eixo 3D. Se um N de conjunto já existe na lista, o erro é `PosicaoRepetida`.
  Barra acima de 12 m gera o mesmo aviso de `adicionar_avulsa`.
- Piso da numeração da lista: `ListaDeFerros::adicionar_avulsa_com_piso` e
  `ListaDeFerros::mesclar_reimportacao_com_piso` numeram as posições novas a partir de
  `max(maior N da lista, piso) + 1`, com `piso` vindo de `RegistroConjuntos::piso()`. Com piso 0,
  o comportamento é o de sempre. Numa mescla com lista antiga vazia e piso maior que zero, as
  posições novas são renumeradas em sequência a partir de `piso + 1`.
- Validação (`validar`): tudo finito; `id` e `pos` não nulos (regra D3: `id 0` ou `N 0` é
  `ValorInvalido`, e na leitura `LinhaInvalida`); `1 <= n <= MAX_BARRAS_CONJUNTO` (10 000); passo `>= 0`;
  cobrimento `>= 0`; `|eixo_x|` e `|eixo_y|` a menos de `tol::HV` de 1; `|eixo_x · eixo_y| <= tol::HV`.
- Nome do formato (`formato`). Lê os mesmos valores inteiros da chave (cotas em décimos de mm, desvios
  em centésimos de grau), então nome e N nunca discordam: dois conjuntos com a mesma chave têm sempre o
  mesmo nome. «90°» = desvio de 9000 centésimos de grau em módulo, comparação exata de inteiros, sem
  `tol::ANGULO` (em UTM, o ruído de ponto flutuante não pode fazer um estribo virar «Livre», regra D1
  da rodada 3). Canto de 90° de 90,004° passa; de 90,006° não.
  - "Reta": 1 cota e nenhum gancho. Parâmetros: A.
  - "L": 2 cotas, um desvio de 90°, nenhum gancho. Parâmetros: A, B.
  - "U": 3 cotas, dois desvios de 90° de mesmo sinal, nenhum gancho. Parâmetros: A, B, C.
  - "Estribo": 4 cotas, três desvios de 90° de mesmo sinal, gancho nas duas pontas, e as cotas
    opostas iguais em décimos de mm (`cotas[2] = cotas[0]` e `cotas[3] = cotas[1]`). Parâmetros:
    A = cota 1, B = cota 2, C = ponta do gancho de início.
  - "Livre": todo o resto. Parâmetros: todas as cotas, com letras a partir de A; ganchos não entram.
  - Formato "Livre" ainda não tem detalhe de dobra desenhado.
- Leitura do registro (`de_linha` e `de_linhas`): `de_linha` também monta o eixo, então a linha
  que a composição recusaria depois já é recusada na leitura. `de_linhas` apara cada linha (tira o
  `\r` do fim e os espaços das pontas) antes de ler. Dois conjuntos com o mesmo N e chaves
  diferentes são `LinhaInvalida`.

Limite conhecido: conjunto modelado não se funde com posição lida do Revit de mesmas medidas; cada
origem tem o seu N (rever na parte de transição).

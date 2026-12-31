# aco_lista

Leitor STEP/IFC puro em `std` para armaduras (`IFCREINFORCINGBAR`, unidade `LENGTHUNIT`,
contagem de barras na `IFCPRODUCTDEFINITIONSHAPE`/`IFCSHAPEREPRESENTATION` e propriedades
`ISOCD3766ShapeCode` / `ISOCD3766ShapeParameter_*`), agrupamento por posição, numeração
estável `N1..Nn`, inclusão de posições avulsas, ajustes manuais do projetista (`VAR.`),
resumo separado por aço (`CA-50` / `CA-60`) e bitola com perda configurável (padrão `10%`),
e exportação CSV no padrão `POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.` + `RESUMO`.

Avisos da lista (`ListaDeFerros::avisos`): a barra ou a posição com mais de 12 m avisa. Aço e bitola que não
existem juntos também avisam (`aco_catalogo::aviso_aco_bitola`): CA-60 acima de Ø10 mm e CA-50 abaixo de Ø6,3 mm
(NBR 7480, 4.1). Na leitura do IFC, esse aviso sai uma vez por combinação de aço e bitola, na ordem das barras
(ids STEP), e só quando o arquivo escreve CA-50 ou CA-60 no `SteelGrade` ou no `ObjectType`; aço ausente ou
desconhecido não avisa (a leitura põe CA-50, sem aviso). Na posição avulsa (`adicionar_avulsa`), cada inclusão
avisa a sua, sem deduplicar.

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

- `pela_linha` (Parte 8A, formato Livre): a polilinha aberta é o eixo da barra, com cantos vivos. Tira ponto repetido
  (até `tol::COMPRIMENTO`, em cm) e vértice alinhado (ângulo até `tol::ANGULO`, ou a ponta do lado mais curto a até
  `tol::COMPRIMENTO`, em cm, da reta do outro: em UTM, o vértice posto sobre uma reta inclinada cai a ~1e-7 cm dela, e
  só pelo ângulo a barra reta sairia com dois lados e outro N); volta de 180°, com a mesma régua, ou menos de 2 pontos dá
  `LadosInvalidos`. Não confere se o lado cabe nas dobras: isso é o `TrechoCurto` do motor, ao montar o eixo. A cota sai
  na ordem em que a linha foi desenhada: a mesma barra desenhada da outra ponta tem outra chave e outro N (como o L
  20 × 56 e o L 56 × 20).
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

- Décimos de mm (Parte 8A): a cota entra com a folga `tol::EMPATE_DECIMO_MM` antes do arredondamento, então o meio de
  um décimo sobe sempre (36,625 cm vira 3663). Na leitura, dois conjuntos do mesmo N podem diferir de até 1 décimo em
  cada cota e em cada ponta de gancho (o resto tem de ser igual): um desenho anterior à folga junta num N cotas que hoje
  caem em décimos vizinhos (36,62 e 36,62499999), e ele tem de abrir, também depois de inserir, trocar ou apagar. Dois N
  antigos que agora têm a mesma chave ficam como estão. Desenho gravado com a folga pode não abrir na versão anterior.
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
- Casamento na reimportação (`mesclar_reimportacao`, `mesclar_reimportacao_com_piso`): casa só pela chave (aço,
  bitola, formato, comprimento do modelo); a antiga casa se o formato dela, aparado, decodificado ou nu (com `\X\` ou
  `\X2\` ainda sem decodificar), for igual ao da nova. `mesclar_reimportacao_com_n(nova, piso, n_gravado)` com `n_gravado = true` faz antes um
  passe de MESMO N e mesma chave, para que um N gravado não passe para outra posição. Use `true` só com o N
  vindo do arquivo: `ler_ifc_armaduras_com_origem` diz se a lista saiu pelo N gravado (no IFC do Revit o N é
  inventado pelo leitor). Uma antiga que não casa e tem chave de outra que casou sai como «fundida» ou «sumiu do
  modelo», conforme a chave.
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

## Módulo `malha` (Parte 4A: armadura de área)

Biblioteca pura: `aco_lista::malha`. Tradução de `prototipo/malha.py` (versão 3), função a função, na
mesma ordem das regiões e das comparações. Tudo em cm no plano do contorno; coordenadas 3D em metros.

- Lados do contorno (regra dos lados): um lado é o conjunto de trechos seguidos. Cada trecho entra se
  o ângulo com o trecho mais comprido do lado até ali é de até `tol::ALINHAMENTO_BARRA_GRAUS` (0,1°),
  ou se o afastamento dele (o menor dos dois comprimentos vezes o seno do ângulo) é de até
  `tol::FOLGA_ALINHAMENTO_CM` (0,15 cm: dois vértices arredondados a 1 mm desencontram até 1,41 mm, e
  um trecho curto não tem ângulo confiável). Vértice no meio de um lado reto não o parte. O
  comprimento e a direção do lado são os da corda, do primeiro ao último ponto. A volta começa num
  canto, para não partir o lado que contém o vértice 0.
- `direcao_alinhada(contorno, pedida)`: a direção de barra. Com `pedida = None`, a do lado mais
  comprido do contorno (empate dentro de 0,0001 cm: o de menor ângulo com o eixo x, depois o
  primeiro), no sentido de x positivo. Com `pedida = Some(d)`, a do lado mais comprido que faz com
  `d` (módulo 90°) um ângulo de até `tol::ALINHAMENTO_BARRA_GRAUS` (0,1°); sem lado assim, devolve
  `d`. Nos dois modos, percorre os lados (não os trechos). `PedidoMalha.angulo_rad` é `Option<f64>`:
  `None` usa o lado mais comprido. A direção 2 é a esquerda da 1.
- `barras_da_direcao(contorno, aberturas, pedido)`: barras de uma direção. Contorno e aberturas são
  limpos (vértice repetido some; o sentido não importa) e conferidos por `simples`: recusa cruzamento
  ou toque de lado com lado não vizinho e lado que volta sobre o anterior. As linhas vêm de
  `encosto::distribuir` sobre a altura do contorno no plano local, com origem no primeiro vértice e
  eixo x na direção. Mais de 10 000 linhas numa direção dá `MuitasBarras`.
- Extremos (b0 e b1): repete a busca até estabilizar. Conta o lado quase paralelo à barra (até
  `tol::ALINHAMENTO_BARRA_GRAUS`) ou com desnível de até `tol::FOLGA_ALINHAMENTO_CM` (0,15 cm: dois
  vértices arredondados a 1 mm desencontram até 1,41 mm, e isso não é degrau). O ponto mais para dentro
  do lado fixa a borda. Um lado a 0,1° não sobe a borda além de `folga + tan(0,1°) × largura do
  contorno`, para que um arco de trechos curtos não seja subido trecho a trecho.
- Cada linha é cortada pelo interior e pelas regiões proibidas: por aresta, o retângulo da aresta
  deslocado `cobrimento` para dentro do concreto; por vértice reentrante, o quadrilátero do canto ou,
  no canto agudo (`|M − v| ≥ 2c`), a cunha. Não entra a cunha de vértice com `y ≤ b0` ou `y ≥ b1`: a
  barra já fica a pelo menos o cobrimento dele (é o caso do dente de 1 mm no lado, que cortava a 1ª
  barra). O comprimento mínimo efetivo de um trecho é
  `max(comprimento_minimo_cm, 1 cm, ajuste das duas pontas)`. Trecho abaixo disso não vira barra e
  conta em `curtos`. Linha sem nenhuma barra conta em `linhas_vazias`. A distribuição das linhas usa a
  regra do pedido (espaçamento máximo ou quantidade) pelo `encosto::distribuir`.
- Dobras das pontas (`DobraDaPonta`, `dobra_borda` e `dobra_abertura` do pedido): a ponta que encosta
  numa abertura usa a dobra da abertura; as demais, a da borda. A dobra sai do motor de formatos: a
  perna (`L(perna, 100)`) dobrada a 90°, com acréscimo `L − 100` e ajuste `raio + Ø/2`. Uma perna que
  não comporta a própria dobra dá `Formato`.
- Emenda (`Emenda {traspasse_cm, alternada}`, por direção; `PedidoMalha.emendas_alternadas`): se
  alguma barra, com as dobras, passa de 12 m (`aco_catalogo::COMPRIMENTO_MAXIMO_PADRAO_CM`), a direção
  é refeita com a largura reservada de 2Ø e cada barra longa sai em peças. A 1ª peça cabe com a dobra
  da ponta inicial; a última leva a dobra da ponta final; entre elas, traspasses. O traspasse é o
  pedido, arredondado a 0,01 cm. As peças ficam a ∓Ø/2 da linha. Nas linhas alternadas (`alternada`),
  as emendas vão e voltam (ida e volta), com salto de 2 linhas. `emendas` conta as emendas. Uma linha
  é coincidente (`emendas_coincidentes`, contada em linhas e não em emendas) quando alguma das suas
  emendas cai a menos de `AFASTAMENTO_EMENDA` (1,2) traspasse, menos 0,01 cm, de uma emenda da linha de
  cima ou de baixo (`k ± 1`). Só nas alternadas; nas outras, zero. Traspasse ≤ 0 dá `ValorInvalido`.
  Se a barra não cabe com o traspasse e as dobras (traspasse grande demais), ou se a peça que sobra
  (a penúltima, quando a perna é comprida demais) fica menor que o traspasse mais o ajuste da dobra
  inicial, dá `Traspasse`. Se a segunda passada (2Ø) não comporta duas barras lado a lado na emenda, dá
  `EmendaNaoCabe`. Traspasse que arredonda para 0,00 também dá `ValorInvalido`.
  Proporção na seção (`mais_da_metade_na_secao`, da passada que vale, a 2Ø): em cada centro `x` de emenda,
  `emendadas` são as linhas com um centro a menos de `AFASTAMENTO_EMENDA · traspasse − 0,01` cm de `x` (faixa
  aberta), e `barras` são as linhas com um trecho que contém `x` (fechado) mais as emendadas. Cada linha conta
  uma vez por seção, mesmo com duas emendas perto (`unir`). `contagem_nas_secoes` faz isso por busca binária,
  `n log n`, sem laço entre centros; a regra é `traspasse::proporcao`. `barra_longa` é o `longa` da primeira
  passada: existe com ou sem emenda.
- Agrupamento (`GrupoDeBarras`): barras de linhas seguidas formam um grupo quando têm o mesmo início
  (até 0,05 mm, `tol::MEIO_DECIMO_MM`), a mesma cota (até 0,05 mm), o mesmo comprimento em centésimos,
  as mesmas pontas (`PontaDaBarra`: `Borda`, `Abertura` ou `Emenda`) e o mesmo salto. O passo entre
  as barras do grupo é o passo da direção vezes o salto. A busca olha os grupos da linha `k − salto`.
- `aberturas_fora(contorno, aberturas)`: índices das aberturas que estão fora do contorno. Uma
  abertura é fora quando nenhum vértice nem ponto médio de lado dela está dentro do contorno, nenhum
  lado do contorno está dentro dela e nenhum lado cruza. Vértice sobre a borda (até
  `tol::COMPRIMENTO`) conta como toque, não como dentro. Só compara com o contorno, não as aberturas
  entre si. Abertura que contém o contorno inteiro não é fora. Abertura cujos pontos de prova estão
  todos sobre a borda do contorno (abertura igual a ele) cobre a peça: também não é fora.
- `armar(pedido, plano)`: a malha nas faces pedidas (contorno, oposta ou ambas). Ordem dos conjuntos:
  direção 1 (face do contorno, depois a oposta, grupo a grupo), depois a direção 2. Cada conjunto vira
  um `NovoConjunto` com distribuição de início 0, passo e n; cobrimento e aço do pedido. Conjunto
  dobrado passa por `formato::eixo_plano`. Em `ConjuntoDaMalha`, `oposta` e `segunda_direcao` dizem a
  face e a direção. `ResumoDirecao` traz linhas, barras por face, curtos, linhas vazias, emendas e
  linhas coincidentes por face, e os campos `mais_da_metade_na_secao` e `barra_longa` (copiados de `BarrasDaDirecao`).
- Dobras de cada face: a perna vai até o cobrimento da outra face quando `perna_cm` é `None`. Com duas
  direções, a camada externa fica a `cobrimento` da face; só a interna fica a `cobrimento + Ø` da
  externa (`externa_e_a_2` escolhe qual é a externa).
- Ângulo: cosseno ou seno de módulo até `tol::ANGULO` vira exatamente 0 e ±1.
- Conferências antes do cálculo, todas `ValorInvalido`: números finitos (inclusive a origem do plano);
  cobrimento, diâmetro e espessura positivos; comprimento mínimo não negativo; perna positiva quando
  dada; `u` e `v` unitários e perpendiculares (a menos de `tol::HV`). Espessura: `2·cobrimento + Σ Ø`
  com uma face e `2·cobrimento + 2·Σ Ø` com as duas; não pode passar da espessura, a menos de
  `tol::COMPRIMENTO`; senão `EspessuraInsuficiente`.
- Total de barras (todas as faces e direções) acima de `MAX_BARRAS_MALHA` (20 000): `MuitasBarras`,
  conferido antes de montar os conjuntos. Cada direção também tem o teto de `encosto` (10 000 barras
  por conjunto de distribuição).
- Erros do contorno: `ContornoInvalido` e `AberturaInvalida(i)` (índice a partir de 0 no dado e de 1
  no texto), `ContornoCruzado` e `AberturaCruzada(i)`, `NaoCabe` e `EmendaNaoCabe`.

Limitações: as linhas não se redistribuem ao lado de uma abertura; o canto vivo da abertura desloca a
ponta como em `cunha`; barra de borda inclinada vira um conjunto por barra (não se agrupa com as
vizinhas); as pernas das duas faces e das duas direções podem ocupar o mesmo lugar no modelo; emenda
numa linha que não pode alternar é contada, não corrigida; com emenda, a largura reservada é 2Ø na
direção inteira. Braço estreito que comporta uma barra e não duas lado a lado fica sem barra quando a
direção tem emenda (a linha do braço sai vazia, sem aviso próprio; `EmendaNaoCabe` só sai quando a
peça toda não comporta duas). A faixa da barra pode pisar até 0,05 mm (`tol::MEIO_DECIMO_MM`) no
cobrimento (`tol::MEIO_DECIMO_MM` na faixa, mais o arredondamento do comprimento e a cunha: até 0,1 mm
no total). Canto arredondado explodido em dezenas de trechos (um arco de 64 trechos por quarto de
volta, por exemplo) afasta a borda do extremo em até alguns centímetros, porque o trecho curto e
inclinado do arco conta até o teto, que cresce com a largura da peça. Em faixa estreita isso pode dar
`NaoCabe` indevido (uma faixa de 12 cm × 6 m com pontas de 64 trechos por quarto de volta dá esse
erro). A barra só se afasta da borda; o cobrimento é mantido. O plugin recusa polilinha com arco, então
só acontece com arco já explodido em muitos trechos.

## Módulo `concreto` (contorno do concreto no corte)

Espelha, função por função, o protótipo do diretor, versão 2 (`armadura-corte/concreto/prototipo/corte_concreto.py`,
fora do repositório). Recebe peças dadas por faces planas e devolve, para cada peça cortada pelo plano, as
polilinhas do contorno em `(u, v)`, em metros, e as pontas soltas. Só biblioteca: nada de CAD (o leitor do IFC
que alimenta o corte é a seção seguinte). O
arquivo dourado `tests/dados/concreto_dourado.txt` é cópia sem edição do protótipo v2 (428 cenas, tolerância de
4,5e-7 m por coordenada). O teste `tests/concreto_giros.rs` gira a estrutura em planta, 900 vezes de 0,1°.

Regras (comparam casas de uma grade de 1 µm; `q(x) = round_ties_even(x / 1 µm)`):

- **C1 (plano).** Origem `O`, eixos `u` e `v`, vista `w = v × u`; `d = (p − O)·w`. Um vértice é NEGATIVO
  se `q(d) <= 0`, senão positivo. Face no plano não é cortada; peça que só encosta no plano pela frente
  (`d >= 0`) é cortada na face que encosta.
- **C2 (seção de um sólido).** Para cada face, cada aresta que troca de lado dá um cruzamento calculado
  SEMPRE do vértice negativo para o positivo, com `t = d[a] / (d[a] − d[b])` limitado a `[0, 1]` (0 se o
  denominador for nulo). O ponto é projetado em `u` e `v` e encaixado na grade. Os cruzamentos da face
  (todos os laços juntos) são ordenados por `(u, v)` se a extensão em `u` for maior ou igual à em `v`,
  senão por `(v, u)`, e ligados aos pares. Número ímpar de cruzamentos: o último é descartado. Não há filtro
  de tamanho de laço, como no protótipo (laço de 2 pontos gera cruzamentos repetidos). Sólido com
  coordenada não finita é ignorado inteiro, sem pânico.
- **C3 (contorno da peça).** Nós comuns: as pontas de todos os segmentos da peça e o cruzamento próprio de
  cada par de segmentos. Solda: percorrendo os nós em ordem crescente, um nó a até 3 µm (distância
  euclidiana, `<=`) de um nó já aceito passa a valer o primeiro nó aceito que está nessa distância (o
  menor); senão vira nó aceito. Cada segmento, com as pontas trocadas pelos nós aceitos (se ficarem
  iguais, o segmento não aparece no resultado), é cortado por todo nó aceito que não é ponta dele, está a
  até 4 µm da reta dele (`<=`) e tem `0 < t < 1`. Um pedaço é borda se os dois lados dele, a 10 µm do
  meio, diferem em «dentro». «Dentro» = está em algum sólido DA PEÇA e em nenhuma abertura DA PEÇA. Assim,
  sólidos encostados não ganham linha no meio. Peça sem seção de sólido não aparece no resultado, mesmo
  com abertura cortada.
- **C4 (janela).** Liang-Barsky no retângulo `(u0, u1, v0, v1)` da janela, sem encaixe nos limites (podem
  ser infinitos). Segmento paralelo a um limite e fora dele não aparece no resultado; `t0 >= t1` também
  não. Sem janela, nada muda.
- **C5 (polilinhas).** Vizinhos num mapa ordenado; emenda-se em nó de grau 2, andando sempre pelo primeiro
  vizinho de aresta não usada. Vértice colinear em sequência: cada vértice é testado contra o último que
  ficou e o próximo da lista (no laço fechado, o próximo do último é o primeiro). Se está a até 4 µm da reta
  (`<=`) e entre os dois, ele é ignorado. Aberta: as duas pontas ficam. Laço fechado com menos de 3 vértices
  não aparece no resultado. Fechada = mais de 3 pontos e primeiro igual ao último; começa no menor vértice,
  e o 2º é o menor dos dois vizinhos dele. Aberta começa pela ponta menor. No fim, ordena por
  `(pontos, fechada)`.
- **Pontas soltas.** Para a seção de cada sólido e de cada abertura da peça, contam-se os pontos da grade em
  que chega um número ímpar de segmentos; o valor da peça é a soma. É INDÍCIO de sólido aberto, não prova:
  dá 0 quando as faces vizinhas dividem a aresta com as mesmas duas pontas (com coordenadas iguais); uma face
  com vértice no meio da aresta da vizinha pode dar falso positivo (385 de 2.000 cortes em coordenadas de
  1 µm, sem estragar o contorno). Sólido fechado costuma dar 0; caixa sem uma face dá 2.
- **Detalhe mínimo da regra.** Até 3 µm os nós se juntam. Faces paralelas da MESMA peça a menos de 11 µm uma
  da outra (vão ou película de 4 a 10 µm) podem fazer sumir uma face inteira, sem aviso. É limitação conhecida
  (I1 da 2ª revisão, não corrigida nesta etapa); não ocorre no IFC do Revit medido.

Resultado (`cortar_concreto(pecas, plano)`): uma entrada por peça que tem seção de sólido e pelo menos uma
polilinha, na ordem de `pecas`, com `peca` (índice), `polilinhas` e `pontas_soltas`. Peça que não atende não
aparece no resultado. O corte é sempre por peça, sem união de peças vizinhas.

Constantes (no topo de `concreto.rs`): `QUANTUM = tol::QUANTUM_ORDEM_CORTE` (1 µm). As quatro em casas da
grade ficam em `civil_base::tol` (com os mesmos valores): `SOLDA_CONCRETO_EM_QUANTA = 3.0` (solda de nós, 3 µm);
`TOL_PONTO_CONCRETO_EM_QUANTA = 4.0` (ponto em cima de segmento, 4 µm); `EPS_LADO_CONCRETO_EM_QUANTA = 10.0`
(amostra de cada lado, 10 µm); `DIST_COLINEAR_CONCRETO_EM_QUANTA = 4.0` (colinear, 4 µm). `FOLGA_BUSCA = 5`
(folga, em casas, só da busca por faixa de `u`; não é tolerância) fica em `concreto.rs`.

## Leitor do concreto do IFC (`ifc::concreto`, Parte C1b)

Espelha, função por função, o protótipo do diretor (`armadura-corte/concreto/prototipo/concreto_ifc.py`, fora do
repositório). O protótipo usa o IfcOpenShell só para ler o STEP; a geometria é feita no Rust, como nas barras.
`ler_ifc_concreto(conteudo)` devolve `LeituraConcreto { pecas, avisos }`; as peças são a entrada de
`cortar_concreto`. Reusa do `ifc.rs`, sem mudar nada nele, o analisador STEP, as contas de eixo, a unidade e a
georreferência.

- **O que lê.** Peças de concreto dos 26 tipos abaixo, em ordem crescente de id. Só a representação `Body`.
  Aberturas: as de `IFCRELVOIDSELEMENT` cuja peça está nessa lista, em ordem de id. A abertura do todo (elemento
  decomposto por `IFCRELAGGREGATES`) vale também para as partes, subindo por todos os níveis: é o caso da janela
  ligada à parede de uma parede em camadas. Vale também quando o todo não é de um dos 26 tipos (por exemplo
  `IFCCURTAINWALL`); e, se uma parte aparece em duas relações de decomposição (fora da norma), vale a de maior id.
  - IFC2X3 e IFC4 (15): `IFCWALL`, `IFCWALLSTANDARDCASE`, `IFCCOLUMN`, `IFCBEAM`, `IFCSLAB`, `IFCFOOTING`,
    `IFCPILE`, `IFCSTAIR`, `IFCSTAIRFLIGHT`, `IFCRAMP`, `IFCRAMPFLIGHT`, `IFCROOF`, `IFCPLATE`, `IFCMEMBER`,
    `IFCBUILDINGELEMENTPROXY`.
  - IFC4 (7): `IFCBEAMSTANDARDCASE`, `IFCCOLUMNSTANDARDCASE`, `IFCMEMBERSTANDARDCASE`,
    `IFCPLATESTANDARDCASE`, `IFCSLABSTANDARDCASE`, `IFCSLABELEMENTEDCASE`, `IFCWALLELEMENTEDCASE`.
  - IFC4X3 e partes de elemento (4): `IFCBUILDINGELEMENTPART`, `IFCBUILTELEMENT`, `IFCCAISSONFOUNDATION`,
    `IFCDEEPFOUNDATION`.
- **Itens.** `IFCEXTRUDEDAREASOLID`; `IFCFACETEDBREP` (laços da face: primeiro os `IFCFACEOUTERBOUND`, depois os
  `IFCFACEBOUND`, cada grupo na ordem do arquivo); `IFCMAPPEDITEM` com `IFCCARTESIANTRANSFORMATIONOPERATOR3D`
  (até 8 níveis de mapeado, o de topo contando, dentro de mapeado).
- **Operador (regra da norma, `IfcBaseAxis`).** `Z` = Axis3 normalizado (padrão `(0,0,1)`); `X` = Axis1 (padrão
  `(1,0,0)`, ou `(0,1,0)` se `Z` é paralelo a X) sem a componente em `Z`, normalizado; `Y0 = Z × X`; `Y = −Y0` se
  Axis2 (padrão `(0,1,0)`) · `Y0 < −tol::ANGULO`, senão `Y = Y0`. Escala `s` (padrão 1) multiplica `X`, `Y` e `Z`;
  origem = LocalOrigin. Sem Axis2, o Y fica do lado do Y do mundo, mesmo que espelhe; por isso um operador sem
  Axis2 pode espelhar a peça, como na norma.
- **Perfis.** `IFCRECTANGLEPROFILEDEF`; `IFCARBITRARYCLOSEDPROFILEDEF` e `IFCARBITRARYPROFILEDEFWITHVOIDS` só com
  `IFCPOLYLINE` (último ponto igual ao primeiro, até 1e-9 em cada coordenada da unidade do arquivo, sai);
  `IFCCIRCLEPROFILEDEF` como polígono de 64 lados, o 1º ponto em `(r, 0)`.
- **Avisos (texto exato).** `#id TIPO: geometria não lida (motivo)`: a peça não entra.
  `#id TIPO: abertura #id não lida (motivo)`: a peça entra sem essa abertura. `motivo` é o nome do tipo STEP
  não lido (ex.: `IFCBOOLEANCLIPPINGRESULT`, `IFCCOMPOSITECURVE`) ou uma frase curta (`colocação ilegível`,
  `entidade ilegível`, `coordenada não finita`, `item mapeado em ciclo ou fundo demais`). Peça sem sólido não
  entra e não avisa; peça sem `Body` ou com representação `$` também não. Unidade ou georreferência que não se lê:
  `Ok` com zero peças e um único aviso `concreto não lido: <motivo>`. Só arquivo sem entidades é erro
  (`IfcSemEntidades`).
- **Unidades.** Comprimento: `IFCSIUNIT` sem prefixo (metro), `CENTI` ou `MILLI`; outro prefixo ou unidade
  convertida de comprimento dá `concreto não lido`. Ângulo: radiano ou grau. A georreferência (IFC4
  `IFCMAPCONVERSION`, ou `ePSet_MapConversion` do site no IFC2X3) é aplicada depois da escala, como nas barras.
- **Não lê.** Curvas no perfil que não sejam polilinha (`IFCCOMPOSITECURVE`, `IFCTRIMMEDCURVE`, ...); booleanas
  (`IFCBOOLEANCLIPPINGRESULT`, `IFCBOOLEANRESULT`); superfícies; meio-espaço (`IFCHALFSPACESOLID`); itens fora da
  lista acima. Não filtra por material.
- **Limitações conhecidas.** Sólido sem volume (profundidade 0, raio 0, perfil com menos de 3 pontos) entra sem
  aviso e não aparece no corte. Linha STEP ilegível some sem aviso, como nas barras.
- **Testes.** Unitários em `src/ifc/concreto.rs`; integração em `tests/concreto_ifc.rs` (dourado do sintético,
  cortes do sintético, e o IFC real só com `TR_GABARITO_SFQ_IFC`, que nunca é copiado para o repositório).

A tolerância de ponto repetido do perfil (`civil_base::tol::PONTO_REPETIDO_PERFIL_IFC`, 1e-9 na unidade do
arquivo IFC, e não em metros) fica em `civil_base::tol`, com as demais tolerâncias do concreto.

## Troca em grupo (`RegistroConjuntos::trocar_grupo`)

`trocar_grupo(lista, antigos, novos)` tira os conjuntos `antigos` e insere todos os `novos` de uma
vez, ou não muda nada. Com `antigos` vazio é a criação em grupo. Devolve `(id, pos)` de cada novo, na
ordem de `novos`.

- Id de `antigos` fora do registro é `Inexistente(id)`; id repetido conta uma vez. Cada novo passa
  pela validação do `inserir` (inclusive o eixo). Ids: `maior_id + 1, + 2, …`, na ordem.
- N, em duas passadas. Na 1ª, chave igual à de um conjunto que fica leva o N dele; senão, chave igual
  à de um antigo leva o N dele. Na 2ª, as chaves que sobram (na ordem da primeira aparição; chave
  repetida tem o mesmo N) pegam o menor N antigo ainda livre: livre é o N de antigo que nenhum
  conjunto que fica usa e que nenhum novo pegou. Sem livre, `max(maior_pos, maior N da lista, maior N
  dos conjuntos) + 1`, e os seguintes, +1 cada.
- `maior_pos` e `maior_id` sobem se preciso e nunca descem. Cada chave é calculada uma vez.
- Em qualquer erro (inclusive estouro de id), o registro fica como estava.

## Leitura de posição dos IFC do civil (Parte 5A)

- `ler_ifc_armaduras` lê o N de cada barra de `Pset_TRSulArmadura.Posicao`, gravado como `IFCLABEL('N<n>')`.
  A regra é estrita: `n` é inteiro maior ou igual a 1, sem espaço (`' N1 '` não é lido). N ausente ou
  ilegível vale como «sem N».
- Agrupamento: se todos os conjuntos têm N e não há conflito, agrupa por N. Conflito (dois conjuntos com o
  mesmo N e aço, bitola, formato ou comprimento diferentes) volta à regra antiga (aço, bitola, formato,
  comprimento) e emite um aviso que começa por `N<n> `. N só em parte dos conjuntos, ou nenhum N legível em
  arquivo em que alguma barra tem `Pset_TRSulArmadura`, volta à regra antiga com o aviso «armadura com barras sem
  N legível». Nenhum `Pset_TRSulArmadura` em nenhuma barra: regra antiga, sem aviso.
- Mesmo N e mesma chave com cotas diferentes entre conjuntos: um aviso por arquivo com a contagem («N conjunto(s)
  com cotas diferentes das do primeiro de mesmo N»); valem as cotas do primeiro conjunto.
- Textos STEP (`'…'`): decodificados uma vez, na leitura. `''` é `'`; `\\` é `\`; `\X\hh` é o byte ISO 8859-1;
  `\X2\HHHH…\X0\` são unidades UTF-16 (par substituto vira um caractere); `\X4\HHHHHHHH…\X0\` são caracteres;
  `\S\c` é o caractere de código `c` + 128. Sequência malformada fica como está. Vale para o formato, o `Posicao`
  e os nomes de Pset e propriedade. `normalizar_formato` faz isso no texto cru; `aparar_formato` (listas já lidas,
  reimportação) só tira as pontas, para não decodificar duas vezes.
- Os psets de cada barra são lidos na ordem do id STEP, então o resultado não depende da ordem do mapa de
  entidades. Quantidade: `Pset_TRSulArmadura.Quantidade` quando existe, senão a contagem dos itens.
- Arquivo sem `Pset_TRSulArmadura` (ex.: Revit) renumera as posições como antes, sem aviso.

## Módulo `peca` (Parte 6A: armação padrão de pilar e viga)

Biblioteca pura: `aco_lista::peca`, função `armar_prisma(prisma, pedido, pose)`. Tradução de
`prototipo/prisma.py` (Diretor, 23/12/2026, versão 2), função a função (`estribos`, `longitudinais`,
`armar_prisma`), na mesma ordem das comparações. Tudo em cm no referencial local; a pose leva ao 3D, em metros.
O plugin (parte seguinte) usa as duas fileiras e a pele para as quatro faces do pilar.

- Referencial local destro `(A, B, L)`, `L = A × B`: `L` é o comprimento (de 0 a `comprimento_cm`), `A` a largura
  (de −a/2 a +a/2) e `B` a altura da seção (de −b/2 a +b/2). A origem é o centro da seção na face `L = 0`. A pose
  traz a origem em metros e os eixos unitários `a` (A) e `b` (B), perpendiculares; `L = a × b`, também unitário.
  Pilar: `L` = +Z. Viga: `L` vai do início ao fim, `A = Z × L`, `B = L × A` (sobe).
- Saída, na ordem: estribos (início, meio, fim; só os que existem), inferior (face `B−`), superior (`B+`), pele `A−`
  e pele `A+`. Cada conjunto tem a origem já na 1ª barra, com `inicio_cm = 0`.
- Estribos: fechado `(a − 2c) × (b − 2c)`, gancho de 135° com ponta `ponta_gancho_cm` (estribo). O primeiro
  estribo fica a `c + dt/2` da face `L = 0`, e o último a `c + dt/2` da face `L = comprimento`.
  - Zona adensada do início (e do fim, idem): comprimento medido a partir do EIXO do 1º estribo da zona (a
    `c + Øt/2` da face), não da face, com passo `≤ espaçamento da zona`, pontas incluídas. Zona com comprimento
    zero não existe. No P2 (zona de 50 cm), a zona vai até 53,4 cm da face.
  - Meio: pontos internos de `(x0 + z_ini, x1 − z_fim)` com passo `≤ espaçamento`. As pontas do meio são das
    zonas, ou do próprio meio quando a zona vizinha não existe.
  - Junção: com as duas zonas, sobra do meio menor que `Øt` conta como junção (não cabe estribo ali). Sai sem
    conjunto do meio, e a zona do fim perde o 1º estribo, que já é o da zona do início (V3: 6 + 5 = 11 estribos,
    último em 103,315 cm; V4, sobra de 0,37 cm: 6 + 5 = 11, último em 103,685 cm, maior vão 10,37 cm).
  - Estribos vizinhos (de qualquer conjunto de estribo) com eixos a menos de `Øt` um do outro: `NaoCabe`.
    Dentro de cada conjunto basta o passo; entre conjuntos vizinhos, o último de um com o 1º do seguinte.
- Recuos das fileiras em U (regra nova, para as pernas e as curvas não atravessarem outra fileira nem a pele).
  `r(Ø)` é o raio do eixo da dobra da barra (`raio_eixo_cm`, uso barra):
  - inferior em U: a superior (reta ou em U) recua `Ø_inf + r(Ø_inf)`;
  - superior em U e inferior reta: a inferior recua `Ø_sup + r(Ø_sup)`;
  - pele: recua o maior `recuo da fileira em U + Ø + r(Ø)` entre as fileiras em U (0 se nenhuma é em U);
  - as duas em U: a perna da superior é recusada se passar de `b − 2(c + Øt) − Ø_inf`.
  «Recuar» é a ponta da barra ficar a `c + recuo` das faces `L = 0` e `L = comprimento`: a origem anda `recuo`
  em `+L` e a cota do corpo perde `2·recuo`. Corpo negativo (`comprimento − 2c − 2·recuo < 0`) é `NaoCabe`.
  Exemplo V1 (20×50×500, c 3, Øt 6,3; inferior 3Ø16 perna 30; superior 2Ø10 perna 30; pele 2Ø8): a superior começa
  em `L = 9,9` (corpo 481,2) e a pele em `L = 13,4` (corpo 473,2); a inferior fica em `L = 3,8`.
- Longitudinais: fileira reta (sem perna) de `comprimento − 2c − 2·recuo + espera` ao longo de L, com a origem em
  `L = c + recuo`. Fileira com perna: U de duas pernas para dentro da seção (cota externa `perna`) e corpo de
  `comprimento − 2c − 2·recuo`; com perna, não há espera. A perna é recusada (`PernaMaiorQueASecao`) se passar de
  `b − 2c − 2Øt` (a ponta não pode passar do lado oposto do estribo). `n = 1` fica no meio da largura. A barra de
  canto não acompanha a curva do estribo.
- Pele: `n` barras retas por lado (`A−`, `A+`), entre a fileira de baixo e a de cima, em partes iguais; o eixo a
  `c + dt + d_pele/2` da face lateral; origem em `L = c + recuo da pele`. Só com as duas fileiras.
- Espera: prolonga a ponta reta além de `L = comprimento`. Espera com alguma perna é `ValorInvalido`. A espera não
  tem teto.
- Recusas, na ordem: validação dos números (`ValorInvalido`; pose com `a` e `b` unitários, perpendiculares e
  `a × b` unitário, tudo a menos de `tol::HV`); fileiras que se sobrepõem (`NaoCabe`); estribo que não cabe nas
  dobras ou nos ganchos (`EstriboPequeno`); `D < 0` (`NaoCabe`); zonas maiores que `D` (`ZonasMaioresQueAPeca`);
  conjunto de estribo com mais de `MAX_BARRAS_CONJUNTO` barras (`MuitasBarras`, dentro dos estribos, antes da
  conferência de passo); estribos vizinhos mais juntos que `Øt` (`NaoCabe`); com as duas fileiras em U, a perna
  da superior (`PernaMaiorQueASecao`); depois cada fileira (inferior, superior) e a pele (`NaoCabe`, ou
  `PernaMaiorQueASecao` na perna); por último, conjunto com mais de `MAX_BARRAS_CONJUNTO` barras (`MuitasBarras`).
  `Formato` vem do motor de formatos (pino da norma, receita).
- Folgas: as comparações de `1e-9` do protótipo usam `tol::FOLGA_ARREDONDAMENTO_CORTE` (mesmo valor); as de
  `1e-6` da caixa do estribo usam `tol::HV`.
- Limites (a biblioteca não resolve, o plugin ou a norma tratam):
  - o gancho do estribo cai sempre no mesmo canto e pode ATRAVESSAR barra interna, pele e a curva ou a perna da
    barra em U, também em seção comum, em até cerca de 1,7 cm com barra grossa;
  - a barra de canto não acompanha a curva do estribo;
  - barra maior que 12 m não é dividida aqui (a lista de ferros avisa);
  - espera sem teto;
  - com as duas zonas e sobra de `Øt` ou mais sem estribo interno, os dois estribos da sobra ficam tão perto
    quanto a sobra;
  - zona única que deixa sobra menor que `Øt` é recusada (`NaoCabe`); com as duas zonas a mesma sobra vira junção.
    Quem chama deve limitar a zona a `D − Øt` ou usar `D` inteiro;
  - não há comprimento mínimo de corpo reto: em peça muito curta o recuo pode deixar barra de milímetros, e corpo
    curto demais para as dobras sai como `Formato(...)`. Quem chama (o plugin) deve recusar peça curta antes;
  - tamanho do recuo: `Ø + r(Ø)` = 4Ø até Ø16 (raio 3Ø) e 5,5Ø de Ø20 em diante (CA-50); o da pele soma os das duas fileiras
    em U; os estribos dentro do recuo ficam sem a barra de canto da fileira recuada;
  - pele só existe com as duas fileiras;
  - não há conferência de espaçamento mínimo entre barras pela norma (só a de caber lado a lado); esta função
    não confere a relação com os valores da NBR 6118: os avisos de detalhamento saem do módulo `avisos` (Parte 1);
  - cobrimento de cada barra é conferido nos testes, não na função;
  - o teste de choque do repositório cobre só longitudinais e pele, em CA-50, pose identidade e até 60 cm das
    pontas; não cobre estribos.
- Testes: `tests/peca_dourado.rs` com `tests/dados/prisma_dourado.txt` (360 casos: 300 aceitos, 60 recusados,
  1 381 conjuntos; o tipo do erro e aço, uso, `inicio_cm` e cobrimento de cada conjunto são conferidos);
  `tests/peca_revisao.rs` (testes sugeridos pela revisão da Parte 6A); em `peca.rs`, os casos P1, P2, V1 a V7,
  R1 a R4 e o teste de choque (V1, V6, V7 e três peças a mais: a folga entre o eixo de uma barra em U e o de
  outra fileira ou da pele, junto das pontas, é ao menos a soma dos raios − 0,02 cm).

## Módulo `peca_malha` (Parte 6B: laje, sapata, parede e muro)

Biblioteca pura: `aco_lista::peca_malha`, funções `armar_laje`, `armar_sapata`, `armar_parede` e `armar_muro`.
Tradução de `prototipo/pecas_b.py` (Diretor, 23/12/2026), função a função, na mesma
ordem (a ordem decide qual recusa sai). As barras de malha vêm de `malha::armar` (Parte 4); a dobra e o estribo
do arranque, de `peca` (Parte 6A, `receita_do_estribo`). Contas em cm no referencial local; a saída (origens e
eixos) sai em metros no 3D, pela pose.

- Pose: `PoseDaPeca { origem_m, e1, e2 }`. `e1` e `e2` são unitários (a menos de `tol::HV`) e perpendiculares;
  `e3 = e1 × e2`. Um ponto local `(p1, p2, p3)` em cm vai a `origem_m + 0,01·(p1·e1 + p2·e2 + p3·e3)`. Pose
  fora disso é `ValorInvalido`.
- Referencial local por peça:
  - laje: no plano do contorno, em cm; o contorno e as aberturas são polígonos nesse plano;
  - sapata: origem no centro da face de baixo do bloco, X e Y no plano da sapata, Z para cima. O pilar fica
    centrado em `(centro_x, centro_y)`, com o eixo A girado `angulo_rad` em relação a X;
  - parede e muro: `L` ao longo da parede (de 0 a `comprimento_cm`), `T` transversal (as faces `T+` e `T−` são
    as duas faces da parede) e `Z` para cima. Parede trapezoidal simétrica: espessura `espessura_base_cm` na
    base e `espessura_topo_cm` no topo.
  - muro: a parede fica sobre a sapata, com a pose subida de `espessura_sapata_cm`; a sapata é uma laje de
    `comprimento × largura_sapata_cm` no plano do seu topo.
- Saída de cada peça: conjuntos (`ConjuntoArmado`, com papel, direção e o `NovoConjunto`) e resumos
  (`ResumoArmado`, um por direção de malha). Cada conjunto tem a origem já na primeira barra, com `inicio_cm = 0`.
  A ordem é a do protótipo:
  - laje: face do contorno (direção 1, depois 2), depois a face oposta;
  - sapata: malha inferior, arranques inferiores, superiores, pele `A−`, pele `A+`, estribos do arranque;
  - parede: face `T+` (vertical, horizontais), depois `T−`;
  - muro: parede (`T+`, `T−`), sapata superior, sapata inferior.
- Regras:
  - Laje: cada face tem a direção 1, a direção 2 (opcional), dobras nas bordas e nas aberturas, e a perna das
    dobras (`None` = até o cobrimento da outra face). A espessura tem de comportar as camadas das duas faces com
    seus cobrimentos; a perna digitada é conferida contra a espessura e o cobrimento da outra face.
  - Sapata: a malha inferior exige as duas direções e não aceita traspasse. A dobra na borda é aceita: a margem
    do pé cresce para `c + max(Ø_i + r_i)` (é o caso S1). A dobra na abertura é ignorada, porque a sapata não tem
    abertura. O pilar tem de caber no topo da sapata (`topo_x_cm`, `topo_y_cm`), não no bloco. Regras dos
    arranques (as do protótipo):
    - o pé fica sobre a malha, com o eixo em `z = c + d1 + d2 + Ø/2`, virado para fora da seção do pilar;
    - a haste vertical fica encostada na barra do pilar, deslocada um Ø para dentro da seção (nas fileiras, em
      B; na pele, em A), e sobe até `espera` acima do topo da sapata;
    - a dobra inteira fica dentro do bloco: `z + Ø/2 ≤ hb − c` e `z + r(Ø) ≤ hb`;
    - um arranque por barra longitudinal do pilar, com a mesma bitola; um conjunto por fileira e por lado de
      pele; a pele exige as duas fileiras;
    - estribos do arranque (`estribos` dentro da sapata, com `aco_estribo` e o cobrimento do pilar): em partes
      iguais entre `z_a = c + d1 + d2 + Ømax + r(Ømax) + Øt/2` e `z_b = hb + hp − c − Øt/2`; um só fica no meio.
      A receita é a de `peca::receita_do_estribo`.
  - Parede: a face tem a vertical (pela face, com pé se a face tiver `pe_cm`) e as horizontais por dentro, por
    uma chamada de `malha::armar` numa direção. Regras (as do protótipo):
    - vertical: acompanha a face inclinada; topo a `c` do coroamento e base a `c` da base; a 1ª e a última a
      `c + Øv/2` das pontas, com passo até `espacamento_vertical_cm`. Com pé, em L, virado para fora da face, com
      o eixo abaixo da base (cota dada por quem chama) e a ponta não passando de `|T| = pe_tmax`; a dobra inteira
      fica abaixo da base, e o eixo da curva fica a pelo menos `c + Øv/2` do canto que a face faz com a base
      (`folga_canto`);
    - horizontal: no plano da face, com cobrimento `c + Øv`; a 1ª e a última ficam a `c + Øv` da base e do
      coroamento, na vertical (eixo em `c + Øv + Øh/2`); emenda por traspasse acima de 12 m quando há traspasse pedido. A espessura passada à
      malha é `et + Øv`, só para a conferência dela;
    - espessura: `min(et, eb)·cos(alfa) ≥ 2c + Σ(Øv + Øh)` das faces armadas, com o cobrimento entrando duas
      vezes. A seção mais fina manda, também quando o topo é mais grosso que a base. Vertical com mais de
      10 000 barras é `MuitasBarras`.
  - Muro: a sapata é uma laje de `comprimento × largura_sapata_cm` no plano do topo, com a direção 1 transversal
    (T), e a parede fica centrada sobre ela. Regras (as do protótipo):
    - o topo mais grosso que a base é `ValorInvalido` (as hastes se cruzariam dentro da sapata); base mais larga
      que a sapata também é `ValorInvalido`;
    - o pé de cada face da parede é apoiado sobre a malha inferior: eixo em `z = c + soma(Ø da malha inferior) +
      Øv/2`, e tem de ficar abaixo da malha superior, `z + Øv/2 ≤ es − c − soma(Ø da malha superior)`; senão,
      `NaoCabe`. A ponta do pé não passa de `ls/2 − c`;
    - face da parede sem `pe_cm` é `ValorInvalido` (aqui toda face armada tem pé);
    - a malha da sapata do muro não admite dobra (`ValorInvalido`). O traspasse em cada direção é aceito, como na laje, e é o que divide a barra acima de 12 m.
    - a sapata do muro é armada com `placa`, com `fundo_segue_uxv: false` e `angulo_rad` de 90°.
- Recusas (`ErroPecaMalha`), na ordem do protótipo. Validação antes de tudo: todo número finito, pose válida,
  perna e traspasse dados positivos, espaçamento vertical finito e positivo, `n ≥ 1` no pilar.
  - `ValorInvalido`: número não finito, pose inválida, pedido sem face, sem as duas direções da sapata, traspasse
    ou perna não positivos, traspasse na malha inferior da sapata isolada, dobra na malha da sapata do muro,
    topo mais grosso que a base ou base mais larga que a sapata no muro; no muro, face da parede sem pé;
  - `Malha(ValorInvalido)`: plano (`u`, `v`) inválido na laje (não unitário ou não perpendicular), porque o plano
    é conferido pela malha;
  - `EspessuraInsuficiente`: espessura não comporta as camadas (na parede, a seção mais fina);
  - `PernaNaoCabe`: a perna digitada não cabe com o cobrimento da outra face;
  - `Malha(erro)`: qualquer erro de `malha::armar`;
  - `PilarForaDoTopo`: pilar não cabe no topo da sapata;
  - `PeForaDaSapata`: pé de arranque ou de vertical sai da sapata;
  - `EstriboPequeno`: estribo do arranque pequeno demais para as dobras ou os ganchos;
  - `Formato(erro)`: dobra que o motor de formatos não comporta;
  - `MuitasBarras`: conjunto com mais de 10 000 barras;
  - `NaoCabe`: as barras, dobras, verticais ou horizontais não cabem na peça ou no cobrimento.
- Folgas: `1e-9` do protótipo = `tol::FOLGA_ARREDONDAMENTO_CORTE`; `1e-4` da malha = `tol::COMPRIMENTO`
  (`TOL_MALHA`), usada na espessura da laje, da parede e do muro e na perna digitada, como no protótipo; `1e-6`
  da caixa do estribo = `tol::HV`. Não há constante nova em `tol.rs`.
- Limites aceitos (a biblioteca não os resolve; o plugin ou a norma tratam):
  - (a) o gancho do estribo do arranque atravessa a haste de canto, a fileira superior e a pele, até cerca de
    1,9 cm com Ø32 (a fileira superior, até cerca de 1,7 cm; a pele A+, até cerca de 1,1 cm); o gancho dos
    estribos do próprio pilar faz o mesmo com a haste na espera. Só o gancho atravessa, nunca os ramos;
  - (b) a haste vertical do muro atravessa a malha superior da sapata, sem conferência de choque;
  - (c) as pernas das duas faces da laje ocupam o mesmo lugar (o limite da Parte 4);
  - (d) pilar com fileira em U na base conflita com o arranque (o plugin trata);
  - (e) nenhuma barra fora da malha com traspasse é dividida acima de 12 m (vertical, arranque, malha da sapata
    isolada, horizontal sem traspasse); na laje e na sapata do muro, sem traspasse pedido, a barra sai inteira acima de 12 m;
  - (f) dentro da projeção do pilar vale o cobrimento do pilar;
  - (g) o estribo do arranque pode atravessar a perna da malha (dobra na borda) com o pilar junto à borda, até
    cerca de 1,3 cm;
  - (h) o pé do arranque só é conferido na ponta; com o pilar girado junto à borda, a raiz pode ficar até cerca
    de 0,4 cm abaixo do cobrimento;
  - (i) a biblioteca não confere espaçamento mínimo entre barras (quem chama escolhe o espaçamento);
  - (j) a conferência haste × haste é quadrática no número de barras do pilar (10 000 barras por fileira levam
    segundos);
  - (k) pilar de divisa (barras na face encostada na borda da sapata) é, na prática, sempre recusado com `PeForaDaSapata`,
    porque o pé vai para fora;
  - (l) com `PeDaParede` dado por fora do muro e face com mais de cerca de 36° de inclinação, a regra do canto
    não vê a face inclinada (o cobrimento pode cair cerca de 1 cm); em `armar_muro` não ocorre.
- Testes: `tests/peca_malha_dourado.rs` com `tests/dados/pecas_b_dourado.txt` (cópia sem edição do protótipo,
  449 casos: 79 laje, 170 sapata, 80 parede, 120 muro; 340 aceitos, 109 recusados; 4 013 linhas `C|` e 935 `R|`).
  Os totais são afirmados no teste. `tests/peca_malha_revisao.rs`: os testes sugeridos pela revisão da Parte 6B,
  que matam os mutantes que a entrega deixava vivos, mais o de plano inválido na laje e o de espaçamento vertical
  infinito no muro. Em `peca_malha.rs`, os casos L1, L2, S1, S2, S3, W1, W2, M1, M2, as 16 recusas R1 a R16, as
  variantes de erro, as regras de validação, a pose girada (uma peça de cada tipo, com origem e os eixos x e y de
  todo conjunto) e os casos de regressão dos mutantes (espessura da parede, limite de barras e pé da vertical sem
  cobrimento junto da base).
- Mutação: R04 (conferência `zb < za − FOLGA` do estribo do arranque) é equivalente: a primeira cláusula já a
  contém, pois `(n − 1)·dt ≥ 0`. Dos mutantes que a revisão deixou vivos, morrem todos, com
  `peca_malha_revisao.rs` ou com os testes de `peca_malha.rs`, exceto os equivalentes (X10, X39 e X43 da revisão).
- Mudança em `peca.rs`: só a extração de `receita_do_estribo` (`pub(crate)`), usada pela 6A e pela 6B, sem mudança
  de comportamento.

## Módulo `traspasse` (normas, Parte 2)

Conta pura (`aco_lista::traspasse`), sem pânico, em cm e MPa: o traspasse calculado das emendas. Trata da barra
tracionada na tensão máxima (As,calc/As,ef = 1), porque o programa não calcula esforço. Quem tem aço sobrando
digita um traspasse menor e recebe o aviso `TRASPASSE_CURTO`. As barras da emenda ficam encostadas (vão livre
zero), então o acréscimo do vão entre barras emendadas não entra. Não é dimensionamento: não confere esforço,
armadura transversal na emenda nem emenda comprimida.
Fôrma deslizante não é tratada; nela a aderência é má, e o traspasse calculado sai curto: digite o valor.

- **Itens da NBR 6118:2023 de cada conta**: resistência média à tração, 8.2.5 (a expressão muda acima de 50 MPa;
  fctd = 0,7 fctm/γc, com γc = 1,4, NBR 6118, 12.4.1, Tabela 12.1); coeficiente η1 da Tabela 8.2 da edição de 2023 (CA-50 2,25, CA-60 1,00);
  aderência, 9.3.1 (barra com mais de 45° é boa; senão, peça com menos de 60 cm é boa se o topo das barras está
  a até 30 cm do fundo, e de 60 cm em diante, se está a 30 cm ou mais do topo); tensão de aderência, 9.3.2.1, com
  η2 (boa 1,0; má 0,7) e η3 (1,0 até Ø32; (132 − Ø)/100 acima); comprimento básico ℓb = (Ø/4)(fyd/fbd), com
  fyd = fyk/1,15 (NBR 6118, 12.4.1, Tabela 12.1) e no mínimo 25 Ø, 9.4.2.4; traspasse ℓ0t = α·ℓb, 9.5.2.2.1 e Tabela 9.4, com α = 1,8 até metade
  das barras da seção emendada e 2,0 acima disso; emenda por traspasse só até Ø32, 9.5.2.
- **Mínimos**: 0,3 α ℓb, 15 Ø e 20 cm (9.5.2.2.1). Hoje nunca mandam, porque ℓb ≥ 25 Ø e α ≥ 1,8, logo α·ℓb ≥ 45 Ø (22,5 cm no Ø5). Ficam no código
  pela clareza; mutantes neles são equivalentes aceitos.
- **Proporção na seção** (`proporcao(emendadas, barras)`, `AteMetade` ou `AcimaDeMetade`): até metade é
  `2·emendadas ≤ barras`. Em seção com 10 barras ou mais, a barra ímpar não conta, e vale também
  `2·emendadas ≤ barras + 1`. Porquê da folga de 10 barras (plano, seção 2): em 21 linhas alternadas, 11 emendam;
  a barra ímpar é sobra da contagem numa faixa larga, e sem a folga lajes iguais teriam traspasses diferentes por
  uma linha. A conta sai em `u64`, então o dobro não estoura.
- **Aderência** (`aderencia(seno, altura, topo)`): `seno` é o seno do ângulo da barra com a horizontal. A folga do
  ângulo é `tol::ANGULO` sobre √½; a da distância de 30 cm é `tol::HV` (1e-6). `cm_inteiro` sobe com a folga
  `tol::FOLGA_ARREDONDAMENTO_CORTE` (1e-9): 68,0000000005 dá 68; 68,0001 dá 69.
- **Bitola e fck**: `emenda_por_traspasse` é `bitola ≤ Ø32`, pela ordem de `Bitola`. `traspasse_exato_cm` confere
  primeiro o fck (finito, de 15 a 90 MPa) e depois a bitola. `ErroTraspasse` tem `Display` em português.
  `comprimento_basico_cm` vale também para Ø40, que só não se emenda.
- **Traspasse pedido** (`Traspasse`): `Calcular` (padrão, campo vazio), `NaoEmendar` (0) e `Digitado(cm)`. A
  biblioteca não sabe quem o escolheu; a janela do plugin faz o mapeamento.
- **Dourados**: `tests/traspasse_dourado.rs` com `tests/dados/traspasse_dourado.txt` (cópia sem edição de
  `prototipo/dourado.txt`, a saída de `traspasse.py`: 1 320 linhas `L`, das quais 120 sem traspasse; 522 `A`;
  220 `B`; 147 `M`) e `tests/dados/secao_casos.txt` (`prototipo/secao.txt`, 16 casos com as duas passadas).
  `tests/dados/malha_secao.txt` (mais da metade e barra longa dos 360 casos de `malha_dourado`, do gerente) é
  conferido em `tests/malha_dourado.rs`. `tests/traspasse_regras.rs` cobre as fronteiras, as contas à mão, as
  folgas da aderência, os casos acima de 300 cm, os avisos, a mensagem de `EmendaNaoCabe`, o resumo de `armar` e
  o trapézio de 6 001 linhas em menos de 1 s. A contagem por fronteiras é conferida, em `malha.rs`, contra a conta
  direta em 300 malhas sorteadas.

## Módulo `avisos` (normas, Parte 1)

Conta pura (`aco_lista::avisos`): recebe os dados de uma peça já armada (pilar, viga, face de laje, parede ou
muro, sapata) e devolve os avisos de detalhamento que ela não cumpre. Os avisos não impedem nada e não são
dimensionamento: dizem onde conferir. Cada regra cita o item da norma no texto. Sem erro e sem pânico: entrada
inválida (número não finito, medida ou brita não positiva, cobrimento negativo) devolve lista vazia.

- Entradas: `DadosPilar`, `DadosViga`, `DadosDaFace` (laje, parede e muro) e `DadosSapata`. Medidas em cm, Ø em
  `Bitola`, brita em mm. As posições dos estribos são TODAS as da peça, em qualquer ordem: vale o maior vão entre
  vizinhas (`maior_vao_cm`), não o passo por conjunto.
- Saída: `Vec<Aviso>`, cada um com `codigo` (`CodigoAviso`), `valor` e `limite` (na unidade do código: cm, %,
  cm², contagem, ou mm nos dois de aço), `razao()` e `texto()`. As funções devolvem na ordem de `CodigoAviso`.
  `piores` reduz uma lista a um aviso por código.

| Código (sigla) | Regra, em palavras próprias | Item |
|---|---|---|
| `PilarParede` (`PIL_PAREDE`) | lado maior acima de 5 vezes o menor: pilar-parede, pede conferência própria | 18.4.1, 18.5 |
| `PilarBitolaMin` (`PIL_BITOLA_MIN`) | barra longitudinal abaixo de Ø10 mm | 18.4.2.1 |
| `PilarBitolaMax` (`PIL_BITOLA_MAX`) | barra longitudinal acima de 1/8 do lado menor | 18.4.2.1 |
| `PilarEstriboMin` (`PIL_ESTRIBO_MIN`) | estribo abaixo de 1/4 da barra longitudinal; a exceção vale só com o mesmo aço e passo até 9000·(Øt²/Ø)/fyk cm | 18.4.3 |
| `PilarEstriboPasso` (`PIL_ESTRIBO_PASSO`) | maior vão entre estribos acima do menor entre 20 cm, o lado menor e 12 Ø | 18.4.3 |
| `VaoMin` (`VAO_MIN`) | vão livre entre barras abaixo do maior entre 2 cm, o Ø e 1,2 vez a brita (pilar e viga) | 18.3.2.2, 18.4.2.2 |
| `PilarEspacamentoMax` (`PIL_ESP_MAX`) | eixo a eixo das barras longitudinais acima do menor entre 40 cm e 2 vezes o lado menor | 18.4.2.2 |
| `PilarFlambagem` (`PIL_FLAMBAGEM`) | barras que o canto do estribo não segura (alcance de 20 Øt, medido até o eixo; mais de 2 no trecho) | 18.2.4 |
| `PilarTaxaMin` (`PIL_TAXA_MIN`) | aço longitudinal abaixo de 0,4 % da seção | 17.3.5.3 |
| `PilarTaxaMax` (`PIL_TAXA_MAX`) | aço longitudinal acima de 8 %; em dobro com espera ou emenda no pé | 17.3.5.3 |
| `PilarCobrimentoSolo` (`PIL_COB_SOLO`) | pilar sobre sapata, ou arranque, com cobrimento abaixo de 4,5 cm | Tab. 7.2, nota d |
| `VigaEstriboMax` (`VIG_ESTRIBO_MAX`) | estribo acima de 1/10 da largura | 18.3.3.2 |
| `VigaEstriboPasso` (`VIG_ESTRIBO_PASSO`) | passo do estribo acima do menor entre 30 cm e 0,6 d | 18.3.3.2 |
| `VigaPeleArea` (`VIG_PELE_AREA`) | viga acima de 60 cm: pele abaixo de 0,10 % de b·h por face, com teto de 5 cm²/m | 17.3.5.2.3 |
| `VigaPelePasso` (`VIG_PELE_PASSO`) | viga acima de 60 cm: passo das barras de pele acima do menor entre 20 cm e d/3 (só com as duas fileiras) | 17.3.5.2.3, 18.3.5 |
| `LajeBitolaMax` (`LAJ_BITOLA_MAX`) | barra acima de 1/8 da espessura | 20.1 |
| `LajePassoPrincipal` (`LAJ_PASSO_PRINCIPAL`) | passo principal acima do menor entre 20 cm e 2h (15 Ø com Ø de 20 mm ou mais) | 20.1 |
| `LajePassoSecundaria` (`LAJ_PASSO_SECUNDARIA`) | passo secundário acima de 33 cm, quando passa do limite da principal | 20.1 |
| `SapataSemGancho` (`SAP_SEM_GANCHO`) | malha com pontas retas (aviso sem número) | 22.6.4.1.1 |
| `SapataGanchoCurto` (`SAP_GANCHO_CURTO`) | ponta dobrada mais curta que o gancho mínimo (8 Ø, mais o raio do pino e o Ø) | 9.4.2.3, 22.6.4.1.1 |
| `BritaCobrimento` (`BRITA_COB`) | brita acima de 1,2 vez o cobrimento | 7.4.7.6 |
| `AcoFioGrosso` (`ACO_FIO_GROSSO`) | CA-60 acima de Ø10 mm | NBR 7480, 4.1 |
| `AcoBarraFina` (`ACO_BARRA_FINA`) | CA-50 abaixo de Ø6,3 mm | NBR 7480, 4.1 |
| `CobrimentoBarra` (`COB_BARRA`) | cobrimento até a face da barra abaixo do Ø dela (dentro do estribo, c + Øt) | 7.4.7.5 |
| `TraspasseCurto` (`TRASPASSE_CURTO`) | traspasse digitado abaixo do calculado para a barra na tensão máxima (cm inteiro), com a folga de 0,02 cm; só em bitola que se emenda | 9.5.2.2 |
| `TraspasseBitola` (`TRASPASSE_BITOLA`) | barra acima de Ø32 mm com mais de 12 m, que não se emenda por traspasse: use luva ou solda (mm) | 9.5.2 |

- **Traspasse** (`avisos_do_traspasse(&DadosDoTraspasse)`, no máximo um aviso): uma direção já armada, com aço,
  bitola, fck, aderência, proporção, traspasse digitado (`Option<f64>`, em cm), emendas e `barra_longa`. Ø40
  longa dá `TraspasseBitola` (40 e 32) seja qual for o digitado, as emendas ou o fck. Nas bitolas que se emendam,
  `TraspasseCurto` só com digitado finito e positivo, emendas e digitado abaixo do exato (folga
  `tol::FOLGA_AVISO_CM`); o limite é o cm inteiro do exato, e o fyk é o de `avisos` (`fyk`, `pub(crate)`).
- **Folgas**: a medida passa do máximo quando `valor > limite + tol::FOLGA_AVISO_CM` (0,02 cm) e fica abaixo do
  mínimo quando `valor < limite − tol::FOLGA_AVISO_CM`. Taxa e área de aço usam `tol::FOLGA_RELATIVA_AVISO`
  (1e-9, relativa). O Ø do estribo e o da barra longitudinal se comparam sem folga (`dt < dl/4`).
- **Razão**: `valor / limite` nos máximos e `limite / valor` nos mínimos; infinito se um mínimo tem valor não
  positivo; 1,0 se o limite de um máximo não é positivo.
- **Empates**: um aviso por código, o de maior razão; no empate, fica o primeiro registrado. Nas duas direções
  de uma malha com mais de uma linha, a principal é a informada; sem ela, vale a que cumpre melhor (menor passo
  sobre o limite), e a de fora no empate.
- **Formatação do `texto()`**: cada número sai com 1 casa decimal (meio longe do zero); se valor e limite ficam
  iguais, passam a 2, depois 3, no máximo 4 casas. Tira zeros à direita e o ponto que sobrar, põe vírgula, e
  `-0` vira `0`. Textos em mm multiplicam por 10 a medida guardada em cm. O texto não tem prefixo de comando.
- **Fica de fora** (plano, seção 3; dito no guia): o limite de cortante alto da viga (20 cm e 0,3 d), que depende
  do cálculo; a relação vão/altura e a taxa máxima da viga; a regra de passo da sapata isolada; PIL_COB_SOLO,
  4,5 cm e a taxa em dobro pelo pé para a peça do Revit (que não tem ligação com sapata); o vão mínimo dentro
  da emenda; os ramos do estribo da viga; 20 % da secundária; 25 % da transversal no pilar-parede; o
  fendilhamento com Ø25 ou mais na sapata.
- **Dourado**: `tests/avisos_dourado.rs` com `tests/dados/avisos_dourado.txt`, cópia sem edição do dourado do
  protótipo (`regras.py dourado`, a saída do oráculo v2): 4 057 casos (57 fixos e 4 000 sorteados), 8 322
  avisos, siglas exatas e valor e limite com 1e-9 relativa, e a contagem por sigla. `tests/avisos_regras.rs`
  cobre os textos dos 26 códigos, as fronteiras de número, `razao` e `piores`, a entrada inválida, a peça
  30 × 40 com brita de 38 mm, o texto do aço igual ao do catálogo, a ordem dos códigos e a principal da face.

## Forma do concreto (Parte 6D1)

Biblioteca `aco_lista::forma`. Reconhece se um sólido de faces planas (`SolidoConcreto`, como o leitor do IFC
entrega) é prisma reto, propõe a receita (pilar, viga, parede, laje) e entrega medidas e pose prontas para
`peca::armar_prisma`, `peca_malha::armar_parede` e `peca_malha::armar_laje`. É tradução, função a função, do
protótipo do diretor (`prototipo/forma.py`, versão 3, 24/12/2026), que é a especificação. O plugin que usa isto é
a 6D2.

- `reconhecer(solido) -> Result<Forma, NaoReconhecido>`: `Forma::Caixa` (tampa retangular, sem furos) ou
  `Forma::Prisma` (contorno qualquer, com furos). Testa as direções das faces na ordem em que aparecem; a direção
  que falha em qualquer ponto (inclusive tampas diferentes ou tampa degenerada) dá a vez à seguinte, e a 1ª que
  passa vence. Se nenhuma passa, vale o motivo da 1ª direção testada. As tampas são comparadas já sem vértice
  colinear (um vértice colinear a mais numa tampa não recusa). O sentido das faces e dos laços não entra.
  Motivos (o `Display` traz os textos do protótipo): sólido vazio, coordenada não finita, face sem área, face
  inclinada, sólido sem espessura, vértice fora das duas tampas, tampa em mais de uma face, menos de três faces
  laterais, não é prisma reto, tampa degenerada, tampas diferentes.
- Proposta, `propor(&Forma) -> Option<ReceitaProposta>`. Na caixa, `dv` é a medida do eixo mais vertical, `dh1` a
  do horizontal mais comprido e `dh2` a do outro. Toda comparação `a ≥ b` é `a ≥ b·(1 − 1e-6)` (folga
  `EMPATE_FORMA`: a peça na fronteira cai sempre do mesmo lado). Regras, na ordem (a 1ª que vale decide):

  | # | Forma | Condição | Receita |
  |---|---|---|---|
  | 1 | caixa | `dv ≥ 3·dh1`, ou `dv ≥ 2·dh1` com `dh1 < 5·dh2` (seção alongada: 30 × 100 com 2,80 m) | pilar |
  | 2 | caixa | `dh2 ≥ 3·dv` | laje |
  | 3 | caixa | `dh1 ≥ 3·max(dv, dh2)` e `dv ≤ 5·dh2` (razão 5 exata é viga) | viga |
  | 4 | caixa | nenhuma acima: `dh2 ≥ dv` → laje; senão parede | laje ou parede |
  | 5 | prisma que não é caixa | menor lado da caixa do contorno ≥ comprimento | laje |
  | 6 | prisma que não é caixa | demais | nenhuma (`None`) |

  Casos da fronteira: sapata 2,0 × 1,5 × 0,6 é laje; viga 14 × 70 é viga; pilar 30 × 100 × 280 é pilar; sapata
  corrida estreita (0,6 × 0,3 × 10) é proposta como viga (regra 3).
- Receitas. `Caixa::como_pilar` e `como_viga` devolvem `(Prisma, PoseDoPrisma)`; `Caixa::como_parede` devolve
  `(Parede, PoseDaPeca)`; as estruturas das receitas estão em cm e a pose em metros. `Caixa::como_placa(eixo)`
  escolhe a espessura (`None` ou índice fora de `0..=2` = menor medida) e `Forma::como_placa()` dá a placa.
  `PrismaReto::laje()` devolve `(Laje, PlanoMalha)` em cm, com `fundo_segue_uxv: true`.
- Aberturas. `PrismaReto::com_aberturas(&[SolidoConcreto])` devolve `Result<PrismaReto, AberturaRecusada>`; o erro
  traz o índice da abertura na lista (a partir de 0) e o motivo (`Display`: «abertura N: motivo», N a partir de 1).
  Em três passos:
  1. as aberturas que tocam a placa (teste grosso pela nuvem de vértices) são projetadas no plano dela, na ordem da
     lista; as que não tocam são ignoradas, sem erro (em peça de vários sólidos, o vão é de outro sólido);
  2. ENTALHES primeiro: a lista pendente é percorrida em passadas sucessivas enquanto alguma abertura tocar o
     contorno (o entalhe de uma pode fazer a vizinha tocar). A que só encosta na borda por FORA (vão do vizinho
     rente à borda) é descartada, e o contorno sai igual; a que está fora sem tocar é descartada; a que cobre a
     peça é erro. Cada entalhe é feito sobre o contorno que já tem os entalhes anteriores, e depois dele os furos
     que a placa já tinha são conferidos contra o contorno novo;
  3. FUROS depois, na ordem da lista: abertura inteira dentro do contorno vira furo, conferida contra os furos já
     existentes. Furo igual a um que a placa já tem (a menos de 2 µm, `mesmo_poligono`) é ignorado: a janela
     repetida, ou a janela já furada no sólido e a mesma na lista, vira um furo só. Porta repetida também é
     ignorada, e a peça sai como com uma porta só.
  - Abertura que toca ou cruza a borda vira ENTALHE (`entalhar`): a abertura convexa é alargada de
    `ALARGA_ABERTURA_FORMA` (10 µm) e tem de cruzar o contorno em exatamente 2 pontos; o contorno novo é o trecho
    do contorno fora da abertura mais o trecho da abertura alargada que fica dentro da peça. Por isso o entalhe
    sai de 10 a 40 µm maior que a abertura. Porta rente ao pé da parede vira entalhe de 8 vértices; duas portas de
    mesma verga, em x de 1 a 2 e de 2 a 3 numa parede 6 × 3, viram um entalhe só de 10 vértices, com área 13,8 m².
  - Se o cruzamento cai em posição degenerada (em cima de um vértice ou sobre um lado paralelo), `entalhar` repete
    com 2, 3 e 4 vezes `ALARGA_ABERTURA_FORMA`: quatro tentativas no total (1×, 2×, 3× e 4×). Só depois da quarta
    recusa como «na borda».
  - `entalhar` recusa como «na borda» se a entrada tem número não finito, se o contorno ou a abertura tem menos de
    3 pontos, se a abertura não é convexa, ou se, nas quatro tentativas, um vértice da peça ou da abertura alargada
    cai em cima do outro contorno.
- Tolerâncias (`civil_base::tol`): `PLANO_FORMA` = 1e-6 m (vértice no plano da tampa, pontos iguais, colinear);
  `ANGULO_FORMA` = 1e-6 (seno ou cosseno; também a folga do sinal do eixo); `AREA_FACE_FORMA` = 1e-9 m²;
  `COMPRIMENTO` = 1e-4 m (espessura mínima: sólido com menos disso em alguma direção do plano, ou com o comprimento
  do prisma abaixo disso, sai «sólido sem espessura»; tampa cuja maior aresta no plano fica abaixo disso sai
  «tampa degenerada»); `EMPATE_FORMA` = 1e-6 (folga relativa das regras e de medidas que empatam);
  `ALARGA_ABERTURA_FORMA` = 1e-5 m (alargamento da abertura para achar o entalhe: a 1ª tentativa; as outras são 2×,
  3× e 4× esta).
- Motivos de abertura (`AberturaNaoServe`): abertura que não é prisma reto; abertura inclinada em relação à peça;
  abertura com furo; abertura que não atravessa a peça; abertura na borda da peça (entrada não finita, menos de 3
  pontos, não convexa, ou cruzamento degenerado nas quatro tentativas); abertura que cobre a peça; abertura que
  parte a peça (cruza a borda em mais de 2 pontos, inclusive quando sobraria um polígono só); abertura que toca
  outro furo.
- Limites:
  - não confere se o sólido é fechado: sem uma face lateral ainda é reconhecido;
  - a tampa tem de ser UMA face: tampa triangulada não é reconhecida por aquele eixo;
  - prisma comprido que não é caixa (seção qualquer extrudada ao longo do comprimento) não tem receita (`None`);
    pilar redondo, chanfrado ou em L também não tem receita, salvo quando o comprimento não passa do menor lado
    (laje);
  - parede com recorte no contorno (porta rente ao pé) é proposta como laje: é uma placa em pé, não uma parede;
  - abertura que não atravessa a espessura da peça é erro (`NaoAtravessa`), e quem chama decide; abertura na borda
    (porta rente ao pé) não é erro: vira entalhe;
  - vão no vazio de uma peça em L, dentro da caixa do contorno e sem atravessar a espessura, ainda é recusado
    («não atravessa»); o que atravessa a espessura e não toca a peça é ignorado;
  - duas janelas encostadas uma na outra, que não tocam a borda, continuam recusadas (`TocaOutroFuro`);
  - seção fora do esquadro por mais de 1e-6 (cosseno de canto) sai como prisma, sem receita de caixa (uma
    coordenada arredondada a 1 µm pode passar desse limite, e então não há receita);
  - eixo a 45° exatos: é empate entre vertical e horizontal. A escolha de `u` usa `|w_z| < COS45` estrito, e
    medidas que empatam (com a folga `EMPATE_FORMA`) ficam com o 1º eixo na ordem de aparição;
  - mureta baixa e comprida, 6 m × 1,2 m de altura × 0,3 m de espessura, é proposta como viga (regra 3); a mureta
    6 × 0,3 × 0,3 também é viga;
  - tira fina (17 µm, por exemplo): só é recusada na armação quando a tira é a peça inteira; tira ao lado de furo
    ou de porta arma normalmente, sem barra nela;
  - a classe do IFC não entra na proposta (só a forma e as proporções).
- Limites conhecidos (um por linha; o usuário troca a receita na janela, Parte 6D2):
  - a) três ou mais vãos encostados: a ordem da lista pode decidir entre aceitar e `ParteAPeca` (exemplo da revisão:
    porta A, bandeira só sobre a porta B, porta B); a recusa é sempre visível, nunca sai contorno errado;
  - b) vão redondo (ou polígono) com vértice que anda sobre a borda ao alargar, como o círculo de centro na borda ou
    no canto da peça: `NaBorda`;
  - c) janela dentro de outra janela: `TocaOutroFuro`; duas janelas que já vêm fundidas num furo só no sólido, com as
    duas na lista: `TocaOutroFuro`;
  - d) janela inteira dentro do vão de uma porta: some sem aviso (a peça final é a mesma);
  - e) faixa de menos de 1 µm entre o vão e a borda vira entalhe; acima disso vira furo com uma tira;
  - f) `propor` (com a medida mais vertical para cima, que é a pose que a proposta escolhe): bloco um pouco mais alto
    que largo (0,6 × 0,6 × 0,7) sai parede; viga chata de 3:1 ou mais (seção 80 × 25) sai laje; viga com vão menor
    que 3 alturas (1,5 m, seção 20 × 60) sai parede.
- Diferença do protótipo, só onde ele levanta exceção: face sem laço de fora vira `FaceSemArea` (o protótipo quebra
  com `IndexError`); aresta de comprimento zero na escolha do eixo `u` é pulada (o protótipo quebra com divisão
  por zero).
- Testes: `tests/forma_dourado.rs` com `tests/dados/forma_dourado.txt` (cópia sem edição do protótipo v3; 288
  casos: 32 `NAO`, 24 `ABERTURA_NAO`, 62 `COM_ABERTURAS`); `tests/forma_armar.rs`, oráculo de ponta a ponta (A1 a A7:
  pilar, viga, parede, laje, laje com abertura, parede com porta e parede com duas portas de mesma verga), com
  gerador determinístico e folgas medidas contra o sólido de entrada; `tests/forma_revisao.rs`,
  `tests/forma_revisao_vermelhos.rs`, `tests/forma_revisao_r2.rs`, `tests/forma_revisao_r2_vermelhos.rs` e
  `tests/forma_revisao_r3.rs` (testes das revisões do Opus); unidade em `forma.rs`.

## Módulo `croqui` e módulo `prancha` (Parte 7A: croqui da barra e aço por prancha)

Espelho do protótipo do diretor (`armaduras-modelar/parte7/7a/prototipo/croqui.py` e `prancha.py`), função por
função. Números e tolerâncias em `civil_base::tol` (`PLANO_CROQUI_CM`, `PONTO_REPETIDO_CROQUI_CM`,
`COMPRIMENTO_CROQUI_CM`, `MEIO_CM_CROQUI`); os ângulos e fatores do protótipo são `const` privadas no topo de
`croqui.rs`.

- `croqui::croqui_do_eixo(eixo, diametro_cm)`: eixo em metros, croqui em cm (pontos, lados com cota externa,
  normal, gancho, repetida, giros e raios). Erros em `SemCroqui`: `EixoInvalido`, `Curva`, `NaoPlana` (com as
  cotas), `ForaDoCorte` e `SemMedidas`.
- `croqui::croqui_no_corte(eixo, diametro_cm, plano)`: o mesmo croqui nas coordenadas `(u, v)` de um
  `PlanoDeCorte`; a barra precisa ser PARALELA ao plano, a qualquer distância (a folga de 0,05 cm vale na normal);
  se não, `ForaDoCorte`.
- `croqui::croqui_do_conjunto_no_corte(lista, indice, plano)`: para um conjunto da lista. `indice` é o de
  `conjuntos_da_lista(lista)`, o mesmo de `ConjuntoNoCorte::indice`. Usa o Ø do modelo (`bitola_modelo`, ou a
  adotada) e a 1ª barra utilizável do conjunto. Use esta função, e não `croqui_no_corte` com o eixo e o Ø do
  `ConjuntoNoCorte`: o Ø dele é o adotado (`VAR.`), e o eixo é o do modelo. Índice fora da lista ou conjunto sem
  barra utilizável: `EixoInvalido`.
- Regras novas do croqui (rodadas 2 e 3): arco é uma sequência de cordas de mesmo comprimento (até 1,75 Ø) com
  giro de até 13° entre elas (10° do passo mais o ruído das 4 casas); corda sozinha de até 1 Ø vale como corda,
  menos na ponta ou encostada num arco.
- Regra do gancho (decisão do diretor, rodada 3). Lado de ponta depois de canto de mais de 112,5° é gancho se:
  (a) a ponta reta tem até o maior entre 10 Ø e 10 cm, com 0,1 cm de folga, e, na barra de dois lados, é a menor
  das duas pontas; OU (b) a barra é estribo fechado, com qualquer comprimento de ponta. Fora disso, é lado cotado.
  Estribo fechado: quatro lados seguidos, três cantos de 90° para o mesmo lado e lados opostos iguais (pelo reto ou
  pela cota: com um gancho só, só a cota bate). Barra não plana só tem a parte (a).
- Mais de meia volta (giro acima de 181°) sem trecho reto esconderia um lado: `Curva`. Meia volta de 180° entre
  dois lados cotados abre a base como lado de `2r + Ø`, entre dois cantos de 90°. Barra reta que volta sobre si
  é `Curva`. Barras do mesmo N são o mesmo desenho se as cotas (até 1,02 cm) e os giros (até 2°) batem, na ordem
  ou invertidos.
- `croqui::croqui_da_posicao(posicao)`: com eixos, o croqui do 1º conjunto com barra utilizável; avisa uma vez se
  outros conjuntos do mesmo N têm forma ou cotas diferentes (cotas até 1 cm, na mesma ordem ou invertida). O aviso
  é `N{pos}: há barras com forma ou cotas diferentes no mesmo N; o croqui é o do 1º conjunto` (texto trocado na
  rodada 3). Sem eixo, pela receita do formato (`TipoDobra`). Avisos de comprimento (ajuste do modelo e soma
  diferente da lista).
- `prancha::distribuir_aco(lista, pedidos)`: dono de cada conjunto = 1º pedido que o mostra e conta; sobra; linhas
  de cada prancha (com `ver` e `barras_sem_prancha`); lista de aço por prancha, com a posição dividida só com os
  conjuntos do dono. Avisos (a), (b) e (c) como no módulo.
- Diferença entre o texto do briefing e o protótipo, resolvida pelo protótipo: `ver` de posição sem barra
  (`sem_barra`) recebe o dono dela quando ele não é a prancha que a mostra.
- Testes: `tests/croqui_dourado.rs` e `tests/prancha_dourado.rs` com os dourados copiados sem edição do protótipo
  (181 casos de croqui, 157 cenas de prancha); `tests/prancha_sfq.rs` só com
  `TR_GABARITO_SFQ_IFC`; casos da tabela da Parte 7A nos módulos `croqui.rs` e `prancha.rs`. O dourado do croqui
  foi trocado na rodada 3 pelo `croqui_dourado.txt` de 181 casos do protótipo (o `prancha_dourado.txt` não mudou).
  Os testes de revisão do Opus estão em `tests/croqui_revisao.rs` e `tests/croqui_revisao2.rs` (croqui) e
  `tests/prancha_revisao.rs` (prancha, com o oráculo barra a barra).

## Módulo `folha` (Parte 7B: arranjo da folha da prancha, A1 e A3)

Espelho do protótipo (`armaduras-modelar/parte7/7b/prototipo/folha.py`, com `celula`), função por função. Tolerâncias
em `civil_base::tol`: `FOLHA_MM` (0,001 mm), `DEGENERADO_FOLHA_MM` (1e-9 mm) e `PASSO_ARCO_FOLHA` (1e-6, passo do
arco; terceira tolerância, acrescentada porque o `src` não aceita literal com expoente negativo).

- `folha::arranjar_folhas(&PedidoFolha)`: cortes (com as escalas candidatas, `OpcaoEscala`) e tabelas em folhas
  `FormatoFolha::A1` (área útil [25, 45, 831, 584]), `A2` ([25, 45, 584, 410], papel 594 × 420 mm) ou `A3` ([25, 45, 410, 287]). Cada corte fica na maior escala
  que cabe; ao juntar, a escala só reduz até 1:50 (`ESCALA_JUNTA`). Devolve `Vec<Folha>` ou `ErroFolha`, sem pânico.
- Regras da revisão 2 (cada uma está no topo do arquivo que a tem):
  - Cota não atravessa outro trecho da barra: o traço do lado até a cota não pode cruzar a barra (`cotar`, `cruza`).
    No detalhe em escala, lado que só tem lugar atravessando (gancho do estribo) fica com ele; na célula, não.
  - Escala: primeiro as escalas até 1:50 (na região estreita e depois na inteira); no empate de detalhes de fora, a 1ª.
  - Corte sem todos os detalhes: vale a escala que deixa menos detalhes de fora (no empate, a maior).
  - Bloco largo demais para a região estreita procura nas folhas já abertas antes de abrir folha nova.
  - Legenda «ESC. 1:…» logo abaixo do corte, a 3 mm da caixa (2 mm de margem da janela e 1 mm de folga); os detalhes de dobra desviam dela.
  - Etiqueta do detalhe de dobra a 2 mm da cota: em pé, ao lado do detalhe; deitada, embaixo.
  - Título cortado com «…» para a legenda não ficar abaixo de 2 mm; «ESC. 1:…» nunca é cortado.
  - OBS do quadro: «N barras sem prancha» antes do «ver prancha …».
  - Colunas de tabela da esquerda para a direita, encostadas à margem direita; folha nova sem coluna é `TabelaNaoCabe`.
  - Etiqueta da dobra com «(VAR.)» quando o comprimento foi ajustado.
  - Motivo com mais de 4 linhas, ou «cotas …» com mais de 2, é cortado e vira aviso `N{pos}: texto cortado na tabela de dobra; …`.
  - Croqui sem cota que não cabe nem assim sai com «sem desenho» e a lista de cotas; o croqui não é calculado duas vezes.
- `ErroFolha`: `CorteInvalido`, `DetalheInvalido`, `OcupadoInvalido(i)` para entrada ruim; `NaoCabe { corte,
  largura_mm, altura_mm }` quando um corte não cabe nem na menor escala; `TabelaNaoCabe { largura_mm, altura_mm }`
  quando uma coluna não cabe nem em folha nova; `PerdaInvalida` na tabela de resumo.
  `ocupado` aceita folha até 199 (`FOLHAS_MAX` = 200).
- `folha::croqui_na_celula(croqui, w, h)`: desenho da barra numa célula `w × h` mm, com cotas quando couber; `None`
  quando não há o que desenhar (sem lados, medida não finita ou não positiva, giros fora de conta, lado degenerado).
- `folha::tabelas::tabelas_da_prancha`: quadro de ferros (quantidade da primeira posição), resumo (sempre validado,
  mesmo sem aço próprio) e dobra (só com lista; barra sem desenho recebe «sem desenho» e o motivo).
- Testes: `tests/folha_dourado.rs` (46 cenas) e `tests/celula_dourado.rs` (160 células), com os dourados do protótipo
  copiados sem edição em `tests/dados/`; `tests/folha_regras.rs` (casos da tabela, entradas ruins e sorteio de 200
  cenas); `tests/folha_revisao_r2.rs` (regras da revisão 2); `src/folha/testes.rs` (conferência no SFQ com
  `TR_GABARITO_SFQ_IFC`, sem a variável o teste é pulado; testes unitários de texto, bloco, cota e aviso). O arquivo
  do cliente nunca entra no repositório.

## Módulo `cortes_da_peca` e `RegistroConjuntos::indices_na_lista` (Parte 7D1: cortes automáticos da peça)

Espelho do protótipo do diretor (`armaduras-modelar/parte7/7d/prototipo/cortes_peca.py`), função por função. Dada a
peça (tipo e conjuntos de barras dela), propõe os cortes que mostram a armadura inteira. Biblioteca pura: quem
desenha é o plugin, que ainda não usa este módulo.

- `cortes_da_peca(TipoDaPeca, &[ConjuntoBarras]) -> Result<Vec<CorteProposto>, ErroCortesDaPeca>`. Cada corte tem
  `papel` (texto do protótipo, como «seção meio» ou «elevação lado +X») e `plano` (`PlanoProposto`, com
  `plano()` para o `PlanoDeCorte` de `corte`). Conjunto sem barra válida, ou com diâmetro não positivo ou não finito,
  é ignorado; se não sobra nenhum, `SemBarras`. Nunca entra em pânico.
- `papel_automatico(&str) -> bool` (m5): `true` se o papel é um dos que `cortes_da_peca` dá (elevação, longitudinal, planta, seção, vista complementar, com os complementos). O comando de prancha só compara o corte gravado com a peça atual quando o papel é automático; o nome que a pessoa dá a um corte próprio nunca é comparado.
- Regras por tipo (o protótipo manda):

| Peça | Cortes | Regra |
|---|---|---|
| Pilar | elevação; seções em planta (meio, topo, base) | a elevação mostra tudo. Seções nas pontas a 10% do comprimento; a base vale antes do topo |
| Viga | longitudinal; seções transversais (início, meio, fim) | a longitudinal mostra tudo. Seções nas pontas a 10% |
| Laje | uma planta, ou duas («planta inferior» e «planta superior») e uma seção | duas plantas se há duas camadas afastadas por mais de 1,5 diâmetro máximo. A seção vai até a próxima barra de cada conjunto e de cada camada (cotas a até 1 mm), se a da camada está a até 35 cm |
| Sapata | planta na altura da malha de baixo; seção pelo arranque | arranque = trechos em pé (mais de 20 cm e mais de 2 vezes a horizontal), fora os das barras da malha (perna da dobra na borda); a seção vai no mínimo até a próxima barra de cada conjunto da malha. Sem arranque, a seção vai ao meio |
| Muro, parede | duas elevações («elevação lado +X» e «-X») ou uma; seção transversal | duas se as barras em pé se espalham por mais de 3 diâmetros máximos; as barras em pé são medidas a 3/4 da altura. Com uma face, o plano fica por dentro da parede e olha para a malha, só com as verticais que cruzam os 3/4 (espera da outra face e U do topo não mudam o plano) |

- Corte que não mostra barra não sai. Seção que mostra as mesmas `(N, espaçamento)` de outra já aceita também sai
  (a do meio é aceita antes). Se algum conjunto não aparece em corte nenhum, o último corte é «vista complementar».
- Direção da peça: o maior trecho reto horizontal (muro e parede: só acima da meia altura); empate pela grade de 1 mm
  e pelo ângulo canônico em (-90°, 90°].
- Limites: folga da janela de 15 cm, folga do plano de 5 mm, grade de 1 µm nas ordenações e de 0,001 cm no
  espaçamento (`civil_base::tol`); proporções do desenho são constantes do módulo (camada 1,5 diâmetro, ponta 10%,
  altura em pé 20 cm e 2 vezes, metade e 3/4). Os nomes de lado vêm dos eixos globais: um giro troca «+X» por «-X»
  (as contagens não mudam).
- A janela só conhece as barras (mais 15 cm): em peça armada numa face só ela apara o concreto (laje a partir de 20 cm só
  com a malha inferior, sapata sem arranque, parede com uma face). Quem tem o sólido chama
  `PlanoProposto::com_janela_em(vértices)` antes de desenhar. O plano da vista inteira (pilar e viga) sai do concreto com
  cobrimento abaixo de cerca de `Ømáx/2 + 5 mm − Øestribo/2` (Ø32 com estribo Ø5: 1,9 cm; Ø25: 1,6 cm; Ø20: 1,3 cm).
- Viga inclinada: a seção é vertical; quando `altura x sen(inclinação)` passa do espaçamento dos estribos (50 cm c/15: a
  partir de uns 20°) ela pega mais de um estribo. Viga mais curta que a largura mais uns 8 cm: a direção sai pela largura.
- Laje com caimento e contorno ou malha inclinados: acima de cerca de 0,5% as barras vizinhas da mesma camada têm cotas
  diferentes, e a seção pode mostrar a barra paralela de uma face só. Sapata pequena e alta, com perna da malha mais
  comprida que a base: a perna conta como arranque.
- `RegistroConjuntos::indices_na_lista(&completa, escolhe)`: índices, em `conjuntos_da_lista(completa)`, dos
  conjuntos modelados cujo `id` é escolhido. Um conjunto de N = `pos` é a k-ésima parte da posição (k pela ordem
  crescente de `id`, na divisão de `dividir_eixos`). Posição sem eixo não conta; posição com número de partes
  diferente do de conjuntos no mesmo N não devolve nada. Saída crescente.
- Testes: `tests/cortes_da_peca_dourado.rs` (22 peças e 55 cortes do protótipo, com `tests/dados/cortes_peca_dourado.txt`
  copiado sem edição; giro de 33° e 201° com soma UTM em 12 peças; embaralhamento; zonas; sapata com barra solta; casos
  degenerados), `tests/cortes_da_peca_revisao.rs`, `tests/cortes_da_peca_correcoes.rs` e
  `tests/cortes_da_peca_revisao2.rs` (casos das revisões) e `tests/cortes_da_peca_lista.rs` (`indices_na_lista` contra a comparação barra a barra); unitários em
  `src/cortes_da_peca.rs`. Tolerância do dourado: 2e-6 m nos planos; papéis, ordem e conjuntos vistos exatos.
- Fato do protótipo: a seção do arranque leva a extensão de todas as barras acima da planta (e de qualquer trecho em
  pé). Por isso a «vista complementar» de sapata só aparece sem arranque (com arranque, a barra solta é pega pela seção).

## Módulo `converter` (Parte C1: barras do Revit em conjuntos modelados)

Converte uma posição da lista (`PosicaoLista`, com as barras do Revit em metros) em conjuntos
modelados, e tira da lista os conjuntos já convertidos. Porta o `converter.py` do protótipo
(`armaduras-modelar/converter/prototipo/`).

- `converter_posicao(&PosicaoLista) -> Result<Vec<ConjuntoConvertido>, NaoConverte>`: recusa antes da
  conta, nesta ordem (avulsa, ajustada, sem eixo, quantidade diferente, barra inutilizável).
  Depois agrupa as barras por forma (`bate`: cotas a `FORMA_CONVERSAO_CM`, desvios a `ANGULO_CONVERSAO`),
  mede cada forma (`forma`, com `croqui::retas`), posa o modelo no eixo médio (`posar`) e ajusta o
  rígido por Gauss-Newton (`ajustar`, 6 voltas, Cramer com a matriz dividida pelo traço). `NaoConverte`
  diz o motivo; o `Display` é em português, com vírgula no desvio.
- Raios: `raio_eixo_cm` com `UsoDobra::Barra` e, se for outro, com `Estribo`. Uso sem pino na norma é
  pulado; o erro de pino só sai se nenhum raio foi tentado (ex.: U Ø12,5 CA-60 fora do plano dá `NaoPlana`).
- `ConjuntoConvertido.c_unt_cm` é o comprimento unitário que o conjunto modelado terá (mesma conta de
  `ConjuntoModelado::c_unt_cm`, em `c_unt_do_comprimento`). O conversor não o compara com o do Revit.
- `RegistroConjuntos::adotar(&ListaDeFerros, &[(u32, Vec<ConjuntoConvertido>)]) -> Result<Vec<Vec<(u32, u32)>>, ErroConjunto>`
  (em `conjunto.rs`): tudo ou nada. Grupos pela chave (`chave()`), não pelo `grupo` do conversor: chave
  igual na posição vira um N só (a cota final arredondada pode igualar dois grupos). Ordem: barras (desc.)
  e 1ª aparição do grupo (asc.). N: (a) grupo cuja chave já está no registro leva o N dele; (b) o 1º grupo
  sem N leva o N da posição; (c) os demais sobem a partir de `max(maior_pos, maior N da lista, maior N dos
  conjuntos, maior N das posições recebidas) + 1`. Recusa `pos_revit == 0` e N já usado.
- `MarcaConvertida` é a marca que o conjunto deixa na lista para reimportar o IFC sem dobrar o aço.
  Linha `V|ids|pos|aço|bitola_mm|c_unt|n|caixa|centro|pontas|espalha`: 6 números na caixa, 3 no centro, 12 nas
  pontas e 3 no espalhamento, com `,`. Formato antigo (sem centro e pontas, ou sem espalhamento) é `LinhaInvalida`.
  `caixa_m` é `[x mín, y mín, z mín, x máx, y máx, z máx]`; `centro_m` é a média de todos os pontos; `pontas_m` é o
  1º e o último ponto da 1ª barra, depois os da última (com uma barra, repete); `espalha_m` é, por eixo, a raiz da média
  de `(ponto − centro)²` sobre todos os pontos (`espalha_de`; zero sem pontos). Tudo em UTM, em metros.
  `marcas_da_posicao` gera uma marca por conjunto com ids; `tirar_convertidos(lista, marcas) -> (ListaDeFerros, Vec<bool>)`
  casa um para um: para cada marca, entre os conjuntos livres que casam, pega o de centro mais próximo do centro da
  marca (empate, o primeiro da lista; é `distancia_se_casa`). Casa quando aço, bitola, `c_unt` e `n` são iguais,
  e caixa, centro, espalhamento e cada par de pontas (na ordem ou trocadas, em alguma barra do conjunto) batem a
  `CAIXA_CONVERSAO_M`. Sem o centro, o espalhamento e as pontas, a caixa casaria diagonal «/» com «\», L girado com L,
  U com U virado, e V e Λ com as mesmas pontas. Tira o conjunto casado (eixos, `conjuntos`, `quantidade`).
- Tolerâncias só em `civil_base::tol` (tabela em `ARCHITECTURE.md`, seção 4).
- Testes: `converter::testes` (unitários, inclusive limites e casos de fronteira), `conjunto::adocao_testes`,
  `tests/converter_dourado.rs` (156 casos de `tests/dados/casos_converter.txt`, cópia do
  `casos_converter.txt` do protótipo, com 6 NAO) e `tests/converter_sfq.rs` (gabarito `sfq.ifc` pela variável
  `TR_GABARITO_SFQ_IFC`; sem a variável o teste pula). `sfq_corte_z3_antes_e_depois_da_conversao` confere o corte
  em z = 3 nas duas listas (205 e 219 chamadas; 1140 pontos e 1040 em vista; soma por N igual, salvo a troca de N de 28
  barras).

## Vistas da prancha de fôrma (Etapas 2A e 2B)

Desenha a peça de fôrma (malha fechada, medida pela Parte 1) em vista com linhas visíveis e ocultas, em corte por plano (com a área), com as linhas e os cumes para as cotas, e em planta de teto (`planta_de_teto`, M8). Módulo `aco_lista::forma_vista`, porte de `prototipo/forma_vistas.py`.

```rust
let pc = PecaForma::nova(&malha)?;                      // medidas da peça (Parte 1)
let r = pc.referencial();                               // V1 e V2
let plano = pc.plano_local(olhar, 4.0)?;                // plano do arquivo -> plano local
let v = pc.vista(&r, &PedidoDeVista { olhar, plano: Some(plano), ocultas: true })?;
```

Regras (linhas do protótipo; `plano` do pedido já é local):
- V1 referencial: frente = maior face plana vertical; empate por centro de massa e distância; peça simétrica usa a normal mais perto de -Y, depois de -X.
- V2 planta: olhar para baixo, direita = e0, cima = e1 (norte = `norte_na_planta`).
- V3 corte: vértice com `d·p - plano <= 0` é de cá; a seção sai da malha (K1): cada aresta cortada tem um ponto na grade de 1 µm, calculado de cá para lá; segmento orientado pelo triângulo; par contrário se anula; laço fino (até 4 µm) sai. Malha que não fecha dá `SecaoAberta`; vazio sem dono dá `VazioForaDoConcreto`.
- V4 vista além: recorte em `d·p >= plano`; o que cai dentro da seção, ou a até 2 mm dela, some.
- V5 lado alto: `+1` lado de cá à esquerda da linha, `-1` à direita, `0` sem degrau.
- A1 aresta: entre triângulos de faces diferentes (malha aberta ou sólidos que se tocam também).
- A2 viva ou lisa: ângulo entre normais exatas acima de 0,1° em uma ponta (5° com face aproximada); lisa não se desenha.
- A3 contorno aparente das faces curvas: troca de sinal de `normal·olhar`; o zero conta como de costas.
- A4 cada ponto do contorno sai da corda e vai para a superfície. Numa face aproximada (sem leitor exato) o ponto fica na corda (`h = 0`).
- A5 teste de visibilidade com o segmento afastado `2·flecha + 0,01 mm`.
- A6 ponto que chega em aresta viva vai para a curva comum às duas faces (cilindro com 2R exato).
- V6 cobertura: a linha é coberta pelos triângulos (encolhidos 0,01 mm); se sobrou trecho visível, uma segunda passada com a linha deslocada 2e-5 m para cada lado, sem triângulos de perfil e com fundo de 1 mm, fecha a fresta de emenda (K2).
- A7 segmentos emendados e simplificados (Douglas-Peucker, 0,05 mm); o lado alto de cada trecho sai da normal da A5 e do próprio trecho, não da maioria (K3).
- A8 o corte é feito na malha: num plano que não passa pelos vértices, o nó da seção fica dentro da corda, até uma flecha para dentro do concreto. Só para as COTAS (`linhas`), cada nó vai para a superfície exata SEM SAIR DO PLANO (A9) e o laço é simplificado com folga `RETO_CONTORNO_VISTA` (maior flecha da peça, se alguma face é aproximada), a partir do vértice mais longe do meio da CAIXA do laço (empate `EMPATE_LACO_VISTA`). Desenho, hachura e área usam o laço da malha.
- A9 nó exato (rodada 2): para cada nó do corte, `PASSOS` (4) passos de distância com sinal à superfície (`com_sinal`: cone dos dois lados do ápice, esfera, toro, spline; `None` sem leitor ou normal indefinida). Em cada passo, para se o resíduo cai abaixo de `PARADO_NO_EXATO` (1e-9 m) ou no último passo; o par `(m, h)` sai por triângulo. Face aproximada: `h = 0`. Se o resultado sai do nó inicial (`res > ini`), volta à malha. O ponto inicial é o do primeiro triângulo da lista.
- A10 cumes (só para as cotas): ponto em que uma linha CURVA é extrema no eixo `k` do papel (0 horizontal, 1 vertical). Normal do cume: a da superfície no ponto final (`mf`); `|m| < RASANTE_VISTA` em qualquer ponta não dá cume. A corda do cume usa o comprimento 3D e a tangente é escalada `fa = na·L3/L` (M2). A folga é `2·flecha + RETO_CONTORNO_VISTA + CUME_REPETIDO_VISTA` (M3). Vale nas arestas vivas curvas (tangente = produto das duas normais) e nos segmentos do corte em face curva (tangente = perpendicular de `m`). Tangentes das pontas com sinais contrários em `k`: o ponto sai da cúbica de Hermite com essas tangentes; tangente nula numa ponta (`|t_k| <= TANGENTE_CUME_VISTA`): o ponto é a ponta. Só fica o cume a até `2·flecha + RETO_CONTORNO_VISTA + CUME_REPETIDO_VISTA` (a mesma folga M3, `cumes_do_desenho`) de uma linha de `linhas`; o sentido (+1 o lado alto está em +k) sai dela. (A corda de curva que K1 da cota usa é outra conta: a 2 flechas + `CUME_REPETIDO_VISTA`.) Repetidos a menos de `CUME_REPETIDO_VISTA` saem uma vez.
- M8 planta de teto (`planta_de_teto`): a vista para +Z espelhada em `x`; `direita` é `−r`, `cima` é `u`. O sentido de cada linha fica e o lado alto troca de sinal; o cume do eixo horizontal troca de sentido.

Limites conhecidos:
- Tomada vista pelo eixo: três círculos quase iguais (cantos de 0,5 mm) saem um sobre o outro; no papel é uma linha.
- Superfície sem leitor (cone elíptico, offset, revolução em spline): normal média da malha e limite de 5°; pode perder quina suave nessas faces.
- Peça girada: a grade de 1 µm pode trocar a célula de um vértice-limite e mudar uma cadeia oculta ou um vértice de contorno (área do corte até ~2e-6 m²).
- Polígono regular de 12 lados ou mais conta como círculo (M8); com 11 não conta (G5).
- Corte quase tangente a uma face curva (M4): o nó pode cair fora da superfície; a área e os cumes dali são aproximados.
- Loft de través: a superfície de loft é lida pela malha, sem leitor exato, e vale o limite acima.
- Círculos (G4/G5, `circulos`): a busca liga os lados por BFS a partir de cada nó e só anda por lado de corda. Aceite: arco de 600 segmentos abaixo de 0,2 s e o pior desenho dos dourados abaixo de 10 ms, em `--release`. Arco de 6 000 cordas não é desenho (o laço é simplificado a 0,05 mm) e leva alguns segundos; o algoritmo não muda por isso.

Testes: `tests/forma_vista_peca.rs` (Parte 1), `tests/forma_vista_dourado.rs` (39 peças, 251 desenhos, `grandes` com a variável abaixo), `tests/forma_vista_giros.rs` (16 peças giradas e levadas a UTM) e `tests/forma_vista_cumes.rs` (cumes da tomada, da galeria e do nariz, reta sem cume, desenho sem mudança com giro com olhar fixo, abertura da tomada em dois cortes, teto igual à vista da peça espelhada em z; o lado alto do teto segue `teto_lado_alto`), `tests/forma_vista_regras.rs` (planos no limite, cunha, caimento, lado alto, tempo). `tests/forma_vista_revisao.rs` (varredura de cortes da tomada, lado alto pela conta independente, faces trocadas, casos de `tests/dados/forma_vista/revisao/`: vale, bloco sobre laje e aleta de 200 µm; tempo em release). `TR_FORMA_VISTA_GRANDES` aponta para a pasta com `esfera.txt` e `toro.txt`; sem a variável o teste passa sem fazer nada. O tempo (100 mil triângulos) roda com `cargo test --release -- --ignored tempo`.

## Cotas da prancha de fôrma (Parte 2B)

Só conta: devolve traços e letras em mm de papel, com a origem no canto de baixo à esquerda da caixa do desenho. Nada é desenhado aqui (o plugin é a 2C). Módulo `aco_lista::forma_cotas`, porte de `prototipo/sugerir.py` (S1 a S6) e `prototipo/forma_cotas.py` (K0 a K11), com `pecas2b.py::desenhos_da_folha` para a ordem dos desenhos.

```rust
let pc = PecaForma::nova(&malha)?;
let r = pc.referencial();
let cortes = sugerir_cortes(&pc, &r);                  // [A-A, B-B, C-C]
let folha = cotar(&[DesenhoDaFolha { vista: &v, cortes: &marcas }], 50.0, z0, &r)?;
let pontos = locacao(&pc, &r);                         // LOCAL, sem a origem da peça
let texto = quadro(volume_m3, forma_m2, Some(25.0));   // «Concreto C25», «12,35 m³»
```

Regras (linhas do protótipo; tolerâncias em `civil_base::tol`):
- K0 caixa: extremos de `visiveis`, `linhas`, cumes e círculos. LIM = maior entre 10 cm e 5 % da maior medida da caixa, com teto de 50 cm (`LIM_MAX`): sem o teto, um recorte de 1,40 m some numa laje de 30 m.
- K1 candidatas no eixo `k` (0 horizontal, 1 vertical): retas perpendiculares a `k` (que não sejam lado de círculo nem corda de curva), com o comprimento como peso; quinas de duas retas compridas (peso LIM); cumes do eixo `k` fora de círculo inteiro (peso LIM, com sentido e faixa de 2 cm).
- K2 em ordem de posição, quem está a menos de 1 mm da PRIMEIRA do grupo entra nele; a posição é a do cume, se há; senão a da candidata de maior peso. Nunca a média.
- K3 sempre entram: os extremos, as aberturas (a peça cai e depois sobe, com 2 cm e 1 mm em comum), as saliências estreitas (sobe e depois cai, de 10 cm até LIM) e o centro de cada círculo. Os FUNDOS (`pares`): uma faixa que casa com um par de aberturas ou saliências do outro eixo entra sempre (fixa); se o par vai de lado a lado da caixa (1 mm de tolerância nas bordas), é de topo: entra antes de K4, com peso de 10 cm, e só se fica a 10 cm ou mais de toda posição já escolhida (não a LIM).
- K4 os ressaltos entram do mais pesado para o mais leve, com peso >= 10 cm (`LIM_ABS`, não LIM) e a LIM de distância de toda posição já escolhida, menos as de eixo de círculo, de que basta 1 mm (`JUNTA_COTA`). Largura de pilar pequeno e fundo de ranhura entram por aqui ou por K3, nunca pelo limite de 5 %.
- K5 medida em mm inteiros, `floor(mm + 0,5 + 0,002)`. Texto em cm, sem casa se múltiplo de 10. Cadeia fechada (`fechar_cadeia`): a parcial de maior erro acerta de 1 em 1 mm no sentido que falta; nenhuma cota a mais de 1 mm da real. Medida já cotada num desenho anterior repete o número de lá, e não é mexida, a menos que a cadeia não feche assim.
- K6 lugar do número: na linha; prolongado (último intervalo); ou em chamada até a fileira `f` (1 + 4f na horizontal, 4f na vertical), decidida do último para o primeiro. Letra de 2,5 mm de altura e 0,65 de largura por caractere, contando parênteses e `largura` em caracteres (o rótulo de Ø usa 0,80, K9).
- K7 elevações (só se o «cima» do papel é o Z): «EL. 109,00», uma por posição da cadeia vertical; a marca sobe de 7 mm quando junta.
- K8 parênteses: na total com mais de uma parcial e na medida já cotada num desenho anterior, mas só se o número é o mesmo (`j[i] == un[i]`); um número que mudou não leva parênteses. `ja` recebe as medidas novas só depois de cotar os dois eixos do desenho.
- K9 Ø: um rótulo por diâmetro (círculos agrupados pelo texto do diâmetro, na ordem do primeiro): «Ø5», ou «48 x Ø5» com mais de um. Chamada do contorno para fora, na primeira posição de `lugares_do_diametro` em que a letra (com 0,4 mm de folga) não toca linha nem letra de outra cota. Sem posição livre, não há letra nem chamada (`livre` falso); o ponto fica no primeiro círculo. A letra do Ø tem `LARG_DIAMETRO` (0,80) de largura por caractere (`largura_diametro`, I5 da revisão B2): «Ø60» ocupa 6,0 mm, e com 0,65 uma linha tracejada passava por dentro do 0. Os números de cota ficam em 0,65.
- K10 marca de corte: reta do plano no papel, só para corte perpendicular ao desenho. Traço grosso de 9 mm para fora da caixa com 3 mm de folga; fino entre as pontas, interrompido a 0,5 mm de cada letra.
- K11 locação: vértices da base (a até 1 mm do Z mais baixo) em que duas arestas vivas dobram mais de 30 graus; com dois ou mais, o de menor e o de maior `x + y` (empate: menor x). Sem eles, se a caixa dos círculos da base cobre a caixa da base (1 mm nos dois eixos), a base é de círculos: os centros de menor e de maior `x + y` (empate: menor x); se os dois coincidem, o segundo é o centro mais distante do primeiro; se todos coincidem, um centro só (`Centro`). Sem nada disso, duas pontas (`Ponta`) nos meios de dois lados opostos da caixa da base, no lado mais comprido.
- K12 quadro: «Concreto C25» (fck inteiro sem casa; senão uma casa; fck fora de 5 a 150 MPa sai só «Concreto») e «Fôrma»; valores com 2 casas, vírgula, meio para cima; «-» se não é número válido ou se volume ou área passa de 1e9.
- Entradas ruins: `cotar` recusa com `ValorInvalido` z0 e coordenadas (visíveis, ocultas, linhas, cumes, regiões, flecha) não finitas ou acima de 1e6 m; direções só precisam ser finitas. `texto_cm` e `texto_elevacao` dão «-» para o que não é número válido. `fechar_cadeia` recusa posições não estritamente crescentes, não finitas, acima de 1e6 m, e `ja` ou total fora de 0 a 2e9 (`CadeiaNaoFecha`).
- S1 a S3 sugestão: a seção é medida em 200 posições iguais em e0, e1 e e2 (vazio = casco convexo menos o concreto, pela malha, na grade de 1 µm); sem vazio de 1 cm², o corte vai ao meio.
- S4 com vazio: trecho mais comprido de posições seguidas com vazio >= 98 % do máximo (empate: o primeiro); pontas por bisseção até 0,1 mm, arredondadas ao milímetro da borda; o corte vai no meio do trecho.
- S5 a posição é arredondada a 5 cm da borda, se continuar dentro do trecho e se o vazio ali não é menor que o do meio do trecho (tolerância relativa de 1e-6, `EMPATE_VAZIO_CORTE`); um trecho sem vazio (máximo abaixo de 1e-4) não compara. Um tubo cortado fora do eixo mostra a corda, não o diâmetro, e fica no meio.
- S6 olhar: perpendicular a e0 olha para -e0; perpendicular a e1 para +e1; o horizontal (e2) olha para baixo. A-A e B-B vêm marcados; C-C não.

Limites conhecidos:
- A conferência de letra cruzada é por amostra (a cada 0,05 mm) e vale para as 49 peças do dourado em 1:20, 1:50, 1:100 e 1:200 (folga de 0,3 mm para toda linha; Ø com 0,4 mm entre a chamada e as letras de outra origem). Não é garantia geral.
- M6: `fechar` confia no número já cotado (`ja`): uma medida de um desenho anterior que não fecha a cadeia é esquecida, não corrigida. M9: a espelhada a 1 mm é aceita como está.
- Pendências de diretor (não resolvidas aqui): M2 (cadeia de 30 trechos, sem «30 x 10») e M3; I6 (laje sobre pilares: corte não coberto pela correção 3).
- O corte sugerido e as cotas conferem só contra o dourado do protótipo; não há conta independente da seção nos testes.

Testes: `tests/forma_cotas_dourado.rs` (49 peças de `tests/dados/forma_cotas/`, um teste por arquivo: C, L, F com planta, teto, frente, lateral e cortes; a malha vem do próprio arquivo de cotas quando ele a tem; círculos e eixos casados como conjunto, pois a ordem é a do grafo do Python); `tests/forma_cotas_regras.rs` (tabela `ESPERADO` das 9 peças nos giros 0, 37,437 e 30,05 com UTM; C7 do revisor a 1:50; textos e elevação; cadeias sorteadas; número já cotado; letras cruzadas nas 49 peças a 1:20, 1:50, 1:100 e 1:200; origens, posições, `linha_mm` e letras conferidas por conta à parte; `caixa_mm` com as marcas; entradas ruins e sorteio de 5000 vistas sem pânico; deslocamento; galeria; laje com viga no teto; locação; quadro; erros; determinismo; tempo). Testes internos de `forma_cotas/lugares.rs` (cadeias sorteadas com letras e elevações juntas, pela cópia do verificador em `tests/forma_cotas_comum`) e de `forma_cotas/cadeia.rs` (`sobrepoe` com 1 mm). O tempo de `sugerir_cortes` roda com `cargo test --release -- --ignored sugerir_cortes_tempo`.

## Face de cada triângulo da malha (Etapa 2C1, `forma_vista::faces`)

`faces_da_malha(vertices, triangulos, superficies) -> Result<FacesDaMalha, ErroFormaVista>` acha, por geometria, a face
de cada triângulo da malha do sólido (regras F1 a F6b do protótipo `rotulo.py`, em `forma_vista/faces.rs`). Devolve a
face de cada triângulo, as superfícies (as de entrada, com as inválidas viradas `SemLeitor`, e uma extra no fim se
algum triângulo ficou sem face), e os contadores `fora_de_ordem` (F5), `folgados` (F6b, folga de 1 mm) e `sem_face`
(F6). Regras de passagem para uma `SemLeitor` (correção 2 da 2C1): antes de aceitar a `SemLeitor` seguinte, a conta
tenta a folga de ruído (10 µm) e depois a de 1 mm quase paralela (`ALINHAMENTO_FOLGADO`) na atual e nas faces com leitor
até ela (regra a); e, depois de uma `SemLeitor` como face atual, cada triângulo passa pelas faces com leitor seguintes a
1 µm, depois pela melhor de todas a 1 µm, depois pela folga de ruído e pela de 1 mm quase paralela (regra b).
Tolerâncias em `civil_base::tol`: `FACE_DA_MALHA` (1 µm), `FACE_DA_MALHA_RUIDO` (10 µm), `FACE_DA_MALHA_FOLGADA` (1 mm),
`ALINHAMENTO_DA_FACE` (0,5), `ALINHAMENTO_FOLGADO` (0,9999), `EMPATE_ALINHAMENTO` (1e-9), `TRIANGULO_SEM_AREA` (1e-12 m²).
Limites (sem solução por geometria, registrados na correção 2): ruído de 0,2 mm perde ou põe linhas; duas `SemLeitor`
seguidas que se encontram em quina não dão a aresta entre elas (caixa com duas faces sem leitor: 11 de 12); malha de
arquivo com triângulos fora da ordem das faces dá linha a mais. O aviso de face sem fórmula manda conferir.
`MalhaForma::com_translacao(t)` soma `t` a vértices e superfícies (o plugin usa depois da conta, na origem do CAD).
A conta usa a origem de trabalho de `PecaForma::nova` (`floor(mínimo)` acima de 100 m) só internamente.

## Movimento da peça (Etapa 2C2, Parte B1, `forma_vista::movimento`)

Os cortes da prancha de fôrma ficam gravados no lugar em que foram postos (`FORMA_PRANCHAS`). Se a peça é movida ou girada
em torno do Z, cortes e frente têm de ir junto; se só mudou de forma no mesmo lugar, ficam onde estão. O módulo diz qual
dos dois aconteceu comparando a marca gravada com a peça atual.

- `PecaForma::marca() -> MarcaDaPeca { centro, frente: Option<([f64;2], f64)>, pontos }`, no sistema do desenho (local mais a
  origem de trabalho). `centro` é o centro de massa do referencial; `frente` é a normal (X, Y) e a área da maior face plana
  vertical; `pontos` são até 32 quinas (vértices onde se encontram três faces ou mais), escolhidas pela mais distante das
  já escolhidas, a começar pela mais longe do centro; empate a 1 mm vai para o menor (x, y, z). Peça sem quina: lista vazia.
- `PecaForma::movimento_desde(&antes) -> Movimento { cos, sen, centro_antes, centro_depois, certeza }`, com
  `certeza: Certeza::{NoLugar, MudouNoLugar, Movida, Incerta}`. Passos: (1) parada: se todos os pontos batem, `NoLugar` com identidade
  exata; (2) candidatas: para cada face plana vertical atual com área a até `AREA_FACE_MOVIMENTO` (0,5 %) da gravada, o
  giro que leva a normal gravada à dela, mais o giro nulo, com translação pelo centro de massa; vence a de maior nota
  (empate: menor ângulo em módulo); se bate em `PARTE_MOVIDA` (90 %) dos pontos com 4 ou mais, `Movida`; (3) senão, se a
  parada bate em `PARTE_NO_LUGAR` (25 %) ou mais, `MudouNoLugar` (mudou de forma no lugar: cortes não se mexem e quem
  chama avisa para conferir); (4) senão `Incerta`, com giro nulo
  e translação pelo centro. Sem pontos: centro andou menos de 1 mm é `NoLugar`; senão `Incerta`. Com o mesmo número de pontos, vence o
  de menor erro só se a diferença for maior que `EMPATE_MOVIMENTO` (1e-5 m); senão a de menor giro.
- Nota de cada candidata: quantos pontos levados caem a até `QUINA_IGUAL` (1 mm) de uma quina atual. A busca usa uma grade
  de células de 1 mm (`Grade`), não compara todos com todos.
- `Movimento::ponto` gira em torno do Z por (`cos`, `sen`) em volta de `centro_antes` e leva a `centro_depois` (identidade
  quando `NoLugar`); `direcao` gira sem translação; `plano(olhar, plano) = direcao(olhar) · ponto(olhar·plano)`.
- `Referencial::com_frente([x, y]) -> Result<Referencial, ErroFormaVista>`: `e1` é o olhar unitário em X e Y, `e2` é o Z,
  `e0 = e1 × e2` no mesmo sentido de `referencial()`; `frente` fica `None`. Vetor nulo é erro. Testado contra
  `referencial()` da tomada, da âncora e da peça em L girada (a 1e-12).

Medidas (testes em `tests/forma_vista_movimento.rs`, 15 testes): a peça em L girada por 0, 37,437, 90, 180 e −100° e
transladada por (3, −7, 1,5) e (500000, 7000000, 0) dá `Movida`, e `ponto` leva cada vértice ao novo a até 1 mm; a caixa
4 × 3 × 2 que vira 4 × 3 × 2,5 dá `NoLugar` (4 das 8 quinas ficam); a caixa quadrada girada 90° dá `Movida`; o cubo de 1 m
50 m adiante dá `Incerta`. Cilindro de pé (uma face cônica de 24 lados, sem quina vertical): 0 quinas; parado é `NoLugar`;
andou 1 m dá `Incerta` com `cos = 1`, `sen = 0` (sem giro estimável, só a translação pelo centro).

Tolerâncias em `civil_base::tol`: `QUINA_IGUAL` (1e-3 m), `AREA_FACE_MOVIMENTO` (5e-3), `PARTE_MOVIDA` (0,9) e
`PARTE_NO_LUGAR` (0,25). A conta é em coordenada local; a marca é gravada no desenho em coordenada do desenho.

## Folha da prancha de fôrma (Etapa 2C2 Parte A, `forma_folha`)

`aco_lista::forma_folha` junta as vistas de 2A e as cotas de 2B numa folha, em mm de papel. Só calcula: quem põe no CAD
é a Parte B (plugin). Dois passos, para a escala não obrigar a refazer a parte cara:

- `calcular_vistas(pc, r, &PedidoDeVistas, &mut passo) -> Result<VistasProntas, ErroFormaFolha>`: planta, teto, frontal,
  lateral e cortes na ordem pedida (D1), com olhares (D2), títulos e letras (D3), as linhas (D4) e as marcas de corte.
  Não cota: a cota é feita em `montar`. `passo(feitas, total)` é chamado antes de cada vista.
- `montar(pc, r, &VistasProntas, &DadosDaFolha, formato, escala) -> Result<FolhaDeForma, ErroFormaFolha>`: chama
  `forma_cotas::cotar` uma vez com todas as vistas, nessa ordem (erro de cota leva o id do desenho), desenha cada vista na
  escala (D5 a D13), monta a coluna da direita (C) e arranja (E1 a E3). Pode ser chamado de novo com outra escala.

Elementos (`Elemento`): `Linha` (com `Pena`), `Cheio` (ponta de seta), `Texto` (com `AncoraForma`), `Hachura` (contorno de
fora e vazios), `Cota` (a cota nativa do CAD: `a`, `b`, `linha`, `texto`, `meio`). Coordenadas de cada `Desenho` estão no
referencial do próprio desenho, com `caixa_mm` a caixa de tudo o que ele tem e `canto_mm` onde o canto inferior esquerdo
dessa caixa fica no papel. `papel` são os elementos da coluna em mm da folha 1.

Módulos: `mod.rs` (tipos, `calcular_vistas`, `montar`, erros), `traco.rs` (T1 tracejado, T2 traço-ponto), `desenho.rs`
(D4 a D13 e as caixas de texto), `coluna.rs` (quadro, LOCAÇÃO, NOTAS), `arranjo.rs` (prateleiras, escala, avisos).

Regras e decisões (nomes do contrato 2C2 A):
- D1 a D3: ids `planta`, `teto`, `frontal`, `lateral`, `corte-<letra>`. Letras das vistas: depois das dos cortes, do alfabeto
  sem I, O e Q (`ABCDEFGHJKLMNPRSTUVWXYZ`). Lateral normal olha `−df` e sai «DIREITA»; invertida, `+df` e «ESQUERDA»;
  frontal invertida troca `df` por `−e0`.
- D8 marca: seta de ponta cheia de 4 mm e 30° e haste de 4 mm; letra de 3,5 mm a 11 mm do meio do traço grosso.
- D9 seta das vistas na planta: ponta a 3 mm do lado da caixa de onde o observador olha, no meio do lado (1/2). A caixa
  já inclui todo o desenho e as setas postas, então a ponta nunca toca nada; as posições 1/4, 3/4… do contrato não
  são usadas (conferido na correção 2 por instrumentação: 1/2 foi aceita em todos os casos). Sem colisão, sem alternativa.
- D10 teto na frontal (chevrons), D11 títulos (ESC. 1:N com 2,5 mm), D12 norte, D13 locação.
- D5: a caixa de uma letra do desenho, com 0,5 mm de folga, vira vazio da hachura só se está inteira dentro de `fora`,
  fora dos vazios e sem cruzar o contorno.
- C: coluna de 95 mm no canto superior direito da folha 1 (quadro, LOCAÇÃO, NOTAS numeradas, quebra por palavra).
- E2: escalas automáticas 50 e 100 (nunca 75); formatos A3, A2, A1. Sem encaixe em uma folha, A1 (ou o dado) com a última
  escala, em até 20 folhas (além disso, `MuitasFolhas`). Sem encaixe nem assim: `NaoCabe` com a escala sugerida, a menor
  candidata maior que a tentada (50, 100, 200, 250, 500, 1000) em que o desenho, medido de verdade na escala, cabe na área do
  formato em jogo (A1 quando é automático). Sem candidata, a sugestão é `None` e a mensagem diz «nem em 1:1000».
  Título mais largo que a folha: `TituloLargo`, com mensagem própria.

Desvios do contrato (e por quê):
- E1, prateleira na folha 1: a leitura literal (restringe só quando o *fundo* da prateleira ainda está acima do fim da coluna
  mais 8 mm) deixa a prateleira que desce além do fim da coluna usar a largura inteira e cobrir a coluna. A implementação
  restringe enquanto o *topo* estiver acima de `fim − 8 mm`, que é o critério de aceite «nada sobre a coluna».
- E/N da locação: o ponto de K11 (`PontoDeLocacao::ponto`) é o vértice da peça em eixos do mundo, sem a origem. Por isso
  E = `origem.x + ponto.x`, N = `origem.y + ponto.y`. A fórmula `origem + e0·p0 + e1·p1` do contrato erra para peça girada.
  Pela mesma razão a locação na planta (D13) projeta o ponto em `direita`/`cima` da vista.

Testes: `tests/forma_folha_regras.rs` (tabela do contrato: L 5 × 3 m a 1:50, cotas do L, pilar 0,40 girado 30° com norte e
locação, mesma peça em UTM, letras A/B, A/H e pulo de I, O, Q, lateral e frontal invertida, tomada automática, bloco de 60 m
e de 100 m, notas, sobreposição das quatro peças em 1:50 e 1:100, hachura contra `area_m2`, colisão de texto, entradas
ruins, tempo de `montar`); `ignored svg_da_folha_tomada_e_ancora` e `gera_folhas_pilar_e_8_cortes` gravam os SVG na pasta de `TR_SVG_SAIDA` (sem a variável, só retornam).
Testes internos: `forma_folha/traco.rs` (T1 e T2 com a conta do contrato), `arranjo.rs`, `desenho.rs` (D5, lado do
observador), `coluna.rs` (quebra de linha, números com vírgula) e `mod.rs` (letras, horizontal).

### Larguras de texto (correção 2 da B2, r3)

Três larguras por letra, todas em fração da altura do texto (`mod.rs`):

- `LARG_TITULO` = 0,90: título de desenho e de quadro (altura 3,5, maiúsculas). Vale na caixa do desenho (que é a janela
  da folha), no erro `TituloLargo` (quando o título sozinho não cabe) e no lugar do norte (`largura_titulo`). A fonte
  medida nos PDF dá 0,77 a 0,80 nas maiúsculas; a Century Gothic do Windows é mais larga ainda.
- `LARG_NOTA` = 0,80: notas da coluna da direita (quebra de linha, valor alinhado à direita, recuo do «3. »: `coluna.rs`)
  e todo texto que não é título na caixa do desenho (ESC., EL., Ø, letras de corte e de vista: `caixa_texto` com
  `titulo: false`). A coluna de 95 mm comporta 95 / (0,80 · 2,5) = 47 letras de 2,5 mm por linha, sem recuo.
- `LARG` = 0,65: números de cota, colisões (`toca`, pela `caixa_colisao`) e `forma_cotas`, exceto o rótulo de Ø.
- `LARG_DIAMETRO` = 0,80: rótulo de Ø em `forma_cotas` (K9, `largura_diametro`) e na colisão do Ø (`caixa_colisao`, texto com «Ø»), para a colisão ver a mesma caixa que o desenho.

`Elemento::Texto` ganhou o campo `titulo: bool`, que marca os títulos (`coluna.rs` do quadro e o título do desenho).
Quem constrói `Texto` põe `titulo: true` só nesses dois casos.

Testes que gravam larguras e tiveram só o número mudado (antes → depois, com a conta):
- `desenho.rs`, `caixa_de_texto_base_esquerda`: «ab» a 2,5 mm, 2 · 0,65 · 2,5 = 3,25 → 2 · 0,80 · 2,5 = 4,00.
- `caixa_texto_vertical_base_centro`: «abc», 3 · 0,65 · 2,5 = 4,875 → 6,0; caixa em y de 17,5625 a 22,4375 → 17,0 a 23,0.
- `caixa_do_texto_por_ancora`: «abc», 4,875 → 6,0: base à esquerda, x2 de 14,875 → 16,0; base no centro, x de
  7,5625 a 12,4375 → 7,0 a 13,0; vertical base à esquerda, y2 de 24,875 → 26,0.
- `caixas_centradas_e_expandidas`: largura de «abc» a 2,5, 4,875 → 6,0 (`largura_nota`).
- `coluna.rs`, `largura_caracteres_e_quebra_exatas`: «abcd», 6,5 → 8,0; caracteres que cabem em 95 mm, 58 → 47; com
  recuo de 50 mm, 27 → 22.
- `coluna.rs`, `continuacao_de_nota_recua_o_prefixo_exato`: recuo de 4,875 → 6,0.
- `mod.rs`, `erro_do_bloco_titulo_entre_a_area_e_o_dobro_ainda_e_titulo_largo`: a entrada mudou de 180 para 130 letras, porque
  com 0,90 as 180 dariam 567 mm, acima da soma de 435 mm que o teste exige; 130 letras dão 409,5 mm. Mudou a entrada, não
  só o número.
- `mod.rs`, comentário de `erro_do_bloco_titulo_pequeno…`: ~59 mm → ~82 mm (26 letras · 0,90 · 3,5). O resultado não muda.

Teste de integração novo: `pilar_janela_de_cada_desenho_contem_o_titulo_com_0_90_por_letra` (`tests/forma_folha_regras.rs`):
o pilar 0,40 × 0,40 × 3 tem cada janela contendo o título inteiro com 0,90 por letra. Antes, o título de
«PLANTA (VISTA DE CIMA)» (34,65 mm de meia largura) saía da caixa de −24,00 a 42,16 mm.

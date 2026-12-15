# civil_superficie

Superfícies TIN: terreno natural (TOPOGRAFIA), topo de rocha (Rocha) e superfícies de projeto.

## O que tem
- `Tin`: vértices e triângulos em coordenada local, com a `Origem`. Implementa `Superficie`.
- Construção de duas formas: a partir de triângulos prontos (lidos de LandXML ou de uma
  superfície do Civil 3D que o plugin leu do desenho) ou por triangulação de pontos com
  linhas obrigatórias e contorno.
- Índice espacial em grade para achar o triângulo de um ponto.
- Cota em ponto, perfil ao longo de uma polilinha, curvas de nível.
- `integrar(terreno, rocha, escavacao)`: volume entre superfícies (corte total, solo, rocha, aterro e
  áreas), em `VolumesEntreSuperficies`. Algoritmo:
  1. Para cada triângulo `e` da escavação E e cada triângulo `t` do terreno T que toca a caixa de `e`
     (pelo índice em grade), o pedaço `P = e ∩ t` é recortado em planta (Sutherland–Hodgman, convexo
     contra convexo). Em P, T e E são planos, então `T − E` é afim.
  2. Em P, a reta `T = E` divide o polígono; `max(T − E, 0)` é integrado nas partes por leque
     (área × média dos três vértices, exata para função afim). Sem a rocha, isso é o corte total.
  3. Com a rocha R: `Q = P ∩ r` para cada triângulo `r` de R. Em Q, a reta `R = T` divide o polígono:
     onde `R ≤ T` integra-se `max(R − E, 0)` e onde `R > T` integra-se `max(T − E, 0)`, cada uma com o
     `max` cortado na reta de zero (`R = E` ou `T = E`).
  4. Conferência de área: para cada `e`, a soma das áreas de `e ∩ t` não pode passar da área de `e`
     (com a folga de `tol::area_cabe`); idem para cada `P` contra os triângulos de R. Se passar, erro
     `AreaInconsistente` (triângulos sobrepostos em planta). Essa soma não vê a sobreposição quando `e`
     (ou `P`) não está todo coberto por T (ou R), então há uma checagem única, depois do laço: os
     triângulos de T que dão pedaço dentro de E não podem se sobrepor entre si, e o mesmo para os de R
     que dão pedaço. Confere-se par a par, pelo índice em grade da própria TIN, só entre os triângulos
     usados. Dois triângulos de T (ou de R) que tocam E e se sobrepõem são erro `AreaInconsistente`,
     mesmo que a sobreposição fique fora de E; triângulos sobrepostos todos fora de E não são olhados.
     Os triângulos de E também não podem se sobrepor: a checagem é par a par, pelo índice em grade,
     antes do cálculo.
  5. Troca de origem: se T e R têm a mesma origem (bit a bit), nada muda; se não, cada vértice passa
     pela coordenada global, uma vez, na entrada.
  6. Resultado não finito (corte, aterro, rocha, áreas) ou coeficiente de plano não finito (cotas tão
     grandes que a conta estoura): erro `EntradaInvalida(ForaDaFaixa(Volume))`, nunca `Ok` com 0.
- Área de E fora do terreno não é integrada: sai em `area_fora_do_terreno`.

## Colagem
`colar(base, sobre) -> Result<(Tin, AvisosColagem), ErroCivil>` é o Paste Surface do Civil 3D: dentro
da planta de `sobre` vale `sobre`; fora, `base`. Usado no `exportar` da `civil_cli` para gerar o
terreno final (o terreno com a escavação colada).
- Regra: cada triângulo da base que toca a planta de `sobre` é recortado pelos triângulos de `sobre`
  (diferença convexa em pedaços convexos, por semiplanos); os pedaços saem em leque. Os triângulos de
  `sobre` entram sem mudança; os da base que não tocam `sobre` também.
- Cota: todo vértice que sai da colagem (pedaço recortado ou triângulo intacto da base) tem a cota
  da `sobre` se ela tem o ponto (dentro, na borda, ou a até `tol::COMPRIMENTO`); senão, a da base no
  ponto (a própria cota do vértice, ou `cota_no_triangulo` num ponto de recorte). Assim um ponto de
  mesma planta nunca tem duas cotas. Como no Paste Surface do Civil 3D, dentro e na borda vale `sobre`;
  os pedaços da base em volta ligam o terreno à borda. Perto da borda o terreno final não é mais o
  terreno original, só nos triângulos da base que foram recortados ou tocam a borda. Fora da faixa, o
  terreno não muda nem 1 ulp.
- Junções em T: depois da solda, um vértice que cai no meio de uma aresta sem par de outro triângulo
  (vértice de pedaço sobre a aresta de um vizinho que não foi cortado) é inserido nessa aresta, e o
  triângulo vira polígono convexo, triangulado por corte de orelha. Assim a malha fica conforme (cada
  aresta interna aparece uma vez em cada sentido, e as arestas sem par formam o contorno), que é o
  que a base exige no LandXML. Até 3 passadas; o que sobra fica em `juncoes_restantes`, sem erro.
- Origem: o resultado fica na origem de `sobre`; a base é convertida pela coordenada global (sem cópia
  se a origem for a mesma).
- Borda ajustada: onde a borda da escavação tem cota diferente do terreno além de `tol::COMPRIMENTO`
  (a escavação não acompanha o terreno entre estacas e nas pontas do canal), a cota do vértice de
  borda passa a ser a da escavação; a rampa curta entre o terreno e o canal fica na TIN final. A
  colagem conta esses vértices em `AvisosColagem::pontos_ajustados_na_borda` (aproximado, por bits de
  x, y, contando só os que trocaram de cota).
- Avisos: `triangulos_cortados`, `pedacos_descartados` (pedaço com área até `tol::AREA`, fora),
  `pontos_ajustados_na_borda`, `juncoes_resolvidas` (pontos inseridos em arestas), `juncoes_restantes`
  (junções que sobram) e os da montagem da TIN (`tin`).
- Erro: `AreaInconsistente` se `sobre` tiver triângulos que se sobrepõem; `EntradaInvalida` se a
  conversão de origem ou o índice de face não couberem.
- Custo: a colagem leva ~0,05 s em `--release` (~0,2 s em depuração) no caso real de 48 mil
  triângulos; o `exportar` inteiro ~0,24 s em `--release` (~1,7 s em depuração), quase tudo leitura do
  XML e corredor. Pior caso: um triângulo da base sob milhares de triângulos de `sobre` custa mais que
  linear (12 800 sob um: 2,9 s em `--release`); o canal não chega perto. A cada triângulo da base, só
  os candidatos do índice em grade de `sobre` são olhados.
- Limitações: (a) pontos quase coincidentes são soldados por bits e também quando estão a até 1e-7 m
  em planta (`tol::SOLDA_PLANTA`; qualquer cota; vale o primeiro visto, e os da escavação entram primeiro);
  (b) pedaços até `tol::AREA` ficam de fora (uma lasca não deixa fenda; um pedaço não fino deixa um
  furo do tamanho dele: no C2, um de 3,1e-7 m²); (c) faixa fina: um vértice a até `10 · tol::SOLDA_PLANTA` do
  interior de uma aresta é inserido nela; o que não puder ser triangulado com área acima de `tol::AREA`
  fica em `juncoes_restantes`, com aviso. Antes de resolver as junções, as faces que a `Tin` descartaria
  (área abaixo de `tol::AREA` ou índice repetido da solda) saem da malha.
- Testes: `tests/colagem.rs` (G1 a G14: recorte, borda ajustada, sem ajuste, origens diferentes, sobreposição,
  nada em comum, só encostar; G13 sem dois pontos na mesma planta com cotas diferentes; G14 sem junção em T
  e com o contorno das arestas sem par). `tests/rev3_colagem_robustez.rs`: escavação com os pontos de topo
  sobre as arestas do terreno, em 100 casos girados e em UTM, com malha conforme e sem sobreposição.

## Envoltória inferior
`envoltoria_inferior(origem, triangulos) -> Result<(Tin, AvisosEnvoltoria), ErroCivil>` calcula a
envoltória inferior (`min z`) de uma sopa de triângulos em coordenadas globais e devolve uma
`Tin` conforme na `origem` dada.
- Regra de decisão: para cada par de triângulos `(t, u)` que se sobrepõem em planta (`q0 = t ∩ u`),
  a comparação de cotas `d = z_t - z_u` é decidida sempre sobre os **dois triângulos inteiros**
  (nunca sobre um pedaço já recortado), com folga `f = tol::COMPRIMENTO`. Em empate (`mx <= f &&
  mn >= -f`), vence o triângulo de menor índice. Quando os planos se cruzam, `t` perde a região
  `d >= 0`.
- Limpeza antes da subtração: vértices consecutivos da região convexa a menos de
  `tol::SOLDA_PLANTA` são removidos antes da diferença convexa, evitando arestas nulas.
- Cota dos pedaços: todo vértice de um pedaço recortado de `t` recebe a cota do plano de `t`.
- Conformação final: os triângulos resultantes (ordenados da menor para a maior cota mínima) passam
  por `soldar_e_conformar` (extraído de `colagem.rs`), que solda vértices próximos, descarta faces
  menores que `tol::AREA`, resolve junções em T e monta a `Tin` final.
- Avisos (`AvisosEnvoltoria`): `triangulos_cortados`, `pedacos_descartados`, `juncoes_resolvidas`,
  `juncoes_restantes` e `tin`.
- Custo: no teste E9 (2.000 triângulos em duas camadas sobrepostas), a envoltória completa levou
  `0,010 s` em `--release` (`0,096 s` em depuração), abaixo do limite de `5 s`.
- Dois limiares de área, e não confundi-los: `tol::AREA` (1e-6 m²) é o limiar de **pedaço**: um
  recorte com área até ele é descartado e contado em `pedacos_descartados`, e o `resto` abaixo dele
  encerra o laço. `tol::AREA_INTERSECAO` (1e-12 m², `AREA · 1e-6`) é o limiar de **"há interseção"**:
  `q0`, a região `sub` dos planos cruzados, a região `regiao` depois de `limpar_poligono` e o `dentro`
  de `subtrair_convexo` só valem como interseção acima dele; abaixo, o par é ignorado (`q0`, `sub`,
  `regiao`) ou o pedaço volta inteiro (`dentro`).
- Armadilha: com o limiar de pedaço (`tol::AREA`) nos testes de interseção, um triângulo já picotado
  deixa passar a sobreposição de 1e-7 a 1e-6 m² entre um pedaço e outro, e a malha sai com triângulos
  sobrepostos em planta, que a base recusa com «the triangles overlap: their boundary cannot be
  filled» (caso P6, flecha 0,0005). Os testes de interseção usam `AREA_INTERSECAO`; o descarte de
  pedaço continua em `AREA`.
- Limites conhecidos: vértices quase coincidentes (1e-7 a 1e-4 m) e junções em T restantes ainda podem
  fazer a base recusar a malha em cavas com patamares sobrepostos e girados. O aviso de junções
  restantes aparece na cava.
- Testes: `tests/envoltoria.rs` (E1 a E12, E17 e E18: cunhas de 2,5e-11 e 3,1e-12 m², e
  `triangulo_de_entrada_entre_os_limiares_sai_da_malha`);
  `civil_secao/tests/cava.rs` (E13 e E14: P6 e três patamares girados, sem sobreposição em planta);
  na seção `envoltoria` de `src` há o teste de fronteira `interseccao_no_limite_devolve_a_peca_inteira`
  e o de lasca `lasca_entre_os_dois_limiares_e_descartada_e_contada`.
  O aceite pela base (E16) está em `trsul_civil_plugin/src/cava_testes_envoltoria.rs`.

## Borda externa (`bordas_externas`)
`bordas_externas(tin) -> Option<Vec<Vec<Ponto3>>>` devolve os laços fechados da borda externa da malha,
em coordenada local da `Tin`: é onde a superfície encontra o terreno (a linha de encontro da cava).
- Aresta dirigida de cada triângulo (a `Tin` já entrega os triângulos em sentido anti-horário). Aresta
  de borda é a que não tem a inversa. Vértice identificado pelos bits de `x` e `y`, como na envoltória.
- Cada laço começa no vértice de menor `(x, y)`; os laços saem ordenados pelo primeiro ponto. Laço de
  área em planta `≤ tol::AREA` é descartado: é o resto de uma junção em T interna (três arestas
  colineares).
- Sentido dos laços: o laço externo sai anti-horário (área com sinal positiva). Cada furo sai como laço
  próprio, horário (área com sinal negativa). Um anel de 3 x 3 com furo 1 x 1 dá dois laços: o externo,
  de área 9, começando em (0,0), e o furo, de área −1, começando em (1,1); vale também com origem UTM.
- `None` se algum vértice tem mais de uma aresta de borda saindo (junção em T encostada na borda). Quem
  chama não desenha a linha. Dois triângulos que se tocam só num vértice também dão `None`: esse vértice
  tem duas saídas de borda. A chave é feita dos bits de `x` e `y`, então `0,0` e `-0,0` no mesmo ponto são
  vértices distintos e também dão `None`. Quem usa a borda (a D2, com dois patamares cujas cavas encostam
  num ponto) fica sem a linha de encontro ali.
- Uma `Tin` construída por `de_triangulos` nunca fica vazia (ela recusa), então o caso de malha vazia não
  existe pela API.
- Testes: `tests/borda.rs` (B3, B4, ordem dos laços, T11: anel com furo, origem UTM, gravata e ±0,0). B1 e
  B2 (borda de uma cava) estão em `civil_cli/tests/cava_esquema2.rs`, porque dependem de `calcular_cava`
  (`civil_secao`).

## O que só quem mexe aqui precisa saber
- No MVP, a triangulação própria é a segunda prioridade. O caso do canal de desvio
  recebe a TIN pronta. Primeiro vem ler triângulos e responder `cota`.
- A base já triangula e já lê TIN do Civil 3D, mas dentro do aplicativo
  (`crates/ocs_model/src/entities/civil.rs:357`). Não dá para chamar daqui. O plugin lê
  o objeto do desenho e entrega os triângulos.
- Ponto exatamente sobre aresta ou vértice: responde a cota (interpolação dá o mesmo
  valor pelos dois triângulos, dentro de `tol::COMPRIMENTO`). Ponto fora: `None`.
- Triângulo com área menor que `tol::AREA` é descartado na carga e contado no aviso.
- A diferença entre duas TINs exige recortar uma malha pela outra; onde a diferença
  troca de sinal o triângulo é dividido na linha de zero, para corte e aterro saírem
  exatos (mesma ideia da base em `civil.rs:1460`).

## Testes
- Plano inclinado: cota exata em qualquer ponto.
- Ponto em vértice, em aresta, fora do limite, em buraco.
- Superfície vazia e triângulos colineares: erro, sem pânico.
- Gabarito: cotas de pontos de controle tiradas do LandXML.

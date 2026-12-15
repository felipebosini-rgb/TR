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
- Malha refeita (`malha.rs`, usada pela colagem e pela envoltória): a sopa recortada não é mais
  soldada e corrigida por triângulo; ela é refeita como malha conforme por triangulação de Delaunay
  com restrições (crate `spade` =2.15.1, `ConstrainedDelaunayTriangulation`; a mesma versão da base em
  `ocs_geom`; licença MIT OR Apache-2.0; decisão D11 em `decisoes.md`). Por que: a sopa de recortes tem
  vértices a micrômetros uns dos outros, junções em T e arestas que se cruzam, e a base (LANDXMLIMPORT,
  `add_tin_surface_from_triangles`) recusa isso com «boundary cannot be filled». A malha refeita passa
  na regra sem borda: pontos de mesma planta proibidos, triângulo anti-horário com área2 acima de
  `tol::FORMA_TRIANGULO` vezes o maior lado² e aresta dirigida única. A regra sem borda NÃO confere o
  preenchimento da borda, que é o passo da base que recusa; esse passo é risco residual (abaixo).
- Passos de `refazer_malha`: (a) as contas são feitas em `p − âncora` (menor x e menor y da sopa), e a
  saída soma a âncora de volta, para não perder precisão em UTM; (b) solda: pontos a até
  `tol::SOLDA_PLANTA` (1e-7 m) em planta viram um, com o representante de menor índice na ordem de
  chegada; (c) faces com índice repetido ou com forma abaixo de `tol::FORMA_TRIANGULO` saem (contadas
  em `faces_degeneradas`), e as restantes ficam anti-horárias; (d) quebras: toda aresta de toda face,
  sem repetição; (e) partição: um vértice a até `tol::SOLDA_PLANTA` do interior de uma quebra, com
  parâmetro entre 0 e 1, parte a quebra (é a junção em T); (f) CDT: insere os vértices, depois cada
  quebra com `add_constraint_and_split`; um vértice novo de cruzamento recebe a cota da sopa no ponto (a do triângulo de maior margem
  baricêntrica, com `tol::FOLGA_BARICENTRICA`; se nenhum o contém, a do vértice mais próximo, em
  `cotas_aproximadas`). O vértice novo entra em `pts` já encaixado na grade da soma, `(p.x + ax) − ax`:
  a volta da âncora arredonda em UTM, e encaixado antes a ida e a volta são exatas (achado 1 da revisão
  Opus 2; a conferência depois da soma continua);
  (f2) se nasceu vértice de cruzamento, as arestas de restrição da CDT viram as quebras e (b), (e) e (f)
  se repetem, até uma rodada sem vértice novo ou `RODADAS_MALHA` (6); só a 1ª rodada tem degrau. (g)
  exterior: inundação a partir das faces vizinhas das arestas do fecho que não são restrição, sem
  atravessar restrição; (h) dentro: face não exterior cujo centróide cai na sopa; componentes que não
  são nem uma coisa nem outra são furos, e entram se a área for abaixo de `tol::AREA_FURO` (1e-4 m²),
  senão ficam de fora (`furos_fechados`, `furos_mantidos`); (i) saída: os triângulos de dentro, por
  `Tin::de_locais_conformes`, que não descarta por `tol::AREA`. Antes da saída, a forma é conferida de
  novo, depois da soma da âncora: triângulo horário ou fino demais sai e conta em `faces_degeneradas`.
- Degrau (só com `degrau = true`, a envoltória): a aresta que chegou antes na sopa manda. Na 1ª rodada
  da partição, se a quebra tem ordem (índice da primeira face que a usa) menor que a do ponto cortado,
  o ponto recebe a cota da quebra no parâmetro do corte. Quando a mudança passa de `tol::COMPRIMENTO`,
  conta-se em `degraus` (`AvisosEnvoltoria::degraus`). Na envoltória, a aresta que chegou antes é a da
  menor cota, na ordem de entrada da sopa. Motivo: uma TIN não representa parede vertical. Uma parede
  de 0,23 m na borda de um quadrado (caso e7b) fica como rampa nos triângulos vizinhos, e esses
  dependem da ordem de entrada.
- Na colagem não há degrau (`degrau = false`). A escavação já impõe a cota da sua borda na `cotar`,
  então o degrau não acrescenta nada ali, e mudaria também vértices do terreno fora da escavação
  (achado 1 da revisão Opus 1: no C2, até 1,14 m, e aterro +1,41 m³). Sem degrau, a junção em T fica
  com a cota da própria quebra.
- Alcance da frase das 178 malhas: as 178 malhas reais do protótipo (cavas) não tiveram degrau
  (`degraus = 0`). A frase vale para as cavas. Para a colagem com terreno real não vale, e não precisa
  valer, porque a colagem não tem degrau. Com a malha refeita, o canal C2 foi conferido à parte: o
  terreno final sai igual ao antigo a 5e-8 m.
- Resultado: `juncoes_resolvidas` = quebras partidas mais vértices de cruzamento; `juncoes_restantes`
  = 0, porque a malha refeita é conforme por construção; `triangulos_degenerados` = faces descartadas
  por forma.
- Origem: o resultado fica na origem de `sobre`; a base é convertida pela coordenada global (sem cópia
  se a origem for a mesma).
- Borda ajustada: onde a borda da escavação tem cota diferente do terreno além de `tol::COMPRIMENTO`
  (a escavação não acompanha o terreno entre estacas e nas pontas do canal), a cota do vértice de
  borda passa a ser a da escavação; a rampa curta entre o terreno e o canal fica na TIN final. A
  colagem conta esses vértices em `AvisosColagem::pontos_ajustados_na_borda` (aproximado, por bits de
  x, y, contando só os que trocaram de cota).
- Avisos: `triangulos_cortados`, `pedacos_descartados` (pedaço com área até `tol::AREA`, fora),
  `pontos_ajustados_na_borda`, `juncoes_resolvidas` (quebras partidas mais vértices de cruzamento),
  `juncoes_restantes` (zero, pela malha refeita) e os da montagem da TIN (`tin`).
- Erro: `AreaInconsistente` se `sobre` tiver triângulos que se sobrepõem; `EntradaInvalida` se a
  conversão de origem ou o índice de face não couberem.
- Custo, com a malha refeita (C2, `exportar_do_projeto`): 0,43 s em `--release` (0,427 s medidos em 15/12; 3,8 s em
  depuração, 3,81 s; 4,33 s na 5A); a base antiga levava 0,23 a 0,29 s em `--release` e 1,46 s em depuração. A malha refeita é o que pesa.
  Antes da malha refeita, a colagem levava ~0,05 s em `--release` (~0,2 s em depuração) no caso real de
  48 mil triângulos; o `exportar` inteiro ~0,24 s em `--release` (~1,7 s em depuração), quase tudo leitura do
  XML e corredor. Pior caso: um triângulo da base sob milhares de triângulos de `sobre` custa mais que
  linear (12 800 sob um: 2,9 s em `--release`); o canal não chega perto. A cada triângulo da base, só
  os candidatos do índice em grade de `sobre` são olhados.
- Riscos conhecidos: (i) pânico do spade (`resolve_splitting_constraint_request`, spade 2.15.1,
  `cdt.rs:978`) vira `Degenerada(TrianguloDegenerado)` por `catch_unwind` em `construir_cdt`; a mensagem
  do pânico ainda sai no stderr (sopa 2347, teste M9); (ii) travamento possível do spade (laço em
  `trace_direction_out_of_vertex`) com sopa degenerada: não tem conserto aqui, e a partição é a única
  defesa; (iii) volta da âncora: a soma de `p − âncora` arredonda no ulp de UTM (~1e-9); um triângulo que
  ficaria horário ou fino seria descartado e deixaria um furo. Com o encaixe do vértice novo (ver
  `malha.rs`), o M10 exige 0 descartes. A soma da origem na exportação arredonda de novo, fora deste
  módulo, então a conferência daqui não é a última palavra; (iv) furo: o encaixe do vértice novo
  na grade da soma (ver `malha.rs`) evita o descarte nos casos medidos (s3723 e s213), mas, se a CDT ainda criar
  vértice na última rodada, o descarte pode deixar um furo, e a base recusa a borda desse furo (não
  conferido aqui); (v) a base pode recusar a borda em sopas degeneradas (componentes que se tocam num
  vértice, ilhas finas): a s1665 da revisão Opus 2 é a menor reprodução, e a sonda deu 21 recusas em 4.289
  saídas (sopas aleatórias, pela base real); nos dados reais (80 cavas e C2) são 0.
- Limitações: (a) pontos quase coincidentes viram um só quando estão a até 1e-7 m em planta
  (`tol::SOLDA_PLANTA`; qualquer cota; vale o de menor índice, e os da escavação entram primeiro);
  (b) pedaços até `tol::AREA` ficam de fora (uma lasca não deixa fenda; um pedaço não fino deixa um
  furo do tamanho dele: no C2, um de 3,1e-7 m²); o furo abaixo de `tol::AREA_FURO` é preenchido pela
  malha refeita; (c) junção a mais de `tol::SOLDA_PLANTA` do interior de uma aresta não é partida: a
  base a aceita (M2b, desvios de 5e-5 e 2e-4 m), e a conformidade é medida com a mesma distância.
- Testes: `tests/colagem.rs` (G1 a G14: recorte, borda ajustada, sem ajuste, origens diferentes, sobreposição,
  nada em comum, só encostar; G13 sem dois pontos na mesma planta com cotas diferentes; G14 sem junção em T
  e com o contorno das arestas sem par). `tests/rev3_colagem_robustez.rs`: escavação com os pontos de topo
  sobre as arestas do terreno, em 100 casos girados e em UTM, com malha conforme e sem sobreposição.
  `src/malha.rs` (módulo `testes`): M1 a M12, R1, R3 e R14, com o verificador `conforme` (mesma planta,
  área2, aresta dirigida única e aresta sem par a até `tol::SOLDA_PLANTA`). M7b, M9, M10 e M11 usam sopas
  reais de `tests/dados/`: a âncora em UTM, o pânico do spade (vira erro), a volta da âncora (M10: com o
  encaixe, nenhuma face cai depois da soma) e a 2ª rodada. Regra sem borda: o verificador
  `regra_da_base_sem_borda` NÃO confere o preenchimento da borda. M12 é sintético (aresta longa). R1: o degrau só na 1ª rodada (sopa 1536, `degraus = 8`). R3: a cota do
  cruzamento é a da face de maior margem. R14: a solda nas rodadas (sopa 41, 292 cruzamentos).
  `tests/colagem.rs` G15: o degrau não vale na colagem. Aceite pela base dos sete casos `.cava` e
  da cava UTM (A1 a A8): `trsul_civil_plugin/src/cava_testes_malha.rs`. A9: as sopas s3723 e s213 como base
  de `colar`, pela base real. Quem mostra a recusa sem o encaixe é a s213; a s3723 só cai no M10. A base
  sobreposta é proposital (`colar` não corta a base contra ela mesma). A envoltória corta a sopa antes e não
  reproduz o caso.
  `tests/colagem.rs` G16 e `tests/envoltoria.rs` E20: contagem exata de `juncoes_resolvidas` (7 e 2, medidos;
  sem cruzamento). Os cruzamentos: `tests/colagem.rs` X7 (base sobreposta do M6, escavação longe: 4 = 2
  partições + 2 cruzamentos) e `tests/envoltoria.rs` E21 (sopa r1 pela envoltória: 66). `malha.rs` X9:
  `forma_valida` recusa a lasca anti-horária.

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
  por `soldar_e_conformar` (`colagem.rs`), que chama `refazer_malha` (`malha.rs`, ver Colagem): solda,
  descarta faces por forma, parte as junções em T, triangula com restrições e devolve a `Tin` conforme.
  A ordem de entrada decide a cota só onde há degrau (ver Colagem); e7 e e7b medem isso.
- Avisos (`AvisosEnvoltoria`): `triangulos_cortados`, `pedacos_descartados`, `juncoes_resolvidas`,
  `juncoes_restantes`, `degraus` e `tin`.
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
- Limites conhecidos: a cota da envoltória só não depende da ordem de entrada onde não há degrau. Parede
  vertical na sopa vira rampa cujo valor depende dos vizinhos (e7b: diferença de 0,10 a 0,12 m a menos
  de 3 m da borda; a mais de 3 m as duas ordens são iguais). Vértices a mais de `tol::SOLDA_PLANTA` de
  uma aresta não são partidos (ver Colagem, limitação (c)).
- Testes: `tests/envoltoria.rs` (E1 a E12, E17 e E18: cunhas de 2,5e-11 e 3,1e-12 m², e
  `triangulo_de_entrada_entre_os_limiares_sai_da_malha`; E7 com o 2º quadrado em [0, 20]², sem parede;
  E7b com o quadrado antigo em [2, 18]², igualdade das ordens só a mais de 3 m da borda; E19: M1 e
  M7 pela envoltória, com origem zero e no canto);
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

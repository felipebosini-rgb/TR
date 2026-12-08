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

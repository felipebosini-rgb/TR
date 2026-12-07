# civil_superficie

Superfícies TIN: terreno natural (TOPOGRAFIA), topo de rocha (Rocha) e superfícies de projeto.

## O que tem
- `Tin`: vértices e triângulos em coordenada local, com a `Origem`. Implementa `Superficie`.
- Construção de duas formas: a partir de triângulos prontos (lidos de LandXML ou de uma
  superfície do Civil 3D que o plugin leu do desenho) ou por triangulação de pontos com
  linhas obrigatórias e contorno.
- Índice espacial em grade para achar o triângulo de um ponto.
- Cota em ponto, perfil ao longo de uma polilinha, curvas de nível.
- `diferenca(base, comparacao)`: malha da diferença para o volume entre superfícies.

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

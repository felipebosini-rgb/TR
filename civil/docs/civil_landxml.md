# civil_landxml

Leitura de LandXML: conferir contra o Civil 3D e importar projeto em andamento. A escrita
(caminho de volta ao Civil 3D) ainda NÃO foi feita.

## O que tem
- Leitura de `Surface` (pontos e faces) para `civil_superficie::Tin`.
- Leitura de `Alignment` (linhas e curvas) e `Profile` para `civil_alinhamento`.
- Lista do que o arquivo traz (`sumario`), para o plugin perguntar o que importar.

## O que só quem mexe aqui precisa saber
- Única crate de cálculo com dependência externa: `roxmltree`, na mesma versão que a
  base usa (0.21, conferida no `Cargo.toml` da base em 07/12/2026).
- LandXML escreve ponto como "norte leste cota". A troca para x, y, z é feita aqui e
  só aqui.
- Faces marcadas como invisíveis são puladas.
- O `roxmltree` monta a árvore inteira em memória (custo bem maior que o texto). Por isso
  há um limite de 300 MB (`LIMITE_BYTES`), conferido antes do parse. Não há leitura em
  uma passada.
- Divisão combinada com o Felipe em 07/12/2026: a superfície entra no desenho pelo
  `LANDXMLIMPORT` da base (o plugin chama o comando e lê os triângulos do desenho);
  eixo e perfil são lidos aqui, porque o leitor da base só lê pontos e superfícies TIN
  (`src/app/commands/display.rs:340-450`). A leitura de superfície desta crate serve
  aos testes de gabarito, que rodam sem o CAD.
- A confirmar com o CAD compilado: em que objeto a base grava a superfície importada
  e se o plugin a lê sem perda. Se não ler, esta crate lê tudo.
- Escrita de LandXML (superfície, eixo, perfil) continua no escopo (caminho de volta ao
  Civil 3D pedido pelo Felipe em 07/12/2026), mas NÃO está feita. Quando entrar: escrever,
  ler de novo e comparar; importar no Civil 3D de verdade antes de dar por pronto (precisa
  do Juliano).
- Regra do perfil fora do eixo: só é erro `PerfilForaDoEixo` quando não há sobreposição
  com o eixo, isto é, o perfil começa depois do fim do eixo ou termina antes do início
  dele (com a tolerância `tol::COMPRIMENTO`). Perfil que começa antes do eixo e termina
  dentro dele é lido; o cálculo usa só o trecho comum e a CLI avisa ("antes do início do
  eixo").
- Leitura tolerante: `ler_tolerante` pula alinhamento ou perfil com defeito e registra cada
  item pulado em `ArquivoLandXml::ignorados` (com o mesmo `ErroLandXml` que `ler` daria,
  e o nome do alinhamento e do perfil). `ler` continua estrito: devolve o primeiro erro na
  ordem do arquivo. Superfície com defeito continua fatal nos dois casos. A CLI usa
  `ler_tolerante` e avisa os itens pulados; se o eixo ou o perfil escolhido estiver entre
  eles, o erro é o do item.
- SUPOSIÇÕES A CONFIRMAR COM O ARQUIVO REAL DO CIVIL 3D: (1) estações de `PVI` e
  `ParaCurve` são absolutas (já contam o `staStart`); o fim do perfil: se termina antes do
  início do eixo além da tolerância, é erro; se termina antes do fim do eixo, só a CLI avisa
  (o trecho sem perfil não é calculado); se passa do fim do eixo, o excedente não é usado
  (coordenadas arredondadas somam erro no comprimento do eixo).
  `staStart` negativo com perfil relativo (ex.: -100 e PVI de 0 a 10) continua passando
  calado e só o gabarito confirma a convenção; (2) `ParaCurve` traz
  estação e cota do PIV, com `length` da parábola; (3) ponto de planta tem 2 números (norte leste); com 3, a cota é descartada.
- Superfície vazia bloqueia o arquivo (erro em `ler`), decisão mantida.

## Testes
- Arquivo mínimo escrito à mão: uma superfície de dois triângulos, um eixo reta e curva.
- Arquivo sem superfície, XML truncado, número inválido: erro com a linha.
- Os arquivos reais do Felipe (decisão Q5) ficam FORA do git, em
  `/mnt/project-files/gabarito/`, lidos pela variável de ambiente `CIVIL_GABARITO_DIR`
  (não em `tests/gabarito/`). Nesta crate ainda não há teste que os leia; o arquivo
  versionado `tests/dados/teste_superficies.xml` é só de teste da leitura.

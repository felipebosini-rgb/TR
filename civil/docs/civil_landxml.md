# civil_landxml

Leitura e escrita de LandXML: conferir contra o Civil 3D, importar projeto em andamento e
voltar ao Civil 3D (superfície, eixo e perfil de projeto). A escrita está no módulo `escrita`
(seção "Escrita" abaixo).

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
- A escrita foi feita na etapa 4F (`escrita.rs`). O teste de ida e volta e o gabarito
  (E5) passam, mas importar o arquivo no Civil 3D de verdade continua pendente (precisa do
  Juliano).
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

## Escrita
`escrever(&Exportacao) -> Result<String, ErroEscrita>` (módulo `escrita`) grava LandXML 1.2
com uma superfície TIN (`<Surfaces>`), alinhamentos (`<Alignments>`: tangentes, arcos e o
perfil de projeto, se houver). Não lê arquivo nem relógio: a data e a hora entram por `Carimbo`.
- Ponto "norte leste cota", em coordenada global; a troca x/y fica só em `escrita::norte_leste`,
  o inverso de `xml::ponto_de_norte_leste`.
- `dir` da `Line` é o ângulo a partir do leste, anti-horário, em graus (o que o Civil 3D grava;
  reta quase para o norte tem `dir` perto de 90). `rot` é `cw` ou `ccw`; `Curve` leva `Start`,
  `Center` e `End`, sem `PI`.
- Superfície: vértices de mesmos bits (coordenada local, com `-0.0` trocado por `0.0`) viram um
  só `P`; ids de 1 em diante, na ordem da primeira aparição; faces na ordem da TIN.
- Número: `Display` do `f64` (menor texto que relê o mesmo valor, sem expoente). NaN e infinito
  são `ErroEscrita::NaoFinito` com o lugar; `-0.0` sai `0`.
- Nomes de superfície, alinhamento e perfil ficam a cargo de quem chama (texto escapado para
  XML; caractere de controle vira espaço).
- Perfil: PIV sem curva (ou com curva nula) sai como `PVI`; com curva, `ParaCurve length`. Estação
  absoluta, como o leitor supõe.
- O `exportar` da `civil_cli` escreve duas superfícies: o terreno final (`<eixo> - TRSul terreno final`,
  com a escavação colada por `civil_superficie::colar`) e a escavação (`<eixo> - TRSul escavação`), mais
  o eixo e o perfil. Os nomes são de quem chama; o `Carimbo` é o do relógio no comando.
- Gabarito: o teste E5 (`tests/escrita_gabarito.rs`) lê o eixo `EIXO_DESVIO_1º_FASE` do XML real
  do Civil 3D, escreve de volta e compara `dir`, `length`, `radius`, `staStart` e os pontos; roda
  só com `TRSUL_GABARITO_C2` apontando para o arquivo.

## Testes
- Arquivo mínimo escrito à mão: uma superfície de dois triângulos, um eixo reta e curva.
- Arquivo sem superfície, XML truncado, número inválido: erro com a linha.
- Os arquivos reais do Felipe (decisão Q5) ficam FORA do git, em
  `/mnt/project-files/gabarito/`, lidos pela variável de ambiente `CIVIL_GABARITO_DIR`
  (não em `tests/gabarito/`). Nesta crate ainda não há teste que os leia; o arquivo
  versionado `tests/dados/teste_superficies.xml` é só de teste da leitura.

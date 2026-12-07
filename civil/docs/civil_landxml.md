# civil_landxml

Leitura e escrita de LandXML: conferir contra o Civil 3D, importar projeto em andamento e devolver ao Civil 3D.

## O que tem
- Leitura de `Surface` (pontos e faces) para `civil_superficie::Tin`.
- Leitura de `Alignment` (linhas e curvas) e `Profile` para `civil_alinhamento`.
- Lista do que o arquivo traz, para o plugin perguntar o que importar.

## O que só quem mexe aqui precisa saber
- Única crate de cálculo com dependência externa: `roxmltree`, na mesma versão que a
  base usa (0.21, conferida no `Cargo.toml` da base em 07/12/2026).
- LandXML escreve ponto como "norte leste cota". A troca para x, y, z é feita aqui e
  só aqui.
- Faces marcadas como invisíveis são puladas.
- Arquivo grande: ler em uma passada, sem montar estrutura intermediária por face.
- Divisão combinada com o Felipe em 07/12/2026: a superfície entra no desenho pelo
  `LANDXMLIMPORT` da base (o plugin chama o comando e lê os triângulos do desenho);
  eixo e perfil são lidos aqui, porque o leitor da base só lê pontos e superfícies TIN
  (`src/app/commands/display.rs:340-450`). A leitura de superfície desta crate serve
  aos testes de gabarito, que rodam sem o CAD.
- A confirmar com o CAD compilado: em que objeto a base grava a superfície importada
  e se o plugin a lê sem perda. Se não ler, esta crate lê tudo.
- Escrita de LandXML (superfície, eixo, perfil) entra no escopo: é o caminho de volta
  ao Civil 3D pedido pelo Felipe em 07/12/2026. Teste: escrever, ler de novo e comparar;
  e importar no Civil 3D de verdade antes de dar por pronto (precisa do Juliano).

## Testes
- Arquivo mínimo escrito à mão: uma superfície de dois triângulos, um eixo reta e curva.
- Arquivo sem superfície, XML truncado, número inválido: erro com a linha.
- Os arquivos reais do Felipe (decisão Q5) ficam em `tests/gabarito/`.

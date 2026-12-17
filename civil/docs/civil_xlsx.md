# civil_xlsx: escritor mínimo de `.xlsx`

Escreve uma pasta de trabalho do Excel (`.xlsx`) à mão: zip e partes XML. Não lê. Única dependência
externa: `flate2` (deflate). Sem biblioteca de planilha.

## API
- `pasta(&[Aba]) -> Result<Vec<u8>, ErroXlsx>`: os bytes do arquivo, com uma aba por `Aba`, na ordem.
- `Aba { nome, larguras, linhas }`: `larguras` em caracteres por coluna (vazia = padrão); `linhas` a partir da 1.
- `Celula`: `Vazia` (não é escrita), `Texto` (sempre texto, nunca fórmula), `Titulo` (negrito),
  `Numero(f64, Formato)`.
- `Formato`: `Geral`, `Casas2` (`0.00`), `Casas3` (`0.000`). Só muda a exibição; o valor gravado é o mesmo.
- `ErroXlsx`: `SemAbas`, `NomeRepetido`, `NomeReservado` (`History`), `NumeroInvalido` (NaN ou infinito, com a
  célula), `TextoLongo`, `GrandeDemais`, `Compressao`. Mensagens em português.

## Regras
- Texto como `inlineStr`, escapado; caracteres de controle que o XML não aceita saem. Texto que começa com `=` é texto.
- Texto de célula e nome de aba (ambos `ST_Xstring`): um `_` que inicia `_xHHHH_` (quatro hexadecimais) sai como
  `_x005F_`, porque o Excel e o LibreOffice decodificam esse padrão (`_x0041_` apareceria como `A`); `\r` sai como
  `_x000D_` (o XML normaliza o fim de linha). Só `x` minúsculo conta: `_X0041_` sai igual (o ECMA-376 só define o
  minúsculo, e o Excel e o LibreOffice não decodificam o maiúsculo). Atributos não levam texto do usuário.
- Número pelo `Display` do Rust, depois de arredondado a 15 algarismos significativos, a precisão que o Excel mostra:
  a conta tem resto binário (0,40 × 0,40 × 3 dá `0.4800000000000001`) e o arquivo grava `0.48`. `-0.0` grava `0`.
- Nome de aba: sem `[ ] : * ? / \` nem controles; aparado de espaços e apóstrofos; no máximo 31 caracteres;
  vazio vira `Planilha<posição>`; dois iguais sem diferenciar maiúsculas são erro; `History` (reservado pelo
  Excel, sem diferenciar maiúsculas) é erro.
- Limites: 1 048 576 linhas, 16 384 colunas, 32 767 unidades UTF-16 por texto (o Excel conta assim: um emoji
  fora do plano básico ocupa 2), 4 GB por parte e por arquivo. Largura de coluna acima de 255 vira 255.
- Saída determinística: mesma entrada, mesmos bytes (data fixa 1980-01-01 no zip).

## Exibição
O valor gravado é o cheio, em todas as células. A exibição `0.00` do Excel pode diferir em 0,01 do CSV e do
quadro em empates (o Excel e o LibreOffice arredondam o decimal para cima na metade; o CSV e o quadro usam o
binário). Ex.: 1,005 aparece 1,01 no LibreOffice e 1,00 no CSV; o valor gravado é 1,005.

## Crédito
Escritor adaptado de BIMCraft `crates/core/src/xlsx.rs` (commit 2f80edc, MIT OR Apache-2.0,
https://github.com/IPedrax/BIMCraft); adaptações TRSul sob GPL-3.0-or-later. O crédito fica no topo de
`src/lib.rs`; o aviso MIT (copyright e permissão) vem junto, em `crates/civil_xlsx/LICENSE-BIMCRAFT-MIT`.

## Fecho de dependências
`flate2` 1.1.11 com features padrão: `crc32fast`, `miniz_oxide`, `adler2`, `simd-adler32`, `cfg-if`.
O `regras.py` também lista `zlib-rs` (aresta do `Cargo.lock` pela resolução do workspace; não entra na
compilação de `civil_xlsx`).

## Conferência
`civil/scripts/conferir_xlsx.py` confere, com `openpyxl`, as amostras da lista de ferros e dos
quantitativos BIM contra os `.csv` do mesmo par e contra a conta refeita no próprio script (por bitola: J e K,
e a soma das linhas contra o TOTAL; no BIM, a soma das linhas contra o TOTAL), além de tipos, negrito e
formatos, e confere que todo número do XML de toda aba tem no máximo 15 algarismos significativos. No `ci.sh`, junto com o teste `amostras_xlsx_para_conferencia`; `--autoteste` prova que pega erros.

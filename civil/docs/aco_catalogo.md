# aco_catalogo

Catálogo de aços para armadura passiva (`CA-50` e `CA-60`), bitolas nominais (NBR 7480),
diâmetros internos de pino de dobra (NBR 6118, Tabela 9.1) e cálculo de comprimento pelo eixo
a partir de cotas externas.

Depende apenas de `civil_base` e da biblioteca padrão (`#![forbid(unsafe_code)]`).

## Funcionalidades
- `Aco` (`CA50`, `CA60`) e inferência a partir de descrições IFC.
- `Bitola` (`5`, `6,3`, `8`, `10`, `12,5`, `16`, `20`, `22` [fora da NBR 7480 padrão, aceita com aviso], `25`, `32`, `40` mm), com massa linear nominal (kg/m) e pino de dobra (`5Ø` para CA-50 `< Ø20`, `8Ø` para CA-50 `>= Ø20`, `6Ø` para CA-60).
- Cálculo de comprimento pelo eixo em cm: `comprimento_eixo_reta_cm`, `comprimento_eixo_l_cm`, `comprimento_eixo_u_cm` e `comprimento_eixo_estribo_cm`.
- Sinalização de barras com comprimento acima de 12 m (`COMPRIMENTO_MAXIMO_PADRAO_CM = 1200`).

# aco_lista

Leitor STEP/IFC puro em `std` para armaduras (`IFCREINFORCINGBAR`, unidade `LENGTHUNIT`,
contagem de barras na `IFCPRODUCTDEFINITIONSHAPE`/`IFCSHAPEREPRESENTATION` e propriedades
`ISOCD3766ShapeCode` / `ISOCD3766ShapeParameter_*`), agrupamento por posição, numeração
estável `N1..Nn`, inclusão de posições avulsas, ajustes manuais do projetista (`VAR.`),
resumo separado por aço (`CA-50` / `CA-60`) e bitola com perda configurável (padrão `10%`),
e exportação CSV no padrão `POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.` + `RESUMO`.

Depende apenas de `civil_base`, `aco_catalogo` e da biblioteca padrão (`#![forbid(unsafe_code)]`).

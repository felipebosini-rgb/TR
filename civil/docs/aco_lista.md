# aco_lista

Leitor STEP/IFC puro em `std` para armaduras (`IFCREINFORCINGBAR`, unidade `LENGTHUNIT`,
contagem de barras na `IFCPRODUCTDEFINITIONSHAPE`/`IFCSHAPEREPRESENTATION` e propriedades
`ISOCD3766ShapeCode` / `ISOCD3766ShapeParameter_*`), agrupamento por posição, numeração
estável `N1..Nn`, inclusão de posições avulsas, ajustes manuais do projetista (`VAR.`),
resumo separado por aço (`CA-50` / `CA-60`) e bitola com perda configurável (padrão `10%`),
e exportação CSV no padrão `POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.` + `RESUMO`.

## Módulo `chamadas` (passos 6.4 e 6.5)

- `PlanoCorte` + `Barra3D`: recorta e projeta barras 3D dentro da profundidade de visão;
  barras perpendiculares ao plano (cortadas) viram `ElementoCorte::Ponto` e barras no plano
  viram `ElementoCorte::Linha`.
- `agrupar_chamadas` / `formatar_texto_chamada`: agrupa barras vizinhas da mesma posição
  dentro do raio de agrupamento (`1` barra -> `"N60"`, `5` barras -> `"5N267"`), com
  identificador determinístico `N{pos}_{indice}` para carimbo XDATA.
- `formatar_etiqueta_detalhe`: formata a etiqueta de detalhe no padrão do escritório com
  ponto decimal (`"N96 Ø12.5 mm C/15 cm C=500 cm"`).
- `gerar_detalhe_dobrado` / `TipoDobra`: gera vértices 2D, ganchos e `CotaExterna` para
  detalhes dobrados (`Reta`, `L`, `U`, `EstriboFechado`).

Depende apenas de `civil_base`, `aco_catalogo` e da biblioteca padrão (`#![forbid(unsafe_code)]`).

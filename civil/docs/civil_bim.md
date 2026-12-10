# `civil_bim` — motor BIM paramétrico e armaduras

Crate de cálculo puro (`#![forbid(unsafe_code)]`, `std` + `civil_base`) para modelagem paramétrica de elementos de concreto armado e infraestrutura de PCHs/UHEs, geração de malha 3D fechada, quantitativos analíticos, acoplamento com armaduras e exportação IFC4/IFC2X3.

## Módulos
- `elementos`: `ElementoBim` (`PilarRetangular`, `PilarCircular`, `VigaRetangular`, `VigaT`, `LajeMacica`, `SapataIsolada`, `MuroArrimo`, `BueiroCelular`), `MaterialConcreto`, `QuantitativoElemento`, `resumir_projeto`.
- `geometria`: `gerar_malha` e `volume_malha_fechada` (malha triangular orientada pelo teorema da divergência).
- `armadura`:
  - `BarraBim { id_elemento_bim, posicao, aco_tipo (CA-50/CA-60), bitola_mm, quantidade, comprimento_cm, peso_kg, espacamento_cm }`;
  - `calcular_taxa_aco_kg_m3(peso_aco_kg, volume_concreto_m3)` com validação de volume não nulo via `civil_base::tol`;
  - `ResumoArmaduraElemento` e `ResumoProjetoBimArmaduras` (`resumir_projeto_com_armaduras`) consolidando `volume_total_m3`, `area_forma_total_m2`, `peso_concreto_t`, `peso_aco_total_kg` e `taxa_media_kg_m3`.
- `ifc`:
  - `exportar_ifc` e `exportar_ifc_com_armaduras(&ProjetoBim, &[BarraBim], VersaoIfc)`:
  - Exporta estrutura espacial (`IFCPROJECT`, `IFCSITE`, `IFCBUILDING`, `IFCBUILDINGSTOREY`), elementos estruturais (`IFCFACETEDBREP` + `Pset_TRSulQuantitativos`) e grupos de armadura como `IFCREINFORCINGBAR` (`NominalDiameter`, `BarLength`, `SteelGrade`, `IFCSWEPTDISKSOLID`), vinculados via `IFCRELAGGREGATES` ao elemento BIM hospedeiro (ou ao `IFCBUILDINGSTOREY` quando não vinculados) e com `Pset_TRSulArmadura` (`Posicao`, `Quantidade`, `PesoTotal_kg`, `TaxaAco_kg_m3`).

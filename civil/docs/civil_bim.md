# `civil_bim` — motor BIM paramétrico e armaduras

Crate de cálculo puro (`#![forbid(unsafe_code)]`, `std` + `civil_base`) para modelagem paramétrica de elementos de concreto armado e infraestrutura de PCHs/UHEs, geração de malha 3D fechada, quantitativos analíticos, acoplamento com armaduras e exportação IFC4/IFC2X3.

## Módulos
- `elementos`: `ElementoBim` (`PilarRetangular`, `PilarCircular`, `VigaRetangular`, `VigaT`, `LajeMacica`, `SapataIsolada`, `MuroArrimo`, `BueiroCelular`, `SolidoLivre`), `MaterialConcreto`, `QuantitativoElemento`, `resumir_projeto`.
- `geometria`: `gerar_malha` e `volume_malha_fechada` (malha triangular orientada pelo teorema da divergência).
- `livre`: sólido livre de concreto (`ElementoBim::SolidoLivre`, tipo `TipoElementoBim::SolidoLivre`, rótulo "Concreto").
  `preparar_solido(vertices, poligonos, planos, fundo_no_terreno)` recebe a malha do CAD (polígonos possivelmente não
  convexos e os planos das faces planas), recusa malha aberta (`malha aberta: N arestas sem par`), orienta para fora,
  triangula por orelhas sem tirar vértice e devolve a malha, o volume dos polígonos e as áreas por classe. A fôrma
  (`AreasForma::forma_m2`) conta laterais, tetos e toda curva; não conta topo, piso, fundo no terreno nem inclinada de
  até 45° (decisão de 26/12/2026). Logo, a inclinada de mais de 45° voltada para cima conta como íngreme, e a inclinada
  voltada para baixo conta como teto. A classe usa a normal do plano do CAD que casou, não a dos vértices, para que a
  peça girada no desenho tenha a mesma fôrma. Limites: 1000 lados por face e 100 000 triângulos por sólido. O sólido não
  entra no XRecord do projeto BIM (`TRS_BIM_PROJETO`); o plugin guarda cada concreto num XRecord próprio
  `CONCRETO_<16 hex>` (`concreto_registro.rs`). No IFC sai como `IFCBUILDINGELEMENTPROXY` nos dois esquemas.
- `armadura`:
  - `BarraBim { id_elemento_bim, posicao, aco_tipo (CA-50/CA-60), bitola_mm, quantidade, comprimento_cm, peso_kg, espacamento_cm }`;
  - `calcular_taxa_aco_kg_m3(peso_aco_kg, volume_concreto_m3)` com validação de volume não nulo via `civil_base::tol`;
  - `ResumoArmaduraElemento` e `ResumoProjetoBimArmaduras` (`resumir_projeto_com_armaduras`) consolidando `volume_total_m3`, `area_forma_total_m2`, `peso_concreto_t`, `peso_aco_total_kg` e `taxa_media_kg_m3`.
- `ifc`:
  - `exportar_ifc` e `exportar_ifc_com_armaduras(&ProjetoBim, &[BarraBim], VersaoIfc)`:
  - Exporta estrutura espacial (`IFCPROJECT`, `IFCSITE`, `IFCBUILDING`, `IFCBUILDINGSTOREY`), elementos estruturais (`IFCFACETEDBREP` + `Pset_TRSulQuantitativos`) e grupos de armadura como `IFCREINFORCINGBAR` (`NominalDiameter`, `BarLength`, `SteelGrade`, `IFCSWEPTDISKSOLID`), vinculados via `IFCRELAGGREGATES` ao elemento BIM hospedeiro (ou ao `IFCBUILDINGSTOREY` quando não vinculados) e com `Pset_TRSulArmadura` (`Posicao`, `Quantidade`, `PesoTotal_kg`, `TaxaAco_kg_m3`).
- `ifc::conjuntos` (Parte 5A, reexportado na raiz): `ConjuntoIfc { barra, chave, formato, parametros_cm }` e
  `exportar_ifc_de_conjuntos(&ProjetoBim, &[ConjuntoIfc], &OpcoesIfc) -> (String, ResumoVinculo)`.
  - Cada conjunto vira um `IFCREINFORCINGBAR`, e cada barra está em exatamente uma relação: `IFCRELAGGREGATES`
    à peça (por nome ou pela posição), ou a um `IFCELEMENTASSEMBLY` (`REINFORCEMENT_UNIT`) de grupo (nome digitado
    que não é de nenhuma peça), ou contida no primeiro pavimento (barra solta). O grupo também fica contido no
    primeiro pavimento (ou no pavimento `Armaduras` quando o projeto não tem elementos).
  - Vínculo por nome: exato primeiro; sem diferença de maiúsculas só se um único elemento casa (acento incluído).
    Nome digitado e id do elemento são aparados nos dois lados. No exportador de armaduras, ids que só diferem por
    espaço nas pontas são o mesmo id (`IdDuplicado`).
  - GUIDs derivados de `(nome, chave)` do conjunto, inclusive o do Pset e o da relação (não o id STEP): reexportar
    com um conjunto a mais ou a menos, ou com a ordem trocada, não muda os GUIDs dos demais. O GUID do grupo sai
    do nome em minúsculas. A `chave` é trimada, não vazia e única (repetida → `ErroBim`, com a chave na mensagem).
  - `Pset_TRSulArmadura` com `Posicao`, `Quantidade`, `Conjunto`, `Espacamento_cm` (se houver), `VolumeAco_m3`,
    `PesoTotal_kg` (em todas as barras) e, só nas barras ligadas a uma peça, `TaxaAco_kg_m3` (taxa = aço da peça /
    volume da peça).
  - Eixo local: a origem é o canto (arredondado para baixo) de todos os pontos, de elementos e de eixos de barras.
  - Formato: `Pset_ReinforcingBarBendingsISOCD3766Common` com `ISOCD3766ShapeCode` (`IFCLABEL`) e
    `ISOCD3766ShapeParameter_<letra minúscula>` (`IFCLENGTHMEASURE`, em metros a partir de cm). Letra de cota
    não ASCII-alfabética ou repetida → `ParametroInvalido`.
  - `ResumoVinculo { por_nome, pela_posicao, em_grupo, soltos }` conta conjuntos, não peças.
- `vinculo` (Parte 5A): `fracao_dentro(eixos, &MalhaBim) -> f64` e `peca_do_conjunto(eixos, &[(String, MalhaBim)]) -> Option<&str>`.
  A fração é o comprimento do conjunto dentro da malha, amostrado a cada 0,05 m em no máximo 5 barras, com
  winding number por ângulo sólido. A peça ganha se a fração é de pelo menos 0,10 (inclusive); empate vai para
  o menor volume e, depois, para o menor id. Malha com volume ilegível perde o empate.

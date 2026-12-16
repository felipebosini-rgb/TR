# civil_volume

Volumes pelos dois métodos pedidos (decisão Q7 do briefing). **Passo 3C1: semissoma por estaca
(`SemissomaPorEstaca`). Passo 3C2: volume entre superfícies (`entre_superficies`, seção abaixo).**
`MetodoVolume::EntreSuperficies` existe, mas o relatório da semissoma sempre diz `Semissoma`; o
resultado do método entre superfícies é o `RelatorioEntreSuperficies`.

Depende de `civil_base`, `civil_secao` e `civil_superficie` (esta para o 3C2).

## O que tem
- `EntradaVolume`: lista de `(Estaca, AreasSecao)` em ordem, mais o nome do material do
  revestimento (`Option<String>`, só para o relatório). Construtores: `EntradaVolume::nova(Vec<..>)`
  (valida) e `EntradaVolume::do_corredor(&Corredor)` (usa `SecaoCalculada::areas()` de cada seção);
  `com_material_revestimento` define o nome.
- `MetodoDeVolume` (trait do `ARCHITECTURE.md`, sem mudança) e `SemissomaPorEstaca`, que a implementa.
- `RelatorioVolume`: `metodo` (`MetodoVolume { Semissoma, EntreSuperficies }`, `non_exhaustive`), uma
  `LinhaVolume` por estaca (estaca, as 5 áreas, os 5 volumes parciais desde a estaca anterior — zero
  na primeira —, os 5 acumulados), `totais` (corte total, solo, rocha, aterro, revestimento; iguais ao
  acumulado da última linha), `avisos` e o material do revestimento. `Volumes` guarda os cinco números
  (`como_lista()` na ordem corte total, solo, rocha, aterro, revestimento).
- Avisos (`AvisoVolume`, `non_exhaustive`; só estes): `UmaEstacaSo`; `SemRevestimento` (todas as áreas
  de revestimento nulas dentro de `tol::AREA`); `DistanciaGrande { estaca }` (a distância da seção
  anterior até a estaca passa de `FATOR_DISTANCIA_GRANDE` = 4 vezes a mediana das distâncias: pode
  faltar uma estaca).

## O que só quem mexe aqui precisa saber
- Semissoma: volume entre duas seções vizinhas = `0,5 · (A1 + A2) · d`, com `d` a diferença de
  estacas no eixo, para cada uma das cinco grandezas. Exata se a área varia linearmente com a estaca.
  Em curva usa a distância no eixo; **não há correção de curvatura** (muda o resultado contra o Civil
  3D conforme a configuração de lá; fica para depois). **Sem empolamento.** Quando entrarem, os
  fatores serão aplicados sobre o volume geométrico, em coluna separada.
- Usa a **área oficial da seção** (`AreasSecao`), sem descontar a cunha da TIN. Quem desconta a
  cunha (por lado e estaca, `SecaoCalculada::area_cunha_tin`) é o 3C2, no volume entre superfícies.
- O corte total do volume é a soma compensada dos parciais de corte total, não uma diferença; solo e
  rocha têm somas próprias. Os acumulados usam soma compensada de Neumaier (acerta também parcela
  grande depois de muitas pequenas), então não dependem da ordem de grandeza.
- Validação da entrada (`EntradaVolume::nova`):
  - lista vazia: `EntradaInvalida(ElementosInsuficientes)`;
  - estaca NaN/infinita, repetida ou decrescente (avanço menor ou igual a `tol::COMPRIMENTO`):
    `EntradaInvalida(EstacasNaoCrescentes)`;
  - área NaN ou infinita: `EntradaInvalida(NaoFinito(Area))`; área menor que `-tol::AREA`:
    `EntradaInvalida(ForaDaFaixa(Area))`; área negativa dentro da tolerância vira 0;
  - corte total que não bate com solo + rocha dentro de `tol::AREA`: `AreaInconsistente`. A folga é
    absoluta (decisão do programador onde o contrato dizia "escala relativa se preciso"): o erro de
    arredondamento de `total − rocha` é da ordem de 1e-16 vezes a área, muito abaixo de `tol::AREA`
    para qualquer seção real.
  - volume (parcial ou acumulado) que não cabe em `f64`: `EntradaInvalida(ForaDaFaixa(Volume))` em
    `calcular`. Nunca sai NaN nem infinito.
- Uma estaca só: relatório de uma linha, parciais e totais zero, aviso `UmaEstacaSo`.
- Os dois métodos nunca dão o mesmo número. O relatório informa o método; o plugin não mistura.

## Entre superfícies (3C2)
`entre_superficies(corredor, terreno, rocha, semissoma) -> RelatorioEntreSuperficies`. Recebe o
`Corredor`, as TINs do terreno e da rocha (opcional) usadas nele e o `RelatorioVolume` da semissoma
do mesmo corredor (o método não confere que é o mesmo: documentado). A rocha pode ter outra origem;
a conversão pela coordenada global é feita em `civil_superficie::integrar`.

- `bruto` (`VolumesEntreSuperficies`, de `civil_superficie`): integral de `T − E` (corte, com a
  escavação `E` do corredor, `Corredor::escavacao`) sobre a planta de E, com o corte separado em
  rocha pela superfície R quando dada. Sem a cunha.
- `cunha` (`Volumes`): volume da cunha = semissoma das áreas de cunha entre estacas vizinhas, com a
  fórmula de trapézio `0,5 · (A1 + A2) · d` (a da semissoma). É exata se a área da cunha varia
  linearmente entre estacas; com seção constante é exata em eixo reto; em curva cada lado erra
  ±x̄/R (x̄ = afastamento do centroide da cunha) e os erros só se cancelam com cunhas simétricas.
  Separada em solo e rocha: a cunha
  em rocha é a soma de `area_cunha_tin_rocha` dos dois lados; a em solo é total − rocha. Aterro e
  revestimento 0.
- `descontado` (`Volumes`): bruto − cunha por material; aterro igual ao bruto; revestimento 0 (não
  se aplica). Negativo além de `tol::VOLUME` é `AreaInconsistente` (superfícies que não são as do
  corredor); negativo dentro da tolerância vira 0.
- `semissoma`: os totais da semissoma dada, para comparar lado a lado.
- `diferenca_relativa() -> [Option<f64>; 4]`: (descontado − semissoma) / semissoma para corte total,
  corte em solo, corte em rocha e aterro, nessa ordem; `None` quando o volume da semissoma é nulo
  (dentro de `tol::VOLUME`).
- Avisos (`AvisoEntreSuperficies`, `non_exhaustive`): `SemRocha` (todo o corte é solo);
  `EscavacaoForaDoTerreno { area }` (parte da escavação fora do terreno, sem volume ali);
  `AreaSemRocha { area }` (escavação dentro do terreno sem rocha embaixo, corte em solo ali);
  `MetodosDivergem { grandeza, relativa }` (descontado difere da semissoma além de
  `tol::RELATIVA_METODOS` = 0,5%; com semissoma nula numa grandeza, `relativa` é infinita, com o
  sinal do descontado, e o texto é próprio; esse aviso sai só quando o descontado passa de
  `tol::RELATIVA_METODOS · (semissoma.corte_total + semissoma.aterro)`, a referência do volume total
  da semissoma; se essa referência for nula dentro de `tol::VOLUME`, o limite é `tol::VOLUME`. Assim
  o aterro de 0,416 m³ do sintético, que é 2,3e-5 do corte, não avisa); `RevestimentoSoNaSemissoma` (a semissoma tem revestimento acima de
  `tol::VOLUME`, que o método não calcula). Com semissoma muito pequena mas não nula, a diferença relativa pode sair enorme (ex.: 1e-5 m³ contra 0,4 m³); o aviso é informativo, os volumes não mudam. O `Display` escreve ponto decimal; o CLI formata por conta
  própria.
- Não há `impl MetodoDeVolume` para ele: a trait recebe `EntradaVolume` (estacas e áreas de seção), e
  a entrada deste método são superfícies.

## Testes
- `tests/semissoma.rs`, com o resultado esperado escrito à mão no comentário de cada teste: prisma de
  seção constante; áreas variando linearmente (integral exata, estacas irregulares); trecho só de
  aterro; rocha só na metade das seções; uma estaca só; lista vazia; estacas repetidas, decrescentes
  e não finitas; área NaN, infinita e negativa (as cinco áreas); negativa dentro da tolerância;
  `AreaInconsistente`; soma compensada (parcela de 7e16 m³ seguida de 200 000 parcelas de 1 m³: a soma
  ingênua erra por 200 000, a compensada dá o valor exato); `DistanciaGrande`; `SemRevestimento`;
  estouro de `f64`; material do revestimento.
- `src/soma.rs`: um milhão de parcelas pequenas depois de uma grande (1e16 + 1e6 · 1).
- Testes com `Corredor` real (prisma em eixo reto, **eixo em arco com terreno horizontal: semissoma
  = área × comprimento do eixo**, aterro e revestimento nas colunas certas) ficam em
  `crates/civil_cli/tests/corredor_volume.rs`: montar o corredor exige `civil_alinhamento`, que o
  grafo do `ARCHITECTURE.md` não permite como dependência (nem de teste) desta crate.
- Gabarito: relatório de volumes do corredor do desvio de 1ª fase, nas tolerâncias da seção 8 do
  ARCHITECTURE.md (0,5% do total e 1% por material). **Pendente: passo 3E** (os arquivos do Civil 3D
  ficam fora do git).

## Volume da cava por contorno
`volume_da_cava(cava, terreno, rocha) -> Result<RelatorioCava, ErroCivil>` integra os volumes
(corte total, solo, rocha e aterro) entre `terreno`, `rocha` (opcional) e `cava.escavacao()`
usando `civil_superficie::integrar`.
- Avisos (`AvisoVolumeCava`): `SemRocha`, `EscavacaoForaDoTerreno`, `AreaSemRocha`,
  `PatamarAcimaDoTerreno` e `JuncoesRestantes`.
- Testes: `tests/cava.rs` (C1 a C14; gabaritos C1 `1.880,839891 m³`, C1b `1.880,893048 m³`,
  C14 `1.998,377083 m³` (leque de 3°; C1b com 1°; 16/12/2026); C11 em debug `<= 10 s`).

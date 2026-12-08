# civil_volume

Volumes pelos dois métodos pedidos (decisão Q7 do briefing). **Passo 3C1: só a semissoma por
estaca está feita.** O volume entre superfícies é o passo 3C2 (crítico) e ainda não existe;
`MetodoVolume::EntreSuperficies` só reserva o nome.

Depende de `civil_base` e `civil_secao` (o grafo do `ARCHITECTURE.md` também prevê
`civil_superficie`, para o 3C2).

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

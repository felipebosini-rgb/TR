# civil_volume

Volumes pelos dois métodos pedidos (decisão Q7 do briefing).

## O que tem
- `SemissomaPorEstaca`: média das áreas de seções vizinhas vezes a distância, por
  material, com acumulado.
- `EntreSuperficies`: integra a malha de diferença de `civil_superficie`.
- `RelatorioVolume`: linhas por estaca e totais de corte e aterro por material. É o
  que o plugin mostra em tabela e exporta.
- Os dois implementam `MetodoDeVolume`.

## O que só quem mexe aqui precisa saber
- Em curva, a semissoma usa a distância no eixo. Correção de curvatura fica desligada
  por padrão e é opção, porque muda o resultado comparado ao Civil 3D conforme a
  configuração de lá.
- Os dois métodos nunca dão o mesmo número. O relatório informa o método; o plugin
  não mistura.
- Fatores de empolamento e contração são aplicados depois, sobre o volume geométrico,
  e aparecem em coluna separada.
- Somas longas usam soma compensada (Kahan) para o acumulado não depender da ordem.

## Testes
- Prisma de seção constante: os dois métodos batem com a conta à mão.
- Trecho sem corte, trecho só de aterro, uma estaca só.
- Gabarito: relatório de volumes do corredor do desvio de 1ª fase, nas tolerâncias da
  seção 8 do ARCHITECTURE.md.

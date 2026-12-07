# civil_secao

Seção-tipo e seções transversais. É aqui que mora o canal de desvio de 1ª fase.

## O que tem
- `PerfilTransversal`: terreno e topo de rocha cortados por uma linha normal ao eixo.
- `SecaoTipoCanal`: largura de fundo, taludes por classe de material (solo, rocha
  alterada, rocha sã), bermas, revestimento. Implementa `SecaoTipo`.
- `SecaoCalculada`: polígonos de corte e aterro por material, off-sets e áreas.
- `Corredor`: aplica a seção-tipo ao longo do eixo, nas estacas do estaqueamento e em
  estacas extras (início e fim de curva, mudança de seção).

## O que só quem mexe aqui precisa saber
- O talude muda quando a escavação cruza o topo de rocha. O ponto de troca é a
  interseção do talude com a linha de rocha da seção, não uma cota fixa.
- As classes de material e os taludes ainda vão sair das seções-tipo do DWG de exemplo
  (decisão Q6 do briefing). Até lá, tudo é parâmetro; nenhum valor fixo no código.
- Talude que não encontra o terreno dentro da faixa de busca é erro com a estaca e o
  lado, para o plugin mostrar onde foi.
- Área por material é calculada em coordenada da seção (afastamento, cota), que já é
  local e pequena.
- Ensecadeira, barragem e casa de força são seções-tipo novas sobre a mesma trait,
  em fases seguintes.

## Testes
- Terreno plano e canal trapezoidal: área exata.
- Seção toda em solo, toda em rocha e mista.
- Terreno abaixo do fundo (aterro), talude que não fecha, largura zero.
- Gabarito: áreas de seções do relatório do Civil 3D (0,01 m²).

# aco_catalogo

Catálogo de aços para armadura passiva (`CA-50` e `CA-60`), bitolas nominais (NBR 7480),
diâmetros internos de pino de dobra (NBR 6118, Tabela 9.1) e cálculo de comprimento pelo eixo
a partir de cotas externas.

Depende apenas de `civil_base` e da biblioteca padrão (`#![forbid(unsafe_code)]`).

## Funcionalidades
- `Aco` (`CA50`, `CA60`) e inferência a partir de descrições IFC. `Aco::escrito_no_ifc` lê o texto do IFC
  (`SteelGrade` ou `ObjectType`) sem diferenciar maiúsculas: `CA-60`, `CA60` ou `CA 60` dão CA-60 (olhados
  primeiro); `CA-50`, `CA50` ou `CA 50` dão CA-50; o resto dá `None`. `Aco::de_texto_ifc` é o mesmo texto
  com `None` virando CA-50.
- `Bitola` (`5`, `6,3`, `8`, `10`, `12,5`, `16`, `20`, `22`, `25`, `32`, `40` mm), com massa linear nominal (kg/m) e pino de dobra (`5Ø` para CA-50 `< Ø20`, `8Ø` para CA-50 `>= Ø20`, `6Ø` para CA-60).
- `aviso_aco_bitola(aco, bitola)`: aviso de aço e bitola que não existem juntos (NBR 7480, 4.1): CA-60 acima
  de Ø10 mm e CA-50 abaixo de Ø6,3 mm. `None` para as combinações normais. Quem monta a lista de ferros usa
  isto na posição avulsa e na leitura do IFC (ver `aco_lista`).
- Cálculo de comprimento pelo eixo em cm: `comprimento_eixo_reta_cm`, `comprimento_eixo_l_cm`, `comprimento_eixo_u_cm` e `comprimento_eixo_estribo_cm`.
- Sinalização de barras com comprimento acima de 12 m (`COMPRIMENTO_MAXIMO_PADRAO_CM = 1200`).

## Motor de formatos (`formato`)

Leva a receita de uma barra dobrada (cotas externas, desvios dos cantos e ganchos) ao eixo, com
retas e arcos, em centímetros e radianos, num plano local 2D. Não faz rota 3D por vértices nem o
caminho inverso (eixo para cotas): são outras partes.

- **Regra da cota** (medida no gabarito do Revit, 511 conjuntos): em cada canto, na ponta de um
  lado, o trecho reto do eixo é menor que a cota externa em `ajuste(θ)`:
  - `|θ| <= 90°`: `ajuste = (r + Ø/2) · tan(|θ|/2)` (as faces externas se cruzam);
  - `|θ| > 90°`: `ajuste = r + Ø/2` (a cota vai até a tangente externa da curva).
  Em 90° as duas dão o mesmo valor. Função: `ajuste_cota_cm`.
- **Referencial local**: o primeiro lado cotado corre em +x sobre y = 0, e a cota dele ocupa x de 0
  a `cotas[0]`. Desvio positivo vira à esquerda (+y). Com gancho de início, o eixo é girado e
  transladado para que o primeiro lado cotado caia nesse referencial, com a cota começando em
  `ajuste(θ do gancho)`.
- **Raio do eixo**: `r = pino/2 + Ø/2` (`raio_eixo_cm`).
- **Pino e ponta de gancho** (`pino_cm`, `ponta_gancho_cm`):

| Uso | Pino | Ponta de gancho (90° / 135° / 180°) |
|---|---|---|
| Barra | `Bitola::pino_dobra_cm` (Tabela 9.1) | `8Ø` / `4Ø` / `2Ø` |
| Estribo | Tabela 9.2: Ø até 10 mm `3Ø`; CA-50 com 10 < Ø < 20 `5Ø`; CA-50 com Ø >= 20 `8Ø`; CA-60 acima de 10 mm sem pino (`SemPinoNaNorma`) | `max(10Ø; 7 cm)` / `max(5Ø; 5 cm)` / `max(5Ø; 5 cm)` |

- **Motor**: `eixo_plano(&Receita, raio, Ø)` devolve o `EixoPlano` (segmentos, retos incluindo as
  pontas dos ganchos, comprimento). `EixoPlano::polilinha` (arcos em partes iguais por passo),
  `caixa` (inclui o extremo dos arcos) e `polilinha_3d` (leva o plano ao espaço) saem dele.
  Trecho reto negativo dá `TrechoCurto { indice }`: a cota não comporta as dobras.
- **Unidade e limites**: o motor trabalha em centímetros e radianos. `tol::COMPRIMENTO` (1e-4, escrita em
  metros na base) é aplicada aqui a valores em cm, ou seja, vale 1e-4 cm = 1 µm. Cota `<=` essa tolerância
  dá `ReceitaInvalida`. `polilinha` recusa passo não finito ou `<= 0`, e recusa arco que peça mais de 3600
  partes (`ReceitaInvalida`). O passo mínimo é `|varredura|/3600` por arco (0,025° num arco de 90°; 0,05° num gancho de 180°). `polilinha_3d` recusa origem, eixos ou escala não finitos, `escala <= 0` e eixo de comprimento `<= tol::COMPRIMENTO` (`ReceitaInvalida`); eixos paralelos ou não ortogonais são aceitos, e não se confere perpendicularidade nem unitariedade (quem chama responde por isso).
- **Dois comprimentos de estribo**: `comprimento_eixo_estribo_cm` (antiga) conta 4 dobras de 90° e
  o gancho pelo comprimento total; o motor conta 3 dobras de 90° e 2 ganchos com arco e ponta reta.
  Os dois números diferem por construção.
- **Gancho**: no Revit é o formato do vergalhão com ganchos; no TRSul é a `Receita` (cotas,
  desvios e `Gancho` por ponta).

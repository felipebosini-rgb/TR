# civil_secao

Seção-tipo e seções transversais. É aqui que mora o canal de desvio de 1ª fase.

## O que tem
- `PerfilTransversal`: terreno (um trecho contínuo) e topo de rocha (zero ou mais trechos)
  cortados por uma linha normal ao eixo, em (afastamento, cota). Trechos de rocha que se
  sobrepõem em x (além da folga) são `EntradaInvalida(TrechosSobrepostos)`: a rocha seria
  contada duas vezes. Encostados ou fora de ordem são aceitos.
- `SecaoTipoCanal`: largura de fundo total (simétrica ao eixo), parâmetros por lado
  (`ParametrosLado`, `Lado { Esquerdo, Direito }`), revestimento e faixa de busca
  (padrão 200 m). Implementa `SecaoTipo`; `montar` devolve o erro com o lado
  (`ErroNaSecao`).
- `SecaoCalculada`: face acabada, linha de escavação E, terreno e rocha usados, off-sets,
  regime inicial por lado, áreas (`AreasSecao`), avisos (`AvisoSecao`), linha de superfície
  por lado e a cunha da TIN (`area_cunha_tin(lado)`, `area_cunha_tin_total()`).
- `Corredor::calcular(eixo, perfil, terreno, rocha, secao, estacas)`: seções nas estacas e
  a superfície de escavação como `Tin`. Erro com posição: `ErroNoCorredor { estaca,
  outra_estaca, lado, erro }`. Avisos: `AvisoCorredor::CunhaNaSuperficie { estaca, lado,
  area }`.

Materiais: **solo e rocha** (as duas superfícies do gabarito). Os parâmetros descrevem a
**face acabada**; tudo em coordenada local da origem do terreno; afastamento positivo à
direita de quem anda no sentido crescente das estacas.

## Parâmetros (por lado)
Rocha: talude (`Corte`, `Rocha`), bermas (altura entre bermas, largura). Berma de
transição no topo da rocha (largura própria; zero = sem). Solo: talude (`Corte`, `Solo`),
bermas. Talude de aterro (`Aterro`). Altura ou largura de berma nula desliga as bermas.
Revestimento (um só, vale para os dois lados): espessura no fundo, espessura nos taludes
(vale também para as bermas), altura revestida contada do fundo, nome do material.
Espessura nula desliga aquela parte; as duas nulas desligam o revestimento.
Bermas ligadas precisam de largura ≥ faixa / `MAX_BERMAS` (100 000; 2 mm com a faixa
padrão): cada berma avança pelo menos a largura, então isso limita o número de vértices
por lado (berma com altura logo acima da folga não gera milhões de vértices).

## Montagem de cada lado (sobre a face acabada)
T = terreno; R = rocha limitada a T (R = mín(rocha, T)); folga `tol::COMPRIMENTO`.
1. Parte da borda do fundo, na cota do perfil.
2. Borda acima de T além da folga: aterro, desce com o talude de aterro até T. Aviso
   "margem sem contenção". Sem bermas.
3. Borda abaixo de R além da folga: regime de rocha, berma a cada altura contada do fundo.
   No primeiro encontro com R (em talude ou berma): berma de transição e regime de solo.
   Se no ponto R = T (dentro da folga), é encontro com o terreno: o lado acaba.
4. Senão (inclusive borda sobre a rocha dentro da folga): regime de solo, berma a cada
   altura contada do início do regime.
5. Qualquer segmento que encontre T encerra o lado ali (berma no ar termina no terreno).
   Borda sobre T (dentro da folga) com T descendo para fora: o lado acaba na borda.
   Ponto da face na cota máxima do terreno (dentro da folga) está sobre T: o lado acaba
   ali (ex.: terreno plano na cota do fundo, ou 5e-5 abaixo dela — não é aterro).
6. No regime de solo a rocha é ignorada; se ficar acima da face (além da folga), aviso.
   A conferência vale para taludes, bermas e a berma de transição (no início dela a
   rocha está na cota da face, sem aviso).
7. Fim da cobertura da rocha no regime de rocha: encontro com R naquele ponto, com aviso.
   Sem rocha na seção: tudo solo, com aviso.
8. Não fechou dentro da faixa de busca: `TaludeNaoFecha`. Terreno que acaba antes:
   `ForaDoDominio(PontoForaDaSuperficie)` (erro, não chute).
   Caso de borda conhecido (revisão 2, D): T paralelo ao talude e acima dele por menos
   que a folga (ex.: 5e-5 acima da borda, subindo 1:1 com talude 1:1) conta como corte,
   mas a face nunca cruza T: `TaludeNaoFecha`. É o resultado esperado (o talude de fato
   não encontra o terreno); mudar exigiria tratar "T a menos da folga ao longo de todo o
   talude" como encontro, e fica para quando houver caso real.

## Linha de escavação E (revestimento)
- Cada segmento revestido vira uma paralela deslocada para o lado do material
  (à direita de quem percorre a face do eixo para fora): fundo com a espessura do fundo,
  taludes e bermas com a dos taludes. Paralelas vizinhas se ligam pela interseção (canto
  vivo). Paralela que se dobra sobre si (espessura maior que o segmento comporta — ex.:
  berma de transição estreita entre talude vertical e talude inclinado —, ou os cantos do
  fundo se cruzando no eixo) é `RevestimentoNaoCabe`.
- **Sem talude revestido** (altura revestida nula, ou o lado acaba na borda — face de um
  ponto): E é a paralela do fundo até a borda e sobe na vertical até ela; depois, a face.
  Vale em corte e em aterro (em aterro com altura 0 o talude fica sem revestimento e a
  parte dele acima de T é aterro).
- **Regras do diretor (revisões 3 e 4; provisórias até o gabarito, 3E)**:
  (i) sob a face acabada do FUNDO (afastamento ≤ meia largura) o revestimento é sempre
  integral (concreto sobre aterro ou corte): o caminho de E nunca é recortado por T ali, e
  T só separa corte de aterro abaixo de E (vale de T sob o fundo abaixo de E é aterro);
  (ii) quando a face não alcança a altura revestida, a última paralela é prolongada e E
  termina no PRIMEIRO encontro com T (mesma lógica da regra 5; toque tangente conta).
  **A regra (i) prevalece sob o fundo**: o primeiro encontro da regra (ii) é procurado só
  a partir da vertical da borda para fora; se o último canto está sob o fundo, E segue a
  paralela sem recorte até a vertical da borda e só dali procura T (revisão 4, F).
- **Eixo**: E de cada lado começa no eixo, na cota do seu primeiro ponto — em corte,
  (0; zf − ef). Com o outro lado em aterro e a faixa dele passando do eixo abaixo de
  zf − ef, a junção é vertical no eixo, sem triângulo a mais (revisão 4, G). Canto do
  fundo antes do eixo (permitido quando o outro lado compensa): E fica como está.
- **Corte** (a face sobe). Do eixo até a borda o caminho (paralela do fundo e, se C1 cai
  antes da borda, a do primeiro talude) não é recortado (regra (i)). Da vertical da borda
  para fora, onde o caminho passaria acima de T, E segue T (mín(caminho, T)); trechos
  seguidos sobre T viram o trecho de T entre as pontas, desde que T fique abaixo do caminho entre eles (conferido no ponto médio, com folga de
  `tol::COMPRIMENTO`). Com lombada de T (o caminho passa sob T entre dois cruzamentos do
  mesmo segmento), E segue o caminho sob a lombada e volta a T depois: na volta H→Q, E não
  sobe acima da altura revestida; no fundo além da borda, o bolsão sob a lombada é
  revestimento e corte, e E acaba no início do último trecho sobre T (revisão 3, E). Se C1
  cai além da borda (corte raso,
  talude suave, fundo fino ou sem revestimento), o recorte começa na vertical da borda, em
  (borda, cota do fundo − espessura do fundo): T que desce abaixo da paralela do fundo
  depois do pé é seguido por E (com os vértices de T), sem aterro falso (revisão 2, A).
  - A face alcança a altura revestida em Q: E sobe pela paralela até a cota de Q (H),
    volta a Q na horizontal (reentrância) e segue a face. Na encosta (a paralela encontra
    T em X abaixo da altura revestida), E segue T de X até a cota do topo (A) e volta a Q:
    revestimento e corte ficam limitados à altura revestida.
  - Não alcança (revestimento mais alto que o talude): a última paralela é prolongada até
    o primeiro encontro com T além da vertical da borda (regra (ii) com a (i)). Se a
    paralela já termina sobre T (além da borda), E acaba no início desse trecho. Sem
    encontro dentro da faixa: `TaludeNaoFecha`.
- **Aterro** (a face desce; altura revestida > 0 reveste o talude inteiro). Faixa do
  talude: paralela a e por baixo da face, fechada pela normal no pé (N = pé deslocado).
  Até a borda (afastamento ≤ meia largura), E é a envoltória inferior da faixa do fundo e
  da faixa do talude, sem recorte. Além da borda, E = máx(faixa, T): o revestimento do
  talude não entra no terreno natural; E termina onde passa a seguir T até o pé. Assim:
  aterro espesso → E desce pela paralela até cruzar T (X) e o revestimento fecha por T até
  o pé; aterro mais fino que o revestimento → E sobe na vertical na borda até T e o
  revestimento do talude é só o que fica entre a face e T. As áreas variam sem salto
  quando T passa pelo canto do fundo. Faixa do talude além do eixo (fundo estreito) é
  limitada ao próprio lado (afastamento ≥ 0).
- E fora do domínio do terreno é `ForaDoDominio(PontoForaDaSuperficie)` (nunca fecha em
  silêncio).
- Pontos seguidos de E (e da face) só se fundem se forem iguais, sem folga: um degrau
  menor que `tol::COMPRIMENTO` (ex.: a paralela do talude em aterro começando 0,05 mm
  abaixo da paralela do fundo) fica, porque tirá-lo muda a área em até tolerância ×
  comprimento do lado. Era a divergência de 1,1e-5 m² em aterro dos dois lados da revisão
  3 (crate, não oráculo; conferido refazendo a seção: a crate passou a bater com o oráculo).

## Áreas (por polígono: recorte e laço)
Laço L = E da esquerda para a direita e T de volta. O número de voltas de L é +1 onde T
está acima de E e −1 onde E está acima de T. Cada área é a integral dele numa região,
calculada recortando L (Sutherland–Hodgman) em cada faixa entre vértices da curva e
medindo pelo laço:
- corte total: abaixo de T; corte em rocha: abaixo de R; corte em solo = total − rocha;
- aterro: acima de T (com sinal trocado);
- revestimento: laço E, T até o pé da face, face de volta, T até o início de E.
Área negativa além de `tol::AREA` é `AreaInconsistente` (defeito, não arredonda).

## Corredor
- Para cada estaca: ponto e azimute do eixo, cota do perfil, corte do terreno (o trecho
  que contém o eixo) e da rocha (todos os trechos; a rocha pode ter outra origem) na
  normal ao eixo, de −faixa a +faixa.
- **Ligação lance a lance** entre seções vizinhas, por lado, entre as linhas de superfície
  (do eixo para fora). Cada linha é dividida em lances pelos **rótulos de crista e pé**
  (`cava::rotulos_do_raio`, o mesmo da cava); os rótulos comuns às duas seções fecham os lances,
  e depois do último rótulo comum o lance seguinte e as sobras viram leque
  (`corredor::ligar_por_lance_lado`). Dentro de um lance, `ligar` avança pela distância
  acumulada relativa (empate: a seção de menor estaca). Triângulo com área em planta até
  `tol::AREA` (paredes verticais) é descartado e contado.
- **Assinatura** de um lado na ligação: as chaves (tipo, material, ordinal) dos rótulos, o
  **número de vértices** da linha e o **regime** com que o lado começa na borda do fundo
  (`SecaoCalculada::regime`). Sem o número, a rocha que surge no fundo e a berma de rocha que
  encosta no topo da rocha passam sem extra e a superfície afunda até 1,95 m. Sem o regime, a
  seção pode mudar de forma com a mesma assinatura: a berma de transição de 2 m aparece de uma vez
  quando a borda do fundo entra na rocha, e é exatamente quando o regime vira `Rocha`. No C4 com
  revestimento a troca de assinatura vinha 0,15 mm depois dessa mudança, e o desvio local chegava a
  2,0 m; com o regime na assinatura, o mesmo caso dá 0,0037 m contra as seções densas.
- **Linha monótona** (`corredor::monotona`, só na TIN do corredor): depois de `afastar_degraus`, o
  afastamento não volta, `x_i = max(x_i, x_{i−1})`. O terreno pode cortar o talude a ~1e-5 m abaixo
  do topo do revestimento, e a montagem então volta a linha até 1e-4 m; a bissecção cai nesses
  pontos de propósito, e o triângulo saía invertido (`SecoesSeCruzam` com o main calculando). Caso
  de regressão: o 108 da revisão (eixo reto, estacas 185 e 210, revestimento).
- **Estacas extras** (`corredor::busca_extras_lado`): onde a assinatura de duas seções vizinhas
  difere, uma bissecção (precisão `tol::PRECISAO_ESTACA_EXTRA` = 1e-9 m de estaca, até
  `LIMITE_EXTRAS_POR_PAR` = 64 **trocas** por par e lado) acha a estaca em que a assinatura muda (R-, a última
  com a assinatura antiga) e um degrau à frente (R+, a primeira com a nova), até as assinaturas
  baterem. As extras valem para os **dois lados** do par: sem isso, em curva, os eixos dos lados
  divergem e a TIN se sobrepõe. Se uma sondagem falha (a seção não se calcula), o par inteiro fica
  sem extras e sai `AvisoCorredor::LigacaoSemSecoesExtras { estaca, outra_estaca }`; o aviso não
  impede o cálculo.
- **Limite de extras**: `LIMITE_EXTRAS_POR_PAR` conta **trocas de assinatura por lado**, não
  estacas: cada troca põe duas extras (R- e R+), então são até 64 trocas, 128 estacas extras por lado
  e 256 por par. Se a busca de um lado chega a esse limite sem alcançar a assinatura da estaca
  seguinte, o par fica com as extras achadas até ali e sai
  `AvisoCorredor::LigacaoIncompleta { estaca, outra_estaca, lado }` (Display: "ligação incompleta
  entre as estacas … ({lado}): limite de seções extras atingido"). Com 64 trocas, a busca que chega
  ao alvo logo depois do laço não avisa; com 65, avisa (teste unitário `limite_fixa_64_trocas_por_lado`).
  Com o limite antigo de 32, o C7 (rocha e revestimento) só com as estacas 10 e 210 perdia 2,7 m³
  sem aviso; com 64, o mesmo caso dá 25662,910 contra 25662,912 do passo de 20 m, sem aviso. Um par
  de 500 m (estacas 10 e 510; rocha em onda com revestimento sobre terreno ondulado, grade de 10 m)
  bate no limite nos dois lados e sai um aviso por lado (teste `e2_ligacao_que_bate_no_limite…`).
  Na CLI os avisos de ligação saem com as estacas no formato do projeto (`E 0+10,000`).
- **Limitações conhecidas**:
  - (a) **A→B→A não é pego.** A bissecção acha uma troca de assinatura por vez, e a busca para quando
    a assinatura atual já é a da estaca seguinte. Um padrão que vai e volta dentro de um par (topo da
    rocha oscilando em torno do fundo) pode passar sem extra. Medido pelo revisor: desvio de 0,30 a
    0,44 m em 5 de 177 casos retos com rocha sob revestimento; num eixo de 2 km com o topo da rocha
    oscilando em torno do fundo e estacas de 20 m, volume +0,19% (o main +0,15%). Assinatura igual não
    quer dizer geometria igual: uma lombada de rocha muda a forma da seção sem trocar a assinatura. Em
    lombadas de rocha que cabem dentro de um par, o desvio local chega a 3 m, da ordem do erro sem
    estacas extras. Nesses pares o resultado pode ficar pior que o da ligação antiga (medido: 2 de 54
    lombadas, até +1,06 m), e o volume da TIN tende a sair para mais (até +2,4% num trecho de 40 m).
    Onde a ligação antiga acerta (≤ 6 cm), esta também acerta. Estacas regulares mais curtas na região
    resolvem. Uma varredura de 1 m (rodada 4) reduz a maioria dos desvios, mas não fecha a classe
    (máximo de 0,93 m), piora alguns pares, custa +66% de tempo e mudou a escavação em curva (testes
    c5 e c7 da CLI); não está no fonte e ficou para uma parte de refinamento adaptativo.
  - (b) **Corda em curva** com talude de rocha íngreme: 1,4 a 4 m no exemplo da revisão 1 (já existia).
  - (c) **Canto do fundo em aterro com revestimento**: ~6 cm, até 13 cm, igual ao main (a borda do
    fundo e o canto do revestimento não são rótulos fixos do lance; já existia).
  - (d) **Pares longos** ficam imprecisos mesmo sem aviso: 2 km com passo de 100 m dá +2% de volume (rocha rasa e ruidosa com o topo perto do fundo).
  - (e) **Agulhas e leitor de LandXML**: ver "Faixas de 1 mm" abaixo.
- **Não se descarta extra por proximidade** (`extras_do_par`): sai só a repetida exata (mesmos
  bits) entre si ou igual à estaca do par. Um R- perto da estaca seguinte é o último ponto antes da
  mudança de assinatura; sem ele, o trecho anterior liga assinaturas diferentes (no C3 o volume
  perde 2,6 m³). Os pontos a até 1e-7 m que sobram são soldados pela malha conforme.
- **Estacas extras ficam só na superfície**: `Corredor::estacas_extras()` as lista (ordenadas, sem
  repetição); não entram em `secoes()`, na semissoma, no desenho das seções nem no relatório.
- **Faixas de 1 mm na superfície de escavação**: a costura entre duas assinaturas (e a berma de
  transição que nasce) sai como faixa de 1 mm em planta, e o gradiente dessas faixas chega a ~8e5.
  Elas geram também triângulos abaixo de `tol::AREA` (no exemplo, 273 de 3744, com área mínima
  4,7e-9 m²). A base (regra relativa a 1e-12 · L²) aceita todos. O leitor de LandXML do civil
  (`Tin::de_triangulos`, área < `tol::AREA`, `civil_superficie/src/tin.rs:167`) descarta esses
  triângulos: a superfície relida tem menos faces que a exportada (3471 de 3744 no exemplo), com
  buracos onde a cota fica sem valor. A superfície de escavação do corredor não deve voltar pelo
  civil como terreno sem essa ressalva. `triangulos_nulos()` conta também as faixas de 1e-9 m que a
  malha conforme descarta.
- **Malha conforme**: a sopa de triângulos passa por `civil_superficie::tin_conforme` (solda de
  planta `tol::SOLDA_PLANTA` = 1e-7 m e partição das junções em T; sem degrau, como na colagem),
  e não por `Tin::de_triangulos`, que recusa dois pontos na mesma planta (as extras deixam pontos
  a 1e-10 m).
- A linha de superfície é a envoltória inferior de E (a TIN tem uma cota por ponto e não
  representa a reentrância do topo do revestimento). Se E termina dentro da reentrância, a
  linha sobe na vertical no ponto mais externo até o terreno nesse ponto (a superfície
  acaba no terreno, nunca abaixo dele, mesmo com T subindo depois do pé).
- **Cunha da TIN** (decisão do diretor, provisória até o gabarito do 3E): a área oficial é
  a da seção (E com o degrau horizontal). A diferença entre a envoltória e E é exposta por
  lado em `SecaoCalculada::area_cunha_tin` (e a soma em `area_cunha_tin_total`),
  calculada como **corte sob a envoltória − corte sob E (com o ponto do eixo), os dois
  recortados por T** — o que a TIN conta a mais, com T inclinado ou com vértice entre o pé
  e o fim da envoltória (revisão 2, B); nunca negativa além de `tol::AREA`; o
  corredor emite `AvisoCorredor::CunhaNaSuperficie` com estaca, lado e área quando ela
  passa de `tol::AREA`. Casos fechados, com espessura e no talude, θ o ângulo do talude
  com a horizontal e T acima do triângulo: **e²/sen 2θ** (0,25 m² com e = 0,5 a 45°);
  talude vertical: **e·(T − cota do topo do revestimento)** — sem limite, cresce com a
  altura do corte acima do revestimento. Com o pé entre Q e H a cunha inclui a faixa sob T
  além do pé (ex.: 1:1, e = 0,5 até 3, T = 3,3 subindo 0,5/m depois de 5,3: 0,2086 por
  lado).
  O 3C2 desconta a cunha (por lado e estaca) do volume pela TIN para bater com a
  semissoma das áreas. A parte em rocha da cunha sai em `SecaoCalculada::area_cunha_tin_rocha`
  (mesmo cálculo com R = mín(rocha, T), todos os trechos de rocha, como em `areas`); a parte
  em solo é total − rocha (a montagem confere: negativa além de `tol::AREA` é
  `AreaInconsistente`). Sem rocha: 0.
- `SecoesSeCruzam` (com as duas estacas e o lado da primeira; vale o par de menor estaca):
  (a) duas seções quaisquer se tocam em planta (meias seções do eixo à ponta, inclusive
  de lados opostos); (b) duas faixas da TIN não vizinhas (meia faixa entre seções
  vizinhas, por lado) se sobrepõem em planta — pega eixos que voltam perto de si
  (espiral) mesmo sem seções cruzadas; (c) triângulo da ligação invertido (seção seguinte
  atrás da anterior). (a) e (b) usam grade uniforme sobre as caixas envolventes (célula =
  mediana do tamanho das peças, no mínimo 1/64 da maior): custo ~ n·(peças por célula), não
  n² (10 km a cada 1 m: milhões de testes de caixa, não 5e7 pares).

- Testes do canal (`tests/canal_ligacao.rs`): C1 a C8 (volumes da tabela, com faixa de ±0,05 m³),
  D1 (oráculo de campo: seções densas a 0,25 m como verdade, com filtro de parede: C1, C2 e C4 a
  1e-3 m; C6 a 2e-3 m; C7 e C4R a 1e-2 m), D2 (curva, 0,20 a 0,25 m), a regressão do caso 108 da
  revisão, o estresse curto de 30 casos fixos (os que o main calcula), D2 da ligação com duas
  estacas (C7 sem aviso, 25662,910 contra 25662,912), M1 (malha conforme, sem junção em T nem pares a
  menos de `SOLDA_PLANTA`; a junção em T usa grade de 1 m), E1 (40 extras no C1, ordenadas e sem
  repetidas; E1 simétrico, gx = 0), S1 (sem bermas), F2 (falha da busca vira aviso) e E2 (o par de
  500 m que bate no limite nos dois lados: dois avisos, com estaca, outra estaca, lado e texto).
  Unitários de `corredor.rs`: uma busca que não alcança o alvo sai pelo limite e marca incompleta;
  o limite fixa 64 trocas (64 não avisa, 65 avisa). Na CLI (`civil_cli/src/comum.rs`), o texto dos
  avisos de ligação com a estaca no formato do projeto. Mutantes do canal: `ligar_por_lance_lado`
  por `ligar`, assinatura sem vértices, extras só de um lado, `tin_conforme` por
  `Tin::de_triangulos`, linha sem `monotona`, assinatura sem regime, limite de 32 sem aviso, aviso
  nunca emitido, lado do aviso trocado, `calcular` descartando o aviso, limite de 40, texto da CLI
  sem `estaca_texto`.

## O que só quem mexe aqui precisa saber
- `ErroCivil` não carrega posição: `SecaoTipo::aplicar` devolve `ErroCivil`; o lado vem
  em `ErroNaSecao`, e estaca(s) e lado em `ErroNoCorredor`.
- Ensecadeira, barragem e casa de força são seções-tipo novas sobre a mesma trait.

## Pendências
- Gabarito do Civil 3D (área de seção, 0,01 m²): passo 3E.
- 3C2: descontar a cunha da TIN (ver Corredor); conferir com o gabarito no 3E.
- Coordenadas absurdas (ex.: 1e300) perdem precisão na interpolação do terreno; não há
  limite de faixa de coordenadas no perfil.
- Regras (i) e (ii) (ver Linha de escavação) são provisórias: conferir com o gabarito
  no 3E. Terreno de alta frequência resolvido na revisão 4 (F e G).

## Testes
- Terreno plano: trapézio, bermas em solo, bermas em rocha, transição, revestimento (com e
  sem altura alcançada), revestimento em aterro, todos com área à mão no comentário.
- Correções da revisão 1 (`tests/correcoes.rs`, `tests/cunha_e_perfil.rs`): borda sobre T
  no topo e dentro da folga, lado que acaba na borda com revestimento, aterro mais fino que
  o revestimento, altura 0 em aterro, continuidade no canto, encosta, E fora do domínio,
  trechos de rocha sobrepostos, cunha (45°, vertical, encosta), aviso na transição, limite
  de bermas; e um teste por mutante vivo da revisão.
- Uma regra de 2 a 8 por teste; talude vertical em solo, rocha e aterro; fundo zero.
- Propriedade com semente fixa (gerador congruencial): corte − aterro = laço direto sobre
  E e T; sem revestimento, corte = integral por faixas; também com vértices a menos de 1 m.
- Oráculo independente (`tests/oraculo_revestimento.rs`, porte do oráculo da revisão 2):
  corte, aterro e revestimento montados por peças a partir só da face, de T e dos
  parâmetros (sem a E da crate), e a cunha de cada lado = corte sob a linha de superfície
  − corte sob E, pelo recorte do próprio oráculo. 4 × 1500 seções (passos de 0,05 a 15 m,
  bermas, verticais, aterro e corte mistos, com e sem rocha); ~5760 conferidas a 1e-6
  relativo, ~5850 cunhas.
  Mais 1500 seções com terreno de lombadas estreitas (passos de 0,05 a 0,3 m, variação de
  até 0,4 m), que falham sem a correção E (`oraculo_terreno_com_lombadas`). Desde a
  revisão 4 o oráculo segue as regras (i) e (ii) como o `oraculo4.py` do revisor (peças
  partidas na vertical da borda; encontro procurado além dela), e confere a cunha com E
  partida no eixo. Mais 1000 seções de terreno de alta frequência (vértice a cada 0,05 a
  0,3 m, saltos de 0,3 a 1,5 m; `oraculo_terreno_de_alta_frequencia`, ~900 conferidas),
  que falham sem a correção F.
- Correções da revisão 2 (`tests/correcoes2.rs`, e testes de unidade em `corredor.rs`):
  paralela do fundo além do pé recortada por T (queda a −0,05 e −1, fundo revestido, vale
  de T com vértice), cunha com T subindo depois do pé e com T plano, cunhas assimétricas,
  corredor com TIN = áreas + cunha em terreno não plano, T paralelo ao talude dentro da
  folga; e um teste por mutante vivo (altura revestida na cota da berma, Q abaixo das
  bermas, aterro vertical revestido, talude vertical revestido mais alto que o talude,
  canto além do eixo de um lado só, faixas a distância 2, par de menor estaca com vários
  cruzamentos, quadrilátero horário).
- Corredor: eixo reto em terreno plano (volume pela TIN), seções que se cruzam em curva,
  faixas que se sobrepõem em espiral, triângulo nulo descartado, `TaludeNaoFecha` com
  estaca e lado, revestimento (volume da TIN = áreas + cunha, avisos), ligação com número
  de bermas diferente, rocha com outra origem (inclinada), terreno com buraco.
- Correções da revisão 3 (`tests/correcoes3.rs`): as duas provas do achado E (lombada na
  volta H→Q: revestimento 6,6886869; lombada no fundo além da borda: 0,1574286), ramo com
  Q com o canto além da borda e T descendo (mutante N5), canto pouco além da borda, a
  0,04 m (mutante N11), e degrau de E menor que a tolerância em aterro (divergência de
  1,1e-5).
- Correções da revisão 4 (`tests/correcoes4.rs`): F — vale de T sob C1 com altura revestida
  acima da face (revestimento 3,9443297, aterro 0,0057588, corte 7,2950885; E termina no
  encontro além da borda, também o M7), vale entre C1 e a borda no ramo com Q (3,7827747;
  aterro 0,0250342), casos 356372 e 197992 com os números do oráculo 4; M7 com C1 além da
  borda acima de T (E acaba no encontro da paralela do fundo); G — E do lado em corte
  começa em (0; zf − ef) com o outro lado em aterro vertical (0,048 a menos em corte e
  revestimento: 0,6209423 / 0,7714423).

## Ensecadeira (`SecaoTipoEnsecadeira`, `SecaoEnsecadeira`, `CorredorEnsecadeira`)

Seção-tipo de aterro zoneado implementada sobre a mesma trait `SecaoTipo` de `civil_secao`, sem
alterar o comportamento de `SecaoTipoCanal`.

### Tipos e convenção de coordenadas
- `SecaoTipoEnsecadeira` (criada via `nova(ParametrosEnsecadeira)`): nome não vazio, crista
  (`CristaEnsecadeira::CotaFixa(z)` ou `Perfil(nome)`), `largura_crista > 0`,
  `afastamento_crista` (padrão `0.0`), `talude_montante > 0` e `talude_jusante > 0` (H:V),
  `material_casca` não vazio, `zonas` (`0..=8` `ZonaEnsecadeira` ordenadas por prioridade — a 1ª
  ganha onde houver sobreposição; taludes `>= 0`, com `0` = face vertical), `espessura_limpeza >= 0`,
  `trincheira: Option<TrincheiraEnsecadeira>` (`largura_fundo > 0`, `talude > 0`, `afastamento`,
  `material`) e `faixa_busca > 0`.
- Convenção de coordenadas: mesmo sistema do canal — `x < 0` à esquerda (montante), `x > 0` à
  direita (jusante), `z` crescente para cima, no referencial local da origem do terreno.
- `SecaoEnsecadeira`: expõe `vazia()`, `cota_crista()`, `borda_crista_montante()`,
  `borda_crista_jusante()`, `pe_montante()`, `pe_jusante()`, `areas_materiais()`,
  `area_material(nome)`, `area_aterro_total()`, `area_limpeza()`, `area_trincheira()`,
  `avisos()`, `poligonos()`, `poligonos_material(nome)`, `contorno_externo()`,
  `linha_limpeza()`, `linha_base()`, `terreno()` e `rocha()`.
- `CorredorEnsecadeira::calcular(eixo, perfil, terreno, rocha, secao, estacas)`: reaproveita o
  corte transversal de terreno e rocha ao longo do eixo. Suporta crista em cota fixa (não exige
  perfil longitudinal) e crista por perfil. Propaga `ErroNoCorredor` com `estaca` e `lado` e
  acumula `AvisoCorredorEnsecadeira`. Não gera TIN nesta versão.

### Cálculo exato por colunas, limpeza, trincheira e ombreira
- **Limpeza com piso de rocha**: a linha de limpeza é `zl(x) = máx(terreno(x) − e_limp, rocha(x))`
  onde há rocha (sempre limitada ao terreno quando a rocha aflora). A limpeza nunca escava rocha.
- **Pés dos taludes**: o talude de montante desce da borda esquerda da crista até o primeiro
  encontro com `zl(x)` dentro de `faixa_busca`; o de jusante desce da borda direita. Se o terreno
  acaba antes, retorna `ForaDoDominio(PontoForaDaSuperficie)`; se não fecha dentro da faixa, retorna
  `TaludeNaoFecha` com o lado correspondente.
- **Ombreira**: quando não há nenhum ponto na crista acima de `zl(x)` (ou os pés se cruzam), a
  seção é marcada `vazia() == true` com áreas `0.0`, sem polígonos e com
  `AvisoEnsecadeira::SecaoEmOmbreira`.
- **Trincheira de vedação**: exige superfície de rocha (`ErroCivil::TrincheiraSemRocha` quando
  ausente). Se o topo de rocha no centro está na cota da limpeza ou acima dela, a trincheira é
  dispensada com área `0.0` e `AvisoEnsecadeira::RochaAcimaDaLimpeza`. Caso contrário, escava com
  fundo sobre a rocha e paredes inclinadas até `zl(x)`, rebaixando a base efetiva `nb(x)`. O volume
  escavado é preenchido com `trincheira.material`. A trincheira é recortada à pegada
  `[x_pe_m, x_pe_j]`: fora dos pés não há trincheira, e a parede que não encontra `zl` até o
  pé termina numa face vertical no pé. A trincheira é a região ligada ao fundo (paredes até o
  1º encontro com `zl`); rocha ausente sob o fundo é erro mesmo se o fundo cair fora da
  pegada.
- **Integração exata por colunas**: a seção é particionada nos `x` críticos (vértices de terreno,
  rocha, bordas da crista, pés, vértices de zonas, paredes da trincheira e interseções entre
  envelopes). Em cada coluna `[a, b]` todas as fronteiras são lineares por partes: as áreas dos
  trapézios são acumuladas com soma compensada de Neumaier (`SomaCompensada`) e as fatias verticais
  são fundidas em polígonos anti-horários por material para hachura e desenho.

### Testes da ensecadeira
- `crates/civil_secao/tests/ensecadeira.rs`: T1 (homogênea sem limpeza: 235 m²), T2 (núcleo até a
  crista: 80 / 155 m²), T3 (núcleo rebaixado 1 m: 67,5 / 167,5 m²), T4 (limpeza 0,5 m: 255,9375 m²
  casca, 21,375 m² limpeza), T5 (núcleo + limpeza + trincheira: 107,625 / 169,3125 / 21,375 / 21 m²),
  T6 e T7 (prioridade de zonas sobrepostas: núcleo vs. transição), T8 (terreno inclinado sem rocha:
  253,975543 m²), T9 (ombreira vazia com aviso), T10 (erros de validação, `TaludeNaoFecha` por lado,
  `TrincheiraSemRocha`, `RochaAcimaDaLimpeza`, face vertical `a = 0`), ombreira parcial e teste de
  propriedade determinístico (soma das áreas dos polígonos = áreas calculadas = área total da
  seção).
- `crates/civil_volume/tests/ensecadeira.rs`: T11 (prisma reto 100 m: 8 000 m³ núcleo / 15 500 m³
  casca) e T12 (crista inclinada de 10 a 11 m em 100 m: 25 609,500 m³, áreas `6·h + 1,75·h²`).
- Validação por mutação (4 mutantes aplicados e revertidos): inversão de prioridade de zonas (morto
  por T6 e T7), omissão do piso de rocha na limpeza (morto por T10 / teste de rocha rasa), omissão
  da subtração da largura da trincheira ou seu preenchimento (morto por T5) e troca de sinal do
  afastamento da crista/zona (morto por T8 e propriedade).

### Corpo 3D por zona e curvas fechadas (`corpo_ensecadeira`)
- `corpos_por_zona(corredor)` liga as seções de cada material em malhas fechadas (`CorpoZona`,
  `TipoCorpo::Ligado` ou `Bloco`). `corpos_por_zona_limitado(corredor, max_vertices)` faz o mesmo e
  parte cada corpo `Ligado` em segmentos que cabem no limite; `Bloco` nunca é partido.
- Partição (guloso): o segmento `i..=j` cabe se `Σ custo(i..=j) + custo(i) + custo(j) <= max`, com
  `custo` = nº de vértices do polígono do anel. O 2º anel entra sempre. Segmentos vizinhos
  compartilham o anel de fronteira, e cada um fecha com as suas tampas. Com `usize::MAX` o resultado
  é o de `corpos_por_zona`.
- `curvas_fechadas(corredor)` devolve `CurvaFechada` (material, estacas, raio, meia largura) para
  cada intervalo em que o raio do eixo (`distância / giro`, giro normalizado em `(−π, π]`) é menor
  ou igual à maior `|a|` do material nas duas seções. Um item por intervalo e material, sem fusão.
- Testes: `corpo_ensecadeira.rs` (P1 a P4, P6, C1 a C5) e `tests/corpo_ensecadeira.rs` (P2 e P5 no
  corpus real R1, R2 e R4, limite de 200 vértices).
## Cava por contorno
`calcular_cava(patamares, terreno, rocha, parametros) -> Result<CavaCalculada, ErroNaCava>`
gera a superfície TIN da escavação de múltiplos patamares fechados.
- Entradas: `Patamar { nome, contorno, cota, regularizacao }` (`1..=32` patamares, `3..=2000`
  vértices após deduplicar pontos a até `tol::COMPRIMENTO`, área `> tol::AREA`, sem
  auto-interseção -> `Invalida::ContornoSeCruza`) e `ParametrosCava { talude, passo, flecha,
  angulo_leque, faixa_busca }` (padrões `PASSO_PADRAO = 2.0`, `FLECHA_PADRAO = 0.05`, só para os arcos do
  contorno, `ANGULO_LEQUE_PADRAO = 3.0` graus, `faixa_busca = 200.0`). `angulo_leque` tem de ser finito e
  estar em (0, 45] graus; fora disso, `EntradaInvalida` com `Grandeza::Angulo`.
- Geometria: cada contorno é orientado em sentido anti-horário; o fundo na cota
  `zf = cota - regularizacao` é triangulado por corte de orelha (`triangular_contorno`).
- Raios e leques: ao longo de cada aresta são lançados raios normais externos `(dy, -dx) / L` a
  cada `passo`. Nos cantos convexos (`giro > tol::ANGULO`), o leque divide o giro em `k` partes
  (`passos_do_leque`: o maior entre o número pelo ângulo entre raios vizinhos, 3° por padrão
  (`angulo_leque`), e o número pelo passo, em `1..=90`; a flecha não entra no leque), reaproveitando os raios
  de borda. `k` é refeito com o maior alcance dos regulares montados, no máximo
  duas vezes (Parte 1b, D17).
- Montagem e envoltória: onde `zf > terreno(q) + tol::COMPRIMENTO`, o talude não é montado e
  sai `AvisoCava::PatamarAcimaDoTerreno`. Nos demais raios, `montar_lado` + `afastar_degraus` +
  ligação por lance geram os triângulos laterais; todo o conjunto (fundos + taludes) passa por
  `civil_superficie::envoltoria_inferior`.
- Ligação por lance (`ligar_por_lance`, `raios_extras`, `monta_sequencia`, `liga_sequencia`): dois raios
  vizinhos são ligados pelos rótulos de crista e de pé, lance a lance, e não pela fração do comprimento
  total do raio (`corredor::ligar`, que não mudou). Quando os rótulos mudam entre raios vizinhos (um raio
  aflora num talude e o outro passa da berma), entram raios extras entre eles: com prefixo, o raio que
  corta no vértice que aflora (R-) e o raio um degrau de `tol::DEGRAU_TIN` adiante (R+); sem prefixo, raios
  a cada 0,05 m (`VAO_MINIMO_RAIOS`). A bisseção do afloramento para quando o intervalo chega a
  `PRECISAO_AFLORAMENTO` (1e-9 m de planta, abaixo de `tol::SOLDA_PLANTA`) ou após `PASSOS_AFLORAMENTO`
  (60) passos, o que vier antes. Falha de `montar` num extra tira só aquele extra (sem erro). Os extras
  não entram em `raios()` nem nos avisos, e entram na sequência de cristas e pés. No leque, `t` é o ângulo
  em radianos e o vão em metros é Δθ · alcance. No leque, os regulares ficam a no máximo `passo` no maior
  alcance montado, até `MAX_PASSOS_LEQUE` (90) (`passos_do_leque`: o maior entre o número de passos pelo
  ângulo (3° padrão) e pelo passo; `sequencia_do_leque` refaz `k` com o maior alcance montado, no máximo duas vezes, e
  usa esse alcance como escala dos extras; D17). Medido antes disso: vãos de até 7,4 m no fim do raio, com
  o alcance só das bordas. Com um só critério, a troca de rótulo de um vão de 6 a 9 m em terreno ondulado passava sem raio (Parte 1b,
  D13). Não há filtro de vértice escondido. Quando o afloramento cai a menos de `tol::COMPRIMENTO` (em metros)
  do regular que tem o rótulo, o R- toma a origem desse regular (`encosta_no_regular`), e não um raio de
  origem nova a 1e-6 m dele: a aresta de 2,5e-6 a 5e-6 m entre os dois fazia a colagem do terreno final
  acusar sobreposição (Parte 1b, D14). Do lado sem o rótulo o R- não encosta no regular, porque o rótulo sumiria da ligação (medido: afunda
  0,375 m em I1 e sobe 0,5 m em LAGUDO). Em vez disso, fica a `tol::COMPRIMENTO` (0,1 mm) desse regular, do
  lado do rótulo, e a chave continua presente ali (D18): a lasca de 1 µm com o lado sem rótulo fazia a base
  recusar o terreno final. Medido: lasca de 480 casos (z0 de 2,9999993 a 3,0000007, dos dois lados), BASEF
  OK em 480 de 480. Ordem de grandeza (medida, D20; medido com a flecha, antes de 16/12/2026): em cantos côncavos
  (L, LAGUDO) e nos leques de TRI e U, a escavação não afunda contra o oráculo de campo além de 0,01 m e sobe até
  0,011 m com flecha 0,002 (TRI 0,5 0,1 ondulado, 0,0108 m; no leque do canto (24, 0) o valor é a corda do teto de
  90 passos, não a flecha: o leque não chega à flecha 0,002) e até 0,06 m com flecha 0,05 (TRI 0,5 −0,2 ondulado,
  0,058 m). Os números de L e LAGUDO valem para terreno plano
  INCLINADO (rampa gx/gy, sem ondulação), e não para terreno ondulado. Não medido com terreno mais íngreme
  que o talude: o oráculo de campo supõe um só cruzamento do raio com o terreno, e ali não vale. Em terreno
  ondulado, o caso U 0,5 0,1 com flecha 0,05 afundava 0,576 m antes da Parte 1b (D13) e, com o leque a no
  máximo `passo`, afunda 0,0001 m contra o oráculo de campo (medido com `conc.sh`, sobe 0,0453 m). Medido contra o oráculo de campo
  com contorno (L e LAGUDO, terreno plano inclinado, grade de 0,25 m): afunda 0,000 m; sobe 0,0020 m (L) e 0,0023 m (LAGUDO) com
  flecha 0,002, e 0,046 m (L) e 0,056 m (LAGUDO) com flecha 0,05 (medido com a flecha, antes de 16/12/2026). Com o
  ângulo de 16/12/2026 (I4-L e I4-LAGUDO, mesmo oráculo): sobe 0,0017 m (L) e 0,0018 m (LAGUDO) com ângulo 1°, e
  0,0113 m (L) e 0,0106 m (LAGUDO) com ângulo 3° (afunda 6,785e-5 m em L e 3,6e-15 m em LAGUDO com 3°; com 1°,
  6,785e-5 m em L e 4,2e-15 m em LAGUDO, medido em 16/12/2026). Em I8 (rocha 1:1, igual ao solo), a troca de regime sem troca de
  assinatura faz uma dobra
  na berma que sobe até 0,13 m (revisão 1, D4): ainda não tratada. As faixas de 1 mm do afloramento ficam
  conformes porque a malha é refeita por CDT
  (`refazer_malha`). Na varredura de 120 casos (`sonda varre`), 120 de 120 são aceitos pela base, sem
  junção em T nem aresta cruzando. Junções em T ainda podem aparecer em cava
  com canto côncavo em encosta, porque dependem da envoltória. O volume de dois patamares (DUPLO e DUPLO_L,
  em terreno ondulado e plano) é calculado sem `AreaInconsistente` (`civil_volume/tests/cava_ingreme.rs`, D8).
- Arco em cordas (`contorno.rs`, `cordas_da_polilinha(vertices, fechada, flecha)`): cada trecho com
  bulge `b` vira cordas pela flecha (o leque usa ângulo e passo, ver `passos_do_leque`),
  `n = teto(θ / (2 · acos(1 − flecha / R)) − tol::ANGULO)`,
  com `R = c (1 + b²) / (4 |b|)` e `θ = 4 atan |b|`, mínimo 1. Arco com sagita `b·c/2 ≤ flecha` vira uma
  corda. **O arco tem teto próprio de 720 cordas (`MAX_CORDAS_ARCO`), diferente do teto do leque (90,
  `MAX_PASSOS_LEQUE`)**; o teto do arco só barra número absurdo (flecha minúscula em arco grande), e não é
  tolerância. A saída tem vértices e intermediários na ordem, sem ponto repetido em sequência (inclusive
  último = primeiro quando fechada); não reorienta. Trecho reto (sem intermediário) quando
  `|b| ≤ tol::ANGULO` ou a corda é `≤ tol::COMPRIMENTO`. Bulge negativo e `|b| > 1` (mais de meia volta)
  valem: os intermediários ficam do lado da barriga e, com `|b| > 1`, o centro também fica do mesmo lado da barriga. Testes: `tests/contorno.rs` (A1 a A11; T5 com
  bulge −0,5, 2 e −3; T6 com NaN/inf por posição e a variante do erro; T7 com corda mínima com bulge
  enorme, ponto repetido a meia tolerância e aberta com último = primeiro).
- Avisos agregados: `PatamarAcimaDoTerreno`, `RochaAcimaDoTaludeEmSolo` e `FimDaCoberturaDaRocha`
  trazem `{ patamar, raios }` e saem no máximo um por tipo e por patamar (`raios` = quantos raios
  deram aquele aviso), na ordem do primeiro raio de cada tipo.
- Testes: `tests/cava.rs` (C9, C15 a C20) e `tests/cava_avisos.rs` (agregação e texto dos avisos).

### Cristas e pés por lance

`CavaCalculada::linhas_de_lance()` devolve as linhas de crista (topo) e de pé (base) de cada lance de
talude, como `LinhaDeLance { patamar, tipo, material, ordinal, fechada, pontos }` (coordenada local da
origem do terreno; `fechada = true` = anel inteiro, último ponto = primeiro). Só calcula; o `TRS_CAVA` desenha
as linhas (`trsul_civil_plugin.md`, seção da cava).
- **Rótulos de um raio:** para cada vértice interno `k` da linha do raio, `a` e `b` são os trechos antes
  e depois (`dh` em planta, `dz`; plano se `dz ≤ tol::COMPRIMENTO`, senão H:V = `dh / dz`). Crista se `a` é
  inclinado e (`b` é plano ou `hv_b > hv_a + tol::HV`); pé se `b` é inclinado e (`a` é plano ou
  `hv_a > hv_b + tol::HV`). Material pelo H:V do lance: rocha só se estiver mais perto do talude de rocha;
  empate é solo. `ordinal` conta 1, 2, 3… por (tipo, material), do fundo para fora. O primeiro e o último
  vértice nunca são rótulo.
- **Ligação:** os raios são percorridos na ordem do contorno (aresta, canto, aresta…). Um rótulo presente
  em dois raios seguidos continua a mesma corrida. Não liga em canto côncavo (`giro < −tol::ANGULO`, que
  deixa um marcador de quebra) nem em raio com linha vazia (patamar acima do terreno). No anel, a corrida do
  fim junta-se à do começo; com quebra côncava no fecho, as duas ficam como anel para o recorte.
- **Recorte pela envoltória:** cada corrida é amostrada a cada 0,10 m em planta (vértices incluídos). Entre
  duas amostras de visibilidade diferente, a fronteira é achada por bisseção até as pontas ficarem a 1 mm,
  e a ponta do pedaço é o ponto visível. Um ponto é visível se a escavação está em `z − 0,001` ou acima e,
  em cada lado inclinado do rótulo, a 1 cm para fora (trecho `b`) ou para dentro (trecho `a`) a envoltória
  segue o talude (folga de 25%). O pedaço visível leva a ponta inicial, os vértices originais do meio e a
  ponta final. Pedaço com menos de 0,01 m em planta sai antes da junção.
- **Junção no canto côncavo:** o pedaço que termina no canto (o último da corrida que chega a ele) e o que
  começa nele (o primeiro da corrida que sai, do mesmo rótulo) se juntam no ponto de encontro `X`. Procura-se,
  da ponta do primeiro para trás e da do segundo para frente, até 1,0 m, o primeiro par de trechos que se
  cruza; `X` é o cruzamento, com a cota interpolada no trecho do primeiro. Corta-se o primeiro em `X` e o
  segundo em `X`, e une-se. Sem cruzamento, prolonga-se o último trecho do primeiro e o primeiro do segundo
  como retas; une-se em `X` só se ele fica a até 0,10 m de cada ponta, não fica atrás da cauda, fica no
  máximo no primeiro trecho da cabeça, e os trechos novos (da ponta até `X`) têm a cota da envoltória
  `≥ z − 0,001` na ponta, no meio e em `X` (opção A da r5: sem o teste lateral pelo H:V, que na quina
  côncava reprovava o trecho que vai até a quina). Senão, a junção cai na por proximidade. Se é o mesmo pedaço nos dois lados (anel
  inteiro com o canto no meio), o anel fecha em `X`, que vira o começo e o fim.
- **Junção por proximidade:** pedaços do mesmo rótulo cujas pontas distam até 0,03 m em planta se juntam,
  com um ponto só (o da ponta do pedaço que vem antes). No anel, pontas a até 0,03 m fecham a polilinha
  (`fechada = true`, último ponto = primeiro).
- **Ordem de saída:** patamar, crista antes de pé, rocha antes de solo, ordinal. Dentro de um rótulo, os
  pedaços saem na ordem de criação das corridas, que segue o contorno (a corrida que começa no fim do contorno
  e absorve a do começo fica na posição dela); dentro de cada corrida, do começo para o fim.
- **Limites conhecidos:** (a) uma faixa visível de menos de 0,10 m, entre duas amostras invisíveis, não é
  achada pela amostragem; (b) um cruzamento a mais de 1,0 m da ponta não é usado: os pedaços ficam separados
  e a junção cai na por proximidade; (c) côncavos seguidos em que a corrida do meio não tem pedaço visível
  (engolida pelo offset, ou com janela visível menor que 0,10 m) deixam a crista ou o pé partidos, com
  cruzamento próprio e sobreposição. Ocorre em contorno digitalizado com vértices a 0,2–0,4 m e ruído de
  1–3 cm, com bermas, e em canto côncavo arredondado com raio pouco acima do da berma. Recomenda-se contorno
  limpo, sem vértices a menos de cerca de 1 m. Entalhe côncavo raso (vértice a 0,5 m da aresta, giro de
  5,7°) fecha em anel (teste `l4c_entalhe_raso_um_anel_por_rotulo`).
- Testes: `tests/cava_lances.rs` (L1 a L7, L4b, L4c, T2 a T5) e os unitários `testes_lances` em `src/cava.rs`
  (L8, empate, janela, cruzamento, bisseção, junção, anel, pedaço de 1 cm). Ligação por lance: `tests/cava_ingreme.rs`
  (I4 sem afundar em I1, I2, L e LAGUDO; I6 raios e avisos; I7 linhas; D1 em L) e os unitários de
  `src/cava.rs`; volumes em `civil_volume/tests/cava_ingreme.rs` (I1 a I3, I8, I9 com rocha 1:4, D8 dois
  patamares e B07 raio vazio). Base real: `trsul_civil_plugin/src/cava_testes_ingreme.rs`.

## Barragem de aterro (`SecaoTipoBarragemAterro`, `CorredorBarragemAterro`)

- Cálculo por colunas herdado da ensecadeira (integrador exato com soma compensada). Com só os
  recursos da ensecadeira (T1, sem tapete, polilinha, proteção ou bermas), a seção coincide com
  `SecaoTipoEnsecadeira` (teste `regressao_t1_identica_a_ensecadeira`).
- Ordem de preenchimento de cada coluna: proteção superficial primeiro (do topo do talude para
  baixo, ocupando `teto_resto` até `teto`); depois, de baixo para cima, tapete drenante (acima da
  linha de limpeza), zonas por medidas, zonas por polilinha e casca, cada um só até `teto_resto`
  (a proteção ganha de todas as zonas e do tapete).
- Zona por polilinha: a polilinha é a LINHA DE TOPO da zona (a zona vai da base ocupada até ela).
  Os x devem ser todos não decrescentes ou todos não crescentes, na ordem digitada (se não crescentes,
  a lista é invertida). Trecho vertical (mesmo x em dois pontos seguidos) só no primeiro e no último
  par, como na chaminé `[(1,5; 0), (1,5; 9,5), (3; 9,5), (3; 0)]`. Polilinha fechada não é aceita
  nesta versão (erro `ForaDaFaixa(Comprimento)`).
- Bermas: no máximo 6 por lado (`MAX_BERMAS_POR_LADO`, erro `LimiteExcedido`); duas no mesmo lado na
  mesma cota são recusadas (`TrechosSobrepostos`). Berma na cota da crista ou acima é ignorada nesta
  seção e gera o aviso `BermaNaCristaOuAcima`; a geometria não muda.
- Proteção de talude: espessura perpendicular à face (`espessura`), linha interna com juntas em quina
  (interseção das linhas deslocadas de segmentos vizinhos), cortes verticais na crista e na cota
  mínima. A proteção ganha das zonas e do tapete; no máximo 1 por lado (`LimiteExcedido`).
- Testes: `tests/barragem_aterro.rs` (A1 a A8, A10, a3c, a4f, a4g, a8b e B1 a B8) e
  `civil_volume/tests/barragem_aterro.rs` (A9).

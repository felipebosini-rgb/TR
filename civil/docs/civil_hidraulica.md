# civil_hidraulica

Escoamento em canal e perda de carga por trecho, incluindo o circuito de adução (decisão Q9).
Depende só de `civil_base`. Convenção: m, m², m³/s, s; `y` é a profundidade a partir do fundo.

## O que tem
- `SecaoMolhada` (trait: `area`, `perimetro`, `largura_superficial`, `altura_maxima`, mais
  `raio_hidraulico` e `profundidade_hidraulica` com implementação padrão) e as formas
  `Trapezoidal` (taludes por lado; largura 0 é triangular), `Retangular` e `CircularPlena`.
- `Canal<S>`: Manning (vazão dada a profundidade e profundidade normal dada a vazão),
  `profundidade_critica` (também como função livre sobre a seção), `froude`, `velocidade`,
  `energia_especifica` e `estado(q)` (`EstadoDoCanal` com folga e `Regime`).
- `tabela_do_canal`: uma `LinhaDaTabela` por trecho (rampa do perfil), cada trecho falha sozinho.
- `PerdaDeCarga` (trait) e seus tipos: `TrechoDeConduto` (`Formula::Manning` ou
  `Formula::DarcyWeisbach`), `TrechoDeCanalUniforme` (perda = S·L) e `PerdaLocalizada` (K·V²/2g).
- `Circuito`: elementos encadeados (`Elemento::{Conduto, Canal, Localizada}`); devolve a perda por
  elemento, a total, a queda líquida e os avisos.
- Constantes padrão em `civil_base::constantes`: gravidade 9,80665 m/s² e viscosidade cinemática
  da água 1e-6 m²/s (a viscosidade é entrada opcional: `Formula::darcy_com_viscosidade`).

## O que só quem mexe aqui precisa saber
- Não depende de `civil_secao`. O plugin adapta a seção do canal para `SecaoMolhada`. A trait
  tem implementação para `&S` e `Box<S>`, então o canal aceita a seção por valor, por referência
  ou em caixa (`Box<dyn SecaoMolhada>`, que é o que o `Circuito` usa).
- `y` só tem sentido em `[0, altura_maxima]`; o solver nunca chama a seção fora disso. Em
  `tabela_do_canal` a seção vai só até a primeira berma, e vazão que passa disso vira `ForaDoAlcance`.
- No MVP o nível d'água é a profundidade normal (decisão Q8). Remanso é fase 2.
- A vazão de projeto é digitada pelo usuário (decisão Q11). Aqui não há hidrologia nem risco.
- Profundidade normal e crítica são bisseção em `[0, altura_maxima]`, com parada quando a
  largura do intervalo cai a `tol::RELATIVA_HIDRAULICA` vezes a altura máxima (o erro em `y` é
  absoluto, não relativo a `y`) e limite de `MAX_ITERACOES` = 200 (`NaoConvergiu`). Vazão que não cabe
  até a altura máxima devolve `AcimaDaCapacidade`. Os dois solvers recusam seção com
  `altura_maxima` não finita (`NaoFinito(Comprimento)`) ou não positiva (`NaoPositivo(Comprimento)`).
- Vazão positiva dentro de `tol::VAZAO` de zero (`tol::nulo_vazao`) é tratada como nula:
  `NaoPositivo(Vazao)` em canal, tabela, conduto, perda localizada e circuito.
- Declividade nula (`tol::nulo_declividade`) ou negativa recusa a criação do canal
  (`NaoPositivo(Declividade)`): sem remanso não há profundidade normal em declive nulo ou adverso.
- A bisseção exige vazão crescente com `y`. Vale para trapezoidal e retangular. Circular
  parcialmente cheia e poligonal ficam fora: a vazão não cresce sempre com `y` e a bisseção
  acharia raiz errada. `CircularPlena` é só conduto cheio e não implementa `SecaoMolhada`.
- Froude usa a profundidade hidráulica A/T. Regime crítico quando `|Fr - 1| <= FAIXA_CRITICA` (0,01).
- Estaca de fim no trecho da tabela: igual ao início (comprimento nulo) dá
  `Degenerada(SegmentoNulo)`; anterior ao início dá `ForaDaFaixa(Estaca)`; NaN dá `NaoFinito(Estaca)`.
- Conduto: Manning cheio `hf = n²V²L/R^(4/3)`; Darcy-Weisbach `hf = f(L/D)V²/2g`, com `f = 64/Re`
  se Re < 2000 e Swamee-Jain a partir de 2000. Entre 2000 e 4000 usa Swamee-Jain e devolve
  `Aviso::Transicao`. Swamee-Jain erra contra Colebrook até ~3% para Re ≤ 1e4 e
  ε/D ≥ 1e-3; abaixo de ~1,3% no resto do domínio. `TrechoDeConduto::novo` recusa Darcy com
  ε/D acima de `RUGOSIDADE_RELATIVA_MAXIMA` = 0,05 (limite do diagrama de Moody; exatamente 0,05
  é aceito): `ForaDaFaixa(Rugosidade)`.
- Queda líquida negativa no circuito não é erro: `Ok` com `Aviso::QuedaLiquidaNegativa`. Erro em
  qualquer elemento devolve o erro, sem resultado parcial. Queda bruta negativa é recusada.
- Coeficientes (n de Manning, K, rugosidade) são entrada. A crate não traz tabela de valores.
- Estruturas de desvio além do canal (galeria, adufas, túnel, descarga de fundo, da
  decisão Q10) entram como novas formas e novos tipos de elemento.

## Testes
- Livro: Chow (1959), exemplo 6-2, trapezoidal b = 20 ft, z = 2, n = 0,025, S = 0,0016,
  Q = 400 cfs, y ≈ 3,36 ft, convertido para SI (com 1,49 de Chow dá 3,356 ft; com 1,486 exato,
  3,361 ft; os dois cabem em ±0,005 ft).
- Soluções fechadas: retangular muito larga, triangular (normal e crítica), retangular
  (crítica, Froude 1 e energia mínima 1,5·yc), Hagen-Poiseuille no conduto laminar, coeficiente
  clássico 10,29 de Manning em conduto cheio, Swamee-Jain contra Colebrook resolvido no teste;
  retangular com yc literal (b = 4 m, Q = 12 m³/s, yc = 0,971793 m).
- Degenerados: vazão zero, negativa e NaN; declividade zero e negativa; largura nula com talude zero;
  n zero; diâmetro zero; K negativo; acima da capacidade; trecho da tabela fora do alcance sem
  derrubar os outros.
- Circuito de um e de vários elementos; soma das perdas igual ao total; queda líquida negativa.

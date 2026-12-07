# civil_hidraulica

Escoamento em canal e perda de carga por trecho, incluindo o circuito de adução (decisão Q9).

## O que tem
- `SecaoMolhada` (trait) e as formas trapezoidal, retangular e circular.
- Manning: vazão dada a profundidade e profundidade normal dada a vazão.
- Profundidade crítica e número de Froude.
- `Trecho`: perda distribuída (Manning em canal; conduto forçado por fórmula escolhida).
- `PerdaLocalizada`: coeficiente K vezes a carga cinética.
- `Circuito`: trechos e perdas localizadas encadeados; devolve a perda por trecho e a total.

## O que só quem mexe aqui precisa saber
- Não depende de `civil_secao`. O plugin adapta a seção do canal para `SecaoMolhada`.
- No MVP o nível d'água é a profundidade normal (decisão Q8). Remanso é fase 2.
- A vazão de projeto é digitada pelo usuário (decisão Q11). Aqui não há hidrologia nem risco.
- Profundidade normal é busca por bisseção com parada em `tol::VAZAO`; declividade
  nula ou negativa devolve erro de "sem profundidade normal", não um número enorme.
- Coeficientes (n de Manning, K) são entrada. A crate não traz tabela de valores.
- Estruturas de desvio além do canal (galeria, adufas, túnel, descarga de fundo, da
  decisão Q10) entram como novas formas e novos tipos de trecho.

## Testes
- Canal retangular largo e trapezoidal com resposta de livro.
- Vazão zero, declividade zero, seção de largura nula.
- Circuito de um trecho e de vários; soma das perdas igual à total.

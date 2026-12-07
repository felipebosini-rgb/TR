# civil_base

Fundação das crates de cálculo. Só `std`. Todas as outras dependem dela; ela não depende de nenhuma.

## Módulos
- `tol`: as constantes da seção 4 do ARCHITECTURE.md e uma função de comparação por
  grandeza (`igual_comprimento`, `nulo_area`, `igual_angulo`...). É o único lugar do
  projeto com número de tolerância.
- `unidades`: tipos finos `Metros`, `M2`, `M3`, `M3s` só onde a troca de grandeza é um
  risco real (assinaturas públicas de volume e hidráulica). Dentro das contas, `f64`.
- `ponto`: `Ponto2`, `Ponto3`, `Vetor2`, `Vetor3`, `Retangulo`, com `From<[f64; 3]>`.
- `origem`: `Origem` (ponto de referência) com `para_local` e `para_global`.
- `estaca`: `Estaca(f64)` em metros, formatação `E 12+7,350` e leitura do mesmo texto.
- `talude`: `Talude { h_por_v, tipo, material }`.
- `erro`: `ErroCivil` (enum) usado por todas as crates.

## Regras desta crate
- Formatar estaca usa vírgula decimal e intervalo de 20 m por padrão; o intervalo é
  parâmetro, não constante.
- Estaca negativa (antes do início do eixo) é escrita em sinal e magnitude: -7,35 m vira
  `E -0+7,350`. Decisão do Felipe em 07/12/2026, a confirmar com o Civil 3D.
- Talude vertical (`h_por_v = 0`) é aceito; negativo, NaN e infinito são erro.
- `Origem` é escolhida uma vez por cálculo (por exemplo, o canto inferior do limite da
  superfície) e passada adiante. Nunca recalcular a origem no meio de uma conta.
- `ErroCivil` distingue geometria degenerada, fora do domínio (ponto fora da
  superfície, estaca fora do eixo), não convergência e entrada inválida. Sem `String`
  solta como erro.
- Mudar um valor em `tol` exige rodar a suíte inteira e os testes de gabarito.

## Testes
- Ida e volta local/global em coordenada 7.500.000 m sem perder 1e-6 m.
- Estaca: formatar e ler de volta; estaca negativa; intervalo diferente de 20 m.
- Comparações no limite da tolerância (logo abaixo e logo acima).

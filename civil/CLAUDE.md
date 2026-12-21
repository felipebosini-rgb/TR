# TRSul CAD — extensão civil

Versão de 21/12/2026 para a pasta `civil/` do repositório. Só regras do projeto.
Papéis, aprovação e contrato de tarefa seguem a FABLE v1.2 e não são repetidos aqui.

## Escopo
- O CAD base já existe em Rust. Aqui só se desenvolve a extensão civil (Civil 3D
  adaptado a PCHs e UHEs). Não alterar a base sem aprovação explícita do Felipe.
- Responder em português. Funções com nomes de usina (ensecadeira, barragem, casa de
  força, canal de desvio); atalhos iguais aos do Civil 3D.

## Quem programa
- Toda programação é feita pelo Haiku em esforço alto, a partir do briefing fixo do
  processo (esforço médio só para tela sem conta numérica crítica). Revisão pelo Opus
  em esforço alto.
- Não trocar de modelo. Quando a parte não fecha, vale a escada de rodadas do processo
  (3ª rodada: briefing consolidado; 5ª: dividir a parte; 8ª: parar e perguntar ao Felipe).

## O que ler
- `ARCHITECTURE.md` e o `docs/<crate>.md` da crate em que a tarefa mexe.
- Só os arquivos listados no contrato de tarefa. Não varrer o repositório.

## Regras Rust
- Cálculo em `f64`. Crates de cálculo não dependem de janela, GPU ou UI.
- Tolerâncias só pelo módulo de tolerâncias (por grandeza). Proibido número mágico
  de tolerância e comparação de float com `==`.
- Geometria degenerada (comprimento zero, pontos coincidentes, colineares, superfície
  vazia) retorna `Result`/`Option`; nunca entra em pânico.
- IDs e tipos de entidade: usar os da base, conforme `ARCHITECTURE.md`.
- `unsafe` só com aprovação.

Cobrado por máquina, não por revisão (o revisor não gasta tempo com isto):
- Os lints do `[workspace.lints]` do `Cargo.toml` (a lista fica lá, não aqui).
- CI falha se uma crate de cálculo depender de crate de janela, GPU ou UI.

## Testes
- Toda função de cálculo tem teste de caso normal e de caso degenerado.
- Volumes, perfis e seções têm teste contra o gabarito do Civil 3D, com a tolerância
  definida no `ARCHITECTURE.md`.
- Correção de defeito começa por um teste que falha sem a correção e passa com ela,
  quando praticável. Defeito que só aparece no CAD pede roteiro com `OCS_BIN`.
- Mudou o comportamento de uma crate: atualizar na mesma tarefa o `docs/<crate>.md` e,
  se a fronteira ou uma decisão mudou, o `ARCHITECTURE.md` ou o `decisoes.md`.
- Rodar por crate, com `CIVIL_JOBS=2`:
  `cargo clippy -p <crate> --all-targets -j "$CIVIL_JOBS" -- -D warnings` e
  `cargo test -p <crate> -j "$CIVIL_JOBS"`. Suíte inteira só no fim da tarefa ou no CI.
- Verificação completa: `cd civil && CIVIL_JOBS=2 ./ci.sh`.
- O `ci.sh` pula partes sem `OCS_BIN` ou sem IfcOpenShell e mesmo assim imprime
  "CI civil: OK". Parte pulada não conta como aprovada: dizer no relatório o que não rodou.

## O que o revisor olha
- Fronteira com a base respeitada.
- Casos de borda geométricos e tolerância correta para a grandeza.
- Unidades e convenções (estaca, sentido de talude) coerentes.
- Resultado confere com o gabarito.

# TRSul CAD — extensão civil

Rascunho de 07/12/2026 para a pasta `civil/` do repositório. Só regras do projeto.
Papéis, aprovação e contrato de tarefa seguem a FABLE (skill `fable-coding`) e não são repetidos aqui.

## Escopo
- O CAD base já existe em Rust. Aqui só se desenvolve a extensão civil (Civil 3D
  adaptado a PCHs e UHEs). Não alterar a base sem aprovação explícita do Felipe.
- Responder em português. Funções com nomes de usina (ensecadeira, barragem, casa de
  força, canal de desvio); atalhos iguais aos do Civil 3D.

## Quem programa
- O Fable escreve o plano com o Felipe. O Opus em esforço alto revisa todo plano, antes de ele
  ir ao Felipe, e todo código.
- Depois do ok, outro Opus em esforço alto lê o código e escreve o contrato do Haiku,
  consultando um Fable sempre que necessário (pergunta fechada, sem mudar o plano;
  regra que não está escrita vai ao Felipe). O
  contrato segue a seção "Contrato para o Haiku" da skill `fable-coding` e sai sem decisão
  em aberto. O revisor nunca é quem escreveu o contrato.
- Toda programação é feita pelo Haiku em esforço alto, a partir do contrato fechado (esforço
  médio só para tela sem conta numérica crítica). Testes e documentação também são do Haiku
  em esforço alto.
- Nunca trocar o programador de modelo. Rodadas de correção da mesma tarefa: na 3ª, o Opus
  consulta o Fable e escreve um contrato novo; na 5ª, divide a tarefa, sem zerar a contagem; na 8ª, parar e
  perguntar ao Felipe.

## O que ler
- `ARCHITECTURE.md` (curto) e o `docs/<crate>.md` da crate em que a tarefa mexe.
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
- `clippy::unwrap_used`, `expect_used`, `panic`, `float_cmp` e `indexing_slicing`
  como `deny` fora de testes, em `[workspace.lints]`.
- CI falha se uma crate de cálculo depender de crate de janela, GPU ou UI.

## Testes
- Toda função de cálculo tem teste de caso normal e de caso degenerado.
- Volumes, perfis e seções têm teste contra o gabarito do Civil 3D, com a tolerância
  definida no `ARCHITECTURE.md`.
- Rodar por crate: `cargo clippy -p <crate> --all-targets -j 3 -- -D warnings` e
  `cargo test -p <crate> -j 3`. Suíte inteira só no fim da tarefa ou no CI.
- Verificação completa: `cd civil && ./ci.sh` (o clippy roda com `--all-targets` e `-j 3`).
- O `ci.sh` usa o `cargo nextest` (0.9.151) quando instalado; cada teste roda em processo próprio, então arquivo temporário de teste leva `std::process::id()` no nome.

## O que o revisor olha
- Fronteira com a base respeitada.
- Casos de borda geométricos e tolerância correta para a grandeza.
- Unidades e convenções (estaca, sentido de talude) coerentes.
- Resultado confere com o gabarito.

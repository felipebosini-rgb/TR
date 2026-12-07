# trsul_civil_plugin

A única crate que conhece a base. `cdylib` com `ocs_plugin_api` (feature `host`).

## O que tem
- `manifest`: id `br.trsul.civil`, app XDATA `TRSUL_CIVIL`, prefixo `TRS_`, e o
  `plugin.toml` com os mesmos valores.
- `comandos/`: um arquivo por comando (`TRS_CANALDESVIO` primeiro).
- `faixa`: aba "Usina" com os grupos Desvio, Volumes, Hidráulica, Pranchas.
- `desenho/leitura`: do `Document` para os tipos do motor (superfície e eixo nativos
  do Civil 3D, polilinhas, XDATA e XRecords da extensão).
- `desenho/escrita`: do resultado do motor para entidades, XDATA e XRecords.
- `paineis`: tabelas de volume e de perda de carga.

## O que só quem mexe aqui precisa saber
- O `Document` que a `HostApi` entrega é cópia local. Só valem `add_entity`,
  `update_entity`, `remove_entity`, `write_record` e os XRecords
  (`crates/ocs_plugin_api/src/host.rs:1774-1804`).
- Uma mensagem de IPC leva no máximo 64 MiB. TIN grande é lida por página
  (`query_entities`) ou pelo leitor de memória compartilhada, nunca clonando o
  documento a cada comando.
- Chamada do plugin tem prazo (30 s por padrão). Cálculo longo roda fora da chamada e
  grava depois, dentro de `begin_undo_group`.
- O estado em memória do plugin some quando a base reinicia o processo (troca de
  idioma, por exemplo). Tudo o que importa está no DWG.
- Objetos nativos do Civil 3D são opacos para edição pelo plugin. Para criar um, usar
  `run_command` com o comando da base.
- Esquema do XDATA e dos XRecords fica documentado em `PLUGIN.md`, com número de versão.
- Nunca gravar no DWG original do Civil 3D. O trabalho fica em DWG TRSul próprio; se
  o original for aberto na base, é para ler. Motivo: não está provado que a base regrava
  os objetos `AECC_*` sem perda.
- Nenhuma conta aqui. Se apareceu uma fórmula, ela pertence a uma crate de cálculo.
- A base é fixada por revisão no `Cargo.toml`. Atualizar é tarefa própria, com teste.

## Testes
- Conversões de leitura e escrita com documentos montados em memória.
- Os comandos são exercitados pela automação da base (`--serve`), em tarefa de CI
  separada, porque precisam do binário da base.

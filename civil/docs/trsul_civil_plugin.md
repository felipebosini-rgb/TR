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
  `update_entity`, `remove_entity` e `write_record` (XDATA); os XRecords são
  `create_xrecord`, `read_xrecord` e `update_xrecord`
  (`crates/ocs_plugin_api/src/host.rs:1786-1818` e `2072-2122`).
- Uma mensagem de IPC leva no máximo 64 MiB. TIN grande é lida por página
  (`query_entities`) ou pelo leitor de memória compartilhada, nunca clonando o
  documento a cada comando.
- Chamada do plugin tem prazo (30 s por padrão). Cálculo longo roda fora da chamada e
  grava depois, dentro de `begin_undo_group`.
- O estado em memória do plugin some quando a base reinicia o processo (troca de
  idioma, por exemplo). Tudo o que importa está no DWG.
- Objetos nativos do Civil 3D são opacos para edição pelo plugin. Para criar um, usar
  `run_command` com o comando da base.
- Esquema do XDATA e dos XRecords fica nesta página, seção Esquema (a partir do 4A).
- Nunca gravar no DWG original do Civil 3D. O trabalho fica em DWG TRSul próprio; se
  o original for aberto na base, é para ler. Motivo: não está provado que a base regrava
  os objetos `AECC_*` sem perda.
- Nenhuma conta aqui. Se apareceu uma fórmula, ela pertence a uma crate de cálculo.
- A base é fixada por revisão no `Cargo.toml`. Atualizar é tarefa própria, com teste.

## Carregar e testar (passo 4.0)
- Carga embarcada: a base lê `OCS_BUNDLED_PLUGINS_DIR=<pasta>`, com
  `<pasta>/br.trsul.civil/plugin.toml` e a biblioteca `libtrsul_civil_plugin.so` ao
  lado. Assim o plugin carrega sem pedir consentimento.
- `scripts/plugin_carga.py` monta essa pasta numa temporária, sobe `<bin> --serve`,
  roda `TRS_VERSAO` e confere o `history`. O `ci.sh` o chama se a variável `OCS_BIN`
  estiver definida, com o executável da base:
  `OCS_BIN=/caminho/OpenCADStudio ./ci.sh`. Sem ela, a carga é pulada e o CI avisa.
- `Cargo.lock`: os pacotes externos comuns à raiz do repositório têm de ter a mesma
  versão e a mesma fonte. `python3 -I scripts/regras.py lock` confere e mostra o
  `cargo update -p ... --precise ...` que resolve cada divergência.
- Feature `sondas`: comandos `TRS_SONDA_*` descartáveis, fora do produto. Só compilam
  com `--features sondas`; o `ci.sh` os passa pelo clippy com essa feature.

## Prazos e janelas (respostas do passo 4.0)
- Janela: usar comando interativo (`modal_dialog` / `on_dialog_response`); pode ficar
  aberta o tempo que for. `on_dialog_response`, `modal_dialog` e ações de diálogo têm
  teto de 10 s: só guardar os valores e devolver `CommandStep::Dispatch` para um comando
  `TRS_` que faz o trabalho.
- `host.show_dialog` dentro de `dispatch` não serve: devolve `Cancelled` na hora e o
  envio se perde.
- `run_command` (ex.: `LANDXMLIMPORT <caminho>`) funciona no `dispatch` e via `Dispatch`;
  exige `SCRIPTCOMMANDS = 1` (padrão).
- Diálogo: `Number` é cortado no `max` e texto inválido volta como o padrão, sem erro:
  validar no plugin. `Fields` aninha campos e devolve um mapa. `Table` não é editável pela
  automação `--serve`.
- Prazo: 30 s de silêncio por chamada; cada pedido à base renova; teto de 300 s. Estourou,
  a base mata o plugin e não o reinicia: os `TRS_` viram "Unknown command" até fechar e abrir
  o CAD (o Gerenciador de plugins continua mostrando o plugin como carregado e não oferece
  "Reiniciar").
- **Regra do plugin**: comando que pode passar de 20 s roda a conta num fio separado e
  "pulsa" `set_status_text("br.trsul.civil.progresso", ...)` a cada 3 s, mostrando o
  progresso; limpa o slot no fim. Conta que possa passar de 300 s tem de ser dividida.
  Prova: sonda `TRS_SONDA_DEMORA_PULSO` (45 s, plugin vivo) contra `TRS_SONDA_DEMORA`
  (35 s sem pulso, plugin morto).

## Testes
- Conversões de leitura e escrita com documentos montados em memória.
- Os comandos são exercitados pela automação da base (`--serve`), em tarefa de CI
  separada, porque precisam do binário da base.

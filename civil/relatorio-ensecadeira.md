# Relatório de Implementação — Ensecadeira (`civil/ensecadeira`)

## 1. Resumo do que foi feito em cada parte

### Parte A — Seção transversal da ensecadeira (`civil_base`, `civil_secao`)
- Adicionada a variante `ErroCivil::TrincheiraSemRocha` em `crates/civil_base/src/erro.rs`.
- Implementada `SecaoTipoEnsecadeira` (sobre a trait `SecaoTipo`) e tipos associados (`ParametrosEnsecadeira`, `CristaEnsecadeira`, `ZonaEnsecadeira`, `TrincheiraEnsecadeira`, `SecaoEnsecadeira`, `AreaMaterialEnsecadeira`, `PoligonosMaterial`, `AvisoEnsecadeira`) em `crates/civil_secao/src/ensecadeira.rs`, mantendo `std`-only e sem alterar `SecaoTipoCanal`.
- Cálculo geométrico exato por partição em colunas nos pontos críticos `x`, usando soma compensada de Neumaier (`crates/civil_secao/src/soma.rs`) e fusão de fatias verticais em polígonos anti-horários por material.
- Implementação de limpeza com piso de rocha (`zl = máx(terreno − e_limp, rocha)`), busca de pés dentro de `faixa_busca`, tratamento de ombreira (`vazia() == true` com `AvisoEnsecadeira::SecaoEmOmbreira`), trincheira de vedação (com recusa quando sem rocha e dispensa com `AvisoEnsecadeira::RochaAcimaDaLimpeza` quando a rocha está acima da limpeza) e faces verticais (`talude = 0`) nas zonas.
- Ajuste de tolerâncias internas para constantes de `civil_base::tol` (conformidade com `regras.py literais`).
- Testes T1–T10, casos de borda, teste de propriedade determinístico e validação por 4 mutantes em `crates/civil_secao/tests/ensecadeira.rs`.

### Parte B — Corredor, volumes por material, CSV e CLI (`civil_secao`, `civil_volume`, `civil_cli`)
- Implementado `CorredorEnsecadeira` (`crates/civil_secao/src/corredor_ensecadeira.rs`), suportando `CristaEnsecadeira::CotaFixa` (sem exigir perfil longitudinal) e `CristaEnsecadeira::Perfil`, propagando `ErroNoCorredor` com `estaca` e `lado`, e acumulando avisos por estaca (sem geração de TIN nesta versão).
- Implementado o cálculo de volumes por material por semissoma (`SemissomaPorEstaca::calcular_ensecadeira`, `EntradaVolumeEnsecadeira`, `RelatorioVolumeEnsecadeira`) em `crates/civil_volume/src/ensecadeira.rs` com `SomaCompensada`.
- Estendido o formato de `projeto.txt` em `crates/civil_cli/src/projeto.rs` de forma 100% retrocompatível com blocos `ensecadeira.<id>.*` (suportando múltiplas ensecadeiras nomeadas).
- Adicionado o subcomando `trsul-civil ensecadeira <projeto.txt> [nome]` e as APIs `corredor_ensecadeira_do_projeto`, `ensecadeira_do_projeto` e `csv_da_ensecadeira` em `crates/civil_cli/src/cmd_ensecadeira.rs`.
- Testes T11 e T12 em `crates/civil_volume/tests/ensecadeira.rs` e testes de integração CLI/corredor em `crates/civil_cli/tests/ensecadeira.rs`.

### Parte C — `TRS_ENSECADEIRA`: janela, projeto DWG e planta (`trsul_civil_plugin`)
- Implementada a geometria pura da planta em `crates/trsul_civil_plugin/src/desenho_ensecadeira.rs` na camada `TRS-ENSECADEIRA` (bordas da crista, pés de montante/jusante, traços e rótulos de estaca, com quebra limpa de polilinhas em ombreiras).
- Implementados `TRS_ENSECADEIRA` (janela `modal_dialog` com campos de texto e tabela `Table` de 0 a 8 zonas, pré-preenchida a partir do XRecord `PROJETO`) e `TRS_ENSECADEIRA_EXECUTAR` (validação, gravação no XRecord preservando canal e demais ensecadeiras, recusa em DWG `AECC_*` sem projeto TRSul, cálculo em fio separado com `com_pulso`, limpeza seletiva por XDATA `TRSUL_CIVIL` `[classe, 1, nome]` e desenho em grupo único de desfazer `TRSul: ensecadeira`) em `crates/trsul_civil_plugin/src/ensecadeira.rs`.
- Registrado o comando em `comandos.rs` e o botão `Ensecadeira` na aba `Usina` (`faixa.rs`).

### Parte D — `TRS_ENSECADEIRASECOES` e `TRS_ENSECADEIRAVOLUMES` (`trsul_civil_plugin`, `civil_secao`)
- Expostos `SecaoEnsecadeira::terreno()` e `SecaoEnsecadeira::rocha()` em `civil_secao`.
- Estendido `desenho_ensecadeira.rs` com `pecas_das_secoes` (grade 1:1 na camada `TRS-ENSECADEIRA-SECOES`, limite `MAX_SECOES = 2000`, terreno, rocha, limpeza, trincheira, contorno externo, hachuras das zonas via `poligonos()`, eixo, quadro, grade, título e quadro de textos com estaca e áreas em m² com 3 casas).
- Implementados `TRS_ENSECADEIRASECOES` e `TRS_ENSECADEIRASECOES_EXECUTAR` em `crates/trsul_civil_plugin/src/ensecadeira_secoes.rs`: execução direta com 1 ensecadeira ou diálogo `Choice` com mais de uma, cálculo em fio separado com `com_pulso`, grupo único de desfazer (`TRSul: seções da ensecadeira`), hachura recusada virando aviso e isolamento XDATA por classe `ENSECADEIRA_SECAO_*` + nome da ensecadeira.
- Implementados `TRS_ENSECADEIRAVOLUMES`, `TRS_ENSECADEIRAVOLUMES_EXECUTAR` e `TRS_ENSECADEIRAVOLUMES_CSV` em `crates/trsul_civil_plugin/src/ensecadeira_volumes.rs`: somente leitura (sem desfazer, sem `set_dirty`, sem recusa AECC), painel lateral dedicado `br.trsul.civil.volumes_ensecadeira` (600 px, tabelas travadas com `Enabled(false)`, corte em 500 estacas com linha `TOTAL`) e exportação `<desenho>-ensecadeira-<slug>-volumes.csv` com BOM UTF-8 ao lado do DWG.
- Registrados todos os comandos em `comandos.rs` e os botões `Seções Ensec.` e `Vol. Ensec.` em `faixa.rs`.

### Etapa Final — Documentação, CI e commit local
- Atualizados `civil/docs/civil_secao.md` e `civil/docs/trsul_civil_plugin.md`.
- Executado `CIVIL_JOBS=2 ./ci.sh` completo e gravado este relatório em `civil/relatorio-ensecadeira.md`.

---

## 2. Resultado do `CIVIL_JOBS=2 ./ci.sh`

Executado em `/working_dir/c_f76ee0c17f14fc95/TR/civil` com `rustc 1.100.1 (20ddd0171 2026-11-25)` e base `5b40868`:

- Guarda de isolamento de diretório (`git diff` / `ls-files` fora de `civil/`): **OK**
- `cargo fmt --check` (todos os 9 membros): **OK**
- `cargo clippy --workspace --all-targets --locked -j 2 -- -D warnings`: **OK** (0 warnings)
- `cargo test --workspace --locked -j 2`: **896 testes aprovados, 0 falhas**
  - `civil_alinhamento`: 50
  - `civil_base`: 93 (90 unit + 3 integração)
  - `civil_cli`: 149 (7 unit + 142 integração, incluindo 5 de ensecadeira)
  - `civil_hidraulica`: 74 (63 unit + 11 integração)
  - `civil_landxml`: 80 (5 unit + 75 integração)
  - `civil_secao`: 138 (20 unit + 118 integração, incluindo 13 de ensecadeira)
  - `civil_superficie`: 70 (6 unit + 64 integração)
  - `civil_volume`: 31 (12 unit + 19 integração, incluindo 3 de ensecadeira)
  - `trsul_civil_plugin`: 211 (unitários com `FakeHost`)
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked -j 2`: **OK** (0 warnings)
- `python3 -I scripts/regras.py autoteste`: **OK (110 casos)**
- `python3 -I scripts/regras.py isolamento`: **OK (9 membros)**
- `python3 -I scripts/regras.py literais`: **OK (61 arquivos conferidos)**
- `python3 -I scripts/regras.py lock`: **OK (137 pacotes externos conferidos)**
- `cargo clippy -p trsul_civil_plugin --features sondas --all-targets --locked -j 2 -- -D warnings`: **OK** (0 warnings)
- Carga no CAD (`--serve`): `plugin: carga no CAD pulada (defina OCS_BIN com o executável da base)`
- Resultado final: **`CI civil: OK`**

---

## 3. Tabela de conferência T1 a T12 (medido vs. esperado)

| Teste | Cenário | Grandeza | Esperado | Medido | Tolerância | Status |
|---|---|---|---:|---:|---:|---|
| **T1** | Homogênea sem limpeza (h=10, L=6, m=2/1,5) | Casca (`enrocamento`) | 235,000000 m² | 235,000000 m² | 1e-6 | OK |
| **T1** | Homogênea sem limpeza | Pé montante / jusante | −23,0 / +18,0 m | −23,0 / +18,0 m | 1e-6 | OK |
| **T2** | Núcleo até a crista (L_n=3, a=0,5/0,5) | Núcleo / Casca | 80,000000 / 155,000000 m² | 80,000000 / 155,000000 m² | 1e-6 | OK |
| **T3** | Núcleo rebaixado 1 m | Núcleo / Casca | 67,500000 / 167,500000 m² | 67,500000 / 167,500000 m² | 1e-6 | OK |
| **T4** | Homogênea com limpeza (e=0,5 m) | Casca / Limpeza | 255,937500 / 21,375000 m² | 255,937500 / 21,375000 m² | 1e-6 | OK |
| **T4** | Homogênea com limpeza | Pé montante / jusante | −24,0 / +18,75 m | −24,0 / +18,75 m | 1e-6 | OK |
| **T5** | Núcleo + limpeza + trincheira (L_t=4, t=1, rocha −3,5) | Núcleo / Casca | 107,625000 / 169,312500 m² | 107,625000 / 169,312500 m² | 1e-6 | OK |
| **T5** | Núcleo + limpeza + trincheira | Limpeza / Trincheira | 21,375000 / 21,000000 m² | 21,375000 / 21,000000 m² | 1e-6 | OK |
| **T6** | Prioridade: núcleo antes da transição | Núcleo / Transição / Casca | 80,0 / 40,0 / 115,0 m² | 80,0 / 40,0 / 115,0 m² | 1e-6 | OK |
| **T7** | Prioridade: transição antes do núcleo | Transição / Núcleo / Casca | 120,0 / 0,0 / 115,0 m² | 120,0 / 0,0 / 115,0 m² | 1e-6 | OK |
| **T8** | Terreno inclinado 10% sem rocha | Casca (`enrocamento`) | 253,975543 m² | 253,975543 m² | 1e-5 | OK |
| **T8** | Terreno inclinado 10% sem rocha | Pé montante / jusante | −28,75 / +15,652174 m | −28,75 / +15,652174 m | 1e-6 | OK |
| **T9** | Ombreira (terreno z=12 > crista z=10) | `vazia`, áreas e aviso | `true`, 0,0 m², `SecaoEmOmbreira` | `true`, 0,0 m², `SecaoEmOmbreira` | 1e-6 | OK |
| **T10** | Validações, erros, rocha rasa e face vertical | Face vertical (a=0/0 e 0/0,5), `TaludeNaoFecha` (lado), `TrincheiraSemRocha`, `RochaAcimaDaLimpeza` | 30,0 / 205,0 m²; 55,0 m²; erros e avisos exatos | 30,0 / 205,0 m²; 55,0 m²; erros e avisos exatos | 1e-6 | OK |
| **T11** | Semissoma prisma reto 100 m (seção T2) | Núcleo / Casca / Total | 8 000,000 / 15 500,000 / 23 500,000 m³ | 8 000,000 / 15 500,000 / 23 500,000 m³ | 1e-6 | OK |
| **T12** | Semissoma perfil inclinado z=10→11 em 100 m | Enrocamento (áreas `6h+1,75h²`) | 25 609,500 m³ | 25 609,500 m³ | 1e-6 | OK |

---

## 4. Teste de propriedade e validação por mutantes

- **Teste de propriedade determinístico** (`propriedade_terreno_aleatorio_deterministico` em `crates/civil_secao/tests/ensecadeira.rs`): gera terrenos e rochas aleatórios com semente fixa (LCG), varia zonas, limpeza e trincheira e verifica que (i) a soma das áreas orientadas dos polígonos de cada material coincide com `area_material`, (ii) todas as áreas são não negativas, (iii) a soma dos materiais de aterro coincide com `area_aterro_total`, e (iv) a conservação geométrica total entre contorno externo e base efetiva se mantém dentro de `1e-6 m²`.
- **4 mutantes aplicados e revertidos na Parte A** (todos mortos pela suíte):
  1. **Inversão de prioridade entre zonas sobrepostas** (`zonas.iter().rev()`): derrubado por `t6_nucleo_antes_da_transicao` e `t7_transicao_antes_do_nucleo`.
  2. **Omissão do piso de rocha na limpeza** (`zl = z_terreno - e_limp` sem limitar por `rocha`): derrubado por `t10_erros_avisos_face_vertical_e_rocha_rasa` e `propriedade_terreno_aleatorio_deterministico`.
  3. **Omissão do rebaixo da trincheira na base efetiva / preenchimento**: derrubado por `t5_nucleo_limpeza_e_trincheira`.
  4. **Inversão do sinal do afastamento / talude na busca dos pés**: derrubado por `t1_homogenea_sem_limpeza`, `t8_terreno_inclinado_sem_rocha` e `propriedade_terreno_aleatorio_deterministico`.

---

## 5. Decisões de design e observações

1. **Integração exata por colunas em vez de recorte booleano genérico**: particionar a seção nos `x` críticos reduz cada coluna a trapézios exatos com fronteiras lineares por partes, eliminando erros de discretização e garantindo que a área dos polígonos de desenho bata exatamente com a área analítica de cada material.
2. **Isolamento de XDATA por `(classe, nome)`**: tanto `TRS_ENSECADEIRA` (`ENSECADEIRA_*`) quanto `TRS_ENSECADEIRASECOES` (`ENSECADEIRA_SECAO_*`) gravam o nome da ensecadeira na 3ª posição do XDATA `TRSUL_CIVIL`, permitindo múltiplas ensecadeiras no mesmo DWG com redesenho totalmente independente entre si e em relação ao canal.
3. **Sufixo normalizado para CSV**: `TRS_ENSECADEIRAVOLUMES_CSV` usa `slug_do_nome` (`<desenho>-ensecadeira-<slug>-volumes.csv`, com BOM UTF-8) para evitar caracteres inválidos em caminhos de arquivo quando o nome da ensecadeira contém espaços ou acentos.
4. **Ambiente sem `OCS_BIN`**: o executável da base Open CAD Studio (`OCS_BIN`) não está instalado na VM; por isso, os roteiros de integração `--serve` no CAD foram pulados pelo `ci.sh`, conforme previsto no próprio script, e toda a lógica dos comandos, diálogos, painéis, XDATA, desfazer e escrita de CSV foi coberta pelos 211 testes unitários com `FakeHost` em `trsul_civil_plugin`.

# civil_cli

Programa de linha de comando `trsul-civil` (passos 3C1 e 3C2). Crate de aplicação: pode depender de todas
as crates de cálculo (`roxmltree` e `memchr` só por transitiva, via `civil_landxml`), nunca de
`ocs_*`. `src/lib.rs` tem toda a lógica (sem `print_*`, testável); `src/main.rs` só lê os argumentos,
chama `civil_cli::executar`, escreve a saída e devolve o código de saída (usa `write_all`, para não
entrar em pânico com pipe fechado) e é o único arquivo com `#![allow(clippy::print_stdout,
clippy::print_stderr)]`.

## Comandos
```
trsul-civil sumario ARQUIVO.xml
trsul-civil volumes PROJETO.txt
trsul-civil superficies PROJETO.txt
trsul-civil hidraulica PROJETO.txt
trsul-civil exportar PROJETO.txt
trsul-civil ficha PROJETO.txt
trsul-civil comparar A.xml SUPERFICIE_A B.xml SUPERFICIE_B [--passo P] [--volume-referencia V]
trsul-civil cava ARQUIVO.cava [--saida-csv CSV] [--saida-xml XML] [--terreno-final XML] [--passo-conferencia 2.0]
trsul-civil ferros ARQUIVO.ifc [--perda 10] [--saida CSV] [--xlsx XLSX]
trsul-civil ajuda          (também -h e --help)
```
- `exportar` e `ficha` (etapa 4F): ver a seção "Exportar e ficha" abaixo.
- Resultado (CSV, ou LandXML no `exportar`) na saída padrão; avisos e erros na de erro, em português, uma linha cada,
  prefixados `aviso:` e `erro:`.
- Código de saída: **0** ok; **1** erro nos dados (mensagem com arquivo, linha, estaca e lado quando
  houver); **2** uso errado (comando desconhecido, número de argumentos errado).
- CSV: separador `;`, vírgula decimal, sem separador de milhar, cabeçalho na primeira linha. 3 casas
  para cota, comprimento, área e volume; 4 para velocidade, Froude e `n`; 6 para declividade.
  Nunca sai NaN nem infinito: valor não finito vira célula vazia, e erro de trecho vai na coluna
  `erro`. Textos de célula não levam `;` (vira vírgula) nem quebra de linha. Zero negativo vira `0,000`.
- Números em mensagens (metros, ângulos, áreas) também levam vírgula decimal. Estaca que a notação
  `E n+d` não escreve (acima de 1e12 m) aparece em metros, como `10000000000000,000 m`.
- Estaca formatada: `E 12+7,350`, com o **comprimento da estaca** (`estacas.comprimento`, padrão 20 m),
  que não depende do intervalo de cálculo (`estacas.intervalo`): calcular a cada 10 m não faz
  `E 2+0,000` valer 20 m (vale 40 m).
- O LandXML precisa estar em UTF-8 (o leitor lê o arquivo como texto UTF-8).

## Exportar e ficha (etapa 4F)
- `trsul-civil exportar PROJETO.txt` escreve na saída padrão o LandXML 1.2 do canal, para voltar ao
  Civil 3D: duas superfícies, o terreno final (`<nome do eixo> - TRSul terreno final`, o terreno com
  a escavação colada, como o Paste Surface do Civil 3D; ver `docs/civil_superficie.md`, seção
  "Colagem") e a superfície de escavação do corredor (`<nome do eixo> - TRSul escavação`); depois o
  eixo em planta (`<nome do eixo> - TRSul`) e o perfil (`<nome do perfil> - TRSul`). Se a escavação
  não acompanha o terreno na borda, o aviso `terreno final: ... pontos de borda ajustados à cota da
  escavação` diz quantos pontos. Junções em T da colagem (ver `docs/civil_superficie.md`) saem em
  dois avisos: `terreno final: ... junções em T resolvidas` (pontos inseridos em arestas) e, se sobrar
  alguma, `terreno final: ... junções em T não resolvidas` (o LANDXMLIMPORT do TRSul pode recusar a
  superfície). Não grava arquivo: para salvar, redirecione a
  saída (`trsul-civil exportar P.txt > canal.xml`). O nome do projeto é só o do arquivo, e a data e
  a hora são as do relógio, em UTC.
- `trsul-civil ficha PROJETO.txt` escreve a ficha da seção-tipo em CSV (`parametro;lado;valor;unidade`),
  com os valores resolvidos (padrões incluídos), um bloco por lado e o revestimento se houver. Não
  calcula nada.
- O formato do LandXML está em `docs/civil_landxml.md` (seção "Escrita").
- Os testes com os gabaritos do C2 (`TRSUL_GABARITO_C2` e `TRSUL_GABARITO_C2_PROJETO`, em `civil_cli`)
  precisam de um projeto cujo `landxml` seja o caminho absoluto do mesmo arquivo de `TRSUL_GABARITO_C2`.
  O `projeto.txt` do gabarito aponta para `C2-copia.xml`, que não existe; por isso o teste confere o
  caminho e falha se ele não bater.

## `projeto.txt`
Linhas `chave = valor`; linha vazia é ignorada. **`#` só é comentário quando é o primeiro caractere
não branco da linha** (a linha inteira é comentário); no meio de uma linha o `#` faz parte do valor
(`revestimento.material = concreto #2 (fck 25)` passa inteiro). Por isso comentário no fim da linha
de uma chave não existe: depois de um número ele deixa lixo e dá erro de número com a linha; depois
de um nome vira parte do nome. **Chave desconhecida, repetida, linha sem `=`, valor vazio ou número
inválido: erro com o número da linha.**
Números aceitam vírgula ou ponto decimal (`1,5` ou `1.5`); `1.000,5`, NaN e infinito são recusados.
**O ponto é sempre decimal**: um número com ponto seguido de exatamente 3 dígitos e parte inteira de
1 a 3 dígitos sem zero à esquerda (`1.000`, `12.500`), que parece separador de milhar, é lido como 1
e 12,5 e sai um aviso (`aviso: linha N: ...`) dizendo isso e o que escrever para dizer mil. O aviso
sai também quando o comando falha depois da leitura (por exemplo `secao.faixa_busca = 1.000` e o
corredor recusa a seção): os avisos da leitura vêm antes da linha `erro:`, que é a última.
Caminhos relativos são relativos à pasta do `projeto.txt`. Exemplo comentado, que roda sobre o
LandXML sintético dos testes: `exemplos/projeto-exemplo.txt`.

| Chave | Obrigatória | Padrão e observações |
|---|---|---|
| `fonte` | não | `landxml` (padrão) ou `desenho` (outro valor dá erro com o número da linha); com `fonte = desenho`, `landxml` é opcional e o binário `trsul-civil` recusa com `"este projeto lê do desenho; rode no CAD"` |
| `landxml` | se `fonte = landxml` | caminho do LandXML (se vier com `fonte = desenho`, sai o aviso `"landxml ignorado porque fonte = desenho"`) |
| `superficie.terreno` | sim | nome da superfície (veja `sumario`) |
| `superficie.rocha` | não | sem ela, todo o corte é solo e sai um aviso |
| `eixo` | não | nome do alinhamento; se omitido, vale o único do arquivo (senão erro listando os nomes); nome repetido no arquivo é erro; alinhamento com defeito pulado na leitura, quando escolhido, dá o erro dele com o nome |
| `perfil` | não | nome do `ProfAlign`; mesma regra; nome repetido no alinhamento escolhido (entre perfis lidos e ignorados) é erro; perfil com defeito pulado, quando escolhido, dá o erro dele com o nome |
| `estacas.intervalo` | não | m; padrão 20; de quanto em quanto se calcula uma seção (frequência do cálculo) |
| `estacas.comprimento` | não | m; padrão 20; comprimento da estaca, usado SÓ para ler (`estacas.inicio`, `estacas.fim`) e escrever (CSV, avisos, erros) estacas no formato `E n+d`; independente de `estacas.intervalo`; só vale o que `Estaca::formatar`/`Estaca::ler` aceitam (de 1 mm a 1e12 m), senão erro com a linha |
| `estacas.inicio`, `estacas.fim` | não | em metros ou no formato de estaca de `Estaca::ler` (`E 12+10,000`, com o `estacas.comprimento`); início e fim entram como estacas também |
| `secao.largura_fundo` | sim | m |
| `secao.faixa_busca` | não | m; padrão `FAIXA_PADRAO` (200) |
| `secao.X` | ver abaixo | valor para os dois lados |
| `secao.esquerdo.X`, `secao.direito.X` | não | sobrescrevem só aquele lado |
| `revestimento.espessura_fundo`, `.espessura_taludes`, `.altura` | juntas | m; se qualquer chave `revestimento.*` existe, as três são obrigatórias |
| `revestimento.material` | não | texto; padrão `revestimento` |
| `hidraulica.vazao` | no `hidraulica` | m³/s |
| `canal.n` | no `hidraulica` | n de Manning |
| `canal.sentido` | não | `crescente` (padrão: a água corre para as estacas maiores) ou `decrescente` |
| `aducao.vazao` | se há qualquer `aducao.*` | m³/s; vazão do circuito de adução (por exemplo a turbinada). O circuito usa só ela, nunca `hidraulica.vazao` (a do canal de desvio). Falta dá erro com a chave |
| `aducao.queda_bruta` | se há qualquer `aducao.*` | m |
| `aducao.1`, `aducao.2`, ... | não | elementos do circuito, contíguos e em ordem |

`X` por lado (talude = H por V, `1,5` = 1,5H:1V): `talude_rocha`, `berma_rocha_altura`,
`berma_rocha_largura`, `largura_transicao`, `talude_solo`, `berma_solo_altura`,
`berma_solo_largura`, `talude_aterro`. Decisões sobre o que é obrigatório (o plano era omisso):
`talude_solo` e `talude_aterro` são obrigatórios; `talude_rocha` só se há `superficie.rocha` (sem
rocha, vale o de solo, que não é usado); as bermas e a transição são opcionais (zero ou ausente
desliga); altura e largura de berma vêm juntas (uma só, positiva, é erro dizendo a que falta).

`aducao.N` = `tipo; campo=valor; ...` (campo desconhecido, repetido ou faltando é erro com a linha;
`rotulo` é opcional e, sem ele, o rótulo é `aducao.N`):
- `conduto; rotulo=..; comprimento=..; diametro=..; formula=manning; n=..` ou
  `formula=darcy; rugosidade=..` (m; o campo da outra fórmula é recusado);
- `localizada; rotulo=..; k=..; area=..`;
- `canal; rotulo=..; comprimento=..; largura_fundo=..; talude_esquerdo=..; talude_direito=..;
  altura_maxima=..; n=..; declividade=..`.
`aducao.N` fora de ordem (começar em 2, pular um número, o 3 antes do 2) é erro na linha do
elemento errado; `aducao.0` e `aducao.01` não são elementos.

## `volumes`
Lê o LandXML; escolhe terreno, rocha, eixo e perfil por nome (nome que não existe é erro listando
os que existem); monta as estacas com `civil_alinhamento::estacas_de_calculo` recortadas por
`estacas.inicio` e `estacas.fim` (início e fim entram também; início ou fim fora do trecho comum do
eixo e do perfil, ou fim ≤ início, é erro); calcula o `Corredor`, `EntradaVolume::do_corredor` e a
semissoma de `civil_volume`. No máximo `MAX_ESTACAS` = 100 000 estacas (acima, erro pedindo
intervalo maior).

Leitura tolerante: a CLI usa `ler_tolerante`. Alinhamento ou perfil com defeito que não foi
escolhido é pulado e vira aviso: `aviso: alinhamento «N» ignorado: {erro}` ou
`aviso: perfil «P» do alinhamento «A» ignorado: {erro}`. Se o eixo ou o perfil escolhido foi
pulado, o erro diz «foi ignorado na leitura», com o nome e o motivo. Eixo e perfil que só se
encostam num ponto (sobreposição de comprimento zero) dão erro com a estaca. Avisos de perfil
(quando o eixo e o perfil têm trechos diferentes): `atenção: perfil «P» começa na estaca X, depois
do início do eixo (estaca Y)` ou `atenção: perfil «P» termina na estaca X, antes do fim do eixo
(estaca Y)`, com o trecho sem cálculo; perfil que começa antes do eixo calcula só do trecho comum
e avisa. Os avisos de `atenção` não aparecem no lado que o usuário recortou com `estacas.inicio`
ou `estacas.fim`. Se a estaca do perfil e a do eixo saem com o mesmo texto (diferença abaixo da
casa decimal exibida), não há aviso.

CSV: uma linha por estaca — `estaca;estaca_m;` cinco áreas (`area_corte_total_m2`,
`area_corte_solo_m2`, `area_corte_rocha_m2`, `area_aterro_m2`, `area_revestimento_m2`), cinco
parciais (`parcial_*_m3`), cinco acumulados (`acumulado_*_m3`) e `material_revestimento` — e a linha
final `TOTAL`: áreas vazias, parciais e acumulados iguais aos totais, e o nome do material do
revestimento na última coluna. Avisos (todos com a estaca quando há uma): do projeto (sem rocha),
do eixo (quebra de direção), das superfícies (faces descartadas), das seções (por exemplo "margem
sem contenção", "rocha acima do talude em solo"; o aviso "sem Rocha" por seção é suprimido quando
o projeto não tem rocha, porque já saiu uma vez), do corredor (cunha da TIN, por estaca e lado) e do
volume.

## `superficies`
Volume entre superfícies (passo 3C2): integra a diferença entre a TIN do terreno (e da rocha) e a
superfície de escavação do corredor, e desconta a cunha da TIN. Só totais, por decisão do Felipe em
08/12/2026: não há linha por estaca. O cálculo é o mesmo do `volumes` (mesmas estacas, mesma
semissoma, mesmos avisos), e as TINs são as que o corredor usou (`superficie.terreno` e, se houver,
`superficie.rocha`), chamando `civil_volume::entre_superficies`.

CSV: cabeçalho exato `grandeza;semissoma_m3;tin_bruto_m3;cunha_m3;tin_descontado_m3;diferenca_pct`
e cinco linhas, nesta ordem:

| grandeza | semissoma | tin_bruto | cunha | tin_descontado | diferenca_pct |
|---|---|---|---|---|---|
| `corte_total` | semissoma.corte_total | bruto.corte_total | cunha.corte_total | descontado.corte_total | dif[0] |
| `corte_solo` | semissoma.corte_solo | bruto.corte_solo | cunha.corte_solo | descontado.corte_solo | dif[1] |
| `corte_rocha` | semissoma.corte_rocha | bruto.corte_rocha | cunha.corte_rocha | descontado.corte_rocha | dif[2] |
| `aterro` | semissoma.aterro | bruto.aterro | vazio | descontado.aterro | dif[3] |
| `revestimento` | semissoma.revestimento | vazio | vazio | vazio | vazio |

- `tin_bruto` é a integral entre o terreno (e a rocha) e a escavação, sem descontar a cunha;
  `cunha` é o volume da cunha (semissoma das áreas de cunha entre estacas vizinhas, por material);
  `tin_descontado` é bruto menos cunha, e no aterro é igual ao bruto.
- `diferenca_pct` = (descontado − semissoma) / semissoma × 100, na ordem corte total, solo, rocha e
  aterro. Vazio quando a semissoma é nula.
- Valores com `fixo`: 3 casas, vírgula decimal. Nunca sai NaN; célula sem valor fica vazia.
- Revestimento só na semissoma: as TINs não o calculam, então a coluna `revestimento` tem só o
  volume da semissoma.
- Avisos do comando (com `aviso:` na saída de erro, em português e vírgula decimal):
  - `superfície de escavação fora do terreno em X m² (sem volume ali)`: parte da escavação cai fora
    do terreno;
  - `escavação sem rocha embaixo em X m² (corte em solo ali)`;
  - `{grandeza}: entre superfícies (descontado) difere da semissoma em X%`, quando a diferença passa
    de `tol::RELATIVA_METODOS` (0,5%); a grandeza é `corte total`, `corte em solo`, `corte em rocha`
    ou `aterro`. Com semissoma nula sai `{grandeza}: semissoma nula e volume entre superfícies não
    nulo`;
  - `revestimento só na semissoma: o método entre superfícies não o calcula`, quando o revestimento
    da semissoma passa de `tol::VOLUME`.
  - O aviso "sem superfície de rocha" não sai aqui de novo: o cálculo do corredor já o deu.
- Erro do volume entre superfícies (por exemplo `AreaInconsistente`, com sobreposição de triângulos
  da TIN) sai como `volume entre superfícies: ...`, código 1.

## `hidraulica`
Tabela do canal e, se o projeto tem `aducao.*`, o circuito.
- **Trechos = rampas entre PIVs consecutivos** do perfil, recortadas ao intervalo de estacas. As
  **curvas verticais são ignoradas** (a rampa vale de PIV a PIV; as seções do corredor, porém, usam
  a cota real do perfil). Declividade = −rampa no sentido crescente e +rampa no decrescente
  (positiva quando o fundo desce a jusante); trecho de fundo plano ou adverso falha com o erro da
  `civil_hidraulica` (`declividade deve ser positivo`). As linhas saem sempre em ordem crescente de
  estaca, com estaca inicial < final, qualquer que seja o sentido.
- **Seção hidráulica do trecho** (trapezoidal, até a primeira quebra da face), tirada da **face
  acabada** das seções do corredor com estaca dentro do trecho (pontas incluídas): por lado, o
  primeiro segmento da face a partir da borda do fundo dá o talude (|Δx|/Δy) e a altura até a
  primeira quebra (berma, transição, troca de talude ou fim no terreno; segmentos seguintes de
  mesmo talude contam como o mesmo). Por trecho: talude de cada lado = o **menor** H/V entre as
  seções (o mais íngreme tem menos área); altura máxima = a menor das alturas dos dois lados em
  todas as seções; largura de fundo = `secao.largura_fundo`. Se o talude varia mais que
  `tol::DECLIVIDADE` (ou a altura mais que `tol::COMPRIMENTO`) dentro do trecho, sai um aviso.
- **Margem sem contenção:** lado cuja face não sobe a partir da borda (aterro, ou lado que acaba na
  borda) tem altura 0: o trecho falha sozinho (`erro` = "nível acima da primeira berma ... (margem
  sem contenção)", que é o `ForaDoAlcance` da `civil_hidraulica`) e sai um aviso com a estaca e o
  lado. Os outros trechos seguem. Quando a primeira quebra da face (berma ou transição) cai no
  próprio fundo (a face sobe no máximo `tol::COMPRIMENTO` e quebra), o trecho também falha com
  `ForaDoAlcance`, mas a mensagem e o aviso dizem "a primeira quebra da face está no fundo, sem
  altura acima dele", e não "margem sem contenção". Quando a menor altura adotada do trecho é menor que 1 mm (a primeira berma, transição ou troca
  de talude está logo acima do fundo, por exemplo o topo da rocha 0,4 mm acima dele), sai um aviso
  que diz isso, com a estaca e o lado, porque o CSV (3 casas) escreveria `0,000` e o trecho falharia com
  «nível acima da primeira berma» sem explicação. Trecho com erro **não** muda o código de saída (continua 0), por
  ser resultado da tabela; fica na coluna `erro` e num aviso.
- CSV do canal: `estaca_inicial;estaca_final;comprimento_m;declividade_m_m;n;largura_fundo_m;
  talude_esquerdo_hv;talude_direito_hv;altura_maxima_m;profundidade_normal_m;
  profundidade_critica_m;velocidade_ms;froude;regime;folga_m;perda_m;erro` (regime:
  `subcritico`, `critico` ou `supercritico`; perda = declividade × comprimento).
- Circuito (vazão `aducao.vazao`): linha em branco e CSV `rotulo;tipo;perda_m;aviso` (tipo: `conduto`, `canal`,
  `localizada`) com as linhas `TOTAL` e `QUEDA_LIQUIDA`; queda líquida negativa leva o aviso na
  linha e em stderr. Erro num elemento (`aducao.N «rótulo» (linha L): ...`) dá código 1, mas a
  tabela do canal já calculada sai na saída padrão.
- Viscosidade do Darcy-Weisbach: a padrão da água (`civil_base::constantes`); não há chave para ela.

## `ferros`
Lê um arquivo IFC (STEP) com entidades `IFCREINFORCINGBAR` e propriedades `ISOCD3766` e
emite o CSV da lista de ferros (`POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.`) seguido do `RESUMO` por
aço (`CA-50` e `CA-60`) e bitola. `--perda` define a perda percentual (padrão `10`);
`--saida` grava o CSV também no arquivo informado; `--xlsx` grava a planilha `.xlsx` (aba `Lista de ferros`,
posições à esquerda e resumo à direita, valores sem arredondar) no caminho informado.

## `sumario`
CSV de superfícies (`superficie;pontos;faces;faces_invisiveis`) e, depois de uma linha em branco,
de alinhamentos (`alinhamento;elementos;perfis_projeto;perfis_superficie;nao_suportados`; listas de
nomes separadas por ` | `).

## `comparar`
Compara duas superfícies TIN de arquivos LandXML (lidas pelo leitor tolerante):
`trsul-civil comparar <a.xml> <superfície A> <b.xml> <superfície B> [--passo 1] [--volume-referencia V]`

- Calcula a área em planta comum (`A ∩ B`) e os volumes em que B está acima de A e abaixo de A usando
  `civil_superficie::integrar` (sem fórmula nova).
- Amostra a diferença de cota `B − A` numa grade regular de `--passo` metros (padrão `1` m) sobre a
  área comum: máxima, mínima, média, média quadrática (`diferenca_rms`) e o ponto `(N, E)` da maior
  diferença em módulo.
- Se `--volume-referencia V` for informado, acrescenta `volume_referencia`, `diferenca_volume_pct`
  (`(acima + abaixo) / V × 100`) e `veredito`: `dentro` quando `<= 0,1%` (tolerância D5) e `fora` caso
  contrário.
- CSV (`grandeza;valor;unidade`, vírgula decimal, 3 casas métricas): `area_comum`,
  `volume_b_acima_a`, `volume_b_abaixo_a`, `diferenca_maxima`, `diferenca_minima`,
  `diferenca_media`, `diferenca_rms`, `ponto_maior_diferenca_norte`, `ponto_maior_diferenca_leste`,
  `pontos_grade` e, com `--volume-referencia`, `volume_referencia`, `diferenca_volume_pct` e
  `veredito`.
- Erros claros (código 1): superfície não encontrada (lista as existentes no arquivo), superfícies sem
  sobreposição em planta, `--passo <= 0` ou não finito, `--volume-referencia <= 0` ou não finito.
- Teto da grade: a grade tem no máximo 4.000.000 de pontos (`MAX_PONTOS_GRADE`) sobre a caixa comum
  das duas superfícies. Com o passo padrão de 1 m, isso dá cerca de 2 km × 2 km; acima disso o comando
  para com "grade muito fina … aumente `--passo`". Os volumes e a área comum não dependem do passo
  (são exatos); só as estatísticas da grade (máxima, mínima, média, rms e o ponto) dependem dele.
- Exemplo de uso:
  ```
  trsul-civil comparar C2-canal.xml "Eixo - TRSul terreno final" C2-paste.xml "TOPOGRAFIA_PASTE" --passo 1 --volume-referencia 200000
  ```

## Uso como biblioteca

A lib (`civil_cli`) expõe as três funções de cálculo que recebem um `Projeto` já lido, sem arquivo:
`volumes_do_projeto`, `superficies_do_projeto` e `hidraulica_do_projeto`, todas com a assinatura
`(&Projeto) -> Result<Corpo, ErroCli>`. O plugin `trsul_civil_plugin` valida o `projeto.txt` com
`Projeto::ler`; as três funções ficam prontas para o cálculo dentro do CAD. A saída é idêntica à do
binário com o mesmo projeto.

Para cálculo a partir de uma [`Entrada`] já montada (ex.: objetos nativos lidos no CAD pelo plugin), a lib expõe `pub struct Entrada`, `entrada_do_landxml(&Projeto) -> Result<Entrada, ErroCli>` e as variantes `_com`: `volumes_do_projeto_com`, `superficies_do_projeto_com`, `hidraulica_do_projeto_com`, `terreno_final_do_projeto_com`, `exportar_do_projeto_com` e `corredor_do_projeto_com` (todas idênticas byte a byte às funções sem `_com` quando alimentadas por `entrada_do_landxml`).

`corredor_do_projeto(&Projeto) -> Result<CorredorDoProjeto, ErroCli>` calcula o corredor (seções, origem,
eixo, perfil e avisos) para o desenho do canal; `estaca_texto(Estaca, comprimento)` formata a estaca
(`E 0+0,000`) e é a mesma usada no `volumes` e no desenho. Os dois são usados pelo plugin, sem arquivo.

Para o terreno final e a exportação, o plugin usa também:
- `terreno_final_do_projeto(&Projeto) -> Result<TerrenoFinalDoProjeto, ErroCli>`: chama o cálculo uma
  vez e devolve o `corredor` (o mesmo de `corredor_do_projeto`), o `terreno_final` (`Option<Tin>`, a
  escavação colada no terreno) e os `avisos_colagem` (`Option<AvisosColagem>`). Se a colagem falha, `Ok`
  com os dois `None` e o aviso "terreno final não desenhado: colagem da escavação no terreno: …" no fim
  de `corredor.avisos`. Se dá certo, `avisos_da_colagem(&AvisosColagem) -> Vec<String>` (os textos de
  borda, junções resolvidas e junções restantes, cada um só com número maior que 0) vai para o fim dos
  avisos, na mesma ordem que o `exportar_do_projeto` põe.
- `exportar_do_projeto(&Projeto, nome, Carimbo) -> Result<SaidaExportar, ErroCli>`: o LandXML como
  texto, o terreno final, os avisos da colagem e os avisos do projeto. Falha da colagem aqui é erro.
- `ficha_secao_tipo(&Projeto) -> String`: a ficha da seção-tipo em CSV, sem BOM.

## Testes
`tests/` (dados gerados por código com semente fixa em `tests/comum/mod.rs`, gravados em
`tests/dados/` e conferidos a cada execução):
- `projeto.rs`: leitor (chave desconhecida, repetida, sem `=`, valor vazio, número inválido, vírgula
  e ponto, aviso de ponto que parece milhar, comentário só no começo da linha (`#` no meio do
  valor), BOM e CRLF, caminho relativo e absoluto, `aducao.N` fora de ordem, `aducao.vazao` e
  `aducao.queda_bruta` obrigatórias, campos da adução, estacas em metros e em formato de estaca com
  `estacas.comprimento` independente do intervalo) e texto aleatório sem pânico.
- `prisma.rs`: terreno plano (10), rocha plana (7), eixo reto, perfil em rampa constante;
  `volumes` pela biblioteca e pelo binário contra a conta à mão (corte 5167 m³ = solo 3150 + rocha
  2017) e formato do CSV.
- `sintetico.rs`: projeto completo (terreno ondulado, rocha, eixo com uma curva, perfil com um PIV,
  bermas, transição, revestimento); CSV de `volumes` e de `hidraulica` comparados com
  `esperado_volumes.csv` e `esperado_hidraulica.csv`; o exemplo comentado.
- `hidraulica.rs`: Manning do trapézio conferido à mão numa linha do canal; taludes diferentes nos
  dois lados; terreno inclinado na transversal (menor altura); topo da rocha cruzando o fundo (menor
  talude, avisos de variação); recorte por `estacas.inicio`/`estacas.fim` (comprimento, declividade
  e perda); trecho em aterro que falha sozinho; sentido decrescente; rótulos e erro "fora do trecho" com `estacas.comprimento` 25 e `estacas.intervalo` 10;
  altura quase nula (aviso); `volumes` do projeto em aterro
  (1838,4 m³ de corte e 198,4 m³ de aterro, à mão); adução com Manning, Darcy, localizada e canal
  (conta à mão no comentário), vazão própria `aducao.vazao`, canal com taludes diferentes; queda
  líquida negativa; erro no circuito. A mensagem de "quebra no fundo" é coberta por teste unitário
  de `cmd_hidraulica.rs` (o corredor não gera esse caso por LandXML).
- `binario.rs`: códigos de saída 0, 1 e 2 pelo binário (`CARGO_BIN_EXE_trsul-civil`), ajuda,
  recorte `estacas.inicio`/`estacas.fim`, `estacas.comprimento` contra `estacas.intervalo` e seus
  limites (1 mm a 1e12 m), aviso de milhar (com sucesso e com erro depois da leitura), vírgula
  decimal nas mensagens, quebra do eixo, valores absurdos sem pânico, limite de estacas.
- Os arquivos temporários dos testes ficam numa pasta própria por teste, sob `temp_dir`, e são
  apagados ao fim (guarda `Drop` em `tests/comum/mod.rs`).
- `sumario.rs` e `corredor_volume.rs` (a semissoma sobre corredores reais; ver `civil_volume.md`).
- `comparar.rs`: casos C1 (iguais), C2 (degrau), C3 (sobreposição parcial), C4 (cunha),
  C5 (veredito `dentro`/`fora` e fronteira exata `0,1%`), C6 (erros de nome, sem sobreposição e `--passo 0`),
  C7 (B abaixo de A: os dois volumes, a porcentagem com as duas parcelas, o ponto de maior diferença
  negativa e o veredito `fora`) e C8 (A e B em arquivos diferentes, com origens diferentes, e a saída CSV).

**Regerar os arquivos de `tests/dados/`** (só quando a mudança for intencional, e depois de conferir
o resultado à mão): `CIVIL_CLI_REGERAR=1 cargo test -p civil_cli -j 3 -- --test-threads=1`. Sem a
variável, os testes só comparam e reprovam se o arquivo difere. O sintético não prova que o leitor
entende o arquivo do Civil 3D nem que os números batem com os da equipe (passo 3E).

## Pendências
- Gabarito do Civil 3D (passo 3E): volumes, áreas e a convenção da face acabada.
- Volume entre superfícies (3C2) e o desconto da cunha da TIN.
- Curvas verticais ignoradas no trecho hidráulico; seção composta (nível acima da primeira berma),
  remanso e dique em aterro estão fora da etapa 3.
- Leitura de LandXML só em UTF-8.

## Projeto incompleto (rascunho)
`civil_cli::projeto::conferir_rascunho(texto)` confere um `projeto.txt` que pode estar incompleto:
aplica as mesmas regras do `Projeto::ler` (chave desconhecida, repetida ou sem valor, número, domínio,
berma, revestimento, `aducao.N`), mas não exige as chaves de `CHAVES_OBRIGATORIAS` (`landxml`,
`superficie.terreno`, `secao.largura_fundo`, `secao.talude_solo`, `secao.talude_aterro`,
`secao.talude_rocha`). As que faltam recebem um valor provisório só para a conferência; o texto não
muda. Devolve os avisos da leitura (`Ok`) ou o erro com a linha (`Err`). O plugin a usa antes de
gravar qualquer edição parcial do projeto no desenho (`TRS_IMPORTARLANDXML`, `TRS_SECAOTIPO`), para
que um erro de linha nunca chegue ao desenho. O cálculo (`volumes`, `superficies`, `hidraulica`)
continua exigindo o projeto completo.

## Acessos de obra (`tipo = acesso`)

Um projeto de acesso reutiliza a mesma seção-tipo e o mesmo motor de corredor/volumes do canal,
com as chaves opcionais abaixo em `Projeto`:

- `tipo = canal | acesso` (padrão `canal`).
- `nome`: identificador livre do acesso (usado pelo plugin para distinguir vários acessos no mesmo desenho).
- `acesso.rampa_maxima`: limite máximo de rampa em `%` (padrão `12`; válido em `(0, 100]`).
- `acesso.raio_minimo`: raio mínimo em planta em metros (padrão `25`; válido `> 0`).

Em projetos com `tipo = canal`, as chaves `nome`, `acesso.rampa_maxima` e `acesso.raio_minimo` são
aceitas e ignoradas.

Quando `tipo = acesso`:
- O aviso `"margem sem contenção"` é omitido (aterro é condição normal em acesso).
- Cada trecho entre PIVs consecutivos com rampa `|Δcota| / Δestaca × 100 > acesso.rampa_maxima`
  gera o aviso `rampa de X% entre as estacas E ... e E ... acima da máxima (Y%)`.
- Cada arco em planta com raio `< acesso.raio_minimo` gera o aviso
  `curva na estaca E ... com raio de X m abaixo do mínimo (Y m)`.
- `trsul-civil hidraulica` recusa com `"acesso não tem hidráulica"`.
## `barragem`
Calcula o corredor e os volumes por semissoma de uma barragem de aterro definida no `projeto.txt` sob `barragem.<id>.*`:
`trsul-civil barragem <projeto.txt> [id]`. Se `[id]` for omitido e houver apenas uma barragem no projeto, ela é usada automaticamente; se houver várias, o `[id]` é obrigatório.

- **Chaves de entrada (`barragem.<id>.*`)**:
  - Obrigatórias: `nome`, `largura_crista`, `talude_montante`, `talude_jusante`, `material_casca` e `cota_crista` (ou `perfil`);
  - Opcionais gerais: `eixo`, `afastamento_crista`, `espessura_limpeza`, `faixa_busca`, `na_max`, `borda_livre_min`;
  - Superfícies próprias: `barragem.<id>.terreno` e `barragem.<id>.rocha` substituem `superficie.terreno` e `superficie.rocha` só nesta barragem (ausentes = as do projeto);
  - Trincheira: `barragem.<id>.trincheira.{largura_fundo, talude, afastamento, material}`;
  - Bermas (`berma.<k>`): `lado` (`montante`/`jusante`), `cota`, `largura` (`> 0`);
  - Proteções superficiais (`protecao.<k>`): `lado`, `espessura` (`> 0`, perpendicular à face; `espessura_vertical` não vale mais), `cota_minima`, `material`;
  - Tapete drenante (`tapete`): `x_inicio`, `x_fim` (`> x_inicio`), `espessura` (`> 0`), `material`;
  - Zonas por medidas (`zona.<k>`): mesmas chaves da ensecadeira;
  - Zonas por polilinha (`zona_polilinha.<k>`): `nome`, `material`, `pontos` (lista `x:z|x:z|...`).
- **CSV de saída**: cabeçalho `estaca;cota_crista_m;area_limpeza_m2;area_trincheira_m2;area_tapete_m2;area_protecao_montante_m2;area_protecao_jusante_m2;area_casca_m2;area_macico_m2;area_aterro_total_m2;borda_livre_m;vol_limpeza_m3;vol_trincheira_m3;vol_tapete_m3;vol_protecao_montante_m3;vol_protecao_jusante_m3;vol_casca_m3;vol_aterro_total_m3` e linha final `TOTAL`.
- **Uso como biblioteca**: `barragem_do_projeto(&Projeto, Option<&str>) -> Result<Corpo, ErroCli>` e `corredor_barragem_do_projeto(&Projeto, Option<&str>) -> Result<CorredorBarragemDoProjeto, ErroCli>`.

## `ensecadeira` (superfícies por ensecadeira)
- Chaves `ensecadeira.<id>.terreno` e `ensecadeira.<id>.rocha` (texto, opcionais): superfície própria da ensecadeira; ausentes = `superficie.terreno`/`superficie.rocha` do projeto. `projeto_da_ensecadeira(&Projeto, &EnsecadeiraDoProjeto)` devolve o projeto com essas superfícies trocadas.

## `cava` (Parte C)
Calcula a cava por contorno (`civil_secao::calcular_cava` + `civil_volume::volume_da_cava`) a
partir de um arquivo texto `.cava` (`chave = valor`, comentários com `#`):
- Terreno e rocha (opcional): `terreno.cota` / `rocha.cota` (planos) ou `landxml` com
  `superficie.terreno` / `superficie.rocha`.
- Taludes e discretização: `talude.solo`, `talude.rocha`, `talude.aterro`, `berma.solo.*`,
  `berma.rocha.*`, `largura_transicao`, `passo`, `flecha`, `angulo_leque` e `faixa_busca`.
  `flecha` vale só para os arcos do contorno; o leque dos cantos convexos usa `angulo_leque`
  (graus, em (0, 45], padrão 3; texto sem a chave lê 3). O leque tem no máximo 90 passos por canto:
  abaixo de giro/90 o ângulo pedido não é atendido (num canto de 90°, 0,5° dá o mesmo que 1°).
- Patamares (`1..=32`): `patamar.N.nome`, `patamar.N.cota`, `patamar.N.regularizacao` e
  múltiplas linhas `patamar.N.vertice = N, E` (ou `N; E`). Nome repetido (inclusive o automático
  «patamar N») é erro de dados; os avisos e erros de cálculo citam o nome do patamar.
- CSV na saída padrão (e em `--saida-csv` se informado): totais (`corte_total`, `corte_solo`,
  `corte_rocha`, `acima_do_terreno`, `regularizacao_total`, `conferencia_fatias`,
  `diferenca_fatias_pct`) e bloco por patamar.
- Conferência independente por fatias paralelas: corta terreno e escavação a cada
  `--passo-conferencia` m (padrão `2.0`), integra por semissoma e avisa se a diferença relativa
  exceder `tol::RELATIVA_METODOS` (`0,5%`).
- `--saida-xml <xml>` exporta a superfície de escavação em LandXML; `--terreno-final <xml>` cola
  a cava no terreno via `civil_superficie::colar` e exporta terreno final + escavação.

## `cava`: esquema 2 e corte (Parte D1)
- `esquema = 2` habilita as chaves novas. Sem a chave vale o esquema 1 de sempre, e as mensagens dele não
  mudam. Só com `esquema = 2` valem `nome` (nome da cava), `fonte` (`landxml`, `plano` ou `desenho`;
  ausente = deduzida como antes), `patamar.N.polilinha` (handle hexadecimal de 1 a 16 dígitos, gravado em
  maiúsculas), `corte.N.nome`, `corte.N.linha` (handle, opcional) e `corte.N.vertice` (`N; E`, dois ou mais).
  Chave do esquema 2 num texto sem `esquema = 2` é erro de dados: «linha L: `chave` exige `esquema = 2`».
- `fonte = desenho`: `superficie.terreno` é a superfície TIN do desenho, pelo nome; `superficie.rocha` é
  opcional. Proíbe `landxml`, `terreno.cota` e `rocha.cota`. Só se resolve dentro do CAD (`TRS_CAVA`): a
  CLI recusa com «`fonte = desenho` só vale dentro do CAD (TRS_CAVA)» e sai com código 1 (erro de dados).
- Cortes: nomes únicos e não vazios, numerados de 1 sem lacuna, como os patamares.
- `CavaDefinicao::escrever()` devolve `Result<String, ErroCli>` e grava o texto canônico, sempre com
  `esquema = 2`: números com vírgula decimal na representação mais curta que volta ao mesmo valor. Antes de
  escrever, recusa com erro de dados (a mensagem diz o campo) o que o leitor não aceita ou não devolve igual:
  - mistura de fontes: `fonte = desenho` com `rocha.cota` ou com rocha de LandXML; terreno por cota com
    `superficie.rocha` do desenho; terreno de LandXML com rocha do desenho; terreno e rocha em arquivos
    LandXML diferentes (o texto guarda um só `landxml`);
  - nome (da cava, de patamar, de corte, de superfície do desenho e de superfície do LandXML) vazio, com
    quebra de linha (`\n` ou `\r`) ou com espaço no começo ou no fim; nome de patamar ou de corte repetido;
  - caminho do LandXML vazio, com quebra de linha, com espaço no começo ou no fim, ou que não seja UTF-8;
  - handle (`polilinha` e `corte.N.linha`) que não seja de 1 a 16 dígitos hexadecimais maiúsculos;
  - cava sem patamar; patamar com menos de 3 vértices; corte com menos de 2; número de handles de polilinha
    diferente do número de patamares; berma com altura sem largura (ou o contrário); número não finito;
  - talude com tipo ou material diferentes dos que a leitura monta: `talude.solo` tem de ser corte em solo,
    `talude.rocha` corte em rocha e `talude.aterro` aterro em solo. O texto guarda só a razão H:V, então
    outro tipo ou material voltaria diferente na leitura.

  Se devolve `Ok(texto)`, `ler(texto)` dá a definição de volta campo a campo, com os números bit a bit. A
  única diferença é o `esquema`, que sai sempre 2 (regravar um CAVA do esquema 1 passa a esquema 2).
- Caminho do LandXML: a ida e volta é garantida com caminho absoluto. Com caminho relativo, a leitura o
  resolve contra a pasta do arquivo; o texto gravado guarda o caminho já resolvido, e reler com a mesma pasta
  o resolve de novo (ex.: `dir/t.xml` vira `dir/dir/t.xml`). Para regravar sem perda, use o caminho absoluto.
- Biblioteca: `calcular_cava_com_superficies(def, terreno, rocha, passo)` aceita superfícies já prontas;
  `calcular_cava_definicao` lê as superfícies e delega. `cortar_cava(res, vertices)` corta uma polilinha em
  `(E, N)` pelo terreno, pela rocha e pela escavação. `x` do perfil é a distância ao longo do corte inteiro;
  perfis de trechos diferentes não se emendam; trecho de até `tol::COMPRIMENTO` (inclusive) é pulado; sem
  trecho que sobre, erro «corte sem comprimento»; com 1 vértice, erro «corte: são necessários pelo menos 2 vértices». Devolve `CorteCalculado { comprimento, terreno, rocha, escavacao,
  area_corte }`, com a área de corte somada por trecho.
- Testes: `tests/cava_esquema2.rs` (E1 a E6, B1, B2, recusas do `escrever`, T8, T12) e `tests/cava_corte.rs`
  (K1 a K3, K1 e K2 em UTM com rocha, trecho de tolerância).

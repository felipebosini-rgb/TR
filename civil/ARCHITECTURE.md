# TRSul CAD — extensão civil: arquitetura

Versão de 07/12/2026, com as decisões D1 a D10 do Felipe (`decisoes.md`).
Fatos da base, com arquivo e linha,
estão em `levantamento-base.md`. O que só interessa a uma crate está em `docs/<crate>.md`.

## 1. Fronteira com a base

A base é o Open CAD Studio (GPL-3.0-or-later). A extensão é um **plugin fora da árvore**:
uma `cdylib` carregada pela base em outro processo, mais crates de cálculo só com `std`.

- Sentido único: civil depende da base. A base nunca depende do civil e não é editada.
- Único ponto de contato: a crate `ocs_plugin_api` (feature `host`), numa revisão fixa
  da base. Só a crate `trsul_civil_plugin` depende dela.
- A extensão usa: `HostApi` (documento, entidades, XDATA, XRecords, undo, seleção,
  diálogos, painéis, sólidos), `BuiltinPlugin`, `InteractiveCommand`, faixa e
  `run_command` para pedir à base um comando dela.
- A extensão nunca toca: `src/`, `ocs_model`, `ocs_render`, `ocs_ui`, `ocs_commands`,
  `iced`, `wgpu`, `glam`, nem os comandos civis embutidos da base.
- Objetos nativos do Civil 3D (`AECC_*`): a extensão **lê** (superfície, alinhamento,
  perfil de projeto em andamento) e, quando precisa criar um, chama o comando da base.
  Os objetos de usina (canal de desvio, ensecadeira etc.) são entidades comuns
  (polilinhas, faces, sólidos) carimbadas com XDATA, com parâmetros em XRecord.
- **Volta ao Civil 3D sem dano (requisito do Felipe, 07/12/2026).** O DWG original do
  Civil 3D nunca é gravado pela extensão: os dados entram por LandXML ou por cópia, e
  o trabalho TRSul fica em DWG próprio. A saída para o Civil 3D é LandXML (superfície,
  eixo, perfil) mais geometria comum, que qualquer AutoCAD abre.

## 2. Crates e dependências

```
civil_base ◄── civil_superficie ◄──┐
    ▲   ▲── civil_alinhamento ◄── civil_secao ◄── civil_volume
    │   ▲── civil_hidraulica (usa a seção só pela trait SecaoMolhada)
    │   ▲── civil_landxml (lê para superficie e alinhamento)
    ├────── civil_xlsx (escritor de .xlsx à mão; só flate2; sem outras crates do workspace)
    ├────── civil_cli (binário trsul-civil; depende de todas as de cálculo e de civil_xlsx, sem ocs_*)
    └────── trsul_civil_plugin (cdylib; depende de todas, de civil_cli (lib) e de ocs_plugin_api)
```

| Crate | O que faz | Depende de |
|---|---|---|
| `civil_base` | tolerâncias, unidades, ponto, estaca, erros | `std` |
| `civil_superficie` | TIN, cota em ponto, curvas de nível, diferença entre superfícies, malha refeita por CDT | base, `spade` =2.15.1 (mesma versão da base) |
| `civil_alinhamento` | eixo em planta, estaqueamento, perfil longitudinal | base |
| `civil_secao` | seção-tipo do canal, taludes por material, seções transversais | base, alinhamento, superficie |
| `civil_volume` | semissoma por estaca e volume entre superfícies, por material | base, secao, superficie |
| `civil_hidraulica` | Manning, profundidade normal, perda de carga por trecho e localizada | base |
| `civil_landxml` | leitura e escrita de LandXML (gabarito, importação, volta ao Civil 3D) | base, superficie, alinhamento, `roxmltree` |
| `civil_xlsx` | escritor mínimo de `.xlsx` (zip + XML escritos à mão, sem leitor); crédito ao BIMCraft no topo do `lib.rs` | `flate2` (fecho em `docs/civil_xlsx.md`) |
| `civil_cli` | programa de linha de comando `trsul-civil` (`sumario`, `volumes`, `superficies`, `hidraulica`, `ferros`): lê `projeto.txt` e LandXML, chama o motor e escreve CSV e `.xlsx` | todas as de cálculo e `civil_xlsx` (`roxmltree` e `memchr` só por transitiva, via `civil_landxml`; `flate2` e fecho via `civil_xlsx`) |
| `trsul_civil_plugin` | comandos, faixa, painéis, leitura e escrita no desenho | todas, `civil_cli` (lib), `civil_xlsx`, `ocs_plugin_api` |

As crates "de cálculo" (as onze de `_CALCULO` em `scripts/regras.py`: `civil_base` a `civil_bim`,
`aco_catalogo`, `aco_lista` e `civil_xlsx`) não têm janela, GPU, UI, codec nem `ocs_plugin_api`; testam com
`cargo test`. Sem ciclo. O plugin não faz conta: converte, chama o motor e grava.
A `civil_cli` é crate de aplicação: tem `lib.rs` com toda a lógica (testável, sem `print_*`) e um
`main.rs` fino, o único arquivo que escreve na saída padrão e na de erro. Pode depender de todas as
de cálculo; só o plugin depende dela (lib). Sem `ocs_*`, janela, GPU ou UI (`scripts/regras.py`).

## 3. Tipos na fronteira

- Ponto: o motor usa `civil_base::Ponto3 { x, y, z: f64 }` e `Ponto2`. O plugin converte
  de e para `[f64; 3]`, que é o que a `HostApi` entrega.
- Identidade: só o plugin conhece `Handle`. O motor recebe `IdObjeto(u64)` opaco.
- Coordenadas UTM (10^6 a 10^7 m): área, volume e interseção são calculados em
  **coordenadas locais**, subtraindo uma origem de trabalho (`civil_base::Origem`) antes
  da conta. Em coordenada absoluta, um produto vetorial perde a casa do cm².

## 4. Tolerâncias (`civil_base::tol`, único lugar)

| Grandeza | Constante | Valor | Uso |
|---|---|---|---|
| Comprimento | `COMPRIMENTO` | 1e-4 m | pontos coincidentes, segmento nulo |
| Área | `AREA` | 1e-6 m² | triângulo degenerado, seção vazia |
| Volume | `VOLUME` | 1e-6 m³ | prisma nulo |
| Ângulo | `ANGULO` | 1e-9 rad | paralelismo, colinearidade (igual à base) |
| Declividade | `DECLIVIDADE` | 1e-7 m/m | fundo de canal, rampa de perfil |
| Vazão | `VAZAO` | 1e-6 m³/s | comparação e vazão nula |
| Relativa hidráulica | `RELATIVA_HIDRAULICA` | 1e-10 (adimensional) | parada da bisseção: largura do intervalo relativa à altura máxima da seção |
| Relativa de teste | `RELATIVA_TESTE` | 1e-9 (adimensional) | testes que comparam um resultado com a conta à mão (`tol::igual_relativa_teste`) |
| Relativa de área | `RELATIVA_AREA` | 1e-4 (adimensional) | conferência de área do volume entre superfícies: soma dos pedaços recortados ≤ área · (1 + 1e-4) + `AREA`, senão `AreaInconsistente` (`tol::area_cabe`) |
| Relativa entre métodos | `RELATIVA_METODOS` | 5e-3 (adimensional) | aviso de volume entre superfícies (descontado) divergente da semissoma, igual a 0,5% do total de D5 (`tol::dentro_relativa_metodos`); com semissoma nula, avisa só acima de `RELATIVA_METODOS·(corte_total + aterro)` da semissoma |
| Empate de fração | `EMPATE_FRACAO` | 1e-9 (adimensional) | peça de um conjunto de barras (`civil_bim::vinculo`): frações a até isto empatam; vence a de menor volume |
| Plano da forma do concreto | `PLANO_FORMA` | 1e-6 m | vértice no plano da tampa, pontos iguais e colineares na forma do IFC (`aco_lista::forma`) |
| Ângulo da forma do concreto | `ANGULO_FORMA` | 1e-6 (seno ou cosseno) | paralelo e perpendicular entre faces e eixos da forma do IFC (`aco_lista::forma`) |
| Área da face da forma do concreto | `AREA_FACE_FORMA` | 1e-9 m² | face e tampa sem área na forma do IFC (`aco_lista::forma`) |
| Empate e folga da proposta da forma | `EMPATE_FORMA` | 1e-6 (adimensional) | regras de proposta (pilar, viga, parede, laje) e medidas que empatam na forma do IFC (`aco_lista::forma`); substitui `EMPATE_FRACAO` nessa forma |
| Alargamento do entalhe da forma | `ALARGA_ABERTURA_FORMA` | 1e-5 m | abertura convexa que toca a borda da peça é alargada disto (1ª tentativa; depois 2×, 3× e 4×) para achar o entalhe, que sai de 10 a 40 µm maior que a abertura (`aco_lista::forma::entalhar`) |
| Planicidade do croqui | `PLANO_CROQUI_CM` | 0,05 cm | barra reta e plana do croqui de armadura; ponto mais longe disto do plano é barra não plana (`aco_lista::croqui`) |
| Ponto repetido do croqui | `PONTO_REPETIDO_CROQUI_CM` | 0,01 cm | ponto a até isto do anterior sai do eixo; passo da grade `q(x)` das cotas (`aco_lista::croqui`) |
| Comprimento do croqui | `COMPRIMENTO_CROQUI_CM` | 0,2 cm | comprimento remontado pelas retas e arcos contra a polilinha; cresce 0,3% do comprimento dos arcos (`aco_lista::croqui`) |
| Meio centímetro do croqui | `MEIO_CM_CROQUI` | 0,02 cm | folga do arredondamento das cotas: x,5 sobe para o inteiro de cima (`aco_lista::croqui`) |
| Comprimento da folha | `FOLHA_MM` | 1e-3 mm (1 µm) | caixas, cotas e pontos iguais no arranjo da folha de armação; grade `q(x)` (`aco_lista::folha`) |
| Segmento degenerado da folha | `DEGENERADO_FOLHA_MM` | 1e-9 (mm de papel; cm no croqui de entrada) | segmento ou lado nulo: não há direção; croqui recusado (`aco_lista::folha`) |
| Passo de arco da folha | `PASSO_ARCO_FOLHA` | 1e-6 (adimensional) | contagem de trechos de arco do croqui esquemático, em cima de número inteiro (`aco_lista::folha::celula`) |
| Janela do corte de peça | `JANELA_CORTE_PECA` | 0,15 m | folga da janela da vista e das seções em volta das barras (`aco_lista::cortes_da_peca`) |
| Folga do plano de peça | `FOLGA_CORTE_PECA` | 0,005 m | plano de corte a `Ø/2` mais isto do eixo da barra (`aco_lista::cortes_da_peca`) |
| Trecho mínimo da direção | `COMPRIMENTO_MIN_DIRECAO_CORTE_PECA` | 0,01 m | trecho mais curto não define a direção da peça (`aco_lista::cortes_da_peca`) |
| Grade da direção | `QUANTUM_DIRECAO_CORTE_PECA` | 1e-3 m (1 mm) | empate de comprimento na escolha da direção da peça (`aco_lista::cortes_da_peca`) |
| Passo angular da direção | `PASSO_ANGULO_CORTE_PECA` | 1e-6 rad | empate de ângulo na escolha da direção da peça (`aco_lista::cortes_da_peca`) |
| Profundidade sem transversal | `PROFUNDIDADE_SEM_TRANSVERSAL_CORTE_PECA` | 0,05 m | seção sem barra transversal para mirar (`aco_lista::cortes_da_peca`) |
| Faixa da seção | `FAIXA_CORTE_PECA` | 1e-6 m | barra transversal conta como cortada pela seção (grade do corte) (`aco_lista::cortes_da_peca`) |
| Vão da camada na seção | `VAO_CAMADA_CORTE_PECA` | 0,35 m | maior distância até a próxima barra da mesma camada para a seção da laje ir até ela (`aco_lista::cortes_da_peca`) |
| Horizontal da camada | `HORIZONTAL_CORTE_PECA` | 0,01 (adimensional) | trecho horizontal para achar a camada de laje, sapata ou muro (`aco_lista::cortes_da_peca`) |
| Empate de lado da elevação | `EMPATE_LADO_CORTE_PECA` | 1e-9 (adimensional) | componente X ou Y de vetor unitário que empata no nome do lado da elevação (`aco_lista::cortes_da_peca`) |
| Grade do espaçamento de corte | `QUANTUM_ESPACAMENTO_CM` | 1e-3 cm | espaçamento de barras na assinatura de uma seção (`aco_lista::cortes_da_peca`) |
| Empate do décimo de mm | `EMPATE_DECIMO_MM` | 1e-3 décimo de mm (1e-5 cm) | folga somada antes de arredondar uma cota de barra em décimos de mm: meio décimo com ruído sobe sempre (`aco_lista::conjunto`, chave e N) |
| Área do aviso de outro desenho | `FOLGA_AREA_AVISO_M` | 1e-3 m (1 mm) | entidade do Model que entra mais de 1 mm na caixa de um corte da prancha avisa «há outro desenho na área do corte X» (`trsul_civil_plugin::prancha_desenho`; linha de espessura zero toca a caixa encolhida 1 mm) |
| Ruído da conversão do Revit | `RUIDO_CONVERSAO_CM` | 0,02 cm | folga de 4 casas em metro no eixo lido do Revit; base do «mesmo lugar», do passo mínimo e do encaixe do desvio em múltiplo de 45° (`aco_lista::converter`) |
| Forma da conversão | `FORMA_CONVERSAO_CM` | 0,05 cm | cotas do mesmo grupo e cada barra contra a barra média do conjunto (`aco_lista::converter`) |
| Passo da conversão | `PASSO_CONVERSAO_CM` | 0,03 cm | barra fora do passo regular de um trecho (`aco_lista::converter`) |
| Desvio da conversão | `DESVIO_CONVERSAO_CM` | 0,1 cm | desvio máximo, barra a barra, do eixo refeito contra o do Revit, e planicidade da barra média (`aco_lista::converter`) |
| Ângulo da conversão | `ANGULO_CONVERSAO` | 0,1° | desvio de canto de barras do mesmo grupo de conversão (`aco_lista::converter`) |
| Marca da conversão | `CAIXA_CONVERSAO_M` | 1e-3 m (1 mm) | cada número da caixa envolvente, do centro, do espalhamento e de cada ponta que casa um conjunto do Revit com a lista (`aco_lista::converter`, `tirar_convertidos`) |
| Regularização da conversão | `REGULARIZACAO_AJUSTE_CONVERSAO` | 1e-9 (fração do traço) | sistema 3×3 do ajuste rígido: barra reta tem giro livre em torno do próprio eixo (`aco_lista::converter`) |
| Plano do sólido livre | `PLANO_SOLIDO_RELATIVA` | 1e-6 (adimensional) | vértice no plano de uma face e cota do fundo do sólido livre, vezes `max(diagonal da caixa, 1 m)` (`civil_bim::livre`) |
| Paralelo do sólido livre | `PARALELO_SOLIDO` | 1e-9 (adimensional) | normal paralela ao plano, horizontal e limite de 45° (suave ou íngreme) do sólido livre (`civil_bim::livre`) |
| Vertical do sólido livre | `VERTICAL_SOLIDO` | 1e-6 (adimensional) | `\|nz\|` até isto é face vertical do sólido livre (`civil_bim::livre`) |
| Ruído da coordenada do sólido livre | `RUIDO_COORDENADA` | 8 (adimensional, × `f64::EPSILON` × `max(maior \|coordenada\|, diagonal)` × maior lado) | vértice quase na reta de uma face sem orelha válida sai da triangulação, se a área dupla dele cabe no ruído (`civil_bim::livre`) |
| Arestas lisas da vista de fôrma | `ARESTA_LISA_GRAUS` | 0,1 grau | ângulo entre normais exatas acima do qual a aresta é viva (`aco_lista::forma_vista`, A2) |
| Arestas lisas aproximadas | `ARESTA_LISA_APROXIMADA_GRAUS` | 5 graus | o mesmo limite quando uma das faces tem normal aproximada (`aco_lista::forma_vista`, A2) |
| Linha mínima da vista | `LINHA_MINIMA_VISTA` | 1e-3 m | comprimento mínimo de linha visível desenhada (`aco_lista::forma_vista`) |
| Linha oculta mínima | `OCULTA_MINIMA_VISTA` | 5e-3 m | comprimento mínimo de linha oculta desenhada (`aco_lista::forma_vista`) |
| Junto ao corte da vista | `JUNTO_AO_CORTE_VISTA` | 2e-3 m | distância do contorno da seção abaixo da qual a linha da vista some (`aco_lista::forma_vista`, V4) |
| Cobertura da vista | `COBERTURA_VISTA` | 1e-5 m | folga com que o triângulo cobre a linha no teste de visibilidade (`aco_lista::forma_vista`, A5) |
| Empate da frente da vista | `EMPATE_FRENTE` | 1e-3 (fração da área) | empate de área entre faces para escolher a frente (`aco_lista::forma_vista`, V1) |
| Junta da cobertura da vista | `JUNTA_VISTA` | 2e-5 m | deslocamento da linha, para cada lado do papel, na segunda passada de cobertura (`aco_lista::forma_vista`, V6) |
| Face do triângulo (canto) | `FACE_DA_MALHA` | 1e-6 m | canto do triângulo a até isto da superfície da face para o triângulo caber nela (`aco_lista::forma_vista::faces`, F2) |
| Face do triângulo, folga | `FACE_DA_MALHA_FOLGADA` | 1e-3 m | o mesmo teste com folga, só quando nenhuma face cabe com `FACE_DA_MALHA` (`aco_lista::forma_vista::faces`, F6b, e regra a da F4) |
| Alinhamento da face | `ALINHAMENTO_DA_FACE` | 0,5 (cosseno) | cosseno mínimo entre a normal exata no centro do triângulo e a normal dele para caber na face (`aco_lista::forma_vista::faces`, F2) |
| Alinhamento folgado da face | `ALINHAMENTO_FOLGADO` | 0,9999 (cosseno) | cosseno a partir do qual um triângulo de uma `SemLeitor` volta para a face seguinte com a folga de 1 mm (`aco_lista::forma_vista::faces`, regra c) |
| Empate da face | `EMPATE_ALINHAMENTO` | 1e-9 (adimensional) | diferença de alinhamento ou de corte que conta como empate na atribuição de face (`aco_lista::forma_vista::faces`, F4 e F5) |
| Triângulo sem área | `TRIANGULO_SEM_AREA` | 1e-12 m² | módulo do produto vetorial abaixo do qual o triângulo não tem normal na atribuição de face (`aco_lista::forma_vista::faces`, F2) |
| Fundo da junta da vista | `FUNDO_JUNTA_VISTA` | 1e-3 m | o que está a mais disto na frente cobre a linha na segunda passada (`aco_lista::forma_vista`, V6) |
| Alinhamento do corte da forma | `ALINHAMENTO_CORTE_FORMA_GRAUS` | 1 grau | corte vertical por dois cliques que faz menos que isto com um eixo horizontal da peça se alinha a ele (`forma_prancha_janela`, 2C3) |
| Plano do corte da forma | `PLANO_CORTE_FORMA_M` | 1e-3 m | dois cortes com olhar paralelo e planos a menos disto são o mesmo corte; e a folga para o plano passar pela peça (`forma_prancha_janela`, 2C3) |
| Lado igual da forma | `LADO_IGUAL_FORMA_M` | 1e-3 m (1 mm) | dois lados horizontais de uma peça de fôrma que diferem menos disto contam como iguais: o texto do corte diz «direção 1» ou «direção 2», não «transversal» ou «longitudinal» (`forma_prancha_janela`, 2D) |
| Triângulo de perfil da vista | `PERFIL_JUNTA_VISTA` | 0,02 (adimensional) | triângulo quase de perfil fica de fora da segunda passada (`aco_lista::forma_vista`, V6) |
| Laço fino da seção | `LACO_FINO_EM_QUANTA` | 2 (casas) | laço com área ≤ 2 × perímetro (menos de 4 µm) sai da seção (`aco_lista::forma_vista`, V3) |
| Quina igual do movimento | `QUINA_IGUAL` | 1e-3 m | dois pontos a até isto são o mesmo canto no movimento da peça (`aco_lista::forma_vista::movimento`, Parte B1) |
| Face candidata do movimento | `AREA_FACE_MOVIMENTO` | 5e-3 (fração da área) | área relativa até a qual uma face vertical é candidata a frente do movimento (`aco_lista::forma_vista::movimento`, B1) |
| Peça movida | `PARTE_MOVIDA` | 0,9 (fração dos pontos) | parte dos pontos da marca que tem de bater para o movimento ser `Movida` (`aco_lista::forma_vista::movimento`, B1) |
| Peça no lugar | `PARTE_NO_LUGAR` | 0,25 (fração dos pontos) | parte dos pontos que, sem giro, basta para `NoLugar` (mudou de forma no lugar) (`aco_lista::forma_vista::movimento`, B1) |
| Empate do movimento | `EMPATE_MOVIMENTO` | 1e-5 (m) | erro menor por mais de isto ganha de outra hipótese com o mesmo número de pontos; empate vai ao menor giro (`aco_lista::forma_vista::movimento`, B2) |
| Folgas internas das vistas de fôrma | demais `*_VISTA`, `DIRECAO_FRENTE`, `PLANO_FRENTE`, `CENTRO_FRENTE` | em metros ou adimensional, cada uma com docstring | limpeza, perfil, cobertura de trecho, vertical, centro e empates internos das Partes 2A1 e 2A2 (`aco_lista::forma_vista`) |
| Junta das cotas | `JUNTA_COTA` | 1e-3 m (1 mm) | faixas e pontos que se juntam (sobreposição, fundo, lado a lado) e casa do milímetro no arredondamento da cota (`aco_lista::forma_cotas`) |
| Empate das cotas | `EMPATE_COTA` | 1e-6 m (1 µm) | folga de empate e arredondamentos das cotas (`aco_lista::forma_cotas`) |
| Meio milímetro das cotas | `MEIO_COTA_MM` | 0,002 mm | folga do meio do milímetro na medida da cota (`aco_lista::forma_cotas`) |
| Direção da cota | `DIRECAO_COTA` | 1e-9 (adimensional) | direção nula de uma reta contra um eixo; a folha da fôrma usa-a para a direção das cotas e das marcas (`aco_lista::forma_cotas`, `aco_lista::forma_folha`) |
| Escala das cotas | `ESCALA_MIN_COTA`, `ESCALA_MAX_COTA` | 1e-3 a 1e6 (adimensional) | escala de `cotar` e de `montar` fora disto é recusada (`aco_lista::forma_cotas`, `aco_lista::forma_folha`, M2) |
| Nó das cotas | `NO_COTA` | 1e-4 m (0,1 mm) | solda dos nós das cotas e perpendicular da cadeia (`aco_lista::forma_cotas`) |
| Vazio mínimo do corte | `VAZIO_MIN_CORTE` | 1e-4 m² (1 cm²) | vazio mínimo de uma seção do corte sugerido (`aco_lista::forma_cotas`, S1) |
| Bisseção do corte | `BISSECAO_CORTE` | 1e-4 m (0,1 mm) | precisão da bisseção das pontas do trecho de corte (`aco_lista::forma_cotas`, S4) |
| Caixa paralela das cotas | `PARALELO_CAIXA` | 1e-12 m | segmento paralelo a um eixo da caixa: direção nula (`aco_lista::forma_cotas`) |
| Direção da cota | `DIRECAO_COTA` | 1e-9 (adimensional) | direção nula de uma reta contra um eixo (`aco_lista::forma_cotas`) |
| Vazio relativo do corte | `EMPATE_VAZIO_CORTE` | 1e-6 (adimensional) | empate relativo do vazio na posição arredondada a 5 cm (`aco_lista::forma_cotas`, S5) |
| Escala mínima da cota | `ESCALA_MIN_COTA` | 1e-3 (adimensional, 1:N com N de 1e-3) | escala de `cotar` abaixo disto sai `EscalaInvalida` (`aco_lista::forma_cotas`, M2) |
| Escala máxima da cota | `ESCALA_MAX_COTA` | 1e6 (adimensional, 1:1 000 000) | escala de `cotar` acima disto sai `EscalaInvalida` (`aco_lista::forma_cotas`, M2) |
| Folga do aviso de detalhamento | `FOLGA_AVISO_CM` | 0,02 cm | medida passa do limite de um aviso de detalhamento só se passar por mais que isto; a peça do Revit tem 4 casas em metro (`aco_lista::avisos`) |
| Folga relativa do aviso | `FOLGA_RELATIVA_AVISO` | 1e-9 (adimensional) | taxa e área de aço dos avisos de detalhamento, com a mesma folga nos dois lados do limite (`aco_lista::avisos`) |

O ulp de um `f64` em 10^7 m é cerca de 2e-9 m, então 1e-4 m tem folga mesmo em coordenada
absoluta. Cada grandeza tem sua função de comparação (`tol::igual_comprimento` etc.). Proibido número solto e `==` em float. Tabela aprovada em 07/12/2026; rever com o primeiro gabarito.

## 5. Unidades e convenções

- Comprimento em m, área em m², volume em m³, vazão em m³/s, ângulo interno em rad.
- Estaca: internamente a distância em metros desde o início do eixo (`Estaca(f64)`).
  Na tela e nas pranchas, estaca de 20 m: `E 12+7,350`. Igualdades de estaca ficam na
  crate de alinhamento.
- Afastamento do eixo: negativo à esquerda de quem anda no sentido crescente das
  estacas (igual à base). Em rio, o eixo corre de montante para jusante, então
  esquerda do eixo é margem esquerda.
- Talude: guardado como `h_por_v` (horizontal por 1 vertical, nunca negativo; 0 é talude vertical), com o
  tipo `Corte` ou `Aterro` e a classe de material. Na tela: `1V:1,5H`.
- Declividade longitudinal: m/m, positiva quando o fundo desce para jusante.

## 6. Traits de contrato (assinaturas)

```rust
// civil_superficie
pub trait Superficie {
    fn cota(&self, p: Ponto2) -> Option<f64>;
    fn limite(&self) -> Option<Retangulo>;
    fn triangulos(&self) -> Box<dyn Iterator<Item = [Ponto3; 3]> + '_>;
}
// civil_alinhamento
pub trait Eixo {
    fn comprimento(&self) -> f64;
    fn ponto(&self, e: Estaca) -> Result<PontoNoEixo, ErroCivil>;   // posição e azimute
    fn projetar(&self, p: Ponto2) -> Option<(Estaca, f64)>;         // estaca e afastamento
}
pub trait Perfil {
    fn cota(&self, e: Estaca) -> Option<f64>;
    fn declividade(&self, e: Estaca) -> Option<f64>;
}
// civil_secao
pub trait SecaoTipo {
    fn aplicar(&self, terreno: &PerfilTransversal, cota_fundo: f64)
        -> Result<SecaoCalculada, ErroCivil>;   // áreas por material, off-sets
}
// civil_hidraulica (não depende de civil_secao)
pub trait SecaoMolhada {
    fn area(&self, y: f64) -> f64;
    fn perimetro(&self, y: f64) -> f64;
    fn largura_superficial(&self, y: f64) -> f64;
    fn altura_maxima(&self) -> f64;                                  // y válido: [0, altura_maxima]
}
pub trait PerdaDeCarga {
    fn perda(&self, vazao: f64) -> Result<f64, ErroCivil>;          // m
}
// civil_volume (implementada por SemissomaPorEstaca; o volume entre superfícies não a implementa)
pub trait MetodoDeVolume {
    fn calcular(&self, entrada: &EntradaVolume) -> Result<RelatorioVolume, ErroCivil>;
}
```
`EntradaVolume` = seções (estaca e `AreasSecao`) em ordem, validadas; `RelatorioVolume` = método, linhas
por estaca (áreas, parciais, acumulados), totais e avisos. A assinatura da trait não mudou no passo 3C1.
O volume entre superfícies (passo 3C2) **não** implementa `MetodoDeVolume`: a entrada dele são
superfícies (terreno, rocha e a TIN de escavação do corredor), não seções. É a função
`civil_volume::entre_superficies(corredor, terreno, rocha, semissoma)`, que chama
`civil_superficie::integrar` e devolve um `RelatorioEntreSuperficies` (bruto, cunha, descontado e a
semissoma lado a lado, só totais por material).
Geometria degenerada devolve `Err(ErroCivil::...)` ou `None`; nenhuma função entra em pânico.

## 7. Persistência, undo e comandos (só no plugin)

- Dado de domínio fica no DWG: carimbo XDATA na entidade (app `TRSUL_CIVIL`, classe e
  versão do esquema) e parâmetros em XRecord. Nada de arquivo lateral.
- Cada comando é um passo de undo com rótulo em português (`push_undo`); comando que
  grava em várias mensagens abre `begin_undo_group`.
- Prancha de fôrma (B2): um grupo de desfazer (`TRSul: prancha de fôrma`) por desenho, refazer ou apagar; as entidades
  com o carimbo `FORMA` saem no modelo e nas folhas da família, e as da pessoa (sem carimbo) ficam.
- Comandos com prefixo `TRS_` e nome de usina (`TRS_CANALDESVIO`, `TRS_ENSECADEIRA`).
  Os atalhos do Civil 3D vêm de um `trsul.pgp` importado por `ALIASEDIT`.

## 8. Conferência contra o gabarito do Civil 3D

- Entrada: LandXML das superfícies TOPOGRAFIA e Rocha, do eixo e do perfil; relatório
  de volumes do corredor do desvio de 1ª fase. Arquivos em `tests/gabarito/`.
- `civil_landxml` lê; os testes de `civil_volume`, `civil_alinhamento` e `civil_secao`
  comparam com o relatório.
- Tolerância aceita (proposta): volume entre superfícies, 0,1% do total; semissoma por
  estaca, 0,5% do total e 1% por material; cota de perfil, 1 mm; área de seção, 0,01 m².
- Diferença acima disso reprova o teste. Não se ajusta tolerância para passar.

## 9. Decisões

D1 a D10, com recomendação ou resposta, estão em `decisoes.md`.

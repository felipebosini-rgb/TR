#!/usr/bin/env python3
"""Integração do ``TRS_ARMADURAIFC`` e da exportação IFC das armaduras no CAD (IFC confiável, Parte 2, item 5).

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin embarcada, como
``plugin_exportar.py``, e roda os casos A1 a A5 num ``tempfile.TemporaryDirectory``:

- A1: ``TRS_ARMADURAIFC`` com ``crates/aco_lista/tests/dados/eixos_sintetico.ifc`` num desenho novo.
- A2: o desenho da A1 é salvo em .dwg, o desenho novo é trocado pelo ``open`` do .dwg, recebe um pilar BIM
  (``TRS_PILAR`` com os valores padrão) e é exportado por ``TRS_EXPORTARIFC``: 5 ``IFCSWEPTDISKSOLID(``
  (B1 2, B2 1, B3 1, B4 1; B5 sai sem forma) e ``IFCMAPCONVERSION(``.
- A3: só com ``TR_GABARITO_SFQ_IFC`` definida (senão "pulado"). Importa o IFC do Revit com
  ``TRS_ARMADURAIFC`` (tempo medido, tem de ficar abaixo de 20 s), exporta, salva em .dwg, reabre, exporta de
  novo e compara as duas exportações linha a linha (sem o carimbo de ``FILE_NAME``, os GUIDs e os números
  ``#``). O esperado é 7694 ``IFCSWEPTDISKSOLID(`` nas duas. O caminho do arquivo do cliente nunca é impresso.
- A4 (Parte 2B-1, ``TRS_ARMADURA3D``): num desenho novo, ``TRS_ARMADURAIFC`` com o sintético e ``TRS_ARMADURA3D *``:
  uma ``Polyline3D`` por barra com eixo, em camadas ``ARM_<bitola>``; a da N4 tem os vértices do eixo (x, y, z na
  ordem certa) e o XDATA completo (``ARMADURA_3D``, versão 1, posição ``4``). Depois ``TRS_ARMADURA3D N1``: o total não
  muda (as de N1 foram trocadas, não somadas) e as entidades são outras; um ``undo`` volta às da 1ª rodada.
- A5 (Parte 2B-1): só com ``TR_GABARITO_SFQ_IFC`` (senão "pulado"). Importa o SFQ e ``TRS_ARMADURA3D *``: 7694
  ``Polyline3D`` e tempo do comando abaixo de 20 s.
- A6 (Parte 2B-2, ``TRS_ARMADURACORTE``): no sintético, pelos passos (ponto A, ponto B, janela, inserção): um
  ``Hatch`` por ponto cortado, um ``Text`` por chamada mais o título; nome repetido e janela sem área dão erro sem
  mudar o desenho; um ``undo`` desfaz o corte inteiro.
- A7 (Parte 2B-2, com as partes I2, I4 e I6): move um texto de chamada pela automação (``entities_transform``,
  ação ``move``) e roda ``TRS_ARMADURACORTEREFAZER``: o texto movido fica na posição e a quantidade de
  chamadas não muda. Depois move o corte inteiro (todos os handles, 50 m em x) e refaz: o corte fica na
  posição nova, os textos acompanham e nenhum conta como movido (I2). Move só o título do corte 2 m e refaz:
  o título volta, linhas e textos não andam e nada conta como movido (I4). Por fim, num corte novo, move 3
  textos de chamada (0; 1) e refaz; depois move o corte inteiro 50 m em x e refaz: o corte vai para +50 com o
  título, nenhum texto fica para trás e os 3 textos movidos seguem com o desvio deles (I6, S13). Se a
  automação não mover entidade, o caso sai "pulado" com o motivo.
- A8 (Parte 2B-2, só com ``TR_GABARITO_SFQ_IFC``): importa o SFQ, dimensiona a janela pelos vértices do modelo,
  planta em z = 3, escala 50: 203 a 205 chamadas em menos de 20 s; salva, reabre e refaz com ``Todos``.
- A9 (Parte 1B, adaptado na 3B2): ``TRS_BARRA`` pela janela no modo «Por cotas» (``modo=1``), Formato U (índice 2),
  CA-50 (0), Ø12,5 (4), a = 56, b = 394, c = 56, sem ganchos; ponto (10; 20). Espera a mensagem com ``C = 500,28 cm`` e
  ``corte 500 cm``; uma ``Polyline3D`` de XDATA ``CONJUNTO`` na camada ``ARM_12.5`` com 22 vértices, o 1º em (10; 20; 0)
  e o último em (10; 23,9275; 0); um ``undo`` a apaga.
- A10 (Parte 3B2, ``TRS_BARRA`` no contorno, nos dois sentidos): uma ``LwPolyline`` fechada anti-horária (0; 0) (4; 0)
  (4; 0,3) (0; 0,3), elevação 0, num desenho novo; a janela no modo «No contorno» (``modo=0``), U, CA-50, Ø12,5,
  a = 56, b vazio, c = 56, cobrimento 5, peça 3, espaçamento 15; o clique num lado (4,02; 0,15) pelo
  ``input kind=entity``. Espera 21 ``Polyline3D`` de XDATA ``CONJUNTO`` em ``ARM_12.5``, 22 vértices cada, a de menor z
  com extremos (3,39; 0,05625; 0,05625) e (3,39; 0,24375; 0,05625) (a ordem pode vir trocada), a de maior z em
  z = 2,94375, passo 0,144375, mensagem com ``C = 126,28 cm`` e nenhum aviso. Depois, a mesma passada no sentido
  horário (0; 0) (0; 0,3) (4; 0,3) (4; 0), elevação 2, num desenho novo que fica aberto para a A11: os z sobem 2
  (menor 2,05625, maior 4,94375), o resto é igual.
- A11 (Parte 3B2, sobre o desenho horário da A10): ``TRS_LISTAFERROS`` mostra N1, Ø12,5, quantidade 21 e C.UNT 126 na
  mesma linha do quadro, nessa ordem de x; ``TRS_CONJUNTOAPAGAR`` com a seleção de uma das 21 barras e Enter apaga o
  conjunto inteiro, e a polilinha do contorno fica; um ``undo`` traz as 21. Depois apaga as 21 barras pelo
  ``entities_delete`` (fora de comando): ``TRS_LISTAFERROS`` avisa «21 barra(s) no registro e 0 no desenho»;
  ``TRS_CONJUNTOAPAGAR`` com a seleção limpa e Enter tira o conjunto sem barras do registro; ``TRS_LISTAFERROS``
  então diz que não há lista de armaduras no desenho.
- A12 (Parte 3C, ``TRS_BARRA`` em corte vertical): num desenho novo, a polilinha (100; 50) (104; 50) (104; 50,3)
  (100; 50,3) com elevação 7 (que tem de ser ignorada). ``TRS_BARRA`` no modo «No contorno», plano 1 («Corte vertical:
  nova referência»), cota de R 102,5, U, CA-50, Ø12,5, 56/_/56, cobrimento 5, peça 3, espaçamento 15; clique no lado
  (104,02; 50,15) e depois os três pontos: R (100; 50; 0), A (650000; 7000000; 0), B (650000; 7000010; 0). Espera 21
  ``Polyline3D`` CONJUNTO com 22 vértices, y = 7000003,39 nos extremos, z = 102,55625 e 102,74375, x constante em cada
  barra e de 649997,05625 a 649999,94375 com passo 0,144375, mensagem com N1 e ``C = 126,28 cm``, sem aviso. Depois, no
  mesmo desenho, plano 2 («mesma referência»), Reta sem peça, clique (102; 49,98): N2 com 2 vértices de
  (650000; 7000000,05; 102,55625) a (650000; 7000003,95; 102,55625).
- A13 (Parte 3D1, ``TRS_CONJUNTOSINCRONIZAR``): num desenho novo, o contorno anti-horário do A10 (21 barras). Apaga 5
  com ``entities_delete``, copia 2 com ``entities_transform`` ``copy`` (deslocamento (0; 1; 0)) e move 1 (0; 0; 3): 18
  no desenho. ``TRS_CONJUNTOSINCRONIZAR`` com Enter sem seleção: «1 conjunto(s) redesenhado(s), 21 barra(s)»; 21
  ``Polyline3D`` CONJUNTO, z de 0,05625 a 2,94375, y do 1º e do último vértice em {0,05625; 0,24375}. Um undo volta às
  18. Com a camada ARM_12.5 travada (``LAYER LOCK``), a sincronização diz «0 conjunto(s) redesenhado(s), 0 barra(s); 1
  conjunto(s) não redesenhado(s)» e as 18 ficam com os mesmos handles.
- A14 (Parte 3D2, ``TRS_CONJUNTOEDITAR``): num desenho novo, o contorno e a U do A10 (21 barras). Cada
  edição abre a janela «TRSul: editar conjunto N1» pelo clique numa barra e muda só o campo dito: espaçamento 10
  (30 barras em ARM_12.5, passo 0,0995689655, pontas em x 3,39); bitola Ø10 (30 em ARM_10.0, z de 0,055 a 2,945);
  vértices 1 e 2 movidos a x 5 e edição sem mudança (pontas em x 4,39); undo volta às pontas em 3,39; a lista
  mostra N1, Ø10 e 30; clique na polilinha do contorno: «não é barra de conjunto», nada muda. i) (Parte 3D3): num
  desenho novo, estribo num trapézio (0; 0) (1,2; 0) (0,9; 0,6) (0,3; 0,6), Ø10, gancho do início 135°, cobrimento 3,
  sem peça, clique (0,32; 0,61): edição sem mudança dá os mesmos vértices (1e-6) e o mesmo «C = …»; cobrimento 4 e
  de volta a 3 dão de novo os vértices do lançamento.

- A18 (Parte C2b, ``TRS_ARMADURACORTE`` com concreto, no sintético ``concreto_sintetico.ifc``, sem SFQ): desenho novo,
  SEM lista de barras (prova o corte só de concreto): importa o IFC só de concreto (6 peças, 7 sólidos, 1 abertura) e
  exige a linha «o IFC não tem armaduras»; corte «K1» em planta, cota 4,5, janela (0; 15) a (20; 35), inserção
  (100; 200; 0), escala 50: «contorno do concreto de 4 peça(s)», a linha «sem lista de armaduras no desenho» e 5
  polilinhas fechadas em ``ARM_CORTE_CONCRETO``. Cria um pilar BIM com os valores padrão (centro em (0; 0), z de 0 a 3,
  que o plano z = 4,5 não corta) e refaz K1 (o concreto não diminui). Um 2º corte «K2» em planta, cota 1, janela
  (-2; -2) a (2; 2), cruza o pilar: exige «contorno do concreto de N peça(s)» com N ≥ 1 e pelo menos 1 polilinha.
  Move todo o corte K1 (inclusive o concreto) 50 m em x e refaz: o concreto de K1 vai com ele e o de K2 fica. Um
  ``undo`` volta ao estado de antes do refazer (confere os handles, que o refazer trocou). Salva, reabre a cópia e
  refaz «Todos»: mesma quantidade e mesmos primeiros vértices.
- A19 (Parte C2b, só com ``TR_GABARITO_SFQ_IFC``, senão «pulado»): importa o SFQ e o concreto (57 peças, 130 sólidos,
  2 aberturas) em menos de 20 s; corte em planta z = 3 com o modelo inteiro: contorno de 10 a 20 peças, em menos de
  20 s, e 203 a 205 chamadas; salva, reabre e refaz «Todos» com o mesmo contorno.
- A70 (Parte C2, ``TRS_ARMADURACONVERTER``, IFC sintético): ``TRS_ARMADURA3D *``; converte a posição de uma barra
  pela seleção (barras do conjunto a 1 mm das do Revit, um para um); undo e redo; reimporta o mesmo IFC sem mudar o
  quadro do ``TRS_LISTAFERROS``; ``TRS_CONJUNTOAPAGAR`` num convertido e reimporta: a posição volta do Revit.
- A72 (Parte C3, sobre a A70): ``TRS_CONJUNTOEDITAR`` no convertido N4 sem mudança, com espaçamento e com bitola,
  cada um desfeito com undo; reimporta e a barra do Revit não volta.
- A74 (Parte C3, só com ``TR_GABARITO_SFQ_IFC``): exporta o IFC do TRSul depois de converter, edita a bitola de um
  conjunto da N59 e um da N46 (com undo de uma delas antes), reimporta: só as barras dos dois entram, com aviso.
- A73 (Parte C3, só com ``TR_GABARITO_SFQ_IFC``): exporta o IFC do TRSul antes de converter, converte tudo e importa esse
  IFC: 7.694 barras e 41.591,30 kg (a reimportação do IFC do TRSul não dobra o aço).
- A71 (Parte C2, só com ``TR_GABARITO_SFQ_IFC``, senão «pulado»): converte todas as posições do SFQ (66 posições,
  546 conjuntos, 7.438 barras); a lista tem 7.694 barras e 41.591,30 kg; o corte z = 3 vai de 203 a 205 chamadas
  para mais 12 a 16, com os mesmos pontos e a mesma soma por N (salvo a troca de N de 28 barras); salva, reabre e
  reimporta: conjuntos mais as barras que sobram dão 7.694.

A exportação usa a janela do ``TRS_EXPORTARIFC`` (``epsg`` e ``arquivo``), não o XRecord ``TRS_BIM_EXPORTAR``:
a automação não cria XRecord (``records_create`` só aceita a coleção ``entities``); ver o relatório.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_armaduras.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> [--tempo 60]

Com ``--casos A28,A40`` roda só esses casos (padrão: todos).

- A20 a A27 (Parte 5B, IFC de saída por conjunto): malha sem peça BIM (A20), grupo IFCELEMENTASSEMBLY pelo nome
  «BL-1» (A21), laje L1 com a malha dentro e vínculo pela posição (A22), edição da malha sem mudança e com o nome
  «L1» (A23), importação do IFC da A22 (A24), a opção «Só as lançadas no TRSul» contra «Todas» (A25), a
  reimportação do próprio IFC no mesmo desenho, com laje, barra, avulsa e malha, sem dobrar o aço (A26), e a
  reimportação do «Só as lançadas» de um desenho com a lista sintética do A1 (A27: nada novo, quadro igual). Os .ifc
  desses casos, e o .ifc da A30, vão ao validador com ``--guardar-ifc``; ``--validar-ifc`` roda o validador (só ele importa o
  IfcOpenShell).
- A28 a A34 (Parte 6E2, 1B e 2B, ``TRS_ARMAR`` no CAD real): pilar P1 armado e rearmado (contagens, caixa de 3 cm, topo, handles, undo, ``TRS_ARMARAPAGAR`` com o pilar selecionado) (A28); salvar, reabrir e rearmar com long_n 3 e estribo_esp 12 (A29); viga V1, laje L1 e muro M1 com a caixa do cobrimento, ``TRS_LISTAFERROS`` e a exportação IFC pelo nome (A30); sapata S1 com arranque do pilar P1 (janela, aviso, topo a 1,30 m e as duas peças independentes) (A31); recusas: clique numa linha, pilar circular, ``TRS_CONJUNTOEDITAR`` numa barra de armação, e salvar, reabrir e desfazer sem nada feito (A32); avisos de detalhamento, brita e cobrimento da sapata (A33, Parte 1B); traspasse calculado, digitado e com o fck da janela na laje e na malha (A34, Parte 2B).
- A40 a A43 (Parte 6C3 r3, ``TRS_ARMAR`` em várias peças): três pilares pela pré-seleção, uma janela «armar 3 pilares», 75 barras, 25 por pilar na caixa dele, seleção vazia no fim, undo e reabrir (A40); sem pré-seleção, com Enter durante o clique, duas ações de seleção, estribo 12 e cancel (A41); um pilar de 0,50 m que não cabe, com a seleção de P3, a porta da frente e a mistura de pilar com sapata (A42); duas sapatas com arranque «Sim», o aviso B, o p_n do clique e a seleção de todos os handles do desenho com o tempo (A43).
- A50 a A54 (Parte 6D2b r2, ``TRS_ARMADURAIFC`` e ``TRS_CONCRETO3D`` no CAD real): IFC gerado em UTM (pilar, viga, parede com janela, laje em L; coordenadas locais e ``ePSet_MapConversion``): S = 54 e V = 12 linhas pela conta das medidas, rodar de novo não duplica, undo (A50); ``TRS_ARMAR`` na aresta do pilar (título, barras na caixa de 3 cm); na viga, «Receita» trocada para parede abre a janela da parede sem gravar, rearmar de volta a viga tira a parede, dois undos (A51); parede com janela (placa): nenhuma barra cruza o vão, barras dos dois lados, ``TRS_ARMARAPAGAR`` pela aresta tira só a parede (A52); salvar, reabrir, rearmar pela barra com estribo guardado, IFC renumerado (aresta antiga «não confere», outro número avisa, o total não dobra, o número novo fica gravado), pilar aumentado e renumerado rearma sem dobrar, e exportação com o grupo «Pilar P1» (A53); só com ``TR_GABARITO_SFQ_IFC`` (senão «pulado»): o IFC do cliente importa e ``TRS_CONCRETO3D`` roda em menos de 20 s com 2 200 arestas, arma laje, parede com vão e parede, e ``TRS_ARMARAPAGAR`` com a seleção de tudo leva menos de 20 s e deixa 0 barras; nada do arquivo sai na saída (A54).
- A60 a A62 (Parte 7C2, ``TRS_ARMADURAPRANCHA`` no CAD): A60, sintético com dois cortes salvo em .dwg, prancha P1 A1
  com PDF: layouts ``TRS-ARM-P1-01``, dois viewports de ``ARMADURA_PRANCHA_JANELA``, o PDF ao lado do .dwg começa com
  ``%PDF-``, as cores de TODAS as camadas são as de antes (com uma ``ARM_CORTE_*`` pintada de outra cor antes de criar,
  que tem de voltar a ela), e um ``undo`` tira os layouts e os viewports. Criada com a folha ``Layout1`` ativa (B3),
  os cortes continuam no modelo e a aba volta a ``Layout1``. A61,
  mesmo desenho: move um viewport 12 mm em x e -7 mm em y, ``TRS_ARMADURAPRANCHAREFAZER`` «Todas» mantém o viewport
  no lugar novo; salva, reabre e refaz de novo com a mesma contagem; com a folha ``TRS-ARM-P1-01`` ativa (``-LAYOUT
  SET``), o refazer «Todas» deixa as entidades dos cortes no Model (mesma quantidade), os viewports nas folhas e a
  aba na folha de antes (B3), e depois volta ao Model; ``TRS_ARMADURAPRANCHAAPAGAR`` tira os layouts e
  os viewports e deixa os cortes. Antes disso, ``-LAYOUT COPY`` da folha (``COPIA-P1-01``): o refazer e o apagar
  deixam a cópia intacta (mesmos handles). A62, só com ``TR_GABARITO_SFQ_IFC`` (senão «pulado»): corte em planta z = 3
  do modelo inteiro, prancha P1 A1 com PDF (corte 1:50), P2 A3 com um segundo corte igual em 1:100, cada uma em menos
  de 30 s; e P3 A3 com o corte 1:50 tem de dar «não cabe» com os handles do corte iguais. Com ``--guardar-pranchas PASTA`` os
  .dwg e .pdf desses casos vão para a pasta, fora do repositório.
- A69 (Parte 8A, ``TRS_BARRA`` com o formato Livre, polilinha aberta = eixo da barra): num desenho novo, a polilinha
  aberta de 5 lados (cinco_lados do protótipo / 100, Ø20, peça 1 m, quantidade 4) em corte vertical com R, A e B:
  4 Polyline3D CONJUNTO em ARM_20.0, mensagem «4 × Livre Ø20 CA-50, cotas 33 × 179 × 70 × 76 × 265 cm, C = 599,55 cm»,
  sem aviso, pontas no lugar real a 1e-6 m da conta do protótipo; move o último vértice para y 47,50 e edita a barra:
  cotas 287 cm e C = 621,55 cm, pontas de novo conferidas; recusas: polilinha fechada, gancho e por cotas, sem barra
  nova.
Cada caso imprime ``ok`` com a evidência, ``pulado`` ou ``FALHOU`` com o motivo; sai 0 só se nenhum caso
falhou. Só biblioteca padrão. Código de saída 1 também quando a conversa com a base se perde.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True  # não deixa ``__pycache__`` em civil/scripts

import argparse
import collections
import json
import math
import os
import queue
import re
import shutil
import subprocess
import tempfile
import threading
import time
import zlib
from collections.abc import Callable
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
EIXOS_IFC = RAIZ_CIVIL / "crates" / "aco_lista" / "tests" / "dados" / "eixos_sintetico.ifc"
VAR_SFQ = "TR_GABARITO_SFQ_IFC"
SFQ_BARRAS = 7694
LIMITE_IMPORTAR_S = 20.0
CLIENTE = "ci"  # dono dos comandos de janela (start e action com este client_id)
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
PRAZO_JANELA = 5.0
PRAZO_COMANDO = 300.0  # teto de espera por um comando de importação ou exportação
COMANDO_IFC = "TRS_ARMADURAIFC"
TITULO_IFC = "TRSul: importar armaduras IFC"
COMANDO_PILAR = "TRS_PILAR"
TITULO_PILAR = "TRSul BIM: Pilar 3D"
COMANDO_EXPORTAR = "TRS_EXPORTARIFC"
TITULO_EXPORTAR = "TRSul BIM: exportar IFC"
EPSG = "31982"
GUID = re.compile(r"'[0-9A-Za-z_$]{22}'")
NUMERO_STEP = re.compile(r"#\d+")
CARIMBO = re.compile(r"\b1\d{9}\b")
RESUMO_IMPORTACAO = re.compile(r"(\d+) posições \((\d+) casaram, (\d+) novas, (\d+) saíram\), (\d+) barras")


class Interrompido(Exception):
    """A conversa com a base se perdeu; os casos seguintes não seriam confiáveis."""


class Falha(Exception):
    """Um caso não se confirmou; a mensagem diz o motivo, em português."""


class Pulado(Exception):
    """Um caso não roda neste ambiente (falta a variável com o arquivo de cliente)."""


class Base:
    """Um processo ``--serve`` com a biblioteca do plugin embarcada."""

    def __init__(self, bin_base: Path, lib: Path, tmp: Path, stderr_path: Path, tempo: float):
        pasta = tmp / "plugins" / "br.trsul.civil"
        pasta.mkdir(parents=True)
        shutil.copyfile(PLUGIN_TOML, pasta / "plugin.toml")
        shutil.copyfile(lib, pasta / lib.name)
        home = tmp / "home"
        home.mkdir(exist_ok=True)
        self.stderr_path = stderr_path
        self.tempo = tempo
        env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(home / ".config"),
                   OCS_BUNDLED_PLUGINS_DIR=str(tmp / "plugins"))
        self._stderr = open(stderr_path, "w", encoding="utf-8")
        self._proc = subprocess.Popen(
            [str(bin_base), "--serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=self._stderr, env=env, text=True, encoding="utf-8", errors="replace")
        self._fila: queue.Queue = queue.Queue()
        threading.Thread(target=self._ler, daemon=True).start()
        self._n = 0
        cabecalho = self._proxima(tempo)
        if cabecalho is None or cabecalho is SEM_PRAZO:
            self.fecha()
            raise Interrompido("a base não mandou o cabeçalho")

    def _ler(self) -> None:
        for linha in self._proc.stdout:  # type: ignore[union-attr]
            self._fila.put(linha)
        self._fila.put(None)

    def _proxima(self, prazo: float):
        try:
            return self._fila.get(timeout=prazo)
        except queue.Empty:
            return SEM_PRAZO

    def pede(self, rotulo: str, req: dict, envelope: bool = False) -> dict:
        """Envia ``req`` e devolve a resposta JSON. Conversa perdida levanta ``Interrompido``.

        Com ``envelope=True`` acrescenta ``protocol`` e ``request_id`` (exigido por ``state``,
        ``history``, ``start``, ``save``, ``open`` e pelas ``action`` de janela).
        """
        if envelope:
            self._n += 1
            req = {"protocol": 1, "request_id": f"p{self._n}", **req}
        try:
            self._proc.stdin.write(json.dumps(req, ensure_ascii=False) + "\n")  # type: ignore[union-attr]
            self._proc.stdin.flush()  # type: ignore[union-attr]
        except (BrokenPipeError, OSError) as erro:
            raise Interrompido(f"{rotulo}: não foi possível enviar ({erro})") from erro
        prazo_fim = time.monotonic() + self.tempo
        while True:
            restante = max(prazo_fim - time.monotonic(), 0.0)
            linha = self._proxima(restante)
            if linha is None:
                raise Interrompido(f"{rotulo}: o processo da base saiu (código {self._proc.poll()})")
            if linha is SEM_PRAZO:
                raise Interrompido(f"{rotulo}: sem resposta em {self.tempo:g} s")
            try:
                return json.loads(linha)
            except json.JSONDecodeError:
                if time.monotonic() >= prazo_fim:
                    raise Interrompido(f"{rotulo}: linha que não é JSON até o prazo")

    def fecha(self) -> None:
        try:
            self._proc.stdin.close()  # type: ignore[union-attr]
        except OSError:
            pass
        try:
            self._proc.wait(timeout=PRAZO_ENCERRAR)
        except subprocess.TimeoutExpired:
            self._proc.kill()
            self._proc.wait()
        self._stderr.close()


SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo


def procura_chave(obj, chave: str):
    """Primeiro valor não nulo da chave ``chave`` em ``obj`` (em profundidade), ou ``None``."""
    if isinstance(obj, dict):
        if obj.get(chave) is not None:
            return obj[chave]
        for v in obj.values():
            achado = procura_chave(v, chave)
            if achado is not None:
                return achado
    elif isinstance(obj, list):
        for v in obj:
            achado = procura_chave(v, chave)
            if achado is not None:
                return achado
    return None


def janela_aberta(base: Base) -> bool:
    estado = base.pede("state (janela)", {"op": "state"}, envelope=True) or {}
    return procura_chave(estado, "plugin_dialog") is not None


def titulo_da_janela(base: Base) -> str | None:
    estado = base.pede("state (titulo)", {"op": "state"}, envelope=True) or {}
    dialogo = procura_chave(estado, "plugin_dialog")
    titulo = procura_chave(dialogo, "title") if dialogo is not None else None
    return titulo if isinstance(titulo, str) else None


def espera_titulo(base: Base, titulo: str, prazo: float) -> bool:
    fim = time.monotonic() + prazo
    while True:
        if titulo_da_janela(base) == titulo:
            return True
        if time.monotonic() >= fim:
            return False
        time.sleep(0.25)


def doc_id(base: Base) -> int | None:
    estado = base.pede("state (document_id)", {"op": "state"}, envelope=True) or {}
    doc = procura_chave(estado, "document_id")
    return doc if isinstance(doc, int) else None


def estado_documento(base: Base) -> dict:
    """``documents[0]`` do ``state``: traz ``dirty`` e ``revision`` do desenho."""
    estado = base.pede("state (documento)", {"op": "state"}, envelope=True) or {}
    documentos = procura_chave(estado, "documents")
    if not isinstance(documentos, list) or not documentos or not isinstance(documentos[0], dict):
        raise Falha(f"o state não traz documents: {json.dumps(estado, ensure_ascii=False)[:300]}")
    return documentos[0]


def tem_documento_em(base: Base, caminho: Path) -> bool:
    estado = base.pede("state (caminho)", {"op": "state"}, envelope=True) or {}
    documentos = procura_chave(estado, "documents")
    return isinstance(documentos, list) and any(
        isinstance(d, dict) and d.get("path") == str(caminho) for d in documentos)


def historico(base: Base) -> list[str]:
    resposta = base.pede("history", {"op": "history"}, envelope=True) or {}
    return [str(e.get("text", "")) for e in resposta.get("entries", [])]


def novas(antes: list[str], depois: list[str]) -> list[str]:
    """Linhas de ``depois`` que não estavam em ``antes`` (sobreposição do fim de ``antes``)."""
    for k in range(len(antes) + 1):
        resto = antes[k:]
        if depois[: len(resto)] == resto:
            return depois[len(resto):]
    return depois


def espera_texto(base: Base, antes: list[str], trechos: str | tuple[str, ...], prazo: float) -> str:
    """Espera no history uma linha nova que contenha algum dos ``trechos``; devolve a linha.

    As linhas de informação vêm com um prefixo (``ⓘ``): o teste é por trecho, nunca por início.
    """
    if isinstance(trechos, str):
        trechos = (trechos,)
    fim = time.monotonic() + prazo
    while True:
        for texto in novas(antes, historico(base)):
            if any(trecho in texto for trecho in trechos):
                return texto
        if time.monotonic() >= fim:
            raise Falha(f"o history não trouxe {' ou '.join(repr(t) for t in trechos)} em {prazo:g} s")
        time.sleep(0.25)


def exige(textos: list[str], trecho: str) -> str:
    for texto in textos:
        if trecho in texto:
            return texto
    raise Falha(f"o history não mostrou «{trecho}»")


def sucesso(resposta: dict, rotulo: str) -> None:
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} respondeu sem ok: {json.dumps(resposta, ensure_ascii=False)[:200]}")


def novo(base: Base) -> None:
    sucesso(base.pede("new", {"op": "new"}), "new")


def salva(base: Base, dwg: Path) -> float:
    """Salva o desenho em ``dwg``; devolve o tempo gasto."""
    req: dict = {"op": "save", "path": str(dwg)}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    inicio = time.monotonic()
    sucesso(base.pede(f"save {dwg.name}", req, envelope=True), "save")
    decorrido = time.monotonic() - inicio
    if not dwg.is_file():
        raise Falha(f"o desenho não foi salvo em {dwg}")
    return decorrido


def copia_para_reabrir(dwg: Path) -> Path:
    """Cópia byte a byte do .dwg salvo. A base recusa abrir o arquivo que a aba salva ainda mantém
    aberto (trava de edição), e a automação não fecha documento; a cópia é o mesmo desenho gravado."""
    copia = dwg.with_name(f"reaberto-{dwg.name}")
    shutil.copyfile(dwg, copia)
    return copia


def abre(base: Base, dwg: Path) -> float:
    """Abre o .dwg salvo; devolve o tempo gasto. Confere que o documento aberto tem esse caminho."""
    inicio = time.monotonic()
    sucesso(base.pede(f"open {dwg.name}", {"op": "open", "path": str(dwg)}, envelope=True), "open")
    decorrido = time.monotonic() - inicio
    if not tem_documento_em(base, dwg):
        raise Falha(f"o open não trouxe o desenho {dwg.name} entre os documentos")
    return decorrido


def manda_acao(base: Base, valor: str) -> dict:
    """Manda uma ação ``plugin_dialog`` com o cliente ``ci`` e devolve a resposta, sem julgá-la."""
    req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    return base.pede(f"action {valor}", req, envelope=True)


def acao(base: Base, valor: str) -> None:
    """Manda uma ação ``plugin_dialog`` com o cliente ``ci``; a base tem de aceitar."""
    resposta = manda_acao(base, valor)
    if resposta.get("ok") is not True:
        raise Falha(f"a janela não aceitou «{valor}»: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def abre_comando(base: Base, comando: str) -> None:
    inicio: dict = {"op": "start", "cmd": comando, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        inicio["document_id"] = doc
    base.pede(f"start {comando}", inicio, envelope=True)


def limpa_comando(base: Base) -> None:
    """Antes de cada caso: fecha a janela que um caso que falhou deixou aberta (o ``cancel`` do comando não a fecha)
    e cancela o comando. Não levanta ``Falha``: quem roda os casos conta só as falhas dos casos."""
    if janela_aberta(base):
        manda_acao(base, "cancel")
    # Sem o client_id de quem abriu, a base recusa o cancel («already active») e o caso seguinte não começa.
    req: dict = {"op": "cancel", "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    base.pede("cancel (limpeza)", req, envelope=True)


def fecha_janela_se_aberta(base: Base) -> None:
    if janela_aberta(base):
        acao(base, "cancel")
        raise Falha("uma janela ficou aberta depois do comando")


def importa_ifc(base: Base, ifc: Path) -> tuple[list[str], float]:
    """``TRS_ARMADURAIFC`` com ``ifc`` pela janela. Devolve as linhas novas e o tempo até a mensagem final."""
    antes = historico(base)
    abre_comando(base, COMANDO_IFC)
    if not espera_titulo(base, TITULO_IFC, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_IFC}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"arquivo={ifc}")
    inicio = time.monotonic()
    acao(base, "submit")
    final = espera_texto(base, antes, f"{COMANDO_IFC}: ", PRAZO_COMANDO)
    decorrido = time.monotonic() - inicio
    # «Nada novo a importar» (I6) é um fim normal: o arquivo não traz posição nova e nada é gravado. «O IFC não tem
    # armaduras» é o fim do IFC só de concreto (o concreto do arquivo é gravado e a lista fica como estava).
    if ("posições na lista importada (" not in final and "Nada novo a importar" not in final
            and "o IFC não tem armaduras" not in final):
        raise Falha(f"a importação não deu certo: {final[:300]}")
    fecha_janela_se_aberta(base)
    return novas(antes, historico(base)), decorrido


def cria_pilar(base: Base) -> None:
    """Pilar BIM ``P1`` pelo ``TRS_PILAR`` com os valores padrão da janela."""
    antes = historico(base)
    abre_comando(base, COMANDO_PILAR)
    if not espera_titulo(base, TITULO_PILAR, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_PILAR}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, "submit")
    criado = espera_texto(base, antes, ("`P1`", "TRS_BIM: ", "TRS_PILAR: "), PRAZO_JANELA * 4)
    if "criado" not in criado and "substituído" not in criado:
        raise Falha(f"o pilar não foi criado: {criado[:300]}")
    fecha_janela_se_aberta(base)


def exporta_ifc(base: Base, ifc: Path) -> tuple[str, float]:
    """``TRS_EXPORTARIFC`` pela janela com EPSG e caminho. Devolve o texto do IFC e o tempo até a mensagem."""
    antes = historico(base)
    abre_comando(base, COMANDO_EXPORTAR)
    if not espera_titulo(base, TITULO_EXPORTAR, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_EXPORTAR}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"epsg={EPSG}")
    acao(base, f"arquivo={ifc}")
    inicio = time.monotonic()
    acao(base, "submit")
    final = espera_texto(base, antes, ("TRSul BIM: IFC ", "TRS_EXPORTARIFC: "), PRAZO_COMANDO)
    decorrido = time.monotonic() - inicio
    if "TRSul BIM: IFC " not in final:
        raise Falha(f"a exportação não deu certo: {final[:300]}")
    fecha_janela_se_aberta(base)
    if not ifc.is_file():
        raise Falha(f"o IFC não existe: {ifc}")
    return ifc.read_text(encoding="utf-8"), decorrido


def normaliza_ifc(texto: str) -> collections.Counter:
    """Linhas do IFC como multiconjunto: sem ``FILE_NAME`` (data), GUIDs, números ``#`` e, só em
    ``IFCOWNERHISTORY``, os carimbos de tempo (segundos desde 1970, 10 dígitos)."""
    linhas: collections.Counter = collections.Counter()
    for linha in texto.splitlines():
        if linha.startswith("FILE_NAME("):
            continue
        if "IFCOWNERHISTORY(" in linha:
            linha = CARIMBO.sub("T", linha)
        linhas[NUMERO_STEP.sub("#", GUID.sub("'G'", linha))] += 1
    return linhas


def censura(texto: str, sfq: str | None) -> str:
    """Tira o caminho do arquivo do cliente de qualquer texto impresso."""
    return texto.replace(sfq, "<arquivo do cliente>") if sfq else texto


def a1(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    pasta = tmp / "a1"
    pasta.mkdir()
    ifc = pasta / "eixos.ifc"
    shutil.copyfile(EIXOS_IFC, ifc)
    textos, decorrido = importa_ifc(base, ifc)
    resumo = exige(textos, f"{COMANDO_IFC}: ")
    avisos = [t for t in textos if "aviso: eixo 3D" in t]
    if not any("eixo 3D: 1 conjunto(s) de barras sem eixo legível" in t for t in avisos):
        raise Falha(f"faltou o aviso do B5 (1 conjunto sem eixo): {textos}")
    ctx["a1_ok"] = True
    return f"«{resumo}»; avisos: {' | '.join(a.split('aviso: ', 1)[1] for a in avisos)}; {decorrido:.2f} s"


def a2(base: Base, tmp: Path, ctx: dict) -> str:
    if not ctx.get("a1_ok"):
        raise Falha("a A1 não deixou a lista de armaduras no desenho")
    pasta = tmp / "a2"
    pasta.mkdir()
    dwg = pasta / "armaduras.dwg"
    t_salvar = salva(base, dwg)
    novo(base)
    t_abrir = abre(base, copia_para_reabrir(dwg))
    cria_pilar(base)
    ifc = pasta / "a2.ifc"
    texto, t_exportar = exporta_ifc(base, ifc)
    contagem = texto.count("IFCSWEPTDISKSOLID(")
    if contagem != 5:
        raise Falha(f"{contagem} IFCSWEPTDISKSOLID( no IFC (esperado 5: B1 2, B2 1, B3 1, B4 1)")
    if "IFCMAPCONVERSION(" not in texto:
        raise Falha("o IFC não tem IFCMAPCONVERSION(")
    ctx["a2_ifc"] = texto
    return (f"5 IFCSWEPTDISKSOLID( e IFCMAPCONVERSION( no IFC; salvar {t_salvar:.2f} s, abrir {t_abrir:.2f} s, "
            f"exportar {t_exportar:.2f} s")


def a3(base: Base, tmp: Path, ctx: dict) -> str:
    caminho_sfq = os.environ.get(VAR_SFQ)
    if not caminho_sfq:
        raise Pulado(f"{VAR_SFQ} não definida")
    sfq = Path(caminho_sfq)
    if not sfq.is_file():
        raise Falha("o arquivo indicado por TR_GABARITO_SFQ_IFC não existe")
    pasta = tmp / "a3"
    pasta.mkdir()
    novo(base)
    textos, t_importar = importa_ifc(base, sfq)
    if t_importar >= LIMITE_IMPORTAR_S:
        raise Falha(f"importar levou {t_importar:.2f} s (limite {LIMITE_IMPORTAR_S:g} s)")
    resumo = exige(textos, f"{COMANDO_IFC}: ")
    avisos = [t for t in textos if "aviso: eixo 3D" in t]
    if avisos:
        raise Falha(f"a importação do SFQ trouxe avisos de eixo: {avisos[:3]}")
    cria_pilar(base)
    antes_ifc, t_exp1 = exporta_ifc(base, pasta / "antes-do-salvar.ifc")
    n_antes = antes_ifc.count("IFCSWEPTDISKSOLID(")
    dwg = pasta / "sfq.dwg"
    t_salvar = salva(base, dwg)
    novo(base)
    t_abrir = abre(base, copia_para_reabrir(dwg))
    depois_ifc, t_exp2 = exporta_ifc(base, pasta / "depois-de-abrir.ifc")
    n_depois = depois_ifc.count("IFCSWEPTDISKSOLID(")
    if n_antes != SFQ_BARRAS or n_depois != SFQ_BARRAS:
        raise Falha(f"IFCSWEPTDISKSOLID( antes do salvar {n_antes}, depois de abrir {n_depois} "
                    f"(esperado {SFQ_BARRAS} nas duas)")
    a, b = normaliza_ifc(antes_ifc), normaliza_ifc(depois_ifc)
    sobra, falta = sum((a - b).values()), sum((b - a).values())
    if sobra or falta:
        exemplos = list((a - b).keys())[:2] + list((b - a).keys())[:2]
        raise Falha(f"linhas diferentes entre as exportações: {sobra} só na 1ª, {falta} só na 2ª; "
                    f"exemplos: {[e[:120] for e in exemplos]}")
    ctx["sfq"] = str(sfq)
    return (f"{resumo}; importar {t_importar:.2f} s; exportar antes {t_exp1:.2f} s; salvar {t_salvar:.2f} s; "
            f"abrir {t_abrir:.2f} s; exportar depois {t_exp2:.2f} s; {n_antes} IFCSWEPTDISKSOLID( nas duas; "
            f"0 linhas diferentes (sem FILE_NAME, GUIDs e números #)")


TITULO_3D = "TRSul: barras 3D das armaduras"
COMANDO_3D = "TRS_ARMADURA3D"
LIMITE_3D_S = 20.0
RESUMO_3D = re.compile(r"TRS_ARMADURA3D: (\d+) barras? de (\d+) posiç(?:ão|ões) desenhadas? \((\d+) apagadas?(?:; [^)]*)?\)")
# Eixos das duas barras da N4 no sintético (as mesmas de tests/eixos_ifc.rs, B1); o XRecord grava 4 casas.
N4_EIXOS = [[[10.1, 20.0, 0.5], [10.1, 23.0, 0.5]], [[9.9, 20.0, 0.5], [9.9, 23.0, 0.5]]]
TOL_EIXO = 1e-3
CAMADA_BITOLA = re.compile(r"ARM_\d+\.\d")


def desenha_3d(base: Base, posicoes: str) -> tuple[list[str], float]:
    """``TRS_ARMADURA3D`` com ``posicoes`` pela janela. Devolve as linhas novas e o tempo até a mensagem final."""
    antes = historico(base)
    abre_comando(base, COMANDO_3D)
    if not espera_titulo(base, TITULO_3D, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_3D}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"posicoes={posicoes}")
    inicio = time.monotonic()
    acao(base, "submit")
    final = espera_texto(base, antes, f"{COMANDO_3D}: ", PRAZO_COMANDO)
    decorrido = time.monotonic() - inicio
    fecha_janela_se_aberta(base)
    if not RESUMO_3D.search(final):
        raise Falha(f"o TRS_ARMADURA3D não deu certo: {final[:300]}")
    return novas(antes, historico(base)), decorrido


def resumo_3d(textos: list[str]) -> tuple[int, int, int]:
    """(barras, posições, apagadas) da mensagem final do ``TRS_ARMADURA3D``."""
    for texto in textos:
        m = RESUMO_3D.search(texto)
        if m:
            return int(m.group(1)), int(m.group(2)), int(m.group(3))
    raise Falha(f"o history não trouxe o resumo do {COMANDO_3D}")


def entidades_3d(base: Base) -> list[dict]:
    """Cada ``Polyline3D`` do desenho, como a ``query`` com ``detail: full`` devolve (handle, layer, vértices, XDATA)."""
    resposta = base.pede("query Polyline3D", {"op": "query", "type": "Polyline3D", "detail": "full",
                                             "limit": 100000}) or {}
    lista = procura_chave(resposta, "entities")
    if not isinstance(lista, list):
        raise Falha(f"o query não trouxe entidades: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [e for e in lista if isinstance(e, dict)]


def barras_3d(base: Base) -> dict[str, str]:
    """Handle -> camada de cada ``Polyline3D`` do desenho (``query`` com ``detail: full``)."""
    return {str(e.get("handle")): str(e.get("layer", "")) for e in entidades_3d(base)}


def acha_listas(obj, chave: str):
    """Todas as listas que estão na chave ``chave``, em profundidade."""
    if isinstance(obj, dict):
        for k, v in obj.items():
            if k == chave and isinstance(v, list):
                yield v
            yield from acha_listas(v, chave)
    elif isinstance(obj, list):
        for v in obj:
            yield from acha_listas(v, chave)


def xdata_da_barra(entidade: dict) -> list | None:
    """Valores do XDATA ``ARMADURA_3D`` da barra (``[{"String": ...}, {"Integer16": ...}, {"String": pos}]``)."""
    for valores in acha_listas(entidade, "values"):
        if valores and valores[0] == {"String": "ARMADURA_3D"}:
            return valores
    return None


def _numero(valor) -> float:
    try:
        return float(valor)
    except (TypeError, ValueError):
        raise Falha(f"coordenada de vértice ilegível: {valor!r}")


def confere_n4(entidades: list[dict]) -> str:
    """Confere as barras da N4: são as ``Polyline3D`` com XDATA ``ARMADURA_3D``, versão 1 e posição ``4``. Cada
    uma tem camada ``ARM_12.5`` e os vértices de uma das duas barras do eixo (x, y, z na ordem certa). Levanta
    ``Falha`` se algo não bate."""
    n4 = [e for e in entidades if xdata_da_barra(e) == [{"String": "ARMADURA_3D"}, {"Integer16": 1}, {"String": "4"}]]
    if len(n4) != len(N4_EIXOS):
        raise Falha(f"{len(n4)} Polyline3D da N4 com XDATA ARMADURA_3D/1/4 (esperadas {len(N4_EIXOS)})")
    obtidas = []
    for barra in n4:
        if barra.get("layer") != "ARM_12.5":
            raise Falha(f"barra da N4 na camada {barra.get('layer')!r} (esperado ARM_12.5)")
        vertices = next(acha_listas(barra, "vertices"), None)
        if not vertices:
            raise Falha("barra da N4 sem vértices no query")
        pontos = []
        for v in vertices:
            pos = v.get("position", {}) if isinstance(v, dict) else {}
            pontos.append([_numero(pos.get("x")), _numero(pos.get("y")), _numero(pos.get("z"))])
        obtidas.append(pontos)
    for esperado in N4_EIXOS:
        achou = any(
            len(o) == len(esperado) and all(abs(a - b) <= TOL_EIXO for p, q in zip(o, esperado) for a, b in zip(p, q))
            for o in obtidas
        )
        if not achou:
            raise Falha(f"nenhuma barra da N4 tem o eixo {esperado}; obtidas {obtidas}")
    return f"N4 com {len(n4)} barras em ARM_12.5, vértices de x 10,1 e 9,9 conferidos, XDATA ARMADURA_3D/1/4"


def a4(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    pasta = tmp / "a4"
    pasta.mkdir()
    ifc = pasta / "eixos.ifc"
    shutil.copyfile(EIXOS_IFC, ifc)
    importa_ifc(base, ifc)
    textos, t1 = desenha_3d(base, "*")
    barras, posicoes, apagadas = resumo_3d(textos)
    if barras == 0 or apagadas != 0:
        raise Falha(f"1ª rodada: {barras} barras e {apagadas} apagadas (esperado mais de 0 e nenhuma apagada)")
    entidades = entidades_3d(base)
    primeira = {str(e.get("handle")): str(e.get("layer", "")) for e in entidades}
    if len(primeira) != barras:
        raise Falha(f"o desenho tem {len(primeira)} Polyline3D, a mensagem diz {barras} barras")
    conferencia_n4 = confere_n4(entidades)
    fora = sorted({c for c in primeira.values() if not CAMADA_BITOLA.fullmatch(c)})
    if fora:
        raise Falha(f"camadas fora do padrão ARM_<bitola>: {fora[:3]}")
    camadas = sorted(set(primeira.values()))
    textos2, t2 = desenha_3d(base, "N1")
    barras2, pos2, apagadas2 = resumo_3d(textos2)
    if apagadas2 != barras2 or apagadas2 == 0:
        raise Falha(f"2ª rodada (N1): {apagadas2} apagadas para {barras2} barras (esperado iguais e mais de 0)")
    segunda = barras_3d(base)
    if len(segunda) != barras:
        raise Falha(f"o total mudou de {barras} para {len(segunda)} com N1 (esperado igual: troca, não soma)")
    if set(segunda) == set(primeira):
        raise Falha("a 2ª rodada não trocou as barras de N1")
    base.pede("undo", {"op": "undo"})
    time.sleep(0.5)
    depois_undo = barras_3d(base)
    if set(depois_undo) != set(primeira):
        raise Falha("o undo não desfez a 2ª rodada")
    return (f"{barras} Polyline3D em {posicoes} posições, camadas {', '.join(camadas)}; {conferencia_n4}; 2ª rodada (N1) "
            f"trocou {apagadas2} e manteve o total ({len(segunda)}); undo volta às da 1ª; "
            f"tempos {t1:.2f} s e {t2:.2f} s")


def a5(base: Base, tmp: Path, ctx: dict) -> str:
    caminho_sfq = os.environ.get(VAR_SFQ)
    if not caminho_sfq:
        raise Pulado(f"{VAR_SFQ} não definida")
    sfq = Path(caminho_sfq)
    if not sfq.is_file():
        raise Falha("o arquivo indicado por TR_GABARITO_SFQ_IFC não existe")
    novo(base)
    importa_ifc(base, sfq)
    textos, t3d = desenha_3d(base, "*")
    barras, posicoes, apagadas = resumo_3d(textos)
    if t3d >= LIMITE_3D_S:
        raise Falha(f"TRS_ARMADURA3D levou {t3d:.2f} s (limite {LIMITE_3D_S:g} s)")
    total = len(barras_3d(base))
    if barras != SFQ_BARRAS or total != SFQ_BARRAS:
        raise Falha(f"{barras} barras na mensagem e {total} Polyline3D no desenho (esperado {SFQ_BARRAS} nos dois)")
    return f"{total} Polyline3D (posições {posicoes}); TRS_ARMADURA3D {t3d:.2f} s"


TITULO_CORTE = "TRSul: corte de armaduras"
COMANDO_CORTE = "TRS_ARMADURACORTE"
COMANDO_REFAZER_CORTE = "TRS_ARMADURACORTEREFAZER"
TITULO_REFAZER_CORTE = "TRSul: refazer corte de armaduras"
CLASSE_TEXTO_CORTE = "ARMADURA_CORTE_TEXTO"
CLASSE_TITULO_CORTE = "ARMADURA_CORTE"
RESUMO_CORTE = re.compile(r"desenhado: (\d+) chamadas, (\d+) pontos cortados")
RESUMO_REFEITO = re.compile(r"refeito: (\d+) chamadas, (\d+) pontos cortados")
# Sintético (A6, A7): barras perto de x 10 e y 20 m; a linha A-B corta as barras da N4 e de outras posições.
A_SINTETICO = [10.5, 15.0, 0.0]
B_SINTETICO = [10.5, 25.0, 0.0]
INSERCAO_SINTETICO = [0.0, 0.0, 0.0]
VETOR_MOVER = [3.0, 2.0]  # deslocamento do texto de chamada em A7 (unidades do desenho)
DESLOCAMENTO_CORTE = 50.0  # A7 (I2): o corte inteiro anda 50 m em x antes de refazer
TOL_XY = 1e-3
CHAMADAS_SFQ = (203, 205)  # A8: planta em z = 3 com a janela do modelo inteiro, escala 50
COTA_PLANO_SFQ = "3"
LIMITE_CORTE_S = 20.0


def entrada_ponto(base: Base, ponto: list[float], tolerar_erro: bool = False) -> dict:
    """``input kind=point``: um passo de ponto do comando em curso. Sem ``tolerar_erro``, ``ok: false`` é falha;
    com ele, a resposta volta para quem chamou (o erro de validação do corte vem nesta resposta)."""
    req: dict = {"op": "input", "kind": "point", "point": ponto, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"input point {ponto}", req, envelope=True)
    if resposta.get("ok") is not True and not tolerar_erro:
        raise Falha(f"o ponto {ponto} não foi aceito: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    return resposta


def monta_corte(base: Base, nome: str, a: list[float], b: list[float], insercao: list[float], *,
                tipo: str = "0", escala: str = "50", prof: str = "0,5", cota_planta: str | None = None
                ) -> tuple[str, list[str], float]:
    """``TRS_ARMADURACORTE`` pelos passos: ponto A, ponto B, janela (``tipo`` 0 = vertical, 1 = planta) e
    ponto de inserção. Devolve a mensagem final, as linhas novas e o tempo do ponto de inserção à mensagem."""
    antes = historico(base)
    abre_comando(base, COMANDO_CORTE)
    entrada_ponto(base, a)
    entrada_ponto(base, b)
    if not espera_titulo(base, TITULO_CORTE, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_CORTE}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"nome={nome}")
    acao(base, f"tipo={tipo}")
    acao(base, f"profundidade={prof}")
    acao(base, f"escala={escala}")
    if cota_planta is not None:
        acao(base, f"cota_planta={cota_planta}")
    acao(base, "submit")
    time.sleep(0.5)  # o passo de inserção entra depois do submit
    inicio = time.monotonic()
    resposta = entrada_ponto(base, insercao, tolerar_erro=True)
    if resposta.get("ok") is not True:
        # o corte valida no ponto de inserção: o erro (nome repetido, janela sem área...) vem na resposta
        decorrido = time.monotonic() - inicio
        fecha_janela_se_aberta(base)
        return str(resposta.get("error", "")), novas(antes, historico(base)), decorrido
    final = espera_texto(base, antes, ("desenhado:", "já existe", "janela sem área", "informe as duas",
                                       "é interno", "nenhuma lista"), PRAZO_COMANDO)
    decorrido = time.monotonic() - inicio
    fecha_janela_se_aberta(base)
    return final, novas(antes, historico(base)), decorrido


def entidades_do_tipo(base: Base, tipo: str) -> list[dict]:
    """Todas as entidades do tipo, com ``detail: full`` (XDATA e coordenadas)."""
    resposta = base.pede(f"query {tipo}", {"op": "query", "type": tipo, "detail": "full", "limit": 100000}) or {}
    lista = procura_chave(resposta, "entities")
    if not isinstance(lista, list):
        raise Falha(f"o query de {tipo} não trouxe entidades: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [e for e in lista if isinstance(e, dict)]


def classe_xdata(entidade: dict) -> str | None:
    """Primeiro texto do XDATA da entidade (a classe gravada pelo corte)."""
    for valores in acha_listas(entidade, "values"):
        if valores and isinstance(valores[0], dict) and "String" in valores[0]:
            return str(valores[0]["String"])
    return None


def textos_do_corte(base: Base) -> list[dict]:
    return [e for e in entidades_do_tipo(base, "Text") if classe_xdata(e) == CLASSE_TEXTO_CORTE]


def coords_xy(entidade: dict) -> tuple[float, float] | None:
    """(x, y) do primeiro ponto ``{x, y}`` dentro da entidade (a posição do texto no query)."""
    def acha(obj):
        if isinstance(obj, dict):
            if "x" in obj and "y" in obj:
                return obj
            for v in obj.values():
                achado = acha(v)
                if achado is not None:
                    return achado
        elif isinstance(obj, list):
            for v in obj:
                achado = acha(v)
                if achado is not None:
                    return achado
        return None
    ponto = acha(entidade)
    if ponto is None:
        return None
    return _numero(ponto.get("x")), _numero(ponto.get("y"))


def _perto(ponto: tuple[float, float] | None, alvo: tuple[float, float]) -> bool:
    return ponto is not None and abs(ponto[0] - alvo[0]) <= TOL_XY and abs(ponto[1] - alvo[1]) <= TOL_XY


def a6(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    pasta = tmp / "a6"
    pasta.mkdir()
    ifc = pasta / "eixos.ifc"
    shutil.copyfile(EIXOS_IFC, ifc)
    importa_ifc(base, ifc)
    hatch0 = len(entidades_do_tipo(base, "Hatch"))
    texto0 = len(entidades_do_tipo(base, "Text"))
    final, _, t = monta_corte(base, "C6", A_SINTETICO, B_SINTETICO, INSERCAO_SINTETICO)
    m = RESUMO_CORTE.search(final)
    if not m:
        raise Falha(f"o corte não foi desenhado: {final[:300]}")
    chamadas, pontos = int(m.group(1)), int(m.group(2))
    if chamadas == 0:
        raise Falha("o corte do sintético não tem chamadas")
    hatch1 = len(entidades_do_tipo(base, "Hatch"))
    if hatch1 - hatch0 != pontos:
        raise Falha(f"{hatch1 - hatch0} Hatch novas para {pontos} pontos cortados (esperado um por ponto)")
    texto1 = entidades_do_tipo(base, "Text")
    corte = [e for e in texto1 if classe_xdata(e) == CLASSE_TEXTO_CORTE]
    if len(corte) != chamadas:
        raise Falha(f"{len(corte)} textos de chamada para {chamadas} chamadas")
    titulos = [e for e in texto1 if classe_xdata(e) == CLASSE_TITULO_CORTE]
    if len(titulos) != 1:
        raise Falha(f"{len(titulos)} títulos do corte (esperado 1)")
    if len(texto1) - texto0 != chamadas + 1:
        raise Falha(f"{len(texto1) - texto0} Text novos (esperado {chamadas} de chamada e 1 de título)")
    repetido, _, _ = monta_corte(base, "C6", A_SINTETICO, B_SINTETICO, INSERCAO_SINTETICO)
    if "já existe" not in repetido:
        raise Falha(f"nome repetido não deu erro: {repetido[:200]}")
    sem_area, _, _ = monta_corte(base, "P6", A_SINTETICO, [10.5, 25.0, 0.0], INSERCAO_SINTETICO, tipo="1")
    if "janela sem área" not in sem_area:
        raise Falha(f"janela sem área não deu erro: {sem_area[:200]}")
    if len(entidades_do_tipo(base, "Hatch")) != hatch1 or len(entidades_do_tipo(base, "Text")) != len(texto1):
        raise Falha("um corte com erro mudou o desenho")
    base.pede("undo", {"op": "undo"})
    time.sleep(0.5)
    if len(entidades_do_tipo(base, "Hatch")) != hatch0 or len(entidades_do_tipo(base, "Text")) != texto0:
        raise Falha("o undo não desfez o corte inteiro")
    return (f"{chamadas} chamadas e {pontos} pontos: {hatch1 - hatch0} Hatch, {len(corte)} textos de chamada e 1 de "
            f"título; nome repetido e janela sem área dão erro sem mudar o desenho; undo volta a {hatch0} Hatch e "
            f"{texto0} Text; corte {t:.2f} s")


def refaz_corte(base: Base, escolha: str) -> tuple[str, list[str]]:
    """``TRS_ARMADURACORTEREFAZER`` com a escolha do corte (``Todos`` por padrão). Devolve a mensagem final
    e as linhas novas."""
    antes = historico(base)
    abre_comando(base, COMANDO_REFAZER_CORTE)
    if not espera_titulo(base, TITULO_REFAZER_CORTE, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_REFAZER_CORTE}» não abriu em {PRAZO_JANELA:g} s")
    if escolha != "Todos":
        acao(base, f"corte={escolha}")
    acao(base, "submit")
    final = espera_texto(base, antes, ("refeito:", "nenhum corte gravado", "é interno"), PRAZO_COMANDO)
    time.sleep(0.3)
    fecha_janela_se_aberta(base)
    return final, novas(antes, historico(base))


def a7(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    pasta = tmp / "a7"
    pasta.mkdir()
    ifc = pasta / "eixos.ifc"
    shutil.copyfile(EIXOS_IFC, ifc)
    importa_ifc(base, ifc)
    final, _, _ = monta_corte(base, "C7", A_SINTETICO, B_SINTETICO, INSERCAO_SINTETICO)
    if not RESUMO_CORTE.search(final):
        raise Falha(f"o corte não foi desenhado: {final[:300]}")
    textos = textos_do_corte(base)
    if not textos:
        raise Falha("o corte não deixou textos de chamada para mover")
    alvo = textos[0]
    handle = str(alvo.get("handle"))
    xy0 = coords_xy(alvo)
    if xy0 is None:
        raise Falha("o query não trouxe a posição do texto de chamada")
    req: dict = {"op": "entities_transform", "handles": [handle], "action": "move", "vector": VETOR_MOVER}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede("entities_transform (mover texto)", req, envelope=True)
    if resposta.get("ok") is not True:
        raise Pulado("a automação não move entidade (entities_transform recusou): "
                     f"{json.dumps(resposta, ensure_ascii=False)[:200]}")
    movido = [e for e in entidades_do_tipo(base, "Text") if str(e.get("handle")) == handle]
    xy1 = coords_xy(movido[0]) if movido else None
    alvo_xy = (xy0[0] + VETOR_MOVER[0], xy0[1] + VETOR_MOVER[1])
    if xy1 is None or abs(xy1[0] - alvo_xy[0]) > TOL_XY or abs(xy1[1] - alvo_xy[1]) > TOL_XY:
        raise Falha(f"o texto não foi movido para {alvo_xy} (ficou em {xy1})")
    antes_refazer = len(textos)
    final_r, linhas = refaz_corte(base, "Todos")
    if "refeito:" not in final_r:
        raise Falha(f"o TRS_ARMADURACORTEREFAZER não refez: {final_r[:300]}")
    if not any("mantido" in linha for linha in linhas):
        raise Falha("o refazer não avisou que manteve o texto movido")
    depois = textos_do_corte(base)
    if len(depois) != antes_refazer:
        raise Falha(f"o refazer mudou a quantidade de chamadas de {antes_refazer} para {len(depois)}")
    if not any(_perto(coords_xy(e), alvo_xy) for e in depois):
        raise Falha(f"depois do refazer não há texto em {alvo_xy}: o texto movido voltou à posição original")
    resumo_1 = (f"texto movido {VETOR_MOVER} mantido na posição depois do TRS_ARMADURACORTEREFAZER; "
                f"{len(depois)} textos de chamada iguais; {final_r[final_r.index('refeito'):][:90]}")
    return (resumo_1 + "; " + a7_corte_inteiro(base) + "; " + a7_so_titulo(base) + "; "
            + a7_textos_e_corte_inteiro(base))


def handles_do_corte(base: Base, nome: str) -> list[str]:
    """Handles de todas as entidades do corte ``nome`` (XDATA ``ARMADURA_CORTE*`` com esse nome)."""
    saida: list[str] = []
    for tipo in ("Hatch", "Text", "Line", "Polyline", "LwPolyline", "Circle"):
        try:
            ents = entidades_do_tipo(base, tipo)
        except Falha:
            continue
        for e in ents:
            classe = classe_xdata(e)
            if not (classe and classe.startswith("ARMADURA_CORTE")):
                continue
            vals = next(iter(acha_listas(e, "values")), [])
            n = vals[2].get("String") if len(vals) > 2 and isinstance(vals[2], dict) else None
            if n == nome:
                saida.append(str(e.get("handle")))
    # O query de "Polyline" também traz as LwPolyline: cada handle entra uma vez só.
    return list(dict.fromkeys(saida))


def textos_do_nome_com_handle(base: Base, nome: str) -> list[tuple[str, tuple[float, float]]]:
    """Handle e posição dos textos de chamada (``ARMADURA_CORTE_TEXTO``) do corte ``nome``."""
    saida: list[tuple[str, tuple[float, float]]] = []
    for e in entidades_do_tipo(base, "Text"):
        if classe_xdata(e) != "ARMADURA_CORTE_TEXTO":
            continue
        vals = next(iter(acha_listas(e, "values")), [])
        n = vals[2].get("String") if len(vals) > 2 and isinstance(vals[2], dict) else None
        xy = coords_xy(e)
        if n == nome and xy is not None:
            saida.append((str(e.get("handle")), xy))
    return saida


def textos_do_nome(base: Base, nome: str) -> list[tuple[float, float]]:
    """Posições dos textos de chamada (``ARMADURA_CORTE_TEXTO``) do corte ``nome``."""
    return [xy for _, xy in textos_do_nome_com_handle(base, nome)]


def a7_corte_inteiro(base: Base) -> str:
    """A7, segunda parte (I2): o usuário move o corte inteiro (todos os handles, com ``entities_transform``
    ``move``) e refaz. O corte fica na inserção nova, os textos acompanham, e nenhum conta como movido."""
    final_m, _, _ = monta_corte(base, "M7", A_SINTETICO, B_SINTETICO, INSERCAO_SINTETICO)
    if not RESUMO_CORTE.search(final_m):
        raise Falha(f"o corte M7 não foi desenhado: {final_m[:300]}")
    hs = handles_do_corte(base, "M7")
    antes = sorted(textos_do_nome(base, "M7"))
    if not hs or not antes:
        raise Falha("o corte M7 não trouxe entidades ou textos de chamada")
    req: dict = {"op": "entities_transform", "handles": hs, "action": "move", "vector": [DESLOCAMENTO_CORTE, 0.0]}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede("entities_transform (mover o corte inteiro)", req, envelope=True)
    if resposta.get("ok") is not True:
        raise Pulado("a automação não move entidade em lote (entities_transform recusou): "
                     f"{json.dumps(resposta, ensure_ascii=False)[:200]}")
    final_r, linhas = refaz_corte(base, "M7")
    if "refeito:" not in final_r:
        raise Falha(f"o refazer do corte movido não refez: {final_r[:300]}")
    if any("sem chamada" in linha for linha in linhas):
        raise Falha(f"o refazer do corte movido deixou textos para trás: {linhas}")
    if any("mantido" in linha for linha in linhas):
        raise Falha(f"o refazer tomou texto do corte movido como movido pelo usuário: {linhas}")
    if not any("deslocado" in linha for linha in linhas):
        raise Falha(f"o refazer não avisou que o corte estava deslocado: {linhas}")
    esperado = sorted((x + DESLOCAMENTO_CORTE, y) for x, y in antes)
    depois = sorted(textos_do_nome(base, "M7"))
    if len(depois) != len(esperado):
        raise Falha(f"o refazer mudou a quantidade de chamadas de {len(esperado)} para {len(depois)}")
    for alvo, ponto in zip(esperado, depois):
        if not _perto(ponto, alvo):
            raise Falha(f"texto do corte movido ficou em {ponto}, esperado {alvo}")
    return (f"corte M7 movido {DESLOCAMENTO_CORTE:g} m com {len(hs)} entidades; o refazer o deixou na posição nova, "
            f"{len(depois)} textos acompanharam e nenhum contou como movido")


def titulo_do_nome(base: Base, nome: str) -> dict | None:
    """Título ``CORTE <nome>``: texto com o carimbo ``ARMADURA_CORTE`` (sem o ``_TEXTO`` das chamadas)."""
    for e in entidades_do_tipo(base, "Text"):
        if classe_xdata(e) != "ARMADURA_CORTE":
            continue
        vals = next(iter(acha_listas(e, "values")), [])
        n = vals[2].get("String") if len(vals) > 2 and isinstance(vals[2], dict) else None
        if n == nome:
            return e
    return None


def linhas_do_nome(base: Base, nome: str) -> list[tuple[float, float]]:
    """Primeiro ponto de cada linha (``Line``) do corte ``nome``, ordenado."""
    saida: list[tuple[float, float]] = []
    for e in entidades_do_tipo(base, "Line"):
        if classe_xdata(e) != "ARMADURA_CORTE":
            continue
        vals = next(iter(acha_listas(e, "values")), [])
        n = vals[2].get("String") if len(vals) > 2 and isinstance(vals[2], dict) else None
        xy = coords_xy(e)
        if n == nome and xy is not None:
            saida.append(xy)
    return sorted(saida)


def a7_so_titulo(base: Base) -> str:
    """A7, terceira parte (I4): o usuário move só o título do corte 2 m e refaz. O título volta ao lugar; as
    linhas e os textos não andam; nenhum texto conta como movido e nada é dito como deslocado."""
    final_t, _, _ = monta_corte(base, "T7", A_SINTETICO, B_SINTETICO, INSERCAO_SINTETICO)
    if not RESUMO_CORTE.search(final_t):
        raise Falha(f"o corte T7 não foi desenhado: {final_t[:300]}")
    titulo = titulo_do_nome(base, "T7")
    if titulo is None:
        raise Falha("o corte T7 não tem título")
    h = str(titulo.get("handle"))
    xy0 = coords_xy(titulo)
    if xy0 is None:
        raise Falha("o query não trouxe a posição do título")
    textos_antes = sorted(textos_do_nome(base, "T7"))
    linhas_antes = linhas_do_nome(base, "T7")
    if not textos_antes or not linhas_antes:
        raise Falha("o corte T7 não trouxe textos de chamada ou linhas")
    req: dict = {"op": "entities_transform", "handles": [h], "action": "move", "vector": [2.0, 0.0]}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede("entities_transform (mover só o título)", req, envelope=True)
    if resposta.get("ok") is not True:
        raise Pulado("a automação não move entidade (entities_transform recusou): "
                     f"{json.dumps(resposta, ensure_ascii=False)[:200]}")
    movido = titulo_do_nome(base, "T7")
    xy1 = coords_xy(movido) if movido else None
    if xy1 is None or not _perto(xy1, (xy0[0] + 2.0, xy0[1])):
        raise Falha(f"o título não foi movido 2 m (ficou em {xy1})")
    final_r, linhas = refaz_corte(base, "T7")
    if "refeito:" not in final_r:
        raise Falha(f"o TRS_ARMADURACORTEREFAZER não refez o T7: {final_r[:300]}")
    if any("deslocado" in linha for linha in linhas):
        raise Falha(f"o refazer disse que o corte estava deslocado, mas só o título foi movido: {linhas}")
    if any("mantido" in linha or "sem chamada" in linha for linha in linhas):
        raise Falha(f"o refazer tratou textos como movidos, sem o usuário ter movido nenhum: {linhas}")
    volta = titulo_do_nome(base, "T7")
    xy2 = coords_xy(volta) if volta else None
    if xy2 is None or not _perto(xy2, xy0):
        raise Falha(f"o título não voltou ao lugar: ficou em {xy2}, esperado {xy0}")
    depois = sorted(textos_do_nome(base, "T7"))
    if len(depois) != len(textos_antes) or any(not _perto(p, q) for p, q in zip(depois, textos_antes)):
        raise Falha(f"os textos do T7 saíram do lugar: {depois} ≠ {textos_antes}")
    linhas_depois = linhas_do_nome(base, "T7")
    if len(linhas_depois) != len(linhas_antes) or any(not _perto(p, q) for p, q in zip(linhas_depois, linhas_antes)):
        raise Falha("as linhas do T7 andaram com o título")
    return (f"corte T7 com só o título movido 2 m: o refazer o devolveu ao lugar, {len(depois)} textos e "
            f"{len(linhas_depois)} linhas no lugar, sem 'deslocado' nem texto contado como movido")


def a7_textos_e_corte_inteiro(base: Base) -> str:
    """A7, quarta parte (I6, S13): num corte novo, move 3 textos de chamada (0; 1) e refaz; depois move todos
    os handles do corte 50 m em x e refaz. O corte e o título vão para +50; nenhum texto fica para trás; os 3
    textos seguem com o desvio deles; o refazer diz «3 textos movidos mantidos»."""
    final_m, _, _ = monta_corte(base, "S13", A_SINTETICO, B_SINTETICO, INSERCAO_SINTETICO)
    if not RESUMO_CORTE.search(final_m):
        raise Falha(f"o corte S13 não foi desenhado: {final_m[:300]}")
    alvos = textos_do_nome_com_handle(base, "S13")
    if len(alvos) < 3:
        raise Falha(f"o corte S13 tem {len(alvos)} textos de chamada; precisa de 3 para o caso")
    titulo0 = titulo_do_nome(base, "S13")
    xy_titulo0 = coords_xy(titulo0) if titulo0 else None
    if xy_titulo0 is None:
        raise Falha("o corte S13 não tem título com posição")
    for handle, _ in alvos[:3]:
        resposta = move_entidades(base, "mover texto de chamada", [handle], [0.0, 1.0])
        if resposta.get("ok") is not True:
            raise Pulado("a automação não move entidade (entities_transform recusou): "
                         f"{json.dumps(resposta, ensure_ascii=False)[:200]}")
    final_1, linhas_1 = refaz_corte(base, "S13")
    if "refeito:" not in final_1:
        raise Falha(f"o refazer do S13 não refez na 1ª vez: {final_1[:300]}")
    if not any("3 textos movidos mantidos" in linha for linha in linhas_1):
        raise Falha(f"o refazer não manteve os 3 textos movidos: {linhas_1}")
    antes = sorted(textos_do_nome(base, "S13"))
    hs = handles_do_corte(base, "S13")
    resposta = move_entidades(base, "mover o corte S13 inteiro", hs, [DESLOCAMENTO_CORTE, 0.0])
    if resposta.get("ok") is not True:
        raise Pulado("a automação não move entidade em lote (entities_transform recusou): "
                     f"{json.dumps(resposta, ensure_ascii=False)[:200]}")
    final_2, linhas_2 = refaz_corte(base, "S13")
    if "refeito:" not in final_2:
        raise Falha(f"o refazer do S13 não refez depois do corte movido: {final_2[:300]}")
    if any("sem chamada" in linha for linha in linhas_2):
        raise Falha(f"o refazer do S13 deixou texto para trás: {linhas_2}")
    if not any("deslocado" in linha for linha in linhas_2):
        raise Falha(f"o refazer do S13 não avisou que o corte estava deslocado: {linhas_2}")
    if not any("3 textos movidos mantidos" in linha for linha in linhas_2):
        raise Falha(f"o refazer do S13 não disse «3 textos movidos mantidos»: {linhas_2}")
    titulo1 = titulo_do_nome(base, "S13")
    xy_titulo1 = coords_xy(titulo1) if titulo1 else None
    if xy_titulo1 is None or not _perto(xy_titulo1, (xy_titulo0[0] + DESLOCAMENTO_CORTE, xy_titulo0[1])):
        raise Falha(f"o título do S13 ficou em {xy_titulo1}, esperado +{DESLOCAMENTO_CORTE:g} m em x")
    esperado = sorted((x + DESLOCAMENTO_CORTE, y) for x, y in antes)
    depois = sorted(textos_do_nome(base, "S13"))
    if len(depois) != len(esperado):
        raise Falha(f"o refazer do S13 mudou a quantidade de chamadas de {len(esperado)} para {len(depois)}")
    for alvo, ponto in zip(esperado, depois):
        if not _perto(ponto, alvo):
            raise Falha(f"texto do S13 ficou em {ponto}, esperado {alvo}")
    return (f"corte S13: 3 textos movidos (0; 1) mantidos; corte inteiro +{DESLOCAMENTO_CORTE:g} m em x: "
            f"inserção e título em +{DESLOCAMENTO_CORTE:g} m, {len(depois)} textos sem deixar para trás, "
            "«3 textos movidos mantidos»")


def move_entidades(base: Base, rotulo: str, handles: list[str], vetor: list[float]) -> dict:
    """``entities_transform`` ``move`` com o vetor, nos handles dados; devolve a resposta."""
    req: dict = {"op": "entities_transform", "handles": handles, "action": "move", "vector": vetor}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    return base.pede(f"entities_transform ({rotulo})", req, envelope=True)


def a8(base: Base, tmp: Path, ctx: dict) -> str:
    caminho_sfq = os.environ.get(VAR_SFQ)
    if not caminho_sfq:
        raise Pulado(f"{VAR_SFQ} não definida")
    sfq = Path(caminho_sfq)
    if not sfq.is_file():
        raise Falha("o arquivo indicado por TR_GABARITO_SFQ_IFC não existe")
    novo(base)
    importa_ifc(base, sfq)
    desenha_3d(base, "*")  # só para conhecer a extensão do modelo (vértices das Polyline3D)
    xs: list[float] = []
    ys: list[float] = []
    for e in entidades_3d(base):
        for vertices in acha_listas(e, "vertices"):
            for v in vertices:
                pos = v.get("position", {}) if isinstance(v, dict) else {}
                xs.append(_numero(pos.get("x")))
                ys.append(_numero(pos.get("y")))
    if not xs:
        raise Falha("o modelo não tem vértices para dimensionar a janela")
    a = [min(xs) - 1.0, min(ys) - 1.0, float(COTA_PLANO_SFQ)]
    b = [max(xs) + 1.0, max(ys) + 1.0, float(COTA_PLANO_SFQ)]
    final, _, t = monta_corte(base, "P3", a, b, [max(xs) + 10.0, min(ys), 0.0], tipo="1", escala="50",
                              cota_planta=COTA_PLANO_SFQ)
    m = RESUMO_CORTE.search(final)
    if not m:
        raise Falha(f"o corte do SFQ não foi desenhado: {final[:300]}")
    chamadas = int(m.group(1))
    if not CHAMADAS_SFQ[0] <= chamadas <= CHAMADAS_SFQ[1]:
        raise Falha(f"{chamadas} chamadas (esperado {CHAMADAS_SFQ[0]} a {CHAMADAS_SFQ[1]})")
    if t >= LIMITE_CORTE_S:
        raise Falha(f"TRS_ARMADURACORTE levou {t:.2f} s (limite {LIMITE_CORTE_S:g} s)")
    no_desenho = len(textos_do_corte(base))
    if no_desenho != chamadas:
        raise Falha(f"{no_desenho} textos de chamada no desenho para {chamadas} chamadas")
    pasta = tmp / "a8"
    pasta.mkdir()
    dwg = pasta / "sfq-corte.dwg"
    salva(base, dwg)
    abre(base, copia_para_reabrir(dwg))
    final_r, _ = refaz_corte(base, "Todos")
    mr = RESUMO_REFEITO.search(final_r)
    if not mr:
        raise Falha(f"o TRS_ARMADURACORTEREFAZER depois de reabrir não refez: {final_r[:300]}")
    if int(mr.group(1)) != chamadas:
        raise Falha(f"refazer depois de reabrir deu {mr.group(1)} chamadas (antes {chamadas})")
    if len(textos_do_corte(base)) != chamadas:
        raise Falha("depois de reabrir e refazer, a quantidade de textos de chamada mudou")
    return (f"{chamadas} chamadas (planta z = {COTA_PLANO_SFQ}, escala 50) em {t:.2f} s; "
            f"salvo, reaberto e refeito com Todos: {mr.group(1)} chamadas")

COMANDO_BARRA = "TRS_BARRA"
TITULO_BARRA = "TRSul: barra de armadura"
CLASSE_CONJUNTO = "CONJUNTO"
COMANDO_LISTA_FERROS = "TRS_LISTAFERROS"
COMANDO_CONJUNTO_APAGAR = "TRS_CONJUNTOAPAGAR"
# As cotas vão como texto (o campo é Text desde a rodada 2 da 1B): «56», «394», «56». ``modo=1`` é «Por cotas».
CAMPOS_U_N96 = ["modo=1", "formato=2", "aco=0", "bitola=4", "a=56", "b=394", "c=56", "gancho_inicio=0", "gancho_fim=0"]
VERTICES_U_N96 = 22
PRIMEIRO_U_N96 = [10.0, 20.0, 0.0]
ULTIMO_U_N96 = [10.0, 23.9275, 0.0]


def a9(base: Base, tmp: Path, ctx: dict) -> str:
    """A9 (Parte 1B): ``TRS_BARRA`` pela janela (Formato U, CA-50, Ø12,5, 56/394/56, sem ganchos) e ponto (10; 20).
    Confere a mensagem, a ``Polyline3D`` com os vértices e o XDATA ``CONJUNTO``, e um ``undo`` que apaga."""
    novo(base)
    antes = historico(base)
    abre_comando(base, COMANDO_BARRA)
    if not espera_titulo(base, TITULO_BARRA, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_BARRA}» não abriu em {PRAZO_JANELA:g} s")
    for campo in CAMPOS_U_N96:
        acao(base, campo)
    acao(base, "submit")
    time.sleep(0.5)  # o passo de inserção entra depois do submit
    resposta = entrada_ponto(base, [10.0, 20.0, 0.0], tolerar_erro=True)
    if resposta.get("ok") is not True:
        fecha_janela_se_aberta(base)
        raise Falha(f"o ponto não foi aceito: {str(resposta.get('error', ''))[:300]}")
    final = espera_texto(base, antes, ("TRS_BARRA: N", "não é um número", "venceu", "é interno", "recusou"), PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    if "C = 500,28 cm" not in final or "corte 500 cm" not in final:
        raise Falha(f"mensagem final sem C = 500,28 cm e corte 500 cm: {final[:300]}")
    barras = [e for e in entidades_do_tipo(base, "Polyline3D") if classe_xdata(e) == CLASSE_CONJUNTO]
    if len(barras) != 1:
        raise Falha(f"{len(barras)} Polyline3D CONJUNTO (esperada 1)")
    barra = barras[0]
    if barra.get("layer") != "ARM_12.5":
        raise Falha(f"barra na camada {barra.get('layer')!r} (esperado ARM_12.5)")
    vertices = next(acha_listas(barra, "vertices"), None) or []
    pontos = []
    for v in vertices:
        pos = v.get("position", {}) if isinstance(v, dict) else {}
        pontos.append([_numero(pos.get("x")), _numero(pos.get("y")), _numero(pos.get("z"))])
    if len(pontos) != VERTICES_U_N96:
        raise Falha(f"{len(pontos)} vértices (esperados {VERTICES_U_N96})")

    def perto(p: list[float], q: list[float]) -> bool:
        return all(abs(a - b) <= 1e-6 for a, b in zip(p, q))

    if not perto(pontos[0], PRIMEIRO_U_N96):
        raise Falha(f"primeiro vértice {pontos[0]} (esperado {PRIMEIRO_U_N96})")
    if not perto(pontos[-1], ULTIMO_U_N96):
        raise Falha(f"último vértice {pontos[-1]} (esperado {ULTIMO_U_N96})")
    xdata = next((v for v in acha_listas(barra, "values") if v and v[0] == {"String": CLASSE_CONJUNTO}), None)
    esperado = [{"String": CLASSE_CONJUNTO}, {"Integer16": 1}, {"String": "1"}]
    if xdata != esperado:
        raise Falha(f"XDATA {xdata} (esperado {esperado})")
    base.pede("undo", {"op": "undo"})
    time.sleep(0.5)
    restantes = [e for e in entidades_do_tipo(base, "Polyline3D") if classe_xdata(e) == CLASSE_CONJUNTO]
    if restantes:
        raise Falha("o undo não apagou a barra")
    return (f"C = 500,28 cm, corte 500 cm; 1 Polyline3D em ARM_12.5 com {len(pontos)} vértices, "
            f"1º e último conferidos; XDATA CONJUNTO/1/1; undo apaga")


# ───────────────────────── A10 e A11 (Parte 3B2): TRS_BARRA no contorno, lista e apagar conjunto ─────────────────────────

PONTOS_CONTORNO_A10 = [(0.0, 0.0), (4.0, 0.0), (4.0, 0.3), (0.0, 0.3)]  # metros, fechada, elevação 0
CAMPOS_U_CONTORNO = ["modo=0", "formato=2", "aco=0", "bitola=4", "a=56", "b=", "c=56", "gancho_inicio=0",
                     "gancho_fim=0", "cobrimento=5", "peca=3", "espacamento=15", "quantidade="]
CLIQUE_A10 = [4.02, 0.15, 0.0]
N_BARRAS_A10 = 21
VERTICES_CONJUNTO_A10 = 22  # 21 barras de 22 vértices cada (o eixo com arcos em cordas de 10°)
PASSO_Z_A10 = 0.144375
TEXTO_FINAL_A10 = "C = 126,28 cm"
# Segunda passada da A10: o mesmo retângulo no sentido horário, elevação 2, num desenho novo.
PONTOS_CONTORNO_HORARIO_A10 = [(0.0, 0.0), (0.0, 0.3), (4.0, 0.3), (4.0, 0.0)]
ELEVACAO_HORARIO_A10 = 2.0
# Linha do quadro da A11: N, Ø (aparece como «12.5» ou «12,5»), quantidade e C.UNT, na mesma altura (y) e em ordem de x.
LINHA_QUADRO_A10 = (("N1",), ("12.5", "12,5"), ("21",), ("126",))


def extremos_a10(elevacao: float) -> tuple[list[float], list[float], float]:
    """Extremos esperados da barra de menor z (x 3,39; y 0,05625 ou 0,24375; z = elevação + 0,05625) e o z da barra
    de maior z (elevação + 2,94375)."""
    z_menor = elevacao + 0.05625
    return [3.39, 0.05625, z_menor], [3.39, 0.24375, z_menor], elevacao + 2.94375


def cria_polilinha(base: Base, pontos: list[tuple[float, float]], elevacao: float,
                   bulge_ultimo: float = 0.0, fechada: bool = True) -> str:
    """Cria uma ``LwPolyline`` FECHADA (ou ABERTA, com ``fechada=False``) com elevação e bulge do último vértice;
    devolve o handle (port de ``plugin_cava.cria_polilinha``: ``records_create`` com as propriedades serde)."""
    vertices = [{"location": {"x": x, "y": y}, "bulge": bulge_ultimo if i == len(pontos) - 1 else 0.0,
                 "start_width": 0.0, "end_width": 0.0, "vertex_id": 0}
                for i, (x, y) in enumerate(pontos)]
    req: dict = {"op": "records_create", "collection": "entities",
                 "records": [{"type": "LwPolyline",
                              "properties": {"vertices": vertices, "is_closed": fechada, "elevation": elevacao}}],
                 "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede("records_create (polilinha)", req, envelope=True)
    handles = procura_chave(resposta, "handles")
    if resposta.get("ok") is not True or not isinstance(handles, list) or not handles:
        raise Falha(f"polilinha não criada: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    return str(handles[0])


def entrada_comando(base: Base, rotulo: str, **campos) -> None:
    """Um ``input`` com envelope (``kind`` = entity, selection, enter...): sem ``ok`` é falha, com a resposta crua."""
    req: dict = {"op": "input", **campos, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(rotulo, req, envelope=True)
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} não aceito: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def valor_texto(entidade: dict) -> str | None:
    """Texto de uma entidade ``Text`` (chave ``value`` da ``query`` com ``detail: full``)."""
    valor = procura_chave(entidade, "value")
    return valor if isinstance(valor, str) else None


def conjunto_no_desenho(base: Base) -> list[dict]:
    return [e for e in entidades_do_tipo(base, "Polyline3D") if classe_xdata(e) == CLASSE_CONJUNTO]


def vertices_de(entidade: dict) -> list[list[float]]:
    lista = next(acha_listas(entidade, "vertices"), None) or []
    pontos = []
    for v in lista:
        pos = v.get("position", {}) if isinstance(v, dict) else {}
        pontos.append([_numero(pos.get("x")), _numero(pos.get("y")), _numero(pos.get("z"))])
    return pontos


def perto_ponto(p: list[float], q: list[float]) -> bool:
    return all(abs(a - b) <= 1e-6 for a, b in zip(p, q))


def passa_no_contorno(base: Base, pontos: list[tuple[float, float]],
                      elevacao: float, campos: list[str] | None = None,
                      clique: list[float] | None = None) -> tuple[str, list[str], list[dict]]:
    """Uma passada de ``TRS_BARRA`` no modo «No contorno» sobre uma polilinha fechada criada aqui, com o clique no
    lado (4,02; 0,15, ou ``clique``). ``campos`` são os da janela (padrão: a U da A10). Devolve a mensagem final do
    comando, as linhas novas do history e as barras CONJUNTO."""
    h = cria_polilinha(base, pontos, elevacao)
    antes = historico(base)
    abre_comando(base, COMANDO_BARRA)
    if not espera_titulo(base, TITULO_BARRA, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_BARRA}» não abriu em {PRAZO_JANELA:g} s")
    for campo in (CAMPOS_U_CONTORNO if campos is None else campos):
        acao(base, campo)
    acao(base, "submit")
    time.sleep(0.5)  # o passo do clique entra depois do submit
    entrada_comando(base, f"clique no lado (polilinha {h})", kind="entity", handle=h,
                    point=CLIQUE_A10 if clique is None else clique)
    final = espera_texto(base, antes, ("TRS_BARRA: N", "não é um número", "venceu", "é interno", "recusou",
                                       "não cabe", "cotas inválidas", "não serve", "não existe mais",
                                       "não é uma polilinha", "com arco", "alinhados", "fora da faixa",
                                       "cobrimento tem de", "pedido incompleto"), PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    if not entidades_do_tipo(base, "LwPolyline"):
        raise Falha("a polilinha do contorno sumiu")
    return final, novas(antes, historico(base)), conjunto_no_desenho(base)


def confere_contorno_a10(final: str, msgs: list[str], barras: list[dict], elevacao: float) -> str:
    """Confere uma passada da A10: 21 barras CONJUNTO, camada, vértices, XDATA, extremos, z, passo, mensagem, sem
    aviso. Devolve o resumo da passada."""
    if TEXTO_FINAL_A10 not in final or f"{N_BARRAS_A10} ×" not in final or "N1," not in final:
        raise Falha(f"mensagem final sem N1, {N_BARRAS_A10} × e {TEXTO_FINAL_A10}: {final[:300]}")
    if any("aviso" in m for m in msgs):
        raise Falha(f"saiu aviso de folga sem ser esperado: {[m for m in msgs if 'aviso' in m]}")
    if len(barras) != N_BARRAS_A10:
        raise Falha(f"{len(barras)} Polyline3D CONJUNTO (esperadas {N_BARRAS_A10})")
    for b in barras:
        if b.get("layer") != "ARM_12.5":
            raise Falha(f"barra na camada {b.get('layer')!r} (esperado ARM_12.5)")
        if len(vertices_de(b)) != VERTICES_CONJUNTO_A10:
            raise Falha(f"barra com {len(vertices_de(b))} vértices (esperados {VERTICES_CONJUNTO_A10})")
    xdata = next((v for v in acha_listas(barras[0], "values") if v and v[0] == {"String": CLASSE_CONJUNTO}), None)
    if xdata is None or xdata[:2] != [{"String": CLASSE_CONJUNTO}, {"Integer16": 1}] or len(xdata) != 3:
        raise Falha(f"XDATA da barra {xdata} fora do carimbo CONJUNTO/1/<id>")
    ordenadas = sorted(barras, key=lambda b: vertices_de(b)[0][2])
    menor, maior = vertices_de(ordenadas[0]), vertices_de(ordenadas[-1])
    primeiro_menor, ultimo_menor = menor[0], menor[-1]
    primeiro, ultimo, z_maior = extremos_a10(elevacao)
    if not ((perto_ponto(primeiro_menor, primeiro) and perto_ponto(ultimo_menor, ultimo))
            or (perto_ponto(primeiro_menor, ultimo) and perto_ponto(ultimo_menor, primeiro))):
        raise Falha(f"barra de menor z com extremos {primeiro_menor} e {ultimo_menor} "
                    f"(esperados {primeiro} e {ultimo}, em qualquer ordem)")
    if abs(maior[0][2] - z_maior) > 1e-6:
        raise Falha(f"barra de maior z em {maior[0][2]} (esperado {z_maior})")
    zs = [vertices_de(b)[0][2] for b in ordenadas]
    passos = [zs[i + 1] - zs[i] for i in range(len(zs) - 1)]
    if any(abs(p - PASSO_Z_A10) > 1e-6 for p in passos):
        raise Falha(f"passo em z fora de {PASSO_Z_A10}: {passos[:3]}")
    if not any(e.get("handle") is not None for e in barras):
        raise Falha("as barras não trazem handle na query")
    return (f"{len(barras)} Polyline3D CONJUNTO em ARM_12.5, 22 vértices cada; menor z com extremos "
            f"{primeiro_menor} e {ultimo_menor}; maior z {maior[0][2]}; passo {PASSO_Z_A10}; "
            f"mensagem: «{final}»")


def a10(base: Base, tmp: Path, ctx: dict) -> str:
    """A10 (Parte 3B2): ``TRS_BARRA`` no modo «No contorno», nos dois sentidos. Primeira passada anti-horária
    (elevação 0) num desenho novo; segunda, horária (elevação 2), noutro desenho novo, que fica aberto para a A11.
    Cada passada confere 21 barras CONJUNTO, z, vértices, passo, XDATA, ``C = 126,28 cm`` e nenhum aviso."""
    novo(base)
    final, msgs, barras = passa_no_contorno(base, PONTOS_CONTORNO_A10, 0.0)
    anti = confere_contorno_a10(final, msgs, barras, 0.0)
    novo(base)
    final, msgs, barras = passa_no_contorno(base, PONTOS_CONTORNO_HORARIO_A10, ELEVACAO_HORARIO_A10)
    horario = confere_contorno_a10(final, msgs, barras, ELEVACAO_HORARIO_A10)
    return f"anti-horário: {anti}; horário: {horario}"


def linha_do_quadro(pares: list[tuple[str, tuple[float, float] | None]],
                    grupos: tuple[tuple[str, ...], ...] = LINHA_QUADRO_A10) -> str | None:
    """Procura N1, Ø, 21 e 126 na mesma altura (y) e em ordem de x crescente; devolve a linha lida ou None."""
    for texto, ponto in pares:
        if texto != grupos[0][0] or ponto is None:
            continue
        x_atual, y = ponto
        achados = [texto]
        for opcoes in grupos[1:]:
            candidatos = [(p[0], t) for t, p in pares
                          if t in opcoes and p is not None and abs(p[1] - y) <= TOL_XY and p[0] > x_atual]
            if not candidatos:
                break
            x_atual, achado = min(candidatos)
            achados.append(achado)
        else:
            return " | ".join(achados)
    return None


def a11(base: Base, tmp: Path, ctx: dict) -> str:
    """A11 (Parte 3B2), sobre o desenho horário da A10. ``TRS_LISTAFERROS`` mostra N1, Ø, 21 e 126 na mesma linha do
    quadro. ``TRS_CONJUNTOAPAGAR`` com a seleção de uma barra apaga o conjunto inteiro e deixa a polilinha; um undo
    traz as 21. Apagadas as 21 pelo ``entities_delete``, a lista avisa «21 barra(s) no registro e 0 no desenho»;
    o apagar com a seleção limpa tira o conjunto sem barras; a lista então diz que não há lista."""
    barras = conjunto_no_desenho(base)
    if len(barras) != N_BARRAS_A10:
        raise Falha(f"A11 precisa das {N_BARRAS_A10} barras da A10 (há {len(barras)})")
    base.pede(COMANDO_LISTA_FERROS, {"op": "run", "cmd": COMANDO_LISTA_FERROS})
    time.sleep(1.0)
    textos = [e for e in entidades_do_tipo(base, "Text")]
    pares = [(valor_texto(e) or "", coords_xy(e)) for e in textos]
    linha = linha_do_quadro(pares)
    if linha is None:
        raise Falha(f"quadro sem N1, Ø, 21 e 126 na mesma linha em ordem de x (textos: {pares[:20]})")

    antes = historico(base)  # a partir daqui, só o que o apagar escrever
    abre_comando(base, COMANDO_CONJUNTO_APAGAR)
    time.sleep(0.5)
    alvo = barras[0].get("handle")
    if alvo is None:
        raise Falha("a query das barras não trouxe o handle")
    entrada_comando(base, "selecao de uma barra do conjunto", kind="selection", handles=[alvo])
    time.sleep(0.5)
    entrada_comando(base, "enter (apagar)", kind="enter")
    # O prompt do comando também começa com «TRS_CONJUNTOAPAGAR:»: espera o resultado, não o prompt.
    msg = espera_texto(base, antes, ("apagado(s)", "é interno", "venceu", "nenhuma", "não "), PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    if f"1 conjunto(s) apagado(s) (N1), {N_BARRAS_A10} barra(s) do desenho" not in msg:
        raise Falha(f"mensagem do apagar sem 1 conjunto (N1) e {N_BARRAS_A10} barras: {msg[:300]}")
    if conjunto_no_desenho(base):
        raise Falha(f"ainda há {len(conjunto_no_desenho(base))} barras CONJUNTO depois de apagar")
    if not entidades_do_tipo(base, "LwPolyline"):
        raise Falha("a polilinha do contorno sumiu junto com o conjunto")
    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    voltaram = conjunto_no_desenho(base)
    if len(voltaram) != N_BARRAS_A10:
        raise Falha(f"o undo trouxe {len(voltaram)} barras (esperadas {N_BARRAS_A10})")

    # Apaga as 21 fora de comando: o registro fica com 21 e nenhuma no desenho.
    hs = [str(b.get("handle")) for b in voltaram]
    if any(h == "None" for h in hs):
        raise Falha("alguma barra do undo não trouxe handle")
    doc = doc_id(base)
    req: dict = {"op": "entities_delete", "handles": hs, "client_id": CLIENTE}
    if doc is not None:
        req["document_id"] = doc
    apagadas = base.pede("entities_delete (21 barras do conjunto)", req, envelope=True)
    if apagadas.get("ok") is not True or procura_chave(apagadas, "erased") != N_BARRAS_A10:
        raise Falha(f"entities_delete não apagou as {N_BARRAS_A10}: {json.dumps(apagadas, ensure_ascii=False)[:300]}")
    if conjunto_no_desenho(base):
        raise Falha("ainda há barras CONJUNTO depois do entities_delete")

    antes = historico(base)
    base.pede(COMANDO_LISTA_FERROS, {"op": "run", "cmd": COMANDO_LISTA_FERROS})
    time.sleep(1.0)
    avisos = [m for m in novas(antes, historico(base)) if "aviso" in m]
    if not any(f"{N_BARRAS_A10} barra(s) no registro e 0 no desenho" in m for m in avisos):
        raise Falha(f"lista sem o aviso de {N_BARRAS_A10} no registro e 0 no desenho: {avisos}")

    limpa_selecao = {"op": "select", "clear": True}
    doc = doc_id(base)
    if doc is not None:
        limpa_selecao["document_id"] = doc
    base.pede("select (limpar a seleção)", limpa_selecao, envelope=True)
    antes = historico(base)
    abre_comando(base, COMANDO_CONJUNTO_APAGAR)
    time.sleep(0.5)
    entrada_comando(base, "enter (sem seleção)", kind="enter")
    msg_limpa = espera_texto(base, antes, ("sem barras tirado", "nenhuma barra de conjunto", "é interno", "venceu"),
                             PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    if "1 conjunto(s) sem barras tirado(s) do registro (N1)" not in msg_limpa:
        raise Falha(f"o apagar sem seleção não tirou o conjunto sem barras: {msg_limpa[:300]}")

    antes = historico(base)
    base.pede(COMANDO_LISTA_FERROS, {"op": "run", "cmd": COMANDO_LISTA_FERROS})
    msg_vazia = espera_texto(base, antes, ("nenhuma lista de armaduras",), PRAZO_PADRAO)
    return (f"quadro: «{linha}»; TRS_CONJUNTOAPAGAR: «{msg}»; undo traz {len(voltaram)} barras; "
            f"aviso do registro com 0 no desenho; limpeza: «{msg_limpa}»; depois: «{msg_vazia}»")


# ───────────── A12 (Parte 3C): TRS_BARRA em corte vertical, na posição real, e a referência da sessão ─────────────

PONTOS_CORTE_A12 = [(100.0, 50.0), (104.0, 50.0), (104.0, 50.3), (100.0, 50.3)]  # metros: o desenho do corte
ELEVACAO_CORTE_A12 = 7.0  # o corte vertical tem de ignorar a elevação da polilinha
CAMPOS_CORTE_A12 = ["modo=0", "plano=1", "cota_ref=102,5", "formato=2", "aco=0", "bitola=4", "a=56", "b=", "c=56",
                    "gancho_inicio=0", "gancho_fim=0", "cobrimento=5", "peca=3", "espacamento=15", "quantidade="]
CLIQUE_CORTE_A12 = [104.02, 50.15, 0.0]
# R (ponto do desenho do corte), A (lugar real de R na planta) e B (outro ponto da linha de corte, no sentido do +X).
PONTOS_REFERENCIA_A12 = [[100.0, 50.0, 0.0], [650000.0, 7000000.0, 0.0], [650000.0, 7000010.0, 0.0]]
CAMPOS_MESMA_A12 = ["modo=0", "plano=2", "formato=0", "aco=0", "bitola=4", "a=", "b=", "c=", "gancho_inicio=0",
                    "gancho_fim=0", "cobrimento=5", "peca=", "espacamento=15", "quantidade="]
CLIQUE_MESMA_A12 = [102.0, 49.98, 0.0]
N_BARRAS_A12 = 21
TEXTO_SEM_REFERENCIA_A12 = "este desenho ainda não tem referência de corte vertical"
VERTICES_CORTE_A12 = 22
Y_BARRAS_A12 = 7000003.39
Z_BARRAS_A12 = (102.55625, 102.74375)
X_MENOR_A12, X_MAIOR_A12, PASSO_X_A12 = 649997.05625, 649999.94375, 0.144375
RETA_MESMA_A12 = [[650000.0, 7000000.05, 102.55625], [650000.0, 7000003.95, 102.55625]]
TEXTO_CORTE_A12 = "C = 126,28 cm"
TRECHOS_FIM_A12 = ("TRS_BARRA: N", "não é um número", "venceu", "é interno", "recusou", "pedido incompleto",
                   "não cabe", "coincidem", "ponto de referência inválido", "ainda não tem referência", "cotas inválidas",
                   "não existe mais", "não serve", "não é uma polilinha", "com arco", "alinhados", "fora da faixa",
                   "cobrimento tem de")


def perto_valor(a: float, b: float) -> bool:
    return abs(a - b) <= 1e-6


def confere_corte_a12(final: str, msgs: list[str], barras: list[dict]) -> str:
    """Confere a 1ª passada da A12: 21 barras CONJUNTO no plano do corte, x, y e z, passo, mensagem e carimbo."""
    if "N1," not in final or f"{N_BARRAS_A12} × U" not in final or TEXTO_CORTE_A12 not in final:
        raise Falha(f"mensagem final sem N1, {N_BARRAS_A12} × U e {TEXTO_CORTE_A12}: {final[:300]}")
    if any("aviso" in m for m in msgs):
        raise Falha(f"saiu aviso de folga sem ser esperado: {[m for m in msgs if 'aviso' in m]}")
    if len(barras) != N_BARRAS_A12:
        raise Falha(f"{len(barras)} Polyline3D CONJUNTO (esperadas {N_BARRAS_A12})")
    for b in barras:
        if b.get("layer") != "ARM_12.5":
            raise Falha(f"barra na camada {b.get('layer')!r} (esperado ARM_12.5)")
        vs = vertices_de(b)
        if len(vs) != VERTICES_CORTE_A12:
            raise Falha(f"barra com {len(vs)} vértices (esperados {VERTICES_CORTE_A12})")
        x0 = vs[0][0]
        if any(not perto_valor(v[0], x0) for v in vs):
            raise Falha(f"barra com x que não é constante: {[v[0] for v in vs][:3]}")
        if not (perto_valor(vs[0][1], Y_BARRAS_A12) and perto_valor(vs[-1][1], Y_BARRAS_A12)):
            raise Falha(f"extremos fora de y = {Y_BARRAS_A12}: {vs[0]} e {vs[-1]}")
        z1, z2 = sorted([vs[0][2], vs[-1][2]])
        if not (perto_valor(z1, Z_BARRAS_A12[0]) and perto_valor(z2, Z_BARRAS_A12[1])):
            raise Falha(f"extremos com z {z1} e {z2} (esperados {Z_BARRAS_A12}, em qualquer ordem)")
    xdata = next((v for v in acha_listas(barras[0], "values") if v and v[0] == {"String": CLASSE_CONJUNTO}), None)
    if xdata is None or xdata[:2] != [{"String": CLASSE_CONJUNTO}, {"Integer16": 1}] or len(xdata) != 3:
        raise Falha(f"XDATA da barra {xdata} fora do carimbo CONJUNTO/1/<id>")
    xs = sorted(vertices_de(b)[0][0] for b in barras)
    if not (perto_valor(xs[0], X_MENOR_A12) and perto_valor(xs[-1], X_MAIOR_A12)):
        raise Falha(f"x de {xs[0]} a {xs[-1]} (esperado {X_MENOR_A12} a {X_MAIOR_A12})")
    passos = [xs[i + 1] - xs[i] for i in range(len(xs) - 1)]
    if any(not perto_valor(p, PASSO_X_A12) for p in passos):
        raise Falha(f"passo em x fora de {PASSO_X_A12}: {passos[:3]}")
    return (f"{len(barras)} Polyline3D CONJUNTO em ARM_12.5, 22 vértices cada, y = {Y_BARRAS_A12} nos extremos, "
            f"z {Z_BARRAS_A12[0]} e {Z_BARRAS_A12[1]}, x de {xs[0]} a {xs[-1]}, passo {PASSO_X_A12}; "
            f"mensagem: «{final}»")


def a12(base: Base, tmp: Path, ctx: dict) -> str:
    """A12 (Parte 3C): ``TRS_BARRA`` em corte vertical com nova referência (3 pontos e a cota do campo), na posição
    real em 3D; depois «mesma referência» (plano 2) com outra Reta, que usa a referência da 1ª passada."""
    novo(base)
    h = cria_polilinha(base, PONTOS_CORTE_A12, ELEVACAO_CORTE_A12)
    antes = historico(base)
    abre_comando(base, COMANDO_BARRA)
    if not espera_titulo(base, TITULO_BARRA, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_BARRA}» não abriu em {PRAZO_JANELA:g} s")
    for campo in CAMPOS_CORTE_A12:
        acao(base, campo)
    acao(base, "submit")
    time.sleep(0.5)  # o clique no lado entra depois do submit
    entrada_comando(base, f"clique no lado (polilinha {h})", kind="entity", handle=h, point=CLIQUE_CORTE_A12)
    time.sleep(0.5)  # os três pontos entram depois do clique (passo TRS_BARRA_REFERENCIA)
    for ponto in PONTOS_REFERENCIA_A12:
        entrada_ponto(base, ponto)
        time.sleep(0.3)
    final = espera_texto(base, antes, TRECHOS_FIM_A12, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    if not entidades_do_tipo(base, "LwPolyline"):
        raise Falha("a polilinha do corte sumiu")
    resumo = confere_corte_a12(final, novas(antes, historico(base)), conjunto_no_desenho(base))

    antes = historico(base)
    abre_comando(base, COMANDO_BARRA)
    if not espera_titulo(base, TITULO_BARRA, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_BARRA}» não abriu em {PRAZO_JANELA:g} s (2ª passada)")
    for campo in CAMPOS_MESMA_A12:
        acao(base, campo)
    acao(base, "submit")
    time.sleep(0.5)
    entrada_comando(base, f"clique no lado (mesma referência, polilinha {h})", kind="entity", handle=h,
                    point=CLIQUE_MESMA_A12)
    final2 = espera_texto(base, antes, TRECHOS_FIM_A12, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    barras = conjunto_no_desenho(base)
    if "N2," not in final2:
        raise Falha(f"2ª passada sem N2: {final2[:300]}")
    if len(barras) != N_BARRAS_A12 + 1:
        raise Falha(f"{len(barras)} Polyline3D CONJUNTO depois da 2ª passada (esperadas {N_BARRAS_A12 + 1})")
    reta = [b for b in barras if len(vertices_de(b)) == 2]
    if len(reta) != 1:
        raise Falha(f"{len(reta)} barras de 2 vértices (esperada 1, a Reta)")
    p = vertices_de(reta[0])
    if not ((perto_ponto(p[0], RETA_MESMA_A12[0]) and perto_ponto(p[1], RETA_MESMA_A12[1]))
            or (perto_ponto(p[0], RETA_MESMA_A12[1]) and perto_ponto(p[1], RETA_MESMA_A12[0]))):
        raise Falha(f"Reta com extremos {p} (esperados {RETA_MESMA_A12}, em qualquer ordem)")
    # 3ª (item 2 da rodada 2): «mesma referência» num desenho sem referência de corte vertical. O erro sai no passo de
    # inserção, antes do clique, e nada é criado.
    novo(base)
    cria_polilinha(base, PONTOS_CONTORNO_A10, 0.0)
    antes = historico(base)
    abre_comando(base, COMANDO_BARRA)
    if not espera_titulo(base, TITULO_BARRA, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_BARRA}» não abriu em {PRAZO_JANELA:g} s (3ª passada)")
    for campo in CAMPOS_MESMA_A12:
        acao(base, campo)
    # O erro do passo de inserção vem na resposta do ``submit`` (fato F8: ``ok`` falso e o texto em ``error``).
    sem_referencia = submete_e_devolve_erro(base, "plano 2 sem referência")
    fecha_janela_se_aberta(base)
    if TEXTO_SEM_REFERENCIA_A12 not in sem_referencia:
        raise Falha(f"desenho sem referência: resposta sem «{TEXTO_SEM_REFERENCIA_A12}»: {sem_referencia[:300]}")
    if conjunto_no_desenho(base):
        raise Falha("desenho sem referência criou barras")
    return (f"1ª: {resumo}; 2ª («mesma referência»): «{final2}», Reta de {p[0]} a {p[1]}, "
            f"{len(barras)} Polyline3D CONJUNTO no desenho; 3ª (desenho sem referência): «{sem_referencia}», "
            f"nenhuma barra")


# ───────────── A13 (Parte 3D1): TRS_CONJUNTOSINCRONIZAR refaz o conjunto que a edição do desenho desfez ─────────────

COMANDO_SINCRONIZAR = "TRS_CONJUNTOSINCRONIZAR"
CAMADA_TRAVADA_A13 = "ARM_12.5"
N_APAGAR_A13 = 5  # barras apagadas com entities_delete (fora de comando)
N_COPIAR_A13 = 2  # barras copiadas com entities_transform, action copy, deslocamento (0; 1; 0)
DESLOCAMENTO_COPIA_A13 = [0.0, 1.0, 0.0]
DESLOCAMENTO_MOVER_A13 = [0.0, 0.0, 3.0]  # movida em z: o registro a põe de volta
TOTAL_DESENHO_A13 = 18  # 21 - 5 apagadas + 2 copiadas; a movida conta como uma
Z_MENOR_A13, Z_MAIOR_A13 = 0.05625, 2.94375
Y_EXTREMOS_A13 = (0.05625, 0.24375)
RESULTADO_SINCRONIZAR = ("redesenhado(s)", "é interno", "venceu", "nada mudou", "não tem conjuntos")


def pede_transformacao(base: Base, rotulo: str, handles: list[str], acao_: str, vetor: list[float]) -> dict:
    """``entities_transform`` com ``action`` (``copy`` ou ``move``) nos handles dados; a resposta tem de ser ok."""
    req: dict = {"op": "entities_transform", "handles": handles, "action": acao_, "vector": vetor}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"entities_transform {acao_} ({rotulo})", req, envelope=True)
    if resposta.get("ok") is not True:
        raise Falha(f"entities_transform {acao_} ({rotulo}) recusou: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    return resposta


def roda_sincronizar(base: Base) -> str:
    """Roda ``TRS_CONJUNTOSINCRONIZAR`` sem seleção (Enter) e devolve a linha de resultado do history."""
    antes = historico(base)
    abre_comando(base, COMANDO_SINCRONIZAR)
    time.sleep(0.5)
    entrada_comando(base, "enter (sincronizar sem seleção)", kind="enter")
    msg = espera_texto(base, antes, RESULTADO_SINCRONIZAR, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    return msg


def confere_sincronizado_a13(barras: list[dict]) -> None:
    """21 barras CONJUNTO com 22 vértices, o 1º e o último com y em {0.05625; 0.24375} e z de 0.05625 a 2.94375."""
    if len(barras) != N_BARRAS_A10:
        raise Falha(f"{len(barras)} Polyline3D CONJUNTO depois de sincronizar (esperadas {N_BARRAS_A10})")
    zs: list[float] = []
    for b in barras:
        vs = vertices_de(b)
        if len(vs) != VERTICES_CONJUNTO_A10:
            raise Falha(f"barra com {len(vs)} vértices (esperados {VERTICES_CONJUNTO_A10})")
        for v in (vs[0], vs[-1]):
            if not any(abs(v[1] - y) <= 1e-6 for y in Y_EXTREMOS_A13):
                raise Falha(f"vértice com y {v[1]} fora de {Y_EXTREMOS_A13} (cópia ou movida não voltou)")
        zs.extend(v[2] for v in vs)
    if abs(min(zs) - Z_MENOR_A13) > 1e-6 or abs(max(zs) - Z_MAIOR_A13) > 1e-6:
        raise Falha(f"z de {min(zs)} a {max(zs)} (esperado de {Z_MENOR_A13} a {Z_MAIOR_A13})")


def a13(base: Base, tmp: Path, ctx: dict) -> str:
    """A13 (Parte 3D1): desenho novo com o contorno e a U do A10 (21 barras). Apaga 5 com ``entities_delete``, copia
    2 (deslocamento (0; 1; 0)) e move 1 (deslocamento (0; 0; 3)): 18 no desenho. ``TRS_CONJUNTOSINCRONIZAR`` com
    Enter sem seleção redesenha o conjunto: 21 barras, z de 0,05625 a 2,94375, y dos extremos conferidos. Um undo
    volta às 18. Com a camada ARM_12.5 travada, a sincronização não redesenha (recusa de apagar), e as 18 ficam."""
    novo(base)
    final, msgs, barras = passa_no_contorno(base, PONTOS_CONTORNO_A10, 0.0)
    confere_contorno_a10(final, msgs, barras, 0.0)
    hs = [str(b.get("handle")) for b in barras]
    if any(h == "None" for h in hs):
        raise Falha("alguma barra do contorno não trouxe handle")
    doc = doc_id(base)
    apagar: dict = {"op": "entities_delete", "handles": hs[:N_APAGAR_A13], "client_id": CLIENTE}
    if doc is not None:
        apagar["document_id"] = doc
    apagadas = base.pede("entities_delete (5 barras do conjunto)", apagar, envelope=True)
    if apagadas.get("ok") is not True or procura_chave(apagadas, "erased") != N_APAGAR_A13:
        raise Falha(f"entities_delete não apagou as {N_APAGAR_A13}: {json.dumps(apagadas, ensure_ascii=False)[:300]}")
    restantes = [str(b.get("handle")) for b in conjunto_no_desenho(base)]
    if len(restantes) != N_BARRAS_A10 - N_APAGAR_A13:
        raise Falha(f"{len(restantes)} barras depois de apagar 5 (esperadas {N_BARRAS_A10 - N_APAGAR_A13})")
    pede_transformacao(base, "copiar 2 barras", restantes[:N_COPIAR_A13], "copy", DESLOCAMENTO_COPIA_A13)
    if len(conjunto_no_desenho(base)) != TOTAL_DESENHO_A13:
        raise Falha(f"depois de copiar 2 barras o desenho tem {len(conjunto_no_desenho(base))} (esperadas {TOTAL_DESENHO_A13})")
    pede_transformacao(base, "mover 1 barra", [restantes[N_COPIAR_A13]], "move", DESLOCAMENTO_MOVER_A13)
    if len(conjunto_no_desenho(base)) != TOTAL_DESENHO_A13:
        raise Falha(f"depois de mover 1 barra o desenho tem {len(conjunto_no_desenho(base))} (esperadas {TOTAL_DESENHO_A13})")

    msg = roda_sincronizar(base)
    if f"1 conjunto(s) redesenhado(s), {N_BARRAS_A10} barra(s)" not in msg:
        raise Falha(f"mensagem sem 1 conjunto(s) redesenhado(s), {N_BARRAS_A10} barra(s): {msg[:300]}")
    barras = conjunto_no_desenho(base)
    confere_sincronizado_a13(barras)

    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    voltaram = conjunto_no_desenho(base)
    if len(voltaram) != TOTAL_DESENHO_A13:
        raise Falha(f"o undo deixou {len(voltaram)} barras (esperadas {TOTAL_DESENHO_A13})")
    handles_antes = sorted(str(b.get("handle")) for b in voltaram)

    base.pede(f"trava da camada {CAMADA_TRAVADA_A13}", {"op": "run", "cmd": f"LAYER LOCK {CAMADA_TRAVADA_A13}"})
    time.sleep(1.0)
    msg_trava = roda_sincronizar(base)
    esperado = "0 conjunto(s) redesenhado(s), 0 barra(s); 1 conjunto(s) não redesenhado(s)"
    if esperado not in msg_trava:
        raise Falha(f"com a camada travada, sem «{esperado}»: {msg_trava[:300]}")
    depois = conjunto_no_desenho(base)
    if sorted(str(b.get("handle")) for b in depois) != handles_antes:
        raise Falha(f"com a camada travada, as {TOTAL_DESENHO_A13} barras mudaram (eram {len(handles_antes)}, "
                    f"agora {len(depois)})")
    return (f"sincronizar: «{msg}»; 21 barras, z de {Z_MENOR_A13} a {Z_MAIOR_A13}, y dos extremos em "
            f"{Y_EXTREMOS_A13}; undo: {len(voltaram)} barras; camada travada: «{msg_trava}», "
            f"{len(depois)} barras intactas (mesmos handles)")


# ───────────── A14 (Parte 3D2): TRS_CONJUNTOEDITAR muda a barra na janela e refaz o conjunto no lugar ─────────────
COMANDO_EDITAR = "TRS_CONJUNTOEDITAR"
TITULO_EDITAR_N1 = "TRSul: editar conjunto N1"
CAMADA_12_A14 = "ARM_12.5"
CAMADA_10_A14 = "ARM_10.0"
INDICE_D10_A14 = 3  # Ø10 na lista de bitolas da janela (Bitola::TODAS)
N_BARRAS_A14 = 30
PASSO_12_A14 = 0.0995689655  # 30 barras de z 0,05625 a 2,94375
PASSO_10_A14 = 0.0996551724  # 30 barras de z 0,055 a 2,945
Z_12_A14 = (0.05625, 2.94375)
Z_10_A14 = (0.055, 2.945)
Y_12_A14 = (0.05625, 0.24375)
Y_10_A14 = (0.055, 0.245)
X_PONTAS_A14 = 3.39
X_PONTAS_MOVIDAS_A14 = 4.39  # o contorno com o vértice em x 5 põe as pontas em 5 - 0,61
VERTICES_A_MOVER_A14 = (1, 2)
X_NOVO_VERTICE_A14 = 5.0
PONTO_CONJUNTO_A14 = [3.39, 0.05625, 0.05625]  # ponto do clique na barra (o registro acha o conjunto pelo handle)
PONTO_CONTORNO_A14 = [4.0, 0.15, 0.0]
GRUPOS_LISTA_D10_A14 = (("N1",), ("10", "10.0", "10,0"), ("30",))
MENSAGEM_NAO_BARRA_A14 = "não é barra de conjunto"
TRECHOS_EDITAR_A14 = ("TRS_CONJUNTOEDITAR: N", "não é barra", "venceu", "é interno", "recusou", "não cabe",
                      "não serve", "não existe mais", "não está no registro", "não guarda", "não se troca",
                      "mudou de número", "nada mudou")


def muda_vertice_a14(base: Base, handle: str, indice: int, x: float) -> None:
    """Muda a coordenada X de um vértice pelo ``set_properties`` (o handle não muda; port de
    ``plugin_cava.muda_vertice_x``)."""
    req: dict = {"op": "set_properties", "collection": "entities", "handle": handle,
                 "updates": [{"path": f"/vertices/{indice}/location/x", "value": x}], "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"set_properties vértice {indice}", req, envelope=True)
    if resposta.get("ok") is not True:
        raise Falha(f"set_properties do vértice {indice} de {handle} recusado: "
                    f"{json.dumps(resposta, ensure_ascii=False)[:300]}")


def primeira_barra_a14(base: Base) -> str:
    barras = conjunto_no_desenho(base)
    if not barras or barras[0].get("handle") is None:
        raise Falha("não há barra CONJUNTO com handle no desenho")
    return str(barras[0].get("handle"))


def submete_e_devolve_erro(base: Base, rotulo: str) -> str:
    """``submit`` de uma janela cujo erro é o esperado: a resposta vem com ``ok`` falso e o texto em ``error``
    (fato F8). Devolve esse texto, sem levantar falha."""
    req: dict = {"op": "action", "name": "plugin_dialog", "value": "submit", "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"action submit ({rotulo})", req, envelope=True)
    if resposta.get("ok") is True:
        raise Falha(f"{rotulo}: o submit foi aceito, e a janela deveria recusar: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    return str(resposta.get("error") or "")


def edita_barra_a14(base: Base, rotulo: str, handle: str, campos: list[str], erro_esperado: str | None = None) -> str:
    """Uma edição de ``TRS_CONJUNTOEDITAR``: o comando, o clique numa barra do conjunto, a janela «editar conjunto
    N1», os campos dados (só esses), ``submit``. Devolve a linha de resultado do history."""
    antes = historico(base)
    abre_comando(base, COMANDO_EDITAR)
    time.sleep(0.5)
    entrada_comando(base, f"clique numa barra do conjunto ({rotulo})", kind="entity", handle=handle,
                    point=PONTO_CONJUNTO_A14)
    if not espera_titulo(base, TITULO_EDITAR_N1, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_EDITAR_N1}» não abriu em {PRAZO_JANELA:g} s ({rotulo})")
    for campo in campos:
        acao(base, campo)
    if erro_esperado is not None:
        erro = submete_e_devolve_erro(base, rotulo)
        fecha_janela_se_aberta(base)
        if erro_esperado not in erro:
            raise Falha(f"{rotulo}: erro sem «{erro_esperado}»: {erro[:300]}")
        return erro
    acao(base, "submit")
    msg = espera_texto(base, antes, TRECHOS_EDITAR_A14, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    return msg


def confere_edicao_a14(rotulo: str, msg: str, barras: list[dict], camada: str, z: tuple[float, float],
                       passo: float, x_pontas: float, y_pontas: tuple[float, float]) -> str:
    """Uma edição da A14: mensagem com N1 e 30 barras, 30 Polyline3D CONJUNTO na camada, z de ponta a ponta, passo
    em z, e as pontas de todas as barras em x ``x_pontas`` e y em ``y_pontas``."""
    if f"TRS_CONJUNTOEDITAR: N1, {N_BARRAS_A14} ×" not in msg:
        raise Falha(f"{rotulo}: mensagem sem N1 e {N_BARRAS_A14} barras: {msg[:300]}")
    if len(barras) != N_BARRAS_A14:
        raise Falha(f"{rotulo}: {len(barras)} Polyline3D CONJUNTO (esperadas {N_BARRAS_A14})")
    for b in barras:
        if b.get("layer") != camada:
            raise Falha(f"{rotulo}: barra na camada {b.get('layer')!r} (esperado {camada})")
        vs = vertices_de(b)
        for v in (vs[0], vs[-1]):
            if abs(v[0] - x_pontas) > 1e-6:
                raise Falha(f"{rotulo}: ponta em x {v[0]} (esperado {x_pontas})")
            if not any(abs(v[1] - y) <= 1e-6 for y in y_pontas):
                raise Falha(f"{rotulo}: ponta em y {v[1]} fora de {y_pontas}")
    ordenadas = sorted(barras, key=lambda b: vertices_de(b)[0][2])
    zs = [vertices_de(b)[0][2] for b in ordenadas]
    if abs(zs[0] - z[0]) > 1e-6 or abs(zs[-1] - z[1]) > 1e-6:
        raise Falha(f"{rotulo}: z de {zs[0]} a {zs[-1]} (esperado de {z[0]} a {z[1]})")
    passos = [zs[i + 1] - zs[i] for i in range(len(zs) - 1)]
    if any(abs(p - passo) > 1e-6 for p in passos):
        raise Falha(f"{rotulo}: passo em z fora de {passo}: {passos[:3]}")
    return f"{rotulo}: N1, {len(barras)} barras em {camada}, passo {passo}, pontas em x {x_pontas}"


CAMPOS_L_A14 = ["modo=0", "formato=1", "aco=0", "bitola=3", "a=", "b=20", "c=56", "gancho_inicio=0", "gancho_fim=0",
                "cobrimento=5", "peca=3", "espacamento=10", "quantidade="]  # a L da f), num desenho novo
CAMPOS_L_EDITADA_A14 = ["formato=1", "a=", "b=20"]  # só o que a f) muda na janela do conjunto
CAMPOS_U_VOLTA_A14 = ["formato=2", "a=56", "b=", "c=56"]  # a g): volta a U (a e c = 56)
TEXTO_L_A14 = "N1, 30 × L"
# i) (Parte 3D3): estribo num trapézio, o caso em que o canto de partida mudava na edição sem mudança (N1).
PONTOS_TRAPEZIO_A14 = [(0.0, 0.0), (1.2, 0.0), (0.9, 0.6), (0.3, 0.6)]
CLIQUE_TRAPEZIO_A14 = [0.32, 0.61, 0.0]
# Formato Estribo (índice 3), CA-50, Ø10 (índice 3), gancho do início 135° (índice 2), cobrimento 3, sem peça.
CAMPOS_ESTRIBO_TRAPEZIO_A14 = ["modo=0", "formato=3", "aco=0", "bitola=3", "a=", "b=", "c=", "gancho_inicio=2",
                               "gancho_fim=0", "cobrimento=3", "peca=", "espacamento=", "quantidade="]
PADRAO_C_A14 = re.compile(r"C = [0-9.,]+ cm")


def cotas_da_mensagem(msg: str) -> str:
    """O trecho «cotas …» da mensagem de uma passada ou de uma edição, sem a unidade."""
    if "cotas " not in msg:
        raise Falha(f"mensagem sem «cotas»: {msg[:300]}")
    return msg.split("cotas ", 1)[1].split(" cm", 1)[0]


def compara_conjuntos_a14(rotulo: str, barras_a: list[dict], barras_b: list[dict]) -> int:
    """As barras de dois conjuntos são as mesmas, vértice a vértice, em 1e-6 (ordenadas por z e por y)."""
    def ordem(barras: list[dict]) -> list[list[list[float]]]:
        return [vertices_de(b) for b in sorted(barras, key=lambda b: (vertices_de(b)[0][2], vertices_de(b)[0][1]))]
    va, vb = ordem(barras_a), ordem(barras_b)
    if len(va) != len(vb):
        raise Falha(f"{rotulo}: {len(va)} barras contra {len(vb)} do lançamento novo")
    for ba, bb in zip(va, vb):
        if len(ba) != len(bb):
            raise Falha(f"{rotulo}: barra com {len(ba)} vértices contra {len(bb)}")
        for p, q in zip(ba, bb):
            if any(abs(x - y) > 1e-6 for x, y in zip(p, q)):
                raise Falha(f"{rotulo}: vértice {p} da edição contra {q} do lançamento novo")
    return len(va)


def acrescenta_vertice_a14(base: Base, h_poli: str) -> None:
    """Acrescenta um vértice no meio do 1º lado (2; 0), colinear: ``set_properties`` com ``/vertices`` e a lista
    inteira (fato F7 da revisão 3CD). O handle não muda."""
    poli = next((e for e in entidades_do_tipo(base, "LwPolyline") if str(e.get("handle")) == h_poli), None)
    if poli is None:
        raise Falha("a polilinha do contorno não está no desenho")
    # A lista certa é a dos vértices em forma de dicionário com ``location`` (a mesma que ``/vertices/{i}/location/x``
    # altera em ``muda_vertice_a14``); há outras listas ``vertices`` no JSON da entidade.
    vertices = next((lista for lista in acha_listas(poli, "vertices")
                     if len(lista) >= 2 and all(isinstance(v, dict) and "location" in v for v in lista)), None)
    if vertices is None:
        raise Falha(f"polilinha sem lista de vértices legível: {json.dumps(poli, ensure_ascii=False)[:300]}")
    meio = json.loads(json.dumps(vertices[0]))
    meio["location"]["x"], meio["location"]["y"], meio["bulge"] = 2.0, 0.0, 0.0
    nova = [vertices[0], meio] + vertices[1:]
    req: dict = {"op": "set_properties", "collection": "entities", "handle": h_poli,
                 "updates": [{"path": "/vertices", "value": nova}], "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede("set_properties /vertices (vértice a mais)", req, envelope=True)
    if resposta.get("ok") is not True:
        raise Falha(f"set_properties de /vertices recusado: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def a14_estribo_trapezio(base: Base) -> str:
    """A14 i) (Parte 3D3): num desenho novo, estribo num trapézio (0; 0) (1,2; 0) (0,9; 0,6) (0,3; 0,6), Ø10, gancho do
    início 135°, cobrimento 3, sem peça, clique (0,32; 0,61). Guarda as barras e o «C = …» do lançamento. Edição sem
    mudar nada: as barras são iguais (1e-6) e o mesmo «C = …». Edição que muda só o cobrimento para 4, e depois de volta
    para 3: de novo iguais ao lançamento."""
    novo(base)
    final, _, barras = passa_no_contorno(base, PONTOS_TRAPEZIO_A14, 0.0, CAMPOS_ESTRIBO_TRAPEZIO_A14,
                                         clique=CLIQUE_TRAPEZIO_A14)
    if "TRS_BARRA: N" not in final or not PADRAO_C_A14.search(final):
        raise Falha(f"i): mensagem do lançamento sem N e «C = …»: {final[:300]}")
    if len(barras) != 1:
        raise Falha(f"i): {len(barras)} barras no lançamento (esperada 1: sem peça)")
    c_lancado = PADRAO_C_A14.search(final).group(0)
    msg_0 = edita_barra_a14(base, "i: sem mudar nada", primeira_barra_a14(base), [])
    if c_lancado not in msg_0:
        raise Falha(f"i): edição sem mudança sem «{c_lancado}»: {msg_0[:300]}")
    compara_conjuntos_a14("i: sem mudar nada", conjunto_no_desenho(base), barras)
    edita_barra_a14(base, "i: cobrimento 4", primeira_barra_a14(base), ["cobrimento=4"])
    if len(conjunto_no_desenho(base)) != 1:
        raise Falha("i): a edição com cobrimento 4 não deixou uma barra")
    msg_3 = edita_barra_a14(base, "i: cobrimento volta a 3", primeira_barra_a14(base), ["cobrimento=3"])
    if c_lancado not in msg_3:
        raise Falha(f"i): edição de volta a 3 sem «{c_lancado}»: {msg_3[:300]}")
    compara_conjuntos_a14("i: cobrimento de volta a 3", conjunto_no_desenho(base), barras)
    return (f"i) estribo no trapézio: {len(barras)} barra; vértices iguais ao lançamento (1e-6) sem mudança e depois "
            f"de cobrimento 4 e volta a 3; «{c_lancado}» em todas as mensagens")


def a14(base: Base, tmp: Path, ctx: dict) -> str:
    """A14 (Parte 3D2): ``TRS_CONJUNTOEDITAR`` sobre o contorno e a U do A10 (21 barras, N1), num desenho novo.
    a) ``espacamento=10`` (só esse campo): 30 barras em ARM_12.5, passo 0,0995689655, pontas em x 3,39. A janela veio
    com os valores do lançamento. b) bitola Ø10 (índice 3): 30 barras em ARM_10.0, z de 0,055 a 2,945. c) vértices
    1 e 2 da polilinha movidos de x 4 para 5 e edição sem mudar nada: pontas em x 4,39. d) undo uma vez: pontas em
    3,39 de novo; ``TRS_LISTAFERROS`` mostra N1, Ø10 e 30. e) clique na polilinha do contorno: «não é barra de
    conjunto» e nada muda."""
    novo(base)
    final, msgs, barras = passa_no_contorno(base, PONTOS_CONTORNO_A10, 0.0)
    confere_contorno_a10(final, msgs, barras, 0.0)

    msg_a = edita_barra_a14(base, "a: espacamento 10", primeira_barra_a14(base), ["espacamento=10"])
    resumo_a = confere_edicao_a14("a", msg_a, conjunto_no_desenho(base), CAMADA_12_A14, Z_12_A14, PASSO_12_A14,
                                  X_PONTAS_A14, Y_12_A14)

    msg_b = edita_barra_a14(base, "b: bitola Ø10", primeira_barra_a14(base), [f"bitola={INDICE_D10_A14}"])
    resumo_b = confere_edicao_a14("b", msg_b, conjunto_no_desenho(base), CAMADA_10_A14, Z_10_A14, PASSO_10_A14,
                                  X_PONTAS_A14, Y_10_A14)

    poli = entidades_do_tipo(base, "LwPolyline")
    if len(poli) != 1 or poli[0].get("handle") is None:
        raise Falha(f"o desenho deveria ter 1 polilinha de contorno (há {len(poli)})")
    h_poli = str(poli[0].get("handle"))
    for indice in VERTICES_A_MOVER_A14:
        muda_vertice_a14(base, h_poli, indice, X_NOVO_VERTICE_A14)
    msg_c = edita_barra_a14(base, "c: sem mudar nada", primeira_barra_a14(base), [])
    resumo_c = confere_edicao_a14("c", msg_c, conjunto_no_desenho(base), CAMADA_10_A14, Z_10_A14, PASSO_10_A14,
                                  X_PONTAS_MOVIDAS_A14, Y_10_A14)

    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    resumo_d = confere_edicao_a14("d (após undo)", "TRS_CONJUNTOEDITAR: N1, 30 ×", conjunto_no_desenho(base),
                                  CAMADA_10_A14, Z_10_A14, PASSO_10_A14, X_PONTAS_A14, Y_10_A14)
    base.pede(COMANDO_LISTA_FERROS, {"op": "run", "cmd": COMANDO_LISTA_FERROS})
    time.sleep(1.0)
    pares = [(valor_texto(e) or "", coords_xy(e)) for e in entidades_do_tipo(base, "Text")]
    linha = linha_do_quadro(pares, GRUPOS_LISTA_D10_A14)
    if linha is None:
        raise Falha(f"quadro sem N1, Ø10 e 30 na mesma linha em ordem de x (textos: {pares[:20]})")

    # As vértices 1 e 2 voltam a x 4 (a c os moveu a x 5, e o undo só desfez as barras): f) e g) são sobre o contorno
    # original, como no briefing.
    for indice in VERTICES_A_MOVER_A14:
        muda_vertice_a14(base, h_poli, indice, 4.0)
    # f) formato L (a vazio, b = 20) sobre o lado direito (x 4): a barra de 2 lados. O clique original (4,02; 0,15)
    # está à mesma distância das duas pontas do lado, então perto_do_inicio sai verdadeiro. O resultado é conferido
    # depois, contra um lançamento novo de L com o mesmo clique num desenho novo (passo abaixo).
    msg_f = edita_barra_a14(base, "f: formato L, a vazio, b 20", primeira_barra_a14(base), CAMPOS_L_EDITADA_A14)
    if f"TRS_CONJUNTOEDITAR: {TEXTO_L_A14}" not in msg_f or f"{N_BARRAS_A14}" not in msg_f:
        raise Falha(f"f): mensagem sem «{TEXTO_L_A14}»: {msg_f[:300]}")
    barras_f = conjunto_no_desenho(base)
    if len(barras_f) != N_BARRAS_A14 or any(b.get("layer") != CAMADA_10_A14 for b in barras_f):
        raise Falha(f"f): {len(barras_f)} barras em camadas {sorted({str(b.get('layer')) for b in barras_f})}")

    # g) volta a U: as pontas voltam a x 3,39 (o mesmo resultado de d)
    msg_g = edita_barra_a14(base, "g: volta a U", primeira_barra_a14(base), CAMPOS_U_VOLTA_A14)
    resumo_g = confere_edicao_a14("g", msg_g, conjunto_no_desenho(base), CAMADA_10_A14, Z_10_A14, PASSO_10_A14,
                                  X_PONTAS_A14, Y_10_A14)

    # h) vértice acrescentado no meio de um lado: a edição recusa (mesmo erro de lados mudou), e nada muda
    poli_h = entidades_do_tipo(base, "LwPolyline")
    h_poli_h = str(poli_h[0].get("handle")) if poli_h else ""
    acrescenta_vertice_a14(base, h_poli_h)
    antes_h = sorted(str(b.get("handle")) for b in conjunto_no_desenho(base))
    msg_h = edita_barra_a14(base, "h: vértice a mais", primeira_barra_a14(base), [],
                            erro_esperado="o contorno mudou de número de lados")
    if sorted(str(b.get("handle")) for b in conjunto_no_desenho(base)) != antes_h:
        raise Falha("h): a edição recusada mexeu nas barras")
    resumo_h = f"h: vértice a mais → «{msg_h}», barras intactas"

    antes_clique = sorted(str(b.get("handle")) for b in conjunto_no_desenho(base))
    abre_comando(base, COMANDO_EDITAR)
    time.sleep(0.5)
    # O clique numa polilinha que não é barra chega ao on_object_pick, que responde com erro: o ``input`` vem com
    # ``ok`` falso e a mensagem no campo ``error``. Essa resposta é o resultado esperado, não uma falha de envio.
    req: dict = {"op": "input", "kind": "entity", "handle": h_poli, "point": PONTO_CONTORNO_A14, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede("clique na polilinha do contorno (não é barra)", req, envelope=True)
    msg_e = str(resposta.get("error") or "")
    fecha_janela_se_aberta(base)
    if MENSAGEM_NAO_BARRA_A14 not in msg_e:
        raise Falha(f"clique na polilinha do contorno sem «{MENSAGEM_NAO_BARRA_A14}»: "
                    f"{json.dumps(resposta, ensure_ascii=False)[:300]}")
    depois_clique = sorted(str(b.get("handle")) for b in conjunto_no_desenho(base))
    if depois_clique != antes_clique:
        raise Falha("o clique na polilinha mudou as barras do conjunto")
    # f) contra o lançamento novo de L com o mesmo clique, num desenho novo com o mesmo contorno
    novo(base)
    final_novo, _, barras_novo = passa_no_contorno(base, PONTOS_CONTORNO_A10, 0.0, CAMPOS_L_A14)
    if f"{TEXTO_L_A14}" not in final_novo:
        raise Falha(f"lançamento novo de L sem «{TEXTO_L_A14}»: {final_novo[:300]}")
    n_iguais = compara_conjuntos_a14("f", barras_f, barras_novo)
    if cotas_da_mensagem(msg_f) != cotas_da_mensagem(final_novo):
        raise Falha(f"f): cotas «{cotas_da_mensagem(msg_f)}» contra «{cotas_da_mensagem(final_novo)}» do lançamento novo")
    resumo_f = (f"f: L com a vazio e b 20 → {len(barras_f)} barras iguais às de um lançamento novo de L "
                f"({n_iguais} barras, 1e-6), cotas «{cotas_da_mensagem(msg_f)}»")
    resumo_i = a14_estribo_trapezio(base)
    return (f"{resumo_a}; {resumo_b}; {resumo_c}; {resumo_d}; lista: «{linha}»; {resumo_f}; {resumo_g}; {resumo_h}; "
            f"clique no contorno: «{msg_e}», barras intactas; {resumo_i}")


# ---- Malha (Parte 4B): TRS_MALHA, TRS_MALHAEDITAR e TRS_MALHAAPAGAR (A15 a A17) ----
COMANDO_MALHA = "TRS_MALHA"
TITULO_MALHA = "TRSul: malha de armadura"
COMANDO_EDITAR_MALHA = "TRS_MALHAEDITAR"
TITULO_EDITAR_MALHA = "TRSul: editar malha"
COMANDO_APAGAR_MALHA = "TRS_MALHAAPAGAR"
ELEV_MALHA = 12.5
CONTORNO_A1_MALHA = [(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)]
ABERTURA_A1_MALHA = [(2.0, 1.2), (3.2, 1.2), (3.2, 2.5), (2.0, 2.5)]
CENTRO_CIRCULO_A15 = [5.0, 3.0]  # dentro da laje, fora da abertura (2 a 3,2; 1,2 a 2,5)
RAIO_CIRCULO_A15 = 0.4
# Janela da A1 do protótipo sem o plano (o plano entra à parte): espessura 30, cobrimento 5, duas faces,
# Ø12,5 c/15 na direção 1 e Ø10 c/20 na 2, pontas dobradas na borda e retas nas aberturas.
CAMPOS_BASE_MALHA = ["espessura=30", "cobrimento=5", "faces=2", "bitola1=4", "espacamento1=15",
                     "bitola2=3", "espacamento2=20", "ponta_borda=1"]
PONTOS_REFERENCIA_A16 = [[0.0, 0.0, 0.0], [100.0, 200.0, 0.0], [100.6, 200.8, 0.0]]  # R, A, B do protótipo (A2)
COTA_REF_A16 = 50
CONTORNO_A7_MALHA = [(0.0, 0.0), (20.0, 0.0), (20.0, 4.0), (0.0, 4.0)]
TRECHOS_MALHA = ("barras em", "malha(s) apagada(s)", "não tem barra de malha", "TRS_MALHA: digite",
                 "TRS_MALHA: nenhuma", "TRS_MALHA: este desenho", "TRS_MALHA: o contorno", "TRS_MALHA: a espessura",
                 "TRS_MALHA: há objeto", "TRS_MALHA: a janela", "TRS_MALHA: o pedido", "TRS_MALHA: número",
                 "não é de malha", "não existe mais", "apague e lance", "o plano não se troca",
                 "uma abertura do lançamento")


# Valores esperados da conta (prototipo/v2/casos.txt, casos A1 e A2), escritos aqui: cada linha é um conjunto
# (n; primeira barra a; última barra b; passo z), e as barras saem por interpolação, como o oráculo do protótipo.
# A1: planta sobre a laje de 6 × 4 m com a abertura (2; 1,2)–(3,2; 2,5). A2: a mesma, deslocada (50; 30), com R
# nesse ponto e vista vertical (A (100; 200), B (100,6; 200,8), cota 50).
ORACULO_A1 = """\
    0 0 8 14.951923 [20.0, 590.0, 20.0] [-90, -90] (0.05625, 0.05625, 12.75000) (0.00000, 0.00000, -1.00000) (-1.00000, 0.00000, 0.00000) | (0.05625, 0.05625, 12.75000) (5.94375, 0.05625, 12.75000) | (0.05625, 1.10288, 12.75000) | 624.2810
    0 0 9 14.951923 [20.0, 190.0] [-90] (0.05625, 1.25240, 12.75000) (0.00000, 0.00000, -1.00000) (-1.00000, 0.00000, 0.00000) | (0.05625, 1.25240, 12.75000) (1.95000, 1.25240, 12.55625) | (0.05625, 2.44856, 12.75000) | 207.1405
    0 0 9 14.951923 [20.0, 270.0] [90] (5.94375, 1.25240, 12.75000) (0.00000, 0.00000, -1.00000) (-1.00000, 0.00000, 0.00000) | (5.94375, 1.25240, 12.75000) (3.25000, 1.25240, 12.55625) | (5.94375, 2.44856, 12.75000) | 287.1405
    0 0 10 14.951923 [20.0, 590.0, 20.0] [-90, -90] (0.05625, 2.59808, 12.75000) (0.00000, 0.00000, -1.00000) (-1.00000, 0.00000, 0.00000) | (0.05625, 2.59808, 12.75000) (5.94375, 2.59808, 12.75000) | (0.05625, 3.94375, 12.75000) | 624.2810
    1 0 8 14.951923 [20.0, 590.0, 20.0] [90, 90] (0.05625, 0.05625, 12.55000) (0.00000, 0.00000, 1.00000) (1.00000, 0.00000, 0.00000) | (0.05625, 0.05625, 12.55000) (5.94375, 0.05625, 12.55000) | (0.05625, 1.10288, 12.55000) | 624.2810
    1 0 9 14.951923 [20.0, 190.0] [90] (0.05625, 1.25240, 12.55000) (0.00000, 0.00000, 1.00000) (1.00000, 0.00000, 0.00000) | (0.05625, 1.25240, 12.55000) (1.95000, 1.25240, 12.74375) | (0.05625, 2.44856, 12.55000) | 207.1405
    1 0 9 14.951923 [20.0, 270.0] [-90] (5.94375, 1.25240, 12.55000) (0.00000, 0.00000, 1.00000) (1.00000, 0.00000, 0.00000) | (5.94375, 1.25240, 12.55000) (3.25000, 1.25240, 12.74375) | (5.94375, 2.44856, 12.55000) | 287.1405
    1 0 10 14.951923 [20.0, 590.0, 20.0] [90, 90] (0.05625, 2.59808, 12.55000) (0.00000, 0.00000, 1.00000) (1.00000, 0.00000, 0.00000) | (0.05625, 2.59808, 12.55000) (5.94375, 2.59808, 12.55000) | (0.05625, 3.94375, 12.55000) | 624.2810
    0 1 14 19.633333 [18.75, 390.0, 18.75] [-90, -90] (5.94500, 0.05500, 12.75000) (0.00000, 0.00000, -1.00000) (0.00000, -1.00000, 0.00000) | (5.94500, 0.05500, 12.75000) (5.94500, 3.94500, 12.75000) | (3.39267, 0.05500, 12.75000) | 422.9248
    0 1 7 19.633333 [18.75, 110.0] [-90] (3.19633, 0.05500, 12.75000) (0.00000, 0.00000, -1.00000) (0.00000, -1.00000, 0.00000) | (3.19633, 0.05500, 12.75000) (3.19633, 1.15000, 12.56750) | (2.01833, 0.05500, 12.75000) | 126.4624
    0 1 7 19.633333 [18.75, 140.0] [90] (3.19633, 3.94500, 12.75000) (0.00000, 0.00000, -1.00000) (0.00000, -1.00000, 0.00000) | (3.19633, 3.94500, 12.75000) (3.19633, 2.55000, 12.56750) | (2.01833, 3.94500, 12.75000) | 156.4624
    0 1 10 19.633333 [18.75, 390.0, 18.75] [-90, -90] (1.82200, 0.05500, 12.75000) (0.00000, 0.00000, -1.00000) (0.00000, -1.00000, 0.00000) | (1.82200, 0.05500, 12.75000) (1.82200, 3.94500, 12.75000) | (0.05500, 0.05500, 12.75000) | 422.9248
    1 1 14 19.633333 [18.75, 390.0, 18.75] [90, 90] (5.94500, 0.05500, 12.55000) (0.00000, 0.00000, 1.00000) (0.00000, 1.00000, 0.00000) | (5.94500, 0.05500, 12.55000) (5.94500, 3.94500, 12.55000) | (3.39267, 0.05500, 12.55000) | 422.9248
    1 1 7 19.633333 [18.75, 110.0] [90] (3.19633, 0.05500, 12.55000) (0.00000, 0.00000, 1.00000) (0.00000, 1.00000, 0.00000) | (3.19633, 0.05500, 12.55000) (3.19633, 1.15000, 12.73250) | (2.01833, 0.05500, 12.55000) | 126.4624
    1 1 7 19.633333 [18.75, 140.0] [-90] (3.19633, 3.94500, 12.55000) (0.00000, 0.00000, 1.00000) (0.00000, 1.00000, 0.00000) | (3.19633, 3.94500, 12.55000) (3.19633, 2.55000, 12.73250) | (2.01833, 3.94500, 12.55000) | 156.4624
    1 1 10 19.633333 [18.75, 390.0, 18.75] [90, 90] (1.82200, 0.05500, 12.55000) (0.00000, 0.00000, 1.00000) (0.00000, 1.00000, 0.00000) | (1.82200, 0.05500, 12.55000) (1.82200, 3.94500, 12.55000) | (0.05500, 0.05500, 12.55000) | 422.9248
"""
ORACULO_A2 = """\
    0 0 8 14.951923 [20.0, 590.0, 20.0] [90, 90] (99.83375, 200.19500, 50.05625) (0.80000, -0.60000, 0.00000) (0.60000, 0.80000, 0.00000) | (99.83375, 200.19500, 50.05625) (103.36625, 204.90500, 50.05625) | (99.83375, 200.19500, 51.10288) | 624.2810
    0 0 9 14.951923 [20.0, 190.0] [90] (99.83375, 200.19500, 51.25240) (0.80000, -0.60000, 0.00000) (0.60000, 0.80000, 0.00000) | (99.83375, 200.19500, 51.25240) (101.12500, 201.59375, 51.25240) | (99.83375, 200.19500, 52.44856) | 207.1405
    0 0 9 14.951923 [20.0, 270.0] [-90] (103.36625, 204.90500, 51.25240) (0.80000, -0.60000, 0.00000) (0.60000, 0.80000, 0.00000) | (103.36625, 204.90500, 51.25240) (101.90500, 202.63375, 51.25240) | (103.36625, 204.90500, 52.44856) | 287.1405
    0 0 10 14.951923 [20.0, 590.0, 20.0] [90, 90] (99.83375, 200.19500, 52.59808) (0.80000, -0.60000, 0.00000) (0.60000, 0.80000, 0.00000) | (99.83375, 200.19500, 52.59808) (103.36625, 204.90500, 52.59808) | (99.83375, 200.19500, 53.94375) | 624.2810
    1 0 8 14.951923 [20.0, 590.0, 20.0] [-90, -90] (99.99375, 200.07500, 50.05625) (-0.80000, 0.60000, 0.00000) (-0.60000, -0.80000, 0.00000) | (99.99375, 200.07500, 50.05625) (103.52625, 204.78500, 50.05625) | (99.99375, 200.07500, 51.10288) | 624.2810
    1 0 9 14.951923 [20.0, 190.0] [-90] (99.99375, 200.07500, 51.25240) (-0.80000, 0.60000, 0.00000) (-0.60000, -0.80000, 0.00000) | (99.99375, 200.07500, 51.25240) (100.97500, 201.70625, 51.25240) | (99.99375, 200.07500, 52.44856) | 207.1405
    1 0 9 14.951923 [20.0, 270.0] [90] (103.52625, 204.78500, 51.25240) (-0.80000, 0.60000, 0.00000) (-0.60000, -0.80000, 0.00000) | (103.52625, 204.78500, 51.25240) (101.75500, 202.74625, 51.25240) | (103.52625, 204.78500, 52.44856) | 287.1405
    1 0 10 14.951923 [20.0, 590.0, 20.0] [-90, -90] (99.99375, 200.07500, 52.59808) (-0.80000, 0.60000, 0.00000) (-0.60000, -0.80000, 0.00000) | (99.99375, 200.07500, 52.59808) (103.52625, 204.78500, 52.59808) | (99.99375, 200.07500, 53.94375) | 624.2810
    0 1 14 19.633333 [18.75, 390.0, 18.75] [90, 90] (103.36700, 204.90600, 50.05500) (0.80000, -0.60000, 0.00000) (0.00000, 0.00000, 1.00000) | (103.36700, 204.90600, 50.05500) (103.36700, 204.90600, 53.94500) | (101.83560, 202.86413, 50.05500) | 422.9248
    0 1 7 19.633333 [18.75, 110.0] [90] (101.71780, 202.70707, 50.05500) (0.80000, -0.60000, 0.00000) (0.00000, 0.00000, 1.00000) | (101.71780, 202.70707, 50.05500) (101.86380, 202.59757, 51.15000) | (101.01100, 201.76467, 50.05500) | 126.4624
    0 1 7 19.633333 [18.75, 140.0] [-90] (101.71780, 202.70707, 53.94500) (0.80000, -0.60000, 0.00000) (0.00000, 0.00000, 1.00000) | (101.71780, 202.70707, 53.94500) (101.86380, 202.59757, 52.55000) | (101.01100, 201.76467, 53.94500) | 156.4624
    0 1 10 19.633333 [18.75, 390.0, 18.75] [90, 90] (100.89320, 201.60760, 50.05500) (0.80000, -0.60000, 0.00000) (0.00000, 0.00000, 1.00000) | (100.89320, 201.60760, 50.05500) (100.89320, 201.60760, 53.94500) | (99.83300, 200.19400, 50.05500) | 422.9248
    1 1 14 19.633333 [18.75, 390.0, 18.75] [-90, -90] (103.52700, 204.78600, 50.05500) (-0.80000, 0.60000, 0.00000) (0.00000, 0.00000, -1.00000) | (103.52700, 204.78600, 50.05500) (103.52700, 204.78600, 53.94500) | (101.99560, 202.74413, 50.05500) | 422.9248
    1 1 7 19.633333 [18.75, 110.0] [-90] (101.87780, 202.58707, 50.05500) (-0.80000, 0.60000, 0.00000) (0.00000, 0.00000, -1.00000) | (101.87780, 202.58707, 50.05500) (101.73180, 202.69657, 51.15000) | (101.17100, 201.64467, 50.05500) | 126.4624
    1 1 7 19.633333 [18.75, 140.0] [90] (101.87780, 202.58707, 53.94500) (-0.80000, 0.60000, 0.00000) (0.00000, 0.00000, -1.00000) | (101.87780, 202.58707, 53.94500) (101.73180, 202.69657, 52.55000) | (101.17100, 201.64467, 53.94500) | 156.4624
    1 1 10 19.633333 [18.75, 390.0, 18.75] [-90, -90] (101.05320, 201.48760, 50.05500) (-0.80000, 0.60000, 0.00000) (0.00000, 0.00000, -1.00000) | (101.05320, 201.48760, 50.05500) (101.05320, 201.48760, 53.94500) | (99.99300, 200.07400, 50.05500) | 422.9248
"""
PONTOS_REFERENCIA_A2 = [[50.0, 30.0, 0.0], [100.0, 200.0, 0.0], [100.6, 200.8, 0.0]]  # R, A, B da A2 (R deslocado)
TOL_ORACULO_M = 1e-5  # ± 1e-5 m, como no roteiro do revisor


def pontos_da_linha(trecho: str) -> list[tuple[float, float, float]]:
    """Os pontos «(x, y, z)» de um trecho do oráculo."""
    return [tuple(float(x) for x in g.split(",")) for g in re.findall(r"\(([^)]*)\)", trecho)]


def esperado_do_oraculo(texto: str) -> list[tuple[tuple[float, float, float], tuple[float, float, float]]]:
    """Primeiro e último ponto de cada barra esperada, por interpolação entre a 1ª e a última de cada conjunto."""
    saida = []
    for linha in texto.splitlines():
        if not linha.strip():
            continue
        partes = [x.strip() for x in linha.split("|")]
        n = int(partes[0].split()[2])
        a, b = pontos_da_linha(partes[1])
        (z,) = pontos_da_linha(partes[2])
        for k in range(n):
            f = k / (n - 1) if n > 1 else 0.0
            d = [f * (z[j] - a[j]) for j in range(3)]
            saida.append((tuple(a[j] + d[j] for j in range(3)), tuple(b[j] + d[j] for j in range(3))))
    return saida


def extremos_das_barras(barras: list[dict]) -> list[tuple[tuple[float, ...], tuple[float, ...]]]:
    """Primeiro e último vértice de cada barra do desenho."""
    saida = []
    for barra in barras:
        pontos = [tuple(p) for p in vertices_de(barra)]
        saida.append((pontos[0], pontos[-1]))
    return saida


def compara_com_oraculo(obtidas, esperadas, tol: float = TOL_ORACULO_M) -> tuple[int, float]:
    """Casa cada barra obtida com uma esperada, sem ordem das pontas. Devolve (barras sem par, maior desvio)."""
    if len(obtidas) != len(esperadas):
        raise Falha(f"contagem de barras: {len(obtidas)} no desenho, {len(esperadas)} esperadas")
    livres = list(esperadas)
    pior = 0.0
    sem_par = 0
    for a, b in obtidas:
        melhor, qual = math.inf, 0
        for q, (c, d) in enumerate(livres):
            for c1, d1 in ((c, d), (d, c)):
                erro = max(max(abs(a[j] - c1[j]) for j in range(3)), max(abs(b[j] - d1[j]) for j in range(3)))
                if erro < melhor:
                    melhor, qual = erro, q
        if melhor > tol:
            sem_par += 1
        pior = max(pior, melhor)
        livres.pop(qual)
    return sem_par, pior


def confere_oraculo(rotulo: str, barras: list[dict], texto: str) -> str:
    """Ponto a ponto contra o oráculo: toda barra tem par a menos de 1e-5 m. Devolve o resumo para o relatório."""
    sem_par, pior = compara_com_oraculo(extremos_das_barras(barras), esperado_do_oraculo(texto))
    if sem_par:
        raise Falha(f"{rotulo}: {sem_par} barra(s) sem par no esperado (maior desvio {pior:.2e} m)")
    return f"{rotulo}: {len(barras)} barras iguais ao esperado (maior desvio {pior:.1e} m)"


def circulo_poligono(centro: list[float], raio: float) -> list[tuple[float, float]]:
    """O mesmo polígono de 36 lados que o plugin usa para um círculo de abertura: vértices no raio
    ``r / cos(pi/36)`` e ângulos ``2 pi (i + 0,5) / 36``. Um lançamento com ele tem de dar o mesmo resultado."""
    fator = raio / math.cos(math.pi / 36)
    return [(centro[0] + fator * math.cos(2 * math.pi * (i + 0.5) / 36),
             centro[1] + fator * math.sin(2 * math.pi * (i + 0.5) / 36)) for i in range(36)]


def cria_circulo(base: Base, centro: list[float], raio: float) -> str:
    """Círculo no plano Z = 0 por ``entities_create``; devolve o handle."""
    req: dict = {"op": "entities_create", "entities": [{"type": "Circle", "center": centro, "radius": raio}],
                 "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede("entities_create (círculo)", req, envelope=True)
    handles = procura_chave(resposta, "handles")
    if resposta.get("ok") is not True or not isinstance(handles, list) or not handles:
        raise Falha(f"círculo não criado: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    return str(handles[0])


def lanca_malha(base: Base, campos: list[str], contorno: str, aberturas: list[str],
                referencia: list[list[float]] | None = None) -> str:
    """``TRS_MALHA`` pelos passos: janela (campos e submit), clique no contorno, seleção das aberturas e Enter,
    e, na vista vertical nova, os três pontos R, A e B. Devolve a linha final do history."""
    antes = historico(base)
    abre_comando(base, COMANDO_MALHA)
    if not espera_titulo(base, TITULO_MALHA, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_MALHA}» não abriu em {PRAZO_JANELA:g} s")
    for campo in campos:
        acao(base, campo)
    acao(base, "submit")
    time.sleep(0.5)
    entrada_comando(base, f"clique no contorno da malha ({contorno})", kind="entity", handle=contorno,
                    point=[3.0, 0.0, ELEV_MALHA])
    time.sleep(0.5)
    if aberturas:
        entrada_comando(base, "seleção das aberturas", kind="selection", handles=aberturas)
        time.sleep(0.3)
    entrada_comando(base, "enter (aberturas)", kind="enter")
    if referencia is not None:
        time.sleep(0.5)
        for ponto in referencia:
            entrada_ponto(base, ponto)
            time.sleep(0.3)
    final = espera_texto(base, antes, TRECHOS_MALHA, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    if "barras em" not in final:
        raise Falha(f"TRS_MALHA não lançou: {final[:300]}")
    return final


def edita_malha(base: Base, rotulo: str, barra: dict, campos: list[str],
                selecao: list[str] | None = None) -> str:
    """``TRS_MALHAEDITAR``: clique numa barra da malha, a janela «editar malha» com os campos dados e submit.
    Com ``selecao`` (uma lista, mesmo vazia), depois do submit vem a seleção das aberturas novas e Enter (o caso
    «Escolher de novo»). Devolve a linha final do history."""
    antes = historico(base)
    abre_comando(base, COMANDO_EDITAR_MALHA)
    time.sleep(0.5)
    handle = barra.get("handle")
    if handle is None:
        raise Falha("a barra da malha veio sem handle")
    entrada_comando(base, f"clique numa barra da malha ({rotulo})", kind="entity", handle=str(handle),
                    point=vertices_de(barra)[0])
    if not espera_titulo(base, TITULO_EDITAR_MALHA, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_EDITAR_MALHA}» não abriu em {PRAZO_JANELA:g} s ({rotulo})")
    for campo in campos:
        acao(base, campo)
    acao(base, "submit")
    if selecao is not None:
        time.sleep(0.4)
        if selecao:
            entrada_comando(base, f"seleção das aberturas novas ({rotulo})", kind="selection", handles=selecao)
            time.sleep(0.3)
        entrada_comando(base, f"enter (aberturas, {rotulo})", kind="enter")
    msg = espera_texto(base, antes, TRECHOS_MALHA, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    return msg


def apaga_malha(base: Base, barra: dict) -> str:
    """``TRS_MALHAAPAGAR`` com a seleção de uma barra da malha e Enter. Devolve a linha final do history."""
    antes = historico(base)
    abre_comando(base, COMANDO_APAGAR_MALHA)
    time.sleep(0.5)
    handle = barra.get("handle")
    if handle is None:
        raise Falha("a barra da malha veio sem handle")
    entrada_comando(base, "selecao de uma barra da malha", kind="selection", handles=[str(handle)])
    time.sleep(0.5)
    entrada_comando(base, "enter (apagar malha)", kind="enter")
    return espera_texto(base, antes, TRECHOS_MALHA, PRAZO_PADRAO)


def textos_da_lista(base: Base) -> list[str]:
    """Roda ``TRS_LISTAFERROS`` e devolve os textos que ele desenha no desenho."""
    base.pede(COMANDO_LISTA_FERROS, {"op": "run", "cmd": COMANDO_LISTA_FERROS})
    time.sleep(1.0)
    return [valor_texto(e) or "" for e in entidades_do_tipo(base, "Text")]


def quadro_com_posicoes(base: Base) -> list[tuple[float, float, str]]:
    """Roda ``TRS_LISTAFERROS`` e devolve (x, y, texto) de cada texto do quadro, ordenados por x, y e texto. O quadro
    sai na origem (0; 0): a posição de cada texto tem de bater entre um desenho e outro (m9)."""
    base.pede(COMANDO_LISTA_FERROS, {"op": "run", "cmd": COMANDO_LISTA_FERROS})
    time.sleep(1.0)
    pontos: list[tuple[float, float, str]] = []
    for entidade in entidades_do_tipo(base, "Text"):
        xy = coords_xy(entidade)
        if xy is None:
            raise Falha("texto do quadro sem posição legível")
        pontos.append((round(xy[0], 6), round(xy[1], 6), valor_texto(entidade) or ""))
    return sorted(pontos)


def posicoes_na_lista(textos: list[str], total: int) -> None:
    """A lista tem de trazer N1 a N<total>: uma posição por número N de malha."""
    faltam = [f"N{i}" for i in range(1, total + 1) if f"N{i}" not in textos]
    if faltam:
        raise Falha(f"lista de ferros sem {', '.join(faltam)}")


def total_de_n(msg: str) -> int:
    """O maior N da mensagem de TRS_MALHA («(N1 a N28)» devolve 28; «(N3)» devolve 3)."""
    achado = re.search(r"\(N\d+(?: a N(\d+))?[,)]", msg)
    if achado is None:
        raise Falha(f"mensagem sem a faixa de N: «{msg[:200]}»")
    return int(achado.group(1) or re.search(r"N(\d+)", achado.group(0)).group(1))


def confere_faces_a1_malha(barras: list[dict]) -> str:
    """Planta A1 (elevação 12,5 m, espessura 0,30 m, cobrimento 0,05 m): as barras vão de z 12,55 (face
    de baixo) a 12,75 (face de cima), como no protótipo; nenhum vértice fora desse intervalo."""
    zs = [v[2] for b in barras for v in vertices_de(b)]
    if not zs:
        raise Falha("a malha não tem vértices")
    if abs(min(zs) - 12.55) > 1e-6 or abs(max(zs) - 12.75) > 1e-6:
        raise Falha(f"z das faces: de {min(zs):.6f} a {max(zs):.6f} (esperado de 12,55 a 12,75)")
    return f"z das duas faces de {min(zs):.5f} a {max(zs):.5f}"


def a15(base: Base, tmp: Path, ctx: dict) -> str:
    """A15 (Parte 4B, ``TRS_MALHA`` em planta): A1 com a abertura e um círculo de raio 0,4 m fora dela. O círculo
    sai como o polígono de 36 lados (mesma mensagem e mesmo total de barras); z das duas faces em 12,55 e 12,75;
    a lista traz N1 a N6; salvar, reabrir a cópia e rodar a lista de novo dá a mesma lista e as mesmas barras.
    Antes disso, a A1 só com a abertura, ponto a ponto contra o oráculo (±1e-5 m). O círculo muda as barras (ele
    corta as que passam por ele), então não se compara com a A1."""
    novo(base)
    contorno_a1 = cria_polilinha(base, CONTORNO_A1_MALHA, ELEV_MALHA)
    abertura_a1 = cria_polilinha(base, ABERTURA_A1_MALHA, 0.0)
    lanca_malha(base, ["plano=0"] + CAMPOS_BASE_MALHA, contorno_a1, [abertura_a1])
    ponto_a_ponto = confere_oraculo("A1", conjunto_no_desenho(base), ORACULO_A1)

    novo(base)
    contorno_p = cria_polilinha(base, CONTORNO_A1_MALHA, ELEV_MALHA)
    abertura_p = cria_polilinha(base, ABERTURA_A1_MALHA, 0.0)
    poligono = cria_polilinha(base, circulo_poligono(CENTRO_CIRCULO_A15, RAIO_CIRCULO_A15), 0.0)
    msg_poli = lanca_malha(base, ["plano=0"] + CAMPOS_BASE_MALHA, contorno_p, [abertura_p, poligono])

    novo(base)
    contorno = cria_polilinha(base, CONTORNO_A1_MALHA, ELEV_MALHA)
    abertura = cria_polilinha(base, ABERTURA_A1_MALHA, 0.0)
    circulo = cria_circulo(base, CENTRO_CIRCULO_A15, RAIO_CIRCULO_A15)
    msg = lanca_malha(base, ["plano=0"] + CAMPOS_BASE_MALHA, contorno, [abertura, circulo])
    if msg != msg_poli:
        raise Falha(f"círculo deu «{msg}», polígono deu «{msg_poli}»")
    if " barras em " not in msg:
        raise Falha(f"TRS_MALHA sem a contagem de barras: «{msg}»")
    total_n = total_de_n(msg)
    barras = conjunto_no_desenho(base)
    faces = confere_faces_a1_malha(barras)
    textos = textos_da_lista(base)
    posicoes_na_lista(textos, total_n)
    antes_barras = sorted(str(b.get("handle")) for b in barras)

    dwg = tmp / "a15-malha.dwg"
    salva(base, dwg)
    copia = copia_para_reabrir(dwg)
    abre(base, copia)
    time.sleep(1.0)
    barras_reabertas = conjunto_no_desenho(base)
    if len(barras_reabertas) != len(barras):
        raise Falha(f"reaberto com {len(barras_reabertas)} barras (antes {len(barras)})")
    textos_reabertos = textos_da_lista(base)
    posicoes_na_lista(textos_reabertos, total_n)
    if sorted(textos) != sorted(textos_reabertos):
        raise Falha("a lista depois de reabrir não é a mesma")
    return (f"{ponto_a_ponto}; círculo = polígono de 36 lados: «{msg}»; {faces}; lista com N1 a N{total_n}; reaberta "
            f"com {len(barras_reabertas)} barras e a mesma lista ({len(antes_barras)} handles)")


def a16(base: Base, tmp: Path, ctx: dict) -> str:
    """A16 (Parte 4B): a) vista vertical nova da A2 (a A1 deslocada (50; 30), R nesse ponto, A (100; 200), B
    (100,6; 200,8), cota 50): 148 barras em 16 conjuntos, ponto a ponto contra o oráculo da A2 (±1e-5 m), cada
    vértice na reta de A com direção (0,6; 0,8), e a mensagem termina com a referência; b) «mesma referência» no
    mesmo desenho: 148 barras novas, de novo iguais à A2; c) laje 20 × 4 m com traspasse de 70 cm na direção 1: 310
    barras em 10 conjuntos, 27 emendas por face, a lista com N1 a N6 e a linha «TRS_MALHA: aviso na direção 1: traspasse
    de 70 cm; o calculado para a barra na tensão máxima é 85 cm» (Parte 2B)."""
    novo(base)
    contorno = cria_polilinha(base, [(x + 50.0, y + 30.0) for x, y in CONTORNO_A1_MALHA], 7.0)
    abertura = cria_polilinha(base, [(x + 50.0, y + 30.0) for x, y in ABERTURA_A1_MALHA], 0.0)
    msg_v = lanca_malha(base, ["plano=2", f"cota_ref={COTA_REF_A16}"] + CAMPOS_BASE_MALHA, contorno, [abertura],
                        PONTOS_REFERENCIA_A2)
    if "148 barras em 16 conjuntos" not in msg_v:
        raise Falha(f"vertical deveria dar 148 barras em 16 conjuntos: «{msg_v}»")
    if not msg_v.endswith("; referência A (100,000; 200,000), cota 50,000 m"):
        raise Falha(f"vertical sem a referência no fim da mensagem: «{msg_v[-120:]}»")
    ponto_a_ponto_v = confere_oraculo("A2 (vertical)", conjunto_no_desenho(base), ORACULO_A2)
    # Vista vertical: a peça fica à ESQUERDA de A→B (normal (-0,8; 0,6)), com 30 cm de espessura e 5 cm de
    # cobrimento, então n em [0,05; 0,25]; s (ao longo de A→B, u = (0,6; 0,8)) em [0; 6] (contorno de 6 m);
    # z = cota + y do contorno, em [50; 54]. Um vértice fora desses limites conta.
    fora = 0
    amostra: list[list[float]] = []
    barras_v = conjunto_no_desenho(base)
    for barra in barras_v:
        for x, y, z in vertices_de(barra):
            n = (x - 100.0) * -0.8 + (y - 200.0) * 0.6
            s_ao_longo = (x - 100.0) * 0.6 + (y - 200.0) * 0.8
            if not (0.05 - 1e-6 <= n <= 0.25 + 1e-6 and -1e-6 <= s_ao_longo <= 6.0 + 1e-6
                    and 50.0 - 1e-6 <= z <= 54.0 + 1e-6):
                fora += 1
                if len(amostra) < 4:
                    amostra.append([x, y, z])
    if fora:
        raise Falha(f"{fora} vértice(s) fora da peça na vista vertical; primeiros: {amostra}")
    faixa_n = (min(n_de(v) for b in barras_v for v in vertices_de(b)),
               max(n_de(v) for b in barras_v for v in vertices_de(b)))
    textos_v = textos_da_lista(base)
    posicoes_na_lista(textos_v, total_de_n(msg_v))

    antes_mesma = {str(b.get("handle")) for b in conjunto_no_desenho(base)}
    contorno2 = cria_polilinha(base, [(x + 50.0, y + 30.0) for x, y in CONTORNO_A1_MALHA], 7.0)
    abertura2 = cria_polilinha(base, [(x + 50.0, y + 30.0) for x, y in ABERTURA_A1_MALHA], 0.0)
    msg_mesma = lanca_malha(base, ["plano=3"] + CAMPOS_BASE_MALHA, contorno2, [abertura2])
    if "148 barras em 16 conjuntos" not in msg_mesma or not msg_mesma.endswith(
            "; referência A (100,000; 200,000), cota 50,000 m"):
        raise Falha(f"«mesma referência» sem a da A2 no fim: «{msg_mesma[-160:]}»")
    barras_novas = [b for b in conjunto_no_desenho(base) if str(b.get("handle")) not in antes_mesma]
    ponto_a_ponto_mesma = confere_oraculo("A2 (mesma referência)", barras_novas, ORACULO_A2)

    novo(base)
    laje = cria_polilinha(base, CONTORNO_A7_MALHA, ELEV_MALHA)
    antes_16c = historico(base)
    msg_l = lanca_malha(base, ["plano=0"] + CAMPOS_BASE_MALHA + ["traspasse1=70"], laje, [])
    if "310 barras em 10 conjuntos" not in msg_l or "27 emenda(s) de 70 cm por face" not in msg_l:
        raise Falha(f"laje A7 sem 310 barras em 10 conjuntos e 27 emendas de 70 cm: «{msg_l}»")
    # Parte 2B: o aviso do traspasse digitado (70) abaixo do calculado (85) sai depois da mensagem final.
    time.sleep(0.3)
    exige_linha(novas(antes_16c, historico(base)),
                "TRS_MALHA: aviso na direção 1: traspasse de 70 cm; o calculado para a barra na tensão máxima é 85 cm",
                "A16 (c) aviso do traspasse")
    textos_l = textos_da_lista(base)
    posicoes_na_lista(textos_l, total_de_n(msg_l))
    maior = maior_c_unt(base)
    if maior > 1200.0:
        raise Falha(f"lista da laje A7 com comprimento unitário de {maior:g} cm (limite 1200 cm)")
    return (f"{ponto_a_ponto_v}; {ponto_a_ponto_mesma}; vertical: «{msg_v}», vértices dentro da peça (0 fora; n de "
            f"{faixa_n[0]:.3f} a {faixa_n[1]:.3f}); laje: «{msg_l}»; listas com N1 a N{total_de_n(msg_v)} e "
            f"N1 a N{total_de_n(msg_l)}; maior C.UNT da laje {maior:g} cm (até 1200)")


def maior_c_unt(base: Base) -> float:
    """Maior comprimento unitário (C.UNT., em cm) das POSIÇÕES da lista que está no desenho. Só as linhas com um
    N de posição (N1, N2...) à esquerda do cabeçalho «C.UNT.» entram: o resumo por aço e bitola, que fica embaixo
    do quadro, tem números na mesma coluna e não é posição."""
    pares = [(valor_texto(e) or "", coords_xy(e)) for e in entidades_do_tipo(base, "Text")]
    cabecalho = next((p for t, p in pares if t == "C.UNT." and p is not None), None)
    if cabecalho is None:
        raise Falha("a lista não tem a coluna «C.UNT.»")
    posicoes = [p for t, p in pares if p is not None and re.fullmatch(r"N\d+", t) and p[0] < cabecalho[0]]
    if not posicoes:
        raise Falha("a lista não tem linhas de posição (N1, N2...)")
    valores = []
    for texto, ponto in pares:
        if ponto is None or ponto[1] >= cabecalho[1] or not (cabecalho[0] - 0.2 <= ponto[0] < cabecalho[0] + 1.6):
            continue
        if not any(abs(ponto[1] - q[1]) < 0.05 for q in posicoes):
            continue
        try:
            valores.append(float(texto.replace(",", ".")))
        except ValueError:
            continue
    if not valores:
        raise Falha("a coluna C.UNT. das posições está vazia")
    return max(valores)


def n_de(v: list[float]) -> float:
    """Distância à reta A→B, para a esquerda (vista vertical da A16)."""
    return (v[0] - 100.0) * -0.8 + (v[1] - 200.0) * 0.6


def a17(base: Base, tmp: Path, ctx: dict) -> str:
    """A17 (Parte 4B): sobre a A1 de planta. a) TRS_MALHAEDITAR com espacamento2=25: a direção 1 da mensagem não
    muda e o total de barras muda; b) undo: volta às 148 barras; c) vértices (6; 0) e (6; 4) movidos para x 7 e
    edição sem mudança: barras até x ≥ 6,9; d) TRS_MALHAAPAGAR numa barra: 1 malha apagada, todas as barras
    somem; e) undo: as barras da malha com o vértice movido voltam. Antes, o caso do A1: a edição com «Escolher de
    novo» e a abertura de novo deixa 148; uma edição seguinte só com OK também deixa 148 (a escolha não fica
    guardada e a abertura não some)."""
    novo(base)
    contorno_b = cria_polilinha(base, CONTORNO_A1_MALHA, ELEV_MALHA)
    abertura_b = cria_polilinha(base, ABERTURA_A1_MALHA, 0.0)
    lanca_malha(base, ["plano=0"] + CAMPOS_BASE_MALHA, contorno_b, [abertura_b])
    if len(conjunto_no_desenho(base)) != 148:
        raise Falha(f"A1 deveria ter 148 barras (há {len(conjunto_no_desenho(base))})")
    msg_f = edita_malha(base, "f: escolher de novo, com a abertura", conjunto_no_desenho(base)[0],
                        ["aberturas=1"], selecao=[abertura_b])
    if "barras em" not in msg_f:
        raise Falha(f"edição com «Escolher de novo» sem mensagem de malha: «{msg_f[:200]}»")
    n_f = len(conjunto_no_desenho(base))
    if n_f != 148:
        raise Falha(f"edição com «Escolher de novo» e a abertura deu {n_f} barras (esperado 148)")
    msg_g = edita_malha(base, "g: só OK, depois da escolha", conjunto_no_desenho(base)[0], [])
    if "barras em" not in msg_g:
        raise Falha(f"segunda edição sem mensagem de malha: «{msg_g[:200]}»")
    n_g = len(conjunto_no_desenho(base))
    if n_g != 148:
        raise Falha(f"edição só com OK, depois de «Escolher de novo», deu {n_g} barras (esperado 148)")

    novo(base)
    contorno = cria_polilinha(base, CONTORNO_A1_MALHA, ELEV_MALHA)
    abertura = cria_polilinha(base, ABERTURA_A1_MALHA, 0.0)
    msg0 = lanca_malha(base, ["plano=0"] + CAMPOS_BASE_MALHA, contorno, [abertura])
    n0 = len(conjunto_no_desenho(base))
    if n0 != 148:
        raise Falha(f"A1 deveria ter 148 barras (há {n0})")

    msg1 = edita_malha(base, "a: espacamento2=25", conjunto_no_desenho(base)[0], ["espacamento2=25"])
    n1 = len(conjunto_no_desenho(base))
    if n1 == n0:
        raise Falha(f"a edição não mudou o total de barras ({n1})")
    dir1_0 = trecho_direcao(msg0, 1)
    dir1_1 = trecho_direcao(msg1, 1)
    if dir1_0 != dir1_1:
        raise Falha(f"direção 1 mudou com a edição da 2: «{dir1_0}» e «{dir1_1}»")
    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    n_undo = len(conjunto_no_desenho(base))
    if n_undo != n0:
        raise Falha(f"undo da edição deixou {n_undo} barras (esperado {n0})")

    poli = entidades_do_tipo(base, "LwPolyline")
    h_poli = next((str(e.get("handle")) for e in poli if e.get("handle") is not None), None)
    if h_poli is None:
        raise Falha("a polilinha do contorno não tem handle")
    for indice in (1, 2):
        muda_vertice_a14(base, h_poli, indice, 7.0)
    msg2 = edita_malha(base, "c: contorno com vértice movido", conjunto_no_desenho(base)[0], [])
    barras2 = conjunto_no_desenho(base)
    n2 = len(barras2)
    x_max = max((x for b in barras2 for x, _y, _z in vertices_de(b)), default=0.0)
    if x_max < 6.9:
        raise Falha(f"com o vértice em x 7 as barras chegam só a x {x_max:.3f}")

    msg_apaga = apaga_malha(base, barras2[0])
    if "1 malha(s) apagada(s)" not in msg_apaga or f"{n2} barra(s)" not in msg_apaga:
        raise Falha(f"apagar sem «1 malha(s) apagada(s)» e «{n2} barra(s)»: «{msg_apaga}»")
    if conjunto_no_desenho(base):
        raise Falha("ainda há barras da malha depois de apagar")

    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    n_volta = len(conjunto_no_desenho(base))
    if n_volta != n2:
        raise Falha(f"undo do apagar deixou {n_volta} barras (esperado {n2})")
    return (f"A1 «Escolher de novo» com a abertura: {n_f} barras; só OK depois: {n_g}; a) espacamento2=25: "
            f"«{msg1[:90]}», direção 1 igual, undo → {n_undo}; c) vértice x 7: «{msg2[:90]}», "
            f"x máximo {x_max:.3f}; d) «{msg_apaga}»; e) undo → {n_volta} barras")


def trecho_direcao(msg: str, numero: int) -> str:
    """O trecho «direção N: …» da mensagem de TRS_MALHA (até o próximo «; direção» ou o fim)."""
    marca = f"direção {numero}:"
    inicio = msg.find(marca)
    if inicio < 0:
        raise Falha(f"mensagem sem «{marca}»: «{msg[:200]}»")
    fim = msg.find("; direção", inicio + 1)
    return msg[inicio:] if fim < 0 else msg[inicio:fim]


# ---- Parte C2b: contorno do concreto no corte e no refazer (A18 e A19) ----
CONCRETO_SINTETICO = RAIZ_CIVIL / "crates" / "aco_lista" / "tests" / "dados" / "concreto_sintetico.ifc"
CAMADA_CONCRETO_CORTE = "ARM_CORTE_CONCRETO"
IMPORTA_CONCRETO_SINTETICO = "concreto: 6 peças, 7 sólidos, 1 aberturas guardados no desenho"
IMPORTA_CONCRETO_SFQ = "concreto: 57 peças, 130 sólidos, 2 aberturas guardados no desenho"
CONTORNO_CONCRETO_A18 = "contorno do concreto de 4 peça(s)"
SEM_LISTA_CORTE_A18 = "sem lista de armaduras no desenho; o corte sai só com o concreto"
RE_CONTORNO_CONCRETO = re.compile(r"contorno do concreto de (\d+) peça\(s\)")
POLILINHAS_CONCRETO_A18 = 5
CONTORNO_CONCRETO_SFQ = (10, 20)
DESLOCAMENTO_CONCRETO_A18 = 50.0
TOL_CONCRETO_M = 1e-6


def polilinhas_concreto_corte(base: Base) -> list[dict]:
    """As polilinhas da camada do contorno do concreto (``LwPolyline``, tipo ``Polyline`` no query)."""
    return [e for e in entidades_do_tipo(base, "Polyline") if e.get("layer") == CAMADA_CONCRETO_CORTE]


def vertices_lwpolyline(entidade: dict) -> list[list[float]]:
    """Vértices (x, y) de uma ``LwPolyline`` do query: a lista de dicionários com ``location``."""
    for lista in acha_listas(entidade, "vertices"):
        if lista and isinstance(lista[0], dict) and "location" in lista[0]:
            saida = []
            for v in lista:
                loc = v.get("location", {}) if isinstance(v, dict) else {}
                saida.append([_numero(loc.get("x")), _numero(loc.get("y"))])
            return saida
    raise Falha("a polilinha de concreto não mostra os vértices no query")


def primeiros_vertices(polis: list[dict]) -> list[tuple[float, float]]:
    """Primeiro vértice (x, y) de cada polilinha, em ordem."""
    saida = []
    for e in polis:
        vertices = vertices_lwpolyline(e)
        if not vertices:
            raise Falha("polilinha de concreto sem vértices")
        saida.append((vertices[0][0], vertices[0][1]))
    return sorted(saida)


def perto_listas_xy(a: list[tuple[float, float]], b: list[tuple[float, float]]) -> bool:
    """Duas listas de (x, y) do mesmo tamanho, ponto a ponto, dentro de ``TOL_CONCRETO_M``."""
    return len(a) == len(b) and all(
        abs(p[0] - q[0]) <= TOL_CONCRETO_M and abs(p[1] - q[1]) <= TOL_CONCRETO_M for p, q in zip(a, b))


def fechada_do_query(entidade: dict) -> bool | None:
    """``is_closed`` da polilinha no query, ou ``None`` se o query não mostra o fechamento."""
    valor = procura_chave(entidade, "is_closed")
    if valor is None:
        valor = procura_chave(entidade, "closed")
    return None if valor is None else bool(valor)


def contorno_do_history(linhas: list[str]) -> int:
    """Número de peças do «contorno do concreto de N peça(s)» da linha do history."""
    for linha in linhas:
        m = RE_CONTORNO_CONCRETO.search(linha)
        if m:
            return int(m.group(1))
    raise Falha("o history não mostrou o contorno do concreto do corte")


def concreto_do_corte(base: Base, nome: str) -> list[dict]:
    """As polilinhas de concreto que são do corte ``nome`` (pelos handles do corte)."""
    alvos = set(handles_do_corte(base, nome))
    return [e for e in polilinhas_concreto_corte(base) if str(e.get("handle")) in alvos]


def a18(base: Base, tmp: Path, ctx: dict) -> str:
    if not CONCRETO_SINTETICO.is_file():
        raise Falha("o IFC sintético de concreto não existe em crates/aco_lista/tests/dados")
    # Desenho novo SEM lista de barras: só o IFC de concreto (prova o corte só de concreto).
    novo(base)
    importadas, _ = importa_ifc(base, CONCRETO_SINTETICO)
    exige(importadas, IMPORTA_CONCRETO_SINTETICO)
    # Corte «K1» em planta, cota 4,5, janela (0; 15) a (20; 35) (pega as 4 peças inteiras), inserção (100; 200), escala 50.
    final, novas_corte, t = monta_corte(base, "K1", [0.0, 15.0, 4.5], [20.0, 35.0, 4.5], [100.0, 200.0, 0.0],
                                        tipo="1", escala="50", cota_planta="4,5")
    if RESUMO_CORTE.search(final) is None:
        raise Falha(f"o corte K1 não foi desenhado: {final[:300]}")
    exige(novas_corte, CONTORNO_CONCRETO_A18)
    exige(novas_corte, SEM_LISTA_CORTE_A18)
    if t >= LIMITE_CORTE_S:
        raise Falha(f"TRS_ARMADURACORTE levou {t:.2f} s (limite {LIMITE_CORTE_S:g} s)")
    polis = concreto_do_corte(base, "K1")
    if len(polis) != POLILINHAS_CONCRETO_A18:
        raise Falha(f"{len(polis)} polilinhas de concreto no corte K1 (esperado {POLILINHAS_CONCRETO_A18})")
    fechamentos = [fechada_do_query(e) for e in polis]
    if any(f is False for f in fechamentos):
        raise Falha("há polilinha de concreto aberta (esperado todas fechadas)")
    sem_fechamento = sum(1 for f in fechamentos if f is None)
    # Pilar BIM com os valores padrão (centro em (0; 0), z de 0 a 3): o plano z = 4,5 não o corta, então refaz K1
    # (o concreto não pode diminuir) e desenha um 2º corte «K2» em cota 1, sobre o pilar.
    cria_pilar(base)
    final_r, _ = refaz_corte(base, "K1")
    if RESUMO_REFEITO.search(final_r) is None:
        raise Falha(f"o TRS_ARMADURACORTEREFAZER não refez K1: {final_r[:300]}")
    n_com_pilar = len(concreto_do_corte(base, "K1"))
    if n_com_pilar < POLILINHAS_CONCRETO_A18:
        raise Falha(f"o refazer com o pilar diminuiu o concreto de K1: {n_com_pilar} polilinhas")
    final_k2, novas_k2, _ = monta_corte(base, "K2", [-2.0, -2.0, 1.0], [2.0, 2.0, 1.0], [300.0, 200.0, 0.0],
                                        tipo="1", escala="50", cota_planta="1")
    if RESUMO_CORTE.search(final_k2) is None:
        raise Falha(f"o corte K2 sobre o pilar não foi desenhado: {final_k2[:300]}")
    n_pecas_k2 = contorno_do_history(novas_k2)
    if n_pecas_k2 < 1:
        raise Falha("o corte K2 sobre o pilar não pegou peça de concreto")
    polis_k2 = concreto_do_corte(base, "K2")
    if not polis_k2:
        raise Falha("o corte K2 sobre o pilar não tem polilinha de concreto")
    # Move todo o corte K1 (inclusive o concreto) 50 m em x e refaz: o concreto de K1 acompanha, o de K2 fica.
    antes_mover = primeiros_vertices(concreto_do_corte(base, "K1"))
    k2_antes = primeiros_vertices(polis_k2)
    alvos = handles_do_corte(base, "K1")
    if not alvos:
        raise Falha("o corte K1 não tem entidades para mover")
    resposta = move_entidades(base, "mover o corte K1 inteiro", alvos, [DESLOCAMENTO_CONCRETO_A18, 0.0])
    if resposta.get("ok") is not True:
        raise Falha(f"o move do corte K1 não foi aceito: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    handles_movidos = sorted(str(e.get("handle")) for e in concreto_do_corte(base, "K1"))
    final_m, novas_m = refaz_corte(base, "K1")
    exige(novas_m, "estava deslocado")
    depois_mover = concreto_do_corte(base, "K1")
    if set(handles_movidos) & {str(e.get("handle")) for e in depois_mover}:
        raise Falha("o refazer não trocou as polilinhas de concreto de K1 (os handles são os mesmos de antes)")
    deslocados = sorted((x + DESLOCAMENTO_CONCRETO_A18, y) for x, y in antes_mover)
    if len(depois_mover) != len(antes_mover) or not perto_listas_xy(deslocados, primeiros_vertices(depois_mover)):
        raise Falha("depois de mover o corte 50 m e refazer, o concreto de K1 não foi com ele")
    if not perto_listas_xy(k2_antes, primeiros_vertices(concreto_do_corte(base, "K2"))):
        raise Falha("o refazer de K1 mexeu no concreto de K2")
    movido = primeiros_vertices(depois_mover)
    # Um undo volta ao estado de antes do refazer: as polilinhas de antes (handles), na posição já movida.
    base.pede("undo", {"op": "undo"})
    time.sleep(0.5)
    apos_undo = concreto_do_corte(base, "K1")
    if sorted(str(e.get("handle")) for e in apos_undo) != handles_movidos:
        raise Falha("o undo depois do refazer não trouxe de volta as polilinhas de antes (handles diferentes)")
    if len(apos_undo) != len(antes_mover) or not perto_listas_xy(movido, primeiros_vertices(apos_undo)):
        raise Falha("o undo depois do refazer não voltou ao estado de antes dele")
    # Salva, reabre a cópia e refaz «Todos»: mesma quantidade e mesmos primeiros vértices de antes de salvar.
    antes_salvar = primeiros_vertices(polilinhas_concreto_corte(base))
    pasta = tmp / "a18"
    pasta.mkdir()
    dwg = pasta / "concreto-corte.dwg"
    salva(base, dwg)
    abre(base, copia_para_reabrir(dwg))
    final_t, _ = refaz_corte(base, "Todos")
    if RESUMO_REFEITO.search(final_t) is None:
        raise Falha(f"o refazer depois de reabrir não refez: {final_t[:300]}")
    reaberto = polilinhas_concreto_corte(base)
    if len(reaberto) != len(antes_salvar) or not perto_listas_xy(antes_salvar, primeiros_vertices(reaberto)):
        raise Falha("depois de reabrir e refazer, o concreto mudou de quantidade ou de posição")
    return (f"contorno de 4 peça(s) com {POLILINHAS_CONCRETO_A18} polilinhas ({sem_fechamento} sem o fechamento no "
            f"query) em {t:.2f} s, sem lista de barras; pilar BIM padrão: K1 com {n_com_pilar} polilinhas (anotado); "
            f"K2 sobre o pilar: contorno de {n_pecas_k2} peça(s) e {len(polis_k2)} polilinha(s); move de 50 m e refaz: "
            f"concreto de K1 junto, K2 parado; undo volta (handles conferidos); salvo, reaberto e refeito com Todos: "
            f"{len(reaberto)} polilinhas, mesmos primeiros vértices")


def janela_do_modelo_sfq(base: Base) -> tuple[list[float], list[float], list[float]]:
    """Janela que pega o modelo SFQ inteiro (pelos vértices das Polyline3D), em z = 3, como no A8."""
    desenha_3d(base, "*")
    xs: list[float] = []
    ys: list[float] = []
    for e in entidades_3d(base):
        for vertices in acha_listas(e, "vertices"):
            for v in vertices:
                pos = v.get("position", {}) if isinstance(v, dict) else {}
                xs.append(_numero(pos.get("x")))
                ys.append(_numero(pos.get("y")))
    if not xs:
        raise Falha("o modelo não tem vértices para dimensionar a janela")
    a = [min(xs) - 1.0, min(ys) - 1.0, float(COTA_PLANO_SFQ)]
    b = [max(xs) + 1.0, max(ys) + 1.0, float(COTA_PLANO_SFQ)]
    return a, b, [max(xs) + 10.0, min(ys), 0.0]


def a19(base: Base, tmp: Path, ctx: dict) -> str:
    caminho_sfq = os.environ.get(VAR_SFQ)
    if not caminho_sfq:
        raise Pulado(f"{VAR_SFQ} não definida")
    sfq = Path(caminho_sfq)
    if not sfq.is_file():
        raise Falha("o arquivo indicado por TR_GABARITO_SFQ_IFC não existe")
    novo(base)
    importadas, t_imp = importa_ifc(base, sfq)
    exige(importadas, IMPORTA_CONCRETO_SFQ)
    if t_imp >= LIMITE_IMPORTAR_S:
        raise Falha(f"a importação levou {t_imp:.2f} s (limite {LIMITE_IMPORTAR_S:g} s)")
    a, b, insercao = janela_do_modelo_sfq(base)
    final, novas_c, t = monta_corte(base, "P4", a, b, insercao, tipo="1", escala="50", cota_planta=COTA_PLANO_SFQ)
    m = RESUMO_CORTE.search(final)
    if not m:
        raise Falha(f"o corte do SFQ não foi desenhado: {final[:300]}")
    chamadas = int(m.group(1))
    if not CHAMADAS_SFQ[0] <= chamadas <= CHAMADAS_SFQ[1]:
        raise Falha(f"{chamadas} chamadas (esperado {CHAMADAS_SFQ[0]} a {CHAMADAS_SFQ[1]})")
    if t >= LIMITE_CORTE_S:
        raise Falha(f"TRS_ARMADURACORTE levou {t:.2f} s (limite {LIMITE_CORTE_S:g} s)")
    pecas = contorno_do_history(novas_c)
    if not CONTORNO_CONCRETO_SFQ[0] <= pecas <= CONTORNO_CONCRETO_SFQ[1]:
        raise Falha(f"contorno de {pecas} peças (esperado {CONTORNO_CONCRETO_SFQ[0]} a {CONTORNO_CONCRETO_SFQ[1]})")
    n_polis = len(polilinhas_concreto_corte(base))
    pasta = tmp / "a19"
    pasta.mkdir()
    dwg = pasta / "sfq-concreto.dwg"
    salva(base, dwg)
    abre(base, copia_para_reabrir(dwg))
    final_r, novas_r = refaz_corte(base, "Todos")
    if RESUMO_REFEITO.search(final_r) is None:
        raise Falha(f"o refazer depois de reabrir não refez: {final_r[:300]}")
    pecas_r = contorno_do_history(novas_r)
    if pecas_r != pecas:
        raise Falha(f"refazer depois de reabrir deu contorno de {pecas_r} peças (antes {pecas})")
    n_polis_r = len(polilinhas_concreto_corte(base))
    if n_polis_r != n_polis:
        raise Falha(f"depois de reabrir e refazer, {n_polis_r} polilinhas de concreto (antes {n_polis})")
    return (f"importação do concreto em {t_imp:.2f} s ({IMPORTA_CONCRETO_SFQ}); corte em planta z = {COTA_PLANO_SFQ} "
            f"com {chamadas} chamadas em {t:.2f} s e contorno de {pecas} peça(s) ({n_polis} polilinhas); salvo, "
            f"reaberto e refeito com Todos: contorno de {pecas_r} peça(s), {n_polis_r} polilinhas")
# ---- Parte 5B: IFC de saída por conjunto (A20 a A27) ----
COMANDO_LAJE = "TRS_LAJE"
TITULO_LAJE = "TRSul BIM: Laje Maciça 3D"
CAMPOS_LAJE_A22 = ["id=L1", "x=0", "y=0", "largura_x=6", "largura_y=4", "cota_topo=13", "espessura=1"]
NOME_BARRA_A21 = "BL-1"
RESUMO_EXPORTACAO_5B = re.compile(
    r"(\d+) conjunto\(s\) de armadura: (\d+) pelo nome, (\d+) pela posição, (\d+) em grupo, (\d+) sem peça")
IFCS_5B: list[Path] = []  # cada .ifc gravado pelos casos A20 a A27, pela A30 e pela A53 (validador e --guardar-ifc)
GUARDAR_IFC: Path | None = None  # pasta de --guardar-ifc: cada .ifc é copiado ao ser gravado


def ids_conjunto_no_desenho(base: Base) -> set[str]:
    """Ids distintos do carimbo ``CONJUNTO`` das barras do desenho (um por conjunto)."""
    ids: set[str] = set()
    for entidade in conjunto_no_desenho(base):
        for valores in acha_listas(entidade, "values"):
            if valores and valores[0] == {"String": "CONJUNTO"} and len(valores) >= 3:
                ids.add(str(valores[2].get("String")))
                break
    return ids


def cria_laje(base: Base, campos: list[str]) -> None:
    """Laje BIM pelo ``TRS_LAJE`` com os campos dados (mesmo caminho do ``cria_pilar``)."""
    antes = historico(base)
    abre_comando(base, COMANDO_LAJE)
    if not espera_titulo(base, TITULO_LAJE, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_LAJE}» não abriu em {PRAZO_JANELA:g} s")
    for campo in campos:
        acao(base, campo)
    acao(base, "submit")
    criada = espera_texto(base, antes, ("TRS_BIM: ", "TRS_LAJE: ", "`L1`"), PRAZO_JANELA * 4)
    if "criado" not in criada and "substituído" not in criada:
        raise Falha(f"a laje não foi criada: {criada[:300]}")
    fecha_janela_se_aberta(base)


def exporta_ifc_msg(base: Base, ifc: Path, barras: str | None = None) -> tuple[str, str, float]:
    """``TRS_EXPORTARIFC`` pela janela (EPSG, arquivo e, se dado, a opção de barras por texto). Devolve o texto do
    IFC, a mensagem final e o tempo até ela. O arquivo entra em ``IFCS_5B`` para o validador."""
    antes = historico(base)
    abre_comando(base, COMANDO_EXPORTAR)
    if not espera_titulo(base, TITULO_EXPORTAR, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_EXPORTAR}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"epsg={EPSG}")
    acao(base, f"arquivo={ifc}")
    if barras is not None:
        acao(base, f"barras={barras}")
    inicio = time.monotonic()
    acao(base, "submit")
    final = espera_texto(base, antes, ("TRSul BIM: IFC ", "TRS_EXPORTARIFC: "), PRAZO_COMANDO)
    decorrido = time.monotonic() - inicio
    if "TRSul BIM: IFC " not in final:
        raise Falha(f"a exportação não deu certo: {final[:300]}")
    fecha_janela_se_aberta(base)
    if not ifc.is_file():
        raise Falha(f"o IFC não existe: {ifc}")
    IFCS_5B.append(ifc)
    if GUARDAR_IFC is not None:
        GUARDAR_IFC.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ifc, GUARDAR_IFC / ifc.name)
    return ifc.read_text(encoding="utf-8"), final, decorrido


def resumo_vinculo(final: str) -> tuple[int, int, int, int, int]:
    """Total, pelo nome, pela posição, em grupo e sem peça, da mensagem de ``TRS_EXPORTARIFC``."""
    achado = RESUMO_EXPORTACAO_5B.search(final)
    if achado is None:
        raise Falha(f"mensagem sem o resumo de conjuntos: «{final[:300]}»")
    return tuple(int(g) for g in achado.groups())  # type: ignore[return-value]


def barras_ifc(texto: str) -> list[str]:
    return re.findall(r"#(\d+)=IFCREINFORCINGBAR\(", texto)


def agregadas_a(texto: str, pai: str) -> list[str]:
    """Ids das barras que estão em ``IFCRELAGGREGATES`` cujo pai é ``#pai``."""
    ids: list[str] = []
    for corpo in re.findall(rf"=IFCRELAGGREGATES\('[^']*',#\d+,[^,]*,[^,]*,#{pai},\(([^)]*)\)\);", texto):
        ids += re.findall(r"#(\d+)", corpo)
    return ids


def a20(base: Base, tmp: Path, ctx: dict) -> str:
    """A20 (Parte 5B): desenho só com uma malha (A1, sem peça BIM), nome vazio. Exporta; uma IFCREINFORCINGBAR por
    conjunto da malha; nenhum IFCELEMENTASSEMBLY; mensagem com «sem peça»."""
    novo(base)
    contorno = cria_polilinha(base, CONTORNO_A1_MALHA, ELEV_MALHA)
    abertura = cria_polilinha(base, ABERTURA_A1_MALHA, 0.0)
    lanca_malha(base, ["plano=0", "nome_peca="] + CAMPOS_BASE_MALHA, contorno, [abertura])
    conjuntos = len(ids_conjunto_no_desenho(base))
    texto, final, _ = exporta_ifc_msg(base, tmp / "a20-malha-sem-peca.ifc")
    barras = barras_ifc(texto)
    if len(barras) != conjuntos or conjuntos == 0:
        raise Falha(f"{len(barras)} IFCREINFORCINGBAR para {conjuntos} conjunto(s) da malha")
    if "IFCELEMENTASSEMBLY(" in texto:
        raise Falha("há IFCELEMENTASSEMBLY sem nome digitado")
    total, pelo_nome, pela_posicao, em_grupo, sem_peca = resumo_vinculo(final)
    if "sem peça" not in final or sem_peca != conjuntos or total != conjuntos:
        raise Falha(f"mensagem sem «sem peça» para os {conjuntos} conjuntos: «{final[:300]}»")
    return (f"{len(barras)} IFCREINFORCINGBAR = {conjuntos} conjunto(s) da malha, nenhum IFCELEMENTASSEMBLY; "
            f"«{final[:200]}»")


def a21(base: Base, tmp: Path, ctx: dict) -> str:
    """A21 (Parte 5B): ``TRS_BARRA`` com o nome «BL-1» (sem peça BIM com esse nome). Um IFCELEMENTASSEMBLY com
    'BL-1' e a barra agregada a ele; 1 em grupo na mensagem."""
    novo(base)
    _, _, barras = passa_no_contorno(base, PONTOS_CONTORNO_A10, 0.0,
                                     campos=CAMPOS_U_CONTORNO + [f"nome_peca={NOME_BARRA_A21}"])
    if len(barras) != N_BARRAS_A10:
        raise Falha(f"{len(barras)} barras da TRS_BARRA (esperadas {N_BARRAS_A10})")
    texto, final, _ = exporta_ifc_msg(base, tmp / "a21-grupo.ifc")
    achado = re.search(rf"#(\d+)=IFCELEMENTASSEMBLY\('[^']*',#\d+,'{re.escape(NOME_BARRA_A21)}'", texto)
    if achado is None:
        raise Falha(f"sem IFCELEMENTASSEMBLY '{NOME_BARRA_A21}'")
    grupo = achado.group(1)
    barras_ifc_ids = barras_ifc(texto)
    agregadas = agregadas_a(texto, grupo)
    if len(barras_ifc_ids) != 1 or sorted(agregadas) != sorted(barras_ifc_ids):
        raise Falha(f"o grupo agrega {agregadas}; barras no IFC: {barras_ifc_ids}")
    total, pelo_nome, pela_posicao, em_grupo, sem_peca = resumo_vinculo(final)
    if em_grupo != 1 or pelo_nome != 0:
        raise Falha(f"mensagem sem 1 conjunto em grupo: «{final[:300]}»")
    return (f"IFCELEMENTASSEMBLY '{NOME_BARRA_A21}' agrega a única IFCREINFORCINGBAR; «{final[:200]}»")


def a22(base: Base, tmp: Path, ctx: dict) -> str:
    """A22 (Parte 5B): laje BIM L1 (6 × 4 m, cota 13, espessura 1) e a malha A1 dentro dela, nome vazio. Todas as
    barras da malha em IFCRELAGGREGATES cujo pai é a IFCSLAB; mensagem com «pela posição». Guarda o IFC e o quadro
    para A23 e A24."""
    novo(base)
    cria_laje(base, CAMPOS_LAJE_A22)
    contorno = cria_polilinha(base, CONTORNO_A1_MALHA, ELEV_MALHA)
    abertura = cria_polilinha(base, ABERTURA_A1_MALHA, 0.0)
    lanca_malha(base, ["plano=0", "nome_peca="] + CAMPOS_BASE_MALHA, contorno, [abertura])
    conjuntos = len(ids_conjunto_no_desenho(base))
    ifc = tmp / "a22-laje.ifc"
    texto, final, _ = exporta_ifc_msg(base, ifc)
    lajes = re.findall(r"#(\d+)=IFCSLAB\(", texto)
    if len(lajes) != 1:
        raise Falha(f"{len(lajes)} IFCSLAB (esperada 1)")
    barras = barras_ifc(texto)
    if len(barras) != conjuntos:
        raise Falha(f"{len(barras)} IFCREINFORCINGBAR para {conjuntos} conjunto(s)")
    if sorted(agregadas_a(texto, lajes[0])) != sorted(barras):
        raise Falha("nem todas as barras da malha estão agregadas à IFCSLAB")
    total, pelo_nome, pela_posicao, em_grupo, sem_peca = resumo_vinculo(final)
    if "pela posição" not in final or pela_posicao != conjuntos:
        raise Falha(f"mensagem sem «pela posição» para os {conjuntos} conjuntos: «{final[:300]}»")
    ctx["ifc_a22"] = ifc
    ctx["quadro_a22"] = quadro_com_posicoes(base)
    return (f"{len(barras)} IFCREINFORCINGBAR, todas agregadas à IFCSLAB L1; «{final[:200]}»")


def a23(base: Base, tmp: Path, ctx: dict) -> str:
    """A23 (Parte 5B): edita a malha da A22 (``TRS_MALHAEDITAR``) sem mudar nada: o nome (vazio) e a exportação ficam
    iguais (texto do IFC sem GUIDs, números e carimbos); depois digita «L1» (nome da laje): mensagem com «pelo nome»."""
    antes_txt, antes_msg, _ = exporta_ifc_msg(base, tmp / "a23-antes.ifc")
    edita_malha(base, "A23 sem mudança", conjunto_no_desenho(base)[0], [])
    depois_txt, depois_msg, _ = exporta_ifc_msg(base, tmp / "a23-depois.ifc")
    # DESVIO DECLARADO: a chave J<id> (briefing, seção 2) muda quando a malha é reeditada (o id é novo). Ela sai no
    # rótulo «Conjunto» (IFCLABEL) e na Tag da IFCREINFORCINGBAR. Só essa chave é ignorada; o resto tem de ser igual.
    sem_chave = re.compile(r"'J\d+'")
    antes_cmp = sem_chave.sub("'J'", antes_txt)
    depois_cmp = sem_chave.sub("'J'", depois_txt)
    if normaliza_ifc(antes_cmp) != normaliza_ifc(depois_cmp):
        raise Falha("a exportação mudou depois da edição sem mudança")
    if resumo_vinculo(antes_msg) != resumo_vinculo(depois_msg):
        raise Falha(f"resumo mudou: «{antes_msg[:200]}» → «{depois_msg[:200]}»")
    edita_malha(base, "A23 digita L1", conjunto_no_desenho(base)[0], ["nome_peca=L1"])
    nome_txt, nome_msg, _ = exporta_ifc_msg(base, tmp / "a23-nome.ifc")
    total, pelo_nome, pela_posicao, em_grupo, sem_peca = resumo_vinculo(nome_msg)
    if "pelo nome" not in nome_msg or pelo_nome != total or total == 0:
        raise Falha(f"mensagem sem «pelo nome» para os {total} conjuntos: «{nome_msg[:300]}»")
    if len(re.findall(r"#\d+=IFCSLAB\(", nome_txt)) != 1:
        raise Falha("a laje sumiu depois de digitar o nome")
    return (f"edição sem mudança: IFC igual (sem GUIDs, números e carimbos); com «L1»: «{nome_msg[:200]}»")


def a24(base: Base, tmp: Path, ctx: dict) -> str:
    """A24 (Parte 5B): desenho novo, ``TRS_ARMADURAIFC`` do IFC da A22 → ``TRS_LISTAFERROS``: mesmo quadro da A22
    (N, quantidade e comprimento, posição a posição)."""
    if "ifc_a22" not in ctx:
        raise Falha("o A22 não deixou o IFC da laje (o caso anterior falhou)")
    novo(base)
    novas, decorrido = importa_ifc(base, ctx["ifc_a22"])
    quadro = quadro_com_posicoes(base)
    if quadro != ctx["quadro_a22"]:
        raise Falha("o quadro importado não é o da A22 (textos ou posições diferentes)")
    return (f"quadro igual ao da A22 ({len(quadro)} textos, cada um na mesma posição), importação em {decorrido:.2f} s")


def a25(base: Base, tmp: Path, ctx: dict) -> str:
    """A25 (Parte 5B): no desenho da A24, ``TRS_BARRA`` lançada no contorno. Exporta «Só as lançadas no TRSul»: 1
    IFCREINFORCINGBAR; «Todas»: as importadas mais 1."""
    if "ifc_a22" not in ctx:
        raise Falha("o A24 não rodou (o A22 falhou)")
    texto0, _, _ = exporta_ifc_msg(base, tmp / "a25-importadas.ifc", barras="Todas")
    importadas = len(barras_ifc(texto0))
    _, _, barras = passa_no_contorno(base, PONTOS_CONTORNO_A10, 0.0)
    if len(barras) != N_BARRAS_A10:
        raise Falha(f"{len(barras)} barras da TRS_BARRA (esperadas {N_BARRAS_A10})")
    texto_so, _, _ = exporta_ifc_msg(base, tmp / "a25-so-trsul.ifc", barras="Só as lançadas no TRSul")
    so = len(barras_ifc(texto_so))
    if so != 1:
        raise Falha(f"«Só as lançadas no TRSul» deu {so} IFCREINFORCINGBAR (esperada 1)")
    texto_todas, _, _ = exporta_ifc_msg(base, tmp / "a25-todas.ifc", barras="Todas")
    todas = len(barras_ifc(texto_todas))
    if todas != importadas + 1:
        raise Falha(f"«Todas» deu {todas} IFCREINFORCINGBAR (esperadas {importadas} + 1)")
    return f"Só as lançadas: {so}; Todas: {todas} = {importadas} importadas + 1"


COMANDO_AVULSA_ROTEIRO = "TRS_POSICAOAVULSA"
TITULO_AVULSA = "TRSul: posição avulsa (2D)"
CAMPOS_AVULSA_A26 = ["aco=0", "bitola=12.5", "quantidade=4", "c_unt_cm=120", "formato=51", "cota_a=20", "cota_b=30"]


def cria_avulsa(base: Base, campos: list[str]) -> str:
    """``TRS_POSICAOAVULSA`` pela janela com os campos dados. Devolve a mensagem de cadastro."""
    antes = historico(base)
    abre_comando(base, COMANDO_AVULSA_ROTEIRO)
    if not espera_titulo(base, TITULO_AVULSA, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_AVULSA}» não abriu em {PRAZO_JANELA:g} s")
    for campo in campos:
        acao(base, campo)
    acao(base, "submit")
    cadastrada = espera_texto(base, antes, ("cadastrada", f"{COMANDO_AVULSA_ROTEIRO}: "), PRAZO_JANELA * 4)
    if "cadastrada" not in cadastrada:
        raise Falha(f"a avulsa não foi cadastrada: {cadastrada[:300]}")
    fecha_janela_se_aberta(base)
    return cadastrada


X_RETAS_A26 = (650000.0, 650012.3)
Y_RETAS_A26 = 7000000.0
VAO_RETAS_A26 = 3.115
CAMPOS_RETA_A26 = ["modo=0", "formato=0", "aco=0", "bitola=4", "a=", "b=", "c=", "gancho_inicio=0", "gancho_fim=0",
                   "cobrimento=5", "peca=3", "espacamento=15", "quantidade="]


def a26(base: Base, tmp: Path, ctx: dict) -> str:
    """A26 (Parte 5B, I1c, I8, B1): desenho com laje, um TRS_BARRA (N1, Ø12,5, 21 barras), uma avulsa e uma malha A1 dentro
    da laje (como no A20/A22). Exporta e importa o próprio arquivo (TRS_ARMADURAIFC): as posições já lançadas (a barra
    e as da malha) não entram de novo; a avulsa não dobra (mensagem da absorção, item 3b); e o quadro (TRS_LISTAFERROS)
    fica igual ao de antes, texto a texto e posição a posição. O quadro traz a tabela de peso e o total, então o peso
    total também fica igual. B1: duas retas iguais de 3,115 m (x = 650000,0 e 650012,3, cortes 302 e 301 cm) caem no mesmo
    N; o IFC tem de sair com 3,02 m nas duas, a reimportação não pode renumerar nem dobrar o aço."""
    novo(base)
    cria_laje(base, CAMPOS_LAJE_A22)
    _, _, barras = passa_no_contorno(base, PONTOS_CONTORNO_A10, 0.0)
    if len(barras) != N_BARRAS_A10:
        raise Falha(f"{len(barras)} barras da TRS_BARRA (esperadas {N_BARRAS_A10})")
    cadastrada = cria_avulsa(base, CAMPOS_AVULSA_A26)
    contorno = cria_polilinha(base, CONTORNO_A1_MALHA, ELEV_MALHA)
    abertura = cria_polilinha(base, ABERTURA_A1_MALHA, 0.0)
    lanca_malha(base, ["plano=0", "nome_peca="] + CAMPOS_BASE_MALHA, contorno, [abertura])
    cortes_retas: list[tuple[str, str]] = []
    for x in X_RETAS_A26:
        pontos_reta = [(x, Y_RETAS_A26), (x + VAO_RETAS_A26, Y_RETAS_A26),
                       (x + VAO_RETAS_A26, Y_RETAS_A26 + 0.6), (x, Y_RETAS_A26 + 0.6)]
        final_reta, _, _ = passa_no_contorno(base, pontos_reta, 0.0, campos=CAMPOS_RETA_A26,
                                             clique=[x + 1.0, Y_RETAS_A26 + 0.01, 0.0])
        achado = re.search(r"TRS_BARRA: (N\d+), 21 × Reta .*\(corte (\d+) cm\)", final_reta)
        if not achado:
            raise Falha(f"reta do B1 sem a mensagem esperada: {final_reta[:300]}")
        cortes_retas.append((achado.group(1), achado.group(2)))
    antes = quadro_com_posicoes(base)
    ifc = tmp / "a26-proprio.ifc"
    # Um IFCREINFORCINGBAR por conjunto do desenho (a barra e as da malha) e mais a avulsa (1 conjunto).
    esperadas = len(ids_conjunto_no_desenho(base)) + 1
    texto, _, _ = exporta_ifc_msg(base, ifc)
    if len(barras_ifc(texto)) != esperadas:
        raise Falha(f"o IFC tem {len(barras_ifc(texto))} IFCREINFORCINGBAR (esperadas {esperadas}: barra, malha e avulsa)")
    linhas, _ = importa_ifc(base, ifc)
    # B1: as duas retas são o mesmo N, com cortes 302 e 301 nesta ordem (senão o caso não exercita o B1).
    if len({n for n, _ in cortes_retas}) != 1 or [c for _, c in cortes_retas] != ["302", "301"]:
        raise Falha(f"o caso não exercita o B1: as retas deveriam ser do mesmo N com cortes 302 e 301, saíram {cortes_retas}")
    n_retas = cortes_retas[0][0]
    comprimentos = [c for n, c in re.findall(
        r"=IFCREINFORCINGBAR\('[^']*',#\d+,'(N\d+)',[^;]*,([0-9.]+),\.NOTDEFINED\.", texto) if n == n_retas]
    if comprimentos != ["3.02", "3.02"]:
        raise Falha(f"no IFC, as barras de {n_retas} deveriam ser duas de 3.02 m: {comprimentos}")
    if any("renumeradas" in linha for linha in linhas):
        raise Falha(f"a importação renumerou posições (B1): {linhas[-5:]}")
    if not any(re.search(rf"\b{re.escape(n_retas)}\b", linha) and "já estão no desenho como conjuntos lançados" in linha
               for linha in linhas):
        raise Falha(f"{n_retas} das retas não aparece na linha de posições já lançadas: {linhas[-5:]}")
    ja = [m for linha in linhas for m in re.findall(r"(\d+) posição\(ões\) do arquivo já estão no desenho", linha)]
    if not ja or int(ja[0]) < 2:
        raise Falha(f"sem a mensagem de posições já lançadas (a barra e as da malha): {linhas[-5:]}")
    if not any("(avulsa): já está na lista; não importada de novo" in linha for linha in linhas):
        raise Falha(f"sem a mensagem da avulsa absorvida (item 3b): {linhas[-5:]}")
    depois = quadro_com_posicoes(base)
    if depois != antes:
        raise Falha("o quadro mudou depois de importar o próprio IFC (texto ou posição diferente)")
    return (f"importar o próprio IFC: {ja[0]} posições já lançadas (barra e malha), avulsa absorvida, quadro igual "
            f"({len(antes)} textos na mesma posição, com o peso); {cadastrada[:80]}")


def a27(base: Base, tmp: Path, ctx: dict) -> str:
    """A27 (Parte 5B, I6): desenho com a lista sintética do A1 (``eixos_sintetico.ifc``) e um TRS_BARRA no contorno.
    Exporta «Só as lançadas no TRSul» (só a barra, 1 IFCREINFORCINGBAR) e reimporta o próprio arquivo: a barra já está
    lançada, o comando diz «Nada novo a importar» e a lista do desenho (o quadro) fica igual."""
    novo(base)
    pasta = tmp / "a27"
    pasta.mkdir()
    sintetico = pasta / "eixos.ifc"
    shutil.copyfile(EIXOS_IFC, sintetico)
    importa_ifc(base, sintetico)
    _, _, barras = passa_no_contorno(base, PONTOS_CONTORNO_A10, 0.0)
    if len(barras) != N_BARRAS_A10:
        raise Falha(f"{len(barras)} barras da TRS_BARRA (esperadas {N_BARRAS_A10})")
    antes = quadro_com_posicoes(base)
    ifc = tmp / "a27-so-trsul.ifc"
    texto, _, _ = exporta_ifc_msg(base, ifc, barras="Só as lançadas no TRSul")
    if len(barras_ifc(texto)) != 1:
        raise Falha(f"«Só as lançadas no TRSul» deu {len(barras_ifc(texto))} IFCREINFORCINGBAR (esperada 1)")
    linhas, _ = importa_ifc(base, ifc)
    if not any("Nada novo a importar" in linha for linha in linhas):
        raise Falha(f"sem «Nada novo a importar» ao reimportar o próprio «Só as lançadas»: {linhas[-5:]}")
    depois = quadro_com_posicoes(base)
    if depois != antes:
        raise Falha("o quadro mudou depois de reimportar o «Só as lançadas» (item 4: não deveria gravar nada)")
    return (f"«Só as lançadas»: 1 IFCREINFORCINGBAR; reimportar: «Nada novo a importar»; quadro igual "
            f"({len(antes)} textos na mesma posição)")


# ───────── A28 a A32 (Parte 6E2): TRS_ARMAR no CAD real (pilar, viga, laje, sapata com arranque, muro; recusas) ─────────
COMANDO_ARMAR = "TRS_ARMAR"
COMANDO_ARMAR_APAGAR = "TRS_ARMARAPAGAR"
COMANDO_VIGA = "TRS_VIGA"
COMANDO_SAPATA = "TRS_SAPATA"
COMANDO_MURO = "TRS_MURO"
TITULO_VIGA = "TRSul BIM: Viga 3D"
TITULO_SAPATA = "TRSul BIM: Sapata Isolada 3D"
TITULO_MURO = "TRSul BIM: Muro de Arrimo 3D"
TRECHOS_ARMAR = ("armado:", "armada:", "rearmado:", "rearmada:", "ainda não tem", "não se lê", "o objeto clicado",
                 "nada mudou", "venceu", "é interno", "recusou", "não cabe", "não tem armação", "sem barras")
TOL_VERTICE_M = 1e-6  # mesmos vértices depois de rearmar, reabrir ou desfazer
TOL_CAIXA_A28_M = 1e-4  # folga da caixa do pilar (briefing 6E2)
TOL_CAIXA_A30_M = 2e-4  # folga das peças da A30 (a malha pode entrar 0,1 mm no cobrimento)
ALTURA_PILAR_A28 = 3.0  # pilar padrão P1: 0,30 × 0,40 × 3,00 m, base (0; 0; 0) no centro da face inferior


def handle_da_peca(base: Base, classe: str) -> str:
    """Handle do sólido (ou da malha) da peça BIM, pelo carimbo TRSBIM (o id da peça é o 1º valor do XDATA)."""
    # O sólido de caixa é «3DSolid» na automação; os de forma livre (laje, sapata, muro) são «PolyfaceMesh».
    achadas = [e for tipo in ("3DSolid", "PolyfaceMesh") for e in entidades_do_tipo(base, tipo)
               if classe_xdata(e) == classe]
    if len(achadas) != 1:
        raise Falha(f"{len(achadas)} sólido(s) com o carimbo da peça {classe} (esperado 1)")
    return str(achadas[0].get("handle"))


def conjuntos_de(barras: list[dict]) -> dict[str, list[dict]]:
    """Barras agrupadas pelo id do conjunto (o 3º valor do XDATA CONJUNTO)."""
    grupos: dict[str, list[dict]] = collections.defaultdict(list)
    for barra in barras:
        for valores in acha_listas(barra, "values"):
            if valores and valores[0] == {"String": CLASSE_CONJUNTO} and len(valores) >= 3:
                grupos[str(valores[2].get("String"))].append(barra)
                break
    return dict(grupos)


def pontos_de(barras: list[dict]) -> list[list[float]]:
    return [v for barra in barras for v in vertices_de(barra)]


def mesmos_pontos(a: list[list[float]], b: list[list[float]], tol: float = TOL_VERTICE_M) -> bool:
    if len(a) != len(b):
        return False
    return all(all(abs(p - q) <= tol for p, q in zip(u, v)) for u, v in zip(sorted(a), sorted(b)))


def dentro_da_caixa(ponto: list[float], caixa: list[tuple[float, float]], folga: float) -> bool:
    return all(lo - folga <= c <= hi + folga for c, (lo, hi) in zip(ponto, caixa))


def encolhe(caixa: list[tuple[float, float]], cobrimento_m: float) -> list[tuple[float, float]]:
    return [(lo + cobrimento_m, hi - cobrimento_m) for lo, hi in caixa]


def seleciona(base: Base, handles: list[str]) -> None:
    req: dict = {"op": "select", "handles": handles}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    sucesso(base.pede("select (peça ou barra)", req, envelope=True), "select")


def limpa_selecao(base: Base) -> None:
    req: dict = {"op": "select", "clear": True}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    sucesso(base.pede("select (limpar)", req, envelope=True), "select")


def valor_mostrado(no: dict) -> str | None:
    """O valor que a janela mostra para o campo: a opção escolhida (``options[default_index]``) num Choice, ou o texto
    (``default``) num Text. Não olha a lista de opções inteira (que tem as duas, «Sim» e «Não»)."""
    if "options" in no and "default_index" in no:
        opcoes = no["options"]
        indice = no["default_index"]
        return str(opcoes[indice]) if isinstance(opcoes, list) and isinstance(indice, int) and 0 <= indice < len(opcoes) else None
    if "default" in no:
        return str(no["default"])
    return None


def no_do_campo(obj, campo: str):
    """Primeiro nó (dict) da árvore que se identifica pelo campo (``id``, ``name`` ou ``key``)."""
    if isinstance(obj, dict):
        if any(obj.get(k) == campo for k in ("id", "name", "key")):
            return obj
        for v in obj.values():
            achado = no_do_campo(v, campo)
            if achado is not None:
                return achado
    elif isinstance(obj, list):
        for v in obj:
            achado = no_do_campo(v, campo)
            if achado is not None:
                return achado
    return None


def confere_campo_na_janela(base: Base, campo: str, esperado: str, rotulo: str) -> None:
    """O state da janela aberta mostra o campo com o valor guardado (``esperado``)."""
    estado = base.pede("state (campo da janela)", {"op": "state"}, envelope=True) or {}
    dialogo = procura_chave(estado, "plugin_dialog")
    no = no_do_campo(dialogo, campo)
    mostrado = valor_mostrado(no) if no is not None else None
    if mostrado != esperado:
        raise Falha(f"{rotulo}: a janela mostra {campo} = {mostrado!r} (esperado {esperado!r}; "
                    f"state: {json.dumps(no, ensure_ascii=False)[:300] if no else 'sem o campo'})")


def arma_peca(base: Base, handle: str, ponto: list[float], titulo: str, campos: list[str],
              inspeciona: Callable[[], None] | None = None,
              trechos: tuple[str, ...] = TRECHOS_ARMAR) -> tuple[str, list[str]]:
    """``TRS_ARMAR`` pelo clique (handle e ponto) na peça ou numa barra dela; espera a janela «titulo», manda os
    campos dados e o submit. ``inspeciona`` roda com a janela aberta, antes do submit. ``trechos``: o que a mensagem
    final traz; estreite quando a abertura da janela já escreve um aviso que casa com a lista padrão (sapata sobre
    pilar que «ainda não tem armação»). Devolve a mensagem final e as linhas novas do history, com as que saem depois
    dela (os avisos de detalhamento)."""
    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    time.sleep(0.5)
    entrada_comando(base, f"clique na peça ({titulo})", kind="entity", handle=handle, point=ponto)
    if not espera_titulo(base, titulo, PRAZO_JANELA):
        raise Falha(f"a janela «{titulo}» não abriu em {PRAZO_JANELA:g} s")
    for campo in campos:
        acao(base, campo)
    if inspeciona is not None:
        inspeciona()
    acao(base, "submit")
    final = espera_texto(base, antes, trechos, PRAZO_PADRAO)
    time.sleep(0.3)
    fecha_janela_se_aberta(base)
    return final, novas(antes, historico(base))


def cria_elemento(base: Base, comando: str, titulo: str, campos: list[str], id_peca: str) -> None:
    """Peça BIM pelo comando (TRS_VIGA, TRS_SAPATA, TRS_MURO, TRS_PILAR) com os campos dados."""
    antes = historico(base)
    abre_comando(base, comando)
    if not espera_titulo(base, titulo, PRAZO_JANELA):
        raise Falha(f"a janela «{titulo}» não abriu em {PRAZO_JANELA:g} s")
    for campo in campos:
        acao(base, campo)
    acao(base, "submit")
    criada = espera_texto(base, antes, (f"`{id_peca}`", "TRS_BIM: ", f"{comando}: "), PRAZO_JANELA * 4)
    if "criado" not in criada and "substituído" not in criada:
        raise Falha(f"{comando} não criou {id_peca}: {criada[:300]}")
    fecha_janela_se_aberta(base)


def ids_com_nome(base: Base) -> set[str]:
    return set(conjuntos_de(conjunto_no_desenho(base)))


def exige_texto(texto: str, trecho: str, rotulo: str) -> None:
    if trecho not in texto:
        raise Falha(f"{rotulo}: a mensagem não traz «{trecho}»: «{texto[:300]}»")


CAMPOS_PILAR_A28 = ["id=P1", "x=0", "y=0", "z=0", "largura=0.30", "profundidade=0.40", "altura=3"]
PONTO_PILAR_A28 = [0.0, 0.2, 1.5]  # sobre a face B+ do pilar (y = profundidade / 2)


def a28(base: Base, tmp: Path, ctx: dict) -> str:
    """A28 (Parte 6E2, pilar): P1 padrão (0,30 × 0,40 × 3,00, base na origem), TRS_ARMAR pelo clique: 3 conjuntos e
    25 barras (21 estribos + 2 + 2 longitudinais). Conta à mão: estribos com d = 300 − 2·3 − 0,63 = 293,37 cm e passo
    ≤ 15 cm: ⌈293,37/15⌉ = 20 vãos, 21 estribos; longitudinais: long_n = 2 em cada uma das duas faces B. Todo vértice
    dentro da caixa encolhida de 3 cm (x ±0,12; y ±0,17; z 0,03 a 2,97); topo das longitudinais em 2,97 (espera 0).
    Rearmar numa barra com long_n 3 e espera 40: 21 + 3 + 3 = 27 barras, topo em 3,40 (espera 40 = 3,00 + 0,40), sem
    handle antigo. Um undo volta à 1ª armação (mesmos vértices). TRS_ARMARAPAGAR com o pilar selecionado: 0 barras,
    o sólido fica; undo traz tudo."""
    novo(base)
    cria_elemento(base, COMANDO_PILAR, TITULO_PILAR, CAMPOS_PILAR_A28, "P1")
    h_pilar = handle_da_peca(base, "P1")
    final, _ = arma_peca(base, h_pilar, PONTO_PILAR_A28, "TRSul: armar pilar P1", [])
    exige_texto(final, "TRS_ARMAR: pilar P1 armado: 3 conjunto(s), 25 barra(s), ", "A28 armar")
    barras = conjunto_no_desenho(base)
    grupos = conjuntos_de(barras)
    if len(grupos) != 3 or sorted(len(v) for v in grupos.values()) != [2, 2, 21]:
        raise Falha(f"conjuntos {sorted(len(v) for v in grupos.values())} (esperados [2, 2, 21])")
    caixa = encolhe([(-0.15, 0.15), (-0.20, 0.20), (0.0, ALTURA_PILAR_A28)], 0.03)
    fora = [p for p in pontos_de(barras) if not dentro_da_caixa(p, caixa, TOL_CAIXA_A28_M)]
    if fora:
        raise Falha(f"{len(fora)} vértice(s) fora da caixa encolhida de 3 cm, ex.: {fora[0]}")
    longs = [b for b in barras if max(v[2] for v in vertices_de(b)) - min(v[2] for v in vertices_de(b)) > 1.0]
    topo = max(v[2] for b in longs for v in vertices_de(b))
    if len(longs) != 4 or abs(topo - 2.97) > TOL_CAIXA_A28_M:
        raise Falha(f"longitudinais {len(longs)} (esperadas 4) com topo {topo:.6f} (esperado 2,97)")
    antigos = {str(b.get("handle")) for b in barras}
    pontos_1a = pontos_de(barras)

    # Rearmar clicando numa barra: long_n 3 e espera 40 (cm acima do topo).
    barra_clicada = barras[0]
    final2, _ = arma_peca(base, str(barra_clicada["handle"]), vertices_de(barra_clicada)[0],
                          "TRSul: rearmar pilar P1", ["long_n=3", "espera=40"])
    exige_texto(final2, "pilar P1 rearmado: 3 conjunto(s), 27 barra(s)", "A28 rearmar")
    barras2 = conjunto_no_desenho(base)
    if len(barras2) != 27:
        raise Falha(f"rearmado com {len(barras2)} barras (esperadas 27)")
    if antigos & {str(b.get("handle")) for b in barras2}:
        raise Falha("sobrou handle da 1ª armação depois de rearmar")
    longs2 = [b for b in barras2 if max(v[2] for v in vertices_de(b)) - min(v[2] for v in vertices_de(b)) > 1.0]
    topo2 = max(v[2] for b in longs2 for v in vertices_de(b))
    if abs(topo2 - 3.40) > TOL_CAIXA_A28_M:
        raise Falha(f"topo das longitudinais do rearmado em {topo2:.6f} (esperado 3,40 = 0,40 acima do topo)")

    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    barras3 = conjunto_no_desenho(base)
    if len(barras3) != 25 or not mesmos_pontos(pontos_de(barras3), pontos_1a):
        raise Falha(f"o undo não voltou à 1ª armação ({len(barras3)} barras)")

    # Apagar com o pilar selecionado: 0 barras, o sólido fica; um undo traz tudo.
    seleciona(base, [h_pilar])
    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR_APAGAR)
    msg = espera_texto(base, antes, ("armação(ões) apagada(s)", "nada mudou", "não tem"), PRAZO_PADRAO)
    limpa_selecao(base)
    fecha_janela_se_aberta(base)
    exige_texto(msg, "1 armação(ões) apagada(s), 3 conjunto(s), 25 barra(s)", "A28 apagar")
    if conjunto_no_desenho(base):
        raise Falha(f"ainda há {len(conjunto_no_desenho(base))} barras depois de apagar a armação")
    if handle_da_peca(base, "P1") != h_pilar:
        raise Falha("o sólido do pilar mudou ou sumiu ao apagar a armação")
    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    barras4 = conjunto_no_desenho(base)
    if len(barras4) != 25 or not mesmos_pontos(pontos_de(barras4), pontos_1a):
        raise Falha(f"o undo do apagar não trouxe a armação ({len(barras4)} barras)")
    return (f"3 conjuntos [2, 2, 21] = 25 barras, todas dentro da caixa de 3 cm (folga 1e-4 m), topo das longitudinais "
            f"2,97; rearmado com long_n 3 e espera 40: 27 barras, topo 3,40, sem handle antigo; undo volta às 25 "
            f"com os mesmos vértices; apagar com o pilar selecionado: «{msg}»; undo traz as 25")


def a29(base: Base, tmp: Path, ctx: dict) -> str:
    """A29 (Parte 6E2, salvar e reabrir): P1 com long_n 3 e estribo_esp 12. Conta: 12 cm, d = 293,37 cm, ⌈293,37/12⌉ =
    25 vãos, 26 estribos; 26 + 3 + 3 = 32 barras. Salva, abre a cópia; TRS_ARMAR no pilar: a janela é «rearmar»,
    o state mostra 3 e 12, e enviar sem mudar dá os mesmos vértices (1e-6) e as 32 barras."""
    novo(base)
    cria_elemento(base, COMANDO_PILAR, TITULO_PILAR, CAMPOS_PILAR_A28, "P1")
    h = handle_da_peca(base, "P1")
    final, _ = arma_peca(base, h, PONTO_PILAR_A28, "TRSul: armar pilar P1", ["long_n=3", "estribo_esp=12"])
    exige_texto(final, "pilar P1 armado: 3 conjunto(s), 32 barra(s)", "A29 armar")
    pontos_antes = pontos_de(conjunto_no_desenho(base))
    dwg = tmp / "a29-pilar.dwg"
    salva(base, dwg)
    copia = copia_para_reabrir(dwg)
    abre(base, copia)
    time.sleep(1.0)
    if len(conjunto_no_desenho(base)) != 32:
        raise Falha(f"reaberto com {len(conjunto_no_desenho(base))} barras (esperadas 32)")
    h2 = handle_da_peca(base, "P1")
    final2, _ = arma_peca(base, h2, PONTO_PILAR_A28, "TRSul: rearmar pilar P1", [],
                          inspeciona=lambda: (confere_campo_na_janela(base, "long_n", "3", "A29"),
                                              confere_campo_na_janela(base, "estribo_esp", "12", "A29")))
    exige_texto(final2, "pilar P1 rearmado: 3 conjunto(s), 32 barra(s)", "A29 rearmar")
    pontos_depois = pontos_de(conjunto_no_desenho(base))
    if len(pontos_depois) != len(pontos_antes) or not mesmos_pontos(pontos_antes, pontos_depois):
        raise Falha("os vértices mudaram depois de reabrir e enviar a janela sem mudança")
    return (f"salvo e reaberto com 32 barras; janela «rearmar» com long_n 3 e estribo_esp 12 no state; enviada sem "
            f"mudança: {len(pontos_depois)} vértices iguais (1e-6), 32 barras")


def quantidades_do_quadro(base: Base) -> tuple[int, list[int]]:
    """TRS_LISTAFERROS: (linhas N do quadro, quantidades da coluna QUANT., uma por linha). O quadro agrupa os conjuntos de
    mesma forma, bitola e comprimento; a coluna QUANT. é a de x do cabeçalho, na altura de cada linha N."""
    quadro = quadro_com_posicoes(base)
    cabecalho = [x for x, _, t in quadro if t == "QUANT."]
    if len(cabecalho) != 1:
        raise Falha(f"quadro sem a coluna QUANT. (achados {len(cabecalho)})")
    x_q = cabecalho[0]
    linhas = [y for _, y, t in quadro if re.fullmatch(r"N\d+", t)]
    quantidades = []
    for y in linhas:
        vals = [t for x, yy, t in quadro if abs(x - x_q) <= 0.05 and abs(yy - y) <= 0.05 and t.isdigit()]
        if len(vals) != 1:
            raise Falha(f"linha do quadro na altura {y} sem uma quantidade (achados {vals})")
        quantidades.append(int(vals[0]))
    return len(linhas), quantidades


def a30(base: Base, tmp: Path, ctx: dict) -> str:
    """A30 (Parte 6E2, viga, laje e muro): V1 (5 m, 0,20 × 0,50, eixo em y = 10, z = 3), L1 (6 × 4 × 1 m, origem
    (20; 0), topo 13) e M1 (muro de 10 m em y = 20, sapata 2 m × 0,40, altura 3,50). Armadas com os padrões; cada
    barra dentro da caixa da peça encolhida do cobrimento padrão (3, 3 e 4 cm; folga 2e-4 m). Conta da viga: estribos
    com d = 500 − 6 − 0,63 = 493,37 cm e passo 15: ⌈493,37/15⌉ = 33 vãos, 34 estribos; inferior 3, superior 2: 39 barras
    em 3 conjuntos. TRS_LISTAFERROS soma as barras do desenho; IFC: todos pelo nome, nenhum sem peça."""
    novo(base)
    cria_elemento(base, COMANDO_VIGA, TITULO_VIGA,
                  ["id=V1", "x1=0", "y1=10", "z1=3", "x2=5", "y2=10", "z2=3", "largura=0.2", "altura=0.5"], "V1")
    cria_laje(base, ["id=L1", "x=20", "y=0", "largura_x=6", "largura_y=4", "cota_topo=13", "espessura=1"])
    cria_elemento(base, COMANDO_MURO, TITULO_MURO,
                  ["id=M1", "x1=0", "y1=20", "z1=0", "x2=10", "y2=20", "z2=0", "espessura_base=0.45",
                   "espessura_topo=0.25", "altura=3.5", "largura_sapata=2", "espessura_sapata=0.4"], "M1")
    # (classe, rótulo na mensagem, ponto de clique, caixa da peça, cobrimento em m)
    pecas = [
        ("V1", "viga V1 armada:", [2.5, 10.0, 3.0], [(0.0, 5.0), (9.9, 10.1), (2.75, 3.25)], 0.03),
        ("L1", "laje L1 armada:", [23.0, 2.0, 12.5], [(20.0, 26.0), (0.0, 4.0), (12.0, 13.0)], 0.03),
        ("M1", "muro M1 armado:", [5.0, 20.0, 1.0], [(0.0, 10.0), (19.0, 21.0), (0.0, 3.9)], 0.04),
    ]
    titulos = {"V1": "TRSul: armar viga V1", "L1": "TRSul: armar laje L1", "M1": "TRSul: armar muro M1"}
    conta = {}
    for classe, rotulo, ponto, caixa, cobr in pecas:
        h = handle_da_peca(base, classe)
        antes_ids = ids_com_nome(base)
        final, _ = arma_peca(base, h, ponto, titulos[classe], [])
        exige_texto(final, rotulo, f"A30 {classe}")
        novos = {k: v for k, v in conjuntos_de(conjunto_no_desenho(base)).items() if k not in antes_ids}
        barras = [b for v in novos.values() for b in v]
        fora = [p for p in pontos_de(barras) if not dentro_da_caixa(p, encolhe(caixa, cobr), TOL_CAIXA_A30_M)]
        if fora:
            raise Falha(f"{classe}: {len(fora)} vértice(s) fora da caixa encolhida do cobrimento, ex.: {fora[0]}")
        # A mensagem diz o que está no desenho: tantos conjuntos (ids distintos) e tantas barras.
        exige_texto(final, f"{rotulo} {len(novos)} conjunto(s), {len(barras)} barra(s), ", f"A30 {classe}")
        conta[classe] = (len(novos), len(barras))
        if classe == "M1":
            por_conjunto = sorted(len(v) for v in novos.values())
            topo_muro = max(v[2] for v in pontos_de(barras))
    if conta["V1"] != (3, 39):
        raise Falha(f"viga com {conta['V1']} (conjuntos, barras); esperado (3, 39)")
    # Laje 6 × 4 m, Ø10 c/15 nas duas direções e nas duas faces, cobrimento 3 cm: direção 1 (barras em X, passo em Y
    # sobre 4 − 2·0,03 − 0,01 = 3,93 m) → ⌈393/15⌉ = 27 vãos, 28 barras; direção 2 (barras em Y, passo em X sobre
    # 6 − 0,07 = 5,93 m, lado 593 cm) → ⌈593/15⌉ = 40 vãos, 41 barras. Por face 28 + 41 = 69; duas faces: 138 em 4 conjuntos.
    if conta["L1"] != (4, 138):
        raise Falha(f"laje com {conta['L1']} (conjuntos, barras); esperado (4, 138) pela conta à mão")
    # Muro de 10 m, cobrimento 4. Verticais por face (Ø12,5 c/15): 1000 − 8 − 1,25 = 990,75 → 67 vãos, 68. Transversais da
    # sapata, por malha: 68. Longitudinais da sapata (Ø10 c/20, largura de 2 m): 200 − 8 − 1 = 191 → 10 vãos, 11.
    # Horizontais por face (Ø10 c/20): `armar_parede` usa cobrimento c + Øv nas QUATRO bordas da face, então a 1ª e a última
    # ficam a 4 + 1,25 + 0,5 = 5,75 cm da base e do coroamento: 350 − 11,5 = 338,5 na vertical (338,6 na face) → 17 vãos, 18.
    # Total: 4 × 68 + 2 × 18 + 2 × 11 = 330 em 8 conjuntos. As verticais param a 4 cm do coroamento (3,90 − 0,04 = 3,86).
    if por_conjunto != [11, 11, 18, 18, 68, 68, 68, 68]:
        raise Falha(f"muro com conjuntos de {por_conjunto} barras; esperado [11, 11, 18, 18, 68, 68, 68, 68] pela conta à mão")
    if abs(topo_muro - 3.86) > 3e-4:
        raise Falha(f"topo das verticais do muro em {topo_muro:.6f} (esperado 3,86)")
    total = len(conjuntos_de(conjunto_no_desenho(base)))
    # Quadro: 15 conjuntos em 9 linhas (N1 a N9), a forma repetida numa linha só. A coluna QUANT. tem de somar as barras
    # do desenho e trazer as quantidades contadas à mão: viga 34 (estribos), 3 e 2; laje 56 (direção 1, duas faces) e 82
    # (direção 2, duas faces).
    n_linhas, quantidades = quantidades_do_quadro(base)
    barras_desenho = len(conjunto_no_desenho(base))
    if sum(quantidades) != barras_desenho:
        raise Falha(f"quadro soma {sum(quantidades)} barras (no desenho: {barras_desenho})")
    for esperada in (34, 3, 2, 56, 82):
        if esperada not in quantidades:
            raise Falha(f"quadro sem a quantidade {esperada} (contada à mão); quantidades {quantidades}")
    ifc = tmp / "a30-pecas.ifc"
    _, final_ifc, _ = exporta_ifc_msg(base, ifc)
    t_total, pelo_nome, _, _, sem_peca = resumo_vinculo(final_ifc)
    if sem_peca != 0 or pelo_nome != t_total or t_total != total:
        raise Falha(f"IFC: {pelo_nome} pelo nome, {sem_peca} sem peça, de {t_total} (esperado {total} pelo nome)")
    return (f"V1 {conta['V1'][0]} conjuntos e {conta['V1'][1]} barras (34 + 3 + 2), L1 {conta['L1'][0]} conjuntos "
            f"({conta['L1'][1]} barras), M1 {conta['M1'][0]} conjuntos ({conta['M1'][1]} barras); todas dentro das caixas "
            f"encolhidas; quadro com {n_linhas} linhas (N1 a N{n_linhas}) somando {sum(quantidades)} barras; IFC: "
            f"{pelo_nome} pelo nome, 0 sem peça")


def barras_das_ids(barras: list[dict], ids: set[str]) -> list[dict]:
    grupos = conjuntos_de(barras)
    return [b for k in sorted(ids) for b in grupos.get(k, [])]


def sem_aviso_de_armacao(linhas: list[str], rotulo: str) -> None:
    """Nenhuma linha nova do history com «: aviso n» (aviso de uma peça) ou «: aviso em» (de várias)."""
    if any(": aviso n" in linha or ": aviso em" in linha for linha in linhas):
        raise Falha(f"{rotulo}: saiu aviso de detalhamento que não cabe aqui: {linhas[-4:]}")


def a31(base: Base, tmp: Path, ctx: dict) -> str:
    """A31 (Parte 6E2, sapata com arranque): S1 com base na origem (topo em z = 0,70: 0 + 0,30 + 0,40) e P1 sobre ela
    (base em z = 0,70, 0,30 × 0,40 × 3,00), P1 armado com long_n 3: 21 + 3 + 3 = 27 barras. TRS_ARMAR na sapata: a
    janela vem com arranque «Sim» e p_n 3 (state), e sai o aviso «arranque preenchido com as barras do pilar»; enviar;
    há barras acima do topo até 0,60 m (espera 60): z máximo 1,30 (±1e-4). Rearmar P1 não muda a sapata; rearmar a sapata
    não muda P1 e não puxa o pilar de novo; TRS_ARMARAPAGAR na sapata deixa as 27 do pilar. As barras de cada peça são
    achadas pelo id dos conjuntos (o rearmar troca os handles)."""
    novo(base)
    cria_elemento(base, COMANDO_SAPATA, TITULO_SAPATA,
                  ["id=S1", "x=0", "y=0", "z=0", "largura_x=1.8", "largura_y=1.8", "altura_base=0.3",
                   "altura_pescoco=0.4", "topo_x=0.5", "topo_y=0.5"], "S1")
    cria_elemento(base, COMANDO_PILAR, TITULO_PILAR,
                  ["id=P1", "x=0", "y=0", "z=0.7", "largura=0.30", "profundidade=0.40", "altura=3"], "P1")
    h_p = handle_da_peca(base, "P1")

    def le_pilar() -> None:
        confere_campo_na_janela(base, "cobrimento", "4,5", "A31 pilar")
        confere_campo_na_janela(base, "brita", "19", "A31 pilar")

    final_p, linhas_p = arma_peca(base, h_p, [0.0, 0.2, 2.0], "TRSul: armar pilar P1", ["long_n=3"],
                                  inspeciona=le_pilar)
    exige_texto(final_p, "pilar P1 armado: 3 conjunto(s), 27 barra(s)", "A31 pilar")
    sem_aviso_de_armacao(linhas_p, "A31 pilar")
    ids_p = set(conjuntos_de(conjunto_no_desenho(base)))

    h_s = handle_da_peca(base, "S1")

    def le_janela() -> None:
        confere_campo_na_janela(base, "arranque", "Sim", "A31")
        confere_campo_na_janela(base, "p_n", "3", "A31")
        confere_campo_na_janela(base, "p_cobrimento", "4,5", "A31")
        confere_campo_na_janela(base, "m_dobra", "Dobradas a 90° para cima", "A31")

    final_s, linhas = arma_peca(base, h_s, [0.9, 0.0, 0.15], "TRSul: armar sapata S1", [], inspeciona=le_janela)
    if not any("arranque preenchido com as barras do pilar P1" in linha for linha in linhas):
        raise Falha(f"sem o aviso «arranque preenchido com as barras do pilar P1»: {linhas[-4:]}")
    exige_texto(final_s, "sapata S1 armada:", "A31 sapata")
    sem_aviso_de_armacao([linha for linha in linhas if "arranque preenchido" not in linha], "A31 sapata")
    todas = conjunto_no_desenho(base)
    ids_s = set(conjuntos_de(todas)) - ids_p
    barras_s = barras_das_ids(todas, ids_s)
    topo_arranque = max(v[2] for b in barras_s for v in vertices_de(b))
    if abs(topo_arranque - 1.30) > TOL_CAIXA_A28_M:
        raise Falha(f"topo do arranque em {topo_arranque:.6f} (esperado 1,30 = topo 0,70 + espera 0,60)")
    if len(todas) - len(barras_s) != 27:
        raise Falha(f"o pilar ficou com {len(todas) - len(barras_s)} barras depois de armar a sapata (esperadas 27)")
    n_sapata = len(barras_s)
    # Conta à mão: malha inferior 13 + 13 (Ø12,5 c/15 sobre 180 − 2·5 − 1,25 = 168,75 cm → ⌈168,75/15⌉ = 12 vãos, 13
    # barras por direção) = 26; arranque: 3 + 3 longitudinais (p_n 3) e 2 estribos (p_estribos 2) = 8. Total 34 em 5 conjuntos.
    if n_sapata != 34 or len(conjuntos_de(barras_s)) != 5:
        raise Falha(f"sapata com {n_sapata} barras em {len(conjuntos_de(barras_s))} conjuntos (conta à mão: 34 em 5)")

    # Rearmar o pilar (mesmos campos): a sapata fica como está (mesmos conjuntos, mesma contagem).
    barra_p = barras_das_ids(todas, ids_p)[0]
    final_rp, linhas_rp = arma_peca(base, str(barra_p["handle"]), vertices_de(barra_p)[0], "TRSul: rearmar pilar P1",
                                    ["long_n=3"])
    exige_texto(final_rp, "pilar P1 rearmado: 3 conjunto(s), 27 barra(s)", "A31 rearmar pilar")
    sem_aviso_de_armacao(linhas_rp, "A31 rearmar pilar")
    todas2 = conjunto_no_desenho(base)
    ids_p2 = set(conjuntos_de(todas2)) - ids_s
    if set(conjuntos_de(barras_das_ids(todas2, ids_s))) != ids_s or len(barras_das_ids(todas2, ids_s)) != n_sapata:
        raise Falha("rearmar o pilar mexeu nos conjuntos da sapata")
    if len(todas2) - n_sapata != 27:
        raise Falha(f"pilar com {len(todas2) - n_sapata} barras depois de rearmar (esperadas 27)")

    # Rearmar a sapata: não puxa o pilar de novo (sem aviso) e o pilar fica com as 27 dele.
    barra_s = barras_das_ids(todas2, ids_s)[0]
    final_rs, linhas_rs = arma_peca(base, str(barra_s["handle"]), vertices_de(barra_s)[0],
                                    "TRSul: rearmar sapata S1", [])
    exige_texto(final_rs, "sapata S1 rearmada:", "A31 rearmar sapata")
    if any("arranque preenchido" in linha for linha in linhas_rs):
        raise Falha("a sapata já armada puxou o pilar de novo (aviso «arranque preenchido»)")
    sem_aviso_de_armacao(linhas_rs, "A31 rearmar sapata")
    todas3 = conjunto_no_desenho(base)
    ids_s3 = set(conjuntos_de(todas3)) - ids_p2
    if len(barras_das_ids(todas3, ids_s3)) != n_sapata or len(todas3) - n_sapata != 27:
        raise Falha("rearmar a sapata mexeu nas 27 barras do pilar")

    # TRS_ARMARAPAGAR na sapata: deixa as 27 do pilar.
    seleciona(base, [handle_da_peca(base, "S1")])
    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR_APAGAR)
    msg = espera_texto(base, antes, ("armação(ões) apagada(s)", "nada mudou", "não tem"), PRAZO_PADRAO)
    limpa_selecao(base)
    fecha_janela_se_aberta(base)
    restam = conjunto_no_desenho(base)
    if len(restam) != 27 or set(conjuntos_de(restam)) != ids_p2:
        raise Falha(f"apagar a sapata deixou {len(restam)} barras (esperadas as 27 do pilar)")
    return (f"sapata com arranque: janela «Sim» e p_n 3, aviso «arranque preenchido», {n_sapata} barras da sapata, "
            f"topo do arranque 1,30 m; rearmar pilar e sapata não muda a outra (27 do pilar); «{msg}»; restam as 27")


def clique_recusado(base: Base, rotulo: str, comando: str, handle: str, ponto: list[float], trecho: str) -> str:
    """Um comando interativo recebe um clique que ele recusa: o texto do erro sai na resposta do ``input`` (``error``)
    ou no history. Devolve o texto que traz ``trecho``; nenhuma janela pode ficar aberta."""
    antes = historico(base)
    abre_comando(base, comando)
    time.sleep(0.5)
    req: dict = {"op": "input", "kind": "entity", "handle": handle, "point": ponto, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"clique recusado ({rotulo})", req, envelope=True)
    time.sleep(0.5)
    erro = str(resposta.get("error", "")) if resposta.get("ok") is not True else ""
    if trecho not in erro:
        erro = espera_texto(base, antes, (trecho,), PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    return erro


def a32(base: Base, tmp: Path, ctx: dict) -> str:
    """A32 (Parte 6E2, recusas): clique numa linha (LwPolyline) dá erro em português e nada muda; um pilar circular
    (TRS_PILAR com «secao=Circular») dá «Pilar Circular ainda não tem armação padrão», sem janela; TRS_CONJUNTOEDITAR
    numa barra de armação manda usar TRS_ARMAR; salvar, reabrir e um undo sem nada feito não apaga barra."""
    novo(base)
    contorno = cria_polilinha(base, [(20.0, 20.0), (21.0, 20.0), (21.0, 21.0), (20.0, 21.0)], 0.0)

    def contagem() -> tuple[int, ...]:
        return tuple(len(entidades_do_tipo(base, tipo)) for tipo in ("LwPolyline", "3DSolid", "Polyline3D"))

    antes_c = contagem()
    erro_linha = clique_recusado(base, "linha", COMANDO_ARMAR, contorno, [20.0, 20.5, 0.0],
                                 "o objeto clicado não é uma peça BIM do TRSul")
    if contagem() != antes_c:
        raise Falha("clicar numa linha mudou o desenho")

    cria_elemento(base, COMANDO_PILAR, TITULO_PILAR,
                  ["id=C1", "secao=Circular", "x=30", "y=0", "z=0", "largura=0.4", "altura=3"], "C1")
    h_c = handle_da_peca(base, "C1")
    erro_circ = clique_recusado(base, "pilar circular", COMANDO_ARMAR, h_c, [30.2, 0.0, 1.5],
                                "ainda não tem armação padrão")
    exige_texto(erro_circ, "Pilar Circular ainda não tem armação padrão", "A32 circular")
    if contagem() != (antes_c[0], antes_c[1] + 1, antes_c[2]):
        raise Falha("o pilar circular mudou o desenho além do próprio sólido")

    cria_elemento(base, COMANDO_PILAR, TITULO_PILAR, CAMPOS_PILAR_A28, "P1")
    h_p = handle_da_peca(base, "P1")
    arma_peca(base, h_p, PONTO_PILAR_A28, "TRSul: armar pilar P1", [])
    barra = conjunto_no_desenho(base)[0]
    erro_editar = clique_recusado(base, "editar barra de armação", COMANDO_EDITAR, str(barra["handle"]),
                                  vertices_de(barra)[0], "use TRS_ARMAR na peça")

    antes_salvo = len(conjunto_no_desenho(base))
    dwg = tmp / "a32-pilar.dwg"
    salva(base, dwg)
    abre(base, copia_para_reabrir(dwg))
    time.sleep(1.0)
    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    depois_salvo = len(conjunto_no_desenho(base))
    if depois_salvo != antes_salvo or depois_salvo != 25:
        raise Falha(f"reaberto e undo: {depois_salvo} barras (eram {antes_salvo}, esperadas 25)")
    return (f"linha: «{erro_linha[:110]}», nada muda; circular: «{erro_circ[:110]}», sem janela; editar barra: "
            f"«{erro_editar[:110]}»; salvo, reaberto e undo sem nada feito: 25 barras antes e depois")


def valida_ifc_5b(sfq: str | None) -> bool:
    """Roda ``scripts/validar_ifc.py`` nos .ifc dos casos A20 a A27, da A30 e da A53 se o Python do roteiro importa o IfcOpenShell;
    senão escreve «validador não rodado» (não é erro). Devolve False só se o validador acusar erro."""
    pronto = subprocess.run([sys.executable, "-I", "-c", "import ifcopenshell"],
                            capture_output=True, check=False).returncode == 0
    if not pronto or not IFCS_5B:
        print("validador não rodado: ifcopenshell não importa no Python do roteiro (ou nenhum .ifc)")
        return True
    proc = subprocess.run([sys.executable, "-I", str(RAIZ_CIVIL / "scripts" / "validar_ifc.py"),
                           *[str(p) for p in IFCS_5B]], capture_output=True, text=True, check=False)
    print(censura(proc.stdout + proc.stderr, sfq).strip()[-1500:])
    return proc.returncode == 0


# ---------------------------------------------------------------------------------------------------------------------
# A40 a A43 (Parte 6C3 r3): TRS_ARMAR em várias peças no CAD real.
# ---------------------------------------------------------------------------------------------------------------------
TITULO_3_PILARES = "TRSul: armar 3 pilares"
PONTO_P2_A40 = [2.0, 0.2, 1.5]  # sobre a face B+ do pilar P2 (x = 2)
TRECHO_PROMPT_SELECAO = "selecione as peças do mesmo tipo"
TOL_XY_A43_M = 1e-4  # folga das posições (x, y) das barras comparadas entre duas sapatas e o pilar
# Haste do arranque «encostada» na barra do pilar, um Ø para dentro da seção nas fileiras em B (aco_lista.md, regras
# dos arranques). Ø12,5 = a bitola longitudinal padrão do pilar: 1,25 cm.
DESLOCAMENTO_HASTE_A43_M = 0.0125


def norm_handle(handle) -> str:
    """Handle como texto para comparar: maiúsculas, sem «0x» nem zeros à esquerda (a seleção do ``state`` é hexadecimal)."""
    texto = str(handle).strip().upper()
    if texto.startswith("0X"):
        texto = texto[2:]
    return texto.lstrip("0") or "0"


def selecao_do_state(base: Base) -> list[str]:
    """Handles da seleção atual, pelo campo ``selection`` do ``state``; sem o campo, falha (não há como conferir)."""
    estado = base.pede("state (seleção)", {"op": "state"}, envelope=True) or {}
    if not isinstance(estado.get("selection"), list):
        raise Falha("o state não traz a seleção (campo «selection»)")
    return [norm_handle(h) for h in estado["selection"]]


def campos_pilar(id_pilar: str, x: float, z: float = 0.0, altura: float = ALTURA_PILAR_A28) -> list[str]:
    """Campos do pilar padrão (0,30 × 0,40 m) com a base em (x; 0; z)."""
    return [f"id={id_pilar}", f"x={x:g}", "y=0", f"z={z:g}", "largura=0.30", "profundidade=0.40", f"altura={altura:g}"]


def caixa_pilar_encolhida(x: float) -> list[tuple[float, float]]:
    """Caixa do pilar padrão com a base em (x; 0; 0), encolhida de 3 cm (o cobrimento do pilar)."""
    return encolhe([(x - 0.15, x + 0.15), (-0.20, 0.20), (0.0, ALTURA_PILAR_A28)], 0.03)


def barras_na_caixa(barras: list[dict], caixa: list[tuple[float, float]]) -> list[dict]:
    return [b for b in barras if all(dentro_da_caixa(p, caixa, TOL_CAIXA_A28_M) for p in vertices_de(b))]


TRECHO_BRITA_ZERO = "Brita: dimensão máxima (mm): o valor tem de ser maior que zero"


def le_erro_do_envio(base: Base, handle: str, ponto: list[float], titulo: str, campos: list[str], trecho: str) -> str:
    """Abre a janela pelo clique, manda os campos e o submit sem julgar a resposta: o erro sai no ``error`` da resposta
    do submit ou no history. Devolve o texto que traz ``trecho``; a janela não pode ficar aberta."""
    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    time.sleep(0.5)
    entrada_comando(base, f"clique na peça ({titulo})", kind="entity", handle=handle, point=ponto)
    if not espera_titulo(base, titulo, PRAZO_JANELA):
        raise Falha(f"a janela «{titulo}» não abriu em {PRAZO_JANELA:g} s")
    for campo in campos:
        acao(base, campo)
    resposta = manda_acao(base, "submit")
    time.sleep(0.5)
    erro = str(resposta.get("error", "")) if resposta.get("ok") is not True else ""
    if trecho not in erro:
        erro = espera_texto(base, antes, (trecho,), PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    return erro


def a33(base: Base, tmp: Path, ctx: dict) -> str:
    """A33 (Parte 1B, avisos de detalhamento no CAD). (a) Pilar P1 0,30 × 0,40 × 3,00 na origem, estribo_esp 30 e zonas
    135/135: «pilar P1 armado: 4 conjunto(s), 34 barra(s)», «estribos a cada 23,4 cm; o máximo é 15 cm» e a frase final.
    (b) Rearmar com brita 38: «brita de 38 mm; o máximo é 36 mm», 34 barras. (c) Rearmar com brita 0 e submit: o erro
    «Brita: dimensão máxima (mm): o valor tem de ser maior que zero»; as 34 barras seguem com os mesmos handles. (d) Sapata
    S2 de 0,90 em x = 10 com pilar P2 0,30 × 0,30 × 3 em z = 0,8: com as pontas dobradas recusa com «com as pontas da malha
    retas a sapata aceita estas barras» e nada novo no desenho; com m_dobra=Retas, «sapata S2 armada: 5 conjunto(s),
    20 barra(s)» e «malha com pontas retas». As linhas de aviso saem depois da mensagem final: lê-se o history depois de
    esperar 0,3 s."""
    novo(base)
    cria_elemento(base, COMANDO_PILAR, TITULO_PILAR,
                  ["id=P1", "x=0", "y=0", "z=0", "largura=0.30", "profundidade=0.40", "altura=3"], "P1")
    h_p = handle_da_peca(base, "P1")
    ponto_p = [0.0, 0.2, 1.5]

    antes_a = historico(base)
    final_a, _ = arma_peca(base, h_p, ponto_p, "TRSul: armar pilar P1",
                           ["estribo_esp=30", "zona_ini_comp=135", "zona_fim_comp=135"])
    exige_texto(final_a, "pilar P1 armado: 4 conjunto(s), 34 barra(s)", "A33 (a)")
    time.sleep(0.3)
    linhas_a = novas(antes_a, historico(base))
    exige_linha(linhas_a, "estribos a cada 23,4 cm; o máximo é 15 cm", "A33 (a) estribo")
    exige_linha(linhas_a, "TRS_ARMAR: os avisos não substituem o dimensionamento", "A33 (a) frase final")

    antes_b = historico(base)
    final_b, _ = arma_peca(base, h_p, ponto_p, "TRSul: rearmar pilar P1", ["brita=38"])
    exige_texto(final_b, "pilar P1 rearmado: 4 conjunto(s), 34 barra(s)", "A33 (b)")
    time.sleep(0.3)
    exige_linha(novas(antes_b, historico(base)), "brita de 38 mm; o máximo é 36 mm", "A33 (b) brita")
    if len(conjunto_no_desenho(base)) != 34:
        raise Falha(f"A33 (b): {len(conjunto_no_desenho(base))} barras depois de rearmar com brita 38 (esperadas 34)")

    handles_antes = sorted(str(b["handle"]) for b in conjunto_no_desenho(base))
    erro_c = le_erro_do_envio(base, h_p, ponto_p, "TRSul: rearmar pilar P1", ["brita=0"], TRECHO_BRITA_ZERO)
    if TRECHO_BRITA_ZERO not in erro_c:
        raise Falha(f"A33 (c): sem o erro da brita 0: {erro_c!r}")
    time.sleep(0.3)
    if sorted(str(b["handle"]) for b in conjunto_no_desenho(base)) != handles_antes:
        raise Falha("A33 (c): a recusa mexeu nas barras (os handles mudaram)")

    cria_elemento(base, COMANDO_SAPATA, TITULO_SAPATA,
                  ["id=S2", "x=10", "y=0", "z=0", "largura_x=0.9", "largura_y=0.9", "altura_base=0.5",
                   "altura_pescoco=0.3", "topo_x=0.3", "topo_y=0.3"], "S2")
    cria_elemento(base, COMANDO_PILAR, TITULO_PILAR,
                  ["id=P2", "x=10", "y=0", "z=0.8", "largura=0.30", "profundidade=0.30", "altura=3"], "P2")
    h_s2 = handle_da_peca(base, "S2")
    ponto_s2 = [10.45, 0.0, 0.15]  # na face +X do bloco (x = 10 + 0,90 / 2)
    n_antes_d = len(conjunto_no_desenho(base))
    erro_d = le_erro_do_envio(base, h_s2, ponto_s2, "TRSul: armar sapata S2", [],
                              "com as pontas da malha retas a sapata aceita estas barras")
    if "com as pontas da malha retas a sapata aceita estas barras" not in erro_d:
        raise Falha(f"A33 (d): a recusa não traz a dica das pontas retas: {erro_d!r}")
    time.sleep(0.3)
    if len(conjunto_no_desenho(base)) != n_antes_d:
        raise Falha("A33 (d): a recusa criou barras")

    antes_d = historico(base)
    final_d, _ = arma_peca(base, h_s2, ponto_s2, "TRSul: armar sapata S2", ["m_dobra=Retas"],
                            trechos=("armada:", "nada mudou", "não cabe", "recusou"))
    exige_texto(final_d, "sapata S2 armada: 5 conjunto(s), 20 barra(s)", "A33 (d) sapata")
    time.sleep(0.3)
    exige_linha(novas(antes_d, historico(base)), "malha com pontas retas", "A33 (d) aviso da malha")
    return ("A33: (a) 34 barras em 4 conjuntos e «estribos a cada 23,4 cm» com a frase final; (b) brita 38 com "
            "«brita de 38 mm», 34 barras; (c) brita 0 recusada com os handles iguais; (d) sapata S2 recusada com as "
            "pontas dobradas, «sapata S2 armada: 5 conjunto(s), 20 barra(s)» com pontas retas")


def a34(base: Base, tmp: Path, ctx: dict) -> str:
    """A34 (Parte 2B, traspasse calculado no CAD). Laje L1 15 × 4 m, espessura 0,2 m, fck 25, Ø10 c/15 nas duas faces.
    (a) Janela com «fck» 25 e «traspasse» vazio; «laje L1 armada: 10 conjunto(s), 314 barra(s)», «traspasse calculado com
    fck 25 MPa: Ø10 68 cm» e nenhum aviso novo. (b) Rearmar com traspasse=60 e fck=30: 10 conjuntos e 314 barras; «o fck
    digitado (30 MPa) é maior que o da peça L1 (25 MPa); confira»; «traspasse de 60 cm; o calculado para a barra na tensão
    máxima é 61 cm»; a frase final; nenhuma linha «traspasse calculado». (c) A janela volta com «fck» 25 e «traspasse» 60;
    fck=91 é recusado com «o valor tem de estar entre 15 e 90» e os handles das 314 barras não mudam. (d) Traspasse=0:
    «laje L1 rearmada: 4 conjunto(s), 258 barra(s)», sem «traspasse calculado» e sem «aviso». (e) Desenho novo, a laje
    CONTORNO_A7_MALHA com fck=30: «310 barras em 10 conjuntos», «27 emenda(s) de 76 cm por face» e «TRS_MALHA: traspasse
    calculado com fck 30 MPa: Ø12,5 76 cm»; editar com traspasse1=60: «27 emenda(s) de 60 cm por face» e «TRS_MALHAEDITAR:
    aviso na direção 1: traspasse de 60 cm; o calculado para a barra na tensão máxima é 76 cm». As linhas além da final
    saem depois dela: guarde o historico antes, espere 0,3 s e use novas."""
    campos_laje = ["id=L1", "x=0", "y=0", "largura_x=15", "largura_y=4", "cota_topo=13", "espessura=0.2", "fck_mpa=25"]
    ponto_l1 = [7.5, 2.0, 12.9]
    titulo_armar = "TRSul: armar laje L1"
    titulo_rearmar = "TRSul: rearmar laje L1"
    trechos_laje = ("armada:", "rearmada:", "nada mudou", "não cabe", "recusou")

    novo(base)
    cria_laje(base, campos_laje)
    h_l1 = handle_da_peca(base, "L1")

    def janela_padrao() -> None:
        confere_campo_na_janela(base, "fck", "25", "A34 (a) fck")
        confere_campo_na_janela(base, "traspasse", "", "A34 (a) traspasse")

    antes_a = historico(base)
    final_a, _ = arma_peca(base, h_l1, ponto_l1, titulo_armar, [], inspeciona=janela_padrao, trechos=trechos_laje)
    exige_texto(final_a, "laje L1 armada: 10 conjunto(s), 314 barra(s)", "A34 (a)")
    time.sleep(0.3)
    linhas_a = novas(antes_a, historico(base))
    exige_linha(linhas_a, "traspasse calculado com fck 25 MPa: Ø10 68 cm", "A34 (a) calculado")
    if any("aviso" in linha for linha in linhas_a):
        raise Falha(f"A34 (a): aviso novo sem traspasse digitado: {linhas_a[-6:]}")

    antes_b = historico(base)
    final_b, _ = arma_peca(base, h_l1, ponto_l1, titulo_rearmar, ["traspasse=60", "fck=30"], trechos=trechos_laje)
    exige_texto(final_b, "laje L1 rearmada: 10 conjunto(s), 314 barra(s)", "A34 (b)")
    time.sleep(0.3)
    linhas_b = novas(antes_b, historico(base))
    exige_linha(linhas_b, "o fck digitado (30 MPa) é maior que o da peça L1 (25 MPa); confira", "A34 (b) fck")
    exige_linha(linhas_b, "traspasse de 60 cm; o calculado para a barra na tensão máxima é 61 cm", "A34 (b) curto")
    exige_linha(linhas_b, "TRS_ARMAR: os avisos não substituem o dimensionamento", "A34 (b) frase final")
    if any("traspasse calculado" in linha for linha in linhas_b):
        raise Falha(f"A34 (b): saiu a linha do calculado com traspasse digitado: {linhas_b[-6:]}")

    handles_c = sorted(str(b.get("handle")) for b in conjunto_no_desenho(base))
    if len(handles_c) != 314:
        raise Falha(f"A34 (c): {len(handles_c)} barras antes da recusa (esperadas 314)")
    abre_janela_por_clique(base, h_l1, ponto_l1, titulo_rearmar, "A34 (c)", inspeciona=lambda: (
        confere_campo_na_janela(base, "fck", "25", "A34 (c) fck"),
        confere_campo_na_janela(base, "traspasse", "60", "A34 (c) traspasse")))
    erro_c = le_erro_do_envio(base, h_l1, ponto_l1, titulo_rearmar, ["fck=91"], "o valor tem de estar entre 15 e 90")
    if "o valor tem de estar entre 15 e 90" not in erro_c:
        raise Falha(f"A34 (c): sem o erro do fck 91: {erro_c!r}")
    time.sleep(0.3)
    if sorted(str(b.get("handle")) for b in conjunto_no_desenho(base)) != handles_c:
        raise Falha("A34 (c): a recusa mexeu nas barras (os handles mudaram)")

    antes_d = historico(base)
    final_d, _ = arma_peca(base, h_l1, ponto_l1, titulo_rearmar, ["traspasse=0", "fck=25"], trechos=trechos_laje)
    exige_texto(final_d, "laje L1 rearmada: 4 conjunto(s), 258 barra(s)", "A34 (d)")
    time.sleep(0.3)
    linhas_d = novas(antes_d, historico(base))
    if any("traspasse calculado" in linha or "aviso" in linha for linha in linhas_d):
        raise Falha(f"A34 (d): traspasse 0 com linha do calculado ou aviso: {linhas_d[-6:]}")

    novo(base)
    laje_a7 = cria_polilinha(base, CONTORNO_A7_MALHA, ELEV_MALHA)
    antes_e = historico(base)
    msg_e = lanca_malha(base, ["plano=0"] + CAMPOS_BASE_MALHA + ["fck=30"], laje_a7, [])
    if "310 barras em 10 conjuntos" not in msg_e or "27 emenda(s) de 76 cm por face" not in msg_e:
        raise Falha(f"A34 (e): malha sem 310 barras em 10 conjuntos e 27 emendas de 76 cm: «{msg_e}»")
    time.sleep(0.3)
    exige_linha(novas(antes_e, historico(base)),
                "TRS_MALHA: traspasse calculado com fck 30 MPa: Ø12,5 76 cm", "A34 (e) calculado")
    barra_e = conjunto_no_desenho(base)[0]
    antes_ed = historico(base)
    msg_ed = edita_malha(base, "A7 (e)", barra_e, ["traspasse1=60"])
    if "310 barras" not in msg_ed or "27 emenda(s) de 60 cm por face" not in msg_ed:
        raise Falha(f"A34 (e): edição sem 310 barras e 27 emendas de 60 cm: «{msg_ed}»")
    time.sleep(0.3)
    exige_linha(novas(antes_ed, historico(base)),
                "TRS_MALHAEDITAR: aviso na direção 1: traspasse de 60 cm; o calculado para a barra na tensão máxima é 76 cm",
                "A34 (e) aviso da edição")
    return ("A34: (a) laje L1 com «Ø10 68 cm» e sem aviso; (b) fck 30 e traspasse 60 com o aviso do fck, o aviso do "
            "traspasse (61 cm) e a frase final; (c) janela com 25 e 60, fck 91 recusado com os handles iguais; (d) "
            "traspasse 0 com 4 conjuntos e 258 barras; (e) malha de 20 × 4 com «Ø12,5 76 cm» e a edição com o aviso de 76 cm")


def exige_linha(linhas: list[str], trecho: str, rotulo: str) -> str:
    """A linha nova que traz o trecho; sem ela, falha com as linhas novas."""
    for linha in linhas:
        if trecho in linha:
            return linha
    raise Falha(f"{rotulo}: nenhuma linha traz «{trecho}»; linhas novas: {linhas[-6:]}")


def armar_pre_selecao(base: Base, titulo: str, rotulo: str, campos: tuple[str, ...] = ()) -> list[str]:
    """``TRS_ARMAR`` com as peças já selecionadas (sem clique): espera a janela «titulo», manda os campos e o submit.
    Devolve as linhas novas do history depois da gravação."""
    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    if not espera_titulo(base, titulo, PRAZO_JANELA):
        raise Falha(f"{rotulo}: a janela «{titulo}» não abriu em {PRAZO_JANELA:g} s")
    for campo in campos:
        acao(base, campo)
    acao(base, "submit")
    espera_texto(base, antes, ("armados", "armadas", "nada mudou", "mistura tipos"), PRAZO_PADRAO)
    time.sleep(0.3)
    fecha_janela_se_aberta(base)
    return novas(antes, historico(base))


def abre_janela_por_clique(base: Base, handle: str, ponto: list[float], titulo: str, rotulo: str,
                           inspeciona: Callable[[], None] | None = None) -> None:
    """``TRS_ARMAR`` pelo clique, sem seleção: espera a janela «titulo», roda ``inspeciona`` com ela aberta e cancela."""
    limpa_selecao(base)
    abre_comando(base, COMANDO_ARMAR)
    time.sleep(0.5)
    entrada_comando(base, f"clique na peça ({rotulo})", kind="entity", handle=handle, point=ponto)
    if not espera_titulo(base, titulo, PRAZO_JANELA):
        raise Falha(f"{rotulo}: a janela «{titulo}» não abriu em {PRAZO_JANELA:g} s")
    if inspeciona is not None:
        inspeciona()
    acao(base, "cancel")
    fecha_janela_se_aberta(base)


def todos_os_handles(base: Base) -> list[str]:
    """Handle de todas as entidades do desenho (barras, sólidos e o que mais houver)."""
    resposta = base.pede("query (todas as entidades)", {"op": "query", "detail": "summary", "limit": 10000}) or {}
    lista = procura_chave(resposta, "entities")
    if not isinstance(lista, list):
        raise Falha(f"o query de todas as entidades não trouxe lista: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [str(e.get("handle")) for e in lista if isinstance(e, dict) and e.get("handle") is not None]


def z_max(barra: dict) -> float:
    return max(v[2] for v in vertices_de(barra))


def z_faixa(barra: dict) -> float:
    return z_max(barra) - min(v[2] for v in vertices_de(barra))


def xy_da_barra(barra: dict) -> tuple[float, float]:
    """(x, y) do vértice mais alto da barra: a ponta de cima é a que se compara entre o pilar e o arranque."""
    topo = max(vertices_de(barra), key=lambda v: v[2])
    return (topo[0], topo[1])


def x_medio(barra: dict) -> float:
    vs = vertices_de(barra)
    return sum(v[0] for v in vs) / len(vs)


def mesmos_xy(a: list[tuple[float, float]], b: list[tuple[float, float]]) -> bool:
    if len(a) != len(b):
        return False
    return all(abs(p[0] - q[0]) <= TOL_XY_A43_M and abs(p[1] - q[1]) <= TOL_XY_A43_M
               for p, q in zip(sorted(a), sorted(b)))


def entrada_recusada(base: Base, rotulo: str, trecho: str, **campos) -> str:
    """Um ``input`` que o comando recusa: o texto do erro sai na resposta (``error``) ou no history. Devolve o texto que
    traz ``trecho``; sem ele, falha."""
    antes = historico(base)
    req: dict = {"op": "input", **campos, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(rotulo, req, envelope=True)
    erro = str(resposta.get("error", "")) if resposta.get("ok") is not True else ""
    if trecho in erro:
        return erro
    return espera_texto(base, antes, (trecho,), PRAZO_PADRAO)


def a40(base: Base, tmp: Path, ctx: dict) -> str:
    """A40 (Parte 6C3 r3, várias peças pela pré-seleção): P1, P2 e P3 (x = 0, 2, 4), padrões, os três sólidos
    selecionados antes. ``TRS_ARMAR`` abre «TRSul: armar 3 pilares» sem clique; submit dá «3 pilares armados: 9
    conjunto(s), 75 barra(s), N1 a N2»; cada pilar tem 25 barras na caixa de 3 cm dele; a seleção sai vazia. Um undo
    tira as 75; refazer, salvar e reabrir a cópia dá 75; TRS_ARMAR no clique de P2 abre «rearmar pilar P2»."""
    novo(base)
    pilares = [("P1", 0.0), ("P2", 2.0), ("P3", 4.0)]
    for id_p, x in pilares:
        cria_elemento(base, COMANDO_PILAR, TITULO_PILAR, campos_pilar(id_p, x), id_p)
    handles = [handle_da_peca(base, id_p) for id_p, _ in pilares]
    seleciona(base, handles)
    linhas = armar_pre_selecao(base, TITULO_3_PILARES, "A40")
    exige_linha(linhas, "TRS_ARMAR: 3 pilares armados: 9 conjunto(s), 75 barra(s), N1 a N2", "A40 armar")
    sel = selecao_do_state(base)
    if sel:
        raise Falha(f"A40: a seleção não ficou vazia depois do armar: {sel}")
    barras = conjunto_no_desenho(base)
    if len(barras) != 75 or len(conjuntos_de(barras)) != 9:
        raise Falha(f"A40: {len(barras)} barras em {len(conjuntos_de(barras))} conjuntos (esperadas 75 em 9)")
    por_pilar = {id_p: len(barras_na_caixa(barras, caixa_pilar_encolhida(x))) for id_p, x in pilares}
    if any(n != 25 for n in por_pilar.values()) or sum(por_pilar.values()) != 75:
        raise Falha(f"A40: barras na caixa de cada pilar {por_pilar} (esperadas 25 cada, 75 no total)")

    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    if conjunto_no_desenho(base):
        raise Falha(f"A40: um undo deixou {len(conjunto_no_desenho(base))} barras (esperado 0)")
    if [handle_da_peca(base, id_p) for id_p, _ in pilares] != handles:
        raise Falha("A40: os sólidos dos pilares mudaram com o undo")

    seleciona(base, handles)
    linhas2 = armar_pre_selecao(base, TITULO_3_PILARES, "A40 refazer")
    exige_linha(linhas2, "TRS_ARMAR: 3 pilares armados: 9 conjunto(s), 75 barra(s), N1 a N2", "A40 refazer")
    dwg = tmp / "a40-tres-pilares.dwg"
    salva(base, dwg)
    abre(base, copia_para_reabrir(dwg))
    time.sleep(1.0)
    reaberto = len(conjunto_no_desenho(base))
    if reaberto != 75:
        raise Falha(f"A40: reaberto com {reaberto} barras (esperadas 75)")
    h_p2 = handle_da_peca(base, "P2")
    abre_janela_por_clique(base, h_p2, PONTO_P2_A40, "TRSul: rearmar pilar P2", "A40 clique em P2")
    return (f"«3 pilares armados: 9 conjunto(s), 75 barra(s), N1 a N2»; barras na caixa de cada pilar {por_pilar}; "
            f"seleção vazia («{sel}» pelo state); undo tira as 75; refazer, salvar e reabrir: 75; clique em P2 abre "
            f"«rearmar pilar P2» (cancelada)")


def a41(base: Base, tmp: Path, ctx: dict) -> str:
    """A41 (Parte 6C3 r3, sem pré-seleção): os três pilares já armados (75 barras). TRS_ARMAR sem nada selecionado,
    Enter durante o clique (abre a seleção), duas ações de seleção (P1 + P2; P3 + uma barra), Enter: abre a janela
    dos 3; estribo_esp 12 e submit: «já tinham armação, que foi trocada», 90 barras (30 por pilar, na caixa dele) e
    nenhum handle antigo. Depois, uma nova janela pela seleção com estribo_esp 20 e cancel não muda nada."""
    novo(base)
    pilares = [("P1", 0.0), ("P2", 2.0), ("P3", 4.0)]
    for id_p, x in pilares:
        cria_elemento(base, COMANDO_PILAR, TITULO_PILAR, campos_pilar(id_p, x), id_p)
    handles = [handle_da_peca(base, id_p) for id_p, _ in pilares]
    seleciona(base, handles)
    armar_pre_selecao(base, TITULO_3_PILARES, "A41 armação inicial")
    antigos = {str(b.get("handle")) for b in conjunto_no_desenho(base)}
    if len(antigos) != 75:
        raise Falha(f"A41: a armação inicial deixou {len(antigos)} barras (esperadas 75)")
    limpa_selecao(base)

    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    time.sleep(0.5)
    entrada_comando(base, "Enter durante o clique (A41)", kind="enter")
    time.sleep(0.5)
    estado = base.pede("state (depois do Enter)", {"op": "state"}, envelope=True) or {}
    if TRECHO_PROMPT_SELECAO not in json.dumps(estado, ensure_ascii=False):
        raise Falha("A41: o Enter durante o clique não abriu a seleção das peças do mesmo tipo")
    barra_qualquer = conjunto_no_desenho(base)[0]
    entrada_comando(base, "seleção P1 + P2 (A41)", kind="selection", handles=[handles[0], handles[1]])
    entrada_comando(base, "seleção P3 + uma barra (A41)", kind="selection",
                    handles=[handles[2], str(barra_qualquer.get("handle"))])
    entrada_comando(base, "Enter fecha a seleção (A41)", kind="enter")
    if not espera_titulo(base, TITULO_3_PILARES, PRAZO_JANELA):
        raise Falha(f"A41: a janela «{TITULO_3_PILARES}» não abriu depois do Enter em {PRAZO_JANELA:g} s")
    acao(base, "estribo_esp=12")
    acao(base, "submit")
    espera_texto(base, antes, ("pilares armados",), PRAZO_PADRAO)
    time.sleep(0.3)
    fecha_janela_se_aberta(base)
    linhas = novas(antes, historico(base))
    final = exige_linha(linhas, "pilares armados", "A41 armar")
    exige_texto(final, "TRS_ARMAR: 3 pilares armados (3 já tinham armação, que foi trocada): 9 conjunto(s), 90 barra(s)",
                "A41 armar")
    barras = conjunto_no_desenho(base)
    if len(barras) != 90:
        raise Falha(f"A41: {len(barras)} barras depois do rearme (esperadas 90 = 30 por pilar)")
    if {str(b.get("handle")) for b in barras} & antigos:
        raise Falha("A41: sobrou barra da armação anterior (handle antigo)")
    por_pilar = {id_p: len(barras_na_caixa(barras, caixa_pilar_encolhida(x))) for id_p, x in pilares}
    if any(n != 30 for n in por_pilar.values()):
        raise Falha(f"A41: barras na caixa de cada pilar {por_pilar} (esperadas 30 cada)")

    # Cancel: uma nova janela pela seleção, com outro valor, cancelada: nada muda.
    barras_antes_cancel = {str(b.get("handle")) for b in barras}
    revisao_antes = estado_documento(base)["revision"]
    seleciona(base, handles)
    antes_cancel = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    if not espera_titulo(base, TITULO_3_PILARES, PRAZO_JANELA):
        raise Falha(f"A41: a janela «{TITULO_3_PILARES}» não abriu na 2ª vez")
    acao(base, "estribo_esp=20")
    acao(base, "cancel")
    fecha_janela_se_aberta(base)
    time.sleep(0.5)
    if {str(b.get("handle")) for b in conjunto_no_desenho(base)} != barras_antes_cancel:
        raise Falha("A41: o cancel mexeu nas barras")
    if estado_documento(base)["revision"] != revisao_antes:
        raise Falha("A41: o cancel mudou a revisão do desenho")
    if any("armad" in linha for linha in novas(antes_cancel, historico(base))):
        raise Falha("A41: o cancel escreveu linha de armação no history")
    limpa_selecao(base)
    return (f"Enter durante o clique abriu a seleção; seleção em duas ações (P1+P2; P3 + barra); Enter abriu «{TITULO_3_PILARES}»; "
            f"estribo_esp 12: «{final}»; 90 barras, 30 por pilar, nenhum handle antigo; cancel com estribo_esp 20: "
            f"mesmas barras, revisão {revisao_antes} sem mudança")


def a42(base: Base, tmp: Path, ctx: dict) -> str:
    """A42 (Parte 6C3 r3, peça que não cabe e mistura): P1 e P2 padrão e P3 de altura 0,50, todos selecionados.
    Armam 2 (6 conjuntos, 50 barras); linha «1 não armada (P3): …»; P3 fica selecionado. TRS_ARMAR logo depois, sem
    selecionar nada, abre a janela de P3 sozinho ou recusa citando P3, sem pedir clique. Seleção de pilar + sapata:
    «mistura tipos», nada muda."""
    novo(base)
    for id_p, x, altura in (("P1", 0.0, ALTURA_PILAR_A28), ("P2", 2.0, ALTURA_PILAR_A28), ("P3", 4.0, 0.5)):
        cria_elemento(base, COMANDO_PILAR, TITULO_PILAR, campos_pilar(id_p, x, altura=altura), id_p)
    cria_elemento(base, COMANDO_SAPATA, TITULO_SAPATA,
                  ["id=S1", "x=10", "y=0", "z=0", "largura_x=1.8", "largura_y=1.8", "altura_base=0.3",
                   "altura_pescoco=0.4", "topo_x=0.5", "topo_y=0.5"], "S1")
    h1, h2, h3 = handle_da_peca(base, "P1"), handle_da_peca(base, "P2"), handle_da_peca(base, "P3")
    h_s1 = handle_da_peca(base, "S1")
    seleciona(base, [h1, h2, h3])
    linhas = armar_pre_selecao(base, TITULO_3_PILARES, "A42")
    exige_linha(linhas, "TRS_ARMAR: 2 pilares armados: 6 conjunto(s), 50 barra(s), N1 a N2", "A42 armar")
    fora = exige_linha(linhas, "1 não armada (P3): ", "A42 não armada")
    sel = selecao_do_state(base)
    if sel != [norm_handle(h3)]:
        raise Falha(f"A42: depois do armar, a seleção devia ser só P3 e é {sel}")
    barras_p1_p2 = {str(b.get("handle")) for b in conjunto_no_desenho(base)}
    if len(barras_p1_p2) != 50:
        raise Falha(f"A42: {len(barras_p1_p2)} barras depois do armar (esperadas 50)")

    # Porta da frente: sem selecionar nada, TRS_ARMAR logo depois. Janela de P3, ou recusa citando P3, sem clique.
    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    fim = time.monotonic() + PRAZO_JANELA
    forma = ""
    while True:
        if titulo_da_janela(base) == "TRSul: armar pilar P3":
            forma = "janela de P3 sozinho"
            break
        recusa = [t for t in novas(antes, historico(base)) if "P3" in t]
        if recusa:
            forma = f"recusa: «{recusa[-1][:160]}»"
            break
        if time.monotonic() >= fim:
            raise Falha("A42: TRS_ARMAR logo depois não abriu a janela de P3 nem recusou citando P3")
        time.sleep(0.25)
    prompt = json.dumps(base.pede("state (A42 sem clique)", {"op": "state"}, envelope=True), ensure_ascii=False)
    if "clique na peça" in prompt:
        raise Falha("A42: o TRS_ARMAR pediu clique em vez de abrir a janela de P3 ou recusar")
    if forma == "janela de P3 sozinho":
        # A pré-seleção de uma peça só sai ao abrir a janela (fechada a janela, a base já limpa a seleção por conta dela).
        sel = selecao_do_state(base)
        if sel:
            raise Falha(f"A42: a pré-seleção de P3 não saiu ao abrir a janela dele: {sel}")
        acao(base, "cancel")
    fecha_janela_se_aberta(base)
    time.sleep(0.5)

    # Pilar + sapata: erro «mistura tipos», nada muda.
    seleciona(base, [h1, h_s1])
    antes_mistura = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    msg = espera_texto(base, antes_mistura, ("mistura tipos",), PRAZO_PADRAO)
    exige_texto(msg, "a seleção mistura tipos (1 pilar, 1 sapata)", "A42 mistura")
    fecha_janela_se_aberta(base)
    if {str(b.get("handle")) for b in conjunto_no_desenho(base)} != barras_p1_p2:
        raise Falha("A42: a mistura de tipos mexeu nas barras")
    limpa_selecao(base)
    return (f"«2 pilares armados: 6 conjunto(s), 50 barra(s)»; «{fora}»; P3 selecionado depois do armar; "
            f"TRS_ARMAR logo depois: {forma}, sem clique; pilar + sapata: «{msg}», 50 barras iguais")


def a43(base: Base, tmp: Path, ctx: dict) -> str:
    """A43 (Parte 6C3 r3, sapatas com arranque): S1 com P1 em cima (armado, long_n 3), S2 com P2 em cima (não armado).
    As duas selecionadas; TRS_ARMAR abre «armar 2 sapatas» com arranque «Sim»; p_n 4 digitado; submit. S1 tem os
    arranques (6 longitudinais) encostados nas barras de P1, um Ø (1,25 cm) para dentro, e topo em 1,30; S2 tem 8 longitudinais (as digitadas);
    o aviso B cita só S2. Clique em S1 mostra p_n = 3. Depois mede a seleção pelos handles de todo o desenho."""
    novo(base)
    for id_s, x in (("S1", 0.0), ("S2", 10.0)):
        cria_elemento(base, COMANDO_SAPATA, TITULO_SAPATA,
                      [f"id={id_s}", f"x={x:g}", "y=0", "z=0", "largura_x=1.8", "largura_y=1.8", "altura_base=0.3",
                       "altura_pescoco=0.4", "topo_x=0.5", "topo_y=0.5"], id_s)
    for id_p, x in (("P1", 0.0), ("P2", 10.0)):
        cria_elemento(base, COMANDO_PILAR, TITULO_PILAR, campos_pilar(id_p, x, z=0.7), id_p)
    h_p1 = handle_da_peca(base, "P1")
    final_p1, _ = arma_peca(base, h_p1, [0.0, 0.2, 2.0], "TRSul: armar pilar P1", ["long_n=3"])
    exige_texto(final_p1, "pilar P1 armado: 3 conjunto(s), 27 barra(s)", "A43 pilar")
    barras_p1 = conjunto_no_desenho(base)
    ids_p1 = set(conjuntos_de(barras_p1))
    longs_p1 = [b for b in barras_p1 if z_faixa(b) > 1.0]
    if len(longs_p1) != 6:
        raise Falha(f"A43: P1 com {len(longs_p1)} longitudinais (esperadas 6)")
    xy_p1 = [xy_da_barra(b) for b in longs_p1]

    h_s1, h_s2 = handle_da_peca(base, "S1"), handle_da_peca(base, "S2")
    seleciona(base, [h_s1, h_s2])
    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    if not espera_titulo(base, "TRSul: armar 2 sapatas", PRAZO_JANELA):
        raise Falha(f"A43: a janela «armar 2 sapatas» não abriu em {PRAZO_JANELA:g} s")
    confere_campo_na_janela(base, "arranque", "Sim", "A43")
    confere_campo_na_janela(base, "p_cobrimento", "4,5", "A43")
    acao(base, "p_n=4")
    acao(base, "submit")
    espera_texto(base, antes, ("sapatas armadas",), PRAZO_PADRAO)
    time.sleep(0.3)
    fecha_janela_se_aberta(base)
    linhas = novas(antes, historico(base))
    aviso_b = exige_linha(linhas, "pilar em cima ainda sem armação, arranque com as barras digitadas (confira): S2",
                          "A43 aviso B")
    if any(": aviso n" in linha or ": aviso em" in linha for linha in linhas):
        raise Falha(f"A43: saiu aviso de detalhamento (: aviso n / : aviso em) que não cabe aqui: {linhas[-4:]}")
    if any("sem pilar retangular" in linha for linha in linhas):
        raise Falha("A43: saiu o aviso A (sem pilar), que não cabe aqui")
    if any("há pilar em cima e a sapata está sem arranque" in linha for linha in linhas):
        raise Falha("A43: saiu o aviso C, que não cabe aqui (as duas sapatas são novas)")

    grupos = conjuntos_de(conjunto_no_desenho(base))
    novas_ids = set(grupos) - ids_p1
    novas_b = [b for k in novas_ids for b in grupos[k]]
    s1 = [b for b in novas_b if x_medio(b) < 5.0]
    s2 = [b for b in novas_b if x_medio(b) >= 5.0]
    arr1 = [b for b in s1 if z_max(b) > 0.75]
    longs1 = [b for b in arr1 if z_faixa(b) > 0.3]
    topo1 = max(z_max(b) for b in arr1)
    if abs(topo1 - 1.30) > TOL_CAIXA_A28_M:
        raise Falha(f"A43: topo do arranque de S1 em {topo1:.6f} (esperado 1,30)")
    # Mesma x; em y, a haste fica um Ø (1,25 cm) para dentro da barra do pilar, do mesmo lado (encostada, sem sobrepor).
    esperadas_s1 = [(x, math.copysign(abs(y) - DESLOCAMENTO_HASTE_A43_M, y)) for x, y in xy_p1]
    if len(longs1) != len(longs_p1) or not mesmos_xy([xy_da_barra(b) for b in longs1], esperadas_s1):
        raise Falha(f"A43: arranque de S1 ({len(longs1)} longitudinais) não está nas posições das barras de P1: "
                    f"S1 (x, y) {sorted((round(x, 5), round(y, 5)) for x, y in (xy_da_barra(b) for b in longs1))} "
                    f"esperado (P1 com y recuado de um Ø) {sorted((round(x, 5), round(y, 5)) for x, y in esperadas_s1)} "
                    f"P1 (x, y) {sorted((round(x, 5), round(y, 5)) for x, y in xy_p1)}")
    arr2 = [b for b in s2 if z_max(b) > 0.75]
    longs2 = [b for b in arr2 if z_faixa(b) > 0.3]
    if len(longs2) != 8:
        raise Falha(f"A43: arranque de S2 com {len(longs2)} longitudinais (p_n 4 digitado: esperadas 8)")
    # A seção é a de P2 (0,30 × 0,40), e não a do topo da sapata (0,50 × 0,50) que a janela mostra.
    fora2 = [xy_da_barra(b) for b in longs2 if abs(xy_da_barra(b)[0] - 10.0) > 0.12 or abs(xy_da_barra(b)[1]) > 0.17]
    if fora2:
        raise Falha(f"A43: arranque de S2 fora da seção de P2: {fora2}")

    # Clique em S1: p_n = 3 (as barras do pilar dela). S2: p_n = 4 (as digitadas).
    def p_n_de_s1() -> None:
        confere_campo_na_janela(base, "p_n", "3", "A43 S1")
        confere_campo_na_janela(base, "arranque", "Sim", "A43 S1")

    abre_janela_por_clique(base, h_s1, [0.0, 0.0, 0.15], "TRSul: rearmar sapata S1", "A43 clique em S1",
                           inspeciona=p_n_de_s1)
    abre_janela_por_clique(base, h_s2, [10.0, 0.0, 0.15], "TRSul: rearmar sapata S2", "A43 clique em S2",
                           inspeciona=lambda: confere_campo_na_janela(base, "p_n", "4", "A43 S2"))

    # Aviso C: as duas já armadas; a janela abre com o «Sim» guardado, e «Não» deixa as duas sem arranque.
    seleciona(base, [h_s1, h_s2])
    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    if not espera_titulo(base, "TRSul: armar 2 sapatas", PRAZO_JANELA):
        raise Falha("A43: a janela «armar 2 sapatas» não abriu na 2ª vez")
    confere_campo_na_janela(base, "arranque", "Sim", "A43 2ª vez")
    acao(base, "arranque=Não")
    acao(base, "submit")
    espera_texto(base, antes, ("sapatas armadas",), PRAZO_PADRAO)
    time.sleep(0.3)
    aviso_c = exige_linha(novas(antes, historico(base)), "há pilar em cima e a sapata está sem arranque: S1, S2", "A43 aviso C")

    # Seleção por todos os handles do desenho (barras e sólidos): o tempo do select e o da seleção pelo comando.
    todos = todos_os_handles(base)
    inicio = time.monotonic()
    seleciona(base, todos)
    tempo_select = time.monotonic() - inicio
    sel = selecao_do_state(base)
    if len(sel) != len(todos):
        raise Falha(f"A43: o select de {len(todos)} handles deixou {len(sel)} na seleção")
    limpa_selecao(base)
    barras_antes = {str(b.get("handle")) for b in conjunto_no_desenho(base)}
    antes_todos = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    time.sleep(0.5)
    entrada_comando(base, "Enter (A43, todo o desenho)", kind="enter")
    inicio = time.monotonic()
    entrada_comando(base, "todos os handles (A43)", kind="selection", handles=todos)
    msg = entrada_recusada(base, "Enter fecha a seleção total (A43)", "mistura tipos", kind="enter")
    tempo_enter = time.monotonic() - inicio
    exige_texto(msg, "a seleção mistura tipos (2 pilares, 2 sapatas)", "A43 todos")
    fecha_janela_se_aberta(base)
    if {str(b.get("handle")) for b in conjunto_no_desenho(base)} != barras_antes:
        raise Falha("A43: a seleção de todo o desenho mexeu nas barras")
    limpa_selecao(base)
    return (f"janela «armar 2 sapatas» com arranque «Sim»; «{aviso_b}»; S1: {len(longs1)} longitudinais encostadas nas de P1 (um Ø para dentro), "
            f"topo {topo1:.4f} m; S2: {len(longs2)} longitudinais (p_n 4); clique em S1: p_n 3 e arranque Sim; S2: p_n 4; «{aviso_c}»; "
            f"select de {len(todos)} handles: {tempo_select * 1000:.1f} ms; Enter + {len(todos)} handles: «{msg}» em "
            f"{tempo_enter * 1000:.1f} ms, nada mudou")


# ---------------------------------------------------------------------------------------------------------------------
# A50 a A54 (Parte 6D2b, rodada 2): TRS_CONCRETO3D e TRS_ARMAR numa peça do Revit. O IFC de A50 a A53 é gerado aqui,
# com medidas conhecidas (metros, sem unidade de prefixo, origem em UTM); A54 usa o IFC do cliente, só com
# TR_GABARITO_SFQ_IFC. Os números de conferência saem das medidas do Python, não das mensagens da base.
# ---------------------------------------------------------------------------------------------------------------------
COMANDO_CONCRETO3D = "TRS_CONCRETO3D"
CLASSE_CONCRETO3D = "CONCRETO_3D"
CAMADA_S_A50 = "ARM_CONCRETO_3D"
CAMADA_V_A50 = "ARM_CONCRETO_3D_VAOS"
ORIGEM_A50 = (650000.0, 7000000.0, 0.0)  # UTM: o modelo inteiro fica nessa origem
COBRIMENTO_A50_M = 0.03
TOL_A50_M = 1e-4  # folga na conferência das barras contra as caixas (metros)
PASSO_A50_M = 0.05  # amostragem das barras ao longo do eixo (A52)
LIMITE_CONCRETO_A54_S = 20.0
ARESTAS_SFQ_A54 = 2200


def _real(valor: float) -> str:
    return f"{valor:.6f}"


def _produto(a: tuple, b: tuple) -> tuple:
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


class IfcTexto:
    """Um IFC2X3 montado entidade a entidade; ``add`` devolve a referência STEP (``#n``)."""

    def __init__(self, primeiro: int) -> None:
        self.n = primeiro
        self.linhas: list[str] = []
        self.guids = 0
        self.ctx = ""

    def add(self, corpo: str) -> str:
        ref = f"#{self.n}"
        self.linhas.append(f"{ref}={corpo};")
        self.n += 1
        return ref

    def guid(self) -> str:
        self.guids += 1
        return f"'G{self.guids:021d}'"

    def ponto3(self, p: tuple) -> str:
        return self.add(f"IFCCARTESIANPOINT(({','.join(_real(v) for v in p)}))")

    def direcao(self, d: tuple) -> str:
        return self.add(f"IFCDIRECTION(({','.join(_real(v) for v in d)}))")

    def eixos(self, origem: tuple, eixo_z: tuple, eixo_x: tuple) -> str:
        return self.add(f"IFCAXIS2PLACEMENT3D({self.ponto3(origem)},{self.direcao(eixo_z)},{self.direcao(eixo_x)})")


def _elemento_a50(t: IfcTexto, classe: str, nome: str, origem: tuple, ux: tuple, uy: tuple,
                  contorno: list[tuple[float, float]], prof: float) -> str:
    """Produto com um sólido de extrusão: o contorno (u, v) no plano (ux, uy) em ``origem``, extrusado ``prof`` ao
    longo de ux × uy. Devolve a referência do produto (o número STEP é o id da peça no concreto)."""
    pontos = [t.add(f"IFCCARTESIANPOINT(({_real(u)},{_real(v)}))") for u, v in contorno + contorno[:1]]
    linha = t.add(f"IFCPOLYLINE(({','.join(pontos)}))")
    perfil = t.add(f"IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,{linha})")
    pos = t.eixos(origem, _produto(ux, uy), ux)
    # a Position do sólido é relativa ao placement do produto: ela fica na identidade, senão a transformação
    # (origem e rotação) entraria duas vezes
    identidade = t.eixos((0.0, 0.0, 0.0), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0))
    solido = t.add(f"IFCEXTRUDEDAREASOLID({perfil},{identidade},{t.direcao((0.0, 0.0, 1.0))},{_real(prof)})")
    rep = t.add(f"IFCSHAPEREPRESENTATION({t.ctx},'Body','SweptSolid',({solido}))")
    forma = t.add(f"IFCPRODUCTDEFINITIONSHAPE($,$,({rep}))")
    lugar = t.add(f"IFCLOCALPLACEMENT($,{pos})")
    return t.add(f"{classe}({t.guid()},$,'{nome}',$,$,{lugar},{forma},$)")


def ifc_a50(primeiro: int, pilar_x: float = 0.3) -> tuple[str, dict]:
    """IFC2X3 com quatro peças e um vão. ``primeiro`` é o 1º número STEP (renumerar = outro ``primeiro``) e
    ``pilar_x`` é o lado do pilar em X (0,3 m; outro valor é o pilar que mudou no Revit).

    Coordenadas locais (metros, a partir de zero) e a origem UTM de ``ORIGEM_A50`` no Pset
    ``ePSet_MapConversion`` do ``IfcProject`` (IFC2X3): sem a georreferência o leitor não soma a origem. Medidas
    locais: pilar P1 (0,3 × 0,4 × 3,0, base em (0; 0; 0)); viga V1 (6 m em X,
    0,2 em Y e 0,5 em Z, base em y = 2 e z = 2,5); parede W1 (4 m em X, 0,2 em Y, 3 m de altura, em y = 6) com a
    janela de 1 × 1,2 m (x de 1,5 a 2,5; z de 1 a 2,2); laje L1 em L (6 × 4 m com recorte de 4 × 2 m, 0,2 de espessura,
    em y = 8). Devolve o texto e as caixas de cada peça (já com a origem), que são a conta do roteiro.
    """
    t = IfcTexto(primeiro)
    wcs = t.eixos((0.0, 0.0, 0.0), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0))
    t.ctx = t.add(f"IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,{wcs},$)")
    metro = t.add("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)")
    radiano = t.add("IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)")
    unidades = t.add(f"IFCUNITASSIGNMENT(({metro},{radiano}))")
    proj = t.add(f"IFCPROJECT({t.guid()},$,'Projeto TRSul A50',$,$,$,$,({t.ctx}),{unidades})")
    o = ORIGEM_A50

    def base(x: float, y: float, z: float) -> tuple:
        return (x, y, z)

    eixo_x, eixo_y, eixo_z = (1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)
    pilar = _elemento_a50(t, "IFCCOLUMN", "Pilar P1", base(0, 0, 0), eixo_x, eixo_y,
                          [(0, 0), (pilar_x, 0), (pilar_x, 0.4), (0, 0.4)], 3.0)
    viga = _elemento_a50(t, "IFCBEAM", "Viga V1", base(1.0, 2.0, 2.5), eixo_y, eixo_z,
                         [(0, 0), (0.2, 0), (0.2, 0.5), (0, 0.5)], 6.0)
    parede = _elemento_a50(t, "IFCWALL", "Parede W1", base(0, 6.2, 0), eixo_x, eixo_z,
                           [(0, 0), (4, 0), (4, 3), (0, 3)], 0.2)
    janela = _elemento_a50(t, "IFCOPENINGELEMENT", "Vão janela", base(0, 6.3, 0), eixo_x, eixo_z,
                           [(1.5, 1.0), (2.5, 1.0), (2.5, 2.2), (1.5, 2.2)], 0.4)
    laje = _elemento_a50(t, "IFCSLAB", "Laje L1", base(0, 8, 0), eixo_x, eixo_y,
                         [(0, 0), (6, 0), (6, 2), (2, 2), (2, 4), (0, 4)], 0.2)
    t.add(f"IFCRELVOIDSELEMENT({t.guid()},$,$,$,{parede},{janela})")
    campos_mapa = [("Eastings", o[0]), ("Northings", o[1]), ("OrthogonalHeight", o[2]),
                   ("XAxisAbscissa", 1.0), ("XAxisOrdinate", 0.0), ("Scale", 1.0)]
    props = [t.add(f"IFCPROPERTYSINGLEVALUE('{nome}',$,IFCLENGTHMEASURE({_real(valor)}),$)")
             for nome, valor in campos_mapa]
    pset = t.add(f"IFCPROPERTYSET({t.guid()},$,'ePSet_MapConversion',$,({','.join(props)}))")
    t.add(f"IFCRELDEFINESBYPROPERTIES({t.guid()},$,$,$,({proj}),{pset})")
    corpo = "\n".join(t.linhas)
    texto = ("ISO-10303-21;\nHEADER;\n"
             "FILE_DESCRIPTION(('ViewDefinition [CoordinationView_V2.0]'),'2;1');\n"
             "FILE_NAME('a50.ifc','2026-12-24T00:00:00',(''),(''),'TRSul','TRSul','');\n"
             "FILE_SCHEMA(('IFC2X3'));\nENDSEC;\nDATA;\n" + corpo + "\nENDSEC;\nEND-ISO-10303-21;\n")

    def caixa(x0: float, x1: float, y0: float, y1: float, z0: float, z1: float) -> list[tuple[float, float]]:
        return [(o[0] + x0, o[0] + x1), (o[1] + y0, o[1] + y1), (z0, z1)]

    medidas = {
        "pilar": {"id": pilar, "caixa": caixa(0, pilar_x, 0, 0.4, 0, 3.0), "arestas": 12, "vao": False},
        "viga": {"id": viga, "caixa": caixa(1.0, 7.0, 2.0, 2.2, 2.5, 3.0), "arestas": 12, "vao": False},
        "parede": {"id": parede, "caixa": caixa(0, 4, 6.0, 6.2, 0, 3), "arestas": 12, "vao": False},
        "janela": {"id": janela, "caixa": caixa(1.5, 2.5, 5.9, 6.3, 1.0, 2.2), "arestas": 12, "vao": True},
        "laje": {"id": laje, "caixa": caixa(0, 6, 8, 12, 0, 0.2), "arestas": 18, "vao": False},
    }
    return texto, medidas


def esperado_a50() -> tuple[int, int]:
    """Linhas esperadas (camada S, camada V) do modelo de ``ifc_a50``: 3 arestas por aresta de contorno."""
    _, medidas = ifc_a50(1)
    s = sum(m["arestas"] for m in medidas.values() if not m["vao"])
    v = sum(m["arestas"] for m in medidas.values() if m["vao"])
    return s, v


def arestas_concreto(base: Base) -> list[dict]:
    """Linhas do 3D do concreto (``TRS_CONCRETO3D``): handle, camada, peça (``#n``), parte (``S0``/``V0``), ponto do
    clique e as duas pontas (``pontas``)."""
    saida = []
    for e in entidades_do_tipo(base, "Line"):
        if classe_xdata(e) != CLASSE_CONCRETO3D:
            continue
        valores = [list(v.values())[0] for v in next(iter(acha_listas(e, "values")), [])
                   if isinstance(v, dict) and v]
        xy = coords_xy(e)
        saida.append({
            "handle": str(e.get("handle")),
            "camada": str(e.get("layer", "")),
            "peca": str(valores[2]) if len(valores) > 2 else "",
            "parte": str(valores[3]) if len(valores) > 3 else "",
            "ponto": [xy[0], xy[1], 0.0] if xy is not None else [0.0, 0.0, 0.0],
            "pontas": [[_numero(c) for c in e.get(ponta) or []] for ponta in ("start", "end")],
        })
    return saida


def confere_arestas_a50(arestas: list[dict], medidas: dict) -> None:
    """A caixa das pontas das arestas de cada parte é a da peça: contar as linhas não diz se estão no lugar."""
    dona = {"janela": "parede"}  # as linhas do vão saem com o id da parede
    for nome, m in medidas.items():
        peca = medidas[dona.get(nome, nome)]["id"]
        letra = "V" if m["vao"] else "S"
        pontos = [p for a in arestas if a["peca"] == peca and a["parte"].startswith(letra) for p in a["pontas"]]
        if not pontos or any(len(p) != 3 for p in pontos):
            raise Falha(f"a peça «{nome}» não tem as duas pontas das arestas")
        for eixo, (lo, hi) in enumerate(m["caixa"]):
            valores = [p[eixo] for p in pontos]
            if abs(min(valores) - lo) > TOL_A50_M or abs(max(valores) - hi) > TOL_A50_M:
                raise Falha(f"arestas de «{nome}» fora do lugar no eixo {eixo}: {min(valores)} a {max(valores)} "
                            f"(esperado {lo} a {hi})")


def aresta_de(arestas: list[dict], peca: str, parte: str = "S0") -> dict:
    for a in arestas:
        if a["peca"] == peca and a["parte"] == parte:
            return a
    raise Falha(f"nenhuma aresta da peça {peca} ({parte}) no 3D do concreto")


def roda_comando_sem_janela(base: Base, cmd: str) -> str:
    """Comando que só roda (``run``): devolve a linha da mensagem dele no history."""
    antes = historico(base)
    base.pede(f"run {cmd}", {"op": "run", "cmd": cmd})
    return espera_texto(base, antes, f"{cmd}: ", PRAZO_PADRAO)


def espera_titulo_contendo(base: Base, trecho: str, prazo: float) -> bool:
    fim = time.monotonic() + prazo
    while True:
        titulo = titulo_da_janela(base)
        if titulo is not None and trecho in titulo:
            return True
        if time.monotonic() >= fim:
            return False
        time.sleep(0.25)


def arma_clique(base: Base, handle: str, ponto: list[float], trecho_titulo: str,
                campos: tuple[str, ...] = (), inspeciona: Callable[[], None] | None = None) -> tuple[str, list[str]]:
    """``TRS_ARMAR`` pelo clique (aresta ou barra), espera a janela cujo título tem ``trecho_titulo``, manda os
    ``campos`` e o submit. Devolve a mensagem final e as linhas novas do history."""
    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    time.sleep(0.5)
    entrada_comando(base, f"clique ({trecho_titulo})", kind="entity", handle=handle, point=ponto)
    if not espera_titulo_contendo(base, trecho_titulo, PRAZO_JANELA):
        raise Falha(f"a janela com «{trecho_titulo}» não abriu em {PRAZO_JANELA:g} s; título: "
                    f"{titulo_da_janela(base)!r}")
    for campo in campos:
        acao(base, campo)
    if inspeciona is not None:
        inspeciona()
    acao(base, "submit")
    final = espera_texto(base, antes, TRECHOS_ARMAR, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    return final, novas(antes, historico(base))


def pontos_das_barras(barras: list[dict]) -> list[list[float]]:
    return [p for b in barras for p in vertices_de(b)]


def dentro_de_todas(pontos: list[list[float]], caixa: list[tuple[float, float]], folga: float) -> list[list[float]]:
    return [p for p in pontos if not dentro_da_caixa(p, caixa, folga)]


def amostras_das_barras(barras: list[dict], passo: float = PASSO_A50_M) -> list[list[float]]:
    """Pontos de cada barra a cada ``passo`` metros ao longo dos segmentos (a barra não é só o vértice)."""
    saida: list[list[float]] = []
    for barra in barras:
        vs = vertices_de(barra)
        for a, b in zip(vs, vs[1:]):
            n = max(1, math.ceil(math.dist(a, b) / passo))
            for j in range(n + 1):
                t = j / n
                saida.append([a[k] + (b[k] - a[k]) * t for k in range(3)])
    return saida


def caixa_em_vao(ponto: list[float], caixa: list[tuple[float, float]]) -> bool:
    """Ponto estritamente dentro da caixa (sem folga): o vão não pode ter barra."""
    return all(lo < c < hi for c, (lo, hi) in zip(ponto, caixa))


def encolhida(caixa: list[tuple[float, float]], cobrimento: float) -> list[tuple[float, float]]:
    return [(lo + cobrimento, hi - cobrimento) for lo, hi in caixa]


def arma_pilar_a50(base: Base, arestas: list[dict], medidas: dict, cobrimento: float = COBRIMENTO_A50_M) -> int:
    """Arma o pilar pela aresta e confere que cada barra fica na caixa encolhida do cobrimento; devolve as barras."""
    a = aresta_de(arestas, medidas["pilar"]["id"])
    final, _ = arma_clique(base, a["handle"], a["ponto"], "«Pilar P1»")
    exige_texto(final, "pilar «Pilar P1» armado:", "A51 pilar")
    barras = conjunto_no_desenho(base)
    if not barras:
        raise Falha("o pilar não desenhou barra")
    fora = dentro_de_todas(pontos_das_barras(barras), encolhida(medidas["pilar"]["caixa"], cobrimento), TOL_A50_M)
    if fora:
        raise Falha(f"{len(fora)} vértice(s) do pilar fora da caixa encolhida, p. ex. {fora[0]}")
    return len(barras)


def a50(base: Base, tmp: Path, ctx: dict) -> str:
    """A50 (Parte 6D2b, ``TRS_CONCRETO3D``): IFC de quatro peças e um vão, em UTM. Importar, ``TRS_CONCRETO3D``:
    S = 54 e V = 12 linhas (conta das medidas, não da mensagem); rodar de novo não duplica; um undo volta ao primeiro."""
    novo(base)
    ifc = tmp / "a50-pecas.ifc"
    texto, medidas = ifc_a50(100)
    ifc.write_text(texto, encoding="utf-8")
    importa_ifc(base, ifc)
    s_esp, v_esp = esperado_a50()
    msg1 = roda_comando_sem_janela(base, COMANDO_CONCRETO3D)
    arestas = arestas_concreto(base)
    s, v = (sum(1 for a in arestas if a["camada"] == c) for c in (CAMADA_S_A50, CAMADA_V_A50))
    if (s, v) != (s_esp, v_esp):
        raise Falha(f"linhas por camada: S = {s}, V = {v} (esperado {s_esp} e {v_esp}, pela conta das medidas); {msg1}")
    confere_arestas_a50(arestas, medidas)
    pecas = {a["peca"] for a in arestas}
    # o vão (IFCOPENINGELEMENT) não é peça: as linhas V dele saem com a peça da parede
    esperadas = {m["id"] for m in medidas.values() if not m["vao"]}
    if pecas != esperadas:
        raise Falha(f"peças no 3D {sorted(pecas)} (esperadas {sorted(esperadas)})")
    v_da_parede = {a["peca"] for a in arestas if a["camada"] == CAMADA_V_A50}
    if v_da_parede != {medidas["parede"]["id"]}:
        raise Falha(f"as linhas V vieram de {sorted(v_da_parede)} (esperada só a parede {medidas['parede']['id']})")
    msg2 = roda_comando_sem_janela(base, COMANDO_CONCRETO3D)
    arestas2 = arestas_concreto(base)
    if len(arestas2) != s_esp + v_esp:
        raise Falha(f"o segundo TRS_CONCRETO3D deixou {len(arestas2)} linhas (esperadas {s_esp + v_esp}); {msg2}")
    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    depois_undo = arestas_concreto(base)
    if contagem_camadas(depois_undo) != (s_esp, v_esp):
        raise Falha(f"um undo deu {contagem_camadas(depois_undo)} (esperado {(s_esp, v_esp)})")
    return (f"IFC de 4 peças e 1 vão em UTM: TRS_CONCRETO3D desenhou S = {s} e V = {v} (conta das medidas); rodar de "
            f"novo: {len(arestas2)} linhas, sem duplicar ({msg2[:60]}…); undo volta a {s} e {v}")


def contagem_camadas(arestas: list[dict]) -> tuple[int, int]:
    return (sum(1 for a in arestas if a["camada"] == CAMADA_S_A50),
            sum(1 for a in arestas if a["camada"] == CAMADA_V_A50))


def espera_barras(base: Base, quantas: int, rotulo: str) -> None:
    fim = time.monotonic() + PRAZO_JANELA
    while len(conjunto_no_desenho(base)) != quantas:
        if time.monotonic() >= fim:
            raise Falha(f"{rotulo}: {len(conjunto_no_desenho(base))} barras (esperadas {quantas})")
        time.sleep(0.25)


def troca_receita_a51(base: Base, aresta: dict, titulo: str, receita: str, titulo_novo: str) -> tuple[str, list[str]]:
    """Clica, confere o título, troca «Receita» e confirma: tem de abrir ``titulo_novo`` com a receita escolhida, sem
    gravar nada; confirma a segunda janela. Devolve a mensagem final e o history de antes."""
    n = len(conjunto_no_desenho(base))
    antes = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    time.sleep(0.5)
    entrada_comando(base, f"clique ({titulo})", kind="entity", handle=aresta["handle"], point=aresta["ponto"])
    if not espera_titulo(base, titulo, PRAZO_JANELA):
        raise Falha(f"a janela «{titulo}» não abriu; título: {titulo_da_janela(base)!r}")
    acao(base, f"receita={receita}")
    acao(base, "submit")
    if not espera_titulo(base, titulo_novo, PRAZO_JANELA):
        raise Falha(f"trocar a receita para «{receita}» não abriu «{titulo_novo}»; título: {titulo_da_janela(base)!r}")
    confere_campo_na_janela(base, "receita", receita, "A51 receita da janela nova")
    if len(conjunto_no_desenho(base)) != n or any(t in m for m in novas(antes, historico(base)) for t in TRECHOS_ARMAR):
        raise Falha("trocar a receita gravou antes de confirmar a janela nova")
    acao(base, "submit")
    final = espera_texto(base, antes, TRECHOS_ARMAR, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    return final, antes


def a51(base: Base, tmp: Path, ctx: dict) -> str:
    """A51 (Parte 6D2b, ``TRS_ARMAR`` numa aresta): pilar pelo clique (título, barras dentro da caixa encolhida); na
    viga, trocar «Receita» para parede e confirmar abre a janela da parede sem gravar, e só ela grava; rearmar voltando
    a viga troca a armação inteira; cada undo volta uma gravação."""
    novo(base)
    ifc = tmp / "a51-pecas.ifc"
    texto, medidas = ifc_a50(100)
    ifc.write_text(texto, encoding="utf-8")
    importa_ifc(base, ifc)
    roda_comando_sem_janela(base, COMANDO_CONCRETO3D)
    arestas = arestas_concreto(base)
    n_pilar = arma_pilar_a50(base, arestas, medidas)
    viga = aresta_de(arestas, medidas["viga"]["id"])
    caixa_viga = encolhida(medidas["viga"]["caixa"], COBRIMENTO_A50_M)

    def barras_da_viga(rotulo: str) -> list[dict]:
        barras = [b for b in conjunto_no_desenho(base) if vertices_de(b)[0][1] > ORIGEM_A50[1] + 1.0]
        fora = dentro_de_todas(pontos_das_barras(barras), caixa_viga, TOL_A50_M)
        if not barras or fora:
            raise Falha(f"{rotulo}: {len(barras)} barras, {len(fora)} vértice(s) fora da caixa encolhida da viga")
        return barras

    final, _ = troca_receita_a51(base, viga, "TRSul: armar viga «Viga V1»", "Parede", "TRSul: armar parede «Viga V1»")
    exige_texto(final, "parede «Viga V1» armada:", "A51 viga como parede")
    n_parede = len(barras_da_viga("viga como parede"))
    final, antes = troca_receita_a51(base, viga, "TRSul: rearmar parede «Viga V1»", "Viga",
                                      "TRSul: armar viga «Viga V1»")
    exige_texto(final, "viga «Viga V1» armada:", "A51 de volta a viga")
    espera_texto(base, antes, (f"saiu a armação antiga de parede «Viga V1»: {n_parede} barra(s)",), PRAZO_PADRAO)
    n_viga = len(barras_da_viga("viga"))
    espera_barras(base, n_pilar + n_viga, "a armação de parede ficou")
    for esperadas, rotulo in ((n_pilar + n_parede, "1º undo"), (n_pilar, "2º undo")):
        base.pede("undo", {"op": "undo"})
        espera_barras(base, esperadas, rotulo)
    return (f"pilar «Pilar P1» com {n_pilar} barras dentro da caixa de 3 cm; viga: receita trocada para parede abriu a "
            f"janela dela sem gravar, e gravou {n_parede} barras; de volta a viga, {n_viga} barras e a parede saiu; dois "
            f"undos voltam uma gravação cada")


def a52(base: Base, tmp: Path, ctx: dict) -> str:
    """A52 (Parte 6D2b): parede com janela. A armação é placa: nenhuma barra cruza o vão (segmentos amostrados), há
    barras dos dois lados e, só com a face −Y desligada, todas ficam do lado +Y (o lado da face ligada). TRS_ARMARAPAGAR
    pela aresta da parede tira só ela e deixa as arestas e a armação do pilar."""
    novo(base)
    ifc = tmp / "a52-pecas.ifc"
    texto, medidas = ifc_a50(100)
    ifc.write_text(texto, encoding="utf-8")
    importa_ifc(base, ifc)
    roda_comando_sem_janela(base, COMANDO_CONCRETO3D)
    arestas = arestas_concreto(base)
    n_pilar = arma_pilar_a50(base, arestas, medidas)
    total_arestas = len(arestas)
    parede = medidas["parede"]
    o_y = ORIGEM_A50[1]
    a_par = aresta_de(arestas, parede["id"])
    final, _ = arma_clique(base, a_par["handle"], a_par["ponto"], "«Parede W1»")
    exige_texto(final, "armad", "A52 parede")
    antes_parede = conjunto_no_desenho(base)
    barras_par = [b for b in antes_parede if all(dentro_da_caixa(p, parede["caixa"], 0.0) for p in vertices_de(b))]
    if not barras_par:
        raise Falha("a parede não desenhou barra dentro da caixa dela")
    janela = medidas["janela"]["caixa"]
    cruzam = [p for p in amostras_das_barras(barras_par) if caixa_em_vao(p, janela)]
    if cruzam:
        raise Falha(f"{len(cruzam)} ponto(s) da barra dentro do vão, p. ex. {cruzam[0]}")
    meio = o_y + 6.1
    lados = {"−Y": sum(1 for p in pontos_das_barras(barras_par) if p[1] < meio),
             "+Y": sum(1 for p in pontos_das_barras(barras_par) if p[1] > meio)}
    if not (lados["−Y"] and lados["+Y"]):
        raise Falha(f"barras só de um lado da parede: {lados}")
    # Só a face +Y: a face −Y (campo «inf», «Lado −Y») desligada. Com as faces trocadas, as barras iriam para −Y.
    a_par_de_novo = aresta_de(arestas, parede["id"])
    final2, _ = arma_clique(base, a_par_de_novo["handle"], a_par_de_novo["ponto"], "«Parede W1»",
                            campos=("inf=Não",))
    exige_texto(final2, "rearmad", "A52 só +Y")
    so_mais = [b for b in conjunto_no_desenho(base) if all(dentro_da_caixa(p, parede["caixa"], 0.0)
                                                              for p in vertices_de(b))]
    if not so_mais:
        raise Falha("a parede sem a face −Y não desenhou barra")
    do_lado_negativo = [p for p in pontos_das_barras(so_mais) if p[1] < meio]
    if do_lado_negativo:
        raise Falha(f"com a face −Y desligada, {len(do_lado_negativo)} vértice(s) ficaram do lado −Y")
    # TRS_ARMARAPAGAR pela aresta da parede: tira a armação dela, deixa o pilar e as arestas.
    seleciona(base, [a_par_de_novo["handle"]])
    antes_msg = historico(base)
    abre_comando(base, COMANDO_ARMAR_APAGAR)
    msg = espera_texto(base, antes_msg, ("armação(ões) apagada(s)", "nada mudou", "não tem"), PRAZO_PADRAO)
    limpa_selecao(base)
    fecha_janela_se_aberta(base)
    exige_texto(msg, "1 armação(ões) apagada(s)", "A52 apagar")
    if len(conjunto_no_desenho(base)) != n_pilar:
        raise Falha(f"o apagar pela parede deixou {len(conjunto_no_desenho(base))} barras (esperadas {n_pilar}: as do pilar)")
    if len(arestas_concreto(base)) != total_arestas:
        raise Falha("o apagar mexeu nas arestas do concreto")
    return (f"placa da parede com a janela: {len(barras_par)} barras, nenhuma cruza o vão (amostragem de 5 cm); "
            f"barras dos dois lados {lados}; com a face −Y desligada, todas do lado +Y; TRS_ARMARAPAGAR pela aresta "
            f"tira só a parede ({n_pilar} barras do pilar ficam e as {total_arestas} arestas também)")


def a53(base: Base, tmp: Path, ctx: dict) -> str:
    """A53 (Parte 6D2b): salvar e reabrir; rearmar pela barra (o estribo guardado aparece, e a troca vale); importar o
    MESMO IFC renumerado: a aresta antiga dá o erro de desenho desatualizado; TRS_CONCRETO3D de novo; a aresta nova
    avisa o outro número, confirmar não dobra as barras e grava o número novo; o pilar que mudou E foi renumerado rearma
    sem dobrar; exportar: o grupo tem o nome do Revit."""
    novo(base)
    ifc = tmp / "a53-pecas.ifc"
    texto, medidas = ifc_a50(100)
    ifc.write_text(texto, encoding="utf-8")
    importa_ifc(base, ifc)
    roda_comando_sem_janela(base, COMANDO_CONCRETO3D)
    arestas = arestas_concreto(base)
    a_pilar_antiga = aresta_de(arestas, medidas["pilar"]["id"])
    arma_clique(base, a_pilar_antiga["handle"], a_pilar_antiga["ponto"], "«Pilar P1»", campos=("estribo_esp=12",))
    n_antes = len(conjunto_no_desenho(base))
    dwg = tmp / "a53-pecas.dwg"
    salva(base, dwg)
    abre(base, copia_para_reabrir(dwg))
    time.sleep(1.0)
    if len(conjunto_no_desenho(base)) != n_antes:
        raise Falha("reaberto sem as barras do pilar")
    barra = conjunto_no_desenho(base)[0]
    ponto = vertices_de(barra)[0]
    final, _ = arma_clique(
        base, barra["handle"], ponto, "«Pilar P1»", campos=("cobrimento=5",),
        inspeciona=lambda: confere_campo_na_janela(base, "estribo_esp", "12", "A53 estribo guardado"))
    exige_texto(final, "rearmad", "A53 rearmar pela barra")
    barras_troca = conjunto_no_desenho(base)
    fora = dentro_de_todas(pontos_das_barras(barras_troca), encolhida(medidas["pilar"]["caixa"], 0.05), TOL_A50_M)
    if fora:
        raise Falha(f"com cobrimento 5 cm, {len(fora)} vértice(s) fora da caixa encolhida")
    # Reimportar o mesmo IFC com outros números STEP (o Revit renumera). A aresta antiga já não confere.
    texto2, medidas2 = ifc_a50(600)
    ifc2 = tmp / "a53-renumerado.ifc"
    ifc2.write_text(texto2, encoding="utf-8")
    importa_ifc(base, ifc2)
    abre_comando(base, COMANDO_ARMAR)
    time.sleep(0.5)
    erro = entrada_recusada(base, "clique na aresta antiga", "não confere",
                            kind="entity", handle=a_pilar_antiga["handle"], point=a_pilar_antiga["ponto"])
    limpa_comando(base)
    exige_texto(erro, "não confere", "A53 aresta antiga")
    roda_comando_sem_janela(base, COMANDO_CONCRETO3D)
    nova = aresta_de(arestas_concreto(base), medidas2["pilar"]["id"])
    antes_clique = historico(base)
    abre_comando(base, COMANDO_ARMAR)
    time.sleep(0.5)
    entrada_comando(base, "clique na aresta nova", kind="entity", handle=nova["handle"], point=nova["ponto"])
    if not espera_titulo_contendo(base, "«Pilar P1»", PRAZO_JANELA):
        raise Falha(f"a janela do pilar renumerado não abriu; título: {titulo_da_janela(base)!r}")
    aviso = [m for m in novas(antes_clique, historico(base)) if "outro número do IFC" in m]
    if not aviso:
        raise Falha("sem o aviso de outro número do IFC")
    acao(base, "submit")
    espera_texto(base, antes_clique, TRECHOS_ARMAR, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    n_depois = len(conjunto_no_desenho(base))
    if n_depois != len(barras_troca):
        raise Falha(f"o total de barras mudou de {len(barras_troca)} para {n_depois} ao trocar o número do IFC")
    # A linha gravada leva o número novo: na janela seguinte, o aviso não volta.
    linhas = []
    arma_clique(base, nova["handle"], nova["ponto"], "«Pilar P1»",
                inspeciona=lambda: linhas.extend(novas(antes_clique, historico(base))))
    if sum("outro número do IFC" in m for m in linhas) != 1:
        raise Falha("depois de confirmar, a janela ainda diz que a armação tem outro número do IFC")
    # O caso comum no Revit: o pilar mudou (30 → 40 cm) e os números de todas as peças andaram. O aço não dobra.
    texto3, medidas3 = ifc_a50(900, pilar_x=0.4)
    ifc3 = tmp / "a53-pilar-maior.ifc"
    ifc3.write_text(texto3, encoding="utf-8")
    importa_ifc(base, ifc3)
    roda_comando_sem_janela(base, COMANDO_CONCRETO3D)
    maior = aresta_de(arestas_concreto(base), medidas3["pilar"]["id"])
    final, linhas = arma_clique(base, maior["handle"], maior["ponto"], "rearmar pilar «Pilar P1»")
    exige_texto(final, "rearmad", "A53 pilar que mudou")
    if not any("a peça mudou desde a armação" in m for m in linhas):
        raise Falha("sem o aviso de que a peça mudou")
    barras_maior = conjunto_no_desenho(base)
    fora = dentro_de_todas(pontos_das_barras(barras_maior), encolhida(medidas3["pilar"]["caixa"], 0.05), TOL_A50_M)
    largura = max(p[0] for p in pontos_das_barras(barras_maior)) - ORIGEM_A50[0]
    if fora or largura < 0.33 or len(barras_maior) != n_depois:
        raise Falha(f"pilar de 40 cm: {len(barras_maior)} barras (esperadas {n_depois}), {len(fora)} vértice(s) fora, "
                    f"barras até {largura:.3f} m")
    saida = tmp / "a53-saida.ifc"
    texto_ifc, _, _ = exporta_ifc_msg(base, saida)
    if not re.search(r"IFCELEMENTASSEMBLY\([^\n]*'Pilar P1'", texto_ifc):
        raise Falha("a exportação não tem o grupo com o nome do Revit («Pilar P1»)")
    return (f"salvo e reaberto: estribo 12 guardado aparece na janela; rearmar pela barra com cobrimento 5 cm: "
            f"barras na caixa encolhida; IFC renumerado (#100 → #600): a aresta antiga deu «não confere»; após "
            f"TRS_CONCRETO3D, aviso de outro número, confirmar mantém {n_depois} barras e o aviso não volta; pilar "
            f"aumentado e renumerado: rearma sem dobrar; exportação com o grupo «Pilar P1»")


def base_do_vao(arestas: list[dict], peca: str, parte: str) -> tuple[list[float], list[tuple[list[float], float]]]:
    """Canto e três direções (unitária, comprimento) do vão em forma de caixa, tirados das arestas ``V`` do desenho."""
    segmentos = [a["pontas"] for a in arestas if a["peca"] == peca and a["parte"] == parte]
    canto = segmentos[0][0]
    eixos = []
    for a, b in segmentos:
        for de, ate in ((a, b), (b, a)):
            if math.dist(de, canto) < TOL_A50_M:
                comprimento = math.dist(de, ate)
                eixos.append(([(ate[k] - de[k]) / comprimento for k in range(3)], comprimento))
    if len(segmentos) != 12 or len(eixos) != 3:
        raise Falha(f"o vão não é uma caixa ({len(segmentos)} arestas, {len(eixos)} no canto)")
    return canto, eixos


def pontos_no_vao(barras: list[dict], vao: tuple[list[float], list[tuple[list[float], float]]]) -> int:
    """Quantos pontos das barras (a cada 5 cm) caem dentro do vão."""
    canto, eixos = vao
    return sum(
        all(TOL_A50_M < sum((p[k] - canto[k]) * d[k] for k in range(3)) < comprimento - TOL_A50_M
            for d, comprimento in eixos)
        for p in amostras_das_barras(barras))


def a54(base: Base, tmp: Path, ctx: dict) -> str:
    """A54 (só com TR_GABARITO_SFQ_IFC; dado do cliente, nada dele na saída): importar, TRS_CONCRETO3D em menos de 20 s
    e 2 200 arestas; armar uma laje, uma placa com vão e uma parede (cada uma pela primeira que a janela classificar);
    seleção de tudo e TRS_ARMARAPAGAR em menos de 20 s, sem barra depois. O tempo de cada passo sai na evidência."""
    caminho = os.environ.get(VAR_SFQ)
    if not caminho:
        raise Pulado(f"sem {VAR_SFQ} (arquivo do cliente)")
    sfq_path = Path(caminho)
    if not sfq_path.is_file():
        raise Pulado("o arquivo de TR_GABARITO_SFQ_IFC não existe nesta máquina")
    novo(base)
    _, t_imp = importa_ifc(base, sfq_path)
    if t_imp >= LIMITE_CONCRETO_A54_S:
        raise Falha(f"importar levou {t_imp:.1f} s (limite {LIMITE_CONCRETO_A54_S:g} s)")
    antes = historico(base)
    inicio = time.monotonic()
    roda_comando_sem_janela(base, COMANDO_CONCRETO3D)
    t_c3d = time.monotonic() - inicio
    arestas = arestas_concreto(base)
    if len(arestas) != ARESTAS_SFQ_A54:
        raise Falha(f"{len(arestas)} arestas no 3D (esperadas {ARESTAS_SFQ_A54})")
    if t_c3d >= LIMITE_CONCRETO_A54_S:
        raise Falha(f"TRS_CONCRETO3D levou {t_c3d:.1f} s (limite {LIMITE_CONCRETO_A54_S:g} s)")
    pecas = sorted({a["peca"] for a in arestas if a["peca"]})
    candidatas: dict[str, list[tuple[str, str]]] = {"laje": [], "placa_vao": [], "parede": []}
    recusadas: list[str] = []
    sem_barra: list[str] = []
    com_vao = {a["peca"] for a in arestas if a["parte"].startswith("V")}  # arestas V = a peça tem vão no 3D
    for peca in pecas:
        a = aresta_de(arestas, peca)
        abre_comando(base, COMANDO_ARMAR)
        time.sleep(0.3)
        try:
            entrada_comando(base, f"clique em {peca}", kind="entity", handle=a["handle"], point=a["ponto"])
        except Falha as erro:
            if "não é prisma reto" not in str(erro):
                raise
            recusadas.append(peca)  # recusa do próprio produto: a peça não é prisma reto
            limpa_comando(base)
            continue
        if not espera_titulo_contendo(base, "armar ", PRAZO_JANELA):
            limpa_comando(base)
            continue
        titulo = titulo_da_janela(base) or ""
        limpa_comando(base)
        if peca in com_vao:  # parede ou placa com vão (o produto a chama de parede ou placa, pela forma)
            candidatas["placa_vao"].append((peca, titulo))
        elif "laje" in titulo:
            candidatas["laje"].append((peca, titulo))
        elif "parede" in titulo:
            candidatas["parede"].append((peca, titulo))
    faltam = sorted(k for k, v in candidatas.items() if not v)
    if faltam:
        raise Pulado(f"o IFC do cliente não tem {faltam} entre as peças ({len(recusadas)} recusada(s) por não serem prisma)")
    tempos = []
    vaos_conferidos = 0
    for chave in ("laje", "placa_vao", "parede"):
        for peca, titulo_esp in candidatas[chave]:
            a = aresta_de(arestas, peca)
            ja = {str(b.get("handle")) for b in conjunto_no_desenho(base)}
            inicio = time.monotonic()
            try:
                final, _ = arma_clique(base, a["handle"], a["ponto"], "«" + titulo_esp.split("«")[-1])
            except Falha as erro:
                motivo = str(erro)
                if "peça pequena demais" not in motivo:
                    raise  # inclusive a peça aceita na varredura e recusada agora: seria defeito do produto
                sem_barra.append(peca)  # bloco em que nenhuma barra cabe: próxima candidata
                fecha_janela_se_aberta(base)
                limpa_comando(base)
                continue
            tempos.append((chave, time.monotonic() - inicio))
            exige_texto(final, "armad", f"A54 {chave}")
            if chave == "placa_vao":
                novas_barras = [b for b in conjunto_no_desenho(base) if str(b.get("handle")) not in ja]
                partes = sorted({x["parte"] for x in arestas if x["peca"] == peca and x["parte"].startswith("V")})
                for parte in partes:
                    dentro = pontos_no_vao(novas_barras, base_do_vao(arestas, peca, parte))
                    if dentro:
                        raise Falha(f"{dentro} ponto(s) de barra dentro do vão da peça")
                vaos_conferidos = len(partes)
            break
        else:
            raise Falha(f"nenhuma peça da classe {chave} foi aceita pelo TRS_ARMAR ({len(candidatas[chave])} tentativa(s))")
    barras_antes = len(conjunto_no_desenho(base))
    seleciona(base, todos_os_handles(base))
    inicio = time.monotonic()
    antes_ap = historico(base)
    abre_comando(base, COMANDO_ARMAR_APAGAR)
    msg = espera_texto(base, antes_ap, ("armação(ões) apagada(s)", "nada mudou"), PRAZO_COMANDO)
    t_ap = time.monotonic() - inicio
    limpa_selecao(base)
    fecha_janela_se_aberta(base)
    if t_ap >= LIMITE_CONCRETO_A54_S:
        raise Falha(f"apagar com a seleção de tudo levou {t_ap:.1f} s (limite {LIMITE_CONCRETO_A54_S:g} s)")
    if conjunto_no_desenho(base):
        raise Falha(f"ainda há {len(conjunto_no_desenho(base))} barras depois de apagar tudo")
    if len(arestas_concreto(base)) != ARESTAS_SFQ_A54:
        raise Falha("o apagar mexeu nas arestas do concreto")
    passos = ", ".join(f"{k} {t:.1f} s" for k, t in tempos)
    return (f"IFC do cliente: importar {t_imp:.1f} s; TRS_CONCRETO3D {t_c3d:.1f} s e {ARESTAS_SFQ_A54} arestas; armar "
            f"({passos}); {len(recusadas)} recusa(s) por não ser prisma reto e {len(sem_barra)} bloco(s) "
            f"pequeno(s) demais antes de achar as aceitas; {vaos_conferidos} vão(s) sem barra dentro; {barras_antes} barras antes; "
            f"seleção de tudo + TRS_ARMARAPAGAR {t_ap:.1f} s ({msg[:60]}…), 0 barras depois")


# Prancha de armação (Parte 7C2, ``TRS_ARMADURAPRANCHA``): A60 a A62.
COMANDO_PRANCHA = "TRS_ARMADURAPRANCHA"
COMANDO_PRANCHA_REFAZER = "TRS_ARMADURAPRANCHAREFAZER"
COMANDO_PRANCHA_APAGAR = "TRS_ARMADURAPRANCHAAPAGAR"
TITULO_PRANCHA = "TRSul: prancha de armação"
TITULO_PRANCHA_REFAZER = "TRSul: refazer prancha"
TITULO_PRANCHA_APAGAR = "TRSul: apagar prancha"
CLASSE_JANELA_PRANCHA = "ARMADURA_PRANCHA_JANELA"
LIMITE_PRANCHA_S = 30.0  # A62: cada prancha do SFQ tem de ficar abaixo disso
MOVER_VIEWPORT_A61 = [12.0, -7.0]  # mm no papel
COPIA_LAYOUT_A61 = "COPIA-P1-01"  # cópia da folha (-LAYOUT COPY), fora da família TRS-ARM-P1-
GUARDAR_PRANCHAS: Path | None = None  # pasta de --guardar-pranchas: cada .dwg e .pdf é copiado


def guarda_prancha(tag: str, *arquivos: Path) -> None:
    """Copia os arquivos para ``GUARDAR_PRANCHAS`` com o caso na frente do nome (sem fazer nada se a opção não foi dada)."""
    if GUARDAR_PRANCHAS is None:
        return
    GUARDAR_PRANCHAS.mkdir(parents=True, exist_ok=True)
    for arquivo in arquivos:
        if arquivo.is_file():
            shutil.copyfile(arquivo, GUARDAR_PRANCHAS / f"{tag}-{arquivo.name}")


def layouts(base: Base) -> list[str]:
    """Nomes de todos os layouts (consulta ``layouts`` da automação)."""
    resposta = base.pede("layouts", {"protocol": 1, "op": "layouts"}) or {}
    lista = procura_chave(resposta, "layouts")
    if not isinstance(lista, list):
        raise Falha(f"a consulta de layouts não trouxe a lista: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [str(item.get("name", "")) for item in lista if isinstance(item, dict)]


def layouts_trs(base: Base, prefixo: str) -> list[str]:
    return [nome for nome in layouts(base) if nome.startswith(prefixo)]


def cores_arm_corte(base: Base) -> dict[str, object]:
    """Cor (índice ACI, ou ``rgb``) de cada camada ``ARM_CORTE*``."""
    resposta = base.pede("layers", {"op": "layers"}) or {}
    cores: dict[str, object] = {}
    for camada in resposta.get("layers", []):
        nome = str(camada.get("name", ""))
        if nome.upper().startswith("ARM_CORTE"):
            cores[nome] = camada.get("color", camada.get("rgb"))
    return cores


def cores_de_todas_as_camadas(base: Base) -> dict[str, object]:
    """Cor (índice ACI, ou ``rgb``) de TODAS as camadas do desenho (A60: nenhuma pode mudar)."""
    resposta = base.pede("layers", {"op": "layers"}) or {}
    cores: dict[str, object] = {}
    for camada in resposta.get("layers", []):
        cores[str(camada.get("name", ""))] = camada.get("color", camada.get("rgb"))
    return cores


def pinta_camada(base: Base, nome: str, cor: int) -> None:
    """``LAYER COLOR`` pela linha de comando, como o usuário faria (a camada tem de trocar de cor)."""
    cmd = f"LAYER COLOR {cor} {nome}"
    base.pede(cmd, {"op": "run", "cmd": cmd})
    time.sleep(0.5)


def aba_ativa(base: Base) -> str:
    """Nome da aba ativa do desenho (``Model`` ou a folha), pelo ``state`` (campo ``layout``)."""
    estado = base.pede("state (aba ativa)", {"op": "state"}, envelope=True) or {}
    aba = procura_chave(estado, "layout")
    if not isinstance(aba, str):
        raise Falha(f"o state não diz a aba ativa: {json.dumps(estado, ensure_ascii=False)[:200]}")
    return aba


def cortes_por_espaco(base: Base) -> dict[str, int]:
    """Quantas entidades do corte (XDATA ``ARMADURA_CORTE…``) há em cada espaço (``space`` da consulta)."""
    contagem: dict[str, int] = {}
    for e in todas_as_entidades(base):
        classe = classe_xdata(e) or ""
        if classe.startswith("ARMADURA_CORTE"):
            espaco = str(e.get("space", ""))
            contagem[espaco] = contagem.get(espaco, 0) + 1
    return contagem


def copia_layout(base: Base, de: str, para: str) -> None:
    """``-LAYOUT`` → «Copy», nome da folha de origem e nome da cópia, pelas respostas da janela de comando (como o
    usuário digitaria). Sem a cópia no fim, falha com o history do comando."""
    antes = historico(base)
    abre_comando(base, "-LAYOUT")
    time.sleep(0.5)
    for resposta in ("Copy", de, para):
        entrada_comando(base, f"-LAYOUT {resposta}", kind="token", text=resposta)
        time.sleep(0.2)
    time.sleep(0.5)
    if para not in layouts(base):
        raise Falha(f"-LAYOUT COPY não criou o layout {para}: {layouts(base)}; history: {novas(antes, historico(base))}")


def todas_as_entidades(base: Base) -> list[dict]:
    """Entidades de todos os tipos, com ``space`` (o layout onde estão) e XDATA."""
    resposta = base.pede("query de todas as entidades", {"op": "query", "detail": "full", "limit": 100000}) or {}
    lista = procura_chave(resposta, "entities")
    if not isinstance(lista, list):
        raise Falha(f"a consulta de entidades não trouxe a lista: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [e for e in lista if isinstance(e, dict)]


def mapa_de_entidades(base: Base) -> dict[str, str]:
    """Handle → dono (``owner``, o bloco do layout) de todas as entidades do desenho."""
    return {handle_de(e): str(e.get("owner", "")) for e in todas_as_entidades(base)}


def viewports_da_prancha(base: Base) -> list[dict]:
    return [e for e in entidades_do_tipo(base, "Viewport") if classe_xdata(e) == CLASSE_JANELA_PRANCHA]


def centro_do_viewport(entidade: dict) -> tuple[float, float] | None:
    centro = procura_chave(entidade, "center")
    if isinstance(centro, dict) and "x" in centro and "y" in centro:
        return _numero(centro.get("x")), _numero(centro.get("y"))
    return coords_xy(entidade)


def handle_de(entidade: dict) -> str:
    return str(entidade.get("handle", ""))


def abre_prancha(base: Base, nome: str, alterna: list[str], *, pdf: bool, formato: str = "A1"
                 ) -> tuple[list[str], float]:
    """``TRS_ARMADURAPRANCHA`` pela janela. A janela já marca os cortes que nenhuma prancha leva; ``alterna`` são os
    cortes cuja marca muda (cada ``cortes=`` alterna um item da lista). Devolve as linhas novas do history e o tempo
    do submit até a mensagem de fim (erro com «✕» é falha)."""
    antes = historico(base)
    abre_comando(base, COMANDO_PRANCHA)
    if not espera_titulo(base, TITULO_PRANCHA, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_PRANCHA}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"nome={nome}")
    acao(base, f"formato={formato}")
    for corte in alterna:
        acao(base, f"cortes={corte}")
    acao(base, f"pdf={1 if pdf else 0}")
    inicio = time.monotonic()
    acao(base, "submit")
    espera_texto(base, antes, ("desenhada", "✕"), PRAZO_COMANDO)
    decorrido = time.monotonic() - inicio
    linhas = novas(antes, historico(base))
    fecha_janela_se_aberta(base)
    if any("✕" in t for t in linhas):
        raise Falha(f"TRS_ARMADURAPRANCHA recusou: {[t for t in linhas if '✕' in t][:2]}")
    return linhas, decorrido


def refaz_pranchas(base: Base, escolha: str) -> tuple[list[str], float]:
    """``TRS_ARMADURAPRANCHAREFAZER`` com «Todas» ou o nome de uma prancha (janela de escolha, sem editar)."""
    antes = historico(base)
    abre_comando(base, COMANDO_PRANCHA_REFAZER)
    if not espera_titulo(base, TITULO_PRANCHA_REFAZER, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_PRANCHA_REFAZER}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"prancha={escolha}")
    acao(base, "refazer_cortes=1")
    acao(base, "pdf=0")
    inicio = time.monotonic()
    acao(base, "submit")
    espera_texto(base, antes, ("refeita", "✕"), PRAZO_COMANDO)
    decorrido = time.monotonic() - inicio
    linhas = novas(antes, historico(base))
    fecha_janela_se_aberta(base)
    if any("✕" in t for t in linhas):
        raise Falha(f"TRS_ARMADURAPRANCHAREFAZER recusou: {[t for t in linhas if '✕' in t][:2]}")
    return linhas, decorrido


def apaga_prancha(base: Base, nome: str) -> list[str]:
    antes = historico(base)
    abre_comando(base, COMANDO_PRANCHA_APAGAR)
    if not espera_titulo(base, TITULO_PRANCHA_APAGAR, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_PRANCHA_APAGAR}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"prancha={nome}")
    acao(base, "submit")
    espera_texto(base, antes, ("apagada", "✕"), PRAZO_COMANDO)
    linhas = novas(antes, historico(base))
    fecha_janela_se_aberta(base)
    if any("✕" in t for t in linhas):
        raise Falha(f"TRS_ARMADURAPRANCHAAPAGAR recusou: {[t for t in linhas if '✕' in t][:2]}")
    return linhas


def sinteticos_com_dois_cortes(base: Base, pasta: Path) -> None:
    """Sintético importado e dois cortes verticais, «C1» e «C2» (o segundo deslocado em x)."""
    novo(base)
    pasta.mkdir()
    ifc = pasta / "eixos.ifc"
    shutil.copyfile(EIXOS_IFC, ifc)
    importa_ifc(base, ifc)
    for nome, insercao in (("C1", INSERCAO_SINTETICO), ("C2", [40.0, 0.0, 0.0])):
        final, _, _ = monta_corte(base, nome, A_SINTETICO, B_SINTETICO, insercao)
        if "desenhado:" not in final:
            raise Falha(f"o corte {nome} não foi desenhado: {final[:300]}")


def pdf_da_prancha(dwg: Path, nome: str) -> Path:
    """``<dwg>-<prancha>.pdf`` ao lado do .dwg (regra de ``caminho_pdf_prancha``)."""
    return dwg.with_name(f"{dwg.stem}-{nome}.pdf")


def a60(base: Base, tmp: Path, ctx: dict) -> str:
    pasta = tmp / "a60"
    sinteticos_com_dois_cortes(base, pasta)
    dwg = pasta / "obra.dwg"
    salva(base, dwg)
    cores_arm = cores_arm_corte(base)
    if not cores_arm:
        raise Falha("o corte não criou camadas ARM_CORTE*")
    # Uma ARM_CORTE* pintada de outra cor antes de criar: a prancha tem de devolver a cor dela e não tocar nas outras.
    pintada = sorted(cores_arm)[0]
    pinta_camada(base, pintada, 1)
    cores_antes = cores_de_todas_as_camadas(base)
    if cores_antes.get(pintada) == cores_arm[pintada]:
        raise Falha(f"a camada {pintada} não mudou de cor ({cores_antes.get(pintada)})")
    # B3: criar com a folha Layout1 ativa (refazer dos cortes ligado): os cortes ficam no modelo e a aba volta à folha.
    base.pede("-LAYOUT SET Layout1", {"op": "run", "cmd": "-LAYOUT SET Layout1"})
    time.sleep(0.5)
    if aba_ativa(base) != "Layout1":
        raise Falha(f"-LAYOUT SET Layout1 não ativou a folha: aba {aba_ativa(base)}")
    espacos_dos_cortes_antes = cortes_por_espaco(base)
    linhas, decorrido = abre_prancha(base, "P1", [], pdf=True)
    if not any("prancha P1 desenhada: 1 folha(s) A1, 2 corte(s)" in t for t in linhas):
        raise Falha(f"mensagem de fim diferente do esperado: {linhas[-3:]}")
    if aba_ativa(base) != "Layout1":
        raise Falha(f"criar a prancha deixou a aba em {aba_ativa(base)} (esperado Layout1)")
    espacos_dos_cortes_depois = cortes_por_espaco(base)
    if espacos_dos_cortes_depois != espacos_dos_cortes_antes:
        raise Falha(f"criar com a folha ativa mudou os espaços dos cortes: {espacos_dos_cortes_antes} -> "
                    f"{espacos_dos_cortes_depois}")
    if [k for k in espacos_dos_cortes_depois if k not in ("Model", "*Model_Space")]:
        raise Falha(f"cortes fora do modelo depois de criar com a folha ativa: {espacos_dos_cortes_depois}")
    # As peças da folha (dono explícito) caem na folha da prancha, e não na aba ativa: mesmo espaço dos viewports.
    espacos_das_pecas = {str(e.get("space", "")) for e in todas_as_entidades(base)
                         if classe_xdata(e) == "ARMADURA_PRANCHA"}
    espacos_dos_vps = {str(v.get("space", "")) for v in viewports_da_prancha(base)}
    if len(espacos_dos_vps) != 1 or espacos_das_pecas != espacos_dos_vps:
        raise Falha(f"peças da folha fora da folha dos viewports: peças {sorted(espacos_das_pecas)}, "
                    f"viewports {sorted(espacos_dos_vps)}")
    base.pede("-LAYOUT SET Model", {"op": "run", "cmd": "-LAYOUT SET Model"})
    time.sleep(0.5)
    salva(base, dwg)  # com a prancha, para o .dwg guardado
    pdf = pdf_da_prancha(dwg, "P1")
    if not pdf.is_file():
        raise Falha(f"o PDF {pdf.name} não foi gravado ao lado do desenho")
    with pdf.open("rb") as arq:
        cabecalho = arq.read(5)
    if cabecalho != b"%PDF-":
        raise Falha(f"o PDF não começa com %PDF- (começa com {cabecalho!r})")
    folhas = layouts_trs(base, "TRS-ARM-P1-")
    if folhas != ["TRS-ARM-P1-01"]:
        raise Falha(f"layouts da prancha: {folhas} (esperado TRS-ARM-P1-01)")
    vps = viewports_da_prancha(base)
    if len(vps) != 2:
        raise Falha(f"{len(vps)} viewports de corte (esperado 2, um por corte)")
    # Camadas que a prancha cria (ARM_PRANCHA_*, MARGEM…) não existiam antes: só as que existiam contam.
    cores_depois = cores_de_todas_as_camadas(base)
    diferentes = sorted(n for n in cores_antes if cores_depois.get(n) != cores_antes[n])
    if diferentes:
        raise Falha(f"cores de {len(diferentes)} camada(s) que já existiam mudaram: "
                    f"{[(n, cores_antes.get(n), cores_depois.get(n)) for n in diferentes[:5]]}")
    criadas = sorted(n for n in cores_depois if n not in cores_antes)
    guarda_prancha("a60", dwg, pdf)
    base.pede("undo", {"op": "undo"})
    time.sleep(0.5)
    if layouts_trs(base, "TRS-ARM-P1-"):
        raise Falha(f"o undo não tirou os layouts: {layouts_trs(base, 'TRS-ARM-P1-')}")
    if viewports_da_prancha(base):
        raise Falha("o undo não tirou os viewports da prancha")
    return (f"prancha P1 A1 com PDF ({pdf.name} começa com %PDF-) em {decorrido:.2f} s, criada com a folha Layout1 "
            f"ativa (cortes no modelo {espacos_dos_cortes_depois}, aba de volta à folha); layouts {folhas}; "
            f"2 viewports; cores das {len(cores_antes)} camadas que já existiam iguais (ARM_CORTE* {pintada} pintada de 1 "
            f"antes; a prancha criou {len(criadas)}); undo tira layouts e viewports")


def a61(base: Base, tmp: Path, ctx: dict) -> str:
    pasta = tmp / "a61"
    sinteticos_com_dois_cortes(base, pasta)
    dwg = pasta / "obra.dwg"
    salva(base, dwg)
    abre_prancha(base, "P1", [], pdf=False)
    vps = viewports_da_prancha(base)
    if len(vps) != 2:
        raise Falha(f"{len(vps)} viewports de corte (esperado 2)")
    alvo = vps[0]
    centro0 = centro_do_viewport(alvo)
    if centro0 is None:
        raise Falha("o viewport não tem centro legível no query")
    pede_transformacao(base, "mover viewport", [handle_de(alvo)], "move", MOVER_VIEWPORT_A61)
    time.sleep(0.5)
    movido = next((v for v in viewports_da_prancha(base) if handle_de(v) == handle_de(alvo)), None)
    centro1 = centro_do_viewport(movido) if movido is not None else None
    if centro1 is None or abs(centro1[0] - centro0[0] - 12.0) > 0.01 or abs(centro1[1] - centro0[1] + 7.0) > 0.01:
        raise Falha(f"o viewport não andou 12 e -7 mm: antes {centro0}, depois {centro1}")

    def centros() -> list[tuple[float, float]]:
        return sorted(c for c in (centro_do_viewport(v) for v in viewports_da_prancha(base)) if c is not None)

    refaz_pranchas(base, "Todas")
    ainda = centros()
    if not any(abs(c[0] - centro1[0]) < 0.01 and abs(c[1] - centro1[1]) < 0.01 for c in ainda):
        raise Falha(f"o refazer tirou o viewport do lugar novo: {ainda} (esperado {centro1})")
    if len(ainda) != 2:
        raise Falha(f"{len(ainda)} viewports depois do refazer (esperado 2)")

    salva(base, dwg)
    reaberto = copia_para_reabrir(dwg)
    abre(base, reaberto)
    depois_de_reabrir = centros()
    if len(depois_de_reabrir) != 2 or not any(
        abs(c[0] - centro1[0]) < 0.01 and abs(c[1] - centro1[1]) < 0.01 for c in depois_de_reabrir
    ):
        raise Falha(f"ao reabrir, o viewport não estava no lugar novo: {depois_de_reabrir}")
    refaz_pranchas(base, "Todas")
    de_novo = centros()
    if de_novo != depois_de_reabrir:
        raise Falha(f"o segundo refazer mudou os viewports: {depois_de_reabrir} -> {de_novo}")
    # Cópia da folha do usuário (B2): não é da família TRS-ARM-P1-NN, então o refazer e o apagar não a tocam.
    # As entidades da cópia são as que aparecem com o -LAYOUT COPY (handles novos); a conta guarda o dono de cada uma.
    antes_da_copia = mapa_de_entidades(base)
    copia_layout(base, "TRS-ARM-P1-01", COPIA_LAYOUT_A61)
    depois_da_copia = mapa_de_entidades(base)
    copia_antes = {h: dono for h, dono in depois_da_copia.items() if h not in antes_da_copia}
    if not copia_antes:
        raise Falha("a cópia da folha saiu sem entidades")

    def copia_intacta() -> bool:
        agora = mapa_de_entidades(base)
        return {h: agora.get(h) for h in copia_antes} == copia_antes

    refaz_pranchas(base, "Todas")
    if not copia_intacta():
        raise Falha("o refazer mexeu nas entidades da cópia da folha")
    # B3: com uma folha ativa, o refazer põe os cortes no Model e volta à folha; os viewports ficam na folha de antes
    # (o refazer recria os viewports, com handles novos: compara-se o espaço deles, que tem de ser o mesmo de antes).
    def espacos_da_prancha() -> list[str]:
        return sorted(str(v.get("space", "")) for v in viewports_da_prancha(base) if handle_de(v) not in copia_antes)

    cortes_antes_da_folha = cortes_por_espaco(base)
    espacos_antes_da_folha = espacos_da_prancha()
    aba_de_antes = aba_ativa(base)
    base.pede("-LAYOUT SET TRS-ARM-P1-01", {"op": "run", "cmd": "-LAYOUT SET TRS-ARM-P1-01"})
    time.sleep(0.5)
    if aba_ativa(base) != "TRS-ARM-P1-01":
        raise Falha(f"-LAYOUT SET não ativou a folha: aba {aba_ativa(base)}")
    refaz_pranchas(base, "Todas")
    if aba_ativa(base) != "TRS-ARM-P1-01":
        raise Falha(f"o refazer com a folha ativa deixou a aba em {aba_ativa(base)} (esperado TRS-ARM-P1-01)")
    cortes_depois_da_folha = cortes_por_espaco(base)
    if cortes_depois_da_folha != cortes_antes_da_folha:
        raise Falha(f"o refazer com a folha ativa mudou os espaços dos cortes: {cortes_antes_da_folha} -> "
                    f"{cortes_depois_da_folha}")
    fora_do_modelo = {k: v for k, v in cortes_depois_da_folha.items() if k not in ("Model", "*Model_Space")}
    if fora_do_modelo:
        raise Falha(f"entidades de corte fora do modelo depois do refazer: {fora_do_modelo}")
    espacos_depois_da_folha = espacos_da_prancha()
    if len(espacos_antes_da_folha) != 2 or len(set(espacos_antes_da_folha)) != 1:
        raise Falha(f"a prancha deveria ter 2 viewports numa só folha antes do refazer: {espacos_antes_da_folha}")
    if espacos_depois_da_folha != espacos_antes_da_folha:
        raise Falha(f"viewports mudaram de folha no refazer com a folha ativa: {espacos_antes_da_folha} -> "
                    f"{espacos_depois_da_folha}")
    base.pede("-LAYOUT SET Model", {"op": "run", "cmd": "-LAYOUT SET Model"})
    time.sleep(0.5)
    if aba_ativa(base) not in ("Model", "*Model_Space"):
        raise Falha(f"-LAYOUT SET Model não voltou ao modelo: aba {aba_ativa(base)}")
    cortes_antes = len(textos_do_corte(base))
    if cortes_antes == 0:
        raise Falha("o corte sumiu do desenho antes de apagar a prancha")
    apaga_prancha(base, "P1")
    if layouts_trs(base, "TRS-ARM-P1-"):
        raise Falha(f"apagar não tirou os layouts: {layouts_trs(base, 'TRS-ARM-P1-')}")
    if [v for v in viewports_da_prancha(base) if handle_de(v) not in copia_antes]:
        raise Falha("apagar não tirou os viewports da prancha")
    if COPIA_LAYOUT_A61 not in layouts(base):
        raise Falha("apagar tirou a cópia da folha")
    if not copia_intacta():
        raise Falha("apagar mexeu nas entidades da cópia da folha")
    cortes_depois = len(textos_do_corte(base))
    if cortes_depois != cortes_antes:
        raise Falha(f"apagar mudou os textos dos cortes: {cortes_antes} -> {cortes_depois}")
    return (f"com a folha TRS-ARM-P1-01 ativa (a aba era {aba_de_antes}), refazer «Todas» deixou os cortes no modelo "
            f"({cortes_antes_da_folha}), os viewports na folha e a aba na TRS-ARM-P1-01; "
            f"viewport andou 12 e -7 mm e ficou em {centro1[0]:.2f}; refazer «Todas» manteve; reabrir mantém "
            f"({len(depois_de_reabrir)} viewports); refazer de novo igual; cópia da folha ({len(copia_antes)} "
            f"entidades) intacta no refazer e no apagar; apagar tirou layouts e viewports e deixou "
            f"{cortes_depois} textos de corte")


def a62(base: Base, tmp: Path, ctx: dict) -> str:
    caminho_sfq = os.environ.get(VAR_SFQ)
    if not caminho_sfq:
        raise Pulado(f"{VAR_SFQ} não definida")
    sfq = Path(caminho_sfq)
    if not sfq.is_file():
        raise Falha("o arquivo indicado por TR_GABARITO_SFQ_IFC não existe")
    novo(base)
    importa_ifc(base, sfq)
    desenha_3d(base, "*")  # só para conhecer a extensão do modelo (vértices das Polyline3D)
    xs: list[float] = []
    ys: list[float] = []
    for e in entidades_3d(base):
        for vertices in acha_listas(e, "vertices"):
            for v in vertices:
                pos = v.get("position", {}) if isinstance(v, dict) else {}
                xs.append(_numero(pos.get("x")))
                ys.append(_numero(pos.get("y")))
    if not xs:
        raise Falha("o modelo não tem vértices para dimensionar a janela")
    a = [min(xs) - 1.0, min(ys) - 1.0, float(COTA_PLANO_SFQ)]
    b = [max(xs) + 1.0, max(ys) + 1.0, float(COTA_PLANO_SFQ)]
    pasta = tmp / "a62"
    pasta.mkdir()
    final, _, _ = monta_corte(base, "P1C", a, b, [max(xs) + 10.0, min(ys), 0.0], tipo="1", escala="50",
                              cota_planta=COTA_PLANO_SFQ)
    if "desenhado:" not in final:
        raise Falha(f"o corte do SFQ não foi desenhado: {final[:300]}")
    # Segundo corte igual, em 1:100 (cabe na A3): a P2 usa este (I5). Fica longe do P1C.
    largura = max(xs) - min(xs)
    final2, _, _ = monta_corte(base, "P2C", a, b, [max(xs) + 10.0 + largura + 20.0, min(ys), 0.0], tipo="1",
                               escala="100", cota_planta=COTA_PLANO_SFQ)
    if "desenhado:" not in final2:
        raise Falha(f"o segundo corte do SFQ (1:100) não foi desenhado: {final2[:300]}")
    dwg = pasta / "obra.dwg"
    salva(base, dwg)
    # A janela marca os dois cortes livres; a P1 leva só o de 1:50 (desmarca o P2C com um «cortes=»).
    linhas_a1, t_a1 = abre_prancha(base, "P1", ["P2C"], pdf=True, formato="A1")
    salva(base, dwg)
    pdf = pdf_da_prancha(dwg, "P1")
    if not pdf.is_file():
        raise Falha(f"o PDF {pdf.name} não foi gravado")
    linhas_a3, t_a3 = abre_prancha(base, "P2", [], pdf=False, formato="A3")
    if t_a1 >= LIMITE_PRANCHA_S or t_a3 >= LIMITE_PRANCHA_S:
        raise Falha(f"prancha acima de {LIMITE_PRANCHA_S:g} s: A1 {t_a1:.2f} s, A3 {t_a3:.2f} s")
    # Passo a mais (I5): o corte de 1:50 (P1C) numa P3 A3 tem de dar «não cabe», e os handles do corte ficam os mesmos.
    handles_antes = sorted(handles_do_corte(base, "P1C"))
    try:
        abre_prancha(base, "P3", ["P1C"], pdf=False, formato="A3")
    except Falha as erro:
        recusa = str(erro)
        if "não cabe" not in recusa:
            raise Falha(f"a P3 em A3 com o corte de 1:50 não deu «não cabe»: {recusa}") from erro
    else:
        raise Falha("a P3 em A3 com o corte de 1:50 foi aceita; o corte devia não caber")
    if sorted(handles_do_corte(base, "P1C")) != handles_antes:
        raise Falha("o corte P1C mudou de handles depois da recusa")
    if layouts_trs(base, "TRS-ARM-P3-"):
        raise Falha(f"a recusa deixou layouts da P3: {layouts_trs(base, 'TRS-ARM-P3-')}")
    guarda_prancha("a62", dwg, pdf)
    return (f"planta z = {COTA_PLANO_SFQ}: prancha P1 A1 com PDF (1:50) em {t_a1:.2f} s; P2 A3 com o corte 1:100 em "
            f"{t_a3:.2f} s (limite {LIMITE_PRANCHA_S:g} s cada); P3 A3 com 1:50 recusada «não cabe», "
            f"{len(handles_antes)} handles do corte iguais")


# Prancha de peça (Parte 7D2b, ``TRS_ARMADURAPRANCHA`` pelo clique na peça armada): A63, A64 e A66.
COMANDO_PRANCHA_PECA_TITULO = "TRSul: prancha da peça {nome}"
TRECHO_TITULO_PRANCHA_PECA = "TRSul: prancha da peça"
TITULO_ARMAR_P1 = "TRSul: armar pilar P1"
TITULO_REARMAR_P1 = "TRSul: rearmar pilar P1"
CAMPOS_PILAR_A64_P2 = ["id=P2", "x=0.5", "y=0", "z=0", "largura=0.30", "profundidade=0.40", "altura=3"]
PONTO_PILAR_A64_P2 = [0.5, 0.2, 1.5]
X_CANTO_MIN_A63_M = 2.0  # o canto livre fica a 2 m à direita do pilar (0,15 m de meia-largura)
# Pilar A28 (sem armadura extra) gera 2 papéis de corte pelo cortes_da_peca; o valor real foi medido, não copiado do briefing.
CORTES_PILAR_A63 = 2
# Tamanho (pt, paisagem) de cada folha automática, para conferir o PDF (ISO A; 1 pt = 1/72 in).
FOLHA_PT_A65 = {"A3": (1190.55, 841.89), "A2": (1683.78, 1190.55), "A1": (2383.94, 1683.78)}
MEDIABOX_A66_PT = (1683.78, 1190.55)  # 594 × 420 mm em pontos (1 pt = 25,4/72 mm)
TOL_MEDIABOX_A66_PT = 1.0


def abre_prancha_pela_peca(base: Base, handle: str, ponto: list[float], nome: str, *, formato: str,
                           pdf: bool) -> tuple[list[str], float]:
    """``TRS_ARMADURAPRANCHA`` com o clique na peça armada (sem seleção): a janela «prancha da peça» pede nome e
    formato, e o submit desenha. Devolve as linhas novas do history e o tempo até a mensagem de fim."""
    limpa_selecao(base)
    antes = historico(base)
    abre_comando(base, COMANDO_PRANCHA)
    time.sleep(0.5)
    entrada_comando(base, "clique na peça armada (prancha)", kind="entity", handle=handle, point=ponto)
    # O título leva o nome da PEÇA (P1 no BIM; «Pilar P1» no Revit), então confere só o começo; a prancha é conferida
    # pela mensagem «prancha <nome> desenhada» e pela folha.
    if not espera_titulo_contendo(base, TRECHO_TITULO_PRANCHA_PECA, PRAZO_JANELA):
        raise Falha(f"a janela da prancha da peça (prancha {nome}) não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"formato={formato}")
    acao(base, f"pdf={1 if pdf else 0}")
    inicio = time.monotonic()
    acao(base, "submit")
    espera_texto(base, antes, ("desenhada", "✕"), PRAZO_COMANDO)
    decorrido = time.monotonic() - inicio
    linhas = novas(antes, historico(base))
    fecha_janela_se_aberta(base)
    if any("✕" in t for t in linhas):
        raise Falha(f"TRS_ARMADURAPRANCHA pela peça recusou: {[t for t in linhas if '✕' in t][:2]}")
    # Peça sozinha no desenho: nenhum corte pode ter outro desenho na área (7D2c).
    intrusos = [t for t in linhas if "há outro desenho na área" in t]
    if intrusos:
        raise Falha(f"aviso de outro desenho num desenho sem nada na área do corte: {intrusos[:2]}")
    return linhas, decorrido


def textos_da_folha(base: Base, folha: str) -> list[str]:
    """Textos (valor) do papel da folha, ordenados, para comparar. A consulta não diz em qual folha está cada entidade
    (todas vêm como ``*Paper_Space0``), então a conta só vale com uma folha no desenho: quem chama tem de conferir
    isso antes (``layouts_trs``)."""
    if str(folha) == "":
        raise Falha("textos_da_folha precisa do nome da folha")
    return sorted(str(e.get("value", "")) for e in entidades_do_tipo(base, "Text")
                  if str(e.get("space", "")).startswith("*Paper"))


_RE_MEDIABOX = re.compile(rb"/MediaBox\s*\[\s*([-+]?[\d.]+)\s+([-+]?[\d.]+)\s+([-+]?[\d.]+)\s+([-+]?[\d.]+)\s*\]")
_RE_PAGINA = re.compile(rb"/Type\s*/Page(?![s\w])")
_RE_STREAM = re.compile(rb"stream\r?\n(.*?)endstream", re.DOTALL)


def _caixa_da_pagina(corpo: bytes) -> tuple[float, float, float, float] | None:
    """MediaBox do primeiro objeto de página (``/Type /Page``) do trecho; sem ele, o primeiro MediaBox do trecho."""
    pagina = _RE_PAGINA.search(corpo)
    casa = _RE_MEDIABOX.search(corpo, pagina.start(), pagina.start() + 2000) if pagina else None
    casa = casa or _RE_MEDIABOX.search(corpo)
    if casa is None:
        return None
    x0, y0, x1, y1 = (float(v) for v in casa.groups())
    return x0, y0, x1, y1


def _streams_descomprimidos(dados: bytes):
    """Cada ``stream`` do PDF descomprimido com zlib (FlateDecode); o que não descomprime, sai."""
    for casa in _RE_STREAM.finditer(dados):
        try:
            yield zlib.decompressobj().decompress(casa.group(1))
        except zlib.error:
            continue


def tamanho_da_pagina_pdf(pdf: Path) -> tuple[float, float]:
    """Largura e altura (pt) da primeira página, lidas do ``/MediaBox`` em Python (sem ferramenta externa). O PDF pode
    ter os objetos comprimidos: procura no texto cru e, se não achar, descomprime cada ``stream`` e procura de novo."""
    dados = pdf.read_bytes()
    caixa = _caixa_da_pagina(dados)
    if caixa is None:
        for trecho in _streams_descomprimidos(dados):
            caixa = _caixa_da_pagina(trecho)
            if caixa is not None:
                break
    if caixa is None:
        raise Falha(f"não achei o /MediaBox da página em {pdf.name}")
    return abs(caixa[2] - caixa[0]), abs(caixa[3] - caixa[1])


def a63(base: Base, tmp: Path, ctx: dict) -> str:
    """A63 (Parte 7D2b): pilar BIM P1 armado, prancha pelo clique na peça com tudo no padrão: formato Automático
    (dito na mensagem), PDF, um viewport por corte, cortes no Model à direita da peça; um undo tira cortes, folhas e
    registro (o clique na mesma peça volta a abrir a janela)."""
    pasta = tmp / "a63"
    pasta.mkdir(parents=True, exist_ok=True)
    novo(base)
    cria_elemento(base, COMANDO_PILAR, TITULO_PILAR, CAMPOS_PILAR_A28, "P1")
    h_pilar = handle_da_peca(base, "P1")
    arma_peca(base, h_pilar, PONTO_PILAR_A28, TITULO_ARMAR_P1, [])
    dwg = pasta / "obra.dwg"
    salva(base, dwg)
    linhas, decorrido = abre_prancha_pela_peca(base, h_pilar, PONTO_PILAR_A28, "P1", formato="Automático", pdf=True)
    msg = next((t for t in linhas if "prancha P1 desenhada:" in t), "")
    casa = re.search(r"prancha P1 desenhada: (\d+) folha\(s\) (A[123]), (\d+) corte\(s\)", msg)
    if not casa:
        raise Falha(f"mensagem sem a folha e os cortes: {linhas[-3:]}")
    folhas_n, formato, cortes_n = int(casa.group(1)), casa.group(2), int(casa.group(3))
    if folhas_n != 1 or cortes_n != CORTES_PILAR_A63:
        raise Falha(f"pilar com {folhas_n} folha(s) e {cortes_n} corte(s) (esperado 1 folha e {CORTES_PILAR_A63} cortes)")
    salva(base, dwg)
    folhas = layouts_trs(base, "TRS-ARM-P1-")
    if folhas != ["TRS-ARM-P1-01"]:
        raise Falha(f"layouts da prancha: {folhas} (esperado TRS-ARM-P1-01)")
    vps = viewports_da_prancha(base)
    if len(vps) != cortes_n:
        raise Falha(f"{len(vps)} viewports (esperado {cortes_n}, um por corte)")
    cortes_model = {k: v for k, v in cortes_por_espaco(base).items() if k in ("Model", "*Model_Space")}
    if sum(cortes_por_espaco(base).values()) != sum(cortes_model.values()):
        raise Falha(f"cortes fora do Model: {cortes_por_espaco(base)}")
    x_cortes: list[float] = []
    perto: list[tuple[str, int, float]] = []
    for e in todas_as_entidades(base):
        if not (classe_xdata(e) or "").startswith("ARMADURA_CORTE"):
            continue
        if str(e.get("space", "")) not in ("Model", "*Model_Space"):
            continue
        # Só o x: corte 2D pode vir sem z nos vértices (vertices_de exige z).
        lista_v = next(acha_listas(e, "vertices"), None) or []
        pontos = []
        for v in lista_v:
            # Polilinha 3D: ``position``; polilinha 2D: ``location`` (vértice com bulge e larguras).
            pos = next((v[k] for k in ("position", "location") if isinstance(v, dict) and isinstance(v.get(k), dict)), None)
            if not isinstance(pos, dict) or pos.get("x") is None:
                raise Falha(f"corte {classe_xdata(e)} ({e.get('type', '?')}) com vértice sem x: "
                            f"{json.dumps(v, ensure_ascii=False)[:300]}")
            pontos.append(_numero(pos.get("x")))
        # Só entidades com vértices: a hachura não tem vértice, e o ``coords_xy`` dela cai na origem.
        if pontos:
            x_cortes.extend(pontos)
            perto.append((str(e.get("type", "")), len(pontos), min(pontos)))
    if not x_cortes or min(x_cortes) < X_CANTO_MIN_A63_M:
        raise Falha(f"cortes à esquerda do pilar: x mínimo {min(x_cortes) if x_cortes else None} (esperado ≥ "
                    f"{X_CANTO_MIN_A63_M}); (tipo, vértices, x mínimo) das ruins: "
                    f"{[p for p in perto if p[2] < X_CANTO_MIN_A63_M][:6]}")
    pdf = pdf_da_prancha(dwg, "P1")
    if not pdf.is_file():
        raise Falha(f"o PDF {pdf.name} não foi gravado")
    guarda_prancha("a63", dwg, pdf)
    base.pede("undo", {"op": "undo"})
    time.sleep(0.5)
    if layouts_trs(base, "TRS-ARM-P1-") or viewports_da_prancha(base) or cortes_por_espaco(base):
        raise Falha(f"o undo não tirou folhas, viewports e cortes: {layouts_trs(base, 'TRS-ARM-P1-')}, "
                    f"{cortes_por_espaco(base)}")
    abre_comando(base, COMANDO_PRANCHA)
    time.sleep(0.5)
    entrada_comando(base, "clique de novo na peça (depois do undo)", kind="entity", handle=h_pilar, point=PONTO_PILAR_A28)
    if not espera_titulo(base, COMANDO_PRANCHA_PECA_TITULO.format(nome="P1"), PRAZO_JANELA):
        raise Falha("depois do undo a peça devia estar sem prancha (a janela não abriu)")
    acao(base, "cancel")
    time.sleep(0.5)
    if janela_aberta(base):
        raise Falha("a janela da peça não fechou com cancel")
    return (f"pilar P1 pelo clique: prancha P1 com formato {formato} (escolhido pelo desenho), 1 folha, {cortes_n} cortes "
            f"e {len(vps)} viewports em {decorrido:.2f} s; cortes no Model com x mínimo {min(x_cortes):.2f} m; PDF "
            f"{pdf.name}; um undo tirou folha, viewports, cortes e registro")


def a64(base: Base, tmp: Path, ctx: dict) -> str:
    """A64 (Parte 7D2b): dois pilares iguais lado a lado (0,5 m). Prancha pelo clique numa BARRA de P1; rearmar P1 com
    long_n 3 e REFAZER «Todas» muda o aço da folha de P1; armar P2 não muda a folha de P1."""
    novo(base)
    cria_elemento(base, COMANDO_PILAR, TITULO_PILAR, CAMPOS_PILAR_A28, "P1")
    h_p1 = handle_da_peca(base, "P1")
    arma_peca(base, h_p1, PONTO_PILAR_A28, TITULO_ARMAR_P1, [])
    cria_elemento(base, COMANDO_PILAR, TITULO_PILAR, CAMPOS_PILAR_A64_P2, "P2")
    h_p2 = handle_da_peca(base, "P2")
    arma_peca(base, h_p2, PONTO_PILAR_A64_P2, "TRSul: armar pilar P2", [])
    barras_p1 = [b for b in conjunto_no_desenho(base) if abs(x_medio(b)) < 0.25]
    if not barras_p1:
        raise Falha("não achei barras do P1 (x médio perto de 0)")
    barra = barras_p1[0]
    linhas, _ = abre_prancha_pela_peca(base, str(barra["handle"]), vertices_de(barra)[0], "P1",
                                       formato="A1", pdf=False)
    if not any("prancha P1 desenhada: 1 folha(s) A1" in t for t in linhas):
        raise Falha(f"prancha P1 pela barra: mensagem diferente: {linhas[-3:]}")
    folha = "TRS-ARM-P1-01"
    if layouts_trs(base, "TRS-ARM") != [folha]:
        raise Falha(f"com uma folha só, a conta de textos vale; layouts TRS-ARM: {layouts_trs(base, 'TRS-ARM')}")
    antes = textos_da_folha(base, folha)
    if not antes:
        tipos = collections.Counter((str(e.get("type", "")), str(e.get("space", ""))) for e in todas_as_entidades(base))
        raise Falha(f"a folha {folha} não tem textos (tabela de ferros?): {tipos.most_common(12)}")
    arma_peca(base, h_p1, PONTO_PILAR_A28, TITULO_REARMAR_P1, ["long_n=3", "espera=40"])
    linhas_refaz, _ = refaz_pranchas(base, "Todas")
    if not any("refeita" in t for t in linhas_refaz):
        raise Falha(f"REFAZER «Todas» não refez: {linhas_refaz[-3:]}")
    depois = textos_da_folha(base, folha)
    if depois == antes:
        raise Falha("rearmar P1 e refazer não mudou nenhum texto da folha (a quantidade devia mudar)")
    arma_peca(base, h_p2, PONTO_PILAR_A64_P2, "TRSul: rearmar pilar P2", ["long_n=3"])
    ainda = textos_da_folha(base, folha)
    if ainda != depois:
        raise Falha("armar P2 mudou a folha de P1 (a prancha de P1 só conta o aço dela)")
    return (f"prancha de P1 pela barra (A1, mensagem 1 folha); {len(antes)} textos na folha; rearmar P1 com long_n 3 e "
            f"REFAZER «Todas» mudou o conteúdo da folha ({len(depois)} textos, quantidade {len(depois) - len(antes):+d}); "
            f"armar/rearmar P2 não "
            f"mudou a folha de P1")


def a65(base: Base, tmp: Path, ctx: dict) -> str:
    """A65 (Parte 7D2b): pilar do Revit (IFC do A50, armado pela aresta). Prancha pelo clique na aresta, formato
    Automático com PDF no tamanho da folha escolhida; salvar e reabrir: a folha, os viewports e o texto continuam; REFAZER
    «Todas» sem mudança: o texto da folha é o mesmo."""
    pasta = tmp / "a65"
    pasta.mkdir(parents=True, exist_ok=True)
    novo(base)
    ifc = pasta / "a65-pecas.ifc"
    texto, medidas = ifc_a50(100)
    ifc.write_text(texto, encoding="utf-8")
    importa_ifc(base, ifc)
    roda_comando_sem_janela(base, COMANDO_CONCRETO3D)
    arestas = arestas_concreto(base)
    arma_pilar_a50(base, arestas, medidas)
    dwg = pasta / "obra.dwg"
    salva(base, dwg)  # com caminho, o PDF da prancha sai ao lado do .dwg
    aresta = aresta_de(arestas, medidas["pilar"]["id"])
    linhas, decorrido = abre_prancha_pela_peca(base, str(aresta["handle"]), aresta["ponto"], "P1",
                                               formato="Automático", pdf=True)
    msg = next((t for t in linhas if "prancha P1 desenhada:" in t), "")
    casa = re.search(r"prancha P1 desenhada: (\d+) folha\(s\) (A[123]), (\d+) corte\(s\)", msg)
    if not casa:
        raise Falha(f"mensagem sem a folha e os cortes: {linhas[-3:]}")
    folhas_n, formato, cortes_n = int(casa.group(1)), casa.group(2), int(casa.group(3))
    if folhas_n != 1:
        raise Falha(f"pilar do Revit com {folhas_n} folhas (esperada 1): {msg}")
    folha = "TRS-ARM-P1-01"
    folhas = layouts_trs(base, "TRS-ARM-P1-")
    if folhas != [folha]:
        raise Falha(f"layouts da prancha: {folhas} (esperado {folha})")
    if len(viewports_da_prancha(base)) != cortes_n:
        raise Falha(f"{len(viewports_da_prancha(base))} viewports (esperado {cortes_n}, um por corte)")
    salva(base, dwg)
    pdf = pdf_da_prancha(dwg, "P1")
    if not pdf.is_file():
        raise Falha(f"o PDF {pdf.name} não foi gravado")
    largura, altura = tamanho_da_pagina_pdf(pdf)
    previsto = FOLHA_PT_A65[formato]
    if abs(largura - previsto[0]) > TOL_MEDIABOX_A66_PT or abs(altura - previsto[1]) > TOL_MEDIABOX_A66_PT:
        raise Falha(f"PDF de {largura:.2f} × {altura:.2f} pt para a folha {formato} (esperado {previsto[0]} × {previsto[1]})")
    antes = textos_da_folha(base, folha)
    if not antes:
        raise Falha(f"a folha {folha} não tem textos")
    abre(base, copia_para_reabrir(dwg))
    if layouts_trs(base, "TRS-ARM-P1-") != [folha]:
        raise Falha(f"depois de reabrir, layouts da prancha: {layouts_trs(base, 'TRS-ARM-P1-')}")
    if len(viewports_da_prancha(base)) != cortes_n:
        raise Falha(f"depois de reabrir, {len(viewports_da_prancha(base))} viewports (esperado {cortes_n})")
    if textos_da_folha(base, folha) != antes:
        raise Falha("reabrir mudou o texto da folha")
    linhas_refaz, _ = refaz_pranchas(base, "Todas")
    if not any("refeita" in t for t in linhas_refaz):
        raise Falha(f"REFAZER «Todas» não refez: {linhas_refaz[-3:]}")
    if textos_da_folha(base, folha) != antes:
        raise Falha("REFAZER sem mudança alterou o texto da folha")
    if len(viewports_da_prancha(base)) != cortes_n:
        raise Falha(f"depois do REFAZER, {len(viewports_da_prancha(base))} viewports (esperado {cortes_n})")
    guarda_prancha("a65", dwg, pdf)
    return (f"pilar do Revit pela aresta: prancha P1 formato {formato} (escolhido pelo desenho), 1 folha, {cortes_n} "
            f"cortes e {cortes_n} viewports em {decorrido:.2f} s; PDF {largura:.2f} × {altura:.2f} pt; salvar e reabrir "
            f"mantêm a folha ({len(antes)} textos); REFAZER «Todas» sem mudança deixa o texto igual")


def a66(base: Base, tmp: Path, ctx: dict) -> str:
    """A66 (Parte 7D2b): dois cortes do sintético. Formato A2 escolhido: o layout e o PDF têm 594 × 420 mm.
    Formato Automático: a menor folha que serve (dito na mensagem)."""
    pasta = tmp / "a66"
    sinteticos_com_dois_cortes(base, pasta)
    dwg = pasta / "obra.dwg"
    salva(base, dwg)
    linhas, _ = abre_prancha(base, "P1", [], pdf=True, formato="A2")
    if not any("prancha P1 desenhada: 1 folha(s) A2, 2 corte(s)" in t for t in linhas):
        raise Falha(f"A2 escolhido: mensagem diferente: {[t for t in linhas if 'desenhada' in t][:2]}")
    salva(base, dwg)
    pdf = pdf_da_prancha(dwg, "P1")
    if not pdf.is_file():
        raise Falha(f"o PDF {pdf.name} não foi gravado")
    largura, altura = tamanho_da_pagina_pdf(pdf)
    if abs(largura - MEDIABOX_A66_PT[0]) > TOL_MEDIABOX_A66_PT or abs(altura - MEDIABOX_A66_PT[1]) > TOL_MEDIABOX_A66_PT:
        raise Falha(f"PDF da A2 com {largura:.2f} × {altura:.2f} pt (esperado 1683,78 × 1190,55)")
    guarda_prancha("a66", dwg, pdf)
    base.pede("undo", {"op": "undo"})
    time.sleep(0.5)
    linhas_auto, _ = abre_prancha(base, "P2", [], pdf=False, formato="Automático")
    msg = next((t for t in linhas_auto if "prancha P2 desenhada:" in t), "")
    casa_auto = re.search(r"prancha P2 desenhada: 1 folha\(s\) (A[123]), 2 corte\(s\)", msg)
    if not casa_auto:
        raise Falha(f"Automático: mensagem diferente: {msg or linhas_auto[-3:]}")
    return (f"prancha P1 A2 com 2 cortes: layout e PDF de {largura:.2f} × {altura:.2f} pt (594 × 420 mm); "
            f"prancha P2 Automático: 1 folha {casa_auto.group(1)} (a menor que serve para os 2 cortes)")


CAMPOS_SAPATA_A67 = ["id=S1", "x=0", "y=0", "z=0", "largura_x=1.8", "largura_y=1.8", "altura_base=0.3",
                     "altura_pescoco=0.4", "topo_x=0.5", "topo_y=0.5"]
CAMPOS_MURO_A67 = ["id=M1", "x1=0", "y1=20", "z1=0", "x2=10", "y2=20", "z2=0", "espessura_base=0.45",
                   "espessura_topo=0.25", "altura=3.5", "largura_sapata=2", "espessura_sapata=0.4"]
CAMPOS_LAJE_A67 = ["id=L1", "x=20", "y=0", "largura_x=6", "largura_y=4", "cota_topo=13", "espessura=1"]


def a67(base: Base, tmp: Path, ctx: dict) -> str:
    """A67 (Parte 7D2e): três peças BIM armadas no padrão (sapata S1, muro M1 e laje L1), cada uma com a prancha pelo
    clique e formato Automático: uma folha por prancha, um viewport por corte, nenhum «agora pede» no history. Os PDFs
    das três vão para ``--guardar-pranchas`` (com o caso na frente do nome)."""
    pasta = tmp / "a67"
    pasta.mkdir(parents=True, exist_ok=True)
    novo(base)
    cria_elemento(base, COMANDO_SAPATA, TITULO_SAPATA, CAMPOS_SAPATA_A67, "S1")
    cria_elemento(base, COMANDO_MURO, TITULO_MURO, CAMPOS_MURO_A67, "M1")
    cria_laje(base, CAMPOS_LAJE_A67)
    # (peça, título da janela de TRS_ARMAR, rótulo da mensagem, ponto do clique na peça)
    pecas = [
        ("S1", "TRSul: armar sapata S1", "sapata S1 armada:", [0.9, 0.0, 0.15]),
        ("M1", "TRSul: armar muro M1", "muro M1 armado:", [5.0, 20.0, 1.0]),
        ("L1", "TRSul: armar laje L1", "laje L1 armada:", [23.0, 2.0, 12.5]),
    ]
    for peca, titulo, rotulo, ponto in pecas:
        final, _ = arma_peca(base, handle_da_peca(base, peca), ponto, titulo, [])
        exige_texto(final, rotulo, f"A67 {peca}")
    dwg = pasta / "obra.dwg"
    salva(base, dwg)  # antes das pranchas: o PDF de cada uma leva o nome do .dwg salvo
    resumo: list[str] = []
    cortes_total = 0
    linhas_todas: list[str] = []
    for peca, _, _, ponto in pecas:
        linhas, decorrido = abre_prancha_pela_peca(base, handle_da_peca(base, peca), ponto, peca,
                                                   formato="Automático", pdf=True)
        linhas_todas.extend(linhas)
        msg = next((t for t in linhas if f"prancha {peca} desenhada:" in t), "")
        casa = re.search(rf"prancha {peca} desenhada: (\d+) folha\(s\) (A[123]), (\d+) corte\(s\)", msg)
        if not casa:
            raise Falha(f"{peca}: mensagem sem a folha e os cortes: {linhas[-3:]}")
        if casa.group(1) != "1":
            raise Falha(f"{peca}: {casa.group(1)} folhas (esperada 1): {msg}")
        if len(layouts_trs(base, f"TRS-ARM-{peca}-")) != 1:
            raise Falha(f"{peca}: layouts {layouts_trs(base, f'TRS-ARM-{peca}-')} (esperado uma folha)")
        cortes_total += int(casa.group(3))
        resumo.append(f"{peca} {casa.group(2)} 1 folha, {casa.group(3)} corte(s), {decorrido:.2f} s")
    if any("agora pede" in t for t in linhas_todas):
        raise Falha(f"aviso «agora pede» numa prancha de peça nova: {[t for t in linhas_todas if 'agora pede' in t][:2]}")
    salva(base, dwg)
    vps = viewports_da_prancha(base)
    if len(vps) != cortes_total:
        raise Falha(f"{len(vps)} viewports (esperado {cortes_total}, um por corte das três pranchas)")
    pdfs = [pdf_da_prancha(dwg, peca) for peca, _, _, _ in pecas]
    for pdf in pdfs:
        if not pdf.is_file():
            raise Falha(f"o PDF {pdf.name} não foi gravado")
    guarda_prancha("a67", dwg, *pdfs)
    return ("três pranchas pelo clique, formato Automático: " + "; ".join(resumo) + f"; {len(vps)} viewports; "
            "nenhum «agora pede»; PDFs " + ", ".join(p.name for p in pdfs))


def a68(base: Base, tmp: Path, ctx: dict) -> str:
    """A68 (Parte 7E): com a folha ``Layout1`` ativa, ``TRS_ARMADURACORTE`` recusa no início, com o nome da folha, e
    não muda o desenho; de volta ao Model, o mesmo corte sai."""
    pasta = tmp / "a68"
    sinteticos_com_dois_cortes(base, pasta)
    base.pede("-LAYOUT SET Layout1", {"op": "run", "cmd": "-LAYOUT SET Layout1"})
    time.sleep(0.5)
    if aba_ativa(base) != "Layout1":
        raise Falha(f"-LAYOUT SET Layout1 não ativou a folha: aba {aba_ativa(base)}")
    entidades_antes = mapa_de_entidades(base)
    antes = historico(base)
    abre_comando(base, COMANDO_CORTE)
    recusa = espera_texto(base, antes, ("está ativa",), PRAZO_COMANDO)
    if "Layout1" not in recusa or "vá para a aba Model" not in recusa:
        raise Falha(f"mensagem da recusa diferente do esperado: {recusa[:300]}")
    limpa_comando(base)
    if mapa_de_entidades(base) != entidades_antes:
        raise Falha("a recusa com a folha ativa mudou o desenho")
    base.pede("-LAYOUT SET Model", {"op": "run", "cmd": "-LAYOUT SET Model"})
    time.sleep(0.5)
    final, _, _ = monta_corte(base, "C3", A_SINTETICO, B_SINTETICO, [80.0, 0.0, 0.0])
    if "desenhado:" not in final:
        raise Falha(f"de volta ao Model, o corte não saiu: {final[:300]}")
    espacos = cortes_por_espaco(base)
    if [k for k in espacos if k not in ("Model", "*Model_Space")]:
        raise Falha(f"cortes fora do modelo: {espacos}")
    return f"recusa «{recusa[:120]}», desenho igual; no Model o corte C3 saiu ({espacos})"


# ───────────── A69 (Parte 8A): TRS_BARRA Livre (polilinha aberta = eixo da barra) em corte vertical ─────────────
# cinco_lados do protótipo (cm) dividido por 100; R é o 1º vértice (100; 50) do desenho do corte (metros).
PONTOS_LIVRE_A69 = [(100.0, 50.0), (100.0, 49.68), (101.77, 49.68), (101.77, 50.36), (101.03, 50.36), (101.03, 47.72)]
PONTOS_CM_A69 = [(0.0, 0.0), (0.0, -32.0), (177.0, -32.0), (177.0, 36.0), (103.0, 36.0), (103.0, -228.0)]
PONTOS_CM_MOVIDO_A69 = [(0.0, 0.0), (0.0, -32.0), (177.0, -32.0), (177.0, 36.0), (103.0, 36.0), (103.0, -250.0)]
Y_ULTIMO_MOVIDO_A69 = 47.50  # o último vértice vai de y 47,72 para 47,50 (lado de 2,86 m)
CLIQUE_LIVRE_A69 = [100.0, 49.84, 0.0]  # no 1º lado; o Livre não lê o ponto, só a polilinha
# R (ponto do desenho do corte), A (lugar real de R na planta) e B (+X do desenho, no sentido +y real).
PONTOS_REFERENCIA_A69 = [[100.0, 50.0, 0.0], [650000.0, 7000000.0, 0.0], [650000.0, 7000010.0, 0.0]]
CAMPOS_LIVRE_A69 = ["modo=0", "plano=1", "cota_ref=102,5", "formato=4", "aco=0", "bitola=6", "a=", "b=", "c=",
                    "gancho_inicio=0", "gancho_fim=0", "cobrimento=5", "peca=1", "espacamento=", "quantidade=4"]
CAMPOS_LIVRE_NO_LUGAR_A69 = ["plano=0" if c == "plano=1" else c for c in CAMPOS_LIVRE_A69]
N_BARRAS_A69 = 4
LAYER_A69 = "ARM_20.0"
MENSAGEM_A69 = ("4 × Livre Ø20 CA-50", "cotas 33 × 179 × 70 × 76 × 265 cm", "C = 599,55 cm")
MENSAGEM_EDITADA_A69 = ("TRS_CONJUNTOEDITAR: N1, 4 × Livre Ø20 CA-50", "cotas 33 × 179 × 70 × 76 × 287 cm", "C = 621,55 cm")
TRECHOS_LIVRE_A69 = ("TRS_BARRA: N", "não é um número", "venceu", "é interno", "recusou", "pedido incompleto",
                     "não cabe", "não serve", "não existe mais", "pede uma polilinha aberta", "não é uma polilinha",
                     "não usa gancho", "sai de uma polilinha aberta", "com arco", "alinhados", "fora da faixa",
                     "cobrimento tem de", "ponto de referência inválido", "coincidem", "normal +Z", "menos de 2 pontos")
TOL_PONTA_A69 = 1e-6  # metros: a conta do protótipo contra o desenho


def pontas_esperadas_a69(pontos_cm: list[tuple[float, float]]) -> list[tuple[list[float], list[float]]]:
    """Conta do protótipo (Parte 8A, ``linha.pela_linha``), em biblioteca padrão: sem ganchos, as pontas do eixo são as
    da própria polilinha. No referencial do 1º lado (x along d, y à esquerda de d), a ponta inicial é (0; 0) e a final
    é ((P_fim − P_0)·d; (P_fim − P_0)·esq(d)). Peça de 1 m, Ø20 (pino 8), cobrimento 5 cm, quantidade 4: início 6 cm e
    passo 88/3 cm ao longo de +X real. Plano: origem (649999; 7000000; 102,5), eixo X = (0; 0; −1), eixo Y = (0; 1; 0)."""
    dx = pontos_cm[1][0] - pontos_cm[0][0]
    dy = pontos_cm[1][1] - pontos_cm[0][1]
    comprimento = math.hypot(dx, dy)
    d = (dx / comprimento, dy / comprimento)
    esq = (-d[1], d[0])
    vx = pontos_cm[-1][0] - pontos_cm[0][0]
    vy = pontos_cm[-1][1] - pontos_cm[0][1]
    ini = [0.0, 0.0]
    fim = [vx * d[0] + vy * d[1], vx * esq[0] + vy * esq[1]]
    origem = [649999.0, 7000000.0, 102.5]
    eixo_x = [0.0, 0.0, -1.0]
    eixo_y = [0.0, 1.0, 0.0]
    w = [1.0, 0.0, 0.0]
    inicio_cm = 5.0 + 2.0 / 2.0
    passo_cm = (100.0 - 2 * 5.0 - 2.0) / (N_BARRAS_A69 - 1)

    def real(p: list[float], off: float) -> list[float]:
        return [origem[i] + 0.01 * (p[0] * eixo_x[i] + p[1] * eixo_y[i]) + off * w[i] for i in range(3)]

    return [(real(ini, 0.01 * (inicio_cm + k * passo_cm)), real(fim, 0.01 * (inicio_cm + k * passo_cm)))
            for k in range(N_BARRAS_A69)]


def confere_pontas_a69(barras: list[dict], pontos_cm: list[tuple[float, float]], rotulo: str) -> str:
    """As 4 barras batem com as pontas da conta do protótipo, a 1e-6 m, em qualquer ordem de vértice."""
    esperadas = pontas_esperadas_a69(pontos_cm)
    obtidas = [(vertices_de(b)[0], vertices_de(b)[-1]) for b in barras]

    def perto(p: list[float], q: list[float]) -> bool:
        return all(abs(a - b) <= TOL_PONTA_A69 for a, b in zip(p, q))

    usadas: set[int] = set()
    for e0, e1 in esperadas:
        achou = None
        for i, (o0, o1) in enumerate(obtidas):
            if i in usadas:
                continue
            if (perto(o0, e0) and perto(o1, e1)) or (perto(o0, e1) and perto(o1, e0)):
                achou = i
                break
        if achou is None:
            raise Falha(f"{rotulo}: nenhuma barra com as pontas {e0} e {e1} (obtidas: {obtidas})")
        usadas.add(achou)
    return f"{len(esperadas)} barras com as pontas da conta do protótipo a 1e-6 m"


def muda_vertice_y_a69(base: Base, handle: str, indice: int, y: float) -> None:
    """Muda a coordenada Y de um vértice pelo ``set_properties`` (o handle não muda), como ``muda_vertice_a14``."""
    req: dict = {"op": "set_properties", "collection": "entities", "handle": handle,
                 "updates": [{"path": f"/vertices/{indice}/location/y", "value": y}], "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"set_properties vértice {indice} (y)", req, envelope=True)
    if resposta.get("ok") is not True:
        raise Falha(f"set_properties do vértice {indice} de {handle} recusado: "
                    f"{json.dumps(resposta, ensure_ascii=False)[:300]}")


def recusa_livre_a69(base: Base, rotulo: str, pontos: list[tuple[float, float]], fechada: bool,
                     campos: list[str], erro_esperado: str, por_clique: bool) -> str:
    """Uma recusa do Livre: ``por_clique`` (polilinha fechada) sai depois do clique; senão (gancho, por cotas) sai no
    ``submit``, antes do clique. Devolve o texto do erro e não cria barra."""
    if not por_clique:
        abre_comando(base, COMANDO_BARRA)
        if not espera_titulo(base, TITULO_BARRA, PRAZO_JANELA):
            raise Falha(f"a janela «{TITULO_BARRA}» não abriu em {PRAZO_JANELA:g} s ({rotulo})")
        for campo in campos:
            acao(base, campo)
        erro = submete_e_devolve_erro(base, rotulo)
        fecha_janela_se_aberta(base)
    else:
        h = cria_polilinha(base, pontos, 0.0, fechada=fechada)
        abre_comando(base, COMANDO_BARRA)
        if not espera_titulo(base, TITULO_BARRA, PRAZO_JANELA):
            raise Falha(f"a janela «{TITULO_BARRA}» não abriu em {PRAZO_JANELA:g} s ({rotulo})")
        for campo in campos:
            acao(base, campo)
        acao(base, "submit")
        time.sleep(0.5)
        # Recusa do clique (fato 6E): a resposta do ``input`` vem com ``ok`` falso e o texto em ``error``.
        req: dict = {"op": "input", "kind": "entity", "handle": h, "point": CLIQUE_LIVRE_A69, "client_id": CLIENTE}
        doc = doc_id(base)
        if doc is not None:
            req["document_id"] = doc
        resposta = base.pede(f"clique na polilinha ({rotulo})", req, envelope=True)
        fecha_janela_se_aberta(base)
        if resposta.get("ok") is True:
            raise Falha(f"{rotulo}: o clique foi aceito, e a barra deveria recusar: {json.dumps(resposta, ensure_ascii=False)[:300]}")
        erro = str(resposta.get("error") or "")
    if erro_esperado not in erro:
        raise Falha(f"{rotulo}: erro sem «{erro_esperado}»: {erro[:300]}")
    return erro


def a69(base: Base, tmp: Path, ctx: dict) -> str:
    """A69 (Parte 8A): ``TRS_BARRA`` com o formato Livre (índice 4, Ø20 índice 6) em corte vertical com nova referência,
    sobre a polilinha aberta de 5 lados. Confere a mensagem, as 4 barras e as pontas contra a conta do protótipo; edita
    depois de mover o último vértice; e recusa polilinha fechada, gancho e «por cotas»."""
    novo(base)
    h = cria_polilinha(base, PONTOS_LIVRE_A69, 0.0, fechada=False)
    antes = historico(base)
    abre_comando(base, COMANDO_BARRA)
    if not espera_titulo(base, TITULO_BARRA, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_BARRA}» não abriu em {PRAZO_JANELA:g} s")
    for campo in CAMPOS_LIVRE_A69:
        acao(base, campo)
    acao(base, "submit")
    time.sleep(0.5)  # o clique entra depois do submit; depois os três pontos da referência
    entrada_comando(base, f"clique na polilinha aberta ({h})", kind="entity", handle=h, point=CLIQUE_LIVRE_A69)
    time.sleep(0.5)
    for ponto in PONTOS_REFERENCIA_A69:
        entrada_ponto(base, ponto)
        time.sleep(0.3)
    final = espera_texto(base, antes, TRECHOS_LIVRE_A69, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    msgs = novas(antes, historico(base))
    if any(trecho not in final for trecho in MENSAGEM_A69):
        raise Falha(f"mensagem sem {MENSAGEM_A69}: {final[:300]}")
    if any("aviso" in m for m in msgs):
        raise Falha(f"Livre não tem aviso de folga, e saiu: {[m for m in msgs if 'aviso' in m]}")
    barras = conjunto_no_desenho(base)
    if len(barras) != N_BARRAS_A69:
        raise Falha(f"{len(barras)} Polyline3D CONJUNTO (esperadas {N_BARRAS_A69})")
    if any(b.get("layer") != LAYER_A69 for b in barras):
        raise Falha(f"barras fora de {LAYER_A69}: {[b.get('layer') for b in barras]}")
    resumo_1 = confere_pontas_a69(barras, PONTOS_CM_A69, "1ª")

    # Edição depois de mover o último vértice: a barra É a linha, então as cotas e o C mudam.
    muda_vertice_y_a69(base, h, 5, Y_ULTIMO_MOVIDO_A69)
    handle_barra = str(barras[0]["handle"])
    msg_edit = edita_barra_a14(base, "editar depois de mover o último vértice", handle_barra, [])
    if any(trecho not in msg_edit for trecho in MENSAGEM_EDITADA_A69):
        raise Falha(f"edição sem {MENSAGEM_EDITADA_A69}: {msg_edit[:300]}")
    barras_2 = conjunto_no_desenho(base)
    if len(barras_2) != N_BARRAS_A69:
        raise Falha(f"{len(barras_2)} barras depois da edição (esperadas {N_BARRAS_A69})")
    resumo_2 = confere_pontas_a69(barras_2, PONTOS_CM_MOVIDO_A69, "após a edição")

    # Recusas (nenhuma cria barra): polilinha fechada depois do clique; gancho e «por cotas» no submit.
    e_fechada = recusa_livre_a69(base, "polilinha fechada", PONTOS_LIVRE_A69, True, CAMPOS_LIVRE_NO_LUGAR_A69,
                                 "pede uma polilinha aberta", por_clique=True)
    e_gancho = recusa_livre_a69(base, "gancho", PONTOS_LIVRE_A69, False,
                                [c if c != "gancho_inicio=0" else "gancho_inicio=1" for c in CAMPOS_LIVRE_NO_LUGAR_A69],
                                "não usa gancho", por_clique=False)
    e_cotas = recusa_livre_a69(base, "por cotas", PONTOS_LIVRE_A69, False,
                               ["modo=1" if c == "modo=0" else c for c in CAMPOS_LIVRE_NO_LUGAR_A69],
                               "sai de uma polilinha aberta", por_clique=False)
    if len(conjunto_no_desenho(base)) != N_BARRAS_A69:
        raise Falha("uma recusa criou ou apagou barras")
    return (f"1ª: «4 × Livre Ø20», cotas 33 × 179 × 70 × 76 × 265 cm, C = 599,55 cm, {resumo_1}; edição com o último "
            f"vértice em y {Y_ULTIMO_MOVIDO_A69}: cotas 287 cm e C = 621,55 cm, {resumo_2}; recusas: «{e_fechada}», "
            f"«{e_gancho}», «{e_cotas}»")


# ───────────── A70 e A71 (Parte C2): TRS_ARMADURACONVERTER, undo, reimportação e a prova do SFQ ─────────────
COMANDO_CONVERTER = "TRS_ARMADURACONVERTER"
CAMADA_QUADRO_C2 = "TRS-ARMADURA-QUADRO"
# Posição do sintético que converte (N4: duas barras, arco e desvio das outras são recusados pelo converter).
POS_CONVERSIVEL_C2 = "4"
RESUMO_IMPORTACAO_C2 = re.compile(r"(\d+) barras, (\d+\.\d{2}) kg \(sem perda\)")
RESUMO_CONVERTER = re.compile(r"TRS_ARMADURACONVERTER: (\d+) posição\(ões\) convertida\(s\), (\d+) conjunto\(s\), "
                              r"(\d+) barra\(s\), (\d+,\d{2}) m, (\d+,\d{2}) kg")
KG_IMPORTACAO_C2 = re.compile(r"(\d+\.\d{2}) kg \(sem perda\)")
TRECHOS_CONVERTER = ("posição(ões) convertida", "nada mudou", "é interno", "venceu")
TRECHO_JA_CONVERTIDO = "já convertido(s) para o TRSul"
POSICOES_SFQ_CONV = 66
CONJUNTOS_SFQ_CONV = 546
BARRAS_SFQ_CONV = 7438
BARRAS_SFQ_C2 = 7694  # a lista do SFQ inteira (conjuntos mais o que sobra no Revit)
PESO_SFQ_KG = 41591.30
# Corte z = 3 depois da conversão: o conjunto irregular do Revit vira 2 ou 3 de passo regular (N41 +2, N52 +4,
# N56 +8), com as mesmas barras; por isso o corte ganha chamadas. A posição de 28 barras muda de N (N50 → N68).
CHAMADAS_EXTRA_SFQ = (12, 16)
BARRAS_TROCA_N_SFQ = 28
TEXTO_CHAMADA = re.compile(r"(\d+)?N(\d+)")


def numero_pt(texto: str) -> float:
    """Número com vírgula decimal, como as mensagens do plugin (``41591,30`` ou ``41591.30``)."""
    return float(texto.replace(".", "").replace(",", ".")) if "," in texto else float(texto)


def quadro_do_desenho(base: Base) -> list[str]:
    """Textos do quadro (camada ``TRS-ARMADURA-QUADRO``) como estão no desenho, ordenados. Não roda comando, então
    não cria entrada no histórico (um ``TRS_LISTAFERROS`` a mais empilharia um undo a mais)."""
    return sorted(valor_texto(e) or "" for e in entidades_do_tipo(base, "Text")
                  if e.get("layer") == CAMADA_QUADRO_C2)


def quadro_c2(base: Base) -> list[str]:
    """Textos do quadro depois de um ``TRS_LISTAFERROS`` (o comando cria uma entrada no histórico)."""
    base.pede(COMANDO_LISTA_FERROS, {"op": "run", "cmd": COMANDO_LISTA_FERROS})
    time.sleep(1.0)
    textos = quadro_do_desenho(base)
    if not textos:
        raise Falha("o quadro do TRS_LISTAFERROS não tem textos na camada TRS-ARMADURA-QUADRO")
    return textos


def posicoes_do_quadro(textos: list[str]) -> list[str]:
    return [t for t in textos if re.fullmatch(r"N\d+", t)]


def barras_revit_c2(base: Base) -> list[dict]:
    """Barras 3D do Revit (XDATA ``ARMADURA_3D``): handle, posição (texto) e vértices."""
    saida = []
    for entidade in entidades_3d(base):
        valores = xdata_da_barra(entidade)
        if valores is None or len(valores) < 3 or not isinstance(valores[2], dict):
            continue
        saida.append({"handle": str(entidade.get("handle")), "pos": str(valores[2].get("String", "")),
                      "vertices": vertices_de(entidade)})
    return saida


def barras_conjunto_c2(base: Base) -> list[dict]:
    """Barras de conjunto modelado (XDATA ``CONJUNTO``): handle e vértices."""
    return [{"handle": str(e.get("handle")), "vertices": vertices_de(e)}
            for e in entidades_3d(base) if classe_xdata(e) == CLASSE_CONJUNTO]


def _dist_ponto_poli(p: list[float], poli: list[list[float]]) -> float:
    """Distância de um ponto à polilinha (menor distância aos segmentos; um vértice se a polilinha tem um só)."""
    if len(poli) == 1:
        return math.dist(p, poli[0])
    melhor = math.inf
    for a, b in zip(poli, poli[1:]):
        ab = [y - x for x, y in zip(a, b)]
        comp2 = sum(v * v for v in ab)
        t = 0.0 if comp2 == 0 else max(0.0, min(1.0, sum((x - y) * v for x, y, v in zip(p, a, ab)) / comp2))
        q = [x + t * v for x, v in zip(a, ab)]
        melhor = min(melhor, math.dist(p, q))
    return melhor


def mesma_barra_c2(a: list[list[float]], b: list[list[float]]) -> bool:
    """Duas barras são a mesma se cada vértice de uma está a até TOL_EIXO da outra (em metros)."""
    return (all(_dist_ponto_poli(p, b) <= TOL_EIXO for p in a)
            and all(_dist_ponto_poli(q, a) <= TOL_EIXO for q in b))


def um_para_um_c2(conjuntos: list[list[list[float]]], revit: list[list[list[float]]]) -> bool:
    """Cada barra do conjunto acha uma barra do Revit a 1 mm, e cada uma do Revit é achada uma vez."""
    if len(conjuntos) != len(revit):
        return False
    livres = list(revit)
    for c in conjuntos:
        k = next((i for i, r in enumerate(livres) if mesma_barra_c2(c, r)), None)
        if k is None:
            return False
        livres.pop(k)
    return True


def converte_c2(base: Base, handles: list[str] | None) -> str:
    """``TRS_ARMADURACONVERTER`` pela seleção (``handles``) ou, sem seleção, com Enter (todas as posições)."""
    antes = historico(base)
    abre_comando(base, COMANDO_CONVERTER)
    time.sleep(0.5)
    if handles:
        entrada_comando(base, "selecao de barras do Revit", kind="selection", handles=handles)
        time.sleep(0.5)
    entrada_comando(base, "enter (converter)", kind="enter")
    msg = espera_texto(base, antes, TRECHOS_CONVERTER, PRAZO_COMANDO)
    fecha_janela_se_aberta(base)
    return msg


def resumo_converter_c2(msg: str, posicoes: int, barras: int) -> tuple[int, str, str]:
    """(conjuntos, metros, kg) da mensagem final, com as posições e as barras esperadas."""
    m = RESUMO_CONVERTER.search(msg)
    if not m:
        raise Falha(f"TRS_ARMADURACONVERTER sem o resumo: {msg[:300]}")
    if int(m.group(1)) != posicoes or int(m.group(3)) != barras:
        raise Falha(f"TRS_ARMADURACONVERTER deu {m.group(1)} posições e {m.group(3)} barras "
                    f"(esperado {posicoes} e {barras}): {msg[:300]}")
    return int(m.group(2)), m.group(4), m.group(5)


def resumo_importacao_c2(linhas: list[str]) -> tuple[int, float]:
    """(barras, kg) da mensagem de ``TRS_ARMADURAIFC``: a lista que o comando gravou (sem os conjuntos)."""
    for linha in linhas:
        m = RESUMO_IMPORTACAO_C2.search(linha)
        if m:
            return int(m.group(1)), float(m.group(2))
    raise Falha(f"a importação não deu o resumo de barras e kg: {linhas[-3:]}")


def a70(base: Base, tmp: Path, ctx: dict) -> str:
    """A70 (Parte C2, IFC sintético): ``TRS_ARMADURA3D *``; ``TRS_ARMADURACONVERTER`` pela seleção de uma barra converte
    a posição inteira: barras do conjunto a 1 mm das do Revit, uma para uma, mesmo N, e o quadro do ``TRS_LISTAFERROS``
    com as mesmas posições. ``undo`` volta as barras do Revit, sem barra de conjunto, e o quadro de antes; ``redo``
    refaz. Reimporta o mesmo IFC: a mensagem diz «já convertido(s)» e o quadro não muda. ``TRS_CONJUNTOAPAGAR`` num
    convertido e reimporta: a posição volta a ser do Revit (sem barra de conjunto)."""
    novo(base)
    importa_ifc(base, EIXOS_IFC)
    desenha_3d(base, "*")
    revit0 = barras_revit_c2(base)
    if not revit0:
        raise Falha("TRS_ARMADURA3D * não desenhou barras do Revit")
    quadro0 = quadro_c2(base)
    pos_alvo = POS_CONVERSIVEL_C2
    do_n = [b for b in revit0 if b["pos"] == pos_alvo]
    if not do_n:
        raise Falha(f"o IFC sintético não tem barras do Revit da N{pos_alvo}")
    msg = converte_c2(base, [do_n[0]["handle"]])
    conjuntos, metros, kg = resumo_converter_c2(msg, 1, len(do_n))
    conj1 = barras_conjunto_c2(base)
    if len(conj1) != len(do_n):
        raise Falha(f"{len(conj1)} barras de conjunto depois de converter (esperadas {len(do_n)})")
    if not um_para_um_c2([b["vertices"] for b in conj1], [b["vertices"] for b in do_n]):
        raise Falha(f"as barras do conjunto não estão a 1 mm das barras do Revit da N{pos_alvo}")
    revit1 = barras_revit_c2(base)
    if any(b["pos"] == pos_alvo for b in revit1) or len(revit1) != len(revit0) - len(do_n):
        raise Falha(f"sobraram barras do Revit da N{pos_alvo} depois de converter")
    # Cada TRS_LISTAFERROS é um comando com entrada própria no histórico: o undo de cada um é contado à parte.
    quadro1 = quadro_c2(base)
    if quadro1 != quadro0:
        raise Falha("o quadro depois de converter mudou (N, quantidade ou peso): a lista tem de ficar igual")

    # undo 1 desfaz só o TRS_LISTAFERROS; undo 2 desfaz a conversão inteira.
    resp1 = base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    if len(barras_conjunto_c2(base)) != len(do_n):
        raise Falha(f"o undo do quadro também desfez a conversão: {len(barras_conjunto_c2(base))} barras de conjunto "
                    f"(resposta: {json.dumps(resp1, ensure_ascii=False)[:200]})")
    if quadro_do_desenho(base) != quadro0:
        raise Falha("o undo do quadro não voltou o quadro de antes")
    resp2 = base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    if barras_conjunto_c2(base):
        raise Falha(f"o undo da conversão deixou {len(barras_conjunto_c2(base))} barras de conjunto "
                    f"(resposta: {json.dumps(resp2, ensure_ascii=False)[:300]})")
    if len(barras_revit_c2(base)) != len(revit0):
        raise Falha(f"o undo da conversão não trouxe de volta as barras do Revit: {len(barras_revit_c2(base))} "
                    f"de {len(revit0)}")
    base.pede("redo", {"op": "redo"})
    time.sleep(1.0)
    if len(barras_conjunto_c2(base)) != len(do_n):
        raise Falha("o redo não refez a conversão")
    if len(barras_revit_c2(base)) != len(revit1):
        raise Falha("o redo da conversão não tirou as barras do Revit de novo")

    imp, _ = importa_ifc(base, EIXOS_IFC)
    if not any(TRECHO_JA_CONVERTIDO in linha for linha in imp):
        raise Falha(f"a reimportação não disse que o conjunto já foi convertido: {imp[-3:]}")
    if len(barras_conjunto_c2(base)) != len(do_n):
        raise Falha("a reimportação mexeu nas barras de conjunto")
    if quadro_c2(base) != quadro0:
        raise Falha("a reimportação mudou a lista (quadro)")

    alvo_conj = barras_conjunto_c2(base)[0]["handle"]
    antes = historico(base)
    abre_comando(base, COMANDO_CONJUNTO_APAGAR)
    time.sleep(0.5)
    entrada_comando(base, "selecao de uma barra do conjunto", kind="selection", handles=[alvo_conj])
    time.sleep(0.5)
    entrada_comando(base, "enter (apagar)", kind="enter")
    msg_ap = espera_texto(base, antes, ("apagado(s)", "é interno", "venceu", "nenhuma", "não "), PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    if "conjunto(s) apagado(s)" not in msg_ap:
        raise Falha(f"TRS_CONJUNTOAPAGAR sem o resumo: {msg_ap[:300]}")
    if barras_conjunto_c2(base):
        raise Falha("TRS_CONJUNTOAPAGAR deixou barras de conjunto")
    importa_ifc(base, EIXOS_IFC)
    quadro3 = quadro_c2(base)
    if len(posicoes_do_quadro(quadro3)) != len(posicoes_do_quadro(quadro0)):
        raise Falha("depois de apagar e reimportar, a posição não voltou a ser do Revit")
    if barras_conjunto_c2(base):
        raise Falha("a reimportação trouxe barras de conjunto de volta")
    return (f"N{pos_alvo}: {len(do_n)} barras a 1 mm (um para um); «{msg}»; undo e redo ok; reimporta «{TRECHO_JA_CONVERTIDO}»"
            f" e quadro igual; apagar «{msg_ap}»; reimporta: a posição volta do Revit (quadro com "
            f"{len(posicoes_do_quadro(quadro3))} posições)")


def soma_por_n_do_corte(base: Base) -> dict[int, int]:
    """Soma das quantidades por N, lida dos textos das chamadas do corte (``12N56`` vale 12; ``N56`` vale 1)."""
    soma: collections.Counter = collections.Counter()
    for entidade in textos_do_corte(base):
        texto = (valor_texto(entidade) or "").strip()
        m = TEXTO_CHAMADA.fullmatch(texto)
        if not m:
            raise Falha(f"texto de chamada ilegível para a automação: «{texto}»")
        soma[int(m.group(2))] += int(m.group(1) or 1)
    return dict(soma)


def a71(base: Base, tmp: Path, ctx: dict) -> str:
    """A71 (Parte C2, só com ``TR_GABARITO_SFQ_IFC``, senão «pulado»): ``TRS_ARMADURACONVERTER`` com todas as posições do
    SFQ: 66 posições, 546 conjuntos, 7.438 barras; a lista importada tem 7.694 barras e 41.591,30 kg, e a conversão
    tem os mesmos metros e kg (conjuntos mais o que sobra). O corte com ``TRS_ARMADURACORTE`` feito antes (203 a 205
    chamadas) e refeito depois tem 12 a 16 chamadas a mais, os mesmos pontos cortados e a mesma soma por N lida dos
    textos, salvo a posição que troca de N (28 barras: some o N antigo com o novo). Por que as chamadas sobem: o corte
    faz uma chamada por conjunto, e no Revit há conjuntos de passo irregular, que a conversão divide em 2 ou 3 de passo
    regular (no plano z = 3, 10 conjuntos viram mais de um: N41 +2, N52 +4, N56 +8: +14). As barras são as mesmas.
    Salva, reabre e reimporta: os 7.438 conjuntos mais as barras que sobram dão 7.694.
    O ``TRS_ARMADURAIFC`` diz as barras da lista que o comando grava (as que sobram); o total é conta da roteirização."""
    caminho_sfq = os.environ.get(VAR_SFQ)
    if not caminho_sfq:
        raise Pulado(f"{VAR_SFQ} não definida")
    sfq = Path(caminho_sfq)
    if not sfq.is_file():
        raise Falha("o arquivo indicado por TR_GABARITO_SFQ_IFC não existe")
    novo(base)
    imp1, _ = importa_ifc(base, sfq)
    barras1, kg1 = resumo_importacao_c2(imp1)
    if barras1 != BARRAS_SFQ_C2 or abs(kg1 - PESO_SFQ_KG) > 0.005:
        raise Falha(f"a lista do SFQ deu {barras1} barras e {kg1} kg (esperado {BARRAS_SFQ_C2} e {PESO_SFQ_KG})")
    a, b, insercao = janela_do_modelo_sfq(base)
    final1, _, _ = monta_corte(base, "P4", a, b, insercao, tipo="1", escala="50", cota_planta=COTA_PLANO_SFQ)
    m1 = RESUMO_CORTE.search(final1)
    if not m1:
        raise Falha(f"o corte do SFQ antes da conversão não foi desenhado: {final1[:300]}")
    soma1 = soma_por_n_do_corte(base)
    msg = converte_c2(base, None)
    conjuntos, metros, kg_conv = resumo_converter_c2(msg, POSICOES_SFQ_CONV, BARRAS_SFQ_CONV)
    if conjuntos != CONJUNTOS_SFQ_CONV:
        raise Falha(f"{conjuntos} conjuntos (esperados {CONJUNTOS_SFQ_CONV}): {msg[:300]}")
    final2, _ = refaz_corte(base, "Todos")
    m2 = RESUMO_REFEITO.search(final2)
    if not m2:
        raise Falha(f"o corte refeito não disse as chamadas: {final2[:200]}")
    c1, p1 = int(m1.group(1)), int(m1.group(2))
    c2, p2 = int(m2.group(1)), int(m2.group(2))
    if not CHAMADAS_SFQ[0] <= c1 <= CHAMADAS_SFQ[1]:
        raise Falha(f"o corte do SFQ antes da conversão tem {c1} chamadas (esperado {CHAMADAS_SFQ[0]} a {CHAMADAS_SFQ[1]})")
    if not CHAMADAS_EXTRA_SFQ[0] <= c2 - c1 <= CHAMADAS_EXTRA_SFQ[1]:
        raise Falha(f"o corte refeito tem {c2} chamadas, {c2 - c1:+d} em relação a {c1} (esperado de "
                    f"{CHAMADAS_EXTRA_SFQ[0]:+d} a {CHAMADAS_EXTRA_SFQ[1]:+d})")
    if p1 != p2:
        raise Falha(f"o corte refeito tem {p2} pontos cortados, antes {p1}")
    soma2 = soma_por_n_do_corte(base)
    if len(textos_do_corte(base)) != c2:
        raise Falha(f"{len(textos_do_corte(base))} textos de chamada depois do refazer (esperados {c2})")
    trocas = {n: soma2.get(n, 0) - soma1.get(n, 0) for n in set(soma1) | set(soma2)}
    trocas = {n: d for n, d in trocas.items() if d}
    if sorted(trocas.values()) != [-BARRAS_TROCA_N_SFQ, BARRAS_TROCA_N_SFQ]:
        raise Falha(f"a soma por N mudou além da troca de N de {BARRAS_TROCA_N_SFQ} barras: {trocas}")
    pasta = tmp / "a71"
    pasta.mkdir()
    dwg = pasta / "sfq-conversao.dwg"
    salva(base, dwg)
    abre(base, copia_para_reabrir(dwg))
    imp2, _ = importa_ifc(base, sfq)
    barras_sobram, kg_sobra = resumo_importacao_c2(imp2)
    conj_no_desenho = len(barras_conjunto_c2(base))
    if conj_no_desenho != BARRAS_SFQ_CONV:
        raise Falha(f"{conj_no_desenho} barras de conjunto depois de reabrir (esperadas {BARRAS_SFQ_CONV})")
    if conj_no_desenho + barras_sobram != BARRAS_SFQ_C2:
        raise Falha(f"{conj_no_desenho} conjuntos e {barras_sobram} na lista: não dão {BARRAS_SFQ_C2}")
    if abs(numero_pt(kg_conv) + kg_sobra - PESO_SFQ_KG) > 0.02:
        raise Falha(f"kg da conversão {kg_conv} e da lista que sobra {kg_sobra}: não dão {PESO_SFQ_KG}")
    if not any(TRECHO_JA_CONVERTIDO in linha for linha in imp2):
        raise Falha("a reimportação do SFQ não disse que os conjuntos já foram convertidos")
    return (f"SFQ: {POSICOES_SFQ_CONV} posições, {conjuntos} conjuntos, {BARRAS_SFQ_CONV} barras, "
            f"{metros} m e {kg_conv} kg convertidos; lista de {barras1} barras e {kg1:.2f} kg; corte antes e depois "
            f"{c1} chamadas e {p1} pontos antes, {c2} depois (troca de N {trocas}); reabre e reimporta: "
            f"{conj_no_desenho} conjuntos + "
            f"{barras_sobram} da lista = {conj_no_desenho + barras_sobram} barras")


# ───────────── A72 e A73 (Parte C3): edição do convertido e reimportação do IFC do TRSul ─────────────
TITULO_EDITAR_N4_C3 = "TRSul: editar conjunto N4"
RESUMO_EDITAR_C3 = re.compile(r"TRS_CONJUNTOEDITAR: N4, (\d+) ×")
TRECHOS_EDITAR_C3 = ("TRS_CONJUNTOEDITAR: N", "não é barra", "venceu", "é interno", "recusou", "não cabe",
                     "não se troca", "ilegíve", "não tem")


def edita_conjunto_c2(base: Base, rotulo: str, handle: str, ponto: list[float], campos: list[str]) -> str:
    """Uma edição de ``TRS_CONJUNTOEDITAR`` no conjunto convertido N4: clique na barra, a janela «editar conjunto N4»,
    os campos dados (só esses), ``submit``. Devolve a mensagem final."""
    antes = historico(base)
    abre_comando(base, COMANDO_EDITAR)
    time.sleep(0.5)
    entrada_comando(base, f"clique numa barra do conjunto convertido ({rotulo})", kind="entity", handle=handle,
                    point=ponto)
    if not espera_titulo(base, TITULO_EDITAR_N4_C3, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_EDITAR_N4_C3}» não abriu em {PRAZO_JANELA:g} s ({rotulo})")
    for campo in campos:
        acao(base, campo)
    acao(base, "submit")
    msg = espera_texto(base, antes, TRECHOS_EDITAR_C3, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    return msg


def vertices_conjuntos_c2(base: Base) -> list[list[list[float]]]:
    """Vértices de cada barra de conjunto, na ordem em que estão no desenho."""
    return [b["vertices"] for b in barras_conjunto_c2(base)]


def mesmos_vertices_c2(a: list[list[list[float]]], b: list[list[list[float]]]) -> bool:
    """Mesmas barras, em qualquer ordem (o undo recria as entidades com outros handles), cada vértice a 1e-6 m do
    vértice correspondente da outra barra; cada barra de um lado acha uma só do outro."""
    if len(a) != len(b):
        return False
    livres = list(b)
    for p in a:
        k = next((i for i, q in enumerate(livres)
                  if len(p) == len(q) and all(abs(x - y) <= 1e-6 for v, w in zip(p, q) for x, y in zip(v, w))), None)
        if k is None:
            return False
        livres.pop(k)
    return True


def a72(base: Base, tmp: Path, ctx: dict) -> str:
    """A72 (Parte C3, IFC sintético, sobre a A70): ``TRS_CONJUNTOEDITAR`` na N4 convertida. Sem mudança, as barras
    ficam iguais (1e-6 m); espaçamento e bitola mudam o conjunto e a mensagem diz o nº de barras, que é o nº de
    polilinhas do desenho; cada edição, desfeita com undo, volta às barras da conversão. Reimporta o mesmo IFC: a
    barra do Revit não volta (o quadro e as barras do Revit ficam como depois da conversão)."""
    novo(base)
    importa_ifc(base, EIXOS_IFC)
    desenha_3d(base, "*")
    revit0 = barras_revit_c2(base)
    do_n = [b for b in revit0 if b["pos"] == POS_CONVERSIVEL_C2]
    if not do_n:
        raise Falha(f"o IFC sintético não tem barras do Revit da N{POS_CONVERSIVEL_C2}")
    msg = converte_c2(base, [do_n[0]["handle"]])
    resumo_converter_c2(msg, 1, len(do_n))
    conj0 = barras_conjunto_c2(base)
    if len(conj0) != len(do_n):
        raise Falha(f"{len(conj0)} barras de conjunto depois de converter (esperadas {len(do_n)})")
    vert0 = vertices_conjuntos_c2(base)
    revit_depois_conversao = len(barras_revit_c2(base))
    alvo = conj0[0]["handle"]
    ponto = vert0[0][0]

    msg_0 = edita_conjunto_c2(base, "sem mudança", alvo, ponto, [])
    if not RESUMO_EDITAR_C3.search(msg_0):
        raise Falha(f"edição sem mudança sem o resumo da N4: {msg_0[:300]}")
    if not mesmos_vertices_c2(vertices_conjuntos_c2(base), vert0):
        raise Falha("a edição sem mudança mexeu nos vértices do conjunto convertido")
    resp_0 = base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    if not mesmos_vertices_c2(vertices_conjuntos_c2(base), vert0):
        raise Falha(f"o undo da edição sem mudança não voltou à conversão: {len(barras_conjunto_c2(base))} barras de "
                    f"conjunto (esperadas {len(vert0)}); resposta: {json.dumps(resp_0, ensure_ascii=False)[:300]}; "
                    f"edição: {msg_0[:200]}")

    msg_e = edita_conjunto_c2(base, "espaçamento 5", barras_conjunto_c2(base)[0]["handle"], ponto,
                              ["espacamento=5"])
    m_e = RESUMO_EDITAR_C3.search(msg_e)
    if not m_e:
        raise Falha(f"edição do espaçamento sem o resumo da N4: {msg_e[:300]}")
    if int(m_e.group(1)) != len(barras_conjunto_c2(base)):
        raise Falha(f"a edição diz {m_e.group(1)} barras e o desenho tem {len(barras_conjunto_c2(base))}")
    n_espacamento = int(m_e.group(1))
    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    if not mesmos_vertices_c2(vertices_conjuntos_c2(base), vert0):
        raise Falha("o undo da edição de espaçamento não voltou à conversão")

    msg_b = edita_conjunto_c2(base, "bitola Ø10", barras_conjunto_c2(base)[0]["handle"], ponto,
                              [f"bitola={INDICE_D10_A14}"])
    m_b = RESUMO_EDITAR_C3.search(msg_b)
    if not m_b or int(m_b.group(1)) != len(barras_conjunto_c2(base)):
        raise Falha(f"edição da bitola sem o resumo certo: {msg_b[:300]}")
    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    if not mesmos_vertices_c2(vertices_conjuntos_c2(base), vert0):
        raise Falha("o undo da edição de bitola não voltou à conversão")

    imp, _ = importa_ifc(base, EIXOS_IFC)
    if not any(TRECHO_JA_CONVERTIDO in linha for linha in imp):
        raise Falha(f"a reimportação não disse que o conjunto já foi convertido: {imp[-3:]}")
    if len(barras_revit_c2(base)) != revit_depois_conversao:
        raise Falha("a reimportação trouxe de volta a barra do Revit da N4")
    if not mesmos_vertices_c2(vertices_conjuntos_c2(base), vert0):
        raise Falha("a reimportação mexeu nas barras do conjunto editado e desfeito")
    return (f"N4 (Ø12,5 na conversão): edição sem mudança igual (1e-6 m); espaçamento 5 dá {n_espacamento} barras; "
            f"bitola Ø10 "
            f"«{msg_b[:80]}»; cada edição desfeita com undo volta à conversão; reimporta «{TRECHO_JA_CONVERTIDO}»; "
            f"a barra do Revit não volta")


def a73(base: Base, tmp: Path, ctx: dict) -> str:
    """A73 (Parte C3, só com ``TR_GABARITO_SFQ_IFC``, senão «pulado»): importa o SFQ, exporta o IFC do TRSul com
    «Todas» (antes de converter), converte todas as posições e importa esse IFC do TRSul. Não pode dobrar o aço:
    o total é 7.694 barras e 41.591,30 kg (± 0,02): 7.438 barras de conjunto mais as que sobram na lista."""
    caminho_sfq = os.environ.get(VAR_SFQ)
    if not caminho_sfq:
        raise Pulado(f"{VAR_SFQ} não definida")
    sfq = Path(caminho_sfq)
    if not sfq.is_file():
        raise Falha("o arquivo indicado por TR_GABARITO_SFQ_IFC não existe")
    novo(base)
    imp1, _ = importa_ifc(base, sfq)
    barras1, kg1 = resumo_importacao_c2(imp1)
    if barras1 != BARRAS_SFQ_C2 or abs(kg1 - PESO_SFQ_KG) > 0.005:
        raise Falha(f"a lista do SFQ deu {barras1} barras e {kg1} kg (esperado {BARRAS_SFQ_C2} e {PESO_SFQ_KG})")
    pasta = tmp / "a73"
    pasta.mkdir()
    ifc_trsul = pasta / "trsul-antes.ifc"
    exporta_ifc(base, ifc_trsul)
    msg = converte_c2(base, None)
    conjuntos, _, kg_conv = resumo_converter_c2(msg, POSICOES_SFQ_CONV, BARRAS_SFQ_CONV)
    if conjuntos != CONJUNTOS_SFQ_CONV:
        raise Falha(f"{conjuntos} conjuntos (esperados {CONJUNTOS_SFQ_CONV}): {msg[:300]}")
    imp2, _ = importa_ifc(base, ifc_trsul)
    if not any(TRECHO_JA_CONVERTIDO in linha for linha in imp2):
        raise Falha("a reimportação do IFC do TRSul não disse que os conjuntos já foram convertidos")
    barras_sobram, kg_sobra = resumo_importacao_c2(imp2)
    conj_no_desenho = len(barras_conjunto_c2(base))
    if conj_no_desenho != BARRAS_SFQ_CONV:
        raise Falha(f"{conj_no_desenho} barras de conjunto depois da reimportação (esperadas {BARRAS_SFQ_CONV})")
    if conj_no_desenho + barras_sobram != BARRAS_SFQ_C2:
        raise Falha(f"a reimportação do TRSul deu {conj_no_desenho} conjuntos e {barras_sobram} na lista: não dão "
                    f"{BARRAS_SFQ_C2} (aço dobrado?)")
    if abs(numero_pt(kg_conv) + kg_sobra - PESO_SFQ_KG) > 0.02:
        raise Falha(f"kg da conversão {kg_conv} e da lista que sobra {kg_sobra}: não dão {PESO_SFQ_KG}")
    return (f"SFQ: exporta o IFC do TRSul antes de converter; {conjuntos} conjuntos, {kg_conv} kg; reimporta: "
            f"{conj_no_desenho} conjuntos + {barras_sobram} da lista = {conj_no_desenho + barras_sobram} barras, "
            f"{kg_conv} + {kg_sobra:.2f} kg")


# ───────────── A74 (Parte C3, só com TR_GABARITO_SFQ_IFC): edição no meio não dobra o aço ─────────────
N_EDITAR_A74 = ("59", "46")  # um conjunto convertido de cada N recebe a bitola nova depois da exportação
INDICE_D12_5_A74 = 4  # Ø12,5 na lista de bitolas da janela (Bitola::TODAS)
CAMADA_D10_A74 = "ARM_10.0"
CAMADA_D12_5_A74 = "ARM_12.5"
RESUMO_EDITAR_N_A74 = re.compile(r"TRS_CONJUNTOEDITAR: N(\d+), (\d+) ×")
TRECHO_IGUAIS_A74 = "já estão iguais no desenho"
AVISO_DOBRO_A74 = "confira se o aço não entrou em dobro"
BARRAS_N61_SFQ = BARRAS_SFQ_C2 - BARRAS_SFQ_CONV  # 256: a posição que não converte, e que fica na lista


def assinatura_conjuntos_a74(base: Base) -> collections.Counter:
    """Barras de conjunto como (camada, vértices a 1e-5 m), contadas: serve para ver que um undo volta às barras de
    antes sem comparar 7.438 barras uma a uma."""
    return collections.Counter(
        (str(e.get("layer", "")), tuple(tuple(round(c, 5) for c in v) for v in vertices_de(e)))
        for e in entidades_3d(base) if classe_xdata(e) == CLASSE_CONJUNTO)


def contagem_camadas_a74(base: Base) -> collections.Counter:
    """Quantas barras de conjunto há em cada camada de bitola."""
    return collections.Counter(str(e.get("layer", "")) for e in entidades_3d(base)
                               if classe_xdata(e) == CLASSE_CONJUNTO)


def acha_conjunto_a74(base: Base, barra_revit: dict) -> dict:
    """A barra de conjunto convertido que está no lugar da barra do Revit dada (a 1 mm): handle, camada e vértices."""
    for e in entidades_3d(base):
        if classe_xdata(e) != CLASSE_CONJUNTO:
            continue
        vertices = vertices_de(e)
        if mesma_barra_c2(vertices, barra_revit["vertices"]):
            return {"handle": str(e.get("handle")), "layer": str(e.get("layer", "")), "vertices": vertices}
    raise Falha(f"nenhuma barra de conjunto no lugar da barra do Revit da N{barra_revit['pos']}")


def edita_bitola_a74(base: Base, n: str, barra_revit: dict) -> tuple[str, int, str]:
    """Troca a bitola do conjunto convertido que tem a barra do Revit dada (``TRS_CONJUNTOEDITAR``, clique na barra,
    «bitola» pela janela). Devolve (N do conjunto depois da conversão, barras do conjunto, mensagem final). A N é a
    da conversão, que pode não ser a do Revit (a barra de outra dobra vira outro N). Confere que a mensagem e as
    camadas dizem o mesmo nº de barras: o conjunto sai da camada antiga e entra na nova."""
    alvo = acha_conjunto_a74(base, barra_revit)
    indice = INDICE_D10_A14 if alvo["layer"] != CAMADA_D10_A74 else INDICE_D12_5_A74
    antes = historico(base)
    camadas_antes = contagem_camadas_a74(base)
    abre_comando(base, COMANDO_EDITAR)
    time.sleep(0.5)
    entrada_comando(base, f"clique numa barra do conjunto convertido (N{n})", kind="entity", handle=alvo["handle"],
                    point=alvo["vertices"][0])
    titulo = f"TRSul: editar conjunto N{n}"
    if not espera_titulo(base, titulo, PRAZO_JANELA):
        raise Falha(f"a janela «{titulo}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"bitola={indice}")
    acao(base, "submit")
    msg = espera_texto(base, antes, TRECHOS_EDITAR_C3, PRAZO_PADRAO)
    fecha_janela_se_aberta(base)
    m = RESUMO_EDITAR_N_A74.search(msg)
    if not m:
        raise Falha(f"a edição da barra do Revit da N{n} sem o resumo do conjunto: {msg[:300]}")
    camadas_depois = contagem_camadas_a74(base)
    nova = CAMADA_D10_A74 if indice == INDICE_D10_A14 else CAMADA_D12_5_A74
    saiu = camadas_antes[alvo["layer"]] - camadas_depois[alvo["layer"]]
    entrou = camadas_depois[nova] - camadas_antes[nova]
    if saiu != int(m.group(2)) or entrou != int(m.group(2)):
        raise Falha(f"a edição da N{n} diz {m.group(2)} barras, e as camadas mudaram {saiu} (saíram) e {entrou} (entraram)")
    return m.group(1), int(m.group(2)), msg


def a74(base: Base, tmp: Path, ctx: dict) -> str:
    """A74 (Parte C3, só com ``TR_GABARITO_SFQ_IFC``, senão «pulado»): importa o SFQ, converte tudo, exporta o IFC do
    TRSul com as conversões (antes de editar) e edita a bitola de um conjunto da N59 e de um da N46. Uma edição
    desfeita com undo volta às barras de antes. Depois, importa esse IFC do TRSul: entram só as barras dos dois
    conjuntos editados (versão antiga, com o aviso de que o aço pode ter dobrado). Os «já estão iguais no desenho» são
    os outros da N59 (13 de 14) e da N46 (7 de 8), 20 no total: as outras 65 posições saem inteiras, pela conta de N. O
    corte em z = 3 refeito não dá erro. Total: 7.438 barras de conjunto e 256 na lista, mais as barras dos dois
    conjuntos editados."""
    caminho_sfq = os.environ.get(VAR_SFQ)
    if not caminho_sfq:
        raise Pulado(f"{VAR_SFQ} não definida")
    sfq = Path(caminho_sfq)
    if not sfq.is_file():
        raise Falha("o arquivo indicado por TR_GABARITO_SFQ_IFC não existe")
    novo(base)
    imp1, _ = importa_ifc(base, sfq)
    barras1, kg1 = resumo_importacao_c2(imp1)
    if barras1 != BARRAS_SFQ_C2 or abs(kg1 - PESO_SFQ_KG) > 0.005:
        raise Falha(f"a lista do SFQ deu {barras1} barras e {kg1} kg (esperado {BARRAS_SFQ_C2} e {PESO_SFQ_KG})")
    desenha_3d(base, "*")
    revit0 = barras_revit_c2(base)
    alvos = {}
    for n in N_EDITAR_A74:
        do_n = [b for b in revit0 if b["pos"] == n]
        if not do_n:
            raise Falha(f"o SFQ não tem barra do Revit da N{n}")
        alvos[n] = do_n[0]
    msg = converte_c2(base, None)
    conjuntos, _, kg_conv = resumo_converter_c2(msg, POSICOES_SFQ_CONV, BARRAS_SFQ_CONV)
    if conjuntos != CONJUNTOS_SFQ_CONV:
        raise Falha(f"{conjuntos} conjuntos (esperados {CONJUNTOS_SFQ_CONV}): {msg[:300]}")
    pasta = tmp / "a74"
    pasta.mkdir()
    ifc_trsul = pasta / "trsul-convertido.ifc"
    exporta_ifc(base, ifc_trsul)

    # Undo: uma edição desfeita volta às barras de antes (camada e vértices).
    antes_edicao = assinatura_conjuntos_a74(base)
    edita_bitola_a74(base, "59", alvos["59"])
    if assinatura_conjuntos_a74(base) == antes_edicao:
        raise Falha("a edição da bitola do conjunto N59 não mudou as barras")
    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)
    if assinatura_conjuntos_a74(base) != antes_edicao:
        raise Falha("o undo da edição do conjunto N59 não voltou às barras de antes")

    # As edições que valem: N59 e N46, depois da exportação.
    n_59, n59, msg_59 = edita_bitola_a74(base, "59", alvos["59"])
    n_46, n46, msg_46 = edita_bitola_a74(base, "46", alvos["46"])
    imp2, _ = importa_ifc(base, ifc_trsul)
    if not any(TRECHO_IGUAIS_A74 in linha for linha in imp2):
        raise Falha(f"a reimportação do IFC do TRSul não disse que os outros conjuntos «já estão iguais no desenho»: "
                    f"{imp2[-3:]}")
    aviso = next((linha for linha in imp2 if AVISO_DOBRO_A74 in linha), None)
    if aviso is None:
        raise Falha(f"a reimportação do IFC do TRSul não avisou do aço em dobro: {imp2[-3:]}")
    # O aviso cita a N que o IFC do TRSul dá à posição (a do Revit, N59 e N46); no registro, o conjunto editado pode ter
    # outro N depois da conversão (N69 na 1ª edição), e isso fica no relatório, não no aviso.
    for n in N_EDITAR_A74:
        if f"N{n}" not in aviso:
            raise Falha(f"o aviso não cita a N{n} do conjunto editado: «{aviso[:300]}»")
    barras_sobram, kg_sobra = resumo_importacao_c2(imp2)
    entram = barras_sobram - BARRAS_N61_SFQ
    if entram != n59 + n46:
        raise Falha(f"entraram {entram} barras de conjunto editado (esperadas {n59 + n46}: só as dos dois conjuntos "
                    f"editados; sobraram {barras_sobram} na lista)")
    conj_no_desenho = len(barras_conjunto_c2(base))
    if conj_no_desenho != BARRAS_SFQ_CONV:
        raise Falha(f"{conj_no_desenho} barras de conjunto depois da reimportação (esperadas {BARRAS_SFQ_CONV})")

    a, b, insercao = janela_do_modelo_sfq(base)
    final1, _, _ = monta_corte(base, "P4", a, b, insercao, tipo="1", escala="50", cota_planta=COTA_PLANO_SFQ)
    if not RESUMO_CORTE.search(final1):
        raise Falha(f"o corte do SFQ depois da edição não foi desenhado: {final1[:300]}")
    final2, _ = refaz_corte(base, "Todos")
    if not RESUMO_REFEITO.search(final2):
        raise Falha(f"o corte refeito depois da edição deu erro: {final2[:300]}")
    linha_iguais = next((linha for linha in imp2 if TRECHO_IGUAIS_A74 in linha), "")
    return (f"SFQ: exporta o IFC do TRSul depois de converter; undo de uma edição volta às barras; edita o conjunto da "
            f"N59 (registro N{n_59}, {n59} barras) e o da N46 (registro N{n_46}, {n46} barras); reimporta: entram {entram} "
            f"barras (só as dos dois) com o aviso «{AVISO_DOBRO_A74}» e «{linha_iguais.strip()}»; "
            f"{conj_no_desenho} barras de conjunto + {barras_sobram} na lista; kg da lista {kg_sobra:.2f}; corte z = 3 refeito sem erro ({RESUMO_REFEITO.search(final2).group(1)} chamadas)")


CASOS: list[tuple[str, str, Callable[[Base, Path, dict], str]]] = [
    ("A1", "TRS_ARMADURAIFC com o sintético: lista importada, avisos do B5 e tempo", a1),
    ("A2", "salvar em .dwg, reabrir, pilar BIM e TRS_EXPORTARIFC: 5 IFCSWEPTDISKSOLID( e IFCMAPCONVERSION(", a2),
    ("A3", "SFQ: importar em menos de 20 s, exportar, salvar, reabrir e exportar de novo: 7694 nas duas, sem perda", a3),
    ("A4", "TRS_ARMADURA3D * no sintético: uma Polyline3D por barra em ARM_<bitola>, vértices e XDATA da N4 "
           "conferidos; N1 troca (não soma); undo", a4),
    ("A5", "SFQ: TRS_ARMADURA3D * com 7694 Polyline3D em menos de 20 s", a5),
    ("A6", "TRS_ARMADURACORTE no sintético: um Hatch por ponto, textos de chamada e título, nome repetido e janela "
           "sem área dão erro, undo desfaz tudo", a6),
    ("A7", "mover um texto de chamada pela automação e TRS_ARMADURACORTEREFAZER: a posição fica", a7),
    ("A8", "SFQ: planta z = 3, escala 50, 203 a 205 chamadas em menos de 20 s; salvar, reabrir e refazer Todos",
     a8),
    ("A9", "TRS_BARRA por cotas (modo=1; U, CA-50, Ø12,5, 56/394/56) no ponto (10; 20): C = 500,28 cm, 1 Polyline3D "
           "ARM_12.5 com 22 vértices e XDATA CONJUNTO; undo apaga", a9),
    ("A10", "TRS_BARRA no contorno (modo=0), anti-horário (elevação 0) e horário (elevação 2), cada um num desenho novo: "
            "U, Ø12,5, 56/_/56, cobrimento 5, peça 3, espaçamento 15, clique (4,02; 0,15); 21 Polyline3D CONJUNTO, z, "
            "vértices e C = 126,28 cm conferidos, sem aviso", a10),
    ("A11", "sobre o desenho horário da A10: TRS_LISTAFERROS (N1, 12.5, 21, 126 na mesma linha); TRS_CONJUNTOAPAGAR pela "
            "seleção de uma barra apaga as 21 e deixa o contorno; undo traz as 21; entities_delete das 21 faz a lista "
            "avisar 0 no desenho; apagar com seleção limpa tira o conjunto sem barras; lista diz que não há lista", a11),
    ("A12", "TRS_BARRA em corte vertical (plano 1, cota 102,5, polilinha de elevação 7 ignorada) com R, A e B: 21 "
            "Polyline3D CONJUNTO na posição real (y 7000003,39; z 102,55625 e 102,74375; x de 649997,05625 a "
            "649999,94375); depois plano 2 (mesma referência) com uma Reta: N2 com 2 vértices; num desenho novo, plano 2 "
            "sem referência: erro «este desenho ainda não tem referência» e nenhuma barra", a12),
    ("A13", "desenho novo com o contorno do A10 (21 barras); entities_delete de 5, copy de 2 (0; 1; 0) e move de 1 "
            "(0; 0; 3): 18; TRS_CONJUNTOSINCRONIZAR sem seleção: 1 conjunto(s) redesenhado(s), 21 barra(s), z e y "
            "conferidos; undo volta às 18; com ARM_12.5 travada, 0 redesenhado(s) e as 18 intactas", a13),
    ("A14", "TRS_CONJUNTOEDITAR no contorno do A10 (21 barras, N1): espacamento=10 -> 30 barras em ARM_12.5, passo "
            "0,0995689655, pontas em x 3,39; bitola Ø10 -> 30 em ARM_10.0, z 0,055 a 2,945; vértices 1 e 2 em x 5 e "
            "edição sem mudança -> pontas em x 4,39; undo -> 3,39 e TRS_LISTAFERROS com N1, Ø10 e 30; f) formato L "
            "(a vazio, b 20) -> igual a um lançamento novo de L com o mesmo clique; g) volta a U -> x 3,39; h) vértice "
            "a mais no contorno -> erro de lados mudou, barras intactas; clique na polilinha do contorno -> «não é barra "
            "de conjunto», nada muda; i) estribo no trapézio com cobrimento 3: edição sem mudança e com cobrimento "
            "4 e volta a 3 dão os vértices do lançamento", a14),
    ("A15", "TRS_MALHA em planta na A1: ponto a ponto contra a A1 (±1e-5 m); com abertura e círculo r 0,4 fora dela: "
            "igual ao polígono de 36 lados; z das faces 12,55 e 12,75; N1 a N6 na lista; salvar, reabrir e a lista se "
            "repete", a15),
    ("A16", "TRS_MALHA vertical da A2 (A1 deslocada (50; 30), R, A (100; 200), B (100,6; 200,8), cota 50): ponto a "
            "ponto contra a A2 e referência no fim da mensagem; «mesma referência» no mesmo desenho dá a A2 de novo; "
            "laje 20 × 4 com traspasse 70: 310 barras em 10 conjuntos e 27 emendas por face", a16),
    ("A17", "A1 com «Escolher de novo» e a abertura: 148; depois só OK: 148; TRS_MALHAEDITAR com espacamento2=25 "
            "(direção 1 igual), undo; vértices em x 7 e edição; TRS_MALHAAPAGAR apaga a malha inteira; undo traz de "
            "volta", a17),
    ("A18", "concreto sintético sem lista de barras (sem SFQ): corte K1 em planta com contorno de 4 peças, a linha "
            "«sem lista de armaduras» e 5 polilinhas fechadas em ARM_CORTE_CONCRETO; pilar BIM e refazer não diminuem; "
            "corte K2 sobre o pilar com contorno ≥ 1 peça; move de 50 m e refaz com o concreto junto; undo confere os "
            "handles; salvar, reabrir e refazer Todos com a mesma quantidade e os mesmos primeiros vértices", a18),
    ("A19", "SFQ: importar o concreto em menos de 20 s, corte em planta z = 3 com contorno de 10 a 20 peças e 203 a 205 "
            "chamadas em menos de 20 s; salvar, reabrir e refazer Todos com o mesmo contorno", a19),
    ("A20", "desenho só com a malha A1 (sem peça BIM) e nome vazio: exporta; uma IFCREINFORCINGBAR por conjunto da "
            "malha, nenhum IFCELEMENTASSEMBLY, mensagem com «sem peça»", a20),
    ("A21", "TRS_BARRA com o nome «BL-1» (sem peça BIM com esse nome): um IFCELEMENTASSEMBLY 'BL-1' com a barra "
            "agregada a ele", a21),
    ("A22", "laje BIM L1 (6 × 4 m, cota 13, espessura 1) e a malha A1 dentro dela, nome vazio: todas as barras em "
            "IFCRELAGGREGATES com pai a IFCSLAB, mensagem com «pela posição»", a22),
    ("A23", "sobre a A22: TRS_MALHAEDITAR sem mudança (IFC igual, sem GUIDs, números e carimbos); depois o nome «L1»: "
            "mensagem com «pelo nome»", a23),
    ("A24", "desenho novo com TRS_ARMADURAIFC do IFC da A22 e TRS_LISTAFERROS: o quadro é o da A22", a24),
    ("A25", "no desenho da A24, TRS_BARRA no contorno; «Só as lançadas no TRSul» dá 1 IFCREINFORCINGBAR; «Todas» dá "
            "as importadas mais 1", a25),
    ("A26", "desenho com laje, TRS_BARRA, avulsa e malha A1 na laje: exportar e importar o próprio IFC: posições já "
            "lançadas (barra e malha), a avulsa absorvida avisada, sem dobrar o aço, e o quadro igual (texto, posição "
            "e peso)", a26),
    ("A27", "desenho com a lista sintética do A1 e um TRS_BARRA no contorno: «Só as lançadas no TRSul» (1 barra), "
            "reimportar o próprio arquivo: «Nada novo a importar» e o quadro igual", a27),
    ("A28", "pilar P1 padrão: TRS_ARMAR pelo clique: 3 conjuntos (21 + 2 + 2), 25 barras dentro da caixa de 3 cm, topo das "
            "longitudinais em 2,97; rearmar numa barra com long_n 3 e espera 40: 27 barras, topo 3,40, sem handle antigo; undo "
            "volta às 25; TRS_ARMARAPAGAR com o pilar selecionado: 0 barras, o sólido fica; undo traz tudo", a28),
    ("A29", "pilar com long_n 3 e estribo_esp 12 (32 barras), salvar, reabrir a cópia; TRS_ARMAR no pilar: janela «rearmar» "
            "com long_n 3 e estribo_esp 12 no state; enviada sem mudança: mesmos vértices e 32 barras", a29),
    ("A30", "viga V1, laje L1 e muro M1 armados com os padrões: barras dentro da caixa de cada peça encolhida do cobrimento "
            "(3, 3 e 4 cm); V1 com 3 conjuntos e 39 barras (34 + 3 + 2); TRS_LISTAFERROS com a coluna QUANT. somando as barras; IFC com todos "
            "pelo nome e nenhum sem peça", a30),
    ("A31", "sapata S1 com pilar P1 sobre ela (armado com long_n 3): TRS_ARMAR na sapata com arranque «Sim», p_n 3 e o "
            "aviso «arranque preenchido»; barras até 1,30 m (topo 0,70 + 0,60); rearmar uma peça não muda a outra; "
            "TRS_ARMARAPAGAR na sapata deixa as 27 do pilar", a31),
    ("A32", "recusas: clique numa linha dá erro e nada muda; pilar circular dá «Pilar Circular ainda não tem armação padrão» "
            "sem janela; TRS_CONJUNTOEDITAR numa barra de armação manda usar TRS_ARMAR; salvar, reabrir e undo sem nada "
            "feito mantém as 25 barras", a32),
    ("A33", "avisos de detalhamento (Parte 1B): pilar com estribo a cada 23,4 cm e frase final; brita 38 com aviso e "
            "brita 0 recusada sem mexer no desenho; sapata S2 de 0,90 recusada com pontas dobradas e aceita com retas", a33),
    ("A34", "traspasse calculado (Parte 2B): laje com «Ø10 68 cm», digitado 60 com fck 30 e aviso, fck 91 recusado com os "
            "handles iguais, traspasse 0; malha 20 × 4 com 76 cm e a edição com aviso de 76 cm", a34),
    ("A40", "três pilares pela pré-seleção: janela «armar 3 pilares» sem clique, 75 barras (25 na caixa de cada), seleção "
            "vazia; undo tira as 75; refazer, salvar e reabrir: 75; clique em P2 abre «rearmar pilar P2»", a40),
    ("A41", "sem pré-seleção: Enter durante o clique, duas ações de seleção e Enter abrem a janela dos 3; estribo 12 troca "
            "as 75 por 90 (sem handle antigo); cancel de nova janela não muda nada", a41),
    ("A42", "P1, P2 e P3 de 0,50 m: 2 armados e «1 não armada (P3)», P3 selecionado; TRS_ARMAR logo depois abre a janela "
            "de P3 ou recusa citando P3, sem clique; pilar + sapata: «mistura tipos», nada muda", a42),
    ("A43", "duas sapatas com arranque «Sim» (S1 sobre P1 armado, S2 sobre P2 sem armação): arranques de S1 nas posições "
            "de P1 (um Ø para dentro) e topo 1,30, S2 com as digitadas, aviso B cita só S2; clique em S1 mostra p_n 3; seleção de todos os "
            "handles medida", a43),
    ("A50", "TRS_ARMADURAIFC de um IFC gerado (pilar, viga, parede com janela, laje em L; UTM) e TRS_CONCRETO3D: "
            "S = 54 e V = 12 linhas pela conta das medidas; rodar de novo não duplica; um undo volta", a50),
    ("A51", "TRS_ARMAR na aresta do pilar: título e barras dentro da caixa encolhida de 3 cm; na viga, trocar «Receita» "
            "para parede abre a janela da parede sem gravar; rearmar de volta a viga tira a armação de parede; dois undos", a51),
    ("A52", "parede com janela (placa): nenhuma barra cruza o vão (amostragem de 5 cm), barras dos dois lados; com a "
            "face −Y desligada, todas do lado +Y; TRS_ARMARAPAGAR pela aresta tira só a parede", a52),
    ("A53", "salvar e reabrir, rearmar pela barra (estribo guardado aparece; cobrimento trocado); IFC renumerado: aresta "
            "antiga dá «não confere»; TRS_CONCRETO3D de novo, aviso de outro número, o total de barras não dobra e "
            "o número novo fica gravado; pilar aumentado e renumerado rearma sem dobrar; exportação com o grupo «Pilar P1»", a53),
    ("A54", "só com TR_GABARITO_SFQ_IFC (IFC do cliente, nada dele na saída): importar e TRS_CONCRETO3D em menos de 20 s "
            "com 2 200 arestas; armar uma laje, uma placa com vão (nenhuma barra no vão) e uma parede; seleção de tudo e TRS_ARMARAPAGAR em "
            "menos de 20 s, 0 barras depois", a54),
    ("A60", "TRS_ARMADURAPRANCHA P1 A1 com PDF no sintético de 2 cortes: 2 viewports, layouts TRS-ARM-P1-01, PDF "
            "%PDF-, cores ARM_CORTE_* iguais, undo tira layouts e viewports", a60),
    ("A61", "mover um viewport 12 mm e -7 mm, refazer «Todas» (fica), salvar, reabrir e refazer de novo (mesma "
            "contagem); TRS_ARMADURAPRANCHAAPAGAR tira layouts e viewports e deixa os cortes", a61),
    ("A62", "só com TR_GABARITO_SFQ_IFC: planta z = 3 do modelo inteiro, prancha P1 A1 com PDF e P2 A3, cada uma "
            "em menos de 30 s", a62),
    ("A63", "TRS_ARMADURAPRANCHA pelo clique no pilar P1 armado, tudo no padrão: formato Automático, PDF, um viewport "
            "por corte, cortes no Model à direita; um undo tira folhas, cortes e registro", a63),
    ("A64", "dois pilares de 0,5 m: prancha de P1 pela barra; rearmar P1 (long_n 3) e REFAZER «Todas» mudam a folha; "
            "armar P2 não muda a folha de P1", a64),
    ("A65", "pilar do Revit (IFC do A50): prancha pelo clique na aresta, salvar e reabrir, REFAZER «Todas» sem "
            "mudança", a65),
    ("A66", "dois cortes do sintético: formato A2 escolhido (594 × 420 mm no layout e no PDF) e Automático (menor "
            "folha que serve)", a66),
    ("A67", "três peças BIM armadas (sapata S1, muro M1, laje L1): prancha de cada uma pelo clique, Automático, uma "
            "folha cada, um viewport por corte, nenhum «agora pede»; PDFs", a67),
    ("A68", "com a folha Layout1 ativa, TRS_ARMADURACORTE recusa e não muda o desenho; no Model o corte sai", a68),
    ("A69", "TRS_BARRA Livre (polilinha aberta de 5 lados, Ø20, peça 1 m, quantidade 4) em corte vertical: 4 barras em "
            "ARM_20.0, «4 × Livre Ø20», cotas 33 × 179 × 70 × 76 × 265 cm e C = 599,55 cm, pontas a 1e-6 m da conta do "
            "protótipo; edição depois de mover o último vértice (287 cm, C = 621,55 cm); recusas: polilinha fechada, gancho "
            "e «por cotas», sem barra nova", a69),
    ("A70", "TRS_ARMADURACONVERTER no IFC sintético: converte a posição de uma barra com barras a 1 mm e N iguais; undo e redo; reimporta sem mudar o quadro; TRS_CONJUNTOAPAGAR e reimporta: a posição volta do Revit", a70),
    ("A71", "SFQ (só com TR_GABARITO_SFQ_IFC): TRS_ARMADURACONVERTER em todas as posições: 66 posições, 546 conjuntos, 7.438 barras; 7.694 barras e 41.591,30 kg; corte z = 3 antes (203 a 205 chamadas) e depois (+12 a +16) com os mesmos pontos e a soma por N; salva, reabre e reimporta", a71),
    ("A72", "TRS_CONJUNTOEDITAR no convertido N4 (sobre a A70): sem mudança igual; espaçamento e bitola, cada um desfeito com undo; reimporta e a barra do Revit não volta", a72),
    ("A73", "SFQ (só com TR_GABARITO_SFQ_IFC): exporta o IFC do TRSul antes de converter, converte tudo e importa esse IFC: 7.694 barras e 41.591,30 kg", a73),
    ("A74", "SFQ (só com TR_GABARITO_SFQ_IFC): exporta o IFC do TRSul depois de converter; undo de uma edição volta às barras; edita a bitola de um conjunto da N59 e um da N46; reimporta o IFC do TRSul: entram só as barras desses dois, com o aviso, e os outros dizem «já estão iguais no desenho»; corte z = 3 refeito sem erro", a74),
]


def rodar(bin_base: Path, lib: Path, tempo: float, guardar_ifc: Path | None = None,
          validar_ifc: bool = False, casos: frozenset[str] | None = None,
          guardar_pranchas: Path | None = None) -> int:
    global GUARDAR_IFC, GUARDAR_PRANCHAS
    GUARDAR_IFC = guardar_ifc
    GUARDAR_PRANCHAS = guardar_pranchas
    falhas = 0
    sfq = os.environ.get(VAR_SFQ) or None
    with tempfile.TemporaryDirectory(prefix="trs_armaduras_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        base = None
        ctx: dict = {}
        try:
            base = Base(bin_base, lib, tmp, stderr_path, tempo)
            for codigo, descricao, caso in CASOS:
                if casos is not None and codigo not in casos:
                    continue
                limpa_comando(base)
                try:
                    detalhe = caso(base, tmp, ctx)
                    fecha_janela_se_aberta(base)  # caso «ok» não deixa janela: a limpeza a fecharia calada
                    print(f"{codigo} ok: {descricao}. Evidência: {censura(detalhe, sfq)}")
                except Pulado as motivo:
                    print(f"{codigo} pulado: {descricao}. Motivo: {motivo}")
                except Falha as erro:
                    falhas += 1
                    print(f"{codigo} FALHOU: {descricao}. Motivo: {censura(str(erro), sfq)}")
            if not validar_ifc:
                print("validador não rodado: sem --validar-ifc (o roteiro não importa o IfcOpenShell)")
            elif not valida_ifc_5b(sfq):
                falhas += 1
                print("validador: FALHOU (ver a saída acima)")
        except Interrompido as erro:
            print(f"roteiro interrompido: {censura(str(erro), sfq)}", file=sys.stderr)
            falhas += 1
        finally:
            if base is not None:
                base.fecha()
            if stderr_path.exists() and falhas:
                ultimas = stderr_path.read_text(encoding="utf-8", errors="replace").splitlines()[-40:]
                print("--- últimas 40 linhas do stderr da base ---", file=sys.stderr)
                for linha in ultimas:
                    print(censura(linha, sfq), file=sys.stderr)
    return 0 if falhas == 0 else 1


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Integração do TRS_ARMADURAIFC e da exportação IFC das armaduras.")
    parser.add_argument("--bin", required=True, help="executável da base (OpenCADStudio)")
    parser.add_argument("--lib", required=True, help="biblioteca libtrsul_civil_plugin.so")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo por resposta da base, em segundos (padrão 60)")
    parser.add_argument("--guardar-ifc", type=Path, default=None,
                        help="pasta onde copiar os .ifc dos casos A20 a A27, da A30 e da A53 (para o validador à mão)")
    parser.add_argument("--validar-ifc", action="store_true",
                        help="roda scripts/validar_ifc.py nos .ifc dos casos A20 a A27, da A30 e da A53 (importa o IfcOpenShell)")
    parser.add_argument("--guardar-pranchas", type=Path, default=None,
                        help="pasta onde copiar o .dwg e o .pdf dos casos A60 e A62 (para olhar à mão)")
    parser.add_argument("--casos", default=None,
                        help="códigos dos casos a rodar, separados por vírgula (ex.: A28,A40); padrão: todos")
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    casos = None
    if args.casos:
        casos = frozenset(c.strip().upper() for c in args.casos.split(",") if c.strip())
        conhecidos = {codigo for codigo, _, _ in CASOS}
        if not casos or casos - conhecidos:
            print(f"ERRO: casos desconhecidos: {sorted(casos - conhecidos)}", file=sys.stderr)
            return 1
    for caminho in (bin_base, lib, EIXOS_IFC, PLUGIN_TOML):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    return rodar(bin_base, lib, args.tempo, args.guardar_ifc, args.validar_ifc, casos, args.guardar_pranchas)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

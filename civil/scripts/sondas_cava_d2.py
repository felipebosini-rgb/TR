#!/usr/bin/env python3
"""Roteiro de prova de fumaça da D2 (cava, comando ``TRS_CAVA``) no CAD, pelo ``--serve``.

Molde: ``sondas_cava.py`` (mesmo protocolo: ``protocol``/``request_id`` no envelope, ``start``,
``input``, ``action``, ``cancel``, ``state`` e ``history`` com ``client_id``). Não entra no ``ci.sh``.
Roda com a biblioteca compilada com ``--features sondas`` e ``CARGO_TARGET_DIR`` à parte::

    python3 -I scripts/sondas_cava_d2.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \\
        --saida <arquivo.txt> [--tempo 60]

Passos (cada um imprime PASSA ou FALHA com o motivo; saída diferente de zero se algum falhar, se
faltar algum passo, ou se a conversa com a base se perder):

* F1 desenho novo e ``LANDXMLIMPORT`` de um LandXML plano (superfície ``TN``, quadrado
  (-50,-50)-(150,150), cota 0, dois triângulos). Guarda o handle de ``TN``;
* F2 ``TRS_SONDA_CAVA_D2CRIA``, seleção da polilinha ``P1`` e ``TRS_CAVA`` com a janela enviada
  sem editar nada (a linha vem da pré-seleção, cota -5);
* F3 confere a mensagem de gravação (corte total 1879,410 m³), 2 superfícies AECC, e que a camada
  ``TRS-CAVA`` tem entidades (> 0) e nenhuma ``3D Face`` (o tipo que a ``query`` devolve);
* F7 um ``undo`` logo depois da primeira criação: a camada ``TRS-CAVA`` fica sem entidades, só
  ``TN`` sobra entre as AECC (o mesmo handle de F1), e o ``TRS_CAVA`` seguinte abre a janela de cava
  nova (sem a escolha). Depois refaz a criação (F2) para seguir com o roteiro;
* F4 ``TRS_CAVA`` de novo, escolhe «Cava 1» e envia: nada duplica (contagem por tipo e total iguais,
  ``TN`` no mesmo handle);
* F5 ``TRS_CAVA`` com a caixa ``refazer`` marcada: clique na polilinha ``P1``; confere a mensagem e a
  contagem por tipo (nada duplica);
* F6 igual a F5, mas clicando a ``Line`` (``L1``): mensagem «…é uma Line; use polilinha fechada» e
  os CONJUNTOS de handles da camada e das AECC não mudam;
* F8 (I-2, M-n4) ``P1`` e ``P2`` selecionadas junto com o contorno desenhado pela cava: a janela tem duas
  linhas, «1» (o contorno gravado, cota −5) e «S1» (a pré-seleção P2, cota −2); a janela é cancelada, sem
  gravar, para o F9 continuar conferindo a cava de 1 patamar;
* F9 ``save`` num arquivo temporário, ``open``, ``TRS_CAVA`` na «Cava 1» sem refazer: a mesma
  mensagem com 1879,410 m³ e nenhum aviso «não existe mais».

Limitações da automação (registradas, não inventadas): o XRecord ``CAVA_01`` não tem consulta
própria, então a gravação é confirmada pela mensagem ``gravada em CAVA_01``. O ``undo`` responde a
contagem do DOCUMENTO depois do undo, não o que foi desfeito; por isso F7 confere a camada e as AECC
pelos handles, não pelo ``total`` da resposta.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True  # não deixa ``__pycache__`` em civil/scripts

import argparse
import json
import os
import queue
import re
import shutil
import subprocess
import tempfile
import threading
import time
from collections import Counter
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
PRAZO_PADRAO = 60.0
PRAZO_S3 = 900.0  # o LANDXMLIMPORT pode passar de um minuto
PRAZO_ENCERRAR = 10
CLIENTE = "sonda-cava-d2"
SEM_PRAZO = object()
PASSOS_ESPERADOS = 9  # F1, F2, F3, F4, F5, F6, F7, F8, F9
linhas_saida: list[str] = []
achados: dict[str, str] = {}
RE_CRIA = re.compile(r"TRS_SONDA cava D2CRIA (.+?) handle=([0-9A-Fa-f]+|NULL)")
CORTE_ESPERADO = "corte total 1879,410 m³"
RESULTADOS: list[tuple[str, bool]] = []


class Interrompido(Exception):
    """A conversa com a base se perdeu; os passos seguintes não seriam confiáveis."""


def registra(texto: str = "") -> None:
    print(texto, flush=True)
    linhas_saida.append(texto)


def verifica(passo: str, ok: bool, motivo: str) -> bool:
    """Imprime PASSA ou FALHA do passo e guarda para o resumo final."""
    registra(f"== {passo}: {'PASSA' if ok else 'FALHA'} - {motivo}")
    RESULTADOS.append((passo, ok))
    return ok


class Base:
    """Um processo ``--serve`` com a biblioteca das sondas embarcada (como no molde)."""

    def __init__(self, bin_base: Path, lib: Path, tmp: Path, stderr_path: Path, tempo: float):
        pasta = tmp / "plugins" / "br.trsul.civil"
        pasta.mkdir(parents=True)
        shutil.copyfile(PLUGIN_TOML, pasta / "plugin.toml")
        shutil.copyfile(lib, pasta / lib.name)
        home = tmp / "home"
        home.mkdir(exist_ok=True)
        self.tempo = tempo
        env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(home / ".config"),
                   OCS_BUNDLED_PLUGINS_DIR=str(tmp / "plugins"), SCRIPTCOMMANDS="1")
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

    def pede(self, rotulo: str, req: dict, envelope: bool = False,
             prazo: float | None = None) -> dict:
        """Envia ``req``, imprime a resposta completa e o tempo; devolve a resposta JSON."""
        if prazo is None:
            prazo = self.tempo
        if envelope:
            self._n += 1
            req = {"protocol": 1, "request_id": f"c{self._n}", **req}
        registra(f"\n>> [{rotulo}] {json.dumps(req, ensure_ascii=False)}")
        inicio = time.monotonic()
        try:
            self._proc.stdin.write(json.dumps(req, ensure_ascii=False) + "\n")  # type: ignore[union-attr]
            self._proc.stdin.flush()  # type: ignore[union-attr]
        except (BrokenPipeError, OSError) as erro:
            registra(f"   ERRO ao enviar: {erro}")
            raise Interrompido(f"{rotulo}: não foi possível enviar ({erro})") from erro
        prazo_fim = inicio + prazo
        while True:
            restante = max(prazo_fim - time.monotonic(), 0.0)
            linha = self._proxima(restante)
            if linha is None:
                registra(f"   SEM RESPOSTA: o processo saiu (código {self._proc.poll()})")
                raise Interrompido(f"{rotulo}: o processo da base saiu (código {self._proc.poll()})")
            if linha is SEM_PRAZO:
                registra(f"   SEM RESPOSTA em {prazo:g} s (prazo do roteiro)")
                raise Interrompido(f"{rotulo}: sem resposta em {prazo:g} s")
            registra(f"   tempo: {time.monotonic() - inicio:.3f} s")
            try:
                resposta = json.loads(linha)
            except json.JSONDecodeError:
                registra(f"   linha não JSON: {linha.strip()[:500]}")
                if time.monotonic() >= prazo_fim:
                    raise Interrompido(f"{rotulo}: linha que não é JSON até o prazo")
                continue
            registra("   resposta: " + json.dumps(resposta, ensure_ascii=False))
            return resposta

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


def novas(antes: list[str], depois: list[str]) -> list[str]:
    """Linhas de ``depois`` que não estavam em ``antes`` (sobreposição do fim de ``antes``)."""
    for k in range(len(antes) + 1):
        resto = antes[k:]
        if depois[: len(resto)] == resto:
            return depois[len(resto):]
    return depois


def procura_chave(dado, chave: str):
    """Primeiro valor de ``chave`` em qualquer nível de ``dado`` (lista ou dicionário)."""
    if isinstance(dado, dict):
        if chave in dado:
            return dado[chave]
        for v in dado.values():
            achado = procura_chave(v, chave)
            if achado is not None:
                return achado
    elif isinstance(dado, list):
        for v in dado:
            achado = procura_chave(v, chave)
            if achado is not None:
                return achado
    return None


def historico(base: Base) -> list[str]:
    resposta = base.pede("history", {"op": "history"}, envelope=True)
    return [str(e.get("text", "")) for e in resposta.get("entries", [])]


ultimo_hist: list[str] = []


def sincroniza(base: Base) -> None:
    """Marca o histórico atual como já visto."""
    global ultimo_hist
    ultimo_hist = historico(base)


def textos_novos(base: Base, rotulo: str) -> list[str]:
    """Mensagens do ``history`` que chegaram desde a última leitura; imprime as ``TRS_CAVA``/``TRS_SONDA``."""
    global ultimo_hist
    depois = historico(base)
    novos = novas(ultimo_hist, depois)
    ultimo_hist = depois
    registra(f"   mensagens novas ({rotulo}):")
    mostradas = [t for t in novos if "TRS_CAVA" in t or "TRS_SONDA" in t or "aviso" in t]
    for texto in mostradas or ["(nenhuma)"]:
        registra(f"   {texto}")
    return novos


def novo(base: Base) -> None:
    base.pede("new", {"op": "new"})


def roda(base: Base, rotulo: str, comando: str, prazo: float | None = None) -> list[str]:
    """``run`` do comando; devolve as mensagens novas do ``history``."""
    sincroniza(base)
    base.pede(f"run {rotulo}", {"op": "run", "cmd": comando}, prazo=prazo)
    time.sleep(0.5)
    return textos_novos(base, rotulo)


def estado(base: Base, rotulo: str) -> list:
    """``state`` com envelope; devolve ``accepts`` do comando (lista vazia se não há)."""
    resposta = base.pede(rotulo, {"op": "state"}, envelope=True) or {}
    aceita = procura_chave(resposta, "accepts")
    registra(f"   accepts ({rotulo}): {json.dumps(aceita, ensure_ascii=False)}")
    return aceita if isinstance(aceita, list) else []


def janela_aberta(base: Base, rotulo: str) -> dict | None:
    """Título e tabela da janela de plugin aberta (``plugin_dialog`` do ``state``); ``None`` se não há."""
    st = base.pede(rotulo, {"op": "state"}, envelope=True) or {}
    dlg = procura_chave(st, "plugin_dialog")
    if not isinstance(dlg, dict):
        registra(f"   janela ({rotulo}): nenhuma")
        return None
    tabela = None
    for linha in dlg.get("rows", []):
        for c in linha.get("controls", []):
            if "Table" in c:
                tabela = c["Table"].get("rows")
    registra(f"   janela ({rotulo}): título={dlg.get('title')!r} tabela={tabela}")
    return {"titulo": dlg.get("title"), "tabela": tabela}


def doc_id(base: Base) -> int | None:
    estado_bruto = base.pede("state (document_id)", {"op": "state"}, envelope=True) or {}
    doc = procura_chave(estado_bruto, "document_id")
    return doc if isinstance(doc, int) else None


def com_doc(base: Base, req: dict) -> dict:
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    return req


def inicia(base: Base, cmd: str) -> None:
    base.pede(f"start {cmd}", com_doc(base, {"op": "start", "cmd": cmd, "client_id": CLIENTE}),
              envelope=True)


def acao(base: Base, rotulo: str, valor: str) -> dict:
    """``action plugin_dialog`` com o ``client_id`` do ``start``."""
    req = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
    return base.pede(f"{rotulo} (cliente {CLIENTE})", com_doc(base, req), envelope=True)


def cancela(base: Base, rotulo: str) -> dict:
    req = {"op": "cancel", "client_id": CLIENTE}
    return base.pede(rotulo, com_doc(base, req), envelope=True)


def entrada(base: Base, rotulo: str, **campos) -> dict:
    """``input`` com envelope e ``client_id``. ``campos``: ``kind`` e o que o tipo pede."""
    req = {"op": "input", "client_id": CLIENTE, **campos}
    return base.pede(rotulo, com_doc(base, req), envelope=True)


def aecc_handles(base: Base, rotulo: str) -> list[str]:
    """Handles das superfícies AECC no desenho (``query`` por entidades estendidas)."""
    time.sleep(1)  # o LANDXMLIMPORT pode terminar depois da resposta
    resposta = base.pede(f"AECC ({rotulo})",
                         {"op": "query", "type": "Extended Entity", "limit": 1000}) or {}
    hs = [str(e.get("handle")) for e in resposta.get("entities", [])
          if e.get("class") == "AECC_TIN_SURFACE"]
    registra(f"   AECC ({rotulo}): {len(hs)} handles={hs}")
    return hs


def camada_ents(base: Base, rotulo: str) -> list[dict]:
    """Entidades da camada ``TRS-CAVA`` (handle e tipo como a ``query`` devolve)."""
    resposta = base.pede(f"camada TRS-CAVA ({rotulo})",
                         {"op": "query", "layer": "TRS-CAVA", "limit": 5000}) or {}
    ents = resposta.get("entities", [])
    registra(f"   TRS-CAVA ({rotulo}): {len(ents)} entidades; tipos={dict(tipos(ents))}")
    return ents


def tipos(ents: list[dict]) -> Counter:
    """Contagem por tipo (``type`` da ``query``)."""
    return Counter(str(e.get("type")) for e in ents)


def conjunto(ents: list[dict]) -> list[str]:
    """Handles ordenados de uma lista de entidades."""
    return sorted(str(e.get("handle")) for e in ents)


def faces_3d(ents: list[dict]) -> int | None:
    """Faces 3D entre as entidades da camada. ``None`` se a lista é vazia ou se alguma entidade
    não traz o tipo (a conferência não pode passar em silêncio)."""
    if not ents or not all("type" in e for e in ents):
        return None
    return sum(1 for e in ents if e.get("type") == "3D Face")


def total_de_entidades(base: Base, rotulo: str) -> int | None:
    """Número de entidades do desenho (``query`` sem filtro); ``None`` se a resposta não traz ``count``."""
    resposta = base.pede(f"total ({rotulo})", {"op": "query", "limit": 1000}) or {}
    n = resposta.get("count")
    registra(f"   total de entidades ({rotulo}): {n}")
    return n if isinstance(n, int) else None


def fotografia(base: Base, rotulo: str) -> dict:
    """Camada TRS-CAVA, AECC e total do desenho, para comparar antes e depois de um passo."""
    ents = camada_ents(base, rotulo)
    return {"camada": ents, "aecc": aecc_handles(base, rotulo),
            "total": total_de_entidades(base, rotulo)}


def escreve_landxml_plano(pasta: Path) -> Path:
    """LandXML com uma TIN plana «TN» (cota 0) de quadrado (-50,-50)-(150,150), dois triângulos."""
    pontos = [(-50, -50), (150, -50), (150, 150), (-50, 150)]
    pnts = "".join(
        f'<P id="{i + 1}">{y} {x} 0</P>' for i, (x, y) in enumerate(pontos)
    )
    arquivo = pasta / "terreno_plano_d2.xml"
    arquivo.write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<LandXML xmlns="http://www.landxml.org/schema/LandXML-1.2" version="1.2">\n'
        '<Surfaces><Surface name="TN"><Definition surfType="TIN">'
        f"<Pnts>{pnts}</Pnts><Faces><F>1 2 3</F><F>1 3 4</F></Faces>"
        "</Definition></Surface></Surfaces>\n</LandXML>\n",
        encoding="utf-8",
    )
    return arquivo


def abre_cava(base: Base, rotulo: str, escolhe: str | None = None,
              refazer: bool = False) -> tuple[list[str], dict | None]:
    """``TRS_CAVA`` até a gravação. Com ``escolhe``, a janela «cavas do desenho» recebe a escolha e
    um envio (ela abre a janela de parâmetros da cava, que só grava com um segundo envio). Com
    ``refazer``, marca a caixa na janela de parâmetros antes do envio. Devolve as mensagens novas e a
    janela de parâmetros vista logo depois da escolha (``None`` sem escolha)."""
    sincroniza(base)
    inicia(base, "TRS_CAVA")
    janela = None
    if escolhe is not None:
        acao(base, f"{rotulo} escolhe «{escolhe}»", f"cava={escolhe}")
        time.sleep(1)
        acao(base, f"{rotulo} envia a escolha", "submit")
        time.sleep(1)
        janela = janela_aberta(base, f"{rotulo} janela de parâmetros")
    if refazer:
        acao(base, f"{rotulo} marca refazer", "refazer=true")
    acao(base, f"{rotulo} envia a janela", "submit")
    time.sleep(1)
    return textos_novos(base, rotulo), janela


def cria_cava(base: Base, rotulo: str, escolhe: str | None = None) -> list[str]:
    """``TRS_CAVA`` sem refazer; devolve as mensagens novas."""
    novas, _ = abre_cava(base, rotulo, escolhe=escolhe)
    return novas


def passos(base: Base, tmp: Path) -> None:
    registra("\n== F1 desenho novo e LANDXMLIMPORT do terreno plano")
    novo(base)
    sincroniza(base)
    xml = escreve_landxml_plano(tmp)
    roda(base, "F1 LANDXMLIMPORT", f'LANDXMLIMPORT "{xml}"', prazo=PRAZO_S3)
    aecc_f1 = aecc_handles(base, "F1 após importar")
    tn = aecc_f1[0] if aecc_f1 else None
    verifica("F1", len(aecc_f1) == 1, f"superfícies AECC após importar = {len(aecc_f1)} (esperado 1: TN)")

    registra("\n== F2 polilinhas de teste e TRS_CAVA com a janela enviada sem editar")
    achados.clear()
    criadas = roda(base, "F2 D2CRIA", "TRS_SONDA_CAVA_D2CRIA")
    for texto in criadas:
        casou = RE_CRIA.search(texto)
        if casou:
            achados[casou.group(1)] = casou.group(2)
    registra(f"   handles criados: {json.dumps(achados, ensure_ascii=False)}")
    p1 = achados.get("P1 LwPolyline 20x10", "NULL")
    p2 = achados.get("P2 LwPolyline 6x4", "NULL")
    reta = achados.get("L1 Line", "NULL")
    base.pede("select P1", {"op": "select", "handles": [p1]})
    novas_f2 = cria_cava(base, "F2")
    verifica("F2", any("gravada em CAVA_01" in t for t in novas_f2),
             "mensagem de gravação em CAVA_01 apareceu sem clique")

    registra("\n== F3 confere a gravação, as superfícies e a camada TRS-CAVA")
    corte_ok = any(CORTE_ESPERADO in t for t in novas_f2)
    aecc3 = aecc_handles(base, "F3")
    camada3 = camada_ents(base, "F3")
    faces = faces_3d(camada3)
    verifica("F3", corte_ok and len(aecc3) == 2 and len(camada3) > 0 and faces == 0,
             f"corte={corte_ok} AECC={len(aecc3)} (esperado 2: TN e «Cava 1 - escavação») "
             f"entidades na TRS-CAVA={len(camada3)} (esperado > 0) faces 3D={faces} "
             f"(esperado 0; None = tipo não lido)")

    registra("\n== F7 undo logo depois da PRIMEIRA criação (antes de F4)")
    desfeito = base.pede("undo", {"op": "undo"}, prazo=PRAZO_S3)
    registra(f"   undo (contagem do documento, não o que foi desfeito): total={desfeito.get('total')}")
    camada7 = camada_ents(base, "F7 após o undo")
    aecc7 = aecc_handles(base, "F7 após o undo")
    sincroniza(base)
    inicia(base, "TRS_CAVA")
    janela7 = janela_aberta(base, "F7 TRS_CAVA seguinte")
    cancela(base, "F7 cancela a janela aberta")
    titulo7 = janela7.get("titulo") if janela7 else None
    verifica("F7", len(camada7) == 0 and aecc7 == aecc_f1 and titulo7 == "TRSul: nova cava",
             f"entidades na TRS-CAVA após undo={len(camada7)} (esperado 0); AECC={aecc7} "
             f"(esperado {aecc_f1}); janela seguinte={titulo7!r} (esperado 'TRSul: nova cava')")
    registra("   refaz a criação (F2) para seguir com o roteiro: P1 de novo na seleção")
    base.pede("select P1 (refazer)", {"op": "select", "handles": [p1]})
    refeita = cria_cava(base, "F7 refaz a criação")
    registra(f"   refeita: gravada em CAVA_01={any('gravada em CAVA_01' in t for t in refeita)}")

    registra("\n== F4 TRS_CAVA de novo: escolhe «Cava 1» e envia (nada pode duplicar)")
    antes4 = fotografia(base, "F4 antes")
    novas_f4 = cria_cava(base, "F4", escolhe="Cava 1")
    depois4 = fotografia(base, "F4 depois")
    mesmas4 = (tipos(antes4["camada"]) == tipos(depois4["camada"])
               and antes4["total"] == depois4["total"])
    verifica("F4", any("gravada em CAVA_01" in t for t in novas_f4) and len(depois4["aecc"]) == 2
             and tn in depois4["aecc"] and mesmas4,
             f"gravada={any('gravada em CAVA_01' in t for t in novas_f4)} AECC={len(depois4['aecc'])} "
             f"(esperado 2, com TN no handle {tn}); contagem por tipo e total iguais={mesmas4}")

    registra("\n== F5 TRS_CAVA com refazer marcada e clique na polilinha P1")
    antes5 = fotografia(base, "F5 antes")
    abre_cava(base, "F5", escolhe="Cava 1", refazer=True)
    accepts = estado(base, "F5 state (espera clique)")
    entrada(base, "F5 clique em P1", kind="entity", handle=p1, point=[5.0, 5.0, 0.0])
    time.sleep(1)
    novas_f5 = textos_novos(base, "F5 após clique")
    depois5 = fotografia(base, "F5 depois")
    mesmas5 = (tipos(antes5["camada"]) == tipos(depois5["camada"])
               and antes5["total"] == depois5["total"])
    verifica("F5", any(CORTE_ESPERADO in t for t in novas_f5) and len(depois5["aecc"]) == 2 and mesmas5,
             f"corte={any(CORTE_ESPERADO in t for t in novas_f5)} AECC={len(depois5['aecc'])} "
             f"contagem por tipo e total iguais={mesmas5} "
             f"accepts={json.dumps(accepts, ensure_ascii=False)}")

    registra("\n== F6 clique errado: a Line L1 no lugar da polilinha")
    antes6 = fotografia(base, "F6 antes")
    abre_cava(base, "F6", escolhe="Cava 1", refazer=True)
    estado(base, "F6 state (espera clique)")
    entrada(base, "F6 clique em L1", kind="entity", handle=reta, point=[5.0, 50.0, 0.0])
    time.sleep(1)
    novas_f6 = textos_novos(base, "F6 após clique")
    depois6 = fotografia(base, "F6 depois")
    erro_certo = any("é uma Line; use polilinha fechada" in t for t in novas_f6)
    mesmos6 = (conjunto(antes6["camada"]) == conjunto(depois6["camada"])
               and antes6["aecc"] == depois6["aecc"] and antes6["total"] == depois6["total"])
    verifica("F6", erro_certo and mesmos6,
             f"mensagem da Line={erro_certo}; conjuntos de handles da TRS-CAVA e das AECC "
             f"iguais={mesmos6}")

    registra("\n== F8 P1 + contorno desenhado pela cava na seleção: a janela nasce só com a linha de P1")
    contorno = [str(e.get("handle")) for e in camada_ents(base, "F8 antes") if e.get("type") == "Polyline"]
    registra(f"   contorno da cava (tipo Polyline na TRS-CAVA): {contorno}")
    sincroniza(base)
    base.pede("select P1 + P2 + contorno", {"op": "select", "handles": [p1, p2] + contorno[:1]})
    # Só lê a janela e cancela: gravar aqui mudaria a cava que o F9 confere (1879,410 m³).
    inicia(base, "TRS_CAVA")
    acao(base, "F8 escolhe «Cava 1»", "cava=Cava 1")
    time.sleep(1)
    acao(base, "F8 envia a escolha", "submit")
    time.sleep(1)
    janela8 = janela_aberta(base, "F8 janela de parâmetros")
    cancela(base, "F8 cancela sem gravar")
    time.sleep(1)
    novas_f8 = textos_novos(base, "F8 após cancelar")
    linhas8 = janela8.get("tabela") if janela8 else None
    # Duas linhas na janela: «1» (o contorno gravado, cota -5) e «S1» (a pré-seleção P2, cota -2).
    # O briefing dizia «ambas com cota −2»; o terreno medido dá −5 e −2 (regra 7: vale o medido).
    refs8 = sorted(str(linha[0]) for linha in linhas8) if linhas8 else []
    cotas8 = {str(linha[0]): str(linha[2]) for linha in linhas8} if linhas8 else {}
    dois8 = refs8 == ["1", "S1"] and cotas8.get("1") == "-5" and cotas8.get("S1") == "-2"
    verifica("F8", bool(contorno) and dois8 and not any("gravada em CAVA_01" in t for t in novas_f8),
             f"contorno na seleção={bool(contorno)}; linhas da janela={None if linhas8 is None else len(linhas8)} "
             f"referências={refs8} (esperado ['1', 'S1']) cotas={cotas8} (esperado 1=-5, S1=-2); "
             f"sem gravação={not any('gravada em CAVA_01' in t for t in novas_f8)}")

    registra("\n== F9 salvar, reabrir e recalcular a Cava 1 sem refazer")
    dwg = tmp / "sondacava_d2_f9.dwg"
    base.pede("save", com_doc(base, {"op": "save", "path": str(dwg)}), envelope=True)
    salvo = dwg.exists()
    registra(f"   salvo: {salvo} ({dwg.stat().st_size if salvo else 0} bytes)")
    base.pede("open", {"op": "open", "path": str(dwg)}, prazo=PRAZO_S3)
    aecc9 = aecc_handles(base, "F9 após reabrir")
    sincroniza(base)
    base.pede("select nada", {"op": "select", "handles": []})
    novas_f9, _ = abre_cava(base, "F9", escolhe="Cava 1")
    sem_aviso = not any("não existe mais" in t for t in novas_f9)
    verifica("F9", salvo and len(aecc9) == 2 and any(CORTE_ESPERADO in t for t in novas_f9) and sem_aviso,
             f"salvo={salvo} AECC após reabrir={len(aecc9)} (esperado 2); corte={any(CORTE_ESPERADO in t for t in novas_f9)}; "
             f"sem aviso «não existe mais»={sem_aviso}")


def rodar(bin_base: Path, lib: Path, tempo: float) -> bool:
    """Roda o roteiro. Devolve True se a conversa com a base se perdeu."""
    interrompido = False
    with tempfile.TemporaryDirectory(prefix="trs_sondacava_d2_") as tmp:
        base = None
        stderr_path = Path(tmp) / "stderr.txt"
        try:
            base = Base(bin_base, lib, Path(tmp), stderr_path, tempo)
            passos(base, Path(tmp))
        except Interrompido as erro:
            registra(f"\n== roteiro interrompido: {erro}")
            interrompido = True
        finally:
            if base is not None:
                base.fecha()
            if stderr_path.exists():
                registra("\n== stderr da base (últimas 40 linhas)")
                for linha in stderr_path.read_text(encoding="utf-8", errors="replace").splitlines()[-40:]:
                    registra(linha)
    return interrompido


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Roteiro D2 da cava (TRS_CAVA); registra PASSA/FALHA.")
    parser.add_argument("--bin", required=True)
    parser.add_argument("--lib", required=True)
    parser.add_argument("--saida", required=True, help="arquivo onde gravar a saída completa")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo de cada requisição comum, em segundos")
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    for caminho in (bin_base, lib):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    try:
        interrompido = rodar(bin_base, lib, args.tempo)
    finally:
        registra("\n== resumo")
        for passo, ok in RESULTADOS:
            registra(f"   {passo}: {'PASSA' if ok else 'FALHA'}")
        Path(args.saida).write_text("\n".join(linhas_saida) + "\n", encoding="utf-8")
    falhou = interrompido or any(not ok for _, ok in RESULTADOS) or len(RESULTADOS) < PASSOS_ESPERADOS
    return 1 if falhou else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

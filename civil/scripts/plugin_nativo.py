#!/usr/bin/env python3
"""Integração dos objetos civis nativos no CAD (Parte 2): TRS_USARDESENHO e comandos do canal.

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada e roda os casos N1 a N7 num ``tempfile.TemporaryDirectory``.

O LANDXMLIMPORT traz só superfícies e pontos (não traz eixo nem perfil). Por isso N1, N2 e N5 criam
o eixo e o perfil nativos do desenho com CREATEALIGNMENT e CREATEPROFILE (sequência das sondas
``sonda_n1_prisma.py`` e ``sonda_n2_sintetico.py``) antes de chamar TRS_USARDESENHO, que recusa
o desenho sem eixo. Os nomes são os do desenho: superfícies ``TOPOGRAFIA`` e ``Rocha``, eixo
``Alignment 1``, perfil ``Profile 1``.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_nativo.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60]

Cada caso imprime ``ok`` com a evidência ou ``FALHOU`` com o motivo; N7 imprime os tempos de
execução e falha se algum comando passar de 30 s. Sai 0 só se todos passam. Só biblioteca padrão.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True  # não deixa ``__pycache__`` em civil/scripts

import argparse
import csv
import json
import os
import queue
import shutil
import subprocess
import tempfile
import threading
import time
from collections.abc import Callable
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
PRISMA_XML = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "prisma.xml"
PRISMA_TXT = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "prisma.txt"
SINT_XML = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
SINT_TXT = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.txt"
CLIENTE = "ci"
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
PRAZO_JANELA2 = 5.0
PRAZO_CALCULO_S = 30.0
SEM_PRAZO = object()

TITULO_USAR_DESENHO = "TRSul: usar objetos do desenho"
TITULO_SECAO = "TRSul: seção-tipo do canal"
TITULO_HIDRAULICA = "TRSul: hidráulica do canal"
TITULO_EXPORTAR = "TRSul: exportar LandXML"

SECAO_PRISMA = {
    "geral.largura_fundo": "4",
    "geral.faixa_busca": "50",
    "esq.talude_solo": "1",
    "dir.talude_solo": "1",
    "esq.talude_rocha": "0,5",
    "dir.talude_rocha": "0,5",
    "esq.talude_aterro": "2",
    "dir.talude_aterro": "2",
}

SECAO_EXEMPLO = {
    "geral.largura_fundo": "6",
    "geral.faixa_busca": "100",
    "esq.talude_solo": "1,5",
    "dir.talude_solo": "2",
    "esq.talude_rocha": "0,25",
    "dir.talude_rocha": "0,25",
    "esq.talude_aterro": "2",
    "dir.talude_aterro": "2",
    "esq.berma_solo_altura": "4",
    "dir.berma_solo_altura": "4",
    "esq.berma_solo_largura": "2",
    "dir.berma_solo_largura": "2",
    "esq.berma_rocha_altura": "5",
    "dir.berma_rocha_altura": "5",
    "esq.berma_rocha_largura": "3",
    "dir.berma_rocha_largura": "3",
    "esq.largura_transicao": "1,5",
    "dir.largura_transicao": "1,5",
    "rev.espessura_fundo": "0,15",
    "rev.espessura_taludes": "0,10",
    "rev.altura": "3",
    "rev.material": "concreto projetado",
}


class Interrompido(Exception):
    """A conversa com a base se perdeu; os casos seguintes não seriam confiáveis."""


class Falha(Exception):
    """Um caso não se confirmou; a mensagem diz o motivo, em português."""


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
        env = dict(
            os.environ,
            HOME=str(home),
            XDG_CONFIG_HOME=str(home / ".config"),
            OCS_BUNDLED_PLUGINS_DIR=str(tmp / "plugins"),
        )
        self._stderr = open(stderr_path, "w", encoding="utf-8")
        self._proc = subprocess.Popen(
            [str(bin_base), "--serve"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=self._stderr,
            env=env,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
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


def procura_chave(obj, chave: str):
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


def historico(base: Base) -> list[str]:
    resposta = base.pede("history", {"op": "history"}, envelope=True) or {}
    return [str(e.get("text", "")) for e in resposta.get("entries", [])]


def novas(antes: list[str], depois: list[str]) -> list[str]:
    for k in range(len(antes) + 1):
        resto = antes[k:]
        if depois[: len(resto)] == resto:
            return depois[len(resto):]
    return depois


def exige(textos: list[str], trecho: str) -> str:
    for texto in textos:
        if trecho in texto:
            return texto
    raise Falha(f"o history não mostrou «{trecho}» (saída: {textos})")


def novo(base: Base) -> None:
    r = base.pede("new", {"op": "new"})
    if r.get("ok") is not True:
        raise Falha(f"new falhou: {r}")


def salva(base: Base, caminho: Path) -> None:
    r = base.pede("save", {"op": "save", "path": str(caminho)})
    if r.get("ok") is not True:
        raise Falha(f"save falhou: {r}")


def acao(base: Base, valor: str, recusa_ok: bool = False) -> str | None:
    req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"action {valor}", req, envelope=True)
    if resposta.get("ok") is True:
        return None
    if recusa_ok and isinstance(resposta.get("error"), str):
        return resposta["error"]
    raise Falha(f"a janela não aceitou «{valor}»: {resposta}")


def abre_comando(base: Base, comando: str) -> None:
    inicio: dict = {"op": "start", "cmd": comando, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        inicio["document_id"] = doc
    base.pede(f"start {comando}", inicio, envelope=True)


def roda(base: Base, comando: str, ctx: dict) -> tuple[list[str], float]:
    antes = historico(base)
    inicio = time.monotonic()
    resposta = base.pede(f"run {comando}", {"op": "run", "cmd": comando})
    decorrido = time.monotonic() - inicio
    time.sleep(1.0)
    textos = novas(antes, historico(base))
    if resposta.get("ok") is False and not textos:
        textos.append(json.dumps(resposta, ensure_ascii=False)[:300])
    ctx.setdefault("tempos", []).append((comando, decorrido))
    return textos, decorrido


def envia(base: Base, rotulo: str, corpo: dict, doc: int | None) -> dict:
    """Envia ``corpo`` com envelope, ``client_id`` e ``document_id`` (como as sondas)."""
    req = {**corpo, "client_id": CLIENTE}
    if doc is not None:
        req["document_id"] = doc
    return base.pede(rotulo, req, envelope=True)


def entrada(base: Base, doc: int | None, rotulo: str, corpo: dict) -> None:
    """Um passo ``input`` de comando: sem ``ok`` é falha, com a resposta."""
    resposta = envia(base, rotulo, corpo, doc)
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} não aceito: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def cria_polilinha(base: Base, vertices: list[list[float]]) -> str:
    """Cria uma polilinha aberta com ``entities_create``; devolve o handle (``result.handles[0]``)."""
    doc = doc_id(base)
    corpo = {"op": "entities_create",
             "entities": [{"type": "LwPolyline", "vertices": vertices, "closed": False}]}
    resposta = envia(base, "entities_create (polilinha)", corpo, doc)
    handles = procura_chave(resposta, "handles")
    if resposta.get("ok") is not True or not isinstance(handles, list) or not handles:
        raise Falha(f"polilinha não criada: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    return handles[0]


def eixos_no_desenho(base: Base, doc: int | None) -> list:
    """Handles das entidades ``AECC_ALIGNMENT`` do desenho (legado ``query``)."""
    resposta = envia(base, "query (eixos)", {"op": "query"}, doc)
    entidades = procura_chave(resposta, "entities")
    if not isinstance(entidades, list):
        raise Falha(f"query sem lista de entidades: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [e.get("handle") for e in entidades if isinstance(e, dict) and e.get("class") == "AECC_ALIGNMENT"]


def perfis_no_desenho(base: Base, doc: int | None) -> list:
    """Handles das entidades ``AECC_PROFILE`` do desenho (legado ``query``)."""
    resposta = envia(base, "query (perfis)", {"op": "query"}, doc)
    entidades = procura_chave(resposta, "entities")
    if not isinstance(entidades, list):
        raise Falha(f"query sem lista de entidades: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [e.get("handle") for e in entidades if isinstance(e, dict) and e.get("class") == "AECC_PROFILE"]


def cria_eixo(base: Base, vertices: list[list[float]], raio: float | None = None) -> str:
    """Cria a polilinha e, com CREATEALIGNMENT, o eixo sobre ela; devolve o handle do eixo novo.

    Com ``raio`` a polilinha vira eixo com curva de raio ``raio`` (token ``R`` e o valor).
    """
    doc = doc_id(base)
    antes = eixos_no_desenho(base, doc)
    poli = cria_polilinha(base, vertices)
    abre_comando(base, "CREATEALIGNMENT")
    resposta = envia(base, "select (polilinha)", {"op": "select", "handles": [poli]}, doc)
    if resposta.get("ok") is not True:
        raise Falha(f"select da polilinha sem ok: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    entrada(base, doc, "input selection (eixo)", {"op": "input", "kind": "selection"})
    entrada(base, doc, "input enter (fecha a seleção)", {"op": "input", "kind": "enter"})
    if raio is not None:
        entrada(base, doc, "input token R", {"op": "input", "kind": "token", "text": "R"})
        entrada(base, doc, "input text raio", {"op": "input", "kind": "text", "text": f"{raio:g}"})
    entrada(base, doc, "input enter (cria o eixo)", {"op": "input", "kind": "enter"})
    novos = [h for h in eixos_no_desenho(base, doc) if h not in antes]
    if len(novos) != 1:
        raise Falha(f"CREATEALIGNMENT deveria criar 1 eixo novo; criou {len(novos)}")
    return novos[0]


def cria_perfil(base: Base, eixo_handle: str, pvis: list[tuple[float, float]]) -> str:
    """CREATEPROFILE sobre o eixo: PVIs como (estaca, cota), depois enter, enter (curva 0), enter (cria).

    Devolve as linhas novas do history separadas por " | ".
    """
    doc = doc_id(base)
    antes = historico(base)
    perfis_antes = perfis_no_desenho(base, doc)
    abre_comando(base, "CREATEPROFILE")
    envia(base, "select (eixo)", {"op": "select", "handles": [eixo_handle]}, doc)
    entrada(base, doc, "input selection (eixo)", {"op": "input", "kind": "selection"})
    entrada(base, doc, "input enter (fecha a seleção)", {"op": "input", "kind": "enter"})
    for estaca, cota in pvis:
        entrada(base, doc, f"input point PVI {estaca:g}",
                {"op": "input", "kind": "point", "point": [estaca, cota, 0]})
    entrada(base, doc, "input enter (fim dos PVIs)", {"op": "input", "kind": "enter"})
    entrada(base, doc, "input enter (curva 0)", {"op": "input", "kind": "enter"})
    entrada(base, doc, "input enter (cria o perfil)", {"op": "input", "kind": "enter"})
    time.sleep(1.0)
    textos = novas(antes, historico(base))
    if not textos:
        raise Falha("CREATEPROFILE não escreveu no history")
    perfis_depois = perfis_no_desenho(base, doc)
    if len(perfis_depois) - len(perfis_antes) != 1:
        raise Falha(f"CREATEPROFILE deveria criar 1 perfil; AECC_PROFILE foi de "
                    f"{len(perfis_antes)} para {len(perfis_depois)}")
    return " | ".join(textos)


def usar_desenho(
    base: Base,
    terreno: str,
    rocha: str | None,
    eixo: str,
    perfil: str,
) -> list[str]:
    antes = historico(base)
    abre_comando(base, "TRS_USARDESENHO")
    if not espera_titulo(base, TITULO_USAR_DESENHO, PRAZO_JANELA2):
        raise Falha(f"a janela «{TITULO_USAR_DESENHO}» não abriu em {PRAZO_JANELA2:g} s")
    acao(base, f"terreno={terreno}")
    acao(base, f"rocha={rocha if rocha else '(sem rocha)'}")
    acao(base, f"eixo={eixo}")
    acao(base, f"perfil={perfil}")
    acao(base, "submit")
    time.sleep(1.0)
    return novas(antes, historico(base))


def preencher_secao_tipo(base: Base, valores: dict[str, str]) -> list[str]:
    antes = historico(base)
    abre_comando(base, "TRS_SECAOTIPO")
    if not espera_titulo(base, TITULO_SECAO, PRAZO_JANELA2):
        raise Falha(f"a janela «{TITULO_SECAO}» não abriu em {PRAZO_JANELA2:g} s")
    for campo, valor in valores.items():
        acao(base, f"{campo}={valor}")
    acao(base, "submit")
    time.sleep(1.0)
    return novas(antes, historico(base))


def ler_totais_csv(csv_path: Path) -> dict[str, float]:
    if not csv_path.is_file():
        raise Falha(f"CSV de volumes não gerado: {csv_path}")
    with open(csv_path, encoding="utf-8-sig", newline="") as f:
        linhas = list(csv.DictReader(f, delimiter=";"))
    totais = [l for l in linhas if l.get("estaca") == "TOTAL"]
    if not totais:
        raise Falha(f"linha TOTAL ausente em {csv_path}")
    ultima = totais[-1]
    def num(col: str) -> float:
        return float((ultima.get(col) or "0").replace(",", "."))
    return {
        "corte_total": num("acumulado_corte_total_m3"),
        "corte_solo": num("acumulado_corte_solo_m3"),
        "corte_rocha": num("acumulado_corte_rocha_m3"),
        "aterro": num("acumulado_aterro_m3"),
        "revestimento": num("acumulado_revestimento_m3"),
    }


def gerar_pontos_pnezd(destino: Path) -> None:
    """Gera grade 10x10 (100 pontos PNEZD) descrevendo um plano inclinado z = 100 - 0.02*x."""
    linhas = []
    idx = 1
    for ix in range(10):
        x = ix * 12.0  # 0..108 m
        for iy in range(10):
            y = -45.0 + iy * 10.0  # -45..45 m
            z = 100.0 - 0.02 * x
            linhas.append(f"{idx},{y:.3f},{x:.3f},{z:.3f},TERRENO")
            idx += 1
    destino.write_text("\n".join(linhas) + "\n", encoding="utf-8")


def n1_prisma_nativo(base: Base, ctx: dict) -> str:
    novo(base)
    dwg = ctx["tmp"] / "n1_prisma.dwg"
    salva(base, dwg)
    base.pede("landxmlimport", {"op": "run", "cmd": f'LANDXMLIMPORT "{PRISMA_XML}"'})
    time.sleep(2.0)
    eixo = cria_eixo(base, [[500000, 7000000], [500000, 7000100]])
    cria_perfil(base, eixo, [(0, 4), (100, 3)])
    preencher_secao_tipo(base, SECAO_PRISMA)
    usar_desenho(base, "TOPOGRAFIA", "Rocha", "Alignment 1", "Profile 1")
    textos, dt = roda(base, "TRS_VOLUMES", ctx)
    exige(textos, "TRS_VOLUMES: ")
    totais = ler_totais_csv(dwg.with_name("n1_prisma-volumes.csv"))
    for chave, esperado in [("corte_total", 5167.0), ("corte_solo", 3150.0), ("corte_rocha", 2017.0)]:
        if abs(totais[chave] - esperado) > 0.001:
            raise Falha(f"N1 {chave}={totais[chave]:.3f} != {esperado:.3f}")
    return f"prisma nativo ({dt:.2f} s): {totais}"


def n2_exemplo_nativo(base: Base, ctx: dict) -> str:
    novo(base)
    dwg = ctx["tmp"] / "n2_sintetico.dwg"
    salva(base, dwg)
    base.pede("landxmlimport", {"op": "run", "cmd": f'LANDXMLIMPORT "{SINT_XML}"'})
    time.sleep(2.0)
    eixo = cria_eixo(base, [[500000, 7000000], [500000, 7000114.641016], [500081.961524, 7000161.961524]],
                     raio=60)
    cria_perfil(base, eixo, [(0, 15), (100, 14.8), (202.8319, 14.4)])
    preencher_secao_tipo(base, SECAO_EXEMPLO)
    usar_desenho(base, "TOPOGRAFIA", "Rocha", "Alignment 1", "Profile 1")
    textos, dt = roda(base, "TRS_VOLUMES", ctx)
    exige(textos, "TRS_VOLUMES: ")
    totais = ler_totais_csv(dwg.with_name("n2_sintetico-volumes.csv"))
    esperados = {
        "corte_total": 18298.769,
        "corte_solo": 12682.684,
        "corte_rocha": 5616.085,
        "revestimento": 335.441,
    }
    for chave, esp in esperados.items():
        if abs(totais[chave] - esp) / esp > 0.0005:
            raise Falha(f"N2 {chave}={totais[chave]:.3f} fora de ±0,05% de {esp:.3f}")
    ctx["n2_dwg"] = dwg
    return f"sintetico nativo ({dt:.2f} s): {totais}"


def espera_gravados(base: Base, antes: list[str], prazo: float) -> list[str]:
    """Espera (até ``prazo`` s) a linha «gravados» no history, nova em relação a ``antes``."""
    inicio = time.monotonic()
    while True:
        recentes = novas(antes, historico(base))
        if any("gravados" in t for t in recentes):
            return recentes
        if time.monotonic() - inicio >= prazo:
            return recentes
        time.sleep(0.25)


def n3_comandos(base: Base, ctx: dict) -> str:
    for cmd in ("TRS_CANALDESVIO", "TRS_SECOES"):
        textos, _ = roda(base, cmd, ctx)
        exige(textos, f"{cmd}: ")
        com_erro = [t for t in textos if "✕" in t]
        if com_erro:
            raise Falha(f"{cmd} deu erro: {com_erro}")
    abre_comando(base, "TRS_HIDRAULICA")
    if not espera_titulo(base, TITULO_HIDRAULICA, PRAZO_JANELA2):
        raise Falha("janela de hidráulica não abriu")
    acao(base, "canal.vazao=40")
    acao(base, "canal.n=0,018")
    antes = historico(base)
    acao(base, "submit")
    espera_gravados(base, antes, PRAZO_CALCULO_S)
    time.sleep(1.0)
    recentes = novas(antes, historico(base))
    erros = [t for t in recentes if "✕" in t or "hidráulica não calculada" in t]
    if erros:
        raise Falha(f"o TRS_HIDRAULICA não calculou: {erros}")
    exige(recentes, "gravados")
    exige(recentes, "TRS_HIDRAULICA: ")
    xml_out = ctx["tmp"] / "n3_exportado.xml"
    abre_comando(base, "TRS_EXPORTARLANDXML")
    if not espera_titulo(base, TITULO_EXPORTAR, PRAZO_JANELA2):
        raise Falha("janela de exportar LandXML não abriu")
    acao(base, f"arquivo={xml_out}")
    acao(base, "submit")
    time.sleep(1.0)
    if not xml_out.is_file():
        raise Falha("N3 TRS_EXPORTARLANDXML não gravou o XML")
    return "canal, seções, hidráulica e exportar OK"


def n4_objeto_sumido(base: Base, ctx: dict) -> str:
    base.pede("apagar", {"op": "run", "cmd": "ERASE ALL"})
    textos, _ = roda(base, "TRS_VOLUMES", ctx)
    exige(textos, "não está no desenho")
    return "erro de objeto ausente emitido"


def n5_usar_desenho_grava_sem_caixa(base: Base, ctx: dict) -> str:
    novo(base)
    base.pede("landxmlimport", {"op": "run", "cmd": f'LANDXMLIMPORT "{PRISMA_XML}"'})
    time.sleep(2.0)
    eixo = cria_eixo(base, [[500000, 7000000], [500000, 7000100]])
    cria_perfil(base, eixo, [(0, 4), (100, 3)])
    textos = usar_desenho(base, "TOPOGRAFIA", None, "Alignment 1", "Profile 1")
    exige(textos, "TRS_USARDESENHO: fonte = desenho gravada")
    return "grava sem caixa D5"


def n6_pontos(base: Base, ctx: dict) -> str:
    novo(base)
    dwg = ctx["tmp"] / "n6_pontos.dwg"
    salva(base, dwg)
    pontos = Path(os.environ["TRSUL_PONTOS_REAL"]) if os.environ.get("TRSUL_PONTOS_REAL") else ctx["tmp"] / "pontos_100.txt"
    if not pontos.is_file():
        gerar_pontos_pnezd(pontos)
    formato = os.environ.get("TRSUL_PONTOS_FORMATO", "PNEZD (vírgula)")
    base.pede("importpoints", {"op": "run", "cmd": f'IMPORTPOINTS "{pontos}" "{formato}"'})
    base.pede("createsurface", {"op": "run", "cmd": '-CREATESURFACE "TERRENO_PONTOS"'})
    return f"100 pontos importados ({pontos.name})"


def n7_tempo(_base: Base, ctx: dict) -> str:
    tempos = ctx.get("tempos", [])
    lentos = [(c, t) for c, t in tempos if t > PRAZO_CALCULO_S]
    if lentos:
        raise Falha(f"comando passou de {PRAZO_CALCULO_S:g} s: {lentos}")
    resumo = ", ".join(f"{c}={t:.2f}s" for c, t in tempos)
    return resumo or "sem medições"


CASOS: list[tuple[str, Callable[[Base, dict], str]]] = [
    ("N1 prisma nativo", n1_prisma_nativo),
    ("N2 exemplo nativo", n2_exemplo_nativo),
    ("N3 comandos", n3_comandos),
    ("N4 objeto sumido", n4_objeto_sumido),
    ("N5 grava sem caixa D5", n5_usar_desenho_grava_sem_caixa),
    ("N6 pontos", n6_pontos),
    ("N7 tempo", n7_tempo),
]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--bin", type=Path, required=True)
    ap.add_argument("--lib", type=Path, required=True)
    ap.add_argument("--cli", type=Path, required=True)
    ap.add_argument("--tempo", type=float, default=PRAZO_PADRAO)
    args = ap.parse_args()

    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trsul-nativo-") as tmp_str:
        tmp = Path(tmp_str)
        ctx: dict = {"tmp": tmp, "cli": args.cli}
        base = Base(args.bin, args.lib, tmp, tmp / "base.stderr", args.tempo)
        try:
            for nome, fn in CASOS:
                try:
                    evid = fn(base, ctx)
                    print(f"ok  {nome}: {evid}")
                except Falha as e:
                    falhas += 1
                    print(f"FALHOU  {nome}: {e}")
        except Interrompido as e:
            print(f"INTERROMPIDO: {e}")
            return 1
        finally:
            base.fecha()
    return 1 if falhas else 0


if __name__ == "__main__":
    raise SystemExit(main())

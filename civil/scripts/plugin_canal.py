#!/usr/bin/env python3
"""Integração dos comandos do canal de desvio no CAD (passo 4C): TRS_CANALDESVIO e TRS_SECOES.

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada, como ``plugin_landxml.py``, e roda os casos K1 a K8 num ``tempfile.TemporaryDirectory``.
O desenho é preparado como no ``plugin_landxml.py``: LandXML sintético importado (eixo e perfil
desenhados) e a seção-tipo do projeto-exemplo. O oráculo é independente: o binário
``trsul-civil volumes`` no projeto que o próprio desenho exporta.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_canal.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60]

Cada caso imprime ``ok`` com a evidência ou ``FALHOU`` com o motivo; os tempos dos comandos de
cálculo saem no caso K8, e um comando que passa de 30 s falha. Sai 0 só se todos passam. Só
biblioteca padrão. Código de saída 1 também quando a conversa com a base se perde.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True  # não deixa ``__pycache__`` em civil/scripts

import argparse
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
EXEMPLO = RAIZ_CIVIL / "crates" / "civil_cli" / "exemplos" / "projeto-exemplo.txt"
SINT = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
CLIENTE = "ci"  # dono dos comandos de janela (start e action com este client_id)
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
PRAZO_JANELA2 = 5.0
PRAZO_CALCULO_S = 30.0  # teto de um comando do canal (K8)
SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo
TITULO_ESCOLHA = "TRSul: superfícies e eixo do LandXML"
TITULO_SECAO = "TRSul: seção-tipo do canal"
ESCOLHA_TOPO = ["terreno=TOPOGRAFIA", "rocha=Rocha", "eixo_perfil=Eixo Desvio / Greide"]

CAMADA_CANAL = "TRS-DESVIO-CANAL"
CAMADA_ESCAVACAO = "TRS-DESVIO-ESCAVACAO"
CAMADA_SECOES = "TRS-DESVIO-SECOES"
CAMADA_EIXO = "TRS-DESVIO-EIXO"
CAMADA_PERFIL = "TRS-DESVIO-PERFIL"
TRECHO_CANAL = "TRS_CANALDESVIO: "
TRECHO_SECOES = "TRS_SECOES: "
TRECHO_SEM_PROJETO = "não tem projeto TRSul"
TRECHO_NAO_EXISTE = "não existe (nem na pasta do desenho)"
TRECHO_DA_PASTA = "da pasta do desenho"
PREFIXOS_AREA = ("Corte em solo: ", "Corte em rocha: ", "Aterro: ", "Revestimento (")

# Valores da seção-tipo do projeto-exemplo (como no plugin_landxml.py, L5).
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
        ``history``, ``start`` e pelas ``action`` de janela).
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


def textos_soltos(obj, saida: set[str]) -> None:
    """Junta, em ``saida``, todo texto que aparece em ``obj`` (em profundidade)."""
    if isinstance(obj, str):
        saida.add(obj)
    elif isinstance(obj, dict):
        for v in obj.values():
            textos_soltos(v, saida)
    elif isinstance(obj, list):
        for v in obj:
            textos_soltos(v, saida)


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


def evidencia(textos: list[str], trecho: str) -> str | None:
    for texto in textos:
        if trecho in texto:
            return texto
    return None


def exige(textos: list[str], trecho: str) -> str:
    achado = evidencia(textos, trecho)
    if achado is None:
        raise Falha(f"o history não mostrou «{trecho}»")
    return achado


def sucesso(resposta: dict, rotulo: str) -> None:
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} respondeu sem ok: {json.dumps(resposta, ensure_ascii=False)[:200]}")


def novo(base: Base) -> None:
    sucesso(base.pede("new", {"op": "new"}), "new")


def acao(base: Base, valor: str, recusa_ok: bool = False) -> str | None:
    """Manda uma ação ``plugin_dialog`` com o cliente ``ci``; ``recusa_ok`` devolve a recusa."""
    req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"action {valor}", req, envelope=True)
    if resposta.get("ok") is True:
        return None
    if recusa_ok and isinstance(resposta.get("error"), str):
        return resposta["error"]
    raise Falha(f"a janela não aceitou «{valor}»: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def abre_comando(base: Base, comando: str) -> None:
    inicio: dict = {"op": "start", "cmd": comando, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        inicio["document_id"] = doc
    base.pede(f"start {comando}", inicio, envelope=True)


def importar_landxml(base: Base, arquivo: Path) -> list[str]:
    """Primeira janela (arquivo), segunda (escolha do TOPO) e submit; devolve o history novo."""
    antes = historico(base)
    abre_comando(base, "TRS_IMPORTARLANDXML")
    acao(base, f"arquivo={arquivo}")
    acao(base, "submit")
    if not espera_titulo(base, TITULO_ESCOLHA, PRAZO_JANELA2):
        raise Falha(f"a segunda janela «{TITULO_ESCOLHA}» não abriu em {PRAZO_JANELA2:g} s")
    for valor in ESCOLHA_TOPO:
        acao(base, valor)
    acao(base, "submit")
    time.sleep(1.5)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao(base, "cancel")
    return textos


def secao_tipo(base: Base) -> list[str]:
    """Preenche a janela de seção-tipo com o projeto-exemplo e confirma."""
    antes = historico(base)
    abre_comando(base, "TRS_SECAOTIPO")
    if not espera_titulo(base, TITULO_SECAO, PRAZO_JANELA2):
        raise Falha(f"a janela «{TITULO_SECAO}» não abriu em {PRAZO_JANELA2:g} s")
    for campo, valor in SECAO_EXEMPLO.items():
        acao(base, f"{campo}={valor}")
    acao(base, "submit")
    time.sleep(1.5)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao(base, "cancel")
    return textos


def limpa_comando(base: Base) -> None:
    req: dict = {"op": "cancel"}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    base.pede("cancel (limpeza)", req, envelope=True)


def roda(base: Base, comando: str, ctx: dict) -> tuple[list[str], float]:
    """Roda um comando interno do plugin (``run``), mede o tempo e devolve (history novo, segundos)."""
    antes = historico(base)
    inicio = time.monotonic()
    resposta = base.pede(f"run {comando}", {"op": "run", "cmd": comando})
    decorrido = time.monotonic() - inicio
    time.sleep(1)
    textos = novas(antes, historico(base))
    if resposta.get("ok") is False and not textos:
        textos.append(json.dumps(resposta, ensure_ascii=False)[:300])
    ctx.setdefault("tempos", []).append((comando, decorrido))
    return textos, decorrido


def desfaz(base: Base) -> None:
    base.pede("undo", {"op": "undo"})
    time.sleep(0.5)


def conta(base: Base, camada: str | None = None, tipo: str | None = None) -> int:
    """Quantas entidades estão na camada e do tipo dados (``query`` legado)."""
    req: dict = {"op": "query"}
    if camada is not None:
        req["layer"] = camada
    if tipo is not None:
        req["type"] = tipo
    resposta = base.pede("query", req)
    if resposta.get("ok") is False:
        raise Falha(f"query recusada: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    contagem = procura_chave(resposta, "count")
    if isinstance(contagem, int):
        return contagem
    lista = procura_chave(resposta, "entities")
    if isinstance(lista, list):
        return len(lista)
    raise Falha(f"a resposta do query não traz contagem: {json.dumps(resposta, ensure_ascii=False)[:200]}")


def conta_linhas(base: Base, camada: str) -> int:
    """Linhas (``Line``) numa camada; o nome do tipo varia entre a ``ui_name`` e a DXF."""
    return conta(base, camada=camada, tipo="Line") or conta(base, camada=camada, tipo="LINE")


def conta_faces(base: Base, camada: str) -> int:
    return conta(base, camada=camada, tipo="Face3D") or conta(base, camada=camada, tipo="3DFACE")


def contagens(base: Base) -> dict[str, int]:
    """O que K1 a K5 conferem: linhas e faces do canal, e EIXO e PERFIL do 4B."""
    return {
        "linhas": conta_linhas(base, CAMADA_CANAL),
        "faces": conta_faces(base, CAMADA_ESCAVACAO),
        "canal": conta(base, camada=CAMADA_CANAL),
        "escavacao": conta(base, camada=CAMADA_ESCAVACAO),
        "eixo": conta(base, camada=CAMADA_EIXO),
        "perfil": conta(base, camada=CAMADA_PERFIL),
        "secoes": conta(base, camada=CAMADA_SECOES),
    }


def camada_desligada(base: Base, nome: str) -> bool | None:
    resposta = base.pede("layers", {"op": "layers"}) or {}
    for camada in resposta.get("layers", []):
        if camada.get("name") == nome:
            return bool(camada.get("off"))
    return None


def exporta(base: Base, caminho: Path) -> list[str]:
    """Exporta o projeto do desenho pelo ``TRS_PROJETO`` (ação 1)."""
    antes = historico(base)
    abre_comando(base, "TRS_PROJETO")
    acao(base, "acao=1")
    acao(base, f"exportar={caminho}")
    acao(base, "submit")
    time.sleep(1)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao(base, "cancel")
    return textos


def volumes(cli: Path, arquivo: Path) -> tuple[int, str]:
    """Oráculo: ``trsul-civil volumes`` no projeto exportado (código de saída, stdout)."""
    proc = subprocess.run([str(cli), "volumes", str(arquivo)], capture_output=True,
                          text=True, encoding="utf-8", errors="replace", timeout=300)
    return proc.returncode, proc.stdout


def linhas_de_dados(csv: str) -> list[list[str]]:
    """Linhas do CSV sem o cabeçalho e sem a linha ``TOTAL``."""
    linhas = [linha.split(";") for linha in csv.splitlines()[1:] if linha.strip()]
    return [c for c in linhas if c and c[0] != "TOTAL"]


def textos_de_area(base: Base, camada: str) -> list[str]:
    """Os textos de área (``Corte em solo: …``) das entidades ``Text`` na camada, sem repetir dentro
    de uma entidade."""
    resposta = base.pede("query (textos)", {"op": "query", "layer": camada, "type": "Text",
                                            "detail": "full"})
    lista = procura_chave(resposta, "entities")
    if not isinstance(lista, list):
        raise Falha("a resposta do query de textos não traz as entidades")
    achados: list[str] = []
    for entidade in lista:
        soltos: set[str] = set()
        textos_soltos(entidade, soltos)
        achados.extend(sorted(t for t in soltos if t.startswith(PREFIXOS_AREA)))
    return achados


def texto_do(caminho: Path) -> str:
    if not caminho.is_file():
        raise Falha(f"o arquivo exportado não existe: {caminho}")
    return caminho.read_text(encoding="utf-8")


def prepara(base: Base, tmp: Path, nome: str) -> Path:
    """Desenho novo com o LandXML sintético importado (cópia com o nome dado, dentro de ``tmp``) e
    a seção-tipo do exemplo. Devolve a cópia do LandXML."""
    novo(base)
    pasta = tmp / nome
    pasta.mkdir(parents=True, exist_ok=True)
    copia = pasta / "sintetico.xml"
    shutil.copyfile(SINT, copia)
    exige(importar_landxml(base, copia), "LandXML importado")
    exige(secao_tipo(base), "Seção-tipo gravada")
    return copia


def k1(base: Base, tmp: Path, ctx: dict) -> str:
    prepara(base, tmp, "k1")
    antes = contagens(base)
    if antes["eixo"] != 1 or antes["perfil"] != 3:
        raise Falha(f"eixo e perfil do 4B: {antes['eixo']} e {antes['perfil']} (esperado 1 e 3)")
    textos, tempo = roda(base, "TRS_CANALDESVIO", ctx)
    exige(textos, TRECHO_CANAL)
    saida = tmp / "k1.txt"
    exige(exporta(base, saida), "Projeto exportado para")
    codigo, csv = volumes(ctx["cli"], saida)
    if codigo != 0:
        raise Falha(f"volumes do projeto exportado saiu com código {codigo}")
    secoes = len(linhas_de_dados(csv))
    depois = contagens(base)
    if depois["linhas"] != secoes:
        raise Falha(f"{depois['linhas']} linhas de CANAL_ESTACA (esperado {secoes}, as linhas do CSV)")
    if depois["faces"] == 0:
        raise Falha(f"nenhuma Face3D na camada {CAMADA_ESCAVACAO}")
    desligada = camada_desligada(base, CAMADA_ESCAVACAO)
    if desligada is not True:
        raise Falha(f"a camada {CAMADA_ESCAVACAO} não está desligada ({desligada})")
    ctx["csv_k1"] = csv
    ctx["cont_k1"] = depois
    ctx["secoes"] = secoes
    ctx["saida_k1"] = saida
    return (f"{secoes} seções, {depois['linhas']} linhas de estaca, {depois['faces']} faces, "
            f"camada desligada; {tempo:.2f} s")


def k2(base: Base, tmp: Path, ctx: dict) -> str:
    textos, tempo = roda(base, "TRS_CANALDESVIO", ctx)
    exige(textos, TRECHO_CANAL)
    depois = contagens(base)
    for chave in ("linhas", "faces", "canal", "escavacao", "secoes"):
        if depois[chave] != ctx["cont_k1"][chave]:
            raise Falha(f"{chave} mudou de {ctx['cont_k1'][chave]} (K1) para {depois[chave]}")
    if depois["eixo"] != 1 or depois["perfil"] != 3:
        raise Falha(f"eixo {depois['eixo']} e perfil {depois['perfil']} (esperado 1 e 3)")
    return f"contagens iguais às de K1 ({depois['linhas']} linhas, {depois['faces']} faces); {tempo:.2f} s"


def k3(base: Base, tmp: Path, ctx: dict) -> str:
    desfaz(base)
    um = contagens(base)
    if um["linhas"] != ctx["cont_k1"]["linhas"] or um["faces"] != ctx["cont_k1"]["faces"]:
        raise Falha(f"um desfazer deu {um}; K1 deu {ctx['cont_k1']}")
    desfaz(base)
    dois = contagens(base)
    if dois["canal"] != 0 or dois["escavacao"] != 0:
        raise Falha(f"o segundo desfazer deixou {dois['canal']} entidades de canal e {dois['escavacao']} de escavação")
    if dois["eixo"] != 1 or dois["perfil"] != 3:
        raise Falha(f"eixo {dois['eixo']} e perfil {dois['perfil']} depois dos desfazeres")
    return "um desfazer = K1; o segundo tira o canal; eixo 1 e perfil 3 continuam"


def k4(base: Base, tmp: Path, ctx: dict) -> str:
    textos, tempo = roda(base, "TRS_SECOES", ctx)
    exige(textos, TRECHO_SECOES)
    linhas = linhas_de_dados(ctx["csv_k1"])
    material = SECAO_EXEMPLO["rev.material"]
    esperado = sorted(
        t
        for c in linhas
        for t in (f"Corte em solo: {c[3]} m²", f"Corte em rocha: {c[4]} m²",
                  f"Aterro: {c[5]} m²", f"Revestimento ({material}): {c[6]} m²")
    )
    achado = sorted(textos_de_area(base, CAMADA_SECOES))
    if achado != esperado:
        raise Falha(f"textos de área diferem do CSV: {len(achado)} achados, {len(esperado)} esperados; "
                    f"primeiros achados {achado[:4]}, esperados {esperado[:4]}")
    ctx["textos_k4"] = achado
    return f"{len(achado)} textos de área = colunas do CSV; {tempo:.2f} s"


def k5(base: Base, tmp: Path, ctx: dict) -> str:
    antes_secoes = conta(base, camada=CAMADA_SECOES)
    textos, _ = roda(base, "TRS_CANALDESVIO", ctx)
    exige(textos, TRECHO_CANAL)
    canal = conta(base, camada=CAMADA_CANAL)
    textos, tempo = roda(base, "TRS_SECOES", ctx)
    exige(textos, TRECHO_SECOES)
    depois = conta(base, camada=CAMADA_SECOES)
    if depois != antes_secoes:
        raise Falha(f"TRS_SECOES de novo deixou {depois} entidades (antes {antes_secoes})")
    if conta(base, camada=CAMADA_CANAL) != canal:
        raise Falha("o TRS_SECOES mexeu nas entidades do TRS_CANALDESVIO")
    if canal == 0:
        raise Falha("o canal não foi desenhado antes do teste")
    return f"TRS_SECOES de novo: {depois} entidades, sem duplicar; canal {canal} intacto; {tempo:.2f} s"


def k6(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    textos, _ = roda(base, "TRS_CANALDESVIO", ctx)
    motivo = exige(textos, TRECHO_SEM_PROJETO)
    textos2, _ = roda(base, "TRS_SECOES", ctx)
    exige(textos2, TRECHO_SEM_PROJETO)
    if conta(base) != 0:
        raise Falha(f"o desenho sem projeto ficou com {conta(base)} entidades")
    return f"ambos recusam sem criar nada: «{motivo[:60]}…»"


def k7(base: Base, tmp: Path, ctx: dict) -> str:
    copia = prepara(base, tmp, "k7-orig")
    renomeado = copia.with_name("sintetico.xml.bak")
    copia.rename(renomeado)
    ctx["k7_copia"] = copia
    ctx["k7_renomeado"] = renomeado
    textos, _ = roda(base, "TRS_CANALDESVIO", ctx)
    exige(textos, TRECHO_NAO_EXISTE)
    if conta(base, camada=CAMADA_CANAL) != 0:
        raise Falha("o canal foi desenhado mesmo sem o LandXML")
    return "LandXML sumido: erro com a frase do C3-3 e nada desenhado"


def k7b(base: Base, tmp: Path, ctx: dict) -> str:
    pasta = tmp / "k7b-copia"
    pasta.mkdir()
    shutil.copyfile(SINT, pasta / "sintetico.xml")
    dwg = pasta / "desenho.dwg"
    base.pede("save (K7b)", {"op": "save", "path": str(dwg)})
    if not dwg.is_file():
        raise Falha(f"o desenho não foi salvo em {dwg}")
    textos, tempo = roda(base, "TRS_CANALDESVIO", ctx)
    achado = exige(textos, "LandXML")
    if TRECHO_DA_PASTA not in achado:
        raise Falha(f"o aviso não diz que o arquivo veio da pasta do desenho: «{achado}»")
    exige(textos, TRECHO_CANAL)
    if conta(base, camada=CAMADA_CANAL) == 0:
        raise Falha("o canal não foi desenhado com o LandXML da pasta do desenho")
    return f"aviso «{achado[:90]}…»; canal desenhado; {tempo:.2f} s"


def k8(base: Base, tmp: Path, ctx: dict) -> str:
    tempos = ctx.get("tempos", [])
    lento = [(c, s) for c, s in tempos if s > PRAZO_CALCULO_S]
    resumo = "; ".join(f"{c} {s:.2f} s" for c, s in tempos)
    if lento:
        raise Falha(f"comandos acima de {PRAZO_CALCULO_S:g} s: {lento}")
    return f"tempos: {resumo}"


CASOS: list[tuple[str, str, Callable[[Base, Path, dict], str]]] = [
    ("K1", "LandXML sintético e seção-tipo do exemplo; TRS_CANALDESVIO; linhas = CSV; faces; camada desligada", k1),
    ("K2", "TRS_CANALDESVIO de novo: mesmas contagens; eixo e perfil continuam", k2),
    ("K3", "um desfazer = K1; o segundo tira o canal; eixo e perfil continuam", k3),
    ("K4", "TRS_SECOES: textos de área = colunas do CSV do trsul-civil volumes", k4),
    ("K5", "TRS_SECOES de novo: não duplica e não apaga o canal", k5),
    ("K6", "desenho sem projeto: os dois comandos recusam e nada é criado", k6),
    ("K7", "LandXML renomeado no disco: erro do C3-3 e nada desenhado", k7),
    ("K7b", "desenho salvo numa pasta com cópia do LandXML: aviso de troca e canal desenhado", k7b),
    ("K8", "tempo de cada comando de cálculo; falha acima de 30 s", k8),
]


def rodar(bin_base: Path, lib: Path, cli: Path, tempo: float) -> int:
    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trs_canal_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        base = None
        ctx: dict = {"cli": cli}
        try:
            base = Base(bin_base, lib, tmp, stderr_path, tempo)
            for codigo, descricao, caso in CASOS:
                limpa_comando(base)
                try:
                    detalhe = caso(base, tmp, ctx)
                    print(f"{codigo} ok: {descricao}. Evidência: {detalhe}")
                except Falha as erro:
                    falhas += 1
                    print(f"{codigo} FALHOU: {descricao}. Motivo: {erro}")
        except Interrompido as erro:
            print(f"roteiro interrompido: {erro}", file=sys.stderr)
            falhas += 1
        finally:
            if base is not None:
                base.fecha()
            if stderr_path.exists() and falhas:
                ultimas = stderr_path.read_text(encoding="utf-8", errors="replace").splitlines()[-40:]
                print("--- últimas 40 linhas do stderr da base ---", file=sys.stderr)
                for linha in ultimas:
                    print(linha, file=sys.stderr)
    return 0 if falhas == 0 else 1


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Integração dos comandos do canal (passo 4C).")
    parser.add_argument("--bin", required=True, help="executável da base (OpenCADStudio)")
    parser.add_argument("--lib", required=True, help="biblioteca libtrsul_civil_plugin.so")
    parser.add_argument("--cli", required=True, help="executável trsul-civil")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo por resposta da base, em segundos (padrão 60)")
    args = parser.parse_args(argv[1:])
    bin_base, lib, cli = Path(args.bin), Path(args.lib), Path(args.cli)
    for caminho in (bin_base, lib, cli, EXEMPLO, SINT, PLUGIN_TOML):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    return rodar(bin_base, lib, cli, args.tempo)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

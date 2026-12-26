#!/usr/bin/env python3
"""Integração do ``TRS_CANALCOMPLETO`` no CAD (passo 4D): um botão para o canal (Q1 a Q11).

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada, como ``plugin_canal.py``, e roda os casos num ``tempfile.TemporaryDirectory``. Q1 compara o
botão único com os três botões mais ``TRS_VOLUMES`` no mesmo LandXML: contagens por camada, projeto
exportado e CSV têm de sair iguais; o CSV também contra o oráculo ``trsul-civil volumes``.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_canal_completo.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60]

Cada caso imprime ``ok`` com a evidência ou ``FALHOU`` com o motivo. Sai 0 só se todos passam. Só
biblioteca padrão. Código de saída 1 também quando a conversa com a base se perde.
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
PRAZO_CALCULO_S = 30.0  # teto de um comando do canal (Q8)
SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo
TITULO_ORIGEM = "TRSul: canal completo (1 de 2)"
TITULO_DADOS = "TRSul: canal completo (2 de 2)"
TITULO_ESCOLHA = "TRSul: superfícies e eixo do LandXML"  # dos três botões
TITULO_SECAO = "TRSul: seção-tipo do canal"  # dos três botões
ESCOLHA_TOPO = ["terreno=TOPOGRAFIA", "rocha=Rocha", "eixo_perfil=Eixo Desvio / Greide"]

CAMADA_CANAL = "TRS-DESVIO-CANAL"
PAR_DO_DESENHO = "Alignment 1 / Profile 1"  # nome do eixo e do perfil criados no desenho (Q11)
CAMADA_ESCAVACAO = "TRS-DESVIO-ESCAVACAO"
CAMADA_SECOES = "TRS-DESVIO-SECOES"
CAMADA_EIXO = "TRS-DESVIO-EIXO"
CAMADA_PERFIL = "TRS-DESVIO-PERFIL"
TRECHO_CANAL = "TRS_CANALDESVIO: "
TRECHO_VOLUMES = "TRS_VOLUMES: "
TRECHO_COMPLETO = "TRS_CANALCOMPLETO: "
TRECHO_PRONTO = "TRS_CANALCOMPLETO: pronto"
TRECHO_FICARAM = "os dados ficaram gravados; corrija e rode TRS_CANALCOMPLETO de novo"
TRECHO_PREENCHA = "preencha «Talude em solo (H por V)»"
TRECHO_MANTIDOS = "Mantidos como estão"
TRECHO_REVEST = "O revestimento gravado é mantido"
TRECHO_SEM_PROJETO = "não tem projeto TRSul"
TRECHO_VELHA = "as superfícies do desenho vieram do arquivo antigo"
TRECHO_VELHA_CANAL = "podem ser do arquivo antigo; se forem, apague-as e rode TRS_CANALCOMPLETO de novo"
TRECHO_MUDOU = "o LandXML mudou desde a importação"  # M7: não sai no comando, nem no canal nem nos volumes
TRECHO_SAIRAM = "fonte mudou de landxml para desenho; o eixo e o perfil do LandXML saíram do desenho"
CLASSE_SUPERFICIE = "AECC_TIN_SURFACE"
PREFIXOS_AREA = ("Corte em solo: ", "Corte em rocha: ", "Aterro: ", "Revestimento (")

# Valores da seção-tipo do projeto-exemplo (como no plugin_canal.py); usados pelos três botões.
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
# Seção sem revestimento e com os dois lados iguais, na ordem da janela do TRS_CANALCOMPLETO.
SECAO_NOVA = {
    "largura_fundo": "6",
    "talude_solo": "1,5",
    "talude_rocha": "0,25",
    "talude_aterro": "2",
    "berma_solo_altura": "4",
    "berma_solo_largura": "2",
    "berma_rocha_altura": "5",
    "berma_rocha_largura": "3",
    "largura_transicao": "1,5",
}
# A mesma seção, nos campos dos três botões (os dois lados recebem o mesmo valor).
SECAO_IGUAL = {"geral.largura_fundo": "6"}
for _campo, _valor in SECAO_NOVA.items():
    if _campo != "largura_fundo":
        SECAO_IGUAL[f"esq.{_campo}"] = _valor
        SECAO_IGUAL[f"dir.{_campo}"] = _valor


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


def secao_tipo(base: Base, valores: dict[str, str] | None = None) -> list[str]:
    """Preenche a janela de seção-tipo (padrão: o projeto-exemplo) e confirma."""
    antes = historico(base)
    abre_comando(base, "TRS_SECAOTIPO")
    if not espera_titulo(base, TITULO_SECAO, PRAZO_JANELA2):
        raise Falha(f"a janela «{TITULO_SECAO}» não abriu em {PRAZO_JANELA2:g} s")
    for campo, valor in (valores or SECAO_EXEMPLO).items():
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


def salva(base: Base, caminho: Path) -> None:
    r = base.pede("save", {"op": "save", "path": str(caminho)})
    if r.get("ok") is not True:
        raise Falha(f"save falhou: {r}")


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


def todas_as_entidades(base: Base, rotulo: str, corpo: dict, doc: int | None) -> list:
    """Todas as entidades que a ``query`` devolve, página por página (``next_offset``)."""
    saida: list = []
    offset = 0
    while True:
        resposta = envia(base, rotulo, {**corpo, "offset": offset}, doc)
        lista = procura_chave(resposta, "entities")
        if not isinstance(lista, list):
            raise Falha(f"query sem lista de entidades: {json.dumps(resposta, ensure_ascii=False)[:200]}")
        saida.extend(e for e in lista if isinstance(e, dict))
        offset = resposta.get("next_offset")
        if offset is None:
            return saida


def eixos_no_desenho(base: Base, doc: int | None) -> list:
    """Handles das entidades ``AECC_ALIGNMENT`` do desenho (``query`` sem filtro, todas as páginas)."""
    entidades = todas_as_entidades(base, "query (eixos)", {"op": "query"}, doc)
    return [e.get("handle") for e in entidades if e.get("class") == "AECC_ALIGNMENT"]

def perfis_no_desenho(base: Base, doc: int | None) -> list:
    """Handles das entidades ``AECC_PROFILE`` do desenho (``query`` sem filtro, todas as páginas)."""
    entidades = todas_as_entidades(base, "query (perfis)", {"op": "query"}, doc)
    return [e.get("handle") for e in entidades if e.get("class") == "AECC_PROFILE"]

def handles_da_classe(base: Base, doc: int | None, classe: str) -> list:
    """Handles das entidades de uma classe AECC do desenho (``query`` filtrado pelo tipo)."""
    resposta = envia(base, f"query ({classe})", {"op": "query", "type": classe}, doc)
    entidades = procura_chave(resposta, "entities")
    if not isinstance(entidades, list):
        raise Falha(f"query sem lista de entidades: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [e.get("handle") for e in entidades if isinstance(e, dict) and e.get("class") == classe]


def handles_na_camada(base: Base, camada: str) -> list:
    """Handles de todas as entidades da camada (``query`` com ``layer``)."""
    resposta = base.pede(f"query ({camada})", {"op": "query", "layer": camada})
    entidades = procura_chave(resposta, "entities")
    if not isinstance(entidades, list):
        raise Falha(f"query da camada {camada} sem lista de entidades")
    return [e.get("handle") for e in entidades if isinstance(e, dict)]


def apaga_entidades(base: Base, doc: int | None, handles: list) -> None:
    """Apaga por handle (``entities_delete``), como o usuário apagaria no desenho."""
    resposta = envia(base, "entities_delete", {"op": "entities_delete", "handles": handles}, doc)
    if resposta.get("ok") is not True:
        raise Falha(f"entities_delete recusado: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def valores_da_janela(base: Base) -> dict:
    """Os valores (``values``) da janela aberta, como a base os mostra."""
    estado = base.pede("state (valores da janela)", {"op": "state"}, envelope=True) or {}
    dialogo = procura_chave(estado, "plugin_dialog")
    valores = procura_chave(dialogo, "values") if dialogo is not None else None
    return valores if isinstance(valores, dict) else {}


def escolha_da_janela(valores: dict, campo: str) -> str | None:
    """Texto da opção escolhida num campo ``Choice`` da janela (ou ``None``)."""
    atual = valores.get(campo)
    if isinstance(atual, dict) and isinstance(atual.get("Choice"), dict):
        texto = atual["Choice"].get("text")
        return texto if isinstance(texto, str) else None
    return None


def revisa_terreno(copia: Path, metros: float) -> None:
    """Soma ``metros`` às cotas da superfície TOPOGRAFIA do LandXML, no mesmo arquivo (revisão)."""
    texto = copia.read_text(encoding="utf-8")
    inicio = texto.find('<Surface name="TOPOGRAFIA"')
    fim = texto.find("</Surface>", inicio) if inicio >= 0 else -1
    if inicio < 0 or fim < 0:
        raise Falha("o LandXML do roteiro não tem a superfície TOPOGRAFIA")
    trecho, n = re.subn(
        r"(\d+\.\d+) (\d+\.\d+) (-?\d+\.\d+)</P>",
        lambda m: f"{m.group(1)} {m.group(2)} {float(m.group(3)) + metros:.4f}</P>",
        texto[inicio:fim])
    if n == 0:
        raise Falha("nenhuma cota encontrada na superfície TOPOGRAFIA")
    copia.write_text(texto[:inicio] + trecho + texto[fim:], encoding="utf-8")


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


def texto_da_janela(base: Base) -> str:
    """Todo o texto da janela aberta (rótulos, mensagens e valores que a base mostra)."""
    estado = base.pede("state (janela texto)", {"op": "state"}, envelope=True) or {}
    dialogo = procura_chave(estado, "plugin_dialog")
    soltos: set[str] = set()
    if dialogo is not None:
        textos_soltos(dialogo, soltos)
    return "\n".join(sorted(soltos))


def canal_completo(base: Base, ctx: dict, arquivo: Path | None = None, fonte: str | None = None,
                   secao: dict[str, str] | None = None, terreno: str = "TOPOGRAFIA",
                   rocha: str | None = "Rocha", par: str = "Eixo Desvio / Greide",
                   inspeciona: Callable[[str], None] | None = None,
                   fecha: bool = True, espera_recusa: bool = False) -> tuple[list[str], float]:
    """Roda ``TRS_CANALCOMPLETO`` pelas duas janelas e devolve (history novo, segundos).

    ``arquivo`` e ``fonte`` respondem a primeira janela (sem eles, valem os padrões). ``secao``
    preenche a segunda; sem ela, o envio usa os padrões. ``inspeciona`` recebe o texto da segunda
    janela antes do envio. ``fecha``: cancela a janela se ela ainda estiver aberta no fim.
    ``espera_recusa``: o envio da segunda janela pode ser recusado com erro (a janela reabre com a
    mensagem); a recusa entra no history devolvido.
    """
    antes = historico(base)
    inicio = time.monotonic()
    abre_comando(base, "TRS_CANALCOMPLETO")
    if not espera_titulo(base, TITULO_ORIGEM, PRAZO_JANELA2):
        raise Falha(f"a primeira janela «{TITULO_ORIGEM}» não abriu em {PRAZO_JANELA2:g} s")
    if fonte is not None:
        acao(base, f"fonte={fonte}")
    if arquivo is not None:
        acao(base, f"arquivo={arquivo}")
    acao(base, "submit")
    if not espera_titulo(base, TITULO_DADOS, PRAZO_JANELA2):
        raise Falha(f"a segunda janela «{TITULO_DADOS}» não abriu; history: {novas(antes, historico(base))[-3:]}")
    if rocha is not None:
        acao(base, f"terreno={terreno}")
        acao(base, f"rocha={rocha}")
    acao(base, f"eixo_perfil={par}")
    for campo, valor in (secao or {}).items():
        acao(base, f"{campo}={valor}")
    if inspeciona is not None:
        inspeciona(texto_da_janela(base))
    recusa = acao(base, "submit", recusa_ok=espera_recusa)
    time.sleep(1.5)
    decorrido = time.monotonic() - inicio
    textos = novas(antes, historico(base))
    if recusa is not None:
        textos.append(recusa)
    ctx.setdefault("tempos", []).append(("TRS_CANALCOMPLETO", decorrido))
    if fecha and janela_aberta(base):
        acao(base, "cancel")
    return textos, decorrido


def projeto_dict(texto: str) -> dict[str, str]:
    """Pares ``chave = valor`` do projeto exportado, sem a ordem e sem a chave ``landxml`` (o caminho
    do LandXML muda entre as cópias do roteiro)."""
    saida: dict[str, str] = {}
    for linha in texto.splitlines():
        s = linha.strip()
        if not s or s.startswith("#") or "=" not in s:
            continue
        chave, valor = s.split("=", 1)
        if chave.strip() != "landxml":
            saida[chave.strip()] = valor.strip()
    return saida


def copia_sintetico(tmp: Path, nome: str) -> Path:
    pasta = tmp / nome
    pasta.mkdir(parents=True, exist_ok=True)
    copia = pasta / "sintetico.xml"
    shutil.copyfile(SINT, copia)
    return copia


def csv_do_desenho(dwg: Path) -> str:
    """CSV de volumes que o ``TRS_VOLUMES`` grava ao lado do desenho salvo."""
    return texto_do(dwg.with_name(f"{dwg.stem}-volumes.csv"))


def q1(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    copia_a = copia_sintetico(tmp, "q1a")
    dwg_a = tmp / "q1a" / "q1a.dwg"
    salva(base, dwg_a)
    textos_a, tempo_a = canal_completo(base, ctx, arquivo=copia_a, secao=SECAO_NOVA)
    exige(textos_a, TRECHO_PRONTO)
    exige(textos_a, "corte total")
    cont_a = contagens(base)
    exp_a = tmp / "q1a-exp.txt"
    exige(exporta(base, exp_a), "Projeto exportado para")
    proj_a = projeto_dict(texto_do(exp_a))
    csv_a = csv_do_desenho(dwg_a)

    # Desenho B: os três botões (importar, seção-tipo, canal) e TRS_VOLUMES, mesmos valores.
    novo(base)
    copia_b = copia_sintetico(tmp, "q1b")
    dwg_b = tmp / "q1b" / "q1b.dwg"
    salva(base, dwg_b)
    exige(importar_landxml(base, copia_b), "LandXML importado")
    exige(secao_tipo(base, SECAO_IGUAL), "Seção-tipo gravada")
    textos_c, _ = roda(base, "TRS_CANALDESVIO", ctx)
    exige(textos_c, TRECHO_CANAL)
    textos_v, _ = roda(base, "TRS_VOLUMES", ctx)
    exige(textos_v, TRECHO_VOLUMES)
    cont_b = contagens(base)
    exp_b = tmp / "q1b-exp.txt"
    exige(exporta(base, exp_b), "Projeto exportado para")
    proj_b = projeto_dict(texto_do(exp_b))
    csv_b = csv_do_desenho(dwg_b)

    if cont_a != cont_b:
        raise Falha(f"contagens por camada diferem: botão único {cont_a}, três botões {cont_b}")
    if proj_a != proj_b:
        difere = sorted(k for k in set(proj_a) | set(proj_b) if proj_a.get(k) != proj_b.get(k))
        raise Falha(f"projeto exportado difere nas chaves {difere[:8]}")
    if csv_a != csv_b:
        raise Falha("o CSV de volumes do botão único difere do dos três botões")
    codigo_a, oraculo_a = volumes(ctx["cli"], exp_a)
    codigo_b, oraculo_b = volumes(ctx["cli"], exp_b)
    if codigo_a != 0 or codigo_b != 0:
        raise Falha(f"oráculo trsul-civil volumes saiu com código {codigo_a} e {codigo_b}")
    if oraculo_a != oraculo_b:
        raise Falha("o oráculo do projeto do botão único difere do dos três botões")
    if linhas_de_dados(oraculo_a) != linhas_de_dados(csv_a.split("\n\n")[0]):
        raise Falha("o CSV do plugin difere do oráculo trsul-civil volumes")
    ctx["q1"] = (cont_a, proj_a)
    return (f"contagens iguais {cont_a}; projeto com {len(proj_a)} chaves iguais; CSV igual e = oráculo; "
            f"botão único {tempo_a:.2f} s")


def q2(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    copia = copia_sintetico(tmp, "q2")
    canal_completo(base, ctx, arquivo=copia, secao=SECAO_NOVA)
    if conta(base) == 0:
        raise Falha("o botão único não desenhou nada antes do desfazer")
    desfaz(base)
    restante = conta(base)
    if restante != 0:
        raise Falha(f"um desfazer deixou {restante} entidades (esperado 0)")
    textos, _ = roda(base, "TRS_VOLUMES", ctx)
    exige(textos, TRECHO_SEM_PROJETO)
    return "um desfazer: 0 entidades; TRS_VOLUMES recusa por falta de projeto"


def q3(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    copia = copia_sintetico(tmp, "q3")
    salva(base, tmp / "q3" / "q3.dwg")
    textos, _ = canal_completo(base, ctx, arquivo=copia, secao=SECAO_NOVA)
    exige(textos, TRECHO_PRONTO)
    cont_1 = contagens(base)
    total_1 = conta(base)
    vistos: list[str] = []
    textos2, _ = canal_completo(base, ctx, inspeciona=vistos.append)
    if not vistos or "1,5" not in vistos[0]:
        raise Falha("a segunda janela não mostrou os valores já gravados (1,5)")
    exige(textos2, TRECHO_PRONTO)
    cont_2 = contagens(base)
    total_2 = conta(base)
    if cont_1 != cont_2 or total_1 != total_2:
        raise Falha(f"rodar de novo mudou o desenho: {cont_1}/{total_1} para {cont_2}/{total_2}")
    return f"janela trouxe os valores; rodar de novo não duplicou ({total_2} entidades)"


def q4(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    copia = copia_sintetico(tmp, "q4")
    secao = {campo: valor for campo, valor in SECAO_NOVA.items() if campo != "talude_solo"}
    vistos: list[str] = []
    textos, _ = canal_completo(base, ctx, arquivo=copia, secao=secao, terreno="Rocha",
                               rocha="TOPOGRAFIA", inspeciona=vistos.append, fecha=False,
                               espera_recusa=True)
    exige(textos, TRECHO_PREENCHA)
    if not janela_aberta(base):
        raise Falha("a segunda janela não reabriu depois do erro")
    if not espera_titulo(base, TITULO_DADOS, PRAZO_JANELA2):
        raise Falha("a janela reaberta não tem o título da segunda")
    no_texto = texto_da_janela(base)
    if TRECHO_PREENCHA not in no_texto:
        raise Falha("a janela reaberta não mostra a mensagem de erro")
    if "0,25" not in no_texto:
        raise Falha("a janela reaberta perdeu o valor digitado do talude de rocha (0,25)")
    escolhas = valores_da_janela(base)
    if escolha_da_janela(escolhas, "terreno") != "Rocha":
        raise Falha(f"a janela reaberta perdeu o terreno escolhido (Rocha): {escolha_da_janela(escolhas, 'terreno')!r}")
    if escolha_da_janela(escolhas, "rocha") != "TOPOGRAFIA":
        raise Falha(f"a janela reaberta perdeu a rocha escolhida (TOPOGRAFIA): {escolha_da_janela(escolhas, 'rocha')!r}")
    if escolha_da_janela(escolhas, "eixo_perfil") != "Eixo Desvio / Greide":
        raise Falha("a janela reaberta perdeu o eixo e o perfil")
    if conta(base) != 0:
        raise Falha(f"o erro deixou {conta(base)} entidades; nada devia ser criado")
    antes_q4 = historico(base)
    acao(base, "talude_solo=1,5")
    acao(base, "submit")
    time.sleep(1.5)
    textos2 = novas(antes_q4, historico(base))
    exige(textos2, TRECHO_PRONTO)
    if conta(base, camada=CAMADA_CANAL) == 0:
        raise Falha("completar a janela não desenhou o canal")
    if janela_aberta(base):
        acao(base, "cancel")
    return "erro «preencha Talude em solo» com a janela reaberta; nada criado; completar e enviar desenha o canal"


def q5(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    copia = copia_sintetico(tmp, "q5")
    base.pede("landxmlimport", {"op": "run", "cmd": f'LANDXMLIMPORT "{copia}"'})
    time.sleep(2.0)
    eixo = cria_eixo(base, [[500000, 7000000], [500000, 7000200]])
    cria_perfil(base, eixo, [(0, 15), (100, 14.8), (200, 14.4)])
    textos, _ = canal_completo(base, ctx, fonte="Objetos deste desenho", secao=SECAO_NOVA,
                               par="Alignment 1 / Profile 1")
    exige(textos, TRECHO_PRONTO)
    if conta(base, camada=CAMADA_CANAL) == 0:
        raise Falha("o canal não foi desenhado com os objetos deste desenho")
    exp = tmp / "q5-exp.txt"
    exige(exporta(base, exp), "Projeto exportado para")
    fonte = projeto_dict(texto_do(exp)).get("fonte")
    if fonte != "desenho":
        raise Falha(f"o projeto ficou com fonte = {fonte} (esperado desenho)")
    return "objetos deste desenho: canal desenhado, fonte = desenho no projeto"


def q6(base: Base, tmp: Path, ctx: dict) -> str:
    copia = prepara(base, tmp, "q6")
    exp_antes = tmp / "q6-antes.txt"
    exige(exporta(base, exp_antes), "Projeto exportado para")
    antes = projeto_dict(texto_do(exp_antes))
    vistos: list[str] = []
    textos, _ = canal_completo(base, ctx, arquivo=copia, inspeciona=vistos.append)
    if not vistos:
        raise Falha("a segunda janela não abriu")
    janela = vistos[0]
    if TRECHO_MANTIDOS not in janela or TRECHO_REVEST not in janela:
        raise Falha("a janela não listou o que fica como está (lados diferentes e revestimento)")
    if "talude_aterro" not in janela:
        raise Falha("a janela não mostrou os campos da seção (sanidade)")
    if "talude_solo" in janela:
        raise Falha("o talude de solo, com lados diferentes, apareceu na janela")
    exige(textos, TRECHO_PRONTO)
    exp_depois = tmp / "q6-depois.txt"
    exige(exporta(base, exp_depois), "Projeto exportado para")
    depois = projeto_dict(texto_do(exp_depois))
    trocadas = sorted(
        k for k in set(antes) | set(depois)
        if (k.startswith(("secao.esquerdo.", "secao.direito.", "secao.talude_solo", "revestimento.")))
        and antes.get(k) != depois.get(k)
    )
    if trocadas:
        raise Falha(f"chaves de lado ou de revestimento mudaram: {trocadas}")
    return "talude de solo fora da janela; lista de mantidos e nota de revestimento; chaves de lado e de revestimento iguais"


def q7(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    copia = copia_sintetico(tmp, "q7")
    # Sem importação prévia: a seção gravada tem faixa de busca 1, e o LandXML entra no cálculo.
    exige(secao_tipo(base, {**SECAO_IGUAL, "geral.faixa_busca": "1"}), "Seção-tipo gravada")
    textos, _ = canal_completo(base, ctx, arquivo=copia, secao=SECAO_NOVA, espera_recusa=True)
    exige(textos, TRECHO_FICARAM)
    if TRECHO_PRONTO in " ".join(textos) or TRECHO_VOLUMES in " ".join(textos):
        raise Falha("a falha de cálculo ainda saiu com canal ou volumes")
    if conta(base, camada=CAMADA_CANAL) != 0:
        raise Falha("o canal foi desenhado mesmo com o cálculo falhando")
    doc = doc_id(base)
    eixo = conta(base, camada=CAMADA_EIXO)
    perfil = conta(base, camada=CAMADA_PERFIL)
    superficies = handles_da_classe(base, doc, CLASSE_SUPERFICIE)
    if eixo != 1 or perfil != 3 or len(superficies) != 2:
        raise Falha(f"gravados antes do cálculo: eixo {eixo}, perfil {perfil} entidades, "
                    f"superfícies {len(superficies)} (esperado 1, 3 e 2)")
    exp = tmp / "q7-exp.txt"
    exige(exporta(base, exp), "Projeto exportado para")
    proj = projeto_dict(texto_do(exp))
    if proj.get("secao.faixa_busca") != "1":
        raise Falha(f"o projeto gravado tem faixa de busca {proj.get('secao.faixa_busca')!r} (esperado 1)")
    return (f"sem importação prévia: cálculo falhou com «os dados ficaram gravados»; projeto com faixa 1; "
            f"eixo {eixo}, perfil {perfil} entidades, superfícies {len(superficies)}; sem canal")


def q8(base: Base, tmp: Path, ctx: dict) -> str:
    tempos = ctx.get("tempos", [])
    lento = [(c, s) for c, s in tempos if s > PRAZO_CALCULO_S]
    resumo = "; ".join(f"{c} {s:.2f} s" for c, s in tempos)
    if not tempos:
        raise Falha("nenhum comando foi cronometrado")
    if lento:
        raise Falha(f"comandos acima de {PRAZO_CALCULO_S:g} s: {lento}")
    return f"tempos: {resumo}"


def q9(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    copia = copia_sintetico(tmp, "q9")
    textos1, _ = canal_completo(base, ctx, arquivo=copia, secao=SECAO_NOVA)
    exige(textos1, TRECHO_PRONTO)
    if evidencia(textos1, TRECHO_VELHA) is not None:
        raise Falha("a primeira rodada já avisou superfície velha")
    revisa_terreno(copia, 1.0)
    for rodada in (2, 3):
        textos, _ = canal_completo(base, ctx, arquivo=copia, secao=SECAO_NOVA)
        exige(textos, TRECHO_PRONTO)
        if evidencia(textos, TRECHO_VELHA) is None or evidencia(textos, TRECHO_VELHA_CANAL) is None:
            raise Falha(f"rodada {rodada}: não avisou que as superfícies podem ser do arquivo antigo")
        if evidencia(textos, TRECHO_MUDOU) is not None:
            raise Falha(f"rodada {rodada}: saiu a frase do LandXML mudado (M7)")
    doc = doc_id(base)
    velhas = handles_da_classe(base, doc, CLASSE_SUPERFICIE)
    if len(velhas) != 2:
        raise Falha(f"{len(velhas)} superfícies antes de apagar (esperado 2)")
    apaga_entidades(base, doc, velhas)
    if handles_da_classe(base, doc, CLASSE_SUPERFICIE):
        raise Falha("as superfícies não saíram do desenho")
    textos4, _ = canal_completo(base, ctx, arquivo=copia, secao=SECAO_NOVA)
    exige(textos4, TRECHO_PRONTO)
    if evidencia(textos4, TRECHO_VELHA) is not None:
        raise Falha("o aviso de superfície velha continuou depois de apagar as superfícies")
    nova = len(handles_da_classe(base, doc, CLASSE_SUPERFICIE))
    if nova != 2:
        raise Falha(f"{nova} superfícies depois de rodar com o desenho limpo (esperado 2)")
    return ("terreno revisado (+1 m, mesmo arquivo): aviso na rodada 2 e na 3; apagadas as superfícies, "
            "a rodada 4 importa as novas e não avisa")


def q10(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    copia = copia_sintetico(tmp, "q10")
    textos1, _ = canal_completo(base, ctx, arquivo=copia, secao=SECAO_NOVA)
    exige(textos1, TRECHO_PRONTO)
    antes = contagens(base)
    total_antes = conta(base)
    base.pede("trava da camada do canal", {"op": "run", "cmd": f"LAYER LOCK {CAMADA_CANAL}"})
    time.sleep(1.0)
    textos2, _ = canal_completo(base, ctx, arquivo=copia, secao=SECAO_NOVA, espera_recusa=True)
    if TRECHO_PRONTO in " ".join(textos2):
        raise Falha("saiu pronto com a camada do canal travada")
    trava = exige(textos2, "camada travada")
    exige(textos2, "desfaça uma vez (UNDO)")
    desfaz(base)
    depois = contagens(base)
    total_depois = conta(base)
    base.pede("destrava da camada do canal", {"op": "run", "cmd": f"LAYER UNLOCK {CAMADA_CANAL}"})
    if depois != antes or total_depois != total_antes:
        raise Falha(f"um undo não restaurou o desenho: {antes}/{total_antes} para {depois}/{total_depois}")
    inicio = max(trava.find("TRS_"), 0)
    return f"mensagem «{trava[inicio:inicio + 200]}»; um undo restaurou {total_depois} entidades e as contagens"


def q11(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    copia = copia_sintetico(tmp, "q11")
    textos1, _ = canal_completo(base, ctx, arquivo=copia, secao=SECAO_NOVA)
    exige(textos1, TRECHO_PRONTO)
    eixo_antigo = handles_na_camada(base, CAMADA_EIXO)
    perfil_antigo = handles_na_camada(base, CAMADA_PERFIL)
    if len(eixo_antigo) != 1 or not perfil_antigo:
        raise Falha(f"o LandXML deveria deixar 1 eixo e o perfil desenhados; há {len(eixo_antigo)} e {len(perfil_antigo)}")
    eixo_novo = cria_eixo(base, [[500000, 7000000], [500000, 7000200]])
    cria_perfil(base, eixo_novo, [(0, 15), (100, 14.8), (200, 14.4)])
    textos2, _ = canal_completo(base, ctx, fonte="Objetos deste desenho", secao=SECAO_NOVA,
                                par=PAR_DO_DESENHO)
    exige(textos2, TRECHO_SAIRAM)
    exige(textos2, TRECHO_PRONTO)
    eixo_depois = handles_na_camada(base, CAMADA_EIXO)
    perfil_depois = handles_na_camada(base, CAMADA_PERFIL)
    if eixo_depois or perfil_depois:
        raise Falha(f"ainda há eixo ({len(eixo_depois)}) ou perfil ({len(perfil_depois)}) do LandXML desenhados")
    eixos = eixos_no_desenho(base, doc_id(base))
    if eixos != [eixo_novo]:
        raise Falha(f"os eixos do desenho são {eixos} (esperado só o novo, {eixo_novo})")
    return (f"LandXML → objetos do desenho: aviso «saíram do desenho»; eixo {eixo_antigo} e perfil "
            f"{perfil_antigo} saíram; sobrou só o eixo novo {eixo_novo}")


CASOS: list[tuple[str, str, Callable[[Base, Path, dict], str]]] = [
    ("Q1", "botão único = três botões + TRS_VOLUMES: contagens, projeto e CSV iguais; CSV = oráculo", q1),
    ("Q2", "um desfazer depois do botão único tira tudo e deixa o desenho sem projeto", q2),
    ("Q3", "rodar de novo: a janela traz os valores; nada duplica", q3),
    ("Q4", "talude de solo vazio: janela reabre com a mensagem e com terreno e rocha fora do padrão; nada criado; completar desenha", q4),
    ("Q5", "fonte «Objetos deste desenho»: canal desenhado e fonte = desenho", q5),
    ("Q6", "lados diferentes e revestimento: campo some, mantidos listados, chaves iguais", q6),
    ("Q7", "cálculo que falha sem importação prévia: eixo, perfil e superfícies gravados; projeto gravado; sem canal", q7),
    ("Q8", "tempo de cada comando; falha acima de 30 s", q8),
    ("Q9", "terreno revisado (mesmo arquivo, +1 m): aviso nas rodadas 2 e 3; some depois de apagar as superfícies", q9),
    ("Q10", "camada do canal travada: mensagem com UNDO; um undo restaura as contagens", q10),
    ("Q11", "LandXML → objetos do desenho: o eixo e o perfil do LandXML saem", q11),
]


def rodar(bin_base: Path, lib: Path, cli: Path, tempo: float) -> int:
    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trs_canal_completo_") as tmp_nome:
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
    parser = argparse.ArgumentParser(description="Integração do TRS_CANALCOMPLETO (passo 4D).")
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

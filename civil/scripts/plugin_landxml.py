#!/usr/bin/env python3
"""Integração do importar LandXML e da seção-tipo no CAD (passo 4B).

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada, como ``plugin_projeto.py``, e roda os casos L1 a L11 num ``tempfile.TemporaryDirectory``.
As janelas são conduzidas pela automação (``start`` com o cliente ``ci``, depois ``action
plugin_dialog`` com o mesmo ``client_id``). A segunda janela do importar só é mandada depois que o
``state`` mostra o título "TRSul: superfícies e eixo do LandXML" (até 5 s). Cada caso imprime ``ok``
com a evidência ou ``FALHOU`` com o motivo. Sai 0 só se todos passam.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_landxml.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60]

Só biblioteca padrão. Código de saída 1 também quando a conversa com a base se perde.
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
import xml.etree.ElementTree as ET
from collections.abc import Callable
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
EXEMPLO = RAIZ_CIVIL / "crates" / "civil_cli" / "exemplos" / "projeto-exemplo.txt"
SINT = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
CLIENTE = "ci"  # dono dos comandos de janela (start e action com este client_id)
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo
TITULO_ESCOLHA = "TRSul: superfícies e eixo do LandXML"
PRAZO_JANELA2 = 5.0
TITULO_SECAO = "TRSul: seção-tipo do canal"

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


def janela_aberta(base: Base) -> bool:
    estado = base.pede("state (janela)", {"op": "state"}, envelope=True) or {}
    return procura_chave(estado, "plugin_dialog") is not None


def titulo_da_janela(base: Base) -> str | None:
    """Título da janela de diálogo aberta, ou ``None`` (lido do ``state``)."""
    estado = base.pede("state (titulo)", {"op": "state"}, envelope=True) or {}
    dialogo = procura_chave(estado, "plugin_dialog")
    titulo = procura_chave(dialogo, "title") if dialogo is not None else None
    return titulo if isinstance(titulo, str) else None


def espera_titulo(base: Base, titulo: str, prazo: float) -> bool:
    """Espera até ``prazo`` segundos o ``state`` mostrar ``titulo`` na janela aberta."""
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


def sucesso(resposta: dict, rotulo: str) -> None:
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} respondeu sem ok: {json.dumps(resposta, ensure_ascii=False)[:200]}")


def novo(base: Base) -> None:
    sucesso(base.pede("new", {"op": "new"}), "new")


def acao(base: Base, valor: str, recusa_ok: bool = False) -> str | None:
    """Manda uma ação ``plugin_dialog`` com o cliente ``ci``.

    Sem ``ok`` é falha do caso. Com ``recusa_ok=True`` (o ``submit`` de uma janela que recusa o
    pedido), devolve o texto da recusa, que a base traz em ``error``, para o caso conferir.
    """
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


def janela_comando(base: Base, comando: str, passos: list[str]) -> list[str]:
    """Abre ``comando`` (janela única), manda cada ação e devolve as linhas novas do ``history``."""
    antes = historico(base)
    abre_comando(base, comando)
    for valor in passos:
        acao(base, valor)
    time.sleep(1)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao(base, "cancel")
    return textos


def importar_landxml(base: Base, arquivo: Path, escolha: list[str]) -> list[str]:
    """Primeira janela (arquivo, submit), espera a segunda (até 5 s) e manda ``escolha`` + submit."""
    antes = historico(base)
    abre_comando(base, "TRS_IMPORTARLANDXML")
    acao(base, f"arquivo={arquivo}")
    acao(base, "submit")
    if not espera_titulo(base, TITULO_ESCOLHA, PRAZO_JANELA2):
        raise Falha(
            f"a segunda janela «{TITULO_ESCOLHA}» não abriu em {PRAZO_JANELA2:g} s "
            f"(janela atual: {titulo_da_janela(base)!r})")
    for valor in escolha:
        acao(base, valor)
    recusa = acao(base, "submit", recusa_ok=True)
    time.sleep(1.5)
    textos = novas(antes, historico(base))
    if recusa is not None:
        textos.append(recusa)
    if janela_aberta(base):
        acao(base, "cancel")
    return textos


def limpa_comando(base: Base) -> None:
    """Cancela um comando interativo que tenha ficado ativo; a resposta não importa aqui."""
    req: dict = {"op": "cancel"}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    base.pede("cancel (limpeza)", req, envelope=True)



TRECHO_IMPORTADO = "LandXML importado"
TRECHO_SECAO = "Seção-tipo gravada"
TRECHO_EXPORTADO = "Projeto exportado para"
TRECHO_SEM_PROJETO = "não tem projeto TRSul"
TRECHO_AECC = "objetos do Civil 3D (AECC)"
TRECHO_JA_ESTAO = "já estão no desenho"
TRECHO_INCOMPLETO = "aviso: projeto ainda incompleto"
TRECHO_INTERNO = "é interno"
TRECHO_SEM_ROCHA = "já estão no desenho e «Rocha» não"
TRECHO_ARQUIVO_ANTIGO = "vieram do arquivo antigo"
CAMADA_EIXO = "TRS-DESVIO-EIXO"
CAMADA_PERFIL = "TRS-DESVIO-PERFIL"
CLASSE_SUPERFICIE = "AECC_TIN_SURFACE"
ESCOLHA_TOPO = ["terreno=TOPOGRAFIA", "rocha=Rocha", "eixo_perfil=Eixo Desvio / Greide"]

# Valores da seção-tipo do exemplo (L5): lados iguais, salvo o talude em solo (1,5 e 2).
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


def com(valores: dict[str, str], **trocas: str) -> dict[str, str]:
    """Cópia dos valores com as trocas (chaves com ponto viram ``_``, como em ``**``)."""
    saida = dict(valores)
    for chave, valor in trocas.items():
        saida[chave.replace("_", ".", 1)] = valor
    return saida


def exporta(base: Base, caminho: Path) -> list[str]:
    return janela_comando(base, "TRS_PROJETO", ["acao=1", f"exportar={caminho}", "submit"])


def exporta_recusada(base: Base, caminho: Path) -> str:
    """Abre TRS_PROJETO para exportar quando não há projeto: o ``submit`` é recusado.

    Devolve o texto da recusa (o ``error`` da base); se ela não veio, junta as linhas novas do
    ``history``. Não é ``exporta``, porque ali a recusa do ``submit`` faz o caso falhar.
    """
    antes = historico(base)
    abre_comando(base, "TRS_PROJETO")
    acao(base, "acao=1")
    acao(base, f"exportar={caminho}")
    recusa = acao(base, "submit", recusa_ok=True)
    time.sleep(1)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao(base, "cancel")
    if recusa is not None:
        return recusa
    return "\n".join(textos)


def secao_tipo(base: Base, valores: dict[str, str]) -> list[str]:
    """Abre TRS_SECAOTIPO, preenche os campos e confirma; devolve as linhas novas do ``history``."""
    antes = historico(base)
    abre_comando(base, "TRS_SECAOTIPO")
    if not espera_titulo(base, TITULO_SECAO, PRAZO_JANELA2):
        raise Falha(f"a janela «{TITULO_SECAO}» não abriu em {PRAZO_JANELA2:g} s "
                    f"(janela atual: {titulo_da_janela(base)!r})")
    for campo, valor in valores.items():
        acao(base, f"{campo}={valor}")
    recusa = acao(base, "submit", recusa_ok=True)
    time.sleep(1.5)
    textos = novas(antes, historico(base))
    if recusa is not None:
        textos.append(recusa)
    if janela_aberta(base):
        acao(base, "cancel")
    return textos


def texto_do(caminho: Path) -> str:
    if not caminho.is_file():
        raise Falha(f"o arquivo exportado não existe: {caminho}")
    return caminho.read_text(encoding="utf-8")


def linhas_de_chave(texto: str) -> list[str]:
    return [linha.strip() for linha in texto.split("\n")
            if linha.strip() and not linha.strip().startswith("#")]


def tem_linha(texto: str, linha: str) -> bool:
    return linha in linhas_de_chave(texto)


def conta_entidades(base: Base, camada: str | None = None, tipo: str | None = None) -> int:
    """Quantas entidades (legado ``query``) estão na camada ou têm o tipo dado."""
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


def superficies_aecc(base: Base) -> int:
    """Superfícies AECC do desenho (classe ``AECC_TIN_SURFACE``)."""
    return conta_entidades(base, tipo=CLASSE_SUPERFICIE)


def volumes(cli: Path, arquivo: Path) -> tuple[int, str]:
    """Roda ``trsul-civil volumes`` e devolve (código de saída, stdout)."""
    proc = subprocess.run([str(cli), "volumes", str(arquivo)], capture_output=True,
                          text=True, encoding="utf-8", errors="replace", timeout=300)
    return proc.returncode, proc.stdout


def exige(textos: list[str], trecho: str) -> str:
    achado = evidencia(textos, trecho)
    if achado is None:
        raise Falha(f"o history não mostrou «{trecho}»")
    return achado


def nao_tem(textos: list[str], trecho: str) -> None:
    if evidencia(textos, trecho) is not None:
        raise Falha(f"o history mostrou «{trecho}», que não devia")


def importar(base: Base, arquivo: Path, escolha: list[str] = ESCOLHA_TOPO) -> list[str]:
    return importar_landxml(base, arquivo, escolha)


def exporta_para(base: Base, tmp: Path, nome: str) -> Path:
    saida = tmp / nome
    exige(exporta(base, saida), TRECHO_EXPORTADO)
    return saida


def l1(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    textos = importar(base, SINT)
    ok = exige(textos, TRECHO_IMPORTADO)
    exige(textos, TRECHO_INCOMPLETO)
    saida = tmp / "l1.txt"
    exige(exporta(base, saida), TRECHO_EXPORTADO)
    txt = texto_do(saida)
    for linha in (f"landxml = {SINT}", "superficie.terreno = TOPOGRAFIA", "superficie.rocha = Rocha",
                  "eixo = Eixo Desvio", "perfil = Greide"):
        if not tem_linha(txt, linha):
            raise Falha(f"o projeto exportado não tem a linha «{linha}»")
    eixo = conta_entidades(base, camada=CAMADA_EIXO)
    perfil = conta_entidades(base, camada=CAMADA_PERFIL)
    aecc = superficies_aecc(base)
    if eixo != 1:
        raise Falha(f"{eixo} entidades em {CAMADA_EIXO} (esperado 1)")
    if perfil != 3:
        raise Falha(f"{perfil} entidades em {CAMADA_PERFIL} (esperado 3: polilinha, linha de referência e texto)")
    if aecc != 2:
        raise Falha(f"{aecc} superfícies {CLASSE_SUPERFICIE} (esperado 2)")
    ctx["l1"] = txt
    return f"{ok}; eixo {eixo}, perfil {perfil}, superfícies {aecc}; {TRECHO_INCOMPLETO}"


def l2(base: Base, tmp: Path, ctx: dict) -> str:
    textos = importar(base, SINT)
    exige(textos, TRECHO_JA_ESTAO)
    eixo = conta_entidades(base, camada=CAMADA_EIXO)
    perfil = conta_entidades(base, camada=CAMADA_PERFIL)
    aecc = superficies_aecc(base)
    if eixo != 1:
        raise Falha(f"ao rodar de novo, {eixo} entidades em {CAMADA_EIXO} (esperado 1)")
    if perfil != 3:
        raise Falha(f"ao rodar de novo, {perfil} entidades em {CAMADA_PERFIL} (esperado 3)")
    if aecc != 2:
        raise Falha(f"ao rodar de novo, {aecc} superfícies AECC (esperado 2)")
    return f"eixo {eixo}, perfil {perfil}, superfícies {aecc}; {TRECHO_JA_ESTAO}"


def l3(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    run = base.pede("run LANDXMLIMPORT", {"op": "run", "cmd": f'LANDXMLIMPORT "{SINT}"'})
    if run.get("ok") is not True:
        raise Falha(f"LANDXMLIMPORT falhou: {json.dumps(run, ensure_ascii=False)[:200]}")
    time.sleep(2)
    if janela_aberta(base):
        raise Falha("já havia uma janela aberta antes de TRS_IMPORTARLANDXML")
    antes = historico(base)
    base.pede("run TRS_IMPORTARLANDXML", {"op": "run", "cmd": "TRS_IMPORTARLANDXML"})
    time.sleep(1)
    textos = novas(antes, historico(base))
    motivo = exige(textos, f"TRS_IMPORTARLANDXML: desenho com {TRECHO_AECC}")
    if not janela_aberta(base):
        raise Falha("o aviso AECC não deixou a janela de importar aberta")
    titulo = titulo_da_janela(base)
    if titulo != "TRSul: importar LandXML":
        raise Falha(f"a janela aberta é {titulo!r}, não «TRSul: importar LandXML»")
    limpa_comando(base)
    if janela_aberta(base):
        raise Falha("a janela de importar não fechou com o cancelar")
    saida = tmp / "l3.txt"
    exige([exporta_recusada(base, saida)], TRECHO_SEM_PROJETO)
    if saida.exists():
        raise Falha("o cancelar da janela AECC gravou o projeto no desenho")
    return f"{motivo}; janela aberta; cancelada sem projeto"


def l4(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    exige(importar(base, SINT), TRECHO_IMPORTADO)
    sucesso(base.pede("undo 1", {"op": "undo"}), "undo")
    aecc = superficies_aecc(base)
    if aecc != 0:
        raise Falha(f"o primeiro desfazer deixou {aecc} superfícies AECC (esperado 0)")
    mostrado = janela_comando(base, "TRS_PROJETO", ["acao=2", "submit"])
    exige(mostrado, "eixo = Eixo Desvio")
    sucesso(base.pede("undo 2", {"op": "undo"}), "undo")
    saida = tmp / "l4.txt"
    exige([exporta_recusada(base, saida)], TRECHO_SEM_PROJETO)
    eixo = conta_entidades(base, camada=CAMADA_EIXO)
    if eixo != 0:
        raise Falha(f"o segundo desfazer deixou {eixo} entidades em {CAMADA_EIXO} (esperado 0)")
    return "1º desfazer: 0 AECC e projeto mantido; 2º desfazer: sem projeto e 0 no eixo"


def l5(base: Base, tmp: Path, ctx: dict) -> str:
    cli = ctx["cli"]
    textos = secao_tipo(base, SECAO_EXEMPLO)
    motivo = exige(textos, TRECHO_SECAO)
    saida = tmp / "l5.txt"
    exige(exporta(base, saida), TRECHO_EXPORTADO)
    txt = texto_do(saida)
    for linha in ("secao.esquerdo.talude_solo = 1,5", "secao.direito.talude_solo = 2",
                  "secao.talude_aterro = 2", "revestimento.material = concreto projetado"):
        if not tem_linha(txt, linha):
            raise Falha(f"o projeto exportado não tem a linha «{linha}»")
    codigo, saida_exemplo = volumes(cli, EXEMPLO)
    codigo_desenho, saida_desenho = volumes(cli, saida)
    if codigo_desenho != 0:
        raise Falha(f"volumes do exportado saiu com código {codigo_desenho}")
    if codigo != 0:
        raise Falha(f"volumes do exemplo saiu com código {codigo}")
    if saida_desenho != saida_exemplo:
        raise Falha("o volumes do exportado difere do volumes do exemplo")
    ctx["l5"] = saida
    return f"{motivo}; volumes idêntico ao do exemplo ({len(saida_exemplo)} caracteres)"


def l6(base: Base, tmp: Path, ctx: dict) -> str:
    abre_comando(base, "TRS_SECAOTIPO")
    if not espera_titulo(base, TITULO_SECAO, PRAZO_JANELA2):
        raise Falha(f"a janela «{TITULO_SECAO}» não abriu")
    estado = base.pede("state (seção)", {"op": "state"}, envelope=True) or {}
    diferentes = []
    for campo in ("esq.talude_solo", "dir.talude_solo", "geral.faixa_busca", "rev.material"):
        achado = valor_no_estado(estado, campo)
        if achado != SECAO_EXEMPLO[campo]:
            diferentes.append(f"{campo}={achado!r}")
    acao(base, "cancel")
    if diferentes:
        raise Falha("a janela não mostrou os valores gravados em L5: " + ", ".join(diferentes))
    return "a janela abriu com os valores gravados em L5 (lidos do estado)"


def valor_no_estado(obj, campo: str):
    """Valor de um controle com o id dado no ``state`` (procura em profundidade)."""
    if isinstance(obj, dict):
        if obj.get("id") == campo:
            for chave in ("value", "text", "default"):
                if chave in obj and obj[chave] is not None:
                    return obj[chave]
        for v in obj.values():
            achado = valor_no_estado(v, campo)
            if achado is not None:
                return achado
    elif isinstance(obj, list):
        for v in obj:
            achado = valor_no_estado(v, campo)
            if achado is not None:
                return achado
    return None


def l7(base: Base, tmp: Path, ctx: dict) -> str:
    textos = secao_tipo(base, com(SECAO_EXEMPLO, esq_talude_solo="abc"))
    motivo = exige(textos, "não é um número")
    saida = tmp / "l7.txt"
    exige(exporta(base, saida), TRECHO_EXPORTADO)
    if texto_do(saida) != texto_do(ctx["l5"]):
        raise Falha("a recusa de L7 mudou o projeto (difere do exportado em L5)")
    return motivo


def l8(base: Base, tmp: Path, ctx: dict) -> str:
    textos = secao_tipo(base, com(SECAO_EXEMPLO, geral_largura_fundo=""))
    motivo = exige(textos, "preencha «Largura do fundo (m)»")
    saida = tmp / "l8.txt"
    exige(exporta(base, saida), TRECHO_EXPORTADO)
    if texto_do(saida) != texto_do(ctx["l5"]):
        raise Falha("a recusa de L8 mudou o projeto (difere do exportado em L5)")
    return motivo


def l9(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    exige(importar(base, SINT), TRECHO_IMPORTADO)
    antes = exporta_para(base, tmp, "l9-antes.txt")
    exige(secao_tipo(base, SECAO_EXEMPLO), TRECHO_SECAO)
    sucesso(base.pede("undo", {"op": "undo"}), "undo")
    depois = exporta_para(base, tmp, "l9-depois.txt")
    if antes.read_bytes() != depois.read_bytes():
        raise Falha("o desfazer não devolveu o projeto ao que era antes da seção-tipo")
    return "exportado depois do desfazer é igual ao de antes da seção-tipo"


def l10(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    exige(secao_tipo(base, SECAO_EXEMPLO), TRECHO_SECAO)
    pasta = tmp / "pasta com espaço"
    pasta.mkdir()
    copia = pasta / "terreno x.xml"
    copia.write_bytes(SINT.read_bytes())
    textos = importar(base, copia)
    exige(textos, TRECHO_IMPORTADO)
    nao_tem(textos, TRECHO_INCOMPLETO)
    aecc = superficies_aecc(base)
    if aecc != 2:
        raise Falha(f"{aecc} superfícies AECC (esperado 2)")
    saida = tmp / "l10.txt"
    exige(exporta(base, saida), TRECHO_EXPORTADO)
    codigo, _ = volumes(ctx["cli"], saida)
    if codigo != 0:
        raise Falha(f"volumes do projeto gravado saiu com código {codigo}")
    return f"caminho com espaço; {aecc} superfícies AECC; volumes com código 0"


def l10b(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    sem_rocha = com(SECAO_EXEMPLO, esq_talude_rocha="", dir_talude_rocha="")
    exige(secao_tipo(base, sem_rocha), TRECHO_SECAO)
    textos = importar(base, SINT)
    exige(textos, TRECHO_IMPORTADO)
    motivo = exige(textos, TRECHO_INCOMPLETO)
    if "talude_rocha" not in motivo:
        raise Falha(f"o aviso não cita talude_rocha: {motivo}")
    return motivo


def copia_sem_rocha(origem: Path, destino: Path) -> None:
    """Cópia do LandXML sem a superfície ``Rocha`` (só biblioteca padrão)."""
    ns = "http://www.landxml.org/schema/LandXML-1.2"
    ET.register_namespace("", ns)
    arvore = ET.parse(origem)
    superficies = arvore.getroot().find(f"{{{ns}}}Surfaces")
    if superficies is None:
        raise Falha(f"o LandXML de teste não tem <Surfaces>: {origem}")
    for superficie in list(superficies):
        if superficie.get("name") == "Rocha":
            superficies.remove(superficie)
    arvore.write(destino, encoding="utf-8", xml_declaration=True)


def l12(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    sem_rocha = tmp / "semrocha.xml"
    copia_sem_rocha(SINT, sem_rocha)
    exige(importar(base, sem_rocha, ["terreno=TOPOGRAFIA", "rocha=(sem rocha)",
                                     "eixo_perfil=Eixo Desvio / Greide"]), TRECHO_IMPORTADO)
    aecc = superficies_aecc(base)
    if aecc != 1:
        raise Falha(f"{aecc} superfícies AECC depois de importar sem rocha (esperado 1)")
    textos = importar(base, SINT)
    motivo = exige(textos, TRECHO_SEM_ROCHA)
    aecc = superficies_aecc(base)
    if aecc != 1:
        raise Falha(f"{aecc} superfícies AECC depois do parcial (esperado 1: a rocha não entra)")
    return f"{motivo}; superfícies AECC {aecc}"


def l13(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    copia = tmp / "c.xml"
    copia.write_bytes(SINT.read_bytes())
    exige(importar(base, copia), TRECHO_IMPORTADO)
    t = copia.stat().st_mtime
    os.utime(copia, (t + 100, t + 100))
    return exige(importar(base, copia), TRECHO_ARQUIVO_ANTIGO)


def l11(base: Base, tmp: Path, ctx: dict) -> str:
    mensagens = []
    for comando in ("TRS_IMPORTARLANDXML_LER", "TRS_IMPORTARLANDXML_EXECUTAR", "TRS_SECAOTIPO_EXECUTAR"):
        antes = historico(base)
        base.pede(f"run {comando}", {"op": "run", "cmd": comando})
        time.sleep(1)
        mensagens.append(exige(novas(antes, historico(base)), TRECHO_INTERNO))
    return f"{len(mensagens)} comandos internos responderam «é interno»"


CASOS: list[tuple[str, str, Callable[[Base, Path, dict], str]]] = [
    ("L1", "new; importar SINT (TOPOGRAFIA, Rocha, par); exportar; entidades; 2 AECC; aviso de incompleto", l1),
    ("L2", "rodar L1 de novo no mesmo desenho", l2),
    ("L5", "seção-tipo do exemplo no desenho de L1; exportar; volumes igual ao do exemplo", l5),
    ("L6", "reabrir TRS_SECAOTIPO: valores gravados aparecem na janela; cancelar", l6),
    ("L7", "talude em solo «abc»: recusado, projeto igual ao de L5", l7),
    ("L8", "largura do fundo vazia: recusada, projeto igual ao de L5", l8),
    ("L9", "L1, seção-tipo, desfazer: projeto igual ao de antes da seção", l9),
    ("L3", "LANDXMLIMPORT direto; TRS_IMPORTARLANDXML com aviso (AECC) e janela aberta; cancelar sem gravar", l3),
    ("L4", "L1; desfazer uma vez (AECC sai, projeto fica); desfazer de novo (sem projeto, sem eixo)", l4),
    ("L10", "seção-tipo primeiro (sem projeto); importar cópia em pasta com espaço; sem aviso de incompleto", l10),
    ("L10b", "seção-tipo com talude em rocha vazio; importar com Rocha: aviso cita talude_rocha", l10b),
    ("L11", "comandos internos sem pedido respondem «é interno»", l11),
    ("L12", "LandXML sem Rocha importado; depois o SINT completo: só o terreno já está no desenho (parcial), sem nova rodada do LANDXMLIMPORT", l12),
    ("L13", "importar c.xml; mudar a data do arquivo; importar de novo: aviso de arquivo antigo (o registro foi gravado)", l13),
]


def rodar(bin_base: Path, lib: Path, cli: Path, tempo: float) -> int:
    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trs_landxml_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        base = None
        ctx = {"cli": cli}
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
            if stderr_path.exists():
                ultimas = stderr_path.read_text(encoding="utf-8", errors="replace").splitlines()[-40:]
                if falhas:
                    print("--- últimas 40 linhas do stderr da base ---", file=sys.stderr)
                    for linha in ultimas:
                        print(linha, file=sys.stderr)
    return 0 if falhas == 0 else 1


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Integração do importar LandXML e da seção-tipo (passo 4B).")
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

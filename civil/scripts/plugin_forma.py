#!/usr/bin/env python3
"""Integração da prancha de fôrma (``TRS_FORMAPRANCHA``, Parte 2C3) no CAD: casos F1 a F8.

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin embarcada e
``SCRIPTCOMMANDS=1``, num ``tempfile.TemporaryDirectory``. As peças são criadas aqui (BOX, CYLINDER, SUBTRACT) e
recebem o concreto por ``TRS_CONCRETO``; nenhum dado do cliente entra.

- F1: caixa com furo (4 × 3 × 2 menos um cilindro de raio 0,5): ``TRS_FORMAPRANCHA`` com PDF; o número de janelas
  do history bate com as viewports da camada ``FOR_JANELA``; há entidades ``FOR_*`` e textos de cota nessas camadas.
- F2: acrescenta um corte vertical (dois cliques) e um horizontal (elevação 1,00); inverte um corte.
- F3: edição (``TRS_FORMAPRANCHAREFAZER``): muda o nome da vista frontal e a escala; a mensagem diz «refeita».
- F4: move a peça e a gira 30°; ``TRS_FORMAPRANCHAREFAZER`` com «Todas»: «refeita(s), 0 com erro».
- F5: move a peça, edita a prancha e acrescenta um corte vertical clicado na posição de agora (a armadilha): refaz
  sem erro e o corte novo continua no ponto clicado.
- F6: ``TRS_FORMAPRANCHAAPAGAR``: a prancha sai e as entidades ``FOR_*`` somem; o sólido e o concreto ficam.
- F7: erros: sólido sem concreto, escala «abc», elevação fora da peça, e ``SCRIPTCOMMANDS 0`` (o comando não muda
  o desenho).
- F8: um ``U`` (undo) tira a prancha gerada em F1.

Os números vêm do history (``TRS_FORMAPRANCHA: prancha ... desenhada: ... N desenho(s)``) e do desenho.
Fora da faixa, o caso falha e mostra o número medido. Cada caso deixa o desenho como está para o seguinte.
"""

from __future__ import annotations

import argparse
import collections
import json
import math
import os
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
CLIENTE = "ci"  # dono dos comandos de janela (start e action com este client_id)
PRAZO_PADRAO = 30.0
PRAZO_ENCERRAR = 10
PRAZO_JANELA = 5.0
PRAZO_MENSAGEM = 15.0
COMANDO_CONCRETO = "TRS_CONCRETO"
TITULO_CONCRETO = "TRSul: concreto"
COMANDO_REMOVER = "TRS_CONCRETOREMOVER"
COMANDO_QUANTITATIVOS = "TRS_BIMQUANTITATIVOS"
COMANDO_PILAR = "TRS_PILAR"
TITULO_PILAR = "TRSul BIM: Pilar 3D"
COMANDO_EXPORTAR = "TRS_EXPORTARIFC"
TITULO_EXPORTAR = "TRSul BIM: exportar IFC"
COMANDO_CORTE = "TRS_ARMADURACORTE"
TITULO_CORTE = "TRSul: corte de armaduras"
EPSG = "31982"
CAMADA_CORTE = "ARM_CORTE_CONCRETO"
SOLIDO = "3D Solid"  # nome do tipo no query (o display_type e o type das entidades)
TOLERANCIA = 0.0005  # as medidas saem com três casas
RE_CONCRETO = re.compile(r"volume ([\d.]+,\d{3}) m³, fôrma ([\d.]+,\d{3}) m²")


class Interrompido(Exception):
    """A conversa com a base se perdeu; os casos seguintes não seriam confiáveis."""


class Falha(Exception):
    """Um caso não se confirmou; a mensagem diz o motivo, em português."""


class Pulado(Exception):
    """Um caso não roda neste ambiente."""


SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo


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

    def pede(self, rotulo: str, req: dict, envelope: bool = False) -> dict:
        """Envia ``req`` e devolve a resposta JSON. Conversa perdida levanta ``Interrompido``.

        Com ``envelope=True`` acrescenta ``protocol`` e ``request_id`` (exigido por ``state``, ``history``,
        ``start``, ``save``, ``open`` e pelas ``action`` de janela).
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


def sucesso(resposta: dict, rotulo: str) -> None:
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} respondeu sem ok: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def doc_id(base: Base) -> int | None:
    estado = base.pede("state (document_id)", {"op": "state"}, envelope=True) or {}
    doc = procura_chave(estado, "document_id")
    return doc if isinstance(doc, int) else None


def janela_aberta(base: Base) -> bool:
    estado = base.pede("state (janela)", {"op": "state"}, envelope=True) or {}
    return procura_chave(estado, "plugin_dialog") is not None


def titulo_da_janela(base: Base) -> str | None:
    estado = base.pede("state (titulo)", {"op": "state"}, envelope=True) or {}
    dialogo = procura_chave(estado, "plugin_dialog")
    titulo = procura_chave(dialogo, "title") if dialogo is not None else None
    return titulo if isinstance(titulo, str) else None


def titulo_comeca(base: Base, prefixo: str, prazo: float) -> bool:
    """Espera a janela cujo título começa por ``prefixo`` (a janela de concreto muda o título na edição)."""
    fim = time.monotonic() + prazo
    while True:
        titulo = titulo_da_janela(base)
        if titulo is not None and titulo.startswith(prefixo):
            return True
        if time.monotonic() >= fim:
            return False
        time.sleep(0.25)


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
    """Espera no history uma linha nova que contenha algum dos ``trechos``; devolve a linha."""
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


def acao_resposta(base: Base, valor: str) -> dict:
    """Manda uma ação ``plugin_dialog`` com o cliente ``ci`` e devolve a resposta, sem julgá-la. Quando a janela
    recusa o ``submit`` (campo inválido, id repetido, camada travada), o motivo vem em ``error``."""
    req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    return base.pede(f"action {valor}", req, envelope=True)


def acao(base: Base, valor: str) -> None:
    """Manda uma ação ``plugin_dialog`` com o cliente ``ci``; a base tem de aceitar."""
    resposta = acao_resposta(base, valor)
    if resposta.get("ok") is not True:
        raise Falha(f"a janela não aceitou «{valor}»: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def abre_comando(base: Base, comando: str) -> None:
    inicio: dict = {"op": "start", "cmd": comando, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        inicio["document_id"] = doc
    base.pede(f"start {comando}", inicio, envelope=True)


def cancela(base: Base) -> None:
    """Fecha a janela aberta (se houver) e cancela o comando. Não levanta ``Falha``."""
    if janela_aberta(base):
        req: dict = {"op": "action", "name": "plugin_dialog", "value": "cancel", "client_id": CLIENTE}
        doc = doc_id(base)
        if doc is not None:
            req["document_id"] = doc
        base.pede("action cancel (limpeza)", req, envelope=True)
    req = {"op": "cancel", "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    base.pede("cancel (limpeza)", req, envelope=True)


def fecha_janela_se_aberta(base: Base) -> None:
    if janela_aberta(base):
        raise Falha("uma janela ficou aberta depois do comando")


def roda(base: Base, rotulo: str, cmd: str) -> None:
    """``run`` de um comando de linha (``BOX 0,0,0 @4,3 2``, ``LAYER LOCK 0``); ``ok`` falso é falha."""
    resposta = base.pede(rotulo, {"op": "run", "cmd": cmd}) or {}
    if resposta.get("ok") is False:
        raise Falha(f"«{cmd}» recusado: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def seleciona(base: Base, handles: list[object]) -> None:
    sucesso(base.pede("select", {"op": "select", "handles": handles}), "select")


def entrada(base: Base, rotulo: str, **campos) -> dict:
    """Um ``input`` com envelope (``kind`` = selection, enter, point...): ``ok`` falso é falha."""
    req: dict = {"op": "input", **campos, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(rotulo, req, envelope=True)
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} não aceito: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    return resposta


def entrada_ponto(base: Base, ponto: list[float], tolerar_erro: bool = False) -> dict:
    """``input kind=point``: um passo de ponto do comando em curso. Com ``tolerar_erro``, devolve a resposta crua."""
    req: dict = {"op": "input", "kind": "point", "point": ponto, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"input point {ponto}", req, envelope=True)
    if resposta.get("ok") is not True and not tolerar_erro:
        raise Falha(f"o ponto {ponto} não foi aceito: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    return resposta


def transforma(base: Base, handle: object, campos: dict, rotulo: str) -> None:
    """``entities_transform`` (``move``, ``copy`` ou ``scale``) num handle; a base tem de aceitar."""
    req: dict = {"op": "entities_transform", "handles": [handle], **campos}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    sucesso(base.pede(rotulo, req, envelope=True), rotulo)


def salva(base: Base, dwg: Path) -> None:
    req: dict = {"op": "save", "path": str(dwg)}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    sucesso(base.pede(f"save {dwg.name}", req, envelope=True), "save")
    if not dwg.is_file():
        raise Falha(f"o desenho não foi salvo em {dwg}")


def copia_para_reabrir(dwg: Path) -> Path:
    """Cópia byte a byte do .dwg salvo: a base recusa abrir o arquivo que a aba salva ainda mantém aberto."""
    copia = dwg.with_name(f"reaberto-{dwg.name}")
    shutil.copyfile(dwg, copia)
    return copia


def abre(base: Base, dwg: Path) -> None:
    sucesso(base.pede(f"open {dwg.name}", {"op": "open", "path": str(dwg)}, envelope=True), "open")
    estado = base.pede("state (caminho)", {"op": "state"}, envelope=True) or {}
    documentos = procura_chave(estado, "documents")
    if not (isinstance(documentos, list) and any(
            isinstance(d, dict) and d.get("path") == str(dwg) for d in documentos)):
        raise Falha(f"o open não trouxe o desenho {dwg.name} entre os documentos")


def valores_de(obj) -> list[list]:
    """Todas as listas ``values`` de um objeto (o XDATA de cada registro da entidade)."""
    achados: list[list] = []
    if isinstance(obj, dict):
        for chave, valor in obj.items():
            if chave == "values" and isinstance(valor, list):
                achados.append(valor)
            achados.extend(valores_de(valor))
    elif isinstance(obj, list):
        for valor in obj:
            achados.extend(valores_de(valor))
    return achados


def texto_de(valor) -> str | None:
    if isinstance(valor, dict) and isinstance(valor.get("String"), str):
        return valor["String"]
    return None


def carimbo_concreto(entidade: dict) -> str | None:
    """Id do concreto livre (carimbo ``TRSBIM`` com o tipo ``Concreto``), ou ``None``."""
    for valores in valores_de(entidade):
        if len(valores) >= 2 and texto_de(valores[1]) == "Concreto" and texto_de(valores[0]):
            return texto_de(valores[0])
    return None


def entidades(base: Base, tipo: str | None) -> list[dict]:
    """Entidades do tipo (ou de todos os tipos, com ``None``), com ``detail: full`` (XDATA, camada e coordenadas)."""
    req: dict = {"op": "query", "detail": "full", "limit": 100000}
    if tipo is not None:
        req["type"] = tipo
    resposta = base.pede(f"query {tipo or 'todas'}", req) or {}
    lista = procura_chave(resposta, "entities")
    if not isinstance(lista, list):
        raise Falha(f"o query de {tipo or 'todas'} não trouxe entidades: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [e for e in lista if isinstance(e, dict)]


def fotografia(base: Base) -> dict[str, dict[str, object]]:
    """Por tipo do desenho (todas as entidades, inclusive ``Mesh``): handle (texto) -> handle cru."""
    saida: dict[str, dict[str, object]] = collections.defaultdict(dict)
    for e in entidades(base, None):
        saida[str(e.get("type"))][str(e.get("handle"))] = e.get("handle")
    return saida


def mesmo_desenho(antes: dict, depois: dict) -> bool:
    return {t: set(v) for t, v in antes.items()} == {t: set(v) for t, v in depois.items()}


def novos(antes: dict, depois: dict, tipo: str = SOLIDO) -> list[object]:
    return [cru for chave, cru in depois.get(tipo, {}).items() if chave not in antes.get(tipo, {})]


def um_novo(antes: dict, depois: dict, rotulo: str, tipo: str = SOLIDO) -> object:
    achados = novos(antes, depois, tipo)
    if len(achados) != 1:
        raise Falha(f"{rotulo}: esperava 1 {tipo} novo, vieram {len(achados)}")
    return achados[0]


def concretos(base: Base) -> dict[str, str]:
    """Handle (texto) -> id, de cada sólido com carimbo de concreto livre."""
    saida: dict[str, str] = {}
    for entidade in entidades(base, SOLIDO):
        id_ = carimbo_concreto(entidade)
        if id_ is not None:
            saida[str(entidade.get("handle"))] = id_
    return saida


def para_numero(texto: str) -> float:
    """``578,087`` (vírgula decimal, ponto de milhar opcional) -> 578.087."""
    return float(texto.replace(".", "").replace(",", "."))


def volume_forma(linha: str) -> tuple[float, float]:
    casamento = RE_CONCRETO.search(linha)
    if casamento is None:
        raise Falha(f"a mensagem do concreto não traz volume e fôrma: {linha[:300]}")
    return para_numero(casamento.group(1)), para_numero(casamento.group(2))


def dentro(valor: float, minimo: float, maximo: float) -> bool:
    return minimo - TOLERANCIA <= valor <= maximo + TOLERANCIA


def concreto(base: Base, handle: object, nome: str, pavimento: str = "Térreo", fck: str = "30",
             fundo: bool | None = None) -> str:
    """Seleciona o sólido, abre o ``TRS_CONCRETO``, preenche a janela e devolve a linha da mensagem (erro incluso)."""
    seleciona(base, [handle])
    antes = historico(base)
    abre_comando(base, COMANDO_CONCRETO)
    if not titulo_comeca(base, TITULO_CONCRETO, PRAZO_JANELA):
        cancela(base)
        raise Falha(f"a janela «{TITULO_CONCRETO}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"nome={nome}")
    acao(base, f"pavimento={pavimento}")
    acao(base, f"fck={fck}")
    if fundo is not None:
        acao(base, f"fundo={1 if fundo else 0}")
    resposta = acao_resposta(base, "submit")
    if resposta.get("ok") is not True:
        # a validação do concreto (camada travada, nome repetido...) volta na resposta do submit
        cancela(base)
        return str(resposta.get("error") or json.dumps(resposta, ensure_ascii=False)[:300])
    linha = espera_texto(base, antes, (f"TRSul: concreto `{nome}`", "TRS_CONCRETO: "), PRAZO_MENSAGEM)
    cancela(base)
    return linha


def quantitativos(base: Base, dwg: Path) -> tuple[list[str], list[str]]:
    """Roda ``TRS_BIMQUANTITATIVOS``: devolve as linhas novas do history e as linhas do CSV ao lado do desenho."""
    csv = dwg.with_name(f"{dwg.stem}-bim-quantitativos.csv")
    csv.unlink(missing_ok=True)
    antes = historico(base)
    # Sem ``roda``: a recusa (cópia de peça BIM) sai no history, não é falha de envio.
    base.pede(COMANDO_QUANTITATIVOS, {"op": "run", "cmd": COMANDO_QUANTITATIVOS})
    time.sleep(0.5)
    linhas = novas(antes, historico(base))
    if csv.is_file():
        return linhas, csv.read_text(encoding="utf-8-sig").splitlines()
    return linhas, []


def linha_do_id(linhas_csv: list[str], id_: str) -> str | None:
    marca = f"ELEMENTO;{id_};Concreto;"
    for linha in linhas_csv:
        if marca in linha:
            return linha
    return None


def conta_na_camada(base: Base, camada: str, tipo: str = "LwPolyline") -> int:
    return sum(1 for e in entidades(base, tipo) if e.get("layer") == camada)


def exporta_ifc(base: Base, ifc: Path) -> str:
    """``TRS_EXPORTARIFC`` pela janela (EPSG e caminho). Devolve o texto do IFC."""
    antes = historico(base)
    abre_comando(base, COMANDO_EXPORTAR)
    if not titulo_comeca(base, TITULO_EXPORTAR, PRAZO_JANELA):
        cancela(base)
        raise Falha(f"a janela «{TITULO_EXPORTAR}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"epsg={EPSG}")
    acao(base, f"arquivo={ifc}")
    acao(base, "submit")
    final = espera_texto(base, antes, ("TRSul BIM: IFC ", "TRS_EXPORTARIFC: "), PRAZO_MENSAGEM * 2)
    cancela(base)
    if "TRSul BIM: IFC " not in final:
        raise Falha(f"a exportação não deu certo: {final[:300]}")
    if not ifc.is_file():
        raise Falha(f"o IFC não existe: {ifc}")
    return ifc.read_text(encoding="utf-8")


def estado_documento(base: Base) -> dict:
    """O documento ativo no ``state``: ``revision`` (sobe a cada edição) e ``dirty`` (sujo)."""
    estado = base.pede("state (documento)", {"op": "state"}, envelope=True) or {}
    doc = doc_id(base)
    for documento in procura_chave(estado, "documents") or []:
        if isinstance(documento, dict) and documento.get("id") == doc:
            return documento
    raise Falha("o state não trouxe o documento ativo")


def estado_dialogo(base: Base) -> dict:
    estado = base.pede("state (dialogo)", {"op": "state"}, envelope=True) or {}
    dialogo = procura_chave(estado, "plugin_dialog")
    return dialogo if isinstance(dialogo, dict) else {}


def valor_do_campo(dialogo: dict, campo: str):
    """Valor atual de um campo da janela: ``Text`` vira texto, ``Bool`` vira verdadeiro ou falso."""
    valor = (dialogo.get("values") or {}).get(campo)
    if isinstance(valor, dict) and valor:
        return next(iter(valor.values()))
    return valor


def desfaz(base: Base) -> None:
    resposta = base.pede("undo", {"op": "undo"}) or {}
    if resposta.get("ok") is not True:
        raise Falha(f"o undo foi recusado: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    time.sleep(0.5)


def camada_de(base: Base, handle: object) -> str:
    for entidade in entidades(base, None):
        if str(entidade.get("handle")) == str(handle):
            return str(entidade.get("layer"))
    raise Falha(f"o sólido {handle} não está no desenho")


def cria_pilar(base: Base, id_: str, x: str) -> str:
    """``TRS_PILAR`` pela janela: id e base X; ``submit`` aceito. Devolve a linha nova do history."""
    antes = historico(base)
    abre_comando(base, COMANDO_PILAR)
    if not titulo_comeca(base, TITULO_PILAR, PRAZO_JANELA):
        cancela(base)
        raise Falha(f"a janela «{TITULO_PILAR}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"id={id_}")
    acao(base, f"x={x}")
    resposta = acao_resposta(base, "submit")
    if resposta.get("ok") is not True:
        cancela(base)
        raise Falha(f"o TRS_PILAR recusou {id_}: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    time.sleep(1.0)
    cancela(base)
    linhas = novas(antes, historico(base))
    return " | ".join(linhas)[:300]


def salva_desenho(base: Base, ctx: dict) -> None:
    salva(base, ctx["dwg"])




# --------------------------------------------------------------------------
# Forma: constantes e helpers próprios
# --------------------------------------------------------------------------

TOLERANCIA_INVERSAO = 1e-9  # o sinal do olhar e do plano, em números de texto do XRecord (16 casas)
COMANDO_FORMA = "TRS_FORMAPRANCHA"
TITULO_FORMA = "TRSul: prancha de fôrma"
TITULO_SELO_FORMA = "TRSul: prancha de fôrma, notas e selo"
COMANDO_REFAZER_FORMA = "TRS_FORMAPRANCHAREFAZER"
TITULO_REFAZER_FORMA = "TRSul: refazer prancha de fôrma"
COMANDO_APAGAR_FORMA = "TRS_FORMAPRANCHAAPAGAR"
TITULO_APAGAR_FORMA = "TRSul: apagar prancha de fôrma"
CAMADA_JANELA = "FOR_JANELA"
RE_DESENHOS = re.compile(r"(\d+) desenho\(s\)")
RE_REFEITAS = re.compile(r"(\d+) refeita\(s\), (\d+) com erro")


def abre_forma(base: Base, comando: str, titulo: str) -> None:
    """Abre o comando e espera a primeira janela pelo título; sem ela, falha."""
    abre_comando(base, comando)
    if not titulo_comeca(base, titulo, PRAZO_JANELA):
        cancela(base)
        raise Falha(f"a janela «{titulo}» não abriu em {PRAZO_JANELA:g} s")


def entidades_forma(base: Base, tipo: str | None = None) -> list[dict]:
    """Entidades da família de fôrma (camada ``FOR_*``), de um tipo ou de todos."""
    return [e for e in entidades(base, tipo) if str(e.get("layer", "")).startswith("FOR_")]


def peca_furada(base: Base, nome: str) -> object:
    """Caixa 4 × 3 × 2 com furo passante (cilindro de raio 0,5), com TRS_CONCRETO: o sólido de concreto."""
    antes = fotografia(base)
    roda(base, "BOX", "BOX 50,0,0 @4,3 2")
    com_caixa = fotografia(base)
    hb = um_novo(antes, com_caixa, "BOX 50,0,0")
    roda(base, "CYLINDER", "CYLINDER 52,1.5,-1 0.5 4")
    com_cilindro = fotografia(base)
    hcil = um_novo(com_caixa, com_cilindro, "CYLINDER")
    abre_comando(base, "SUBTRACT")
    seleciona(base, [hb])
    entrada(base, "input selection (caixa)", kind="selection")
    entrada(base, "input enter (caixa)", kind="enter")
    seleciona(base, [hcil])
    entrada(base, "input selection (cilindro)", kind="selection")
    entrada(base, "input enter (cilindro)", kind="enter")
    time.sleep(0.5)
    depois = fotografia(base)
    # A base reaproveita o handle do sólido base: o resultado é o que não existia antes da caixa.
    resultado = um_novo(antes, depois, "SUBTRACT")
    linha = concreto(base, resultado, nome)
    volume, _forma = volume_forma(linha)
    if not dentro(volume, 22.42, 22.44):
        raise Falha(f"volume {volume:.3f} do furo: esperado entre 22,42 e 22,44")
    return resultado


def peca_de(ctx: dict) -> object:
    """O sólido da peça de F1; sem ele (F1 falhou), o caso falha em vez de quebrar o roteiro."""
    if "peca" not in ctx:
        raise Falha("depende da peça de F1, que não foi criada")
    return ctx["peca"]


def prancha_com_janelas(base: Base, handle: object, nome: str, *, pdf: bool) -> int:
    """Janela 1 (com ``nome`` e ``pdf``), janela 2 (em branco) e executar. Devolve o número de desenhos da mensagem."""
    seleciona(base, [handle])
    antes = historico(base)
    abre_forma(base, COMANDO_FORMA, TITULO_FORMA)
    acao(base, f"nome={nome}")
    acao(base, f"pdf={1 if pdf else 0}")
    acao(base, "submit")
    if not titulo_comeca(base, TITULO_SELO_FORMA, PRAZO_JANELA):
        cancela(base)
        raise Falha("a janela de notas e selo não abriu depois da janela de desenho")
    acao(base, "obra=USINA TESTE")
    acao(base, "submit")
    linha = espera_texto(base, antes, (f"prancha {nome} desenhada",), PRAZO_MENSAGEM)
    cancela(base)
    casamento = RE_DESENHOS.search(linha)
    if casamento is None:
        raise Falha(f"a mensagem não diz o número de desenhos: {linha[:300]}")
    return int(casamento.group(1))


def refazer_forma(base: Base, escolha: str, passos: list[str], rotulo: str) -> str:
    """``TRS_FORMAPRANCHAREFAZER``: escolhe `escolha` (nome ou «Todas»). Com «Todas», refaz direto; com um nome,
    abre a edição, aplica os `passos` (campos ``campo=valor``, ou ``clique:x,y`` para corte) e confirma.
    Devolve a linha final do history."""
    antes = historico(base)
    abre_forma(base, COMANDO_REFAZER_FORMA, TITULO_REFAZER_FORMA)
    acao(base, f"prancha={escolha}")
    if escolha == "Todas":
        acao(base, "submit")
        return espera_texto(base, antes, ("refeita(s)",), PRAZO_MENSAGEM)
    acao(base, "submit")
    if not titulo_comeca(base, f"TRSul: editar prancha de fôrma {escolha}", PRAZO_JANELA):
        cancela(base)
        raise Falha(f"{rotulo}: a edição de {escolha} não abriu a janela de desenho")
    for passo in passos:
        if passo.startswith("clique:"):
            x1, y1, x2, y2 = (float(v) for v in passo[len("clique:"):].split(","))
            acao(base, "acao=1")
            acao(base, "submit")
            time.sleep(0.5)
            entrada_ponto(base, [x1, y1, 0.0])
            entrada_ponto(base, [x2, y2, 0.0])
            if not titulo_comeca(base, f"TRSul: editar prancha de fôrma {escolha}", PRAZO_JANELA):
                cancela(base)
                raise Falha(f"{rotulo}: a janela não voltou depois dos cliques do corte")
        else:
            acao(base, passo)
    acao(base, "submit")
    if not titulo_comeca(base, TITULO_SELO_FORMA, PRAZO_JANELA):
        cancela(base)
        raise Falha(f"{rotulo}: a janela de selo não abriu na edição")
    acao(base, "submit")
    final = espera_texto(base, antes, (f"prancha {escolha} refeita",), PRAZO_MENSAGEM)
    cancela(base)
    return final


def texto_no_historico(linhas: list[str], trecho: str) -> bool:
    return any(trecho in linha for linha in linhas)


# --------------------------------------------------------------------------
# Casos
# --------------------------------------------------------------------------


def f1(base: Base, ctx: dict) -> str:
    handle = peca_furada(base, "F1")
    ctx["peca"] = handle
    # O PDF sai ao lado do desenho salvo: salva antes da prancha.
    salva_desenho(base, ctx)
    n = prancha_com_janelas(base, handle, "P1", pdf=True)
    janelas = [e for e in entidades(base, "Viewport") if e.get("layer") == CAMADA_JANELA]
    if len(janelas) != n:
        raise Falha(f"a mensagem diz {n} desenho(s) e a camada {CAMADA_JANELA} tem {len(janelas)} viewport(s)")
    if not entidades_forma(base):
        raise Falha("a prancha não pôs entidades nas camadas FOR_*")
    textos_cota = [e for e in entidades_forma(base, "Dimension")]
    if not textos_cota:
        raise Falha("a prancha não pôs textos de cota nas camadas FOR_*")
    pdfs = [p for p in ctx["tmp"].glob("forma-*.pdf") if "p1" in p.name.lower()]
    if not any(p.stat().st_size > 0 for p in pdfs):
        raise Falha(f"o PDF da prancha P1 não saiu ao lado do desenho: {sorted(x.name for x in ctx['tmp'].glob('*.pdf'))}")
    return (f"{n} desenho(s) = {len(janelas)} viewports em {CAMADA_JANELA}; {len(textos_cota)} cota(s) FOR_*; "
            f"PDF {pdfs[0].name}")


def cortes_da_prancha(base: Base, nome: str) -> list[tuple[str, list[float], float]]:
    """Cortes gravados da prancha ``nome``, lidos do XRecord de pranchas (``P|nome|…`` e ``G|letra|x|y|z|plano``),
    na ordem da lista. Procura o XRecord que tem a linha ``P|nome|``; sem ele, falha."""
    resposta = base.pede("objetos (XRecord de pranchas)",
                         {"op": "records", "collection": "objects", "limit": 10000}) or {}
    for objeto in resposta.get("records", []):
        propriedades = objeto.get("properties") if isinstance(objeto, dict) else None
        entradas = propriedades.get("entries") if isinstance(propriedades, dict) else None
        if objeto.get("type") != "XRecord" or not isinstance(entradas, list):
            continue
        textos = [e["value"]["String"] for e in entradas
                  if isinstance(e, dict) and isinstance(e.get("value"), dict) and "String" in e["value"]]
        if not any(t.startswith(f"P|{nome}|") for t in textos):
            continue
        cortes: list[tuple[str, list[float], float]] = []
        dentro = False
        for texto in textos:
            if texto.startswith("P|"):
                dentro = texto.startswith(f"P|{nome}|")
            elif dentro and texto.startswith("G|"):
                campos = texto.split("|")
                cortes.append((campos[1], [float(v) for v in campos[2:5]], float(campos[5])))
        return cortes
    raise Falha(f"o XRecord de pranchas não tem a prancha «{nome}»")


def f2(base: Base, ctx: dict) -> str:
    handle = peca_de(ctx)
    antes = historico(base)
    # Nova prancha P2 com um corte vertical (clique 51,-1 → 51,4) e um horizontal (elevação 1,00), sem inverter.
    seleciona(base, [handle])
    abre_forma(base, COMANDO_FORMA, TITULO_FORMA)
    acao(base, "nome=P2")
    acao(base, "acao=1")
    acao(base, "submit")
    time.sleep(0.5)
    entrada_ponto(base, [51.0, -1.0, 0.0])
    entrada_ponto(base, [51.0, 4.0, 0.0])
    if not titulo_comeca(base, TITULO_FORMA, PRAZO_JANELA):
        cancela(base)
        raise Falha("a janela não voltou depois do corte vertical")
    acao(base, "acao=2")
    acao(base, "elevacao=1")
    acao(base, "submit")
    if not titulo_comeca(base, TITULO_FORMA, PRAZO_JANELA):
        cancela(base)
        raise Falha("a janela não voltou depois do corte horizontal")
    acao(base, "submit")
    acao(base, "submit")
    linha = espera_texto(base, antes, ("prancha P2 desenhada",), PRAZO_MENSAGEM)
    cancela(base)
    if "prancha P2 desenhada" not in linha:
        raise Falha(f"a prancha P2 não saiu: {linha[:300]}")
    # A inversão: refazer P2 com «inverter» no primeiro corte (o da lista). O olhar e o plano desse corte trocam de
    # sinal, os outros não mudam.
    antes_cortes = cortes_da_prancha(base, "P2")
    if len(antes_cortes) < 2:
        raise Falha(f"a prancha P2 tem {len(antes_cortes)} corte(s) gravado(s); esperava pelo menos dois")
    linha_inv = refazer_forma(base, "P2", ["inverter=0"], "F2 (inverter)")
    depois_cortes = cortes_da_prancha(base, "P2")
    letra0, olhar0, plano0 = antes_cortes[0]
    depois = {letra: (olhar, plano) for letra, olhar, plano in depois_cortes}
    if letra0 not in depois:
        raise Falha(f"o corte {letra0} sumiu com a inversão")
    olhar1, plano1 = depois[letra0]
    if not (all(abs(a + b) <= TOLERANCIA_INVERSAO for a, b in zip(olhar0, olhar1))
            and abs(plano0 + plano1) <= TOLERANCIA_INVERSAO):
        raise Falha(f"a inversão não trocou o sinal do corte {letra0}: olhar {olhar0} → {olhar1}, "
                    f"plano {plano0} → {plano1}")
    for letra, olhar, plano in antes_cortes[1:]:
        olhar2, plano2 = depois.get(letra, (None, None))
        if olhar2 is None or any(abs(a - b) > TOLERANCIA_INVERSAO for a, b in zip(olhar, olhar2)) \
                or abs(plano - plano2) > TOLERANCIA_INVERSAO:
            raise Falha(f"a inversão mexeu no corte {letra}, que não foi pedido")
    if "prancha P2 refeita" not in linha_inv:
        raise Falha(f"o refazer com a inversão não disse «refeita»: {linha_inv[:200]}")
    return f"P2 com corte vertical e horizontal; corte {letra0} invertido: olhar {olhar0} → {olhar1}"


def f3(base: Base, ctx: dict) -> str:
    linha = refazer_forma(base, "P1", ["frontal=1", "frontal_nome=VISTA A", "escala=50"], "F3")
    if "prancha P1 refeita" not in linha:
        raise Falha(f"a edição de P1 não disse «refeita»: {linha[:300]}")
    return linha[:200]


def f4(base: Base, ctx: dict) -> str:
    handle = peca_de(ctx)
    transforma(base, handle, {"action": "move", "vector": [5, 0]}, "entities_transform (move 5,0)")
    transforma(base, handle, {"action": "rotate", "center": [55, 1.5], "angle_deg": 30},
               "entities_transform (gira 30°)")
    linha = refazer_forma(base, "Todas", [], "F4")
    casamento = RE_REFEITAS.search(linha)
    if casamento is None or casamento.group(2) != "0":
        raise Falha(f"«Todas» não refez sem erro: {linha[:300]}")
    return linha[:200]


def f5(base: Base, ctx: dict) -> str:
    # A armadilha: a peça já foi movida (F4). Um corte novo clicado na posição de agora (x 56, y -1 → 4).
    antes = historico(base)
    linha = refazer_forma(base, "P1", ["clique:56,-1,56,4"], "F5")
    if "prancha P1 refeita" not in linha:
        raise Falha(f"a edição com o corte novo não disse «refeita»: {linha[:300]}")
    # A peça já está na posição de agora (F4 a refez): nenhum informe de movimento pode sair.
    movimento = [x for x in novas(antes, historico(base)) if "andou" in x or "girada" in x]
    if movimento:
        raise Falha(f"a edição moveu de novo a prancha (armadilha): {movimento[:2]}")
    return "corte novo na posição de agora, sem informe de movimento: " + linha[:140]


def f6(base: Base, ctx: dict) -> str:
    if not entidades_forma(base):
        raise Falha("não há entidades FOR_* para apagar")
    antes = historico(base)
    abre_forma(base, COMANDO_APAGAR_FORMA, TITULO_APAGAR_FORMA)
    acao(base, "prancha=P2")
    acao(base, "submit")
    linha = espera_texto(base, antes, ("prancha P2 apagada",), PRAZO_MENSAGEM)
    cancela(base)
    if "prancha P2 apagada" not in linha:
        raise Falha(f"o apagar não disse «apagada»: {linha[:300]}")
    if str(peca_de(ctx)) not in fotografia(base).get(SOLIDO, {}):
        raise Falha("o sólido da peça sumiu com a prancha")
    if str(peca_de(ctx)) not in concretos(base):
        raise Falha("o concreto da peça sumiu com a prancha")
    return linha[:200]


def f7(base: Base, ctx: dict) -> str:
    erros = []
    # (a) sólido sem concreto
    antes_box = fotografia(base)
    roda(base, "BOX", "BOX 100,0,0 @2,2 2")
    alvo = um_novo(antes_box, fotografia(base), "BOX 100,0,0")
    seleciona(base, [alvo])
    antes = historico(base)
    abre_comando(base, COMANDO_FORMA)
    linha = espera_texto(base, antes, ("rode TRS_CONCRETO",), PRAZO_MENSAGEM)
    cancela(base)
    if "rode TRS_CONCRETO" not in linha:
        erros.append(f"sólido sem concreto: {linha[:160]}")
    # (b) escala «abc» na janela 1 e elevação fora da peça no corte horizontal
    seleciona(base, [peca_de(ctx)])
    antes = historico(base)
    abre_forma(base, COMANDO_FORMA, TITULO_FORMA)
    acao(base, "nome=P3")
    acao(base, "escala=abc")
    # A recusa do submit volta na resposta (ok falso, com o motivo em error); a janela reabre com os campos.
    resposta = acao_resposta(base, "submit")
    if "não é número" not in str(resposta.get("error", "")):
        cancela(base)
        raise Falha(f"a escala «abc» não foi recusada: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    if not titulo_comeca(base, TITULO_FORMA, PRAZO_JANELA):
        cancela(base)
        raise Falha("a janela não reabriu com a escala ruim")
    acao(base, "escala=")
    acao(base, "acao=2")
    acao(base, "elevacao=50")
    resposta = acao_resposta(base, "submit")
    if "está fora da peça" not in str(resposta.get("error", "")):
        cancela(base)
        raise Falha(f"a elevação 50 não foi recusada: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    cancela(base)
    linha2 = "elevação 50 recusada"
    erros_linha = linha2
    # (c) SCRIPTCOMMANDS 0: o comando não muda o desenho
    antes_fig = fotografia(base)
    roda(base, "SCRIPTCOMMANDS", "SCRIPTCOMMANDS 0")
    try:
        # Como o usuário faz: o comando pede o sólido; ao clicar nele, a janela (Dispatch) é recusada pela base com a
        # mensagem de SCRIPTCOMMANDS, e nada muda no desenho.
        antes_scr = historico(base)
        abre_comando(base, COMANDO_FORMA)
        pedido: dict = {"op": "input", "kind": "entity", "handle": peca_de(ctx), "point": [0.0, 0.0, 0.0],
                        "client_id": CLIENTE}
        doc = doc_id(base)
        if doc is not None:
            pedido["document_id"] = doc
        recusa = base.pede("clique no sólido (SCRIPTCOMMANDS 0)", pedido, envelope=True) or {}
        cancela(base)
        mensagens = novas(antes_scr, historico(base)) + [str(recusa.get("error") or "")]
        mensagem_scr = next((m for m in mensagens if "SCRIPTCOMMANDS" in m), "")
    finally:
        roda(base, "SCRIPTCOMMANDS", "SCRIPTCOMMANDS 1")
    if not mensagem_scr:
        erros.append(f"com SCRIPTCOMMANDS 0 nenhuma mensagem manda ligar SCRIPTCOMMANDS: {mensagens[-3:]}")
    if not mesmo_desenho(antes_fig, fotografia(base)):
        erros.append("com SCRIPTCOMMANDS 0 o desenho mudou")
    if erros:
        raise Falha("; ".join(erros))
    return (f"sem concreto: «{linha[:120]}»; escala «abc» recusada; elevação 50 recusada; "
            f"SCRIPTCOMMANDS 0: «{mensagem_scr[:160]}», sem mudança no desenho")


def f8(base: Base, ctx: dict) -> str:
    # O U desfaz a criação de uma prancha nova (P8) e só ela: as FOR_* voltam ao número de antes.
    antes = len(entidades_forma(base))
    prancha_com_janelas(base, peca_de(ctx), "P8", pdf=False)
    com_p8 = len(entidades_forma(base))
    if com_p8 <= antes:
        raise Falha("a prancha P8 não pôs entidades FOR_*")
    desfaz(base)
    depois = len(entidades_forma(base))
    if depois != antes:
        raise Falha(f"o U não tirou só a prancha P8: FOR_* {antes} → {com_p8} → {depois}")
    if str(peca_de(ctx)) not in fotografia(base).get(SOLIDO, {}):
        raise Falha("o U tirou o sólido, não só a prancha")
    return f"FOR_* {antes} → {com_p8} (P8) → {depois} com um U"


CASOS = [
    ("F1", "caixa com furo, prancha com PDF; janelas, camadas FOR_* e cotas", f1),
    ("F2", "corte vertical (dois cliques), horizontal (EL. 1,00) e inverter", f2),
    ("F3", "edição: nome da vista frontal e escala", f3),
    ("F4", "mover e girar 30°; refazer «Todas»", f4),
    ("F5", "mover, editar e acrescentar corte clicado em agora (a armadilha)", f5),
    ("F6", "apagar a prancha; o sólido e o concreto ficam", f6),
    ("F7", "erros: sem concreto, escala «abc», elevação fora, SCRIPTCOMMANDS 0", f7),
    ("F8", "um U tira a prancha F1", f8),
]


def rodar(bin_base: Path, lib: Path, tempo: float) -> int:
    falhas = 0
    inicio = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="trs_forma_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        base = None
        ctx: dict = {"tmp": tmp, "dwg": tmp / "forma.dwg"}
        try:
            base = Base(bin_base, lib, tmp, stderr_path, tempo)
            sucesso(base.pede("new", {"op": "new"}), "new")
            for codigo, descricao, caso in CASOS:
                cancela(base)
                try:
                    detalhe = caso(base, ctx)
                    fecha_janela_se_aberta(base)
                    print(f"{codigo} ok: {descricao}. Evidência: {detalhe}")
                except Pulado as motivo:
                    print(f"{codigo} pulado: {descricao}. Motivo: {motivo}")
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
    print(f"tempo do roteiro: {time.monotonic() - inicio:.1f} s")
    return 0 if falhas == 0 else 1


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Integração da prancha de fôrma (TRS_FORMAPRANCHA) no CAD.")
    parser.add_argument("--bin", required=True, help="executável da base (OpenCADStudio)")
    parser.add_argument("--lib", required=True, help="biblioteca libtrsul_civil_plugin.so")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo por resposta da base, em segundos (padrão 30)")
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    for caminho in (bin_base, lib, PLUGIN_TOML):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    return rodar(bin_base, lib, args.tempo)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

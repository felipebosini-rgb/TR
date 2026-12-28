#!/usr/bin/env python3
"""Integração do concreto genérico (``TRS_CONCRETO``, Parte 1B) no CAD: casos K1 a K23.

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin embarcada e
``SCRIPTCOMMANDS=1`` (o ``MESHSMOOTH`` e o ``Dispatch`` dependem dele), num ``tempfile.TemporaryDirectory``:

- K1: ``BOX 0,0,0 @4,3 2`` e ``TRS_CONCRETO`` (B1): volume 24,000 e fôrma 28,000; as entidades são as mesmas (tipos e
  handles); um ``undo`` tira o concreto e o sólido fica; ``redo`` traz o concreto de volta.
- K2: ``TRS_BIMQUANTITATIVOS`` com o desenho salvo: o CSV tem ``ELEMENTO;B1;Concreto;`` com 24.0000 e 28.0000.
- K3: ``TRS_EXPORTARIFC``: um ``IFCBUILDINGELEMENTPROXY(``.
- K4: ``TRS_ARMADURACORTE`` em planta pela caixa: sai entidade em ``ARM_CORTE_CONCRETO``.
- K5: ``MOVE`` 10,0,0 e ``SCALE`` 2 (pela automação ``entities_transform``): quantitativos com a mensagem ``mudou``,
  volume 192,000 e fôrma 112,000; de novo, sem mensagem de mudança.
- K6: salva com a camada do sólido travada, reabre (cópia) e roda os quantitativos com ``SCRIPTCOMMANDS 0``: mesmos
  números, sem ``mudou``, sem edição (revisão e sujo do documento iguais) e com a camada e o switch restaurados.
- K7: ``COPY`` da peça: os quantitativos recusam citando ``TRS_CONCRETO``; ``TRS_CONCRETO`` na cópia com o nome B2;
  o CSV tem as duas peças.
- K8: ``TRS_PILAR`` com id B1: recusado, e o sólido continua com o concreto B1.
- K9: ``LAYER LOCK`` na camada do sólido: ``TRS_CONCRETO`` nele dá erro que fala em destravar e o desenho não muda.
- K10: ``TRS_CONCRETOREMOVER``: o sólido fica e os quantitativos não contam mais o B1.
- K11: caixa 4×3×2 menos um cilindro vertical de raio 0,5 (furo passante): volume entre 22,42 e 22,44, fôrma entre
  34,27 e 34,29.
- K12: ``BOX`` em 650000,7100000,400 com as mesmas medidas: volume 24,000 e fôrma 28,000.
- K13: UNION de B1 com a caixa ao lado: 1ª rodada recusa citando B1 e UNION; 2ª roda; TRS_CONCRETO no sólido novo
  (B1): 48,000 m³ e fôrma 44,000 m²; o CSV traz as duas.
- K14: ERASE de E14 (fck 45): 1ª rodada erro; 2ª roda; undo (1) devolve o registro e a peça segue apagada (erro
  citando E14); undo (2) traz a peça, e TRS_CONCRETO abre com fck 45.
- K15: fck 45 e fundo desmarcado, COPY, apaga o original, TRS_CONCRETO na cópia: a janela traz 45 e desmarcado;
  OK sem mexer: fôrma 40,000.
- K16: duas peças movidas com a camada travada: o erro cita as duas; destravada, a releitura passa.
- K17: INTERSECT numa peça: a releitura ou o erro de órfão, nunca calado (medido). FILLETEDGE não é automatizado
  (pede o pick da aresta e o raio na linha de comando): fica de fora e o relatório diz.
- K18: peça livre e TRS_PILAR: quantitativos e IFC trazem as duas; undo do TRS_CONCRETOREMOVER devolve o concreto
  num passo; reler três peças movidas é um passo só de undo.
- K19: corte (TRS_ARMADURACORTE) da peça, peça movida, TRS_ARMADURACORTEREFAZER: o contorno refeito acompanha.
- K20: UNION deixa C1 órfão: TRS_CONCRETO em outro sólido sugere C2; quantitativos recusam citando C1 (1ª rodada) e rodam (2ª);
  C1 digitado de novo grava por cima e avisa «era de um concreto que saiu do desenho (24,000 m³)».
- K21: COPY de M21 e UNION do original: a 1ª rodada avisa que o original saiu (uma vez); a 2ª não avisa; CSV com M21 24.0000 e 28.0000. Depois, os três caminhos (TRS_CONCRETO com outro nome, com o mesmo nome e TRS_CONCRETOREMOVER) numa cópia cujo original saiu avisam o original, sem releitura antes.
- K22: peça levada à aba de papel (CUTCLIP no Model, PASTECLIP no Layout1): quantitativos recusam com o nome P22.
- K23: tomada (port do ``modelar.py``, com ``SOLIDHIST 1``) girada 37,437° e levada a UTM (650000; 7100000; 0): concreto
  de 579,749 m³ no lugar (V0); V1 igual a V0 depois do giro e V2 igual a V0 depois de salvar e reabrir (±0,030 m³);
  F1 e F2 iguais a F0 (±0,050 m²). Com a base sem a correção, o passo 4 falha com o texto em inglês.

Os números vêm da mensagem ``TRSul: concreto``, com três casas. Fora da faixa, o caso falha e mostra o número medido.
Cada caso deixa o desenho como está para o seguinte; uma falha não para os outros, mas pode derrubar os que dependem
dela (o motivo diz qual).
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
# Casos
# --------------------------------------------------------------------------

def k1(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 0,0,0 @4,3 2")
    com_caixa = fotografia(base)
    h1 = um_novo(antes, com_caixa, "BOX 0,0,0 @4,3 2")
    ctx["h1"] = h1
    linha = concreto(base, h1, "B1")
    volume, forma = volume_forma(linha)
    if not (dentro(volume, 24.0, 24.0) and dentro(forma, 28.0, 28.0)):
        raise Falha(f"volume {volume:.3f} e fôrma {forma:.3f}: esperados 24,000 e 28,000")
    if not mesmo_desenho(com_caixa, fotografia(base)):
        raise Falha("o TRS_CONCRETO mudou as entidades do desenho")
    if concretos(base).get(str(h1)) != "B1":
        raise Falha("o sólido não ficou com o concreto B1")
    base.pede("undo", {"op": "undo"})
    time.sleep(0.5)
    if str(h1) in concretos(base):
        raise Falha("o undo não tirou o concreto")
    if str(h1) not in fotografia(base)[SOLIDO]:
        raise Falha("o undo tirou o sólido")
    if not mesmo_desenho(com_caixa, fotografia(base)):
        raise Falha("o undo mudou as entidades além do concreto")
    base.pede("redo", {"op": "redo"})
    time.sleep(0.5)
    if concretos(base).get(str(h1)) != "B1":
        raise Falha("o redo não trouxe o concreto B1")
    return f"volume {volume:.3f} m³, fôrma {forma:.3f} m²; entidades iguais; undo tira o concreto, redo traz"


def k2(base: Base, ctx: dict) -> str:
    salva_desenho(base, ctx)
    _, csv = quantitativos(base, ctx["dwg"])
    linha = linha_do_id(csv, "B1")
    if linha is None or "24.0000" not in linha or "28.0000" not in linha:
        raise Falha(f"o CSV não traz B1 com 24.0000 e 28.0000: {linha!r}")
    return linha


def k3(base: Base, ctx: dict) -> str:
    texto = exporta_ifc(base, ctx["tmp"] / "concreto-k3.ifc")
    contagem = texto.count("IFCBUILDINGELEMENTPROXY(")
    if contagem != 1:
        raise Falha(f"{contagem} IFCBUILDINGELEMENTPROXY( no IFC (esperado 1)")
    return "1 IFCBUILDINGELEMENTPROXY("


def k4(base: Base, ctx: dict) -> str:
    antes = historico(base)
    abre_comando(base, COMANDO_CORTE)
    entrada_ponto(base, [-1, -1, 0])
    entrada_ponto(base, [5, 4, 0])
    if not titulo_comeca(base, TITULO_CORTE, PRAZO_JANELA):
        cancela(base)
        raise Falha(f"a janela «{TITULO_CORTE}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, "nome=K1")
    acao(base, "tipo=1")
    acao(base, "profundidade=0,5")
    acao(base, "escala=50")
    acao(base, "cota_planta=1")
    acao(base, "submit")
    time.sleep(0.5)
    resposta = entrada_ponto(base, [100, 200, 0], tolerar_erro=True)
    if resposta.get("ok") is not True:
        cancela(base)
        raise Falha(f"o corte não validou: {resposta.get('error')}")
    final = espera_texto(base, antes, ("desenhado:", "já existe", "janela sem área"), PRAZO_MENSAGEM * 2)
    cancela(base)
    if "desenhado:" not in final:
        raise Falha(f"o corte não saiu: {final[:300]}")
    n = conta_na_camada(base, CAMADA_CORTE)
    if n < 1:
        raise Falha(f"nenhuma polilinha em {CAMADA_CORTE}")
    return f"{final[:120]}; {n} polilinha(s) em {CAMADA_CORTE}"


def k5(base: Base, ctx: dict) -> str:
    h1 = ctx["h1"]
    transforma(base, h1, {"action": "move", "vector": [10, 0, 0]}, "entities_transform (move 10,0,0)")
    transforma(base, h1, {"action": "scale", "center": [0, 0], "factor": 2}, "entities_transform (scale 2)")
    linhas, csv = quantitativos(base, ctx["dwg"])
    esperado = "TRSul: concreto `B1` mudou: volume 24,000 → 192,000 m³, fôrma 28,000 → 112,000 m²"
    if not any(esperado in linha_ for linha_ in linhas):
        raise Falha(f"sem a mensagem «{esperado}»: {linhas[:3]}")
    linha = linha_do_id(csv, "B1")
    if linha is None or "192.0000" not in linha or "112.0000" not in linha:
        raise Falha(f"o CSV não traz B1 com 192.0000 e 112.0000: {linha!r}")
    linhas2, _ = quantitativos(base, ctx["dwg"])
    if any("mudou" in linha_ for linha_ in linhas2):
        raise Falha(f"de novo ainda sai «mudou»: {linhas2[:3]}")
    return esperado


def k6(base: Base, ctx: dict) -> str:
    """Salva com a camada do sólido travada, reabre a cópia e roda os quantitativos com ``SCRIPTCOMMANDS 0``.

    Os quantitativos leem o concreto guardado e não editam nada: a revisão do documento e o sujo ficam como estavam.
    O ``run`` segue aceito com o switch em 0 (medido na sonda); o switch volta a 1 e a camada destrava no fim.
    """
    camada = camada_de(base, ctx["h1"])
    roda(base, "LAYER LOCK", f"LAYER LOCK {camada}")
    try:
        salva_desenho(base, ctx)
    finally:
        roda(base, "LAYER UNLOCK", f"LAYER UNLOCK {camada}")
    copia = copia_para_reabrir(ctx["dwg"])
    abre(base, copia)
    ctx["dwg"] = copia
    antes = estado_documento(base)
    roda(base, "SCRIPTCOMMANDS", "SCRIPTCOMMANDS 0")
    try:
        linhas, csv = quantitativos(base, copia)
    finally:
        roda(base, "SCRIPTCOMMANDS", "SCRIPTCOMMANDS 1")
    depois = estado_documento(base)
    if any("mudou" in linha_ for linha_ in linhas):
        raise Falha(f"depois de reabrir saiu «mudou»: {linhas[:3]}")
    linha = linha_do_id(csv, "B1")
    if linha is None or "192.0000" not in linha or "112.0000" not in linha:
        raise Falha(f"depois de reabrir, o CSV não traz B1 com 192.0000 e 112.0000: {linha!r}")
    if depois.get("revision") != antes.get("revision") or depois.get("dirty") != antes.get("dirty"):
        raise Falha(f"os quantitativos mexeram no documento: revisão {antes.get('revision')} → {depois.get('revision')}, "
                    f"sujo {antes.get('dirty')} → {depois.get('dirty')}")
    roda(base, "LAYER UNLOCK", f"LAYER UNLOCK {camada}")
    return (f"{copia.name} com a camada {camada} travada e SCRIPTCOMMANDS 0: {linha}; revisão "
            f"{depois.get('revision')} e sujo {depois.get('dirty')} iguais aos de antes")


def k7(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    transforma(base, ctx["h1"], {"action": "copy", "vector": [0, 20, 0]}, "entities_transform (copy)")
    hc = um_novo(antes, fotografia(base), "COPY")
    linhas, _ = quantitativos(base, ctx["dwg"])
    recusa = [linha_ for linha_ in linhas if "cópias de peças BIM" in linha_ and "TRS_CONCRETO" in linha_]
    if not recusa:
        raise Falha(f"os quantitativos não recusaram a cópia citando TRS_CONCRETO: {linhas[:3]}")
    linha = concreto(base, hc, "B2")
    volume, forma = volume_forma(linha)
    if not (dentro(volume, 192.0, 192.0) and dentro(forma, 112.0, 112.0)):
        raise Falha(f"a cópia deu volume {volume:.3f} e fôrma {forma:.3f}: esperados 192,000 e 112,000")
    _, csv = quantitativos(base, ctx["dwg"])
    if linha_do_id(csv, "B1") is None or linha_do_id(csv, "B2") is None:
        raise Falha(f"o CSV não tem as duas peças: {[linha_ for linha_ in csv if 'Concreto' in linha_]}")
    ctx["hc"] = hc
    return f"{recusa[0][:90]}…; B2 {volume:.3f} m³ e {forma:.3f} m²; CSV com B1 e B2"


def k8(base: Base, ctx: dict) -> str:
    antes_desenho = fotografia(base)
    antes = historico(base)
    abre_comando(base, COMANDO_PILAR)
    if not titulo_comeca(base, TITULO_PILAR, PRAZO_JANELA):
        cancela(base)
        raise Falha(f"a janela «{TITULO_PILAR}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, "id=B1")
    resposta = acao_resposta(base, "submit")
    linha = str(resposta.get("error") or "")
    if not linha:
        linha = espera_texto(base, antes, ("já é de um concreto", "TRS_PILAR: "), PRAZO_MENSAGEM)
    cancela(base)
    if "já é de um concreto de sólido livre" not in linha:
        raise Falha(f"o TRS_PILAR não foi recusado pelo id: {linha[:300]}")
    if not mesmo_desenho(antes_desenho, fotografia(base)):
        raise Falha("o TRS_PILAR recusado mudou o desenho")
    if concretos(base).get(str(ctx["h1"])) != "B1":
        raise Falha("o sólido perdeu o concreto B1")
    return linha


def k9(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 20,0,0 @1,1 1")
    h9 = um_novo(antes, fotografia(base), "BOX 20,0,0")
    roda(base, "LAYER LOCK", "LAYER LOCK 0")
    time.sleep(0.5)
    try:
        antes_concreto = fotografia(base)
        linha = concreto(base, h9, "C9")
        if "destrave" not in linha:
            raise Falha(f"o erro não fala em destravar: {linha[:300]}")
        if not mesmo_desenho(antes_concreto, fotografia(base)):
            raise Falha("o desenho mudou com o concreto recusado")
    finally:
        roda(base, "LAYER UNLOCK", "LAYER UNLOCK 0")
        time.sleep(0.3)
    return linha


def k10(base: Base, ctx: dict) -> str:
    h1 = ctx["h1"]
    seleciona(base, [h1])
    antes = historico(base)
    abre_comando(base, COMANDO_REMOVER)
    linha = espera_texto(base, antes, ("deixou de ser concreto", "TRS_CONCRETOREMOVER: "), PRAZO_MENSAGEM)
    if "deixou de ser concreto" not in linha:
        raise Falha(f"a remoção não saiu: {linha[:300]}")
    if str(h1) not in fotografia(base)[SOLIDO]:
        raise Falha("o sólido sumiu com a remoção")
    _, csv = quantitativos(base, ctx["dwg"])
    if linha_do_id(csv, "B1") is not None:
        raise Falha("os quantitativos ainda contam o B1")
    if linha_do_id(csv, "B2") is None:
        raise Falha("o B2 sumiu dos quantitativos")
    return linha


def k11(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 50,0,0 @4,3 2")
    com_caixa = fotografia(base)
    hb = um_novo(antes, com_caixa, "BOX 50,0,0")
    roda(base, "CYLINDER", "CYLINDER 52,1.5,-1 0.5 4")
    com_cilindro = fotografia(base)
    hcil = um_novo(com_caixa, com_cilindro, "CYLINDER")
    antes_subtract = historico(base)
    abre_comando(base, "SUBTRACT")
    seleciona(base, [hb])
    entrada(base, "input selection (caixa)", kind="selection")
    entrada(base, "input enter (caixa)", kind="enter")
    seleciona(base, [hcil])
    entrada(base, "input selection (cilindro)", kind="selection")
    entrada(base, "input enter (cilindro)", kind="enter")
    time.sleep(0.5)
    depois_subtract = fotografia(base)
    if str(hcil) in depois_subtract[SOLIDO]:
        cancela(base)
        raise Falha("o cilindro continuou no desenho depois do SUBTRACT")
    # A base reaproveita o handle do sólido base para o resultado: o resultado é o que não existia antes da caixa.
    try:
        resultado = um_novo(antes, depois_subtract, "SUBTRACT")
    except Falha as erro:
        cancela(base)
        raise Falha(f"{erro}; history: {novas(antes_subtract, historico(base))[-6:]}") from erro
    linha = concreto(base, resultado, "B11")
    volume, forma = volume_forma(linha)
    if not (dentro(volume, 22.42, 22.44) and dentro(forma, 34.27, 34.29)):
        raise Falha(f"volume {volume:.3f} e fôrma {forma:.3f}: esperados 22,42 a 22,44 e 34,27 a 34,29")
    return f"volume {volume:.3f} m³, fôrma {forma:.3f} m² (caixa menos cilindro)"


def k12(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 650000,7100000,400 @4,3 2")
    h = um_novo(antes, fotografia(base), "BOX 650000,7100000,400")
    linha = concreto(base, h, "B12")
    volume, forma = volume_forma(linha)
    if not (dentro(volume, 24.0, 24.0) and dentro(forma, 28.0, 28.0)):
        raise Falha(f"volume {volume:.3f} e fôrma {forma:.3f}: esperados 24,000 e 28,000")
    return f"volume {volume:.3f} m³, fôrma {forma:.3f} m² em UTM"


COMANDO_CORTE_REFAZER = "TRS_ARMADURACORTEREFAZER"
TITULO_CORTE_REFAZER = "TRSul: refazer corte de armaduras"
COMANDO_INTERSECT = "INTERSECT"


def k13(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 60,0,0 @4,3 2")
    ha = um_novo(antes, fotografia(base), "BOX 60,0,0")
    antes = fotografia(base)
    roda(base, "BOX", "BOX 64,0,0 @4,3 2")
    hb = um_novo(antes, fotografia(base), "BOX 64,0,0")
    linha = concreto(base, ha, "B1")
    if not dentro(volume_forma(linha)[0], 24.0, 24.0):
        raise Falha(f"a caixa A não deu 24,000 m³: {linha[:200]}")
    salva_desenho(base, ctx)
    antes = fotografia(base)
    seleciona(base, [ha, hb])
    roda(base, "UNION", "UNION")
    uniao = um_novo(antes, fotografia(base), "UNION")
    primeira, _ = quantitativos(base, ctx["dwg"])
    if not any("saiu do desenho" in x and "`B1`" in x and "UNION" in x for x in primeira):
        raise Falha(f"a 1ª rodada não recusou o B1 citando UNION: {primeira[:2]}")
    segunda, _ = quantitativos(base, ctx["dwg"])
    if not segunda or any("saiu do desenho" in x for x in segunda):
        raise Falha(f"a 2ª rodada não rodou: {segunda[:2]}")
    linha = concreto(base, uniao, "B1")
    volume, forma = volume_forma(linha)
    if not (dentro(volume, 48.0, 48.0) and dentro(forma, 44.0, 44.0)):
        raise Falha(f"o sólido novo deu {volume:.3f} e {forma:.3f}: esperados 48,000 e 44,000")
    salva_desenho(base, ctx)
    _, csv = quantitativos(base, ctx["dwg"])
    b1 = linha_do_id(csv, "B1")
    if b1 is None or "48.0000" not in b1 or "44.0000" not in b1:
        raise Falha(f"o CSV não traz B1 com 48.0000 e 44.0000: {b1!r}")
    return f"1ª rodada: {primeira[0][:90]}…; 2ª roda; B1 {volume:.3f} m³ e {forma:.3f} m²"


def k14(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 80,0,0 @4,3 2")
    hd = um_novo(antes, fotografia(base), "BOX 80,0,0")
    concreto(base, hd, "E14", fck="45")
    salva_desenho(base, ctx)
    seleciona(base, [hd])
    roda(base, "ERASE", "ERASE")
    if str(hd) in fotografia(base)[SOLIDO]:
        raise Falha("o ERASE não apagou o sólido")
    primeira, _ = quantitativos(base, ctx["dwg"])
    if not any("saiu do desenho" in x and "`E14`" in x for x in primeira):
        raise Falha(f"a 1ª rodada não recusou o E14 apagado: {primeira[:2]}")
    segunda, _ = quantitativos(base, ctx["dwg"])
    if any("saiu do desenho" in x for x in segunda):
        raise Falha(f"a 2ª rodada ainda recusa: {segunda[:2]}")
    # Sem rodar comando entre os undos: cada rodada de quantitativos com órfão empilha um grupo de desfazer novo.
    desfaz(base)
    if str(hd) in fotografia(base)[SOLIDO]:
        raise Falha("depois de 1 undo a peça voltou antes da hora")
    desfaz(base)
    if str(hd) not in fotografia(base)[SOLIDO]:
        raise Falha("depois de 2 undos a peça não voltou")
    seleciona(base, [hd])
    abre_comando(base, COMANDO_CONCRETO)
    if not titulo_comeca(base, TITULO_CONCRETO, PRAZO_JANELA):
        cancela(base)
        raise Falha("a janela do concreto não abriu depois do undo")
    dialogo = estado_dialogo(base)
    cancela(base)
    fck = valor_do_campo(dialogo, "fck")
    if str(fck) != "45":
        raise Falha(f"o TRS_CONCRETO depois do undo trouxe fck {fck!r}, não 45")
    terceira, _ = quantitativos(base, ctx["dwg"])
    if any("saiu do desenho" in x for x in terceira):
        raise Falha(f"depois de 2 undos ainda recusa: {terceira[:2]}")
    return f"1 undo: peça segue apagada; 2 undos: peça volta, TRS_CONCRETO abre com fck {fck}"


def k15(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 100,0,0 @4,3 2")
    hx = um_novo(antes, fotografia(base), "BOX 100,0,0")
    concreto(base, hx, "F15", fck="45", fundo=False)
    antes = fotografia(base)
    transforma(base, hx, {"action": "copy", "vector": [0, 20, 0]}, "entities_transform (copy)")
    hc = um_novo(antes, fotografia(base), "COPY")
    seleciona(base, [hx])
    roda(base, "ERASE", "ERASE")
    salva_desenho(base, ctx)
    seleciona(base, [hc])
    abre_comando(base, COMANDO_CONCRETO)
    if not titulo_comeca(base, TITULO_CONCRETO, PRAZO_JANELA):
        cancela(base)
        raise Falha("a janela do concreto não abriu na cópia")
    dialogo = estado_dialogo(base)
    fck = valor_do_campo(dialogo, "fck")
    fundo = valor_do_campo(dialogo, "fundo")
    if str(fck) != "45" or fundo is not False:
        cancela(base)
        raise Falha(f"a janela da cópia traz fck {fck!r} e fundo {fundo!r}; esperados 45 e desmarcado")
    antes_h = historico(base)
    resposta = acao_resposta(base, "submit")
    if resposta.get("ok") is not True:
        cancela(base)
        raise Falha(f"o OK da cópia foi recusado: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    linha = espera_texto(base, antes_h, ("TRSul: concreto `F15`", "TRS_CONCRETO: "), PRAZO_MENSAGEM)
    cancela(base)
    volume, forma = volume_forma(linha)
    if not (dentro(volume, 24.0, 24.0) and dentro(forma, 40.0, 40.0)):
        raise Falha(f"a cópia deu {volume:.3f} e {forma:.3f}: esperados 24,000 e 40,000")
    return f"janela da cópia: fck {fck} e fundo desmarcado; OK: {volume:.3f} m³ e fôrma {forma:.3f} m²"


def k16(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 120,0,0 @4,3 2")
    g1 = um_novo(antes, fotografia(base), "BOX 120,0,0")
    concreto(base, g1, "G1")
    antes = fotografia(base)
    roda(base, "BOX", "BOX 130,0,0 @4,3 2")
    g2 = um_novo(antes, fotografia(base), "BOX 130,0,0")
    concreto(base, g2, "G2")
    camada = camada_de(base, g1)
    transforma(base, g1, {"action": "move", "vector": [5, 0, 0]}, "entities_transform (move G1)")
    transforma(base, g2, {"action": "move", "vector": [5, 0, 0]}, "entities_transform (move G2)")
    roda(base, "LAYER LOCK", f"LAYER LOCK {camada}")
    try:
        salva_desenho(base, ctx)
        travada, _ = quantitativos(base, ctx["dwg"])
    finally:
        roda(base, "LAYER UNLOCK", f"LAYER UNLOCK {camada}")
    erro = [x for x in travada if "G1" in x and "G2" in x]
    if not erro:
        raise Falha(f"o erro com a camada travada não cita as duas peças: {travada[:3]}")
    destravada, csv = quantitativos(base, ctx["dwg"])
    if any("G1" in x and "não" in x for x in destravada):
        raise Falha(f"destravada, a releitura ainda falha: {destravada[:2]}")
    if linha_do_id(csv, "G1") is None or linha_do_id(csv, "G2") is None:
        raise Falha("o CSV não traz G1 e G2 depois de destravar")
    return f"travada: {erro[0][:140]}…; destravada: releitura passa"


def novas_do_history_intersect(linhas: list[str]) -> str:
    return f"{len(linhas)} linha(s) de quantitativos"


def k17(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 150,0,0 @4,3 2")
    hi = um_novo(antes, fotografia(base), "BOX 150,0,0")
    concreto(base, hi, "I1")
    antes = fotografia(base)
    roda(base, "BOX", "BOX 152,0,0 @4,3 2")
    hj = um_novo(antes, fotografia(base), "BOX 152,0,0")
    salva_desenho(base, ctx)
    antes = fotografia(base)
    seleciona(base, [hi, hj])
    antes_h = historico(base)
    roda(base, COMANDO_INTERSECT, COMANDO_INTERSECT)
    time.sleep(0.5)
    # A base pode pôr o resultado no handle de um dos sólidos (como no SUBTRACT): conta o que mudou no desenho.
    mudou = fotografia(base) != antes
    if not mudou:
        raise Falha(f"o INTERSECT não mudou o desenho: history {novas(antes_h, historico(base))[-4:]}")
    linhas, _ = quantitativos(base, ctx["dwg"])
    if not any("I1" in x for x in linhas):
        raise Falha(f"o INTERSECT passou calado: os quantitativos não citam I1: {linhas[:3]}")
    return f"INTERSECT ({novas_do_history_intersect(linhas)}): {linhas[0][:150]}…"


def k18(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 170,0,0 @4,3 2")
    hr = um_novo(antes, fotografia(base), "BOX 170,0,0")
    concreto(base, hr, "R1")
    cria_pilar(base, "P18", "200")
    salva_desenho(base, ctx)
    _, csv = quantitativos(base, ctx["dwg"])
    if linha_do_id(csv, "R1") is None or not any("P18" in x for x in csv):
        raise Falha(f"os quantitativos não trazem R1 e P18: {[x for x in csv if 'Concreto' in x or 'P18' in x][:3]}")
    ifc = tmp_ifc(ctx)
    texto = exporta_ifc(base, ifc)
    if "IFCBUILDINGELEMENTPROXY(" not in texto or "P18" not in texto:
        raise Falha("o IFC não traz o concreto livre e o pilar P18")
    seleciona(base, [hr])
    antes_h = historico(base)
    abre_comando(base, COMANDO_REMOVER)
    espera_texto(base, antes_h, ("deixou de ser concreto",), PRAZO_MENSAGEM)
    if str(hr) in concretos(base):
        raise Falha("o TRS_CONCRETOREMOVER não tirou o concreto")
    desfaz(base)
    if concretos(base).get(str(hr)) != "R1":
        raise Falha("o undo do TRS_CONCRETOREMOVER não devolveu o concreto R1 num passo")
    antes = fotografia(base)
    antes_mover = []
    for rot, x0 in (("M1", 180), ("M2", 190), ("M3", 200)):
        roda(base, "BOX", f"BOX {x0},10,0 @4,3 2")
        h = um_novo(antes, fotografia(base), f"BOX {x0}")
        antes = fotografia(base)
        concreto(base, h, rot)
        antes_mover.append(h)
    for h in antes_mover:
        transforma(base, h, {"action": "move", "vector": [0, 5, 0]}, "entities_transform (move)")
    salva_desenho(base, ctx)
    primeira, _ = quantitativos(base, ctx["dwg"])
    movidas = [x for x in primeira if "mudou de lugar" in x]
    if len(movidas) != 3:
        raise Falha(f"a releitura das três peças não saiu com três avisos de lugar: {primeira[:4]}")
    desfaz(base)
    segunda, _ = quantitativos(base, ctx["dwg"])
    if len([x for x in segunda if "mudou de lugar" in x]) != 3:
        raise Falha(f"um undo não desfez a releitura das três peças de uma vez: {segunda[:4]}")
    return (f"quantitativos com R1 e P18; IFC com IFCBUILDINGELEMENTPROXY e P18; undo do REMOVER devolve R1; "
            f"três peças movidas: {len(movidas)} avisos e um undo")


def tmp_ifc(ctx: dict) -> Path:
    return ctx["tmp"] / "k18.ifc"


def caixa_do_corte(base: Base) -> tuple[float, float]:
    """Largura e altura (m) da caixa das polilinhas da camada de corte, pelos ``bounds`` da base."""
    mins: list[list[float]] = []
    maxs: list[list[float]] = []
    for entidade in entidades(base, "LwPolyline"):
        if entidade.get("layer") == CAMADA_CORTE:
            bounds = entidade.get("bounds") or {}
            mins.append(bounds["min"])
            maxs.append(bounds["max"])
    if not mins:
        raise Falha(f"não há polilinha em {CAMADA_CORTE}")
    return (max(m[0] for m in maxs) - min(m[0] for m in mins), max(m[1] for m in maxs) - min(m[1] for m in mins))


def k19(base: Base, ctx: dict) -> str:
    antes = fotografia(base)
    roda(base, "BOX", "BOX 210,0,0 @4,3 2")
    hk = um_novo(antes, fotografia(base), "BOX 210,0,0")
    concreto(base, hk, "T19")
    salva_desenho(base, ctx)
    antes_h = historico(base)
    abre_comando(base, COMANDO_CORTE)
    entrada_ponto(base, [209, -1, 0])
    entrada_ponto(base, [215, 4, 0])
    if not titulo_comeca(base, TITULO_CORTE, PRAZO_JANELA):
        cancela(base)
        raise Falha(f"a janela «{TITULO_CORTE}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, "nome=K19")
    acao(base, "tipo=1")
    acao(base, "profundidade=0,5")
    acao(base, "escala=50")
    acao(base, "cota_planta=1")
    acao(base, "submit")
    time.sleep(0.5)
    resposta = entrada_ponto(base, [100, 200, 0], tolerar_erro=True)
    if resposta.get("ok") is not True:
        cancela(base)
        raise Falha(f"o corte K19 não validou: {resposta.get('error')}")
    espera_texto(base, antes_h, ("desenhado:",), PRAZO_MENSAGEM * 2)
    cancela(base)
    n0 = conta_na_camada(base, CAMADA_CORTE)
    if n0 < 1:
        raise Falha(f"o corte K19 não deixou polilinha em {CAMADA_CORTE}")
    largura0, altura0 = caixa_do_corte(base)
    transforma(base, hk, {"action": "scale", "center": [210, 0], "factor": 2}, "entities_transform (scale 2 em 210,0)")
    salva_desenho(base, ctx)
    antes_h = historico(base)
    abre_comando(base, COMANDO_CORTE_REFAZER)
    if not titulo_comeca(base, TITULO_CORTE_REFAZER, PRAZO_JANELA):
        cancela(base)
        raise Falha(f"a janela «{TITULO_CORTE_REFAZER}» não abriu")
    acao(base, "corte=K19")
    acao(base, "submit")
    final = espera_texto(base, antes_h, ("K19 refeito",), PRAZO_MENSAGEM * 2)
    cancela(base)
    n1 = conta_na_camada(base, CAMADA_CORTE)
    if n1 < 1:
        raise Falha(f"o refazer deixou {n1} polilinhas em {CAMADA_CORTE}")
    largura1, altura1 = caixa_do_corte(base)
    if abs(largura1 - largura0) < 0.5 and abs(altura1 - altura0) < 0.5:
        raise Falha(f"o contorno não acompanhou a peça: {largura0:.3f}×{altura0:.3f} m antes e {largura1:.3f}×{altura1:.3f} m depois")
    return (f"contorno {largura0:.3f}×{altura0:.3f} m → {largura1:.3f}×{altura1:.3f} m após a peça escalada por 2 "
            f"em 210,0; {final[:100]}")


def k20(base: Base, ctx: dict) -> str:
    # Órfão: UNION do sólido com a vizinha deixa o C1 sem sólido; outro sólido sugere C2; quantitativos recusam
    # citando C1 e a 2ª rodada roda; um C1 digitado de novo grava por cima e avisa.
    antes = fotografia(base)
    roda(base, "BOX", "BOX 200,0,0 @4,3 2")
    ha = um_novo(antes, fotografia(base), "BOX 200,0,0")
    linha = concreto(base, ha, "C1")
    if not dentro(volume_forma(linha)[0], 24.0, 24.0):
        raise Falha(f"a caixa do C1 não deu 24,000 m³: {linha[:200]}")
    antes = fotografia(base)
    roda(base, "BOX", "BOX 204,0,0 @4,3 2")
    hb = um_novo(antes, fotografia(base), "BOX 204,0,0")
    seleciona(base, [ha, hb])
    roda(base, "UNION", "UNION")
    antes = fotografia(base)
    roda(base, "BOX", "BOX 208,0,0 @4,3 2")
    hc = um_novo(antes, fotografia(base), "BOX 208,0,0")
    seleciona(base, [hc])
    abre_comando(base, COMANDO_CONCRETO)
    if not titulo_comeca(base, TITULO_CONCRETO, PRAZO_JANELA):
        cancela(base)
        raise Falha("a janela do concreto não abriu no sólido vizinho")
    sugerido = valor_do_campo(estado_dialogo(base), "nome")
    cancela(base)
    if str(sugerido) != "C2":
        raise Falha(f"a janela sugeriu {sugerido!r} com o C1 órfão no desenho; esperado C2")
    salva_desenho(base, ctx)
    primeira, _ = quantitativos(base, ctx["dwg"])
    if not any("saiu do desenho" in x and "`C1`" in x and "UNION" in x for x in primeira):
        raise Falha(f"a 1ª rodada não recusou o C1 citando UNION: {primeira[:2]}")
    segunda, _ = quantitativos(base, ctx["dwg"])
    if not segunda or any("saiu do desenho" in x for x in segunda):
        raise Falha(f"a 2ª rodada não rodou: {segunda[:2]}")
    # Órfão de novo, agora com o nome digitado: grava por cima e avisa que o registro antigo foi trocado.
    antes = fotografia(base)
    roda(base, "BOX", "BOX 212,0,0 @4,3 2")
    hf = um_novo(antes, fotografia(base), "BOX 212,0,0")
    concreto(base, hf, "C1")
    antes = fotografia(base)
    roda(base, "BOX", "BOX 216,0,0 @4,3 2")
    hg = um_novo(antes, fotografia(base), "BOX 216,0,0")
    seleciona(base, [hf, hg])
    roda(base, "UNION", "UNION")
    antes = fotografia(base)
    roda(base, "BOX", "BOX 220,0,0 @4,3 2")
    hh = um_novo(antes, fotografia(base), "BOX 220,0,0")
    antes_hist = historico(base)
    concreto(base, hh, "C1")
    avisos = [x for x in novas(antes_hist, historico(base)) if "aviso: `C1` era de um concreto que saiu" in x]
    if not avisos or "(24,000 m³)" not in avisos[0]:
        raise Falha(f"o C1 digitado não avisou que o registro antigo foi trocado: {avisos[:1]}")
    salva_desenho(base, ctx)
    lista, csv = quantitativos(base, ctx["dwg"])
    if any("saiu do desenho" in x for x in lista):
        raise Falha(f"depois de gravar por cima ainda recusa: {lista[:2]}")
    c1 = linha_do_id(csv, "C1")
    if c1 is None or "24.0000" not in c1:
        raise Falha(f"o CSV não traz o C1 com 24.0000: {c1!r}")
    return (f"1ª rodada: {primeira[0][:80]}…; 2ª roda; janela sugere C2; "
            f"C1 digitado: {avisos[0][:70]}…")


AVISO_SAIDA = "aviso: o sólido original de `{nome}` saiu do desenho. Se ele foi refeito por UNION, rode TRS_CONCRETO no sólido novo"


def copia_unida(base: Base, x: int, nome: str) -> object:
    """Concreto ``nome`` num BOX em ``x``, COPY para cima e UNION do original com o BOX vizinho: devolve a cópia."""
    antes = fotografia(base)
    roda(base, "BOX", f"BOX {x},0,0 @4,3 2")
    h = um_novo(antes, fotografia(base), f"BOX {x},0,0")
    concreto(base, h, nome)
    antes = fotografia(base)
    transforma(base, h, {"action": "copy", "vector": [0, 20, 0]}, "entities_transform (copy)")
    copia = um_novo(antes, fotografia(base), "COPY")
    antes = fotografia(base)
    roda(base, "BOX", f"BOX {x + 4},0,0 @4,3 2")
    vizinho = um_novo(antes, fotografia(base), f"BOX {x + 4},0,0")
    seleciona(base, [h, vizinho])
    roda(base, "UNION", "UNION")
    return copia


def caminhos_da_saida(base: Base) -> None:
    """Os três caminhos no CAD, numa cópia cujo original saiu, antes de qualquer releitura."""
    # 1. TRS_CONCRETO com outro nome: o nome antigo (M31) sai com o aviso.
    copia = copia_unida(base, 240, "M31")
    antes = historico(base)
    linha = concreto(base, copia, "M32")
    aviso = AVISO_SAIDA.format(nome="M31")
    if not any(aviso in x for x in novas(antes, historico(base))):
        raise Falha(f"TRS_CONCRETO com outro nome não avisou o original de M31: {linha[:200]}")
    # 2. TRS_CONCRETO com o mesmo nome: o registro passa à cópia, com o aviso.
    copia = copia_unida(base, 248, "M41")
    antes = historico(base)
    linha = concreto(base, copia, "M41")
    aviso = AVISO_SAIDA.format(nome="M41")
    if not any(aviso in x for x in novas(antes, historico(base))):
        raise Falha(f"TRS_CONCRETO com o mesmo nome não avisou o original de M41: {linha[:200]}")
    # 3. TRS_CONCRETOREMOVER: o registro sai, com o aviso depois da linha principal.
    copia = copia_unida(base, 256, "M51")
    seleciona(base, [copia])
    antes = historico(base)
    abre_comando(base, COMANDO_REMOVER)
    linha = espera_texto(base, antes, ("deixou de ser concreto", "TRS_CONCRETOREMOVER: "), PRAZO_MENSAGEM)
    aviso = AVISO_SAIDA.format(nome="M51")
    if "deixou de ser concreto" not in linha or not any(aviso in x for x in novas(antes, historico(base))):
        raise Falha(f"TRS_CONCRETOREMOVER não avisou o original de M51: {linha[:200]}")


def k21(base: Base, ctx: dict) -> str:
    # Cópia com o original refeito por UNION: a releitura passa a cópia como o concreto e avisa uma vez.
    antes = fotografia(base)
    roda(base, "BOX", "BOX 224,0,0 @4,3 2")
    hm = um_novo(antes, fotografia(base), "BOX 224,0,0")
    concreto(base, hm, "M21")
    antes = fotografia(base)
    transforma(base, hm, {"action": "copy", "vector": [0, 20, 0]}, "entities_transform (copy)")
    um_novo(antes, fotografia(base), "COPY")
    antes = fotografia(base)
    roda(base, "BOX", "BOX 228,0,0 @4,3 2")
    hn = um_novo(antes, fotografia(base), "BOX 228,0,0")
    seleciona(base, [hm, hn])
    roda(base, "UNION", "UNION")
    salva_desenho(base, ctx)
    primeira, csv = quantitativos(base, ctx["dwg"])
    aviso = "o sólido original de `M21` saiu do desenho"
    if not any(aviso in x for x in primeira):
        raise Falha(f"a 1ª rodada não avisou que o original saiu: {primeira[:2]}")
    m21 = linha_do_id(csv, "M21")
    if m21 is None or "24.0000" not in m21 or "28.0000" not in m21:
        raise Falha(f"o CSV não traz a cópia como M21 com 24.0000 e 28.0000: {m21!r}")
    segunda, _ = quantitativos(base, ctx["dwg"])
    if any("saiu do desenho" in x for x in segunda):
        raise Falha(f"a 2ª rodada ainda avisa: {segunda[:2]}")
    caminhos_da_saida(base)
    return (f"1ª rodada: {[x for x in primeira if aviso in x][0][:90]}…; CSV M21 24.0000 e 28.0000; 2ª sem aviso; "
            "TRS_CONCRETO (outro nome e mesmo nome) e TRS_CONCRETOREMOVER avisam o original")


def aba_de_layout(base: Base) -> str | None:
    """Aba ativa do desenho (``Model`` ou a folha), pelo ``state`` (campo ``layout``)."""
    estado = base.pede("state (aba)", {"op": "state"}, envelope=True) or {}
    aba = procura_chave(estado, "layout")
    return aba if isinstance(aba, str) else None


def k22(base: Base, ctx: dict) -> str:
    # Peça levada à aba de papel (CUTCLIP no Model, PASTECLIP no Layout1): quantitativos recusam com o nome.
    antes = fotografia(base)
    roda(base, "BOX", "BOX 240,0,0 @4,3 2")
    hp = um_novo(antes, fotografia(base), "BOX 240,0,0")
    concreto(base, hp, "P22")
    seleciona(base, [hp])
    roda(base, "CUTCLIP", "CUTCLIP")
    roda(base, "-LAYOUT SET Layout1", "-LAYOUT SET Layout1")
    time.sleep(0.5)
    if aba_de_layout(base) != "Layout1":
        raise Falha(f"-LAYOUT SET Layout1 não ativou a folha: aba {aba_de_layout(base)}")
    antes = fotografia(base)
    # PASTECLIP pede o ponto: iniciado pelo ``start`` (o ``input`` só vale para o cliente que o iniciou).
    abre_comando(base, "PASTECLIP")
    time.sleep(0.5)
    entrada_ponto(base, [0.0, 0.0, 0.0])
    time.sleep(0.5)
    if not novos(antes, fotografia(base)):
        raise Falha("o PASTECLIP não colou o sólido na folha")
    roda(base, "-LAYOUT SET Model", "-LAYOUT SET Model")
    time.sleep(0.5)
    if aba_de_layout(base) != "Model":
        raise Falha(f"-LAYOUT SET Model não voltou ao Model: aba {aba_de_layout(base)}")
    salva_desenho(base, ctx)
    lista, _ = quantitativos(base, ctx["dwg"])
    recusa = [x for x in lista if "o concreto `P22` está na aba de papel" in x]
    if not recusa:
        raise Falha(f"os quantitativos não recusaram a peça de papel citando P22: {lista[:3]}")
    return f"{recusa[0][:100]}…"


# --------------------------------------------------------------------------
# K23: sólido girado e levado a UTM (o MESHSMOOTH recusava com texto em inglês)
# --------------------------------------------------------------------------

VOLUME_K23 = 579.749  # V0 da tomada no lugar (revisao-opus.md)
TOL_VOLUME_K23 = 0.030  # V0, V1 e V2 com ±0,030 m³ (giro muda as facetas do cilindro)
TOL_FORMA_K23 = 0.050  # F1 e F2 com ±0,050 m² em relação a F0 (estimativa do gerente)
ANGULO_GIRO_K23 = 37.437
VETOR_UTM_K23 = [650000, 7100000, 0]


def ponto_texto(ponto) -> str:
    return ",".join(str(valor) for valor in ponto)


def acrescentado(base: Base, rotulo: str, fazer) -> object:
    """Roda ``fazer`` e devolve o handle da única entidade (de qualquer tipo) que ele acrescentou ao desenho."""
    antes = fotografia(base)
    fazer()
    depois = fotografia(base)
    achados = []
    for tipo, mapa in depois.items():
        for chave, cru in mapa.items():
            if chave not in antes.get(tipo, {}):
                achados.append(cru)
    if len(achados) != 1:
        raise Falha(f"{rotulo}: esperava 1 entidade nova, vieram {len(achados)}")
    return achados[0]


def roda_passos(base: Base, rotulo: str, cmd: str, passos: list, selecao: list | None = None) -> None:
    """Começa ``cmd`` e manda os passos (cada um: handles a selecionar antes do ``input`` e os campos dele).
    Para no primeiro ``completed``; sem ele depois do último passo, é falha."""
    if selecao:
        seleciona(base, selecao)
    abre_comando(base, cmd)
    status = None
    for numero, (handles, campos) in enumerate(passos, 1):
        if handles:
            seleciona(base, handles)
        status = entrada(base, f"{rotulo} passo {numero}", **campos).get("status")
        if status == "completed":
            return
    raise Falha(f"{rotulo}: não terminou depois de {len(passos)} passo(s) (status {status!r})")


def ucs_k23(base: Base, origem, rotulo: str) -> None:
    """UCS com a origem dada, girado 90° em torno de X (normal -Y), como em ``modelar.py``."""
    roda(base, f"UCS W ({rotulo})", "UCS W")
    roda(base, f"UCS O ({rotulo})", f"UCS O {ponto_texto(origem)}")
    roda(base, f"UCS X ({rotulo})", "UCS X 90")


def caixa_k23(base: Base, a, b, rotulo: str) -> object:
    dx, dy, dz = (round(q - p, 6) for p, q in zip(a, b))
    return acrescentado(
        base, rotulo, lambda: roda(base, rotulo, f"BOX {ponto_texto(a)} @{dx},{dy} {dz}"))


def perfil_k23(base: Base, vertices, y, bulges, rotulo: str) -> object:
    """Polilinha fechada no plano vertical y (x, z), normal -Y, por ``records_create``."""
    if bulges is None:
        bulges = [0] * len(vertices)
    registro = {"type": "LwPolyline", "properties": {
        "normal": {"x": 0.0, "y": -1.0, "z": 0.0},
        "vertices": [{"location": {"x": x, "y": z}, "bulge": k, "start_width": 0.0,
                      "end_width": 0.0, "vertex_id": 0}
                     for (x, z), k in zip(vertices, bulges)],
        "is_closed": True,
        "elevation": -y,
    }}

    def fazer() -> None:
        req: dict = {"op": "records_create", "collection": "entities", "records": [registro]}
        doc = doc_id(base)
        if doc is not None:
            req["document_id"] = doc
        sucesso(base.pede(rotulo, req, envelope=True), rotulo)

    return acrescentado(base, rotulo, fazer)


def monta_tomada(base: Base, solidhist: int) -> object:
    """Port de ``modelar.py`` com deslocamento zero e o modo ``cantos`` (sem o ramo ``arred``, sem MASSPROP e sem
    ``save``): um bloco de 8×10×9 m menos a câmara, a ranhura, a transição LOFT, o conduto EXTRUDE e a aeração
    REVOLVE. ``solidhist`` vai para ``SOLIDHIST`` (o desenho novo vem com 0; a falha foi medida com 1).
    Devolve o handle do único sólido novo."""
    inicio = fotografia(base)
    roda(base, "SOLIDHIST", f"SOLIDHIST {solidhist}")
    roda(base, "DELOBJ", "DELOBJ 1")
    bloco = caixa_k23(base, (0, 0, 0), (8, 10, 9), "BOX bloco")
    camara = caixa_k23(base, (2, 0, 1), (6, 3, 5), "BOX câmara")
    ranhura = caixa_k23(base, (1.2, 1.4, 0.6), (6.8, 2.2, 9), "BOX ranhura")
    a = 1.5 * math.sqrt(0.5)
    b = math.tan(math.pi / 8)
    q = perfil_k23(base, [(6, 1), (6, 5), (2, 5), (2, 1)], 3, None, "perfil do retângulo")
    k = perfil_k23(base, [(4 + a, 3 - a), (4 + a, 3 + a), (4 - a, 3 + a), (4 - a, 3 - a)], 7, [b] * 4,
                   "perfil do círculo")
    ucs_k23(base, (4, 7, 3), "círculo")
    circulo = acrescentado(base, "CIRCLE", lambda: roda(base, "CIRCLE", "CIRCLE 0,0 1.5"))

    def loft() -> None:
        sucesso(base.pede("select (limpar)", {"op": "select", "clear": True}), "select (limpar)")
        roda_passos(base, "LOFT", "LOFT", [
            ([], {"kind": "entity", "handle": q, "point": [2, 3, 3]}),
            ([], {"kind": "entity", "handle": k, "point": [5.5, 7, 3]}),
            ([], {"kind": "enter"}),
            ([], {"kind": "enter"}),
        ])

    transicao = acrescentado(base, "LOFT", loft)
    conduto = acrescentado(base, "EXTRUDE", lambda: roda_passos(
        base, "EXTRUDE", "EXTRUDE", [([], {"kind": "text", "text": "-3"})], selecao=[circulo]))
    ucs_k23(base, (4, 2.65, 0), "aeração")
    retangulo = acrescentado(base, "RECTANG", lambda: roda(base, "RECTANG", "RECTANG 0,4 0.3,9"))
    aeracao = acrescentado(base, "REVOLVE", lambda: roda_passos(
        base, "REVOLVE", "REVOLVE", [
            ([], {"kind": "point", "point": [4, 2.65, 4]}),
            ([], {"kind": "point", "point": [4, 2.65, 9]}),
            ([], {"kind": "text", "text": "360"}),
        ], selecao=[retangulo]))
    roda(base, "UCS W", "UCS W")
    vazios = [camara, ranhura, transicao, conduto, aeracao]
    roda_passos(base, "SUBTRACT", "SUBTRACT", [
        ([bloco], {"kind": "selection"}),
        ([], {"kind": "enter"}),
        (vazios, {"kind": "selection"}),
        ([], {"kind": "enter"}),
    ])
    solidos = novos(inicio, fotografia(base), SOLIDO)
    if len(solidos) != 1:
        raise Falha(f"a tomada deveria trazer 1 {SOLIDO} novo, vieram {len(solidos)}")
    return solidos[0]


def unico_solido(base: Base) -> object:
    solidos = entidades(base, SOLIDO)
    if len(solidos) != 1:
        raise Falha(f"o desenho deveria ter 1 {SOLIDO}, tem {len(solidos)}")
    return solidos[0].get("handle")


def etapa(numero: int, fazer):
    """Roda uma etapa de K23 e põe o número dela no motivo da falha."""
    try:
        return fazer()
    except Falha as erro:
        raise Falha(f"passo {numero}: {erro}") from erro


def roteiro_k23(base: Base, ctx: dict, solidhist: int = 1, ate: int = 5) -> str:
    """Os passos de K23: tomada, concreto no lugar (V0), giro de 37,437° e UTM (V1), salvar e reabrir (V2).
    ``ate`` diz o último passo a rodar (a medição com ``SOLIDHIST 0`` para em 4); ``solidhist`` vai para a tomada."""
    sucesso(base.pede("new", {"op": "new"}), "new")
    h = etapa(1, lambda: _tomada_reaberta(base, ctx, solidhist))
    v0, f0 = etapa(2, lambda: volume_forma(concreto(base, h, "T23")))
    if abs(v0 - VOLUME_K23) > TOL_VOLUME_K23:
        raise Falha(f"passo 2: volume {v0:.3f} fora de 579,749 ± 0,030 (fôrma {f0:.3f})")

    def girar_e_levar() -> None:
        transforma(base, h, {"action": "rotate", "center": [0, 0], "angle_deg": ANGULO_GIRO_K23},
                   "girar 37,437° (rotate)")
        transforma(base, h, {"action": "move", "vector": VETOR_UTM_K23}, "levar a UTM (move)")

    etapa(3, girar_e_levar)

    def medir_girada() -> tuple[float, float]:
        try:
            return volume_forma(concreto(base, h, "T23"))
        except Falha as erro:
            raise Falha(f"{erro} (no passo 2 tinha V0 {v0:.3f} m³ e F0 {f0:.3f} m²)") from erro

    v1, f1 = etapa(4, medir_girada)
    if abs(v1 - v0) > TOL_VOLUME_K23 or abs(f1 - f0) > TOL_FORMA_K23:
        raise Falha(f"passo 4: girada e em UTM, volume {v1:.3f} (V0 {v0:.3f}) e fôrma {f1:.3f} (F0 {f0:.3f})")
    if ate <= 4:
        return (f"V0 {v0:.3f} m³, F0 {f0:.3f} m²; V1 {v1:.3f} m³, F1 {f1:.3f} m² "
                f"(girada e em UTM, SOLIDHIST {solidhist})")

    def reabrir_e_medir() -> tuple[float, float]:
        dwg = ctx["tmp"] / "girada-k23.dwg"
        salva(base, dwg)
        abre(base, copia_para_reabrir(dwg))
        h2 = unico_solido(base)
        return volume_forma(concreto(base, h2, "T23"))

    v2, f2 = etapa(5, reabrir_e_medir)
    if abs(v2 - v0) > TOL_VOLUME_K23 or abs(f2 - f0) > TOL_FORMA_K23:
        raise Falha(f"passo 5: reaberta, volume {v2:.3f} (V0 {v0:.3f}) e fôrma {f2:.3f} (F0 {f0:.3f})")
    return (f"V0 {v0:.3f} m³, F0 {f0:.3f} m²; V1 {v1:.3f} m³, F1 {f1:.3f} m² (girada e em UTM); "
            f"V2 {v2:.3f} m³, F2 {f2:.3f} m² (reaberta)")


def _tomada_reaberta(base: Base, ctx: dict, solidhist: int) -> object:
    """Monta a tomada, salva, reabre a cópia e devolve o handle do sólido (passo 1 de K23)."""
    monta_tomada(base, solidhist)
    dwg = ctx["tmp"] / "tomada-k23.dwg"
    salva(base, dwg)
    abre(base, copia_para_reabrir(dwg))
    return unico_solido(base)


def k23(base: Base, ctx: dict) -> str:
    """K23: a tomada (sólido com histórico) gira 37,437° e vai a UTM (650000; 7100000; 0); o concreto tem de sair
    com V0 = 579,749 m³ no lugar, V1 igual a V0 depois do giro e V2 igual a V0 depois de salvar e reabrir.
    Com a base sem a correção, o passo 4 falha: o MESHSMOOTH recusa o sólido girado em UTM."""
    return roteiro_k23(base, ctx, solidhist=1, ate=5)


CASOS = [
    ("K1", "BOX 0,0,0 @4,3 2 e TRS_CONCRETO (B1): 24,000 e 28,000; undo tira e redo traz", k1),
    ("K2", "TRS_BIMQUANTITATIVOS com o desenho salvo: CSV com B1 em 24.0000 e 28.0000", k2),
    ("K3", "TRS_EXPORTARIFC: 1 IFCBUILDINGELEMENTPROXY(", k3),
    ("K4", "TRS_ARMADURACORTE em planta pela caixa: entidade em ARM_CORTE_CONCRETO", k4),
    ("K5", "MOVE 10,0,0 e SCALE 2: quantitativos com mudou (192,000 e 112,000); de novo, sem mudou", k5),
    ("K6", "salva, reabre e quantitativos: mesmos números, sem mudou", k6),
    ("K7", "COPY: quantitativos recusam citando TRS_CONCRETO; TRS_CONCRETO na cópia (B2); CSV com as duas", k7),
    ("K8", "TRS_PILAR com id B1 recusado; o sólido continua com o concreto B1", k8),
    ("K9", "LAYER LOCK na camada do sólido: TRS_CONCRETO dá erro com destravar; desenho igual", k9),
    ("K10", "TRS_CONCRETOREMOVER: o sólido fica; quantitativos não contam o B1", k10),
    ("K11", "caixa 4×3×2 menos cilindro vertical r=0,5: volume 22,42 a 22,44; fôrma 34,27 a 34,29", k11),
    ("K12", "BOX em 650000,7100000,400 com as mesmas medidas: 24,000 e 28,000", k12),
    ("K13", "UNION de B1 com a caixa ao lado: 1ª rodada recusa citando UNION; 2ª roda; B1 48,000 e 44,000", k13),
    ("K14", "ERASE de E14: 1ª recusa; 2ª roda; 1 undo segue citando; 2 undos trazem a peça com fck 45", k14),
    ("K15", "fck 45 e fundo desmarcado, COPY, apaga o original: janela da cópia 45 e desmarcado; OK 40,000", k15),
    ("K16", "duas peças movidas e camada travada: o erro cita G1 e G2; destravada, a releitura passa", k16),
    ("K17", "INTERSECT numa peça com concreto: a releitura ou o erro de órfão, nunca calado", k17),
    ("K18", "peça livre e TRS_PILAR: quantitativos e IFC trazem as duas; undos do REMOVER e da releitura", k18),
    ("K19", "corte, peça movida e TRS_ARMADURACORTEREFAZER: o contorno refeito acompanha", k19),
    ("K20", "UNION deixa C1 órfão: janela sugere C2; quantitativos recusam citando C1; 2ª roda; C1 digitado avisa", k20),
    ("K21", "COPY e UNION do original: 1ª rodada avisa que o original saiu; 2ª sem aviso; CSV M21 com a cópia", k21),
    ("K22", "peça levada à aba de papel (CUTCLIP e PASTECLIP no Layout1): quantitativos recusam com P22", k22),
    ("K23", "tomada girada 37,437° e levada a UTM: concreto 579,749 no lugar, depois do giro e depois de reabrir", k23),
]


def rodar(bin_base: Path, lib: Path, tempo: float) -> int:
    falhas = 0
    inicio = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="trs_concreto_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        base = None
        ctx: dict = {"tmp": tmp, "dwg": tmp / "concreto.dwg"}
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
    parser = argparse.ArgumentParser(description="Integração do concreto genérico (TRS_CONCRETO) no CAD.")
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

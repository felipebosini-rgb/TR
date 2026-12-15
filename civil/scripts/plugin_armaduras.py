#!/usr/bin/env python3
"""Integração do ``TRS_ARMADURAIFC`` e da exportação IFC das armaduras no CAD (IFC confiável, Parte 2, item 5).

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin embarcada, como
``plugin_exportar.py``, e roda os casos A1 a A3 num ``tempfile.TemporaryDirectory``:

- A1: ``TRS_ARMADURAIFC`` com ``crates/aco_lista/tests/dados/eixos_sintetico.ifc`` num desenho novo.
- A2: o desenho da A1 é salvo em .dwg, o desenho novo é trocado pelo ``open`` do .dwg, recebe um pilar BIM
  (``TRS_PILAR`` com os valores padrão) e é exportado por ``TRS_EXPORTARIFC``: 5 ``IFCSWEPTDISKSOLID(``
  (B1 2, B2 1, B3 1, B4 1; B5 sai sem forma) e ``IFCMAPCONVERSION(``.
- A3: só com ``TR_GABARITO_SFQ_IFC`` definida (senão "pulado"). Importa o IFC do Revit com
  ``TRS_ARMADURAIFC`` (tempo medido, tem de ficar abaixo de 20 s), exporta, salva em .dwg, reabre, exporta de
  novo e compara as duas exportações linha a linha (sem o carimbo de ``FILE_NAME``, os GUIDs e os números
  ``#``). O esperado é 7694 ``IFCSWEPTDISKSOLID(`` nas duas. O caminho do arquivo do cliente nunca é impresso.

A exportação usa a janela do ``TRS_EXPORTARIFC`` (``epsg`` e ``arquivo``), não o XRecord ``TRS_BIM_EXPORTAR``:
a automação não cria XRecord (``records_create`` só aceita a coleção ``entities``); ver o relatório.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_armaduras.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> [--tempo 60]

Cada caso imprime ``ok`` com a evidência, ``pulado`` ou ``FALHOU`` com o motivo; sai 0 só se nenhum caso
falhou. Só biblioteca padrão. Código de saída 1 também quando a conversa com a base se perde.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True  # não deixa ``__pycache__`` em civil/scripts

import argparse
import collections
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


def acao(base: Base, valor: str) -> None:
    """Manda uma ação ``plugin_dialog`` com o cliente ``ci``."""
    req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"action {valor}", req, envelope=True)
    if resposta.get("ok") is not True:
        raise Falha(f"a janela não aceitou «{valor}»: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def abre_comando(base: Base, comando: str) -> None:
    inicio: dict = {"op": "start", "cmd": comando, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        inicio["document_id"] = doc
    base.pede(f"start {comando}", inicio, envelope=True)


def limpa_comando(base: Base) -> None:
    req: dict = {"op": "cancel"}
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
    if "posições (" not in final:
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


CASOS: list[tuple[str, str, Callable[[Base, Path, dict], str]]] = [
    ("A1", "TRS_ARMADURAIFC com o sintético: lista importada, avisos do B5 e tempo", a1),
    ("A2", "salvar em .dwg, reabrir, pilar BIM e TRS_EXPORTARIFC: 5 IFCSWEPTDISKSOLID( e IFCMAPCONVERSION(", a2),
    ("A3", "SFQ: importar em menos de 20 s, exportar, salvar, reabrir e exportar de novo: 7694 nas duas, sem perda", a3),
]


def rodar(bin_base: Path, lib: Path, tempo: float) -> int:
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
                limpa_comando(base)
                try:
                    detalhe = caso(base, tmp, ctx)
                    print(f"{codigo} ok: {descricao}. Evidência: {censura(detalhe, sfq)}")
                except Pulado as motivo:
                    print(f"{codigo} pulado: {descricao}. Motivo: {motivo}")
                except Falha as erro:
                    falhas += 1
                    print(f"{codigo} FALHOU: {descricao}. Motivo: {censura(str(erro), sfq)}")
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
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    for caminho in (bin_base, lib, EIXOS_IFC, PLUGIN_TOML):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    return rodar(bin_base, lib, args.tempo)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

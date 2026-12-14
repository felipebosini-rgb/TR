#!/usr/bin/env python3
"""Sondas D0 da Parte D (cava): sobe ``<bin> --serve`` com a biblioteca das sondas e registra.

Roda S1a (janela, Dispatch, escolha de objeto, Dispatch), S1b (janela e escolha num comando só),
S2 (leitura de polilinha e ordem da seleção), S3 (superfície no desenho, em etapas com undo) e
S4 (seleção de linhas). O roteiro NÃO decide passa/falha: imprime cada requisição, a resposta
JSON completa, o tempo e as linhas ``TRS_SONDA`` do ``history``.

Roda com a biblioteca compilada com ``--features sondas`` (``CARGO_TARGET_DIR`` à parte)::

    python3 -I scripts/sondas_cava.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --saida <arquivo.txt> [--tempo 60]

Só biblioteca padrão. Protocolo igual ao de ``sondas_4_0.py``: ``protocol``/``request_id`` no
envelope; ``start``, ``input``, ``action``, ``cancel``, ``state`` e ``history`` com ``client_id``
e ``document_id``. ``new``, ``run``, ``save``, ``undo`` e ``select`` vão sem envelope.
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
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
PRAZO_PADRAO = 60.0
PRAZO_S3 = 900.0  # o LANDXMLIMPORT e o undo podem passar de um minuto
PRAZO_ENCERRAR = 10
CLIENTE = "sonda-cava"
SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo
linhas_saida: list[str] = []
achados: dict[str, str] = {}  # rótulo -> handle (hex), vindo das linhas "CRIA"
RE_CRIA = re.compile(r"TRS_SONDA cava CRIA (.+?) handle=([0-9A-Fa-f]+|NULL)")


class Interrompido(Exception):
    """A conversa com a base se perdeu; as sondas seguintes não seriam confiáveis."""


def registra(texto: str = "") -> None:
    """Imprime e guarda para o arquivo de saída."""
    print(texto, flush=True)
    linhas_saida.append(texto)


class Base:
    """Um processo ``--serve`` com a biblioteca das sondas embarcada."""

    def __init__(self, bin_base: Path, lib: Path, tmp: Path, stderr_path: Path, tempo: float):
        pasta = tmp / "plugins" / "br.trsul.civil"
        pasta.mkdir(parents=True)
        shutil.copyfile(PLUGIN_TOML, pasta / "plugin.toml")
        shutil.copyfile(lib, pasta / lib.name)
        home = tmp / "home"
        home.mkdir(exist_ok=True)
        self.tempo = tempo
        self.stderr_path = stderr_path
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


def novo(base: Base) -> None:
    base.pede("new", {"op": "new"})


ultimo_hist: list[str] = []  # histórico já mostrado; ``mostra_novas`` imprime só o que falta


def sincroniza(base: Base) -> None:
    """Marca o histórico atual como já visto, sem imprimir."""
    global ultimo_hist
    ultimo_hist = historico(base)


def mostra_novas(base: Base, rotulo: str) -> list[str]:
    """Imprime as linhas ``TRS_SONDA`` do ``history`` que ainda não foram mostradas."""
    global ultimo_hist
    depois = historico(base)
    novos = novas(ultimo_hist, depois)
    ultimo_hist = depois
    achadas = [t[t.index("TRS_SONDA "):] for t in novos if "TRS_SONDA " in t]
    registra(f"   linhas TRS_SONDA novas ({rotulo}):")
    for texto in achadas:
        registra(f"   {texto}")
        casou = RE_CRIA.search(texto)
        if casou:
            achados[casou.group(1)] = casou.group(2)
    if not achadas:
        registra("   (nenhuma)")
    return achadas


def roda(base: Base, rotulo: str, comando: str, prazo: float | None = None) -> list[str]:
    """``run`` do comando; depois, as linhas ``TRS_SONDA`` novas do ``history``."""
    sincroniza(base)
    base.pede(f"run {rotulo}", {"op": "run", "cmd": comando}, prazo=prazo)
    time.sleep(0.5)  # o history pode trazer a última mensagem um pouco depois da resposta
    return mostra_novas(base, rotulo)


def cria_entidades(base: Base) -> None:
    """Roda ``TRS_SONDA_CAVA_CRIA`` e guarda os handles de cada item (``achados``)."""
    achados.clear()
    roda(base, "CRIA", "TRS_SONDA_CAVA_CRIA")
    registra(f"   handles criados: {json.dumps(achados, ensure_ascii=False)}")


def h(rotulo: str) -> str:
    """Handle (hex) de um item criado por ``TRS_SONDA_CAVA_CRIA``; ``NULL`` se faltou."""
    return achados.get(rotulo, "NULL")


def estado(base: Base, rotulo: str) -> list:
    """``state`` com envelope; devolve ``accepts`` do comando (lista vazia se não há)."""
    resposta = base.pede(rotulo, {"op": "state"}, envelope=True) or {}
    aceita = procura_chave(resposta, "accepts")
    registra(f"   accepts ({rotulo}): {json.dumps(aceita, ensure_ascii=False)}")
    return aceita if isinstance(aceita, list) else []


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


def entrada(base: Base, rotulo: str, **campos) -> dict:
    """``input`` com envelope e ``client_id``. ``campos``: ``kind`` e o que o tipo pede."""
    req = {"op": "input", "client_id": CLIENTE, **campos}
    return base.pede(rotulo, com_doc(base, req), envelope=True)


def cancela(base: Base, rotulo: str) -> dict:
    req = {"op": "cancel", "client_id": CLIENTE}
    return base.pede(rotulo, com_doc(base, req), envelope=True)


def conta_aecc(base: Base, rotulo: str) -> int | None:
    """Superfícies AECC no desenho (``query`` por entidades estendidas)."""
    time.sleep(1)  # o LANDXMLIMPORT pode terminar depois da resposta
    resposta = base.pede(f"contagem {rotulo}",
                         {"op": "query", "type": "Extended Entity", "limit": 1000}) or {}
    entidades = resposta.get("entities", [])
    n = sum(1 for e in entidades if e.get("class") == "AECC_TIN_SURFACE")
    registra(f"   superficies AECC_TIN_SURFACE ({rotulo}): {n} "
             f"(entidades estendidas lidas: {len(entidades)})")
    return n


def s1a(base: Base) -> None:
    registra("\n== S1a janela -> Dispatch -> escolha -> Dispatch")
    novo(base)
    sincroniza(base)
    cria_entidades(base)
    a, b = h("(a) LwPolyline fechada"), h("(b) LwPolyline aberta")
    registra(f"   usando a={a} b={b}")
    # Rodada 1: ponto vazio e enter no meio, depois as duas escolhas.
    inicia(base, "TRS_SONDA_CAVA_JANELA")
    acao(base, "preenche texto", "texto=abc")
    acao(base, "submit", "submit")
    time.sleep(1)
    estado(base, "state após submit (PICK esperado)")
    entrada(base, "input point vazio", kind="point", point=[999.0, 999.0, 0.0])
    estado(base, "state após ponto vazio")
    entrada(base, "input enter no meio", kind="enter")
    estado(base, "state após enter no meio")
    entrada(base, "input entity 1", kind="entity", handle=a, point=[0.0, 0.0, 0.0])
    estado(base, "state após entity 1")
    entrada(base, "input entity 2", kind="entity", handle=b, point=[0.0, 20.0, 0.0])
    time.sleep(1)
    estado(base, "state após entity 2 (FIM esperado)")
    time.sleep(0.5)
    mostra_novas(base, "S1a rodada 1: FIM e eco")
    # Rodada 2: cancel no meio da escolha.
    registra("\n-- S1a rodada 2: cancel no meio da escolha")
    novo(base)
    inicia(base, "TRS_SONDA_CAVA_JANELA")
    acao(base, "preenche texto", "texto=def")
    acao(base, "submit", "submit")
    time.sleep(1)
    cancela(base, "cancel (no meio da escolha)")
    estado(base, "state após cancel")
    time.sleep(0.5)
    mostra_novas(base, "S1a rodada 2: após cancel")


def s1b(base: Base) -> None:
    registra("\n== S1b tudo num comando só")
    novo(base)
    cria_entidades(base)
    a, b = h("(a) LwPolyline fechada"), h("(b) LwPolyline aberta")
    inicia(base, "TRS_SONDA_CAVA_TUDO")
    estado(base, "state após start (janela esperada)")
    acao(base, "preenche texto", "texto=abc")
    acao(base, "submit", "submit")
    time.sleep(1)
    estado(base, "state após submit (escolha esperada)")
    entrada(base, "input entity 1", kind="entity", handle=a, point=[0.0, 0.0, 0.0])
    entrada(base, "input entity 2", kind="entity", handle=b, point=[0.0, 20.0, 0.0])
    time.sleep(1)
    estado(base, "state após entity 2 (FIM esperado)")
    time.sleep(0.5)
    mostra_novas(base, "S1b: FIM")


def s2(base: Base) -> None:
    registra("\n== S2 ler polilinha (selection antes do comando e ordem)")
    novo(base)
    cria_entidades(base)
    ordem = ["(a) LwPolyline fechada", "(b) LwPolyline aberta", "(c) Polyline3D fechada",
             "(d1) Line", "(d2) Line", "(d3) Line", "(e) Polyline2D"]
    lista = [h(r) for r in ordem]
    base.pede("select (ordem direta)", {"op": "select", "handles": lista})
    roda(base, "S2 POLI ordem direta", "TRS_SONDA_CAVA_POLI")
    base.pede("select (ordem invertida)", {"op": "select", "handles": list(reversed(lista))})
    roda(base, "S2 POLI ordem invertida", "TRS_SONDA_CAVA_POLI")


def s3(base: Base) -> None:
    registra("\n== S3 superfície no desenho (etapas; undo depois da etapa 1)")
    for caso in ("C1", "P6"):
        registra(f"\n-- caso {caso}")
        novo(base)
        roda(base, f"S3 {caso} etapa 1", f"TRS_SONDA_CAVA_SUP_{caso}_1", prazo=PRAZO_S3)
        conta_aecc(base, f"{caso} após etapa 1")
        desfeito = base.pede(f"undo {caso} após etapa 1", {"op": "undo"}, prazo=PRAZO_S3)
        registra(f"   undo {caso}: total={desfeito.get('total')}")
        conta_aecc(base, f"{caso} após undo")
        roda(base, f"S3 {caso} etapa 1 (refeita)", f"TRS_SONDA_CAVA_SUP_{caso}_1", prazo=PRAZO_S3)
        roda(base, f"S3 {caso} etapa 2 (mesmo nome)", f"TRS_SONDA_CAVA_SUP_{caso}_2",
             prazo=PRAZO_S3)
        conta_aecc(base, f"{caso} após etapa 2")
        roda(base, f"S3 {caso} etapa 3 (remove handle)", f"TRS_SONDA_CAVA_SUP_{caso}_3",
             prazo=PRAZO_S3)
        conta_aecc(base, f"{caso} após etapa 3")
        roda(base, f"S3 {caso} etapa 4 (terreno final)", f"TRS_SONDA_CAVA_SUP_{caso}_4",
             prazo=PRAZO_S3)
        conta_aecc(base, f"{caso} após etapa 4")


def s4(base: Base) -> None:
    registra("\n== S4 selecionar linhas (selection e entity)")
    novo(base)
    cria_entidades(base)
    d1, d2, d3 = h("(d1) Line"), h("(d2) Line"), h("(d3) Line")
    inicia(base, "TRS_SONDA_CAVA_LINHAS")
    entrada(base, "input selection [d1,d2,d3]", kind="selection", handles=[d1, d2, d3])
    estado(base, "state após selection")
    entrada(base, "input enter (fim da S4 rodada 1)", kind="enter")
    time.sleep(1)
    mostra_novas(base, "S4 rodada 1: FIM")
    registra("\n-- S4 rodada 2: selection em partes, ordem d3,d1,d2, e entity")
    novo(base)
    cria_entidades(base)  # o new apaga o desenho: os handles são de novo
    d1, d2, d3 = h("(d1) Line"), h("(d2) Line"), h("(d3) Line")
    inicia(base, "TRS_SONDA_CAVA_LINHAS")
    entrada(base, "input selection [d2]", kind="selection", handles=[d2])
    entrada(base, "input selection [d3,d1]", kind="selection", handles=[d3, d1])
    entrada(base, "input entity d1", kind="entity", handle=d1, point=[5.0, 50.0, 0.0])
    estado(base, "state após entity")
    entrada(base, "input enter (fim da S4 rodada 2)", kind="enter")
    time.sleep(1)
    mostra_novas(base, "S4 rodada 2: FIM")
    # A rodada 2 pode ter terminado no entity, sem FIM: descarrega o que ficou guardado.
    roda(base, "S4 rodada 2: descarrega eventos", "TRS_SONDA_CAVA_FIM")


CASOS_MALHA = ("M1", "M2", "M3", "M4", "M5", "M6", "M7", "M8", "M9", "P6")


def malhas(base: Base, diagnostico: list[str]) -> None:
    """D0b: para cada caso, escavação e terreno final em comandos separados (cada um num desenho
    novo). ``diagnostico`` traz alvos ``CASO_ESC`` ou ``CASO_TF`` para o diagnóstico da malha."""
    registra("\n== D0b quais malhas a base aceita (escavação; terreno final em comando separado)")
    for caso in CASOS_MALHA:
        registra(f"\n-- caso {caso}")
        novo(base)
        roda(base, f"{caso} escavação", f"TRS_SONDA_CAVA_MALHA_{caso}", prazo=PRAZO_S3)
        roda(base, f"{caso} terreno final", f"TRS_SONDA_CAVA_MALHA_{caso}_TF", prazo=PRAZO_S3)
    if diagnostico:
        registra("\n== D0b diagnóstico da malha (só lê o LandXML; não importa)")
        for alvo in diagnostico:
            roda(base, f"DIAG {alvo}", f"TRS_SONDA_CAVA_DIAG_{alvo}", prazo=PRAZO_S3)


def rodar(bin_base: Path, lib: Path, tempo: float, so_malhas: bool,
          diagnostico: list[str]) -> bool:
    """Roda as sondas. Devolve True se a conversa com a base se perdeu."""
    interrompido = False
    with tempfile.TemporaryDirectory(prefix="trs_sondacava_") as tmp:
        base = None
        stderr_path = Path(tmp) / "stderr.txt"
        try:
            base = Base(bin_base, lib, Path(tmp), stderr_path, tempo)
            if so_malhas:
                malhas(base, diagnostico)
            else:
                s1a(base)
                s1b(base)
                s2(base)
                s3(base)
                s4(base)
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
    parser = argparse.ArgumentParser(description="Sondas D0 da Parte D (registra, não decide).")
    parser.add_argument("--bin", required=True)
    parser.add_argument("--lib", required=True)
    parser.add_argument("--saida", required=True, help="arquivo onde gravar a saída completa")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo de cada requisição comum, em segundos")
    parser.add_argument("--so-malhas", action="store_true",
                        help="D0b: só as malhas M1 a M9 (escavação e terreno final)")
    parser.add_argument("--diag", default="",
                        help="D0b: alvos do diagnóstico, separados por vírgula (ex.: M4_ESC)")
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    diagnostico = [t.strip() for t in args.diag.split(",") if t.strip()]
    for caminho in (bin_base, lib):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    try:
        interrompido = rodar(bin_base, lib, args.tempo, args.so_malhas, diagnostico)
    finally:
        Path(args.saida).write_text("\n".join(linhas_saida) + "\n", encoding="utf-8")
    return 1 if interrompido else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

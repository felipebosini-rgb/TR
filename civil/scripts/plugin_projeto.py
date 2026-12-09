#!/usr/bin/env python3
"""Integração do comando TRS_PROJETO no CAD (passo 4A): importar, exportar, mostrar e desfazer.

Sobe ``<bin> --serve`` com a biblioteca do plugin embarcada (igual a ``plugin_carga.py``) e roda
os casos C1 a C9 num ``tempfile.TemporaryDirectory``. A janela é conduzida pela automação
(``start`` com o cliente ``ci``, depois ``action plugin_dialog`` com o mesmo ``client_id``). Cada
caso imprime ``ok`` com a evidência ou ``FALHOU`` com o motivo. Sai 0 só se todos passam.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_projeto.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> [--tempo 60]

Só biblioteca padrão. Código de saída 1 também quando a conversa com a base se perde (sem
resposta no prazo, processo que saiu). Nesse caso a saída do stderr da base vai para o terminal.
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
LANDXML_AECC = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
CLIENTE = "ci"  # dono dos comandos de janela (start e action com este client_id)
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo

TRECHO_IMPORTADO = "Projeto importado para o desenho"
TRECHO_EXPORTADO = "Projeto exportado para"
TRECHO_SEM_PROJETO = "não tem projeto TRSul"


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


def doc_id(base: Base) -> int | None:
    estado = base.pede("state (document_id)", {"op": "state"}, envelope=True) or {}
    doc = procura_chave(estado, "document_id")
    return doc if isinstance(doc, int) else None


def janela_aberta(base: Base) -> bool:
    estado = base.pede("state (janela)", {"op": "state"}, envelope=True) or {}
    return procura_chave(estado, "plugin_dialog") is not None


def historico(base: Base) -> list[str]:
    resposta = base.pede("history", {"op": "history"}, envelope=True) or {}
    return [str(e.get("text", "")) for e in resposta.get("entries", [])]


def evidencia(textos: list[str], trecho: str) -> str | None:
    """Primeira linha do ``history`` que contém ``trecho``, ou ``None``."""
    for texto in textos:
        if trecho in texto:
            return texto
    return None


def novas(antes: list[str], depois: list[str]) -> list[str]:
    """Linhas de ``depois`` que não estavam em ``antes``.

    O ``history`` da base guarda só as últimas 64 linhas e descarta as mais velhas; por isso
    procura a maior sobreposição entre o fim de ``antes`` e o começo de ``depois``.
    """
    for k in range(len(antes) + 1):
        resto = antes[k:]
        if depois[: len(resto)] == resto:
            return depois[len(resto):]
    return depois


def sucesso(resposta: dict, rotulo: str) -> None:
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} respondeu sem ok: {json.dumps(resposta, ensure_ascii=False)[:200]}")


def novo(base: Base) -> None:
    sucesso(base.pede("new", {"op": "new"}), "new")


def janela(base: Base, passos: list[str]) -> list[str]:
    """Abre TRS_PROJETO com o cliente ``ci``, manda cada ação e devolve só as linhas novas do ``history``.

    Espera 1 s depois do ``submit`` e, se o diálogo ficou aberto, cancela uma vez (como em
    ``sondas_4_0.py``), para não contaminar o caso seguinte.
    """
    antes = historico(base)
    doc = doc_id(base)
    inicio: dict = {"op": "start", "cmd": "TRS_PROJETO", "client_id": CLIENTE}
    if doc is not None:
        inicio["document_id"] = doc
    base.pede("start TRS_PROJETO", inicio, envelope=True)
    for valor in passos:
        req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
        doc = doc_id(base)
        if doc is not None:
            req["document_id"] = doc
        base.pede(f"action {valor}", req, envelope=True)
    time.sleep(1)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        req = {"op": "action", "name": "plugin_dialog", "value": "cancel", "client_id": CLIENTE}
        base.pede("action cancel (diálogo ainda aberto)", req, envelope=True)
    return textos


def limpa_comando(base: Base) -> None:
    """Cancela um comando interativo que tenha ficado ativo; a resposta não importa aqui."""
    req: dict = {"op": "cancel"}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    base.pede("cancel (limpeza)", req, envelope=True)


def importa(base: Base, caminho: Path) -> list[str]:
    return janela(base, ["acao=0", f"importar={caminho}", "submit"])


def exporta(base: Base, caminho: Path) -> list[str]:
    return janela(base, ["acao=1", f"exportar={caminho}", "submit"])


def confere_bytes(caminho: Path, esperado: Path = EXEMPLO) -> str:
    if not caminho.is_file():
        raise Falha(f"o arquivo exportado não existe: {caminho}")
    if caminho.read_bytes() != esperado.read_bytes():
        raise Falha(f"o arquivo exportado difere de {esperado.name} byte a byte")
    return f"bytes iguais a {esperado.name} ({esperado.stat().st_size} bytes)"


def exige(textos: list[str], trecho: str) -> str:
    achado = evidencia(textos, trecho)
    if achado is None:
        raise Falha(f"o history não mostrou «{trecho}»")
    return achado


def c1(base: Base, tmp: Path) -> str:
    novo(base)
    textos = importa(base, EXEMPLO)
    return exige(textos, TRECHO_IMPORTADO)


def c2(base: Base, tmp: Path) -> str:
    dwg = tmp / "a.dwg"
    sucesso(base.pede("save a.dwg", {"op": "save", "path": str(dwg)}), "save")
    novo(base)  # esvazia o desenho (a base não tem op "close")
    sucesso(base.pede("open a.dwg", {"op": "open", "path": str(dwg)}), "open")
    saida = tmp / "saida.txt"
    textos = exporta(base, saida)
    exige(textos, TRECHO_EXPORTADO)
    return confere_bytes(saida)


def c3(base: Base, tmp: Path) -> str:
    revisto = tmp / "revisto.txt"
    revisto.write_bytes(EXEMPLO.read_bytes() + "# revisão C3\n".encode("utf-8"))
    exige(importa(base, revisto), TRECHO_IMPORTADO)
    saida = tmp / "saida3.txt"
    exige(exporta(base, saida), TRECHO_EXPORTADO)
    return f"a atualização trocou o conteúdo; {confere_bytes(saida, revisto)}"


def c4(base: Base, tmp: Path) -> str:
    textos = janela(base, ["acao=2", "submit"])
    return exige(textos, "superficie.terreno = TOPOGRAFIA")


def c5(base: Base, tmp: Path) -> str:
    novo(base)
    ruim = tmp / "ruim.txt"
    ruim.write_text("chave_errada = 1\n", encoding="utf-8")
    textos = importa(base, ruim)
    motivo = exige(textos, "projeto.txt inválido")
    textos = exporta(base, tmp / "nao_deve_existir.txt")
    exige(textos, TRECHO_SEM_PROJETO)
    if (tmp / "nao_deve_existir.txt").exists():
        raise Falha("o projeto inválido foi gravado: o exportar criou o arquivo")
    return motivo


def c6(base: Base, tmp: Path) -> str:
    novo(base)
    exige(importa(base, EXEMPLO), TRECHO_IMPORTADO)
    sucesso(base.pede("undo", {"op": "undo"}), "undo")
    saida = tmp / "depois_do_desfazer.txt"
    textos = exporta(base, saida)
    if saida.exists():
        raise Falha("o desfazer não tirou o projeto: o exportar gravou o arquivo")
    return exige(textos, TRECHO_SEM_PROJETO)


def c7(base: Base, tmp: Path) -> str:
    novo(base)
    run = base.pede("run LANDXMLIMPORT",
                    {"op": "run", "cmd": f"LANDXMLIMPORT {LANDXML_AECC}"})
    if run.get("ok") is not True:
        raise Falha(f"LANDXMLIMPORT falhou: {json.dumps(run, ensure_ascii=False)[:200]}")
    time.sleep(2)
    textos = importa(base, EXEMPLO)
    motivo = exige(textos, "objetos do Civil 3D (AECC)")
    saida = tmp / "c7.txt"
    exige(exporta(base, saida), TRECHO_SEM_PROJETO)
    if saida.exists():
        raise Falha("a recusa AECC gravou o projeto no desenho")
    return motivo


def c8(base: Base, tmp: Path) -> str:
    antes = historico(base)
    base.pede("run TRS_PROJETO_EXECUTAR", {"op": "run", "cmd": "TRS_PROJETO_EXECUTAR"})
    time.sleep(1)
    return exige(novas(antes, historico(base)), "é interno")


def c9(base: Base, tmp: Path) -> str:
    novo(base)
    pasta = tmp / "pasta com espaço"
    pasta.mkdir()
    entrada = pasta / "projeto.txt"
    entrada.write_bytes(EXEMPLO.read_bytes())
    exige(importa(base, entrada), TRECHO_IMPORTADO)
    saida = pasta / "saída.txt"
    exige(exporta(base, saida), TRECHO_EXPORTADO)
    return f"caminho com espaço e acento; {confere_bytes(saida)}"


CASOS: list[tuple[str, str, Callable[[Base, Path], str]]] = [
    ("C1", "new; importar o exemplo", c1),
    ("C2", "salvar, novo, abrir; exportar bytes iguais", c2),
    ("C3", "importar outro conteúdo (atualização) e exportar", c3),
    ("C4", "mostrar o projeto do desenho", c4),
    ("C5", "importar inválido e exportar sem projeto", c5),
    ("C6", "importar, desfazer, exportar sem projeto", c6),
    ("C7", "desenho com AECC: importação recusada", c7),
    ("C8", "TRS_PROJETO_EXECUTAR sem pedido", c8),
    ("C9", "caminho com espaço: importar e exportar", c9),
]


def rodar(bin_base: Path, lib: Path, tempo: float) -> int:
    """Roda os casos. Devolve 0 se todos passam, 1 se algum falhou ou a conversa se perdeu."""
    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trs_projeto_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        base = None
        try:
            base = Base(bin_base, lib, tmp, stderr_path, tempo)
            for codigo, descricao, caso in CASOS:
                limpa_comando(base)
                try:
                    detalhe = caso(base, tmp)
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
    parser = argparse.ArgumentParser(description="Integração do TRS_PROJETO no CAD (passo 4A).")
    parser.add_argument("--bin", required=True, help="executável da base (OpenCADStudio)")
    parser.add_argument("--lib", required=True, help="biblioteca libtrsul_civil_plugin.so")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo por resposta da base, em segundos (padrão 60)")
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    for caminho in (bin_base, lib, EXEMPLO, LANDXML_AECC):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    return rodar(bin_base, lib, args.tempo)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

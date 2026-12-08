#!/usr/bin/env python3
"""Carga do plugin civil no CAD (passo 4.0): prova que a base carrega a biblioteca.

Monta uma pasta temporária de plugin embarcado (``plugins/br.trsul.civil/`` com o
``plugin.toml`` da crate e a biblioteca), sobe ``<bin> --serve`` com
``OCS_BUNDLED_PLUGINS_DIR`` apontando para ela, executa ``TRS_VERSAO`` e confere o
``history``. Passa se aparecer ``TRSul civil <versão> (API <api>)`` com a versão e a
API do ``plugin.toml``.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_carga.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> [--tempo 60]

Código de saída 0 se carregou; 1 se o processo morreu, uma resposta passou do
``--tempo`` ou o texto não apareceu (nesse caso mostra as últimas 30 linhas do stderr
da base). Só biblioteca padrão. Mensagens em português.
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
import tomllib
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
PRAZO_ENCERRAR = 10  # s: depois do stdin fechado, a base tem esse tempo para sair


class ErroCarga(Exception):
    """Falha da carga, com mensagem já em português."""


class Servidor:
    """Um processo ``--serve``: uma requisição JSON por linha, uma resposta por linha."""

    def __init__(self, comando: list[str], env: dict[str, str], stderr: Path, tempo: float):
        self.tempo = tempo
        self._stderr = open(stderr, "w", encoding="utf-8")
        self._proc = subprocess.Popen(
            comando, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self._stderr,
            env=env, text=True, encoding="utf-8", errors="replace")
        self._fila: queue.Queue[str | None] = queue.Queue()
        threading.Thread(target=self._ler, daemon=True).start()
        self._contador = 0

    def _ler(self) -> None:
        assert self._proc.stdout is not None
        for linha in self._proc.stdout:
            self._fila.put(linha)
        self._fila.put(None)  # fim do stdout: o processo saiu

    def _proxima_linha(self, operacao: str) -> str:
        try:
            linha = self._fila.get(timeout=self.tempo)
        except queue.Empty:
            raise ErroCarga(
                f"a base não respondeu em {self.tempo:g} s à operação {operacao} (prazo --tempo)")
        if linha is None:
            codigo = self._proc.poll()
            raise ErroCarga(f"o processo da base terminou (código {codigo}) na operação {operacao}")
        return linha

    def envia(self, requisicao: dict, envelope: bool = False) -> dict:
        """Envia uma requisição e devolve a resposta.

        Sem envelope por padrão (caminho ``automation_op_inner``, igual ao ``t5.py``); ``history``
        e ``state`` exigem envelope (``envelope=True``, acrescenta ``protocol`` e ``request_id``).
        """
        if envelope:
            self._contador += 1
            requisicao = {"protocol": 1, "request_id": f"c{self._contador}", **requisicao}
        assert self._proc.stdin is not None
        try:
            self._proc.stdin.write(json.dumps(requisicao) + "\n")
            self._proc.stdin.flush()
        except (BrokenPipeError, OSError):
            raise ErroCarga(f"não foi possível enviar {requisicao.get('op')}: a base já saiu")
        resposta = self._proxima_linha(str(requisicao.get("op")))
        try:
            return json.loads(resposta)
        except json.JSONDecodeError:
            raise ErroCarga(f"resposta da base não é JSON: {resposta.strip()[:200]}")

    def inicia(self) -> None:
        """Lê e descarta o cabeçalho da primeira linha do stdout."""
        self._proxima_linha("cabeçalho")

    def fecha(self) -> None:
        """Fecha o stdin e espera; mata o processo se não sair em 10 s."""
        try:
            if self._proc.stdin is not None:
                self._proc.stdin.close()
        except OSError:
            pass
        try:
            self._proc.wait(timeout=PRAZO_ENCERRAR)
        except subprocess.TimeoutExpired:
            self._proc.kill()
            self._proc.wait()
        self._stderr.close()


def esperado_do_manifesto() -> str:
    """Texto que o ``TRS_VERSAO`` deve mostrar, montado a partir do ``plugin.toml``."""
    with open(PLUGIN_TOML, "rb") as f:
        meta = tomllib.load(f)
    return f"TRSul civil {meta['plugin']['version']} (API {meta['opencad']['api_version']})"


def procura_no_historico(servidor: Servidor, esperado: str, tempo: float) -> str:
    """Relê o ``history`` até achar ``esperado`` ou esgotar ``tempo``. Devolve a entrada."""
    prazo = time.monotonic() + tempo
    while True:
        historico = servidor.envia({"op": "history"}, envelope=True)
        for entrada in historico.get("entries", []):
            texto = str(entrada.get("text", ""))
            if esperado in texto:
                return texto
        if time.monotonic() >= prazo:
            raise ErroCarga(f"o history não mostrou '{esperado}' em {tempo:g} s")
        time.sleep(1)


def carregar(bin_base: Path, lib: Path, tempo: float) -> str:
    """Faz a carga inteira; devolve o texto que apareceu no history. Levanta ``ErroCarga``."""
    esperado = esperado_do_manifesto()
    with tempfile.TemporaryDirectory(prefix="trs_carga_") as tmp:
        tmp_path = Path(tmp)
        pasta = tmp_path / "plugins" / "br.trsul.civil"
        pasta.mkdir(parents=True)
        shutil.copyfile(PLUGIN_TOML, pasta / "plugin.toml")
        shutil.copyfile(lib, pasta / lib.name)
        home = tmp_path / "home"
        home.mkdir()
        env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(home / ".config"),
                   OCS_BUNDLED_PLUGINS_DIR=str(tmp_path / "plugins"))
        stderr = tmp_path / "stderr.txt"
        servidor = Servidor([str(bin_base), "--serve"], env, stderr, tempo)
        try:
            servidor.inicia()
            servidor.envia({"op": "new"})
            servidor.envia({"op": "run", "cmd": "TRS_VERSAO"})
            return procura_no_historico(servidor, esperado, tempo)
        except ErroCarga:
            servidor.fecha()
            ultimas = stderr.read_text(encoding="utf-8", errors="replace").splitlines()[-30:]
            print("--- últimas 30 linhas do stderr da base ---", file=sys.stderr)
            for linha in ultimas:
                print(linha, file=sys.stderr)
            raise
        finally:
            servidor.fecha()


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Carga do plugin civil no CAD (passo 4.0).")
    parser.add_argument("--bin", required=True, help="executável da base (OpenCADStudio)")
    parser.add_argument("--lib", required=True, help="biblioteca libtrsul_civil_plugin.so")
    parser.add_argument("--tempo", type=float, default=60.0,
                        help="prazo por resposta, em segundos (padrão 60)")
    args = parser.parse_args(argv[1:])
    bin_base = Path(args.bin)
    lib = Path(args.lib)
    if not bin_base.is_file():
        print(f"ERRO: executável da base não encontrado: {bin_base}", file=sys.stderr)
        return 1
    if not lib.is_file():
        print(f"ERRO: biblioteca do plugin não encontrada: {lib}", file=sys.stderr)
        return 1
    try:
        texto = carregar(bin_base, lib, args.tempo)
    except ErroCarga as erro:
        print(f"FALHA na carga do plugin: {erro}", file=sys.stderr)
        return 1
    print(f"plugin: carregou ({texto.strip()})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

#!/usr/bin/env python3
"""Sondas da Parte 0 do passo 4C: sobe ``<bin> --serve`` com a biblioteca das sondas e registra.

Roda S1 (XDATA em lote, um registro por tipo de entidade), S2 (caminho do documento, num desenho
novo e de novo depois de salvar num arquivo da pasta temporária) e S3 (faces em lote, 2000 e
20000, com os tempos de cada etapa e os tempos de fora: comando inteiro e um ``undo`` logo depois).

O roteiro NÃO decide passa/falha: imprime cada requisição, a resposta JSON completa, o tempo e as
linhas ``TRS_SONDA`` que o plugin pôs no ``history``. Sai 0 se chegou ao fim; sai 1 se a conversa
com a base se perdeu (a saída parcial fica gravada).

Roda com a biblioteca compilada com ``--features sondas`` (``CARGO_TARGET_DIR`` à parte)::

    python3 -I scripts/sondas_4c.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --saida <arquivo.txt> [--tempo 60]

Só biblioteca padrão. O protocolo (envelope ``protocol``/``request_id`` em ``state``, ``history``,
``start`` e ``action``) segue o de ``sondas_4_0.py``; ``new``, ``run``, ``save`` e ``undo`` vão sem envelope.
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
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
PRAZO_PADRAO = 60.0
PRAZO_S3 = 900.0  # 20000 faces em lotes e o undo podem passar de um minuto
PRAZO_ENCERRAR = 10
SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo
linhas_saida: list[str] = []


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
        self.tempo = tempo  # prazo das requisições comuns
        self.stderr_path = stderr_path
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

    def pede(self, rotulo: str, req: dict, envelope: bool = False,
             prazo: float | None = None) -> dict:
        """Envia ``req``, imprime a resposta completa e o tempo; devolve a resposta JSON.

        Com ``envelope=True`` acrescenta ``protocol`` e ``request_id``. Conversa perdida (erro ao
        enviar, processo que saiu, prazo estourado) levanta ``Interrompido``. Linha que não é JSON
        é registrada e a próxima é lida, dentro do prazo que sobra. ``prazo`` None = o do roteiro.
        """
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


def historico(base: Base) -> list[str]:
    resposta = base.pede("history", {"op": "history"}, envelope=True)
    return [str(e.get("text", "")) for e in resposta.get("entries", [])]


def novo(base: Base) -> None:
    base.pede("new", {"op": "new"})


def roda(base: Base, rotulo: str, comando: str,
         prazo: float | None = None) -> tuple[dict, float]:
    """``run`` do comando; depois, as linhas novas do ``history`` que começam por ``TRS_SONDA``.

    Devolve a resposta e o tempo só da requisição ``run`` (sem os ``history`` em volta).
    """
    antes = historico(base)
    inicio = time.monotonic()
    resposta = base.pede(f"run {rotulo}", {"op": "run", "cmd": comando}, prazo=prazo)
    gasto = time.monotonic() - inicio
    time.sleep(0.5)  # o history pode trazer a última mensagem um pouco depois da resposta
    textos = novas(antes, historico(base))
    registra(f"   linhas TRS_SONDA do history ({rotulo}):")
    # O history guarda a mensagem com um prefixo de ícone ("ⓘ "): corta do marcador em diante.
    achadas = [t[t.index("TRS_SONDA "):] for t in textos if "TRS_SONDA " in t]
    for texto in achadas:
        registra(f"   {texto}")
    if not achadas:
        registra("   (nenhuma)")
    return resposta, gasto


def sonda_xdata_lote(base: Base) -> None:
    registra("\n== S1 TRS_SONDA_XDATA_LOTE")
    novo(base)
    roda(base, "S1", "TRS_SONDA_XDATA_LOTE")


def sonda_caminho(base: Base, tmp: Path) -> None:
    registra("\n== S2 TRS_SONDA_CAMINHO")
    novo(base)
    roda(base, "S2 desenho novo", "TRS_SONDA_CAMINHO")
    salvo = tmp / "sonda-s2.dwg"
    base.pede("save (S2)", {"op": "save", "path": str(salvo)})
    registra(f"   arquivo salvo existe: {salvo.is_file()}")
    roda(base, "S2 depois de salvar", "TRS_SONDA_CAMINHO")


def sonda_faces(base: Base, n: int, comando: str) -> None:
    registra(f"\n== S3 {comando} (N={n})")
    novo(base)
    resposta, fora_comando = roda(base, f"S3 N={n}", comando, prazo=PRAZO_S3)
    fora_comando *= 1000.0
    registra(f"TRS_SONDA S3 N={n} fora_comando_total={fora_comando:.3f}")
    registra(f"TRS_SONDA S3 N={n} roteiro_entidades_apos_comando={resposta.get('entities')} "
             f"added={resposta.get('added')}")
    inicio = time.monotonic()
    desfeito = base.pede("undo (S3)", {"op": "undo"}, prazo=PRAZO_S3)
    fora_undo = (time.monotonic() - inicio) * 1000.0
    registra(f"TRS_SONDA S3 N={n} fora_undo={fora_undo:.3f}")
    registra(f"TRS_SONDA S3 N={n} roteiro_entidades_apos_undo={desfeito.get('total')}")


def rodar(bin_base: Path, lib: Path, tempo: float) -> bool:
    """Roda as sondas. Devolve True se a conversa com a base se perdeu."""
    interrompido = False
    with tempfile.TemporaryDirectory(prefix="trs_sonda4c_") as tmp:
        base = None
        stderr_path = Path(tmp) / "stderr.txt"
        try:
            base = Base(bin_base, lib, Path(tmp), stderr_path, tempo)
            sonda_xdata_lote(base)
            sonda_caminho(base, Path(tmp))
            sonda_faces(base, 2000, "TRS_SONDA_FACES_2000")
            sonda_faces(base, 20000, "TRS_SONDA_FACES_20000")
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
    parser = argparse.ArgumentParser(description="Sondas da Parte 0 do passo 4C (registra, não decide).")
    parser.add_argument("--bin", required=True)
    parser.add_argument("--lib", required=True)
    parser.add_argument("--saida", required=True, help="arquivo onde gravar a saída completa")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo de cada requisição comum, em segundos")
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    for caminho in (bin_base, lib):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    try:
        interrompido = rodar(bin_base, lib, args.tempo)
    finally:
        Path(args.saida).write_text("\n".join(linhas_saida) + "\n", encoding="utf-8")
    return 1 if interrompido else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

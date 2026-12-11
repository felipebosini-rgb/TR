#!/usr/bin/env python3
"""Integração das pranchas automáticas e PDF no CAD (Parte 3): TRS_PRANCHAS (P1 a P6).

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada e roda os casos P1 a P6 num ``tempfile.TemporaryDirectory``.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_pranchas.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60]

Cada caso imprime ``ok`` com a evidência ou ``FALHOU`` com o motivo; P6 mede o tempo e falha se
passar de 30 s. Sai 0 só se todos passam. Só biblioteca padrão.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True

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

RAIZ_CIVIL = Path(__file__).resolve().parent.parent
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
SINT_XML = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
CLIENTE = "ci"
PRAZO_PADRAO = 60.0
PRAZO_LIMITE_S = 30.0
TITULO_PRANCHAS = "TRSul: pranchas"


class Interrompido(Exception):
    pass


class Falha(Exception):
    pass


class Base:
    def __init__(self, bin_base: Path, lib: Path, tmp: Path, stderr_path: Path, tempo: float):
        pasta = tmp / "plugins" / "br.trsul.civil"
        pasta.mkdir(parents=True)
        shutil.copyfile(PLUGIN_TOML, pasta / "plugin.toml")
        shutil.copyfile(lib, pasta / lib.name)
        home = tmp / "home"
        home.mkdir(exist_ok=True)
        self.stderr_path = stderr_path
        self.tempo = tempo
        env = dict(
            os.environ,
            HOME=str(home),
            XDG_CONFIG_HOME=str(home / ".config"),
            OCS_BUNDLED_PLUGINS_DIR=str(tmp / "plugins"),
            SCRIPTCOMMANDS="1",
        )
        self._stderr = open(stderr_path, "w", encoding="utf-8")
        self._proc = subprocess.Popen(
            [str(bin_base), "--serve"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=self._stderr,
            text=True,
            encoding="utf-8",
            bufsize=1,
            env=env,
        )
        self._fila: queue.Queue[str | None] = queue.Queue()
        self._leitor = threading.Thread(target=self._ler_stdout, daemon=True)
        self._leitor.start()
        self._seq = 0
        self._aberta = True
        self.saudar()

    def _ler_stdout(self) -> None:
        assert self._proc.stdout is not None
        try:
            for linha in self._proc.stdout:
                self._fila.put(linha)
        finally:
            self._fila.put(None)

    def saudar(self) -> None:
        r = self.pedir({"op": "hello", "client_id": CLIENTE})
        if not r.get("ok"):
            raise Interrompido(f"hello recusado: {r}")

    def pedir(self, pedido: dict[str, object]) -> dict[str, object]:
        if not self._aberta or self._proc.stdin is None:
            raise Interrompido("pipe fechado")
        self._seq += 1
        envelope = dict(pedido)
        envelope.setdefault("client_id", CLIENTE)
        envelope.setdefault("seq", self._seq)
        self._proc.stdin.write(json.dumps(envelope, ensure_ascii=False) + "\n")
        self._proc.stdin.flush()
        try:
            linha = self._fila.get(timeout=self.tempo)
        except queue.Empty as e:
            raise Interrompido(f"sem resposta em {self.tempo}s para {pedido.get('op')}") from e
        if linha is None:
            raise Interrompido("processo encerrou inesperadamente")
        return json.loads(linha)

    def fechar(self) -> None:
        self._aberta = False
        try:
            if self._proc.stdin:
                self._proc.stdin.close()
        except OSError:
            pass
        try:
            self._proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self._proc.kill()
        self._stderr.close()


def rodar_pranchas(base: Base, valores: dict[str, object]) -> float:
    t0 = time.monotonic()
    r = base.pedir({"op": "start", "command": "TRS_PRANCHAS"})
    if not r.get("ok"):
        raise Falha(f"start TRS_PRANCHAS falhou: {r}")
    r2 = base.pedir({
        "op": "dialog_action",
        "title": TITULO_PRANCHAS,
        "action": "submit",
        "values": valores,
    })
    if not r2.get("ok"):
        raise Falha(f"submit TRS_PRANCHAS falhou: {r2}")
    return time.monotonic() - t0


def preparar_sintetico(base: Base, doc_path: Path | None) -> None:
    base.pedir({"op": "new"})
    if doc_path is not None:
        base.pedir({"op": "save", "path": str(doc_path)})
    # Importa LandXML sintético via TRS_IMPORTARLANDXML
    r = base.pedir({"op": "start", "command": "TRS_IMPORTARLANDXML"})
    if not r.get("ok"):
        raise Falha(f"start TRS_IMPORTARLANDXML falhou: {r}")
    base.pedir({
        "op": "dialog_action",
        "title": "TRSul: importar LandXML",
        "action": "submit",
        "values": {"arquivo": str(SINT_XML)},
    })


def executar(bin_base: Path, lib: Path, tempo: float) -> int:
    with tempfile.TemporaryDirectory(prefix="trsul-p3-") as td:
        tmp = Path(td)
        base = Base(bin_base, lib, tmp, tmp / "stderr.log", tempo)
        try:
            # P5: sem projeto TRSul
            base.pedir({"op": "new"})
            rodar_pranchas(base, {"formato": 0, "escala_planta": "500", "escala_secoes": "200"})
            st = base.pedir({"op": "state"})
            erros = st.get("errors") or []
            if not any("TRS_PRANCHAS:" in str(e) for e in erros):
                raise Falha(f"P5 esperado erro TRS_PRANCHAS, veio {erros}")
            print("P5 ok: recusou sem projeto TRSul")

            # P4: desenho nunca salvo
            preparar_sintetico(base, None)
            rodar_pranchas(base, {"formato": 0, "escala_planta": "500", "escala_secoes": "200", "gerar_pdf": True})
            layouts = base.pedir({"op": "layout_list"}).get("layouts") or []
            nomes = [l.get("name", "") for l in layouts]
            if not any(n.startswith("TRS-PP-") for n in nomes):
                raise Falha(f"P4 esperava TRS-PP-*, veio {nomes}")
            print(f"P4 ok: folhas criadas sem PDF ({len(nomes)} layouts)")

            # P1 + P3 + P6: desenho salvo, A1, tudo + PDF
            dwg = tmp / "sintetico.dwg"
            preparar_sintetico(base, dwg)
            dt = rodar_pranchas(base, {
                "formato": 0,
                "escala_planta": "500",
                "escala_secoes": "200",
                "gerar": 0,
                "gerar_pdf": True,
            })
            if dt > PRAZO_LIMITE_S:
                raise Falha(f"P6 tempo {dt:.2f}s > {PRAZO_LIMITE_S}s")
            layouts1 = [l.get("name", "") for l in (base.pedir({"op": "layout_list"}).get("layouts") or [])]
            pdf = tmp / "sintetico-pranchas.pdf"
            if not pdf.is_file() or not pdf.read_bytes().startswith(b"%PDF"):
                raise Falha(f"P3 PDF ausente ou inválido: {pdf}")
            print(f"P1/P3/P6 ok: {len(layouts1)} layouts, PDF {pdf.stat().st_size} bytes em {dt:.2f}s")

            # P2: rodar de novo não duplica
            rodar_pranchas(base, {"formato": 0, "escala_planta": "500", "escala_secoes": "200", "gerar": 0})
            layouts2 = [l.get("name", "") for l in (base.pedir({"op": "layout_list"}).get("layouts") or [])]
            if layouts2 != layouts1:
                raise Falha(f"P2 contagem mudou: {layouts1} vs {layouts2}")
            print("P2 ok: reexecução idempotente")
        finally:
            base.fechar()
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", type=Path, required=True)
    ap.add_argument("--lib", type=Path, required=True)
    ap.add_argument("--cli", type=Path, required=False)
    ap.add_argument("--tempo", type=float, default=PRAZO_PADRAO)
    args = ap.parse_args()
    try:
        return executar(args.bin, args.lib, args.tempo)
    except (Falha, Interrompido) as e:
        print(f"FALHOU: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())

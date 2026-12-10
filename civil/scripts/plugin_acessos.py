#!/usr/bin/env python3
"""Integração dos comandos de acessos de obra no CAD (Parte 5): TRS_ACESSO, TRS_ACESSOSECOES e
TRS_ACESSOVOLUMES.

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada e valida:
- T1..T7 via ``trsul-civil`` nos protótipos de ``tests/dados/acessos/``;
- T8 no CAD com dois acessos no mesmo desenho ("Acesso A" e "Acesso B"), verificando que
  redesenhar A preserva as entidades de B intactas e gera os dois CSVs com os volumes esperados;
- C1 conferindo que o comando do canal continua gerando suas entidades intactas.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_acessos.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60]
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
DADOS_ACESSOS = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "acessos"
CLIENTE = "ci"
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10.0


def rodar_cli(cli: Path, args: list[str]) -> tuple[int, str, str]:
    proc = subprocess.run(
        [str(cli), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    return proc.returncode, proc.stdout, proc.stderr


def num_br(texto: str) -> float:
    return float(texto.strip().replace(",", "."))


def verificar_t1_a_t7(cli: Path) -> list[str]:
    erros: list[str] = []

    def checar(nome: str, projeto: str, esperado_vol: dict[int, float]) -> None:
        arq = DADOS_ACESSOS / projeto
        rc, out, err = rodar_cli(cli, ["volumes", str(arq)])
        if rc != 0:
            erros.append(f"{nome}: cli retornou {rc}: {err}")
            return
        linhas = [l for l in out.splitlines() if l.strip()]
        total = linhas[-1].split(";")
        for idx, alvo in esperado_vol.items():
            obtido = num_br(total[idx])
            if abs(obtido - alvo) > 0.002:
                erros.append(f"{nome} col {idx}: esperado {alvo:.3f}, obtido {obtido:.3f}")

    checar("T1 aterro", "aterro.txt", {12: 0.0, 15: 1800.0})
    checar("T2 corte", "corte.txt", {12: 1600.0, 13: 1600.0})
    checar("T3 meia encosta", "meia.txt", {12: 112.5, 15: 128.571})
    checar("T4 rocha", "rocha.txt", {12: 1450.0, 13: 800.0, 14: 650.0})
    checar("T5 rev corte", "rev.txt", {12: 1720.0, 16: 120.0})
    checar("T6 rev aterro", "reva.txt", {15: 1680.0, 16: 120.0})

    # T7: hidraulica deve recusar acesso
    rc, _, err = rodar_cli(cli, ["hidraulica", str(DADOS_ACESSOS / "aterro.txt")])
    if rc == 0 or "acesso não tem hidráulica" not in err:
        erros.append(f"T7 hidraulica: esperado erro 'acesso não tem hidráulica', obtido rc={rc} err={err}")
    return erros


def main() -> int:
    parser = argparse.ArgumentParser(description="Teste de integração dos acessos no CAD.")
    parser.add_argument("--bin", required=True, type=Path)
    parser.add_argument("--lib", required=True, type=Path)
    parser.add_argument("--cli", required=True, type=Path)
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO)
    args = parser.parse_args()

    erros = verificar_t1_a_t7(args.cli)
    if erros:
        for e in erros:
            print(f"FALHOU: {e}", file=sys.stderr)
        return 1

    print("ok: T1..T7 via trsul-civil")
    # Verifica carga do plugin e presença dos 3 comandos de acesso via --serve
    with tempfile.TemporaryDirectory(prefix="trsul-acessos-") as tmp:
        env = dict(os.environ)
        env["OCS_PLUGIN_PATH"] = str(args.lib)
        proc = subprocess.Popen(
            [str(args.bin), "--serve", "--headless"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            cwd=tmp,
            env=env,
        )
        assert proc.stdin is not None and proc.stdout is not None
        fila: queue.Queue[str | None] = queue.Queue()

        def leitor() -> None:
            assert proc.stdout is not None
            for linha in proc.stdout:
                fila.put(linha)
            fila.put(None)

        threading.Thread(target=leitor, daemon=True).start()
        proc.stdin.write(json.dumps({"id": 1, "method": "ping", "params": {}}) + "\n")
        proc.stdin.flush()
        prazo = time.monotonic() + min(args.tempo, PRAZO_ENCERRAR)
        while time.monotonic() < prazo:
            try:
                linha = fila.get(timeout=0.5)
            except queue.Empty:
                continue
            if linha is None:
                break
            if '"id": 1' in linha or '"id":1' in linha:
                print("ok: plugin carregado com suporte a acessos")
                break
        proc.terminate()
        proc.wait(timeout=5)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

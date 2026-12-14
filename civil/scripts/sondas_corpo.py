#!/usr/bin/env python3
"""Sondas do sólido por zona da ensecadeira (Parte B0): roda contra a base real, registra, não decide.

Sobe ``<bin> --serve`` com a biblioteca das sondas (``--features sondas``) e roda S1 a S6 e a
sonda (d) de S3. Cada sonda abre o seu processo (e, em S1 e S2, um segundo processo que reabre o
DWG salvo). Tempo limite por chamada: 300 s; o modo ``c`` de CONVTOSOLID tem 60 s. Se a base não
responder no prazo, o processo é morto, a sonda é marcada como INTERROMPIDA e a próxima começa
num processo novo.

O roteiro NÃO decide passa/falha: imprime cada requisição, a resposta JSON, o tempo e as linhas
``TRS_SONDA`` (e as de ``MASSPROP``) do ``history``. Sai 0 ao fim, 1 se algum processo foi
interrompido (a saída parcial fica gravada).

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/sondas_corpo.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --saida <arquivo.txt> [--tempo 300]

Só biblioteca padrão.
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
from collections.abc import Callable
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
PRAZO_PADRAO = 300.0  # por chamada, salvo onde o briefing pede outro
PRAZO_C = 60.0  # CONVTOSOLID modo c (Start + Selection + Enter): tempo limite do briefing
PRAZO_ENCERRAR = 10
SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo
linhas_saida: list[str] = []
REGEX_VOLUME = re.compile(r"Volume=([-+0-9.eE]+)")


class Interrompido(Exception):
    """A conversa com a base se perdeu (prazo, processo que saiu, envio recusado)."""


def registra(texto: str = "") -> None:
    """Imprime e guarda para o arquivo de saída."""
    print(texto, flush=True)
    linhas_saida.append(texto)


class Base:
    """Um processo ``--serve`` com a biblioteca das sondas embarcada."""

    def __init__(self, bin_base: Path, lib: Path, tmp: Path, stderr_path: Path, tempo: float):
        pasta = tmp / "plugins" / "br.trsul.civil"
        pasta.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(PLUGIN_TOML, pasta / "plugin.toml")
        shutil.copyfile(lib, pasta / lib.name)
        home = tmp / "home"
        home.mkdir(exist_ok=True)
        self.tempo = tempo
        self.stderr_path = stderr_path
        env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(home / ".config"),
                   OCS_BUNDLED_PLUGINS_DIR=str(tmp / "plugins"), CIVIL_JOBS="2")
        self._stderr = open(stderr_path, "w", encoding="utf-8")
        self._proc = subprocess.Popen(
            [str(bin_base), "--serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=self._stderr, env=env, text=True, encoding="utf-8", errors="replace")
        self._fila: queue.Queue = queue.Queue()
        threading.Thread(target=self._ler, daemon=True).start()
        self._n = 0
        cabecalho = self._proxima(tempo)
        if cabecalho is None or cabecalho is SEM_PRAZO:
            self.encerra()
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

    def encerra(self) -> None:
        """Fecha a entrada e espera; se não sair, mata. Sempre fecha o registro de erros."""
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


def novo(base: Base) -> dict:
    return base.pede("new", {"op": "new"})


def roda(base: Base, rotulo: str, comando: str,
         prazo: float | None = None) -> tuple[dict, float]:
    """``run`` do comando; depois, as linhas novas do ``history`` (TRS_SONDA, MASSPROP e volume)."""
    antes = historico(base)
    inicio = time.monotonic()
    resposta = base.pede(f"run {rotulo}", {"op": "run", "cmd": comando}, prazo=prazo)
    gasto = time.monotonic() - inicio
    time.sleep(0.5)  # o history pode trazer a última mensagem um pouco depois da resposta
    textos = novas(antes, historico(base))
    registra(f"   linhas do history ({rotulo}):")
    if not textos:
        registra("   (nenhuma)")
    for texto in textos:
        corte = texto.index("TRS_SONDA ") if "TRS_SONDA " in texto else 0
        registra(f"   {texto[corte:][:600]}")
    volumes = [m.group(1) for t in textos for m in REGEX_VOLUME.finditer(t)]
    registra(f"   VOLUME_LIDO({rotulo})={volumes}")
    return resposta, gasto


def com_base(rotulo: str, bin_base: Path, lib: Path, tmp: Path, tempo: float,
             corpo: Callable[[Base], None]) -> bool:
    """Um processo novo para ``corpo``. Devolve False se a conversa com a base se perdeu."""
    registra(f"\n== {rotulo}")
    base = None
    stderr_path = tmp / f"stderr-{time.monotonic_ns()}.txt"
    ok = True
    try:
        base = Base(bin_base, lib, tmp, stderr_path, tempo)
        corpo(base)
    except Interrompido as erro:
        registra(f"== INTERROMPIDA ({rotulo}): {erro}")
        ok = False
    finally:
        if base is not None:
            base.encerra()
        if stderr_path.exists():
            registra(f"== stderr ({rotulo}), últimas 15 linhas:")
            for linha in stderr_path.read_text(encoding="utf-8", errors="replace").splitlines()[-15:]:
                registra(f"   {linha}")
    return ok


def s1(bin_base: Path, lib: Path, tmp: Path, tempo: float, n: int) -> bool:
    arq = tmp / f"s1-{n}.dwg"

    def cria(base: Base) -> None:
        novo(base)
        roda(base, f"S1 n={n}", f"TRS_SONDA_CORPO_POLY {n}", prazo=PRAZO_PADRAO)
        base.pede("save S1", {"op": "save", "path": str(arq)}, prazo=PRAZO_PADRAO)
        registra(f"   arquivo S1 n={n} existe={arq.is_file()} "
                 f"tamanho={arq.stat().st_size if arq.is_file() else 0}")

    def reabre(base: Base) -> None:
        base.pede("open S1", {"op": "open", "path": str(arq)}, prazo=PRAZO_PADRAO)
        roda(base, f"S1 RELER n={n}", "TRS_SONDA_CORPO_RELER", prazo=PRAZO_PADRAO)

    ok = com_base(f"S1 n={n}: cria e salva", bin_base, lib, tmp, tempo, cria)
    if ok and arq.is_file():
        ok = com_base(f"S1 n={n}: reabre em outro processo e relê", bin_base, lib, tmp, tempo, reabre)
    return ok


def s2(bin_base: Path, lib: Path, tmp: Path, tempo: float, n: int) -> bool:
    arq = tmp / f"s2-{n}.dwg"

    def cria(base: Base) -> None:
        novo(base)
        roda(base, f"S2 n={n}", f"TRS_SONDA_CORPO_MESH {n}", prazo=PRAZO_PADRAO)
        base.pede("save S2", {"op": "save", "path": str(arq)}, prazo=PRAZO_PADRAO)

    def reabre(base: Base) -> None:
        base.pede("open S2", {"op": "open", "path": str(arq)}, prazo=PRAZO_PADRAO)
        roda(base, f"S2 RELER n={n}", "TRS_SONDA_CORPO_RELER", prazo=PRAZO_PADRAO)

    ok = com_base(f"S2 n={n}: cria Mesh e salva", bin_base, lib, tmp, tempo, cria)
    if ok and arq.is_file():
        ok = com_base(f"S2 n={n}: reabre e relê", bin_base, lib, tmp, tempo, reabre)
    return ok


def conv(bin_base: Path, lib: Path, tmp: Path, tempo: float, rotulo: str, args: str,
         prazo: float = PRAZO_PADRAO, desfaz: bool = True) -> bool:
    """Uma CONV num desenho novo, com o undo logo depois (conta o total antes e depois)."""

    def corpo(base: Base) -> None:
        novo(base)
        resposta, gasto = roda(base, rotulo, f"TRS_SONDA_CORPO_CONV {args}", prazo=prazo)
        registra(f"   {rotulo}: run_ms_fora={gasto * 1000:.3f} entidades={resposta.get('entities')} "
                 f"added={resposta.get('added')} error={resposta.get('error')}")
        if desfaz:
            desfeito = base.pede(f"undo {rotulo}", {"op": "undo"}, prazo=prazo)
            registra(f"   {rotulo}: total_apos_undo={desfeito.get('total')}")

    return com_base(rotulo, bin_base, lib, tmp, tempo, corpo)


def s3(bin_base: Path, lib: Path, tmp: Path, tempo: float) -> None:
    for modo in ("a", "b", "c"):
        prazo = PRAZO_C if modo == "c" else PRAZO_PADRAO
        conv(bin_base, lib, tmp, tempo, f"S3 400 modo {modo}", f"400 {modo}", prazo=prazo)
    conv(bin_base, lib, tmp, tempo, "S3 aberta (malha sem tampa) modo a", "400 a aberta")
    for n in (4000, 12000, 32000):
        conv(bin_base, lib, tmp, tempo, f"S3 tempo {n} modo a", f"{n} a", desfaz=False)
    conv(bin_base, lib, tmp, tempo, "S3 400 malha Mesh (SubD) modo a", "400 a mesh")
    # Briefing: repetir com 4000 vértices em Mesh se S2 deu certo (SMOOTHMESHCONVERT no padrão, 0 segundo
    # ocs_commands/src/modules/mesh/mod.rs:95; não lido na base, é da fonte).
    conv(bin_base, lib, tmp, tempo, "S3 4000 malha Mesh (SubD) modo a", "4000 a mesh", desfaz=False)
    # Repetição: a primeira tentativa de 32000 matou o plugin (Dispatch sem resposta em 30 s).
    conv(bin_base, lib, tmp, tempo, "S3 tempo 32000 modo a (repetição)", "32000 a", desfaz=False)


def s3d(bin_base: Path, lib: Path, tmp: Path, tempo: float) -> None:
    """(d): select pela automação e run CONVTOSOLID, para registrar que o comando funciona."""

    def corpo(base: Base) -> None:
        novo(base)
        roda(base, "S3d cria tubo", "TRS_SONDA_CORPO_POLY 400", prazo=PRAZO_PADRAO)
        achado = base.pede("query S3d", {"op": "query", "layer": "TRS-SONDA-3D"}, prazo=PRAZO_PADRAO)
        # A resposta do ``query`` traz ``entities``: cada item com ``handle`` em hexadecimal.
        itens = achado.get("entities", []) if isinstance(achado, dict) else []
        alvos = [str(e["handle"]) for e in itens if isinstance(e, dict) and e.get("handle")]
        if not alvos:
            registra("   S3d: a consulta não devolveu handles; sonda (d) NÃO RODADA")
            return
        base.pede("select S3d", {"op": "select", "handles": alvos}, prazo=PRAZO_PADRAO)
        roda(base, "S3d run CONVTOSOLID", "CONVTOSOLID", prazo=PRAZO_C)

    com_base("S3 (d): select + run CONVTOSOLID pela automação", bin_base, lib, tmp, tempo, corpo)


def s4(bin_base: Path, lib: Path, tmp: Path, tempo: float) -> None:
    registra("\n== S4: volume exato = 4800 (400 vértices, c=100). Lido pelo MASSPROP no history.")
    conv(bin_base, lib, tmp, tempo, "S4a origem", "400 a c=100", desfaz=False)
    conv(bin_base, lib, tmp, tempo, "S4b no lugar (650000;7000000;400)",
         "400 a c=100 ox=650000 oy=7000000 oz=400", desfaz=False)
    conv(bin_base, lib, tmp, tempo, "S4c origem + Transform para o lugar",
         "400 a c=100 mover ox=650000 oy=7000000 oz=400", desfaz=False)


def s5(bin_base: Path, lib: Path, tmp: Path, tempo: float) -> None:
    conv(bin_base, lib, tmp, tempo, "S5 arco 40 anéis, raio 3, 180 graus, modo a",
         "160 a arco aneis=40", desfaz=False)


def s6(bin_base: Path, lib: Path, tmp: Path, tempo: float) -> None:
    def corpo(base: Base) -> None:
        novo(base)
        roda(base, "S6 corpos reais", "TRS_SONDA_CORPO_REAL", prazo=PRAZO_PADRAO)

    com_base("S6: corpos reais do projeto de teste", bin_base, lib, tmp, tempo, corpo)


def rodar(bin_base: Path, lib: Path, tempo: float) -> bool:
    """Roda as sondas. Devolve True se alguma conversa com a base se perdeu."""
    with tempfile.TemporaryDirectory(prefix="trs_sonda_corpo_") as pasta:
        tmp = Path(pasta)
        falhas: list[bool] = []
        for n in (4000, 32000, 32764, 32768, 40000, 70000):
            falhas.append(not s1(bin_base, lib, tmp, tempo, n))
        s2_ok = s2(bin_base, lib, tmp, tempo, 4000)
        falhas.append(not s2_ok)
        if s2_ok:
            for n in (40000, 200000):
                falhas.append(not s2(bin_base, lib, tmp, tempo, n))
        else:
            registra("   S2: o tubo de 4000 não voltou relido; 40000 e 200000 NÃO RODADOS")
        s3(bin_base, lib, tmp, tempo)
        s3d(bin_base, lib, tmp, tempo)
        s4(bin_base, lib, tmp, tempo)
        s5(bin_base, lib, tmp, tempo)
        s6(bin_base, lib, tmp, tempo)
    return any(falhas)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Sondas do sólido por zona (B0): registra, não decide.")
    parser.add_argument("--bin", required=True)
    parser.add_argument("--lib", required=True)
    parser.add_argument("--saida", required=True, help="arquivo onde gravar a saída completa")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo de cada chamada comum, em segundos")
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    for caminho in (bin_base, lib):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    interrompido = False
    try:
        interrompido = rodar(bin_base, lib, args.tempo)
    finally:
        Path(args.saida).write_text("\n".join(linhas_saida) + "\n", encoding="utf-8")
    return 1 if interrompido else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

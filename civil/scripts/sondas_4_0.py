#!/usr/bin/env python3
"""Sondagens do passo 4.0: sobe ``<bin> --serve`` com a biblioteca das sondas e registra.

O roteiro NÃO decide passa/falha: imprime cada requisição, a resposta JSON completa e o
tempo. Sai 0 se chegou ao fim; sai 1 se a conversa com a base se perdeu (sem cabeçalho,
processo saiu, resposta além do prazo ou linha que não é JSON até o prazo acabar), porque
as respostas seguintes não seriam confiáveis. Nesse caso a saída parcial fica gravada.

Envelope (``protocol``/``request_id``) em ``history``, ``state``, ``start`` e nas ``action``
das janelas (com ``client_id``: a base só aceita ações do cliente que deu ``start``). ``new``,
``run``, ``cancel`` e ``query`` vão sem envelope. A ``action`` do diálogo direto (a2) segue
com a descoberta de forma de antes.

Uso (diretório atual = ``civil/``, com a biblioteca compilada com ``--features sondas``)::

    python3 -I scripts/sondas_4_0.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --saida <arquivo.txt>

Só biblioteca padrão. Carga e subprocesso iguais aos de ``plugin_carga.py`` (cópia, para
rodar com ``-I``).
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
LANDXML = "/mnt/project-files/etapa1-testes/teste_superficies.xml"
PRAZO_PADRAO = 60.0
PRAZO_DEMORA = 90.0  # o comando de demora dorme 35 s; o prazo do roteiro tem de passar disso
CLIENTE_SONDA = "sonda"  # dono dos comandos de janela (start e action com este client_id)
CLIENTE_RESERVA = "default"  # tentativa única se o "sonda" der command_busy
VALORES_A = ["s_text=texto longo", "s_number=7.5", "s_number=11", "s_checkbox=1",
             "s_choice=dois", "s_f_largura=3.25", "s_table=0,1=9"]

linhas_saida: list[str] = []
# Forma da operação ``action plugin_dialog`` que funcionou: None (ainda não sabida),
# "sem envelope" ou "com envelope". Fixada na primeira ação que der certo.
forma_acao: str | None = None


class Interrompido(Exception):
    """A conversa com a base se perdeu; as respostas seguintes não seriam confiáveis."""


def registra(texto: str = "") -> None:
    """Imprime e guarda para o arquivo de saída."""
    print(texto, flush=True)
    linhas_saida.append(texto)


class Base:
    """Um processo ``--serve`` com a biblioteca das sondas."""

    def __init__(self, bin_base: Path, lib: Path, tmp: Path, stderr_path: Path):
        pasta = tmp / "plugins" / "br.trsul.civil"
        pasta.mkdir(parents=True)
        shutil.copyfile(PLUGIN_TOML, pasta / "plugin.toml")
        shutil.copyfile(lib, pasta / lib.name)
        home = tmp / "home"
        home.mkdir(exist_ok=True)
        self.stderr_path = stderr_path
        env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(home / ".config"),
                   OCS_BUNDLED_PLUGINS_DIR=str(tmp / "plugins"),
                   TRS_SONDA_LANDXML=LANDXML)
        self._stderr = open(self.stderr_path, "w", encoding="utf-8")
        self._proc = subprocess.Popen(
            [str(bin_base), "--serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=self._stderr, env=env, text=True, encoding="utf-8", errors="replace")
        self._fila: queue.Queue[str | None] = queue.Queue()
        threading.Thread(target=self._ler, daemon=True).start()
        self._n = 0
        cabecalho = self._proxima()  # primeira linha: cabeçalho, descartado
        if cabecalho is None or cabecalho == "__PRAZO__":
            self.fecha()
            raise Interrompido("a base não mandou o cabeçalho")

    def _ler(self) -> None:
        for linha in self._proc.stdout:  # type: ignore[union-attr]
            self._fila.put(linha)
        self._fila.put(None)

    def _proxima(self, prazo: float = PRAZO_PADRAO) -> str | None:
        try:
            return self._fila.get(timeout=prazo)
        except queue.Empty:
            return "__PRAZO__"

    def pede(self, rotulo: str, req: dict, prazo: float = PRAZO_PADRAO,
             envelope: bool = False) -> dict:
        """Envia ``req``, imprime a resposta completa e o tempo; devolve a resposta.

        Sem ``envelope``, a requisição vai como veio. Com ``envelope=True``, acrescenta
        ``protocol`` e ``request_id``. Falha de conversa (erro ao enviar, processo que saiu,
        prazo estourado) é registrada e levanta ``Interrompido``. Linha que não é JSON é
        registrada e a próxima é lida, dentro do prazo que sobra.
        """
        if envelope:
            self._n += 1
            req = {"protocol": 1, "request_id": f"s{self._n}", **req}
        registra(f"\n>> [{rotulo}] {json.dumps(req, ensure_ascii=False)}")
        inicio = time.monotonic()
        try:
            self._proc.stdin.write(json.dumps(req) + "\n")  # type: ignore[union-attr]
            self._proc.stdin.flush()  # type: ignore[union-attr]
        except (BrokenPipeError, OSError) as erro:
            texto = f"ERRO ao enviar: {erro}"
            registra(f"   {texto}")
            raise Interrompido(texto) from erro
        while True:
            restante = max(prazo - (time.monotonic() - inicio), 0.0)
            linha = self._proxima(restante)
            tempo = time.monotonic() - inicio
            if linha is None:
                texto = f"o processo saiu (código {self._proc.poll()}) após {tempo:.2f} s"
                registra(f"   SEM RESPOSTA: {texto}")
                raise Interrompido(texto)
            if linha == "__PRAZO__":
                texto = f"SEM RESPOSTA em {prazo:g} s (prazo do roteiro)"
                registra(f"   {texto}")
                raise Interrompido(texto)
            registra(f"   tempo: {tempo:.2f} s")
            try:
                resposta = json.loads(linha)
            except json.JSONDecodeError:
                registra(f"   linha não JSON: {linha.strip()[:500]}")
                if time.monotonic() - inicio >= prazo:
                    texto = f"linha não JSON e prazo de {prazo:g} s esgotado"
                    raise Interrompido(texto)
                continue
            registra("   resposta: " + json.dumps(resposta, ensure_ascii=False))
            return resposta

    def fecha(self) -> None:
        try:
            self._proc.stdin.close()  # type: ignore[union-attr]
        except OSError:
            pass
        try:
            self._proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self._proc.kill()
            self._proc.wait()
        self._stderr.close()


def procura_chave(obj, chave: str):
    """Primeiro valor da chave ``chave`` em ``obj`` (em profundidade), ou ``None``."""
    if isinstance(obj, dict):
        if chave in obj:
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


def historico(base: Base) -> list[dict]:
    resposta = base.pede("history", {"op": "history"}, envelope=True) or {}
    entradas = resposta.get("entries", [])
    for e in entradas:
        registra(f"   HIST [{e.get('kind')}] {e.get('text')}")
    return entradas


def conta_superficies(base: Base, rotulo: str) -> int | None:
    time.sleep(2)  # o LANDXMLIMPORT pode terminar depois da resposta
    resposta = base.pede(f"contagem {rotulo}",
                         {"op": "query", "type": "Extended Entity", "limit": 1000}) or {}
    entidades = resposta.get("entities", [])
    n = sum(1 for e in entidades if e.get("class") == "AECC_TIN_SURFACE")
    registra(f"   superficies AECC_TIN_SURFACE: {n} (entidades estendidas lidas: {len(entidades)})")
    return n


def _sucesso(resposta: dict | None) -> bool:
    return resposta is not None and resposta.get("ok") is True


def _acao_com_envelope(base: Base, rotulo: str, valor: str) -> dict:
    """``action plugin_dialog`` com envelope; busca um ``document_id`` novo antes."""
    req: dict = {"op": "action", "name": "plugin_dialog", "value": valor}
    doc = document_id(base)
    if doc is not None:
        req["document_id"] = doc
    return base.pede(rotulo, req, envelope=True)


def acao_dialogo(base: Base, rotulo: str, valor: str) -> dict:
    """Operação ``action`` ``plugin_dialog``, descobrindo a forma na primeira ação que der certo.

    Enquanto a forma não é conhecida: tenta sem envelope; se falhar, com envelope. Depois de
    fixada, manda só nessa forma e nunca reenvia a ação na outra.
    """
    global forma_acao
    corpo = {"op": "action", "name": "plugin_dialog", "value": valor}
    if forma_acao == "sem envelope":
        return base.pede(rotulo, corpo)
    if forma_acao == "com envelope":
        return _acao_com_envelope(base, rotulo, valor)
    resposta = base.pede(f"{rotulo} (sem envelope)", corpo)
    if _sucesso(resposta):
        registra("   forma que funcionou: sem envelope")
        forma_acao = "sem envelope"
        return resposta
    resposta2 = _acao_com_envelope(base, f"{rotulo} (com envelope)", valor)
    if _sucesso(resposta2):
        registra("   forma que funcionou: com envelope (protocol/request_id/document_id)")
        forma_acao = "com envelope"
        return resposta2
    registra("   nenhuma forma funcionou nesta ação")
    return resposta2


def document_id(base: Base) -> int | None:
    estado = base.pede("state (document_id)", {"op": "state"}, envelope=True) or {}
    doc = procura_chave(estado, "document_id")
    return doc if isinstance(doc, int) else None


def estado_com_dialogo(base: Base, rotulo: str) -> bool:
    estado = base.pede(rotulo, {"op": "state"}, envelope=True) or {}
    dialogo = procura_chave(estado, "plugin_dialog")
    registra(f"   plugin_dialog no state: {json.dumps(dialogo, ensure_ascii=False)}")
    return dialogo is not None


def ocupado(resposta: dict | None) -> bool:
    """True se a base recusou porque outro cliente é dono do comando interativo."""
    if resposta is None:
        return False
    return (resposta.get("code") == "command_busy"
            or "already active" in str(resposta.get("error", "")))


def inicia_comando(base: Base, cmd: str, cliente: str) -> dict:
    """``start`` com envelope; o dono do comando passa a ser ``cliente``."""
    req: dict = {"op": "start", "cmd": cmd, "client_id": cliente}
    doc = document_id(base)
    if doc is not None:
        req["document_id"] = doc
    return base.pede(f"start {cmd} (cliente {cliente})", req, envelope=True)


def cancela_comando(base: Base, rotulo: str, cliente: str | None) -> dict:
    """``cancel`` com envelope e ``document_id`` (a base exige); ``cliente`` None = sem dono."""
    req: dict = {"op": "cancel"}
    if cliente is not None:
        req["client_id"] = cliente
    doc = document_id(base)
    if doc is not None:
        req["document_id"] = doc
    return base.pede(rotulo, req, envelope=True)


def acao_janela(base: Base, rotulo: str, valor: str, cliente: str) -> dict:
    """``action plugin_dialog`` com envelope e o mesmo ``client_id`` do ``start``."""
    req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": cliente}
    doc = document_id(base)
    if doc is not None:
        req["document_id"] = doc
    return base.pede(f"{rotulo} (cliente {cliente})", req, envelope=True)


def _executa_passos(base: Base, cmd: str, cliente: str, passos: list[tuple[str, str]],
                    espera: float, depois_espera: Callable[[], None] | None) -> bool:
    """``start``, espera, depois cada passo (rótulo, valor). False se a 1ª ação deu ``command_busy``."""
    inicia_comando(base, cmd, cliente)
    if espera:
        time.sleep(espera)
    if depois_espera is not None:
        depois_espera()
    for indice, (rotulo, valor) in enumerate(passos):
        resposta = acao_janela(base, rotulo, valor, cliente)
        if indice == 0 and ocupado(resposta):
            return False
    return True


def roteiro_janela(base: Base, cmd: str, passos: list[tuple[str, str]], espera: float = 0.0,
                   depois_espera: Callable[[], None] | None = None) -> str:
    """Abre ``cmd`` com dono ``sonda`` e manda os ``passos``. Devolve o cliente usado.

    Se a primeira ação der ``command_busy``, faz uma tentativa única com ``client_id``
    ``default``: cancela o comando do ``sonda``, ``new``, e refaz ``start`` e todos os passos.
    """
    if _executa_passos(base, cmd, CLIENTE_SONDA, passos, espera, depois_espera):
        registra(f"   cliente usado: {CLIENTE_SONDA}")
        return CLIENTE_SONDA
    registra(f"\n-- tentativa única com client_id {CLIENTE_RESERVA}: "
             f"a primeira ação deu command_busy com {CLIENTE_SONDA}")
    cancela_comando(base, "cancel (antes da tentativa de reserva)", CLIENTE_SONDA)
    base.pede("new (tentativa de reserva)", {"op": "new"})
    _executa_passos(base, cmd, CLIENTE_RESERVA, passos, espera, depois_espera)
    registra(f"   cliente usado: {CLIENTE_RESERVA}")
    return CLIENTE_RESERVA


def fecha_dialogo_aberto(base: Base, rotulo_estado: str, cliente: str) -> None:
    """Depois de um ``submit``: se o diálogo ficou aberto, registra e cancela uma vez só.

    Motivo: pela leitura da base, o diálogo é reaberto quando a resposta vira ``Dispatch``.
    Um diálogo órfão contaminaria as sondagens seguintes.
    """
    if estado_com_dialogo(base, rotulo_estado):
        acao_janela(base, "cancel (diálogo ainda aberto)", "cancel", cliente)
        estado_com_dialogo(base, "state após cancel")


def rodar(bin_base: Path, lib: Path) -> bool:
    """Roda o roteiro inteiro. Devolve True se a conversa com a base se perdeu."""
    interrompido = False
    with tempfile.TemporaryDirectory(prefix="trs_sonda_") as tmp:
        base = None
        stderr_path = Path(tmp) / "stderr.txt"
        try:
            base = Base(bin_base, lib, Path(tmp), stderr_path)
            # (c) diálogo de um controle de cada tipo
            registra("\n== (c) janela de sonda")
            base.pede("new", {"op": "new"})
            base.pede("run TRS_SONDA_JANELA", {"op": "run", "cmd": "TRS_SONDA_JANELA"})
            if estado_com_dialogo(base, "state"):
                # a base recusa start e new enquanto o comando do (c) estiver ativo
                cancela_comando(base, "cancel (fecha a janela do (c))", None)
                estado_com_dialogo(base, "state após cancel do (c)")
            # (a) prazo do diálogo e preenchimento (start com dono "sonda")
            registra("\n== (a) espera de 40 s e preenchimento")
            base.pede("new", {"op": "new"})
            passos_a = [(f"preenche {v}", v) for v in VALORES_A] + [("submit", "submit")]
            cliente = roteiro_janela(base, "TRS_SONDA_JANELA", passos_a, espera=40,
                                     depois_espera=lambda: historico(base))
            time.sleep(2)
            historico(base)
            fecha_dialogo_aberto(base, "state após submit", cliente)
            base.pede("run TRS_VERSAO", {"op": "run", "cmd": "TRS_VERSAO"})
            historico(base)
            # (a3) cancel pela janela, dono "sonda"
            registra("\n== (a3) janela cancelada pelo cliente")
            base.pede("new", {"op": "new"})
            roteiro_janela(base, "TRS_SONDA_JANELA", [("cancel", "cancel")], espera=40)
            time.sleep(2)
            historico(base)
            base.pede("run TRS_VERSAO (a3)", {"op": "run", "cmd": "TRS_VERSAO"})
            historico(base)
            # (a2) diálogo direto (show_dialog dentro de dispatch)
            registra("\n== (a2) diálogo direto")
            base.pede("run DIALOGO_DIRETO", {"op": "run", "cmd": "TRS_SONDA_DIALOGO_DIRETO"})
            historico(base)
            if estado_com_dialogo(base, "state após diálogo direto"):
                acao_dialogo(base, "cancel", "cancel")
            # (b1) importar por run_command
            registra("\n== (b1) importar por run_command")
            base.pede("new", {"op": "new"})
            base.pede("run TRS_SONDA_IMPORTAR", {"op": "run", "cmd": "TRS_SONDA_IMPORTAR"})
            historico(base)
            conta_superficies(base, "b1")
            # (b2) importar com janela e etapa 2
            registra("\n== (b2) importar: janela e etapa 2")
            base.pede("new", {"op": "new"})
            passos_imp = [("arquivo", f"arquivo={LANDXML}"), ("submit", "submit")]
            cliente = roteiro_janela(base, "TRS_SONDA_IMPORTAR_JANELA", passos_imp)
            time.sleep(2)
            historico(base)
            fecha_dialogo_aberto(base, "state após submit (b2)", cliente)
            conta_superficies(base, "b2")
            # (b3) importar com janela, linha direto para a base
            registra("\n== (b3) importar direto da janela")
            base.pede("new", {"op": "new"})
            cliente = roteiro_janela(base, "TRS_SONDA_IMPORTAR_DIRETO_JANELA", passos_imp)
            time.sleep(2)
            historico(base)
            fecha_dialogo_aberto(base, "state após submit (b3)", cliente)
            conta_superficies(base, "b3")
            # (pulso) comando que dorme 45 s e pulsa o status a cada 3 s (plugin deve continuar vivo)
            registra("\n== (pulso) TRS_SONDA_DEMORA_PULSO")
            base.pede("new (pulso)", {"op": "new"})
            base.pede("run TRS_SONDA_DEMORA_PULSO",
                      {"op": "run", "cmd": "TRS_SONDA_DEMORA_PULSO"}, prazo=PRAZO_DEMORA)
            historico(base)
            base.pede("run TRS_VERSAO (após pulso)", {"op": "run", "cmd": "TRS_VERSAO"})
            historico(base)
            # (prazo) comando que dorme 35 s
            registra("\n== (prazo) TRS_SONDA_DEMORA")
            base.pede("run TRS_SONDA_DEMORA", {"op": "run", "cmd": "TRS_SONDA_DEMORA"},
                      prazo=PRAZO_DEMORA)
            historico(base)
            base.pede("run TRS_VERSAO (após demora)", {"op": "run", "cmd": "TRS_VERSAO"})
            historico(base)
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
    parser = argparse.ArgumentParser(description="Sondagens do passo 4.0 (registra, não decide).")
    parser.add_argument("--bin", required=True)
    parser.add_argument("--lib", required=True)
    parser.add_argument("--saida", required=True, help="arquivo onde gravar a saída completa")
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    for caminho in (bin_base, lib):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    try:
        interrompido = rodar(bin_base, lib)
    finally:
        Path(args.saida).write_text("\n".join(linhas_saida) + "\n", encoding="utf-8")
    return 1 if interrompido else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

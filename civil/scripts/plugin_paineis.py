#!/usr/bin/env python3
"""Integração dos painéis e dos CSV de volumes e hidráulica no CAD (passo 4D).

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada, como ``plugin_canal.py``, e roda os casos Q1 a Q10 num ``tempfile.TemporaryDirectory``.
O oráculo é independente: o binário ``trsul-civil`` (``volumes``, ``superficies`` e ``hidraulica``)
no projeto que o próprio desenho exporta.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_paineis.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60]

Cada caso imprime ``ok`` com a evidência ou ``FALHOU`` com o motivo; no fim saem os tempos de cada
comando (Q10). Sai 0 só se todos passam. Só biblioteca padrão. Código de saída 1 também quando a
conversa com a base se perde.

A forma do ``state`` (``plugin_panels``, campos com ``id`` e ``value``) é lida por busca em
profundidade; se a base mudar essa forma, o caso que a usa falha com a mensagem que diz o que faltou.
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
SINT = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
CLIENTE = "ci"  # dono dos comandos de janela (start e action com este client_id)
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
PRAZO_JANELA2 = 5.0
PRAZO_CALCULO_S = 30.0  # teto de um comando de painel (Q10)
SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo
PAINEL_VOLUMES = "br.trsul.civil.volumes"
PAINEL_HIDRAULICA = "br.trsul.civil.hidraulica"
TITULO_PROJETO = "TRSul: projeto do canal"
TITULO_HIDRAULICA = "TRSul: hidráulica do canal"
CAMADA_CANAL = "TRS-DESVIO-CANAL"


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
        ``history``, ``start``, pelas ``action`` de janela e por ``panel_button``).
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


def procura_campo(obj, id_campo: str):
    """Primeiro dicionário em ``obj`` (em profundidade) cujo ``id`` é ``id_campo``, ou ``None``."""
    if isinstance(obj, dict):
        if obj.get("id") == id_campo:
            return obj
        for v in obj.values():
            achado = procura_campo(v, id_campo)
            if achado is not None:
                return achado
    elif isinstance(obj, list):
        for v in obj:
            achado = procura_campo(v, id_campo)
            if achado is not None:
                return achado
    return None


def textos_soltos(obj, saida: list[str]) -> None:
    """Junta, em ``saida``, todo texto que aparece em ``obj`` (em profundidade)."""
    if isinstance(obj, str):
        saida.append(obj)
    elif isinstance(obj, dict):
        for v in obj.values():
            textos_soltos(v, saida)
    elif isinstance(obj, list):
        for v in obj:
            textos_soltos(v, saida)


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


def evidencia(textos: list[str], trecho: str) -> str | None:
    for texto in textos:
        if trecho in texto:
            return texto
    return None


def exige(textos: list[str], trecho: str) -> str:
    achado = evidencia(textos, trecho)
    if achado is None:
        raise Falha(f"o history não mostrou «{trecho}»")
    return achado


def sucesso(resposta: dict, rotulo: str) -> None:
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} respondeu sem ok: {json.dumps(resposta, ensure_ascii=False)[:200]}")


def novo(base: Base) -> None:
    sucesso(base.pede("new", {"op": "new"}), "new")


def acao(base: Base, valor: str, recusa_ok: bool = False) -> str | None:
    """Manda uma ação ``plugin_dialog`` com o cliente ``ci``; ``recusa_ok`` devolve a recusa."""
    req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"action {valor}", req, envelope=True)
    if resposta.get("ok") is True:
        return None
    if recusa_ok and isinstance(resposta.get("error"), str):
        return resposta["error"]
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


def roda(base: Base, comando: str, ctx: dict) -> tuple[list[str], float]:
    """Roda um comando do plugin (``run``), mede o tempo e devolve (history novo, segundos)."""
    antes = historico(base)
    inicio = time.monotonic()
    resposta = base.pede(f"run {comando}", {"op": "run", "cmd": comando})
    decorrido = time.monotonic() - inicio
    time.sleep(1)
    textos = novas(antes, historico(base))
    if resposta.get("ok") is False and not textos:
        textos.append(json.dumps(resposta, ensure_ascii=False)[:300])
    ctx.setdefault("tempos", []).append((comando, decorrido))
    return textos, decorrido


def desfaz(base: Base) -> None:
    base.pede("undo", {"op": "undo"})
    time.sleep(0.5)


def exporta(base: Base, caminho: Path) -> list[str]:
    """Exporta o projeto do desenho pelo ``TRS_PROJETO`` (ação 1)."""
    antes = historico(base)
    abre_comando(base, "TRS_PROJETO")
    acao(base, "acao=1")
    acao(base, f"exportar={caminho}")
    acao(base, "submit")
    time.sleep(1)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao(base, "cancel")
    return textos


def texto_do(caminho: Path) -> str:
    if not caminho.is_file():
        raise Falha(f"o arquivo exportado não existe: {caminho}")
    return caminho.read_text(encoding="utf-8")


def cli_saida(cli: Path, comando: str, arquivo: Path) -> tuple[int, str]:
    """Oráculo: ``trsul-civil <comando> <arquivo>`` (código de saída, stdout)."""
    proc = subprocess.run([str(cli), comando, str(arquivo)], capture_output=True,
                          text=True, encoding="utf-8", errors="replace", timeout=300)
    return proc.returncode, proc.stdout


def linha_total(csv: str) -> list[str]:
    """Linha ``TOTAL`` do CSV de volume (células separadas por ``;``)."""
    for linha in csv.splitlines():
        celulas = linha.split(";")
        if celulas and celulas[0] == "TOTAL":
            return celulas
    raise Falha("o CSV do volume não tem a linha TOTAL")


def importa_projeto(base: Base, tmp: Path, nome: str) -> Path:
    """Desenho novo com o projeto-exemplo importado (``landxml`` absoluto, para a cópia do LandXML
    dentro de ``tmp``). Devolve o caminho do projeto copiado."""
    novo(base)
    pasta = tmp / nome
    pasta.mkdir(parents=True, exist_ok=True)
    sint = pasta / "sintetico.xml"
    shutil.copyfile(SINT, sint)
    linhas = EXEMPLO.read_text(encoding="utf-8").splitlines()
    trocadas = [f"landxml = {sint}" if linha.startswith("landxml") else linha for linha in linhas]
    projeto = pasta / "projeto.txt"
    projeto.write_text("\n".join(trocadas) + "\n", encoding="utf-8")
    antes = historico(base)
    abre_comando(base, "TRS_PROJETO")
    acao(base, "acao=0")
    acao(base, f"importar={projeto}")
    acao(base, "submit")
    time.sleep(1.5)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao(base, "cancel")
    exige(textos, "Projeto importado")
    return projeto


def painel_no_state(base: Base, id_painel: str) -> dict | None:
    """Entrada do painel em ``plugin_panels`` do ``state``, ou ``None`` se não há."""
    estado = base.pede("state (painel)", {"op": "state"}, envelope=True) or {}
    lista = procura_chave(estado, "plugin_panels")
    if not isinstance(lista, list):
        return None
    for entrada in lista:
        if isinstance(entrada, dict) and entrada.get("id") == id_painel:
            return entrada
    return None


def visivel(entrada: dict | None) -> bool:
    return entrada is not None and entrada.get("visible") is True


def espera_info(base: Base, antes: list[str], trecho: str, prazo: float) -> tuple[str | None, float]:
    """Espera (até ``prazo`` s) uma linha do history, nova em relação a ``antes``, com ``trecho``;
    devolve (linha, segundos). ``antes`` é tirado antes do comando."""
    inicio = time.monotonic()
    while True:
        achado = evidencia(novas(antes, historico(base)), trecho)
        if achado is not None:
            return achado, time.monotonic() - inicio
        if time.monotonic() - inicio >= prazo:
            return None, time.monotonic() - inicio
        time.sleep(0.25)


def aducao_do(texto: str) -> list[str]:
    return [linha.strip() for linha in texto.splitlines() if linha.strip().startswith("aducao.")]


def q1(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    textos, _ = roda(base, "TRS_VOLUMES", ctx)
    exige(textos, "TRS_VOLUMES: o desenho não tem projeto TRSul")
    if painel_no_state(base, PAINEL_VOLUMES) is not None:
        raise Falha(f"o painel {PAINEL_VOLUMES} apareceu em plugin_panels sem projeto")
    return "erro «o desenho não tem projeto TRSul» e nenhum painel de volumes"


def q2(base: Base, tmp: Path, ctx: dict) -> str:
    importa_projeto(base, tmp, "q2")
    textos, tempo = roda(base, "TRS_VOLUMES", ctx)
    exige(textos, "ainda não foi salvo")
    entrada = painel_no_state(base, PAINEL_VOLUMES)
    if not visivel(entrada):
        raise Falha(f"o painel de volumes não está visível em plugin_panels: {entrada}")
    info = exige(textos, "TRS_VOLUMES: ")
    saida = tmp / "q2.txt"
    exige(exporta(base, saida), "Projeto exportado para")
    codigo, csv = cli_saida(ctx["cli"], "volumes", saida)
    if codigo != 0:
        raise Falha(f"volumes do projeto exportado saiu com código {codigo}")
    total = linha_total(csv)
    esperado = f"corte total {total[12]} m³ e aterro {total[15]} m³"
    if esperado not in info:
        raise Falha(f"a info não tem «{esperado}»: «{info}»")
    ctx["oraculo_q2"] = csv
    return f"painel visível; info com «{esperado}»; {tempo:.2f} s"


def q3(base: Base, tmp: Path, ctx: dict) -> str:
    dwg = tmp / "canal teste.dwg"
    req_save: dict = {"op": "save", "path": str(dwg)}
    doc = doc_id(base)
    if doc is not None:
        req_save["document_id"] = doc
    base.pede("save (Q3)", req_save, envelope=True)
    if not dwg.is_file():
        raise Falha(f"o desenho não foi salvo em {dwg}")
    textos, _ = roda(base, "TRS_VOLUMES", ctx)
    exige(textos, "TRS_VOLUMES: ")
    csv_arquivo = tmp / "canal teste-volumes.csv"
    if not csv_arquivo.is_file():
        raise Falha(f"o CSV de volumes não foi gravado em {csv_arquivo}")
    bytes_ = csv_arquivo.read_bytes()
    if bytes_[:3] != b"\xef\xbb\xbf":
        raise Falha("o CSV não começa pelo BOM UTF-8")
    saida = tmp / "q3.txt"
    exige(exporta(base, saida), "Projeto exportado para")
    codigo_v, vol = cli_saida(ctx["cli"], "volumes", saida)
    codigo_s, sup = cli_saida(ctx["cli"], "superficies", saida)
    if codigo_v != 0 or codigo_s != 0:
        raise Falha(f"oráculo saiu com código {codigo_v} e {codigo_s}")
    esperado = vol + "\n" + sup
    gravado = bytes_[3:].decode("utf-8")
    if gravado != esperado:
        raise Falha("o CSV gravado difere de volumes + linha em branco + superfícies do oráculo")
    ctx["oraculo_volumes"] = vol
    ctx["oraculo_superficies"] = sup
    return f"CSV com BOM e igual ao oráculo ({len(esperado)} caracteres)"


def q4_situacao(base: Base, tmp: Path, ctx: dict) -> str:
    entrada = painel_no_state(base, PAINEL_VOLUMES)
    if entrada is None:
        raise Falha("o painel de volumes não está em plugin_panels")
    textos: list[str] = []
    textos_soltos(entrada, textos)
    if not any("TOTAL" in t for t in textos) and "TOTAL" not in json.dumps(entrada, ensure_ascii=False):
        raise Falha("o painel não traz a linha TOTAL")
    total = linha_total(ctx["oraculo_volumes"])
    conteudo = json.dumps(entrada, ensure_ascii=False)
    for celula in total[12:17]:
        if celula and celula not in conteudo:
            raise Falha(f"o painel não traz a célula «{celula}» da TOTAL do oráculo")
    situacao = procura_campo(entrada, "situacao")
    valor = situacao.get("value") if situacao else None
    if not isinstance(valor, str):
        raise Falha(f"o Label «situacao» não tem value no state: {situacao}")
    if not valor.startswith("canal teste.dwg · "):
        raise Falha(f"a situação não começa por «canal teste.dwg · »: «{valor[:80]}»")
    return f"TOTAL e colunas 12–16 no painel; situação «{valor[:60]}…»"


def q6_csv(base: Base, tmp: Path, ctx: dict) -> str:
    csv_arquivo = tmp / "canal teste-hidraulica.csv"
    if not csv_arquivo.is_file():
        raise Falha(f"o CSV de hidráulica não foi gravado em {csv_arquivo}")
    bytes_ = csv_arquivo.read_bytes()
    if bytes_[:3] != b"\xef\xbb\xbf":
        raise Falha("o CSV de hidráulica não começa pelo BOM UTF-8")
    codigo, oraculo = cli_saida(ctx["cli"], "hidraulica", ctx["projeto_q5"])
    if codigo != 0:
        raise Falha(f"hidraulica do projeto exportado saiu com código {codigo}")
    if bytes_[3:].decode("utf-8") != oraculo:
        raise Falha("o CSV de hidráulica difere do stdout do trsul-civil hidraulica")
    if not visivel(painel_no_state(base, PAINEL_HIDRAULICA)):
        raise Falha("o painel de hidráulica não está visível")
    return "CSV igual ao stdout de trsul-civil hidraulica; painel visível"


AVISO_FALHOU = "ATENÇÃO: o último cálculo falhou; os números abaixo são da rodada anterior"
NOMES = {"corte_total": "Corte total", "corte_solo": "Corte em solo", "corte_rocha": "Corte em rocha",
         "aterro": "Aterro", "revestimento": "Revestimento"}


def debug_linha(celulas: list[str]) -> str:
    """Uma linha como o `Debug` do Rust escreve `Vec<String>` (aspas e `, `)."""
    return "[" + ", ".join(json.dumps(c, ensure_ascii=False) for c in celulas) + "]"


def tabela_no_painel(entrada: dict, id_tabela: str) -> str:
    for campo in entrada.get("fields", []):
        kind = campo.get("kind", "") if isinstance(campo, dict) else ""
        if kind.startswith(f'Table {{ id: "{id_tabela}"'):
            return kind
    raise Falha(f"o painel não tem a tabela «{id_tabela}»")


def exige_linhas(entrada: dict, id_tabela: str, linhas: list[list[str]]) -> None:
    esperado = "rows: [" + ", ".join(debug_linha(l) for l in linhas) + "]"
    if esperado not in tabela_no_painel(entrada, id_tabela):
        raise Falha(f"as linhas da tabela «{id_tabela}» diferem do oráculo")


def celulas(bloco: str) -> list[list[str]]:
    return [l.split(";") for l in bloco.split("\n") if l.strip()][1:]


def q4(base, tmp, ctx) -> str:
    detalhe = q4_situacao(base, tmp, ctx)  # situação e TOTAL, como hoje
    entrada = painel_no_state(base, PAINEL_VOLUMES)
    vol, sup = celulas(ctx["oraculo_volumes"]), celulas(ctx["oraculo_superficies"])
    exige_linhas(entrada, "areas", [l[0:7] for l in vol])
    exige_linhas(entrada, "parciais", [[l[0]] + l[7:12] for l in vol])
    exige_linhas(entrada, "acumulados", [[l[0]] + l[12:17] for l in vol])
    exige_linhas(entrada, "totais", [[NOMES.get(l[0], l[0])] + l[1:] for l in sup])
    return f"{detalhe}; áreas, parciais, acumulados ({len(vol)} linhas) e totais iguais ao oráculo"


def q4b(base, tmp, ctx) -> str:
    """LandXML some: TRS_VOLUMES dá erro e a situação do painel vira o aviso de falha."""
    sint = tmp / "q2" / "sintetico.xml"
    escondido = tmp / "q2" / "escondido.xml"
    sint.rename(escondido)
    try:
        textos, _ = roda(base, "TRS_VOLUMES", ctx)
        exige(textos, "TRS_VOLUMES: o LandXML")
        situacao = procura_campo(painel_no_state(base, PAINEL_VOLUMES), "situacao")
        if not situacao or situacao.get("value") != AVISO_FALHOU:
            raise Falha(f"a situação não virou o aviso de falha: {situacao}")
    finally:
        escondido.rename(sint)
    return "erro do LandXML e situação «ATENÇÃO: o último cálculo falhou…»"


def q5(base, tmp, ctx) -> str:
    abre_comando(base, "TRS_HIDRAULICA")
    if not espera_titulo(base, TITULO_HIDRAULICA, PRAZO_JANELA2):
        raise Falha("a janela não abriu")
    acao(base, "canal.vazao=35")
    antes = historico(base)
    inicio = time.monotonic()
    acao(base, "submit")
    info, _ = espera_info(base, antes, "painel «TRSul: hidráulica»", PRAZO_CALCULO_S)
    if info is None:
        raise Falha("o TRS_HIDRAULICA não deu a info final em 30 s")
    tempo = time.monotonic() - inicio
    ctx.setdefault("tempos", []).append(("TRS_HIDRAULICA (submit até a info final)", tempo))
    recentes = novas(antes, historico(base))
    exige(recentes, "gravados")
    erros = [t for t in recentes if t.startswith("✕")]
    if erros:
        raise Falha(f"o TRS_HIDRAULICA deu erro: {erros}")
    if janela_aberta(base):
        acao(base, "cancel")
    saida = tmp / "q5.txt"
    exige(exporta(base, saida), "Projeto exportado para")
    texto = texto_do(saida)
    if "hidraulica.vazao = 35" not in [l.strip() for l in texto.splitlines()]:
        raise Falha("o projeto exportado não tem «hidraulica.vazao = 35»")
    if aducao_do(texto) != aducao_do(EXEMPLO.read_text(encoding="utf-8")):
        raise Falha("as linhas aducao.N diferem das do exemplo")
    ctx["projeto_q5"] = saida
    return f"info final sem erro; vazão 35 e aducao.N iguais; {tempo:.2f} s"


def q6(base, tmp, ctx) -> str:
    detalhe = q6_csv(base, tmp, ctx)
    _, oraculo = cli_saida(ctx["cli"], "hidraulica", ctx["projeto_q5"])
    canal, _, circuito = oraculo.partition("\n\n")
    trechos = celulas(canal)
    entrada = painel_no_state(base, PAINEL_HIDRAULICA)
    exige_linhas(entrada, "trechos", [l[0:9] for l in trechos])
    exige_linhas(entrada, "resultados", [[l[0]] + l[9:17] for l in trechos])
    exige_linhas(entrada, "circuito", celulas(circuito))
    return f"{detalhe}; trechos, resultados e circuito iguais ao oráculo"


def q8(base, tmp, ctx) -> str:
    antes = historico(base)
    detalhe = q8_botao(base, tmp, ctx)
    fim = time.monotonic() + 5
    while time.monotonic() < fim:
        if evidencia(novas(antes, historico(base)), "painel «TRSul: volumes»"):
            return detalhe + "; info de sucesso"
        time.sleep(0.25)
    raise Falha("o botão rodou TRS_VOLUMES mas sem a info de sucesso")



def q7(base: Base, tmp: Path, ctx: dict) -> str:
    desfaz(base)
    saida = tmp / "q7.txt"
    exige(exporta(base, saida), "Projeto exportado para")
    linhas = [l.strip() for l in texto_do(saida).splitlines()]
    if "hidraulica.vazao = 40" not in linhas:
        raise Falha("depois de um desfazer, o projeto não voltou a «hidraulica.vazao = 40»")
    return "um desfazer devolve hidraulica.vazao = 40"


def q8_botao(base: Base, tmp: Path, ctx: dict) -> str:
    antes = historico(base)
    inicio = time.monotonic()
    req: dict = {"op": "panel_button", "panel_id": PAINEL_VOLUMES, "control_id": "recalcular"}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede("panel_button (recalcular)", req, envelope=True)
    if resposta.get("ok") is False:
        raise Falha(f"panel_button recusado: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    fim = time.monotonic() + PRAZO_CALCULO_S
    while time.monotonic() < fim:
        achado = evidencia(novas(antes, historico(base)), "TRS_VOLUMES: ")
        if achado is not None:
            tempo = time.monotonic() - inicio
            ctx.setdefault("tempos", []).append(("panel_button recalcular", tempo))
            return f"botão rodou TRS_VOLUMES; {tempo:.2f} s"
        time.sleep(0.5)
    raise Falha("o botão «recalcular» não rodou TRS_VOLUMES em 30 s")


def q9(base: Base, tmp: Path, ctx: dict) -> str:
    textos, _ = roda(base, "TRS_HIDRAULICA_EXECUTAR", ctx)
    motivo = exige(textos, "é interno; use TRS_HIDRAULICA")
    return f"«{motivo[-60:]}»"


def q10(base: Base, tmp: Path, ctx: dict) -> str:
    tempos = ctx.get("tempos", [])
    lentos = [(c, s) for c, s in tempos if s > PRAZO_CALCULO_S]
    resumo = "; ".join(f"{c} {s:.2f} s" for c, s in tempos)
    if not any(c.startswith("TRS_HIDRAULICA") for c, _ in tempos):
        raise Falha("nenhum tempo do TRS_HIDRAULICA foi medido")
    if lentos:
        raise Falha(f"comandos acima de {PRAZO_CALCULO_S:g} s: {lentos}")
    return f"tempos: {resumo}"


CASOS: list[tuple[str, str, Callable[[Base, Path, dict], str]]] = [
    ("Q1", "new sem projeto: TRS_VOLUMES recusa e não há painel", q1),
    ("Q2", "projeto importado, desenho não salvo: aviso, painel visível, info com corte e aterro da TOTAL", q2),
    ("Q3", "salvo em canal teste.dwg: CSV de volumes com BOM, igual ao oráculo", q3),
    ("Q4", "painel de volumes no state: as 4 tabelas do painel de volumes iguais ao oráculo; situação com o nome do desenho", q4),
    ("Q4b", "LandXML some: TRS_VOLUMES dá erro e a situação do painel vira o aviso de falha", q4b),
    ("Q5", "TRS_HIDRAULICA: janela, canal.vazao=35, submit, info final de painel «TRSul: hidráulica»; aducao.N iguais ao exemplo", q5),
    ("Q6", "CSV de hidráulica igual ao stdout de trsul-civil hidraulica; trechos, resultados e circuito do painel iguais ao oráculo", q6),
    ("Q7", "um desfazer devolve hidraulica.vazao = 40", q7),
    ("Q8", "panel_button recalcular roda TRS_VOLUMES e dá a info de sucesso", q8),
    ("Q9", "TRS_HIDRAULICA_EXECUTAR digitado: é interno", q9),
    ("Q10", "tempo de cada comando de painel; falha acima de 30 s", q10),
]


def rodar(bin_base: Path, lib: Path, cli: Path, tempo: float) -> int:
    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trs_paineis_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        base = None
        ctx: dict = {"cli": cli}
        try:
            base = Base(bin_base, lib, tmp, stderr_path, tempo)
            for codigo, descricao, caso in CASOS:
                limpa_comando(base)
                try:
                    detalhe = caso(base, tmp, ctx)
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
            if stderr_path.exists() and falhas:
                ultimas = stderr_path.read_text(encoding="utf-8", errors="replace").splitlines()[-40:]
                print("--- últimas 40 linhas do stderr da base ---", file=sys.stderr)
                for linha in ultimas:
                    print(linha, file=sys.stderr)
    return 0 if falhas == 0 else 1


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Integração dos painéis e CSV (passo 4D).")
    parser.add_argument("--bin", required=True, help="executável da base (OpenCADStudio)")
    parser.add_argument("--lib", required=True, help="biblioteca libtrsul_civil_plugin.so")
    parser.add_argument("--cli", required=True, help="executável trsul-civil")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo por resposta da base, em segundos (padrão 60)")
    args = parser.parse_args(argv[1:])
    bin_base, lib, cli = Path(args.bin), Path(args.lib), Path(args.cli)
    for caminho in (bin_base, lib, cli, EXEMPLO, SINT, PLUGIN_TOML):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    return rodar(bin_base, lib, cli, args.tempo)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

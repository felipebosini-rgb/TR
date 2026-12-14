#!/usr/bin/env python3
"""Integração dos acessos de obra no CAD (Parte 5): TRS_ACESSO, TRS_ACESSOSECOES e TRS_ACESSOVOLUMES.

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada (``OCS_BUNDLED_PLUGINS_DIR``) e roda os casos num desenho novo salvo numa pasta temporária,
com LANDXMLIMPORT do ``prisma.xml`` (como o N1 de ``plugin_nativo.py``). O LANDXMLIMPORT não cria
eixo nem perfil: o preparo cria o eixo ``Alignment 1`` e o perfil ``Profile 1`` com CREATEALIGNMENT e
CREATEPROFILE (polilinha 500000/7000000 a 500000/7000100; PVIs (0;4), (100;3), como o ``Eixo``/``Greide``
do XML). O oráculo usa os nomes do XML (``TOPOGRAFIA``, ``Rocha``, ``Eixo``, ``Greide``).

- A1 dois acessos: "Acesso A" (largura 6) e "Acesso B" (largura 4), eixo "Alignment 1", perfil "Profile 1",
  terreno "TOPOGRAFIA", rocha "Rocha". Os handles de B são os da camada ``TRS-ACESSO`` depois de B
  menos os de antes de B (contagem, se a query não trouxer handle).
- A2 redesenho de A: os handles de B continuam e o total da camada não muda.
- A3 seções: as de A e as de B; redesenhar as de A deixa as de B.
- A4 volumes: os CSV ``<desenho>-acesso-acesso_a-volumes.csv`` e ``…-acesso_b-…`` batem (±0,001 m³)
  com o oráculo ``trsul-civil volumes`` num ``.txt`` equivalente.
- A5 avisos: B com rampa máxima 0,1% sai "acima da máxima". Antes, o oráculo confere que o Greide
  do prisma tem rampa acima de 0,1%; se não tiver, o caso falha e pede para parar.
- A6 desfazer: "Acesso C" some com um undo (entidades, registro e a lista da janela de escolha).
- C1 canal junto: TRS_SECAOTIPO + TRS_USARDESENHO, TRS_CANALDESVIO e TRS_SECOES no mesmo desenho;
  as camadas ``TRS-ACESSO*`` não mudam, e redesenhar A não mexe nas camadas do canal.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_acessos.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60]

Sai 0 só se todos os casos passam. Base sem resposta, ou linha de resposta fora do prazo, é falha
(código 1, nunca 0 sem conferir). Só biblioteca padrão.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True  # não deixa ``__pycache__`` em civil/scripts

import argparse
import csv
import io
import json
import os
import queue
import shutil
import subprocess
import tempfile
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
PRISMA_XML = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "prisma.xml"
CLIENTE = "ci"
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
PRAZO_JANELA = 10.0
PRAZO_CALCULO = 30.0
TOLERANCIA_M3 = 0.001
SEM_PRAZO = object()

TITULO_ESCOLHER_ACESSO = "TRSul: acessos do desenho"
TITULO_ACESSO_NOVO = "TRSul: novo acesso"
TITULO_SECOES_ACESSO = "TRSul: seções do acesso"
TITULO_VOLUMES_ACESSO = "TRSul: volumes do acesso"
TITULO_USAR_DESENHO = "TRSul: usar objetos do desenho"
TITULO_SECAO = "TRSul: seção-tipo do canal"
OPCAO_NOVO = "(novo acesso)"

CAMADAS_ACESSO = ("TRS-ACESSO", "TRS-ACESSO-SECOES", "TRS-ACESSO-ESCAVACAO")
CAMADAS_CANAL = ("TRS-DESVIO-CANAL", "TRS-DESVIO-SECOES", "TRS-DESVIO-ESCAVACAO")

SECAO_PRISMA = {
    "geral.largura_fundo": "4",
    "geral.faixa_busca": "50",
    "esq.talude_solo": "1",
    "dir.talude_solo": "1",
    "esq.talude_rocha": "0,5",
    "dir.talude_rocha": "0,5",
    "esq.talude_aterro": "2",
    "dir.talude_aterro": "2",
}


def dados_form(nome: str, largura: str, rampa: str = "12") -> dict[str, str]:
    """Valores da janela de TRS_ACESSO (ids de ``JanelaAcesso::def``). ``perfil`` é o nome do perfil."""
    return {
        "nome": nome,
        "terreno": "TOPOGRAFIA",
        "rocha": "Rocha",
        "eixo": "Alignment 1",
        "perfil": "Profile 1",
        "largura_plataforma": largura,
        "intervalo": "20",
        "talude_solo": "1",
        "talude_aterro": "1,5",
        "talude_rocha": "0,25",
        "rampa_maxima": rampa,
        "raio_minimo": "25",
    }


DADOS = {"A": dados_form("Acesso A", "6"), "B": dados_form("Acesso B", "4")}

# Nomes dos elementos no prisma.xml: o oráculo (``.txt``) lê o XML, não o desenho.
NOMES_XML = {"terreno": "TOPOGRAFIA", "rocha": "Rocha", "eixo": "Eixo", "perfil": "Greide"}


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
        env = dict(
            os.environ,
            HOME=str(home),
            XDG_CONFIG_HOME=str(home / ".config"),
            OCS_BUNDLED_PLUGINS_DIR=str(tmp / "plugins"),
        )
        self._stderr = open(stderr_path, "w", encoding="utf-8")
        self._proc = subprocess.Popen(
            [str(bin_base), "--serve"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=self._stderr,
            env=env,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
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


def rodar_cli(cli: Path, args: list[str]) -> tuple[int, str, str]:
    proc = subprocess.run(
        [str(cli), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    return proc.returncode, proc.stdout, proc.stderr


def procura_chave(obj, chave: str):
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
    for k in range(len(antes) + 1):
        resto = antes[k:]
        if depois[: len(resto)] == resto:
            return depois[len(resto):]
    return depois


def espera_novas(base: Base, antes: list[str], trecho: str, prazo: float = PRAZO_CALCULO) -> list[str]:
    """Espera até aparecer no history uma mensagem nova com ``trecho`` (ou até o prazo) e devolve as novas."""
    fim = time.monotonic() + prazo
    while True:
        textos = novas(antes, historico(base))
        if any(trecho in t for t in textos) or time.monotonic() >= fim:
            return textos
        time.sleep(0.5)


def exige(textos: list[str], trecho: str) -> str:
    for texto in textos:
        if trecho in texto:
            return texto
    raise Falha(f"o history não mostrou «{trecho}» (saída: {textos})")


def novo(base: Base) -> None:
    r = base.pede("new", {"op": "new"})
    if r.get("ok") is not True:
        raise Falha(f"new falhou: {r}")


def salva(base: Base, caminho: Path) -> None:
    r = base.pede("save", {"op": "save", "path": str(caminho)})
    if r.get("ok") is not True:
        raise Falha(f"save falhou: {r}")


def acao(base: Base, valor: str, recusa_ok: bool = False) -> str | None:
    req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resposta = base.pede(f"action {valor}", req, envelope=True)
    if resposta.get("ok") is True:
        return None
    if recusa_ok and isinstance(resposta.get("error"), str):
        return resposta["error"]
    raise Falha(f"a janela não aceitou «{valor}»: {resposta}")


def abre_comando(base: Base, comando: str) -> None:
    inicio: dict = {"op": "start", "cmd": comando, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        inicio["document_id"] = doc
    base.pede(f"start {comando}", inicio, envelope=True)


def cancela(base: Base) -> None:
    req: dict = {"op": "cancel", "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    base.pede("cancel (janela)", req, envelope=True)


def roda(base: Base, comando: str, ctx: dict) -> tuple[list[str], float]:
    antes = historico(base)
    inicio = time.monotonic()
    resposta = base.pede(f"run {comando}", {"op": "run", "cmd": comando})
    decorrido = time.monotonic() - inicio
    time.sleep(1.0)
    textos = novas(antes, historico(base))
    if resposta.get("ok") is False and not textos:
        textos.append(json.dumps(resposta, ensure_ascii=False)[:300])
    ctx.setdefault("tempos", []).append((comando, decorrido))
    return textos, decorrido


def desfaz(base: Base) -> None:
    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)


def usar_desenho(
    base: Base,
    terreno: str,
    rocha: str | None,
    eixo: str,
    perfil: str,
) -> list[str]:
    antes = historico(base)
    abre_comando(base, "TRS_USARDESENHO")
    if not espera_titulo(base, TITULO_USAR_DESENHO, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_USAR_DESENHO}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"terreno={terreno}")
    acao(base, f"rocha={rocha if rocha else '(sem rocha)'}")
    acao(base, f"eixo={eixo}")
    # Perfil: o rótulo é só o nome com um eixo; com mais de um, "eixo / perfil".
    if acao(base, f"perfil={perfil}", recusa_ok=True) is not None:
        acao(base, f"perfil={eixo} / {perfil}")
    acao(base, "submit")
    time.sleep(1.0)
    return novas(antes, historico(base))


def preencher_secao_tipo(base: Base, valores: dict[str, str]) -> list[str]:
    antes = historico(base)
    abre_comando(base, "TRS_SECAOTIPO")
    if not espera_titulo(base, TITULO_SECAO, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_SECAO}» não abriu em {PRAZO_JANELA:g} s")
    for campo, valor in valores.items():
        acao(base, f"{campo}={valor}")
    acao(base, "submit")
    time.sleep(1.0)
    return novas(antes, historico(base))


def totais_de_csv_texto(texto: str, rotulo: str) -> dict[str, float]:
    """Linha TOTAL com o acumulado (``acumulado_*_m3``) do CSV de volumes, por nome de coluna."""
    linhas = list(csv.DictReader(io.StringIO(texto.lstrip("﻿")), delimiter=";"))
    com_acumulado = [
        l for l in linhas if l.get("estaca") == "TOTAL" and (l.get("acumulado_corte_total_m3") or "").strip()
    ]
    if not com_acumulado:
        raise Falha(f"linha TOTAL com acumulado ausente em {rotulo}")
    ultima = com_acumulado[-1]

    def num(col: str) -> float:
        valor = ultima.get(col)
        if valor is None or not valor.strip():
            raise Falha(f"coluna {col} ausente em {rotulo}")
        return float(valor.strip().replace(",", "."))

    return {
        "corte_total": num("acumulado_corte_total_m3"),
        "corte_solo": num("acumulado_corte_solo_m3"),
        "corte_rocha": num("acumulado_corte_rocha_m3"),
        "aterro": num("acumulado_aterro_m3"),
        "revestimento": num("acumulado_revestimento_m3"),
    }


def ler_totais_csv(csv_path: Path) -> dict[str, float]:
    if not csv_path.is_file():
        raise Falha(f"CSV de volumes não gerado: {csv_path}")
    return totais_de_csv_texto(csv_path.read_text(encoding="utf-8-sig"), str(csv_path))


def compara_totais(obtido: dict[str, float], esperado: dict[str, float], rotulo: str) -> None:
    for chave, alvo in esperado.items():
        if abs(obtido[chave] - alvo) > TOLERANCIA_M3:
            raise Falha(f"{rotulo} {chave}: CAD {obtido[chave]:.3f} != oráculo {alvo:.3f}")


def escreve_txt(destino: Path, dados: dict[str, str]) -> Path:
    """``.txt`` equivalente ao acesso (``tipo = acesso``, LandXML do prisma), para o oráculo."""
    linhas = [
        "tipo = acesso",
        f"nome = {dados['nome']}",
        f"landxml = {PRISMA_XML}",
        f"superficie.terreno = {NOMES_XML['terreno']}",
        f"superficie.rocha = {NOMES_XML['rocha']}",
        f"eixo = {NOMES_XML['eixo']}",
        f"perfil = {NOMES_XML['perfil']}",
        f"secao.largura_fundo = {dados['largura_plataforma']}",
        f"secao.talude_solo = {dados['talude_solo']}",
        f"secao.talude_aterro = {dados['talude_aterro']}",
        f"secao.talude_rocha = {dados['talude_rocha']}",
        f"estacas.intervalo = {dados['intervalo']}",
        f"acesso.rampa_maxima = {dados['rampa_maxima']}",
        f"acesso.raio_minimo = {dados['raio_minimo']}",
    ]
    destino.write_text("\n".join(linhas) + "\n", encoding="utf-8")
    return destino


def oraculo(cli: Path, txt: Path) -> dict[str, float]:
    rc, out, err = rodar_cli(cli, ["volumes", str(txt)])
    if rc != 0:
        raise Falha(f"oráculo trsul-civil volumes saiu com {rc}: {err.strip()[:200]}")
    return totais_de_csv_texto(out, "oráculo trsul-civil")


@dataclass
class Foto:
    """Entidades de uma camada: quantas, e os handles (``None`` se a query não os trouxer)."""

    n: int
    h: frozenset[str] | None


def foto(base: Base, camada: str) -> Foto:
    resposta = base.pede(
        f"query {camada}",
        {"op": "query", "layer": camada, "detail": "summary", "limit": 10000},
    )
    if resposta.get("ok") is False:
        raise Falha(f"query da camada {camada} recusada: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    lista = procura_chave(resposta, "entities")
    if not isinstance(lista, list):
        raise Falha(f"a resposta do query de {camada} não traz as entidades")
    if all(isinstance(e, dict) and "handle" in e for e in lista):
        return Foto(len(lista), frozenset(str(e["handle"]) for e in lista))
    return Foto(len(lista), None)


def conferir_mesmos(antes: Foto, depois: Foto, rotulo: str) -> str:
    """Confere contagem e, quando há handles, que são os mesmos. Devolve como foi conferido."""
    if antes.n != depois.n:
        raise Falha(f"{rotulo}: {antes.n} entidades antes, {depois.n} depois")
    if antes.h is not None and depois.h is not None:
        if antes.h != depois.h:
            raise Falha(f"{rotulo}: os handles mudaram")
        return "handles iguais"
    return "contagem igual (a query não trouxe handles)"


def cadastra(
    base: Base,
    dados: dict[str, str],
    escolha: str | None,
    registro: str | None,
    existem: bool,
) -> list[str]:
    """Abre TRS_ACESSO, escolhe novo (``escolha`` None) ou um acesso, preenche e envia."""
    antes = historico(base)
    abre_comando(base, "TRS_ACESSO")
    if existem:
        if not espera_titulo(base, TITULO_ESCOLHER_ACESSO, PRAZO_JANELA):
            raise Falha(f"a janela «{TITULO_ESCOLHER_ACESSO}» não abriu em {PRAZO_JANELA:g} s")
        acao(base, f"acesso={escolha if escolha else OPCAO_NOVO}")
        acao(base, "submit")
    titulo = f"TRSul: acesso ({registro})" if registro else TITULO_ACESSO_NOVO
    if not espera_titulo(base, titulo, PRAZO_JANELA):
        raise Falha(f"a janela «{titulo}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"nome={dados['nome']}")
    for campo in (
        "terreno",
        "rocha",
        "eixo",
        "largura_plataforma",
        "intervalo",
        "talude_solo",
        "talude_aterro",
        "talude_rocha",
        "rampa_maxima",
        "raio_minimo",
    ):
        acao(base, f"{campo}={dados[campo]}")
    # Perfil: o rótulo é só o nome quando há um eixo; com mais de um eixo, "eixo / perfil".
    if acao(base, f"perfil={dados['perfil']}", recusa_ok=True) is not None:
        acao(base, f"perfil={dados['eixo']} / {dados['perfil']}")
    acao(base, "submit")
    return espera_novas(base, antes, "TRS_ACESSO: ")


def escolhe_e_roda(base: Base, comando: str, titulo: str, nome: str) -> list[str]:
    """TRS_ACESSOSECOES ou TRS_ACESSOVOLUMES: escolhe o acesso na janela e espera a mensagem."""
    antes = historico(base)
    abre_comando(base, comando)
    if not espera_titulo(base, titulo, PRAZO_JANELA):
        raise Falha(f"a janela «{titulo}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, f"acesso={nome}")
    acao(base, "submit")
    return espera_novas(base, antes, f"{comando}: ")


def dump_janela_de_acessos(base: Base) -> str:
    """Texto do ``state`` com a janela de escolha do TRS_ACESSO aberta; cancela a janela depois."""
    abre_comando(base, "TRS_ACESSO")
    try:
        if not espera_titulo(base, TITULO_ESCOLHER_ACESSO, PRAZO_JANELA):
            raise Falha(f"a janela «{TITULO_ESCOLHER_ACESSO}» não abriu em {PRAZO_JANELA:g} s")
        estado = base.pede("state (acessos)", {"op": "state"}, envelope=True) or {}
        dialogo = procura_chave(estado, "plugin_dialog")
        return json.dumps(dialogo, ensure_ascii=False) if dialogo is not None else ""
    finally:
        cancela(base)


def envia(base: Base, rotulo: str, corpo: dict, doc: int | None) -> dict:
    """Envia ``corpo`` com envelope, ``client_id`` e ``document_id`` (como as sondas)."""
    req = {**corpo, "client_id": CLIENTE}
    if doc is not None:
        req["document_id"] = doc
    return base.pede(rotulo, req, envelope=True)


def entrada(base: Base, doc: int | None, rotulo: str, corpo: dict) -> None:
    """Um passo ``input`` de comando: sem ``ok`` é falha, com a resposta."""
    resposta = envia(base, rotulo, corpo, doc)
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} não aceito: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def cria_polilinha(base: Base, vertices: list[list[float]]) -> str:
    """Cria uma polilinha aberta com ``entities_create``; devolve o handle (``result.handles[0]``)."""
    doc = doc_id(base)
    corpo = {"op": "entities_create",
             "entities": [{"type": "LwPolyline", "vertices": vertices, "closed": False}]}
    resposta = envia(base, "entities_create (polilinha)", corpo, doc)
    handles = procura_chave(resposta, "handles")
    if resposta.get("ok") is not True or not isinstance(handles, list) or not handles:
        raise Falha(f"polilinha não criada: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    return handles[0]


def eixos_no_desenho(base: Base, doc: int | None) -> list:
    """Handles das entidades ``AECC_ALIGNMENT`` do desenho (legado ``query``)."""
    resposta = envia(base, "query (eixos)", {"op": "query"}, doc)
    entidades = procura_chave(resposta, "entities")
    if not isinstance(entidades, list):
        raise Falha(f"query sem lista de entidades: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [e.get("handle") for e in entidades if isinstance(e, dict) and e.get("class") == "AECC_ALIGNMENT"]


def perfis_no_desenho(base: Base, doc: int | None) -> list:
    """Handles das entidades ``AECC_PROFILE`` do desenho (legado ``query``)."""
    resposta = envia(base, "query (perfis)", {"op": "query"}, doc)
    entidades = procura_chave(resposta, "entities")
    if not isinstance(entidades, list):
        raise Falha(f"query sem lista de entidades: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [e.get("handle") for e in entidades if isinstance(e, dict) and e.get("class") == "AECC_PROFILE"]


def cria_eixo(base: Base, vertices: list[list[float]]) -> str:
    """Cria a polilinha e, com CREATEALIGNMENT, o eixo sobre ela; devolve o handle do eixo novo."""
    doc = doc_id(base)
    antes = eixos_no_desenho(base, doc)
    poli = cria_polilinha(base, vertices)
    abre_comando(base, "CREATEALIGNMENT")
    resposta = envia(base, "select (polilinha)", {"op": "select", "handles": [poli]}, doc)
    if resposta.get("ok") is not True:
        raise Falha(f"select da polilinha sem ok: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    entrada(base, doc, "input selection (eixo)", {"op": "input", "kind": "selection"})
    entrada(base, doc, "input enter (fecha a seleção)", {"op": "input", "kind": "enter"})
    entrada(base, doc, "input enter (cria o eixo)", {"op": "input", "kind": "enter"})
    novos = [h for h in eixos_no_desenho(base, doc) if h not in antes]
    if len(novos) != 1:
        raise Falha(f"CREATEALIGNMENT deveria criar 1 eixo novo; criou {len(novos)}")
    return novos[0]


def cria_perfil(base: Base, eixo_handle: str, pvis: list[tuple[float, float]]) -> str:
    """CREATEPROFILE sobre o eixo: PVIs como (estaca, cota), depois enter, enter (curva 0), enter (cria).

    Devolve as linhas novas do history separadas por " | ".
    """
    doc = doc_id(base)
    antes = historico(base)
    perfis_antes = perfis_no_desenho(base, doc)
    abre_comando(base, "CREATEPROFILE")
    envia(base, "select (eixo)", {"op": "select", "handles": [eixo_handle]}, doc)
    entrada(base, doc, "input selection (eixo)", {"op": "input", "kind": "selection"})
    entrada(base, doc, "input enter (fecha a seleção)", {"op": "input", "kind": "enter"})
    for estaca, cota in pvis:
        entrada(base, doc, f"input point PVI {estaca:g}",
                {"op": "input", "kind": "point", "point": [estaca, cota, 0]})
    entrada(base, doc, "input enter (fim dos PVIs)", {"op": "input", "kind": "enter"})
    entrada(base, doc, "input enter (curva 0)", {"op": "input", "kind": "enter"})
    entrada(base, doc, "input enter (cria o perfil)", {"op": "input", "kind": "enter"})
    time.sleep(1.0)
    textos = novas(antes, historico(base))
    if not textos:
        raise Falha("CREATEPROFILE não escreveu no history")
    perfis_depois = perfis_no_desenho(base, doc)
    if len(perfis_depois) - len(perfis_antes) != 1:
        raise Falha(f"CREATEPROFILE deveria criar 1 perfil; AECC_PROFILE foi de "
                    f"{len(perfis_antes)} para {len(perfis_depois)}")
    return " | ".join(textos)


def preparo(base: Base, ctx: dict) -> None:
    """Desenho novo com o terreno e a rocha do prisma, e o eixo e o greide nativos (N1 de plugin_nativo)."""
    novo(base)
    salva(base, ctx["dwg"])
    r = base.pede("landxmlimport", {"op": "run", "cmd": f'LANDXMLIMPORT "{PRISMA_XML}"'})
    if r.get("ok") is False:
        raise Falha(f"LANDXMLIMPORT recusado: {r}")
    time.sleep(2.0)
    eixo = cria_eixo(base, [[500000, 7000000], [500000, 7000100]])
    cria_perfil(base, eixo, [(0, 4), (100, 3)])


def a1_dois_acessos(base: Base, ctx: dict) -> str:
    texts = cadastra(base, DADOS["A"], None, None, existem=False)
    exige(texts, "malha de escavação com")
    antes_b = foto(base, "TRS-ACESSO")
    texts = cadastra(base, DADOS["B"], None, None, existem=True)
    exige(texts, "malha de escavação com")
    depois = foto(base, "TRS-ACESSO")
    if depois.n <= antes_b.n:
        raise Falha("B não criou entidades na camada TRS-ACESSO")
    ctx["handles_a"] = antes_b.h
    if antes_b.h is not None and depois.h is not None:
        if not antes_b.h <= depois.h:
            raise Falha("entidades de A sumiram ao cadastrar B")
        ctx["handles_b"] = depois.h - antes_b.h
        como = "handles de B"
    else:
        ctx["handles_b"] = None
        como = "contagem de B (a query não trouxe handles)"
    ctx["n_b"] = depois.n - antes_b.n
    return f"A com {antes_b.n} entidades, B com {ctx['n_b']} ({como})"


def a2_redesenho_a(base: Base, ctx: dict) -> str:
    antes = foto(base, "TRS-ACESSO")
    texts = cadastra(base, DADOS["A"], "Acesso A", "ACESSO_01", existem=True)
    exige(texts, "malha de escavação com")
    depois = foto(base, "TRS-ACESSO")
    if depois.n != antes.n:
        raise Falha(f"redesenho de A mudou o total da camada: {antes.n} antes, {depois.n} depois")
    if ctx.get("handles_b") is not None and depois.h is not None:
        if not ctx["handles_b"] <= depois.h:
            raise Falha("handles de B sumiram ao redesenhar A")
        return f"total {depois.n} igual; handles de B continuam"
    return f"total {depois.n} igual (sem handles para conferir B)"


def a3_secoes(base: Base, ctx: dict) -> str:
    texts = escolhe_e_roda(base, "TRS_ACESSOSECOES", TITULO_SECOES_ACESSO, "Acesso A")
    exige(texts, "seções desenhadas")
    sec_a = foto(base, "TRS-ACESSO-SECOES")
    texts = escolhe_e_roda(base, "TRS_ACESSOSECOES", TITULO_SECOES_ACESSO, "Acesso B")
    exige(texts, "seções desenhadas")
    sec_ab = foto(base, "TRS-ACESSO-SECOES")
    if sec_ab.n <= sec_a.n:
        raise Falha("as seções de B não entraram na camada TRS-ACESSO-SECOES")
    secoes_b = sec_ab.h - sec_a.h if sec_a.h is not None and sec_ab.h is not None else None
    texts = escolhe_e_roda(base, "TRS_ACESSOSECOES", TITULO_SECOES_ACESSO, "Acesso A")
    exige(texts, "seções desenhadas")
    sec_depois = foto(base, "TRS-ACESSO-SECOES")
    if sec_depois.n != sec_ab.n:
        raise Falha(f"redesenho das seções de A mudou o total: {sec_ab.n} antes, {sec_depois.n} depois")
    if secoes_b is not None and sec_depois.h is not None and not secoes_b <= sec_depois.h:
        raise Falha("seções de B sumiram ao redesenhar as de A")
    return f"seções de A: {sec_a.n}; de B: {sec_ab.n - sec_a.n}; B mantida após redesenhar A"


def a4_volumes(base: Base, ctx: dict) -> str:
    dwg: Path = ctx["dwg"]
    partes = []
    for nome, slug, chave in (("Acesso A", "acesso_a", "A"), ("Acesso B", "acesso_b", "B")):
        csv_path = dwg.with_name(f"{dwg.stem}-acesso-{slug}-volumes.csv")
        csv_path.unlink(missing_ok=True)
        texts = escolhe_e_roda(base, "TRS_ACESSOVOLUMES", TITULO_VOLUMES_ACESSO, nome)
        exige(texts, "TRS_ACESSOVOLUMES: ")
        obtido = ler_totais_csv(csv_path)
        esperado = oraculo(ctx["cli"], escreve_txt(ctx["tmp"] / f"oraculo-{slug}.txt", DADOS[chave]))
        compara_totais(obtido, esperado, nome)
        partes.append(f"{nome}: corte {obtido['corte_total']:.3f}, aterro {obtido['aterro']:.3f} m³")
    return "; ".join(partes) + " (CSV = oráculo, ±0,001 m³)"


def a5_avisos(base: Base, ctx: dict) -> str:
    dados_b = dados_form("Acesso B", "4", rampa="0,1")
    txt = escreve_txt(ctx["tmp"] / "rampa-0-1.txt", dados_b)
    rc, _out, err = rodar_cli(ctx["cli"], ["volumes", str(txt)])
    if rc != 0:
        raise Falha(f"oráculo saiu com {rc} para a rampa de 0,1%: {err.strip()[:200]}")
    if "acima da máxima" not in err:
        raise Falha("o oráculo não acusa rampa acima de 0,1% no Greide do prisma; pare e relate (A5)")
    texts = cadastra(base, dados_b, "Acesso B", "ACESSO_02", existem=True)
    exige(texts, "malha de escavação com")
    exige(texts, "acima da máxima")
    return "oráculo e CAD: aviso «acima da máxima» com rampa máxima de 0,1%"


def a6_desfazer(base: Base, ctx: dict) -> str:
    antes = foto(base, "TRS-ACESSO")
    texts = cadastra(base, dados_form("Acesso C", "5"), None, None, existem=True)
    exige(texts, "malha de escavação com")
    com_c = foto(base, "TRS-ACESSO")
    if com_c.n <= antes.n:
        raise Falha("«Acesso C» não criou entidades")
    desfaz(base)
    depois = foto(base, "TRS-ACESSO")
    como = conferir_mesmos(antes, depois, "após desfazer")
    dump = dump_janela_de_acessos(base)
    if "Acesso A" in dump:
        if "Acesso C" in dump:
            raise Falha("«Acesso C» continua na janela de escolha depois do desfazer")
        lista = "«Acesso C» fora da janela de escolha"
    else:
        ctx.setdefault("nao_verificado", []).append(
            "A6: a janela de escolha do TRS_ACESSO não mostra a lista de acessos no state; "
            "não conferi se «Acesso C» saiu dela"
        )
        lista = "lista da janela não visível no state"
    return f"C criou {com_c.n - antes.n} entidades; após o undo: {como}; {lista}"


def c1_canal_junto(base: Base, ctx: dict) -> str:
    acesso_antes = [foto(base, camada) for camada in CAMADAS_ACESSO]
    preencher_secao_tipo(base, SECAO_PRISMA)
    exige(usar_desenho(base, "TOPOGRAFIA", "Rocha", "Alignment 1", "Profile 1"), "fonte = desenho gravada")
    exige(roda(base, "TRS_CANALDESVIO", ctx)[0], "malha de escavação com")
    exige(roda(base, "TRS_SECOES", ctx)[0], "seções desenhadas")
    acesso_depois_canal = [foto(base, camada) for camada in CAMADAS_ACESSO]
    for antes, depois, camada in zip(acesso_antes, acesso_depois_canal, CAMADAS_ACESSO):
        conferir_mesmos(antes, depois, f"{camada} depois do canal")
    canal_antes = [foto(base, camada) for camada in CAMADAS_CANAL]
    texts = cadastra(base, DADOS["A"], "Acesso A", "ACESSO_01", existem=True)
    exige(texts, "malha de escavação com")
    canal_depois = [foto(base, camada) for camada in CAMADAS_CANAL]
    for antes, depois, camada in zip(canal_antes, canal_depois, CAMADAS_CANAL):
        conferir_mesmos(antes, depois, f"{camada} depois de redesenhar A")
    contagens = ", ".join(f"{c}={f.n}" for c, f in zip(CAMADAS_CANAL, canal_depois))
    return f"acesso sem mudança após o canal; canal sem mudança após redesenhar A ({contagens})"


CASOS: list[tuple[str, Callable[[Base, dict], str]]] = [
    ("A1 dois acessos", a1_dois_acessos),
    ("A2 redesenho de A", a2_redesenho_a),
    ("A3 seções", a3_secoes),
    ("A4 volumes", a4_volumes),
    ("A5 avisos", a5_avisos),
    ("A6 desfazer", a6_desfazer),
    ("C1 canal junto", c1_canal_junto),
]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--bin", type=Path, required=True)
    ap.add_argument("--lib", type=Path, required=True)
    ap.add_argument("--cli", type=Path, required=True)
    ap.add_argument("--tempo", type=float, default=PRAZO_PADRAO)
    args = ap.parse_args()

    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trsul-acessos-") as tmp_str:
        tmp = Path(tmp_str)
        ctx: dict = {"tmp": tmp, "cli": args.cli, "dwg": tmp / "acessos.dwg", "nao_verificado": []}
        try:
            base = Base(args.bin, args.lib, tmp, tmp / "base.stderr", args.tempo)
        except Interrompido as e:
            print(f"INTERROMPIDO: {e}")
            return 1
        try:
            try:
                preparo(base, ctx)
            except Falha as e:
                print(f"FALHOU  preparo (desenho novo e LandXML): {e}")
                return 1
            for nome, fn in CASOS:
                try:
                    evid = fn(base, ctx)
                    print(f"ok  {nome}: {evid}")
                except Falha as e:
                    falhas += 1
                    print(f"FALHOU  {nome}: {e}")
        except Interrompido as e:
            print(f"INTERROMPIDO: {e}")
            return 1
        finally:
            base.fecha()
    for nota in ctx["nao_verificado"]:
        print(f"NAO VERIFICADO  {nota}")
    return 1 if falhas else 0


if __name__ == "__main__":
    raise SystemExit(main())

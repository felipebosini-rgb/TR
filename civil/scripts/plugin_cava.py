#!/usr/bin/env python3
"""Integração da cava no CAD (Parte D4): TRS_CAVA, TRS_CAVAVOLUMES, TRS_CAVATERRENOFINAL e TRS_CAVASECAO.

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin embarcada
(``OCS_BUNDLED_PLUGINS_DIR``) e roda os casos num desenho novo salvo numa pasta temporária, com o terreno
plano do LandXML gerado aqui (cota 0, de (-20,-20) a (80,80)). As polilinhas são criadas pela automação,
com elevação e bulge (ver ``cria_polilinha``). Os volumes são conferidos com o ``trsul-civil cava`` (oráculo
independente) quando a conta é de uma geometria que o oráculo digita (semicírculo com cordas, retângulo 30 x 10).

- C1 preparo: desenho novo, LandXML plano, ``save`` numa pasta temporária ANTES de qualquer comando da cava.
  P1 = retângulo 20 x 10 (0,0)-(20,10), fechada, elevação -5; P2 = (60,10) (40,10) (40,0) (60,0), fechada,
  elevação -5, bulge +1 SÓ no último vértice (60,0): o trecho de fechamento vira semicírculo para fora (até
  x = 65); P3 = retângulo (40,40)-(46,44), fechada, elevação -5. Confere elevação e bulge lidos de volta.
- C2 ``TRS_CAVA`` por pré-seleção: P1 selecionada, ``TRS_CAVA`` e a janela enviada sem editar → «1880,840» e
  «CAVA_01»; na camada ``TRS-CAVA`` há ``CAVA_CONTORNO`` e ``CAVA_ENCONTRO``; na ``TRS-CAVA-RAIOS`` há
  ``CAVA_RAIO`` (e nenhum ``CAVA_RAIO`` na ``TRS-CAVA``); P1 tem um lance só, então não há ``CAVA_CRISTA`` nem
  ``CAVA_PE`` em nenhuma camada; superfícies AECC +1 («Cava 1 - escavação»); nenhuma face 3D no desenho.
- C3 regravar não duplica: ``TRS_CAVA`` de novo na «Cava 1» → as contagens por classe de cada camada da cava e
  as AECC são as de C2; «1880,840».
- C4 segunda cava, clique e arco: P3 selecionada, ``TRS_CAVA`` com «(nova cava)» e nome «Cava 2» → «CAVA_02».
  Depois ``TRS_CAVA`` na «Cava 2» com «escolher de novo os contornos» e o clique na P2 → volume da «Cava 2» =
  oráculo (cordas do semicírculo digitadas, patamar na cota -5), ± 0,001 m³, e maior que 1880,840. As cordas
  saem da regra do plugin (``civil_secao/src/contorno.rs``): raio R = 5, passo angular 2·acos(1 − f/R),
  n = ceil(π/passo); f = ``FLECHA_PADRAO`` (0,05, ``civil_secao/src/cava.rs``). Com f = 0,05, n = 12.
- C5 a cava segue a polilinha: P1 vira (0,0) (30,0) (30,10) (0,10) SEM trocar o handle; ``TRS_CAVA`` na «Cava 1»
  → volume = oráculo do retângulo 30 x 10 (± 0,001) e diferente de 1880,840. P1 volta a 20 x 10 e ``TRS_CAVA``
  de novo → «1880,840».
- C6 ``TRS_CAVAVOLUMES``: «Cava 1» → «1880,840» no histórico; o botão «Exportar CSV» (``panel_button`` com
  ``document_id``) grava o CSV ao lado do desenho, ``<desenho>-cava_1-volumes.csv`` (o slug de «Cava 1» é
  ``cava_1``: espaço vira sublinhado), com o corte total 1880,840; o botão «Terreno final» cria «Cava 1 -
  terreno final» (AECC +1).
- C7 ``TRS_CAVASECAO``: ``LINE`` (−10,5)–(30,5); ``TRS_CAVASECAO`` na «Cava 1», seleção da linha e Enter →
  «Corte A» com «125,00» na camada ``TRS-CAVA-SECOES`` e 2 marcas «A» na ``TRS-CAVA``.
- C8 desfazer: guarda os handles das camadas ``TRS-CAVA`` e ``TRS-CAVA-SECOES``; ``LINE`` (10,−10)–(10,20);
  ``TRS_CAVASECAO`` na «Cava 1» com as DUAS linhas → «2 corte(s)»; ``undo`` UMA vez → os handles das duas
  camadas voltam aos guardados.
- C9 salvar e reabrir: ``save`` e ``open`` do mesmo arquivo; ``TRS_CAVAVOLUMES`` na «Cava 1» → «1880,840»;
  ``TRS_CAVASECAO`` + Enter sem seleção → «Corte A» com «125,00» e nenhum «não existe mais».
- C10 cristas e pés (Parte 2B): P4 = retângulo 20 x 10 (0,60)-(20,70), fechada, elevação -5; ``TRS_CAVA`` com P4 selecionada, «(nova cava)», nome «Cava 3» e bermas em solo (altura 2, largura 1)
  pela janela. A conta dá 2 ``CAVA_CRISTA`` em z = -3 e z = -1 (camada ``TRS-CAVA-CRISTA``) e 2 ``CAVA_PE`` em
  z = -3 e z = -1 (camada ``TRS-CAVA-PE``), cada uma uma polilinha 3D fechada (o primeiro ponto repete o último:
  ``Forma::Poli3d`` não tem a flag de fechada). Depois, a «Cava 3» é regravada pelo ``TRS_CAVA`` (mesmas bermas) e
  as contagens por camada não mudam; um ``undo`` desfaz essa regravação e um segundo ``undo`` tira a cava nova
  inteira (contagens por camada e AECC voltam às de antes de C10). O terreno plano (-20,-20)-(80,80) cobre a cava
  inteira.

Uso (diretório atual = ``civil/``)::

    xvfb-run -a python3 -I scripts/plugin_cava.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \\
        --cli <trsul-civil> [--tempo 60]

Sai 0 só se TODOS os casos passam. Base sem resposta, ou linha de resposta fora do prazo, é falha
(código 1, nunca 0 sem conferir). Só biblioteca padrão. Não usa comandos ``TRS_SONDA_*``: o CI carrega o
plugin sem ``--features sondas``. ``SCRIPTCOMMANDS=1`` é obrigatório para o ``LANDXMLIMPORT``.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True  # não deixa ``__pycache__`` em civil/scripts

import argparse
import json
import math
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
CLIENTE = "ci-cava"
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
PRAZO_JANELA = 10.0
PRAZO_CALCULO = 30.0
TOLERANCIA_M3 = 0.001
SEM_PRAZO = object()

# Gabarito C1 (retângulo 20 x 10, cota -5, terreno 0, talude 1). Conta à mão, sem o código:
# V = 200·5 + 60·5²/2 + (2/3)·5³·n·sen(π/(2n)) = 1000 + 750 + (250/3)·n·sen(π/(2n)), com n = 30 cordas por canto
# (leque de 3°: ANGULO_LEQUE_PADRAO = 3° em civil_secao/src/cava.rs; n = max(ceil(90°/3°), ceil((π/2)·5/2)) = max(30, 4) = 30) → 1880,8399 m³.
# Antes de f679e9b8b o leque seguia a flecha 0,05: n = ceil((π/2)/(2·acos(1 − 0,05/5))) = 6, e o valor era 1879,410.
CORTE_ESPERADO_M3 = 1880.840
CORTE_ESPERADO = f"{CORTE_ESPERADO_M3:.3f}".replace(".", ",")  # o mesmo valor, como o CAD escreve na mensagem
FLECHA_PADRAO = 0.05  # civil_secao/src/cava.rs: FLECHA_PADRAO
PASSO_PADRAO = 2.0  # civil_secao/src/cava.rs: PASSO_PADRAO (padrão da janela)
FAIXA_BUSCA_PADRAO = 200.0  # cava_janela.rs: faixa_busca padrão da janela
TALUDE_SOLO = 1.0  # cava_janela.rs: talude.solo padrão
RAIO_SEMICIRCULO = 5.0  # P2: semicírculo de diâmetro 10 (bulge 1)
CORDAS_ESPERADAS = 12  # plano.md, seção 6: semicírculo R = 5 com f = 0,05

PAINEL_CAVA = "br.trsul.civil.cava"  # painel.rs: PAINEL_CAVA
BOTAO_TERRENO = "terreno_final_cava"
BOTAO_CSV = "exportar_csv_cava"
TITULO_ESCOLHA = "TRSul: cavas do desenho"
OPCAO_NOVA = "(nova cava)"
CAMADA_CAVA = "TRS-CAVA"
CAMADA_SECOES = "TRS-CAVA-SECOES"
CAMADA_RAIOS = "TRS-CAVA-RAIOS"  # cava.rs: CAMADA_CAVA_RAIOS (Parte 2B)
CAMADA_CRISTA = "TRS-CAVA-CRISTA"  # cava.rs: CAMADA_CAVA_CRISTA (Parte 2B)
CAMADA_PE = "TRS-CAVA-PE"  # cava.rs: CAMADA_CAVA_PE (Parte 2B)
CAMADAS_DA_CAVA = (CAMADA_CAVA, CAMADA_RAIOS, CAMADA_CRISTA, CAMADA_PE)
CLASSE_MARCA = "CAVA_SECAO_MARCA"
PATAMAR_C10 = [(0.0, 60.0), (20.0, 60.0), (20.0, 70.0), (0.0, 70.0)]  # (E, N), elevação -5
BERMAS_C10 = [("berma.solo.altura", "2"), ("berma.solo.largura", "1")]  # janela: altura 2, largura 1
COTAS_LANCES_C10 = (-3.0, -1.0)  # z dos lances das bermas (talude 1, patamar -5, terreno 0)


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
            SCRIPTCOMMANDS="1",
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
            req = {"protocol": 1, "request_id": f"c{self._n}", **req}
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


def espera_titulo(base: Base, titulo: str, prazo: float = PRAZO_JANELA) -> bool:
    fim = time.monotonic() + prazo
    while True:
        if titulo_da_janela(base) == titulo:
            return True
        if time.monotonic() >= fim:
            return False
        time.sleep(0.25)


def espera_parametros(base: Base, prazo: float = PRAZO_JANELA) -> str | None:
    """Espera a janela de parâmetros da cava («TRSul: cava (…)» ou «TRSul: nova cava»); devolve o título."""
    fim = time.monotonic() + prazo
    while True:
        titulo = titulo_da_janela(base)
        if titulo and (titulo.startswith("TRSul: cava (") or titulo == "TRSul: nova cava"):
            return titulo
        if time.monotonic() >= fim:
            return None
        time.sleep(0.25)


def doc_id(base: Base) -> int | None:
    estado = base.pede("state (document_id)", {"op": "state"}, envelope=True) or {}
    doc = procura_chave(estado, "document_id")
    return doc if isinstance(doc, int) else None


def envia(base: Base, rotulo: str, corpo: dict, doc: int | None = None) -> dict:
    """Envia ``corpo`` com envelope, ``client_id`` e ``document_id`` (quando há)."""
    req = {**corpo, "client_id": CLIENTE}
    if doc is None:
        doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    return base.pede(rotulo, req, envelope=True)


def historico(base: Base) -> list[str]:
    resposta = base.pede("history", {"op": "history"}, envelope=True) or {}
    return [str(e.get("text", "")) for e in resposta.get("entries", [])]


def novas(antes: list[str], depois: list[str]) -> list[str]:
    for k in range(len(antes) + 1):
        resto = antes[k:]
        if depois[: len(resto)] == resto:
            return depois[len(resto):]
    return depois


def textos_novos(base: Base, antes: list[str]) -> list[str]:
    time.sleep(0.5)
    return novas(antes, historico(base))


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
    r = envia(base, "save", {"op": "save", "path": str(caminho)})
    if r.get("ok") is not True:
        raise Falha(f"save falhou: {r}")


def abre(base: Base, caminho: Path) -> None:
    r = base.pede("open", {"op": "open", "path": str(caminho)})
    if r.get("ok") is not True:
        raise Falha(f"open falhou: {r}")
    time.sleep(1.0)


def acao(base: Base, valor: str) -> None:
    """``action plugin_dialog`` com o ``client_id`` do ``start`` (valor ``campo=…`` ou ``submit``)."""
    resposta = envia(base, f"action {valor}",
                     {"op": "action", "name": "plugin_dialog", "value": valor})
    if resposta.get("ok") is not True:
        raise Falha(f"a janela não aceitou «{valor}»: {resposta}")


def inicia(base: Base, comando: str) -> None:
    envia(base, f"start {comando}", {"op": "start", "cmd": comando})


def entrada(base: Base, rotulo: str, **campos) -> None:
    """Um passo ``input`` de comando: sem ``ok`` é falha, com a resposta."""
    resposta = envia(base, rotulo, {"op": "input", **campos})
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} não aceito: {json.dumps(resposta, ensure_ascii=False)[:300]}")


def seleciona(base: Base, rotulo: str, handles: list[str]) -> None:
    resposta = base.pede(rotulo, {"op": "select", "handles": handles}) or {}
    if procura_chave(resposta, "selected") != len(handles):
        raise Falha(f"{rotulo}: a base não confirmou a seleção de {len(handles)} entidade(s): {resposta}")


def desfaz(base: Base) -> None:
    base.pede("undo", {"op": "undo"})
    time.sleep(1.0)


def consulta(base: Base, rotulo: str, corpo: dict) -> list[dict]:
    resposta = base.pede(rotulo, {"op": "query", "limit": 5000, **corpo}) or {}
    entidades = resposta.get("entities")
    if not isinstance(entidades, list):
        raise Falha(f"{rotulo}: a resposta do query não traz entidades: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return entidades


def camada(base: Base, rotulo: str, nome: str, detalhe: bool = False) -> list[dict]:
    corpo: dict = {"layer": nome}
    if detalhe:
        corpo["detail"] = "full"
    return consulta(base, f"camada {nome} ({rotulo})", corpo)


def classes_do_carimbo(ent: dict) -> list[str]:
    """Classes do XDATA ``TRSUL_CIVIL`` (``values[0].String``) de uma entidade lida com ``detail: full``."""
    saida: list[str] = []

    def percorre(obj) -> None:
        if isinstance(obj, dict):
            valores = obj.get("values")
            if isinstance(valores, list) and valores and isinstance(valores[0], dict) \
                    and isinstance(valores[0].get("String"), str) \
                    and len(valores) > 1 and valores[1].get("Integer16") == 1:
                saida.append(valores[0]["String"])
            for v in obj.values():
                percorre(v)
        elif isinstance(obj, list):
            for v in obj:
                percorre(v)

    percorre(ent)
    return saida


def contagem_por_classe(base: Base, rotulo: str, nome: str) -> dict[str, int]:
    contagem: dict[str, int] = {}
    for ent in camada(base, rotulo, nome, detalhe=True):
        for classe in classes_do_carimbo(ent):
            contagem[classe] = contagem.get(classe, 0) + 1
    return contagem


def contagem_das_camadas(base: Base, rotulo: str) -> dict[str, dict[str, int]]:
    """Contagem por classe em cada camada da cava (``CAMADAS_DA_CAVA``)."""
    return {c: contagem_por_classe(base, f"{rotulo} ({c})", c) for c in CAMADAS_DA_CAVA}


def registro_do_carimbo(ent: dict) -> str | None:
    """Registro (``CAVA_NN``, terceiro valor do carimbo ``TRSUL_CIVIL``) de uma entidade com ``detail: full``."""
    def percorre(obj) -> str | None:
        if isinstance(obj, dict):
            valores = obj.get("values")
            if isinstance(valores, list) and len(valores) > 2 and isinstance(valores[0], dict) \
                    and isinstance(valores[0].get("String"), str) \
                    and valores[1].get("Integer16") == 1 and isinstance(valores[2].get("String"), str):
                return valores[2]["String"]
            for v in obj.values():
                achado = percorre(v)
                if achado is not None:
                    return achado
        elif isinstance(obj, list):
            for v in obj:
                achado = percorre(v)
                if achado is not None:
                    return achado
        return None

    return percorre(ent)


def aecc_handles(base: Base, rotulo: str) -> list[str]:
    """Handles das superfícies AECC (``query`` por entidades estendidas). O nome não vem na ``query``."""
    time.sleep(1.0)  # o LANDXMLIMPORT pode terminar depois da resposta
    ents = consulta(base, f"AECC ({rotulo})", {"type": "Extended Entity"})
    return sorted(str(e.get("handle")) for e in ents if e.get("class") == "AECC_TIN_SURFACE")


def faces_3d(base: Base, rotulo: str) -> int:
    return len(consulta(base, f"faces 3D ({rotulo})", {"type": "3D Face"}))


def corte_da_mensagem(texto: str) -> float | None:
    """O número de «corte total … m³» da mensagem (vírgula decimal, como o CAD escreve)."""
    casou = re.search(r"corte total (-?[0-9]+(?:[.,][0-9]+)?) m³", texto)
    return float(casou.group(1).replace(",", ".")) if casou else None


def cava_pela_mensagem(textos: list[str], rotulo: str) -> float:
    for texto in textos:
        if rotulo in texto and "corte total" in texto:
            valor = corte_da_mensagem(texto)
            if valor is not None:
                return valor
    raise Falha(f"sem mensagem de corte total da {rotulo} (history: {textos})")


# ───────────────────────────── oráculo (trsul-civil cava) ─────────────────────────────


def cordas_do_semicirculo(centro: tuple[float, float], raio: float, inicio: float, flecha: float) -> tuple[list[tuple[float, float]], int]:
    """Pontos internos do arco de 180 graus de ``inicio`` no sentido anti-horário, como o plugin os digita.

    Regra de ``civil_secao/src/contorno.rs``: passo = 2·acos(1 − f/R); n = ceil(π/passo) (mínimo 1);
    o arco tem n cordas e n − 1 pontos internos. Devolve os pontos internos e n.
    """
    passo = 2.0 * math.acos(1.0 - flecha / raio)
    n = max(1, math.ceil(math.pi / passo))
    pontos = []
    for k in range(1, n):
        angulo = inicio + math.pi * k / n
        pontos.append((centro[0] + raio * math.cos(angulo), centro[1] + raio * math.sin(angulo)))
    return pontos, n


def texto_cava(nome: str, patamares: list[tuple[str, float, list[tuple[float, float]]]]) -> str:
    """``.cava`` de esquema 1 (sem ``esquema = 2``): terreno plano na cota 0, talude 1, passo e flecha da janela.

    Cada patamar é (nome, cota, vértices (E, N)). Vértices como ``N; E`` (norte primeiro, como ``civil_cli``).
    """
    linhas = [
        "# oráculo do roteiro plugin_cava.py (cava digitada, sem o CAD)",
        "terreno.cota = 0",
        f"talude.solo = {TALUDE_SOLO:g}",
        f"passo = {PASSO_PADRAO:g}",
        f"flecha = {FLECHA_PADRAO:g}",
        f"faixa_busca = {FAIXA_BUSCA_PADRAO:g}",
    ]
    for n, (nome_pat, cota, vertices) in enumerate(patamares, start=1):
        linhas.append(f"patamar.{n}.nome = {nome_pat}")
        linhas.append(f"patamar.{n}.cota = {cota:g}")
        linhas.append(f"patamar.{n}.regularizacao = 0")
        for e, nn in vertices:
            linhas.append(f"patamar.{n}.vertice = {nn:.12f}; {e:.12f}")
    return "\n".join(linhas) + "\n"


def oraculo(cli: Path, texto: str) -> float:
    """Volume de corte total pelo ``trsul-civil cava`` (CSV ``grandeza;valor_m3`` na saída padrão)."""
    with tempfile.TemporaryDirectory(prefix="trsul-cava-oraculo-") as pasta:
        arquivo = Path(pasta) / "oraculo.cava"
        arquivo.write_text(texto, encoding="utf-8")
        rc, out, err = rodar_cli(cli, ["cava", str(arquivo)])
    if rc != 0:
        raise Falha(f"oráculo trsul-civil cava saiu com {rc}: {err.strip()[:200]}")
    for linha in out.splitlines():
        if linha.startswith("corte_total;"):
            return float(linha.split(";", 1)[1].strip().replace(",", "."))
    raise Falha(f"oráculo sem linha corte_total: {out[:200]}")


RETANGULO_20X10 = [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)]
RETANGULO_30X10 = [(0.0, 0.0), (30.0, 0.0), (30.0, 10.0), (0.0, 10.0)]
P2_CONTORNO_BASE = [(60.0, 10.0), (40.0, 10.0), (40.0, 0.0), (60.0, 0.0)]


def p2_com_arco(cli: Path) -> tuple[float, int]:
    """Oráculo da «Cava 2»: P2 com o semicírculo de fechamento em cordas (centro (60, 5), de (60,0) a (60,10))."""
    internos, n = cordas_do_semicirculo((60.0, 5.0), RAIO_SEMICIRCULO, -math.pi / 2.0, FLECHA_PADRAO)
    vertices = P2_CONTORNO_BASE + internos
    volume = oraculo(cli, texto_cava("Cava 2", [("Cava 2 - patamar", -5.0, vertices)]))
    return volume, n


# ───────────────────────────── polilinhas (D0: caminho de criação) ─────────────────────────────


def cria_polilinha(base: Base, pontos: list[tuple[float, float]], elevacao: float,
                   bulge_ultimo: float = 0.0) -> str:
    """Cria uma ``LwPolyline`` FECHADA com elevação e bulge do último vértice; devolve o handle.

    Caminho escolhido na D0 (ver o relatório): ``records_create`` com as propriedades serde da entidade.
    O ``entities_create`` recusa ``elevation`` (campo desconhecido) e o ``set_properties`` só muda o que já
    existe; por isso a elevação entra na criação.
    """
    doc = doc_id(base)
    vertices = [{"location": {"x": x, "y": y}, "bulge": bulge_ultimo if i == len(pontos) - 1 else 0.0,
                 "start_width": 0.0, "end_width": 0.0, "vertex_id": 0}
                for i, (x, y) in enumerate(pontos)]
    corpo = {"op": "records_create", "collection": "entities",
             "records": [{"type": "LwPolyline",
                          "properties": {"vertices": vertices, "is_closed": True,
                                         "elevation": elevacao}}]}
    resposta = envia(base, "records_create (polilinha)", corpo, doc)
    handles = procura_chave(resposta, "handles")
    if resposta.get("ok") is not True or not isinstance(handles, list) or not handles:
        raise Falha(f"polilinha não criada: {json.dumps(resposta, ensure_ascii=False)[:300]}")
    return str(handles[0])


def le_polilinha(base: Base, handle: str) -> dict:
    """A ``LwPolyline`` com ``detail: full`` (elevação e bulge lidos de volta)."""
    ents = consulta(base, f"query polilinha {handle}", {"type": "Polyline", "detail": "full"})
    for ent in ents:
        if str(ent.get("handle")) == handle:
            return ent
    raise Falha(f"polilinha {handle} não está no query")


def muda_vertice_x(base: Base, handle: str, indice: int, x: float) -> None:
    """Muda a coordenada X de um vértice pelo ``set_properties`` (o handle não muda)."""
    resposta = envia(base, f"set_properties vértice {indice}", {
        "op": "set_properties", "collection": "entities", "handle": handle,
        "updates": [{"path": f"/vertices/{indice}/location/x", "value": x}],
    })
    if resposta.get("ok") is not True:
        raise Falha(f"set_properties do vértice {indice} de {handle} recusado: {json.dumps(resposta, ensure_ascii=False)[:300]}")


# ───────────────────────────── janelas e comandos da cava ─────────────────────────────


def cava_janela(base: Base, rotulo: str, escolhe: str | None = None, nome: str | None = None,
                refazer: bool = False, cliques: list[tuple[str, list[float]]] | None = None,
                campos: list[tuple[str, str]] | None = None) -> list[str]:
    """``TRS_CAVA`` até a gravação. Com ``escolhe``, a janela «cavas do desenho» recebe a escolha e um envio;
    depois a janela de parâmetros recebe ``nome``, os ``campos`` (``id``, valor de um texto da janela), ``refazer``
    e o envio. ``cliques`` são pares (handle, ponto sobre a polilinha) entregues ao pedido de clique depois do
    envio. Devolve as mensagens novas."""
    antes = historico(base)
    inicia(base, "TRS_CAVA")
    if escolhe is not None:
        if not espera_titulo(base, TITULO_ESCOLHA):
            raise Falha(f"{rotulo}: a janela «{TITULO_ESCOLHA}» não abriu em {PRAZO_JANELA:g} s")
        acao(base, f"cava={escolhe}")
        acao(base, "submit")
    if espera_parametros(base) is None:
        raise Falha(f"{rotulo}: a janela de parâmetros da cava não abriu em {PRAZO_JANELA:g} s")
    if nome is not None:
        acao(base, f"nome={nome}")
    for campo, valor in campos or []:
        acao(base, f"{campo}={valor}")
    if refazer:
        acao(base, "refazer=true")
    acao(base, "submit")
    time.sleep(1.0)
    for i, (handle, ponto) in enumerate(cliques or []):
        time.sleep(1.0)
        entrada(base, f"{rotulo} clique {i + 1} (polilinha)", kind="entity", handle=handle,
                point=[ponto[0], ponto[1], 0])
    return textos_novos(base, antes)


def secao(base: Base, rotulo: str, escolhe: str | None = None,
          handles: list[str] | None = None) -> list[str]:
    """``TRS_CAVASECAO``: com ``escolhe``, a janela «cavas do desenho»; com ``handles``, a seleção entregue
    direto (``input kind=selection``) e depois o Enter. Sem ``handles``, só o Enter. Devolve as mensagens novas."""
    antes = historico(base)
    inicia(base, "TRS_CAVASECAO")
    if escolhe is not None:
        if not espera_titulo(base, TITULO_ESCOLHA):
            raise Falha(f"{rotulo}: a janela «{TITULO_ESCOLHA}» não abriu em {PRAZO_JANELA:g} s")
        acao(base, f"cava={escolhe}")
        acao(base, "submit")
        time.sleep(1.0)
    if handles is not None:
        entrada(base, f"{rotulo} seleção", kind="selection", handles=handles)
        time.sleep(0.5)
    entrada(base, f"{rotulo} enter", kind="enter")
    time.sleep(1.0)
    return textos_novos(base, antes)


def botao_do_painel(base: Base, rotulo: str, controle: str, prazo: float = PRAZO_CALCULO) -> list[str]:
    """``panel_button`` do painel de volumes da cava (com ``document_id``); espera a mensagem ``TRS_CAVA``."""
    antes = historico(base)
    envia(base, f"panel_button {controle} ({rotulo})",
          {"op": "panel_button", "panel_id": PAINEL_CAVA, "control_id": controle})
    fim = time.monotonic() + prazo
    while time.monotonic() < fim:
        time.sleep(0.5)
        if any("TRS_CAVA" in t for t in novas(antes, historico(base))):
            break
    return textos_novos(base, antes)


def desenha_linha(base: Base, rotulo: str, a: tuple[float, float], b: tuple[float, float]) -> str:
    """``LINE`` pelos dois pontos e Enter; devolve o handle da linha nova (exatamente uma)."""
    antes = {str(e.get("handle")) for e in consulta(base, f"Line antes ({rotulo})", {"type": "Line"})}
    inicia(base, "LINE")
    entrada(base, f"{rotulo} ponto 1", kind="point", point=[a[0], a[1], 0])
    entrada(base, f"{rotulo} ponto 2", kind="point", point=[b[0], b[1], 0])
    entrada(base, f"{rotulo} enter", kind="enter")
    time.sleep(0.5)
    depois = consulta(base, f"Line depois ({rotulo})", {"type": "Line"})
    novas_linhas = [str(e.get("handle")) for e in depois if str(e.get("handle")) not in antes]
    if len(novas_linhas) != 1:
        raise Falha(f"{rotulo}: LINE deveria criar 1 linha; criou {len(novas_linhas)}")
    return novas_linhas[0]


def conjunto_de_handles(ents: list[dict]) -> list[str]:
    return sorted(str(e.get("handle")) for e in ents)


def marcas_a(ents: list[dict]) -> int:
    """Textos com o valor «A» (marca do nome do corte), pelo JSON da entidade."""
    return sum(1 for e in ents if e.get("type") == "Text" and '"A"' in json.dumps(e, ensure_ascii=False))


def textos_com(ents: list[dict], trecho: str) -> int:
    return sum(1 for e in ents if trecho in json.dumps(e, ensure_ascii=False))


# ───────────────────────────── preparo e casos ─────────────────────────────

def landxml_plano(pasta: Path) -> Path:
    """LandXML com uma TIN plana «TN» (cota 0) de (-20,-20) a (80,80), dois triângulos (como ``sondas_cava_d3``)."""
    pontos = [(-20, -20), (80, -20), (80, 80), (-20, 80)]
    pnts = "".join(f'<P id="{i + 1}">{y} {x} 0</P>' for i, (x, y) in enumerate(pontos))
    arquivo = pasta / "terreno_plano_d4.xml"
    arquivo.write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<LandXML xmlns="http://www.landxml.org/schema/LandXML-1.2" version="1.2">\n'
        '<Surfaces><Surface name="TN"><Definition surfType="TIN">'
        f"<Pnts>{pnts}</Pnts><Faces><F>1 2 3</F><F>1 3 4</F></Faces>"
        "</Definition></Surface></Surfaces>\n</LandXML>\n",
        encoding="utf-8",
    )
    return arquivo


def preparo(base: Base, ctx: dict) -> None:
    """C1: desenho novo, salvo, LandXML plano e as três polilinhas, com a elevação e o bulge conferidos."""
    novo(base)
    salva(base, ctx["dwg"])
    xml = landxml_plano(ctx["tmp"])
    resposta = base.pede("LANDXMLIMPORT", {"op": "run", "cmd": f'LANDXMLIMPORT "{xml}"'})
    if resposta.get("ok") is False:
        raise Falha(f"LANDXMLIMPORT recusado: {resposta}")
    time.sleep(2.0)
    ctx["aecc_c1"] = aecc_handles(base, "C1 depois do LANDXMLIMPORT")
    if len(ctx["aecc_c1"]) != 1:
        raise Falha(f"LANDXMLIMPORT deveria criar 1 superfície AECC; há {len(ctx['aecc_c1'])}")
    ctx["p1"] = cria_polilinha(base, RETANGULO_20X10, -5.0)
    ctx["p2"] = cria_polilinha(base, P2_CONTORNO_BASE, -5.0, bulge_ultimo=1.0)
    ctx["p3"] = cria_polilinha(base, [(40.0, 40.0), (46.0, 40.0), (46.0, 44.0), (40.0, 44.0)], -5.0)


def confere_c1(base: Base, ctx: dict) -> str:
    p1, p2, p3 = (le_polilinha(base, ctx[k]) for k in ("p1", "p2", "p3"))
    e1, e2, e3 = (p["properties"]["elevation"] for p in (p1, p2, p3))
    if not (abs(float(e1) + 5.0) < 1e-9 and abs(float(e2) + 5.0) < 1e-9 and abs(float(e3) + 5.0) < 1e-9):
        raise Falha(f"elevações lidas de volta: P1={e1} P2={e2} P3={e3} (esperado -5, -5, -5)")
    verts = p2["properties"]["vertices"]
    bulges = [float(v["bulge"]) for v in verts]
    if not bulges or abs(bulges[-1] - 1.0) > 1e-9 or any(abs(b) > 1e-9 for b in bulges[:-1]):
        raise Falha(f"bulge lido de volta da P2 não é +1 só no último vértice: {bulges}")
    return f"P1 {ctx['p1']} P2 {ctx['p2']} P3 {ctx['p3']} com elevação -5/-5/-5 e bulge +1 no último vértice da P2"


def c2_pre_selecao(base: Base, ctx: dict) -> str:
    seleciona(base, "C2 select P1", [ctx["p1"]])
    antes_aecc = len(ctx["aecc_c1"])
    novas_c2 = cava_janela(base, "C2")
    texto = exige(novas_c2, "gravada em CAVA_01")
    if CORTE_ESPERADO not in texto:
        raise Falha(f"mensagem sem «{CORTE_ESPERADO}»: {texto}")
    cls = contagem_das_camadas(base, "C2")
    esperadas = {CAMADA_CAVA: ("CAVA_CONTORNO", "CAVA_ENCONTRO"), CAMADA_RAIOS: ("CAVA_RAIO",)}
    faltam = [f"{k} na {c}" for c, classes in esperadas.items() for k in classes if cls[c].get(k, 0) < 1]
    if faltam:
        raise Falha(f"classes sem entidade na camada certa: {faltam} (contagem {cls})")
    raio_fora = [c for c in CAMADAS_DA_CAVA if c != CAMADA_RAIOS and cls[c].get("CAVA_RAIO", 0)]
    if raio_fora:
        raise Falha(f"CAVA_RAIO fora da {CAMADA_RAIOS}: {raio_fora} (contagem {cls})")
    # P1 tem um lance só (sem bermas nem rocha): não há linha de crista nem de pé.
    lance = [f"{k} na {c}" for c in CAMADAS_DA_CAVA for k in ("CAVA_CRISTA", "CAVA_PE") if cls[c].get(k, 0)]
    if lance:
        raise Falha(f"a P1 tem um lance só, mas há {lance} (contagem {cls})")
    aecc = aecc_handles(base, "C2")
    ctx["aecc_c2"] = aecc
    ctx["cls_c2"] = cls
    if len(aecc) != antes_aecc + 1:
        raise Falha(f"AECC deveria subir de {antes_aecc} para {antes_aecc + 1}; ficou em {len(aecc)}")
    superf = [t for t in novas_c2 if "superfície «Cava 1 - escavação» criada" in t]
    if not superf:
        raise Falha(f"sem mensagem de superfície «Cava 1 - escavação» criada: {novas_c2}")
    faces = faces_3d(base, "C2")
    if faces != 0:
        raise Falha(f"há {faces} face(s) 3D no desenho; a cava não deveria desenhar faces")
    return f"{texto.split(': ', 1)[-1][:140]} | classes {cls} | AECC {antes_aecc}->{len(aecc)} | 0 faces 3D"


def c3_regravar(base: Base, ctx: dict) -> str:
    if "cls_c2" not in ctx:
        raise Falha("C3 depende de C2, que não passou")
    novas_c3 = cava_janela(base, "C3", escolhe="Cava 1")
    texto = exige(novas_c3, "gravada em CAVA_01")
    if CORTE_ESPERADO not in texto:
        raise Falha(f"regravação sem «{CORTE_ESPERADO}»: {texto}")
    cls = contagem_das_camadas(base, "C3")
    if cls != ctx["cls_c2"]:
        raise Falha(f"contagem por classe e camada mudou na regravação: {ctx['cls_c2']} -> {cls}")
    aecc = aecc_handles(base, "C3")
    if len(aecc) != len(ctx["aecc_c2"]):
        raise Falha(f"AECC mudou na regravação: {len(ctx['aecc_c2'])} -> {len(aecc)}")
    return f"classes e AECC ({len(aecc)}) iguais às de C2; {CORTE_ESPERADO}"


def c4_segunda_cava(base: Base, ctx: dict, cli: Path) -> str:
    seleciona(base, "C4 select P3", [ctx["p3"]])
    novas_c4 = cava_janela(base, "C4 nova", escolhe=OPCAO_NOVA, nome="Cava 2")
    exige(novas_c4, "gravada em CAVA_02")
    volume_oraculo_p2, n = p2_com_arco(cli)
    if n != CORDAS_ESPERADAS:
        raise Falha(f"cordas do semicírculo: n = {n}, esperado {CORDAS_ESPERADAS} (plano.md, seção 6)")
    # O clique cai na aresta esquerda de P2 (x = 40, entre (40,0) e (40,10)): dá o handle e um ponto sobre ela.
    novas_c4b = cava_janela(base, "C4 refazer com clique", escolhe="Cava 2", refazer=True,
                            cliques=[(ctx["p2"], [40.0, 5.0])])
    volume_cad = cava_pela_mensagem(novas_c4b, "Cava 2")
    if abs(volume_cad - volume_oraculo_p2) > TOLERANCIA_M3:
        raise Falha(f"Cava 2 (P2 com arco) CAD {volume_cad:.6f} != oráculo {volume_oraculo_p2:.6f} "
                    f"(diferença {volume_cad - volume_oraculo_p2:+.6f} m³)")
    if not volume_cad > CORTE_ESPERADO_M3:
        raise Falha(f"Cava 2 com arco deveria ser maior que {CORTE_ESPERADO}: {volume_cad:.6f}")
    ctx["volume_c4_cad"] = volume_cad
    ctx["volume_c4_oraculo"] = volume_oraculo_p2
    return f"Cava 2 CAD {volume_cad:.6f} = oráculo {volume_oraculo_p2:.6f} m³ (n = {n} cordas)"


def c5_segue_polilinha(base: Base, ctx: dict, cli: Path) -> str:
    oraculo_30 = oraculo(cli, texto_cava("Cava 1", [("patamar 1", -5.0, RETANGULO_30X10)]))
    muda_vertice_x(base, ctx["p1"], 1, 30.0)
    muda_vertice_x(base, ctx["p1"], 2, 30.0)
    novas_c5 = cava_janela(base, "C5 com P1 em 30 x 10", escolhe="Cava 1")
    volume_30 = cava_pela_mensagem(novas_c5, "Cava 1")
    if abs(volume_30 - oraculo_30) > TOLERANCIA_M3:
        raise Falha(f"com P1 em 30 x 10, CAD {volume_30:.6f} != oráculo {oraculo_30:.6f}")
    if abs(volume_30 - CORTE_ESPERADO_M3) < 1e-6:
        raise Falha("com P1 em 30 x 10 o volume ainda é o de 20 x 10: a cava não seguiu a polilinha")
    muda_vertice_x(base, ctx["p1"], 1, 20.0)
    muda_vertice_x(base, ctx["p1"], 2, 20.0)
    novas_c5b = cava_janela(base, "C5 volta a 20 x 10", escolhe="Cava 1")
    texto = exige(novas_c5b, CORTE_ESPERADO)
    return f"30 x 10: CAD {volume_30:.6f} = oráculo {oraculo_30:.6f}; volta a 20 x 10: {CORTE_ESPERADO} ({texto[-40:]})"


def c6_volumes(base: Base, ctx: dict) -> str:
    antes = historico(base)
    inicia(base, "TRS_CAVAVOLUMES")
    if not espera_titulo(base, TITULO_ESCOLHA):
        raise Falha("TRS_CAVAVOLUMES: a janela «cavas do desenho» não abriu")
    acao(base, "cava=Cava 1")
    acao(base, "submit")
    time.sleep(1.5)
    textos = textos_novos(base, antes)
    exige(textos, f"cava «Cava 1»: corte total {CORTE_ESPERADO} m³")
    aecc_antes = aecc_handles(base, "C6 antes do terreno final")
    # O TRS_CAVAVOLUMES já grava o CSV; apaga-o para provar que o botão grava e exige a mensagem.
    esperado_csv = ctx["dwg"].with_name(f"{ctx['dwg'].stem}-cava_1-volumes.csv")
    if not esperado_csv.is_file():
        raise Falha("o TRS_CAVAVOLUMES não gravou o CSV ao lado do desenho")
    esperado_csv.unlink()
    msgs_csv = botao_do_painel(base, "C6 Exportar CSV", BOTAO_CSV)
    casou = [t.rsplit("CSV: ", 1)[1].strip() for t in msgs_csv if "TRS_CAVAVOLUMES_CSV: CSV: " in t]
    if not casou:
        raise Falha(f"o botão Exportar CSV não respondeu «TRS_CAVAVOLUMES_CSV: CSV: …»: {msgs_csv}")
    antes_csv = Path(casou[0])
    if antes_csv.name != f"{ctx['dwg'].stem}-cava_1-volumes.csv" or not antes_csv.is_file():
        raise Falha(f"CSV não gravado ao lado do desenho com o nome esperado: {msgs_csv}; "
                    f"existe={antes_csv.exists()} pasta={sorted(os.listdir(antes_csv.parent))}")
    texto_csv = antes_csv.read_text(encoding="utf-8-sig")
    corte = None
    for linha in texto_csv.splitlines():
        if linha.startswith("corte_total;"):
            corte = linha.split(";", 1)[1].strip()
    if corte is None or abs(float(corte.replace(",", ".")) - CORTE_ESPERADO_M3) > TOLERANCIA_M3:
        raise Falha(f"corte total no CSV: {corte!r}, esperado {CORTE_ESPERADO}")
    terreno = botao_do_painel(base, "C6 Terreno final", BOTAO_TERRENO)
    if not any("superfície «Cava 1 - terreno final» criada" in t for t in terreno):
        raise Falha(f"botão Terreno final sem mensagem de criação: {terreno}")
    aecc_depois = aecc_handles(base, "C6 depois do terreno final")
    if len(aecc_depois) != len(aecc_antes) + 1:
        raise Falha(f"AECC deveria subir +1 com o terreno final: {len(aecc_antes)} -> {len(aecc_depois)}")
    ctx["terreno_final_c6"] = True
    return f"CSV {antes_csv.name} corte_total {corte}; Terreno final AECC {len(aecc_antes)}->{len(aecc_depois)}"


def c7_secao(base: Base, ctx: dict) -> str:
    ctx["linha1"] = desenha_linha(base, "C7 LINE", (-10.0, 5.0), (30.0, 5.0))
    novas_c7 = secao(base, "C7", escolhe="Cava 1", handles=[ctx["linha1"]])
    cam = {c: camada(base, "C7", c) for c in (CAMADA_SECOES, CAMADA_CAVA)}
    sec = cam[CAMADA_SECOES]
    if not (textos_com(sec, "Corte A") >= 1 and textos_com(sec, "125,00") >= 1):
        raise Falha("sem texto «Corte A» com «125,00» na camada TRS-CAVA-SECOES")
    if marcas_a(cam[CAMADA_CAVA]) != 2:
        raise Falha(f"marcas «A» na {CAMADA_CAVA}: {marcas_a(cam[CAMADA_CAVA])} (esperado 2)")
    exige(novas_c7, "1 corte(s) desenhado(s)")
    return f"Corte A com 125,00 em {CAMADA_SECOES}; 2 marcas A em {CAMADA_CAVA}"


def c8_desfazer(base: Base, ctx: dict) -> str:
    guardados = {c: conjunto_de_handles(camada(base, "C8 antes", c)) for c in (CAMADA_CAVA, CAMADA_SECOES)}
    ctx["linha2"] = desenha_linha(base, "C8 LINE", (10.0, -10.0), (10.0, 20.0))
    novas_c8 = secao(base, "C8", escolhe="Cava 1", handles=[ctx["linha1"], ctx["linha2"]])
    exige(novas_c8, "2 corte(s) desenhado(s)")
    desfaz(base)
    depois = {c: conjunto_de_handles(camada(base, "C8 depois do undo", c)) for c in (CAMADA_CAVA, CAMADA_SECOES)}
    for c in (CAMADA_CAVA, CAMADA_SECOES):
        if depois[c] != guardados[c]:
            raise Falha(f"{c}: handles depois do undo {depois[c]} != guardados {guardados[c]}")
    return f"2 cortes; um undo volta às duas camadas com os mesmos handles ({len(guardados[CAMADA_SECOES])} na seção)"


def c9_salvar_reabrir(base: Base, ctx: dict) -> str:
    salva(base, ctx["dwg"])
    abre(base, ctx["dwg"])
    antes = historico(base)
    inicia(base, "TRS_CAVAVOLUMES")
    if not espera_titulo(base, TITULO_ESCOLHA):
        raise Falha("C9 TRS_CAVAVOLUMES: a janela «cavas do desenho» não abriu depois de reabrir")
    acao(base, "cava=Cava 1")
    acao(base, "submit")
    time.sleep(1.5)
    volume = cava_pela_mensagem(textos_novos(base, antes), "Cava 1")
    if abs(volume - CORTE_ESPERADO_M3) > TOLERANCIA_M3:
        raise Falha(f"C9 volume depois de reabrir: {volume:.6f}, esperado {CORTE_ESPERADO}")
    sec_antes = set(conjunto_de_handles(camada(base, "C9 antes", CAMADA_SECOES)))
    novas_c9 = secao(base, "C9 sem seleção", escolhe="Cava 1")
    exige(novas_c9, "1 corte(s) desenhado(s)")  # prova que o Enter sem seleção redesenhou os cortes
    sec = camada(base, "C9", CAMADA_SECOES)
    if not sec_antes or set(conjunto_de_handles(sec)) & sec_antes:
        raise Falha("C9: as seções não foram redesenhadas (handles antigos ainda na camada)")
    if not (textos_com(sec, "Corte A") >= 1 and textos_com(sec, "125,00") >= 1):
        raise Falha("C9: sem «Corte A» com «125,00» depois de reabrir")
    if any("não existe mais" in t for t in novas_c9):
        raise Falha(f"C9: aviso «não existe mais» depois de reabrir: {novas_c9}")
    return f"salvo e reaberto; {CORTE_ESPERADO} (CAD {volume:.6f}); Corte A com 125,00 sem aviso"


def c10_cristas_e_pes(base: Base, ctx: dict) -> str:
    """Patamar com bermas: 2 cristas e 2 pés, em polilinhas 3D na cota real, nas camadas próprias.

    Regravar não duplica; dois undos (a regravação e a criação) tiram tudo.
    """
    antes = contagem_das_camadas(base, "C10 antes")
    antes_aecc = aecc_handles(base, "C10 antes")
    ctx["p4"] = cria_polilinha(base, PATAMAR_C10, -5.0)
    seleciona(base, "C10 select P4", [ctx["p4"]])
    novas = cava_janela(base, "C10", escolhe=OPCAO_NOVA, nome="Cava 3", campos=BERMAS_C10)
    exige(novas, "gravada em CAVA_03")
    depois = contagem_das_camadas(base, "C10 depois")
    for camada_nome, classe in ((CAMADA_CRISTA, "CAVA_CRISTA"), (CAMADA_PE, "CAVA_PE")):
        novos = depois[camada_nome].get(classe, 0) - antes[camada_nome].get(classe, 0)
        if novos != 2:
            raise Falha(f"{classe} na {camada_nome}: {novos} nova(s), esperado 2 (contagem {depois})")
    resumo = []
    for camada_nome, classe in ((CAMADA_CRISTA, "CAVA_CRISTA"), (CAMADA_PE, "CAVA_PE")):
        ents = [e for e in camada(base, f"C10 {classe}", camada_nome, detalhe=True)
                if registro_do_carimbo(e) == "CAVA_03"]
        zs = []
        for e in ents:
            props = e.get("properties") or {}
            pts = [v.get("position") for v in props.get("vertices", [])]
            if len(pts) < 3 or any(p is None for p in pts):
                raise Falha(f"{classe} sem vértices lidos: {json.dumps(e, ensure_ascii=False)[:200]}")
            if any(abs(a - b) > 1e-6 for a, b in zip(pts[0].values(), pts[-1].values())):
                raise Falha(f"{classe} não fecha: o último ponto não repete o primeiro ({pts[0]} x {pts[-1]})")
            cotas = {round(float(p["z"]), 6) for p in pts}
            if len(cotas) != 1:
                raise Falha(f"{classe} com cota variável: {sorted(cotas)}")
            zs.append(cotas.pop())
            for p in pts:
                if not (-8.0 <= float(p["x"]) <= 28.0 and 52.0 <= float(p["y"]) <= 78.0):
                    raise Falha(f"{classe} fora da região do patamar: {p}")
        if len(zs) != 2 or any(min(abs(z - c) for c in COTAS_LANCES_C10) > 1e-6 for z in zs) or zs[0] == zs[1]:
            raise Falha(f"{classe} em z {sorted(zs)}, esperado {list(COTAS_LANCES_C10)} (uma de cada)")
        resumo.append(f"{classe} z={sorted(zs)} em {camada_nome}")
    # Regravar a «Cava 3» (mesmas bermas) não muda as contagens por classe e camada: um pé duplicado no
    # redesenho aparece aqui, não só nos testes do FakeHost.
    novas_regrava = cava_janela(base, "C10 regravar", escolhe="Cava 3", campos=BERMAS_C10)
    exige(novas_regrava, "gravada em CAVA_03")
    regravada = contagem_das_camadas(base, "C10 regravada")
    if regravada != depois:
        raise Falha(f"regravar a Cava 3 mudou as contagens: {depois} -> {regravada}")
    # O primeiro undo desfaz a regravação (volta às contagens da 1ª gravação); o segundo tira a cava nova.
    desfaz(base)
    if contagem_das_camadas(base, "C10 undo da regravação") != depois:
        raise Falha("o undo da regravação não voltou às contagens da 1ª gravação")
    desfaz(base)
    depois_undo = contagem_das_camadas(base, "C10 depois do undo")
    if depois_undo != antes:
        raise Falha(f"os dois undos não tiraram a cava nova inteira: antes {antes}, depois {depois_undo}")
    aecc = aecc_handles(base, "C10 depois do undo")
    if len(aecc) != len(antes_aecc):
        raise Falha(f"AECC depois do undo: {len(aecc)}, esperado {len(antes_aecc)}")
    return "; ".join(resumo) + "; regravar não muda as contagens; dois undos (regravação e gravação) voltam às contagens e AECC de antes"


def casos(cli: Path) -> list[tuple[str, Callable[[Base, dict], str]]]:
    return [
        ("C2 TRS_CAVA por pré-seleção", c2_pre_selecao),
        ("C3 regravar não duplica", c3_regravar),
        ("C4 segunda cava, clique e arco", lambda b, c: c4_segunda_cava(b, c, cli)),
        ("C5 a cava segue a polilinha", lambda b, c: c5_segue_polilinha(b, c, cli)),
        ("C6 TRS_CAVAVOLUMES", c6_volumes),
        ("C7 TRS_CAVASECAO", c7_secao),
        ("C8 desfazer", c8_desfazer),
        ("C9 salvar e reabrir", lambda b, c: c9_salvar_reabrir(b, c)),
        ("C10 cristas e pés com bermas", c10_cristas_e_pes),
    ]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--bin", type=Path, required=True)
    ap.add_argument("--lib", type=Path, required=True)
    ap.add_argument("--cli", type=Path, required=True)
    ap.add_argument("--tempo", type=float, default=PRAZO_PADRAO)
    args = ap.parse_args()

    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trsul-cava-") as tmp_str:
        tmp = Path(tmp_str)
        ctx: dict = {"tmp": tmp, "dwg": tmp / "cava_d4.dwg"}
        try:
            base = Base(args.bin, args.lib, tmp, tmp / "base.stderr", args.tempo)
        except Interrompido as e:
            print(f"INTERROMPIDO: {e}")
            return 1
        try:
            try:
                preparo(base, ctx)
                print(f"PASSA  C1 preparo: {confere_c1(base, ctx)}")
            except Falha as e:
                print(f"FALHA  C1 preparo: {e}")
                return 1
            for nome, fn in casos(args.cli):
                try:
                    evid = fn(base, ctx)
                    print(f"PASSA  {nome}: {evid}")
                except Falha as e:
                    falhas += 1
                    print(f"FALHA  {nome}: {e}")
                    # Um comando ou janela que ficou aberto não pode atrapalhar o caso seguinte.
                    envia(base, "cancel (depois de falha)", {"op": "cancel"})
                    time.sleep(1.0)
        except Interrompido as e:
            print(f"INTERROMPIDO: {e}")
            return 1
        finally:
            base.fecha()
    return 1 if falhas else 0


if __name__ == "__main__":
    raise SystemExit(main())

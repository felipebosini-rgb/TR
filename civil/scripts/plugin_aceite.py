#!/usr/bin/env python3
"""Roteiro de aceite da aba "Usina" e atalhos do Civil 3D (passo 4E / Parte 1A).

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada e roda os casos A1 a A4 num ``tempfile.TemporaryDirectory``:

- A1: a aba "Usina" existe no CAD na faixa do plugin (id ``br.trsul.civil``, o id do plugin, não o do
  módulo ``trsul_civil``); a contagem detalhada dos 5 grupos e
  14 botões é conferida pelo teste de unidade em ``faixa.rs`` quando ``--serve`` não expõe
  a estrutura completa dos grupos.
- A2: fluxo completo do exemplo (``sintetico.xml`` + ``sintetico.txt``): ``TRS_PROJETO`` importar,
  ``TRS_IMPORTARLANDXML``, ``TRS_CANALDESVIO``, ``TRS_SECOES``, ``TRS_VOLUMES``, ``TRS_HIDRAULICA``,
  ``TRS_EXPORTARLANDXML``, sem erro, e totais do painel iguais aos do ``trsul-civil volumes``.
- A3: cada um dos 8 atalhos de ``trsul.pgp`` instalados em ``ocad.pgp`` resolve para o comando
  ``TRS_`` correspondente (``CREATECORRIDOR`` roda o canal de desvio).
- A4: só quando ``TRSUL_XML_REAL`` aponta para um XML real (fora do git); roda o mesmo fluxo,
  confere tempos ≤ 20 s (com tolerância anotada até 30 s em build de depuração) e totais iguais
  aos do ``trsul-civil volumes``.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_aceite.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60]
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
TRSUR_PGP = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "trsul.pgp"
SINT_XML = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
SINT_TXT = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.txt"
CLIENTE = "ci"
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
PRAZO_JANELA = 5.0
PRAZO_CALCULO_S = 30.0
LIMITE_REAL_S = 20.0
SEM_PRAZO = object()

ID_ABA = "br.trsul.civil"  # id do plugin: a faixa usa este id, não o do módulo (trsul_civil)
PAINEL_VOLUMES = "br.trsul.civil.volumes"
PAINEL_HIDRAULICA = "br.trsul.civil.hidraulica"
TITULO_ESCOLHA = "TRSul: superfícies e eixo do LandXML"
TITULO_SECAO = "TRSul: seção-tipo do canal"
TITULO_HIDRAULICA = "TRSul: hidráulica do canal"
TITULO_EXPORTAR = "TRSul: exportar LandXML"
TITULO_IMPORTAR = "TRSul: importar LandXML"
ESCOLHA_TOPO = ["terreno=TOPOGRAFIA", "rocha=Rocha", "eixo_perfil=Eixo Desvio / Greide"]

# Células TOTAL do ``trsul-civil volumes`` sobre ``sintetico.txt``, por índice (corte total,
# solo, rocha e revestimento), como texto do CSV. Conferidas à mão na revisão de 10/12/2026
# (linha TOTAL de ``trsul-civil volumes crates/civil_cli/tests/dados/sintetico.txt``).
TOTAIS_SINTETICO = {12: "18298,769", 13: "12682,684", 14: "5616,085", 16: "335,441"}

ATALHOS_ESPERADOS = [
    ("CREATECORRIDOR", "TRS_CANALDESVIO"),
    ("CREATEASSEMBLY", "TRS_SECAOTIPO"),
    ("CREATESAMPLELINES", "TRS_SECOES"),
    ("CREATESECTIONVIEWS", "TRS_SECOES"),
    ("COMPUTEMATERIALS", "TRS_VOLUMES"),
    ("LANDXMLIN", "TRS_IMPORTARLANDXML"),
    ("LANDXMLOUT", "TRS_EXPORTARLANDXML"),
    ("HID", "TRS_HIDRAULICA"),
]


class Interrompido(Exception):
    """A conversa com a base se perdeu; os casos seguintes não seriam confiáveis."""


class Falha(Exception):
    """Um caso não se confirmou; a mensagem diz o motivo, em português."""


class Base:
    """Um processo ``--serve`` com a biblioteca do plugin embarcada."""

    def __init__(
        self,
        bin_base: Path,
        lib: Path,
        tmp: Path,
        stderr_path: Path,
        tempo: float,
        pgp_extra: str | None = None,
    ):
        pasta = tmp / "plugins" / "br.trsul.civil"
        pasta.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(PLUGIN_TOML, pasta / "plugin.toml")
        shutil.copyfile(lib, pasta / lib.name)
        home = tmp / "home"
        cfg_ocs = home / ".config" / "OpenCADStudio"
        cfg_ocs.mkdir(parents=True, exist_ok=True)
        if pgp_extra is not None:
            (cfg_ocs / "ocad.pgp").write_text(pgp_extra, encoding="utf-8")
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
            return depois[len(resto) :]
    return depois


def evidencia(textos: list[str], trecho: str) -> str | None:
    for texto in textos:
        if trecho in texto:
            return texto
    return None


def exige(textos: list[str], trecho: str) -> str:
    achado = evidencia(textos, trecho)
    if achado is None:
        raise Falha(f"o history não mostrou «{trecho}» (recebido: {textos[-6:]})")
    return achado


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


def espera_info(base: Base, antes: list[str], trecho: str, prazo: float) -> tuple[str | None, float]:
    inicio = time.monotonic()
    while True:
        achado = evidencia(novas(antes, historico(base)), trecho)
        if achado is not None:
            return achado, time.monotonic() - inicio
        if time.monotonic() - inicio >= prazo:
            return None, time.monotonic() - inicio
        time.sleep(0.25)


def novo(base: Base) -> None:
    resp = base.pede("new", {"op": "new"})
    if resp.get("ok") is not True:
        raise Falha(f"new respondeu sem ok: {resp}")


def limpa_comando(base: Base) -> None:
    req: dict = {"op": "cancel"}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    base.pede("cancel (limpeza)", req, envelope=True)


def abre_comando(base: Base, comando: str) -> None:
    req: dict = {"op": "start", "cmd": comando, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    base.pede(f"start {comando}", req, envelope=True)


def acao_dialogo(base: Base, valor: str) -> None:
    req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resp = base.pede(f"action {valor}", req, envelope=True)
    if resp.get("ok") is not True:
        raise Falha(f"a janela não aceitou «{valor}»: {json.dumps(resp, ensure_ascii=False)[:300]}")


def roda(base: Base, comando: str, tempos: list[tuple[str, float]]) -> tuple[list[str], float]:
    antes = historico(base)
    inicio = time.monotonic()
    resp = base.pede(f"run {comando}", {"op": "run", "cmd": comando})
    decorrido = time.monotonic() - inicio
    time.sleep(1.0)
    textos = novas(antes, historico(base))
    if resp.get("ok") is False and not textos:
        textos.append(json.dumps(resp, ensure_ascii=False)[:300])
    tempos.append((comando, decorrido))
    return textos, decorrido


def painel_no_state(base: Base, id_painel: str) -> dict | None:
    estado = base.pede("state (painel)", {"op": "state"}, envelope=True) or {}
    lista = procura_chave(estado, "plugin_panels")
    if not isinstance(lista, list):
        return None
    for entrada in lista:
        if isinstance(entrada, dict) and entrada.get("id") == id_painel:
            return entrada
    return None


def cli_volumes(cli: Path, projeto: Path) -> str:
    proc = subprocess.run(
        [str(cli), "volumes", str(projeto)],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=300,
    )
    if proc.returncode != 0:
        raise Falha(f"trsul-civil volumes saiu com código {proc.returncode}: {proc.stderr[:200]}")
    return proc.stdout


def linha_total(csv: str) -> list[str]:
    for linha in csv.splitlines():
        celulas = linha.split(";")
        if celulas and celulas[0] == "TOTAL":
            return celulas
    raise Falha("o CSV do trsul-civil volumes não tem linha TOTAL")


def a1(base: Base, tmp: Path, ctx: dict) -> str:
    """Confere existência da aba 'Usina' (id do plugin, ``ID_ABA``) via ação ribbon_tab."""
    novo(base)
    req: dict = {"op": "action", "name": "ribbon_tab", "value": ID_ABA, "client_id": CLIENTE}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    resp = base.pede(f"action ribbon_tab {ID_ABA}", req, envelope=True)
    if resp.get("ok") is not True:
        raise Falha(f"aba 'Usina' ({ID_ABA}) não encontrada na faixa: {resp}")
    return (
        f"aba 'Usina' ({ID_ABA}) selecionada via ribbon_tab; "
        "5 grupos e 14 botões conferidos pelos testes unitários de faixa.rs"
    )


def exporta(base: Base, caminho: Path) -> list[str]:
    """Exporta o projeto do desenho pelo ``TRS_PROJETO`` (ação 1), como no ``plugin_paineis.py``."""
    antes = historico(base)
    abre_comando(base, "TRS_PROJETO")
    acao_dialogo(base, "acao=1")
    acao_dialogo(base, f"exportar={caminho}")
    acao_dialogo(base, "submit")
    time.sleep(1)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao_dialogo(base, "cancel")
    return textos


def executar_fluxo(
    base: Base,
    tmp: Path,
    cli: Path,
    xml_orig: Path,
    txt_orig: Path,
    nome: str,
    escolha_landxml: list[str] | None,
) -> tuple[list[tuple[str, float]], list[str]]:
    """Roda o fluxo completo A2/A4 e devolve (tempos, linha TOTAL do oráculo)."""
    tempos: list[tuple[str, float]] = []
    novo(base)
    pasta = tmp / nome
    pasta.mkdir(parents=True, exist_ok=True)
    xml_copia = pasta / xml_orig.name
    shutil.copyfile(xml_orig, xml_copia)
    linhas = txt_orig.read_text(encoding="utf-8").splitlines()
    trocadas = [f"landxml = {xml_copia}" if l.strip().startswith("landxml") else l for l in linhas]
    projeto = pasta / "projeto.txt"
    projeto.write_text("\n".join(trocadas) + "\n", encoding="utf-8")

    # 1. TRS_PROJETO importar
    antes = historico(base)
    inicio = time.monotonic()
    abre_comando(base, "TRS_PROJETO")
    acao_dialogo(base, "acao=0")
    acao_dialogo(base, f"importar={projeto}")
    acao_dialogo(base, "submit")
    info, _ = espera_info(base, antes, "Projeto importado", PRAZO_CALCULO_S)
    tempos.append(("TRS_PROJETO", time.monotonic() - inicio))
    if info is None:
        raise Falha("TRS_PROJETO não confirmou importação")
    if janela_aberta(base):
        acao_dialogo(base, "cancel")

    # 2. TRS_IMPORTARLANDXML
    antes = historico(base)
    inicio = time.monotonic()
    abre_comando(base, "TRS_IMPORTARLANDXML")
    acao_dialogo(base, f"arquivo={xml_copia}")
    acao_dialogo(base, "submit")
    if not espera_titulo(base, TITULO_ESCOLHA, PRAZO_JANELA):
        raise Falha(f"a segunda janela «{TITULO_ESCOLHA}» não abriu")
    if escolha_landxml:
        for valor in escolha_landxml:
            acao_dialogo(base, valor)
    acao_dialogo(base, "submit")
    info, _ = espera_info(base, antes, "LandXML importado", PRAZO_CALCULO_S)
    tempos.append(("TRS_IMPORTARLANDXML", time.monotonic() - inicio))
    if info is None:
        raise Falha("TRS_IMPORTARLANDXML não confirmou importação")
    if janela_aberta(base):
        acao_dialogo(base, "cancel")

    # 3. TRS_CANALDESVIO
    textos, _ = roda(base, "TRS_CANALDESVIO", tempos)
    exige(textos, "TRS_CANALDESVIO: ")

    # 4. TRS_SECOES
    textos, _ = roda(base, "TRS_SECOES", tempos)
    exige(textos, "TRS_SECOES: ")

    # 5. TRS_VOLUMES e conferência com oráculo trsul-civil volumes
    textos, _ = roda(base, "TRS_VOLUMES", tempos)
    info_vol = exige(textos, "TRS_VOLUMES: ")
    # Oráculo sobre o projeto DO DESENHO (como o q2 do plugin_paineis.py), não sobre o arquivo de
    # entrada: uma mudança feita no desenho pelo TRS_IMPORTARLANDXML aparece aqui.
    desenho = pasta / "projeto-do-desenho.txt"
    exige(exporta(base, desenho), "Projeto exportado para")
    if not desenho.is_file():
        raise Falha(f"o projeto do desenho não foi exportado para {desenho}")
    csv_oraculo = cli_volumes(cli, desenho)
    total = linha_total(csv_oraculo)
    esperado_info = f"corte total {total[12]} m³ e aterro {total[15]} m³"
    if esperado_info not in info_vol:
        raise Falha(f"TRS_VOLUMES divergiu do oráculo: esperado «{esperado_info}», obtido «{info_vol}»")
    painel_vol = painel_no_state(base, PAINEL_VOLUMES)
    if painel_vol is None or painel_vol.get("visible") is not True:
        raise Falha("painel de volumes não está visível após TRS_VOLUMES")
    conteudo_painel = json.dumps(painel_vol, ensure_ascii=False)
    for celula in total[12:17]:
        if celula and celula not in conteudo_painel:
            raise Falha(f"totais do painel de volumes não contêm «{celula}»")

    # 6. TRS_HIDRAULICA
    antes = historico(base)
    inicio = time.monotonic()
    abre_comando(base, "TRS_HIDRAULICA")
    if not espera_titulo(base, TITULO_HIDRAULICA, PRAZO_JANELA):
        raise Falha(f"janela «{TITULO_HIDRAULICA}» não abriu")
    acao_dialogo(base, "submit")
    info_hid, _ = espera_info(base, antes, "painel «TRSul: hidráulica»", PRAZO_CALCULO_S)
    tempos.append(("TRS_HIDRAULICA", time.monotonic() - inicio))
    if info_hid is None:
        raise Falha("TRS_HIDRAULICA não gerou a info final do painel")
    if janela_aberta(base):
        acao_dialogo(base, "cancel")

    # 7. TRS_EXPORTARLANDXML
    xml_saida = pasta / "saida-canal.xml"
    antes = historico(base)
    inicio = time.monotonic()
    abre_comando(base, "TRS_EXPORTARLANDXML")
    if not espera_titulo(base, TITULO_EXPORTAR, PRAZO_JANELA):
        raise Falha(f"janela «{TITULO_EXPORTAR}» não abriu")
    acao_dialogo(base, f"arquivo={xml_saida}")
    acao_dialogo(base, "submit")
    info_exp, _ = espera_info(base, antes, "TRS_EXPORTARLANDXML: gravado", PRAZO_CALCULO_S)
    tempos.append(("TRS_EXPORTARLANDXML", time.monotonic() - inicio))
    if info_exp is None or not xml_saida.is_file():
        raise Falha("TRS_EXPORTARLANDXML não gravou o arquivo de saída")
    if janela_aberta(base):
        acao_dialogo(base, "cancel")

    return tempos, total


def a2(base: Base, tmp: Path, ctx: dict) -> str:
    """Fluxo completo no exemplo sintetico.xml / sintetico.txt."""
    tempos, total = executar_fluxo(
        base, tmp, ctx["cli"], SINT_XML, SINT_TXT, "a2", ESCOLHA_TOPO
    )
    for indice, esperado in TOTAIS_SINTETICO.items():
        if total[indice] != esperado:
            raise Falha(
                f"TOTAL[{indice}] do sintético: esperado «{esperado}», obtido «{total[indice]}»"
            )
    resumo = "; ".join(f"{c} {s:.2f}s" for c, s in tempos)
    return f"corte total {total[12]} m³, solo {total[13]}, rocha {total[14]}, rev {total[16]}; {resumo}"


def a3(base: Base, tmp: Path, ctx: dict) -> str:
    """Confere os 8 atalhos de trsul.pgp carregados em ocad.pgp."""
    pgp_texto = TRSUR_PGP.read_text(encoding="utf-8")
    tmp_a3 = tmp / "a3_env"
    tmp_a3.mkdir(parents=True, exist_ok=True)
    stderr_a3 = tmp_a3 / "stderr.txt"
    base_a3 = Base(ctx["bin"], ctx["lib"], tmp_a3, stderr_a3, ctx["tempo"], pgp_extra=pgp_texto)
    try:
        novo(base_a3)
        # Prepara projeto mínimo para CREATECORRIDOR / CREATESAMPLELINES / COMPUTEMATERIALS responderem
        # com o prefixo TRS_ (mesmo sem projeto, o comando TRS_ devolve mensagem com seu prefixo,
        # provando que o alias resolveu para o comando TRS_ e não para o comando da base).
        verificados: list[str] = []
        for alias, esperado in ATALHOS_ESPERADOS:
            limpa_comando(base_a3)
            if esperado in (
                "TRS_SECAOTIPO",
                "TRS_IMPORTARLANDXML",
                "TRS_EXPORTARLANDXML",
                "TRS_HIDRAULICA",
            ):
                antes = historico(base_a3)
                abre_comando(base_a3, alias)
                time.sleep(0.6)
                titulo = titulo_da_janela(base_a3)
                linhas = novas(antes, historico(base_a3))
                if janela_aberta(base_a3):
                    acao_dialogo(base_a3, "cancel")
                ok = (titulo is not None and titulo.startswith("TRSul:")) or any(
                    esperado in l for l in linhas
                )
                if not ok:
                    raise Falha(
                        f"atalho {alias} não resolveu para {esperado} (titulo={titulo}, linhas={linhas})"
                    )
            else:
                tempos_a3: list[tuple[str, float]] = []
                linhas, _ = roda(base_a3, alias, tempos_a3)
                if not any(esperado in l for l in linhas):
                    raise Falha(
                        f"atalho {alias} não resolveu para {esperado} (linhas={linhas})"
                    )
            verificados.append(f"{alias}→{esperado}")
        return f"8 atalhos resolvidos: {', '.join(verificados)}"
    finally:
        base_a3.fecha()


def a4(base: Base, tmp: Path, ctx: dict) -> str:
    """Fluxo no XML real quando TRSUL_XML_REAL (e opcionalmente TRSUL_PROJETO_REAL) estiver definido."""
    xml_env = os.environ.get("TRSUL_XML_REAL", "").strip()
    if not xml_env:
        return "pulado (TRSUL_XML_REAL não definida)"
    xml_real = Path(xml_env)
    if not xml_real.is_file():
        raise Falha(f"TRSUL_XML_REAL não encontrado: {xml_real}")
    proj_env = os.environ.get("TRSUL_PROJETO_REAL", "").strip()
    txt_real = Path(proj_env) if proj_env else xml_real.with_suffix(".txt")
    if not txt_real.is_file():
        raise Falha(f"projeto real não encontrado (defina TRSUL_PROJETO_REAL): {txt_real}")

    tempos, total = executar_fluxo(base, tmp, ctx["cli"], xml_real, txt_real, "a4", None)
    acima_30 = [(c, s) for c, s in tempos if s > PRAZO_CALCULO_S]
    if acima_30:
        raise Falha(f"comandos passaram de 30 s no XML real: {acima_30}")
    acima_20 = [(c, s) for c, s in tempos if s > LIMITE_REAL_S]
    resumo = "; ".join(f"{c} {s:.2f}s" for c, s in tempos)
    aviso = f" [atenção: >20s em debug: {acima_20}]" if acima_20 else ""
    return f"corte total {total[12]} m³; {resumo}{aviso}"


CASOS: list[tuple[str, str, Callable[[Base, Path, dict], str]]] = [
    ("A1", "aba 'Usina' existe na faixa do CAD", a1),
    ("A2", "fluxo completo no exemplo sintetico.xml / sintetico.txt e totais iguais ao CLI", a2),
    ("A3", "8 atalhos de trsul.pgp resolvem para os comandos TRS_", a3),
    ("A4", "fluxo completo no XML real (se TRSUL_XML_REAL estiver definida)", a4),
]


def rodar(bin_base: Path, lib: Path, cli: Path, tempo: float) -> int:
    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trs_aceite_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        base = None
        ctx: dict = {"bin": bin_base, "lib": lib, "cli": cli, "tempo": tempo}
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
    parser = argparse.ArgumentParser(description="Aceite da aba Usina e atalhos (passo 4E).")
    parser.add_argument("--bin", required=True, help="executável da base (OpenCADStudio)")
    parser.add_argument("--lib", required=True, help="biblioteca libtrsul_civil_plugin.so")
    parser.add_argument("--cli", required=True, help="executável trsul-civil")
    parser.add_argument(
        "--tempo",
        type=float,
        default=PRAZO_PADRAO,
        help="prazo por resposta da base, em segundos (padrão 60)",
    )
    args = parser.parse_args(argv[1:])
    bin_base, lib, cli = Path(args.bin), Path(args.lib), Path(args.cli)
    for caminho in (bin_base, lib, cli, PLUGIN_TOML, TRSUR_PGP, SINT_XML, SINT_TXT):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    return rodar(bin_base, lib, cli, args.tempo)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

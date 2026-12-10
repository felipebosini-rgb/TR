#!/usr/bin/env python3
"""Integração do ``TRS_EXPORTARLANDXML`` no CAD (etapa 4F, parte B) e do terreno final que o
``TRS_CANALDESVIO`` desenha na camada ``TRS-DESVIO-TERRENO-FINAL``.

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada, como os outros roteiros, e roda os casos X1 a X6 num ``tempfile.TemporaryDirectory``.
O oráculo é o próprio binário ``trsul-civil`` (``exportar`` e ``ficha``) sobre o
projeto-exemplo; o desenho não é alterado pelo comando, e os casos conferem isso no ``state``.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_exportar.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60]

Cada caso imprime ``ok`` com a evidência ou ``FALHOU`` com o motivo; sai 0 só se todos passam.
Só biblioteca padrão. Código de saída 1 também quando a conversa com a base se perde.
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
EXEMPLO = RAIZ_CIVIL / "crates" / "civil_cli" / "exemplos" / "projeto-exemplo.txt"
SINT = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
CLIENTE = "ci"  # dono dos comandos de janela (start e action com este client_id)
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
PRAZO_JANELA = 5.0
PRAZO_CLI = 300
COMANDO = "TRS_EXPORTARLANDXML"
TITULO_EXPORTAR = "TRSul: exportar LandXML"
MSG_SEM_PROJETO = (
    "TRS_EXPORTARLANDXML: o desenho não tem projeto TRSul; rode TRS_IMPORTARLANDXML e "
    "TRS_SECAOTIPO (ou TRS_PROJETO)"
)
CAMADA_TERRENO = "TRS-DESVIO-TERRENO-FINAL"
BOM = "﻿"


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
        ``history``, ``start``, ``save`` e pelas ``action`` de janela).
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


SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo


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


def valor_do_campo(base: Base, campo: str) -> str:
    """Caminho que a janela mostra no campo ``campo`` (``plugin_dialog.values.<campo>.FilePath``)."""
    estado = base.pede("state (campo)", {"op": "state"}, envelope=True) or {}
    dialogo = procura_chave(estado, "plugin_dialog")
    valores = dialogo.get("values") if isinstance(dialogo, dict) else None
    valor = valores.get(campo) if isinstance(valores, dict) else None
    if isinstance(valor, dict) and isinstance(valor.get("FilePath"), str):
        return valor["FilePath"]
    raise Falha(f"a janela não mostra o campo «{campo}»: {json.dumps(dialogo, ensure_ascii=False)[:300]}")


def doc_id(base: Base) -> int | None:
    estado = base.pede("state (document_id)", {"op": "state"}, envelope=True) or {}
    doc = procura_chave(estado, "document_id")
    return doc if isinstance(doc, int) else None


def estado_documento(base: Base) -> dict:
    """``documents[0]`` do ``state``: traz ``dirty`` e ``revision`` do desenho."""
    estado = base.pede("state (documento)", {"op": "state"}, envelope=True) or {}
    documentos = procura_chave(estado, "documents")
    if not isinstance(documentos, list) or not documentos or not isinstance(documentos[0], dict):
        raise Falha(f"o state não traz documents: {json.dumps(estado, ensure_ascii=False)[:300]}")
    return documentos[0]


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


def exige(textos: list[str], trecho: str) -> str:
    for texto in textos:
        if trecho in texto:
            return texto
    raise Falha(f"o history não mostrou «{trecho}»")


def sucesso(resposta: dict, rotulo: str) -> None:
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} respondeu sem ok: {json.dumps(resposta, ensure_ascii=False)[:200]}")


def novo(base: Base) -> None:
    sucesso(base.pede("new", {"op": "new"}), "new")


def salva(base: Base, dwg: Path) -> None:
    req: dict = {"op": "save", "path": str(dwg)}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    sucesso(base.pede(f"save {dwg.name}", req, envelope=True), "save")
    if not dwg.is_file():
        raise Falha(f"o desenho não foi salvo em {dwg}")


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


def roda(base: Base, comando: str) -> list[str]:
    """Roda um comando (``run``) e devolve o history novo."""
    antes = historico(base)
    resposta = base.pede(f"run {comando}", {"op": "run", "cmd": comando})
    time.sleep(1)
    textos = novas(antes, historico(base))
    if resposta.get("ok") is False and not textos:
        textos.append(json.dumps(resposta, ensure_ascii=False)[:300])
    return textos


def conta(base: Base, camada: str | None = None, tipo: str | None = None) -> int:
    """Quantas entidades estão na camada e do tipo dados (``query`` legado)."""
    req: dict = {"op": "query"}
    if camada is not None:
        req["layer"] = camada
    if tipo is not None:
        req["type"] = tipo
    resposta = base.pede("query", req)
    if resposta.get("ok") is False:
        raise Falha(f"query recusada: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    contagem = procura_chave(resposta, "count")
    if isinstance(contagem, int):
        return contagem
    lista = procura_chave(resposta, "entities")
    if isinstance(lista, list):
        return len(lista)
    raise Falha(f"a resposta do query não traz contagem: {json.dumps(resposta, ensure_ascii=False)[:200]}")


def conta_faces(base: Base, camada: str) -> int:
    return conta(base, camada=camada, tipo="Face3D") or conta(base, camada=camada, tipo="3DFACE")


def camada_desligada(base: Base, nome: str) -> bool | None:
    resposta = base.pede("layers", {"op": "layers"}) or {}
    for camada in resposta.get("layers", []):
        if camada.get("name") == nome:
            return bool(camada.get("off"))
    return None


def importa_projeto(base: Base, tmp: Path, nome: str) -> Path:
    """Desenho novo com o projeto-exemplo importado por ``TRS_PROJETO`` (``landxml`` absoluto, para
    a cópia do LandXML dentro de ``tmp``). Devolve a pasta do caso."""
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
    return pasta


def cli(caminho_cli: Path, *args: str) -> tuple[int, str]:
    """Roda o ``trsul-civil`` com ``args``; devolve (código, saída padrão)."""
    proc = subprocess.run([str(caminho_cli), *args], capture_output=True, text=True,
                          encoding="utf-8", errors="replace", timeout=PRAZO_CLI)
    return proc.returncode, proc.stdout


def normaliza(texto: str) -> str:
    """Zera só ``date``/``time`` da raiz ``<LandXML>`` e o ``name`` do ``<Project …/>``."""
    def raiz(m: re.Match) -> str:
        return re.sub(r'(\s(?:date|time))="[^"]*"', r'\1=""', m.group(0))

    texto = re.sub(r"<LandXML\b[^>]*>", raiz, texto, count=1)
    return re.sub(r'(<Project\b[^>]*?\sname=)"[^"]*"', r'\1""', texto, count=1)


def faces_da_primeira_superficie(texto: str) -> int:
    """Quantos ``<F>`` tem a 1ª ``<Surface>`` do LandXML (o terreno final, no exportar)."""
    inicio = texto.index("<Surface ")
    fim = texto.index("</Surface>", inicio)
    return texto[inicio:fim].count("<F>")


def arquivos(pasta: Path) -> set[str]:
    return {p.name for p in pasta.iterdir()} if pasta.is_dir() else set()


def estado_igual(antes: dict, depois: dict) -> bool:
    return antes.get("revision") == depois.get("revision") and depois.get("dirty") is False


def x1(base: Base, tmp: Path, ctx: dict) -> str:
    pasta = importa_projeto(base, tmp, "x1")
    dwg = pasta / "desenho.dwg"
    salva(base, dwg)
    antes_doc = estado_documento(base)
    if antes_doc.get("dirty") is not False:
        raise Falha(f"o desenho salvo ainda está sujo: {antes_doc}")
    antes = historico(base)
    abre_comando(base, COMANDO)
    if not espera_titulo(base, TITULO_EXPORTAR, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_EXPORTAR}» não abriu em {PRAZO_JANELA:g} s")
    padrao = valor_do_campo(base, "arquivo")
    esperado_padrao = str(pasta / "desenho-canal.xml")
    if padrao != esperado_padrao:
        raise Falha(f"caminho sugerido «{padrao}» (esperado «{esperado_padrao}»)")
    xml = pasta / "canal.xml"
    acao(base, f"arquivo={xml}")
    acao(base, "submit")
    time.sleep(1.5)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao(base, "cancel")
        raise Falha("a janela continuou aberta depois do submit")
    gravado = exige(textos, f"{COMANDO}: gravado «")
    if not xml.is_file():
        raise Falha(f"o XML não existe: {xml}")
    ficha = pasta / "canal-secao-tipo.csv"
    if not ficha.is_file():
        raise Falha(f"a ficha não existe: {ficha}")
    depois_doc = estado_documento(base)
    if not estado_igual(antes_doc, depois_doc):
        raise Falha(f"o desenho mudou: antes {antes_doc}, depois {depois_doc}")
    codigo, oraculo = cli(ctx["cli"], "exportar", str(EXEMPLO))
    if codigo != 0:
        raise Falha(f"trsul-civil exportar do exemplo saiu com código {codigo}")
    codigo_f, oraculo_ficha = cli(ctx["cli"], "ficha", str(EXEMPLO))
    if codigo_f != 0:
        raise Falha(f"trsul-civil ficha do exemplo saiu com código {codigo_f}")
    texto_xml = xml.read_text(encoding="utf-8")
    if normaliza(texto_xml) != normaliza(oraculo):
        raise Falha("o XML gravado difere do trsul-civil exportar do exemplo (depois de zerar date/time/name)")
    bytes_ficha = ficha.read_bytes()
    if not bytes_ficha.startswith(BOM.encode("utf-8")):
        raise Falha("a ficha não começa pelo BOM")
    if bytes_ficha.decode("utf-8")[len(BOM):] != oraculo_ficha:
        raise Falha("a ficha difere do trsul-civil ficha do exemplo")
    ctx["xml_x1"] = xml
    ctx["oraculo_xml"] = tmp / "oraculo.xml"
    ctx["oraculo_xml"].write_text(oraculo, encoding="utf-8")
    return f"XML igual ao exportar do exemplo ({len(texto_xml)} caracteres); ficha com BOM; «{gravado[:60]}…»; desenho não mudou"


def x2(base: Base, tmp: Path, ctx: dict) -> str:
    # o XML gravado tem de voltar pelo LANDXMLIMPORT do TRSul: as duas superfícies entram (o
    # terreno final e a escavação), sem pontos avulsos
    xml = ctx.get("xml_x1")
    if xml is None:
        raise Falha("o X1 não gravou o XML (nada para reler)")
    novo(base)
    textos = roda(base, f'LANDXMLIMPORT "{xml}"')
    achado = exige(textos, "LANDXMLIMPORT: imported 0 survey point(s) and 2 surface(s)")
    return f"LANDXMLIMPORT do XML gravado: «{achado[-70:]}»"


def x3(base: Base, tmp: Path, ctx: dict) -> str:
    pasta = importa_projeto(base, tmp, "x3")
    dwg = pasta / "desenho.dwg"
    salva(base, dwg)
    antes_doc = estado_documento(base)
    arquivos_antes = arquivos(pasta)
    antes = historico(base)
    abre_comando(base, COMANDO)
    if not espera_titulo(base, TITULO_EXPORTAR, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_EXPORTAR}» não abriu em {PRAZO_JANELA:g} s")
    acao(base, "cancel")
    time.sleep(1)
    textos = novas(antes, historico(base))
    exige(textos, "Command cancelled")
    if janela_aberta(base):
        raise Falha("a janela continuou aberta depois do cancelar")
    if arquivos(pasta) != arquivos_antes:
        raise Falha(f"o cancelar gravou arquivos: {sorted(arquivos(pasta) - arquivos_antes)}")
    depois_doc = estado_documento(base)
    if not estado_igual(antes_doc, depois_doc):
        raise Falha(f"o cancelar mexeu no desenho: antes {antes_doc}, depois {depois_doc}")
    return "cancelar: «Command cancelled», nenhum arquivo, desenho não marcado como alterado"


def x4(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    textos = roda(base, COMANDO)
    achado = exige(textos, MSG_SEM_PROJETO)
    if janela_aberta(base):
        acao(base, "cancel")
        raise Falha("uma janela abriu sem projeto no desenho")
    return f"erro exato no history: «{achado[-120:]}»; nenhuma janela"


def x5(base: Base, tmp: Path, ctx: dict) -> str:
    xml = ctx.get("xml_x1")
    if xml is None:
        raise Falha("o X1 não gravou o XML (nada para comparar)")
    importa_projeto(base, tmp, "x5")
    inicio = time.monotonic()
    textos = roda(base, "TRS_CANALDESVIO")
    decorrido = time.monotonic() - inicio
    exige(textos, "TRS_CANALDESVIO: ")
    achado = exige(textos, "terreno final com ")
    if camada_desligada(base, CAMADA_TERRENO) is not True:
        raise Falha(f"a camada {CAMADA_TERRENO} não existe ou não está desligada")
    esperadas = faces_da_primeira_superficie(xml.read_text(encoding="utf-8"))
    faces = conta_faces(base, CAMADA_TERRENO)
    if faces != esperadas:
        raise Falha(f"{faces} Face3D na camada {CAMADA_TERRENO} (esperado {esperadas}, as <F> da 1ª superfície)")
    sucesso(base.pede("state (vivo)", {"op": "state"}, envelope=True), "state depois do canal")
    return f"{faces} Face3D na camada desligada, iguais às <F> da 1ª superfície; {achado[-60:]}; {decorrido:.2f} s"


def x6(base: Base, tmp: Path, ctx: dict) -> str:
    # TRS_CANALDESVIO duas vezes no exemplo: a 2ª rodada apaga as entidades da 1ª; ela não pode
    # passar de 30 s (limite de aceite; a medida do C2 está no relatório)
    importa_projeto(base, tmp, "x6")
    tempos = []
    for _ in range(2):
        inicio = time.monotonic()
        textos = roda(base, "TRS_CANALDESVIO")
        tempos.append(time.monotonic() - inicio)
        exige(textos, "TRS_CANALDESVIO: ")
        exige(textos, "terreno final com ")
    if tempos[1] > 30.0:
        raise Falha(f"a 2ª rodada do TRS_CANALDESVIO levou {tempos[1]:.2f} s (limite 30 s)")
    return f"1ª rodada {tempos[0]:.2f} s; 2ª rodada {tempos[1]:.2f} s (limite 30 s)"


CASOS: list[tuple[str, str, Callable[[Base, Path, dict], str]]] = [
    ("X1", "TRS_EXPORTARLANDXML com o projeto do exemplo: caminho sugerido, XML e ficha iguais ao CLI; desenho não muda", x1),
    ("X2", "o XML gravado volta pelo LANDXMLIMPORT do TRSul: 0 pontos e 2 superfícies", x2),
    ("X3", "cancelar a janela: nenhum arquivo, sem erro, desenho não marcado como alterado", x3),
    ("X4", "desenho sem projeto: a mensagem de erro exata e nenhuma janela", x4),
    ("X5", "TRS_CANALDESVIO: camada TRS-DESVIO-TERRENO-FINAL desligada, com as faces da 1ª superfície do XML", x5),
    ("X6", "TRS_CANALDESVIO duas vezes no exemplo: a 2ª rodada leva até 30 s", x6),
]


def rodar(bin_base: Path, lib: Path, caminho_cli: Path, tempo: float) -> int:
    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trs_exportar_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        base = None
        ctx: dict = {"cli": caminho_cli}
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
    parser = argparse.ArgumentParser(description="Integração do TRS_EXPORTARLANDXML (etapa 4F, parte B).")
    parser.add_argument("--bin", required=True, help="executável da base (OpenCADStudio)")
    parser.add_argument("--lib", required=True, help="biblioteca libtrsul_civil_plugin.so")
    parser.add_argument("--cli", required=True, help="executável trsul-civil")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo por resposta da base, em segundos (padrão 60)")
    args = parser.parse_args(argv[1:])
    bin_base, lib, caminho_cli = Path(args.bin), Path(args.lib), Path(args.cli)
    for caminho in (bin_base, lib, caminho_cli, EXEMPLO, SINT, PLUGIN_TOML):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    return rodar(bin_base, lib, caminho_cli, args.tempo)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

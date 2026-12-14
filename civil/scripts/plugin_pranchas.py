#!/usr/bin/env python3
"""Integração das pranchas automáticas e do PDF no CAD (Parte 3): TRS_PRANCHAS, casos P1 a P6.

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada, como ``plugin_canal.py``, e roda os casos num ``tempfile.TemporaryDirectory``. O projeto
é o ``sintetico.xml`` com a seção-tipo do exemplo, montado pela janela de cada comando.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_pranchas.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        --cli <trsul-civil> [--tempo 60] [--guardar-pdf <caminho.pdf>]

Ordem dos casos: P5, P4, P1, P3, P2, P6. Cada um imprime ``ok`` com a evidência ou ``FALHOU`` com
o motivo. P6 imprime o tempo de cada ``submit`` de TRS_PRANCHAS e falha se algum passar de 30 s.
``--guardar-pdf`` copia o PDF da P1 (depois de conferido no P3) para o caminho dado. Sai 0 só se
todos passam. Só biblioteca padrão.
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
SINT = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
CLIENTE = "ci"  # dono dos comandos de janela (start e action com este client_id)
PRAZO_PADRAO = 60.0
PRAZO_ENCERRAR = 10
PRAZO_JANELA = 5.0
PRAZO_FIM_S = 120.0  # teto da espera pelo fim de TRS_PRANCHAS (inclui o -PUBLISH)
PRAZO_SUBMIT_S = 30.0  # P6: teto de um submit de TRS_PRANCHAS
SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo
COMANDO = "TRS_PRANCHAS"
TITULO_PRANCHAS = "TRSul: pranchas"
TITULO_ESCOLHA = "TRSul: superfícies e eixo do LandXML"
TITULO_SECAO = "TRSul: seção-tipo do canal"
ESCOLHA_TOPO = ["terreno=TOPOGRAFIA", "rocha=Rocha", "eixo_perfil=Eixo Desvio / Greide"]
MARCADOR_FIM = "pranchas criadas"
MARCADOR_SEM_PROJETO = "TRS_PRANCHAS: o desenho não tem projeto TRSul"
MARCADOR_NAO_SALVO = "ainda não foi salvo"
PREFIXO_PP = "TRS-PP-"
PREFIXO_SE = "TRS-SE-"

# Valores da seção-tipo do projeto-exemplo (como no plugin_canal.py).
SECAO_EXEMPLO = {
    "geral.largura_fundo": "6",
    "geral.faixa_busca": "100",
    "esq.talude_solo": "1,5",
    "dir.talude_solo": "2",
    "esq.talude_rocha": "0,25",
    "dir.talude_rocha": "0,25",
    "esq.talude_aterro": "2",
    "dir.talude_aterro": "2",
    "esq.berma_solo_altura": "4",
    "dir.berma_solo_altura": "4",
    "esq.berma_solo_largura": "2",
    "dir.berma_solo_largura": "2",
    "esq.berma_rocha_altura": "5",
    "dir.berma_rocha_altura": "5",
    "esq.berma_rocha_largura": "3",
    "dir.berma_rocha_largura": "3",
    "esq.largura_transicao": "1,5",
    "dir.largura_transicao": "1,5",
    "rev.espessura_fundo": "0,15",
    "rev.espessura_taludes": "0,10",
    "rev.altura": "3",
    "rev.material": "concreto projetado",
}

# Geometria do formato A1 (folhas.rs) e padrões da janela (pranchas.rs, DadosPranchas::default).
PLANTA_LARGURA_MM = 801.0  # viewport da planta, paisagem A1
ESCALA_PLANTA = 500.0
SOBREPOSICAO_M = 20.0
# Valores que o roteiro fixa na janela antes de cada submit (ação ``campo=valor``, como na base).
VALORES_JANELA = ["formato=0", "escala_planta=500", "escala_secoes=200", "gerar=0"]
MARCADOR_PDF = "PDF gravado em"
MARCADORES_ERRO = ("falha", "não foi possível", "terminou sem gravar")
# Mensagem final de TRS_PRANCHAS: "N pranchas criadas (P planta/perfil, S seções)".
RE_MENSAGEM_FINAL = re.compile(r"(\d+) pranchas criadas \((\d+) planta/perfil, (\d+) seções\)")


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
        ``history``, ``start`` e pelas ``action`` de janela).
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


def importar_landxml(base: Base, arquivo: Path) -> list[str]:
    """Primeira janela (arquivo), segunda (escolha do TOPO) e submit; devolve o history novo."""
    antes = historico(base)
    abre_comando(base, "TRS_IMPORTARLANDXML")
    acao(base, f"arquivo={arquivo}")
    acao(base, "submit")
    if not espera_titulo(base, TITULO_ESCOLHA, PRAZO_JANELA):
        raise Falha(f"a segunda janela «{TITULO_ESCOLHA}» não abriu em {PRAZO_JANELA:g} s")
    for valor in ESCOLHA_TOPO:
        acao(base, valor)
    acao(base, "submit")
    time.sleep(1.5)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao(base, "cancel")
    return textos


def secao_tipo(base: Base) -> list[str]:
    """Preenche a janela de seção-tipo com o projeto-exemplo e confirma."""
    antes = historico(base)
    abre_comando(base, "TRS_SECAOTIPO")
    if not espera_titulo(base, TITULO_SECAO, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_SECAO}» não abriu em {PRAZO_JANELA:g} s")
    for campo, valor in SECAO_EXEMPLO.items():
        acao(base, f"{campo}={valor}")
    acao(base, "submit")
    time.sleep(1.5)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        acao(base, "cancel")
    return textos


def limpa_comando(base: Base) -> None:
    req: dict = {"op": "cancel"}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    base.pede("cancel (limpeza)", req, envelope=True)


def prepara(base: Base, tmp: Path, nome: str) -> Path:
    """Desenho novo com o LandXML sintético importado (cópia em ``tmp/nome``) e a seção-tipo do
    exemplo. Não salva o desenho. Devolve a cópia do LandXML."""
    novo(base)
    pasta = tmp / nome
    pasta.mkdir(parents=True, exist_ok=True)
    copia = pasta / "sintetico.xml"
    shutil.copyfile(SINT, copia)
    exige(importar_landxml(base, copia), "LandXML importado")
    exige(secao_tipo(base), "Seção-tipo gravada")
    return copia


def salva(base: Base, caminho: Path) -> None:
    base.pede("save", {"op": "save", "path": str(caminho)})
    if not caminho.is_file():
        raise Falha(f"o desenho não foi salvo em {caminho}")


def layouts(base: Base) -> list[str]:
    """Nomes de todos os layouts (consulta ``layouts`` da automação)."""
    resposta = base.pede("layouts", {"protocol": 1, "op": "layouts"}) or {}
    lista = procura_chave(resposta, "layouts")
    if not isinstance(lista, list):
        raise Falha(f"a consulta de layouts não trouxe a lista: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    return [str(item.get("name", "")) for item in lista if isinstance(item, dict)]


def layouts_trs(base: Base, prefixo: str) -> list[str]:
    return [nome for nome in layouts(base) if nome.startswith(prefixo)]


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


def volumes(cli: Path, arquivo: Path) -> tuple[int, str]:
    """Oráculo: ``trsul-civil volumes`` no projeto exportado (código de saída, stdout)."""
    proc = subprocess.run([str(cli), "volumes", str(arquivo)], capture_output=True,
                          text=True, encoding="utf-8", errors="replace", timeout=300)
    return proc.returncode, proc.stdout


def linhas_de_dados(csv: str) -> list[list[str]]:
    """Linhas do CSV sem o cabeçalho e sem a linha ``TOTAL`` (uma por seção transversal)."""
    linhas = [linha.split(";") for linha in csv.splitlines()[1:] if linha.strip()]
    return [c for c in linhas if c and c[0] != "TOTAL"]


def comprimento_do_eixo(sintetico: Path) -> float:
    """Atributo ``length`` do ``<Alignment>`` do LandXML (202,8319 no sintetico)."""
    texto = sintetico.read_text(encoding="utf-8")
    achado = re.search(r'<Alignment\b[^>]*\blength="([^"]+)"', texto)
    if achado is None:
        raise Falha("o LandXML não traz o atributo length do <Alignment>")
    return float(achado.group(1))


def folhas_de_planta(comprimento: float, escala: float = ESCALA_PLANTA,
                     largura_mm: float = PLANTA_LARGURA_MM, sobreposicao: float = SOBREPOSICAO_M) -> int:
    """Fórmula F (reimplementada aqui): folhas de planta e perfil para um eixo de ``comprimento``."""
    w = largura_mm * escala / 1000.0
    if comprimento <= w:
        return 1
    return math.ceil((comprimento - sobreposicao) / (w - sobreposicao))


def secoes_do_projeto(base: Base, cli: Path, pasta: Path) -> int | None:
    """Só evidência (não trava o caso): nº de seções transversais pelo ``volumes`` do projeto
    exportado. ``None`` se não foi possível medir (a conta G fica para o relatório)."""
    try:
        saida = pasta / "projeto.txt"
        exige(exporta(base, saida), "Projeto exportado para")
        codigo, csv = volumes(cli, saida)
    except Falha:
        return None
    return len(linhas_de_dados(csv)) if codigo == 0 else None


def espera_marcador(base: Base, antes: list[str], marcador: str, prazo: float) -> list[str]:
    """Espera até uma linha nova do history conter ``marcador``; devolve as linhas novas."""
    fim = time.monotonic() + prazo
    while True:
        textos = novas(antes, historico(base))
        if any(marcador in t for t in textos):
            return textos
        if time.monotonic() >= fim:
            raise Falha(f"o history não chegou a «{marcador}» em {prazo:g} s; últimas linhas: {textos[-3:]}")
        time.sleep(0.25)


def executa(base: Base, ctx: dict) -> tuple[list[str], float]:
    """Abre TRS_PRANCHAS, confirma a janela e mede o submit até a linha final (ou de erro).

    Devolve as linhas novas do history e o tempo do submit, que vai também para ``ctx['tempos']``.
    """
    antes = historico(base)
    abre_comando(base, COMANDO)
    if not espera_titulo(base, TITULO_PRANCHAS, PRAZO_JANELA):
        raise Falha(f"a janela «{TITULO_PRANCHAS}» não abriu em {PRAZO_JANELA:g} s")
    # Valores fixos da janela (índices aceitos pelo dialogo() de pranchas.rs): formato 0 = A1,
    # gerar 0 = «Planta e perfil + seções» (tudo). As escalas vão como texto.
    for campo in VALORES_JANELA:
        acao(base, campo)
    inicio = time.monotonic()
    acao(base, "submit")
    textos = espera_marcador(base, antes, MARCADOR_FIM, PRAZO_FIM_S)
    decorrido = time.monotonic() - inicio
    ctx.setdefault("tempos", []).append((f"submit {COMANDO}", decorrido))
    if janela_aberta(base):
        acao(base, "cancel")
    return textos, decorrido


def confere_pdf_gravado(textos: list[str]) -> str:
    """P1 e P2: a linha «PDF gravado em» existe e nenhuma linha nova de TRS_PRANCHAS é erro.

    O history põe marca na frente (``ⓘ`` para info, ``✕ INVALID:`` para erro), então a conta é
    «a linha tem ``TRS_PRANCHAS:`` e um dos marcadores de erro», e não «começa por».
    """
    erros = [t for t in textos
             if f"{COMANDO}:" in t and any(m in t for m in MARCADORES_ERRO)]
    if erros:
        raise Falha(f"o history mostrou erro de {COMANDO}: {erros[:2]}")
    return exige(textos, MARCADOR_PDF)[:90]


def p5(base: Base, tmp: Path, ctx: dict) -> str:
    novo(base)
    antes = historico(base)
    abre_comando(base, COMANDO)
    if espera_titulo(base, TITULO_PRANCHAS, PRAZO_JANELA):
        recusa = acao(base, "submit", recusa_ok=True)
        if recusa is None:
            raise Falha("o submit foi aceito sem projeto TRSul (deveria recusar)")
        modo = f"a janela abriu e o submit recusou com «{recusa[:70]}»"
    else:
        modo = "recusado antes da janela"
    textos = espera_marcador(base, antes, MARCADOR_SEM_PROJETO, PRAZO_JANELA * 4)
    if janela_aberta(base):
        acao(base, "cancel")
    trs = layouts_trs(base, "TRS-")
    if trs:
        raise Falha(f"layouts TRS- criados sem projeto: {trs}")
    return f"{modo}; history: «{exige(textos, MARCADOR_SEM_PROJETO)[:90]}»; nenhum layout TRS-"


def p4(base: Base, tmp: Path, ctx: dict) -> str:
    prepara(base, tmp, "p4")
    textos, tempo = executa(base, ctx)
    aviso = exige(textos, MARCADOR_NAO_SALVO)
    pp = layouts_trs(base, PREFIXO_PP)
    se = layouts_trs(base, PREFIXO_SE)
    if not pp or not se:
        raise Falha(f"layouts sem o desenho salvo: {len(pp)} TRS-PP e {len(se)} TRS-SE")
    pdfs = sorted(str(p) for p in tmp.rglob("*-pranchas.pdf"))
    if pdfs:
        raise Falha(f"PDF gerado com o desenho nunca salvo: {pdfs}")
    return (f"{len(pp)} TRS-PP e {len(se)} TRS-SE; history: «{aviso[:80]}»; nenhum PDF; {tempo:.2f} s")


def p1(base: Base, tmp: Path, ctx: dict) -> str:
    pasta = tmp / "p1"
    prepara(base, tmp, "p1")
    dwg = pasta / "sintetico.dwg"
    salva(base, dwg)
    comprimento = comprimento_do_eixo(pasta / "sintetico.xml")
    n_pp = folhas_de_planta(comprimento)
    textos, tempo = executa(base, ctx)
    msg = exige(textos, MARCADOR_FIM)
    linha_pdf = confere_pdf_gravado(textos)
    achado = RE_MENSAGEM_FINAL.search(msg)
    if achado is None:
        raise Falha(f"a mensagem final «{msg}» não tem o formato «N pranchas criadas (P planta/perfil, S seções)»")
    total, n_pp_msg, n_se = (int(g) for g in achado.groups())
    if n_pp_msg != n_pp:
        raise Falha(f"a mensagem diz {n_pp_msg} planta/perfil; a fórmula F com L = {comprimento:g} dá {n_pp}")
    if total != n_pp_msg + n_se:
        raise Falha(f"a mensagem diz {total} pranchas, mas {n_pp_msg} + {n_se} dá {n_pp_msg + n_se}")
    pp = layouts_trs(base, PREFIXO_PP)
    se = layouts_trs(base, PREFIXO_SE)
    if len(pp) != n_pp:
        raise Falha(f"{len(pp)} layouts TRS-PP (esperado {n_pp}, pela fórmula F com L = {comprimento:g})")
    if len(se) != n_se:
        raise Falha(f"{len(se)} layouts TRS-SE (a mensagem final diz {n_se} seções)")
    secoes = secoes_do_projeto(base, ctx["cli"], pasta)
    ctx["p1"] = {"n_pp": n_pp, "n_se": n_se, "total": total, "pdf": pasta / "sintetico-pranchas.pdf"}
    medido = "não medido" if secoes is None else str(secoes)
    return (f"TRS-PP {len(pp)} = F({comprimento:g}); TRS-SE {len(se)} = mensagem ({n_se}); "
            f"mensagem «{msg}»; history «{linha_pdf}»; seções medidas (evidência, sem conta G no roteiro): "
            f"{medido}; {tempo:.2f} s")


def p3(base: Base, tmp: Path, ctx: dict) -> str:
    info = ctx.get("p1")
    if info is None:
        raise Falha("o P1 não rodou, então não há PDF para conferir")
    pdf: Path = info["pdf"]
    if not pdf.is_file():
        raise Falha(f"o PDF {pdf} não existe")
    dados = pdf.read_bytes()
    if not dados.startswith(b"%PDF"):
        raise Falha("o arquivo não começa por %PDF")
    paginas = len(re.findall(rb"/Type\s*/Page(?!s)", dados))
    if paginas == 0:
        raise Falha("a contagem de /Type /Page deu 0 (o PDF pode estar comprimido: relatar)")
    if paginas != info["total"]:
        raise Falha(f"{paginas} páginas no PDF, {info['total']} layouts TRS-")
    if ctx.get("guardar_pdf"):
        shutil.copyfile(pdf, ctx["guardar_pdf"])
    return f"PDF com {paginas} páginas = {info['total']} layouts; {dados[:8]!r}; {pdf.stat().st_size} bytes"


def p2(base: Base, tmp: Path, ctx: dict) -> str:
    antes = sorted(layouts_trs(base, "TRS-"))
    textos, tempo = executa(base, ctx)
    exige(textos, MARCADOR_FIM)
    linha_pdf = confere_pdf_gravado(textos)
    depois = sorted(layouts_trs(base, "TRS-"))
    if antes != depois:
        raise Falha(f"a lista de layouts mudou: {antes} antes, {depois} depois")
    if len(depois) != len(set(depois)):
        raise Falha(f"layouts duplicados: {depois}")
    return f"mesma lista de {len(depois)} layouts TRS-, nada duplicado; history «{linha_pdf}»; {tempo:.2f} s"


def p6(base: Base, tmp: Path, ctx: dict) -> str:
    tempos = [(c, s) for c, s in ctx.get("tempos", []) if c.startswith("submit")]
    if not tempos:
        raise Falha("nenhum submit de TRS_PRANCHAS foi medido")
    resumo = "; ".join(f"{s:.2f} s" for _, s in tempos)
    lentos = [f"{s:.2f} s" for _, s in tempos if s > PRAZO_SUBMIT_S]
    if lentos:
        raise Falha(f"submit acima de {PRAZO_SUBMIT_S:g} s: {lentos}")
    return f"tempos de cada submit: {resumo} (limite {PRAZO_SUBMIT_S:g} s)"


CASOS: list[tuple[str, str, Callable[[Base, Path, dict], str]]] = [
    ("P5", "desenho novo sem projeto: TRS_PRANCHAS recusa e nenhum layout TRS- é criado", p5),
    ("P4", "projeto do sintético, desenho nunca salvo: layouts TRS-PP/TRS-SE existem, aviso, sem PDF", p4),
    ("P1", "desenho salvo, A1, tudo, PDF: contagens TRS-PP (F) e TRS-SE (G) e a mensagem final", p1),
    ("P3", "o PDF do P1 começa por %PDF e tem uma página por layout TRS-", p3),
    ("P2", "rodar de novo com os mesmos valores: mesma lista de layouts, nada duplicado", p2),
    ("P6", "tempo de cada submit de TRS_PRANCHAS; falha acima de 30 s", p6),
]


def rodar(bin_base: Path, lib: Path, cli: Path, tempo: float, guardar: Path | None) -> int:
    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trs_pranchas_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        base = None
        ctx: dict = {"cli": cli, "guardar_pdf": guardar}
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
    parser = argparse.ArgumentParser(description="Integração das pranchas e do PDF (Parte 3).")
    parser.add_argument("--bin", required=True, help="executável da base (OpenCADStudio)")
    parser.add_argument("--lib", required=True, help="biblioteca libtrsul_civil_plugin.so")
    parser.add_argument("--cli", required=True, help="executável trsul-civil")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo por resposta da base, em segundos (padrão 60)")
    parser.add_argument("--guardar-pdf", type=Path, default=None,
                        help="copia o PDF do P1 (depois de conferido) para este caminho")
    args = parser.parse_args(argv[1:])
    bin_base, lib, cli = Path(args.bin), Path(args.lib), Path(args.cli)
    for caminho in (bin_base, lib, cli, SINT, PLUGIN_TOML):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    return rodar(bin_base, lib, cli, args.tempo, args.guardar_pdf)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

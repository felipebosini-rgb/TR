#!/usr/bin/env python3
"""Integração do comando TRS_ENSECADEIRA3D no CAD (Parte 3 do passo B1): malhas, sólidos, desfazer e caso longo.

Autocontido (não importa outro roteiro). Sobe ``<bin> --serve`` com a biblioteca do plugin
embarcada, como ``plugin_projeto.py``, e roda os casos E1 a E5 contra a base real:

- E1 malha: planta (``TRS_ENSECADEIRA``) e depois ``TRS_ENSECADEIRA3D`` sem converter. Nº de
  ``PolyfaceMesh`` nas camadas ``TRS-ENSECADEIRA-3D-*`` = N da mensagem; zero ``3DSOLID``; uma
  camada por material; entidades da planta iguais às de antes.
- E2 repetir: rodar de novo não muda a contagem (não duplica).
- E3 sólido: ``TRS_ENSECADEIRA3D`` com a caixa marcada. Nº de ``3DSOLID`` = S = N; zero malhas;
  soma dos ``Volume=`` do MASSPROP (um sólido por vez) confere com a soma da mensagem a 1e-5.
- E4 desfazer: um ``undo`` depois de E3 volta ao estado de E2.
- E5 longo: eixo reto de 600 m, passo de estaca de 1 m, uma zona. Mede nº de corpos, vértices do
  maior, tempo do comando (malha e com caixa), e o maior tempo de uma conversão isolada (mesma
  operação do plugin: selecionar a malha e rodar ``CONVTOSOLID``). Procura ``deadline expired``.

A janela é conduzida pela automação (``start`` com o cliente ``ci``, depois ``action plugin_dialog``
com o mesmo ``client_id``). Cada caso imprime ``ok`` com a evidência ou ``FALHOU`` com o motivo.
Sai 0 só se todos passam.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/plugin_ensecadeira3d.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \
        [--cli <trsul-civil>] [--tempo 300]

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
SINTETICO = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
CLIENTE = "ci"  # dono dos comandos de janela (start e action com este client_id)
PRAZO_PADRAO = 300.0  # conversões longas: o prazo por resposta é maior que o do roteiro de projeto
PRAZO_ENCERRAR = 10
SEM_PRAZO = object()  # sentinela: a base não respondeu dentro do prazo

COMANDO_PLANTA = "TRS_ENSECADEIRA"
COMANDO_3D = "TRS_ENSECADEIRA3D"
PREFIXO_CAMADA = "TRS-ENSECADEIRA-3D-"
TRECHO_IMPORTADO = "Projeto importado para o desenho"
TOLERANCIA_VOLUME = 1e-5  # diferença relativa entre MASSPROP e a mensagem (E3)
# O sintetico.xml tem E ~500 000; somar 150 000 põe o projeto perto de E 650 000 (UTM típico).
DESLOCAMENTO_E = 150000.0

PADRAO_MENSAGEM = re.compile(r"TRSul: ensecadeira 3D «(.*)»: (\d+) corpos \((\d+) sólidos, (\d+) malhas\)")
# A linha do history vem com o marcador de informação («ⓘ») e espaços antes do nome do material.
PADRAO_MATERIAL = re.compile(r"^[\sⓘ]*(.+?): (\d+) corpos, ([0-9.,]+) m³ \(malha\)$")
PADRAO_VOLUME = re.compile(r"Volume=([-+0-9.eE]+)")
PADRAO_COORDENADA = re.compile(r"(<P id=\"\d+\">|<Start>|<End>|<Center>)\s*([-+0-9.eE]+)\s+([-+0-9.eE]+)")


class Interrompido(Exception):
    """A conversa com a base se perdeu; os casos seguintes não seriam confiáveis."""


class Falha(Exception):
    """Um caso não se confirmou; a mensagem diz o motivo, em português."""


class Resumo:
    """O que a mensagem do comando 3D disse: totais e (material, nº de corpos, volume)."""

    def __init__(self, nome: str, total: int, solidos: int, malhas: int, materiais: list[tuple[str, int, float]]):
        self.nome = nome
        self.total = total
        self.solidos = solidos
        self.malhas = malhas
        self.materiais = materiais

    def volume(self) -> float:
        return sum(v for _, _, v in self.materiais)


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
        """Envia ``req`` e devolve a resposta JSON. Conversa perdida levanta ``Interrompido``."""
        if envelope:
            self._n += 1
            req = {"protocol": 1, "request_id": f"e{self._n}", **req}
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


def sucesso(resposta: dict, rotulo: str) -> None:
    if resposta.get("ok") is not True:
        raise Falha(f"{rotulo} respondeu sem ok: {json.dumps(resposta, ensure_ascii=False)[:200]}")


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


def doc_id(base: Base) -> int | None:
    estado = base.pede("state (document_id)", {"op": "state"}, envelope=True) or {}
    doc = procura_chave(estado, "document_id")
    return doc if isinstance(doc, int) else None


def janela_aberta(base: Base) -> bool:
    estado = base.pede("state (janela)", {"op": "state"}, envelope=True) or {}
    return procura_chave(estado, "plugin_dialog") is not None


def historico(base: Base) -> list[str]:
    resposta = base.pede("history", {"op": "history"}, envelope=True) or {}
    return [str(e.get("text", "")) for e in resposta.get("entries", [])]


def novas(antes: list[str], depois: list[str]) -> list[str]:
    """Linhas de ``depois`` que não estavam em ``antes`` (o history guarda só as últimas linhas)."""
    for k in range(len(antes) + 1):
        resto = antes[k:]
        if depois[: len(resto)] == resto:
            return depois[len(resto):]
    return depois


def novo(base: Base) -> None:
    sucesso(base.pede("new", {"op": "new"}), "new")


def limpa_comando(base: Base) -> None:
    """Cancela um comando interativo que tenha ficado ativo; a resposta não importa aqui."""
    req: dict = {"op": "cancel"}
    doc = doc_id(base)
    if doc is not None:
        req["document_id"] = doc
    base.pede("cancel (limpeza)", req, envelope=True)


def janela(base: Base, cmd: str, passos: list[str]) -> tuple[list[str], float]:
    """Abre ``cmd`` com o cliente ``ci``, manda cada ação e devolve (linhas novas do history,
    segundos gastos na última ação). A última ação é o ``submit``, que roda o comando.

    Espera 1 s depois do ``submit`` e, se o diálogo ficou aberto, cancela uma vez.
    """
    antes = historico(base)
    doc = doc_id(base)
    inicio: dict = {"op": "start", "cmd": cmd, "client_id": CLIENTE}
    if doc is not None:
        inicio["document_id"] = doc
    base.pede(f"start {cmd}", inicio, envelope=True)
    duracao = 0.0
    for valor in passos:
        req: dict = {"op": "action", "name": "plugin_dialog", "value": valor, "client_id": CLIENTE}
        doc = doc_id(base)
        if doc is not None:
            req["document_id"] = doc
        inicio_passo = time.monotonic()
        base.pede(f"action {valor}", req, envelope=True)
        duracao = time.monotonic() - inicio_passo
    time.sleep(1)
    textos = novas(antes, historico(base))
    if janela_aberta(base):
        req = {"op": "action", "name": "plugin_dialog", "value": "cancel", "client_id": CLIENTE}
        base.pede("action cancel (diálogo ainda aberto)", req, envelope=True)
    return textos, duracao


def importa(base: Base, caminho: Path) -> list[str]:
    textos, _ = janela(base, "TRS_PROJETO", ["acao=0", f"importar={caminho}", "submit"])
    if not any(TRECHO_IMPORTADO in t for t in textos):
        raise Falha(f"o TRS_PROJETO não importou {caminho.name}: {[t for t in textos if 'projeto' in t.lower()][:3]}")
    return textos


def consulta(base: Base, rotulo: str, req: dict) -> dict:
    resposta = base.pede(rotulo, {"op": "query", **req}) or {}
    sucesso(resposta, rotulo)
    return resposta


def conta(base: Base, tipo: str | None = None) -> int:
    """Nº de entidades nas camadas ``TRS-ENSECADEIRA-3D-*`` (do tipo dado, se houver)."""
    req: dict = {"layer_prefix": PREFIXO_CAMADA, "limit": 1}
    if tipo is not None:
        req["type"] = tipo
    return int(consulta(base, f"query contagem {tipo or 'todas'}", req)["count"])


def entidades_3d(base: Base, tipo: str, detalhe: str = "summary") -> list[dict]:
    resposta = consulta(base, f"query {tipo}", {
        "layer_prefix": PREFIXO_CAMADA, "type": tipo, "detail": detalhe, "limit": 10000})
    if int(resposta["count"]) > len(resposta["entities"]):
        raise Falha(f"mais de 10000 entidades {tipo} nas camadas 3D; o roteiro não cobre esse caso")
    return resposta["entities"]


def camadas_3d(base: Base) -> tuple[int, dict]:
    """(total de entidades do desenho, nº de entidades por camada 3D).

    O total vem do ``entities`` (que não traz camadas); as camadas, do ``query`` nas camadas 3D
    com ``detail`` summary, lendo o campo ``layer`` de cada entidade.
    """
    resposta = base.pede("entities", {"op": "entities"}) or {}
    if "total" not in resposta:
        raise Falha(f"entities sem total: {json.dumps(resposta, ensure_ascii=False)[:200]}")
    q = consulta(base, "query camadas 3D", {"layer_prefix": PREFIXO_CAMADA, "detail": "summary", "limit": 10000})
    if int(q["count"]) > len(q["entities"]):
        raise Falha("mais de 10000 entidades nas camadas 3D; o roteiro não cobre esse caso")
    por_camada: dict[str, int] = {}
    for e in q["entities"]:
        camada = e.get("layer")
        if not isinstance(camada, str):
            raise Falha(f"query summary sem o campo layer: {json.dumps(e, ensure_ascii=False)[:200]}")
        por_camada[camada] = por_camada.get(camada, 0) + 1
    return int(resposta["total"]), por_camada


def planta(base: Base) -> int:
    """Entidades fora das camadas 3D: a planta e o resto do desenho."""
    total, por_camada = camadas_3d(base)
    return total - sum(n for camada, n in por_camada.items() if camada.startswith(PREFIXO_CAMADA))


def resumo(textos: list[str], rotulo: str) -> Resumo:
    """Lê a mensagem de ``TRS_ENSECADEIRA3D`` e as linhas por material do history."""
    erros = [t for t in textos if t.startswith(COMANDO_3D)]
    indices = [i for i, t in enumerate(textos) if PADRAO_MENSAGEM.search(t)]
    if not indices:
        raise Falha(f"{rotulo}: a mensagem do comando não apareceu no history" + (f"; erro: {erros}" if erros else ""))
    i = indices[-1]
    m = PADRAO_MENSAGEM.search(textos[i])
    if m is None:  # o índice veio da mesma lista; o teste só satisfaz o tipo
        raise Falha(f"{rotulo}: mensagem ilegível")
    materiais: list[tuple[str, int, float]] = []
    for linha in textos[i + 1:]:
        mat = PADRAO_MATERIAL.match(linha.strip())
        if mat:
            materiais.append((mat.group(1), int(mat.group(2)), float(mat.group(3).replace(",", "."))))
    return Resumo(m.group(1), int(m.group(2)), int(m.group(3)), int(m.group(4)), materiais)


def volume_massprop(base: Base, handle: str) -> float:
    """Volume de um sólido pelo MASSPROP (select do handle + run), lido do history."""
    antes = historico(base)
    sucesso(base.pede("select", {"op": "select", "handles": [handle]}), "select")
    sucesso(base.pede("run MASSPROP", {"op": "run", "cmd": "MASSPROP"}), "run MASSPROP")
    achados = [m.group(1) for t in novas(antes, historico(base)) for m in PADRAO_VOLUME.finditer(t)]
    if len(achados) != 1:
        raise Falha(f"MASSPROP do sólido {handle} deu {len(achados)} volumes no history (esperado 1)")
    return float(achados[0])


def rotulo_planta(base: Base) -> int:
    # Com ensecadeira no projeto, TRS_ENSECADEIRA abre antes a lista (escolher a existente ou nova)
    # e só depois a janela de parâmetros: são dois submits. Com um só, a janela de parâmetros fica
    # aberta, o janela() a cancela e a planta não é desenhada.
    textos, _ = janela(base, COMANDO_PLANTA, ["submit", "submit"])
    erros = [t for t in textos if t.startswith(COMANDO_PLANTA + ":")]
    if erros:
        raise Falha(f"{COMANDO_PLANTA} falhou: {erros[0]}")
    n = planta(base)
    if n <= 0:
        raise Falha(f"{COMANDO_PLANTA} não desenhou a planta (0 entidades fora das camadas 3D)")
    return n


def gera_landxml_utm(destino: Path) -> None:
    """Cópia do sintetico.xml com as coordenadas E deslocadas (E ~650 000, N ~7 000 000)."""
    texto = SINTETICO.read_text(encoding="utf-8")

    def desloca(m: re.Match) -> str:
        return f"{m.group(1)}{m.group(2)} {float(m.group(3)) + DESLOCAMENTO_E:.6f}"

    novo_texto, n = PADRAO_COORDENADA.subn(desloca, texto)
    if n == 0:
        raise Falha("sintetico.xml sem coordenadas reconhecíveis para o deslocamento")
    destino.write_text(novo_texto, encoding="utf-8")


def gera_landxml_reta(destino: Path) -> None:
    """Terreno plano (cota 12) em grade de 20 m e eixo reto de 600 m para o norte, E 650 000."""
    n0, e0 = 7000000.0, 650000.0
    pontos = []
    for i in range(41):  # N de 6999900 a 7000700
        for j in range(11):  # E de 649900 a 650100
            pontos.append(f'<P id="{i * 11 + j + 1}">{n0 - 100 + 20 * i:.4f} {e0 - 100 + 20 * j:.4f} 12.0000</P>')
    faces = []
    for i in range(40):
        for j in range(10):
            p1 = i * 11 + j + 1
            p2, p4 = p1 + 1, p1 + 11
            p3 = p4 + 1
            faces.append(f"<F>{p1} {p2} {p3}</F>")
            faces.append(f"<F>{p1} {p3} {p4}</F>")
    texto = (
        '<?xml version="1.0"?>\n'
        '<LandXML xmlns="http://www.landxml.org/schema/LandXML-1.2" version="1.2">\n'
        '<Units><Metric areaUnit="squareMeter" linearUnit="meter" volumeUnit="cubicMeter"/></Units>\n'
        '<Surfaces>\n<Surface name="TOPOGRAFIA"><Definition surfType="TIN"><Pnts>\n'
        + "\n".join(pontos)
        + "\n</Pnts><Faces>\n" + "\n".join(faces) + "\n</Faces></Definition></Surface>\n</Surfaces>\n"
        '<Alignments>\n<Alignment name="Reta 600" length="600" staStart="0"><CoordGeom>\n'
        f"<Line><Start>{n0:.6f} {e0:.6f}</Start><End>{n0 + 600:.6f} {e0:.6f}</End></Line>\n"
        "</CoordGeom></Alignment>\n</Alignments>\n</LandXML>\n"
    )
    destino.write_text(texto, encoding="utf-8")


def projeto_e1(landxml: Path) -> str:
    return (
        f"landxml = {landxml}\n"
        "superficie.terreno = TOPOGRAFIA\n"
        "superficie.rocha = Rocha\n"
        "eixo = Eixo Desvio\n"
        "estacas.intervalo = 20\n"
        "ensecadeira.principal.nome = Principal\n"
        "ensecadeira.principal.cota_crista = 24\n"
        "ensecadeira.principal.largura_crista = 6\n"
        "ensecadeira.principal.talude_montante = 2\n"
        "ensecadeira.principal.talude_jusante = 1,5\n"
        "ensecadeira.principal.material_casca = Enrocamento\n"
        "ensecadeira.principal.faixa_busca = 100\n"
        "ensecadeira.principal.zona.1 = nome=Nucleo; material=Argila; afastamento=0; largura_topo=3; "
        "rebaixo_topo=0; talude_montante=0,5; talude_jusante=0,5\n"
        "ensecadeira.principal.zona.2 = nome=Filtro; material=Filtro; afastamento=2; largura_topo=2; "
        "rebaixo_topo=0; talude_montante=0,7; talude_jusante=0,7\n"
    )


def projeto_e5(landxml: Path) -> str:
    return (
        f"landxml = {landxml}\n"
        "superficie.terreno = TOPOGRAFIA\n"
        "eixo = Reta 600\n"
        "estacas.intervalo = 1\n"
        "ensecadeira.reta.nome = Reta 600\n"
        "ensecadeira.reta.cota_crista = 20\n"
        "ensecadeira.reta.largura_crista = 4\n"
        "ensecadeira.reta.talude_montante = 2\n"
        "ensecadeira.reta.talude_jusante = 2\n"
        "ensecadeira.reta.material_casca = Enrocamento\n"
        "ensecadeira.reta.faixa_busca = 60\n"
        "ensecadeira.reta.zona.1 = nome=Nucleo; material=Argila; afastamento=0; largura_topo=3; "
        "rebaixo_topo=0; talude_montante=0,5; talude_jusante=0,5\n"
    )


def e1(base: Base, ctx: dict) -> str:
    novo(base)
    importa(base, ctx["projeto_e1"])
    ctx["planta"] = rotulo_planta(base)
    textos, _ = janela(base, COMANDO_3D, ["submit"])
    r = resumo(textos, "E1")
    malhas = conta(base, "PolyfaceMesh")
    solidos = conta(base, "3DSOLID")
    camadas = {c for c, _ in camadas_3d(base)[1].items() if c.startswith(PREFIXO_CAMADA)}
    if malhas != r.total:
        raise Falha(f"PolyfaceMesh nas camadas 3D = {malhas}, mensagem diz N = {r.total}")
    if solidos != 0:
        raise Falha(f"havia {solidos} 3DSOLID nas camadas 3D sem converter")
    if len(camadas) != len(r.materiais) or not r.materiais:
        raise Falha(f"{len(camadas)} camadas 3D para {len(r.materiais)} materiais na mensagem")
    if planta(base) != ctx["planta"]:
        raise Falha(f"a planta mudou: {ctx['planta']} antes, {planta(base)} depois")
    ctx["e1"] = {"n": r.total, "malhas": malhas}
    return (f"N={r.total} PolyfaceMesh 3D, 0 3DSOLID, {len(camadas)} camadas para {len(r.materiais)} materiais, "
            f"planta {ctx['planta']} entidades antes e depois")


def e2(base: Base, ctx: dict) -> str:
    if "e1" not in ctx:
        raise Falha("não rodado: E1 falhou")
    antes_n = conta(base)
    antes_planta = planta(base)
    textos, _ = janela(base, COMANDO_3D, ["submit"])
    r = resumo(textos, "E2")
    depois_n = conta(base)
    if r.total != ctx["e1"]["n"] or depois_n != antes_n or conta(base, "PolyfaceMesh") != ctx["e1"]["malhas"]:
        raise Falha(f"repetir mudou a contagem: N {ctx['e1']['n']} → {r.total}, 3D {antes_n} → {depois_n}")
    if planta(base) != antes_planta:
        raise Falha("repetir mudou a planta")
    ctx["e2"] = {"n": r.total, "entidades_3d": depois_n, "planta": antes_planta}
    return f"N={r.total} e {depois_n} entidades 3D, iguais às de E1 (não duplicou)"


def e3(base: Base, ctx: dict) -> str:
    if "e2" not in ctx:
        raise Falha("não rodado: E2 falhou")
    textos, _ = janela(base, COMANDO_3D, ["ensecadeira3d.converter=1", "submit"])
    r = resumo(textos, "E3")
    solidos = conta(base, "3DSOLID")
    malhas = conta(base, "PolyfaceMesh")
    if solidos != r.solidos or r.solidos != r.total or r.malhas != 0 or malhas != 0:
        raise Falha(f"sólidos no desenho {solidos}, mensagem S={r.solidos} N={r.total} malhas={r.malhas}, "
                    f"PolyfaceMesh 3D {malhas}")
    soma_massprop = 0.0
    for entidade in entidades_3d(base, "3DSOLID"):
        soma_massprop += volume_massprop(base, str(entidade["handle"]))
    soma_msg = r.volume()
    diferenca = abs(soma_massprop - soma_msg) / abs(soma_msg) if soma_msg else float("inf")
    if diferenca > TOLERANCIA_VOLUME:
        raise Falha(f"volume MASSPROP {soma_massprop:.6f} m³ × mensagem {soma_msg:.6f} m³: "
                    f"diferença relativa {diferenca:.3e} > {TOLERANCIA_VOLUME:g}")
    ctx["e3"] = {"n": r.total}
    return (f"S={r.solidos} = N={r.total}, 0 PolyfaceMesh 3D; MASSPROP {soma_massprop:.6f} m³ "
            f"× mensagem {soma_msg:.6f} m³; diferença relativa {diferenca:.3e}")


def e4(base: Base, ctx: dict) -> str:
    if "e3" not in ctx:
        raise Falha("não rodado: E3 falhou")
    sucesso(base.pede("undo", {"op": "undo"}), "undo")
    solidos = conta(base, "3DSOLID")
    malhas = conta(base, "PolyfaceMesh")
    total_3d = conta(base)
    ref = ctx["e2"]
    if solidos != 0 or malhas != ref["n"] or total_3d != ref["entidades_3d"] or planta(base) != ref["planta"]:
        raise Falha(f"após um undo: {solidos} 3DSOLID, {malhas} PolyfaceMesh (esperado {ref['n']}), "
                    f"{total_3d} entidades 3D (esperado {ref['entidades_3d']})")
    return f"um undo: 0 3DSOLID, {malhas} PolyfaceMesh, {total_3d} entidades 3D, como em E2"


def e5(base: Base, ctx: dict) -> str:
    longo = ctx["projeto_e5"]
    medidas: list[str] = []

    novo(base)
    importa(base, longo)
    textos, dur_malha = janela(base, COMANDO_3D, ["submit"])
    r = resumo(textos, "E5 malha")
    malhas = entidades_3d(base, "PolyfaceMesh", "full")
    vertices = []
    for e in malhas:
        props = e.get("properties") or {}
        if not isinstance(props.get("vertices"), list):
            raise Falha("query full não trouxe properties.vertices do PolyfaceMesh")
        vertices.append(len(props["vertices"]))
    if len(malhas) != r.total:
        raise Falha(f"E5: {len(malhas)} malhas no desenho, mensagem N={r.total}")
    max_vertices = max(vertices) if vertices else 0
    por_material = ", ".join(f"{m}: {n} corpos" for m, n, _ in r.materiais)
    medidas.append(f"malha: N={r.total} ({por_material}), vértices do maior={max_vertices}, "
                   f"tempo do comando {dur_malha:.3f} s")
    if any(t.startswith(COMANDO_3D + ":") for t in textos):
        raise Falha(f"E5 malha: erro do comando: {[t for t in textos if t.startswith(COMANDO_3D + ':')][0]}")

    # Conversão isolada: mesma operação do plugin (selecionar a malha, rodar CONVTOSOLID), uma por uma.
    novo(base)
    importa(base, longo)
    janela(base, COMANDO_3D, ["submit"])
    tempos: list[float] = []
    for e in entidades_3d(base, "PolyfaceMesh"):
        inicio = time.monotonic()
        sucesso(base.pede("select", {"op": "select", "handles": [str(e["handle"])]}), "select")
        sucesso(base.pede("run CONVTOSOLID", {"op": "run", "cmd": "CONVTOSOLID"}), "run CONVTOSOLID")
        tempos.append(time.monotonic() - inicio)
    if not tempos:
        raise Falha("E5 conversão: nenhuma malha para converter")
    medidas.append(f"conversão isolada: {len(tempos)} malhas, maior {max(tempos):.3f} s, soma {sum(tempos):.3f} s")

    # Caso real com a caixa marcada: tem de terminar, sem deadline expired.
    novo(base)
    importa(base, longo)
    textos, dur_total = janela(base, COMANDO_3D, ["ensecadeira3d.converter=1", "submit"])
    r3 = resumo(textos, "E5 com caixa")
    solidos = conta(base, "3DSOLID")
    if any("deadline expired" in t for t in textos):
        raise Falha("E5: o history trouxe deadline expired")
    if solidos != r3.solidos or r3.solidos != r3.total or conta(base, "PolyfaceMesh") != 0:
        raise Falha(f"E5 com caixa: {solidos} 3DSOLID, mensagem S={r3.solidos} N={r3.total}")
    if "deadline expired" in ctx["stderr_path"].read_text(encoding="utf-8", errors="replace"):
        raise Falha("E5: a base registrou deadline expired no stderr")
    base.pede("state (vivo)", {"op": "state"}, envelope=True)  # a base continua respondendo
    por_material3 = ", ".join(f"{m}: {n} corpos" for m, n, _ in r3.materiais)
    medidas.append(f"com caixa: N={r3.total} corpos ({r3.solidos} sólidos; {por_material3}), "
                   f"tempo do comando {dur_total:.3f} s")
    ctx["medidas_e5"] = medidas
    return "; ".join(medidas)


CASOS: list[tuple[str, str, Callable[[Base, dict], str]]] = [
    ("E1", "malha: planta, depois TRS_ENSECADEIRA3D sem converter", e1),
    ("E2", "repetir: contagem não muda", e2),
    ("E3", "sólido: caixa marcada, MASSPROP confere com a mensagem", e3),
    ("E4", "um undo depois de E3 volta ao estado de E2", e4),
    ("E5", "longo: eixo reto de 600 m, estaca de 1 m, uma zona", e5),
]


def checa_cli(cli: Path, projeto: Path) -> str:
    """Confere com a CLI que o projeto da ensecadeira 3D lê (mesmo arquivo do CAD)."""
    proc = subprocess.run([str(cli), "ensecadeira", str(projeto)], capture_output=True, text=True,
                          encoding="utf-8", check=False)
    if proc.returncode != 0:
        raise Falha(f"CLI ensecadeira saiu com {proc.returncode}: {proc.stderr.strip()[:200]}")
    return "CLI ensecadeira lê o projeto"


def rodar(bin_base: Path, lib: Path, tempo: float, cli: Path | None) -> int:
    falhas = 0
    with tempfile.TemporaryDirectory(prefix="trs_ensecadeira3d_") as tmp_nome:
        tmp = Path(tmp_nome)
        stderr_path = tmp / "stderr.txt"
        ctx: dict = {"stderr_path": stderr_path}
        utm = tmp / "sintetico_utm.xml"
        reta = tmp / "reta600.xml"
        gera_landxml_utm(utm)
        gera_landxml_reta(reta)
        ctx["projeto_e1"] = tmp / "projeto-e1.txt"
        ctx["projeto_e1"].write_text(projeto_e1(utm), encoding="utf-8")
        ctx["projeto_e5"] = tmp / "projeto-e5.txt"
        ctx["projeto_e5"].write_text(projeto_e5(reta), encoding="utf-8")
        base = None
        try:
            if cli is not None:
                try:
                    print(f"CLI ok: {checa_cli(cli, ctx['projeto_e1'])}")
                except Falha as erro:
                    falhas += 1
                    print(f"CLI FALHOU: {erro}")
            base = Base(bin_base, lib, tmp, stderr_path, tempo)
            for codigo, descricao, caso in CASOS:
                limpa_comando(base)
                try:
                    detalhe = caso(base, ctx)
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
            if stderr_path.exists():
                ultimas = stderr_path.read_text(encoding="utf-8", errors="replace").splitlines()[-40:]
                if falhas:
                    print("--- últimas 40 linhas do stderr da base ---", file=sys.stderr)
                    for linha in ultimas:
                        print(linha, file=sys.stderr)
    return 0 if falhas == 0 else 1


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Integração do TRS_ENSECADEIRA3D no CAD (Parte 3 do B1).")
    parser.add_argument("--bin", required=True, help="executável da base (OpenCADStudio)")
    parser.add_argument("--lib", required=True, help="biblioteca libtrsul_civil_plugin.so")
    parser.add_argument("--cli", help="trsul-civil (opcional: confere o projeto pela CLI)")
    parser.add_argument("--tempo", type=float, default=PRAZO_PADRAO,
                        help="prazo por resposta da base, em segundos (padrão 300)")
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    cli = Path(args.cli) if args.cli else None
    for caminho in [bin_base, lib, SINTETICO] + ([cli] if cli else []):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    return rodar(bin_base, lib, args.tempo, cli)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

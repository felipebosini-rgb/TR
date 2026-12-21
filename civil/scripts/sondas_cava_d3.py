#!/usr/bin/env python3
"""Roteiro de prova de fumaça da D3 (``TRS_CAVAVOLUMES``, ``TRS_CAVATERRENOFINAL``, ``TRS_CAVASECAO``) no CAD.

Molde e utilitários: ``sondas_cava_d2.py`` (importado daqui; o protocolo é o mesmo: ``protocol``/``request_id``
no envelope, ``start``, ``input``, ``action``, ``cancel``, ``state`` e ``history`` com ``client_id``). Não
entra no ``ci.sh``. Roda com a biblioteca compilada com ``--features sondas`` e ``CARGO_TARGET_DIR`` à parte::

    xvfb-run -a python3 -I scripts/sondas_cava_d3.py --bin <OpenCADStudio> --lib <libtrsul_civil_plugin.so> \\
        --saida /mnt/project-files/cava-parte-d/sondas-d3-saida.txt [--tempo 60]

Passos (cada um imprime ``PASSA`` ou ``FALHA`` com o motivo; saída diferente de zero se algum falhar, se
faltar algum passo, ou se a conversa com a base se perder):

* G1 desenho novo, terreno plano 100 x 100 na cota 0 (de (-20,-20) a (80,80)) por ``LANDXMLIMPORT``, polilinha fechada 20 x 10 na
  elevação −5 (``TRS_SONDA_CAVA_D2CRIA``), seleção dela e ``TRS_CAVA`` com a janela enviada → cava «Cava 1»
  (corte total 1880,840 m³);
* G2 ``TRS_CAVAVOLUMES`` → histórico com «cava «Cava 1»» e «1880,840»;
* G3 ``TRS_CAVATERRENOFINAL`` → uma superfície nova «Cava 1 - terreno final»; de novo → ainda uma (o total de
  superfícies AECC não cresce), com a mensagem «criada» e a superfície trocada (o handle da 1ª some);
* G4 desenha a ``Line`` (−10, 5)–(30, 5), ``select`` dela, ``TRS_CAVASECAO`` com ``input selection`` e ``enter``
  → texto «Corte A» com «125,00» na camada ``TRS-CAVA-SECOES`` e 2 textos «A» na ``TRS-CAVA`` (marcas);
  guarda a contagem por tipo das duas camadas;
* G5 ``TRS_CAVASECAO`` + ``enter`` direto (sem seleção) → mesmas contagens por tipo (não duplica);
* G6 seleção com a ``Line`` do G4, a polilinha fechada do patamar, um quadro de célula e um perfil (2ª
  polilinha da ``TRS-CAVA-SECOES``) → 1 corte só e exatamente 1 aviso «corte ignorado: polilinha fechada»;
* G7 depois de um ``TRS_CAVASECAO`` com uma 2ª linha (2 cortes), ``undo`` → volta ao conjunto de HANDLES de
  antes nas duas camadas (e o comando mudou algo, para o passo não passar em branco);
* G8 ``TRS_CAVA`` de novo na «Cava 1» (regravar) → as seções e as marcas «A» da ``TRS-CAVA`` continuam
  (mesmos handles);
* G9 salvar, reabrir, ``TRS_CAVASECAO`` + ``enter`` → «Corte A» com «125,00» e nenhum «não existe mais»;
* G10 botões do painel de volumes por ``panel_button`` com ``document_id``: antes de ``TRS_CAVAVOLUMES`` de
  novo, «Recalcular» recusa com «o painel é de outro desenho» (o desenho foi salvo, o caminho mudou); depois
  de ``TRS_CAVAVOLUMES``, «Terreno final» cria «Cava 1 - terreno final» (AECC +1) e «Recalcular» repete
  «cava «Cava 1»» com «1880,840»;
* G11 (P1) com o terreno final do G10 presente, ``TRS_CAVA`` regravando a «Cava 1» → a superfície
  «Cava 1 - terreno final» some (AECC −1) e aparece o aviso «foi apagado porque a cava foi regravada».

Limitações da automação (registradas, não inventadas): o ``query`` não dá o nome de uma superfície AECC, então
G3 confere a contagem de superfícies e a mensagem; o texto das células e das marcas é lido pela forma do JSON
da entidade (procura «Corte A», «125,00» e o valor «A» nela), porque o campo de texto não está garantido. Um
passo que depende de seleção prova que ela chegou (``selected = N`` na resposta do ``select``). Face 3D é
``type == "3D Face"``; o ``undo`` se prova pelos handles, não pelo ``total`` da resposta.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True  # não deixa ``__pycache__`` em civil/scripts

import argparse
import json
import shutil
import tempfile
import time
from pathlib import Path

# ``python3 -I`` não põe a pasta do script no ``sys.path``: o molde vem daqui.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import sondas_cava_d2 as d2  # noqa: E402

PASSOS_ESPERADOS = 11  # G1 a G11
CORTE_ESPERADO = "1880,840"
PRAZO_S3 = d2.PRAZO_S3
TAMANHO_SECOES = "TRS-CAVA-SECOES"
TAMANHO_CAVA = "TRS-CAVA"
PAINEL_CAVA = "br.trsul.civil.cava"  # painel.rs: PAINEL_CAVA
BOTAO_RECALCULAR = "recalcular_cava"  # painel.rs: id do botão «Recalcular»
BOTAO_TERRENO = "terreno_final_cava"  # painel.rs: id do botão «Terreno final»


def escreve_landxml_100(pasta: Path) -> Path:
    """LandXML com uma TIN plana «TN» (cota 0) de quadrado 100 x 100, dois triângulos. O quadrado vai de
    (-20,-20) a (80,80): com (0,0) como canto, a base recusa o vértice (0,0) da P1 («fora da superfície»)."""
    pontos = [(-20, -20), (80, -20), (80, 80), (-20, 80)]
    pnts = "".join(f'<P id="{i + 1}">{y} {x} 0</P>' for i, (x, y) in enumerate(pontos))
    arquivo = pasta / "terreno_plano_d3.xml"
    arquivo.write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<LandXML xmlns="http://www.landxml.org/schema/LandXML-1.2" version="1.2">\n'
        '<Surfaces><Surface name="TN"><Definition surfType="TIN">'
        f"<Pnts>{pnts}</Pnts><Faces><F>1 2 3</F><F>1 3 4</F></Faces>"
        "</Definition></Surface></Surfaces>\n</LandXML>\n",
        encoding="utf-8",
    )
    return arquivo


def seleciona(base: d2.Base, rotulo: str, handles: list[str]) -> bool:
    """``select`` com os handles; ``True`` se a base respondeu que selecionou todos (``selected = N``)."""
    resposta = base.pede(rotulo, {"op": "select", "handles": handles}) or {}
    n = d2.procura_chave(resposta, "selected")
    return n == len(handles)


def camadas(base: d2.Base, rotulo: str) -> dict[str, list[dict]]:
    """Entidades das camadas de seção e da cava (``query`` por camada)."""
    saida: dict[str, list[dict]] = {}
    for camada in (TAMANHO_SECOES, TAMANHO_CAVA):
        resposta = base.pede(f"camada {camada} ({rotulo})",
                             {"op": "query", "layer": camada, "limit": 5000}) or {}
        saida[camada] = resposta.get("entities", [])
    return saida


def contagem(cam: dict[str, list[dict]]) -> dict[str, dict]:
    return {c: dict(d2.tipos(ents)) for c, ents in cam.items()}


def handles(cam: dict[str, list[dict]]) -> dict[str, list[str]]:
    return {c: d2.conjunto(ents) for c, ents in cam.items()}


def textos_com(ents: list[dict], trecho: str) -> int:
    """Entidades cujo JSON contém ``trecho`` (campo de texto não garantido pela ``query``)."""
    return sum(1 for e in ents if trecho in json.dumps(e, ensure_ascii=False))


def marcas_a(ents: list[dict]) -> int:
    """Textos com o valor «A» (marca do nome do corte), pelo JSON da entidade."""
    return sum(1 for e in ents if e.get("type") == "Text" and '"A"' in json.dumps(e, ensure_ascii=False))


def e_retangulo(ent: dict) -> bool:
    """Polilinha de 4 vértices que são os cantos de um retângulo com lados paralelos aos eixos."""
    vertices = ent.get("vertices") or []
    if len(vertices) != 4:
        return False
    cantos = {(round(float(p[0]), 6), round(float(p[1]), 6)) for p in vertices}
    xs = sorted({x for x, _ in cantos})
    ys = sorted({y for _, y in cantos})
    return len(xs) == 2 and len(ys) == 2 and cantos == {(x, y) for x in xs for y in ys}


def marcas_a_handles(ents: list[dict]) -> list[str]:
    """Handles ordenados dos textos «A» (as marcas), para comparar antes e depois de regravar."""
    return sorted(str(e.get("handle")) for e in ents
                  if e.get("type") == "Text" and '"A"' in json.dumps(e, ensure_ascii=False))


def botao_do_painel(base: d2.Base, rotulo: str, controle: str, prazo: float = 30.0) -> list[str]:
    """``panel_button`` do painel de volumes da cava (com ``document_id``); espera até a mensagem
    ``TRS_CAVA`` aparecer (ou o prazo) e devolve as mensagens novas."""
    d2.sincroniza(base)
    req = d2.com_doc(base, {"op": "panel_button", "panel_id": PAINEL_CAVA, "control_id": controle})
    base.pede(f"panel_button {controle} ({rotulo})", req, envelope=True)
    fim = time.monotonic() + prazo
    while time.monotonic() < fim:
        time.sleep(0.5)
        if any("TRS_CAVA" in t for t in d2.novas(d2.ultimo_hist, d2.historico(base))):
            time.sleep(0.5)
            break
    return d2.textos_novos(base, rotulo)


def desenha_linha(base: d2.Base, rotulo: str, a: tuple[float, float], b: tuple[float, float]) -> str | None:
    """``LINE`` pelos dois pontos e ``enter``; devolve o handle da linha nova (``None`` se não achou)."""
    antes = {str(e.get("handle")) for e in (base.pede(f"Line antes ({rotulo})",
                                                      {"op": "query", "type": "Line", "limit": 1000}) or {}
                                            ).get("entities", [])}
    d2.inicia(base, "LINE")
    d2.entrada(base, f"{rotulo} ponto 1", kind="point", point=[a[0], a[1], 0])
    d2.entrada(base, f"{rotulo} ponto 2", kind="point", point=[b[0], b[1], 0])
    d2.entrada(base, f"{rotulo} enter", kind="enter")
    time.sleep(0.5)
    depois = base.pede(f"Line depois ({rotulo})", {"op": "query", "type": "Line", "limit": 1000}) or {}
    novas = [str(e.get("handle")) for e in depois.get("entities", []) if str(e.get("handle")) not in antes]
    d2.registra(f"   Line nova ({rotulo}): {novas}")
    return novas[0] if len(novas) == 1 else None


def secao(base: d2.Base, rotulo: str, selecao: list[str] | None) -> list[str]:
    """``TRS_CAVASECAO``: com ``selecao`` entrega a seleção e o ``enter``; sem, só o ``enter``.
    Devolve as mensagens novas do histórico."""
    d2.sincroniza(base)
    if selecao is not None:
        if not seleciona(base, f"{rotulo} select", selecao):
            d2.registra(f"   a base não confirmou a seleção de {len(selecao)} entidade(s)")
        d2.inicia(base, "TRS_CAVASECAO")
        d2.entrada(base, f"{rotulo} seleção", kind="selection")
    else:
        base.pede(f"{rotulo} select nada", {"op": "select", "handles": []})
        d2.inicia(base, "TRS_CAVASECAO")
    d2.entrada(base, f"{rotulo} enter", kind="enter")
    time.sleep(1)
    return d2.textos_novos(base, rotulo)


def passos(base: d2.Base, tmp: Path) -> None:
    d2.registra("\n== G1 desenho novo, terreno plano, polilinha P1 e TRS_CAVA")
    d2.novo(base)
    d2.sincroniza(base)
    xml = escreve_landxml_100(tmp)
    d2.roda(base, "G1 LANDXMLIMPORT", f'LANDXMLIMPORT "{xml}"', prazo=PRAZO_S3)
    criadas_g1 = d2.roda(base, "G1 D2CRIA", "TRS_SONDA_CAVA_D2CRIA")
    p1 = None
    for texto in criadas_g1:
        casou = d2.RE_CRIA.search(texto)
        if casou and casou.group(1) == "P1 LwPolyline 20x10":
            p1 = casou.group(2)
    selecao_ok = p1 is not None and seleciona(base, "G1 select P1", [p1])
    novas_g1 = d2.cria_cava(base, "G1")
    ok_g1 = selecao_ok and any(CORTE_ESPERADO in t for t in novas_g1) \
        and any("gravada em CAVA_01" in t for t in novas_g1)
    d2.verifica("G1", ok_g1, f"P1={p1} selecionada={selecao_ok} corte {CORTE_ESPERADO}="
                f"{any(CORTE_ESPERADO in t for t in novas_g1)}")

    d2.registra("\n== G2 TRS_CAVAVOLUMES")
    novas_g2 = d2.roda(base, "G2 TRS_CAVAVOLUMES", "TRS_CAVAVOLUMES")
    ok_g2 = any("cava «Cava 1»" in t and CORTE_ESPERADO in t for t in novas_g2)
    d2.verifica("G2", ok_g2, "histórico com «cava «Cava 1»» e «1880,840»" if ok_g2
                else "mensagem de volumes da Cava 1 não apareceu")

    d2.registra("\n== G3 TRS_CAVATERRENOFINAL, duas vezes")
    aecc0 = d2.aecc_handles(base, "G3 antes")
    novas_g3a = d2.roda(base, "G3 1ª vez", "TRS_CAVATERRENOFINAL")
    aecc1 = d2.aecc_handles(base, "G3 depois da 1ª vez")
    novas_g3b = d2.roda(base, "G3 2ª vez", "TRS_CAVATERRENOFINAL")
    aecc2 = d2.aecc_handles(base, "G3 depois da 2ª vez")
    criou = any("«Cava 1 - terreno final» criada" in t for t in novas_g3a)
    criou2 = any("«Cava 1 - terreno final» criada" in t for t in novas_g3b)
    trocada = set(aecc1) - set(aecc0)  # o handle que a 1ª rodada criou
    ok_g3 = (criou and criou2 and len(aecc1) == len(aecc0) + 1 and len(aecc2) == len(aecc1)
             and len(trocada) == 1 and not (trocada & set(aecc2)))
    d2.verifica("G3", ok_g3, f"superfícies AECC: antes={len(aecc0)} depois 1ª={len(aecc1)} "
                f"depois 2ª={len(aecc2)} (esperado +1 e depois igual); «criada» na 1ª={criou} "
                f"na 2ª={criou2}; handle da 1ª rodada saiu na 2ª={bool(trocada) and not (trocada & set(aecc2))}")

    d2.registra("\n== G4 desenha a Line (-10,5)-(30,5) e TRS_CAVASECAO com seleção")
    linha = desenha_linha(base, "G4", (-10.0, 5.0), (30.0, 5.0))
    novas_g4: list[str] = []
    if linha is not None:
        novas_g4 = secao(base, "G4", [linha])
    cam4 = camadas(base, "G4 depois")
    sec4 = cam4[TAMANHO_SECOES]
    marcas4 = marcas_a(cam4[TAMANHO_CAVA])
    ok_g4 = (linha is not None and any("1 corte(s) desenhado(s)" in t for t in novas_g4)
             and textos_com(sec4, "Corte A") >= 1 and textos_com(sec4, "125,00") >= 1 and marcas4 == 2)
    d2.verifica("G4", ok_g4, f"Line={linha}; corte «Corte A» com «125,00»="
                f"{textos_com(sec4, 'Corte A') >= 1 and textos_com(sec4, '125,00') >= 1}; "
                f"marcas «A» na TRS-CAVA={marcas4} (esperado 2)")
    conta4 = contagem(cam4)

    d2.registra("\n== G5 TRS_CAVASECAO + enter direto (sem seleção): nada duplica")
    novas_g5 = secao(base, "G5", None)
    cam5 = camadas(base, "G5 depois")
    ok_g5 = contagem(cam5) == conta4 and any("corte(s) desenhado(s)" in t for t in novas_g5)
    d2.verifica("G5", ok_g5, f"contagem por tipo igual à do G4={contagem(cam5) == conta4}")

    d2.registra("\n== G6 seleção com a Line, a polilinha fechada P1 e um quadro de célula")
    # A ``query`` não diz qual polilinha é o quadro e qual é o perfil: o quadro é a polilinha com 4
    # vértices de retângulo (O-3 da revisão); o perfil é a outra polilinha da camada de seções.
    polilinhas7 = [e for e in cam5[TAMANHO_SECOES] if e.get("type") == "Polyline"]
    quadro_ent = next((e for e in polilinhas7 if e_retangulo(e)), None)
    perfil_ent = next((e for e in polilinhas7 if e is not quadro_ent), None)
    quadro = str(quadro_ent.get("handle")) if quadro_ent is not None else None
    perfil = str(perfil_ent.get("handle")) if perfil_ent is not None else None
    lista6 = [h for h in [linha, p1, quadro, perfil] if h is not None]
    novas_g6 = secao(base, "G6", lista6) if linha is not None else []
    avisos_g6 = sum(1 for t in novas_g6 if "corte ignorado: polilinha fechada" in t)
    ok_g6 = (quadro is not None and perfil is not None and avisos_g6 == 1
             and any("1 corte(s) desenhado(s)" in t for t in novas_g6))
    d2.verifica("G6", ok_g6, f"quadro={quadro} perfil={perfil}; avisos «polilinha fechada»={avisos_g6} "
                f"(esperado 1); 1 corte só={any('1 corte(s) desenhado(s)' in t for t in novas_g6)}")

    d2.registra("\n== G7 TRS_CAVASECAO com 2 cortes, depois undo: volta aos mesmos handles")
    l2 = desenha_linha(base, "G7 Line 2", (-10.0, 20.0), (30.0, 20.0))
    antes7 = handles(camadas(base, "G7 antes"))
    if linha is not None and l2 is not None:
        novas_g7 = secao(base, "G7", [linha, l2])
    else:
        novas_g7 = []
    meio7 = handles(camadas(base, "G7 com 2 cortes"))
    base.pede("undo", {"op": "undo"}, prazo=PRAZO_S3)
    time.sleep(0.5)
    depois7 = handles(camadas(base, "G7 depois do undo"))
    mudou7 = meio7 != antes7
    ok_g7 = mudou7 and depois7 == antes7 and any("2 corte(s) desenhado(s)" in t for t in novas_g7)
    d2.verifica("G7", ok_g7, f"o comando mudou o desenho={mudou7}; handles depois do undo "
                f"iguais aos de antes={depois7 == antes7}")

    d2.registra("\n== G8 TRS_CAVA de novo na «Cava 1» (regravar): seções e marcas com os mesmos handles")
    cam8a = camadas(base, "G8 antes")
    antes8 = handles(cam8a)
    marcas8a = marcas_a_handles(cam8a[TAMANHO_CAVA])
    d2.abre_cava(base, "G8", escolhe="Cava 1")
    cam8d = camadas(base, "G8 depois")
    depois8 = handles(cam8d)
    marcas8d = marcas_a_handles(cam8d[TAMANHO_CAVA])
    ok_g8 = (depois8[TAMANHO_SECOES] == antes8[TAMANHO_SECOES] and len(antes8[TAMANHO_SECOES]) > 0
             and marcas8d == marcas8a and len(marcas8a) == 2)
    d2.verifica("G8", ok_g8, f"seções: {len(antes8[TAMANHO_SECOES])} antes, handles iguais="
                f"{depois8[TAMANHO_SECOES] == antes8[TAMANHO_SECOES]}; marcas «A» antes={len(marcas8a)} "
                f"handles iguais={marcas8d == marcas8a}")

    d2.registra("\n== G9 salvar, reabrir e TRS_CAVASECAO + enter")
    dwg = tmp / "sondacava_d3_g9.dwg"
    base.pede("save", d2.com_doc(base, {"op": "save", "path": str(dwg)}), envelope=True)
    salvo = dwg.exists()
    base.pede("open", {"op": "open", "path": str(dwg)}, prazo=PRAZO_S3)
    novas_g9 = secao(base, "G9", None)
    sec9 = camadas(base, "G9 depois de reabrir")[TAMANHO_SECOES]
    sem_aviso = not any("não existe mais" in t for t in novas_g9)
    ok_g9 = salvo and textos_com(sec9, "Corte A") >= 1 and textos_com(sec9, "125,00") >= 1 and sem_aviso
    d2.verifica("G9", ok_g9, f"salvo={salvo}; «Corte A» com «125,00» depois de reabrir="
                f"{textos_com(sec9, 'Corte A') >= 1 and textos_com(sec9, '125,00') >= 1}; "
                f"sem aviso «não existe mais»={sem_aviso}")

    d2.registra("\n== G10 botões do painel de volumes por panel_button (com document_id)")
    # O desenho foi salvo (G9): o caminho mudou, então o painel calculado em G2 é de outro desenho.
    negativo = botao_do_painel(base, "G10 Recalcular com o desenho salvo", BOTAO_RECALCULAR)
    recusou = any("o painel é de outro desenho" in t for t in negativo)
    d2.roda(base, "G10 TRS_CAVAVOLUMES de novo", "TRS_CAVAVOLUMES")
    aecc10a = d2.aecc_handles(base, "G10 antes do Terreno final")
    terreno = botao_do_painel(base, "G10 Terreno final", BOTAO_TERRENO)
    aecc10b = d2.aecc_handles(base, "G10 depois do Terreno final")
    criou10 = any("«Cava 1 - terreno final» criada" in t for t in terreno)
    recalculo = botao_do_painel(base, "G10 Recalcular", BOTAO_RECALCULAR)
    repetiu = any("cava «Cava 1»" in t and CORTE_ESPERADO in t for t in recalculo)
    ok_g10 = (recusou and criou10 and len(aecc10b) == len(aecc10a) + 1 and repetiu)
    d2.verifica("G10", ok_g10, f"Recalcular recusou com o desenho salvo={recusou}; «Terreno final» criou="
                f"{criou10} (AECC {len(aecc10a)} -> {len(aecc10b)}); Recalcular repetiu "
                f"«{CORTE_ESPERADO}»={repetiu}")

    d2.registra("\n== G11 (P1) TRS_CAVA regravando com o terreno final presente")
    aecc11a = d2.aecc_handles(base, "G11 antes")
    presente = len(aecc11a) == len(aecc0) + 1
    novas_g11, _ = d2.abre_cava(base, "G11", escolhe="Cava 1")
    aecc11b = d2.aecc_handles(base, "G11 depois")
    aviso11 = any("foi apagado porque a cava foi regravada" in t for t in novas_g11)
    ok_g11 = presente and len(aecc11b) == len(aecc11a) - 1 and aviso11
    d2.verifica("G11", ok_g11, f"terreno final presente antes={presente} (AECC {len(aecc11a)} -> "
                f"{len(aecc11b)}); aviso «foi apagado porque a cava foi regravada»={aviso11}")


def rodar(bin_base: Path, lib: Path, tempo: float) -> bool:
    """Roda o roteiro. Devolve True se a conversa com a base se perdeu."""
    interrompido = False
    with tempfile.TemporaryDirectory(prefix="trs_sondacava_d3_") as tmp:
        base = None
        stderr_path = Path(tmp) / "stderr.txt"
        try:
            base = d2.Base(bin_base, lib, Path(tmp), stderr_path, tempo)
            passos(base, Path(tmp))
        except d2.Interrompido as erro:
            d2.registra(f"\n== roteiro interrompido: {erro}")
            interrompido = True
        finally:
            if base is not None:
                base.fecha()
            if stderr_path.exists():
                d2.registra("\n== stderr da base (últimas 40 linhas)")
                for linha in stderr_path.read_text(encoding="utf-8", errors="replace").splitlines()[-40:]:
                    d2.registra(linha)
    return interrompido


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Roteiro D3 da cava (G1 a G11); registra PASSA/FALHA.")
    parser.add_argument("--bin", required=True)
    parser.add_argument("--lib", required=True)
    parser.add_argument("--saida", required=True, help="arquivo onde gravar a saída completa")
    parser.add_argument("--tempo", type=float, default=d2.PRAZO_PADRAO,
                        help="prazo de cada requisição comum, em segundos")
    args = parser.parse_args(argv[1:])
    bin_base, lib = Path(args.bin), Path(args.lib)
    for caminho in (bin_base, lib):
        if not caminho.is_file():
            print(f"ERRO: não encontrado: {caminho}", file=sys.stderr)
            return 1
    try:
        interrompido = rodar(bin_base, lib, args.tempo)
    finally:
        d2.registra("\n== resumo")
        for passo, ok in d2.RESULTADOS:
            d2.registra(f"   {passo}: {'PASSA' if ok else 'FALHA'}")
        Path(args.saida).write_text("\n".join(d2.linhas_saida) + "\n", encoding="utf-8")
    falhou = interrompido or any(not ok for _, ok in d2.RESULTADOS) or len(d2.RESULTADOS) < PASSOS_ESPERADOS
    return 1 if falhou else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

#!/usr/bin/env python3
"""Conferência independente das planilhas .xlsx do civil contra os .csv do mesmo par e contra a conta.

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/conferir_xlsx.py <pasta>       # confere os pares da pasta
    python3 -I scripts/conferir_xlsx.py --autoteste   # prova que a conferência pega erros plantados

Pares esperados em <pasta>: ``amostra-ferros.csv`` + ``amostra-ferros.xlsx`` (lista de ferros) e
``obra-bim-quantitativos.csv`` + ``obra-bim-quantitativos.xlsx`` (quantitativos BIM). Lê o .xlsx com
``openpyxl`` (só ele; sem pandas) e o .csv como texto (UTF-8 com BOM, separador ``;``).

Além de transcrever o .csv, a lista é conferida pela conta refeita aqui, sem reaproveitar a do código:
por bitola, J = Σ C.Tot / 100 × (1 + p / 100) e K = J × massa nominal (tabela NBR 7480 deste script), e a
soma das linhas de K tem de dar o TOTAL. As posições não trazem o aço, então duas linhas do resumo com a
mesma bitola (dois aços) são conferidas pela soma delas, e não uma a uma. No BIM, a soma das linhas de
Elementos (e de Pavimentos) tem de dar a linha TOTAL.

Em todo .xlsx da pasta, todo `<v>` numérico de toda aba (o XML cru) tem no máximo 15 algarismos
significativos: é o arredondamento de `numero_texto` (civil_xlsx). Sem ele, o resto binário da conta
aparece no arquivo (0,40 × 0,40 × 3 gravaria 0.4800000000000001).

Saída: código 0 se tudo confere; 1 com uma mensagem em português por falha, em caso contrário.
"""

from __future__ import annotations

import re
import sys

sys.dont_write_bytecode = True  # não deixa `__pycache__` em civil/scripts

import pathlib
import tempfile
import xml.etree.ElementTree as ET
import zipfile

try:
    import openpyxl
except ImportError:  # sem openpyxl não há como conferir: é uma falha como outra qualquer
    openpyxl = None

#: Tolerância entre o .xlsx (valor cheio) e o .csv da lista (arredondado a 2 casas, com vírgula).
#: O 1e-9 cobre só o erro de ponto flutuante de um arredondamento exatamente na metade.
TOL_CSV_LISTA = 0.005 + 1e-9
#: Tolerância relativa da conta independente: 1e-9 × max(1, |valor esperado|).
TOL_EXATA = 1e-9
#: Algarismos significativos máximos de um `<v>` numérico (o que o Excel mostra; `numero_texto` arredonda a isso).
MAX_ALGARISMOS = 15
#: Número como o XML o escreve: sinal opcional, dígitos com ponto opcional, expoente opcional.
RE_NUMERO_XML = re.compile(r"[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?")
NS_PLANILHA = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"

#: Massa linear nominal em kg/m por bitola em mm (NBR 7480), a mesma de `Bitola::massa_nominal_kg_m`
#: em `aco_catalogo/src/lib.rs`, conferida número a número.
MASSA_KG_M = {
    5.0: 0.154,
    6.3: 0.245,
    8.0: 0.395,
    10.0: 0.617,
    12.5: 0.963,
    16.0: 1.578,
    20.0: 2.466,
    22.0: 2.984,
    25.0: 3.853,
    32.0: 6.313,
    40.0: 9.865,
}

LARGURAS_LISTA = [8, 10, 9, 12, 12, 14, 3, 8, 14, 12, 12]  # A..K, como no passo 3
TITULOS_LISTA = ["POS.", "BIT. (mm)", "QUANT.", "C.UNT. (cm)", "C.Tot. (cm)", "OBS."]
TITULOS_RESUMO = ["Aço", "Diâmetro (mm)", "Total(m)", "Peso(kg)"]
CABECALHO_ELEMENTOS = ["Id", "Tipo", "Pavimento", "Volume (m³)", "Fôrma (m²)", "Peso (kN)", "Peso (t)"]
CABECALHO_PAVIMENTOS = ["Pavimento", "Quantidade", "Volume (m³)", "Fôrma (m²)", "Peso (kN)", "Peso (t)"]


def numero(texto: str) -> float:
    """Número do .csv: vírgula ou ponto decimal."""
    return float(texto.strip().replace(",", "."))


def proximo(a: float, b: float, tol: float) -> bool:
    """``a`` e ``b`` a menos de ``tol``."""
    return abs(a - b) <= tol


def tolerancia_relativa(esperado: float) -> float:
    """Tolerância da conta independente para um valor esperado."""
    return TOL_EXATA * max(1.0, abs(esperado))


def inteiro_igual(valor, esperado: str) -> bool:
    """Célula com o inteiro do .csv (o Excel guarda 5000 como número; aceita 5000.0)."""
    return isinstance(valor, (int, float)) and float(valor) == float(int(esperado))


def algarismos_significativos(texto: str) -> int:
    """Algarismos de um número como o XML o guarda: sem sinal, ponto, zeros à esquerda e expoente.

    ``0.48`` tem 2; ``0.4800000000000001`` tem 16; ``5000`` tem 1 (zeros do fim de inteiro sem ponto não
    são resto binário: o ``Display`` escreve 1e16 como 1 seguido de 16 zeros); ``0`` tem 0.
    """
    mantissa = re.split(r"[eE]", texto, maxsplit=1)[0].lstrip("+-")
    if "." in mantissa:
        return len(mantissa.replace(".", "").lstrip("0"))
    return len(mantissa.strip("0"))


def conferir_algarismos(caminho: pathlib.Path) -> list[str]:
    """Todo `<v>` numérico de todas as abas do .xlsx (XML cru) tem no máximo 15 algarismos significativos."""
    falhas: list[str] = []
    with zipfile.ZipFile(caminho) as zf:
        abas = sorted(n for n in zf.namelist() if re.fullmatch(r"xl/worksheets/[^/]+\.xml", n))
        for aba in abas:
            raiz = ET.fromstring(zf.read(aba))
            for celula in raiz.iter(NS_PLANILHA + "c"):
                if celula.get("t", "n") != "n":
                    continue  # texto, booleano ou erro: não é número
                valor = celula.find(NS_PLANILHA + "v")
                if valor is None or valor.text is None:
                    continue
                texto = valor.text.strip()
                onde = f"{caminho.name} {aba} {celula.get('r', '?')}"
                if RE_NUMERO_XML.fullmatch(texto) is None:
                    falhas.append(f"{onde}: <v> {texto!r} não é número")
                    continue
                n = algarismos_significativos(texto)
                if n > MAX_ALGARISMOS:
                    falhas.append(
                        f"{onde}: <v>{texto}</v> tem {n} algarismos significativos "
                        f"(o limite é {MAX_ALGARISMOS} algarismos)"
                    )
    return falhas


def conferir_todas_as_abas(pasta: pathlib.Path) -> list[str]:
    """Aplica ``conferir_algarismos`` a todo .xlsx da pasta."""
    falhas: list[str] = []
    for xlsx in sorted(pasta.glob("*.xlsx")):
        falhas += conferir_algarismos(xlsx)
    return falhas


def arredondar_como_o_codigo(wb) -> None:
    """Grava cada número do workbook a 15 algarismos significativos, como ``numero_texto`` (civil_xlsx).

    Sem isso, um valor como 55 × 0,617 entraria com o resto binário e a conferência de algarismos
    recusaria o par certo.
    """
    for ws in wb.worksheets:
        for linha in ws.iter_rows():
            for celula in linha:
                if isinstance(celula.value, float):
                    celula.value = float(f"{celula.value:.14e}")


def linhas_csv(caminho: pathlib.Path) -> list[str]:
    """Linhas do .csv, sem o BOM. Quem chama confere se o BOM existe."""
    return caminho.read_text(encoding="utf-8-sig").splitlines()


def tem_bom(caminho: pathlib.Path) -> bool:
    """``True`` se o arquivo começa com o BOM UTF-8."""
    return caminho.read_bytes().startswith(b"\xef\xbb\xbf")


def sem_formula(ws) -> list[str]:
    """Falhas para qualquer célula que vire fórmula ou comece com ``=``."""
    falhas = []
    for linha in ws.iter_rows():
        for celula in linha:
            valor = celula.value
            if celula.data_type == "f" or (isinstance(valor, str) and valor.startswith("=")):
                falhas.append(f"{ws.title}!{celula.coordinate} é fórmula ou começa com «=»")
    return falhas


def checar_formatos(falhas: list[str], ws, linhas, formatos: dict[int, str]) -> None:
    """Cada célula numérica das colunas dadas tem o ``number_format`` pedido."""
    for linha in linhas:
        for coluna, esperado in formatos.items():
            celula = ws.cell(linha, coluna)
            if isinstance(celula.value, (int, float)) and celula.number_format != esperado:
                falhas.append(f"{celula.coordinate}: formato {celula.number_format!r}, esperado {esperado!r}")


def conferir_conta(falhas: list[str], ws, posicoes, resumo, p: float, linha_total: int) -> None:
    """Conta independente da lista: por bitola, J e K refeitos a partir das posições (C.Tot), e Σ K = TOTAL.

    Linhas do resumo com a mesma bitola (dois aços) somam: J e K de todas essas linhas são comparados com
    a conta da bitola. Como a conta não separa os aços, a soma é a única checagem delas; com uma linha só,
    a soma é a própria linha.
    """
    tot_cm: dict[float, float] = {}
    for _pos, bit, _quant, _cunt, ctot, _obs in posicoes:
        chave = numero(bit)
        tot_cm[chave] = tot_cm.get(chave, 0.0) + numero(ctot)
    linhas_da_bitola: dict[float, list[int]] = {}
    texto_da_bitola: dict[float, str] = {}
    for j, (_aco, bit, _total_m, _peso) in enumerate(resumo):
        chave = numero(bit)
        linhas_da_bitola.setdefault(chave, []).append(j + 3)
        texto_da_bitola.setdefault(chave, bit)
    for bitola, linhas in linhas_da_bitola.items():
        bit = texto_da_bitola[bitola]
        if bitola not in MASSA_KG_M:
            falhas.append(f"Ø{bit} do resumo sem massa na tabela do script")
            continue
        if bitola not in tot_cm:
            falhas.append(f"Ø{bit} do resumo não aparece nas posições")
            continue
        j_esp = tot_cm[bitola] / 100 * (1 + p / 100)
        k_esp = j_esp * MASSA_KG_M[bitola]
        for coluna, nome, esperado in ((10, "comprimento", j_esp), (11, "massa", k_esp)):
            celulas = [ws.cell(linha, coluna) for linha in linhas]
            onde = ", ".join(celula.coordinate for celula in celulas)
            valores = [celula.value for celula in celulas]
            if not all(isinstance(valor, (int, float)) for valor in valores):
                falhas.append(f"{onde}: {nome} não é número")
                continue
            total = sum(float(valor) for valor in valores)
            if abs(total - esperado) > tolerancia_relativa(esperado):
                falhas.append(
                    f"{onde}: {nome} {total!r} ≠ conta independente {esperado!r} (Ø{bit}, perda {p:g}%)"
                )
    for bitola in sorted(set(tot_cm) - set(linhas_da_bitola)):
        falhas.append(f"posições com Ø{bitola:g} sem linha no resumo")
    valores_k = [ws.cell(j + 3, 11).value for j in range(len(resumo))]
    total_k = ws.cell(linha_total, 11).value
    if all(isinstance(v, (int, float)) for v in valores_k) and isinstance(total_k, (int, float)):
        soma = sum(float(v) for v in valores_k)
        if abs(soma - float(total_k)) > tolerancia_relativa(float(total_k)):
            falhas.append(f"K{linha_total}: TOTAL {total_k!r} ≠ Σ das linhas de K {soma!r}")


def conferir_ferros(pasta: pathlib.Path) -> list[str]:
    """Confere ``amostra-ferros`` (.csv e .xlsx) e devolve as falhas (lista vazia = OK)."""
    csv_path = pasta / "amostra-ferros.csv"
    xlsx_path = pasta / "amostra-ferros.xlsx"
    falhas: list[str] = []
    for arq in (csv_path, xlsx_path):
        if not arq.is_file():
            return [f"falta {arq.name} em {pasta}"]
    if not tem_bom(csv_path):
        falhas.append("amostra-ferros.csv sem BOM UTF-8")
    linhas = linhas_csv(csv_path)
    idx_resumo = next((i for i, t in enumerate(linhas) if t.startswith("RESUMO +")), None)
    if idx_resumo is None or linhas[0] != "POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.":
        return falhas + ["amostra-ferros.csv sem cabeçalho ou sem a linha RESUMO"]
    titulo_resumo = linhas[idx_resumo]
    posicoes = [t.split(";") for t in linhas[1:idx_resumo] if t.strip()]
    resumo = []
    total_csv = None
    for texto in linhas[idx_resumo + 2:]:
        if not texto.strip():
            continue
        campos = texto.split(";")
        if campos[2] == "TOTAL":
            total_csv = campos[3]
            break
        resumo.append(campos)
    if total_csv is None or any(len(c) != 6 for c in posicoes) or any(len(c) != 4 for c in resumo):
        return falhas + ["amostra-ferros.csv com linha fora do formato"]

    wb = openpyxl.load_workbook(xlsx_path, data_only=False)
    if wb.sheetnames != ["Lista de ferros"]:
        return falhas + [f"abas do .xlsx: {wb.sheetnames} (esperado ['Lista de ferros'])"]
    ws = wb["Lista de ferros"]

    for k, titulo in enumerate(TITULOS_LISTA):
        celula = ws.cell(1, k + 1)
        if celula.value != titulo or not celula.font.b:
            falhas.append(f"{celula.coordinate}: esperado «{titulo}» em negrito, obtido {celula.value!r}")
    h1 = ws["H1"]
    if h1.value != titulo_resumo or not h1.font.b:
        falhas.append(f"H1: esperado «{titulo_resumo}» em negrito, obtido {h1.value!r}")
    for k, titulo in enumerate(TITULOS_RESUMO):
        celula = ws.cell(2, 8 + k)
        if celula.value != titulo or not celula.font.b:
            falhas.append(f"{celula.coordinate}: esperado «{titulo}» em negrito, obtido {celula.value!r}")

    for i, (pos, bit, quant, cunt, ctot, obs) in enumerate(posicoes):
        linha = i + 2
        if not inteiro_igual(ws.cell(linha, 1).value, pos):
            falhas.append(f"A{linha}: POS. {ws.cell(linha, 1).value!r} ≠ {pos}")
        if not proximo(float(ws.cell(linha, 2).value or 0), numero(bit), TOL_EXATA):
            falhas.append(f"B{linha}: BIT. {ws.cell(linha, 2).value!r} ≠ {bit}")
        for coluna, texto in ((3, quant), (4, cunt), (5, ctot)):
            if not inteiro_igual(ws.cell(linha, coluna).value, texto):
                falhas.append(f"{ws.cell(linha, coluna).coordinate}: {ws.cell(linha, coluna).value!r} ≠ {texto}")
        for coluna in range(1, 6):
            if ws.cell(linha, coluna).data_type != "n":
                falhas.append(f"{ws.cell(linha, coluna).coordinate} não é número")
        valor_obs = ws.cell(linha, 6).value
        if (obs or None) != (valor_obs or None):
            falhas.append(f"F{linha}: OBS. {valor_obs!r} ≠ {obs!r}")
    if ws.cell(len(posicoes) + 2, 1).value is not None:
        falhas.append("há posição no .xlsx a mais que no .csv")

    for j, (aco, bit, total_m, peso) in enumerate(resumo):
        linha = j + 3
        if ws.cell(linha, 8).value != aco:
            falhas.append(f"H{linha}: aço {ws.cell(linha, 8).value!r} ≠ {aco!r}")
        for coluna in (9, 10, 11):
            if ws.cell(linha, coluna).data_type != "n":
                falhas.append(f"{ws.cell(linha, coluna).coordinate} não é número")
        if not proximo(float(ws.cell(linha, 9).value or 0), numero(bit), TOL_EXATA):
            falhas.append(f"I{linha}: diâmetro {ws.cell(linha, 9).value!r} ≠ {bit}")
        if not proximo(float(ws.cell(linha, 10).value or 0), numero(total_m), TOL_CSV_LISTA):
            falhas.append(f"J{linha}: total {ws.cell(linha, 10).value!r} fora de {total_m} (±0,005)")
        if not proximo(float(ws.cell(linha, 11).value or 0), numero(peso), TOL_CSV_LISTA):
            falhas.append(f"K{linha}: peso {ws.cell(linha, 11).value!r} fora de {peso} (±0,005)")
    linha_total = len(resumo) + 3
    if ws.cell(linha_total, 10).value != "TOTAL":
        falhas.append(f"J{linha_total}: esperado TOTAL, obtido {ws.cell(linha_total, 10).value!r}")
    else:
        if not ws.cell(linha_total, 10).font.b:
            falhas.append(f"J{linha_total}: TOTAL sem negrito")
        if ws.cell(linha_total, 11).data_type != "n":
            falhas.append(f"K{linha_total} não é número")
        elif not proximo(float(ws.cell(linha_total, 11).value or 0), numero(total_csv), TOL_CSV_LISTA):
            falhas.append(f"K{linha_total}: total {ws.cell(linha_total, 11).value!r} fora de {total_csv} (±0,005)")
    if ws.cell(linha_total + 1, 10).value is not None:
        falhas.append("há linha de resumo a mais no .xlsx")

    h1_texto = h1.value if isinstance(h1.value, str) else ""
    m = re.fullmatch(r"RESUMO \+(\d+(?:[.,]\d+)?)%", h1_texto)
    if m is None:
        falhas.append(f"H1: sem a perda («RESUMO +p%»), obtido {h1.value!r}")
    else:
        conferir_conta(falhas, ws, posicoes, resumo, numero(m.group(1)), linha_total)

    checar_formatos(falhas, ws, range(2, ws.max_row + 1), {
        1: "General", 2: "General", 3: "General", 4: "General", 5: "General",
        9: "General", 10: "0.00", 11: "0.00",
    })

    for k, largura in enumerate(LARGURAS_LISTA):
        letra = openpyxl.utils.get_column_letter(k + 1)
        atual = ws.column_dimensions[letra].width
        if atual is None or not proximo(float(atual), float(largura), 0.01):
            falhas.append(f"largura da coluna {letra}: {atual} ≠ {largura} (±0,01)")

    return falhas + sem_formula(ws)


def conferir_bim(pasta: pathlib.Path) -> list[str]:
    """Confere ``obra-bim-quantitativos`` (.csv e .xlsx) e devolve as falhas (lista vazia = OK)."""
    csv_path = pasta / "obra-bim-quantitativos.csv"
    xlsx_path = pasta / "obra-bim-quantitativos.xlsx"
    for arq in (csv_path, xlsx_path):
        if not arq.is_file():
            return [f"falta {arq.name} em {pasta}"]
    falhas: list[str] = []
    if not tem_bom(csv_path):
        falhas.append("obra-bim-quantitativos.csv sem BOM UTF-8")
    linhas = [t.split(";") for t in linhas_csv(csv_path) if t.strip()]
    elementos = [c for c in linhas if c[0] == "ELEMENTO"]
    pavimentos = [c for c in linhas if c[0] == "PAVIMENTO"]
    totais = [c for c in linhas if c[0] == "TOTAL"]
    if len(totais) != 1 or any(len(c) != 9 for c in elementos + pavimentos + totais):
        return falhas + ["obra-bim-quantitativos.csv fora do formato (escopo;id;…;peso_ton)"]
    total = totais[0]

    wb = openpyxl.load_workbook(xlsx_path, data_only=False)
    if wb.sheetnames != ["Elementos", "Pavimentos"]:
        return falhas + [f"abas do .xlsx: {wb.sheetnames} (esperado ['Elementos', 'Pavimentos'])"]
    we, wp = wb["Elementos"], wb["Pavimentos"]
    for ws, cabecalho in ((we, CABECALHO_ELEMENTOS), (wp, CABECALHO_PAVIMENTOS)):
        lido = [ws.cell(1, k + 1).value for k in range(len(cabecalho))]
        if lido != cabecalho:
            falhas.append(f"{ws.title}: cabeçalho {lido} ≠ {cabecalho}")
        for k in range(len(cabecalho)):
            if not ws.cell(1, k + 1).font.b:
                falhas.append(f"{ws.title}!{ws.cell(1, k + 1).coordinate}: cabeçalho sem negrito")

    # Elementos: casa por id. Volume e fôrma com 4 casas no .csv; kN com 3; t com 4.
    linhas_e = {}
    for r in range(2, we.max_row + 1):
        if we.cell(r, 1).value not in (None, "TOTAL"):
            linhas_e[we.cell(r, 1).value] = r
    if len(linhas_e) != len(elementos):
        falhas.append(f"Elementos: {len(linhas_e)} linhas, o .csv tem {len(elementos)}")
    for _, eid, tipo, pav, _, vol, forma, kn, ton in elementos:
        r = linhas_e.get(eid)
        if r is None:
            falhas.append(f"elemento {eid} do .csv não está em Elementos")
            continue
        if we.cell(r, 2).value != tipo or we.cell(r, 3).value != pav:
            falhas.append(f"{eid}: tipo/pavimento {we.cell(r, 2).value!r}/{we.cell(r, 3).value!r} ≠ {tipo!r}/{pav!r}")
        checar_numeros(falhas, we, r, [(4, vol, 4), (5, forma, 4), (6, kn, 3), (7, ton, 4)])

    # Pavimentos: casa pelo nome do pavimento.
    linhas_p = {wp.cell(r, 1).value: r for r in range(2, wp.max_row + 1) if wp.cell(r, 1).value not in (None, "TOTAL")}
    if len(linhas_p) != len(pavimentos):
        falhas.append(f"Pavimentos: {len(linhas_p)} linhas, o .csv tem {len(pavimentos)}")
    for _, _, _, pav, quant, vol, forma, kn, ton in pavimentos:
        r = linhas_p.get(pav)
        if r is None:
            falhas.append(f"pavimento {pav!r} do .csv não está em Pavimentos")
            continue
        if not inteiro_igual(wp.cell(r, 2).value, quant):
            falhas.append(f"Pavimentos!B{r}: quantidade {wp.cell(r, 2).value!r} ≠ {quant}")
        checar_numeros(falhas, wp, r, [(3, vol, 4), (4, forma, 4), (5, kn, 3), (6, ton, 4)])

    # TOTAL nas duas abas.
    rt_e = next((r for r in range(2, we.max_row + 1) if we.cell(r, 1).value == "TOTAL"), None)
    rt_p = next((r for r in range(2, wp.max_row + 1) if wp.cell(r, 1).value == "TOTAL"), None)
    if rt_e is None or rt_p is None:
        return falhas + ["falta a linha TOTAL em Elementos ou em Pavimentos"]
    checar_numeros(falhas, we, rt_e, [(4, total[5], 4), (5, total[6], 4), (6, total[7], 3), (7, total[8], 4)])
    if not inteiro_igual(wp.cell(rt_p, 2).value, total[4]):
        falhas.append(f"Pavimentos TOTAL: quantidade {wp.cell(rt_p, 2).value!r} ≠ {total[4]}")
    checar_numeros(falhas, wp, rt_p, [(3, total[5], 4), (4, total[6], 4), (5, total[7], 3), (6, total[8], 4)])

    # Conta: a soma das linhas tem de dar o TOTAL, coluna a coluna (sem o .csv, que vem arredondado).
    checar_somas(falhas, we, sorted(linhas_e.values()), rt_e, range(4, 8), "Elementos")
    checar_somas(falhas, wp, sorted(linhas_p.values()), rt_p, range(2, 7), "Pavimentos")

    checar_formatos(falhas, we, range(2, we.max_row + 1), {4: "0.000", 5: "0.000", 6: "0.00", 7: "0.000"})
    checar_formatos(falhas, wp, range(2, wp.max_row + 1), {2: "General", 3: "0.000", 4: "0.000", 5: "0.00", 6: "0.000"})
    return falhas + sem_formula(we) + sem_formula(wp)


def checar_numeros(falhas, ws, linha, colunas) -> None:
    """Confere numéricos da linha: cada item é (coluna, texto do .csv, casas do .csv).

    |Δ| tem de ser no máximo metade da última casa do .csv (`0,5 × 10^-casas`).
    """
    for coluna, texto, casas in colunas:
        valor = ws.cell(linha, coluna).value
        tol = 0.5 * 10 ** (-casas) + TOL_EXATA
        if not isinstance(valor, (int, float)) or not proximo(float(valor), numero(texto), tol):
            falhas.append(f"{ws.title}!{ws.cell(linha, coluna).coordinate}: {valor!r} fora de {texto} (±{tol - TOL_EXATA:g})")


def checar_somas(falhas, ws, linhas, linha_total: int, colunas, nome: str) -> None:
    """Σ das linhas (por coluna) tem de dar a linha TOTAL, com a tolerância relativa da conta."""
    for coluna in colunas:
        letra = openpyxl.utils.get_column_letter(coluna)
        valores = [ws.cell(r, coluna).value for r in linhas]
        total = ws.cell(linha_total, coluna).value
        if not all(isinstance(v, (int, float)) for v in valores) or not isinstance(total, (int, float)):
            falhas.append(f"{nome}!{letra}: valor que não é número na soma do TOTAL")
            continue
        soma = sum(float(v) for v in valores)
        if abs(soma - float(total)) > tolerancia_relativa(float(total)):
            falhas.append(f"{nome}!{letra}{linha_total}: TOTAL {total!r} ≠ Σ das linhas {soma!r}")


def conferir_pasta(pasta: pathlib.Path) -> list[str]:
    """Todas as falhas dos pares da pasta."""
    if openpyxl is None:
        return ["openpyxl não instalado (pip install openpyxl)"]
    if not pasta.is_dir():
        return [f"{pasta} não é uma pasta"]
    try:
        return conferir_ferros(pasta) + conferir_bim(pasta) + conferir_todas_as_abas(pasta)
    except Exception as erro:  # arquivo corrompido, zip inválido, etc.: falha com mensagem
        return [f"não foi possível ler os arquivos: {erro}"]


def escrever_par_ferros(pasta: pathlib.Path, variante: str | None) -> None:
    """Par de lista de ferros montado com openpyxl (para o autoteste).

    ``variante``: ``"numero"`` troca E2 (5000 → 5001), o que o .csv desmente; ``"conta"`` põe 55,004 em
    J3 (o .csv arredondado diz 55,00, então só a conta independente pega); ``"dois_acos"`` põe CA-50 e
    CA-60 em Ø10 (32 m e 23 m, que somam os 55 m da bitola), que está certo e tem de passar;
    ``"i3_texto"`` grava o diâmetro da primeira linha do resumo (I3) como texto; ``"total_sem_negrito"``
    tira o negrito de J(TOTAL); ``"algarismos"`` grava 55,00000000000001 (16 algarismos, o resto binário
    do defeito) em M1, fora das colunas conferidas, e só a regra de algarismos pode pegar. (O openpyxl
    escreve no máximo 16 algarismos: um valor de 17 não chegaria ao arquivo como tal.) ``"inteiro_1e15"``
    põe o inteiro 1000000000000000 em M2 (16 algarismos, zeros do fim: aceito).
    """
    if variante == "dois_acos":
        resumo_csv = ["CA-50;10;32,00;19,74", "CA-60;10;23,00;14,19", "CA-50;12,5;7,76;7,47"]
    else:
        resumo_csv = ["CA-50;10;55,00;33,94", "CA-50;12,5;7,76;7,47"]
    csv_linhas = [
        "POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.",
        "1;10;10;500;5000;",
        "2;12,5;3;235;705;avulsa",
        "",
        "RESUMO +10%",
        "Aço;Diâmetro (mm);Total(m);Peso(kg)",
        *resumo_csv,
        ";;TOTAL;41,40",
    ]
    (pasta / "amostra-ferros.csv").write_text("\n".join(csv_linhas) + "\n", encoding="utf-8-sig")

    # Conta com 10% de perda: Ø10 = 5000 cm → 50 m × 1,1 = 55 m, × 0,617; Ø12,5 = 705 cm → 7,05 m × 1,1 = 7,755 m, × 0,963.
    comp_10, comp_12 = 55.0, 7.755
    k_10, k_12 = comp_10 * 0.617, comp_12 * 0.963
    j_10 = comp_10 + (0.004 if variante == "conta" else 0.0)
    if variante == "dois_acos":
        # CA-50 e CA-60 em Ø10: 32 m e 23 m, que somam os 55 m da bitola.
        aços = [("CA-50", 10, 32.0, 32.0 * 0.617), ("CA-60", 10, 23.0, 23.0 * 0.617), ("CA-50", 12.5, comp_12, k_12)]
    else:
        aços = [("CA-50", 10, j_10, k_10), ("CA-50", 12.5, comp_12, k_12)]

    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "Lista de ferros"
    for k, largura in enumerate(LARGURAS_LISTA):
        ws.column_dimensions[openpyxl.utils.get_column_letter(k + 1)].width = largura
    negrito = openpyxl.styles.Font(bold=True)
    for k, titulo in enumerate(TITULOS_LISTA):
        ws.cell(1, k + 1, titulo).font = negrito
    ws["H1"] = "RESUMO +10%"
    ws["H1"].font = negrito
    for k, titulo in enumerate(TITULOS_RESUMO):
        ws.cell(2, 8 + k, titulo).font = negrito
    ws.cell(2, 1, 1)
    ws.cell(2, 2, 10)
    ws.cell(2, 3, 10)
    ws.cell(2, 4, 500)
    ws.cell(2, 5, 5001 if variante == "numero" else 5000)
    ws.cell(2, 6, None)
    ws.cell(3, 1, 2)
    ws.cell(3, 2, 12.5)
    ws.cell(3, 3, 3)
    ws.cell(3, 4, 235)
    ws.cell(3, 5, 705)
    ws.cell(3, 6, "avulsa")
    for linha, (aco, bit, comp, massa) in enumerate(aços, start=3):
        diametro = str(bit) if variante == "i3_texto" and linha == 3 else bit
        ws.cell(linha, 8, aco)
        ws.cell(linha, 9, diametro)
        ws.cell(linha, 10, comp).number_format = "0.00"
        ws.cell(linha, 11, massa).number_format = "0.00"
    linha_total = len(aços) + 3
    ws.cell(linha_total, 10, "TOTAL")
    if variante != "total_sem_negrito":
        ws.cell(linha_total, 10).font = negrito
    ws.cell(linha_total, 11, sum(massa for _aco, _bit, _comp, massa in aços)).number_format = "0.00"
    arredondar_como_o_codigo(wb)
    if variante == "algarismos":
        ws["M1"] = 55.00000000000001
    if variante == "inteiro_1e15":
        ws["M2"] = 1000000000000000  # inteiro de 16 algarismos, zeros do fim: tem de passar
    wb.save(pasta / "amostra-ferros.xlsx")


def escrever_par_bim(pasta: pathlib.Path, variante: str | None) -> None:
    """Quantitativos BIM montados com openpyxl (para o autoteste). ``variante="volume"`` põe 0,7 no
    volume de P1 (o .csv diz 0,6000); a soma das linhas também deixa de bater com o TOTAL.
    ``variante="formato_f2"`` põe ``0.000`` na F2 de Elementos (o certo é ``0.00``);
    ``variante="pav_total"`` soma 1e-6 ao TOTAL de Pavimentos em C (dentro da tolerância do .csv, mas
    fora da soma das linhas); ``variante="algarismos"`` grava 55,00000000000001 (16 algarismos) em H1 de
    Pavimentos, fora das colunas conferidas."""
    elementos = [
        ("P1", "Pilar Retangular", "Térreo", 0.6, 5.4, 15.0),
        ("V1", "Viga Retangular", "Térreo", 0.5, 6.0, 12.5),
    ]
    vol_t = sum(e[3] for e in elementos)
    forma_t = sum(e[4] for e in elementos)
    kn_t = sum(e[5] for e in elementos)
    ton_t = sum(e[5] / 9.80665 for e in elementos)

    csv_linhas = ["escopo;id;tipo;pavimento;quantidade;volume_m3;area_forma_m2;peso_kn;peso_ton"]
    for eid, tipo, pav, vol, forma, kn in elementos:
        csv_linhas.append(f"ELEMENTO;{eid};{tipo};{pav};1;{vol:.4f};{forma:.4f};{kn:.3f};{kn / 9.80665:.4f}")
    csv_linhas.append(f"PAVIMENTO;-;-;Térreo;2;{vol_t:.4f};{forma_t:.4f};{kn_t:.3f};{ton_t:.4f}")
    csv_linhas.append(f"TOTAL;-;-;-;2;{vol_t:.4f};{forma_t:.4f};{kn_t:.3f};{ton_t:.4f}")
    (pasta / "obra-bim-quantitativos.csv").write_text("\n".join(csv_linhas) + "\n", encoding="utf-8-sig")

    negrito = openpyxl.styles.Font(bold=True)
    wb = openpyxl.Workbook()
    we = wb.active
    we.title = "Elementos"
    for k, titulo in enumerate(CABECALHO_ELEMENTOS):
        we.cell(1, k + 1, titulo).font = negrito
    for i, (eid, tipo, pav, vol, forma, kn) in enumerate(elementos):
        linha = i + 2
        vol_xlsx = 0.7 if variante == "volume" and i == 0 else vol
        for coluna, valor in enumerate([eid, tipo, pav, vol_xlsx, forma, kn, kn / 9.80665], start=1):
            we.cell(linha, coluna, valor)
    linha_t = len(elementos) + 2
    for coluna, valor in enumerate(["TOTAL", None, None, vol_t, forma_t, kn_t, ton_t], start=1):
        we.cell(linha_t, coluna, valor)
    we.cell(linha_t, 1).font = negrito
    for linha in range(2, linha_t + 1):
        for coluna, formato in ((4, "0.000"), (5, "0.000"), (6, "0.00"), (7, "0.000")):
            we.cell(linha, coluna).number_format = formato
    if variante == "formato_f2":
        we["F2"].number_format = "0.000"

    wp = wb.create_sheet("Pavimentos")
    for k, titulo in enumerate(CABECALHO_PAVIMENTOS):
        wp.cell(1, k + 1, titulo).font = negrito
    for linha, nome in ((2, "Térreo"), (3, "TOTAL")):
        valores = [nome, 2, vol_t, forma_t, kn_t, ton_t]
        if variante == "pav_total" and linha == 3:
            valores[2] = vol_t + 1e-6
        for coluna, valor in enumerate(valores, start=1):
            wp.cell(linha, coluna, valor)
        for coluna, formato in ((2, "General"), (3, "0.000"), (4, "0.000"), (5, "0.00"), (6, "0.000")):
            wp.cell(linha, coluna).number_format = formato
    wp.cell(3, 1).font = negrito
    arredondar_como_o_codigo(wb)
    if variante == "algarismos":
        wp["H1"] = 55.00000000000001  # 16 algarismos, fora das colunas conferidas: só a regra pega
    wb.save(pasta / "obra-bim-quantitativos.xlsx")


def trocar_no_xml(caminho: pathlib.Path, de: str, para: str) -> None:
    """Troca um trecho no XML das abas do .xlsx (para plantar um `<v>` que o openpyxl não grava, como inf)."""
    with zipfile.ZipFile(caminho) as zf:
        itens = [(info, zf.read(info.filename)) for info in zf.infolist()]
    trocados = 0
    novos = []
    for info, dados in itens:
        if re.fullmatch(r"xl/worksheets/[^/]+\.xml", info.filename):
            trecho = dados.decode("utf-8")
            trocados += trecho.count(de)
            dados = trecho.replace(de, para).encode("utf-8")
        novos.append((info, dados))
    if trocados != 1:
        raise RuntimeError(f"{de!r} aparece {trocados} vez(es) nas abas de {caminho.name}")
    with zipfile.ZipFile(caminho, "w", zipfile.ZIP_DEFLATED) as zf:
        for info, dados in novos:
            zf.writestr(info.filename, dados)


def ferros_com_algarismos(pasta: pathlib.Path) -> list[str]:
    """Falhas da lista de ferros, com a regra de algarismos (sem o resto da pasta)."""
    return conferir_ferros(pasta) + conferir_todas_as_abas(pasta)


def bim_com_algarismos(pasta: pathlib.Path) -> list[str]:
    """Falhas dos quantitativos BIM, com a regra de algarismos (sem o resto da pasta)."""
    return conferir_bim(pasta) + conferir_todas_as_abas(pasta)


def escrever_dois_pares(pasta: pathlib.Path, variante_bim: str | None) -> None:
    """Os dois pares na mesma pasta: a lista certa e o BIM com ``variante_bim``."""
    escrever_par_ferros(pasta, None)
    escrever_par_bim(pasta, variante_bim)


def escrever_pasta_com_inf(pasta: pathlib.Path, _variante: str | None) -> None:
    """Os dois pares certos e mais um .xlsx da pasta com `<v>inf</v>` (o openpyxl não abre inf, então a
    regra de algarismos, que lê o XML cru, é que tem de pegar)."""
    escrever_par_ferros(pasta, None)
    escrever_par_bim(pasta, None)
    extra = openpyxl.Workbook()
    extra.active["M1"] = 1.123456789  # trocado por inf no XML depois de salvar
    extra.save(pasta / "extra.xlsx")
    trocar_no_xml(pasta / "extra.xlsx", "<v>1.123456789</v>", "<v>inf</v>")


#: Contagem de algarismos pedida pela docstring de ``algarismos_significativos``: (texto do XML, esperado).
CASOS_CONTAGEM = [
    ("0", 0), ("-0.0", 0), ("0.48", 2), ("-0.48", 2), ("0.50", 2), ("1.5e-7", 2),
    ("5000", 1), ("1000000000000000", 1), ("10000000000000001", 17),
    ("0.4800000000000001", 16), ("55.00000000000001", 16),
]


def autoteste() -> int:
    """Cada par certo passa e cada par com um erro plantado tem de falhar (com a mensagem certa)."""
    for texto, esperado in CASOS_CONTAGEM:
        obtido = algarismos_significativos(texto)
        if obtido != esperado:
            print(f"autoteste FALHOU (contagem de {texto!r}): {obtido} ≠ {esperado}", file=sys.stderr)
            return 1
    casos = [
        ("lista certa", escrever_par_ferros, None, ferros_com_algarismos, True, ""),
        ("lista com E2 trocado", escrever_par_ferros, "numero", ferros_com_algarismos, False, ""),
        ("lista com J somado +0,004 (igual ao CSV arredondado)", escrever_par_ferros, "conta",
         ferros_com_algarismos, False, "conta independente"),
        ("lista com dois aços na Ø10 (CA-50 e CA-60) certos", escrever_par_ferros, "dois_acos",
         ferros_com_algarismos, True, ""),
        ("lista com I3 gravado como texto", escrever_par_ferros, "i3_texto", ferros_com_algarismos, False, "I3"),
        ("lista com J(TOTAL) sem negrito", escrever_par_ferros, "total_sem_negrito", ferros_com_algarismos, False,
         "negrito"),
        ("lista com inteiro 1000000000000000 em M2 (16 algarismos, zeros do fim) aceito", escrever_par_ferros,
         "inteiro_1e15", ferros_com_algarismos, True, ""),
        ("BIM certo", escrever_par_bim, None, bim_com_algarismos, True, ""),
        ("BIM com volume trocado em Elementos", escrever_par_bim, "volume", bim_com_algarismos, False, ""),
        ("BIM com F2 de Elementos em 0.000", escrever_par_bim, "formato_f2", bim_com_algarismos, False, "F2"),
        ("BIM com TOTAL de Pavimentos +1e-6 em C", escrever_par_bim, "pav_total", bim_com_algarismos, False,
         "Σ das linhas"),
        ("lista com número de 16 algarismos (M1) fora das colunas conferidas", escrever_par_ferros,
         "algarismos", ferros_com_algarismos, False, "tem 16 algarismos"),
        ("pasta com os dois pares certos", escrever_dois_pares, None, conferir_pasta, True, ""),
        ("pasta com número de 16 algarismos na aba Pavimentos do BIM", escrever_dois_pares, "algarismos",
         conferir_pasta, False, "obra-bim-quantitativos.xlsx xl/worksheets/sheet2.xml H1"),
        ("pasta com <v>inf</v> num .xlsx da pasta", escrever_pasta_com_inf, None, conferir_pasta, False,
         "extra.xlsx xl/worksheets/sheet1.xml M1: <v> 'inf' não é número"),
    ]
    for nome, escrever, variante, conferir, deve_passar, pista in casos:
        with tempfile.TemporaryDirectory(prefix="conferir-xlsx-") as tmp:
            pasta = pathlib.Path(tmp)
            escrever(pasta, variante)
            falhas = conferir(pasta)
        if deve_passar and falhas:
            print(f"autoteste FALHOU ({nome}): o par certo foi recusado: " + "; ".join(falhas), file=sys.stderr)
            return 1
        if not deve_passar and not falhas:
            print(f"autoteste FALHOU ({nome}): o par com erro passou na conferência", file=sys.stderr)
            return 1
        if not deve_passar and pista and not any(pista in f for f in falhas):
            print(f"autoteste FALHOU ({nome}): a falha não é a esperada ({pista!r}): " + "; ".join(falhas), file=sys.stderr)
            return 1
    print("autoteste: OK (pares certos passam, inclusive dois aços na mesma bitola, inteiro de 1e15 e pasta com "
          "os dois pares; número, conta, volume, I3, negrito, formato, soma do TOTAL, 16 algarismos (lista e "
          "BIM) e <v>inf</v> trocados falham; contagem de algarismos conferida)")
    return 0


def main(argv: list[str]) -> int:
    """Uso: ``conferir_xlsx.py <pasta>`` ou ``conferir_xlsx.py --autoteste``."""
    if argv == ["--autoteste"]:
        if openpyxl is None:
            print("openpyxl não instalado (pip install openpyxl)", file=sys.stderr)
            return 1
        return autoteste()
    if len(argv) != 1:
        print("uso: conferir_xlsx.py <pasta> | --autoteste", file=sys.stderr)
        return 1
    falhas = conferir_pasta(pathlib.Path(argv[0]))
    if falhas:
        print(f"FALHA na conferência do .xlsx: {len(falhas)} problema(s)", file=sys.stderr)
        for falha in falhas:
            print(f"  {falha}", file=sys.stderr)
        return 1
    print(f"conferir_xlsx: OK ({argv[0]})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

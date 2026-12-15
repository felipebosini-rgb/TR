#!/usr/bin/env python3
"""Regras mecânicas da extensão civil (TRSul CAD).

Uso (diretório atual = ``civil/``)::

    python3 -I scripts/regras.py isolamento   # grafo de dependências, lints, forbid, unsafe do plugin
    python3 -I scripts/regras.py literais     # `== 0.0` e tolerância solta (1e-6)
    python3 -I scripts/regras.py lock         # Cargo.lock do civil igual ao da raiz (pacotes comuns)
    python3 -I scripts/regras.py autoteste    # prova que as regras acima pegam violações

Só biblioteca padrão. Código de saída 0 se tudo conforme; diferente de 0, com
mensagens em português (uma por violação), caso contrário.

A lógica é separada da entrada e saída: as funções ``verificar_isolamento`` e
``analisar_literais`` recebem dados (dict de metadados do ``cargo metadata``,
texto de arquivo) e devolvem a lista de violações. Assim o ``autoteste`` as
exercita com dados falsos em memória, sem tocar no disco do repositório.

Limitações conhecidas do detector lexical de literais (é texto, não parser):
  * não pega ``assert_eq!(x, 0.0)``, ``match x { 0.0 => .. }`` nem ``x.eq(&0.0)``;
  * não pega ``f64::EPSILON`` nem tolerância escrita sem expoente (``0.000001``);
  * trata só ``#[cfg(test)]`` exato como teste; ``#[cfg(all(test, ..))]`` é lido
    como código de produção (pode gerar acusação falsa);
  * só ``crates/civil_base/src/tol.rs`` (tolerâncias) e ``crates/civil_base/src/constantes.rs``
    (constantes físicas padrão, como a viscosidade 1e-6) são isentos; ``tests/`` e
    ``tests.rs`` também.

Fonte das regras: plano da etapa 2 (seção "civil/scripts/regras.py") e seção 2
do ARCHITECTURE.md (grafo de dependências entre as crates).
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True  # não deixa `__pycache__` em civil/scripts

import contextlib
import io
import json
import re
import subprocess
import tempfile
import tomllib
from collections import deque
from pathlib import Path
from typing import Callable, NamedTuple

# --------------------------------------------------------------------------
# Tabelas de regras
# --------------------------------------------------------------------------

#: Crate de plugin: única que pode depender de ``ocs_*`` e não é "de cálculo".
PLUGIN = "trsul_civil_plugin"

#: Crate de aplicação (programa de linha de comando ``trsul-civil``): pode depender de todas as
#: crates de cálculo, mas não de ``ocs_*``, de janela, GPU ou UI, nem do plugin. Só o plugin
#: pode depender dela. Tem ``lib.rs`` com ``#![forbid(unsafe_code)]`` (a lógica fica
#: nele; o ``main.rs`` só escreve a saída) e entra na regra de literais.
APLICACAO = "civil_cli"

_CALCULO = [
    "civil_base",
    "civil_superficie",
    "civil_alinhamento",
    "civil_secao",
    "civil_volume",
    "civil_hidraulica",
    "civil_landxml",
    "civil_bim",
    "aco_catalogo",
    "aco_lista",
    "civil_xlsx",
]

#: Crates cujo ``src/`` a regra de literais varre: as de cálculo e a de aplicação.
_VARRIDAS = [*_CALCULO, APLICACAO]

#: Dependências diretas permitidas entre crates do workspace (ARCHITECTURE.md, seção 2).
#: Toda crate prevista está aqui, mesmo que ainda não exista no workspace.
PERMITIDO: dict[str, frozenset[str]] = {
    "civil_base": frozenset(),
    "civil_superficie": frozenset({"civil_base"}),
    "civil_alinhamento": frozenset({"civil_base"}),
    "civil_secao": frozenset({"civil_base", "civil_alinhamento", "civil_superficie"}),
    "civil_volume": frozenset({"civil_base", "civil_secao", "civil_superficie"}),
    "civil_hidraulica": frozenset({"civil_base"}),
    "civil_landxml": frozenset({"civil_base", "civil_superficie", "civil_alinhamento"}),
    "civil_bim": frozenset({"civil_base"}),
    "aco_catalogo": frozenset({"civil_base"}),
    "aco_lista": frozenset({"civil_base", "aco_catalogo"}),
    # escritor de .xlsx: não depende de nenhuma crate do workspace, só de flate2
    "civil_xlsx": frozenset(),
    APLICACAO: frozenset(_CALCULO),
    PLUGIN: frozenset([*_CALCULO, APLICACAO]),
}

#: Fecho externo do spade 2.15.1 (CDT da malha refeita da cava), como `isolamento` o acusa em
#: `cargo metadata --all-features` (o spade não ativa features opcionais sem pedido).
_FECHO_SPADE = frozenset({
    "spade", "hashbrown", "num-traits", "robust", "smallvec",
    "allocator-api2", "equivalent", "foldhash", "autocfg",
})

#: Lista branca de crates externas no fecho transitivo (dependências normais e de
#: build). ``None`` = sem restrição de lista branca (só a lista negra vale).
EXTERNAS_PERMITIDAS: dict[str, frozenset[str] | None] = {
    "civil_base": frozenset(),
    # spade: triangulação de Delaunay com restrições da malha refeita (`malha.rs`)
    "civil_superficie": _FECHO_SPADE,
    "civil_alinhamento": frozenset(),
    "civil_secao": _FECHO_SPADE,
    "civil_volume": _FECHO_SPADE,
    "civil_hidraulica": frozenset(),
    "civil_bim": frozenset(),
    # memchr: dependência obrigatória do roxmltree desde a 0.21 (conferido em 07/12/2026)
    "civil_landxml": frozenset({"roxmltree", "memchr"}) | _FECHO_SPADE,
    "aco_catalogo": frozenset(),
    "aco_lista": frozenset(),
    # flate2 e o fecho dele (cargo metadata --all-features, que esta regra lê; zlib-rs é aresta
    # do Cargo.lock, não entra na compilação de civil_xlsx)
    "civil_xlsx": frozenset({"flate2", "crc32fast", "cfg-if", "miniz_oxide", "adler2",
                             "simd-adler32", "zlib-rs"}),
    # as transitivas do civil_landxml (roxmltree, memchr) e as do civil_xlsx (flate2 e fecho), de
    # que o civil_cli depende; sem dependência externa direta e sem `ocs_*`
    APLICACAO: frozenset({"roxmltree", "memchr", "flate2", "crc32fast", "cfg-if", "miniz_oxide",
                          "adler2", "simd-adler32", "zlib-rs"}) | _FECHO_SPADE,
    PLUGIN: None,
}

#: Lista branca de dev-dependencies externas por crate. Hoje vazia para todas.
DEV_EXTERNAS_PERMITIDAS: dict[str, frozenset[str]] = {nome: frozenset() for nome in PERMITIDO}

#: Lista negra de nomes (comparados com ``-`` normalizado para ``_``, por prefixo).
#: ``ocs_`` só é aceito na crate do plugin.
LISTA_NEGRA = re.compile(
    r"^(ocs_|iced|wgpu|winit|glam|naga|tiny_skia|softbuffer|raw_window_handle"
    r"|opencaddocument|gtk|x11|wayland)"
)


class Violacao(NamedTuple):
    """Uma violação de regra de isolamento.

    ``regra`` é a letra do plano ((a) a (f)) ou ``dev`` para dev-dependency.
    """

    regra: str
    crate: str
    mensagem: str

    def __str__(self) -> str:
        return f"[regra {self.regra}] {self.crate}: {self.mensagem}"


def _norm(nome: str) -> str:
    """Normaliza nome de crate (``-`` e ``_`` são equivalentes no cargo)."""
    return nome.replace("-", "_").lower()


# --------------------------------------------------------------------------
# Isolamento (lógica pura sobre o dict do `cargo metadata`)
# --------------------------------------------------------------------------

LerManifesto = Callable[[dict], dict]
LerLib = Callable[[dict], str | None]


def _grafo(meta: dict):
    """Extrai de ``meta`` os índices usados pelas regras.

    Devolve ``(pacotes_por_id, membros_ids, arestas)``. ``arestas[id]`` é uma lista
    de ``(id_destino, tipos)`` com ``tipos`` ⊆ {``normal``, ``build``, ``dev``}.
    """
    pacotes = {p["id"]: p for p in meta["packages"]}
    membros = list(meta["workspace_members"])
    arestas: dict[str, list[tuple[str, set[str]]]] = {}
    for no in meta.get("resolve", {}).get("nodes", []):
        lista = []
        for dep in no.get("deps", []):
            tipos = {k.get("kind") or "normal" for k in dep.get("dep_kinds", [])} or {"normal"}
            lista.append((dep["pkg"], tipos))
        arestas[no["id"]] = lista
    return pacotes, membros, arestas


def verificar_isolamento(meta: dict, ler_manifesto: LerManifesto, ler_lib: LerLib) -> list[Violacao]:
    """Aplica as regras (a) a (f) e a de dev-dependencies aos metadados.

    ``meta``: saída do ``cargo metadata --format-version 1`` já decodificada.
    ``ler_manifesto(pacote)``: devolve o ``Cargo.toml`` do membro como dict.
    ``ler_lib(pacote)``: devolve o texto de ``src/lib.rs`` do membro, ou ``None``.
    """
    pacotes, membros, arestas = _grafo(meta)
    nome_de = {i: p["name"] for i, p in pacotes.items()}
    eh_membro = set(membros)
    violacoes: list[Violacao] = []

    for mid in membros:
        pacote = pacotes[mid]
        nome = pacote["name"]
        classificado = nome in PERMITIDO

        # (f) membro não classificado
        if not classificado:
            violacoes.append(Violacao(
                "f", nome,
                "membro do workspace fora da tabela PERMITIDO de scripts/regras.py; "
                "classifique-o (e atualize o ARCHITECTURE.md) antes de seguir"))

        # (d) [lints] workspace = true
        try:
            manifesto = ler_manifesto(pacote)
        except (OSError, tomllib.TOMLDecodeError) as erro:
            violacoes.append(Violacao("d", nome, f"não foi possível ler o Cargo.toml: {erro}"))
        else:
            if manifesto.get("lints", {}).get("workspace") is not True:
                violacoes.append(Violacao(
                    "d", nome, "falta `[lints] workspace = true` no Cargo.toml do membro"))

        # (e) #![forbid(unsafe_code)] nas crates de cálculo
        if classificado and nome != PLUGIN:
            texto = ler_lib(pacote)
            if texto is None:
                violacoes.append(Violacao("e", nome, "src/lib.rs não encontrado"))
            elif not re.search(r"#!\[\s*forbid\s*\(\s*unsafe_code\s*\)\s*\]", limpar_rust(texto)):
                violacoes.append(Violacao("e", nome, "falta `#![forbid(unsafe_code)]` no src/lib.rs"))

        diretas = arestas.get(mid, [])

        # (a) dependência direta (normal, build ou dev) em crate do workspace fora do grafo
        if classificado:
            for destino, _tipos in diretas:
                if destino in eh_membro and nome_de[destino] not in PERMITIDO[nome]:
                    violacoes.append(Violacao(
                        "a", nome,
                        f"depende de `{nome_de[destino]}`, que o grafo do ARCHITECTURE.md "
                        f"(seção 2) não permite (permitidas: {_lista(PERMITIDO[nome])})"))

        # dev-dependencies externas: lista branca própria (hoje vazia)
        for destino, tipos in diretas:
            if "dev" in tipos and destino not in eh_membro:
                if nome_de[destino] not in DEV_EXTERNAS_PERMITIDAS.get(nome, frozenset()):
                    violacoes.append(Violacao(
                        "dev", nome,
                        f"dev-dependency externa `{nome_de[destino]}` fora da lista branca "
                        f"de dev-dependencies (hoje vazia)"))

        # (b) fecho transitivo (normal + build): externas fora da lista branca
        # (c) lista negra de nomes
        branca = EXTERNAS_PERMITIDAS.get(nome, frozenset())
        anterior = _alcancaveis(mid, arestas, nome_de, eh_membro, parar_em_ocs=False)
        if nome == PLUGIN:
            # O plugin só tem `ocs_plugin_api` direto e herda o que ela puxar. Percorre-se
            # sem atravessar nós `ocs_*` externos: o que sobra é alcançado por caminho que
            # não passa pela API (ex.: plugin -> serde -> iced) e conta como violação.
            ant_c = _alcancaveis(mid, arestas, nome_de, eh_membro, parar_em_ocs=True)
        else:
            ant_c = anterior
        for destino in ant_c:
            if destino == mid or destino in eh_membro:
                continue
            externa = nome_de[destino]
            if not LISTA_NEGRA.match(_norm(externa)):
                continue
            if nome == PLUGIN and ant_c[destino] == mid and _norm(externa) == "ocs_plugin_api":
                continue
            violacoes.append(Violacao(
                "c", nome, f"depende de `{externa}` (lista negra: base gráfica/UI); "
                           f"caminho: {_caminho(destino, ant_c, nome_de)}"))
        for destino in anterior:
            if destino == mid or destino in eh_membro:
                continue
            externa = nome_de[destino]
            if branca is not None and externa not in branca:
                violacoes.append(Violacao(
                    "b", nome,
                    f"crate externa `{externa}` fora da lista branca "
                    f"({_lista(branca) if branca else 'nenhuma permitida'}); "
                    f"caminho: {_caminho(destino, anterior, nome_de)}"))
    return violacoes


def _alcancaveis(mid, arestas, nome_de, eh_membro, parar_em_ocs: bool) -> dict:
    """BFS por arestas normal/build; devolve ``alcançado -> predecessor``.

    Com ``parar_em_ocs`` não se expande a partir de crate externa ``ocs_*``.
    """
    anterior: dict[str, str | None] = {mid: None}
    fila = deque([mid])
    while fila:
        atual = fila.popleft()
        if (parar_em_ocs and atual != mid and atual not in eh_membro
                and _norm(nome_de[atual]).startswith("ocs_")):
            continue
        for destino, tipos in arestas.get(atual, []):
            if not (tipos & {"normal", "build"}) or destino in anterior:
                continue
            anterior[destino] = atual
            fila.append(destino)
    return anterior


def _lista(conjunto) -> str:
    """Formata um conjunto de nomes em ordem estável."""
    return ", ".join(sorted(conjunto)) if conjunto else "nenhuma"


def _caminho(destino: str, anterior: dict[str, str | None], nome_de: dict[str, str]) -> str:
    """Reconstrói ``raiz -> ... -> destino`` a partir do mapa de predecessores."""
    nomes = []
    atual: str | None = destino
    while atual is not None:
        nomes.append(nome_de[atual])
        atual = anterior[atual]
    return " -> ".join(reversed(nomes))


# --------------------------------------------------------------------------
# Unsafe do plugin (regra (g); lógica pura sobre texto)
# --------------------------------------------------------------------------

_PALAVRA_UNSAFE = re.compile(r"\bunsafe\b")
_ATRIBUTO_UNSAFE = re.compile(r"\b(?:allow|expect|warn)\s*\([^)]*\bunsafe_code\b[^)]*\)")
_ATRIBUTO_UNSAFE_INTERNO = re.compile(r"#\s*!\s*\[[^\]]*\bunsafe_code\b")
_ALLOW_NO_EXPORTAR = re.compile(
    r"#\s*\[\s*allow\s*\([^)]*\bunsafe_code\b[^)]*\)\s*\]\s*mod\s+exportar\s*\{")
_FONTE_DE_FORA = re.compile(r"\binclude\s*!|#\s*\[\s*path\s*=")


def verificar_unsafe_plugin(arquivos: dict[str, str]) -> list[Violacao]:
    """Regra (g): o ``unsafe`` do plugin só pode vir da expansão do ``export_plugin!``.

    ``arquivos``: caminho relativo a ``src/`` do plugin (``"lib.rs"``, ``"comandos.rs"``)
    -> texto. Sobre o texto limpo por ``limpar_rust``:
      0. ``include!`` ou ``#[path = ...]`` em qualquer arquivo (traz código de fora de
         ``src/``, que a regra não lê) -> violação;
      1. arquivo que não é ``lib.rs`` com ``unsafe`` ou atributo ``allow/expect/warn(unsafe_code)``
         -> violação;
      2. ``lib.rs`` com atributo interno ``#![...]`` que menciona ``unsafe_code`` (inclusive
         dentro de ``cfg_attr``; libera a crate inteira) -> violação;
      3. ``lib.rs``: se há mais de um atributo ``unsafe_code``, violação; se há um só e ele não
         está direto em ``mod exportar {``, violação;
      4. ``unsafe`` escrito em ``lib.rs`` (só a expansão do macro pode ter) -> violação.
    O ``unsafe`` de um arquivo que não é ``lib.rs`` já cai em (1), então não se conta duas vezes.
    """
    violacoes: list[Violacao] = []
    for rel, texto in sorted(arquivos.items()):
        limpo = limpar_rust(texto)
        if _FONTE_DE_FORA.search(limpo):
            violacoes.append(Violacao(
                "g", PLUGIN, f"{rel}: include! ou #[path] traz código de fora de src/, "
                             f"que a regra (g) não lê"))
        if rel != "lib.rs":
            if _PALAVRA_UNSAFE.search(limpo):
                violacoes.append(Violacao(
                    "g", PLUGIN, f"{rel}: palavra `unsafe` fora de lib.rs; o unsafe só pode "
                                 f"vir da expansão do export_plugin! em lib.rs"))
            if _ATRIBUTO_UNSAFE.search(limpo):
                violacoes.append(Violacao(
                    "g", PLUGIN, f"{rel}: atributo `allow/expect/warn(unsafe_code)` fora de lib.rs"))
            continue
        if _ATRIBUTO_UNSAFE_INTERNO.search(limpo):
            violacoes.append(Violacao(
                "g", PLUGIN, "lib.rs: atributo interno `#![...]` com `unsafe_code` libera a crate "
                             "inteira; use `#[allow(unsafe_code)]` só no módulo exportar"))
        n = len(_ATRIBUTO_UNSAFE.findall(limpo))
        if n > 1:
            violacoes.append(Violacao(
                "g", PLUGIN, f"lib.rs: {n} atributos `unsafe_code`; só pode haver um, no módulo exportar"))
        elif n == 1 and not _ALLOW_NO_EXPORTAR.search(limpo):
            violacoes.append(Violacao(
                "g", PLUGIN, "lib.rs: o único allow(unsafe_code) tem de estar direto em `mod exportar {`"))
        if _PALAVRA_UNSAFE.search(limpo):
            violacoes.append(Violacao(
                "g", PLUGIN, "lib.rs: palavra `unsafe` escrita no código; só a expansão do "
                             "export_plugin! pode ter unsafe"))
    return violacoes


def _ler_fontes_plugin() -> dict[str, str]:
    """Textos dos ``.rs`` de ``crates/trsul_civil_plugin/src/`` (recursivo), com caminho relativo a ``src/``.

    Pasta ausente: dicionário vazio (a regra (g) não se aplica).
    """
    src = RAIZ_CIVIL / "crates" / PLUGIN / "src"
    if not src.is_dir():
        return {}
    return {arq.relative_to(src).as_posix(): arq.read_text(encoding="utf-8")
            for arq in sorted(src.rglob("*.rs"))}


# --------------------------------------------------------------------------
# Cargo.lock do civil igual ao da raiz (comando ``lock``; lógica pura sobre dicts TOML)
# --------------------------------------------------------------------------

def _linha_semver(versao: str) -> tuple[str, str]:
    """``major.minor`` de uma versão (ignora build e ``+metadados``): ``1.2.3+x`` -> ``("1", "2")``."""
    partes = versao.split("+")[0].split(".")
    return (partes[0], partes[1] if len(partes) > 1 else "")


def verificar_lock(raiz: dict, civil: dict) -> list[str]:
    """Pacotes externos comuns aos dois locks têm de ter o mesmo ``(version, source)``.

    ``raiz`` e ``civil``: ``Cargo.lock`` lidos com ``tomllib``. Só pacotes com ``source``
    contam; pacote que existe só no civil (ex.: ``roxmltree``) passa.
    """
    da_raiz: dict[str, set[tuple[str, str]]] = {}
    for pacote in raiz.get("package", []):
        if "source" in pacote:
            da_raiz.setdefault(pacote["name"], set()).add((pacote["version"], pacote["source"]))
    problemas: list[str] = []
    for pacote in civil.get("package", []):
        if "source" not in pacote or pacote["name"] not in da_raiz:
            continue
        nome, versao, fonte = pacote["name"], pacote["version"], pacote["source"]
        pares = da_raiz[nome]
        if (versao, fonte) in pares:
            continue
        versoes = sorted({v for v, _ in pares})
        candidatas = sorted({v for v, s in pares if s == fonte}) or versoes
        # preferência: a versão da raiz na mesma linha (major.minor) da versão do civil
        mesma_linha = [v for v in candidatas if _linha_semver(v) == _linha_semver(versao)]
        alvo = (mesma_linha or candidatas)[-1]
        problemas.append(
            f"Cargo.lock do civil: {nome} {versao} difere da raiz ({', '.join(versoes)}); "
            f"fixe com cargo update -p {nome}@{versao} --precise {alvo}")
    return problemas


def comando_lock() -> int:
    """Subcomando ``lock``: confere ``../Cargo.lock`` (raiz) contra ``Cargo.lock`` (civil)."""
    locks: list[dict] = []
    for caminho in (RAIZ_CIVIL.parent / "Cargo.lock", RAIZ_CIVIL / "Cargo.lock"):
        if not caminho.is_file():
            print(f"ERRO: {caminho} não existe", file=sys.stderr)
            return 1
        with open(caminho, "rb") as f:
            locks.append(tomllib.load(f))
    problemas = verificar_lock(locks[0], locks[1])
    if problemas:
        print(f"FALHA no lock: {len(problemas)} divergência(s)", file=sys.stderr)
        for p in problemas:
            print(f"  {p}", file=sys.stderr)
        return 1
    externos = sum(1 for p in locks[1].get("package", []) if "source" in p)
    print(f"lock: OK ({externos} pacote(s) externo(s) do civil conferido(s))")
    return 0


# --------------------------------------------------------------------------
# Literais de float (lógica pura sobre texto)
# --------------------------------------------------------------------------

def limpar_rust(texto: str) -> str:
    """Troca comentários, strings e caracteres por espaços, mantendo quebras de linha.

    O resultado tem o mesmo tamanho e as mesmas linhas de ``texto``, então os números
    de linha continuam valendo. Trata ``//``, ``/* */`` aninhado, ``"..."`` com escape,
    strings cruas (``r#"..."#``), literais de caractere e o apóstrofo de lifetime.
    """
    n = len(texto)
    saida = list(texto)

    def apagar(ini: int, fim: int) -> None:
        for k in range(ini, min(fim, n)):
            if saida[k] != "\n":
                saida[k] = " "

    i = 0
    while i < n:
        c = texto[i]
        if texto.startswith("//", i):
            fim = texto.find("\n", i)
            fim = n if fim < 0 else fim
            apagar(i, fim)
            i = fim
        elif texto.startswith("/*", i):
            nivel, j = 1, i + 2
            while j < n and nivel:
                if texto.startswith("/*", j):
                    nivel, j = nivel + 1, j + 2
                elif texto.startswith("*/", j):
                    nivel, j = nivel - 1, j + 2
                else:
                    j += 1
            apagar(i, j)
            i = j
        elif c in "rb" and (i == 0 or not (texto[i - 1].isalnum() or texto[i - 1] == "_")) \
                and (m := re.compile(r'b?r(#*)"').match(texto, i)):
            fecho = '"' + m.group(1)
            fim = texto.find(fecho, m.end())
            fim = n if fim < 0 else fim + len(fecho)
            apagar(i, fim)
            i = fim
        elif c == '"':
            j = i + 1
            while j < n and texto[j] != '"':
                j += 2 if texto[j] == "\\" else 1
            apagar(i, j + 1)
            i = j + 1
        elif c == "'":
            if i + 1 < n and texto[i + 1] == "\\":
                fim = texto.find("'", i + 3)
                fim = n if fim < 0 else fim + 1
                apagar(i, fim)
                i = fim
            elif i + 2 < n and texto[i + 2] == "'":
                apagar(i, i + 3)
                i += 3
            else:  # lifetime: o apóstrofo não abre literal
                i += 1
        else:
            i += 1
    return "".join(saida)


_ATRIBUTO_CFG_TEST = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")
_ATRIBUTO_INTERNO_CFG_TEST = re.compile(r"#\s*!\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")


def _pular_atributos(texto: str, pos: int) -> int:
    """Avança ``pos`` além de espaços e de atributos ``#[...]`` consecutivos."""
    n = len(texto)
    while True:
        while pos < n and texto[pos].isspace():
            pos += 1
        if texto.startswith("#[", pos):
            nivel = 0
            while pos < n:
                if texto[pos] == "[":
                    nivel += 1
                elif texto[pos] == "]":
                    nivel -= 1
                    if nivel == 0:
                        pos += 1
                        break
                pos += 1
        else:
            return pos


def remover_codigo_de_teste(limpo: str) -> str:
    """Apaga (com espaços) todo item marcado ``#[cfg(test)]`` em texto já limpo.

    Cobre ``mod``, ``fn``, ``impl`` etc.: do atributo até o ``}`` que fecha o bloco,
    ou até o ``;`` quando o item não tem corpo (``mod testes;``). ``#![cfg(test)]``
    interno apaga o arquivo inteiro.
    """
    if _ATRIBUTO_INTERNO_CFG_TEST.search(limpo):
        return re.sub(r"[^\n]", " ", limpo)
    saida = list(limpo)
    for m in _ATRIBUTO_CFG_TEST.finditer(limpo):
        pos = _pular_atributos(limpo, m.end())
        n = len(limpo)
        while pos < n and limpo[pos] not in "{;":
            pos += 1
        if pos < n and limpo[pos] == "{":
            nivel = 0
            while pos < n:
                if limpo[pos] == "{":
                    nivel += 1
                elif limpo[pos] == "}":
                    nivel -= 1
                    if nivel == 0:
                        break
                pos += 1
        fim = min(pos + 1, n)
        for k in range(m.start(), fim):
            if saida[k] != "\n":
                saida[k] = " "
    return "".join(saida)


# Zero em ponto flutuante: `0.0`, `0.`, `0.00`, `0.0_f64`, `0f64`, `0_f32`, `0.0e0`.
_ZERO_SEM_FIM = (r"(?:0[0_]*\.[0_]*(?:[eE][+-]?\d+)?(?:_?f(?:32|64))?"
                 r"|0[0_]*(?:_?f(?:32|64)))")
_ZERO = _ZERO_SEM_FIM + r"(?![\w.])"
_IGUALDADE_DIREITA = re.compile(r"(==|!=)\s*[-+]?\s*" + _ZERO)
_IGUALDADE_ESQUERDA = re.compile(r"(?<![\w.])" + _ZERO + r"\s*(==|!=)")
# Literal float com expoente negativo: `1e-6`, `2.5E-3`, `1.0e-9_f64`.
_EXPOENTE_NEGATIVO = re.compile(
    r"(?<![\w.])\d[\d_]*(?:\.[\d_]*)?[eE]-[\d_]*\d(?:_?f(?:32|64))?(?![\w.])")


def analisar_literais(texto: str) -> list[tuple[int, str]]:
    """Procura comparação exata com zero e tolerância solta num arquivo ``.rs``.

    Ignora comentários, strings e código ``#[cfg(test)]``. Devolve pares
    ``(linha, mensagem)`` com linha contada de 1. Não decide nada sobre nomes de
    arquivo (``tol.rs``, ``tests/``): isso é da função de varredura.
    """
    limpo = remover_codigo_de_teste(limpar_rust(texto))
    achados: dict[tuple[int, str], None] = {}
    for padrao in (_IGUALDADE_DIREITA, _IGUALDADE_ESQUERDA):
        for m in padrao.finditer(limpo):
            linha = limpo.count("\n", 0, m.start()) + 1
            achados[(linha, "comparação exata de float com zero (`== 0.0`/`!= 0.0`); "
                            "use `civil_base::tol::igual_*`")] = None
    for m in _EXPOENTE_NEGATIVO.finditer(limpo):
        linha = limpo.count("\n", 0, m.start()) + 1
        achados[(linha, f"tolerância solta `{m.group(0)}` (literal com expoente negativo); "
                        f"use uma constante de `civil_base::tol`")] = None
    return sorted(achados)


def arquivo_ignorado_em_literais(crate: str, rel: Path) -> bool:
    """``True`` para ``civil_base/src/tol.rs`` (único lugar das tolerâncias),
    ``civil_base/src/constantes.rs`` (constantes físicas padrão) e testes.

    ``rel`` é relativo a ``src/`` da crate. ``tol.rs`` e ``constantes.rs`` em outra
    crate ou em subpasta não são isentos.
    """
    if crate == "civil_base" and rel.parts in (("tol.rs",), ("constantes.rs",)):
        return True
    return rel.name == "tests.rs" or "tests" in rel.parts


# --------------------------------------------------------------------------
# Ligação com o disco e o cargo
# --------------------------------------------------------------------------

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/


def _metadados_reais() -> dict:
    """Roda ``cargo metadata --format-version 1 --locked`` e devolve o JSON."""
    comando = ["cargo", "metadata", "--format-version", "1", "--locked",
               "--all-features", "--manifest-path", str(RAIZ_CIVIL / "Cargo.toml")]
    try:
        r = subprocess.run(comando, capture_output=True, text=True, cwd=RAIZ_CIVIL, check=False)
    except FileNotFoundError:
        raise SystemExit("ERRO: `cargo` não encontrado no PATH")
    if r.returncode != 0:
        raise SystemExit(f"ERRO: `cargo metadata` falhou (código {r.returncode}):\n{r.stderr.strip()}")
    return json.loads(r.stdout)


def _ler_manifesto_disco(pacote: dict) -> dict:
    with open(pacote["manifest_path"], "rb") as f:
        return tomllib.load(f)


def _ler_lib_disco(pacote: dict) -> str | None:
    lib = Path(pacote["manifest_path"]).parent / "src" / "lib.rs"
    return lib.read_text(encoding="utf-8") if lib.is_file() else None


def comando_isolamento() -> int:
    """Subcomando ``isolamento``: aplica as regras ao workspace real."""
    meta = _metadados_reais()
    violacoes = verificar_isolamento(meta, _ler_manifesto_disco, _ler_lib_disco)
    violacoes += verificar_unsafe_plugin(_ler_fontes_plugin())
    nomes = [p["name"] for p in meta["packages"] if p["id"] in set(meta["workspace_members"])]
    if violacoes:
        print(f"FALHA no isolamento: {len(violacoes)} violação(ões)", file=sys.stderr)
        for v in violacoes:
            print(f"  {v}", file=sys.stderr)
        return 1
    print(f"isolamento: OK ({len(nomes)} membro(s): {', '.join(sorted(nomes))})")
    return 0


def comando_literais(raiz: Path = RAIZ_CIVIL) -> int:
    """Subcomando ``literais``: varre ``crates/<calculo>/src/**/*.rs`` sob ``raiz``."""
    if not (raiz / "crates" / "civil_base" / "src" / "lib.rs").is_file():
        print(f"ERRO: {raiz}/crates/civil_base/src/lib.rs não existe (raiz errada?)", file=sys.stderr)
        return 1
    total, falhas = 0, []
    for nome in _VARRIDAS:
        src = raiz / "crates" / nome / "src"
        for arq in sorted(src.rglob("*.rs")):
            rel = arq.relative_to(src)
            if arquivo_ignorado_em_literais(nome, rel):
                continue
            total += 1
            texto = arq.read_text(encoding="utf-8")
            for linha, msg in analisar_literais(texto):
                falhas.append(f"{arq.relative_to(raiz)}:{linha}: {msg}")
    if total == 0:
        print("ERRO: nenhum arquivo .rs conferido (0 arquivos)", file=sys.stderr)
        return 1
    if falhas:
        print(f"FALHA nos literais: {len(falhas)} ocorrência(s)", file=sys.stderr)
        for f in falhas:
            print(f"  {f}", file=sys.stderr)
        return 1
    print(f"literais: OK ({total} arquivo(s) conferido(s))")
    return 0


# --------------------------------------------------------------------------
# Autoteste (tudo em memória)
# --------------------------------------------------------------------------

def montar_metadados(pacotes: dict[str, dict]) -> tuple[dict, dict[str, dict], dict[str, str]]:
    """Monta metadados falsos no formato do ``cargo metadata``.

    ``pacotes``: ``nome -> {"membro": bool, "deps": [(nome, tipo)], "lints": bool,
    "forbid": bool|"comentario"|"string", "sem_lib": bool}`` com ``tipo`` em ``normal``/``build``/``dev``. Padrões: não
    membro, sem deps, com lints e com forbid. Devolve ``(meta, manifestos, libs)``
    com manifestos e libs indexados pelo ``id``.
    """
    def pid(nome: str) -> str:
        return f"{nome} 0.1.0 (path+file:///falso/{nome})"

    meta = {"packages": [], "workspace_members": [], "resolve": {"nodes": []}}
    manifestos, libs = {}, {}
    for nome, d in pacotes.items():
        meta["packages"].append({"id": pid(nome), "name": nome,
                                 "manifest_path": f"/falso/{nome}/Cargo.toml"})
        if d.get("membro"):
            meta["workspace_members"].append(pid(nome))
            manifestos[pid(nome)] = {"lints": {"workspace": True}} if d.get("lints", True) else {}
            forbid = d.get("forbid", True)
            texto = {True: "//! doc\n#![forbid(unsafe_code)]\n",
                     "comentario": "//! doc\n// #![forbid(unsafe_code)]\n/* #![forbid(unsafe_code)] */\n",
                     "string": '//! doc\nconst S: &str = "#![forbid(unsafe_code)]";\n'}.get(forbid, "//! doc\n")
            if not d.get("sem_lib"):
                libs[pid(nome)] = texto
        deps = []
        for alvo, tipo in d.get("deps", []):
            deps.append({"name": alvo, "pkg": pid(alvo),
                         "dep_kinds": [{"kind": None if tipo == "normal" else tipo, "target": None}]})
        meta["resolve"]["nodes"].append({"id": pid(nome), "deps": deps})
    return meta, manifestos, libs


def _verificar_falso(pacotes: dict[str, dict]) -> set[str]:
    """Roda ``verificar_isolamento`` sobre metadados falsos; devolve o conjunto de regras."""
    meta, manifestos, libs = montar_metadados(pacotes)
    return {v.regra for v in verificar_isolamento(
        meta, lambda p: manifestos[p["id"]], lambda p: libs.get(p["id"]))}


def _workspace_limpo() -> dict[str, dict]:
    """Workspace falso conforme: 5 crates (inclui a de aplicação), com roxmltree e ocs_plugin_api."""
    return {
        "civil_base": {"membro": True},
        "civil_superficie": {"membro": True, "deps": [("civil_base", "normal")]},
        "civil_landxml": {"membro": True, "deps": [
            ("civil_base", "normal"), ("civil_superficie", "normal"), ("roxmltree", "normal")]},
        APLICACAO: {"membro": True, "deps": [
            ("civil_base", "normal"), ("civil_superficie", "normal"),
            ("civil_landxml", "normal")]},
        PLUGIN: {"membro": True, "deps": [
            ("civil_base", "normal"), ("civil_superficie", "normal"),
            ("civil_landxml", "normal"), ("ocs_plugin_api", "normal")]},
        "roxmltree": {"deps": [("memchr", "normal")]},
        "memchr": {},
        "ocs_plugin_api": {},
        "iced": {}, "ocs_model": {}, "serde": {}, "proptest": {}, "obscura": {}, "civil_extra": {},
    }


def _casos_isolamento() -> list[tuple[str, Callable[[dict], None], set[str]]]:
    """Casos do autoteste de isolamento: (descrição, alteração do cenário, regras esperadas)."""
    def dep(crate: str, alvo: str, tipo: str = "normal"):
        return lambda w: w[crate].setdefault("deps", []).append((alvo, tipo))

    def mudar(crate: str, **campos):
        return lambda w: w[crate].update(campos)

    def classe_extra(w):
        w["civil_extra"].update({"membro": True, "deps": [("civil_base", "normal")]})

    def iced_transitivo(w):
        w["civil_base"].setdefault("deps", []).append(("serde", "normal"))
        w["serde"].setdefault("deps", []).append(("iced", "normal"))

    def plugin_via_api_iced(w):
        w["ocs_plugin_api"].setdefault("deps", []).append(("iced", "normal"))

    def plugin_via_serde_iced(w):
        w[PLUGIN]["deps"].append(("serde", "normal"))
        w["serde"].setdefault("deps", []).append(("iced", "normal"))

    return [
        ("caso limpo (workspace conforme) passa", lambda w: None, set()),
        ("civil_base depende de `iced`", dep("civil_base", "iced"), {"b", "c"}),
        ("civil_superficie depende de `ocs_model`", dep("civil_superficie", "ocs_model"), {"b", "c"}),
        ("membro sem `[lints] workspace = true`", mudar("civil_superficie", lints=False), {"d"}),
        ("crate externa fora da lista branca (`serde` em civil_landxml)",
         dep("civil_landxml", "serde"), {"b"}),
        ("dependência interna fora do grafo (civil_base -> civil_superficie)",
         dep("civil_base", "civil_superficie"), {"a"}),
        ("membro não classificado", classe_extra, {"f"}),
        ("falta `#![forbid(unsafe_code)]` em crate de cálculo", mudar("civil_base", forbid=False), {"e"}),
        ("`iced` transitivo (civil_base -> serde -> iced)", iced_transitivo, {"b", "c"}),
        ("dev-dependency externa fora da lista branca", dep("civil_base", "proptest", "dev"), {"dev"}),
        ("plugin -> ocs_plugin_api -> iced não gera violação", plugin_via_api_iced, set()),
        ("plugin com `ocs_model` direto falha em `c`", dep(PLUGIN, "ocs_model"), {"c"}),
        ("plugin sem `forbid(unsafe_code)` passa", mudar(PLUGIN, forbid=False), set()),
        ("`lib.rs` ausente em crate de cálculo gera `e`", mudar("civil_base", sem_lib=True), {"e"}),
        ("`forbid` só em comentário gera `e`", mudar("civil_base", forbid="comentario"), {"e"}),
        ("`forbid` só em string gera `e`", mudar("civil_base", forbid="string"), {"e"}),
        ("plugin -> serde -> iced falha em `c`", plugin_via_serde_iced, {"c"}),
        ("plugin depende direto de `iced`", dep(PLUGIN, "iced"), {"c"}),
        ("build-dependency externa conta no fecho", dep("civil_base", "serde", "build"), {"b"}),
        ("`memchr` direto em civil_base reprova em `b`", dep("civil_base", "memchr"), {"b"}),
        ("civil_cli depende de crate de cálculo e de `roxmltree` transitivo: passa",
         dep(APLICACAO, "civil_landxml"), set()),
        ("civil_cli depende de `ocs_model`", dep(APLICACAO, "ocs_model"), {"b", "c"}),
        ("civil_cli depende de `iced`", dep(APLICACAO, "iced"), {"b", "c"}),
        ("civil_cli depende de externa fora da lista (`serde`)", dep(APLICACAO, "serde"), {"b"}),
        ("civil_cli depende de `roxmltree` direto: passa (está na lista)",
         dep(APLICACAO, "roxmltree"), set()),
        ("civil_cli depende do plugin (e, por ele, de `ocs_plugin_api`)",
         dep(APLICACAO, PLUGIN), {"a", "b", "c"}),
        ("o plugin depende de civil_cli: passa", dep(PLUGIN, APLICACAO), set()),
        ("crate de cálculo depende de civil_cli (civil_landxml -> civil_cli)",
         dep("civil_landxml", APLICACAO), {"a"}),
        ("civil_cli sem `forbid(unsafe_code)`", mudar(APLICACAO, forbid=False), {"e"}),
        ("civil_cli sem `[lints] workspace = true`", mudar(APLICACAO, lints=False), {"d"}),
        ("civil_cli com dev-dependency externa", dep(APLICACAO, "proptest", "dev"), {"dev"}),
    ]


def _teste_literais() -> list[tuple[str, bool]]:
    """Casos do detector de literais. Cada item: (descrição, passou)."""
    def acha(trecho: str) -> list[int]:
        return [linha for linha, _ in analisar_literais(trecho)]

    resultados: list[tuple[str, bool]] = []

    def exige(desc: str, condicao: bool) -> None:
        resultados.append((desc, bool(condicao)))

    for trecho in ["if x == 0.0 {}", "if x != 0.0 {}", "if x==0.0 {}", "if x ==  0. {}",
                   "if x == 0.0_f64 {}", "if x == 0f64 {}", "if x == 0.00 {}",
                   "if 0.0 == x {}", "if x == -0.0 {}"]:
        exige(f"literais: detecta `{trecho}`", acha(trecho) == [1])
    for trecho in ["let t = 1e-6;", "let t = 2.5E-3;", "let t = 1.0e-9_f64;", "let t = 1_0e-3;"]:
        exige(f"literais: detecta tolerância solta `{trecho}`", acha(trecho) == [1])

    for trecho in ["if x <= 0.0 {}", "if x >= 0.0 {}", "if x == 0 {}", "if x == 0.5 {}",
                   "if x == 10.0 {}", "if x == 0.0001 {}", "let a = 1e6;", "let a = 1e+6;",
                   "let a = 0x1e-3;", "let n = v.len() == 0;", "let m = 0.max(1);",
                   "if x.abs() < tol::COMPRIMENTO {}"]:
        exige(f"literais: aceita `{trecho}`", acha(trecho) == [])

    exige("literais: ignora comentário de linha", acha("// x == 0.0 e 1e-6\nlet a = 1;") == [])
    exige("literais: ignora comentário de bloco aninhado", acha("/* a /* 1e-6 */ x == 0.0 */") == [])
    exige("literais: ignora string", acha('let s = "x == 0.0 e 1e-6";') == [])
    exige("literais: ignora string crua", acha('let s = r#"x == 0.0 "q" 1e-6"#;') == [])
    exige("literais: ignora caractere e lifetime", acha("fn f<'a>(x: &'a f64) { let c = '0'; }") == [])
    exige("literais: string com aspas escapadas não vaza",
          acha('let s = "a\\" == 0.0"; let t = 1e-6;') == [1])

    bloco_teste = ("fn real() {}\n#[cfg(test)]\nmod testes {\n    fn t() { assert!(x == 0.0); let e = 1e-6; }\n"
                   "    mod interno { fn u() { if y != 0.0 {} } }\n}\nfn depois() { if z == 0.0 {} }\n")
    exige("literais: ignora `#[cfg(test)] mod` (inclusive aninhado) e acusa o que vem depois, com a linha certa",
          acha(bloco_teste) == [7])
    exige("literais: `#[cfg(test)]` com outro atributo no meio",
          acha("#[cfg(test)]\n#[allow(dead_code)]\nmod t { fn a() { x == 0.0; } }\n") == [])
    exige("literais: `#[cfg(test)] mod testes;` sem corpo não apaga o resto",
          acha("#[cfg(test)]\nmod testes;\nfn f() { x == 0.0; }\n") == [3])
    exige("literais: `#![cfg(test)]` interno ignora o arquivo", acha("#![cfg(test)]\nfn f() { x == 0.0; }\n") == [])
    exige("literais: chaves em string dentro de teste não confundem o bloco",
          acha('#[cfg(test)]\nmod t { fn a() { let s = "}"; x == 0.0; } }\nfn b() { y == 0.0; }\n') == [3])
    exige("literais: dois achados em linhas distintas",
          acha("fn a() {\n  if x == 0.0 {}\n  let t = 1e-9;\n}\n") == [2, 3])

    ig = arquivo_ignorado_em_literais
    exige("literais: `civil_base/src/tol.rs` é isento", ig("civil_base", Path("tol.rs")))
    exige("literais: `tol.rs` em subpasta de civil_base NÃO é isento", not ig("civil_base", Path("x/tol.rs")))
    exige("literais: `tol.rs` em outra crate NÃO é isento", not ig("civil_volume", Path("tol.rs")))
    exige("literais: `civil_base/src/constantes.rs` é isento", ig("civil_base", Path("constantes.rs")))
    exige("literais: `constantes.rs` em subpasta de civil_base NÃO é isento",
          not ig("civil_base", Path("x/constantes.rs")))
    exige("literais: `constantes.rs` em outra crate NÃO é isento",
          not ig("civil_hidraulica", Path("constantes.rs")))
    exige("literais: pasta `tests/` é ignorada", ig("civil_volume", Path("tests/limites.rs")))
    exige("literais: `tests.rs` é ignorado", ig("civil_volume", Path("tests.rs")))
    exige("literais: `lib.rs` não é ignorado", not ig("civil_base", Path("lib.rs")))
    exige("literais: `main.rs` do civil_cli não é ignorado", not ig("civil_cli", Path("main.rs")))
    exige("literais: `tol.rs` no civil_cli NÃO é isento", not ig("civil_cli", Path("tol.rs")))
    exige("literais: `estaca.rs` não é ignorado", not ig("civil_base", Path("estaca.rs")))

    # Varredura em disco (diretório temporário fora do repositório).
    def arvore(arquivos: dict[str, str]) -> int:
        with tempfile.TemporaryDirectory() as tmp:
            raiz = Path(tmp)
            for rel, conteudo in arquivos.items():
                alvo = raiz / rel
                alvo.parent.mkdir(parents=True, exist_ok=True)
                alvo.write_text(conteudo, encoding="utf-8")
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                return comando_literais(raiz)

    lib = "crates/civil_base/src/lib.rs"
    exige("literais em disco: árvore limpa passa", arvore({lib: "fn f(x: f64) -> bool { x < 1.0 }\n"}) == 0)
    exige("literais em disco: `x == 0.0` num .rs falha",
          arvore({lib: "fn f() {}\n", "crates/civil_volume/src/a.rs": "fn g(x: f64) { if x == 0.0 {} }\n"}) == 1)
    exige("literais em disco: `tol.rs` fora de civil_base falha",
          arvore({lib: "fn f() {}\n", "crates/civil_volume/src/tol.rs": "const T: f64 = 1e-6;\n"}) == 1)
    exige("literais em disco: `civil_base/src/tol.rs` é isento",
          arvore({lib: "fn f() {}\n", "crates/civil_base/src/tol.rs": "const T: f64 = 1e-6;\n"}) == 0)
    exige("literais em disco: `constantes.rs` fora de civil_base falha",
          arvore({lib: "fn f() {}\n", "crates/civil_hidraulica/src/constantes.rs": "const T: f64 = 1e-6;\n"}) == 1)
    exige("literais em disco: `civil_base/src/constantes.rs` é isento",
          arvore({lib: "fn f() {}\n", "crates/civil_base/src/constantes.rs": "const T: f64 = 1e-6;\n"}) == 0)
    exige("literais em disco: `x == 0.0` no civil_cli falha",
          arvore({lib: "fn f() {}\n", "crates/civil_cli/src/main.rs": "fn g(x: f64) { if x == 0.0 {} }\n"}) == 1)
    exige("literais em disco: tolerância solta no civil_cli falha",
          arvore({lib: "fn f() {}\n", "crates/civil_cli/src/lib.rs": "const T: f64 = 1e-6;\n"}) == 1)
    exige("literais em disco: o civil_cli em `tests/` é ignorado",
          arvore({lib: "fn f() {}\n", "crates/civil_cli/src/tests/a.rs": "const T: f64 = 1e-6;\n"}) == 0)
    exige("literais em disco: árvore vazia dá erro", arvore({}) == 1)
    return resultados


def _teste_unsafe_plugin() -> list[tuple[str, bool]]:
    """Casos da regra (g) com dados em memória. Cada item: (descrição, passou)."""
    resultados: list[tuple[str, bool]] = []

    def exige(desc: str, condicao: bool) -> None:
        resultados.append((desc, bool(condicao)))

    def regras(arquivos: dict[str, str]) -> set[str]:
        return {v.regra for v in verificar_unsafe_plugin(arquivos)}

    lib_certo = ("//! doc\n#[allow(unsafe_code)]\nmod exportar {\n"
                 "    ocs_plugin_api::export_plugin!(super::TrsulCivil);\n}\n")
    exige("unsafe (g): passa com o lib.rs correto (allow no módulo exportar)",
          verificar_unsafe_plugin({"lib.rs": lib_certo, "comandos.rs": "fn f() {}\n"}) == [])
    exige("unsafe (g): falha com `unsafe {}` em comandos.rs",
          regras({"lib.rs": lib_certo, "comandos.rs": "fn f() { unsafe {} }\n"}) == {"g"})
    exige("unsafe (g): falha com `#![allow(unsafe_code)]` no lib.rs",
          regras({"lib.rs": "#![allow(unsafe_code)]\n" + lib_certo}) == {"g"})
    exige("unsafe (g): falha com dois `allow(unsafe_code)`",
          regras({"lib.rs": lib_certo + "#[allow(unsafe_code)]\nmod outro {}\n"}) == {"g"})
    exige("unsafe (g): falha com `unsafe` escrito no lib.rs (fora da expansão)",
          regras({"lib.rs": lib_certo + "fn f() { unsafe { } }\n"}) == {"g"})
    exige("unsafe (g): `unsafe` em comentário não conta",
          verificar_unsafe_plugin({"lib.rs": lib_certo,
                                   "comandos.rs": "// unsafe nunca usado\nfn f() {}\n"}) == [])
    exige("unsafe (g): `unsafe_code` (nome do lint) não conta como palavra unsafe",
          verificar_unsafe_plugin({"lib.rs": lib_certo,
                                   "faixa.rs": "const X: &str = \"unsafe_code\";\n"}) == [])
    exige("unsafe (g): passa com allow(unsafe_code) junto de outros lints no módulo exportar",
          verificar_unsafe_plugin({"lib.rs": "#[allow(unsafe_code, clippy::print_stderr, missing_docs)]\n"
                                             "mod exportar {\n"
                                             "    ocs_plugin_api::export_plugin!(super::TrsulCivil);\n}\n",
                                   "comandos.rs": "fn f() {}\n"}) == [])
    exige("unsafe (g): falha com `allow( unsafe_code )` com espaços em comandos.rs",
          regras({"lib.rs": lib_certo, "comandos.rs": "#[allow( unsafe_code )]\nfn f() {}\n"}) == {"g"})
    exige("unsafe (g): falha com `unsafe` em submódulo sondas/sub.rs",
          regras({"lib.rs": lib_certo, "sondas/sub.rs": "fn f() { unsafe {} }\n"}) == {"g"})
    exige("unsafe (g): falha com o único allow fora do módulo exportar",
          regras({"lib.rs": "#[allow(unsafe_code)]\nfn outro() {}\nmod exportar {\n"
                            "    ocs_plugin_api::export_plugin!(super::TrsulCivil);\n}\n"}) == {"g"})
    exige("unsafe (g): falha com `#![cfg_attr(all(), allow(unsafe_code))]` no lib.rs",
          regras({"lib.rs": "#![cfg_attr(all(), allow(unsafe_code))]\nmod exportar {\n"
                            "    ocs_plugin_api::export_plugin!(super::TrsulCivil);\n}\n"}) == {"g"})
    exige("unsafe (g): falha com `#[expect(unsafe_code)]` em comandos.rs",
          regras({"lib.rs": lib_certo, "comandos.rs": "#[expect(unsafe_code)]\nfn f() {}\n"}) == {"g"})
    exige("unsafe (g): falha com `include!` de fora de src/ no lib.rs",
          regras({"lib.rs": lib_certo + "include!(\"../../fora.rs\");\n"}) == {"g"})
    exige("unsafe (g): falha com `#[path]` de fora de src/ no lib.rs",
          regras({"lib.rs": lib_certo + "#[path = \"../../fora.rs\"]\nmod fora;\n"}) == {"g"})
    return resultados


def _teste_lock() -> list[tuple[str, bool]]:
    """Casos do comando ``lock`` com dados em memória. Cada item: (descrição, passou)."""
    resultados: list[tuple[str, bool]] = []

    def exige(desc: str, condicao: bool) -> None:
        resultados.append((desc, bool(condicao)))

    reg = "registry+https://github.com/rust-lang/crates.io-index"
    git_a = "git+https://github.com/HakanSeven12/opencaddocument.git?rev=a#a"
    git_b = "git+https://github.com/outro/acadrust.git?rev=b#b"

    def pacote(nome: str, versao: str, fonte: str | None = None) -> dict:
        p: dict = {"name": nome, "version": versao}
        if fonte is not None:
            p["source"] = fonte
        return p

    raiz = {"package": [pacote("serde", "1.0.200", reg), pacote("acadrust", "0.9.1", git_a)]}
    igual = {"package": [pacote("civil_base", "0.1.0"), pacote("serde", "1.0.200", reg),
                         pacote("acadrust", "0.9.1", git_a)]}
    exige("lock: passa com locks iguais", verificar_lock(raiz, igual) == [])
    outra_fonte = {"package": [pacote("acadrust", "0.9.1", git_b)]}
    exige("lock: falha com `acadrust` em outra source", len(verificar_lock(raiz, outra_fonte)) == 1)
    outra_versao = {"package": [pacote("serde", "1.0.100", reg)]}
    exige("lock: falha com `serde` em outra versão", len(verificar_lock(raiz, outra_versao)) == 1)
    so_civil = {"package": [pacote("roxmltree", "0.21.2", reg)]}
    exige("lock: passa com pacote que só existe no civil (roxmltree)",
          verificar_lock(raiz, so_civil) == [])
    return resultados


def comando_autoteste() -> int:
    """Subcomando ``autoteste``: exige que cada violação injetada seja pega."""
    resultados: list[tuple[str, bool, str]] = []

    for desc, alterar, esperado in _casos_isolamento():
        cenario = _workspace_limpo()
        alterar(cenario)
        obtido = _verificar_falso(cenario)
        resultados.append((f"isolamento: {desc}", obtido == esperado,
                           f"esperado {sorted(esperado) or 'nenhuma violação'}, obtido {sorted(obtido) or 'nenhuma violação'}"))

    # Mensagem em português cita o culpado (conferência além do código da regra).
    cenario = _workspace_limpo()
    cenario["civil_base"].setdefault("deps", []).append(("iced", "normal"))
    meta, man, libs = montar_metadados(cenario)
    textos = [str(v) for v in verificar_isolamento(meta, lambda p: man[p["id"]], lambda p: libs.get(p["id"]))]
    resultados.append(("isolamento: mensagem cita a crate e o culpado",
                       any("civil_base" in t and "`iced`" in t and "lista negra" in t for t in textos),
                       "; ".join(textos)))

    for desc, ok in _teste_literais():
        resultados.append((desc, ok, ""))

    for desc, ok in _teste_unsafe_plugin() + _teste_lock():
        resultados.append((desc, ok, ""))

    falhas = [r for r in resultados if not r[1]]
    for desc, ok, detalhe in resultados:
        print(f"  [{'ok' if ok else 'FALHOU'}] {desc}" + ("" if ok or not detalhe else f"  ({detalhe})"))
    if falhas:
        print(f"autoteste: FALHA ({len(falhas)} de {len(resultados)} caso(s))", file=sys.stderr)
        return 1
    print(f"autoteste: OK ({len(resultados)} caso(s))")
    return 0


# --------------------------------------------------------------------------

SUBCOMANDOS = {
    "isolamento": comando_isolamento,
    "literais": lambda: comando_literais(),
    "lock": comando_lock,
    "autoteste": comando_autoteste,
}


def main(argv: list[str]) -> int:
    """Ponto de entrada: ``regras.py <isolamento|literais|lock|autoteste>``."""
    if len(argv) != 2 or argv[1] not in SUBCOMANDOS:
        print(f"uso: regras.py <{'|'.join(SUBCOMANDOS)}>", file=sys.stderr)
        return 2
    return SUBCOMANDOS[argv[1]]()


if __name__ == "__main__":
    sys.exit(main(sys.argv))

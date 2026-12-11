#!/usr/bin/env python3
"""Monta a árvore de arquivos do TRSul CAD para o instalador WiX.

Uso::

    python3 -I civil/empacotamento/montar_pasta.py \\
        --exe target/release/OpenCADStudio.exe \\
        --plugin-dll civil/target/release/trsul_civil_plugin.dll \\
        --saida civil/empacotamento/stage

Só biblioteca padrão. Mensagens de erro em português.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True

import argparse
import re
import shutil
from pathlib import Path

RAIZ_CIVIL = Path(__file__).resolve().parent.parent  # civil/
PADRAO_PLUGIN_TOML = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "plugin.toml"
PADRAO_PGP = RAIZ_CIVIL / "crates" / "trsul_civil_plugin" / "trsul.pgp"
PADRAO_GUIA = RAIZ_CIVIL / "docs" / "guia-rapido.md"
PADRAO_SINTETICO_XML = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.xml"
PADRAO_SINTETICO_TXT = RAIZ_CIVIL / "crates" / "civil_cli" / "tests" / "dados" / "sintetico.txt"


class ErroEmpacotamento(Exception):
    """Falha na montagem da pasta de empacotamento, com mensagem em português."""


def _converter_markdown_para_txt(texto_md: str) -> str:
    """Converte ``guia-rapido.md`` para texto simples legível no Bloco de Notas."""
    linhas_saida: list[str] = []
    for linha in texto_md.splitlines():
        limpa = linha.replace("<br>", "; ")
        limpa = re.sub(r"\*\*(.+?)\*\*", r"\1", limpa)
        limpa = limpa.replace("`", "")
        if limpa.startswith("# "):
            titulo = limpa[2:].strip()
            linhas_saida.append(titulo)
            linhas_saida.append("=" * len(titulo))
            continue
        if limpa.startswith("## "):
            subtitulo = limpa[3:].strip()
            linhas_saida.append("")
            linhas_saida.append(subtitulo)
            linhas_saida.append("-" * len(subtitulo))
            continue
        if limpa.startswith("### "):
            linhas_saida.append("")
            linhas_saida.append(limpa[4:].strip())
            continue
        if limpa.startswith("> "):
            linhas_saida.append("Nota: " + limpa[2:].strip())
            continue
        linhas_saida.append(limpa)
    return "\r\n".join(linhas_saida) + "\r\n"


def _exigir_arquivo(caminho: Path, descricao: str) -> Path:
    if not caminho.is_file():
        raise ErroEmpacotamento(
            f"arquivo obrigatório não encontrado ({descricao}): {caminho}"
        )
    return caminho


def montar(
    exe: Path,
    plugin_dll: Path,
    saida: Path,
    plugin_toml: Path = PADRAO_PLUGIN_TOML,
    pgp: Path = PADRAO_PGP,
    guia_md: Path = PADRAO_GUIA,
    sintetico_xml: Path = PADRAO_SINTETICO_XML,
    sintetico_txt: Path = PADRAO_SINTETICO_TXT,
) -> Path:
    """Monta a árvore completa em ``saida`` e devolve o caminho de ``saida``."""
    _exigir_arquivo(exe, "OpenCADStudio.exe")
    _exigir_arquivo(plugin_dll, "trsul_civil_plugin.dll")
    _exigir_arquivo(plugin_toml, "plugin.toml")
    _exigir_arquivo(pgp, "trsul.pgp")
    _exigir_arquivo(guia_md, "guia-rapido.md")
    _exigir_arquivo(sintetico_xml, "sintetico.xml")
    _exigir_arquivo(sintetico_txt, "sintetico.txt")

    pasta_plugin = saida / "plugins" / "br.trsul.civil"
    pasta_exemplo = saida / "exemplo"
    pasta_plugin.mkdir(parents=True, exist_ok=True)
    pasta_exemplo.mkdir(parents=True, exist_ok=True)

    shutil.copyfile(exe, saida / "OpenCADStudio.exe")
    shutil.copyfile(plugin_toml, pasta_plugin / "plugin.toml")
    shutil.copyfile(plugin_dll, pasta_plugin / "trsul_civil_plugin.dll")
    shutil.copyfile(pgp, saida / "trsul.pgp")

    texto_txt = _converter_markdown_para_txt(guia_md.read_text(encoding="utf-8"))
    (saida / "guia-rapido.txt").write_bytes(texto_txt.encode("utf-8"))

    shutil.copyfile(sintetico_xml, pasta_exemplo / "sintetico.xml")
    shutil.copyfile(sintetico_txt, pasta_exemplo / "sintetico.txt")
    return saida


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description="Monta a árvore de arquivos do TRSul CAD para o instalador WiX."
    )
    parser.add_argument("--exe", help="caminho do executável OpenCADStudio.exe")
    parser.add_argument("--plugin-dll", help="caminho da biblioteca trsul_civil_plugin.dll")
    parser.add_argument("--saida", help="pasta de saída onde a árvore será montada")
    parser.add_argument("--plugin-toml", default=str(PADRAO_PLUGIN_TOML), help=argparse.SUPPRESS)
    parser.add_argument("--pgp", default=str(PADRAO_PGP), help=argparse.SUPPRESS)
    parser.add_argument("--guia", default=str(PADRAO_GUIA), help=argparse.SUPPRESS)
    parser.add_argument("--sintetico-xml", default=str(PADRAO_SINTETICO_XML), help=argparse.SUPPRESS)
    parser.add_argument("--sintetico-txt", default=str(PADRAO_SINTETICO_TXT), help=argparse.SUPPRESS)

    args = parser.parse_args(argv[1:])

    obrigatorios = [
        (args.exe, "--exe", "OpenCADStudio.exe"),
        (args.plugin_dll, "--plugin-dll", "trsul_civil_plugin.dll"),
        (args.saida, "--saida", "pasta de saída"),
    ]
    for valor, flag, nome in obrigatorios:
        if not valor:
            print(
                f"ERRO: parâmetro obrigatório {flag} ausente (arquivo esperado: {nome})",
                file=sys.stderr,
            )
            return 1

    try:
        destino = montar(
            exe=Path(args.exe),
            plugin_dll=Path(args.plugin_dll),
            saida=Path(args.saida),
            plugin_toml=Path(args.plugin_toml),
            pgp=Path(args.pgp),
            guia_md=Path(args.guia),
            sintetico_xml=Path(args.sintetico_xml),
            sintetico_txt=Path(args.sintetico_txt),
        )
    except ErroEmpacotamento as erro:
        print(f"ERRO: {erro}", file=sys.stderr)
        return 1

    print(f"empacotamento: árvore montada em {destino}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

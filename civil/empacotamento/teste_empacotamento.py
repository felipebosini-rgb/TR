#!/usr/bin/env python3
"""Testes do empacotamento Windows (WiX) do TRSul CAD (Parte 1B).

Execução (a partir de ``civil/``)::

    python3 -I empacotamento/teste_empacotamento.py

Cobre todos os casos da tabela da Parte 1B sem depender do Windows nem do WiX.
Só biblioteca padrão.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True

import re
import subprocess
import tempfile
import tomllib
import uuid
import xml.etree.ElementTree as ET
from pathlib import Path

PASTA_EMPACOTAMENTO = Path(__file__).resolve().parent
RAIZ_CIVIL = PASTA_EMPACOTAMENTO.parent
RAIZ_REPO = RAIZ_CIVIL.parent
SCRIPT_MONTAR = PASTA_EMPACOTAMENTO / "montar_pasta.py"
PASTA_WIX = PASTA_EMPACOTAMENTO / "windows"
BASE_MAIN_WXS = RAIZ_REPO / "packaging" / "windows" / "main.wxs"

NS_WIX = "{http://schemas.microsoft.com/wix/2006/wi}"


def _extrair_guids_wix(caminho: Path) -> tuple[str, list[str]]:
    """Devolve ``(upgrade_code, lista_de_component_guids)`` de um ``main.wxs``."""
    arvore = ET.parse(caminho)
    raiz = arvore.getroot()
    produto = raiz.find(f"{NS_WIX}Product")
    assert produto is not None, f"<Product> não encontrado em {caminho}"
    upgrade_code = produto.attrib.get("UpgradeCode", "")
    guids = [
        comp.attrib["Guid"]
        for comp in raiz.iter(f"{NS_WIX}Component")
        if "Guid" in comp.attrib
    ]
    return upgrade_code, guids


def teste_arvore_montada() -> None:
    """Caso 1: árvore montada com exe e dll falsos contém todos os arquivos."""
    with tempfile.TemporaryDirectory(prefix="trs_emp_") as tmp:
        tmp_path = Path(tmp)
        exe_falso = tmp_path / "OpenCADStudio.exe"
        dll_falsa = tmp_path / "trsul_civil_plugin.dll"
        exe_falso.write_bytes(b"")
        dll_falsa.write_bytes(b"")
        saida = tmp_path / "stage"

        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                str(SCRIPT_MONTAR),
                "--exe",
                str(exe_falso),
                "--plugin-dll",
                str(dll_falsa),
                "--saida",
                str(saida),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        assert proc.returncode == 0, f"montar_pasta.py falhou ({proc.returncode}): {proc.stderr}"

        esperados = [
            saida / "OpenCADStudio.exe",
            saida / "plugins" / "br.trsul.civil" / "plugin.toml",
            saida / "plugins" / "br.trsul.civil" / "trsul_civil_plugin.dll",
            saida / "trsul.pgp",
            saida / "guia-rapido.txt",
            saida / "exemplo" / "sintetico.xml",
            saida / "exemplo" / "sintetico.txt",
        ]
        for arq in esperados:
            assert arq.is_file(), f"arquivo ausente na árvore montada: {arq}"


def teste_falta_arquivo() -> None:
    """Caso 2: falta --plugin-dll ou arquivo inexistente -> código != 0 e mensagem citando o arquivo."""
    with tempfile.TemporaryDirectory(prefix="trs_emp_falta_") as tmp:
        tmp_path = Path(tmp)
        exe_falso = tmp_path / "OpenCADStudio.exe"
        exe_falso.write_bytes(b"")
        saida = tmp_path / "stage"

        proc_sem_flag = subprocess.run(
            [
                sys.executable,
                "-I",
                str(SCRIPT_MONTAR),
                "--exe",
                str(exe_falso),
                "--saida",
                str(saida),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        assert proc_sem_flag.returncode != 0, "esperava código != 0 sem --plugin-dll"
        assert "trsul_civil_plugin.dll" in proc_sem_flag.stderr, (
            f"mensagem não citou trsul_civil_plugin.dll: {proc_sem_flag.stderr}"
        )

        dll_inexistente = tmp_path / "nao_existe.dll"
        proc_inexistente = subprocess.run(
            [
                sys.executable,
                "-I",
                str(SCRIPT_MONTAR),
                "--exe",
                str(exe_falso),
                "--plugin-dll",
                str(dll_inexistente),
                "--saida",
                str(saida),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        assert proc_inexistente.returncode != 0, "esperava código != 0 com DLL inexistente"
        assert "trsul_civil_plugin.dll" in proc_inexistente.stderr, (
            f"mensagem não citou trsul_civil_plugin.dll: {proc_inexistente.stderr}"
        )


def teste_xml_wix_bem_formados() -> None:
    """Caso 3: main.wxs, ui.wxs e strings.pt-BR.wxl são XML válidos."""
    arquivos = [
        PASTA_WIX / "main.wxs",
        PASTA_WIX / "ui.wxs",
        PASTA_WIX / "strings.pt-BR.wxl",
    ]
    for arq in arquivos:
        assert arq.is_file(), f"arquivo WiX não encontrado: {arq}"
        ET.parse(arq)


def teste_guids_sem_colisao() -> None:
    """Caso 4: UpgradeCode e Guids do main.wxs novo não colidem com os da base."""
    assert BASE_MAIN_WXS.is_file(), f"main.wxs da base não encontrado: {BASE_MAIN_WXS}"
    up_novo, guids_novo = _extrair_guids_wix(PASTA_WIX / "main.wxs")
    up_base, guids_base = _extrair_guids_wix(BASE_MAIN_WXS)

    todos_novos = [up_novo, *guids_novo]
    for g in todos_novos:
        uuid.UUID(g)  # valida formato UUID
    assert len(todos_novos) == len(set(todos_novos)), "há GUIDs duplicados no main.wxs do TRSul CAD"

    todos_base = {up_base.lower(), *(g.lower() for g in guids_base)}
    colisoes = {g.lower() for g in todos_novos} & todos_base
    assert not colisoes, f"colisão de GUIDs com packaging/windows/main.wxs: {sorted(colisoes)}"


def teste_plugin_toml_embarcado() -> None:
    """Caso 5: plugin.toml embarcado tem id='br.trsul.civil' e api_version=46."""
    with tempfile.TemporaryDirectory(prefix="trs_emp_toml_") as tmp:
        tmp_path = Path(tmp)
        exe_falso = tmp_path / "OpenCADStudio.exe"
        dll_falsa = tmp_path / "trsul_civil_plugin.dll"
        exe_falso.write_bytes(b"")
        dll_falsa.write_bytes(b"")
        saida = tmp_path / "stage"

        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                str(SCRIPT_MONTAR),
                "--exe",
                str(exe_falso),
                "--plugin-dll",
                str(dll_falsa),
                "--saida",
                str(saida),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        assert proc.returncode == 0, proc.stderr

        with open(saida / "plugins" / "br.trsul.civil" / "plugin.toml", "rb") as f:
            meta = tomllib.load(f)
        assert meta["plugin"]["id"] == "br.trsul.civil", meta
        assert meta["opencad"]["api_version"] == 46, meta


def teste_bootstrapper_visual() -> None:
    """Caso 6: bootstrapper visual TRSul Engenharia / AXIORDOS íntegro e 100% offline."""
    pasta = PASTA_WIX / "bootstrapper"
    esperados = [
        pasta / "TRSulSetup.csproj",
        pasta / "app.manifest",
        pasta / "Program.cs",
        pasta / "InstallerForm.cs",
        pasta / "ui" / "installer.html",
    ]
    for arq in esperados:
        assert arq.is_file(), f"arquivo ausente no bootstrapper: {arq}"

    ET.parse(pasta / "TRSulSetup.csproj")
    manifesto = (pasta / "app.manifest").read_text(encoding="utf-8")
    assert "requireAdministrator" in manifesto, "app.manifest sem requireAdministrator"

    html = (pasta / "ui" / "installer.html").read_text(encoding="utf-8")
    assert "{{DAM_B64}}" not in html, "placeholder {{DAM_B64}} não substituído em installer.html"
    assert "https://" not in html and "http://" not in html, (
        "installer.html não pode depender de CDN/URL externa (deve funcionar 100% offline)"
    )
    for marcador in (
        "TRSul Engenharia",
        "AXIORDOS",
        "Boas-vindas",
        "Licença",
        "Diretório",
        "Atalhos",
        "Instalação",
        "Conclusão",
        "data:image/jpeg;base64,",
    ):
        assert marcador in html, f"conteúdo esperado ausente em installer.html: {marcador}"


def teste_licenca_componente_e_csharp() -> None:
    """Caso 7: licença GPL-3.0 na tela 2, arquivo LICENSE.rtf instalado e marcadores do instalador em C#."""
    pasta = PASTA_WIX / "bootstrapper"

    html = (pasta / "ui" / "installer.html").read_text(encoding="utf-8")
    for marcador in (
        "GNU GENERAL PUBLIC LICENSE",
        "Version 3, 29 June 2007",
        "Open CAD Studio",
        "CREA/ART",
    ):
        assert marcador in html, f"licença: marcador ausente em installer.html: {marcador}"
    for proibido in ("não remova nem modifique", "nos termos acordados"):
        assert proibido not in html, f"licença: texto antigo ainda presente: {proibido}"

    wxs = (PASTA_WIX / "main.wxs").read_text(encoding="utf-8")
    for marcador in (
        "<Component Id='CivilLicenca'",
        "ComponentRef Id='CivilLicenca'",
        "Source='$(var.License)'",
    ):
        assert marcador in wxs, f"componente: marcador ausente em main.wxs: {marcador}"

    cs = (pasta / "InstallerForm.cs").read_text(encoding="utf-8")
    for marcador in ("NormalizarPasta", "OnFormClosing", "explorer.exe"):
        assert marcador in cs, f"C#: marcador ausente em InstallerForm.cs: {marcador}"


CHAVE_APPLICATIONS_LIMPEZA = r"SOFTWARE\Classes\Applications\TRSulCAD.exe"


def teste_sem_chave_applications() -> None:
    """Revisão 1B, problemas 1 e 2 (rodada 2): o ``main.wxs`` não grava em ``Classes\\Applications\\``.

    O Windows procura essa chave pelo nome do executável instalado (``OpenCADStudio.exe``); com
    outro nome ela fica órfã. Confere todo elemento com atributo ``Key`` (não só ``RegistryValue``,
    para pegar também um ``RegistryKey`` pai). A única exceção é um ``RemoveRegistryKey`` com
    ``Action='removeOnInstall'`` e a chave exata ``CHAVE_APPLICATIONS_LIMPEZA``, que apaga a chave
    gravada por versões anteriores; ele tem de existir uma vez, dentro do componente
    ``DefaultPrograms``. O componente ``DefaultPrograms`` tem de ter exatamente um ``KeyPath='yes'``,
    senão o MSI não sabe qual valor usar para detectar a instalação.
    """
    raiz = ET.parse(PASTA_WIX / "main.wxs").getroot()
    excecoes = []
    for el in raiz.iter():
        chave = el.attrib.get("Key")
        if chave is None or not re.search(r"classes\\applications(\\|$)", chave, re.IGNORECASE):
            continue
        eh_excecao = (
            el.tag == f"{NS_WIX}RemoveRegistryKey"
            and el.attrib.get("Action") == "removeOnInstall"
            and chave == CHAVE_APPLICATIONS_LIMPEZA
        )
        assert eh_excecao, (
            f"chave de Applications no main.wxs (o Windows usa o nome do .exe instalado): {chave}"
        )
        excecoes.append(el)

    componentes = [c for c in raiz.iter(f"{NS_WIX}Component") if c.attrib.get("Id") == "DefaultPrograms"]
    assert len(componentes) == 1, "componente DefaultPrograms ausente ou repetido no main.wxs"
    assert len(excecoes) == 1, (
        f"esperado exatamente 1 RemoveRegistryKey de {CHAVE_APPLICATIONS_LIMPEZA}, achei {len(excecoes)}"
    )
    assert any(el is excecoes[0] for el in componentes[0].iter()), (
        "o RemoveRegistryKey de Applications não está dentro do componente DefaultPrograms"
    )
    keypaths = sum(1 for el in componentes[0].iter() if el.attrib.get("KeyPath") == "yes")
    assert keypaths == 1, f"componente DefaultPrograms com {keypaths} KeyPath='yes' (esperado 1)"


def main() -> int:
    testes = [
        teste_arvore_montada,
        teste_falta_arquivo,
        teste_xml_wix_bem_formados,
        teste_guids_sem_colisao,
        teste_plugin_toml_embarcado,
        teste_bootstrapper_visual,
        teste_licenca_componente_e_csharp,
        teste_sem_chave_applications,
    ]
    for fn in testes:
        fn()
    print(f"empacotamento: OK ({len(testes)} teste(s))")
    return 0


if __name__ == "__main__":
    sys.exit(main())

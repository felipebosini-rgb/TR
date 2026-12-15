# Adaptado de scripts/validate_ifc.py do ConstructCraft (https://github.com/francisreboucas/constructcraft),
# commit 029a0ae. Copyright dos autores do ConstructCraft; licença GPL-3.0-or-later.
# Modificado para a extensão civil do TRSul CAD (GPL-3.0): georreferência (IfcMapConversion e
# Psets de IFC2X3), origem local, volume de aço das barras com eixo e vários arquivos por chamada.
"""Valida arquivos IFC exportados pela extensão civil com o IfcOpenShell.

Usado só no CI e em conferências locais: o IfcOpenShell é referência independente, nunca
dependência de build ou de execução do civil.

Verificações, por arquivo:
  * validação de regras EXPRESS do esquema (qualquer registro é erro);
  * todo IfcElement está contido num IfcBuildingStorey, ou agregado a um elemento contido;
  * a geometria de cada elemento com Representation pode ser construída (malha fina:
    mesher-angular-deflection 0.02 e mesher-linear-deflection 0.0001);
  * o volume construído confere com Pset_TRSulQuantitativos.VolumeConcreto_m3 (elementos) e com
    Pset_TRSulArmadura.VolumeAco_m3 (barras com forma), com tolerância relativa de 2e-3;
  * IFC4: exatamente um IfcMapConversion; IFC2X3: ePSet_MapConversion e ePSet_ProjectedCRS no IfcSite;
    nos dois, escala 1 e eixo X (1, 0);
  * IFC2X3: IfcSweptDiskSolid com diretriz IfcPolyline tem StartParam 0 e EndParam = nº de trechos;
  * nenhum IfcCartesianPoint com coordenada de módulo >= 100000 (geometria perto da origem local).

Uso: python3 -I scripts/validar_ifc.py ARQ.ifc [ARQ.ifc ...]
Códigos de saída: 0 OK; 1 há erro de validação; 2 uso inválido (sem arquivo ou arquivo ausente);
3 IfcOpenShell ausente (pip install ifcopenshell==0.9.0.post1).
"""

import os
import sys
from collections import Counter

try:
    import ifcopenshell
    import ifcopenshell.geom
    import ifcopenshell.util.element
    import ifcopenshell.util.shape
    import ifcopenshell.validate
except ImportError:
    ifcopenshell = None

TOLERANCIA_VOLUME = 2e-3
TOLERANCIA_PARAMETRO = 1e-9
LIMITE_COORDENADA = 100000.0
INSTALAR = "IfcOpenShell ausente: instale com pip install ifcopenshell==0.9.0.post1"


def em_pavimento(elemento):
    """Verdadeiro se o elemento está num IfcBuildingStorey ou agregado a um elemento assim."""
    for rel in getattr(elemento, "ContainedInStructure", ()) or ():
        if rel.RelatingStructure.is_a("IfcBuildingStorey"):
            return True
    for rel in getattr(elemento, "Decomposes", ()) or ():
        pai = rel.RelatingObject
        if pai.is_a("IfcElement") and em_pavimento(pai):
            return True
    return False


def validar_arquivo(caminho):
    """Devolve (lista de erros, lista de linhas de resumo) de um arquivo IFC."""
    erros = []
    resumo = []
    try:
        modelo = ifcopenshell.open(caminho)
    except Exception as exc:  # noqa: BLE001 - qualquer falha de leitura vira erro do arquivo
        return [f"não abre como IFC: {exc}"], resumo

    logger = ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(modelo, logger, express_rules=True)
    for registro in logger.statements:
        erros.append(f"regra EXPRESS: {registro.get('message')} ({registro.get('instance')})")

    elementos = modelo.by_type("IfcElement")
    contagem = Counter(el.is_a() for el in elementos)
    resumo.append(f"schema {modelo.schema}, {len(list(modelo))} instâncias")
    for classe in sorted(contagem):
        resumo.append(f"  {classe}: {contagem[classe]}")

    configuracao = ifcopenshell.geom.settings()
    configuracao.set("mesher-angular-deflection", 0.02)
    configuracao.set("mesher-linear-deflection", 0.0001)
    sem_forma = []
    for el in elementos:
        rotulo = f"{el.is_a()} {el.GlobalId} '{el.Name}'"
        if not em_pavimento(el):
            erros.append(f"{rotulo}: não está num pavimento nem agregado a elemento contido")
        if el.Representation is None:
            if el.is_a("IfcReinforcingBar"):
                sem_forma.append(str(el.Name))
            else:
                erros.append(f"{rotulo}: sem Representation")
            continue
        try:
            forma = ifcopenshell.geom.create_shape(configuracao, el)
        except Exception as exc:  # noqa: BLE001 - qualquer falha do kernel vira erro
            erros.append(f"{rotulo}: geometria falhou: {exc}")
            continue
        volume = ifcopenshell.util.shape.get_volume(forma.geometry)
        if volume <= 0:
            erros.append(f"{rotulo}: geometria vazia")
            continue
        psets = ifcopenshell.util.element.get_psets(el)
        if el.is_a("IfcReinforcingBar"):
            esperado = psets.get("Pset_TRSulArmadura", {}).get("VolumeAco_m3")
            nome = "Pset_TRSulArmadura.VolumeAco_m3"
        else:
            esperado = psets.get("Pset_TRSulQuantitativos", {}).get("VolumeConcreto_m3")
            nome = "Pset_TRSulQuantitativos.VolumeConcreto_m3"
        if esperado is None:
            erros.append(f"{rotulo}: sem {nome}")
        elif abs(volume - esperado) > TOLERANCIA_VOLUME * abs(esperado):
            erros.append(
                f"{rotulo}: volume construído {volume!r} difere de {nome} {esperado!r}"
            )
    if sem_forma:
        resumo.append(f"  barras sem forma: {len(sem_forma)} ({', '.join(sem_forma)})")

    if modelo.schema == "IFC4":
        mapas = modelo.by_type("IfcMapConversion")
        if len(mapas) != 1:
            erros.append(f"IFC4 com {len(mapas)} IfcMapConversion (esperado 1)")
        for mapa in mapas:
            valores = {
                "Scale": mapa.Scale,
                "XAxisAbscissa": mapa.XAxisAbscissa,
                "XAxisOrdinate": mapa.XAxisOrdinate,
            }
            erros.extend(erros_de_escala_e_eixo(f"IfcMapConversion #{mapa.id()}", valores))
    else:
        sitios = modelo.by_type("IfcSite")
        psets_sitios = [ifcopenshell.util.element.get_psets(s) for s in sitios]
        if not any("ePSet_MapConversion" in p for p in psets_sitios):
            erros.append("IFC2X3 sem ePSet_MapConversion no IfcSite")
        if not any("ePSet_ProjectedCRS" in p for p in psets_sitios):
            erros.append("IFC2X3 sem ePSet_ProjectedCRS no IfcSite")
        for p in psets_sitios:
            if "ePSet_MapConversion" in p:
                erros.extend(erros_de_escala_e_eixo("ePSet_MapConversion", p["ePSet_MapConversion"]))

    erros.extend(verificar_parametros_de_trecho(modelo))

    for ponto in modelo.by_type("IfcCartesianPoint"):
        if any(abs(c) >= LIMITE_COORDENADA for c in ponto.Coordinates):
            erros.append(
                f"IfcCartesianPoint #{ponto.id()} com coordenada >= {LIMITE_COORDENADA:g}: "
                f"{tuple(ponto.Coordinates)}"
            )
    return erros, resumo


def _proximo(valor, alvo):
    """Verdadeiro se o valor existe e está a até TOLERANCIA_PARAMETRO do alvo."""
    return valor is not None and abs(valor - alvo) <= TOLERANCIA_PARAMETRO


def erros_de_escala_e_eixo(rotulo, valores):
    """Escala 1 e eixo X (1, 0) da georreferência (IfcMapConversion ou ePSet_MapConversion)."""
    erros = []
    if not _proximo(valores.get("Scale"), 1.0):
        erros.append(f"{rotulo}: Scale {valores.get('Scale')!r} (esperado 1)")
    if not _proximo(valores.get("XAxisAbscissa"), 1.0) or not _proximo(valores.get("XAxisOrdinate"), 0.0):
        erros.append(
            f"{rotulo}: eixo X ({valores.get('XAxisAbscissa')!r}, {valores.get('XAxisOrdinate')!r}) "
            "(esperado (1, 0))"
        )
    return erros


def verificar_parametros_de_trecho(modelo):
    """IFC2X3: IfcSweptDiskSolid com diretriz IfcPolyline tem StartParam 0 e EndParam = nº de trechos.

    A IfcPolyline é parametrizada pela ISO 10303-42 com uma unidade por trecho: a faixa é [0, n - 1].
    """
    erros = []
    if modelo.schema == "IFC4":
        return erros
    for solido in modelo.by_type("IfcSweptDiskSolid"):
        diretriz = solido.Directrix
        if diretriz is None or not diretriz.is_a("IfcPolyline"):
            continue
        trechos = len(diretriz.Points) - 1
        if not _proximo(solido.StartParam, 0.0):
            erros.append(f"IfcSweptDiskSolid #{solido.id()}: StartParam {solido.StartParam!r} (esperado 0)")
        if not _proximo(solido.EndParam, float(trechos)):
            erros.append(
                f"IfcSweptDiskSolid #{solido.id()}: EndParam {solido.EndParam!r} "
                f"(esperado {trechos}, o nº de trechos)"
            )
    return erros


def main(argv):
    arquivos = argv[1:]
    if not arquivos or not all(os.path.isfile(a) for a in arquivos):
        print("uso: python3 -I scripts/validar_ifc.py ARQ.ifc [ARQ.ifc ...]", file=sys.stderr)
        return 2
    if ifcopenshell is None:
        print(INSTALAR, file=sys.stderr)
        return 3

    total = 0
    for caminho in arquivos:
        erros, resumo = validar_arquivo(caminho)
        print(f"{caminho}")
        for linha in resumo:
            print(linha)
        for erro in erros:
            print(f"ERRO {caminho}: {erro}")
        total += len(erros)
    print("OK" if total == 0 else f"{total} erro(s)")
    return 0 if total == 0 else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))

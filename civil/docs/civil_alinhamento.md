# civil_alinhamento

Eixo em planta, estaqueamento e perfil longitudinal.

## O que tem
- `EixoPlanta`: sequência de tangentes e curvas circulares. Implementa `Eixo`.
  Espiral fica para depois; canal de desvio não usa.
- `Estaqueamento`: intervalo, estaca inicial e igualdades de estaca.
- `PerfilProjeto`: PIVs com rampa constante e curva vertical parabólica opcional.
  Implementa `Perfil`.
- `PerfilTerreno`: amostra uma `Superficie` ao longo do eixo.

## O que só quem mexe aqui precisa saber
- `projetar` pode ter mais de uma resposta em eixo que volta sobre si; devolve a de
  menor afastamento e, em empate, a de menor estaca.
- Ponto além das pontas do eixo: `None`, sem extrapolar.
- Tangente de comprimento menor que `tol::COMPRIMENTO` e curva de raio nulo são erro
  na construção do eixo, não na consulta.
- Para o fundo de canal, o perfil costuma ser uma rampa só; ainda assim passa pelo
  mesmo tipo, para o plugin tratar tudo igual.
- A base sabe avaliar cadeias de alinhamento e perfil para desenho e arraste
  (`stage_parametric_chain`, `host.rs:2321`). Isso é exibição e fica no plugin. A
  verdade numérica é a desta crate.

## Testes
- Reta, curva à direita e à esquerda: ponto e azimute em estacas conhecidas.
- `projetar` seguido de `ponto` devolve o ponto original.
- Igualdade de estaca; eixo de um segmento só; segmento nulo.
- Gabarito: comprimento do eixo e cotas do perfil do LandXML (1 mm).

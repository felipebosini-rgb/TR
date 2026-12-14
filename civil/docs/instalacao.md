# Instalação do TRSul CAD no Windows

Este guia explica como baixar e instalar o **TRSul CAD** (Open CAD Studio com o plugin civil da TRSul já embarcado).

## 1. Baixar o instalador

1. Acesse a página de artefatos do GitHub Actions (ou a página de Releases do repositório `felipebosini-rgb/TR` quando houver uma versão publicada).
2. Baixe o arquivo **`TRSulCAD-<versão>-windows-x86_64.msi`** (por exemplo, `TRSulCAD-0.1.0-windows-x86_64.msi`).

## 2. Executar o instalador (aviso do SmartScreen)

Como o instalador interno ainda não possui certificado digital comercial, o Windows pode mostrar a janela azul **O Windows protegeu o computador** com o aviso **"Editor desconhecido"**. Para continuar:

1. Dê um clique duplo no arquivo `.msi` baixado.
2. Na tela do SmartScreen, clique em **Mais informações**.
3. Clique no botão **Executar assim mesmo**.

## 3. Concluir o assistente de instalação

1. Na tela de boas-vindas, clique em **Avançar**.
2. Aceite os termos da licença (GPL-3) e clique em **Avançar**.
3. Mantenha a pasta padrão (`C:\Program Files\TRSul CAD\`) — ela não interfere com um Open CAD Studio já instalado — e clique em **Avançar**.
4. Clique em **Instalar** e confirme a solicitação de administrador do Windows (UAC).
5. Ao terminar, deixe marcada a opção **Abrir o TRSul CAD** e clique em **Concluir**.

Ao instalar por cima de uma versão anterior, o instalador apaga a chave antiga `HKLM\SOFTWARE\Classes\Applications\TRSulCAD.exe`, que versões anteriores gravavam por engano.

## 4. Conferir se está tudo funcionando

1. Abra o **TRSul CAD** pelo menu Iniciar (ou pelo atalho da área de trabalho).
2. Na faixa de opções superior, confira se a aba **Usina** aparece.
3. Na linha de comando do CAD, digite `TRS_VERSAO` e pressione **Enter**. O histórico deve mostrar:
   `TRSul civil 0.1.0 (API 46)`

## 5. Arquivos extras incluídos na pasta de instalação

Dentro de `C:\Program Files\TRSul CAD\` você também encontra:
- `guia-rapido.txt`: resumo dos botões da aba **Usina** e do fluxo de canal de desvio.
- `trsul.pgp`: atalhos do Civil 3D (`CREATECORRIDOR`, `LANDXMLIN`, etc.) para acrescentar ao `ocad.pgp` em `%APPDATA%\OpenCADStudio\ocad.pgp`.
- `exemplo\sintetico.xml` e `exemplo\sintetico.txt`: projeto sintético de teste para validar os comandos.

//! Extração de um sólido 3D do CAD para concreto livre (`TRS_CONCRETO`).
//!
//! A malha vem do próprio CAD: uma cópia do sólido é suavizada pelo `MESHSMOOTH`, lida e apagada, e a seleção
//! volta a ser a de antes, também quando algo falha. Os planos das faces planas saem do ACIS (com a transformação
//! do corpo, `placement`), e a assinatura do sólido (FNV-1a 64) diz se ele mudou depois da última leitura.
//! A cópia entregue ao CAD sai com a translação do registro ACIS zerada (`zerar_translacao`); a translação
//! é somada de volta aos vértices da malha. O sólido, a assinatura e o registro não mudam.
//!
//! A forma para a prancha de fôrma (`extrair_forma`, 2C1) usa o mesmo caminho, com `FACETERMESHTYPE 2` (triângulos
//! agrupados por face, restaurado depois, com ou sem erro): a malha, a face de cada triângulo (`faces_da_malha`) e a
//! superfície de cada face, na ordem da cadeia de faces do ACIS. Recusa malha que não fecha e face afastada da
//! superfície mais de 1 mm. Um comando do usuário ativo recusa a leitura sem ser cancelado.
//!
//! Quem chama abre e fecha o grupo de desfazer: a extração não abre nem fecha grupo.

use std::collections::{HashMap, HashSet};

use aco_lista::forma_vista::{
    MalhaForma, PecaForma, SplineRacional, SuperficieFace, faces_da_malha,
};
use civil_base::tol;
use civil_bim::{MAX_TRIANGULOS_SOLIDO, PlanoFace, SolidoPreparado, preparar_solido};
use ocs_plugin_api::host::document::entities::acis::{
    SabWriter, SatConeSurface, SatDocument, SatFace, SatLump, SatPlaneSurface, SatPointer,
    SatRecord, SatShell, SatSphereSurface, SatSplineSurface, SatToken, SatTorusSurface,
};
use ocs_plugin_api::host::document::entities::{AcisData, Solid3D};
use ocs_plugin_api::host::{CommandRequest, EntityType, Handle, HostApi};

use crate::pulso::com_pulso;

/// Deslocamento inicial do FNV-1a de 64 bits.
const FNV_BASE: u64 = 0xcbf2_9ce4_8422_2325;
/// Primo do FNV-1a de 64 bits.
const FNV_PRIMO: u64 = 0x0000_0100_0000_01b3;

/// Malha que o CAD devolveu: vértices e polígonos (índices em `vertices`), possivelmente não convexos.
type MalhaCad = (Vec<[f64; 3]>, Vec<Vec<usize>>);

/// Malha que o CAD devolveu sem a translação: vértices, polígonos e a translação tirada da cópia.
type MalhaBruta = (Vec<[f64; 3]>, Vec<Vec<usize>>, [f64; 3]);

/// `FACETERMESHTYPE` que devolve os triângulos agrupados por face: a forma precisa da face de cada um.
const FACETER_EM_TRIANGULOS: i32 = 2;
/// `FACETERMESHTYPE` padrão da base, usado quando o valor anterior não se lê.
const FACETER_PADRAO: i32 = 0;
/// Mensagem quando o corpo tem `transform` que ele não usa: a posição das superfícies não se confia.
const POSICAO_ILEGIVEL: &str =
    "não consegui ler a posição das faces deste sólido; mova-o um pouco com MOVE e tente de novo";

/// Planos das faces planas do sólido, no sistema do desenho: ponto e normal de cada `plane-surface` do ACIS,
/// com a transformação do corpo (`placement`): o ponto gira, escala e translada; a normal só gira.
/// ACIS que não se lê, ou sem superfície plana, dá lista vazia.
pub(crate) fn ler_planos(acis: &AcisData) -> Vec<PlanoFace> {
    let Some(documento) = acis.parse() else {
        return Vec::new();
    };
    let (matriz, translacao, escala) = documento.placement();
    documento
        .records
        .iter()
        .filter_map(SatPlaneSurface::from_record)
        .map(|plano| {
            let (x, y, z) = plano.root_point();
            let (nx, ny, nz) = plano.normal();
            let girado = gira([x, y, z], &matriz);
            let ponto = [
                girado[0] * escala + translacao[0],
                girado[1] * escala + translacao[1],
                girado[2] * escala + translacao[2],
            ];
            PlanoFace {
                ponto,
                normal: gira([nx, ny, nz], &matriz),
            }
        })
        .collect()
}

/// Vetor vezes a matriz (linhas): `resultado[c] = Σ_r v[r] · m[r][c]`.
fn gira(v: [f64; 3], m: &[[f64; 3]; 3]) -> [f64; 3] {
    let [x, y, z] = v;
    let [[m00, m01, m02], [m10, m11, m12], [m20, m21, m22]] = *m;
    [
        x * m00 + y * m10 + z * m20,
        x * m01 + y * m11 + z * m21,
        x * m02 + y * m12 + z * m22,
    ]
}

/// Número da forma canônica: notação científica com 9 casas; `-0` sai como `0` (somar `0.0` troca `-0.0` por `+0.0`).
fn numero_canonico(valor: f64) -> String {
    format!("{:.9e}", valor + 0.0)
}

/// Token numérico, real ou inteiro: `Float` e `Integer` do SAT, e no SAB os tags de inteiro (0x02, 0x03, 0x04, 0x15,
/// 0x17) e de real (0x05, 0x06). O SAT escreve a coordenada `3` sem ponto e o leitor a toma por inteiro: é o mesmo
/// número que o SAB grava como real, então tem de entrar igual nos dois.
fn e_numero(token: &SatToken) -> bool {
    matches!(
        token,
        SatToken::Float(_)
            | SatToken::Integer(_)
            | SatToken::Sab {
                tag: 0x02 | 0x03 | 0x04 | 0x05 | 0x06 | 0x15 | 0x17,
                ..
            }
    )
}

/// Forma canônica do corpo ACIS: uma linha por registro (tipo e números, reais e inteiros, na ordem) e uma última
/// com a `placement()`. Ponteiros, textos, datas e o cabeçalho ficam de fora, para que o SAT e o SAB do mesmo corpo
/// deem a mesma forma.
pub(crate) fn forma_canonica(documento: &SatDocument) -> Vec<String> {
    let mut linhas: Vec<String> = documento
        .records
        .iter()
        .map(|registro| {
            let mut linha = registro.entity_type.clone();
            for token in &registro.tokens {
                if let Some((componentes, len)) = token.coordinate_components() {
                    for valor in componentes.iter().take(len) {
                        linha.push(' ');
                        linha.push_str(&numero_canonico(*valor));
                    }
                } else if e_numero(token)
                    && let Some(valor) = token.as_float()
                {
                    linha.push(' ');
                    linha.push_str(&numero_canonico(valor));
                }
            }
            linha
        })
        .collect();
    let (matriz, translacao, escala) = documento.placement();
    let numeros: Vec<String> = matriz
        .iter()
        .flatten()
        .chain(translacao.iter())
        .copied()
        .chain(std::iter::once(escala))
        .map(numero_canonico)
        .collect();
    linhas.push(format!("placement {}", numeros.join(" ")));
    linhas
}

/// Assinatura do sólido: FNV-1a de 64 bits sobre a forma canônica do ACIS (`forma_canonica`), com um byte `C` na
/// frente. Muda com qualquer alteração do corpo (MOVE, ROTATE, SCALE, edição) e não muda ao salvar e reabrir (SAT
/// da sessão e SAB do DWG dão a mesma forma). ACIS que não se lê: FNV-1a sobre os bytes (`is_binary`, texto SAT,
/// bytes SAB), como antes. Com 10 algarismos significativos, em coordenadas UTM um deslocamento abaixo de cerca de 1 mm
/// pode não mudar a assinatura (a releitura não roda); volume e fôrma não mudam com ele.
pub(crate) fn assinatura(solido: &Solid3D) -> u64 {
    let acis = &solido.acis_data;
    match acis.parse() {
        Some(documento) => {
            let forma = forma_canonica(&documento).join("\n");
            fnv1a(std::iter::once(b'C').chain(forma.bytes()))
        }
        None => fnv1a(
            std::iter::once(u8::from(acis.is_binary))
                .chain(acis.sat_data.bytes())
                .chain(acis.sab_data.iter().copied()),
        ),
    }
}

/// FNV-1a de 64 bits sobre os bytes dados.
pub(crate) fn fnv1a(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(FNV_BASE, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIMO)
    })
}

/// Extrai o sólido `handle` do desenho: a malha suavizada pelo CAD, os planos do ACIS e a conta de volume, fôrma
/// e malha de `civil_bim`. Não muda o sólido. Erro: a mensagem vai ao usuário; a limpeza já rodou.
pub(crate) fn extrair(
    host: &mut dyn HostApi,
    handle: Handle,
    fundo_no_terreno: bool,
) -> Result<SolidoPreparado, String> {
    let solido = match host.document().get_entity(handle) {
        Some(EntityType::Solid3D(s)) => s.clone(),
        _ => return Err("o objeto não é um sólido 3D".to_owned()),
    };
    let planos = ler_planos(&solido.acis_data);
    let antes: HashSet<u64> = host
        .document()
        .entities()
        .map(|e| u64::from(e.common().handle))
        .collect();
    let selecao = host.selection();

    let malha = copia_suavizada(host, &solido, &antes);
    let limpeza = limpar(host, &antes, &selecao);
    let (vertices, poligonos) = malha?;
    limpeza?;

    let sem_par = arestas_sem_par(&poligonos);
    if sem_par > 0 {
        return Err(format!(
            "o CAD não fechou a malha deste sólido ({sem_par} arestas sem par); refaça o sólido ou gire-o um pouco e tente de novo"
        ));
    }
    if let Some(recusa) = curvas_demais(&poligonos) {
        return Err(recusa);
    }
    let preparado = com_pulso(host, "concreto", move || {
        preparar_solido(&vertices, &poligonos, &planos, fundo_no_terreno)
    })
    .ok_or_else(|| "a conta do concreto não terminou".to_owned())?;
    preparado.map_err(|e| e.to_string())
}

/// Verdadeiro só se o documento tem um corpo e esse corpo aponta para o primeiro registro `transform`.
/// Por quê: `placement` lê o primeiro `transform`, mas a base usa o que o corpo aponta. Se forem registros
/// diferentes, zerar a translação do primeiro moveria a malha para o lugar errado, em silêncio.
fn corpo_usa_o_primeiro_transform(documento: &SatDocument) -> bool {
    let corpos = documento.bodies();
    let [corpo] = corpos.as_slice() else {
        return false;
    };
    let Some(primeiro) = documento
        .records
        .iter()
        .find(|r| r.entity_type == "transform")
    else {
        return false;
    };
    corpo.transform() == SatPointer::new(primeiro.index)
}

/// Zera a translação do registro ACIS da cópia (matriz e escala ficam) e devolve a translação tirada, para somá-la
/// de volta aos vértices da malha. A base não lê o ACIS girado com translação grande: o `MESHSMOOTH` recusa esse
/// sólido («No objects could be converted to a mesh»). Sem registro `transform`, com ACIS que não se lê, com
/// corpo que não usa o primeiro `transform` ou com translação nula, a cópia não muda e a devolvida é zero.
/// A cópia mantém o formato do ACIS: binária continua SAB, texto continua SAT.
fn zerar_translacao(copia: &mut Solid3D) -> [f64; 3] {
    let Some(mut documento) = copia.acis_data.parse() else {
        return [0.0; 3];
    };
    if !corpo_usa_o_primeiro_transform(&documento) {
        return [0.0; 3];
    }
    let (matriz, translacao, escala) = documento.placement();
    if !translacao.iter().any(|eixo| eixo.abs() > 0.0) {
        return [0.0; 3];
    }
    documento.set_placement(matriz, [0.0; 3], escala);
    if copia.acis_data.is_binary {
        copia.set_sab_data(SabWriter::write(&documento));
    } else {
        copia.set_sat_document(&documento);
    }
    translacao
}

/// Cria a cópia do sólido, suaviza com `MESHSMOOTH` e lê a malha que o CAD devolveu. A cópia sai com a translação
/// do ACIS zerada (`zerar_translacao`), e a malha volta com ela somada a cada vértice, para ficar no lugar do sólido.
/// A cópia e a malha ficam no desenho até `limpar` apagá-las (quem chama garante a limpeza, também com erro).
fn copia_suavizada(
    host: &mut dyn HostApi,
    solido: &Solid3D,
    antes: &HashSet<u64>,
) -> Result<MalhaCad, String> {
    let (vertices, poligonos, [tx, ty, tz]) = malha_bruta(host, solido, antes, false)?;
    let vertices = vertices
        .into_iter()
        .map(|p| [p[0] + tx, p[1] + ty, p[2] + tz])
        .collect();
    Ok((vertices, poligonos))
}

/// Cópia do sólido (translação zerada), `MESHSMOOTH` e leitura da malha que o CAD devolveu, SEM somar a translação.
/// Devolve os vértices como o CAD os deu, os polígonos e a translação tirada da cópia. Com `em_triangulos`, o
/// `MESHSMOOTH` roda com `FACETERMESHTYPE 2` (triângulos agrupados por face), restaurado depois, com ou sem erro.
fn malha_bruta(
    host: &mut dyn HostApi,
    solido: &Solid3D,
    antes: &HashSet<u64>,
    em_triangulos: bool,
) -> Result<MalhaBruta, String> {
    let mut copia = solido.clone();
    copia.common.handle = Handle::NULL;
    copia.history_handle = None;
    copia.common.extended_data = Default::default();
    let translacao = zerar_translacao(&mut copia);
    let c = host.add_entity(EntityType::Solid3D(copia));
    if c.is_null() {
        return Err("a camada do sólido está travada; destrave a camada".to_owned());
    }
    suavizar(host, c, em_triangulos)?;
    let novas: Vec<&EntityType> = host
        .document()
        .entities()
        .filter(|e| !antes.contains(&u64::from(e.common().handle)))
        .collect();
    for entidade in novas {
        if let EntityType::Mesh(m) = entidade {
            let vertices = m.vertices.iter().map(|p| [p.x, p.y, p.z]).collect();
            let poligonos = m.faces.iter().map(|f| f.vertices.clone()).collect();
            return Ok((vertices, poligonos, translacao));
        }
    }
    Err(format!(
        "o CAD não devolveu malha para este sólido (MESHSMOOTH: {})",
        resposta_resumo(host, antes)
    ))
}

/// Roda o `MESHSMOOTH` sobre a cópia `copia`. Com `em_triangulos`, troca o `FACETERMESHTYPE` para 2 em volta dele e volta
/// ao valor de antes (sempre, também com erro). Valor que não se lê volta a 0, o padrão da base. Se já era 2, não mexe.
/// A seleção da cópia é posta DEPOIS de ler o valor: o `MESHOPTIONS` limpa a seleção no CAD, e um `MESHSMOOTH` sem
/// seleção fica pedindo a seleção (comando ativo), o que faz a restauração do valor ser recusada (achado da sonda da 2C1).
/// Se a restauração falha, a mensagem diz que o `FACETERMESHTYPE` ficou em 2 e como voltar (junto de qualquer outro erro).
fn suavizar(host: &mut dyn HostApi, copia: Handle, em_triangulos: bool) -> Result<(), String> {
    if !em_triangulos {
        host.set_selection(&[copia])?;
        return rodar_meshsmooth(host);
    }
    let antigo = facetermesh_atual(host)?;
    let valor_de_antes = antigo.unwrap_or(FACETER_PADRAO);
    let mudar = antigo != Some(FACETER_EM_TRIANGULOS);
    let ajuste = if mudar {
        ajustar_faceter(host, FACETER_EM_TRIANGULOS)
    } else {
        Ok(())
    };
    let ajustou = ajuste.is_ok();
    let resultado = ajuste
        .and_then(|()| host.set_selection(&[copia]))
        .and_then(|()| rodar_meshsmooth(host));
    let restaura = if mudar {
        ajustar_faceter(host, valor_de_antes)
    } else {
        Ok(())
    };
    let ficou_em_2 = |motivo: String| {
        format!(
            "{motivo}; o FACETERMESHTYPE ficou em 2, volte com o comando FACETERMESHTYPE {valor_de_antes}"
        )
    };
    match (resultado, restaura) {
        (resultado, Ok(())) => resultado,
        (Ok(()), Err(e)) if ajustou => Err(ficou_em_2(e)),
        (Err(r), Err(_)) if ajustou => Err(ficou_em_2(r)),
        (Ok(()), Err(e)) => Err(e),
        (Err(r), Err(_)) => Err(r),
    }
}

/// Roda o `MESHSMOOTH` na seleção; erro do CAD vira a mensagem nossa. Se o comando fica esperando entrada (o CAD não
/// acha o sólido na seleção), ele é cancelado: sem isso o `FACETERMESHTYPE` de volta é recusado.
fn rodar_meshsmooth(host: &mut dyn HostApi) -> Result<(), String> {
    let resposta = host
        .run_command(CommandRequest::RunQuiet {
            line: "MESHSMOOTH".into(),
        })
        .map_err(|e| mensagem_do_comando(&e))?;
    if let Some(erro) = resposta.error {
        return Err(mensagem_do_comando(&erro));
    }
    if resposta.status == "waiting_input" {
        return Err(match cancelar_comando(host) {
            Ok(()) => "o CAD pediu entrada no MESHSMOOTH e o comando foi cancelado".to_owned(),
            Err(motivo) => format!("o CAD pediu entrada no MESHSMOOTH: {motivo}"),
        });
    }
    Ok(())
}

/// Quantos Enter, no máximo, respondem a um comando que não fecha depois do cancelamento antes de desistir.
const PASSOS_PARA_FECHAR: usize = 5;

/// Fecha o comando que o plugin deixou aberto (o `MESHOPTIONS` de `facetermesh_atual`, o `MESHSMOOTH` que pede entrada).
/// Não usa `CommandRequest::Cancel`: com um comando do plugin rodando, na tela ele vira pedido de parada ao plugin
/// («Solicitado parar …») e o comando da base continua aberto. `execute_command("CANCEL")` entrega o Escape direto ao
/// comando ativo. Se ainda houver comando, responde ao prompt com Enter (o valor mostrado não muda) até ele acabar.
pub(crate) fn cancelar_comando(host: &mut dyn HostApi) -> Result<(), String> {
    if !host.execute_command("CANCEL") {
        return Err("o CAD não aceitou o cancelamento do comando".to_owned());
    }
    for _ in 0..PASSOS_PARA_FECHAR {
        match host.run_command(CommandRequest::Enter) {
            Err(erro) if erro.contains("no command is waiting for input") => return Ok(()),
            Err(erro) => return Err(mensagem_do_comando(&erro)),
            Ok(_) => {}
        }
    }
    Err(
        "o comando não fechou depois do cancelamento; feche-o à mão (Esc) e rode de novo"
            .to_owned(),
    )
}

/// Mensagem quando há um comando do usuário em andamento: o CAD recusa `MESHOPTIONS` e a leitura não o cancela.
const COMANDO_EM_ANDAMENTO: &str = "há um comando em andamento; termine ou cancele e rode de novo";

/// Valor atual de `FACETERMESHTYPE`, lido no prompt do `MESHOPTIONS` (`Start`, `Token T`, `cancelar_comando`). `Ok(None)` se o prompt
/// não se lê. Se o `Start` é recusado (outro comando ativo), erro, sem cancelar e sem mexer no valor.
fn facetermesh_atual(host: &mut dyn HostApi) -> Result<Option<i32>, String> {
    let aberto = host.run_command(CommandRequest::Start {
        name: "MESHOPTIONS".into(),
    });
    let recusa = match aberto {
        Ok(resposta) => resposta.error,
        Err(erro) => Some(erro),
    };
    if let Some(erro) = recusa {
        return Err(if erro.contains("already active") {
            COMANDO_EM_ANDAMENTO.to_owned()
        } else {
            mensagem_do_comando(&erro)
        });
    }
    let lido = host.run_command(CommandRequest::Token { text: "T".into() });
    cancelar_comando(host)?;
    let Ok(resposta) = lido else {
        return Ok(None);
    };
    let Some((_, depois)) = resposta.prompt.split_once('<') else {
        return Ok(None);
    };
    let Some((numero, _)) = depois.split_once('>') else {
        return Ok(None);
    };
    Ok(numero.trim().parse::<i32>().ok())
}

/// Põe `FACETERMESHTYPE valor` com `RunQuiet`; erro do CAD vira erro.
fn ajustar_faceter(host: &mut dyn HostApi, valor: i32) -> Result<(), String> {
    let resposta = host
        .run_command(CommandRequest::RunQuiet {
            line: format!("FACETERMESHTYPE {valor}"),
        })
        .map_err(|e| mensagem_do_comando(&e))?;
    match resposta.error {
        Some(erro) => Err(mensagem_do_comando(&erro)),
        None => Ok(()),
    }
}

/// Resumo curto do que o `MESHSMOOTH` deixou no desenho, para a mensagem de erro quando não veio malha.
fn resposta_resumo(host: &dyn HostApi, antes: &HashSet<u64>) -> String {
    let novas = host
        .document()
        .entities()
        .filter(|e| !antes.contains(&u64::from(e.common().handle)))
        .count();
    format!("{novas} entidade(s) nova(s), nenhuma malha")
}

/// Apaga tudo o que é novo no desenho (a cópia e a malha) e devolve a seleção de antes. Erro se alguma remoção
/// for recusada ou se a seleção não voltar.
fn limpar(host: &mut dyn HostApi, antes: &HashSet<u64>, selecao: &[Handle]) -> Result<(), String> {
    let novas: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| !antes.contains(&u64::from(*h)))
        .collect();
    let mut recusadas = 0usize;
    for h in novas {
        if !host.remove_entity(h) {
            recusadas += 1;
        }
    }
    if recusadas > 0 {
        return Err(format!(
            "o CAD recusou apagar {recusadas} entidade(s) temporária(s) da conta do concreto; confira o desenho"
        ));
    }
    host.set_selection(selecao)
        .map_err(|e| format!("não restaurou a seleção depois da conta do concreto: {e}"))
}

/// Texto do erro do `run_command`. Quando o CAD diz que comandos de script estão desligados, a mensagem é só a
/// nossa, com a instrução (sem o texto em inglês da base). Quando o `MESHSMOOTH` não converte o sólido em malha,
/// a mensagem diz o que fazer. A nossa mensagem não traz o inglês, mas a base ainda escreve o texto dela numa
/// linha própria.
fn mensagem_do_comando(texto: &str) -> String {
    if texto.contains("SCRIPTCOMMANDS") {
        "o CAD não roda comandos de script: ligue SCRIPTCOMMANDS (digite SCRIPTCOMMANDS e 1)"
            .to_owned()
    } else if texto.contains("could be converted to a mesh") {
        "o CAD não conseguiu transformar este sólido em malha; refaça o sólido e tente de novo"
            .to_owned()
    } else {
        texto.to_owned()
    }
}

/// Recusa de malha com triângulos demais: a mensagem diz o número, o limite e o que fazer. `None` se cabe.
fn curvas_demais(poligonos: &[Vec<usize>]) -> Option<String> {
    let triangulos: usize = poligonos.iter().map(|p| p.len().saturating_sub(2)).sum();
    (triangulos > MAX_TRIANGULOS_SOLIDO).then(|| {
        format!(
            "o sólido tem curvas demais ({triangulos} triângulos; o limite é {MAX_TRIANGULOS_SOLIDO}): divida-o ou aumente FACETERDEVSURFACE (por exemplo 0,01)"
        )
    })
}

/// Número de arestas dirigidas sem par nos polígonos: uma por chave `(a, b)` cujo número de ocorrências difere
/// do de `(b, a)`. É a mesma conta que `civil_bim` faz para recusar a malha aberta.
fn arestas_sem_par(poligonos: &[Vec<usize>]) -> usize {
    let mut contagem: HashMap<(usize, usize), usize> = HashMap::new();
    for poli in poligonos {
        for (&a, &b) in poli.iter().zip(poli.iter().cycle().skip(1)) {
            *contagem.entry((a, b)).or_insert(0) += 1;
        }
    }
    contagem
        .iter()
        .filter(|&(&(a, b), &n_ab)| n_ab != contagem.get(&(b, a)).copied().unwrap_or(0))
        .count()
}

/// Forma de um sólido (`extrair_forma`): a malha da peça já no lugar do sólido, com a face de cada triângulo, e os
/// avisos para o usuário.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FormaExtraida {
    /// Malha da peça (vértices e superfícies no sistema do desenho).
    pub malha: MalhaForma,
    /// Avisos (mais de uma parte, faces curvas sem fórmula).
    pub avisos: Vec<String>,
}

/// Extrai a forma do sólido `handle` para a prancha de fôrma: a malha suavizada pelo CAD com `FACETERMESHTYPE 2`, a
/// superfície de cada face (na ordem em que o CAD põe os triângulos, F1 da 2C1) e a face de cada triângulo
/// (`faces_da_malha`). Não muda o sólido. Erro: a mensagem vai ao usuário; a limpeza já rodou.
pub(crate) fn extrair_forma(
    host: &mut dyn HostApi,
    handle: Handle,
) -> Result<FormaExtraida, String> {
    let solido = match host.document().get_entity(handle) {
        Some(EntityType::Solid3D(s)) => s.clone(),
        _ => return Err("o objeto não é um sólido 3D".to_owned()),
    };
    let documento = solido
        .acis_data
        .parse()
        .ok_or_else(|| "não consegui ler o ACIS deste sólido".to_owned())?;
    let (matriz, _, escala) = documento.placement();
    if tem_transform(&documento) && !corpo_usa_o_primeiro_transform(&documento) {
        return Err(POSICAO_ILEGIVEL.to_owned());
    }
    let antes: HashSet<u64> = host
        .document()
        .entities()
        .map(|e| u64::from(e.common().handle))
        .collect();
    let selecao = host.selection();

    let bruta = malha_bruta(host, &solido, &antes, true);
    let limpeza = limpar(host, &antes, &selecao);
    let (vertices, poligonos, translacao) = bruta?;
    limpeza?;

    let triangulos = triangulos_da_malha(&poligonos)?;
    if let Some(recusa) = curvas_demais(&poligonos) {
        return Err(recusa);
    }
    let corpo = faces_do_corpo(&documento, &matriz, escala);
    com_pulso(host, "forma", move || {
        montar_forma(vertices, triangulos, corpo, translacao)
    })
    .ok_or_else(|| "a conta da forma não terminou".to_owned())?
}

/// O corpo tem registro `transform` (qualquer um).
fn tem_transform(documento: &SatDocument) -> bool {
    documento
        .records
        .iter()
        .any(|r| r.entity_type == "transform")
}

/// Os polígonos do CAD como triângulos. Polígono que não é triângulo é erro.
fn triangulos_da_malha(poligonos: &[Vec<usize>]) -> Result<Vec<[usize; 3]>, String> {
    poligonos
        .iter()
        .map(|p| match p.as_slice() {
            [a, b, c] => Ok([*a, *b, *c]),
            _ => Err("o CAD não devolveu a malha em triângulos".to_owned()),
        })
        .collect()
}

/// Superfícies das faces do corpo, na ordem F1, e quantos lumps o corpo tem.
struct FacesDoCorpo {
    superficies: Vec<SuperficieFace>,
    lumps: usize,
}

/// Superfícies das faces do corpo, na ordem da base (`crates/ocs_solid/src/acis/lift.rs`): lump, shell, face. Sem
/// registro repetido (laço). A cadeia vale sempre que não é vazia, mesmo se dá menos faces que o documento: as faces que
/// faltam não têm superfície, e os triângulos que não acham face vão para a extra `SemLeitor`. Cadeia vazia: a ordem dos
/// registros de face.
/// Matriz e escala são as do `placement`; a translação é zero (a malha do CAD vem sem ela).
fn faces_do_corpo(documento: &SatDocument, matriz: &[[f64; 3]; 3], escala: f64) -> FacesDoCorpo {
    let mut lumps = 0_usize;
    let mut cadeia: Vec<SatPointer> = Vec::new();
    let mut vistos_lump: HashSet<i32> = HashSet::new();
    for corpo in documento.bodies() {
        let mut ponteiro_lump = corpo.lump();
        while let Some(reg_lump) = resolve_nao_nulo(documento, ponteiro_lump) {
            if !vistos_lump.insert(reg_lump.index) {
                break;
            }
            let Some(lump) = SatLump::from_record(reg_lump) else {
                break;
            };
            lumps += 1;
            let mut vistos_shell: HashSet<i32> = HashSet::new();
            let mut ponteiro_shell = lump.shell();
            while let Some(reg_shell) = resolve_nao_nulo(documento, ponteiro_shell) {
                if !vistos_shell.insert(reg_shell.index) {
                    break;
                }
                let Some(shell) = SatShell::from_record(reg_shell) else {
                    break;
                };
                let mut vistos_face: HashSet<i32> = HashSet::new();
                let mut ponteiro_face = shell.face();
                while let Some(reg_face) = resolve_nao_nulo(documento, ponteiro_face) {
                    if !vistos_face.insert(reg_face.index) {
                        break;
                    }
                    let Some(face) = SatFace::from_record(reg_face) else {
                        break;
                    };
                    cadeia.push(face.surface());
                    ponteiro_face = face.next_face();
                }
                ponteiro_shell = shell.next_shell();
            }
            ponteiro_lump = lump.next_lump();
        }
    }
    let todas: Vec<SatPointer> = documento.faces().iter().map(|f| f.surface()).collect();
    let ordem = if cadeia.is_empty() { todas } else { cadeia };
    FacesDoCorpo {
        superficies: ordem
            .into_iter()
            .map(|p| superficie_da_face(documento, p, matriz, escala))
            .collect(),
        lumps,
    }
}

/// Registro apontado, se o ponteiro não é nulo e existe.
fn resolve_nao_nulo(documento: &SatDocument, ponteiro: SatPointer) -> Option<&SatRecord> {
    if ponteiro.is_null() {
        None
    } else {
        documento.resolve(ponteiro)
    }
}

/// Superfície de uma face, no sistema do desenho SEM a translação: o ponto gira e escala, a direção só gira, o
/// comprimento só escala (a spline: `x·w`, `y·w`, `z·w` giram e escalam, `w` não muda). Cone com razão diferente de 1,
/// spline sem `bspline`, tipo desconhecido ou registro que não lê viram `SemLeitor`.
fn superficie_da_face(
    documento: &SatDocument,
    ponteiro: SatPointer,
    matriz: &[[f64; 3]; 3],
    escala: f64,
) -> SuperficieFace {
    let Some(rec) = resolve_nao_nulo(documento, ponteiro) else {
        return SuperficieFace::SemLeitor;
    };
    let ponto = |p: (f64, f64, f64)| vezes(gira([p.0, p.1, p.2], matriz), escala);
    let direcao = |d: (f64, f64, f64)| gira([d.0, d.1, d.2], matriz);
    let tipo = rec.entity_type.as_str();
    if tipo == "plane-surface" {
        return SatPlaneSurface::from_record(rec).map_or(SuperficieFace::SemLeitor, |p| {
            SuperficieFace::Plano {
                ponto: ponto(p.root_point()),
                normal: direcao(p.normal()),
            }
        });
    }
    if tipo == "cone-surface" {
        return match SatConeSurface::from_record(rec) {
            Some(c) if (c.ratio() - 1.0).abs() > tol::SUPERFICIE_NULA => SuperficieFace::SemLeitor,
            Some(c) => {
                let (mx, my, mz) = c.major_axis();
                let (mut seno, mut cosseno) = (c.sin_half_angle(), c.cos_half_angle());
                if cosseno < 0.0 {
                    seno = -seno;
                    cosseno = -cosseno;
                }
                SuperficieFace::Cone {
                    centro: ponto(c.center()),
                    eixo: direcao(c.axis()),
                    raio: (mx * mx + my * my + mz * mz).sqrt() * escala,
                    seno_semi: seno,
                    cos_semi: cosseno,
                }
            }
            None => SuperficieFace::SemLeitor,
        };
    }
    if tipo == "sphere-surface" {
        return SatSphereSurface::from_record(rec).map_or(SuperficieFace::SemLeitor, |s| {
            SuperficieFace::Esfera {
                centro: ponto(s.center()),
                raio: s.radius().abs() * escala,
            }
        });
    }
    if tipo == "torus-surface" {
        return SatTorusSurface::from_record(rec).map_or(SuperficieFace::SemLeitor, |t| {
            SuperficieFace::Toro {
                centro: ponto(t.center()),
                normal: direcao(t.normal()),
                raio_maior: t.major_radius().abs() * escala,
                raio_menor: t.minor_radius().abs() * escala,
            }
        });
    }
    if tipo == "spline-surface" || tipo.ends_with("-spline-surface") {
        return SatSplineSurface::from_record(rec)
            .and_then(|s| s.bspline(documento))
            .map_or(SuperficieFace::SemLeitor, |b| {
                let pontos = b
                    .control_points
                    .iter()
                    .map(|&[x, y, z, w]| {
                        let g = vezes(gira([x, y, z], matriz), escala);
                        [g[0], g[1], g[2], w]
                    })
                    .collect();
                SuperficieFace::Spline(SplineRacional {
                    grau_u: b.degree_u,
                    grau_v: b.degree_v,
                    nu: b.control_count_u,
                    nv: b.control_count_v,
                    u_nos: b.u_knots,
                    v_nos: b.v_knots,
                    pontos,
                })
            });
    }
    SuperficieFace::SemLeitor
}

/// Vetor vezes escalar.
fn vezes(v: [f64; 3], k: f64) -> [f64; 3] {
    [v[0] * k, v[1] * k, v[2] * k]
}

/// Atribui a face de cada triângulo, mede a peça e recusa malha aberta ou face que se afasta da superfície. A translação
/// do sólido entra por último (a conta é feita na origem do CAD, como `faces_da_malha` pede).
fn montar_forma(
    vertices: Vec<[f64; 3]>,
    triangulos: Vec<[usize; 3]>,
    corpo: FacesDoCorpo,
    translacao: [f64; 3],
) -> Result<FormaExtraida, String> {
    // Antes de tudo: uma aresta em um número par maior que dois de triângulos são duas partes da peça que só se tocam
    // por ela. A recusa de malha aberta diria «não fechou», o que é falso. Número ímpar (3) é malha aberta.
    if arestas_com_mais_de_dois(&triangulos) > 0 {
        return Err(MENSAGEM_ARESTA_COMPARTILHADA.to_owned());
    }
    let conta =
        faces_da_malha(&vertices, &triangulos, corpo.superficies).map_err(|e| e.to_string())?;
    let malha = MalhaForma {
        vertices,
        triangulos,
        face_do_triangulo: conta.face_do_triangulo,
        superficies: conta.superficies,
    }
    .com_translacao(translacao);
    let peca = PecaForma::nova(&malha).map_err(|e| e.to_string())?;
    let abertas = peca.arestas_abertas();
    if abertas > 0 {
        return Err(format!(
            "o CAD não fechou a malha deste sólido ({abertas} arestas abertas); refaça o sólido ou gire-o um pouco e tente de novo"
        ));
    }
    if let Some((face, desvio)) = peca
        .desvio_das_faces_m()
        .iter()
        .enumerate()
        .find(|(_, d)| **d > tol::FACE_DA_MALHA_FOLGADA)
    {
        return Err(format!(
            "a face {face} do sólido se afasta {desvio:.6} m da superfície dela (acima de 1 mm); refaça o sólido ou gire-o um pouco e tente de novo"
        ));
    }
    let mut avisos = Vec::new();
    if corpo.lumps > 1 {
        avisos.push(format!(
            "este sólido tem {} partes separadas; se elas se encostam ou se atravessam, junte-as com UNION",
            corpo.lumps
        ));
    }
    let aproximadas = peca
        .faces_aproximadas()
        .iter()
        .enumerate()
        .filter(|(f, aprox)| **aprox && malha.face_do_triangulo.contains(f))
        .count();
    if aproximadas > 0 {
        avisos.push(aviso_de_aproximadas(aproximadas));
    }
    Ok(FormaExtraida { malha, avisos })
}

/// Mensagem de uma aresta que é de mais de duas faces (duas partes que se tocam só por ela).
const MENSAGEM_ARESTA_COMPARTILHADA: &str =
    "duas partes da peça se tocam só por uma aresta; una ou afaste as partes";

/// Quantas arestas (sem direção) são de um número par maior que dois de triângulos (duas partes que se tocam só por
/// elas). Aresta de número ímpar, como 3, é malha aberta e não entra aqui.
fn arestas_com_mais_de_dois(triangulos: &[[usize; 3]]) -> usize {
    let mut contagem: HashMap<(usize, usize), usize> = HashMap::new();
    for tri in triangulos {
        let [a, b, c] = *tri;
        for (x, y) in [(a, b), (b, c), (c, a)] {
            *contagem.entry((x.min(y), x.max(y))).or_insert(0) += 1;
        }
    }
    contagem.values().filter(|&&n| n > 2 && n % 2 == 0).count()
}

/// Aviso das faces curvas sem fórmula conhecida (a mesma frase na conta da forma e na leitura do registro).
pub(crate) fn aviso_de_aproximadas(quantas: usize) -> String {
    format!("{quantas} face(s) curva(s) sem fórmula conhecida: confira as linhas delas na prancha")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::FakeHost;
    use ocs_plugin_api::host::document::entities::acis::{SabWriter, SatDocument, SatRecord};
    use ocs_plugin_api::host::document::types::Vector3;

    /// SAT com uma face plana na origem (normal +Z) e a transformação dada, em texto.
    fn sat_com(rotacao: [[f64; 3]; 3], translacao: [f64; 3], escala: f64) -> String {
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        doc.add_transform(rotacao, translacao, escala);
        doc.to_sat_string()
    }

    fn solido_com(acis: AcisData) -> Solid3D {
        Solid3D {
            acis_data: acis,
            ..Default::default()
        }
    }

    const IDENTIDADE: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    /// Gira 90° em torno de Z: linhas (0,1,0), (-1,0,0), (0,0,1).
    const GIRO_90: [[f64; 3]; 3] = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

    #[test]
    fn sem_acis_nao_ha_planos() {
        assert!(ler_planos(&AcisData::new()).is_empty());
    }

    #[test]
    fn planos_sem_transformacao_saem_como_estao() {
        let acis = AcisData::from_sat(&sat_com(IDENTIDADE, [0.0; 3], 1.0));
        let planos = ler_planos(&acis);
        assert_eq!(planos.len(), 1);
        let p = &planos[0];
        assert!((p.ponto[0] - 1.0).abs() < 1e-12 && p.ponto[1].abs() < 1e-12);
        assert!((p.normal[2] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn plano_girado_90_e_transladado_fica_no_lugar_do_desenho() {
        // Ponto (1,0,0) com M = GIRO_90: (1,0,0)·M = (0,1,0); escala 2 e translação (650000; 7000000; 5).
        let acis = AcisData::from_sat(&sat_com(GIRO_90, [650_000.0, 7_000_000.0, 5.0], 2.0));
        let planos = ler_planos(&acis);
        assert_eq!(planos.len(), 1);
        let p = &planos[0];
        assert!((p.ponto[0] - 650_000.0).abs() < 1e-6);
        assert!((p.ponto[1] - 7_000_002.0).abs() < 1e-6);
        assert!((p.ponto[2] - 5.0).abs() < 1e-6);
        // Normal (0,0,1)·M = (0,0,1): só gira, não escala nem translada.
        assert!((p.normal[2] - 1.0).abs() < 1e-12 && p.normal[0].abs() < 1e-12);
    }

    #[test]
    fn sab_lido_da_mesma_forma_que_sat() {
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        doc.add_transform(GIRO_90, [10.0, 20.0, 0.0], 1.0);
        let bytes = SabWriter::write(&doc);
        let planos = ler_planos(&AcisData::from_sab(bytes));
        assert_eq!(planos.len(), 1);
        let p = &planos[0];
        assert!((p.ponto[0] - 10.0).abs() < 1e-6 && (p.ponto[1] - 21.0).abs() < 1e-6);
    }

    #[test]
    fn assinatura_muda_com_um_byte_e_repete_igual() {
        let a = solido_com(AcisData::from_sat("body 1 2"));
        let b = solido_com(AcisData::from_sat("body 1 2"));
        let c = solido_com(AcisData::from_sat("body 1 3"));
        assert_eq!(assinatura(&a), assinatura(&b));
        assert_ne!(assinatura(&a), assinatura(&c));
    }

    #[test]
    fn assinatura_olha_o_tipo_do_acis() {
        let texto = solido_com(AcisData::from_sat("abc"));
        let mut binario = AcisData::new();
        binario.is_binary = true;
        binario.sat_data = "abc".into();
        assert_ne!(assinatura(&texto), assinatura(&solido_com(binario)));
    }

    #[test]
    fn mensagem_do_comando_manda_ligar_scriptcommands() {
        let texto =
            mensagem_do_comando("running commands from a script is turned off, SCRIPTCOMMANDS");
        assert_eq!(
            texto,
            "o CAD não roda comandos de script: ligue SCRIPTCOMMANDS (digite SCRIPTCOMMANDS e 1)"
        );
        assert_eq!(mensagem_do_comando("outra coisa"), "outra coisa");
    }

    #[test]
    fn menos_zero_e_zero_dao_o_mesmo_numero_canonico() {
        assert_eq!(numero_canonico(-0.0), numero_canonico(0.0));
        assert_eq!(numero_canonico(-0.0), "0.000000000e0");
    }

    #[test]
    fn curvas_demais_recusa_com_o_limite_e_a_saida() {
        let muitos: Vec<Vec<usize>> = (0..MAX_TRIANGULOS_SOLIDO + 1)
            .map(|_| vec![0, 1, 2])
            .collect();
        let msg = curvas_demais(&muitos).expect("recusa");
        assert!(
            msg.starts_with(
                "o sólido tem curvas demais (100001 triângulos; o limite é 100000): divida-o"
            ),
            "{msg}"
        );
        assert!(
            msg.ends_with("aumente FACETERDEVSURFACE (por exemplo 0,01)"),
            "{msg}"
        );
        let cabe: Vec<Vec<usize>> = muitos.into_iter().take(MAX_TRIANGULOS_SOLIDO).collect();
        assert!(curvas_demais(&cabe).is_none(), "100000 triângulos cabem");
    }

    #[test]
    fn arestas_sem_par_conta_triangulo_aberto() {
        let aberto = vec![vec![0, 1, 2]];
        assert_eq!(arestas_sem_par(&aberto), 3);
        let fechado = vec![vec![0, 2, 1], vec![0, 1, 3], vec![0, 3, 2], vec![1, 2, 3]];
        assert_eq!(arestas_sem_par(&fechado), 0);
    }

    /// Malha de um cubo 1×1×1 com as faces em triângulos, orientada para fora, em `Mesh`.
    fn cubo_suavizado() -> ocs_plugin_api::host::document::entities::Mesh {
        let pontos = [
            (0.0, 0.0, 0.0),
            (1.0, 0.0, 0.0),
            (1.0, 1.0, 0.0),
            (0.0, 1.0, 0.0),
            (0.0, 0.0, 1.0),
            (1.0, 0.0, 1.0),
            (1.0, 1.0, 1.0),
            (0.0, 1.0, 1.0),
        ];
        let vertices: Vec<Vector3> = pontos
            .iter()
            .map(|&(x, y, z)| Vector3::new(x, y, z))
            .collect();
        let faces: Vec<Vec<usize>> = vec![
            vec![0, 2, 1],
            vec![0, 3, 2],
            vec![4, 5, 6],
            vec![4, 6, 7],
            vec![0, 1, 5],
            vec![0, 5, 4],
            vec![2, 3, 7],
            vec![2, 7, 6],
            vec![1, 2, 6],
            vec![1, 6, 5],
            vec![0, 4, 7],
            vec![0, 7, 3],
        ];
        ocs_plugin_api::host::document::entities::Mesh {
            vertices,
            faces: faces
                .into_iter()
                .map(|vertices| ocs_plugin_api::host::document::entities::MeshFace { vertices })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn extrai_caixa_com_a_malha_do_cad_e_nao_deixa_rastro() {
        let mut host = FakeHost::default();
        let original = Solid3D::default();
        let h = host.add_entity(EntityType::Solid3D(original));
        host.set_selection(&[h]).ok();
        host.malha_suavizada = Some(cubo_suavizado());
        let antes = host.doc.entities().count();
        let extraido = extrair(&mut host, h, true).expect("extração da caixa");
        assert!((extraido.volume_m3 - 1.0).abs() < 1e-9);
        assert_eq!(host.doc.entities().count(), antes);
        assert_eq!(host.selecao, vec![h]);
        assert!(host.doc.get_entity(h).is_some());
    }

    #[test]
    fn copia_recusada_diz_que_a_camada_esta_travada() {
        let mut host = FakeHost::default();
        let h = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        host.recusa_entidades = true;
        let erro = extrair(&mut host, h, true).err().unwrap_or_default();
        assert_eq!(erro, "a camada do sólido está travada; destrave a camada");
    }

    #[test]
    fn erro_no_meio_ainda_limpa_e_restaura_a_selecao() {
        let mut host = FakeHost::default();
        let h = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        host.set_selection(&[h]).ok();
        host.malha_suavizada = Some(cubo_suavizado());
        host.erro_suavizacao = Some("comando recusado".into());
        let antes = host.doc.entities().count();
        let erro = extrair(&mut host, h, true).err().unwrap_or_default();
        assert_eq!(erro, "comando recusado");
        assert_eq!(host.doc.entities().count(), antes);
        assert_eq!(host.selecao, vec![h]);
    }

    #[test]
    fn remocao_recusada_vira_erro() {
        let mut host = FakeHost::default();
        let h = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        host.set_selection(&[h]).ok();
        host.malha_suavizada = Some(cubo_suavizado());
        host.falha_remocao = true;
        let erro = extrair(&mut host, h, true).err().unwrap_or_default();
        assert!(erro.contains("recusou apagar"), "{erro}");
    }

    #[test]
    fn selecao_que_nao_volta_vira_erro() {
        let mut host = FakeHost::default();
        let h = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        host.set_selection(&[h]).ok();
        host.malha_suavizada = Some(cubo_suavizado());
        // A seleção de antes tem um handle que já não existe: a restauração é recusada.
        host.selecao = vec![Handle::new(999_999)];
        let erro = extrair(&mut host, h, true).err().unwrap_or_default();
        assert!(erro.contains("não restaurou a seleção"), "{erro}");
    }

    #[test]
    fn malha_aberta_pede_refazer_o_solido() {
        let mut host = FakeHost::default();
        let h = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        host.set_selection(&[h]).ok();
        let mut aberta = cubo_suavizado();
        aberta.faces.truncate(11);
        host.malha_suavizada = Some(aberta);
        let erro = extrair(&mut host, h, true).err().unwrap_or_default();
        assert!(
            erro.starts_with("o CAD não fechou a malha deste sólido (3 arestas sem par)"),
            "{erro}"
        );
        assert!(erro.ends_with("gire-o um pouco e tente de novo"));
    }

    #[test]
    fn extrair_recusa_malha_com_curvas_demais_antes_da_conta() {
        let mut host = FakeHost::default();
        let h = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        host.set_selection(&[h]).ok();
        // Pares [0,1,2] e [0,2,1] fecham a malha: 2 × 50001 = 100002 triângulos, acima do limite.
        let mut faces: Vec<ocs_plugin_api::host::document::entities::MeshFace> = Vec::new();
        for _ in 0..(MAX_TRIANGULOS_SOLIDO / 2 + 1) {
            faces.push(ocs_plugin_api::host::document::entities::MeshFace {
                vertices: vec![0, 1, 2],
            });
            faces.push(ocs_plugin_api::host::document::entities::MeshFace {
                vertices: vec![0, 2, 1],
            });
        }
        host.malha_suavizada = Some(ocs_plugin_api::host::document::entities::Mesh {
            vertices: vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
            ],
            faces,
            ..Default::default()
        });
        let erro = extrair(&mut host, h, true).err().unwrap_or_default();
        assert!(
            erro.starts_with("o sólido tem curvas demais (100002 triângulos; o limite é 100000)"),
            "{erro}"
        );
    }

    #[test]
    fn ler_planos_aplica_escala_e_translacao_em_cada_eixo() {
        // Ponto (2,3,4) com M = GIRO_90 vira (-3,2,4) (linha (2,3,4)·M); depois escala 2 e translação
        // (650000; 7000000; 5): (649994; 7000004; 13). Cada eixo tem componente não nula após o giro.
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([2.0, 3.0, 4.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        doc.add_transform(GIRO_90, [650_000.0, 7_000_000.0, 5.0], 2.0);
        let planos = ler_planos(&AcisData::from_sat(&doc.to_sat_string()));
        assert_eq!(planos.len(), 1);
        let p = planos[0].ponto;
        assert!(
            (p[0] - 649_994.0).abs() < 1e-6
                && (p[1] - 7_000_004.0).abs() < 1e-6
                && (p[2] - 13.0).abs() < 1e-6,
            "{p:?}"
        );
    }

    #[test]
    fn gira_multiplica_o_vetor_linha_pela_matriz() {
        let m = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]];
        assert_eq!(gira([0.0, 0.0, 1.0], &m), [7.0, 8.0, 9.0]);
        assert_eq!(gira([0.0, 1.0, 0.0], &m), [4.0, 5.0, 6.0]);
        assert_eq!(gira([1.0, 1.0, 1.0], &m), [12.0, 15.0, 18.0]);
    }

    #[test]
    fn normal_do_plano_acompanha_o_giro() {
        // Gira 90° em torno de X: (0,0,1)·M = (0,-1,0). A normal tem de girar com o corpo.
        const GIRO_X_90: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]];
        let planos = ler_planos(&AcisData::from_sat(&sat_com(GIRO_X_90, [0.0; 3], 1.0)));
        assert_eq!(planos.len(), 1);
        let n = planos[0].normal;
        assert!((n[1] + 1.0).abs() < 1e-9 && n[2].abs() < 1e-9, "{n:?}");
    }

    #[test]
    fn fnv1a_bate_com_vetores_conhecidos() {
        assert_eq!(fnv1a(b"a".iter().copied()), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(b"foobar".iter().copied()), 0x8594_4171_f739_67e8);
        assert_eq!(fnv1a(std::iter::empty()), 0xcbf2_9ce4_8422_2325);
    }

    /// SAT e SAB do mesmo corpo (o SAB feito pelo `SabWriter` a partir do mesmo documento) dão a mesma assinatura.
    #[test]
    fn sat_e_sab_do_mesmo_corpo_tem_a_mesma_assinatura() {
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([1.0, 0.0, 0.0], [0.0, 0.0, 3.0], [1.0, 0.0, 0.0]);
        doc.add_transform(IDENTIDADE, [650_000.0, 7_000_000.0, 0.0], 1.0);
        let sat = AcisData::from_sat(&doc.to_sat_string());
        let documento = sat.parse().expect("SAT de teste");
        let sab = AcisData::from_sab(SabWriter::write(&documento));
        assert!(sab.parse().is_some(), "SAB de teste");
        assert_eq!(assinatura(&solido_com(sat)), assinatura(&solido_com(sab)));
    }

    #[test]
    fn assinatura_olha_o_sab() {
        let mut a = solido_com(AcisData::from_sat("body 1 2"));
        let mut b = solido_com(AcisData::from_sat("body 1 2"));
        a.acis_data.sab_data = vec![1, 2, 3];
        b.acis_data.sab_data = vec![1, 2, 4];
        assert_ne!(assinatura(&a), assinatura(&b));
    }

    #[test]
    fn assinatura_olha_so_o_tipo_binario() {
        let mut texto = AcisData::new();
        texto.sat_data = "abc".into();
        let mut binario = texto.clone();
        binario.is_binary = true;
        assert_ne!(
            assinatura(&solido_com(texto)),
            assinatura(&solido_com(binario))
        );
    }

    #[test]
    fn sem_malha_do_cad_a_mensagem_conta_o_que_sobrou() {
        let mut host = FakeHost::default();
        host.add_entity(EntityType::Solid3D(Solid3D::default()));
        let h = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        host.set_selection(&[h]).ok();
        host.malha_suavizada = None;
        let erro = extrair(&mut host, h, true).err().unwrap_or_default();
        assert!(
            erro.contains("1 entidade(s) nova(s), nenhuma malha"),
            "{erro}"
        );
    }

    /// Translação de UTM (metros) para os testes de cópia e de malha.
    const TRANSLACAO_UTM: [f64; 3] = [650_000.0, 7_100_000.0, 412.5];

    /// Confere dois números com tolerância (sem `==` em float).
    fn perto(a: f64, b: f64, tolerancia: f64) -> bool {
        (a - b).abs() <= tolerancia
    }

    /// Corpo de teste: um plano em (1,0,0) com normal +Z e a transformação dada, ligada ao corpo (como o CAD grava).
    fn corpo(rotacao: [[f64; 3]; 3], translacao: [f64; 3], escala: f64) -> SatDocument {
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let indice = doc.add_transform(rotacao, translacao, escala);
        doc.records[0].tokens[3] = SatToken::Pointer(SatPointer::new(indice));
        doc
    }

    /// Translação (`placement`) de um ACIS que se lê.
    fn translacao_de(acis: &AcisData) -> [f64; 3] {
        acis.parse().expect("ACIS legível").placement().1
    }

    /// O mesmo corpo como ACIS de texto (SAT) e como binário (SAB, o que o desenho grava ao salvar).
    fn sat_e_sab(doc: &SatDocument) -> [AcisData; 2] {
        [
            AcisData::from_sat(&doc.to_sat_string()),
            AcisData::from_sab(SabWriter::write(doc)),
        ]
    }

    #[test]
    fn copia_entregue_ao_cad_sai_sem_translacao_em_sat_e_sab() {
        for acis in sat_e_sab(&corpo(GIRO_90, TRANSLACAO_UTM, 2.0)) {
            let original = solido_com(acis);
            let mut host = FakeHost {
                malha_suavizada: Some(cubo_suavizado()),
                ..Default::default()
            };
            copia_suavizada(&mut host, &original, &HashSet::new()).expect("cópia suavizada");
            let copia = host
                .solido_suavizado
                .clone()
                .expect("o CAD recebeu a cópia");
            let documento = copia.acis_data.parse().expect("cópia legível");
            let (matriz, translacao, escala) = documento.placement();
            for (linha, esperada) in matriz.iter().zip(GIRO_90.iter()) {
                for (v, e) in linha.iter().zip(esperada.iter()) {
                    assert!(perto(*v, *e, 1e-12), "{matriz:?}");
                }
            }
            assert!(
                translacao.iter().all(|v| perto(*v, 0.0, 1e-12)),
                "{translacao:?}"
            );
            assert!(perto(escala, 2.0, 1e-12), "{escala}");
            let planos_copia = ler_planos(&copia.acis_data);
            let planos_original = ler_planos(&original.acis_data);
            assert_eq!(planos_copia.len(), planos_original.len());
            for (c, o) in planos_copia.iter().zip(planos_original.iter()) {
                for eixo in 0..3 {
                    assert!(perto(
                        c.ponto[eixo],
                        o.ponto[eixo] - TRANSLACAO_UTM[eixo],
                        1e-6
                    ));
                    assert!(perto(c.normal[eixo], o.normal[eixo], 1e-6));
                }
            }
        }
    }

    #[test]
    fn vertices_da_malha_voltam_com_a_translacao_em_sat_e_sab() {
        for acis in sat_e_sab(&corpo(GIRO_90, TRANSLACAO_UTM, 2.0)) {
            let mut host = FakeHost {
                malha_suavizada: Some(cubo_suavizado()),
                ..Default::default()
            };
            let (vertices, poligonos) =
                copia_suavizada(&mut host, &solido_com(acis), &HashSet::new())
                    .expect("cópia suavizada");
            let v0 = vertices[0];
            let v6 = vertices[6];
            for eixo in 0..3 {
                assert!(perto(v0[eixo], TRANSLACAO_UTM[eixo], 1e-6), "{v0:?}");
            }
            assert!(
                perto(v6[0], 650_001.0, 1e-6)
                    && perto(v6[1], 7_100_001.0, 1e-6)
                    && perto(v6[2], 413.5, 1e-6),
                "{v6:?}"
            );
            let esperados: Vec<Vec<usize>> = cubo_suavizado()
                .faces
                .into_iter()
                .map(|f| f.vertices)
                .collect();
            assert_eq!(poligonos, esperados);
        }
    }

    #[test]
    fn original_fica_igual_depois_da_extracao_em_sat_e_sab() {
        for acis in sat_e_sab(&corpo(GIRO_90, TRANSLACAO_UTM, 2.0)) {
            let mut host = FakeHost::default();
            let h = host.add_entity(EntityType::Solid3D(solido_com(acis.clone())));
            host.set_selection(&[h]).ok();
            host.malha_suavizada = Some(cubo_suavizado());
            let entidades_antes = host.doc.entities().count();
            let assinatura_antes = assinatura(&solido_com(acis.clone()));
            // O resultado da conta não importa aqui: o que se confere é que o original não mudou.
            let _ = extrair(&mut host, h, true);
            let depois = host
                .doc
                .get_entity(h)
                .and_then(|e| match e {
                    EntityType::Solid3D(s) => Some(s.clone()),
                    _ => None,
                })
                .expect("o sólido original continua no desenho");
            assert_eq!(depois.acis_data, acis);
            assert_eq!(assinatura(&depois), assinatura_antes);
            assert_eq!(host.doc.entities().count(), entidades_antes);
            assert_eq!(host.selecao, vec![h]);
        }
    }

    #[test]
    fn malha_e_planos_do_cubo_casam_com_a_translacao_em_sat_e_sab() {
        // Seis planos do cubo 1×1×1 na origem, transladados por UTM (sem giro nem escala).
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        doc.add_plane_surface([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        doc.add_plane_surface([0.0, 0.0, 0.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let indice = doc.add_transform(IDENTIDADE, TRANSLACAO_UTM, 1.0);
        doc.records[0].tokens[3] = SatToken::Pointer(SatPointer::new(indice));
        for acis in sat_e_sab(&doc) {
            let mut host = FakeHost::default();
            let h = host.add_entity(EntityType::Solid3D(solido_com(acis)));
            host.set_selection(&[h]).ok();
            host.malha_suavizada = Some(cubo_suavizado());
            let extraido = extrair(&mut host, h, true).expect("extração do cubo com planos");
            assert!(
                perto(extraido.volume_m3, 1.0, 1e-6),
                "{}",
                extraido.volume_m3
            );
            let areas = extraido.areas;
            assert!(
                perto(areas.vertical, 4.0, 1e-6),
                "vertical {}",
                areas.vertical
            );
            assert!(perto(areas.topo, 1.0, 1e-6), "topo {}", areas.topo);
            assert!(perto(areas.fundo, 1.0, 1e-6), "fundo {}", areas.fundo);
            assert!(perto(areas.curva, 0.0, 1e-6), "curva {}", areas.curva);
            for v in &extraido.malha.vertices {
                for eixo in 0..3 {
                    let minimo = TRANSLACAO_UTM[eixo];
                    assert!(
                        v[eixo] >= minimo - 1e-6 && v[eixo] <= minimo + 1.0 + 1e-6,
                        "{v:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn translacao_nula_ou_sem_transformacao_nao_mexe_no_acis() {
        let mut com_giro = solido_com(AcisData::from_sat(
            &corpo(GIRO_90, [0.0; 3], 2.0).to_sat_string(),
        ));
        let antes = com_giro.acis_data.clone();
        let devolvida = zerar_translacao(&mut com_giro);
        assert!(devolvida.iter().all(|v| perto(*v, 0.0, 0.0)));
        assert_eq!(com_giro.acis_data, antes);

        let mut doc_sem_transform = SatDocument::new_body();
        doc_sem_transform.add_plane_surface([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let mut sem = solido_com(AcisData::from_sat(&doc_sem_transform.to_sat_string()));
        let antes_sem = sem.acis_data.clone();
        let devolvida_sem = zerar_translacao(&mut sem);
        assert!(devolvida_sem.iter().all(|v| perto(*v, 0.0, 0.0)));
        assert_eq!(sem.acis_data, antes_sem);
    }

    #[test]
    fn acis_ilegivel_nao_mexe_e_a_extracao_segue() {
        for ilegivel in [AcisData::new(), AcisData::from_sab(vec![1, 2, 3])] {
            let mut s = solido_com(ilegivel.clone());
            let devolvida = zerar_translacao(&mut s);
            assert!(devolvida.iter().all(|v| perto(*v, 0.0, 0.0)));
            assert_eq!(s.acis_data, ilegivel);
        }
        let mut host = FakeHost::default();
        let h = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        host.set_selection(&[h]).ok();
        host.malha_suavizada = Some(cubo_suavizado());
        let extraido = extrair(&mut host, h, true).expect("extração com ACIS vazio");
        assert!(perto(extraido.volume_m3, 1.0, 1e-6));
    }

    #[test]
    fn translacao_de_um_eixo_so_e_zerada_e_devolvida() {
        for t in [[0.0, 0.0, 5.0], [0.0, 5.0, 0.0], [5.0, 0.0, 0.0]] {
            let mut s = solido_com(AcisData::from_sat(
                &corpo(IDENTIDADE, t, 1.0).to_sat_string(),
            ));
            let devolvida = zerar_translacao(&mut s);
            assert!(
                devolvida
                    .iter()
                    .zip(t.iter())
                    .all(|(a, b)| perto(*a, *b, 1e-12)),
                "{devolvida:?}"
            );
            let documento = s.acis_data.parse().expect("cópia legível");
            let (_, translacao_nova, _) = documento.placement();
            assert!(
                translacao_nova.iter().all(|v| perto(*v, 0.0, 1e-12)),
                "{translacao_nova:?}"
            );
        }
    }

    #[test]
    fn recusa_de_malha_do_cad_vira_mensagem_e_o_desenho_volta_limpo() {
        let mensagem_cad = "MESHSMOOTH: No objects could be converted to a mesh.";
        assert_eq!(
            mensagem_do_comando(mensagem_cad),
            "o CAD não conseguiu transformar este sólido em malha; refaça o sólido e tente de novo"
        );
        let mut host = FakeHost::default();
        let h = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        host.set_selection(&[h]).ok();
        host.erro_suavizacao = Some(mensagem_cad.into());
        let antes = host.doc.entities().count();
        let erro = extrair(&mut host, h, true).err().unwrap_or_default();
        assert_eq!(
            erro,
            "o CAD não conseguiu transformar este sólido em malha; refaça o sólido e tente de novo"
        );
        assert!(host.solido_suavizado.is_some());
        assert_eq!(host.doc.entities().count(), antes);
        assert_eq!(host.selecao, vec![h]);
    }

    /// Dois números por eixo, dentro de `tolerancia` (sem `==` em float).
    fn perto_de(a: [f64; 3], b: [f64; 3], tolerancia: f64) -> bool {
        a.iter()
            .zip(b.iter())
            .all(|(x, y)| perto(*x, *y, tolerancia))
    }

    #[test]
    fn n1_copia_mantem_o_formato_do_acis() {
        let [sat, sab] = sat_e_sab(&corpo(GIRO_90, TRANSLACAO_UTM, 2.0));
        let mut binaria = solido_com(sab);
        let devolvida = zerar_translacao(&mut binaria);
        assert!(perto_de(devolvida, TRANSLACAO_UTM, 1e-12), "{devolvida:?}");
        assert!(binaria.acis_data.is_binary);
        assert!(!binaria.acis_data.sab_data.is_empty());
        assert!(binaria.acis_data.sat_data.is_empty());
        assert!(perto_de(translacao_de(&binaria.acis_data), [0.0; 3], 1e-12));

        let mut texto = solido_com(sat);
        let devolvida_sat = zerar_translacao(&mut texto);
        assert!(
            perto_de(devolvida_sat, TRANSLACAO_UTM, 1e-12),
            "{devolvida_sat:?}"
        );
        assert!(!texto.acis_data.is_binary);
        assert!(!texto.acis_data.sat_data.is_empty());
        assert!(texto.acis_data.sab_data.is_empty());
        assert!(perto_de(translacao_de(&texto.acis_data), [0.0; 3], 1e-12));
    }

    #[test]
    fn n2_hash_no_texto_so_sab_mantem_os_registros() {
        let mut doc = SatDocument::new_body();
        // Atributo com «#» no texto: o leitor de SAT corta o registro no «#»; o SAB lê o texto inteiro.
        let mut atributo = SatRecord::new(1, "name_attrib-gen-attrib");
        atributo
            .tokens
            .push(SatToken::String("Peca # tipo 3".into()));
        doc.records.insert(1, atributo);
        doc.add_plane_surface([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let indice = doc.add_transform(GIRO_90, TRANSLACAO_UTM, 2.0);
        doc.records[0].tokens[3] = SatToken::Pointer(SatPointer::new(indice));
        doc.header.num_records = doc.records.len();
        let registros = doc.records.len();
        let mut s = solido_com(AcisData::from_sab(SabWriter::write(&doc)));
        let devolvida = zerar_translacao(&mut s);
        assert!(perto_de(devolvida, TRANSLACAO_UTM, 1e-6), "{devolvida:?}");
        let depois = s.acis_data.parse().expect("SAB legível");
        assert_eq!(depois.records.len(), registros);
        // O SAB guarda o texto como bytes: um byte de tamanho (13) e depois o texto inteiro, com o «#».
        let texto_lido: Vec<u8> = match &depois.records[1].tokens[0] {
            SatToken::Sab { data, .. } => data.clone(),
            _ => Vec::new(),
        };
        assert_eq!(texto_lido.get(1..), Some(&b"Peca # tipo 3"[..]));
        assert!(perto_de(translacao_de(&s.acis_data), [0.0; 3], 1e-12));
        assert_eq!(ler_planos(&s.acis_data).len(), 1);
    }

    #[test]
    fn n3_transform_solto_nao_mexe_em_sat_e_sab() {
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        doc.add_transform(IDENTIDADE, [100.0, 200.0, 50.0], 1.0);
        for acis in sat_e_sab(&doc) {
            let antes = acis.clone();
            let mut s = solido_com(acis);
            let devolvida = zerar_translacao(&mut s);
            assert!(perto_de(devolvida, [0.0; 3], 0.0), "{devolvida:?}");
            assert_eq!(s.acis_data, antes);
        }
    }

    #[test]
    fn n4_dois_transforms_com_o_corpo_no_segundo_nao_mexe_em_sat_e_sab() {
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        doc.add_transform(IDENTIDADE, [100.0, 200.0, 50.0], 1.0);
        let segundo = doc.add_transform(GIRO_90, TRANSLACAO_UTM, 2.0);
        doc.records[0].tokens[3] = SatToken::Pointer(SatPointer::new(segundo));
        for acis in sat_e_sab(&doc) {
            let antes = acis.clone();
            let mut s = solido_com(acis);
            let devolvida = zerar_translacao(&mut s);
            assert!(perto_de(devolvida, [0.0; 3], 0.0), "{devolvida:?}");
            assert_eq!(s.acis_data, antes);
        }
    }

    #[test]
    fn n5_dois_corpos_nao_mexe_em_sat_e_sab() {
        let mut doc = corpo(GIRO_90, TRANSLACAO_UTM, 2.0);
        let mut outro_corpo = SatRecord::new(doc.records.len() as i32, "body");
        for _ in 0..4 {
            outro_corpo.tokens.push(SatToken::Pointer(SatPointer::NULL));
        }
        doc.records.push(outro_corpo);
        doc.header.num_records = doc.records.len();
        for acis in sat_e_sab(&doc) {
            let antes = acis.clone();
            let mut s = solido_com(acis);
            let devolvida = zerar_translacao(&mut s);
            assert!(perto_de(devolvida, [0.0; 3], 0.0), "{devolvida:?}");
            assert_eq!(s.acis_data, antes);
        }
    }

    #[test]
    fn n6_translacao_negativa_com_decimais_volta_nos_oito_vertices() {
        let t = [-650_000.123, 7_100_000.457, -12.345];
        for acis in sat_e_sab(&corpo(GIRO_90, t, 2.0)) {
            let mut host = FakeHost {
                malha_suavizada: Some(cubo_suavizado()),
                ..Default::default()
            };
            let (vertices, _) = copia_suavizada(&mut host, &solido_com(acis), &HashSet::new())
                .expect("cópia suavizada");
            let cubo: Vec<[f64; 3]> = cubo_suavizado()
                .vertices
                .iter()
                .map(|p| [p.x, p.y, p.z])
                .collect();
            assert_eq!(vertices.len(), cubo.len());
            for (v, c) in vertices.iter().zip(cubo.iter()) {
                let esperado = [c[0] + t[0], c[1] + t[1], c[2] + t[2]];
                assert!(perto_de(*v, esperado, 1e-6), "{v:?} != {esperado:?}");
            }
        }
    }

    #[test]
    fn n7_translacao_negativa_sozinha_e_zerada() {
        let t = [0.0, -0.25, 0.0];
        for acis in sat_e_sab(&corpo(IDENTIDADE, t, 1.0)) {
            let mut s = solido_com(acis);
            let devolvida = zerar_translacao(&mut s);
            assert!(perto_de(devolvida, t, 1e-12), "{devolvida:?}");
            assert!(perto_de(translacao_de(&s.acis_data), [0.0; 3], 1e-12));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
pub(crate) mod testes_forma {
    use super::*;
    use crate::teste_host::FakeHost;
    use ocs_plugin_api::host::document::entities::acis::{Sense, Sidedness};
    use ocs_plugin_api::host::document::types::Vector3;

    /// Planos da caixa de 1 m (fundo, topo, frente, trás, esquerda, direita), com normais para fora.
    const PLANOS: [([f64; 3], [f64; 3]); 6] = [
        ([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        ([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
        ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
    ];

    /// Plano da face 4 da caixa (esquerda, x = 0), como sai da cadeia.
    const PLANOS_DA_CADEIA_4: SuperficieFace = SuperficieFace::Plano {
        ponto: [0.0, 0.0, 0.0],
        normal: [-1.0, 0.0, 0.0],
    };

    const GIRO_90: [[f64; 3]; 3] = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    const IDENTIDADE: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    /// Caixa como ACIS: uma face por plano, na cadeia dada por `grupos` (cada grupo é um lump com a cadeia de faces
    /// dele). Os registros de face ficam na ordem dos planos, para que a cadeia possa sair fora dessa ordem.
    pub(crate) fn caixa_sat(grupos: &[Vec<usize>]) -> SatDocument {
        let mut doc = SatDocument::new_body();
        let superficies: Vec<i32> = PLANOS
            .iter()
            .map(|(p, n)| doc.add_plane_surface(*p, *n, [1.0, 0.0, 0.0]))
            .collect();
        let faces: Vec<i32> = superficies
            .iter()
            .map(|&s| {
                doc.add_face(
                    SatPointer::NULL,
                    SatPointer::NULL,
                    SatPointer::NULL,
                    SatPointer::new(s),
                    Sense::Forward,
                    Sidedness::Single,
                )
            })
            .collect();
        let mut lumps: Vec<i32> = Vec::new();
        for grupo in grupos {
            for (i, &k) in grupo.iter().enumerate() {
                let prox = grupo
                    .get(i + 1)
                    .map_or(SatPointer::NULL, |&j| SatPointer::new(faces[j]));
                doc.records[faces[k] as usize].tokens[1] = SatToken::Pointer(prox);
            }
            let primeira = faces[grupo[0]];
            let shell = doc.add_shell(SatPointer::new(primeira), SatPointer::NULL);
            let lump = doc.add_lump(SatPointer::new(shell), SatPointer::new(0));
            doc.records[shell as usize].tokens[5] = SatToken::Pointer(SatPointer::new(lump));
            lumps.push(lump);
        }
        doc.records[0].tokens[1] = SatToken::Pointer(SatPointer::new(lumps[0]));
        for par in lumps.windows(2) {
            doc.records[par[0] as usize].tokens[1] = SatToken::Pointer(SatPointer::new(par[1]));
        }
        doc
    }

    /// Cadeia em ordem, um lump só.
    pub(crate) fn caixa_em_ordem() -> SatDocument {
        caixa_sat(&[vec![0, 1, 2, 3, 4, 5]])
    }

    /// Sólido na base (um `Solid3D` com o ACIS do documento) e o host de teste com o cubo suavizado do CAD.
    pub(crate) fn host_com(doc: &SatDocument) -> (FakeHost, Handle) {
        let mut host = FakeHost::default();
        let solido = Solid3D {
            acis_data: AcisData::from_sat(&doc.to_sat_string()),
            ..Default::default()
        };
        let h = host.add_entity(EntityType::Solid3D(solido));
        host.set_selection(&[h]).ok();
        host.malha_suavizada = Some(cubo_suavizado_forma());
        (host, h)
    }

    /// O cubo de 1 m do CAD (mesmos triângulos de `cubo_suavizado`, com vértices soldados).
    pub(crate) fn cubo_suavizado_forma() -> ocs_plugin_api::host::document::entities::Mesh {
        let pontos = [
            (0.0, 0.0, 0.0),
            (1.0, 0.0, 0.0),
            (1.0, 1.0, 0.0),
            (0.0, 1.0, 0.0),
            (0.0, 0.0, 1.0),
            (1.0, 0.0, 1.0),
            (1.0, 1.0, 1.0),
            (0.0, 1.0, 1.0),
        ];
        let vertices: Vec<Vector3> = pontos
            .iter()
            .map(|&(x, y, z)| Vector3::new(x, y, z))
            .collect();
        let faces: Vec<Vec<usize>> = vec![
            vec![0, 2, 1],
            vec![0, 3, 2],
            vec![4, 5, 6],
            vec![4, 6, 7],
            vec![0, 1, 5],
            vec![0, 5, 4],
            vec![2, 3, 7],
            vec![2, 7, 6],
            vec![1, 2, 6],
            vec![1, 6, 5],
            vec![0, 4, 7],
            vec![0, 7, 3],
        ];
        ocs_plugin_api::host::document::entities::Mesh {
            vertices,
            faces: faces
                .into_iter()
                .map(|vertices| ocs_plugin_api::host::document::entities::MeshFace { vertices })
                .collect(),
            ..Default::default()
        }
    }

    fn chamadas_de_faceter(host: &FakeHost) -> Vec<String> {
        host.comandos
            .iter()
            .filter_map(|c| match c {
                CommandRequest::RunQuiet { line } if line.starts_with("FACETERMESHTYPE") => {
                    Some(line.clone())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn forma_da_caixa_tem_as_seis_faces_e_nenhum_aviso() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        let forma = extrair_forma(&mut host, h).expect("forma da caixa");
        assert_eq!(forma.malha.superficies.len(), 6, "seis faces, sem extra");
        assert_eq!(forma.malha.triangulos.len(), 12);
        assert!(forma.avisos.is_empty(), "{:?}", forma.avisos);
        assert_eq!(
            host.doc.entities().count(),
            1,
            "a cópia e a malha foram apagadas"
        );
    }

    #[test]
    fn faceter_volta_ao_valor_de_antes_e_roda_em_2() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.facetermeshtype = 1;
        extrair_forma(&mut host, h).expect("forma");
        assert_eq!(host.faceter_na_suavizacao, vec![2]);
        assert_eq!(host.facetermeshtype, 1, "volta ao valor de antes");
        assert_eq!(
            chamadas_de_faceter(&host),
            vec!["FACETERMESHTYPE 2", "FACETERMESHTYPE 1"]
        );
    }

    #[test]
    fn selecao_posta_depois_do_meshoptions_chega_ao_meshsmooth() {
        // O CAD limpa a seleção ao abrir o MESHOPTIONS: a cópia tem de ser selecionada depois de ler o valor.
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.facetermeshtype = 1;
        let forma =
            extrair_forma(&mut host, h).expect("forma com a seleção limpa pelo MESHOPTIONS");
        assert_eq!(forma.malha.superficies.len(), 6);
        assert_eq!(host.faceter_na_suavizacao, vec![2]);
        assert_eq!(host.facetermeshtype, 1, "volta ao valor de antes");
        assert_eq!(
            host.doc.entities().count(),
            1,
            "a cópia e a malha foram apagadas"
        );
    }

    #[test]
    fn faceter_que_ja_era_2_nao_e_mexido() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.facetermeshtype = 2;
        extrair_forma(&mut host, h).expect("forma");
        assert_eq!(host.faceter_na_suavizacao, vec![2]);
        assert!(chamadas_de_faceter(&host).is_empty());
        assert_eq!(host.facetermeshtype, 2);
    }

    #[test]
    fn faceter_volta_a_zero_mesmo_com_erro_no_meshsmooth() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.erro_suavizacao = Some("falha simulada".to_owned());
        assert!(extrair_forma(&mut host, h).is_err());
        assert_eq!(host.facetermeshtype, 0);
        assert_eq!(
            chamadas_de_faceter(&host),
            vec!["FACETERMESHTYPE 2", "FACETERMESHTYPE 0"]
        );
        assert_eq!(host.doc.entities().count(), 1, "a limpeza rodou");
    }

    #[test]
    fn corpo_com_transform_que_nao_usa_recusa_com_a_mensagem() {
        let mut doc = caixa_em_ordem();
        doc.add_transform(IDENTIDADE, [1.0, 2.0, 3.0], 1.0);
        let (mut host, h) = host_com(&doc);
        let erro = extrair_forma(&mut host, h).expect_err("posição ilegível");
        assert!(erro.contains("mova-o um pouco com MOVE"), "{erro}");
    }

    #[test]
    fn comando_ativo_recusa_a_leitura_sem_cancelar_e_sem_mexer_no_faceter() {
        // Um LINE com um ponto está aberto: a leitura não o cancela e não troca o FACETERMESHTYPE do usuário.
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.facetermeshtype = 1;
        host.comando_ativo = true;
        let erro = extrair_forma(&mut host, h).expect_err("comando ativo");
        assert!(
            erro.contains("há um comando em andamento; termine ou cancele e rode de novo"),
            "{erro}"
        );
        assert!(
            !host
                .comandos
                .iter()
                .any(|c| matches!(c, CommandRequest::Cancel)),
            "não cancela o comando do usuário"
        );
        assert!(
            chamadas_de_faceter(&host).is_empty(),
            "não mexe no FACETERMESHTYPE"
        );
        assert_eq!(host.facetermeshtype, 1);
        assert!(host.comando_ativo, "o comando do usuário segue ativo");
        assert_eq!(host.doc.entities().count(), 1, "a cópia foi apagada");
    }

    #[test]
    fn cancelar_o_meshoptions_nao_pede_parada_ao_plugin() {
        // Na tela, `CommandRequest::Cancel` com um comando do plugin rodando vira pedido de parada e o MESHOPTIONS
        // fica aberto (o próximo comando seria recusado). O cancelamento tem de fechar o MESHOPTIONS sem isso.
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.facetermeshtype = 1;
        extrair_forma(&mut host, h).expect("forma");
        assert_eq!(host.pedidos_de_parada, 0, "nenhum pedido de parada");
        assert!(!host.meshoptions_aberto, "o MESHOPTIONS foi fechado");
        assert!(
            !host
                .comandos
                .iter()
                .any(|c| matches!(c, CommandRequest::Cancel)),
            "o cancelamento não usa CommandRequest::Cancel"
        );
        assert!(
            host.eventos.iter().any(|e| e == "execute_command:CANCEL"),
            "{:?}",
            host.eventos
        );
    }

    #[test]
    fn cancelamento_que_nao_fecha_o_comando_da_erro_claro() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.facetermeshtype = 1;
        host.cancel_nao_fecha = true;
        let erro = extrair_forma(&mut host, h).expect_err("o comando ficou aberto");
        assert!(erro.contains("não fechou"), "{erro}");
        assert!(erro.contains("à mão"), "{erro}");
        assert_eq!(host.facetermeshtype, 1, "o valor de antes é mantido");
    }

    #[test]
    fn enter_recusado_por_outro_motivo_nao_conta_como_comando_fechado() {
        // Só «no command is waiting for input» prova que o comando fechou.
        let mut host = FakeHost {
            comandos_desligados: true,
            ..FakeHost::default()
        };
        let erro = cancelar_comando(&mut host).expect_err("não se sabe se fechou");
        assert!(erro.contains("ligue SCRIPTCOMMANDS"), "{erro}");
    }

    #[test]
    fn scriptcommands_desligado_manda_ligar_e_nao_fala_de_comando_em_andamento() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.facetermeshtype = 1;
        host.comandos_desligados = true;
        let erro = extrair_forma(&mut host, h).expect_err("comandos de script desligados");
        assert!(erro.contains("ligue SCRIPTCOMMANDS"), "{erro}");
        assert!(!erro.contains("comando em andamento"), "{erro}");
        assert_eq!(host.doc.entities().count(), 1, "a cópia foi apagada");
    }

    #[test]
    fn restauracao_recusada_sozinha_tambem_diz_que_o_faceter_ficou_em_2() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.facetermeshtype = 1;
        host.recusa_faceter_em = Some(1);
        let erro = extrair_forma(&mut host, h).expect_err("só a restauração falha");
        assert!(
            erro.contains("volte com o comando FACETERMESHTYPE 1"),
            "{erro}"
        );
        assert_eq!(host.doc.entities().count(), 1, "a limpeza rodou");
    }

    #[test]
    fn ajuste_e_restauracao_recusados_nao_dizem_que_ficou_em_2() {
        // O CAD recusa tudo depois do `MESHOPTIONS`: o valor nunca saiu de 1.
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.facetermeshtype = 1;
        host.recusa_todo_faceter = true;
        let erro = extrair_forma(&mut host, h).expect_err("ajuste recusado");
        assert!(!erro.contains("ficou em 2"), "{erro}");
        assert_eq!(host.facetermeshtype, 1);
    }

    #[test]
    fn meshsmooth_que_pede_entrada_e_cancelado_e_o_faceter_volta() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.suavizacao_pede_entrada = true;
        host.facetermeshtype = 1;
        let erro = extrair_forma(&mut host, h).expect_err("MESHSMOOTH pede entrada");
        assert!(erro.contains("foi cancelado"), "{erro}");
        assert!(
            !host.comando_ativo,
            "o comando que pede entrada foi cancelado"
        );
        assert_eq!(host.facetermeshtype, 1, "volta ao valor de antes");
        assert_eq!(
            chamadas_de_faceter(&host),
            vec!["FACETERMESHTYPE 2", "FACETERMESHTYPE 1"]
        );
    }

    #[test]
    fn restauracao_recusada_junto_com_erro_diz_que_o_faceter_ficou_em_2() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.facetermeshtype = 1;
        host.erro_suavizacao = Some("falha simulada".to_owned());
        host.recusa_faceter_em = Some(1);
        let erro = extrair_forma(&mut host, h).expect_err("falha dupla");
        assert!(erro.contains("falha simulada"), "{erro}");
        assert!(
            erro.contains("o FACETERMESHTYPE ficou em 2, volte com o comando FACETERMESHTYPE 1"),
            "{erro}"
        );
    }

    #[test]
    fn padrao_do_host_limpa_a_selecao_no_meshoptions_como_o_cad() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        host.set_selection(&[h]).expect("seleção");
        host.run_command(CommandRequest::Start {
            name: "MESHOPTIONS".into(),
        })
        .expect("abre o MESHOPTIONS");
        assert!(host.selection().is_empty(), "o MESHOPTIONS zera a seleção");
    }

    #[test]
    fn aresta_com_quatro_triangulos_tem_mensagem_propria() {
        // Quatro triângulos na mesma aresta (0-1): duas partes da peça que se tocam só por ela.
        let vertices = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
        ];
        let triangulos = vec![[0, 1, 2], [0, 1, 3], [0, 1, 4], [0, 1, 5]];
        let corpo = FacesDoCorpo {
            superficies: vec![SuperficieFace::SemLeitor; 4],
            lumps: 2,
        };
        let erro =
            montar_forma(vertices, triangulos, corpo, [0.0; 3]).expect_err("quatro na aresta");
        assert_eq!(
            erro,
            "duas partes da peça se tocam só por uma aresta; una ou afaste as partes"
        );
    }

    #[test]
    fn aresta_de_tres_triangulos_e_malha_aberta_e_nao_duas_partes() {
        // Três triângulos na mesma aresta (0-1) é número ímpar: malha aberta, não duas partes que se tocam.
        let triangulos = vec![[0, 1, 2], [0, 1, 3], [0, 1, 4]];
        assert_eq!(arestas_com_mais_de_dois(&triangulos), 0);
        let quatro = vec![[0, 1, 2], [0, 1, 3], [0, 1, 4], [0, 1, 5]];
        assert_eq!(arestas_com_mais_de_dois(&quatro), 1);
    }

    #[test]
    fn translacao_diferente_de_zero_chega_ate_o_fim_da_extracao() {
        // Corpo com `transform` de translação (UTM): a malha e as superfícies voltam para o lugar do sólido.
        const TRANSLACAO: [f64; 3] = [650_000.0, 7_100_000.0, 412.5];
        let mut doc = caixa_em_ordem();
        let indice = doc.add_transform(IDENTIDADE, TRANSLACAO, 1.0);
        doc.records[0].tokens[3] = SatToken::Pointer(SatPointer::new(indice));
        let (mut host, h) = host_com(&doc);
        let forma = extrair_forma(&mut host, h).expect("forma com translação");
        let perto = |a: f64, b: f64| (a - b).abs() <= tol::COMPRIMENTO;
        for (v, local) in forma
            .malha
            .vertices
            .iter()
            .zip(cubo_suavizado_forma().vertices.iter())
        {
            assert!(perto(v[0], local.x + TRANSLACAO[0]), "{v:?}");
            assert!(perto(v[1], local.y + TRANSLACAO[1]), "{v:?}");
            assert!(perto(v[2], local.z + TRANSLACAO[2]), "{v:?}");
        }
        for (s, (ponto, normal)) in forma.malha.superficies.iter().zip(PLANOS.iter()) {
            let SuperficieFace::Plano {
                ponto: p,
                normal: n,
            } = s
            else {
                panic!("a caixa tem planos: {s:?}");
            };
            for eixo in 0..3 {
                assert!(perto(p[eixo], ponto[eixo] + TRANSLACAO[eixo]), "{p:?}");
                assert!(perto(n[eixo], normal[eixo]), "{n:?}");
            }
        }
        let peca = PecaForma::nova(&forma.malha).expect("peça");
        assert_eq!(peca.arestas_vivas(), 12, "as arestas da caixa");
    }

    #[test]
    fn malha_aberta_recusada_ainda_devolve_o_faceter() {
        let (mut host, h) = host_com(&caixa_em_ordem());
        let mut aberta = cubo_suavizado_forma();
        aberta.faces.pop();
        host.malha_suavizada = Some(aberta);
        host.facetermeshtype = 1;
        assert!(extrair_forma(&mut host, h).is_err());
        assert_eq!(host.facetermeshtype, 1, "volta ao valor de antes");
        assert_eq!(
            chamadas_de_faceter(&host),
            vec!["FACETERMESHTYPE 2", "FACETERMESHTYPE 1"]
        );
        assert_eq!(host.doc.entities().count(), 1, "a limpeza rodou");
    }

    #[test]
    fn vertice_a_exatamente_um_milimetro_da_face_ainda_passa() {
        // Tetraedro fechado (orientado para fora): o vértice C está a exatamente 0,001 m do fundo (z = 0). Cabe com a
        // folga de 1 mm e o desvio da face é exatamente o limite: não passa de 1 mm, então não é recusado.
        let vertices = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.001],
            [0.0, 0.0, 1.0],
        ];
        let triangulos = vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
        let plano = |ponto: [f64; 3], normal: [f64; 3]| SuperficieFace::Plano { ponto, normal };
        let corpo = FacesDoCorpo {
            superficies: vec![
                plano([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
                plano([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
                plano([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
                plano([1.0, 0.0, 0.0], [1.0, 0.999, 1.0]),
            ],
            lumps: 1,
        };
        let forma = montar_forma(vertices, triangulos, corpo, [0.0; 3]).expect("0,001 m cabe");
        assert_eq!(forma.malha.face_do_triangulo, vec![0, 1, 2, 3]);
    }

    #[test]
    fn ordem_da_cadeia_de_faces_vale_e_nao_a_dos_registros() {
        let (mut host, h) = host_com(&caixa_sat(&[vec![5, 4, 3, 2, 1, 0]]));
        let forma = extrair_forma(&mut host, h).expect("forma");
        assert_eq!(
            forma.malha.superficies[0],
            SuperficieFace::Plano {
                ponto: [1.0, 0.0, 0.0],
                normal: [1.0, 0.0, 0.0],
            },
            "a primeira face da cadeia é a do plano x = 1"
        );
    }

    #[test]
    fn cadeia_mais_curta_que_o_documento_vale_a_cadeia_e_o_resto_vai_para_a_extra() {
        // A cadeia deixa de fora a face do último plano: vale a cadeia (cinco faces), e os triângulos que não acham
        // face vão para a extra `SemLeitor` no fim (seis superfícies no total).
        let (mut host, h) = host_com(&caixa_sat(&[vec![0, 1, 2, 3, 4]]));
        let forma = extrair_forma(&mut host, h).expect("forma");
        assert_eq!(forma.malha.superficies.len(), 6);
        assert_eq!(
            forma.malha.superficies[5],
            SuperficieFace::SemLeitor,
            "a extra fica no fim"
        );
        assert_eq!(
            forma.malha.superficies[4], PLANOS_DA_CADEIA_4,
            "a cadeia, na ordem dela"
        );
        assert!(
            forma.malha.face_do_triangulo.contains(&5),
            "a extra recebe triângulos"
        );
    }

    #[test]
    fn dois_lumps_dao_o_aviso_de_partes() {
        let (mut host, h) = host_com(&caixa_sat(&[vec![0, 1, 2], vec![3, 4, 5]]));
        let forma = extrair_forma(&mut host, h).expect("forma");
        assert!(
            forma
                .avisos
                .iter()
                .any(|a| a.contains("2 partes separadas")),
            "{:?}",
            forma.avisos
        );
    }

    #[test]
    fn superficies_com_giro_escala_e_sem_translacao_batem_com_a_conta() {
        let mut doc = SatDocument::new_body();
        let plano = doc.add_plane_surface([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let esfera = doc.add_sphere_surface([1.0, 0.0, 0.0], 1.0, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let toro =
            doc.add_torus_surface([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 2.0, 0.5, [1.0, 0.0, 0.0]);
        let cone = doc.add_cone_surface(
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            1.0,
            1.0,
            0.0,
        );
        let ptr = |i: i32| SatPointer::new(i);
        let (m, e) = (GIRO_90, 2.0);
        assert_eq!(
            superficie_da_face(&doc, ptr(plano), &m, e),
            SuperficieFace::Plano {
                ponto: [0.0, 2.0, 0.0],
                normal: [0.0, 0.0, 1.0],
            }
        );
        assert_eq!(
            superficie_da_face(&doc, ptr(esfera), &m, e),
            SuperficieFace::Esfera {
                centro: [0.0, 2.0, 0.0],
                raio: 2.0,
            }
        );
        assert_eq!(
            superficie_da_face(&doc, ptr(toro), &m, e),
            SuperficieFace::Toro {
                centro: [0.0, 2.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                raio_maior: 4.0,
                raio_menor: 1.0,
            }
        );
        assert_eq!(
            superficie_da_face(&doc, ptr(cone), &m, e),
            SuperficieFace::Cone {
                centro: [0.0, 2.0, 0.0],
                eixo: [0.0, 0.0, 1.0],
                raio: 2.0,
                seno_semi: 0.0,
                cos_semi: 1.0,
            }
        );
    }

    #[test]
    fn cone_com_razao_diferente_de_1_e_sem_leitor() {
        let mut doc = SatDocument::new_body();
        let cone = doc.add_cone_surface(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            2.0,
            1.0,
            0.0,
        );
        assert_eq!(
            superficie_da_face(&doc, SatPointer::new(cone), &IDENTIDADE, 1.0),
            SuperficieFace::SemLeitor
        );
    }

    #[test]
    fn ponteiro_nulo_ou_que_nao_existe_e_sem_leitor() {
        let doc = SatDocument::new_body();
        assert_eq!(
            superficie_da_face(&doc, SatPointer::NULL, &IDENTIDADE, 1.0),
            SuperficieFace::SemLeitor
        );
        assert_eq!(
            superficie_da_face(&doc, SatPointer::new(999), &IDENTIDADE, 1.0),
            SuperficieFace::SemLeitor
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_superficies {
    use super::*;
    use crate::concreto_solido::testes_forma::caixa_em_ordem;
    use ocs_plugin_api::host::document::entities::acis::SatDocument;

    const IDENTIDADE: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    /// Vetor linha vezes matriz, escrito à mão (conta à parte): `v · m`, coluna a coluna.
    fn vezes_matriz(v: [f64; 3], m: [[f64; 3]; 3]) -> [f64; 3] {
        [
            v[0] * m[0][0] + v[1] * m[1][0] + v[2] * m[2][0],
            v[0] * m[0][1] + v[1] * m[1][1] + v[2] * m[2][1],
            v[0] * m[0][2] + v[1] * m[1][2] + v[2] * m[2][2],
        ]
    }

    /// Produto de duas matrizes 3x3, escrito à mão (conta à parte): `a · b`.
    fn produto_de(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
        let mut r = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                r[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
            }
        }
        r
    }

    /// Giro de 30° em torno de Z, depois de 40° em torno de X (matriz composta, não múltipla de 90°).
    fn giro_composto() -> [[f64; 3]; 3] {
        let (c1, s1) = (30.0_f64.to_radians().cos(), 30.0_f64.to_radians().sin());
        let (c2, s2) = (40.0_f64.to_radians().cos(), 40.0_f64.to_radians().sin());
        let rz = [[c1, s1, 0.0], [-s1, c1, 0.0], [0.0, 0.0, 1.0]];
        let rx = [[1.0, 0.0, 0.0], [0.0, c2, s2], [0.0, -s2, c2]];
        produto_de(rz, rx)
    }

    fn perto3(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    #[test]
    fn plano_cone_e_esfera_com_giro_composto_e_escala_2() {
        let m = giro_composto();
        let e = 2.0;
        let mut doc = SatDocument::new_body();
        let plano = doc.add_plane_surface([1.0, 2.0, 3.0], [0.5, -1.0, 2.0], [1.0, 0.0, 0.0]);
        let cone = doc.add_cone_surface(
            [1.0, -2.0, 0.5],
            [0.0, 1.0, 0.0],
            [2.0, 1.0, 3.0],
            1.0,
            0.8,
            0.6,
        );
        let esfera =
            doc.add_sphere_surface([-1.0, 0.5, 2.0], 1.5, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        match superficie_da_face(&doc, SatPointer::new(plano), &m, e) {
            SuperficieFace::Plano { ponto, normal } => {
                let esperado_ponto = vezes_matriz([1.0, 2.0, 3.0], m).map(|x| x * e);
                assert!(
                    perto3(ponto, esperado_ponto),
                    "ponto {ponto:?} vs {esperado_ponto:?}"
                );
                assert!(
                    perto3(normal, vezes_matriz([0.5, -1.0, 2.0], m)),
                    "normal {normal:?}"
                );
            }
            outra => panic!("plano virou {outra:?}"),
        }
        match superficie_da_face(&doc, SatPointer::new(cone), &m, e) {
            SuperficieFace::Cone {
                centro,
                eixo,
                raio,
                seno_semi,
                cos_semi,
            } => {
                assert!(perto3(
                    centro,
                    vezes_matriz([1.0, -2.0, 0.5], m).map(|x| x * e)
                ));
                assert!(
                    perto3(eixo, vezes_matriz([0.0, 1.0, 0.0], m)),
                    "eixo {eixo:?}"
                );
                // Raio = |eixo maior| · escala: |(2, 1, 3)| = √14, vezes 2 (o giro não entra no raio). Eixo com as três
                // coordenadas diferentes de 1 e de 2, para que trocar `*` por `/` ou `+` mude a soma.
                assert!((raio - 2.0 * 14.0_f64.sqrt()).abs() < 1e-9, "raio {raio}");
                assert!((seno_semi - 0.6).abs() < 1e-12 && (cos_semi - 0.8).abs() < 1e-12);
            }
            outra => panic!("cone virou {outra:?}"),
        }
        match superficie_da_face(&doc, SatPointer::new(esfera), &m, e) {
            SuperficieFace::Esfera { centro, raio } => {
                assert!(perto3(
                    centro,
                    vezes_matriz([-1.0, 0.5, 2.0], m).map(|x| x * e)
                ));
                assert!((raio - 3.0).abs() < 1e-9, "raio {raio}");
            }
            outra => panic!("esfera virou {outra:?}"),
        }
    }

    #[test]
    fn toro_com_escala_3_separa_raio_maior_de_escala_mais_raio() {
        // Raio maior 2 com escala 3: 6 (não 2 + 3). Raio menor 0,5 com escala 3: 1,5.
        let mut doc = SatDocument::new_body();
        let toro =
            doc.add_torus_surface([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 2.0, 0.5, [1.0, 0.0, 0.0]);
        match superficie_da_face(&doc, SatPointer::new(toro), &IDENTIDADE, 3.0) {
            SuperficieFace::Toro {
                raio_maior,
                raio_menor,
                ..
            } => {
                assert!((raio_maior - 6.0).abs() < 1e-9, "maior {raio_maior}");
                assert!((raio_menor - 1.5).abs() < 1e-9, "menor {raio_menor}");
            }
            outra => panic!("toro virou {outra:?}"),
        }
    }

    #[test]
    fn spline_racional_com_giro_escala_e_pesos_diferentes_de_1() {
        // Malha 2 x 2, grau 1 em u e em v, pesos 2, 0,5, 1 e 4 (w não muda; x, y, z giram e escalam).
        let controles = [
            [1.0, 2.0, 3.0],
            [4.0, -1.0, 0.5],
            [-2.0, 0.5, 1.5],
            [3.0, 3.0, -1.0],
        ];
        let pesos = [2.0, 0.5, 1.0, 4.0];
        let mut doc = SatDocument::new_body();
        let sp = doc.add_spline_surface(
            false,
            true,
            1,
            1,
            false,
            false,
            &[(0.0, 2), (1.0, 2)],
            &[(0.0, 2), (1.0, 2)],
            &controles,
            Some(&pesos),
            1e-6,
        );
        let m = giro_composto();
        let e = 2.0;
        match superficie_da_face(&doc, SatPointer::new(sp), &m, e) {
            SuperficieFace::Spline(s) => {
                assert_eq!((s.grau_u, s.grau_v, s.nu, s.nv), (1, 1, 2, 2));
                assert_eq!(s.pontos.len(), 4);
                // O ponto de controle sai homogêneo (x·w, y·w, z·w, w): a conta é o ponto girado e escalado, vezes o peso.
                for (k, p) in s.pontos.iter().enumerate() {
                    let g = vezes_matriz(controles[k], m).map(|x| x * e);
                    let esperado = [g[0] * pesos[k], g[1] * pesos[k], g[2] * pesos[k]];
                    assert!(
                        perto3([p[0], p[1], p[2]], esperado),
                        "ponto {k}: {p:?} vs {esperado:?}"
                    );
                    assert!((p[3] - pesos[k]).abs() < 1e-12, "peso {k}: {}", p[3]);
                }
            }
            outra => panic!("spline virou {outra:?}"),
        }
    }

    #[test]
    fn cone_com_cosseno_negativo_inverte_seno_e_cosseno() {
        // ACIS guarda o seno e o cosseno; com cosseno negativo, o sentido do semiângulo troca de lado.
        let mut doc = SatDocument::new_body();
        let cone = doc.add_cone_surface([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], 1.0, -0.8, 0.6);
        match superficie_da_face(&doc, SatPointer::new(cone), &IDENTIDADE, 1.0) {
            SuperficieFace::Cone {
                seno_semi,
                cos_semi,
                ..
            } => {
                assert!((seno_semi - -0.6).abs() < 1e-12, "seno {seno_semi}");
                assert!((cos_semi - 0.8).abs() < 1e-12, "cos {cos_semi}");
            }
            outra => panic!("cone virou {outra:?}"),
        }
    }

    #[test]
    fn cone_com_cosseno_zero_nao_inverte() {
        // Só cosseno estritamente negativo inverte: com cosseno 0 o seno fica como está.
        let mut doc = SatDocument::new_body();
        let cone = doc.add_cone_surface([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], 1.0, 0.0, 1.0);
        match superficie_da_face(&doc, SatPointer::new(cone), &IDENTIDADE, 1.0) {
            SuperficieFace::Cone {
                seno_semi,
                cos_semi,
                ..
            } => {
                assert!((seno_semi - 1.0).abs() < 1e-12, "seno {seno_semi}");
                assert!(cos_semi.abs() < 1e-12, "cos {cos_semi}");
            }
            outra => panic!("cone virou {outra:?}"),
        }
    }

    #[test]
    fn vezes_multiplica_cada_coordenada_pelo_escalar() {
        assert_eq!(vezes([1.0, 2.0, 3.0], 2.0), [2.0, 4.0, 6.0]);
        assert_eq!(vezes([1.0, 2.0, 3.0], -0.5), [-0.5, -1.0, -1.5]);
    }

    /// Tetraedro A(0,0,0), B(1,0,0), C(0,1,0), D(0,0,1), com a face de cada triângulo: ABC (z=0), ABD (y=0),
    /// ACD (x=0) e BCD (x+y+z=1).
    fn tetraedro() -> (Vec<[f64; 3]>, Vec<[usize; 3]>, Vec<SuperficieFace>) {
        let vertices = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        // Orientação para fora em todos (cada aresta aparece em sentidos opostos nos dois triângulos que a usam).
        let triangulos = vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
        let origem = [0.0, 0.0, 0.0];
        let planos = vec![
            SuperficieFace::Plano {
                ponto: origem,
                normal: [0.0, 0.0, -1.0],
            },
            SuperficieFace::Plano {
                ponto: origem,
                normal: [0.0, -1.0, 0.0],
            },
            SuperficieFace::Plano {
                ponto: origem,
                normal: [-1.0, 0.0, 0.0],
            },
            SuperficieFace::Plano {
                ponto: [1.0, 0.0, 0.0],
                normal: [1.0, 1.0, 1.0],
            },
        ];
        (vertices, triangulos, planos)
    }

    #[test]
    fn malha_fechada_com_quatro_planos_passa_sem_aviso() {
        let (v, t, planos) = tetraedro();
        let corpo = FacesDoCorpo {
            superficies: planos,
            lumps: 1,
        };
        let forma = montar_forma(v, t, corpo, [0.0; 3]).expect("tetraedro fechado");
        assert!(forma.avisos.is_empty(), "{:?}", forma.avisos);
        assert_eq!(forma.malha.face_do_triangulo, vec![0, 1, 2, 3]);
    }

    #[test]
    fn malha_aberta_pede_refazer_com_as_arestas_abertas() {
        // Sem o triângulo BCD, as arestas BC, BD e CD ficam abertas: 3.
        let (v, mut t, planos) = tetraedro();
        t.pop();
        let corpo = FacesDoCorpo {
            superficies: planos,
            lumps: 1,
        };
        let erro = montar_forma(v, t, corpo, [0.0; 3]).expect_err("malha aberta");
        assert!(erro.contains("3 arestas abertas"), "{erro}");
    }

    #[test]
    fn face_sem_leitor_com_triangulos_vira_aviso_de_curva() {
        // Tudo sem leitor: o tetraedro inteiro cai na face 0, que é aproximada; uma face com triângulo, um aviso.
        let (v, t, _) = tetraedro();
        let corpo = FacesDoCorpo {
            superficies: vec![SuperficieFace::SemLeitor; 4],
            lumps: 1,
        };
        let forma = montar_forma(v, t, corpo, [0.0; 3]).expect("sem leitor não é erro");
        assert!(
            forma
                .avisos
                .iter()
                .any(|a| a.starts_with("1 face(s) curva(s) sem fórmula conhecida")),
            "{:?}",
            forma.avisos
        );
    }

    #[test]
    fn cadeia_maior_que_o_documento_vale_a_cadeia() {
        // Caixa em ordem e um segundo lump com a face 0 de novo (não ocorre em sólido válido): a cadeia tem 12 faces e o
        // documento, 6. A regra só troca pela ordem dos registros quando a cadeia é menor.
        let mut doc = caixa_em_ordem();
        let caras: Vec<i32> = doc
            .records
            .iter()
            .filter(|r| r.entity_type.as_str() == "face")
            .map(|r| r.index)
            .collect();
        let lump0 = doc
            .records
            .iter()
            .find(|r| r.entity_type.as_str() == "lump")
            .map(|r| r.index)
            .expect("a caixa tem um lump");
        let shell2 = doc.add_shell(SatPointer::new(caras[0]), SatPointer::NULL);
        let lump2 = doc.add_lump(SatPointer::new(shell2), SatPointer::new(0));
        doc.records[shell2 as usize].tokens[5] = SatToken::Pointer(SatPointer::new(lump2));
        doc.records[lump0 as usize].tokens[1] = SatToken::Pointer(SatPointer::new(lump2));
        let (mut host, h) = crate::concreto_solido::testes_forma::host_com(&doc);
        let forma = extrair_forma(&mut host, h).expect("forma");
        assert_eq!(
            forma.malha.superficies.len(),
            12,
            "a cadeia inteira, não as 6 do documento"
        );
    }

    #[test]
    fn caixa_em_ordem_continua_sem_aviso_de_curva() {
        // Caixa com planos: nenhuma face aproximada, nenhum aviso de curva.
        let (mut host, h) = crate::concreto_solido::testes_forma::host_com(&caixa_em_ordem());
        let forma = extrair_forma(&mut host, h).expect("forma");
        assert!(
            !forma.avisos.iter().any(|a| a.contains("curva")),
            "{:?}",
            forma.avisos
        );
    }
}

//! Extração de um sólido 3D do CAD para concreto livre (`TRS_CONCRETO`).
//!
//! A malha vem do próprio CAD: uma cópia do sólido é suavizada pelo `MESHSMOOTH`, lida e apagada, e a seleção
//! volta a ser a de antes, também quando algo falha. Os planos das faces planas saem do ACIS (com a transformação
//! do corpo, `placement`), e a assinatura do sólido (FNV-1a 64) diz se ele mudou depois da última leitura.
//! A cópia entregue ao CAD sai com a translação do registro ACIS zerada (`zerar_translacao`); a translação
//! é somada de volta aos vértices da malha. O sólido, a assinatura e o registro não mudam.
//!
//! Quem chama abre e fecha o grupo de desfazer: a extração não abre nem fecha grupo.

use std::collections::{HashMap, HashSet};

use civil_bim::{MAX_TRIANGULOS_SOLIDO, PlanoFace, SolidoPreparado, preparar_solido};
use ocs_plugin_api::host::document::entities::acis::{
    SabWriter, SatDocument, SatPlaneSurface, SatPointer, SatToken,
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
    let mut copia = solido.clone();
    copia.common.handle = Handle::NULL;
    copia.history_handle = None;
    copia.common.extended_data = Default::default();
    let [tx, ty, tz] = zerar_translacao(&mut copia);
    let c = host.add_entity(EntityType::Solid3D(copia));
    if c.is_null() {
        return Err("a camada do sólido está travada; destrave a camada".to_owned());
    }
    host.set_selection(&[c])?;
    let resposta = host
        .run_command(CommandRequest::RunQuiet {
            line: "MESHSMOOTH".into(),
        })
        .map_err(|e| mensagem_do_comando(&e))?;
    if let Some(erro) = resposta.error {
        return Err(mensagem_do_comando(&erro));
    }
    let novas: Vec<&EntityType> = host
        .document()
        .entities()
        .filter(|e| !antes.contains(&u64::from(e.common().handle)))
        .collect();
    for entidade in novas {
        if let EntityType::Mesh(m) = entidade {
            let vertices = m
                .vertices
                .iter()
                .map(|p| [p.x + tx, p.y + ty, p.z + tz])
                .collect();
            let poligonos = m.faces.iter().map(|f| f.vertices.clone()).collect();
            return Ok((vertices, poligonos));
        }
    }
    Err(format!(
        "o CAD não devolveu malha para este sólido (MESHSMOOTH: {})",
        resposta_resumo(host, antes)
    ))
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

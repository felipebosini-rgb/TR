//! Extração de um sólido 3D do CAD para concreto livre (`TRS_CONCRETO`).
//!
//! A malha vem do próprio CAD: uma cópia do sólido é suavizada pelo `MESHSMOOTH`, lida e apagada, e a seleção
//! volta a ser a de antes, também quando algo falha. Os planos das faces planas saem do ACIS (com a transformação
//! do corpo, `placement`), e a assinatura do sólido (FNV-1a 64) diz se ele mudou depois da última leitura.
//!
//! Quem chama abre e fecha o grupo de desfazer: a extração não abre nem fecha grupo.

use std::collections::{HashMap, HashSet};

use civil_bim::{MAX_TRIANGULOS_SOLIDO, PlanoFace, SolidoPreparado, preparar_solido};
use ocs_plugin_api::host::document::entities::acis::{SatDocument, SatPlaneSurface, SatToken};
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

/// Cria a cópia do sólido, suaviza com `MESHSMOOTH` e lê a malha que o CAD devolveu. A cópia e a malha ficam no
/// desenho até `limpar` apagá-las (quem chama garante a limpeza, também com erro).
fn copia_suavizada(
    host: &mut dyn HostApi,
    solido: &Solid3D,
    antes: &HashSet<u64>,
) -> Result<MalhaCad, String> {
    let mut copia = solido.clone();
    copia.common.handle = Handle::NULL;
    copia.history_handle = None;
    copia.common.extended_data = Default::default();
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
            let vertices = m.vertices.iter().map(|p| [p.x, p.y, p.z]).collect();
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
/// nossa, com a instrução (sem o texto em inglês da base).
fn mensagem_do_comando(texto: &str) -> String {
    if texto.contains("SCRIPTCOMMANDS") {
        "o CAD não roda comandos de script: ligue SCRIPTCOMMANDS (digite SCRIPTCOMMANDS e 1)"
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
    use ocs_plugin_api::host::document::entities::acis::{SabWriter, SatDocument};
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
}

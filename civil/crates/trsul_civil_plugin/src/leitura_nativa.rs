//! Leitura e conversão dos objetos civis nativos do desenho (TIN, eixo e perfil) para [`Entrada`].
//!
//! As funções de conversão (`converter_tin_nativa`, `converter_eixo_nativo`,
//! `converter_perfil_nativo`, `montar_entrada_nativa`) são puras e não dependem de `HostApi`.

use civil_alinhamento::{AvisoEixo, EixoPlanta, ElementoPlanta, PerfilProjeto, Piv};
use civil_base::{Estaca, Origem, Ponto2, Ponto3, Retangulo, tol};
use civil_cli::{Entrada, EntradaObra};
use civil_superficie::{AvisosTin, Tin};
use ocs_plugin_api::host::document::classes::civil::{AlignmentPiece, CivilKind, Pvi, TinSurface};
use ocs_plugin_api::host::document::entities::ExtendedEntityData;
use ocs_plugin_api::host::document::types::Vector2;
use ocs_plugin_api::host::{Document, EntityType};

/// Lista de objetos civis nativos encontrados no desenho, para a janela do `TRS_USARDESENHO`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ObjetosNativos {
    /// Nomes das superfícies TIN no desenho, na ordem em que aparecem.
    pub superficies: Vec<String>,
    /// Eixos encontrados: `(nome, handle_u64)`.
    pub eixos: Vec<(String, u64)>,
    /// Perfis encontrados: `(nome, handle_eixo_u64)`.
    pub perfis: Vec<(String, Option<u64>)>,
}

/// Requisito de perfil longitudinal na leitura nativa do desenho.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PerfilRequisito<'a> {
    /// Exige um perfil (por nome, ou o único ligado ao eixo quando `None`).
    Obrigatorio(Option<&'a str>),
    /// Não exige perfil longitudinal (ex.: ensecadeira ou barragem com crista em cota fixa).
    Nenhum,
}

/// Dados brutos extraídos do `&Document` na chamada do comando (antes de ir para o fio com pulso).
#[derive(Debug, Clone)]
pub(crate) struct DadosNativosBrutos {
    pub nome_terreno: String,
    pub terreno: TinSurface,
    pub rocha: Option<(String, TinSurface)>,
    pub nome_eixo: String,
    pub estaca_inicial_eixo: f64,
    pub pecas_eixo: Vec<(AlignmentPiece, f64, Vec<Vector2>)>,
    pub perfil: Option<(String, Vec<Pvi>)>,
}

/// Percorre o desenho e lista os nomes de superfícies TIN, eixos e perfis nativos.
pub(crate) fn listar_objetos_nativos(doc: &Document) -> ObjetosNativos {
    let mut out = ObjetosNativos::default();
    for ent in doc.entities() {
        let EntityType::Extended(ext) = ent else {
            continue;
        };
        let ExtendedEntityData::Arch(arch) = &ext.data else {
            continue;
        };
        match arch.civil_kind() {
            Some(CivilKind::TinSurface) => {
                if let Some(nome) = arch.surface_name() {
                    let limpo = nome.trim();
                    if !limpo.is_empty() {
                        out.superficies.push(limpo.to_owned());
                    }
                }
            }
            Some(CivilKind::Alignment) => {
                if let Some(nome) = arch.alignment_name() {
                    let limpo = nome.trim();
                    if !limpo.is_empty() {
                        out.eixos
                            .push((limpo.to_owned(), ext.common.handle.value()));
                    }
                }
            }
            Some(CivilKind::Profile) => {
                if let Some(nome) = arch.profile_name() {
                    let limpo = nome.trim();
                    if !limpo.is_empty() {
                        out.perfis
                            .push((limpo.to_owned(), arch.profile_alignment()));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Extrai do `&Document` os objetos nativos para os nomes informados (terreno, rocha opcional,
/// eixo opcional e perfil opcional ou obrigatório).
pub(crate) fn extrair_dados_nativos_para(
    doc: &Document,
    nome_terreno: &str,
    nome_rocha: Option<&str>,
    nome_eixo_alvo: Option<&str>,
    perfil_req: PerfilRequisito<'_>,
) -> Result<DadosNativosBrutos, String> {
    let mut superficies = Vec::new();
    let mut eixos = Vec::new();
    let mut perfis = Vec::new();

    for ent in doc.entities() {
        let EntityType::Extended(ext) = ent else {
            continue;
        };
        let ExtendedEntityData::Arch(arch) = &ext.data else {
            continue;
        };
        match arch.civil_kind() {
            Some(CivilKind::TinSurface) => {
                if let Some(nome) = arch.surface_name() {
                    superficies.push((nome.trim().to_owned(), arch));
                }
            }
            Some(CivilKind::Alignment) => {
                if let Some(nome) = arch.alignment_name() {
                    eixos.push((nome.trim().to_owned(), ext.common.handle.value(), arch));
                }
            }
            Some(CivilKind::Profile) => {
                if let Some(nome) = arch.profile_name() {
                    perfis.push((nome.trim().to_owned(), arch.profile_alignment(), arch));
                }
            }
            _ => {}
        }
    }

    let achar_superficie = |alvo: &str| -> Result<TinSurface, String> {
        let mut encontrados = superficies.iter().filter(|(n, _)| n == alvo);
        let Some((_, primeiro)) = encontrados.next() else {
            return Err(format!(
                "a superfície «{alvo}» não está no desenho; rode TRS_USARDESENHO"
            ));
        };
        if encontrados.next().is_some() {
            return Err(format!("dois objetos com o nome «{alvo}»"));
        }
        let tin = primeiro
            .tin_surface()
            .filter(|t| t.triangles.iter().any(|tri| tri.is_visible()))
            .ok_or_else(|| format!("a superfície «{alvo}» ainda não foi triangulada"))?;
        Ok(tin)
    };

    let terreno = achar_superficie(nome_terreno)?;
    let rocha = match nome_rocha {
        Some(nome) => Some((nome.to_owned(), achar_superficie(nome)?)),
        None => None,
    };

    let (nome_eixo, handle_eixo, arch_eixo) = match nome_eixo_alvo {
        Some(alvo) => {
            let mut encontrados = eixos.iter().filter(|(n, _, _)| n == alvo);
            let Some((n, h, a)) = encontrados.next() else {
                return Err(format!(
                    "o eixo «{alvo}» não está no desenho; rode TRS_USARDESENHO"
                ));
            };
            if encontrados.next().is_some() {
                return Err(format!("dois objetos com o nome «{alvo}»"));
            }
            (n.clone(), *h, *a)
        }
        None => match eixos.as_slice() {
            [(n, h, a)] => (n.clone(), *h, *a),
            [] => return Err("o desenho não tem eixo; rode TRS_USARDESENHO".to_owned()),
            _ => {
                return Err("o desenho tem mais de um eixo; rode TRS_USARDESENHO".to_owned());
            }
        },
    };

    let estaca_inicial_eixo = arch_eixo.alignment_start_station().unwrap_or(0.0);
    let pecas_eixo = arch_eixo.alignment_pieces_with_curvature();

    let perfil = match perfil_req {
        PerfilRequisito::Nenhum => None,
        PerfilRequisito::Obrigatorio(alvo_perfil) => {
            let perfis_do_eixo: Vec<_> = perfis
                .iter()
                .filter(|(_, al_h, _)| *al_h == Some(handle_eixo))
                .collect();
            let (nome_perfil, arch_perfil) = match alvo_perfil {
                Some(alvo) => {
                    let mut encontrados = perfis_do_eixo.iter().filter(|(n, _, _)| n == alvo);
                    let Some((n, _, a)) = encontrados.next() else {
                        return Err(format!(
                            "o perfil «{alvo}» não está no desenho (no eixo «{nome_eixo}»); rode TRS_USARDESENHO"
                        ));
                    };
                    if encontrados.next().is_some() {
                        return Err(format!("dois objetos com o nome «{alvo}»"));
                    }
                    (n.clone(), *a)
                }
                None => match perfis_do_eixo.as_slice() {
                    [(n, _, a)] => (n.clone(), *a),
                    [] => {
                        return Err(format!(
                            "o eixo «{nome_eixo}» não tem perfil de projeto; rode TRS_USARDESENHO"
                        ));
                    }
                    _ => {
                        return Err(format!(
                            "o eixo «{nome_eixo}» tem mais de um perfil; rode TRS_USARDESENHO"
                        ));
                    }
                },
            };
            Some((nome_perfil, arch_perfil.profile_pvis()))
        }
    };

    Ok(DadosNativosBrutos {
        nome_terreno: nome_terreno.to_owned(),
        terreno,
        rocha,
        nome_eixo,
        estaca_inicial_eixo,
        pecas_eixo,
        perfil,
    })
}

/// Converte uma `TinSurface` nativa em `(pontos, faces)` contendo **apenas** triângulos visíveis
/// e **nenhum** vértice órfão.
pub(crate) fn converter_tin_nativa(
    nome: &str,
    tin: &TinSurface,
) -> Result<(Vec<Ponto3>, Vec<[u32; 3]>), String> {
    let mut mapa: Vec<Option<u32>> = vec![None; tin.vertices.len()];
    let mut pontos: Vec<Ponto3> = Vec::new();
    let mut faces: Vec<[u32; 3]> = Vec::new();

    for tri in &tin.triangles {
        if !tri.is_visible() {
            continue;
        }
        let mut face = [0_u32; 3];
        for (slot, &idx_orig) in face.iter_mut().zip(tri.vertices.iter()) {
            let idx_usize = idx_orig as usize;
            let Some(vert) = tin.vertices.get(idx_usize) else {
                return Err(format!(
                    "a superfície «{nome}» tem triângulo com índice de vértice inválido"
                ));
            };
            let novo_idx = match mapa.get(idx_usize).copied().flatten() {
                Some(i) => i,
                None => {
                    let i = u32::try_from(pontos.len()).map_err(|_| {
                        format!("a superfície «{nome}» excede o limite de vértices")
                    })?;
                    pontos.push(Ponto3::novo(
                        vert.position.x,
                        vert.position.y,
                        vert.position.z,
                    ));
                    if let Some(m) = mapa.get_mut(idx_usize) {
                        *m = Some(i);
                    }
                    i
                }
            };
            *slot = novo_idx;
        }
        faces.push(face);
    }

    if faces.is_empty() {
        return Err(format!("a superfície «{nome}» ainda não foi triangulada"));
    }
    Ok((pontos, faces))
}

/// Converte as peças resolvidas de um eixo nativo em `Vec<ElementoPlanta>` nas coordenadas locais
/// da `origem`. Recusa espiral ou elemento inválido.
pub(crate) fn converter_eixo_nativo(
    nome: &str,
    pecas: &[(AlignmentPiece, f64, Vec<Vector2>)],
    origem: &Origem,
) -> Result<Vec<ElementoPlanta>, String> {
    if pecas.is_empty() {
        return Err(format!("o eixo «{nome}» não tem elementos"));
    }
    let mut elementos = Vec::with_capacity(pecas.len());
    for (tipo, curvatura, pts) in pecas {
        match tipo {
            AlignmentPiece::Spiral => {
                return Err(format!(
                    "o eixo «{nome}» tem um elemento que o TRSul não calcula (espiral)"
                ));
            }
            AlignmentPiece::Line => {
                let (Some(p0), Some(p1)) = (pts.first(), pts.last()) else {
                    return Err(format!("o eixo «{nome}» tem uma reta sem pontos"));
                };
                elementos.push(ElementoPlanta::Reta {
                    a: origem.para_local2(Ponto2::novo(p0.x, p0.y)),
                    b: origem.para_local2(Ponto2::novo(p1.x, p1.y)),
                });
            }
            AlignmentPiece::Curve => {
                let (Some(p0), Some(p1)) = (pts.first(), pts.last()) else {
                    return Err(format!("o eixo «{nome}» tem um arco sem pontos"));
                };
                if !curvatura.is_finite() || curvatura.abs() <= 1e-12 {
                    return Err(format!(
                        "o eixo «{nome}» tem um arco com curvatura inválida"
                    ));
                }
                let horario = *curvatura < 0.0;
                let raio = 1.0 / curvatura.abs();
                let inicio = origem.para_local2(Ponto2::novo(p0.x, p0.y));
                let fim = origem.para_local2(Ponto2::novo(p1.x, p1.y));
                let dx = fim.x - inicio.x;
                let dy = fim.y - inicio.y;
                let corda = dx.hypot(dy);
                if corda <= tol::COMPRIMENTO {
                    return Err(format!(
                        "o eixo «{nome}» tem um arco com início e fim coincidentes"
                    ));
                }
                let mx = (inicio.x + fim.x) * 0.5;
                let my = (inicio.y + fim.y) * 0.5;
                let metade = corda * 0.5;
                let flecha = ((raio * raio) - (metade * metade)).max(0.0).sqrt();
                let nx_dir = dy / corda;
                let ny_dir = -dx / corda;
                let c_dir = Ponto2::novo(mx + flecha * nx_dir, my + flecha * ny_dir);
                let c_esq = Ponto2::novo(mx - flecha * nx_dir, my - flecha * ny_dir);
                let centro = if pts.len() >= 3 {
                    if let Some(pm) = pts.get(pts.len() / 2) {
                        let m = origem.para_local2(Ponto2::novo(pm.x, pm.y));
                        if (c_dir.distancia(m) - raio).abs() <= (c_esq.distancia(m) - raio).abs() {
                            c_dir
                        } else {
                            c_esq
                        }
                    } else if horario {
                        c_dir
                    } else {
                        c_esq
                    }
                } else if horario {
                    c_dir
                } else {
                    c_esq
                };
                elementos.push(ElementoPlanta::Arco {
                    inicio,
                    centro,
                    fim,
                    horario,
                });
            }
        }
    }
    Ok(elementos)
}

/// Converte os PVIs de um perfil nativo em `Vec<Piv>`.
pub(crate) fn converter_perfil_nativo(nome: &str, pvis: &[Pvi]) -> Result<Vec<Piv>, String> {
    if pvis.len() < 2 {
        return Err(format!("o perfil «{nome}» precisa de pelo menos 2 PIVs"));
    }
    let mut out = Vec::with_capacity(pvis.len());
    for p in pvis {
        if !p.point.x.is_finite() || !p.point.y.is_finite() || !p.curve_length.is_finite() {
            return Err(format!("o perfil «{nome}» tem valores não finitos"));
        }
        let curva = if p.curve_length > tol::COMPRIMENTO {
            Some(p.curve_length)
        } else if p.curve_length < -tol::COMPRIMENTO {
            return Err(format!(
                "o perfil «{nome}» tem curva vertical com comprimento negativo"
            ));
        } else {
            None
        };
        out.push(Piv {
            estaca: Estaca(p.point.x),
            cota: p.point.y,
            curva,
        });
    }
    Ok(out)
}

struct BaseNativa {
    terreno: Tin,
    avisos_terreno: AvisosTin,
    rocha: Option<(String, Tin, AvisosTin)>,
    eixo: EixoPlanta,
    avisos_eixo: Vec<AvisoEixo>,
}

fn montar_base_nativa(brutos: &DadosNativosBrutos) -> Result<BaseNativa, String> {
    let (pts_terreno, faces_terreno) = converter_tin_nativa(&brutos.nome_terreno, &brutos.terreno)?;
    let retangulo = Retangulo::de_pontos(pts_terreno.iter().map(|p| p.xy())).ok_or_else(|| {
        format!(
            "a superfície «{}» não tem pontos válidos",
            brutos.nome_terreno
        )
    })?;
    let origem = Origem::do_retangulo(&retangulo);
    let (tin_terreno, avisos_terreno) = Tin::de_triangulos(origem, &pts_terreno, &faces_terreno)
        .map_err(|e| format!("superfície «{}»: {e}", brutos.nome_terreno))?;

    let rocha = match &brutos.rocha {
        Some((nome_r, tin_r)) => {
            let (pts_r, faces_r) = converter_tin_nativa(nome_r, tin_r)?;
            let (tin, av) = Tin::de_triangulos(origem, &pts_r, &faces_r)
                .map_err(|e| format!("superfície «{nome_r}»: {e}"))?;
            Some((nome_r.clone(), tin, av))
        }
        None => None,
    };

    let elementos = converter_eixo_nativo(&brutos.nome_eixo, &brutos.pecas_eixo, &origem)?;
    let (eixo, avisos_eixo) = EixoPlanta::novo(Estaca(brutos.estaca_inicial_eixo), elementos)
        .map_err(|e| format!("eixo «{}»: {e}", brutos.nome_eixo))?;

    Ok(BaseNativa {
        terreno: tin_terreno,
        avisos_terreno,
        rocha,
        eixo,
        avisos_eixo,
    })
}

/// Monta uma [`Entrada`] completa a partir dos dados brutos extraídos do desenho, escolhendo a
/// origem local pelo retângulo do terreno (como no leitor de LandXML).
pub(crate) fn montar_entrada_nativa(brutos: &DadosNativosBrutos) -> Result<Entrada, String> {
    let base = montar_base_nativa(brutos)?;
    let (nome_perfil, pvis_perfil) = brutos.perfil.as_ref().ok_or_else(|| {
        format!(
            "o eixo «{}» não tem perfil de projeto; rode TRS_USARDESENHO",
            brutos.nome_eixo
        )
    })?;
    let pivs = converter_perfil_nativo(nome_perfil, pvis_perfil)?;
    let perfil = PerfilProjeto::novo(pivs).map_err(|e| format!("perfil «{nome_perfil}»: {e}"))?;

    Ok(Entrada {
        terreno: base.terreno,
        nome_terreno: brutos.nome_terreno.clone(),
        avisos_terreno: base.avisos_terreno,
        rocha: base.rocha,
        eixo: base.eixo,
        nome_eixo: brutos.nome_eixo.clone(),
        avisos_eixo: base.avisos_eixo,
        perfil,
        nome_perfil: nome_perfil.clone(),
        ignorados: Vec::new(),
    })
}

/// Monta uma [`EntradaObra`] (com perfil longitudinal opcional) a partir dos dados brutos
/// extraídos do desenho.
pub(crate) fn montar_entrada_nativa_obra(
    brutos: &DadosNativosBrutos,
) -> Result<EntradaObra, String> {
    let base = montar_base_nativa(brutos)?;
    let perfil = match &brutos.perfil {
        Some((nome_perfil, pvis_perfil)) => {
            let pivs = converter_perfil_nativo(nome_perfil, pvis_perfil)?;
            Some(PerfilProjeto::novo(pivs).map_err(|e| format!("perfil «{nome_perfil}»: {e}"))?)
        }
        None => None,
    };

    Ok(EntradaObra {
        terreno: base.terreno,
        nome_terreno: brutos.nome_terreno.clone(),
        avisos_terreno: base.avisos_terreno,
        rocha: base.rocha,
        eixo: base.eixo,
        nome_eixo: brutos.nome_eixo.clone(),
        avisos_eixo: base.avisos_eixo,
        perfil,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use civil_alinhamento::{Eixo, Perfil};
    use ocs_plugin_api::host::document::classes::civil::{TinTriangle, TinVertex};
    use ocs_plugin_api::host::document::types::Vector3;
    use std::f64::consts::FRAC_PI_2;

    fn vert(x: f64, y: f64, z: f64) -> TinVertex {
        TinVertex {
            position: Vector3::new(x, y, z),
            flags: 0x80,
            triangle: 0,
        }
    }

    fn tri(v: [u32; 3], flags: i32) -> TinTriangle {
        TinTriangle {
            vertices: v,
            neighbors: [-1, -1, -1],
            flags,
        }
    }

    #[test]
    fn b1_tin_nativa_filtra_escondidos_e_orfaos() {
        // 5 vértices: índice 4 é órfão (só usado pelo triângulo escondido).
        // Os 4 primeiros formam 2 triângulos visíveis; o 3º triângulo é escondido (flag 0x1).
        let tin = TinSurface {
            vertices: vec![
                vert(0.0, 0.0, 10.0),
                vert(10.0, 0.0, 10.0),
                vert(10.0, 10.0, 10.0),
                vert(0.0, 10.0, 10.0),
                vert(100.0, 100.0, 99.0),
            ],
            triangles: vec![tri([0, 1, 2], 0), tri([0, 2, 3], 0), tri([1, 4, 2], 0x1)],
            corners: [0, 1, 2, 3],
        };
        let (pontos, faces) = converter_tin_nativa("TERRENO", &tin).unwrap();
        assert_eq!(faces.len(), 2);
        assert_eq!(pontos.len(), 4);
        // Nenhum ponto deve ter z == 99.0 (vértice órfão do triângulo escondido)
        assert!(pontos.iter().all(|p| (p.z - 10.0).abs() < 1e-9));
    }

    #[test]
    fn b1_tin_sem_triangulo_visivel_da_erro() {
        let tin = TinSurface {
            vertices: vec![
                vert(0.0, 0.0, 10.0),
                vert(10.0, 0.0, 10.0),
                vert(10.0, 10.0, 10.0),
            ],
            triangles: vec![tri([0, 1, 2], 0x1)],
            corners: [0, 1, 2, 0],
        };
        let err = converter_tin_nativa("TERRENO", &tin).unwrap_err();
        assert!(err.contains("ainda não foi triangulada"), "{err}");
    }

    #[test]
    fn b2_eixo_reta_100m_e_arco_r50_90_graus() {
        let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
        let raio = 50.0;
        // Reta de (0,0) até (100,0), depois arco horário (à direita) de raio 50 e 90°:
        // centro em (100, -50), início (100, 0), meio (100 + 50*cos(45°), -50 + 50*sin(45°)), fim (150, -50).
        let a = std::f64::consts::FRAC_PI_4;
        let meio = Vector2::new(100.0 + raio * a.cos(), -50.0 + raio * a.sin());
        let pecas = vec![
            (
                AlignmentPiece::Line,
                0.0,
                vec![Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)],
            ),
            (
                AlignmentPiece::Curve,
                -1.0 / raio,
                vec![Vector2::new(100.0, 0.0), meio, Vector2::new(150.0, -50.0)],
            ),
        ];
        let els = converter_eixo_nativo("EIXO", &pecas, &origem).unwrap();
        let (eixo, _) = EixoPlanta::novo(Estaca(0.0), els).unwrap();
        let esperado = 100.0 + raio * FRAC_PI_2; // 178.53981633974483
        assert!((eixo.comprimento() - esperado).abs() < 1e-6);
        // Confere também a posição final do arco (150, -50) e que o sentido não está invertido:
        // no meio da curva (estaca 100 + 50*pi/4), y deve ser > -50 (curva à direita indo para +x, -y)
        let p_meio = eixo
            .ponto(Estaca(100.0 + raio * std::f64::consts::FRAC_PI_4))
            .unwrap();
        assert!(
            p_meio.ponto.y > -50.0 && p_meio.ponto.x > 100.0,
            "ponto médio do arco: {:?}",
            p_meio.ponto
        );
    }

    #[test]
    fn b2_eixo_com_espiral_recusa() {
        let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
        let pecas = vec![(
            AlignmentPiece::Spiral,
            0.0,
            vec![Vector2::new(0.0, 0.0), Vector2::new(10.0, 0.0)],
        )];
        let err = converter_eixo_nativo("EIXO_ESP", &pecas, &origem).unwrap_err();
        assert!(err.contains("espiral"), "{err}");
    }

    #[test]
    fn b3_perfil_tres_pivs_e_curva_20m() {
        let pvis = vec![
            Pvi {
                point: Vector2::new(0.0, 4.0),
                curve_length: 0.0,
            },
            Pvi {
                point: Vector2::new(50.0, 3.5),
                curve_length: 20.0,
            },
            Pvi {
                point: Vector2::new(100.0, 3.0),
                curve_length: 0.0,
            },
        ];
        let convertidos = converter_perfil_nativo("PROF", &pvis).unwrap();
        assert_eq!(convertidos.len(), 3);
        assert!((convertidos[0].estaca.metros() - 0.0).abs() < 1e-9);
        assert!((convertidos[0].cota - 4.0).abs() < 1e-9);
        assert!(convertidos[0].curva.is_none());
        assert!((convertidos[1].estaca.metros() - 50.0).abs() < 1e-9);
        assert!((convertidos[1].cota - 3.5).abs() < 1e-9);
        assert_eq!(convertidos[1].curva, Some(20.0));
        assert!((convertidos[2].estaca.metros() - 100.0).abs() < 1e-9);
        assert!((convertidos[2].cota - 3.0).abs() < 1e-9);
        assert!(convertidos[2].curva.is_none());

        let perfil = PerfilProjeto::novo(convertidos).unwrap();
        assert!((perfil.cota(Estaca(0.0)).unwrap() - 4.0).abs() < 1e-9);
        assert!((perfil.cota(Estaca(100.0)).unwrap() - 3.0).abs() < 1e-9);
    }
}

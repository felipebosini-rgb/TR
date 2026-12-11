//! Comandos da cava por contorno: `TRS_CAVA`, `TRS_CAVASECAO` e `TRS_CAVAVOLUMES`.
//!
//! Os parâmetros e contornos dos patamares ficam gravados no XRecord `CAVA` (dicionário
//! `TRSUL_CIVIL`, esquema 1). Toda a conta vem de `civil_cli::calcular_cava_definicao`.

use std::path::{Path, PathBuf};

use civil_base::{Ponto2, tol};
use civil_cli::formato::{CASAS_METRICAS, fixo};
use civil_cli::{
    CavaDefinicao, ErroCli, PASSO_CONFERENCIA_PADRAO, ResultadoCava, calcular_cava_definicao,
};
use civil_superficie::{Polilinha2, Superficie};
use ocs_plugin_api::host::HostApi;

use crate::canal::avisos;
use crate::canal_escrita::{Camada, desenhar};
use crate::csv_saida::{caminho_do_desenho, gravar_ao_lado, nome_do_desenho};
use crate::desenho_canal::{Forma, Peca};
use crate::painel::{PAINEL_CAVA, marcar_falha, mostrar, painel_cava, sem_repetir};
use crate::projeto_dwg::{DICIONARIO, entradas_para_texto, texto_para_entradas};
use crate::pulso::com_pulso;

/// Nome do comando que calcula e desenha a cava em planta.
pub(crate) const COMANDO_CAVA: &str = "TRS_CAVA";
/// Nome do comando que corta e desenha as seções da cava.
pub(crate) const COMANDO_SECAO: &str = "TRS_CAVASECAO";
/// Nome do comando que mostra o painel e exporta o CSV de volumes da cava.
pub(crate) const COMANDO_VOLUMES: &str = "TRS_CAVAVOLUMES";

/// Nome do XRecord que guarda a definição da cava no DWG (dicionário `TRSUL_CIVIL`).
pub(crate) const NOME_XRECORD: &str = "CAVA";
/// Camada das entidades da planta da cava.
pub(crate) const CAMADA_CAVA: &str = "TRS-CAVA";
/// Camada das seções transversais da cava.
pub(crate) const CAMADA_CAVA_SECOES: &str = "TRS-CAVA-SECOES";

const ROTULO_CAVA: &str = "TRSul: cava";
const ROTULO_SECOES: &str = "TRSul: seções da cava";

const CLASSES_CAVA: [&str; 3] = ["CAVA_CONTORNO", "CAVA_RAIO", "CAVA_MALHA"];
const CLASSES_SECOES: [&str; 5] = [
    "CAVA_SECAO_TERRENO",
    "CAVA_SECAO_ROCHA",
    "CAVA_SECAO_ESCAVACAO",
    "CAVA_SECAO_QUADRO",
    "CAVA_SECAO_TITULO",
];

const MAX_SECOES_CAVA: usize = 200;

fn pasta_do_desenho(host: &dyn HostApi) -> PathBuf {
    caminho_do_desenho(host)
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn ler_definicao_cava(host: &dyn HostApi) -> Result<(String, CavaDefinicao), String> {
    let entradas = host.read_xrecord(DICIONARIO, NOME_XRECORD).map_err(|_| {
        "o desenho não tem definição de cava; grave o XRecord CAVA antes".to_owned()
    })?;
    let texto = entradas_para_texto(&entradas)
        .map_err(|e| format!("registro CAVA do desenho inválido: {e}"))?;
    let pasta = pasta_do_desenho(host);
    let def = CavaDefinicao::ler(&texto, &pasta).map_err(|e| e.mensagem)?;
    Ok((texto, def))
}

fn gravar_xrecord_cava(host: &mut dyn HostApi, texto: &str) -> Result<(), String> {
    let entradas = texto_para_entradas(texto)
        .map_err(|e| format!("não foi possível codificar o registro CAVA: {e}"))?;
    let ja_existe = host.read_xrecord(DICIONARIO, NOME_XRECORD).is_ok();
    let res = if ja_existe {
        host.update_xrecord(DICIONARIO, NOME_XRECORD, entradas)
            .map(|_| ())
    } else {
        host.create_xrecord(DICIONARIO, NOME_XRECORD, entradas)
            .map(|_| ())
    };
    res.map_err(|e| format!("não foi possível gravar o XRecord CAVA no desenho: {e}"))
}

fn pecas_da_cava(def: &CavaDefinicao, res: &ResultadoCava) -> Vec<Peca> {
    let mut pecas = Vec::new();
    let origem = res.terreno.origem();

    for pat in &def.patamares {
        let pontos: Vec<[f64; 2]> = pat.contorno.iter().map(|p| [p.x, p.y]).collect();
        if pontos.len() >= 3 {
            pecas.push(Peca {
                classe: "CAVA_CONTORNO",
                camada: CAMADA_CAVA,
                estaca: None,
                lado: None,
                forma: Forma::Poli2d {
                    pontos,
                    fechada: true,
                },
            });
        }
    }

    for raio in res.cava.raios() {
        if raio.linha.len() >= 2 {
            let pts: Vec<[f64; 3]> = raio
                .linha
                .iter()
                .map(|&p| {
                    let g = origem.para_global(p);
                    [g.x, g.y, g.z]
                })
                .collect();
            pecas.push(Peca {
                classe: "CAVA_RAIO",
                camada: CAMADA_CAVA,
                estaca: None,
                lado: None,
                forma: Forma::Poli3d(pts),
            });
        }
    }

    for tri in res.cava.escavacao().triangulos() {
        let [a, b, c] = tri;
        let ga = origem.para_global(a);
        let gb = origem.para_global(b);
        let gc = origem.para_global(c);
        pecas.push(Peca {
            classe: "CAVA_MALHA",
            camada: CAMADA_CAVA,
            estaca: None,
            lado: None,
            forma: Forma::Face([[ga.x, ga.y, ga.z], [gb.x, gb.y, gb.z], [gc.x, gc.y, gc.z]]),
        });
    }

    pecas
}

/// Executa `TRS_CAVA`: lê parâmetros/contornos, grava XRecord e desenha em `TRS-CAVA`.
pub(crate) fn executar_cava(host: &mut dyn HostApi) {
    let (texto, def) = match ler_definicao_cava(host) {
        Ok(par) => par,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_CAVA}: {motivo}"));
            return;
        }
    };

    let def_fio = def.clone();
    let calculado = com_pulso(host, "calculando a cava", move || {
        calcular_cava_definicao(&def_fio, PASSO_CONFERENCIA_PADRAO)
    });
    let res = match calculado {
        None => {
            host.push_error(&format!("{COMANDO_CAVA}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Err(erro)) => {
            avisos(host, &erro.avisos);
            host.push_error(&format!("{COMANDO_CAVA}: {}", erro.mensagem));
            return;
        }
        Some(Ok(r)) => r,
    };

    if let Err(motivo) = gravar_xrecord_cava(host, &texto) {
        avisos(host, &res.avisos);
        host.push_error(&format!("{COMANDO_CAVA}: {motivo}"));
        return;
    }

    let pecas = pecas_da_cava(&def, &res);
    let camadas: [Camada; 1] = [(CAMADA_CAVA, false)];
    let desenhado = match desenhar(host, ROTULO_CAVA, &CLASSES_CAVA, &pecas, &camadas, 20.0) {
        Ok(d) => d,
        Err(motivo) => {
            avisos(host, &res.avisos);
            host.push_error(&format!("{COMANDO_CAVA}: {motivo}"));
            return;
        }
    };

    let todos = sem_repetir(&[res.avisos.as_slice(), desenhado.avisos.as_slice()]);
    avisos(host, &todos);
    host.push_info(&format!(
        "{COMANDO_CAVA}: {} patamar(es), {} raio(s) e {} triângulo(s) na camada {CAMADA_CAVA}",
        def.patamares.len(),
        res.cava.raios().len(),
        res.cava.escavacao().numero_de_triangulos()
    ));
}

fn pecas_das_secoes_cava(def: &CavaDefinicao, res: &ResultadoCava) -> Result<Vec<Peca>, String> {
    let Some(lim) = res.cava.escavacao().limite() else {
        return Err("a superfície de escavação da cava está vazia".to_owned());
    };
    let (x_min, x_max, y_min, y_max) = (lim.min().x, lim.max().x, lim.min().y, lim.max().y);
    let passo = def.parametros.passo.max(tol::COMPRIMENTO);
    let mut ys = Vec::new();
    let mut y = y_min;
    while y < y_max - tol::COMPRIMENTO && ys.len() < MAX_SECOES_CAVA {
        ys.push(y);
        y += passo;
    }
    if ys.len() < MAX_SECOES_CAVA {
        ys.push(y_max);
    }

    let origem_esc = res.cava.escavacao().origem();
    let origem_ter = res.terreno.origem();

    struct CorteSecao {
        y_global: f64,
        terreno: Vec<Polilinha2>,
        rocha: Vec<Polilinha2>,
        escavacao: Vec<Polilinha2>,
    }

    let mut cortes: Vec<CorteSecao> = Vec::with_capacity(ys.len());
    for y_c in ys {
        let a_esc = Ponto2::novo(x_min - 2.0, y_c);
        let b_esc = Ponto2::novo(x_max + 2.0, y_c);
        let a_ter = origem_ter.para_local2(origem_esc.para_global2(a_esc));
        let b_ter = origem_ter.para_local2(origem_esc.para_global2(b_esc));
        let terreno = res
            .terreno
            .cortar(a_ter, b_ter)
            .map_err(|e| format!("corte do terreno: {e}"))?;
        let escavacao = res
            .cava
            .escavacao()
            .cortar(a_esc, b_esc)
            .map_err(|e| format!("corte da escavação: {e}"))?;
        let rocha = match &res.rocha {
            Some(r) => {
                let or = r.origem();
                let ar = or.para_local2(origem_esc.para_global2(a_esc));
                let br = or.para_local2(origem_esc.para_global2(b_esc));
                r.cortar(ar, br)
                    .map_err(|e| format!("corte da rocha: {e}"))?
            }
            None => Vec::new(),
        };
        let y_global = origem_esc.para_global2(Ponto2::novo(0.0, y_c)).y;
        cortes.push(CorteSecao {
            y_global,
            terreno,
            rocha,
            escavacao,
        });
    }

    let mut z_min = f64::INFINITY;
    let mut z_max = f64::NEG_INFINITY;
    let mut s_max = 1.0_f64;
    for c in &cortes {
        for p in c
            .terreno
            .iter()
            .flatten()
            .chain(c.rocha.iter().flatten())
            .chain(c.escavacao.iter().flatten())
        {
            s_max = s_max.max(p.x);
            z_min = z_min.min(p.y);
            z_max = z_max.max(p.y);
        }
    }
    if !z_min.is_finite() || !z_max.is_finite() {
        z_min = 0.0;
        z_max = 10.0;
    }

    let largura_celula = (s_max + 10.0).ceil();
    let altura_celula = ((z_max - z_min) + 8.0).ceil().max(10.0);
    let passo_col = largura_celula + 10.0;
    let passo_lin = altura_celula + 16.0;
    let n = cortes.len();
    let colunas = (n as f64).sqrt().ceil().max(1.0) as usize;

    let mut pecas = Vec::new();
    for (idx, c) in cortes.iter().enumerate() {
        let col = idx % colunas;
        let lin = idx / colunas;
        let ox = col as f64 * passo_col;
        let oy = -(lin as f64) * passo_lin;
        let map_pt = |p: Ponto2| [ox + 5.0 + p.x, oy + 4.0 + (p.y - z_min)];

        pecas.push(Peca {
            classe: "CAVA_SECAO_QUADRO",
            camada: CAMADA_CAVA_SECOES,
            estaca: None,
            lado: None,
            forma: Forma::Poli2d {
                pontos: vec![
                    [ox, oy],
                    [ox + largura_celula, oy],
                    [ox + largura_celula, oy + altura_celula],
                    [ox, oy + altura_celula],
                ],
                fechada: true,
            },
        });
        pecas.push(Peca {
            classe: "CAVA_SECAO_TITULO",
            camada: CAMADA_CAVA_SECOES,
            estaca: None,
            lado: None,
            forma: Forma::Texto {
                ponto: [ox + 2.0, oy + altura_celula + 1.5, 0.0],
                altura: 1.0,
                rotacao: 0.0,
                valor: format!("Corte N = {} m", fixo(c.y_global, CASAS_METRICAS)),
            },
        });

        for linha in &c.terreno {
            if linha.len() >= 2 {
                pecas.push(Peca {
                    classe: "CAVA_SECAO_TERRENO",
                    camada: CAMADA_CAVA_SECOES,
                    estaca: None,
                    lado: None,
                    forma: Forma::Poli2d {
                        pontos: linha.iter().copied().map(map_pt).collect(),
                        fechada: false,
                    },
                });
            }
        }
        for linha in &c.rocha {
            if linha.len() >= 2 {
                pecas.push(Peca {
                    classe: "CAVA_SECAO_ROCHA",
                    camada: CAMADA_CAVA_SECOES,
                    estaca: None,
                    lado: None,
                    forma: Forma::Poli2d {
                        pontos: linha.iter().copied().map(map_pt).collect(),
                        fechada: false,
                    },
                });
            }
        }
        for linha in &c.escavacao {
            if linha.len() >= 2 {
                pecas.push(Peca {
                    classe: "CAVA_SECAO_ESCAVACAO",
                    camada: CAMADA_CAVA_SECOES,
                    estaca: None,
                    lado: None,
                    forma: Forma::Poli2d {
                        pontos: linha.iter().copied().map(map_pt).collect(),
                        fechada: false,
                    },
                });
            }
        }
    }

    Ok(pecas)
}

/// Executa `TRS_CAVASECAO`: corta e desenha seções transversais da cava na camada `TRS-CAVA-SECOES`.
pub(crate) fn executar_secao(host: &mut dyn HostApi) {
    let (_, def) = match ler_definicao_cava(host) {
        Ok(par) => par,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_SECAO}: {motivo}"));
            return;
        }
    };

    let def_fio = def.clone();
    let calculado = com_pulso(host, "cortando seções da cava", move || {
        let res = calcular_cava_definicao(&def_fio, PASSO_CONFERENCIA_PADRAO)?;
        let pecas = pecas_das_secoes_cava(&def_fio, &res).map_err(ErroCli::dados)?;
        Ok::<_, ErroCli>((res, pecas))
    });

    let (res, pecas) = match calculado {
        None => {
            host.push_error(&format!("{COMANDO_SECAO}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Err(erro)) => {
            avisos(host, &erro.avisos);
            host.push_error(&format!("{COMANDO_SECAO}: {}", erro.mensagem));
            return;
        }
        Some(Ok(par)) => par,
    };

    let n_secoes = pecas
        .iter()
        .filter(|p| p.classe == "CAVA_SECAO_QUADRO")
        .count();
    let camadas: [Camada; 1] = [(CAMADA_CAVA_SECOES, false)];
    let desenhado = match desenhar(host, ROTULO_SECOES, &CLASSES_SECOES, &pecas, &camadas, 20.0) {
        Ok(d) => d,
        Err(motivo) => {
            avisos(host, &res.avisos);
            host.push_error(&format!("{COMANDO_SECAO}: {motivo}"));
            return;
        }
    };

    let todos = sem_repetir(&[res.avisos.as_slice(), desenhado.avisos.as_slice()]);
    avisos(host, &todos);
    host.push_info(&format!(
        "{COMANDO_SECAO}: {n_secoes} seções desenhadas na camada {CAMADA_CAVA_SECOES}"
    ));
}

/// Executa `TRS_CAVAVOLUMES`: exibe painel dedicado e exporta CSV de volumes da cava.
pub(crate) fn executar_volumes(host: &mut dyn HostApi) {
    let (_, def) = match ler_definicao_cava(host) {
        Ok(par) => par,
        Err(motivo) => {
            marcar_falha(host, PAINEL_CAVA);
            host.push_error(&format!("{COMANDO_VOLUMES}: {motivo}"));
            return;
        }
    };

    let def_fio = def.clone();
    let calculado = com_pulso(host, "calculando volumes da cava", move || {
        calcular_cava_definicao(&def_fio, PASSO_CONFERENCIA_PADRAO)
    });
    let res = match calculado {
        None => {
            marcar_falha(host, PAINEL_CAVA);
            host.push_error(&format!("{COMANDO_VOLUMES}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Err(erro)) => {
            avisos(host, &erro.avisos);
            marcar_falha(host, PAINEL_CAVA);
            host.push_error(&format!("{COMANDO_VOLUMES}: {}", erro.mensagem));
            return;
        }
        Some(Ok(r)) => r,
    };

    let (texto_csv, aviso_csv) = gravar_ao_lado(host, "cava-volumes", &res.csv);
    let arquivo = nome_do_desenho(host);
    let situacao = format!(
        "{arquivo} · {} patamar(es) · {texto_csv}",
        def.patamares.len()
    );
    let mut todos = res.avisos.clone();
    if let Some(av) = aviso_csv
        && !todos.contains(&av)
    {
        todos.push(av);
    }
    avisos(host, &todos);

    let painel = painel_cava(&res.csv, &situacao);
    if let Err(motivo) = mostrar(host, painel) {
        host.push_error(&format!("{COMANDO_VOLUMES}: {motivo}"));
        return;
    }

    host.push_info(&format!(
        "{COMANDO_VOLUMES}: corte total {} m³ (conferência {} m³); painel «TRSul: volumes da cava»",
        fixo(res.relatorio.volumes.corte_total, CASAS_METRICAS),
        fixo(res.conferencia.volume_fatias_m3, CASAS_METRICAS)
    ));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::{FakeHost, marcar};
    use ocs_plugin_api::dialog::DialogValue;
    use ocs_plugin_api::host::{Handle, XDataValue};

    const C1_CAVA: &str = "\
terreno.cota = 0,0
talude.solo = 1,0
passo = 2,0
flecha = 0,05

patamar.1.nome = cava
patamar.1.cota = -5,0
patamar.1.vertice = 0,0; 0,0
patamar.1.vertice = 0,0; 20,0
patamar.1.vertice = 10,0; 20,0
patamar.1.vertice = 10,0; 0,0
";

    fn host_com_cava(texto: &str) -> FakeHost {
        let mut h = FakeHost::default();
        h.xrecords
            .insert(NOME_XRECORD.to_owned(), texto_para_entradas(texto).unwrap());
        h
    }

    fn contar_classe(host: &FakeHost, classe: &str) -> usize {
        host.doc
            .entities()
            .filter(|e| {
                host.read_record(e.common().handle, "TRSUL_CIVIL")
                    .and_then(|r| r.values.first())
                    .is_some_and(|v| matches!(v, XDataValue::String(s) if s == classe))
            })
            .count()
    }

    fn existe(host: &FakeHost, handle: Handle) -> bool {
        host.doc.entities().any(|e| e.common().handle == handle)
    }

    #[test]
    fn trs_cava_sem_xrecord_da_erro() {
        let mut h = FakeHost::default();
        executar_cava(&mut h);
        assert!(
            h.erros
                .first()
                .is_some_and(|e| e.starts_with("TRS_CAVA: o desenho não tem definição de cava")),
            "{:?}",
            h.erros
        );
        assert_eq!(h.doc.entities().count(), 0);
    }

    #[test]
    fn trs_cava_grava_xrecord_desenha_e_filtra_por_xdata_ao_redesenhar() {
        let mut h = host_com_cava(C1_CAVA);
        let eixo = marcar(&mut h, "EIXO");
        let velha_cava = marcar(&mut h, "CAVA_CONTORNO");
        h.eventos.clear();

        executar_cava(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(existe(&h, eixo), "EIXO não devia ser apagado");
        assert!(!existe(&h, velha_cava), "CAVA_CONTORNO anterior devia sair");
        assert!(
            h.eventos
                .iter()
                .any(|e| e == "update_xrecord:CAVA" || e == "create_xrecord:CAVA"),
            "{:?}",
            h.eventos
        );
        assert_eq!(contar_classe(&h, "CAVA_CONTORNO"), 1);
        assert!(contar_classe(&h, "CAVA_RAIO") > 0);
        assert!(contar_classe(&h, "CAVA_MALHA") > 0);
        assert!(
            h.doc
                .entities()
                .all(|e| e.common().handle == eixo || e.common().layer == CAMADA_CAVA)
        );

        let total_primeira = h.doc.entities().count();
        executar_cava(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(
            h.doc.entities().count(),
            total_primeira,
            "redesenho não pode duplicar entidades"
        );
    }

    #[test]
    fn trs_cavasecao_desenha_e_nao_duplica() {
        let mut h = host_com_cava(C1_CAVA);
        let contorno = marcar(&mut h, "CAVA_CONTORNO");
        executar_secao(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(existe(&h, contorno), "CAVA_CONTORNO não devia ser apagado");
        assert!(contar_classe(&h, "CAVA_SECAO_QUADRO") > 0);
        assert!(contar_classe(&h, "CAVA_SECAO_TITULO") > 0);
        assert!(contar_classe(&h, "CAVA_SECAO_TERRENO") > 0);
        assert!(contar_classe(&h, "CAVA_SECAO_ESCAVACAO") > 0);
        assert!(
            h.infos
                .iter()
                .any(|i| i.starts_with("TRS_CAVASECAO:") && i.contains("TRS-CAVA-SECOES")),
            "{:?}",
            h.infos
        );

        let total = h.doc.entities().count();
        executar_secao(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.doc.entities().count(), total);
    }

    #[test]
    fn trs_cavavolumes_abre_painel_e_exporta_csv() {
        let pasta = std::env::temp_dir().join(format!("trsul-cava-vol-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        let mut h = host_com_cava(C1_CAVA);
        h.caminho = Some(pasta.join("mina.dwg"));

        executar_volumes(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.paineis.len(), 1);
        assert_eq!(h.paineis[0].id, PAINEL_CAVA);
        assert_eq!(h.mostrados, vec![(PAINEL_CAVA.to_owned(), Some(true))]);
        let (_, valores) = &h.atualizacoes[0];
        assert_eq!(
            valores
                .values()
                .filter(|v| **v == DialogValue::Enabled(false))
                .count(),
            2
        );
        assert!(
            h.infos
                .iter()
                .any(|i| i.starts_with("TRS_CAVAVOLUMES: corte total 1879,410 m³")),
            "{:?}",
            h.infos
        );

        let csv_arq = pasta.join("mina-cava-volumes.csv");
        let bytes = std::fs::read(&csv_arq).unwrap();
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        let txt = String::from_utf8(bytes[3..].to_vec()).unwrap();
        assert!(txt.contains("corte_total;1879,410\n"), "{txt}");

        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn trs_cavavolumes_sem_definicao_marca_falha_no_painel() {
        let mut h = FakeHost::default();
        executar_volumes(&mut h);
        assert!(
            h.erros
                .first()
                .is_some_and(|e| e.starts_with("TRS_CAVAVOLUMES: ")),
            "{:?}",
            h.erros
        );
        assert!(h.paineis.is_empty());
        assert_eq!(h.atualizacoes[0].0, PAINEL_CAVA);
    }
}

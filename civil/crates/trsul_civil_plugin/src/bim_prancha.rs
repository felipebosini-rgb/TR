//! Comando `TRS_BIMPRANCHA` e integração de armaduras na exportação IFC do plugin.
//!
//! Gera na camada dedicada `TRS-BIM-PRANCHA` (com carimbo XDATA para idempotência)
//! a planta esquemática com cotas dos elementos BIM e o **Quadro Resumo BIM + Aço**.

use aco_lista::Aco;
use civil_base::tol;
use civil_bim::{
    AcoTipoBim, BarraBim, ElementoBim, ResumoProjetoBimArmaduras, gerar_malha,
    resumir_projeto_com_armaduras,
};
use ocs_plugin_api::host::document::entities::{Line, LwPolyline, Text};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    EntityType, ExtendedDataRecord, Handle, HostApi, LayerConfig, XDataValue,
};

use crate::armaduras::MSG_SEM_LISTA;
use crate::bim::{APP_XDATA_BIM, carregar_projeto_ativo};
use crate::conjunto_dwg;

/// Comando para gerar/atualizar a prancha esquemática BIM + Quadro Resumo de Aço.
pub(crate) const COMANDO_BIM_PRANCHA: &str = "TRS_BIMPRANCHA";
/// Camada dedicada da prancha BIM + armaduras.
pub(crate) const CAMADA_BIM_PRANCHA: &str = "TRS-BIM-PRANCHA";
/// Identificador de classe no carimbo XDATA `TRSBIM` para idempotência da prancha.
pub(crate) const CLASSE_BIM_PRANCHA: &str = "BIM_PRANCHA";

const LOTE_REMOCAO: usize = 5000;

/// Converte a lista completa do desenho (XRecord `ARMADURAS` e conjuntos modelados) em `Vec<BarraBim>`. Sem lista
/// nenhuma, vazio. Outro erro de leitura (registro ilegível, lista inconsistente) sai para quem chamou, que diz o
/// próprio comando na mensagem.
pub(crate) fn barras_do_desenho(host: &dyn HostApi) -> Result<Vec<BarraBim>, String> {
    let lista = match conjunto_dwg::ler_lista_completa(host, MSG_SEM_LISTA) {
        Ok(lista) => lista,
        Err(motivo) if motivo == MSG_SEM_LISTA => return Ok(Vec::new()),
        Err(motivo) => return Err(motivo),
    };
    Ok(lista
        .posicoes
        .into_iter()
        .map(|p| {
            let aco_tipo = match p.aco {
                Aco::CA50 => AcoTipoBim::Ca50,
                Aco::CA60 => AcoTipoBim::Ca60,
            };
            let peso_kg = (p.c_tot_cm() as f64 / 100.0) * p.bitola.massa_nominal_kg_m();
            // Um eixo por barra, com ao menos 2 pontos; senão a barra sai sem forma (como antes).
            let eixos_validos = usize::try_from(p.quantidade).is_ok_and(|q| q == p.eixos.len())
                && p.eixos.iter().all(|e| e.len() >= 2);
            let eixos = if eixos_validos {
                p.eixos.clone()
            } else {
                Vec::new()
            };
            BarraBim {
                id_elemento_bim: String::new(),
                posicao: format!("N{}", p.pos),
                aco_tipo,
                bitola_mm: p.bitola.diametro_mm(),
                quantidade: p.quantidade,
                comprimento_cm: f64::from(p.c_unt_cm),
                peso_kg,
                espacamento_cm: None,
                eixos,
            }
        })
        .collect())
}

fn carimbo_prancha() -> ExtendedDataRecord {
    let mut r = ExtendedDataRecord::new(APP_XDATA_BIM);
    r.add_value(XDataValue::String(CLASSE_BIM_PRANCHA.to_owned()));
    r.add_value(XDataValue::Integer16(1));
    r
}

fn eh_entidade_prancha(host: &dyn HostApi, handle: Handle) -> bool {
    matches!(
        host.read_record(handle, APP_XDATA_BIM)
            .and_then(|r| r.values.first()),
        Some(XDataValue::String(c)) if c == CLASSE_BIM_PRANCHA
    )
}

fn limpar_prancha_anterior(host: &mut dyn HostApi) -> Result<usize, String> {
    let velhas: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| eh_entidade_prancha(host, *h))
        .collect();
    let total = velhas.len();
    for lote in velhas.chunks(LOTE_REMOCAO) {
        let apagadas = host.remove_entities(lote.to_vec());
        if apagadas.len() != lote.len() || apagadas.iter().any(|ok| !*ok) {
            return Err(
                "não foi possível remover entidades anteriores da camada TRS-BIM-PRANCHA"
                    .to_owned(),
            );
        }
    }
    Ok(total)
}

fn criar_retangulo(camada: &str, x0: f64, y0: f64, x1: f64, y1: f64) -> EntityType {
    let mut poli = LwPolyline::new();
    poli.add_point(Vector2::new(x0, y0));
    poli.add_point(Vector2::new(x1, y0));
    poli.add_point(Vector2::new(x1, y1));
    poli.add_point(Vector2::new(x0, y1));
    poli.is_closed = true;
    let mut e = EntityType::LwPolyline(poli);
    e.common_mut().layer = camada.to_owned();
    e.common_mut().extended_data.add_record(carimbo_prancha());
    e
}

fn criar_linha(camada: &str, x0: f64, y0: f64, x1: f64, y1: f64) -> EntityType {
    let mut e = EntityType::Line(Line::from_points(
        Vector3::new(x0, y0, 0.0),
        Vector3::new(x1, y1, 0.0),
    ));
    e.common_mut().layer = camada.to_owned();
    e.common_mut().extended_data.add_record(carimbo_prancha());
    e
}

fn criar_texto(camada: &str, x: f64, y: f64, altura: f64, valor: &str) -> EntityType {
    let mut t = Text::with_value(valor, Vector3::new(x, y, 0.0));
    t.height = altura;
    let mut e = EntityType::Text(t);
    e.common_mut().layer = camada.to_owned();
    e.common_mut().extended_data.add_record(carimbo_prancha());
    e
}

fn envolvente_xy(el: &ElementoBim) -> Result<(f64, f64, f64, f64, f64), String> {
    let malha = gerar_malha(el).map_err(|e| e.to_string())?;
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    for &[vx, vy, vz] in &malha.vertices {
        min_x = min_x.min(vx);
        max_x = max_x.max(vx);
        min_y = min_y.min(vy);
        max_y = max_y.max(vy);
        min_z = min_z.min(vz);
        max_z = max_z.max(vz);
    }
    Ok((min_x, min_y, max_x, max_y, max_z - min_z))
}

fn montar_entidades_quadro(
    origem_x: f64,
    origem_y: f64,
    resumo: &ResumoProjetoBimArmaduras,
) -> Vec<EntityType> {
    let larguras = [2.6, 2.8, 2.2, 2.2, 2.2, 2.4];
    let largura_total: f64 = larguras.iter().sum();
    let alt_linha = 0.65;
    let alt_texto = 0.24;

    let mut linhas_dados: Vec<[String; 6]> = Vec::new();
    linhas_dados.push([
        "Elemento".to_owned(),
        "Pavimento".to_owned(),
        "Volume m3".to_owned(),
        "Forma m2".to_owned(),
        "Aco kg (sem perda)".to_owned(),
        "Taxa kg/m3".to_owned(),
    ]);
    for item in &resumo.por_elemento {
        linhas_dados.push([
            item.id_elemento_bim.clone(),
            item.pavimento.clone(),
            format!("{:.2}", item.volume_concreto_m3),
            format!("{:.2}", item.area_forma_m2),
            format!("{:.2}", item.peso_total_kg),
            format!("{:.2}", item.taxa_aco_kg_m3),
        ]);
    }
    if !tol::nulo_volume(resumo.peso_aco_nao_vinculado_kg) {
        linhas_dados.push([
            "Nao vinculado".to_owned(),
            "-".to_owned(),
            "0.00".to_owned(),
            "0.00".to_owned(),
            format!("{:.2}", resumo.peso_aco_nao_vinculado_kg),
            "-".to_owned(),
        ]);
    }
    linhas_dados.push([
        "TOTAL".to_owned(),
        "-".to_owned(),
        format!("{:.2}", resumo.volume_total_m3),
        format!("{:.2}", resumo.area_forma_total_m2),
        format!("{:.2}", resumo.peso_aco_total_kg),
        format!("{:.2}", resumo.taxa_media_kg_m3),
    ]);

    let n_linhas = linhas_dados.len() as f64;
    let altura_total = n_linhas * alt_linha;
    let y_topo = origem_y;
    let y_base = y_topo - altura_total;

    let mut saida = Vec::new();
    saida.push(criar_texto(
        CAMADA_BIM_PRANCHA,
        origem_x,
        y_topo + 0.35,
        0.34,
        "QUADRO RESUMO BIM + ACO",
    ));
    saida.push(criar_retangulo(
        CAMADA_BIM_PRANCHA,
        origem_x,
        y_base,
        origem_x + largura_total,
        y_topo,
    ));

    // Linhas horizontais
    for idx in 1..linhas_dados.len() {
        let y = y_topo - (idx as f64) * alt_linha;
        saida.push(criar_linha(
            CAMADA_BIM_PRANCHA,
            origem_x,
            y,
            origem_x + largura_total,
            y,
        ));
    }

    // Colunas verticais
    let mut x_col = origem_x;
    for w in larguras.iter().take(larguras.len().saturating_sub(1)) {
        x_col += w;
        saida.push(criar_linha(
            CAMADA_BIM_PRANCHA,
            x_col,
            y_base,
            x_col,
            y_topo,
        ));
    }

    // Células
    for (r_idx, linha) in linhas_dados.iter().enumerate() {
        let y_txt = y_topo - (r_idx as f64 + 0.65) * alt_linha;
        let mut x_cel = origem_x;
        for (c_idx, texto) in linha.iter().enumerate() {
            saida.push(criar_texto(
                CAMADA_BIM_PRANCHA,
                x_cel + 0.12,
                y_txt,
                alt_texto,
                texto,
            ));
            if let Some(w) = larguras.get(c_idx) {
                x_cel += w;
            }
        }
    }
    saida
}

/// Executa o comando `TRS_BIMPRANCHA`.
pub(crate) fn executar_bim_prancha(host: &mut dyn HostApi) {
    let projeto = match carregar_projeto_ativo(host) {
        Ok(p) => p,
        Err(erro) => {
            host.push_error(&format!("{COMANDO_BIM_PRANCHA}: {erro}"));
            return;
        }
    };
    // Erro de leitura da lista (registro ilegível, por exemplo) sai com o nome do comando; a prancha segue sem barras.
    let barras = match barras_do_desenho(host) {
        Ok(barras) => barras,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_BIM_PRANCHA}: {motivo}"));
            Vec::new()
        }
    };
    let resumo = match resumir_projeto_com_armaduras(&projeto, &barras) {
        Ok(r) => r,
        Err(erro) => {
            host.push_error(&format!("{COMANDO_BIM_PRANCHA}: {erro}"));
            return;
        }
    };

    let _ = host.add_layer(LayerConfig {
        name: CAMADA_BIM_PRANCHA.to_owned(),
        ..Default::default()
    });

    host.begin_undo_group("TRSul BIM Prancha");
    let res = (|| -> Result<(usize, usize, Vec<Handle>), String> {
        let apagadas = limpar_prancha_anterior(host)?;

        let mut entidades = Vec::new();
        let mut max_x_global = 0.0_f64;
        let mut max_y_global = 0.0_f64;

        for (idx, el) in projeto.elementos.iter().enumerate() {
            let (min_x, min_y, max_x, max_y, dz) = envolvente_xy(el)?;
            // Retângulo desenhado com no mínimo 0,20 m; a cota mostra a dimensão real da caixa.
            let (larg_real, prof_real) = (max_x - min_x, max_y - min_y);
            let dx = larg_real.max(0.20);
            let dy = prof_real.max(0.20);
            if idx == 0 {
                max_x_global = min_x + dx;
                max_y_global = min_y + dy;
            } else {
                max_x_global = max_x_global.max(min_x + dx);
                max_y_global = max_y_global.max(min_y + dy);
            }
            // Pilar girado: a caixa envolvente não é a seção; a cota usa largura x profundidade.
            let texto_cota = match el {
                ElementoBim::PilarRetangular {
                    largura,
                    profundidade,
                    rotacao_rad,
                    ..
                } if rotacao_rad.abs() > tol::ANGULO => format!(
                    "{largura:.2}x{profundidade:.2}m (h={dz:.2}m) girado {:.0}°",
                    rotacao_rad.to_degrees()
                ),
                _ => format!("{larg_real:.2}x{prof_real:.2}m (h={dz:.2}m)"),
            };

            // Contorno esquemático em planta + cota inferior + rótulo
            entidades.push(criar_retangulo(
                CAMADA_BIM_PRANCHA,
                min_x,
                min_y,
                min_x + dx,
                min_y + dy,
            ));
            let y_cota = min_y - 0.35;
            entidades.push(criar_linha(
                CAMADA_BIM_PRANCHA,
                min_x,
                y_cota,
                min_x + dx,
                y_cota,
            ));
            entidades.push(criar_texto(
                CAMADA_BIM_PRANCHA,
                min_x,
                y_cota - 0.32,
                0.22,
                &texto_cota,
            ));
            entidades.push(criar_texto(
                CAMADA_BIM_PRANCHA,
                min_x,
                min_y + dy + 0.15,
                0.26,
                el.id(),
            ));
        }

        let origem_quadro_x = max_x_global + 2.5;
        let origem_quadro_y = max_y_global + 1.0;
        entidades.extend(montar_entidades_quadro(
            origem_quadro_x,
            origem_quadro_y,
            &resumo,
        ));

        let total = entidades.len();
        let criadas = host.add_entities(entidades);
        Ok((apagadas, total, criadas))
    })();
    host.end_undo_group();

    match res {
        Ok((apagadas, total, criadas)) => {
            if apagadas > 0 || criadas.iter().any(|h| !h.is_null()) {
                host.set_dirty();
            }
            if criadas.len() != total || criadas.iter().any(|h| h.is_null()) {
                host.push_error(&format!(
                    "{COMANDO_BIM_PRANCHA}: o desenho recusou entidades da prancha"
                ));
                return;
            }
            host.push_info(&format!(
                "{COMANDO_BIM_PRANCHA}: prancha gerada na camada {CAMADA_BIM_PRANCHA} ({total} entidades, {:.2} m³ concreto, {:.2} kg aço, taxa {:.2} kg/m³)",
                resumo.volume_total_m3, resumo.peso_aco_total_kg, resumo.taxa_media_kg_m3
            ));
        }
        Err(erro) => host.push_error(&format!("{COMANDO_BIM_PRANCHA}: {erro}")),
    }
}

#[cfg(test)]
mod testes {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use aco_lista::ler_ifc_armaduras;
    use civil_bim::{ElementoBim, MaterialConcreto};
    use ocs_plugin_api::host::{XRecordEntry, XRecordValue};

    use super::*;
    use crate::armaduras::{COMANDO_IFC, COMANDO_IFC_EXECUTAR, NOME_XRECORD as XRECORD_ARM};
    use crate::bim::{COMANDO_EXPORTAR_IFC, XRECORD_BIM_EXPORTAR, criar_elemento};
    use crate::comandos;
    use crate::projeto_dwg::DICIONARIO;
    use crate::teste_host::FakeHost;

    struct PastaTemp(PathBuf);
    impl PastaTemp {
        fn nova(prefixo: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = std::env::temp_dir().join(format!(
                "trsul-bim-prancha-{prefixo}-{}-{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).expect("criar temp dir");
            Self(dir)
        }
    }
    impl Drop for PastaTemp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn seed_armaduras_no_host(host: &mut FakeHost) {
        let _ = (COMANDO_IFC, COMANDO_IFC_EXECUTAR, DICIONARIO);
        let lista = aco_lista::ListaDeFerros {
            posicoes: vec![aco_lista::PosicaoLista {
                pos: 1,
                aco: aco_lista::Aco::CA50,
                bitola: aco_lista::Bitola::D12_5,
                quantidade: 8,
                c_unt_cm: 300,
                formato: "00".to_owned(),
                parametros_cm: vec![('A', 300)],
                avulsa: false,
                ajustada: false,
                quant_modelo: None,
                c_unt_modelo_cm: None,
                bitola_modelo: None,
                eixos: Vec::new(),
                conjuntos: Vec::new(),
            }],
            avisos: Vec::new(),
        };
        host.xrecords.insert(
            XRECORD_ARM.to_owned(),
            crate::armaduras::lista_para_entradas(&lista),
        );
    }

    #[test]
    fn barras_do_desenho_leva_eixo_so_quando_bate_com_a_quantidade() {
        let posicao =
            |pos: u32, quantidade: u32, eixos: Vec<Vec<[f64; 3]>>| aco_lista::PosicaoLista {
                pos,
                aco: aco_lista::Aco::CA50,
                bitola: aco_lista::Bitola::D12_5,
                quantidade,
                c_unt_cm: 300,
                formato: "00".to_owned(),
                parametros_cm: vec![('A', 300)],
                avulsa: false,
                ajustada: false,
                quant_modelo: None,
                c_unt_modelo_cm: None,
                bitola_modelo: None,
                eixos,
                conjuntos: Vec::new(),
            };
        let eixo = vec![[10.0, 20.0, 0.5], [10.0, 23.0, 0.5]];
        let lista = aco_lista::ListaDeFerros {
            posicoes: vec![
                posicao(1, 2, vec![eixo.clone(), eixo.clone()]),
                posicao(2, 2, vec![eixo.clone()]),
                posicao(3, 1, vec![vec![[0.0, 0.0, 0.0]]]),
            ],
            avisos: Vec::new(),
        };
        let mut host = FakeHost::default();
        host.xrecords.insert(
            XRECORD_ARM.to_owned(),
            crate::armaduras::lista_para_entradas(&lista),
        );
        let barras = barras_do_desenho(&host).expect("lista lida");
        assert_eq!(barras.len(), 3);
        assert_eq!(barras[0].eixos.len(), 2, "N1: um eixo por barra");
        assert!(barras[1].eixos.is_empty(), "N2: 1 eixo para 2 barras");
        assert!(barras[2].eixos.is_empty(), "N3: eixo com 1 ponto");
    }

    #[test]
    fn barras_do_desenho_le_o_desenho_so_com_conjuntos_modelados() {
        // R05: sem ARMADURAS, os conjuntos modelados também são barras da prancha e da exportação IFC.
        let mut registro = aco_lista::conjunto::RegistroConjuntos::default();
        registro
            .inserir(
                &aco_lista::ListaDeFerros::default(),
                aco_lista::conjunto::NovoConjunto {
                    aco: aco_lista::Aco::CA50,
                    bitola: aco_lista::Bitola::D10,
                    uso: aco_lista::formato::UsoDobra::Barra,
                    receita: aco_lista::formato::Receita::reta(100.0),
                    origem_m: [0.0, 0.0, 0.0],
                    eixo_x: [1.0, 0.0, 0.0],
                    eixo_y: [0.0, 1.0, 0.0],
                    distribuicao: aco_lista::encosto::Distribuicao::unica(),
                    cobrimento_cm: 0.0,
                },
            )
            .expect("conjunto");
        let mut host = FakeHost::default();
        crate::conjunto_dwg::gravar_registro(&mut host, &registro).expect("gravado");
        let barras = barras_do_desenho(&host).expect("lista lida");
        assert_eq!(barras.len(), 1);
        assert_eq!(barras[0].posicao, "N1");
    }

    #[test]
    fn barras_do_desenho_sem_lista_nenhuma_e_vazio_e_sem_erro() {
        let host = FakeHost::default();
        assert!(barras_do_desenho(&host).expect("sem lista").is_empty());
    }

    #[test]
    fn barras_do_desenho_com_registro_ilegivel_da_o_motivo() {
        // m7: a falha que não é «sem lista» sai como erro para o comando que chamou, e não vira vazio calado.
        let mut host = FakeHost::default();
        host.xrecords.insert(
            crate::conjunto_dwg::NOME_CONJUNTOS.to_owned(),
            vec![XRecordEntry::int16(70, 2)],
        );
        let erro = barras_do_desenho(&host).err().unwrap_or_default();
        assert!(
            erro.contains("esquema de conjuntos 2 desconhecido"),
            "{erro}"
        );
    }

    #[test]
    fn bimprancha_criacao_e_idempotencia() {
        let mut host = FakeHost::default();
        criar_elemento(
            &mut host,
            ElementoBim::PilarRetangular {
                id: "P1".into(),
                pavimento: "Térreo".into(),
                base: [0.0, 0.0, 0.0],
                largura: 0.40,
                profundidade: 0.50,
                altura: 3.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
        )
        .expect("criar pilar");
        seed_armaduras_no_host(&mut host);

        assert!(comandos::despachar(&mut host, COMANDO_BIM_PRANCHA));
        let qtd_primeira = host
            .doc
            .entities()
            .filter(|e| e.common().layer == CAMADA_BIM_PRANCHA)
            .count();
        assert!(qtd_primeira > 5);

        let textos: Vec<String> = host
            .doc
            .entities()
            .filter(|e| e.common().layer == CAMADA_BIM_PRANCHA)
            .filter_map(|e| match e {
                EntityType::Text(t) => Some(t.value.clone()),
                _ => None,
            })
            .collect();
        assert!(textos.iter().any(|t| t == "QUADRO RESUMO BIM + ACO"));
        assert!(textos.iter().any(|t| t == "Taxa kg/m3"));
        assert!(textos.iter().any(|t| t == "TOTAL"));
        assert!(textos.iter().any(|t| t == "Aco kg (sem perda)"));

        // Reexecução deve ser idempotente (não duplicar entidades na camada TRS-BIM-PRANCHA)
        assert!(comandos::despachar(&mut host, COMANDO_BIM_PRANCHA));
        let qtd_segunda = host
            .doc
            .entities()
            .filter(|e| e.common().layer == CAMADA_BIM_PRANCHA)
            .count();
        assert_eq!(qtd_primeira, qtd_segunda);
    }

    #[test]
    fn exportar_ifc_com_registro_ilegivel_da_o_erro_com_o_nome_do_comando() {
        // N13: o erro de leitura da lista sai pela exportação, com o nome do comando.
        let pasta = PastaTemp::nova("ilegivel-ifc");
        let ifc_path = pasta.0.join("ilegivel.ifc");
        let mut host = FakeHost::default();
        criar_elemento(
            &mut host,
            ElementoBim::PilarRetangular {
                id: "P1".into(),
                pavimento: "Térreo".into(),
                base: [0.0, 0.0, 0.0],
                largura: 0.40,
                profundidade: 0.50,
                altura: 3.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
        )
        .expect("criar pilar");
        host.xrecords.insert(
            crate::conjunto_dwg::NOME_CONJUNTOS.to_owned(),
            vec![XRecordEntry::int16(70, 2)],
        );
        host.xrecords.insert(
            XRECORD_BIM_EXPORTAR.to_owned(),
            vec![
                XRecordEntry {
                    code: 1,
                    value: XRecordValue::String(ifc_path.display().to_string()),
                },
                XRecordEntry {
                    code: 1,
                    value: XRecordValue::String("IFC4".to_owned()),
                },
            ],
        );
        assert!(comandos::despachar(&mut host, COMANDO_EXPORTAR_IFC));
        assert!(
            host.erros
                .iter()
                .any(|e| e == "TRS_EXPORTARIFC: esquema de conjuntos 2 desconhecido (esperado 1)"),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn prancha_com_registro_ilegivel_da_o_erro_com_o_nome_do_comando() {
        // N14: o erro de leitura da lista sai pela prancha, com o nome do comando; a prancha segue sem barras.
        let mut host = FakeHost::default();
        criar_elemento(
            &mut host,
            ElementoBim::PilarRetangular {
                id: "P1".into(),
                pavimento: "Térreo".into(),
                base: [0.0, 0.0, 0.0],
                largura: 0.40,
                profundidade: 0.50,
                altura: 3.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
        )
        .expect("criar pilar");
        host.xrecords.insert(
            crate::conjunto_dwg::NOME_CONJUNTOS.to_owned(),
            vec![XRecordEntry::int16(70, 2)],
        );
        executar_bim_prancha(&mut host);
        assert!(
            host.erros
                .iter()
                .any(|e| e == "TRS_BIMPRANCHA: esquema de conjuntos 2 desconhecido (esperado 1)"),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn exportar_ifc_inclui_armaduras_do_desenho() {
        let pasta = PastaTemp::nova("ifc-arm");
        let ifc_path = pasta.0.join("integrado.ifc");
        let mut host = FakeHost::default();

        criar_elemento(
            &mut host,
            ElementoBim::PilarRetangular {
                id: "P1".into(),
                pavimento: "Térreo".into(),
                base: [0.0, 0.0, 0.0],
                largura: 0.40,
                profundidade: 0.50,
                altura: 3.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
        )
        .expect("criar pilar");
        seed_armaduras_no_host(&mut host);

        host.xrecords.insert(
            XRECORD_BIM_EXPORTAR.to_owned(),
            vec![
                XRecordEntry {
                    code: 1,
                    value: XRecordValue::String(ifc_path.display().to_string()),
                },
                XRecordEntry {
                    code: 1,
                    value: XRecordValue::String("IFC4".to_owned()),
                },
            ],
        );

        assert!(comandos::despachar(&mut host, COMANDO_EXPORTAR_IFC));
        let texto = std::fs::read_to_string(&ifc_path).expect("ler IFC");
        assert!(texto.contains("IFCREINFORCINGBAR"));
        assert!(texto.contains("IFCRELAGGREGATES"));
        assert!(texto.contains("Pset_TRSulArmadura"));

        let lista = ler_ifc_armaduras(&texto).expect("ler armaduras do IFC exportado");
        assert_eq!(lista.posicoes.len(), 1);
        assert_eq!(lista.posicoes[0].quantidade, 8);
        assert_eq!(lista.posicoes[0].c_unt_cm, 300);
    }
    fn textos_da_prancha(host: &FakeHost) -> Vec<String> {
        host.doc
            .entities()
            .filter(|e| e.common().layer == CAMADA_BIM_PRANCHA)
            .filter_map(|e| match e {
                EntityType::Text(t) => Some(t.value.clone()),
                _ => None,
            })
            .collect()
    }

    fn pilar(id: &str, base_x: f64, rotacao_rad: f64) -> ElementoBim {
        ElementoBim::PilarRetangular {
            id: id.into(),
            pavimento: "Térreo".into(),
            base: [base_x, 0.0, 0.0],
            largura: 0.40,
            profundidade: 0.50,
            altura: 3.00,
            rotacao_rad,
            material: MaterialConcreto::padrao(),
        }
    }

    #[test]
    fn bimprancha_marca_desenho_modificado() {
        let mut host = FakeHost::default();
        criar_elemento(&mut host, pilar("P1", 0.0, 0.0)).expect("criar pilar");
        host.sujo = false;

        assert!(comandos::despachar(&mut host, COMANDO_BIM_PRANCHA));
        assert!(
            host.sujo,
            "a prancha criou entidades: o desenho fica modificado"
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
    }

    #[test]
    fn bimprancha_avisa_quando_o_desenho_recusa_entidades() {
        let mut host = FakeHost::default();
        criar_elemento(&mut host, pilar("P1", 0.0, 0.0)).expect("criar pilar");
        host.recusa_entidades = true;

        assert!(comandos::despachar(&mut host, COMANDO_BIM_PRANCHA));
        assert!(
            host.erros
                .iter()
                .any(|e| e == "TRS_BIMPRANCHA: o desenho recusou entidades da prancha"),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn bimprancha_cota_de_muro_de_15_cm_nao_vira_20_cm() {
        let mut host = FakeHost::default();
        criar_elemento(
            &mut host,
            ElementoBim::MuroArrimo {
                id: "M1".into(),
                pavimento: "Térreo".into(),
                inicio: [0.0, 0.0, 0.0],
                fim: [0.0, 3.0, 0.0],
                espessura_base: 0.10,
                espessura_topo: 0.08,
                altura: 1.00,
                largura_sapata: 0.15,
                espessura_sapata: 0.20,
                material: MaterialConcreto::padrao(),
            },
        )
        .expect("criar muro");

        assert!(comandos::despachar(&mut host, COMANDO_BIM_PRANCHA));
        let textos = textos_da_prancha(&host);
        assert!(textos.iter().any(|t| t.starts_with("0.15x")), "{textos:?}");
        assert!(!textos.iter().any(|t| t.starts_with("0.20x")), "{textos:?}");
    }

    #[test]
    fn bimprancha_pilar_girado_mostra_secao_e_angulo() {
        let mut host = FakeHost::default();
        criar_elemento(&mut host, pilar("P2", 5.0, std::f64::consts::FRAC_PI_6))
            .expect("criar pilar girado");

        assert!(comandos::despachar(&mut host, COMANDO_BIM_PRANCHA));
        let textos = textos_da_prancha(&host);
        assert!(
            textos
                .iter()
                .any(|t| t == "0.40x0.50m (h=3.00m) girado 30°"),
            "{textos:?}"
        );
    }
}
